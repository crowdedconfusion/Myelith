//! Gebuendelte W8A16-Matrizen auf Grafikkarten von NVIDIA (CUDA) und AMD
//! (ROCm), auch auf mehreren Karten am selben System zugleich.
//!
//! # ⚑ Was hier gerechnet wird, und was nicht
//!
//! **Dasselbe wie in [`crate::ressourcen::metal`]**: viele Eingaben auf denselben
//! Gewichten, also die Matrizen einer Ebene in der Vorbereitung eines
//! Prompts und die Experten eines Gemischs, fuer int8, ternaer und in vier
//! Bit gepackte Gewichte. Alles andere rechnet die CPU, auch der Decode.
//!
//! ⚑ **Der Decode auf der Karte ist zurueckgestellt** (Festlegung des
//! Projektinhabers, 2026-10-14: nur, wenn er sicher problemlos geht, sonst
//! bis Hardware da ist). Er braucht Gewichte, die dauernd auf der Karte
//! liegen, und einen Eingriff in das Modell; beides wird erst mit einer
//! Messung auf einer Karte entschieden.
//!
//! # ⚑ Die Gewichte werden je Aufruf hochgeladen
//!
//! Auf Apple-Silizium teilen CPU und GPU den Speicher, und Metal liest die
//! Gewichte ohne Kopie. Eine Steckkarte haengt am PCIe-Bus. **Ein Speicher
//! auf der Karte, der sich Gewichte nach ihrer Adresse merkt, waere
//! falsch**: Nach dem Freigeben eines Vektors liegen an derselben Stelle
//! andere Zahlen (derselbe Grund wie im Kopf von `metal/geraet.rs`), und
//! ein Training aendert Gewichte an Ort und Stelle. Den Inhalt zu pruefen
//! kostet so viel wie das Hochladen selbst. Deshalb hier: jedes Mal
//! hochladen, und die Schwelle so, dass sich das lohnt.
//!
//! # ⚑ Die Rechnung ist eigener Code
//!
//! Keine Rechenbibliothek des Herstellers: cuBLAS und rocBLAS rechnen in
//! Gleitkomma oder auf Tensor Cores. Die Kerne stehen in `kerne.cu`, ein
//! Dialekt fuer NVRTC und hiprtc, zur Laufzeit uebersetzt wie die Shader
//! von Metal. Sie summieren exakt in int32 je Stueck und int64 gesamt und
//! runden und klemmen genau wie `fixed_point.rs`.
//!
//! # ⚑ Drei Schranken, wie bei Metal
//!
//! 1. **Eine Selbstpruefung je Karte und Prozess**, bevor die Karte zum
//!    ersten Mal rechnen darf: Extremwerte, Kachelraender, alle Faelle der
//!    Umskalierung, ternaere Codes bis +2, vier Bit mit dem groessten
//!    Schritt und Versatz, mehrere Auftraege zugleich,
//!    verglichen mit der CPU. **Eine Karte, die anders rechnet, faellt
//!    allein heraus**; die anderen rechnen weiter.
//! 2. **Der Konformitaetslauf mit erzwungener Karte** (`run.sh cuda` bzw.
//!    `run.sh rocm`), abgelehnt, wenn dabei keine Karte gerechnet hat
//!    ([`gerechnet`]).
//! 3. **Der Nachbau** (`nachbau.rs`): dieselbe Quelle als C++ auf der CPU,
//!    gegen die CPU-Kerne, ohne Karte pruefbar.
//!
//! # ⚑ Mehrere Karten
//!
//! Der [`verteiler`] teilt die Arbeit, jede Karte rechnet in ihrem eigenen
//! Faden, und zusammengesetzt wird ohne Rechnung. Siehe dort, warum das
//! bitgleich bleibt.
//!
//! # Die Stellschrauben
//!
//! - `MYL_GPU_AB`: ab wie vielen Eingaben die Karten rechnen; `0` schaltet
//!   sie ab, `1` erzwingt sie (Konformitaetslauf). Ohne Angabe
//!   [`VORGABE_AB`].
//! - `MYL_GPU_GERAETE`: welche Karten, etwa `0,1` oder `cuda:0,rocm:1`.
//!   Ohne Angabe alle, die die Selbstpruefung bestehen.
//! - `MYL_GPU_GEWICHTE`: der Anteil je Karte in der Reihenfolge der
//!   genutzten Karten, etwa `3,1`. Ohne Angabe bei NVIDIA die Zahl der
//!   Multiprozessoren, bei AMD gleich.
//! - Wo die Bibliotheken liegen: `MYL_CUDA_TREIBER`, `MYL_NVRTC`,
//!   `MYL_HIP`, `MYL_HIPRTC`, `ROCM_PATH`; die Architektur einer AMD-Karte
//!   `MYL_HIP_ARCH`.

#[cfg(any(feature = "cuda", feature = "rocm"))]
mod kartenweg_proben;
#[cfg(any(feature = "cuda", feature = "rocm"))]
mod lader;
#[cfg(any(feature = "cuda", feature = "rocm"))]
mod nachbaukarte;
#[cfg(any(feature = "cuda", feature = "rocm"))]
mod pruefung;
#[cfg(any(feature = "cuda", feature = "rocm"))]
mod treiber;
#[cfg(any(feature = "cuda", feature = "rocm"))]
mod weg;
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub use weg::{Steckbrief, Wegauftrag, Weggraph, Wegkarte, Wegkern, Wegpuffer, Wirtspuffer};
pub mod verteiler;
// Der Rueckweg einer Matrix fuer das Training; ohne Karte meldet er Err.
pub mod rueckweg;

#[cfg(all(test, any(feature = "cuda", feature = "rocm")))]
mod nachbau;
// Die Verteilung an sechs nachgebildeten Karten, in jedem Bau.
#[cfg(test)]
mod attrappe;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Wer die Karte gebaut hat.
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub use treiber::Hersteller;

/// Wer die Karte gebaut hat.
#[cfg(not(any(feature = "cuda", feature = "rocm")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hersteller {
    /// CUDA.
    Nvidia,
    /// ROCm, also HIP.
    Amd,
}

#[cfg(not(any(feature = "cuda", feature = "rocm")))]
impl Hersteller {
    /// Der Name des Rechenwegs, wie ihn `rechenpfad` und `run.sh` kennen.
    pub fn rechenweg(self) -> &'static str {
        match self {
            Hersteller::Nvidia => "cuda",
            Hersteller::Amd => "rocm",
        }
    }
}

/// Ab wie vielen Eingaben die Karten rechnen, wenn nichts anderes gesetzt ist.
///
/// ⚠️ **Eine Vorgabe und keine Messung.** Sie ist von Metal uebernommen
/// (dort gemessen). Auf einer Steckkarte kommt das Hochladen der Gewichte
/// dazu, die Schwelle liegt also eher hoeher. Gemessen wird sie auf der
/// ersten Mietmaschine (`karten_messung`).
pub const VORGABE_AB: usize = 16;

/// Noch nicht gelesen.
const UNGELESEN: usize = usize::MAX;

static AB: AtomicUsize = AtomicUsize::new(UNGELESEN);

/// Wie viele Auftraege die Karten in diesem Prozess gerechnet haben.
static GERECHNET: AtomicUsize = AtomicUsize::new(0);

/// Ob NVIDIA- bzw. AMD-Karten rechnen duerfen (der Schalter je Rechenweg).
static NVIDIA_AN: AtomicBool = AtomicBool::new(true);
static AMD_AN: AtomicBool = AtomicBool::new(true);

/// Die PCI-Adressen der Karten, die der Nutzer abgeschaltet hat.
static ABGESCHALTET: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// **Haben die Karten ueberhaupt gerechnet?**
///
/// 📌 **Die Lehre aus Fund 33**, wie bei Metal: Ein Konformitaetslauf, der
/// unter dem Namen einer Karte die CPU rechnet, saehe aus wie ein
/// bestandener. `run.sh` liest diesen Zaehler.
pub fn gerechnet() -> usize {
    GERECHNET.load(Ordering::Relaxed)
}

/// **Ab wie vielen Eingaben die Karten rechnen.** `0` heisst: nie.
pub fn schwelle() -> usize {
    let wert = AB.load(Ordering::Relaxed);
    if wert != UNGELESEN {
        return wert;
    }
    let aus_umgebung = std::env::var("MYL_GPU_AB")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|&n: &usize| n != UNGELESEN)
        .unwrap_or(VORGABE_AB);
    let _ = AB.compare_exchange(
        UNGELESEN,
        aus_umgebung,
        Ordering::Relaxed,
        Ordering::Relaxed,
    );
    AB.load(Ordering::Relaxed)
}

/// Setzt die Schwelle fuer den ganzen Prozess. **Keine Zahl haengt
/// daran**, nur wo gerechnet wird.
pub fn schwelle_setzen(n: usize) {
    AB.store(n.min(UNGELESEN - 1), Ordering::Relaxed);
}

/// **Schaltet die Karten eines Herstellers ab oder wieder an.** Wie die
/// Schwelle: Es aendert, wo gerechnet wird, nicht was.
pub fn hersteller_setzen(h: Hersteller, an: bool) {
    match h {
        Hersteller::Nvidia => NVIDIA_AN.store(an, Ordering::Relaxed),
        Hersteller::Amd => AMD_AN.store(an, Ordering::Relaxed),
    }
}

/// **Schaltet eine einzelne Karte ab oder wieder an**, ueber ihre
/// PCI-Adresse (`0000:3b:00.0`, jede Schreibweise).
///
/// ⚑ **Je Karte und nicht je Hersteller**, denn der Client gibt jede Karte
/// mit ihrem eigenen Regler frei. 📌 Vorher gab es nur den Schalter je
/// Hersteller, und der Client rief ihn fuer jede Karte nacheinander: Bei
/// zwei NVIDIA-Karten, von denen eine aus sein sollte, entschied die
/// zuletzt bearbeitete fuer beide (Fund 534).
///
/// Gibt zurueck, ob eine bereite Karte diese Adresse traegt. `false` heisst:
/// Es gab nichts zu schalten (keine solche Karte, oder sie hat die
/// Selbstpruefung nicht bestanden). Gemerkt wird der Wunsch trotzdem.
pub fn karte_setzen(pci: &str, an: bool) -> bool {
    let adresse = pci_normal(pci);
    if let Ok(mut aus) = ABGESCHALTET.lock() {
        aus.retain(|a| *a != adresse);
        if !an {
            aus.push(adresse.clone());
        }
    }
    karten().iter().any(|k| k.pci == adresse)
}

/// Ob die Karte mit dieser PCI-Adresse rechnen darf.
pub fn karte_an(pci: &str) -> bool {
    let adresse = pci_normal(pci);
    ABGESCHALTET
        .lock()
        .map(|aus| !aus.contains(&adresse))
        .unwrap_or(true)
}

/// **Eine PCI-Adresse in einer Schreibweise**: `dddd:bb:ss.f`, klein.
///
/// ⚑ CUDA nennt `0000:3B:00.0` oder `00000000:3B:00.0`, HIP und `sysfs`
/// `0000:3b:00.0`. Verglichen wird erst nach dieser Umformung; was sich
/// nicht lesen laesst, bleibt klein geschrieben stehen und trifft dann
/// eben nichts.
pub fn pci_normal(roh: &str) -> String {
    let t = roh.trim().to_ascii_lowercase();
    let teile: Vec<&str> = t.split(':').collect();
    let (domaene, bus, rest) = match teile.as_slice() {
        [d, b, r] => (*d, *b, *r),
        [b, r] => ("0", *b, *r),
        _ => return t,
    };
    let Some((steckplatz, funktion)) = rest.split_once('.') else {
        return t;
    };
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    match (hex(domaene), hex(bus), hex(steckplatz), hex(funktion)) {
        (Some(d), Some(b), Some(s), Some(f)) => format!("{d:04x}:{b:02x}:{s:02x}.{f:x}"),
        _ => t,
    }
}

/// Ob die Karten dieses Herstellers rechnen duerfen.
pub fn hersteller_an(h: Hersteller) -> bool {
    match h {
        Hersteller::Nvidia => NVIDIA_AN.load(Ordering::Relaxed),
        Hersteller::Amd => AMD_AN.load(Ordering::Relaxed),
    }
}

/// Die Gewichte eines Auftrags.
#[derive(Clone, Copy)]
pub enum Gewichte<'a> {
    /// Flach, Zeile fuer Zeile.
    Int8(&'a [i8]),
    /// Ternaer gepackt wie in `crate::ternaer`.
    Ternaer {
        muster: &'a [u8],
        betraege: &'a [i16],
    },
    /// Vier Bit je Gewicht wie in `crate::vierbit`: Codes und je Gruppe
    /// Schritt und Versatz.
    Vierbit { codes: &'a [u8], gitter: &'a [u8] },
}

/// Ein Stapel fuer [`stapel_viele`], mit denselben Angaben wie [`stapel`].
pub struct Auftrag<'a> {
    pub xs: &'a [&'a [i16]],
    pub w: Gewichte<'a>,
    pub in_features: usize,
    pub w_shifts: &'a [u8],
    pub act_frac_bits: u8,
    pub ziel: &'a (dyn Fn(usize) -> u8 + Sync),
}

/// **Wuerde ein Stapel mit `eingaben` Eingaben auf einer Karte rechnen?**
/// Dieselbe Bedingung wie in [`stapel`], an einer Stelle.
pub fn nimmt(eingaben: usize) -> bool {
    let ab = schwelle();
    ab != 0 && eingaben >= ab && verfuegbar()
}

