//! Lineare Schichten: W8A16 (Gewichte int8, Aktivierungen int16) und Bias.
//!
//! Seit dem Numerik-Realitaetsabgleich (v0.12.20) sind Aktivierungen int16
//! mit kalibrierten Per-Layer-Zweierpotenz-Skalen: reale RMSNorm-/MLP-
//! Ausgaben (gemessen bis ~±1640) sprengen den int8-Bereich. Gewichte
//! bleiben int8. Akkumulation in i64, da 896 Kanaele * 127 * 32767 den
//! i32-Bereich ueberschreiten koennen.
// Die Kernel-Signaturen tragen den vollstaendigen Fixed-Point-Vertrag:
// Eingangs- und Ausgangs-frac_bits, Per-Channel-Shifts, LUT-Parameter.
// In eine Parameter-Struct gefasst waere die Entsprechung zu den
// Referenzformeln (Whitepaper Anhang B) beim Nachrechnen nicht mehr
// ablesbar — und genau dieses Nachrechnen ist die Pruefmethode des
// Projekts. Bewusste Abweichung von clippy::too_many_arguments.
#![allow(clippy::too_many_arguments)]
// Die Gewichtsmatrizen heißen wie im Whitepaper (Anhang B): `W`, `W_gate`,
// `W_up`, `W_down`. Klein geschrieben wären sie von den Einzelgewichten
// `w` im selben Rumpf nicht mehr zu unterscheiden — die Entsprechung zur
// Referenzformel ist beim Nachrechnen mehr wert als die Namenskonvention.
#![allow(non_snake_case)]

use crate::fixed_point::{clamp_i16_from_i64, rescale, rescale_i64};
use crate::ternaer::{Eingabe, Ternaermatrix};
use crate::vierbit::Vierbitmatrix;

/// Die Gewichte einer linearen Schicht: int8 wie bisher, oder ternaer
/// gepackt ([`crate::ternaer`]).
///
/// ⚑ **Eine Umsetzung je Kern, nicht zwei.** Jeder Kern dieses Moduls
/// endet in derselben Zeilenformel `rescale(sum_i w_i * x_i)`; nur wie die
/// Summe entsteht, haengt an der Gewichtsart. Die Funktionen mit `w8a16`
/// im Namen reichen ihr Gewicht als [`Gewichtsmatrix::Int8`] an die
/// allgemeine Fassung weiter und rechnen damit **dieselben Bytes in
/// derselben Reihenfolge** wie vorher; ihre Signaturen bleiben, denn
/// ausserhalb dieser Kiste rufen sie ein Dutzend Stellen.
///
/// ⚑ **Und ternaer ist dieselbe Zahl**, siehe den Kopf von
/// [`crate::ternaer`]: ein umgepacktes int8-Gewicht liefert jedes
/// Ausgabeelement bitgleich.
#[derive(Clone, Copy, Debug)]
pub enum Gewichtsmatrix<'a> {
    /// Flach, Zeile fuer Zeile, `in_features` Elemente je Zeile.
    Int8(&'a [i8]),
    Ternaer(Ternaermatrix<'a>),
    /// Vier Bit je Gewicht mit ganzem Schritt und Versatz je Gruppe
    /// ([`crate::vierbit`]); ebenso dieselbe Zahl wie das int8-Gewicht.
    Vierbit(Vierbitmatrix<'a>),
}

impl<'a> Gewichtsmatrix<'a> {
    /// Bereitet `x` fuer diese Matrix auf, einmal je Eingabe
    /// ([`Eingabe`]); fuer int8 ist das `x` selbst, ausser der zerlegte
    /// Kern rechnet auf dieser Maschine ([`crate::dot::int8_zerlegt_laeuft`]).
    pub fn eingabe<'x>(&self, x: &'x [i16]) -> Eingabe<'x> {
        match self {
            Gewichtsmatrix::Int8(_) if crate::dot::int8_zerlegt_laeuft() => Eingabe::neu(x),
            Gewichtsmatrix::Int8(_) => Eingabe::roh(x),
            Gewichtsmatrix::Ternaer(_) | Gewichtsmatrix::Vierbit(_) => Eingabe::neu(x),
        }
    }

    /// `sum_i w[z][i] * x[i]`, exakt in i64; `e` aus [`Self::eingabe`].
    #[inline]
    pub fn zeile_mal(&self, z: usize, in_features: usize, e: &Eingabe<'_>) -> i64 {
        match self {
            Gewichtsmatrix::Int8(w) => {
                crate::dot::int8_zeile(&w[z * in_features..(z + 1) * in_features], e)
            }
            Gewichtsmatrix::Ternaer(t) => t.zeile_mal_mit(z, e),
            Gewichtsmatrix::Vierbit(v) => v.zeile_mal_mit(z, e),
        }
    }

    /// **Dieselbe Zeile mal mehreren Eingaben**: `aus[k]` ist genau
    /// [`Self::zeile_mal`] fuer `e[k]`.
    ///
    /// ⚑ Eine ternaere Zeile entpackt ihre Codes dabei einmal fuer alle
    /// Eingaben ([`Ternaermatrix::zeile_mal_viele`]); eine int8-Zeile wird
    /// mit dem zerlegten Kern je 16 Werte einmal fuer bis zu vier Eingaben
    /// geladen ([`crate::dot::int8_zeile_viele`]), sonst Eingabe fuer Eingabe.
    #[inline]
    pub fn zeile_mal_viele(
        &self,
        z: usize,
        in_features: usize,
        e: &[Eingabe<'_>],
        aus: &mut [i64],
    ) {
        match self {
            Gewichtsmatrix::Int8(w) => {
                let zeile = &w[z * in_features..(z + 1) * in_features];
                if e.iter().all(|ein| ein.x().len() == in_features) {
                    crate::dot::int8_zeile_viele(zeile, e, aus);
                } else {
                    for (ein, ziel) in e.iter().zip(aus.iter_mut()) {
                        *ziel = crate::dot::int8_zeile(zeile, ein);
                    }
                }
            }
            Gewichtsmatrix::Ternaer(t) => t.zeile_mal_viele(z, e, aus),
            Gewichtsmatrix::Vierbit(v) => v.zeile_mal_viele(z, e, aus),
        }
    }

    /// Bytes einer Zeile (fuer die Blockung, [`stapel_geblockt`]).
    pub fn bytes_je_zeile(&self, in_features: usize) -> usize {
        match self {
            Gewichtsmatrix::Int8(_) => in_features,
            Gewichtsmatrix::Ternaer(_) => in_features / 4 + in_features / 64,
            Gewichtsmatrix::Vierbit(_) => in_features / 2 + in_features / 64,
        }
    }

    /// Ist diese Matrix ternaer gepackt?
    pub fn ist_ternaer(&self) -> bool {
        matches!(self, Gewichtsmatrix::Ternaer(_))
    }

    /// Ist diese Matrix gepackt (ternaer oder vier Bit)? Dann liest sie die
    /// aufbereitete Eingabe ([`Self::eingabe`]) und rechnet in schmaleren
    /// Kacheln.
    pub fn ist_gepackt(&self) -> bool {
        !matches!(self, Gewichtsmatrix::Int8(_))
    }

    /// Passt die Matrix zu `zeilen` Zeilen zu je `in_features`? Die
    /// Meldung fuer int8 ist dieselbe wie vor der Einfuehrung dieses
    /// Typs.
    pub(crate) fn form_pruefen(&self, wer: &str, in_features: usize, zeilen: usize) {
        match self {
            Gewichtsmatrix::Int8(w) => assert_eq!(
                w.len(),
                in_features * zeilen,
                "{wer}: {} Gewichte passen nicht zu {zeilen} Zeilen à {in_features} Elementen",
                w.len()
            ),
            Gewichtsmatrix::Ternaer(t) => assert!(
                t.spalten() == in_features && t.zeilen() == zeilen,
                "{wer}: ternaere Matrix {} x {} passt nicht zu {zeilen} Zeilen à {in_features} Elementen",
                t.zeilen(),
                t.spalten()
            ),
            Gewichtsmatrix::Vierbit(v) => assert!(
                v.spalten() == in_features && v.zeilen() == zeilen,
                "{wer}: Vierbitmatrix {} x {} passt nicht zu {zeilen} Zeilen à {in_features} Elementen",
                v.zeilen(),
                v.spalten()
            ),
        }
    }
}

impl<'a> From<&'a [i8]> for Gewichtsmatrix<'a> {
    fn from(w: &'a [i8]) -> Self {
        Gewichtsmatrix::Int8(w)
    }
}

impl<'a> From<&'a Vec<i8>> for Gewichtsmatrix<'a> {
    fn from(w: &'a Vec<i8>) -> Self {
        Gewichtsmatrix::Int8(w)
    }
}

impl<'a> From<Ternaermatrix<'a>> for Gewichtsmatrix<'a> {
    fn from(t: Ternaermatrix<'a>) -> Self {
        Gewichtsmatrix::Ternaer(t)
    }
}

impl<'a> From<Vierbitmatrix<'a>> for Gewichtsmatrix<'a> {
    fn from(v: Vierbitmatrix<'a>) -> Self {
        Gewichtsmatrix::Vierbit(v)
    }
}

/// Ab wie vielen Multiplikationen (`zeilen · in_features`) sich das
/// Aufteilen über Threads überhaupt lohnt.
///
/// **Gemessen, nicht geraten.** Der Start eines `thread::scope` kostet
/// rund `12 µs + 6,3 µs je Thread`, also 25 µs bei zwei und 107 µs bei
/// fünfzehn.
///
/// 📌 **Der Beleg liegt in `src/bin/threads_probe.rs` und ist gültig.**
/// Am 2026-09-11 stand hier eine Weile, es gebe die Datei nicht mehr;
/// **ich hatte in `runtime/src/bin` gesucht statt hier.** Der Pfad ist
/// relativ zu dieser Kiste, und dort liegt sie. Nachgemessen am selben
/// Tag auf M5 Pro: 18,5 µs bei zwei Fäden, 28,5 bei vier, 56,5 bei
/// acht, 84,5 bei zwölf, also dieselbe Gerade wie damals.
///
/// ⚠️ **Und die Summe ist kein Nebenposten:** Bei 36 Ebenen und sieben
/// Matrizen je Ebene sind es 253 Starts je Token, zusammen 15,7 ms von
/// 68,7 ms. **Ein stehender Fadenpool statt eines Bereichs je Matrix
/// nimmt ein Viertel der Laufzeit weg**, ohne eine Zahl zu ändern. Unterhalb dieser Schwelle frisst
/// der Start den Gewinn: Die 896×896-Matrizen von 0,5B brauchen
/// einkernig 54 µs, und selbst die beste Aufteilung sparte davon nur 12.
const PARALLEL_AB: usize = 1_500_000;

