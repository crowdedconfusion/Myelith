//! **Die kausale Faltung der Zustandsschicht**, tiefenweise und ganzzahlig.
//!
//! Vor der Rekurrenz laeuft `q`, `k` und `v` gemeinsam durch eine
//! Faltung ueber [`KERN`] Stellen, je Kanal getrennt (tiefenweise, in der
//! Vorlage `groups = kanaele`), gefolgt von SiLU:
//!
//! ```text
//! aus[c][t] = silu( Summe_j  w[c][j] * ein[c][t - (KERN-1) + j] )
//! ```
//!
//! ⚑ **Tiefenweise heisst: kein Mischen ueber Kanaele.** Jeder Kanal hat
//! seine eigenen [`KERN`] Gewichte, und die Faltung ist damit kein GEMM,
//! sondern `kanaele` kleine Skalarprodukte. Beim grossen Modell sind es
//! 8192 Kanaele mal vier Stellen.
//!
//! # ⚑ Warum ein Fenster und keine zweite Fassung fuer den Vorlauf
//!
//! Die Faltung braucht die letzten `KERN - 1` Eingaenge. Beim Dekodieren
//! kommt je Aufruf ein Token, also muss der Rest irgendwo stehen; das ist
//! das [`Faltungsfenster`].
//!
//! ⛔️ **Es gibt bewusst nur diesen einen Weg.** Ein Vorlauf, der die
//! ganze Folge auf einmal faltet, waere schneller und **eine zweite
//! Umsetzung derselben Rechnung**. Genau dort entstehen Unterschiede
//! zwischen Vorlauf und Dekodieren, die niemand sieht, weil beide fuer
//! sich plausibel aussehen. Der Vorlauf ruft deshalb dieselbe Funktion in
//! einer Schleife.
//!
//! # ⚠️ Der Anfang einer Folge ist null und nicht der erste Wert
//!
//! Die Vorlage faltet mit `padding = KERN - 1`, fuellt also links mit
//! Nullen. Ein leeres Fenster traegt deshalb Nullen; eine Fortsetzung mit
//! dem ersten Wert waere eine andere Schicht.

use crate::fixed_point::clamp_i16_from_i64;
use crate::integer_math::silu_zerlegt;

/// Die Breite des Faltungskerns.
///
/// ⚑ **Als Konstante und nicht als Feld**, weil das Fenster sonst je
/// Kanal eine variable Laenge haette und die Schleife unten ihre
/// Grenzen zur Laufzeit holen muesste. Traegt ein Modell einen anderen
/// Kern, faellt die Zusicherung in [`Faltungsfenster::leer`] auf, statt
/// still falsch zu rechnen.
pub const KERN: usize = 4;

/// **Die letzten `KERN - 1` Eingaenge je Kanal.**
///
/// ⚑ **Aelteste zuerst**, damit die Schleife unten in derselben
/// Richtung laeuft wie die Gewichte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faltungsfenster {
    pub kanaele: usize,
    werte: Vec<i16>,
}

impl Faltungsfenster {
    /// Ein leeres Fenster, wie es am Anfang einer Folge steht.
    pub fn leer(kanaele: usize, kern: usize) -> Self {
        assert_eq!(
            kern, KERN,
            "dieses Modul rechnet einen Kern von {KERN} Stellen, nicht {kern}"
        );
        Self {
            kanaele,
            werte: vec![0; kanaele * (KERN - 1)],
        }
    }

    /// Ein einzelner gemerkter Eingang, `alter = 0` ist der aelteste.
    #[inline]
    pub fn get(&self, kanal: usize, alter: usize) -> i16 {
        self.werte[kanal * (KERN - 1) + alter]
    }

    /// Setzt einen gemerkten Eingang. Fuer Proben und fuer das
    /// Wiederherstellen nach einer Uebernahme.
    #[inline]
    pub fn set(&mut self, kanal: usize, alter: usize, wert: i16) {
        self.werte[kanal * (KERN - 1) + alter] = wert;
    }

    /// Die Werte am Stueck, je Kanal `KERN - 1` (fuer die Karte).
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) fn werte(&self) -> &[i16] {
        &self.werte
    }

    /// Dasselbe zum Ueberschreiben (Rueckweg von der Karte).
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) fn werte_mut(&mut self) -> &mut [i16] {
        &mut self.werte
    }

    /// Alles auf null, wie am Anfang einer Folge.
    pub fn leeren(&mut self) {
        self.werte.iter_mut().for_each(|w| *w = 0);
    }
}