/// Rechnet diese Buendelung auf den Karten, wenn sie sich lohnt und eine
/// Karte bereit ist. `None` heisst: Die CPU rechnet, und das Ergebnis ist
/// dasselbe.
pub fn stapel(
    xs: &[&[i16]],
    w: &[i8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    ziel: &(dyn Fn(usize) -> u8 + Sync),
) -> Option<Vec<Vec<i16>>> {
    let a = Auftrag {
        xs,
        w: Gewichte::Int8(w),
        in_features,
        w_shifts,
        act_frac_bits,
        ziel,
    };
    stapel_viele(std::slice::from_ref(&a)).and_then(|mut v| v.pop())
}

/// **Wie [`stapel`], fuer ternaer gepackte Gewichte.**
pub fn stapel_ternaer(
    xs: &[&[i16]],
    muster: &[u8],
    betraege: &[i16],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    ziel: &(dyn Fn(usize) -> u8 + Sync),
) -> Option<Vec<Vec<i16>>> {
    let a = Auftrag {
        xs,
        w: Gewichte::Ternaer { muster, betraege },
        in_features,
        w_shifts,
        act_frac_bits,
        ziel,
    };
    stapel_viele(std::slice::from_ref(&a)).and_then(|mut v| v.pop())
}

/// **Wie [`stapel`], fuer Gewichte in vier Bit** (`crate::vierbit`): Codes
/// und Gitter statt int8. Der Kern rechnet je Gruppe `a * (q * x) + b * x`,
/// dieselbe ganze Zahl wie die CPU.
pub fn stapel_vierbit(
    xs: &[&[i16]],
    codes: &[u8],
    gitter: &[u8],
    in_features: usize,
    w_shifts: &[u8],
    act_frac_bits: u8,
    ziel: &(dyn Fn(usize) -> u8 + Sync),
) -> Option<Vec<Vec<i16>>> {
    let a = Auftrag {
        xs,
        w: Gewichte::Vierbit { codes, gitter },
        in_features,
        w_shifts,
        act_frac_bits,
        ziel,
    };
    stapel_viele(std::slice::from_ref(&a)).and_then(|mut v| v.pop())
}

/// **Viele Stapel auf einmal**, verteilt auf alle bereiten Karten, oder
/// `None`, wenn die CPU rechnet.
///
/// ⚑ Die Schwelle gilt fuer die **Summe** der Eingaben, wie bei Metal.
pub fn stapel_viele(auftraege: &[Auftrag<'_>]) -> Option<Vec<Vec<Vec<i16>>>> {
    let ab = schwelle();
    let eingaben: usize = auftraege.iter().map(|a| a.xs.len()).sum();
    if ab == 0 || eingaben < ab || auftraege.is_empty() {
        return None;
    }
    rechnen(auftraege)
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn rechnen(auftraege: &[Auftrag<'_>]) -> Option<Vec<Vec<Vec<i16>>>> {
    let jobs: Vec<Job<'_>> = auftraege.iter().map(Job::aus).collect::<Option<_>>()?;
    let v = verbund();
    let karten: Vec<&treiber::Karte> = v.karten.iter().filter(|k| k.darf_rechnen()).collect();
    if karten.is_empty() {
        return None;
    }
    let rechner: Vec<&dyn Rechner> = karten.iter().map(|k| *k as &dyn Rechner).collect();
    let (aus, ausfaelle) = mit_ersatz(&rechner, &jobs);
    for (i, grund) in ausfaelle {
        let k = karten[i];
        k.ausgefallen.store(true, Ordering::Relaxed);
        eprintln!(
            "⛔️ Grafikkarte: {} Karte {} ({}) faellt aus ({grund}); die uebrigen rechnen weiter",
            k.hersteller.rechenweg(),
            k.nummer,
            k.pci
        );
    }
    if aus.is_some() {
        GERECHNET.fetch_add(jobs.len(), Ordering::Relaxed);
    }
    aus
}

/// **Rechnet auf den Karten und ersetzt eine, die ausfaellt.**
///
/// ⚑ **Warum ein Ersatzlauf** (2026-10-14, vorbereitet fuer eine Maschine
/// mit sechs Karten): Faellt eine Karte mitten im Lauf aus (ein Fehler des
/// Treibers, voller Speicher), haette sonst jedes weitere Buendel die CPU
/// gerechnet, obwohl fuenf Karten bereit sind. Hier wird dasselbe Buendel
/// auf den uebrigen Karten neu verteilt, bis es gelingt oder keine mehr da
/// ist. Gibt das Ergebnis und die ausgefallenen Karten (Platz in `karten`)
/// zurueck; der Aufrufer nimmt sie dauerhaft heraus.
///
/// ⚠️ Ein Fehler, der keiner Karte gehoert (eine nicht gedeckte Zeile), ist
/// ein Fehler der Verteilung; dann rechnet die CPU, ohne dass eine Karte
/// dafuer haftet.
#[cfg_attr(not(any(feature = "cuda", feature = "rocm")), allow(dead_code))]
fn mit_ersatz(
    karten: &[&dyn Rechner],
    jobs: &[Job<'_>],
) -> (Option<Buendelergebnis>, Vec<(usize, String)>) {
    let mut ausfaelle: Vec<(usize, String)> = Vec::new();
    loop {
        let uebrig: Vec<usize> = (0..karten.len())
            .filter(|i| !ausfaelle.iter().any(|(a, _)| a == i))
            .collect();
        if uebrig.is_empty() {
            return (None, ausfaelle);
        }
        let aktiv: Vec<&dyn Rechner> = uebrig.iter().map(|&i| karten[i]).collect();
        match auf_karten(&aktiv, jobs) {
            Ok(aus) => return (Some(aus), ausfaelle),
            Err((Some(i), grund)) => ausfaelle.push((uebrig[i], grund)),
            Err((None, grund)) => {
                eprintln!("⚠️ Grafikkarte: {grund}; diese Buendelung rechnet die CPU");
                return (None, ausfaelle);
            }
        }
    }
}

#[cfg(not(any(feature = "cuda", feature = "rocm")))]
fn rechnen(_: &[Auftrag<'_>]) -> Option<Vec<Vec<Vec<i16>>>> {
    None
}

/// Ist auf dieser Uebersetzung und dieser Maschine mindestens eine Karte
/// bereit, die rechnen darf (Hersteller an, Karte an)?
pub fn verfuegbar() -> bool {
    karten()
        .iter()
        .any(|k| hersteller_an(k.hersteller) && karte_an(&k.pci) && !k.ausgefallen)
}

/// **Hat dieser Hersteller eine Karte, die die Selbstpruefung bestanden
/// hat?** Unabhaengig vom Schalter, wie `metal::verfuegbar` unabhaengig von
/// der Schwelle ist: Gefragt ist, ob es den Rechenweg gibt.
pub fn verfuegbar_fuer(h: Hersteller) -> bool {
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        // ⛔️ Eine nachgebildete Karte zaehlt nie: Sie rechnet auf der CPU.
        uebersetzt_fuer(h)
            && verbund()
                .karten
                .iter()
                .any(|k| k.hersteller == h && !k.nachgebildet())
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = h;
        false
    }
}

/// Ist dieser Hersteller in dieser Uebersetzung enthalten?
pub fn uebersetzt_fuer(h: Hersteller) -> bool {
    match h {
        Hersteller::Nvidia => cfg!(feature = "cuda"),
        Hersteller::Amd => cfg!(feature = "rocm"),
    }
}

/// **Warum keine Karte rechnet**, oder `None`, wenn mindestens eine darf.
/// Fuer Meldungen an Menschen.
pub fn nicht_verfuegbar_weil() -> Option<String> {
    if verfuegbar() {
        return None;
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        let v = verbund();
        let mut g = v.gruende.clone();
        for h in [Hersteller::Nvidia, Hersteller::Amd] {
            if verfuegbar_fuer(h) && !hersteller_an(h) {
                g.push(format!("{} ist abgeschaltet", h.rechenweg()));
            }
        }
        for k in &v.karten {
            if !karte_an(&k.pci) {
                g.push(format!(
                    "{} Karte {} ({}) ist abgeschaltet",
                    k.hersteller.rechenweg(),
                    k.nummer,
                    k.pci
                ));
            }
            if k.ausgefallen.load(Ordering::Relaxed) {
                g.push(format!(
                    "{} Karte {} ({}) ist ausgefallen",
                    k.hersteller.rechenweg(),
                    k.nummer,
                    k.pci
                ));
            }
        }
        Some(if g.is_empty() {
            "keine Karte gefunden".into()
        } else {
            g.join("; ")
        })
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        Some("ohne die Features `cuda` und `rocm` uebersetzt".into())
    }
}

/// Eine Karte, wie sie ein Mensch sehen soll.
#[derive(Debug, Clone)]
pub struct Kartenbeschreibung {
    pub hersteller: Hersteller,
    pub nummer: i32,
    pub name: String,
    /// Die PCI-Adresse, Schluessel fuer [`karte_setzen`].
    pub pci: String,
    pub architektur: String,
    pub gewicht: u32,
    /// Freier und ganzer Speicher beim Aufbau, in Byte.
    pub speicher: (usize, usize),
    /// ⚑ **Wie viele Teile und Zeilen diese Karte gerechnet hat**, seit
    /// der Prozess laeuft, ohne die Selbstpruefung. Der Beleg, dass jede
    /// Karte mitgerechnet hat; der Gesamtzaehler [`gerechnet`] saehe auch
    /// dann gut aus, wenn fuenf von sechs nie etwas bekommen.
    pub teile: usize,
    pub zeilen: usize,
    /// Mitten im Lauf ausgefallen und seitdem draussen.
    pub ausgefallen: bool,
    /// ⚠️ Eine nachgebildete Karte (`MYL_GPU_NACHBAU`): rechnet auf der CPU.
    pub nachgebildet: bool,
}

/// **Die Karten, die rechnen duerfen**, in der Reihenfolge der Verteilung.
pub fn karten() -> Vec<Kartenbeschreibung> {
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        verbund()
            .karten
            .iter()
            .map(|k| Kartenbeschreibung {
                hersteller: k.hersteller,
                nummer: k.nummer,
                name: k.name.clone(),
                pci: k.pci.clone(),
                architektur: k.architektur.clone(),
                gewicht: k.gewicht,
                speicher: k.speicher,
                teile: k.teile.load(Ordering::Relaxed),
                zeilen: k.zeilen.load(Ordering::Relaxed),
                ausgefallen: k.ausgefallen.load(Ordering::Relaxed),
                nachgebildet: k.nachgebildet(),
            })
            .collect()
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// Die Verteilung: ohne Karte uebersetzt, damit sie mit nachgebildeten Karten
// in jedem Bau geprueft wird.

/// **Was der Verteiler von einer Karte braucht.** Die echte Karte erfuellt
/// es, und in den Pruefungen eine nachgebildete, die auf der CPU rechnet.
trait Rechner: Sync {
    /// Der Anteil an der Arbeit, siehe [`verteiler`].
    fn gewicht(&self) -> u32;
    /// Rechnet die Teile; je Teil `stapel * (bis - von)` Werte, Eingabe
    /// fuer Eingabe.
    fn teile_rechnen(
        &self,
        teile: &[verteiler::Teil],
        jobs: &[Job<'_>],
    ) -> Result<Vec<Vec<i16>>, String>;
}

/// Ein Auftrag, fertig fuer die Karten: die Abstaende ausgerechnet.
#[cfg_attr(not(any(feature = "cuda", feature = "rocm")), allow(dead_code))]
struct Job<'a> {
    xs: &'a [&'a [i16]],
    w: Gewichte<'a>,
    spalten: usize,
    abstaende: Vec<i8>,
}

#[cfg_attr(not(any(feature = "cuda", feature = "rocm")), allow(dead_code))]
impl<'a> Job<'a> {
    /// `None`, wenn die Form nicht passt; dann rechnet die CPU und meldet
    /// den Fehler selbst, mit ihren eigenen Pruefungen.
    fn aus(a: &Auftrag<'a>) -> Option<Self> {
        let zeilen = a.w_shifts.len();
        let spalten = a.in_features;
        if spalten == 0 || spalten > i32::MAX as usize || zeilen > i32::MAX as usize {
            return None;
        }
        let passt = match a.w {
            Gewichte::Int8(w) => w.len() == zeilen * spalten,
            Gewichte::Ternaer { muster, betraege } => {
                spalten.is_multiple_of(crate::ternaer::GRUPPE)
                    && muster.len() == zeilen * spalten / 4
                    && betraege.len() == zeilen * (spalten / crate::ternaer::GRUPPE)
            }
            Gewichte::Vierbit { codes, gitter } => {
                spalten.is_multiple_of(crate::vierbit::GRUPPE)
                    && codes.len() == zeilen * spalten / 2
                    && gitter.len()
                        == zeilen
                            * (spalten / crate::vierbit::GRUPPE)
                            * crate::vierbit::GITTER_JE_GRUPPE
            }
        };
        if !passt || a.xs.iter().any(|x| x.len() != spalten) {
            return None;
        }
        Some(Job {
            xs: a.xs,
            w: a.w,
            spalten,
            abstaende: crate::ressourcen::metal::abstaende_fuer(
                a.w_shifts,
                a.act_frac_bits,
                a.ziel,
            ),
        })
    }

    fn zeilen(&self) -> usize {
        self.abstaende.len()
    }
}

/// Die Karten, einmal je Prozess gefunden und geprueft.
#[cfg(any(feature = "cuda", feature = "rocm"))]
struct Verbund {
    karten: Vec<treiber::Karte>,
    /// Warum ein Hersteller oder eine Karte fehlt.
    gruende: Vec<String>,
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn verbund() -> &'static Verbund {
    static V: std::sync::OnceLock<Verbund> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let mut karten = Vec::new();
        let mut gruende = Vec::new();
        let hersteller: Vec<Hersteller> = [Hersteller::Nvidia, Hersteller::Amd]
            .into_iter()
            .filter(|&h| uebersetzt_fuer(h))
            .collect();
        for h in hersteller {
            match treiber::karten(h) {
                Ok((gefunden, fehlend)) => {
                    gruende.extend(fehlend.into_iter().inspect(|g| eprintln!("⚠️ Grafikkarte: {g}")));
                    karten.extend(gefunden);
                }
                Err(grund) => gruende.push(format!("{}: {grund}", h.rechenweg())),
            }
        }
        // ⚑ **Nachgebildete Karten**, nur auf ausdrueckliche Bitte: zum
        // Probelauf der Verteilung ohne Karte (`nachbaukarte`). Sie rechnen
        // auf der CPU und zaehlen fuer keinen Rechenweg.
        let nachbau: usize = std::env::var("MYL_GPU_NACHBAU").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        if nachbau > 0 {
            let h = if cfg!(feature = "cuda") { Hersteller::Nvidia } else { Hersteller::Amd };
            eprintln!(
                "⚠️ Grafikkarte: MYL_GPU_NACHBAU={nachbau}: {nachbau} nachgebildete Karten; sie rechnen auf der CPU und zaehlen fuer keinen Rechenweg"
            );
            karten.extend(treiber::nachbaukarten(nachbau, h));
        }
        let auswahl = std::env::var("MYL_GPU_GERAETE").ok().filter(|s| !s.trim().is_empty());
        if let Some(a) = &auswahl {
            karten.retain(|k| gewaehlt(a, k.hersteller, k.nummer));
        }
        let mut geprueft = Vec::new();
        for k in karten {
            let wer = format!("{} Karte {} ({}, {})", k.hersteller.rechenweg(), k.nummer, k.name, k.architektur);
            match pruefung::selbstpruefung(&k) {
                Ok(()) => geprueft.push(k),
                Err(grund) => {
                    eprintln!("⛔️ Grafikkarte: {wer} rechnet anders als die CPU ({grund}); sie rechnet nicht mit");
                    gruende.push(format!("{wer}: Selbstpruefung gescheitert: {grund}"));
                }
            }
        }
        if let Ok(g) = std::env::var("MYL_GPU_GEWICHTE") {
            let zahlen: Vec<u32> = g.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            if zahlen.len() == geprueft.len() {
                for (k, z) in geprueft.iter_mut().zip(zahlen) {
                    k.gewicht = z;
                }
            } else if !g.trim().is_empty() {
                eprintln!(
                    "⚠️ Grafikkarte: MYL_GPU_GEWICHTE nennt {} Zahlen fuer {} Karten und gilt nicht",
                    g.split(',').count(),
                    geprueft.len()
                );
            }
        }
        Verbund { karten: geprueft, gruende }
    })
}

/// Ob die Auswahl `MYL_GPU_GERAETE` diese Karte nennt: `2` fuer jede Karte
/// mit Nummer 2, `cuda:2` nur fuer die NVIDIA-Karte 2.
#[cfg_attr(not(any(feature = "cuda", feature = "rocm")), allow(dead_code))]
fn gewaehlt(auswahl: &str, h: Hersteller, nummer: i32) -> bool {
    auswahl
        .split(',')
        .map(str::trim)
        .any(|e| match e.split_once(':') {
            Some((weg, n)) => weg == h.rechenweg() && n.parse() == Ok(nummer),
            None => e.parse() == Ok(nummer),
        })
}

/// Das Ergebnis eines Buendels: je Auftrag, je Eingabe, je Zeile.
type Buendelergebnis = Vec<Vec<Vec<i16>>>;

/// Was eine Karte zurueckgibt: je Teil die Werte, oder warum nicht.
type Kartenergebnis = Result<Vec<Vec<i16>>, String>;

/// Ein Fehler beim Rechnen: welche Karte (Platz in der uebergebenen Liste),
/// oder keine, wenn die Verteilung selbst nicht aufging.
type Fehlschlag = (Option<usize>, String);

/// **Verteilt die Jobs auf die Karten und rechnet**, jede Karte in ihrem
/// eigenen Faden.
#[cfg_attr(not(any(feature = "cuda", feature = "rocm")), allow(dead_code))]
fn auf_karten(karten: &[&dyn Rechner], jobs: &[Job<'_>]) -> Result<Vec<Vec<Vec<i16>>>, Fehlschlag> {
    let lasten: Vec<verteiler::Last> = jobs
        .iter()
        .map(|j| verteiler::Last {
            zeilen: j.zeilen(),
            je_zeile: (j.spalten as u64) * (j.xs.len() as u64),
        })
        .collect();
    let gewichte: Vec<u32> = karten.iter().map(|k| k.gewicht()).collect();
    let plan = verteiler::verteilen(&lasten, &gewichte);
    let mut aus: Vec<Vec<Vec<i16>>> = jobs
        .iter()
        .map(|j| vec![vec![0i16; j.zeilen()]; j.xs.len()])
        .collect();
    let ergebnisse: Vec<(usize, Kartenergebnis)> = std::thread::scope(|s| {
        let faeden: Vec<_> = karten
            .iter()
            .zip(&plan)
            .enumerate()
            .filter(|(_, (_, teile))| !teile.is_empty())
            .map(|(i, (k, teile))| (i, s.spawn(move || k.teile_rechnen(teile, jobs))))
            .collect();
        faeden
            .into_iter()
            .map(|(i, f)| {
                (
                    i,
                    f.join()
                        .unwrap_or_else(|_| Err("ein Kartenfaden ist abgestuerzt".into())),
                )
            })
            .collect()
    });
    let mut gedeckt: Vec<usize> = vec![0; jobs.len()];
    for (i, ergebnis) in ergebnisse {
        let teile = &plan[i];
        let flach = ergebnis.map_err(|g| (Some(i), g))?;
        if flach.len() != teile.len() {
            return Err((
                Some(i),
                format!("{} Ergebnisse fuer {} Teile", flach.len(), teile.len()),
            ));
        }
        for (t, werte) in teile.iter().zip(flach) {
            let n = t.bis - t.von;
            for (b, zeile) in aus[t.auftrag].iter_mut().enumerate() {
                zeile[t.von..t.bis].copy_from_slice(&werte[b * n..(b + 1) * n]);
            }
            gedeckt[t.auftrag] += n;
        }
    }
    // ⛔️ Jede Zeile genau einmal, sonst stuende eine Null als Ergebnis da.
    for (j, (&n, job)) in gedeckt.iter().zip(jobs).enumerate() {
        if n != job.zeilen() {
            return Err((
                None,
                format!("Auftrag {j}: {n} von {} Zeilen gerechnet", job.zeilen()),
            ));
        }
    }
    Ok(aus)
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
impl Rechner for treiber::Karte {
    fn gewicht(&self) -> u32 {
        self.gewicht
    }

    fn teile_rechnen(
        &self,
        teile: &[verteiler::Teil],
        jobs: &[Job<'_>],
    ) -> Result<Vec<Vec<i16>>, String> {
        let aus = auf_karte(self, teile, jobs)?;
        self.teile.fetch_add(teile.len(), Ordering::Relaxed);
        self.zeilen.fetch_add(
            teile.iter().map(|t| t.bis - t.von).sum::<usize>(),
            Ordering::Relaxed,
        );
        Ok(aus)
    }
}

/// Rundet auf 256 Byte auf; jeder Abschnitt eines Puffers beginnt dort.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn ausgerichtet(n: usize) -> usize {
    n.div_ceil(256) * 256
}

/// **Rechnet Teile auf einer Karte**: alles hochladen, alle Kerne starten,
/// einmal warten, alles herunterladen. Je Teil `stapel * (bis - von)` Werte,
/// Eingabe fuer Eingabe.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn auf_karte(
    k: &treiber::Karte,
    teile: &[verteiler::Teil],
    jobs: &[Job<'_>],
) -> Result<Vec<Vec<i16>>, String> {
    struct Lage {
        w: usize,
        m: usize,
        x: usize,
        a: usize,
        o: usize,
    }
    let mut lagen = Vec::with_capacity(teile.len());
    let (mut gw, mut gm, mut gx, mut ga, mut go) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for t in teile {
        let j = &jobs[t.auftrag];
        let n = t.bis - t.von;
        lagen.push(Lage {
            w: gw,
            m: gm,
            x: gx,
            a: ga,
            o: go,
        });
        match j.w {
            Gewichte::Int8(_) => gw += ausgerichtet(n * j.spalten),
            Gewichte::Ternaer { .. } => {
                gw += ausgerichtet(n * j.spalten / 4);
                gm += ausgerichtet(n * (j.spalten / crate::ternaer::GRUPPE) * 2);
            }
            // Die Gitter liegen im Puffer der Betraege.
            Gewichte::Vierbit { .. } => {
                gw += ausgerichtet(n * j.spalten / 2);
                gm += ausgerichtet(
                    n * (j.spalten / crate::vierbit::GRUPPE) * crate::vierbit::GITTER_JE_GRUPPE,
                );
            }
        }
        gx += ausgerichtet(j.xs.len() * j.spalten * 2);
        ga += ausgerichtet(n);
        go += ausgerichtet(j.xs.len() * n * 2);
    }

    let _tor = weg::tor(k.nummer);

    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let v = &mut *vorrat;
    let pw = k.mindestens(&mut v.gewichte, gw)?;
    let pm = k.mindestens(&mut v.betraege, gm)?;
    let px = k.mindestens(&mut v.eingaben, gx)?;
    let pa = k.mindestens(&mut v.abstaende, ga)?;
    let po = k.mindestens(&mut v.ausgaben, go)?;

    let mut flach: Vec<i16> = Vec::new();
    for (t, lage) in teile.iter().zip(&lagen) {
        let j = &jobs[t.auftrag];
        let (n, s) = (t.bis - t.von, j.spalten);
        match j.w {
            Gewichte::Int8(w) => k.hoch(pw + lage.w as u64, bytes_i8(&w[t.von * s..t.bis * s]))?,
            Gewichte::Ternaer { muster, betraege } => {
                let g = s / crate::ternaer::GRUPPE;
                k.hoch(pw + lage.w as u64, &muster[t.von * s / 4..t.bis * s / 4])?;
                k.hoch(
                    pm + lage.m as u64,
                    bytes_i16(&betraege[t.von * g..t.bis * g]),
                )?;
            }
            Gewichte::Vierbit { codes, gitter } => {
                let g = s / crate::vierbit::GRUPPE * crate::vierbit::GITTER_JE_GRUPPE;
                k.hoch(pw + lage.w as u64, &codes[t.von * s / 2..t.bis * s / 2])?;
                k.hoch(pm + lage.m as u64, &gitter[t.von * g..t.bis * g])?;
            }
        }
        flach.clear();
        for x in j.xs {
            flach.extend_from_slice(x);
        }
        k.hoch(px + lage.x as u64, bytes_i16(&flach))?;
        k.hoch(pa + lage.a as u64, bytes_i8(&j.abstaende[t.von..t.bis]))?;
        let (zeilen, stapel) = (n, j.xs.len());
        match j.w {
            Gewichte::Int8(_) => k.starten(
                treiber::Kern::W8a16,
                &[
                    pw + lage.w as u64,
                    px + lage.x as u64,
                    pa + lage.a as u64,
                    po + lage.o as u64,
                ],
                zeilen,
                s,
                stapel,
            )?,
            Gewichte::Ternaer { .. } => k.starten(
                treiber::Kern::Ternaer,
                &[
                    pw + lage.w as u64,
                    pm + lage.m as u64,
                    px + lage.x as u64,
                    pa + lage.a as u64,
                    po + lage.o as u64,
                ],
                zeilen,
                s,
                stapel,
            )?,
            Gewichte::Vierbit { .. } => k.starten(
                treiber::Kern::Vierbit,
                &[
                    pw + lage.w as u64,
                    pm + lage.m as u64,
                    px + lage.x as u64,
                    pa + lage.a as u64,
                    po + lage.o as u64,
                ],
                zeilen,
                s,
                stapel,
            )?,
        }
    }
    k.warten()?;
    let mut aus = Vec::with_capacity(teile.len());
    for (t, lage) in teile.iter().zip(&lagen) {
        let werte = jobs[t.auftrag].xs.len() * (t.bis - t.von);
        let mut ziel = vec![0i16; werte];
        k.runter(bytes_i16_mut(&mut ziel), po + lage.o as u64)?;
        aus.push(ziel);
    }
    Ok(aus)
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn bytes_i8(v: &[i8]) -> &[u8] {
    // SAFETY: `i8` und `u8` haben dieselbe Groesse und Ausrichtung.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len()) }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn bytes_i16(v: &[i16]) -> &[u8] {
    // SAFETY: Jede Bytefolge ist als `u8` gueltig; die Laenge ist die des
    // Ausschnitts in Byte. Die Reihenfolge der Bytes ist die der Maschine,
    // und die Karte liest little-endian wie jede Maschine, auf der es CUDA
    // oder ROCm gibt.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn bytes_i16_mut(v: &mut [i16]) -> &mut [u8] {
    // SAFETY: wie `bytes_i16`; jedes Bitmuster ist ein gueltiges `i16`.
    unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, std::mem::size_of_val(v)) }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn bytes_i64(v: &[i64]) -> &[u8] {
    // SAFETY: wie `bytes_i16`.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn bytes_i64_mut(v: &mut [i64]) -> &mut [u8] {
    // SAFETY: wie `bytes_i16`; jedes Bitmuster ist ein gueltiges `i64`.
    unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, std::mem::size_of_val(v)) }
}

// ── Der Kopf, dauerhaft auf den Karten (12.99i, Stufe 1) ─────────────

/// **Der Kopf eines Modells, dauerhaft auf den Karten** (12.99i, Stufe 1,
/// 2026-12-13, Ziel des Projektinhabers: Decode ueber 150 Token je Sekunde).
///
/// # ⚑ Warum der Kopf zuerst
///
/// Gemessen am 35B in vier Bit auf einer Maschine mit zwei Karten (`perf`,
/// Decode auf der CPU): rund 70 % jedes Schritts rechnet der int16-Kopf,
/// 248 320 Zeilen mal 2 048 Spalten, rund 1 GB je Token. Je Aufruf
/// hochgeladen wuerde er den Bus fuellen; dauerhaft auf der Karte liest sie
/// ihn mit ihrer eigenen Bandbreite.
///
/// # ⚑ Wie das zur Regel im Kopf dieses Moduls passt
///
/// Die Regel verbietet einen Speicher, **der sich Gewichte nach ihrer
/// Adresse merkt**. Dieser hier merkt sich nichts nach einer Adresse: Er wird
/// ausdruecklich aus genau einem Satz Gewichte angelegt und gehoert dem, der
/// ihn angelegt hat. Ob die Gewichte noch dieselben sind, entscheidet der
/// Besitzer (im Laufzeitkern: nur ein Kopf, der noch das unveraenderte,
/// lesend geoeffnete Abbild der Artefaktdatei ist).
///
/// # ⚑ Mehrere Karten
///
/// Jede Karte, die rechnen darf, haelt einen zusammenhaengenden Bereich der
/// Zeilen, nach ihrem Anteil ([`verteiler`]). Jede Zeile ist ihr eigenes
/// Skalarprodukt; wer welche Zeile rechnet, aendert keine Zahl.
pub struct Kopfkarte {
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    stuecke: Vec<Kopfstueck>,
    /// ⛔️ **Ein Aufruf von [`Kopfkarte::rechnen`] zur Zeit** (2026-12-24):
    /// Jedes Stueck hat einen Eingabe- und einen Ausgabepuffer auf seiner
    /// Karte, und ein Aufruf laedt hinauf, startet und holt spaeter ab. Zwei
    /// Faeden zugleich ueberschrieben sich dazwischen die Puffer: Im
    /// Training (der Kopf je Position ueber den Fadenpool) wichen 15 von 16
    /// Positionen von der CPU ab, nacheinander keine. Die Inferenz ruft ihn
    /// nacheinander und war nicht betroffen.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    sperre: std::sync::Mutex<()>,
    zeilen: usize,
    spalten: usize,
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
struct Kopfstueck {
    karte: &'static treiber::Karte,
    von: usize,
    bis: usize,
    w: treiber::Zeiger,
    x: treiber::Zeiger,
    a: treiber::Zeiger,
    o: treiber::Zeiger,
    /// In 12 Bit gepackt ([`kopf12_packen`]): `w` haelt die Mantissen, das
    /// hier die Halbbytes aus Vorzeichen und Exponent.
    se: Option<treiber::Zeiger>,
    /// Je Teil des Kopfs im Weg ein Ereignis ([`KOPF_TEILE`]); leer, wenn
    /// der Kopf in einem Stueck laeuft.
    ereignisse: Vec<usize>,
}

/// ⚑ **Der Kopf im Weg in Teilen** (2026-12-14): Der Kopf (rund 1 ms, rund
/// 1 MB Logits) startet in so vielen Teilen nacheinander, jeder setzt sein
/// Ereignis; die Logits eines Teils kommen herunter, waehrend die Karte die
/// naechsten rechnet. Vorher lagen rund 80 us Kopieren und 40 us Wandeln
/// hinter dem ganzen Kopf.
#[cfg(any(feature = "cuda", feature = "rocm"))]
const KOPF_TEILE: usize = 4;

/// **Packt einen int16-Kopf in 12 Bit** (2026-12-13), wenn jeder Wert genau
/// `+-m * 2^e` mit `m < 256` und `e < 8` ist (hoechstens 8 signifikante
/// Bits) und `spalten` durch 8 teilbar; sonst `None`. Rueckgabe: je Wert ein
/// Byte `m`, und je zwei Werte ein Byte aus zwei Halbbytes (Vorzeichen oben,
/// `e` unten; gerade Werte unten). `myl_kopf12` entpackt dieselbe Zahl.
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub(super) fn kopf12_packen(w: &[i16], spalten: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    if spalten == 0 || !spalten.is_multiple_of(8) || !w.len().is_multiple_of(spalten) {
        return None;
    }
    let mut m = vec![0u8; w.len()];
    let mut se = vec![0u8; w.len() / 2];
    // ⚑ In Stuecken ganzer Zeilen auf alle Faeden (2026-12-14): Der Kopf des
    //   35B hat rund 500 Millionen Werte, Wert fuer Wert in einem Faden kostete
    //   das rund eine Sekunde beim ersten Token. Jeder Wert haengt nur an sich
    //   selbst (die Halbbytes liegen paarweise in einer Zeile, `spalten` ist
    //   gerade), also dieselben Bytes.
    let faeden = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(32);
    let zeilen = w.len() / spalten;
    let je = zeilen.div_ceil(faeden).max(1) * spalten;
    let gut = std::thread::scope(|bereich| {
        let laeufe: Vec<_> = w
            .chunks(je)
            .zip(m.chunks_mut(je))
            .zip(se.chunks_mut(je / 2))
            .map(|((w, m), se)| {
                bereich.spawn(move || {
                    for (k, &v) in w.iter().enumerate() {
                        let a = i32::from(v).unsigned_abs();
                        let e = (u32::BITS - a.leading_zeros()).saturating_sub(8);
                        if e > 7 || a & ((1u32 << e) - 1) != 0 {
                            return false;
                        }
                        m[k] = (a >> e) as u8;
                        let halb = e as u8 | if v < 0 { 8 } else { 0 };
                        se[k / 2] |= if k % 2 == 0 { halb } else { halb << 4 };
                    }
                    true
                })
            })
            .collect();
        laeufe.into_iter().all(|l| l.join().unwrap_or(false))
    });
    gut.then_some((m, se))
}

impl std::fmt::Debug for Kopfkarte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Kopfkarte({} x {} auf {} Karten)",
            self.zeilen,
            self.spalten,
            self.karten()
        )
    }
}

impl Kopfkarte {
    /// **Legt den Kopf auf die Karten.** `None`: keine Karte darf rechnen
    /// (keine da, abgeschaltet, `MYL_GPU_AB=0` oder `MYL_GPU_KOPF=0`);
    /// `Some(Err)`: eine Karte nahm ihn nicht an, nichts bleibt belegt.
    pub fn anlegen(
        w: &[i16],
        abstaende: &[u8],
        zeilen: usize,
        spalten: usize,
    ) -> Option<Result<Kopfkarte, String>> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = (w, abstaende, zeilen, spalten);
            None
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            if std::env::var("MYL_GPU_KOPF").is_ok_and(|v| v.trim() == "0") || schwelle() == 0 {
                return None;
            }
            if w.len() != zeilen * spalten
                || abstaende.len() != zeilen
                || zeilen == 0
                || spalten == 0
            {
                return Some(Err(format!(
                    "Kopf {zeilen} x {spalten}: {} Gewichte und {} Abstaende passen nicht",
                    w.len(),
                    abstaende.len()
                )));
            }
            let karten: Vec<&'static treiber::Karte> = verbund()
                .karten
                .iter()
                .filter(|k| k.darf_rechnen())
                .collect();
            if karten.is_empty() {
                return None;
            }
            let summe: u64 = karten.iter().map(|k| k.gewicht.max(1) as u64).sum();
            let mut kopf = Kopfkarte {
                stuecke: Vec::new(),
                sperre: std::sync::Mutex::new(()),
                zeilen,
                spalten,
            };
            let mut von = 0usize;
            let mut angehaeuft = 0u64;
            for k in karten {
                angehaeuft += k.gewicht.max(1) as u64;
                let bis = ((zeilen as u64 * angehaeuft) / summe) as usize;
                if bis > von {
                    let packen = !k.nachgebildet()
                        && !std::env::var("MYL_GPU_KOPF12").is_ok_and(|v| v.trim() == "0");
                    match kopfstueck(
                        k,
                        &w[von * spalten..bis * spalten],
                        &abstaende[von..bis],
                        von,
                        bis,
                        spalten,
                        packen,
                    ) {
                        Ok(s) => kopf.stuecke.push(s),
                        // `kopf` faellt hier und gibt frei, was schon belegt ist.
                        Err(e) => return Some(Err(format!("{}: {e}", k.name))),
                    }
                }
                von = bis;
            }
            Some(Ok(kopf))
        }
    }

    /// Wie viele Karten einen Teil halten.
    pub fn karten(&self) -> usize {
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            self.stuecke.len()
        }
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            0
        }
    }

    /// **Eine Zeile Logits je Zeile des Kopfs** fuer die Eingabe `x`, wie
    /// `logits_stapel_aus_normierten`: exakte Summe, umskalieren um den
    /// Abstand der Zeile plus `zusatz`, kappen auf int32.
    pub fn rechnen(&self, x: &[i16], zusatz: i32) -> Result<Vec<i32>, String> {
        if x.len() != self.spalten {
            return Err(format!(
                "Eingabe mit {} statt {} Spalten",
                x.len(),
                self.spalten
            ));
        }
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = zusatz;
            Err("ohne Karte uebersetzt".into())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            // Vom Hinaufladen bis zum Abholen gehoeren die Puffer diesem Aufruf.
            let _ganz = self.sperre.lock().unwrap_or_else(|e| e.into_inner());
            let mut aus = vec![0i32; self.zeilen];
            let mut rest: &mut [i32] = &mut aus;
            let mut teile: Vec<(&Kopfstueck, &mut [i32])> = Vec::with_capacity(self.stuecke.len());
            for s in &self.stuecke {
                let (dieses, danach) = std::mem::take(&mut rest).split_at_mut(s.bis - s.von);
                teile.push((s, dieses));
                rest = danach;
            }
            // ⚑ Ohne Faeden (2026-12-13): erst auf jeder Karte hinauf und
            //   starten (der Start kehrt sofort zurueck, also rechnen alle
            //   Karten zugleich), dann jede abholen. Zwei Faeden je Token
            //   kosteten mehr als das Warten.
            for (s, _) in &teile {
                kopfstueck_starten(s, x, zusatz)?;
            }
            for (s, ziel) in teile {
                kopfstueck_abholen(s, ziel)?;
            }
            GERECHNET.fetch_add(1, Ordering::Relaxed);
            Ok(aus)
        }
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
impl Kopfkarte {
    /// **Der Kopf im Strom des Kartenwegs** (2026-12-13): jedes Stueck
    /// rechnet aus der Eingabe, die auf seiner Karte schon liegt (`x`: je
    /// Karte die Adresse und der Strom), ohne Umweg ueber den Wirt.
    /// Abgeholt wird mit [`Kopfkarte::weg_abholen`]. Fehlt eine Karte des
    /// Kopfs in `x`, startet nichts und das Ergebnis ist ein Fehler.
    pub fn weg_starten(
        &self,
        x: &[(weg::Wegkarte, u64, usize)],
        zusatz: i32,
    ) -> Result<(), String> {
        let passend: Vec<(u64, usize)> = self
            .stuecke
            .iter()
            .map(|s| {
                x.iter()
                    .find(|(k, _, _)| std::ptr::eq(k.karte, s.karte))
                    .map(|(_, a, strom)| (*a, *strom))
                    .ok_or_else(|| format!("{} gehoert nicht zum Weg", s.karte.name))
            })
            .collect::<Result<_, _>>()?;
        for (s, (adresse, strom)) in self.stuecke.iter().zip(passend) {
            let k = s.karte;
            let _tor = weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            k.aktivieren()?;
            match (s.se, s.ereignisse.len() == KOPF_TEILE) {
                (Some(se), true) => {
                    let n = s.bis - s.von;
                    for (t, &e) in s.ereignisse.iter().enumerate() {
                        let (a, b) = (n * t / KOPF_TEILE, n * (t + 1) / KOPF_TEILE);
                        let a64 = a as u64;
                        let sp = self.spalten as u64;
                        k.starten_allgemein_in(
                            strom,
                            treiber::Allgemein::Kopf12,
                            &[
                                s.w + a64 * sp,
                                se + a64 * (sp / 2),
                                adresse,
                                s.a + a64,
                                s.o + 4 * a64,
                            ],
                            &[
                                i32::try_from(b - a).map_err(|e| e.to_string())?,
                                i32::try_from(self.spalten).map_err(|e| e.to_string())?,
                                zusatz,
                            ],
                            ((b - a).div_ceil(8) as u32, 1),
                            (32, 8),
                        )?;
                        k.ereignis_setzen(e, strom)?;
                    }
                }
                _ => kopfstueck_rechnen(s, strom, adresse, self.spalten, zusatz)?,
            }
        }
        Ok(())
    }