/// Arbeit je Thread, in Multiplikationen.
///
/// **Warum die Threadzahl an der Arbeit hängt und nicht an der
/// Kernzahl.** Der erste Versuch nahm einfach `available_parallelism`,
/// auf der Messmaschine also 15, und brachte bei 0,5B **nichts**: Die
/// 4864×896-Matrix braucht einkernig 289 µs, und 15 Threads kosten
/// allein 107 µs Start. Gemessen an derselben Matrix: vier Threads
/// **2,53×**, acht Threads 2,41×, fünfzehn Threads nur noch 1,72×.
///
/// Bei der größten Matrix des 7B-Modells (18944×3584) ist es umgekehrt:
/// dort bringen 15 Threads **7,40×** gegenüber 2,83× bei vier. Eine
/// feste Zahl ist also für eine der beiden Größen falsch.
const ARBEIT_JE_THREAD: usize = 1_000_000;

/// Was der Nutzer diesem Prozess an Kernen zugesteht; 0 heisst „alles".
///
/// # ⚑ Warum eine Obergrenze hierher gehoert und warum sie gefahrlos ist
///
/// Ein Knoten gibt einen **Teil** seiner Maschine her, nicht die ganze,
/// und ohne diese Grenze nimmt sich der Rechenpfad, was
/// `available_parallelism` meldet. Eine Einstellung, die das nicht
/// begrenzt, ist eine Anzeige und keine Einstellung.
///
/// ⚑ **Und sie aendert kein Ergebnis.** Jede Ausgabezeile ist ein
/// eigenes Skalarprodukt ueber ihre eigene Gewichtszeile und schreibt
/// in ihr eigenes Feld; zwischen den Zeilen gibt es keine gemeinsame
/// Zwischensumme. Threadzahl, Aufteilung und Schwelle sind damit reine
/// Laufzeitentscheidungen, siehe [`zeilen_rechnen`]. Genau deshalb darf
/// ein Nutzer daran drehen, ohne die Bitgleichheit anzutasten, und
/// genau das prueft `dieselbe_antwort_bei_jeder_kernzahl`.
static KERNGRENZE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// **Arbeit je Faden** (Multiplikationen), nach der sich verteilt; `0`
/// heisst [`ARBEIT_JE_THREAD`].
///
/// ⚑ **Fuer einen Aufrufer, der auf die Latenz wartet und dem die CPU sonst
/// gehoert** (der Stromweg, waehrend die Karte rechnet): Ein Experte in vier
/// Bit (1280 x 2560, dann 2560 x 640) verteilte sich mit der Vorgabe auf drei
/// und zwei Faeden und brauchte 190 us. Aendert kein Ergebnis (siehe
/// [`KERNGRENZE`]).
static ARBEIT_JE_FADEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Setzt die Arbeit je Faden; `0` die Vorgabe. Wirkt auf den ganzen Prozess.
pub fn arbeit_je_faden_setzen(n: usize) {
    ARBEIT_JE_FADEN.store(n, std::sync::atomic::Ordering::Relaxed);
}

/// Was gerade gilt.
pub fn arbeit_je_faden() -> usize {
    match ARBEIT_JE_FADEN.load(std::sync::atomic::Ordering::Relaxed) {
        0 => ARBEIT_JE_THREAD,
        n => n,
    }
}

/// Setzt die Obergrenze; `0` gibt die Maschine wieder frei.
///
/// ⚑ **Wirkt auf den ganzen Prozess.** Gedacht ist sie fuer den Aufruf
/// beim Start, aus der Kapazitaetseinstellung des Nutzers.
pub fn kerngrenze_setzen(n: usize) {
    KERNGRENZE.store(n, std::sync::atomic::Ordering::Relaxed);
}

/// Was gerade gilt, nach Beruecksichtigung der Maschine.
pub fn kerngrenze() -> usize {
    max_threads()
}

/// Obergrenze der Threadzahl. Die Maschine wird einmal befragt, die
/// Grenze des Nutzers bei jedem Aufruf gelesen: Ein Atomlesen kostet
/// nichts, und eine zwischengespeicherte Grenze liesse sich nach dem
/// ersten Rechenschritt nicht mehr aendern.
/// **Faeden fuer eine einzelne Eingabe** (Dekodieren, 2026-12-25): hoechstens
/// so viele wie physische Kerne. Eine Zeile mal einer Eingabe haengt an der
/// Speicherbandbreite, und zwei Faeden auf einem Kern teilen sie nur. Gemessen
/// (CPU allein, Ryzen 9 5950X, 16 Kerne, 32 Faeden, vier Bit): 4B 10,69 →
/// 11,26 Token/s, 8B 6,08 → 6,40, mit 8 Faeden wieder 10,66 und 6,02;
/// dieselben Abdruecke. Die Vorbereitung rechnet und nimmt weiter alle.
pub fn kerngrenze_einzeln() -> usize {
    max_threads().min(physische_kerne()).max(1)
}

/// Die physischen Kerne: unter Linux die verschiedenen Geschwisterlisten in
/// `/sys/devices/system/cpu/cpu*/topology`, sonst (und wenn das Lesen
/// scheitert) die logischen.
fn physische_kerne() -> usize {
    use std::sync::OnceLock;
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        let logisch = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let Ok(eintraege) = std::fs::read_dir("/sys/devices/system/cpu") else {
            return logisch;
        };
        let mut geschwister = std::collections::BTreeSet::new();
        for e in eintraege.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.strip_prefix("cpu").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())) {
                if let Ok(s) = std::fs::read_to_string(e.path().join("topology/thread_siblings_list")) {
                    geschwister.insert(s.trim().to_string());
                }
            }
        }
        if geschwister.is_empty() { logisch } else { geschwister.len() }
    })
}

fn max_threads() -> usize {
    use std::sync::OnceLock;
    static N: OnceLock<usize> = OnceLock::new();
    let vorhanden = *N.get_or_init(|| {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
    });
    match KERNGRENZE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => vorhanden,
        n => n.min(vorhanden).max(1),
    }
}

/// Rechnet `zeilen` unabhängige Ausgabewerte, einkernig oder verteilt.
///
/// **Bitgleich per Konstruktion, und das ist keine Redewendung.** Jede
/// Ausgabezeile ist ein eigenes Skalarprodukt über ihre eigene
/// Gewichtszeile und schreibt in ihr eigenes Feld. Zwischen den Zeilen
/// gibt es keine gemeinsame Zwischensumme, also auch keine Reihenfolge,
/// die etwas ändern könnte. Threadzahl, Aufteilung und Schwelle sind
/// damit reine Laufzeitentscheidungen.
///
/// Das ist dieselbe Eigenschaft, aus der das ganze Projekt seine
/// Bitgleichheit zieht, nur eine Ebene höher: Dort ist es die
/// Assoziativität der Ganzzahladdition **innerhalb** einer Zeile, hier
/// die Unabhängigkeit **zwischen** den Zeilen.
/// [`zeilen_rechnen`] fuer andere Module dieser Kiste, etwa den
/// verschmolzenen MLP; dieselbe Aufteilung, dieselbe Zusage.
pub(crate) fn zeilen_verteilt<F>(zeilen: usize, arbeit_je_zeile: usize, f: F) -> Vec<i16>
where
    F: Fn(usize) -> i16 + Sync,
{
    zeilen_rechnen(zeilen, arbeit_je_zeile, f)
}

fn zeilen_rechnen<F>(zeilen: usize, arbeit_je_zeile: usize, f: F) -> Vec<i16>
where
    F: Fn(usize) -> i16 + Sync,
{
    let arbeit = zeilen.saturating_mul(arbeit_je_zeile);
    // 📌 **Die Reihenfolge dieser beiden Zeilen war bis zum 2026-09-08
    // vertauscht**, und `clamp(2, 1)` ist kein milder Fehler, sondern
    // eine Panik: `min > max`. Getroffen haette es jede **einkernige**
    // Maschine bei jeder Matrix ueber der Schwelle, also genau die
    // Geraete, auf die dieses Projekt ausdruecklich setzt. Gefunden hat
    // es die Pruefung zur Kerngrenze, weil sie die Kernzahl auf eins
    // stellen darf; ohne sie waere der Fehler erst auf fremder Hardware
    // aufgefallen.
    //
    // ⚑ **Einmal gelesen, nicht zweimal gefragt.** Die Grenze steht in
    // einer Atomvariablen und kann sich zwischen zwei Aufrufen aendern;
    // ein Wert, der die Verzweigung entscheidet und danach neu gelesen
    // wird, ist genau die Sorte Fenster, die selten und dann schwer
    // auffaellt.
    let kerne = kerngrenze_einzeln();
    if arbeit < PARALLEL_AB || kerne < 2 || zeilen < 2 {
        return (0..zeilen).map(&f).collect();
    }
    let n = (arbeit / arbeit_je_faden()).clamp(2, kerne);

    // 📌 **Hier stand bis zum 2026-09-11 ein `std::thread::scope` je
    // Matrix**, und damit ein neuer Betriebssystemfaden je Aufruf.
    // Gemessen: 253 Bereiche je Token beim 4B-Modell, zusammen 15,7 ms
    // von 68,7, also **23 % reiner Fadenstart**. Der Pool weckt
    // stattdessen geparkte Faeden.
    //
    // ⚑ **An der Aufteilung aendert sich nichts**, und deshalb auch an
    // keiner Zahl: `n` wird weiter aus der Arbeitsmenge gerechnet, und
    // jede Ausgabezeile bleibt ihr eigenes Skalarprodukt.
    crate::fadenpool::rechnen(zeilen, n, f)
}