/// **Ein Schritt der Faltung**, fuer ein Token ueber alle Kanaele.
///
/// `ein` liegt in `2^-ein_frac`, `gewicht` ist int8 mit einer Schiebung
/// je Kanal, und `aus` kommt in `2^-aus_frac`.
///
/// ⚑ **Die Gewichte liegen zeilenweise je Kanal**
/// (`gewicht[c * KERN + j]`), und `j = 0` gehoert zum **aeltesten**
/// Eingang. Dieselbe Richtung wie im Fenster.
///
/// ⚠️ **Das Fenster wird am Ende fortgeschrieben, nicht am Anfang.** Der
/// aktuelle Eingang gehoert in die Summe dieses Schritts; wer zuerst
/// schiebt, rechnet um eine Stelle versetzt.
#[allow(clippy::too_many_arguments)]
pub fn schritt(
    fenster: &mut Faltungsfenster,
    ein: &[i16],
    gewicht: &[i8],
    w_schiebungen: &[u8],
    ein_frac: u8,
    sigmoid_lut: &[i16],
    sigmoid_versatz: i16,
    sigmoid_ein_frac: u8,
    sigmoid_aus_frac: u8,
    // **Eine Ausgangsskala je Kanal** (Fund 421). Abfrage, Schluessel
    // und Wert kommen aus einer Matrixmultiplikation, sind aber drei
    // Groessen: `q` und `k` werden gleich darauf auf Einheitslaenge
    // gebracht und brauchen Aufloesung, `v` traegt als einziges eine
    // Groesse. Eine gemeinsame Skala richtet sich nach `v` und laesst
    // den beiden anderen drei bis vier Bit.
    aus_fracs: &[u8],
    aus: &mut [i16],
) {
    let c = fenster.kanaele;
    assert_eq!(ein.len(), c, "der Eingang passt nicht zur Kanalzahl");
    assert_eq!(aus.len(), c, "die Ausgabe passt nicht zur Kanalzahl");
    assert_eq!(
        gewicht.len(),
        c * KERN,
        "ein Kern von {KERN} Stellen je Kanal"
    );
    assert_eq!(w_schiebungen.len(), c, "eine Schiebung je Kanal");
    assert_eq!(aus_fracs.len(), c, "eine Ausgangsskala je Kanal (Fund 421)");

    let sig = Sigmoid {
        lut: sigmoid_lut,
        versatz: sigmoid_versatz,
        ein_frac: sigmoid_ein_frac,
        aus_frac: sigmoid_aus_frac,
    };
    for kanal in 0..c {
        let basis = kanal * (KERN - 1);
        aus[kanal] = kanal_schritt(
            &gewicht[kanal * KERN..(kanal + 1) * KERN],
            &mut fenster.werte[basis..basis + KERN - 1],
            ein[kanal],
            w_schiebungen[kanal] + ein_frac,
            &sig,
            aus_fracs[kanal],
        );
    }
}

/// Die Sigmoid-Tabelle mit ihren Massen, fuer die SiLU der Faltung.
struct Sigmoid<'a> {
    lut: &'a [i16],
    versatz: i16,
    ein_frac: u8,
    aus_frac: u8,
}

/// **Ein Kanal, ein Token**: der Kern von [`schritt`] und
/// [`schritte_fenster`], damit beide Wege dieselbe Rechnung sind.
///
/// `fenster` sind die `KERN - 1` gemerkten Eingaenge dieses Kanals,
/// der aelteste zuerst; danach steht `x` als juengster darin.
#[inline]
fn kanal_schritt(
    w: &[i8],
    fenster: &mut [i16],
    x: i16,
    x_frac: u8,
    sig: &Sigmoid<'_>,
    aus_frac: u8,
) -> i16 {
    // --- 1. Die Summe ueber die letzten KERN Stellen.
    let akku = kanal_summe(w, fenster, x);

    // --- 2. SiLU als Zerlegung, nicht als Tabelle ueber `x`.
    //
    // ⚑ **Nach der Summe und nicht davor.** Die Vorlage faltet
    // zuerst und aktiviert dann; umgekehrt waere es eine andere
    // Funktion.
    //
    // ⛔️ **Und `x` geht ungerastert hinein** (Fund 417). Bis zum
    // 2026-09-22 stand hier ein `silu_nachschlagen`, das `akku`
    // zuerst auf das Eingangsraster der SiLU-Tabelle brachte. Fuer
    // `q` und `k` liegt dieser Zweig zwei Rasterschritte ueber null;
    // die Tabelle loeschte sie damit aus. Die Begruendung steht bei
    // [`silu_zerlegt`].
    let aus = clamp_i16_from_i64(silu_zerlegt(
        akku,
        x_frac,
        sig.lut,
        sig.versatz,
        sig.ein_frac,
        sig.aus_frac,
        aus_frac,
    ));

    // --- 3. Das Fenster nachziehen.
    //
    // ⚑ **Schieben statt Ringpuffer.** Bei `KERN - 1 = 3` sind es
    // drei Zuweisungen je Kanal; ein Ringpuffer spart sie und
    // handelt sich dafuer eine Positionsrechnung ein, die bei einer
    // Uebernahme mitgefuehrt werden muesste.
    fenster.copy_within(1.., 0);
    fenster[KERN - 2] = x;
    aus
}