    /// Wartet auf jede Karte des Kopfs und holt die Logits ab.
    pub fn weg_abholen(&self) -> Result<Vec<i32>, String> {
        // ⚑ Das Ziel vorher beschreiben (2026-12-14): Die Seiten eines
        //   frischen Vektors von rund 1 MB fallen beim ersten Schreiben an
        //   (gemessen rund 40 us); hier, solange der Kopf noch rechnet.
        //   Danach ueber den festgehaltenen Puffer.
        //   Absichtlich nicht `vec![0; n]`: das holt genullte Seiten, ohne
        //   sie anzufassen, und die Fehler fielen wieder hinter den Kopf.
        #[allow(clippy::slow_vector_initialization)]
        let mut aus: Vec<i32> = {
            let mut v = Vec::with_capacity(self.zeilen);
            v.resize(self.zeilen, 0);
            v
        };
        let mut o = 0usize;
        for s in &self.stuecke {
            let k = s.karte;
            let _tor = weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            k.aktivieren()?;
            let n = s.bis - s.von;
            let ziel = aus
                .get_mut(o..o + n)
                .ok_or("Kopf: Stuecke laenger als die Zeilen")?;
            // In Teilen: der alte Standardstrom wartet auf das Ereignis des
            // Teils, die Kopie darin auch; sonst auf die ganze Karte.
            let teile: Vec<(usize, usize, Option<usize>)> =
                if s.se.is_some() && s.ereignisse.len() == KOPF_TEILE {
                    s.ereignisse
                        .iter()
                        .enumerate()
                        .map(|(t, &e)| (n * t / KOPF_TEILE, n * (t + 1) / KOPF_TEILE, Some(e)))
                        .collect()
                } else {
                    k.warten()?;
                    vec![(0, n, None)]
                };
            for (a, b, e) in teile {
                if let Some(e) = e {
                    k.warte_auf(e, 0)?;
                }
                let stueck = &mut ziel[a..b];
                k.runter_ueber_puffer(s.o + 4 * a as u64, (b - a) * 4, |q| {
                    for (z, w) in stueck.iter_mut().zip(q.as_chunks::<4>().0) {
                        *z = i32::from_le_bytes(*w);
                    }
                })?;
            }
            o += n;
            k.teile.fetch_add(1, Ordering::Relaxed);
            k.zeilen.fetch_add(n, Ordering::Relaxed);
        }
        if o != self.zeilen {
            return Err(format!("Kopf: {o} von {} Zeilen abgeholt", self.zeilen));
        }
        GERECHNET.fetch_add(1, Ordering::Relaxed);
        Ok(aus)
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
impl Drop for Kopfkarte {
    fn drop(&mut self) {
        for s in &self.stuecke {
            let _tor = weg::tor(s.karte.nummer);
            let _sperre = s.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
            if s.karte.aktivieren().is_ok() {
                for z in [s.w, s.x, s.a, s.o].into_iter().chain(s.se) {
                    s.karte.freigeben(z);
                }
                for &e in &s.ereignisse {
                    s.karte.ereignis_freigeben(e);
                }
            }
        }
    }
}

/// Belegt und laedt den Teil des Kopfs fuer eine Karte; scheitert ein
/// Schritt, gibt es frei, was es schon belegt hat.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn kopfstueck(
    k: &'static treiber::Karte,
    w: &[i16],
    abstaende: &[u8],
    von: usize,
    bis: usize,
    spalten: usize,
    packen: bool,
) -> Result<Kopfstueck, String> {
    let gepackt = if packen {
        kopf12_packen(w, spalten)
    } else {
        None
    };
    let _tor = weg::tor(k.nummer);
    let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let n = bis - von;
    let mut belegt: Vec<treiber::Zeiger> = Vec::with_capacity(5);
    let ergebnis = (|| -> Result<([treiber::Zeiger; 4], Option<treiber::Zeiger>), String> {
        let gewichte = gepackt.as_ref().map_or(w.len() * 2, |(m, _)| m.len());
        for bytes in [gewichte, spalten * 2, n, n * 4] {
            belegt.push(k.belegen(bytes)?);
        }
        let se = match &gepackt {
            Some((m, se)) => {
                k.hoch(belegt[0], m)?;
                let p = k.belegen(se.len())?;
                belegt.push(p);
                k.hoch(p, se)?;
                Some(p)
            }
            None => {
                k.hoch(belegt[0], bytes_i16(w))?;
                None
            }
        };
        k.hoch(belegt[2], abstaende)?;
        Ok(([belegt[0], belegt[1], belegt[2], belegt[3]], se))
    })();
    match ergebnis {
        Ok(([pw, px, pa, po], se)) => {
            // Ereignisse nur fuer den gepackten Kopf (der Weg teilt nur ihn);
            // scheitert eines, laeuft der Kopf in einem Stueck.
            let mut ereignisse = Vec::with_capacity(KOPF_TEILE);
            if se.is_some() {
                for _ in 0..KOPF_TEILE {
                    match k.ereignis_anlegen() {
                        Ok(e) => ereignisse.push(e),
                        Err(_) => {
                            for e in ereignisse.drain(..) {
                                k.ereignis_freigeben(e);
                            }
                            break;
                        }
                    }
                }
            }
            Ok(Kopfstueck {
                karte: k,
                von,
                bis,
                w: pw,
                x: px,
                a: pa,
                o: po,
                se,
                ereignisse,
            })
        }
        Err(e) => {
            for z in belegt {
                k.freigeben(z);
            }
            Err(e)
        }
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn kopfstueck_starten(s: &Kopfstueck, x: &[i16], zusatz: i32) -> Result<(), String> {
    let k = s.karte;
    let _tor = weg::tor(k.nummer);
    let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    k.hoch(s.x, bytes_i16(x))?;
    kopfstueck_rechnen(s, 0, s.x, x.len(), zusatz)
}

/// Startet den Kern des Stuecks im Strom `strom` mit der Eingabe bei `x`
/// (die Sperre der Karte haelt der Aufrufer).
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn kopfstueck_rechnen(
    s: &Kopfstueck,
    strom: usize,
    x: treiber::Zeiger,
    spalten: usize,
    zusatz: i32,
) -> Result<(), String> {
    let zeilen = s.bis - s.von;
    match s.se {
        Some(se) => s.karte.starten_allgemein_in(
            strom,
            treiber::Allgemein::Kopf12,
            &[s.w, se, x, s.a, s.o],
            &[
                i32::try_from(zeilen).map_err(|e| e.to_string())?,
                i32::try_from(spalten).map_err(|e| e.to_string())?,
                zusatz,
            ],
            (zeilen.div_ceil(8) as u32, 1),
            (32, 8),
        ),
        None => s
            .karte
            .starten_kopf_in(strom, [s.w, x, s.a, s.o], zeilen, spalten, zusatz),
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn kopfstueck_abholen(s: &Kopfstueck, ziel: &mut [i32]) -> Result<(), String> {
    let k = s.karte;
    let _tor = weg::tor(k.nummer);
    let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    k.warten()?;
    // SAFETY: `i32` hat keine ungueltigen Bitmuster; die Laenge ist die des
    // Ausschnitts in Byte.
    let bytes = unsafe {
        std::slice::from_raw_parts_mut(ziel.as_mut_ptr() as *mut u8, std::mem::size_of_val(ziel))
    };
    k.runter(bytes, s.o)?;
    k.teile.fetch_add(1, Ordering::Relaxed);
    k.zeilen.fetch_add(s.bis - s.von, Ordering::Relaxed);
    Ok(())
}

// ── Gewichte dauerhaft auf den Karten (12.99i, Stufe 2a) ─────────────

/// **Eine Gewichtsmatrix dauerhaft auf einer Karte** (12.99i, Stufe 2a,
/// 2026-12-13): int8, ternaer oder vier Bit, einmal hochgeladen, gerechnet
/// mit denselben Kernen wie das Buendel ([`stapel_viele`]), deren
/// Bitgleichheit die Selbstpruefung belegt.
///
/// ⚑ **Wem sie gehoert** wie beim [`Kopfkarte`]: dem, der sie angelegt hat,
/// und nur fuer genau die Gewichte, aus denen sie entstand. Im Laufzeitkern
/// heisst das: nur fuer Gewichte aus der Artefaktdatei, gebunden an genau
/// deren `Arc` (`QTensor::auf_karte`).
pub struct Dauermatrix {
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    karte: &'static treiber::Karte,
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    art: Dauerart,
    zeilen: usize,
    spalten: usize,
    bytes: usize,
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
enum Dauerart {
    Int8 {
        w: treiber::Zeiger,
    },
    Ternaer {
        muster: treiber::Zeiger,
        betraege: treiber::Zeiger,
    },
    Vierbit {
        codes: treiber::Zeiger,
        gitter: treiber::Zeiger,
    },
}

/// **Das Teillager der Dauermatrizen** (2026-12-15): Die Karte gibt Bloecke
/// zu [`LAGER_BLOCK`], darin liegen die Matrizen dicht hintereinander (auf
/// [`LAGER_AUSRICHTUNG`] ausgerichtet, wie `cuMemAlloc` es auch tut).
///
/// ⚑ **Warum**: Jede Matrix belegte bisher eigene Bloecke beim Treiber, eine
/// Matrix in vier Bit zwei (Codes und Gitter). Ein grosses Gemisch hat
/// zehntausende kleine Matrizen, und was der Treiber je Block aufrundet und
/// verwaltet, fehlte dem Plan: Die Karten liefen trotz Reserve ueber, und
/// Matrizen und Kopf blieben auf der CPU.
///
/// Matrizen ueber einem Viertel Block, und jede, fuer die kein neuer Block
/// mehr frei ist, belegen wie bisher selbst (dann genau so viel wie noetig).
/// Ein Block geht zurueck, wenn seine letzte Matrix geht; frei Gewordenes
/// davor wird nicht wieder vergeben (Dauermatrizen leben so lange wie ihr
/// Modell). An keiner Zahl der Rechnung aendert es etwas.
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub const LAGER_BLOCK: usize = 64 << 20;
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub const LAGER_AUSRICHTUNG: usize = 256;

#[cfg(any(feature = "cuda", feature = "rocm"))]
struct Lagerblock {
    karte: usize,
    anfang: treiber::Zeiger,
    belegt: usize,
    lebend: usize,
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
static LAGER: std::sync::Mutex<Vec<Lagerblock>> = std::sync::Mutex::new(Vec::new());

/// Die Stelle der Karte `k` im Verbund.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn karten_index(k: &treiber::Karte) -> usize {
    verbund()
        .karten
        .iter()
        .position(|c| std::ptr::eq(c, k))
        .unwrap_or(0)
}

/// Belegt `bytes` fuer eine Dauermatrix aus dem Teillager der Karte `k`.
/// Der Aufrufer haelt die Sperre der Karte und hat sie aktiviert.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn lager_belegen(k: &treiber::Karte, bytes: usize) -> Result<treiber::Zeiger, String> {
    let n = bytes.max(1).div_ceil(LAGER_AUSRICHTUNG) * LAGER_AUSRICHTUNG;
    if n > LAGER_BLOCK / 4 {
        return k.belegen(bytes.max(2));
    }
    let index = karten_index(k);
    let mut lager = LAGER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(b) = lager
        .iter_mut()
        .find(|b| b.karte == index && LAGER_BLOCK - b.belegt >= n)
    {
        let z = b.anfang + b.belegt as u64;
        b.belegt += n;
        b.lebend += 1;
        return Ok(z);
    }
    match k.belegen(LAGER_BLOCK) {
        Ok(anfang) => {
            lager.push(Lagerblock {
                karte: index,
                anfang,
                belegt: n,
                lebend: 1,
            });
            Ok(anfang)
        }
        // Nahe am Rand der Karte: genau so viel, wie die Matrix braucht.
        Err(_) => k.belegen(bytes.max(2)),
    }
}

/// Gibt `z` zurueck: aus einem Block des Teillagers (der Block geht mit
/// seiner letzten Matrix) oder, wenn selbst belegt, an den Treiber.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn lager_freigeben(k: &treiber::Karte, z: treiber::Zeiger) {
    let index = karten_index(k);
    let mut lager = LAGER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = lager
        .iter()
        .position(|b| b.karte == index && z >= b.anfang && z < b.anfang + LAGER_BLOCK as u64)
    {
        lager[i].lebend -= 1;
        if lager[i].lebend == 0 {
            let b = lager.swap_remove(i);
            k.freigeben(b.anfang);
        }
        return;
    }
    drop(lager);
    k.freigeben(z);
}

/// Dauerhaft belegte Bytes je Karte, damit die naechste Matrix auf die
/// Karte mit dem wenigsten geht.
#[cfg(any(feature = "cuda", feature = "rocm"))]
static DAUERBYTES: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());

/// Bucht `bytes` (auch negativ) auf die Karte `index` im Buch der
/// Dauermatrizen.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn buchen(buch: &mut Vec<(usize, usize)>, index: usize, bytes: isize) {
    match buch.iter_mut().find(|(j, _)| *j == index) {
        Some((_, b)) => *b = b.saturating_add_signed(bytes),
        None => buch.push((index, bytes.max(0) as usize)),
    }
}

impl std::fmt::Debug for Dauermatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Dauermatrix({} x {}, {} Byte)",
            self.zeilen, self.spalten, self.bytes
        )
    }
}