/// W8A16 Matrix-Vektor-Multiplikation.
///
/// `x` (Aktivierung, int16, Skala `act_frac_bits`), `W` (Gewicht, int8,
/// Per-Channel-Skala je Ausgabe-Zeile `w_shifts[r]`, theta_v 0.7.0);
/// Ausgabe int16 auf `out_frac_bits`.
/// **`W` liegt flach**, Zeile für Zeile hintereinander, `in_features`
/// Elemente je Zeile.
///
/// Bis v0.13.4 nahm dieser Kernel `&[Vec<i8>]`. Die Gewichte liegen im
/// Artefakt und im `QTensor` aber flach; `model.rs` baute deshalb vor
/// **jedem** Aufruf ein `Vec<Vec<i8>>` daraus, mit einer Heap-Allokation
/// und einer Kopie je Ausgabe-Zeile. Bei Qwen2.5-0,5B waren das
/// **358 MB und 304 128 Allokationen je Token**, denn die Umwandlung lief
/// achtmal je Ebene und die Ebenen 24-mal je Token.
///
/// **Die Numerik ändert sich dadurch nicht.** `dot_i8_i16` bekommt
/// dieselben Bytes in derselben Reihenfolge; die Zeile ist jetzt ein
/// Ausschnitt statt einer Kopie. Bitgleichheit gilt hier per Konstruktion,
/// nicht nur laut Messung.
pub fn linear_w8a16(
    x: &[i16],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: u8,
) -> Vec<i16> {
    linear_matrix_als(
        x,
        Gewichtsmatrix::Int8(W),
        in_features,
        w_shifts,
        act_frac_bits,
        out_frac_bits,
        "linear_w8a16",
    )
}

/// [`linear_w8a16`] fuer jede Gewichtsart ([`Gewichtsmatrix`]).
pub fn linear_matrix(
    x: &[i16],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: u8,
) -> Vec<i16> {
    linear_matrix_als(
        x,
        W,
        in_features,
        w_shifts,
        act_frac_bits,
        out_frac_bits,
        "linear_matrix",
    )
}

fn linear_matrix_als(
    x: &[i16],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: u8,
    wer: &str,
) -> Vec<i16> {
    W.form_pruefen(wer, in_features, w_shifts.len());
    let e = W.eingabe(x);
    // Vektorisiert, wenn `cpu-simd` aktiv ist, und über Threads verteilt,
    // wenn die Matrix groß genug ist. Beides bitgleich zur einfachsten
    // Fassung: innerhalb der Zeile, weil die i64-Akkumulation exakt und
    // damit assoziativ ist (`dot.rs`), zwischen den Zeilen, weil sie
    // voneinander unabhängig sind (`zeilen_rechnen`).
    zeilen_rechnen(w_shifts.len(), in_features, |z| {
        let acc = W.zeile_mal(z, in_features, &e);
        let y = rescale_i64(acc, w_shifts[z] + act_frac_bits, out_frac_bits);
        clamp_i16_from_i64(y)
    })
}