/// **Die Faltung fuer mehrere Token auf einmal**, verteilt ueber die
/// Kanaele.
///
/// ⚑ **Ein Kanal haengt nur an sich selbst**: an seinen eigenen
/// gemerkten Eingaengen und seinem eigenen Kern. Nacheinander sind nur
/// die Token eines Kanals, nicht die Kanaele untereinander. Hier laeuft
/// deshalb jeder Kanal ueber alle Token, und die Kanaele laufen
/// verteilt. Jeder Wert ist derselbe wie aus [`schritt`] Token fuer
/// Token, denn beide rufen denselben Kern.
///
/// ⚑ **Ohne geteilten veraenderlichen Zustand**: Jeder Block rechnet auf
/// einer Abschrift der Fenster seiner Kanaele und gibt die neuen Fenster
/// mit seinen Ausgaben zurueck; eingetragen werden sie danach.
///
/// Rueckgabe: je Token die Ausgaben aller Kanaele.
#[allow(clippy::too_many_arguments)]
pub fn schritte_fenster(
    fenster: &mut Faltungsfenster,
    ein: &[&[i16]],
    gewicht: &[i8],
    w_schiebungen: &[u8],
    ein_frac: u8,
    sigmoid_lut: &[i16],
    sigmoid_versatz: i16,
    sigmoid_ein_frac: u8,
    sigmoid_aus_frac: u8,
    aus_fracs: &[u8],
    faeden: usize,
) -> Vec<Vec<i16>> {
    let c = fenster.kanaele;
    let n = ein.len();
    assert!(
        ein.iter().all(|x| x.len() == c),
        "ein Eingang passt nicht zur Kanalzahl"
    );
    assert_eq!(
        gewicht.len(),
        c * KERN,
        "ein Kern von {KERN} Stellen je Kanal"
    );
    assert_eq!(w_schiebungen.len(), c, "eine Schiebung je Kanal");
    assert_eq!(aus_fracs.len(), c, "eine Ausgangsskala je Kanal (Fund 421)");
    let sig = Sigmoid {
        lut: sigmoid_lut,
        versatz: sigmoid_versatz,
        ein_frac: sigmoid_ein_frac,
        aus_frac: sigmoid_aus_frac,
    };

    // ⚑ **Je Einheit ein Block von Kanaelen, nicht ein einzelner**
    //   (2026-09-25). Mit einem Kanal je Einheit las jede ein Token nach
    //   dem anderen quer durch den Speicher, und das Umsortieren danach
    //   schrieb jeden Wert einzeln an seine Stelle; gemessen bei 8192
    //   Kanaelen und 64 Token 3,0 bis 3,8 ms. Ein Block liest je Token
    //   einen zusammenhaengenden Abschnitt und schreibt ihn ebenso:
    //   1,0 bis 1,3 ms, Bit fuer Bit dasselbe.
    let block = KANALBLOCK.min(c.max(1));
    let bloecke = c.div_ceil(block);
    // Je Block eine Zeile: je Token die Ausgaben des Blocks, dahinter
    // die neuen Fenster seiner Kanaele.
    let breite = n * block + block * (KERN - 1);
    let alt = &fenster.werte;
    let zeilen = crate::fadenpool::rechnen_breit(bloecke, breite, faeden, |b, ziel| {
        let c0 = b * block;
        let c1 = (c0 + block).min(c);
        let (ausgaben, neu) = ziel.split_at_mut(n * block);
        let neu = &mut neu[..(c1 - c0) * (KERN - 1)];
        neu.copy_from_slice(&alt[c0 * (KERN - 1)..c1 * (KERN - 1)]);
        for (t, x) in ein.iter().enumerate() {
            for kanal in c0..c1 {
                let j = kanal - c0;
                ausgaben[t * block + j] = kanal_schritt(
                    &gewicht[kanal * KERN..(kanal + 1) * KERN],
                    &mut neu[j * (KERN - 1)..(j + 1) * (KERN - 1)],
                    x[kanal],
                    w_schiebungen[kanal] + ein_frac,
                    &sig,
                    aus_fracs[kanal],
                );
            }
        }
    });
    let mut aus = vec![vec![0i16; c]; n];
    for (b, zeile) in zeilen.chunks_exact(breite).enumerate() {
        let c0 = b * block;
        let c1 = (c0 + block).min(c);
        for (t, a) in aus.iter_mut().enumerate() {
            a[c0..c1].copy_from_slice(&zeile[t * block..t * block + (c1 - c0)]);
        }
        fenster.werte[c0 * (KERN - 1)..c1 * (KERN - 1)]
            .copy_from_slice(&zeile[n * block..n * block + (c1 - c0) * (KERN - 1)]);
    }
    aus
}