impl Dauermatrix {
    /// **Legt die Matrix auf eine Karte**, die mit dem wenigsten
    /// Dauerspeicher. `None`: keine Karte darf rechnen (oder
    /// `MYL_GPU_DAUER=0`, `MYL_GPU_AB=0`); `Some(Err)`: sie passte nicht.
    pub fn anlegen(
        w: Gewichte<'_>,
        zeilen: usize,
        spalten: usize,
    ) -> Option<Result<Dauermatrix, String>> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = (w, zeilen, spalten);
            None
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            if std::env::var("MYL_GPU_DAUER").is_ok_and(|v| v.trim() == "0")
                || schwelle() == 0
                || zeilen == 0
            {
                return None;
            }
            let karten = &verbund().karten;
            let mut buch = DAUERBYTES.lock().unwrap_or_else(|e| e.into_inner());
            // ⚑ **Erst eine Karte fuellen, dann die naechste** (2026-12-13):
            //   Liegen die Matrizen eines Aufrufs auf einer Karte, braucht er
            //   einen Kernstart und keinen zweiten Faden. Die Grenze je Karte
            //   (`MYL_GPU_DAUER_GIB`, Vorgabe 19) laesst Platz fuer den Kopf
            //   und die Puffer; ist jede Karte bis dahin voll, geht es an die
            //   mit dem wenigsten.
            let grenze = std::env::var("MYL_GPU_DAUER_GIB")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(19)
                << 30;
            let neu = match w {
                Gewichte::Int8(g) => g.len(),
                Gewichte::Ternaer { muster, betraege } => muster.len() + betraege.len() * 2,
                Gewichte::Vierbit { codes, gitter } => codes.len() + gitter.len(),
            };
            let belegt = |i: usize| buch.iter().find(|(j, _)| *j == i).map_or(0, |(_, b)| *b);
            let rechnend: Vec<(usize, &treiber::Karte)> = karten
                .iter()
                .enumerate()
                .filter(|(_, k)| k.darf_rechnen())
                .collect();
            let (index, k) = rechnend
                .iter()
                .find(|(i, _)| belegt(*i) + neu <= grenze)
                .or_else(|| rechnend.iter().min_by_key(|(i, _)| belegt(*i)))
                .copied()?;
            // ⛔️ **Erst reservieren, dann das Buch loslassen, dann die Karte**
            //   (2026-12-13, Verklemmung in den parallelen Tests): `drop` und
            //   `anlegen_auf` nehmen die Sperre der Karte und dann das Buch;
            //   hielte `anlegen` das Buch, waehrend es auf die Karte wartet,
            //   warteten beide aufeinander. Die Reihenfolge ist ueberall: erst
            //   die Karte, dann das Buch, und das Buch nie beim Warten.
            buchen(&mut buch, index, neu as isize);
            drop(buch);
            let zurueck = |bytes: usize| {
                let mut buch = DAUERBYTES.lock().unwrap_or_else(|e| e.into_inner());
                buchen(&mut buch, index, -(bytes as isize));
            };
            let _tor = weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = k.aktivieren() {
                zurueck(neu);
                return Some(Err(e));
            }
            let reserviert = neu;
            let mut belegt: Vec<treiber::Zeiger> = Vec::new();
            let mut neu = |daten: &[u8]| -> Result<treiber::Zeiger, String> {
                let z = lager_belegen(k, daten.len())?;
                belegt.push(z);
                k.hoch(z, daten)?;
                Ok(z)
            };
            let ergebnis = match w {
                Gewichte::Int8(g) => neu(bytes_i8(g)).map(|w| (Dauerart::Int8 { w }, g.len())),
                Gewichte::Ternaer { muster, betraege } => neu(muster).and_then(|m| {
                    neu(bytes_i16(betraege)).map(|b| {
                        (
                            Dauerart::Ternaer {
                                muster: m,
                                betraege: b,
                            },
                            muster.len() + betraege.len() * 2,
                        )
                    })
                }),
                Gewichte::Vierbit { codes, gitter } => neu(codes).and_then(|c| {
                    neu(gitter).map(|g| {
                        (
                            Dauerart::Vierbit {
                                codes: c,
                                gitter: g,
                            },
                            codes.len() + gitter.len(),
                        )
                    })
                }),
            };
            match ergebnis {
                // Die Bytes sind schon gebucht (dieselbe Zahl wie `reserviert`).
                Ok((art, bytes)) => {
                    debug_assert_eq!(bytes, reserviert);
                    Some(Ok(Dauermatrix {
                        karte: k,
                        art,
                        zeilen,
                        spalten,
                        bytes,
                    }))
                }
                Err(e) => {
                    for z in belegt {
                        lager_freigeben(k, z);
                    }
                    zurueck(reserviert);
                    Some(Err(format!("{}: {e}", k.name)))
                }
            }
        }
    }

    /// **Legt die Matrix auf die Karte `karte`** (fuer den Kartenweg, der
    /// seine Matrizen selbst verteilt).
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub fn anlegen_auf(
        w: Gewichte<'_>,
        zeilen: usize,
        spalten: usize,
        karte: &Wegkarte,
    ) -> Result<Dauermatrix, String> {
        let k = karte.karte;
        let _tor = weg::tor(k.nummer);
        let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
        k.aktivieren()?;
        let mut belegt: Vec<treiber::Zeiger> = Vec::new();
        let mut neu = |daten: &[u8]| -> Result<treiber::Zeiger, String> {
            let z = lager_belegen(k, daten.len())?;
            belegt.push(z);
            k.hoch(z, daten)?;
            Ok(z)
        };
        let ergebnis = match w {
            Gewichte::Int8(g) => neu(bytes_i8(g)).map(|w| (Dauerart::Int8 { w }, g.len())),
            Gewichte::Ternaer { muster, betraege } => neu(muster).and_then(|m| {
                neu(bytes_i16(betraege)).map(|b| {
                    (
                        Dauerart::Ternaer {
                            muster: m,
                            betraege: b,
                        },
                        muster.len() + betraege.len() * 2,
                    )
                })
            }),
            Gewichte::Vierbit { codes, gitter } => neu(codes).and_then(|c| {
                neu(gitter).map(|g| {
                    (
                        Dauerart::Vierbit {
                            codes: c,
                            gitter: g,
                        },
                        codes.len() + gitter.len(),
                    )
                })
            }),
        };
        match ergebnis {
            Ok((art, bytes)) => {
                let index = verbund()
                    .karten
                    .iter()
                    .position(|c| std::ptr::eq(c, k))
                    .unwrap_or(0);
                let mut buch = DAUERBYTES.lock().unwrap_or_else(|e| e.into_inner());
                match buch.iter_mut().find(|(j, _)| *j == index) {
                    Some((_, b)) => *b += bytes,
                    None => buch.push((index, bytes)),
                }
                Ok(Dauermatrix {
                    karte: k,
                    art,
                    zeilen,
                    spalten,
                    bytes,
                })
            }
            Err(e) => {
                for z in belegt {
                    lager_freigeben(k, z);
                }
                Err(format!("{}: {e}", k.name))
            }
        }
    }

    pub fn zeilen(&self) -> usize {
        self.zeilen
    }

    pub fn spalten(&self) -> usize {
        self.spalten
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
impl Drop for Dauermatrix {
    fn drop(&mut self) {
        let k = self.karte;
        let _tor = weg::tor(k.nummer);
        let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if k.aktivieren().is_ok() {
            match self.art {
                Dauerart::Int8 { w } => lager_freigeben(k, w),
                Dauerart::Ternaer { muster, betraege } => {
                    lager_freigeben(k, muster);
                    lager_freigeben(k, betraege);
                }
                Dauerart::Vierbit { codes, gitter } => {
                    lager_freigeben(k, codes);
                    lager_freigeben(k, gitter);
                }
            }
        }
        if let Ok(mut buch) = DAUERBYTES.lock() {
            if let Some(i) = verbund().karten.iter().position(|c| std::ptr::eq(c, k)) {
                if let Some((_, b)) = buch.iter_mut().find(|(j, _)| *j == i) {
                    *b = b.saturating_sub(self.bytes);
                }
            }
        }
    }
}

/// **Ein Auftrag an eine Dauermatrix**: eine Eingabe und je Zeile der
/// Abstand fuer `umskalieren` (wie `abstaende` in [`stapel`]).
pub struct Dauerauftrag<'a> {
    pub matrix: &'a Dauermatrix,
    pub x: &'a [i16],
    pub abstaende: Vec<i8>,
}