/// W8A16 mit Per-Kanal-Ausgangsskala (Fund 20, theta_v 0.11.0).
///
/// Wie `linear_w8a16`, aber `out_frac_bits` ist ein Shift JE
/// AUSGABE-KANAL statt ein einziger fuer den ganzen Vektor. Wird fuer
/// `o_proj` und `down_proj` gebraucht: ihre Ausgabe wird direkt in den
/// Residualstrom addiert, und der trägt seit Fund 20 eine Skala je Kanal
/// (Massive Activations bei Qwen2.5-7B — siehe `rmsnorm.rs`-Modulkopf).
/// `q_proj`/`k_proj`/`v_proj`/`gate_proj`/`up_proj` bleiben bei der
/// Skalar-Funktion, weil ihre Ausgaben NICHT in den Residualstrom
/// zurückfliessen und keine vergleichbaren Ausreisser zeigen.
///
/// Bei identischem Wert in jedem Element von `out_frac_bits` ist das
/// Ergebnis bitgleich zu `linear_w8a16` mit demselben Skalar (siehe
/// `test_linear_w8a16_pc_uniform_matches_scalar`).
/// `W` liegt flach wie bei [`linear_w8a16`], Begründung dort.
pub fn linear_w8a16_pc(
    x: &[i16],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<i16> {
    linear_matrix_pc_als(
        x,
        Gewichtsmatrix::Int8(W),
        in_features,
        w_shifts,
        act_frac_bits,
        out_frac_bits,
        "linear_w8a16_pc",
    )
}

/// [`linear_w8a16_pc`] fuer jede Gewichtsart ([`Gewichtsmatrix`]).
pub fn linear_matrix_pc(
    x: &[i16],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<i16> {
    linear_matrix_pc_als(
        x,
        W,
        in_features,
        w_shifts,
        act_frac_bits,
        out_frac_bits,
        "linear_matrix_pc",
    )
}

fn linear_matrix_pc_als(
    x: &[i16],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
    wer: &str,
) -> Vec<i16> {
    W.form_pruefen(wer, in_features, w_shifts.len());
    assert_eq!(
        w_shifts.len(),
        out_frac_bits.len(),
        "{wer}: eine Ausgangsskala je Kanal (Fund 20)"
    );
    let e = W.eingabe(x);
    zeilen_rechnen(w_shifts.len(), in_features, |z| {
        let acc = W.zeile_mal(z, in_features, &e);
        let y = rescale_i64(acc, w_shifts[z] + act_frac_bits, out_frac_bits[z]);
        clamp_i16_from_i64(y)
    })
}

/// Addiert einen quantisierten Bias auf eine int16-Aktivierungsausgabe.
///
/// Der Bias liegt als **int16** mit Per-Element-Skalen vor
/// (`bias_shifts[i]`). Bis theta_v 0.12.0 war es int8 — das saettigte
/// still bei Betraegen ueber 127 und verfaelschte bei Qwen2.5-7B die
/// Attention ab Ebene 0 (Fund 23, k_proj.bias erreicht 414)
/// und wird elementweise mit `rescale` auf die Ziel-Skala
/// (`out_frac_bits`) gebracht — arithmetischer Rechtsshift mit
/// Round-to-nearest-even, danach i64-Addition mit Clamping auf i16. Reine
/// Ganzzahlarithmetik, deterministisch über alle Backends (Whitepaper
/// Kap. 6.2; Qwen2.5 besitzt Biases an q/k/v_proj).
pub fn add_bias_i16(out: &mut [i16], bias: &[i16], bias_shifts: &[u8], out_frac_bits: u8) {
    assert_eq!(
        out.len(),
        bias.len(),
        "add_bias_i16: Ausgabe ({} Elemente) und Bias ({} Elemente) muessen dieselbe Laenge haben",
        out.len(),
        bias.len()
    );
    assert_eq!(
        bias.len(),
        bias_shifts.len(),
        "add_bias_i16: eine Skala je Bias-Element"
    );
    for ((o, b), &b_shift) in out.iter_mut().zip(bias.iter()).zip(bias_shifts.iter()) {
        let bias_rescaled = rescale(*b as i32, b_shift, out_frac_bits);
        *o = clamp_i16_from_i64((*o as i64) + (bias_rescaled as i64));
    }
}

#[cfg(test)]
mod stapeltests {
    use super::*;

    fn zufall(n: usize, saat: u64) -> Vec<i16> {
        let mut x = saat | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % 4096) as i16 - 2048
            })
            .collect()
    }

    /// **Gebuendelt ist bitgleich zu einzeln.**
    ///
    /// 📌 **Die Gegenprobe zur ganzen Buendelung.** Sie ist per
    /// Konstruktion gegeben, weil jedes Ausgabeelement aus demselben
    /// Skalarprodukt entsteht; **eine Zusage per Konstruktion, die
    /// niemand nachrechnet, ist trotzdem nur eine Zusage.**
    #[test]
    fn gebuendelt_ist_dasselbe() {
        for (zeilen, spalten) in [(1usize, 4usize), (3, 8), (17, 33), (64, 128), (2, 2049)] {
            let w: Vec<i8> = zufall(zeilen * spalten, 7)
                .into_iter()
                .map(|v| (v % 127) as i8)
                .collect();
            let shifts: Vec<u8> = (0..zeilen).map(|z| 4 + (z % 3) as u8).collect();
            let out_pc: Vec<u8> = (0..zeilen).map(|z| 5 + (z % 4) as u8).collect();
            for b in [1usize, 2, 5, 16] {
                let eingaben: Vec<Vec<i16>> =
                    (0..b).map(|i| zufall(spalten, 11 + i as u64)).collect();
                let scheiben: Vec<&[i16]> = eingaben.iter().map(|v| v.as_slice()).collect();

                let gebuendelt = linear_w8a16_stapel(&scheiben, &w, spalten, &shifts, 6, 5);
                for (i, x) in eingaben.iter().enumerate() {
                    let einzeln = linear_w8a16(x, &w, spalten, &shifts, 6, 5);
                    assert_eq!(gebuendelt[i], einzeln, "{zeilen}x{spalten}, b={b}, i={i}");
                }

                let gb_pc = linear_w8a16_pc_stapel(&scheiben, &w, spalten, &shifts, 6, &out_pc);
                for (i, x) in eingaben.iter().enumerate() {
                    let einzeln = linear_w8a16_pc(x, &w, spalten, &shifts, 6, &out_pc);
                    assert_eq!(gb_pc[i], einzeln, "pc {zeilen}x{spalten}, b={b}, i={i}");
                }
            }
        }
    }

    /// **Ein Buendel vieler Matrizen ist bitgleich zu den Matrizen
    /// einzeln, mit gemischten Formen, Eingaben und Skalenarten.**
    ///
    /// 📌 **Die Gegenprobe zu Fund 332.** Auch sie gilt per
    /// Konstruktion, und auch hier ist eine Zusage, die niemand
    /// nachrechnet, nur eine Zusage. Geprueft wird ausdruecklich mit
    /// **verschiedenen** Zeilenzahlen je Teil, denn genau dort greift
    /// die Bereichshalbierung ueber die Grenzen.
    #[test]
    fn ein_buendel_ist_dasselbe_wie_einzeln() {
        let formen = [(1usize, 4usize), (3, 8), (17, 33), (64, 128), (2, 2049)];
        let gewichte: Vec<Vec<i8>> = formen
            .iter()
            .enumerate()
            .map(|(i, (z, sp))| {
                zufall(z * sp, 7 + i as u64)
                    .into_iter()
                    .map(|v| (v % 127) as i8)
                    .collect()
            })
            .collect();
        let eingaben: Vec<Vec<i16>> = formen
            .iter()
            .enumerate()
            .map(|(i, (_, sp))| zufall(*sp, 101 + i as u64))
            .collect();
        let shifts: Vec<Vec<u8>> = formen
            .iter()
            .map(|(z, _)| (0..*z).map(|r| 4 + (r % 3) as u8).collect())
            .collect();
        let je_zeile: Vec<Vec<u8>> = formen
            .iter()
            .map(|(z, _)| (0..*z).map(|r| 5 + (r % 4) as u8).collect())
            .collect();

        // Ein Buendel, in dem sich beide Skalenarten abwechseln.
        let teile: Vec<Buendelteil<'_>> = formen
            .iter()
            .enumerate()
            .map(|(i, (_, sp))| Buendelteil {
                w: (&gewichte[i]).into(),
                x: &eingaben[i],
                in_features: *sp,
                w_shifts: &shifts[i],
                act_frac_bits: 6,
                aus: if i % 2 == 0 {
                    Ausgangsskala::Eine(5)
                } else {
                    Ausgangsskala::JeZeile(&je_zeile[i])
                },
                karte: None,
            })
            .collect();

        let gebuendelt = linear_w8a16_buendel(&teile);

        let mut anfang = 0usize;
        for (i, (z, sp)) in formen.iter().enumerate() {
            let einzeln = if i % 2 == 0 {
                linear_w8a16(&eingaben[i], &gewichte[i], *sp, &shifts[i], 6, 5)
            } else {
                linear_w8a16_pc(&eingaben[i], &gewichte[i], *sp, &shifts[i], 6, &je_zeile[i])
            };
            assert_eq!(
                &gebuendelt[anfang..anfang + z],
                einzeln.as_slice(),
                "Teil {i} ({z}x{sp}) weicht ab"
            );
            anfang += z;
        }
        assert_eq!(
            anfang,
            gebuendelt.len(),
            "das Buendel ist laenger als seine Teile"
        );
    }

    /// **Viele Stapel sind dasselbe wie jeder Stapel einzeln**, mit
    /// verschiedenen Formen, Eingabezahlen (auch null) und beiden
    /// Skalenarten.
    #[test]
    fn viele_stapel_sind_dasselbe_wie_einzeln() {
        // Auch mehr Eingaben als eine Kachel und mehr Zeilen als ein Block
        // der CPU-Fassung (32).
        let formen = [
            (3usize, 8usize, 5usize),
            (17, 33, 0),
            (64, 128, 2),
            (2, 2049, 7),
            (1, 4, 1),
            (70, 130, 40),
            (33, 64, 9),
        ];
        let gewichte: Vec<Vec<i8>> = formen
            .iter()
            .enumerate()
            .map(|(i, (z, sp, _))| {
                zufall(z * sp, 3 + i as u64)
                    .into_iter()
                    .map(|v| (v % 127) as i8)
                    .collect()
            })
            .collect();
        let eingaben: Vec<Vec<Vec<i16>>> = formen
            .iter()
            .enumerate()
            .map(|(i, (_, sp, b))| {
                (0..*b)
                    .map(|j| zufall(*sp, 50 + (i * 10 + j) as u64))
                    .collect()
            })
            .collect();
        let scheiben: Vec<Vec<&[i16]>> = eingaben
            .iter()
            .map(|e| e.iter().map(|v| v.as_slice()).collect())
            .collect();
        let shifts: Vec<Vec<u8>> = formen
            .iter()
            .map(|(z, _, _)| (0..*z).map(|r| 3 + (r % 4) as u8).collect())
            .collect();
        let je_zeile: Vec<Vec<u8>> = formen
            .iter()
            .map(|(z, _, _)| (0..*z).map(|r| 4 + (r % 3) as u8).collect())
            .collect();
        let auftraege: Vec<Stapelauftrag<'_>> = formen
            .iter()
            .enumerate()
            .map(|(i, (_, sp, _))| Stapelauftrag {
                xs: &scheiben[i],
                w: Gewichtsmatrix::from(&gewichte[i]),
                in_features: *sp,
                w_shifts: &shifts[i],
                act_frac_bits: 7,
                aus: if i % 2 == 0 {
                    Ausgangsskala::Eine(6)
                } else {
                    Ausgangsskala::JeZeile(&je_zeile[i])
                },
            })
            .collect();
        let viele = linear_w8a16_stapel_viele(&auftraege);
        let cpu = linear_w8a16_stapel_viele_cpu(&auftraege);
        for (i, (_, sp, b)) in formen.iter().enumerate() {
            let einzeln = if i % 2 == 0 {
                linear_w8a16_stapel(&scheiben[i], &gewichte[i], *sp, &shifts[i], 7, 6)
            } else {
                linear_w8a16_pc_stapel(&scheiben[i], &gewichte[i], *sp, &shifts[i], 7, &je_zeile[i])
            };
            assert_eq!(viele[i].len(), *b);
            assert_eq!(viele[i], einzeln, "Auftrag {i}");
            assert_eq!(cpu[i], einzeln, "Auftrag {i} auf der CPU");
        }
    }

    /// **Ein leeres Buendel ist leer und kein Absturz.**
    #[test]
    fn ein_leeres_buendel_gibt_nichts() {
        assert!(linear_w8a16_buendel(&[]).is_empty());
    }

    /// **Eine leere Bündelung ist leer und kein Absturz.**
    #[test]
    fn ohne_eingabe_gibt_es_nichts() {
        let w = vec![1i8; 8];
        let shifts = vec![4u8; 2];
        assert!(linear_w8a16_stapel(&[], &w, 4, &shifts, 6, 5).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **W8A8 auf der CPU ist die Formel**, nachgerechnet ohne die Weiche
    /// und ohne Faeden, auch an den Raendern beider Seiten (-128, 127).
    #[test]
    fn w8a8_auf_der_cpu_ist_die_formel() {
        let (zeilen, spalten, stapel) = (37usize, 4_100usize, 5usize);
        let mut s = 0x1234_5678u64;
        let mut zufall = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let w: Vec<i8> = (0..zeilen * spalten)
            .map(|i| if i % 11 == 0 { -128 } else { zufall() as i8 })
            .collect();
        let eingaben: Vec<Vec<i8>> = (0..stapel)
            .map(|b| {
                (0..spalten)
                    .map(|i| {
                        if b == 0 {
                            -128
                        } else if i % 7 == 0 {
                            127
                        } else {
                            zufall() as i8
                        }
                    })
                    .collect()
            })
            .collect();
        let xs: Vec<&[i8]> = eingaben.iter().map(|e| e.as_slice()).collect();
        let w_shifts: Vec<u8> = (0..zeilen).map(|z| (z % 9) as u8).collect();
        let ziele: Vec<u8> = (0..zeilen).map(|z| (z % 13) as u8).collect();
        let act = 7u8;
        let aus = linear_w8a8_pc_stapel_cpu(&xs, &w, spalten, &w_shifts, act, &ziele);
        for (b, x) in eingaben.iter().enumerate() {
            for z in 0..zeilen {
                let acc: i64 = (0..spalten)
                    .map(|i| i64::from(w[z * spalten + i]) * i64::from(x[i]))
                    .sum();
                let erwartet = clamp_i16_from_i64(rescale_i64(acc, w_shifts[z] + act, ziele[z]));
                assert_eq!(aus[b][z], erwartet, "Eingabe {b}, Zeile {z}");
            }
        }
        // Gegenprobe: dieselbe Rechnung mit int16-Eingaben (W8A16) liefert
        // fuer dieselben Werte dieselbe Zahl.
        let breit: Vec<Vec<i16>> = eingaben
            .iter()
            .map(|e| e.iter().map(|v| i16::from(*v)).collect())
            .collect();
        let xs16: Vec<&[i16]> = breit.iter().map(|e| e.as_slice()).collect();
        assert_eq!(
            linear_w8a16_pc_stapel(&xs16, &w, spalten, &w_shifts, act, &ziele),
            aus
        );
    }

    #[test]
    fn test_linear_w8a16_identity() {
        // x = [1.0, -1.0] bei frac 6 = [64, -64]; Identitaets-Matrix mit
        // Per-Channel-Shift 7 (127 ~ 1.0): Ergebnis ~ [64, -64] bei frac 6.
        let x = vec![64i16, -64];
        let W: Vec<i8> = vec![127, 0, 0, 127];
        let in_features = 2;
        let out = linear_w8a16(&x, &W, in_features, &[7, 7], 6, 6);
        // 127/128 = 0.992 -> 64 * 127 >> 7 = 63 (RNE: 63.5 -> 64? 64*127=8128,
        // >>7 = 63 Rest 64 = half -> quotient 63 ungerade -> +1 = 64).
        assert_eq!(out, vec![64, -64]);
    }

    #[test]
    fn test_linear_w8a16_per_channel_shifts() {
        // Zeile 0 mit Shift 7 (~1.0), Zeile 1 mit Shift 6 (~2.0):
        // dieselben Gewichte, aber Zeile 1 verdoppelt das Ergebnis.
        let x = vec![64i16];
        let W: Vec<i8> = vec![64, 64];
        let in_features = 1;
        let out = linear_w8a16(&x, &W, in_features, &[7, 6], 6, 6);
        // Zeile 0: 64*64 = 4096, rescale(4096, 13, 6) = 4096>>7 = 32
        // Zeile 1: 64*64 = 4096, rescale(4096, 12, 6) = 4096>>6 = 64
        assert_eq!(out, vec![32, 64]);
    }

    #[test]
    fn test_linear_w8a16_large_accumulator() {
        // Akkumulator jenseits von i32: 896 Kanaele, alle w=127, x=32767
        // -> acc = 896 * 127 * 32767 ≈ 3.7e9 > i32::MAX. Muss in i64
        // akkumulieren und korrekt reskalieren.
        let n = 896usize;
        let x = vec![32767i16; n];
        let W: Vec<i8> = vec![127i8; n];
        let in_features = n;
        // in_frac = 5 + 7 = 12, out_frac 3: acc >> 9.
        let out = linear_w8a16(&x, &W, in_features, &[7], 5, 3);
        let expected = 32767;
        assert_eq!(out[0], expected as i16);
    }

    #[test]
    fn test_linear_w8a16_pc_uniform_matches_scalar() {
        // Fund 20: dasselbe out_frac_bits in jedem Kanal muss bitgleich
        // zur Skalar-Funktion sein - Voraussetzung dafuer, dass bestehende
        // Aufrufer (q/k/v/gate/up_proj) unangetastet bleiben duerfen.
        let x = vec![100i16, -50, 25];
        let W: Vec<i8> = vec![64, -32, 16, 10, 20, -30];
        let in_features = 3;
        let w_shifts = vec![6u8, 5];
        let skalar = linear_w8a16(&x, &W, in_features, &w_shifts, 4, 6);
        let per_kanal = linear_w8a16_pc(&x, &W, in_features, &w_shifts, 4, &[6, 6]);
        assert_eq!(skalar, per_kanal);
    }

    #[test]
    fn test_linear_w8a16_pc_different_targets_per_channel() {
        // Zwei Ausgabezeilen mit identischen Rohwerten, aber
        // unterschiedlicher Zielskala je Kanal (das ist der eigentliche
        // Zweck: o_proj/down_proj muessen auf die per-Kanal kalibrierte
        // Residualskala zielen koennen, nicht nur auf eine gemeinsame).
        let x = vec![100i16, 100];
        let W: Vec<i8> = vec![64, 64, 64, 64]; // identische Zeilen
        let in_features = 2;
        let w_shifts = vec![6u8, 6];
        let out = linear_w8a16_pc(&x, &W, in_features, &w_shifts, 0, &[6, 3]);
        // acc = 64*100 + 64*100 = 12800 fuer beide Zeilen.
        // Zeile 0: rescale(12800, 6, 6) = 12800 (kein Shift).
        // Zeile 1: rescale(12800, 6, 3) = 12800 >> 3 = 1600.
        assert_eq!(out[0], 12800);
        assert_eq!(out[1], 1600);
    }

    #[test]
    fn test_add_bias_i16_rescale_left_shift() {
        // bias_shift (2) < out_frac (4): Linksverschiebung, exakt.
        let mut out = vec![10i16, -10];
        add_bias_i16(&mut out, &[1i16, 1], &[2, 2], 4);
        assert_eq!(out, vec![14, -6]);
    }

    #[test]
    fn test_add_bias_i16_rescale_right_shift_rounds_rne() {
        // bias_shift (3) > out_frac (1): Rechtsshift um 2 mit RNE-Rundung.
        let mut out = vec![0i16, 0];
        add_bias_i16(&mut out, &[3i16, -3], &[3, 3], 1);
        assert_eq!(out, vec![1, -1]);
    }

    #[test]
    fn test_add_bias_i16_per_element_shifts() {
        // Unterschiedliche Shifts je Element (theta_v 0.7.0):
        // Bias 4 mit Shift 1 (= 2.0), Bias 4 mit Shift 0 (= 4.0).
        let mut out = vec![0i16, 0];
        add_bias_i16(&mut out, &[4i16, 4], &[1, 0], 0);
        assert_eq!(out, vec![2, 4]);
    }

    #[test]
    fn test_add_bias_i16_clamping() {
        let mut out = vec![32766i16, -32767, 0];
        add_bias_i16(&mut out, &[4i16, -4, 0], &[1, 1, 1], 0); // +2 bzw. -2
        assert_eq!(out, vec![32767, -32768, 0]); // Saettigung an beiden Grenzen
    }

    #[test]
    #[should_panic(expected = "dieselbe Laenge")]
    fn test_add_bias_i16_length_mismatch_panics() {
        let mut out = vec![0i16; 3];
        add_bias_i16(&mut out, &[1i16, 1], &[0, 0], 0);
    }
}

#[cfg(test)]
mod kerngrenze_probe {
    use super::*;

    /// ⚑ **Die Eigenschaft, auf der die Kerngrenze ruht.**
    ///
    /// Ein Nutzer darf an der Kernzahl drehen, weil sie kein Ergebnis
    /// aendert: Jede Ausgabezeile ist ein eigenes Skalarprodukt ueber
    /// ihre eigene Gewichtszeile, zwischen den Zeilen gibt es keine
    /// gemeinsame Zwischensumme. **Wer diese Zusicherung gibt, prueft
    /// sie**, sonst ist sie eine Behauptung im Kommentar.
    ///
    /// Die Matrix ist absichtlich gross genug, um ueber `PARALLEL_AB`
    /// zu liegen; darunter liefe der einkernige Zweig und die Pruefung
    /// vergliche viermal dasselbe.
    ///
    /// ⚑ **Zur Nebenlaeufigkeit:** `KERNGRENZE` gilt fuer den ganzen
    /// Prozess, und andere Pruefungen laufen daneben. Sie sehen
    /// zeitweise eine andere Fadenzahl und bekommen **dasselbe
    /// Ergebnis**, denn genau das steht hier zur Pruefung.
    #[test]
    fn dieselbe_antwort_bei_jeder_kernzahl() {
        // ⚑ Ueber `PARALLEL_AB`, sonst laeuft der einkernige Zweig
        // und die Pruefung vergliche viermal dasselbe.
        let zeilen = 2048;
        let ein = 1024;
        assert!(
            zeilen * ein > PARALLEL_AB,
            "die Matrix loest den verteilten Zweig nicht aus"
        );

        let x: Vec<i16> = (0..ein).map(|i| ((i * 37) % 401) as i16 - 200).collect();
        let w: Vec<i8> = (0..zeilen * ein).map(|i| ((i * 31) % 255) as i8).collect();
        let shifts: Vec<u8> = (0..zeilen).map(|i| (i % 4) as u8 + 6).collect();

        let rechnen = || linear_w8a16(&x, &w, ein, &shifts, 12, 12);

        kerngrenze_setzen(1);
        let einkernig = rechnen();
        assert_eq!(max_threads(), 1, "die Grenze greift nicht");

        for n in [2usize, 3, 8, 64] {
            kerngrenze_setzen(n);
            assert_eq!(
                rechnen(),
                einkernig,
                "bei {n} Kernen kam etwas anderes heraus"
            );
        }

        kerngrenze_setzen(0);
        assert_eq!(rechnen(), einkernig, "ohne Grenze kam etwas anderes heraus");
    }

    /// Eine Grenze ueber der Maschine hebt die Maschine nicht an, und
    /// eine Grenze von null gibt sie wieder frei.
    #[test]
    fn die_grenze_bleibt_zwischen_eins_und_der_maschine() {
        let vorhanden = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        kerngrenze_setzen(100_000);
        assert_eq!(max_threads(), vorhanden, "die Grenze hat Kerne erfunden");
        kerngrenze_setzen(0);
        assert_eq!(max_threads(), vorhanden);
    }
}

/// Wie die Ausgangsskala eines Buendelteils aussieht.
///
/// ⚑ **Ein Aufzaehlungstyp und nicht zwei Funktionen.** Ein Buendel
/// mischt Teile mit skalarer und mit kanalweiser Skala (gate und up
/// haben eine, down hat eine je Kanal), und zwei getrennte Wege haetten
/// genau diesen Fall nicht.
#[derive(Clone, Copy)]
pub enum Ausgangsskala<'a> {
    /// Eine Skala fuer alle Zeilen, wie bei [`linear_w8a16`].
    Eine(u8),
    /// Eine Skala je Zeile, wie bei [`linear_w8a16_pc`] (Fund 20).
    JeZeile(&'a [u8]),
}

/// Eine Matrix in einem Buendel: Gewichte, Eingabe und Skalen.
pub struct Buendelteil<'a> {
    /// int8 flach, Zeile fuer Zeile, oder ternaer ([`Gewichtsmatrix`]).
    pub w: Gewichtsmatrix<'a>,
    /// Die Eingabe **dieses** Teils. Teile eines Buendels duerfen
    /// verschiedene Eingaben haben; die down-Projektionen eines
    /// Expertengemischs tun es.
    pub x: &'a [i16],
    pub in_features: usize,
    pub w_shifts: &'a [u8],
    pub act_frac_bits: u8,
    pub aus: Ausgangsskala<'a>,
    /// ⚑ **Dieselbe Matrix dauerhaft auf einer Karte**, falls der Besitzer
    /// sie dort angelegt hat (12.99i, Stufe 2a). Dann rechnet die Karte
    /// diesen Teil, mit derselben Zeilenformel; `None` heisst CPU.
    pub karte: Option<&'a crate::ressourcen::beschleunigt::Dauermatrix>,
}