/// **Die Gradienten der Faltung**: nach dem Eingang (je Token, je Kanal),
/// auf dem Bus des eingehenden Gradienten, und nach den Gewichten (je Kanal
/// [`KERN`] Werte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faltungsgradienten {
    pub ein: Vec<Vec<crate::backward::Grad>>,
    /// `gewicht[c * KERN + j] = Summe_t du_t * x`, mit `x` in seiner
    /// ganzzahligen Darstellung und **ohne Skalierung**, wie `dL/dW` bei
    /// `linear_backward`: Der Schritt kennt seine eigene. Nach dem reellen
    /// Gewicht ist das `gewicht / 2^ein_frac`.
    pub gewicht: Vec<i64>,
}

/// **Die Faltung rueckwaerts**, ueber eine Folge ab leerem Fenster.
///
/// ```text
/// u_t   = Summe_j w_j * x_(t-(KERN-1)+j)
/// y_t   = silu(u_t) = u_t * s_t,              s_t = sigmoid(u_t)
/// du_t  = dy_t * s_t * (1 + u_t * (1 - s_t))
/// dx_t' = Summe ueber alle (t, j) mit t' = t-(KERN-1)+j:  du_t * w_j
/// dw_j  = Summe_t du_t * x_(t-(KERN-1)+j)
/// ```
///
/// ⚑ **`s` aus derselben Tabelle wie vorwaerts** und `u` aus derselben
/// Summe ([`kanal_summe`]), also die Ableitung dessen, was gelaufen ist.
/// ⚑ **Ab leerem Fenster**, wie ein Trainingsfenster beginnt: Vor dem
/// ersten Token stehen Nullen, und sie bekommen keinen Gradienten.
#[allow(clippy::too_many_arguments)]
pub fn rueckwaerts(
    ein: &[&[i16]],
    gewicht: &[i8],
    w_schiebungen: &[u8],
    ein_frac: u8,
    sigmoid_lut: &[i16],
    sigmoid_versatz: i16,
    sigmoid_ein_frac: u8,
    sigmoid_aus_frac: u8,
    d_aus: &[Vec<crate::backward::Grad>],
) -> Faltungsgradienten {
    use crate::fixed_point::{rescale_i64, rshift_round_i128, rshift_round_i64};
    use crate::integer_math::sigmoid_nachschlagen;
    let n = ein.len();
    let c = w_schiebungen.len();
    assert_eq!(
        gewicht.len(),
        c * KERN,
        "ein Kern von {KERN} Stellen je Kanal"
    );
    assert!(
        ein.iter().all(|x| x.len() == c),
        "ein Eingang passt nicht zur Kanalzahl"
    );
    assert_eq!(d_aus.len(), n, "ein Ausgangsgradient je Token");
    assert!(
        d_aus.iter().all(|d| d.len() == c),
        "ein Ausgangsgradient passt nicht zur Kanalzahl"
    );
    let fs = sigmoid_aus_frac;
    let eins = 1i64 << fs;

    // ⚑ Die Kanaele sind unabhaengig: je Block von Kanaelen eine Aufgabe, die
    // nur ihre eigenen Spalten von `dx` und ihre eigenen Stellen von `dw`
    // schreibt (2026-12-19); dieselben Zahlen wie der Reihe nach.
    const BLOCK: usize = 64;
    let bloecke = c.div_ceil(BLOCK);
    let teile = crate::fadenpool::verteilen(bloecke, crate::fadenpool::faeden(), |b| {
        let (von, bis) = (b * BLOCK, ((b + 1) * BLOCK).min(c));
        let breite = bis - von;
        let mut dx = vec![vec![0i64; breite]; n];
        let mut dw = vec![0i128; breite * KERN];
        for kanal in von..bis {
            let k = kanal - von;
            let w = &gewicht[kanal * KERN..(kanal + 1) * KERN];
            let xf = w_schiebungen[kanal] + ein_frac;
            let wert = |t: isize| -> i16 {
                if t < 0 {
                    0
                } else {
                    ein[t as usize][kanal]
                }
            };
            for t in 0..n {
                let fenster: [i16; KERN - 1] =
                    std::array::from_fn(|j| wert(t as isize - (KERN - 1) as isize + j as isize));
                let u = kanal_summe(w, &fenster, ein[t][kanal]);
                let arg = rescale_i64(u, xf, sigmoid_ein_frac)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                let s = sigmoid_nachschlagen(arg, sigmoid_lut, sigmoid_versatz, sigmoid_ein_frac, fs);
                // silu'(u) = s + u * s * (1 - s), auf `fs`
                let us = rshift_round_i128(i128::from(u) * i128::from(s), u32::from(xf));
                let ableitung = s + rshift_round_i128(us * i128::from(eins - s), u32::from(fs)) as i64;
                let du = rshift_round_i128(
                    i128::from(d_aus[t][kanal]) * i128::from(ableitung),
                    u32::from(fs),
                ) as i64;
                if du == 0 {
                    continue;
                }
                for (j, &w_j) in w.iter().enumerate() {
                    let quelle = t as isize - (KERN - 1) as isize + j as isize;
                    if quelle < 0 {
                        continue;
                    }
                    let quelle = quelle as usize;
                    dx[quelle][k] += rshift_round_i64(du * i64::from(w_j), w_schiebungen[kanal]);
                    dw[k * KERN + j] += i128::from(du) * i128::from(ein[quelle][kanal]);
                }
            }
        }
        (dx, dw)
    });
    let mut dx = vec![vec![0i64; c]; n];
    let mut dw = vec![0i128; c * KERN];
    for (b, (tdx, tdw)) in teile.into_iter().enumerate() {
        let von = b * BLOCK;
        for (zeile, teil) in dx.iter_mut().zip(tdx) {
            zeile[von..von + teil.len()].copy_from_slice(&teil);
        }
        dw[von * KERN..von * KERN + tdw.len()].copy_from_slice(&tdw);
    }
    Faltungsgradienten {
        ein: dx
            .into_iter()
            .map(|z| {
                z.into_iter()
                    .map(crate::trainingsschritt::begrenze)
                    .collect()
            })
            .collect(),
        gewicht: dw
            .into_iter()
            .map(|s| s.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
            .collect(),
    }
}

/// **Die Summe eines Kanals ueber die letzten [`KERN`] Stellen**, die
/// aeltesten zuerst, `x` als juengster. Vorwaerts und rueckwaerts dieselbe.
#[inline]
fn kanal_summe(w: &[i8], fenster: &[i16], x: i16) -> i64 {
    // ⚑ **i64 und nicht i32.** Vier Summanden aus int8 mal int16
    // passen zwar in i32; die Summe geht aber danach durch
    // `rescale_i64`, und ein Wechsel des Typs mitten in der
    // Rechnung ist eine Stelle, an der jemand spaeter eine
    // Saettigung uebersieht.
    let mut akku: i64 = 0;
    for (&w_j, &f_j) in w.iter().zip(fenster.iter()) {
        akku += i64::from(w_j) * i64::from(f_j);
    }
    akku + i64::from(w[KERN - 1]) * i64::from(x)
}

/// **Wie viele Kanaele eine Einheit von [`schritte_fenster`] rechnet.**
///
/// ⚑ 64 Kanaele sind bei 8192 Kanaelen 128 Einheiten, genug fuer eine
/// gleichmaessige Verteilung auf die Faeden, und je Token ein Abschnitt
/// von 128 Byte am Stueck.
const KANALBLOCK: usize = 64;

#[cfg(test)]
mod proben {
    use super::*;

    /// Eine Sigmoid-Tabelle, wie das Modell sie mitbringt.
    ///
    /// ⚑ **Sigmoid und nicht SiLU** (Fund 417): Die Faltung schlaegt
    /// seit dem 2026-09-22 nur noch den **Faktor** nach.
    fn sigmoid_tabelle(ein_frac: u8, aus_frac: u8, versatz: i16) -> Vec<i16> {
        let n = 1usize << 13;
        (0..n)
            .map(|i| {
                let x = (i as f64 - versatz as f64) / (1u32 << ein_frac) as f64;
                let y = 1.0 / (1.0 + (-x).exp());
                (y * (1u32 << aus_frac) as f64)
                    .round()
                    .clamp(-32768.0, 32767.0) as i16
            })
            .collect()
    }

    /// ⚑ **Der Rueckweg sagt die Aenderung voraus**, fuer den Eingang und
    /// fuer die Gewichte, je in einer zufaelligen Richtung und mittig
    /// gemessen am echten Vorwaertspass.
    #[test]
    fn der_rueckweg_sagt_die_aenderung_voraus() {
        const C: usize = 64;
        const N: usize = 10;
        let lut = sigmoid_tabelle(8, 14, 4096);
        let mut z = 0x2545_f491_4f6c_dd1du64;
        let mut zahl = |von: i64, bis: i64| -> i64 {
            z ^= z << 13;
            z ^= z >> 7;
            z ^= z << 17;
            von + (z % (bis - von + 1) as u64) as i64
        };
        // ⚠️ **`u` um eins herum**, wo die SiLU gekruemmt ist. Bei grossen
        // Betraegen ist sie dort die Identitaet oder null, und ein fehlender
        // Summand ihrer Ableitung fiele nicht auf (so geschehen beim ersten
        // Entwurf dieser Probe).
        let ein: Vec<Vec<i16>> = (0..N)
            .map(|_| (0..C).map(|_| zahl(-700, 700) as i16).collect())
            .collect();
        let gewicht: Vec<i8> = (0..C * KERN).map(|_| zahl(-60, 60) as i8).collect();
        let schieb = vec![6u8; C];
        let aus_fracs = vec![10u8; C];
        let w_l: Vec<Vec<i64>> = (0..N)
            .map(|_| (0..C).map(|_| zahl(-(1 << 20), 1 << 20)).collect())
            .collect();
        let verlust = |ein: &[Vec<i16>], gewicht: &[i8]| -> f64 {
            let zeilen: Vec<&[i16]> = ein.iter().map(Vec::as_slice).collect();
            let mut f = Faltungsfenster::leer(C, KERN);
            let aus = schritte_fenster(
                &mut f, &zeilen, gewicht, &schieb, 10, &lut, 4096, 8, 14, &aus_fracs, 1,
            );
            aus.iter()
                .zip(&w_l)
                .flat_map(|(y, w)| y.iter().zip(w).map(|(a, b)| (i64::from(*a) * b) as f64))
                .sum::<f64>()
                / 1024.0
        };
        let zeilen: Vec<&[i16]> = ein.iter().map(Vec::as_slice).collect();
        let d_aus: Vec<Vec<crate::backward::Grad>> = w_l
            .iter()
            .map(|w| w.iter().map(|&x| x as crate::backward::Grad).collect())
            .collect();
        let gr = rueckwaerts(&zeilen, &gewicht, &schieb, 10, &lut, 4096, 8, 14, &d_aus);

        // Eingang: je Wert +-16 Einheiten von 2^-10.
        let r_ein: Vec<Vec<i64>> = (0..N)
            .map(|_| (0..C).map(|_| zahl(-1, 1) * 16).collect())
            .collect();
        let um = |vz: i64| -> Vec<Vec<i16>> {
            ein.iter()
                .zip(&r_ein)
                .map(|(x, d)| {
                    x.iter()
                        .zip(d)
                        .map(|(a, b)| (i64::from(*a) + vz * b) as i16)
                        .collect()
                })
                .collect()
        };
        let vorher: f64 = gr
            .ein
            .iter()
            .zip(&r_ein)
            .flat_map(|(g, d)| g.iter().zip(d).map(|(a, b)| f64::from(*a) * *b as f64))
            .sum::<f64>()
            / 1024.0;
        let gemessen = (verlust(&um(1), &gewicht) - verlust(&um(-1), &gewicht)) / 2.0;
        let r = gemessen / vorher;
        eprintln!("[faltung] Eingang: gemessen / vorhergesagt = {r:.3}");
        assert!(
            (0.97..=1.03).contains(&r),
            "Eingang: das {r:.3}-fache der Vorhersage"
        );

        // Gewichte: je Wert +-2 Einheiten von 2^-6.
        let r_w: Vec<i64> = (0..C * KERN).map(|_| zahl(-1, 1) * 2).collect();
        let um_w = |vz: i64| -> Vec<i8> {
            gewicht
                .iter()
                .zip(&r_w)
                .map(|(a, b)| (i64::from(*a) + vz * b) as i8)
                .collect()
        };
        // `gewicht` traegt die Darstellung von `x` (2^10) und die Schiebung
        // des Gewichts (2^6).
        let vorher: f64 = gr
            .gewicht
            .iter()
            .zip(&r_w)
            .map(|(a, b)| *a as f64 * *b as f64)
            .sum::<f64>()
            / 64.0
            / 1024.0;
        let gemessen = (verlust(&ein, &um_w(1)) - verlust(&ein, &um_w(-1))) / 2.0;
        let r = gemessen / vorher;
        eprintln!("[faltung] Gewichte: gemessen / vorhergesagt = {r:.3}");
        assert!(
            (0.97..=1.03).contains(&r),
            "Gewichte: das {r:.3}-fache der Vorhersage"
        );
    }

    /// Was die Faltung fuer einen einzelnen Wert liefern muss.
    fn erwartet_aus(akku: i64, x_frac: u8, lut: &[i16]) -> i16 {
        clamp_i16_from_i64(silu_zerlegt(akku, x_frac, lut, 4096, 8, 8, 8))
    }

    /// **Ein leeres Fenster und ein Kern, der nur die letzte Stelle
    /// nimmt, ergibt silu(x).**
    ///
    /// ⚑ Das ist die Faltung an ihrem einfachsten Fall: Wenn der nicht
    /// stimmt, stimmt nichts.
    #[test]
    fn der_einfachste_kern_gibt_silu_zurueck() {
        let c = 3;
        let mut f = Faltungsfenster::leer(c, KERN);
        let mut aus = vec![0i16; c];
        // w = [0, 0, 0, 1] mit Schiebung 0, also Faktor 1.
        let mut w = vec![0i8; c * KERN];
        for kanal in 0..c {
            w[kanal * KERN + KERN - 1] = 1;
        }
        let lut = sigmoid_tabelle(8, 8, 4096);
        let ein = vec![256i16, -256, 0];
        schritt(
            &mut f,
            &ein,
            &w,
            &vec![0u8; c],
            8,
            &lut,
            4096,
            8,
            8,
            &vec![8u8; c],
            &mut aus,
        );

        for (i, &x) in ein.iter().enumerate() {
            let erwartet = erwartet_aus(i64::from(x), 8, &lut);
            assert_eq!(aus[i], erwartet, "Kanal {i}");
        }
    }

    /// ⛔️ **Das Fenster wirkt, und zwar an der richtigen Stelle.**
    ///
    /// Ein Kern, der nur den **aeltesten** Eingang nimmt, muss einen
    /// Ausschlag um genau `KERN - 1` Schritte verzoegert wiedergeben.
    /// 📌 Ohne diese Probe bliebe die Faltung auch dann gruen, wenn das
    /// Fenster gar nicht gelesen wuerde.
    #[test]
    fn der_aelteste_eingang_kommt_verzoegert_an() {
        let c = 1;
        let mut f = Faltungsfenster::leer(c, KERN);
        let mut aus = vec![0i16; c];
        let mut w = vec![0i8; KERN];
        w[0] = 1; // nur die aelteste Stelle
        let lut = sigmoid_tabelle(8, 8, 4096);
        let schiebungen = vec![0u8; c];

        // Ein einzelner Ausschlag, danach Nullen.
        let mut gesehen = Vec::new();
        for t in 0..6 {
            let ein = vec![if t == 0 { 512i16 } else { 0 }];
            schritt(
                &mut f,
                &ein,
                &w,
                &schiebungen,
                8,
                &lut,
                4096,
                8,
                8,
                &vec![8u8; c],
                &mut aus,
            );
            gesehen.push(aus[0]);
        }
        let silu_512 = erwartet_aus(512, 8, &lut);
        let silu_0 = erwartet_aus(0, 8, &lut);
        // Der Ausschlag erscheint bei t = KERN - 1 = 3.
        assert_eq!(
            gesehen[KERN - 1],
            silu_512,
            "der Ausschlag kommt zu frueh oder gar nicht"
        );
        for (t, &g) in gesehen.iter().enumerate() {
            if t != KERN - 1 {
                assert_eq!(
                    g, silu_0,
                    "Schritt {t} traegt etwas, das dort nicht hingehoert"
                );
            }
        }
    }

    /// **Der Anfang einer Folge ist null**, wie bei der Vorlage mit
    /// `padding = KERN - 1`.
    /// **Die Faltung ueber ein Fenster von Token ist die Faltung Token fuer
    /// Token**, Wert fuer Wert und im Fenster danach, auch ueber zwei
    /// aufeinanderfolgende Aufrufe und mit einem einzelnen Token.
    #[test]
    fn das_fenster_rechnet_wie_token_fuer_token() {
        // 150 Kanaele: zwei volle Bloecke zu 64 und ein angebrochener.
        let c = 150;
        let lut = sigmoid_tabelle(8, 8, 4096);
        let mut s: u64 = 0x5851_f42d_4c95_7f2d;
        let mut zufall = |m: i64| -> i64 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % (2 * m as u64 + 1)) as i64 - m
        };
        let w: Vec<i8> = (0..c * KERN).map(|_| zufall(127) as i8).collect();
        let schiebungen: Vec<u8> = (0..c).map(|k| (k % 3) as u8 + 5).collect();
        let fracs: Vec<u8> = (0..c).map(|k| (k % 4) as u8 + 6).collect();
        let mut einzeln = Faltungsfenster::leer(c, KERN);
        let mut gesamt = Faltungsfenster::leer(c, KERN);
        for (runde, n) in [5usize, 1, 3].into_iter().enumerate() {
            let eingaben: Vec<Vec<i16>> = (0..n)
                .map(|_| (0..c).map(|_| zufall(3000) as i16).collect())
                .collect();
            let erwartet: Vec<Vec<i16>> = eingaben
                .iter()
                .map(|x| {
                    let mut aus = vec![0i16; c];
                    schritt(
                        &mut einzeln,
                        x,
                        &w,
                        &schiebungen,
                        8,
                        &lut,
                        4096,
                        8,
                        8,
                        &fracs,
                        &mut aus,
                    );
                    aus
                })
                .collect();
            let refs: Vec<&[i16]> = eingaben.iter().map(Vec::as_slice).collect();
            let aus = schritte_fenster(
                &mut gesamt,
                &refs,
                &w,
                &schiebungen,
                8,
                &lut,
                4096,
                8,
                8,
                &fracs,
                4,
            );
            assert!(
                erwartet.iter().flatten().any(|&x| x != 0),
                "die Probe rechnet mit lauter Nullen"
            );
            assert_eq!(aus, erwartet, "Runde {runde}: die Ausgaben weichen ab");
            assert_eq!(
                gesamt, einzeln,
                "Runde {runde}: das Fenster danach weicht ab"
            );
        }
    }

    #[test]
    fn ein_leeres_fenster_traegt_nullen() {
        let f = Faltungsfenster::leer(5, KERN);
        for kanal in 0..5 {
            for alter in 0..KERN - 1 {
                assert_eq!(f.get(kanal, alter), 0);
            }
        }
    }

    /// **Zweimal derselbe Lauf ergibt dasselbe Fenster, Bit fuer Bit.**
    #[test]
    fn zwei_laeufe_ergeben_dasselbe_fenster() {
        let bauen = || {
            let c = 4;
            let mut f = Faltungsfenster::leer(c, KERN);
            let mut aus = vec![0i16; c];
            let w: Vec<i8> = (0..c * KERN)
                .map(|i| ((i as i32 * 37) % 61 - 30) as i8)
                .collect();
            let lut = sigmoid_tabelle(8, 8, 4096);
            for t in 0..32i16 {
                let ein: Vec<i16> = (0..c)
                    .map(|i| (t * 13 + i as i16 * 7) % 401 - 200)
                    .collect();
                schritt(
                    &mut f,
                    &ein,
                    &w,
                    &vec![3u8; c],
                    8,
                    &lut,
                    4096,
                    8,
                    8,
                    &vec![8u8; c],
                    &mut aus,
                );
            }
            f
        };
        assert_eq!(bauen(), bauen());
    }

    /// ⚠️ **Die Kanaele mischen sich nicht.**
    ///
    /// 📌 Ein Indexfehler in der Fensterbasis faellt sonst nur dann auf,
    /// wenn zufaellig zwei Kanaele verschiedene Werte tragen, und das ist
    /// keine Probe, sondern Glueck.
    #[test]
    fn ein_kanal_laesst_die_anderen_in_ruhe() {
        let c = 4;
        let mut f = Faltungsfenster::leer(c, KERN);
        let mut aus = vec![0i16; c];
        let mut w = vec![0i8; c * KERN];
        // Nur Kanal 1 hat ein Gewicht, und zwar auf der aeltesten Stelle.
        w[KERN] = 1; // Kanal 1, aelteste Stelle
        let lut = sigmoid_tabelle(8, 8, 4096);
        let silu_0 = erwartet_aus(0, 8, &lut);

        for t in 0..KERN {
            // Alle Kanaele bekommen denselben Ausschlag.
            let ein = vec![if t == 0 { 512i16 } else { 0 }; c];
            schritt(
                &mut f,
                &ein,
                &w,
                &vec![0u8; c],
                8,
                &lut,
                4096,
                8,
                8,
                &vec![8u8; c],
                &mut aus,
            );
        }
        // Nach KERN Schritten traegt nur Kanal 1 etwas.
        for (kanal, &wert) in aus.iter().enumerate().take(c) {
            if kanal == 1 {
                assert_ne!(wert, silu_0, "Kanal 1 sollte den Ausschlag tragen");
            } else {
                assert_eq!(wert, silu_0, "Kanal {kanal} traegt etwas Fremdes");
            }
        }
    }
}