/// **Rechnet Auftraege an Dauermatrizen**, je Karte gesammelt: Eingaben und
/// Abstaende hinauf, alle Kerne starten, einmal warten, alles herunter. Die
/// Ausgaben kommen in der Reihenfolge der Auftraege zurueck.
static DAUER_AUFRUFE: AtomicUsize = AtomicUsize::new(0);
static DAUER_NS: AtomicUsize = AtomicUsize::new(0);

/// **Wie oft und wie lange die Dauermatrizen gerechnet haben**, Wanduhr
/// samt Hinauf, Warten und Herunter: `(Aufrufe, Nanosekunden)`. Nur zum
/// Messen, keine Zahl haengt daran.
pub fn dauer_messung() -> (usize, usize) {
    (
        DAUER_AUFRUFE.load(Ordering::Relaxed),
        DAUER_NS.load(Ordering::Relaxed),
    )
}

pub fn dauer_rechnen(auftraege: &[Dauerauftrag<'_>]) -> Result<Vec<Vec<i16>>, String> {
    let beginn = std::time::Instant::now();
    let ergebnis = dauer_rechnen_ungemessen(auftraege);
    DAUER_AUFRUFE.fetch_add(1, Ordering::Relaxed);
    DAUER_NS.fetch_add(beginn.elapsed().as_nanos() as usize, Ordering::Relaxed);
    ergebnis
}

fn dauer_rechnen_ungemessen(auftraege: &[Dauerauftrag<'_>]) -> Result<Vec<Vec<i16>>, String> {
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = auftraege;
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        let mut aus: Vec<Vec<i16>> = auftraege
            .iter()
            .map(|a| vec![0i16; a.matrix.zeilen])
            .collect();
        let mut gruppen: Vec<(&'static treiber::Karte, Vec<usize>)> = Vec::new();
        for (i, a) in auftraege.iter().enumerate() {
            if a.x.len() != a.matrix.spalten || a.abstaende.len() != a.matrix.zeilen {
                return Err(format!(
                    "Auftrag {i}: Eingabe oder Abstaende passen nicht zur Matrix"
                ));
            }
            match gruppen
                .iter_mut()
                .find(|(k, _)| std::ptr::eq(*k, a.matrix.karte))
            {
                Some((_, v)) => v.push(i),
                None => gruppen.push((a.matrix.karte, vec![i])),
            }
        }
        let mut ziele: Vec<Option<&mut Vec<i16>>> = aus.iter_mut().map(Some).collect();
        let arbeit: Vec<Kartenarbeit<'_>> = gruppen
            .into_iter()
            .map(|(k, ii)| {
                (
                    k,
                    ii.into_iter()
                        .map(|i| (i, ziele[i].take().expect("jeder Auftrag einmal")))
                        .collect(),
                )
            })
            .collect();
        // ⚑ Eine Karte rechnet im eigenen Faden: Ein neuer Faden je Aufruf
        //   kostete mehr als manche Runde.
        let ergebnisse: Vec<Result<(), String>> = if arbeit.len() == 1 {
            arbeit
                .into_iter()
                .map(|(k, teile)| dauer_auf_karte(k, auftraege, teile))
                .collect()
        } else {
            std::thread::scope(|bereich| {
                let laeufe: Vec<_> = arbeit
                    .into_iter()
                    .map(|(k, teile)| bereich.spawn(move || dauer_auf_karte(k, auftraege, teile)))
                    .collect();
                laeufe
                    .into_iter()
                    .map(|l| {
                        l.join()
                            .unwrap_or_else(|_| Err("ein Faden der Karten brach ab".into()))
                    })
                    .collect()
            })
        };
        for e in ergebnisse {
            e?;
        }
        GERECHNET.fetch_add(1, Ordering::Relaxed);
        Ok(aus)
    }
}

/// Die Auftraege einer Karte: je Auftrag seine Nummer und sein Ziel.
#[cfg(any(feature = "cuda", feature = "rocm"))]
type Kartenarbeit<'z> = (&'static treiber::Karte, Vec<(usize, &'z mut Vec<i16>)>);

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn dauer_auf_karte(
    k: &treiber::Karte,
    auftraege: &[Dauerauftrag<'_>],
    teile: Vec<(usize, &mut Vec<i16>)>,
) -> Result<(), String> {
    // ⚑ **Ein Kernstart je Karte** (`myl_mv_sammel`, 2026-12-13): Die
    //   Auftragstabelle, die Eingaben und die Abstaende liegen hintereinander
    //   in einem Puffer und gehen mit einer Kopie hinauf; die Ausgaben kommen
    //   mit einer herunter. Vorher ein Start je Matrix, beim Gemisch rund 27
    //   je Runde.
    let tabelle = ausgerichtet(teile.len() * Sammelauftrag::BYTES);
    let mut lagen = Vec::with_capacity(teile.len());
    let (mut gein, mut gaus) = (tabelle, 0usize);
    for (i, _) in &teile {
        let a = &auftraege[*i];
        let x = gein;
        gein += ausgerichtet(a.x.len() * 2);
        let ab = gein;
        gein += ausgerichtet(a.matrix.zeilen);
        lagen.push((x, ab, gaus));
        gaus += ausgerichtet(a.matrix.zeilen * 2);
    }
    let _tor = weg::tor(k.nummer);
    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let v = &mut *vorrat;
    let pe = k.mindestens(&mut v.eingaben, gein)?;
    let po = k.mindestens(&mut v.ausgaben, gaus)?;
    let mut hinauf = vec![0u8; gein];
    let mut block0 = 0usize;
    for (n, ((i, _), (x, ab, o))) in teile.iter().zip(&lagen).enumerate() {
        let a = &auftraege[*i];
        hinauf[*x..*x + a.x.len() * 2].copy_from_slice(bytes_i16(a.x));
        hinauf[*ab..*ab + a.abstaende.len()].copy_from_slice(bytes_i8(&a.abstaende));
        let (art, w, hilf) = match a.matrix.art {
            Dauerart::Int8 { w } => (0, w, 0),
            Dauerart::Ternaer { muster, betraege } => (1, muster, betraege),
            Dauerart::Vierbit { codes, gitter } => (2, codes, gitter),
        };
        let eintrag = Sammelauftrag {
            w,
            hilf,
            x: pe + *x as u64,
            abstaende: pe + *ab as u64,
            aus: po + *o as u64,
            zeilen: i32::try_from(a.matrix.zeilen).map_err(|_| "zu viele Zeilen".to_string())?,
            spalten: i32::try_from(a.matrix.spalten).map_err(|_| "zu viele Spalten".to_string())?,
            art,
            block0: i32::try_from(block0).map_err(|_| "zu viele Fadengruppen".to_string())?,
        };
        eintrag.schreiben(&mut hinauf[n * Sammelauftrag::BYTES..(n + 1) * Sammelauftrag::BYTES]);
        block0 += a
            .matrix
            .zeilen
            .div_ceil(treiber::sammel_zeilen(art, a.matrix.spalten));
    }
    k.hoch(pe, &hinauf)?;
    k.starten_sammel(pe, teile.len(), block0)?;
    k.warten()?;
    let mut herunter = vec![0u8; gaus];
    k.runter(&mut herunter, po)?;
    for ((i, ziel), (_, _, lo)) in teile.into_iter().zip(&lagen) {
        let n = auftraege[i].matrix.zeilen;
        bytes_i16_mut(ziel).copy_from_slice(&herunter[*lo..*lo + n * 2]);
        k.zeilen.fetch_add(n, Ordering::Relaxed);
    }
    k.teile.fetch_add(lagen.len(), Ordering::Relaxed);
    Ok(())
}

/// **Ein Auftrag des Sammelkerns** (`MylAuftrag` in `kerne.cu`): Adressen auf
/// der Karte, Masse, Art (0 int8, 1 ternaer, 2 vier Bit) und die erste
/// Fadengruppe. Little-endian, 56 Byte, Felder in der Reihenfolge der
/// Struktur ohne Polster.
#[cfg(any(feature = "cuda", feature = "rocm"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sammelauftrag {
    pub w: u64,
    pub hilf: u64,
    pub x: u64,
    pub abstaende: u64,
    pub aus: u64,
    pub zeilen: i32,
    pub spalten: i32,
    pub art: i32,
    pub block0: i32,
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
impl Sammelauftrag {
    pub const BYTES: usize = 56;

    pub fn schreiben(&self, ziel: &mut [u8]) {
        for (n, v) in [self.w, self.hilf, self.x, self.abstaende, self.aus]
            .iter()
            .enumerate()
        {
            ziel[8 * n..8 * n + 8].copy_from_slice(&v.to_le_bytes());
        }
        for (n, v) in [self.zeilen, self.spalten, self.art, self.block0]
            .iter()
            .enumerate()
        {
            ziel[40 + 4 * n..44 + 4 * n].copy_from_slice(&v.to_le_bytes());
        }
    }

    pub fn lesen(q: &[u8]) -> Sammelauftrag {
        let u = |n: usize| u64::from_le_bytes(q[8 * n..8 * n + 8].try_into().expect("8 Byte"));
        let i =
            |n: usize| i32::from_le_bytes(q[40 + 4 * n..44 + 4 * n].try_into().expect("4 Byte"));
        Sammelauftrag {
            w: u(0),
            hilf: u(1),
            x: u(2),
            abstaende: u(3),
            aus: u(4),
            zeilen: i(0),
            spalten: i(1),
            art: i(2),
            block0: i(3),
        }
    }
}

// ── Der Zustand einer rekurrenten Ebene auf der Karte (Stufe 2b) ──────

/// **Der Zustand einer rekurrenten Ebene dauerhaft auf einer Karte**
/// (12.99i, Stufe 2b, 2026-12-13): alle Koepfe, je Kopf `sd * wd` Werte in
/// int64, fortgeschrieben mit `myl_zustand_schritt`, Bit fuer Bit wie
/// `zustandsschicht::schritte_fenster` mit einem Token.
///
/// ⛔️ **Solange sie lebt, gilt sie, und nicht die Kopie auf der CPU.** Wer
/// sie haelt (der Zustandsspeicher der Laufzeit), holt den Stand mit
/// [`Zustandskarte::herunter`] zurueck, bevor die CPU den Zustand liest
/// oder schreibt, und verwirft sie dann.
pub struct Zustandskarte {
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    karte: &'static treiber::Karte,
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    werte: treiber::Zeiger,
    /// Das Faltungsfenster derselben Ebene, falls es auch hier liegt
    /// ([`Zustandskarte::fenster_hinauf`]): Adresse und die Kanalbereiche
    /// `(Anfang, Anzahl)` des ganzen Fensters, hintereinander hier abgelegt.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    fenster: Option<(treiber::Zeiger, Vec<(usize, usize)>)>,
    koepfe: usize,
    sd: usize,
    wd: usize,
}

impl std::fmt::Debug for Zustandskarte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Zustandskarte({} Koepfe zu {} x {})",
            self.koepfe, self.sd, self.wd
        )
    }
}

impl Zustandskarte {
    /// **Legt die Zustaende einer Ebene auf eine Karte.** `None`: keine Karte
    /// darf rechnen (oder `MYL_GPU_ZUSTAND=0`, `MYL_GPU_AB=0`), oder die Masse
    /// passen nicht zum Kern; `Some(Err)`: das Hochladen scheiterte.
    pub fn anlegen(
        zustaende: &[crate::zustandsschicht::Zustand],
    ) -> Option<Result<Zustandskarte, String>> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = zustaende;
            None
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            let k = verbund().karten.iter().find(|k| k.darf_rechnen())?;
            Self::anlegen_auf_karte(zustaende, k)
        }
    }

    /// **Wie [`Zustandskarte::anlegen`], auf der Karte `karte`** (fuer den
    /// Kartenweg zu zweit: jede Karte haelt ihre Koepfe).
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub fn anlegen_auf(
        zustaende: &[crate::zustandsschicht::Zustand],
        karte: &Wegkarte,
    ) -> Option<Result<Zustandskarte, String>> {
        Self::anlegen_auf_karte(zustaende, karte.karte)
    }

    #[cfg(any(feature = "cuda", feature = "rocm"))]
    fn anlegen_auf_karte(
        zustaende: &[crate::zustandsschicht::Zustand],
        k: &'static treiber::Karte,
    ) -> Option<Result<Zustandskarte, String>> {
        {
            if std::env::var("MYL_GPU_ZUSTAND").is_ok_and(|v| v.trim() == "0") || schwelle() == 0 {
                return None;
            }
            let erster = zustaende.first()?;
            let (sd, wd) = (erster.schluessel_dim, erster.wert_dim);
            if wd == 0
                || wd > 1024
                || sd == 0
                || zustaende
                    .iter()
                    .any(|z| z.schluessel_dim != sd || z.wert_dim != wd)
            {
                return None;
            }
            let _tor = weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = k.aktivieren() {
                return Some(Err(e));
            }
            let mut roh: Vec<u8> = Vec::with_capacity(zustaende.len() * sd * wd * 8);
            for z in zustaende {
                for w in z.werte() {
                    roh.extend_from_slice(&w.to_le_bytes());
                }
            }
            let werte = match k.belegen(roh.len()) {
                Ok(z) => z,
                Err(e) => return Some(Err(e)),
            };
            if let Err(e) = k.hoch(werte, &roh) {
                k.freigeben(werte);
                return Some(Err(e));
            }
            Some(Ok(Zustandskarte {
                karte: k,
                werte,
                fenster: None,
                koepfe: zustaende.len(),
                sd,
                wd,
            }))
        }
    }

    /// **Ein Schritt fuer ein Token**: `q` und `k` je Schluesselkopf (`sd`
    /// Werte), `v` je Wertkopf (`wd`), `g` und `beta` je Wertkopf; Wertkopf
    /// `h` liest den Schluesselkopf `h / faecher`. Rueckgabe wie eine Zeile
    /// von `schritte_fenster`: die Ausgaben aller Koepfe hintereinander und
    /// je Kopf seine Skala.
    pub fn schritt(
        &self,
        q: &[i16],
        k: &[i16],
        v: &[i16],
        g: &[i64],
        beta: &[i16],
        faecher: usize,
    ) -> Result<(Vec<i16>, Vec<u8>), String> {
        let (h, sd, wd) = (self.koepfe, self.sd, self.wd);
        if faecher == 0
            || h % faecher != 0
            || q.len() != h / faecher * sd
            || k.len() != q.len()
            || v.len() != h * wd
            || g.len() != h
            || beta.len() != h
        {
            return Err("die Eingaben passen nicht zum Zustand".into());
        }
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            Err("ohne Karte uebersetzt".into())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            zustand_schritt_auf(
                self.karte,
                self.werte,
                (h, sd, wd),
                q,
                k,
                v,
                g,
                beta,
                faecher,
            )
        }
    }

    /// **Holt den Stand zurueck** in die Zustaende der CPU (dieselbe Zahl
    /// und Groesse wie beim Anlegen).
    pub fn herunter(
        &self,
        zustaende: &mut [crate::zustandsschicht::Zustand],
    ) -> Result<(), String> {
        if zustaende.len() != self.koepfe
            || zustaende
                .iter()
                .any(|z| z.schluessel_dim != self.sd || z.wert_dim != self.wd)
        {
            return Err("die Zustaende passen nicht zur Karte".into());
        }
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            Err("ohne Karte uebersetzt".into())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            let n = self.sd * self.wd * 8;
            let mut roh = vec![0u8; self.koepfe * n];
            {
                let _tor = weg::tor(self.karte.nummer);
                let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
                self.karte.aktivieren()?;
                self.karte.runter(&mut roh, self.werte)?;
            }
            // ⚑ Als Bytes kopiert (2026-12-25; vorher Wert fuer Wert aus
            //   little-endian, dieselben Zahlen auf jeder Maschine mit CUDA
            //   oder ROCm, siehe `bytes_i16`).
            for (z, stueck) in zustaende.iter_mut().zip(roh.chunks_exact(n)) {
                bytes_i64_mut(z.werte_mut()).copy_from_slice(stueck);
            }
            Ok(())
        }
    }

    /// **Einen Stand in die vorhandenen Puffer** (2026-12-25, Merkpunkte des
    /// Stromwegs): die Zustaende und, wo eins auf der Karte liegt, das
    /// Faltungsfenster in seinen Kanalbereichen hinauf, ohne neu zu belegen.
    /// Die Adressen bleiben, also gelten aufgenommene Ablaeufe weiter;
    /// vorher wurde der Zustand beim Zurueckgehen auf einen Merkpunkt
    /// freigegeben und beim naechsten Schritt neu belegt und hochgeladen.
    pub fn ueberschreiben(
        &self,
        zustaende: &[crate::zustandsschicht::Zustand],
        fenster: &crate::faltung::Faltungsfenster,
    ) -> Result<(), String> {
        if zustaende.len() != self.koepfe
            || zustaende
                .iter()
                .any(|z| z.schluessel_dim != self.sd || z.wert_dim != self.wd)
        {
            return Err("die Zustaende passen nicht zur Karte".into());
        }
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = fenster;
            Err("ohne Karte uebersetzt".into())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            let mut roh: Vec<u8> = Vec::with_capacity(self.koepfe * self.sd * self.wd * 8);
            for z in zustaende {
                roh.extend_from_slice(bytes_i64(z.werte()));
            }
            let mut roh_f: Vec<u8> = Vec::new();
            if let Some((_, bereiche)) = self.fenster.as_ref() {
                let breite = crate::faltung::KERN - 1;
                for &(a, n) in bereiche {
                    if a + n > fenster.kanaele {
                        return Err("ein Kanalbereich liegt ausserhalb des Fensters".into());
                    }
                    roh_f.extend_from_slice(bytes_i16(&fenster.werte()[a * breite..(a + n) * breite]));
                }
            }
            let _tor = weg::tor(self.karte.nummer);
            let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
            self.karte.aktivieren()?;
            self.karte.hoch(self.werte, &roh)?;
            if let Some((z, _)) = self.fenster.as_ref() {
                self.karte.hoch(*z, &roh_f)?;
            }
            Ok(())
        }
    }

    /// **Legt das Faltungsfenster der Ebene dazu** (fuer den Kartenweg); ab
    /// da gilt auch das Fenster hier. Liegt es schon hier, geschieht nichts.
    pub fn fenster_hinauf(&mut self, f: &crate::faltung::Faltungsfenster) -> Result<(), String> {
        self.fenster_hinauf_bereiche(f, &[(0, f.kanaele)])
    }

    /// **Legt die Kanalbereiche `bereiche` des Fensters dazu**, hintereinander
    /// (fuer den Kartenweg zu zweit: die Kanaele der eigenen Koepfe).
    pub fn fenster_hinauf_bereiche(
        &mut self,
        f: &crate::faltung::Faltungsfenster,
        bereiche: &[(usize, usize)],
    ) -> Result<(), String> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = (f, bereiche);
            Err("ohne Karte uebersetzt".into())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            if self.fenster.is_some() {
                return Ok(());
            }
            let breite = crate::faltung::KERN - 1;
            let mut roh: Vec<u8> = Vec::new();
            for &(a, n) in bereiche {
                if a + n > f.kanaele {
                    return Err("ein Kanalbereich liegt ausserhalb des Fensters".into());
                }
                roh.extend_from_slice(bytes_i16(&f.werte()[a * breite..(a + n) * breite]));
            }
            let _tor = weg::tor(self.karte.nummer);
            let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
            self.karte.aktivieren()?;
            let z = self.karte.belegen(roh.len().max(2))?;
            if let Err(e) = self.karte.hoch(z, &roh) {
                self.karte.freigeben(z);
                return Err(e);
            }
            self.fenster = Some((z, bereiche.to_vec()));
            Ok(())
        }
    }

    /// Wie viele Koepfe hier liegen.
    pub fn koepfe(&self) -> usize {
        self.koepfe
    }

    /// Ob das Faltungsfenster hier liegt.
    pub fn hat_fenster(&self) -> bool {
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            self.fenster.is_some()
        }
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            false
        }
    }

    /// **Holt das Faltungsfenster zurueck** und gibt es hier frei; der Zustand
    /// bleibt. Ohne Fenster hier geschieht nichts.
    pub fn fenster_herunter(
        &mut self,
        f: &mut crate::faltung::Faltungsfenster,
    ) -> Result<(), String> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = f;
            Ok(())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            let Some(z) = self.fenster.as_ref().map(|(z, _)| *z) else {
                return Ok(());
            };
            self.fenster_lesen(f)?;
            let _tor = weg::tor(self.karte.nummer);
            let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
            self.karte.aktivieren()?;
            self.karte.freigeben(z);
            self.fenster = None;
            Ok(())
        }
    }

    /// **Liest das Faltungsfenster**, ohne es hier freizugeben (fuer einen
    /// Klon). Ohne Fenster hier geschieht nichts.
    pub fn fenster_lesen(&self, f: &mut crate::faltung::Faltungsfenster) -> Result<(), String> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = f;
            Ok(())
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            let Some((z, bereiche)) = self.fenster.as_ref() else {
                return Ok(());
            };
            let breite = crate::faltung::KERN - 1;
            let n: usize = bereiche.iter().map(|&(_, n)| n).sum();
            let mut roh = vec![0i16; n * breite];
            {
                let _tor = weg::tor(self.karte.nummer);
                let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
                self.karte.aktivieren()?;
                self.karte.runter(bytes_i16_mut(&mut roh), *z)?;
            }
            let mut stelle = 0;
            for &(a, n) in bereiche {
                if a + n > f.kanaele {
                    return Err("das Fenster passt nicht zur Karte".into());
                }
                f.werte_mut()[a * breite..(a + n) * breite]
                    .copy_from_slice(&roh[stelle..stelle + n * breite]);
                stelle += n * breite;
            }
            Ok(())
        }
    }

    /// **Die Adressen fuer den Kartenweg**: Zustand und (falls hier)
    /// Fenster, auf der Karte [`Zustandskarte::wegkarte`].
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub fn wegadressen(&self) -> (u64, Option<u64>) {
        (self.werte, self.fenster.as_ref().map(|(z, _)| *z))
    }

    /// Die Karte, auf der der Zustand liegt.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub fn wegkarte(&self) -> Wegkarte {
        Wegkarte { karte: self.karte }
    }
}