impl Buendelteil<'_> {
    fn zeilen(&self) -> usize {
        self.w_shifts.len()
    }
}

/// **Viele Matrizen in einer Runde.**
///
/// # 📌 Fund 332 (2026-09-11): eine Poolrunde kostet mehr als die Matrix
///
/// Ein Expertengemisch rechnet je Ebene **vierundzwanzig** kleine
/// Matrizen (acht Experten mal gate, up, down), je Token also
/// **1 152**. Jede war bisher eine eigene Runde im Fadenpool, und eine
/// Runde ist nicht billig: Sie weckt Faeden ueber eine
/// Bedingungsvariable und wartet auf deren Meldung.
///
/// ⚑ **Und sie bekamen dabei nur zwei Faeden.** Eine Expertenmatrix von
/// Qwen3-30B-A3B ist `768 x 2048 = 1 572 864` Multiplikationen, also
/// knapp ueber [`PARALLEL_AB`] und knapp unter dem Zweifachen von
/// [`ARBEIT_JE_THREAD`]: `n = clamp(1, 2, kerne) = 2`. **Zehn von
/// zwoelf Kernen standen still**, waehrend der Aufrufer auf zwei
/// wartete.
///
/// Gemessen mit `kernels/src/bin/rundenprobe.rs`, dieselben 884 736
/// Zeilen ueber denselben Gewichten, alles im Speicher:
///
/// | | Zeit je Token | je Zeile |
/// |---|---|---|
/// | 1 152 Runden zu zwei Faeden | 93,45 ms | 105,63 ns |
/// | 72 Runden zu zwoelf Faeden | **19,12 ms** | 21,61 ns |
///
/// **Die Rechnung ist ein Siebtel der Zeit gewesen.** Der Rest war
/// Wecken, Warten und brachliegende Kerne.
///
/// ⚑ **Und es aendert keine Zahl.** Jede Ausgabezeile bleibt ihr
/// eigenes Skalarprodukt ueber ihre eigene Gewichtszeile; geaendert ist
/// allein, welcher Faden welche Zeile nimmt. Das ist dieselbe
/// Eigenschaft, auf der [`zeilen_rechnen`] ruht, nur ueber
/// Matrixgrenzen hinweg. Geprueft wird sie trotzdem, siehe
/// `ein_buendel_ist_dasselbe_wie_einzeln`.
///
/// Zurueck kommen die Ergebnisse **hintereinander in einem Feld**:
/// `teile[i]` beginnt bei der Summe der Zeilenzahlen davor. Wer sie
/// getrennt braucht, schneidet; eine Zerlegung in `Vec<Vec<i16>>` waere
/// eine Allokation je Teil, und genau die zu sparen ist der Zweck.
pub fn linear_w8a16_buendel(teile: &[Buendelteil<'_>]) -> Vec<i16> {
    if teile.iter().all(|t| t.karte.is_none()) {
        return buendel_auf_der_cpu(teile);
    }
    // ⚑ **Die Teile mit Dauermatrix auf den Karten** (12.99i, Stufe 2a), je
    //   Karte gesammelt mit einem Abgleich; der Abstand je Zeile ist derselbe
    //   wie unten in `rescale_i64`. Scheitert eine Karte, rechnet die CPU.
    let mit_karte: Vec<usize> = (0..teile.len())
        .filter(|&i| teile[i].karte.is_some())
        .collect();
    let auftraege: Option<Vec<crate::ressourcen::beschleunigt::Dauerauftrag<'_>>> = mit_karte
        .iter()
        .map(|&i| {
            let t = &teile[i];
            let abstaende: Option<Vec<i8>> = (0..t.zeilen())
                .map(|z| {
                    let ziel = match t.aus {
                        Ausgangsskala::Eine(f) => f,
                        Ausgangsskala::JeZeile(f) => f[z],
                    };
                    i8::try_from(t.w_shifts[z] as i16 + t.act_frac_bits as i16 - ziel as i16).ok()
                })
                .collect();
            Some(crate::ressourcen::beschleunigt::Dauerauftrag {
                matrix: t.karte?,
                x: t.x,
                abstaende: abstaende?,
            })
        })
        .collect();
    let rest: Vec<Buendelteil<'_>> = teile
        .iter()
        .filter(|t| t.karte.is_none())
        .map(|t| Buendelteil {
            w: t.w,
            x: t.x,
            in_features: t.in_features,
            w_shifts: t.w_shifts,
            act_frac_bits: t.act_frac_bits,
            aus: t.aus,
            karte: None,
        })
        .collect();
    // ⚑ **Karte und CPU zugleich** (Ressourcenverteiler, 2026-12-14): Liegen
    //   nicht alle Teile auf einer Karte, rechnet die Karte in einem eigenen
    //   Faden (er wartet fast nur), waehrend die CPU ihren Rest rechnet.
    //   Vorher wartete die CPU auf die Karte. Zusammengesetzt wird wie
    //   bisher in der Reihenfolge der Teile; jede Zeile bleibt ihr eigenes
    //   Skalarprodukt, also dieselben Zahlen.
    let (von_karte, cpu) = if rest.is_empty() {
        (
            auftraege.map(|a| crate::ressourcen::beschleunigt::dauer_rechnen(&a)),
            Vec::new(),
        )
    } else {
        std::thread::scope(|s| {
            let karte = s.spawn(|| auftraege.map(|a| crate::ressourcen::beschleunigt::dauer_rechnen(&a)));
            let cpu = buendel_auf_der_cpu(&rest);
            (karte.join().unwrap_or(None), cpu)
        })
    };
    let von_karte = match von_karte {
        Some(Ok(v)) => v,
        Some(Err(e)) => {
            eprintln!("⚠️ Grafikkarte: ein Buendel rechnet auf der CPU: {e}");
            return buendel_auf_der_cpu(teile);
        }
        None => return buendel_auf_der_cpu(teile),
    };
    let (mut karte_iter, mut cpu_rest) = (von_karte.into_iter(), cpu.as_slice());
    let mut aus = Vec::with_capacity(teile.iter().map(|t| t.zeilen()).sum());
    for t in teile {
        if t.karte.is_some() {
            aus.extend(karte_iter.next().expect("eine Ausgabe je Teil mit Karte"));
        } else {
            let (vorne, hinten) = cpu_rest.split_at(t.zeilen());
            aus.extend_from_slice(vorne);
            cpu_rest = hinten;
        }
    }
    aus
}

/// [`linear_w8a16_buendel`] ganz auf der CPU.
fn buendel_auf_der_cpu(teile: &[Buendelteil<'_>]) -> Vec<i16> {
    if teile.is_empty() {
        return Vec::new();
    }
    for t in teile {
        t.w.form_pruefen("linear_w8a16_buendel", t.in_features, t.zeilen());
        if let Ausgangsskala::JeZeile(f) = t.aus {
            assert_eq!(
                f.len(),
                t.zeilen(),
                "linear_w8a16_buendel: eine Ausgangsskala je Kanal (Fund 20)"
            );
        }
    }

    // ⚑ **Die Grenzen einmal, nicht je Zeile.** `grenzen[i]` ist die
    // erste Zeile von Teil `i`; die Suche darin ist eine
    // Bereichshalbierung ueber hoechstens ein paar Dutzend Eintraege
    // und verschwindet neben den 2 048 Multiplikationen einer Zeile.
    let mut grenzen: Vec<usize> = Vec::with_capacity(teile.len() + 1);
    let mut summe = 0usize;
    let mut arbeit = 0usize;
    grenzen.push(0);
    for t in teile {
        summe += t.zeilen();
        arbeit += t.zeilen().saturating_mul(t.in_features);
        grenzen.push(summe);
    }
    if summe == 0 {
        return Vec::new();
    }

    let eingaben: Vec<Eingabe<'_>> = teile.iter().map(|t| t.w.eingabe(t.x)).collect();
    zeilen_rechnen(summe, arbeit / summe, |z| {
        // `partition_point` liefert die Zahl der Grenzen bis
        // einschliesslich `z`; minus eins ist der Teil, in dem `z` liegt.
        let i = grenzen.partition_point(|g| *g <= z) - 1;
        let t = &teile[i];
        let lokal = z - grenzen[i];
        let acc = t.w.zeile_mal(lokal, t.in_features, &eingaben[i]);
        let ziel = match t.aus {
            Ausgangsskala::Eine(f) => f,
            Ausgangsskala::JeZeile(f) => f[lokal],
        };
        clamp_i16_from_i64(rescale_i64(acc, t.w_shifts[lokal] + t.act_frac_bits, ziel))
    })
}

/// Ein Stapel in [`linear_w8a16_stapel_viele`]: viele Eingaben auf
/// denselben Gewichten.
pub struct Stapelauftrag<'a> {
    pub xs: &'a [&'a [i16]],
    /// Flach, Zeile fuer Zeile, int8 oder ternaer ([`Gewichtsmatrix`]).
    pub w: Gewichtsmatrix<'a>,
    pub in_features: usize,
    pub w_shifts: &'a [u8],
    pub act_frac_bits: u8,
    pub aus: Ausgangsskala<'a>,
}

/// **Viele Stapel zugleich**, je Auftrag ein Ergebnis wie
/// [`linear_w8a16_stapel`]: `aus[auftrag][eingabe][zeile]`.
///
/// # ⚑ Warum es das gibt (2026-09-14)
///
/// Die Vorbereitung einer Gemischebene gruppiert ihre Token je Experte und
/// rechnet dann bis zu 384 Expertenmatrizen, jede fuer ihre Token. **Einzeln
/// kostete jede davon auf der GPU einen Befehlspuffer** (0,2 bis 0,3 ms fest)
/// **und auf der CPU eine Poolrunde.** Hier rechnen alle in einem
/// Befehlspuffer, oder auf der CPU in einer Runde ueber
/// [`linear_w8a16_buendel`].
///
/// ⚑ **Jedes Ausgabeelement bleibt dasselbe Skalarprodukt**, auf beiden
/// Wegen; geprueft in `viele_stapel_sind_dasselbe_wie_einzeln`.
pub fn linear_w8a16_stapel_viele(auftraege: &[Stapelauftrag<'_>]) -> Vec<Vec<Vec<i16>>> {
    for a in auftraege {
        a.w.form_pruefen("linear_stapel_viele", a.in_features, a.w_shifts.len());
        if let Ausgangsskala::JeZeile(f) = a.aus {
            assert_eq!(
                f.len(),
                a.w_shifts.len(),
                "linear_stapel_viele: eine Ausgangsskala je Kanal (Fund 20)"
            );
        }
    }
    if auftraege.iter().all(|a| a.xs.is_empty()) {
        return auftraege.iter().map(|_| Vec::new()).collect();
    }
    // ⚑ **Wo gerechnet wird, entscheidet `crate::ressourcen`**: Metal,
    //   dann die Steckkarten, sonst die CPU, mit derselben Zahl.
    if let Some(aus) = crate::ressourcen::stapel_viele(auftraege) {
        return aus;
    }
    linear_w8a16_stapel_viele_cpu(auftraege)
}

/// Wie [`linear_w8a16_stapel_viele`], **immer auf der CPU**: ein Buendel
/// ueber alle Paare aus Auftrag und Eingabe, also eine Poolrunde.
///
/// 📌 **Gemessen und verworfen (2026-11-18): die Zeile je Auftrag fuer alle
/// seine Eingaben.** Naheliegend ist, jede Expertenzeile einmal fuer alle
/// Token des Experten zu laden, wie [`stapel_cpu`] es fuer eine Matrix tut
/// (Einheiten aus Auftrag und 32 Zeilen, je Zeile
/// [`Gewichtsmatrix::zeile_mal_viele`] in Kacheln). Dieselben Digests, aber
/// langsamer: beim 35B in vier Bit 53 bis 55 gegen 56 bis 58 Token je
/// Sekunde in der Vorbereitung, beim 30B in int8 54 gegen 61 (385 Token,
/// `cpu-simd`, je zwei Laeufe). Eine Expertenmatrix ist klein (vier Bit:
/// rund 0,5 MB) und bleibt ohnehin im zweiten Zwischenspeicher; gewonnen
/// wird am Laden wenig, verloren an der groberen Verteilung auf die Kerne.
pub fn linear_w8a16_stapel_viele_cpu(auftraege: &[Stapelauftrag<'_>]) -> Vec<Vec<Vec<i16>>> {
    let teile: Vec<Buendelteil<'_>> = auftraege
        .iter()
        .flat_map(|a| {
            a.xs.iter().map(move |x| Buendelteil {
                w: a.w,
                x,
                in_features: a.in_features,
                w_shifts: a.w_shifts,
                act_frac_bits: a.act_frac_bits,
                aus: a.aus,
                karte: None,
            })
        })
        .collect();
    let flach = linear_w8a16_buendel(&teile);
    let mut anfang = 0usize;
    auftraege
        .iter()
        .map(|a| {
            let zeilen = a.w_shifts.len();
            a.xs.iter()
                .map(|_| {
                    let teil = flach[anfang..anfang + zeilen].to_vec();
                    anfang += zeilen;
                    teil
                })
                .collect()
        })
        .collect()
}

/// **W8A16 fuer mehrere Eingaben auf denselben Gewichten.**
///
/// # ⚑ Dieselbe Rechnung, eine andere Reihenfolge
///
/// `out[b][z]` ist `clamp(rescale(dot(x_b, W_z)))`, also **Element fuer
/// Element dasselbe** wie [`linear_w8a16`] fuer jede Eingabe einzeln.
/// Geaendert ist nur, wann eine Gewichtszeile gelesen wird: Sie wird
/// einmal geholt und fuer alle Eingaben benutzt.
///
/// 📌 **Und genau daran haengt der Gewinn.** Beim 4B-Modell sind die
/// drei MLP-Matrizen 74,7 MB je Ebene; tokenweise werden sie einmal je
/// Token gelesen, gebuendelt einmal fuer alle. Gemessen am 2026-09-11
/// war die Vorbereitung eines Prompts von 588 Token bei 2,59 TB
/// gelesener Gewichte.
///
/// ⚠️ **Die Bitgleichheit gilt hier per Konstruktion**, nicht laut
/// Messung: Jedes Ausgabeelement entsteht aus derselben `dot_i8_i16`
/// ueber dieselben Bytes in derselben Reihenfolge. Geprueft wird sie
/// trotzdem, siehe `gebuendelt_ist_dasselbe`.
pub fn linear_w8a16_stapel(
    xs: &[&[i16]],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: u8,
) -> Vec<Vec<i16>> {
    linear_matrix_stapel(
        xs,
        Gewichtsmatrix::Int8(W),
        in_features,
        w_shifts,
        act_frac_bits,
        out_frac_bits,
    )
}

/// [`linear_w8a16_stapel`] fuer jede Gewichtsart ([`Gewichtsmatrix`]).
pub fn linear_matrix_stapel(
    xs: &[&[i16]],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: u8,
) -> Vec<Vec<i16>> {
    stapel_intern(
        xs,
        W,
        in_features,
        w_shifts,
        |z| {
            let _ = z;
            out_frac_bits
        },
        act_frac_bits,
    )
}

/// **W8A8 fuer viele Eingaben**: Gewichte und Aktivierungen in int8, eine
/// Ausgangsskala je Kanal.
///
/// `out[b][z] = clamp(rescale(sum_i W[z][i] * x_b[i], w_shifts[z] +
/// act_frac_bits, out_frac_bits[z]))`, exakt in `i64`, auf der GPU wie auf
/// der CPU dieselbe Zahl (`w8a8_rechnet_wie_die_cpu`, Selbstpruefung).
///
/// ⚑ **Fuer wen.** Fuer die Sinne (whisper, CLIENT 8.2): ein `matmul2d`
/// je Bündel statt zwei, denn W8A16 zerlegt jede Aktivierung in zwei int8.
/// Der Preis ist die Aufloesung der Eingabe (8 statt 16 Bit), also ein
/// Weg fuer Rechnungen, die das tragen; der Rechenpfad des Sprachmodells
/// nimmt ihn nicht.
pub fn linear_w8a8_pc_stapel(
    xs: &[&[i8]],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<Vec<i16>> {
    Gewichtsmatrix::Int8(W).form_pruefen("linear_w8a8_pc_stapel", in_features, w_shifts.len());
    assert_eq!(
        out_frac_bits.len(),
        w_shifts.len(),
        "linear_w8a8_pc_stapel: eine Ausgangsskala je Kanal"
    );
    if xs.is_empty() {
        return Vec::new();
    }
    if let Some(aus) =
        crate::ressourcen::stapel_a8(xs, W, in_features, w_shifts, act_frac_bits, &|z| {
            out_frac_bits[z]
        })
    {
        return aus;
    }
    linear_w8a8_pc_stapel_cpu(xs, W, in_features, w_shifts, act_frac_bits, out_frac_bits)
}

/// Wie [`linear_w8a8_pc_stapel`], **immer auf der CPU**: fuer die
/// Selbstpruefung der GPU und als Rueckfall.
pub fn linear_w8a8_pc_stapel_cpu(
    xs: &[&[i8]],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<Vec<i16>> {
    let (zeilen, b) = (w_shifts.len(), xs.len());
    if b == 0 {
        return Vec::new();
    }
    let flach = crate::fadenpool::rechnen_breit(
        zeilen,
        b,
        stapelfaeden(zeilen, in_features, b),
        |z, ziel| {
            let zeile = &W[z * in_features..(z + 1) * in_features];
            for (wert, x) in ziel.iter_mut().zip(xs) {
                let acc = crate::dot::dot_i8_i8(zeile, x);
                *wert = clamp_i16_from_i64(rescale_i64(
                    acc,
                    w_shifts[z] + act_frac_bits,
                    out_frac_bits[z],
                ));
            }
        },
    );
    (0..b)
        .map(|i| (0..zeilen).map(|z| flach[z * b + i]).collect())
        .collect()
}

/// Wie [`linear_w8a16_stapel`], mit einer Ausgangsskala je Kanal.
pub fn linear_w8a16_pc_stapel(
    xs: &[&[i16]],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<Vec<i16>> {
    linear_matrix_pc_stapel(
        xs,
        Gewichtsmatrix::Int8(W),
        in_features,
        w_shifts,
        act_frac_bits,
        out_frac_bits,
    )
}

/// [`linear_w8a16_pc_stapel`] fuer jede Gewichtsart ([`Gewichtsmatrix`]).
pub fn linear_matrix_pc_stapel(
    xs: &[&[i16]],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<Vec<i16>> {
    assert_eq!(
        w_shifts.len(),
        out_frac_bits.len(),
        "linear_w8a16_pc_stapel: eine Ausgangsskala je Kanal (Fund 20)"
    );
    stapel_intern(
        xs,
        W,
        in_features,
        w_shifts,
        |z| out_frac_bits[z],
        act_frac_bits,
    )
}

/// Der gemeinsame Rumpf beider Stapelwege.
///
/// ⚑ **Zuerst fragt er die Rechenwerke** (`crate::ressourcen`: Metal, die
/// Steckkarten), wenn sich die Buendelung dort lohnt. Die Pruefungen der
/// Formen stehen davor und gelten fuer jeden Weg.
fn stapel_intern<S>(
    xs: &[&[i16]],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    out_frac: S,
    act_frac_bits: u8,
) -> Vec<Vec<i16>>
where
    S: Fn(usize) -> u8 + Sync,
{
    let zeilen = w_shifts.len();
    W.form_pruefen("linear_stapel", in_features, zeilen);
    if xs.is_empty() {
        return Vec::new();
    }
    // ⚑ **Wo gerechnet wird, entscheidet `crate::ressourcen`**, fuer beide
    //   Gewichtsarten; `None` heisst, die CPU rechnet dieselbe Zahl.
    if let Some(aus) =
        crate::ressourcen::stapel(xs, W, in_features, w_shifts, act_frac_bits, &out_frac)
    {
        return aus;
    }
    stapel_cpu(xs, W, in_features, w_shifts, out_frac, act_frac_bits)
}

/// Wie [`linear_matrix_pc_stapel`], **immer auf der CPU**, fuer jede
/// Gewichtsart; aus demselben Grund wie [`linear_w8a16_pc_stapel_cpu`].
#[cfg(any(
    all(feature = "metal", target_os = "macos"),
    feature = "cuda",
    feature = "rocm"
))]
pub(crate) fn linear_matrix_pc_stapel_cpu(
    xs: &[&[i16]],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<Vec<i16>> {
    stapel_cpu(
        xs,
        W,
        in_features,
        w_shifts,
        |z| out_frac_bits[z],
        act_frac_bits,
    )
}

/// Wie [`linear_w8a16_pc_stapel`], **immer auf der CPU**.
///
/// Fuer die Selbstpruefung der GPU: Sie vergleicht mit diesem Weg und darf
/// dabei nicht bei sich selbst ankommen.
#[cfg(all(feature = "metal", target_os = "macos"))]
pub(crate) fn linear_w8a16_pc_stapel_cpu(
    xs: &[&[i16]],
    W: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    out_frac_bits: &[u8],
) -> Vec<Vec<i16>> {
    stapel_cpu(
        xs,
        Gewichtsmatrix::Int8(W),
        in_features,
        w_shifts,
        |z| out_frac_bits[z],
        act_frac_bits,
    )
}

/// Der Stapelweg auf der CPU.
fn stapel_cpu<S>(
    xs: &[&[i16]],
    W: Gewichtsmatrix<'_>,
    in_features: usize,
    w_shifts: &[u8],
    out_frac: S,
    act_frac_bits: u8,
) -> Vec<Vec<i16>>
where
    S: Fn(usize) -> u8 + Sync,
{
    let zeilen = w_shifts.len();
    let b = xs.len();
    if b == 0 {
        return Vec::new();
    }

    let faeden = stapelfaeden(zeilen, in_features, b);
    // ⚑ **In Kacheln und nicht am Stueck**, seit 2026-12-25 auf drei Stufen
    //   ([`stapel_geblockt`]). Siehe [`KACHEL`].
    stapel_geblockt(xs, zeilen, in_features, W.bytes_je_zeile(in_features), W.ist_gepackt(), faeden, |x| W.eingabe(x), |z, eingaben, ziel| {
        let schiebung = w_shifts[z] + act_frac_bits;
        let ziel_frac = out_frac(z);
        let mut summen = [0i64; KACHEL_HOECHSTENS];
        let summen = &mut summen[..eingaben.len()];
        W.zeile_mal_viele(z, in_features, eingaben, summen);
        for (wert, &acc) in ziel.iter_mut().zip(summen.iter()) {
            *wert = clamp_i16_from_i64(rescale_i64(acc, schiebung, ziel_frac));
        }
    })
}

/// ⚑ **Die Blockung auf drei Stufen** (2026-12-25, wie bei einer GEMM):
/// aussen eine Kachel von Eingaben, die im dritten Zwischenspeicher bleibt
/// ([`UEBERKACHEL_BYTES`]); darin Bloecke von Zeilen, die in den zweiten
/// passen ([`ZEILENBLOCK_BYTES`], ein Block je Aufgabe des Fadenpools);
/// darin die kleine Kachel ([`kachelbreite`]), deren Eingaben fuer jede
/// Zeile des Blocks wiederkommen. `rechne(z, eingaben, ziel)` schreibt fuer
/// Zeile `z` je Eingabe einen Wert.
///
/// 📌 **Warum.** Mit nur der kleinen Kachel lief jede Kachel ueber alle
/// Zeilen, las also die ganze Matrix neu aus dem Hauptspeicher: am 8B mit
/// 1 462 Token rund 180-mal 7,5 GB. Eine breitere Kachel las seltener, aber
/// ihre Eingaben passten nicht mehr in den ersten Zwischenspeicher; beides
/// war gleich langsam. Jede Zahl entsteht unveraendert je Zeile und Eingabe,
/// nur die Reihenfolge der Schleifen ist eine andere.
///
/// Ausser auf x86 rechnet es wie zuvor: die aeussere Kachel ist die kleine,
/// ein Block ist eine Zeile.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stapel_geblockt<'x, E, F>(
    xs: &[&'x [i16]],
    zeilen: usize,
    in_features: usize,
    zeilen_bytes: usize,
    gepackt: bool,
    faeden: usize,
    eingabe: E,
    rechne: F,
) -> Vec<Vec<i16>>
where
    E: Fn(&'x [i16]) -> Eingabe<'x>,
    F: Fn(usize, &[Eingabe<'x>], &mut [i16]) + Sync,
{
    let b = xs.len();
    let kachel = kachelbreite(gepackt, in_features);
    let (ueber, block) = if cfg!(target_arch = "x86_64") {
        let ueber = (UEBERKACHEL_BYTES / (2 * in_features.max(1))).max(kachel);
        // Acht Bloecke je Faden: mit zwei lief der letzte Faden allein
        // (gemessen am 4B: 75 → 56 Token/s).
        let parallel = zeilen.div_ceil(8 * faeden.max(1)).max(1);
        (ueber, (ZEILENBLOCK_BYTES / zeilen_bytes.max(1)).clamp(1, parallel))
    } else {
        (kachel, 1)
    };
    let mut aus = vec![Vec::new(); b];
    let mut anfang = 0usize;
    while anfang < b {
        let ende = (anfang + ueber).min(b);
        let breite = ende - anfang;
        let eingaben: Vec<Eingabe<'x>> = xs[anfang..ende].iter().map(|x| eingabe(x)).collect();
        let bloecke = zeilen.div_ceil(block);
        let flach = crate::fadenpool::rechnen_breit(bloecke, block * breite, faeden, |blk, ziel| {
            let z0 = blk * block;
            let z1 = (z0 + block).min(zeilen);
            let mut s = 0usize;
            while s < breite {
                let e = (s + kachel).min(breite);
                for z in z0..z1 {
                    let o = (z - z0) * breite;
                    rechne(z, &eingaben[s..e], &mut ziel[o + s..o + e]);
                }
                s = e;
            }
        });
        // Blockweise gerechnet, eingabeweise zurueckgegeben: verteilt, je
        // Aufgabe 16 Eingaben, damit die Zeilen von `flach` am Stueck gelesen
        // werden (ueber alle Eingaben auf einmal lagen hunderte Vektoren
        // zugleich offen).
        const UMLEGEN: usize = 16;
        let teile: Vec<Vec<Vec<i16>>> = crate::fadenpool::verteilen(breite.div_ceil(UMLEGEN), faeden, |c| {
            let (i0, i1) = (c * UMLEGEN, ((c + 1) * UMLEGEN).min(breite));
            let mut v: Vec<Vec<i16>> = (i0..i1).map(|_| Vec::with_capacity(zeilen)).collect();
            for z in 0..zeilen {
                let o = (z / block) * block * breite + (z % block) * breite;
                for (k, vk) in v.iter_mut().enumerate() {
                    vk.push(flach[o + i0 + k]);
                }
            }
            v
        });
        for (k, v) in teile.into_iter().flatten().enumerate() {
            aus[anfang + k] = v;
        }
        anfang = ende;
    }
    aus
}

/// Bytes der Eingaben einer aeusseren Kachel ([`stapel_geblockt`], x86).
const UEBERKACHEL_BYTES: usize = 4 << 20;
/// Bytes der Gewichte eines Zeilenblocks ([`stapel_geblockt`], x86).
const ZEILENBLOCK_BYTES: usize = 256 << 10;

/// Wie viele Eingaben eine Kachel umfasst.
///
/// # 📌 Gemessen, und die erste Fassung hatte keine Kachel
///
/// Ohne Kachelung laeuft die innere Schleife ueber **alle** Eingaben.
/// Die Gewichtszeile bleibt dann zwar im Zwischenspeicher, aber die
/// Eingaben tun es nicht: Bei 169 Token sind das 865 KB, die je
/// Gewichtszeile einmal durchlaufen werden, und das sind ueber eine
/// Matrix hinweg Gigabyte an L2-Verkehr. **Gemessen war der gebuendelte
/// MLP damit 84-mal ueber seiner Rechengrenze.**
///
/// ⚑ **Die Kachel ist der Ausgleich zwischen beidem:** Sie soll klein
/// genug sein, dass ihre Eingaben in den ersten Zwischenspeicher
/// passen, und gross genug, dass die Gewichtszeile sich lohnt.
///
/// `gepackt`: ternaer oder vier Bit. Die Vierbitmatrix nimmt die Kachel des
/// ternaeren Formats, denn sie liest dieselbe Zerlegung der Eingabe und
/// entpackt ebenso je Zeile einmal fuer alle Eingaben der Kachel.
///
/// ⚑ **Auf x86 nach der Zeilenlaenge** (2026-12-25, Ryzen 9 5950X, 32 KB
/// erster und 512 KB zweiter Zwischenspeicher je Kern): so viele Eingaben,
/// wie in [`KACHEL_BYTES_X86`] passen, zwischen 4 und 32. Gemessen, Prefill
/// von 1 462 Token auf der CPU allein (Token/s, dieselben Digests):
///
/// | Modell (Spalten) | 4 | 8 | 16 | 32 | 64 |
/// |---|---|---|---|---|---|
/// | 0,6B in vier Bit (1 024) | 201 | 250 | 276 | **293** | 286 |
/// | 0,6B int8 (1 024) | 208 | 269 | 299 | **314** | 308 |
/// | 8B int8 (4 096) | | **44,8** | | 42,9 | 29,8 |
///
/// Die feste Kachel von 4 (gepackt) und 8 (int8) war fuer breite Zeilen
/// richtig und fuer schmale zu klein.
pub(crate) fn kachelbreite(gepackt: bool, in_features: usize) -> usize {
    use std::sync::OnceLock;
    static K: OnceLock<Option<usize>> = OnceLock::new();
    let gesetzt = *K.get_or_init(|| {
        std::env::var("MYL_KACHEL")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&k: &usize| k > 0)
    });
    let vorgabe = if cfg!(target_arch = "x86_64") {
        let _ = gepackt;
        (KACHEL_BYTES_X86 / (2 * in_features.max(1))).clamp(4, 32)
    } else if gepackt {
        KACHEL_TERNAER
    } else {
        KACHEL
    };
    gesetzt.unwrap_or(vorgabe).min(KACHEL_HOECHSTENS)
}

/// Bytes der Eingaben einer Kachel auf x86 (siehe [`kachelbreite`]).
const KACHEL_BYTES_X86: usize = 64 << 10;

/// Vorgabe der Kachelbreite fuer ternaere Gewichte.
///
/// ⚑ **Vier, gemessen am 2026-09-30** mit `ternaerprobe` auf allen Kernen,
/// 64 Eingaben, in G Gewichte mal Eingaben je Sekunde:
///
/// | Kachel | 1 | 2 | 3 | 4 | 6 | 8 | 16 |
/// |---|---|---|---|---|---|---|---|
/// | 17 408 x 5 120 | 378 | 541 | 581 | **614** | 596 | 555 | 361 |
/// | 5 120 x 17 408 | 453 | 508 | | **551** | | 494 | |
///
/// Eine ternaere Zeile liest je Eingabe deren Zerlegung in zwei Bytes je
/// Wert, bei 5 120 Spalten rund 10 KB. Vier Eingaben bleiben damit auch im
/// ersten Zwischenspeicher der kleineren Kerne (64 KB); bei sechzehn
/// wandert jede Zeile durch 168 KB. Links faellt die Kurve, weil die
/// entpackten Codes einer Gruppe dann nur wenigen Eingaben dienen.
const KACHEL_TERNAER: usize = 4;

/// Obergrenze der Kachelbreite: so viele Zeilensummen liegen je Zeile auf
/// dem Stapel des rechnenden Fadens.
pub(crate) const KACHEL_HOECHSTENS: usize = 64;

/// Wie viele Faeden ein Stapel bekommt: wie eine einzelne Eingabe, nur
/// dass jede Zeile `eingaben` Mal gerechnet wird.
pub(crate) fn stapelfaeden(zeilen: usize, arbeit_je_zeile: usize, eingaben: usize) -> usize {
    let arbeit = zeilen
        .saturating_mul(arbeit_je_zeile)
        .saturating_mul(eingaben);
    let kerne = max_threads();
    if arbeit < PARALLEL_AB || kerne < 2 || zeilen < 2 {
        1
    } else {
        (arbeit / ARBEIT_JE_THREAD).clamp(2, kerne)
    }
}

/// Vorgabe der Kachelbreite.
///
/// ⚑ **Acht, gemessen am 2026-09-11** gegen `pigeon-4b-int8` mit einem
/// Prompt von 169 Token, nachdem der KV-Speicher nicht mehr kopiert:
///
/// | Kachel | 1 | 2 | 4 | 8 | 16 | 32 |
/// |---|---|---|---|---|---|---|
/// | Prefill | 7387 ms | 6915 | 6670 | **6647** | 6654 | 6774 |
///
/// Die Kurve ist flach zwischen vier und sechzehn und faellt zu beiden
/// Seiten ab: links, weil die Gewichtszeile sich nicht lohnt, rechts,
/// weil die Eingaben nicht mehr in den ersten Zwischenspeicher passen.
/// **Eine Zahl aus der Mitte einer flachen Kurve ist die richtige**,
/// denn sie traegt auch dann noch, wenn die naechste Maschine anders
/// aussieht.
const KACHEL: usize = 8;