/// **Ein Zustandsschritt auf der Karte `k`** mit dem Zustand bei `werte`
/// (`masse` = Koepfe, `sd`, `wd`); fuer [`Zustandskarte::schritt`] und die
/// Selbstpruefung.
#[cfg(any(feature = "cuda", feature = "rocm"))]
#[allow(clippy::too_many_arguments)]
fn zustand_schritt_auf(
    k_: &treiber::Karte,
    werte: treiber::Zeiger,
    masse: (usize, usize, usize),
    q: &[i16],
    k: &[i16],
    v: &[i16],
    g: &[i64],
    beta: &[i16],
    faecher: usize,
) -> Result<(Vec<i16>, Vec<u8>), String> {
    use crate::zustandsschicht as zk;
    let (h, sd, wd) = masse;

    let lq = 0usize;
    let lk = lq + ausgerichtet(q.len() * 2);
    let lv = lk + ausgerichtet(k.len() * 2);
    let lg = lv + ausgerichtet(v.len() * 2);
    let lb = lg + ausgerichtet(g.len() * 8);
    let gesamt = lb + ausgerichtet(beta.len() * 2);
    let mut hinauf = vec![0u8; gesamt];
    hinauf[lq..lq + q.len() * 2].copy_from_slice(bytes_i16(q));
    hinauf[lk..lk + k.len() * 2].copy_from_slice(bytes_i16(k));
    hinauf[lv..lv + v.len() * 2].copy_from_slice(bytes_i16(v));
    for (i, w) in g.iter().enumerate() {
        hinauf[lg + 8 * i..lg + 8 * i + 8].copy_from_slice(&w.to_le_bytes());
    }
    hinauf[lb..lb + beta.len() * 2].copy_from_slice(bytes_i16(beta));
    let la = ausgerichtet(h * wd * 2);
    let gaus = la + ausgerichtet(h * 4);
    let ganz = |n: u32| n as i32;
    let _tor = weg::tor(k_.nummer);
    let mut vorrat = k_.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k_.aktivieren()?;
    let vr = &mut *vorrat;
    let pe = k_.mindestens(&mut vr.eingaben, gesamt)?;
    let po = k_.mindestens(&mut vr.ausgaben, gaus)?;
    k_.hoch(pe, &hinauf)?;
    let zahlen = [
        i32::try_from(sd).map_err(|e| e.to_string())?,
        i32::try_from(wd).map_err(|e| e.to_string())?,
        i32::try_from(faecher).map_err(|e| e.to_string())?,
        ganz(zk::ZERFALL_FRAC),
        ganz(zk::ZUSTAND_FRAC + zk::NORM_FRAC - zk::INTERN_FRAC),
        ganz(zk::INTERN_FRAC - zk::WERT_FRAC),
        ganz(zk::WERT_FRAC),
        ganz(zk::ZUSTAND_FRAC - zk::NORM_FRAC - zk::INTERN_FRAC),
        ganz(zk::ZUSTAND_FRAC + zk::NORM_FRAC),
    ];
    let zeiger = [
        werte,
        pe + lq as u64,
        pe + lk as u64,
        pe + lv as u64,
        pe + lg as u64,
        pe + lb as u64,
        po,
        po + la as u64,
    ];
    // Bis zu vier Zeilengruppen je Spalte (`kerne.cu`); der C++-Nachbau
    // rechnet mit einer, also sind beide Formen geprueft.
    let gruppen_y = (1024 / wd.max(1)).clamp(1, 4) as u32;
    k_.starten_allgemein(
        treiber::Allgemein::Zustandsschritt,
        &zeiger,
        &zahlen,
        (h as u32, 1),
        (wd as u32, gruppen_y),
    )?;
    k_.warten()?;
    let mut herunter = vec![0u8; gaus];
    k_.runter(&mut herunter, po)?;
    let mut aus = vec![0i16; h * wd];
    bytes_i16_mut(&mut aus).copy_from_slice(&herunter[..h * wd * 2]);
    let fracs = (0..h)
        .map(|i| {
            let f = i32::from_le_bytes(
                herunter[la + 4 * i..la + 4 * i + 4]
                    .try_into()
                    .expect("4 Byte"),
            );
            u8::try_from(f).map_err(|_| format!("Kopf {i}: Skala {f} ausserhalb"))
        })
        .collect::<Result<Vec<u8>, String>>()?;
    Ok((aus, fracs))
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
impl Drop for Zustandskarte {
    fn drop(&mut self) {
        let _tor = weg::tor(self.karte.nummer);
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if self.karte.aktivieren().is_ok() {
            self.karte.freigeben(self.werte);
            if let Some((z, _)) = self.fenster.as_ref() {
                self.karte.freigeben(*z);
            }
        }
    }
}

#[cfg(test)]
mod proben {
    use super::*;

    /// ⚑ **Das Teillager trennt die Matrizen und gibt Bloecke zurueck**: drei
    /// Matrizen dicht in einem Block rechnen dieselben Zahlen wie vorher,
    /// auch nachdem eine gegangen und eine neue an ihre Stelle gekommen ist;
    /// mit der letzten geht der Block. Ohne Karte gibt es nichts zu pruefen.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[test]
    fn das_teillager_trennt_und_gibt_zurueck() {
        let Some(karte) = Wegkarte::alle().into_iter().next() else {
            return;
        };
        let (zeilen, spalten) = (64usize, 256usize);
        let gewicht = |saat: i32| -> Vec<i8> {
            (0..(zeilen * spalten) as i32)
                .map(|i| ((i * 37 + saat * 101) % 255 - 127) as i8)
                .collect()
        };
        let x: Vec<i16> = (0..spalten as i32)
            .map(|i| ((i * 13) % 401 - 200) as i16)
            .collect();
        let rechne = |m: &Dauermatrix| -> Vec<Vec<i16>> {
            dauer_rechnen(&[Dauerauftrag {
                matrix: m,
                x: &x,
                abstaende: vec![8; zeilen],
            }])
            .expect("rechnen")
        };
        let index = karten_index(karte.karte);
        let bloecke = || {
            LAGER
                .lock()
                .unwrap()
                .iter()
                .filter(|b| b.karte == index)
                .count()
        };
        let vorher = bloecke();
        let (wa, wb, wc) = (gewicht(1), gewicht(2), gewicht(3));
        let a = Dauermatrix::anlegen_auf(Gewichte::Int8(&wa), zeilen, spalten, &karte).expect("a");
        let b = Dauermatrix::anlegen_auf(Gewichte::Int8(&wb), zeilen, spalten, &karte).expect("b");
        let c = Dauermatrix::anlegen_auf(Gewichte::Int8(&wc), zeilen, spalten, &karte).expect("c");
        let (ra, rb, rc) = (rechne(&a), rechne(&b), rechne(&c));
        assert_ne!(ra, rb, "verschiedene Gewichte, verschiedene Summen");
        drop(a);
        let a2 =
            Dauermatrix::anlegen_auf(Gewichte::Int8(&wa), zeilen, spalten, &karte).expect("a2");
        assert_eq!(rechne(&a2), ra);
        assert_eq!(rechne(&b), rb);
        assert_eq!(rechne(&c), rc);
        drop((a2, b, c));
        assert_eq!(bloecke(), vorher, "mit der letzten Matrix geht ihr Block");
    }

    /// ⚑ **Die Auswahl versteht beide Formen.**
    #[test]
    fn die_auswahl_nennt_karten() {
        assert!(gewaehlt("0,2", Hersteller::Nvidia, 2));
        assert!(gewaehlt("0, 2", Hersteller::Amd, 0));
        assert!(!gewaehlt("0,2", Hersteller::Nvidia, 1));
        assert!(gewaehlt("cuda:1", Hersteller::Nvidia, 1));
        assert!(!gewaehlt("cuda:1", Hersteller::Amd, 1));
        assert!(gewaehlt("rocm:0,cuda:3", Hersteller::Amd, 0));
    }

    /// ⚑ **Ohne Karte rechnet die CPU**, und die Meldung sagt warum. Auf der
    /// Entwicklungsmaschine gibt es keine Karte.
    #[test]
    fn ohne_karte_kommt_none_und_ein_grund() {
        if verfuegbar() {
            return;
        }
        let w = [1i8; 4];
        let x = [1i16; 2];
        let xs: Vec<&[i16]> = vec![&x; 32];
        assert!(stapel(&xs, &w, 2, &[0, 0], 0, &|_| 0).is_none());
        assert!(!nimmt(1_000));
        let grund = nicht_verfuegbar_weil().expect("ohne Karte ein Grund");
        assert!(!grund.is_empty());
    }

    /// ⛔️ **Auf einer Maschine mit Karte scheitert die Pruefung, wenn eine
    /// Karte die Selbstpruefung nicht bestanden hat.** Im Betrieb faellt
    /// sie nur heraus und die anderen rechnen weiter; eine Pruefung, die
    /// dabei gruen bliebe, liesse genau diesen Fund unbemerkt. Ohne Karte
    /// gibt es nichts zu pruefen, und das steht in der Ausgabe.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[test]
    fn jede_gefundene_karte_besteht_die_selbstpruefung() {
        let v = verbund();
        // 📌 Auch eine Karte, deren Kerne nicht uebersetzen (2026-12-13:
        //   `__int128` ohne `--device-int128`), faellt sonst still heraus,
        //   und die Probe war gruen, obwohl keine Karte etwas prueft.
        let gescheitert: Vec<&String> = v
            .gruende
            .iter()
            .filter(|g| g.contains("Selbstpruefung") || g.contains("uebersetzbar"))
            .collect();
        assert!(gescheitert.is_empty(), "{gescheitert:?}");
        if v.karten.is_empty() {
            eprintln!(
                "ohne Karte nichts geprueft: {}",
                nicht_verfuegbar_weil().unwrap_or_default()
            );
        }
        for k in &v.karten {
            eprintln!(
                "bestanden: {} Karte {} ({}, {})",
                k.hersteller.rechenweg(),
                k.nummer,
                k.name,
                k.architektur
            );
        }
    }

    /// ⛔️ **Ein neuer Puffer ist ganz null** (`Wegkarte::puffer`, 2026-12-18:
    /// seit `Karte::nullen` auf der Karte genullt statt hinaufgeladen). Der
    /// alte Inhalt wird vor jedem neuen Anlegen mit Muell beschrieben, damit
    /// ein wiederverwendeter Speicher auffaellt; die Groessen treffen auch
    /// eine, die kein Vielfaches von vier ist.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[test]
    fn ein_neuer_puffer_ist_ganz_null() {
        for k in Wegkarte::alle() {
            for bytes in [8usize, 4099, 3 << 20] {
                for runde in 0..3 {
                    let p = k.puffer(bytes).expect("Puffer");
                    let mut aus = vec![0xffu8; bytes];
                    p.runter(0, &mut aus).expect("herunter");
                    let erste = aus.iter().position(|&b| b != 0);
                    assert!(
                        erste.is_none(),
                        "{k:?}, {bytes} Bytes, Runde {runde}: Byte {erste:?} nicht null"
                    );
                    p.hoch(0, &vec![0xab; bytes]).expect("hinauf");
                }
            }
        }
    }

    /// ⚑ **Jede Schreibweise einer PCI-Adresse wird dieselbe.**
    #[test]
    fn pci_adressen_werden_gleich_geschrieben() {
        for roh in [
            "0000:3B:00.0",
            "00000000:3b:00.0",
            "3b:00.0",
            " 0000:3b:00.0\n",
        ] {
            assert_eq!(pci_normal(roh), "0000:3b:00.0", "{roh:?}");
        }
        assert_eq!(pci_normal("0001:C1:1F.7"), "0001:c1:1f.7");
        assert_eq!(pci_normal("Unsinn"), "unsinn");
    }

    /// ⚑ **Der Schalter je Karte merkt sich den Wunsch** in jeder
    /// Schreibweise der Adresse, und an hebt aus wieder auf.
    #[test]
    fn der_schalter_je_karte_kehrt_zurueck() {
        let adresse = "0000:7F:00.0";
        assert!(karte_an(adresse));
        karte_setzen(adresse, false);
        assert!(!karte_an("0000:7f:00.0"));
        karte_setzen("0000:7f:00.0", false);
        karte_setzen(adresse, true);
        assert!(karte_an(adresse), "zweimal aus, einmal an: muss an sein");
    }

    /// ⚑ **Ein Schalter je Hersteller**, an und wieder an.
    #[test]
    fn der_schalter_kehrt_zurueck() {
        for h in [Hersteller::Nvidia, Hersteller::Amd] {
            let vorher = hersteller_an(h);
            hersteller_setzen(h, false);
            assert!(!hersteller_an(h));
            hersteller_setzen(h, vorher);
            assert_eq!(hersteller_an(h), vorher);
        }
    }
}
