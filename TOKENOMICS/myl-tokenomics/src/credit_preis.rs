//! **Der Credit-Preis aus Basis, Spitzenzuschlag und Kostenuntergrenze**
//! (Festlegung des Projektinhabers vom 2026-12-09).
//!
//! # Warum drei Teile
//!
//! Die alte Regel `P · exp(κ (u − u*))` mit κ = 1/6 hob den Preis bei voller
//! Auslastung je Epoche um bis zu 22 %, also bis zum 118-fachen an einem Tag,
//! und kannte keine Untergrenze aus den Kosten. Die Festlegung verlangt:
//!
//! 1. Bei knapper Kapazität darf der Preis steigen, **auch kurzfristig
//!    stärker, um Anfragespitzen zu brechen**, aber nicht in kurzer Zeit um
//!    ein Vielfaches; immer in Relation.
//! 2. Bei sinkender Nachfrage fällt er entsprechend.
//! 3. **Nie unter die durchschnittlichen Kosten des Betriebs der Hardware.**
//!
//! Ein einzelner Regler kann 1 nicht erfüllen: Schnell genug für eine Spitze
//! heißt zu schnell für einen Trend. Darum zwei Zeitskalen, wie bei
//! Spot-Preisen von Rechenzeit (langsame Basis) und bei Zuschlägen in
//! Spitzen (schnell, gedeckelt, schnell wieder weg):
//!
//! - **Basis** `B`: folgt der über rund sechs Epochen geglätteten Auslastung
//!   ū zum Ziel u* = 0,8, höchstens um den Faktor 2 je Tag (24 Epochen) in
//!   jede Richtung.
//! - **Zuschlag** `z` ∈ [1, 2]: folgt der Auslastung der letzten Epoche,
//!   `z ← z · √u`, gedeckelt. Ist die Nachfrage doppelt so groß wie die
//!   Kapazität, steht er nach einer Epoche bei √2, nach wenigen bei 2; geht
//!   sie zurück, fällt er im selben Maß.
//! - **Untergrenze** `F`: der nach Kapazität gewichtete Median der Kosten,
//!   die die Miner in ihren Zusagen nennen; auch sie bewegt sich höchstens
//!   um den Faktor 2 je Tag.
//!
//! Der Preis ist `max(B, F) · z`. Bei Dauerknappheit und fast starrer
//! Nachfrage steigt er so in drei Tagen höchstens um das 16-fache (alte
//! Regel: über das 700-fache), in einem Tag höchstens um das 4-fache.
//!
//! ⚑ **Warum der Median:** Ein Mittelwert ließe einen einzelnen Miner mit
//! einer absurden Angabe die Untergrenze für alle setzen; den Median nach
//! Kapazität verschiebt nur, wer die Hälfte der Kapazität stellt. Er folgt
//! dem Kurs von MYL von selbst, weil die Miner ihre Kosten in MYL nennen.
//!
//! Alles in Festkomma: Auslastung, Mittel und Zuschlag mit 16
//! Nachkommabits, Preise mit 32. Kein Gleitkomma.

use crate::exp_approx::update_price_mit_untergrenze;

/// Eins in der Auslastungsskala (16 Nachkommabits).
pub const EINS: i64 = 1 << 16;

/// **Das Ziel der Auslastung** u* = 0,8 (Whitepaper 5.4).
pub const ZIEL: i64 = (EINS * 4 + 2) / 5;

/// **Die Glättung der Auslastung** für die Basis: ein Sechstel je Epoche,
/// also eine Zeitkonstante von rund sechs Stunden bei einer Epoche je
/// Stunde. Eine einzelne volle Epoche bewegt die Basis kaum; ein halber Tag
/// Knappheit bewegt sie ganz.
pub const GLAETTUNG_NENNER: i64 = 6;

/// **κ der Basis**, 16 Nachkommabits: ln 2 / (24 · 0,8). Bei ū = 0 fällt die
/// Basis damit genau um den Faktor 2 je Tag; nach oben wird ū bei 1,6
/// gedeckelt, dort steigt sie um denselben Faktor.
pub const KAPPA_BASIS: i64 = 2_366;

/// Bis hierher zählt die geglättete Auslastung für die Basis: 1,6, das
/// Spiegelbild von 0 um das Ziel 0,8.
pub const MITTEL_HOECHSTENS: i64 = 2 * ZIEL;

/// **Der Zuschlag höchstens**: das Doppelte. Bei einer Preiselastizität um
/// eins, wie sie für Inferenz gemessen ist, räumt das eine doppelte
/// Nachfrage auf die Kapazität; starre Nachfrage räumt kein Preis, die
/// trägt die Kapazitätsgrenze.
pub const ZUSCHLAG_HOECHSTENS: i64 = 2 * EINS;

/// **Die Untergrenze je Epoche höchstens** hinauf (·1,029297) und hinunter
/// (·0,971527), 16 Nachkommabits: 24 Schritte ergeben den Faktor 2 und ½.
pub const BODEN_HINAUF: i64 = 67_456;
/// Siehe [`BODEN_HINAUF`].
pub const BODEN_HINUNTER: i64 = 63_670;

/// Der Stand der Preisbildung zwischen zwei Epochen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preisstand {
    /// Die Basis, 32 Nachkommabits, Kleinstbeträge je Credit.
    pub basis_fein: i64,
    /// Die geglättete Auslastung ū, 16 Nachkommabits.
    pub mittel: i64,
    /// Der Zuschlag z, 16 Nachkommabits, ≥ [`EINS`].
    pub zuschlag: i64,
    /// Die Untergrenze aus den Kosten, 32 Nachkommabits.
    pub untergrenze_fein: i64,
}

impl Preisstand {
    /// **Der Preis in Feinauflösung**: `max(B, F) · z`.
    pub fn preis_fein(&self) -> i64 {
        let unten = self.basis_fein.max(self.untergrenze_fein);
        let z = self.zuschlag.clamp(EINS, ZUSCHLAG_HOECHSTENS);
        let p = (unten as i128 * z as i128) >> 16;
        p.clamp(1, i64::MAX as i128) as i64
    }
}

/// Ganzzahlige Wurzel, abgerundet.
fn wurzel(n: u64) -> u64 {
    n.isqrt()
}

/// **Ein Schritt der Preisbildung** am Epochenwechsel.
///
/// `auslastung`: die der abgelaufenen Epoche, 16 Nachkommabits, schon
/// auf das Doppelte gedeckelt. `kosten_fein`: der gewichtete Median der
/// genannten Kosten, 32 Nachkommabits, oder `None`, wenn niemand eine
/// Zusage hatte (dann bleibt die Untergrenze stehen). `mindest`: die
/// strukturelle Untergrenze in Feinauflösung, damit der Preis nie null wird.
pub fn schritt(alt: Preisstand, auslastung: i64, kosten_fein: Option<i64>, mindest: i64) -> Preisstand {
    let u = auslastung.clamp(0, 2 * EINS);
    // Die Glättung: ū ← ū + (u − ū) / 6, in i128 gegen Überlauf.
    let mittel = (alt.mittel as i128 + (u as i128 - alt.mittel as i128) / GLAETTUNG_NENNER as i128) as i64;
    // Die Untergrenze: dem Median nach, je Epoche höchstens ·2^(±1/24).
    // ⚑ Steht sie noch bei null (Genesis, niemand nannte Kosten), springt
    //   sie einmal auf den Median; ein Faktor hebt eine Null nie.
    let untergrenze_fein = match kosten_fein {
        None => alt.untergrenze_fein,
        Some(k) if alt.untergrenze_fein <= 0 => k.max(0),
        Some(k) => {
            let f = alt.untergrenze_fein as i128;
            let hoch = (f * BODEN_HINAUF as i128) >> 16;
            let tief = (f * BODEN_HINUNTER as i128) >> 16;
            (k.max(0) as i128).clamp(tief, hoch) as i64
        }
    };
    // Die Basis: exp(κ (ū − u*)) mit ū in [0; 1,6], nie unter der
    // Untergrenze.
    let unten = untergrenze_fein.max(mindest);
    let basis = update_price_mit_untergrenze(alt.basis_fein.max(unten), KAPPA_BASIS, mittel.clamp(0, MITTEL_HOECHSTENS), ZIEL, mindest);
    let basis_fein = basis.max(unten);
    // Der Zuschlag: z · √u, in [1; 2].
    let wurzel_u = wurzel((u as u64) << 16) as i128;
    let zuschlag = ((alt.zuschlag.clamp(EINS, ZUSCHLAG_HOECHSTENS) as i128 * wurzel_u) >> 16).clamp(EINS as i128, ZUSCHLAG_HOECHSTENS as i128) as i64;
    Preisstand { basis_fein, mittel, zuschlag, untergrenze_fein }
}

/// **Der nach Gewicht gewogene Median**: der kleinste Wert, bis zu dem
/// mindestens die Hälfte des Gewichts reicht. Einträge ohne Gewicht zählen
/// nicht. `None` ohne Gewicht.
pub fn gewichteter_median(mut werte: Vec<(u64, u64)>) -> Option<u64> {
    werte.retain(|(_, g)| *g > 0);
    werte.sort_unstable();
    let summe: u128 = werte.iter().map(|(_, g)| *g as u128).sum();
    if summe == 0 {
        return None;
    }
    let mut bis = 0u128;
    for (w, g) in werte {
        bis += g as u128;
        if 2 * bis >= summe {
            return Some(w);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: i64 = 100 << 32;

    fn start() -> Preisstand {
        Preisstand { basis_fein: P, mittel: ZIEL, zuschlag: EINS, untergrenze_fein: 0 }
    }

    /// Hundertstel eines Kleinstbetrags, für Meldungen und Vergleiche.
    fn hundertstel(p: i64) -> i64 {
        ((p as i128 * 100) >> 32) as i64
    }

    /// ⚑ **Höchstens ·2 je Tag aus der Basis, ·2 aus dem Zuschlag**: Bei
    /// Dauerknappheit (Auslastung immer am Deckel) liegt der Preis nach 24
    /// Epochen unter dem Vierfachen; die alte Regel lag beim 118-fachen.
    #[test]
    fn dauerknappheit_steigt_in_einem_tag_hoechstens_auf_das_vierfache() {
        let mut s = start();
        for _ in 0..24 {
            s = schritt(s, 2 * EINS, None, 1);
        }
        // Startpreis 100: also zwischen 200 und 400.
        let preis = hundertstel(s.preis_fein());
        assert!(preis <= 40_000 && preis > 20_000, "{preis}");
        // Die Basis allein höchstens das Doppelte.
        assert!(s.basis_fein <= 2 * P + (P >> 8), "{}", hundertstel(s.basis_fein));
    }

    /// ⚑ **Eine Spitze hebt sofort, der Rückgang senkt sofort.**
    #[test]
    fn eine_spitze_hebt_den_zuschlag_und_er_faellt_wieder() {
        let s = schritt(start(), 2 * EINS, None, 1);
        // √2 nach einer Epoche.
        assert!((s.zuschlag - 92_681).abs() < 64, "{}", s.zuschlag);
        let ruhig = schritt(s, ZIEL, None, 1);
        // √2 · √0,8 ≈ 1,265: fällt schon in der ersten ruhigen Epoche.
        assert!(ruhig.zuschlag < s.zuschlag);
        let mut t = ruhig;
        for _ in 0..3 {
            t = schritt(t, ZIEL, None, 1);
        }
        assert_eq!(t.zuschlag, EINS);
    }

    /// ⚑ **Je Epoche höchstens rund +46 %** (√2 aus dem Zuschlag, 2,9 % aus
    /// der Basis), gleich aus welchem Stand.
    #[test]
    fn je_epoche_steigt_der_preis_hoechstens_um_die_haelfte() {
        let mut s = start();
        for u in [2 * EINS, 2 * EINS, 0, 2 * EINS, EINS, 2 * EINS, 0, 0, 2 * EINS] {
            let vor = s.preis_fein();
            s = schritt(s, u, None, 1);
            assert!((s.preis_fein() as i128) * 2 <= (vor as i128) * 3, "{} -> {}", hundertstel(vor), hundertstel(s.preis_fein()));
        }
    }

    /// ⚑ **Nie unter die Kosten**, auch ohne jede Nachfrage.
    #[test]
    fn ohne_nachfrage_bleibt_der_preis_auf_der_untergrenze() {
        let mut s = start();
        let kosten = 60i64 << 32;
        for _ in 0..200 {
            s = schritt(s, 0, Some(kosten), 1);
            assert!(s.preis_fein() >= s.untergrenze_fein);
        }
        assert_eq!(s.untergrenze_fein, kosten);
        assert_eq!(s.preis_fein(), kosten);
    }

    /// ⚑ **Die Untergrenze folgt den Kosten höchstens ·2 je Tag.**
    #[test]
    fn die_untergrenze_springt_nicht() {
        let mut s = start();
        s = schritt(s, ZIEL, Some(50 << 32), 1);
        assert_eq!(s.untergrenze_fein, 50 << 32, "der erste Wert gilt");
        // Die Miner nennen auf einmal das Zehnfache.
        for _ in 0..24 {
            s = schritt(s, ZIEL, Some(500 << 32), 1);
        }
        let f = hundertstel(s.untergrenze_fein);
        assert!(f > 9_900 && f < 10_100, "nach einem Tag das Doppelte, nicht das Zehnfache: {f}");
    }

    /// ⚑ **Bei sinkender Nachfrage fällt der Preis**, bis zur Untergrenze.
    #[test]
    fn nach_dem_ende_der_knappheit_faellt_der_preis() {
        let mut s = start();
        for _ in 0..24 {
            s = schritt(s, 2 * EINS, Some(40 << 32), 1);
        }
        let hoch = s.preis_fein();
        for _ in 0..48 {
            s = schritt(s, EINS / 10, Some(40 << 32), 1);
        }
        assert!(s.preis_fein() < hoch / 3, "{} -> {}", hundertstel(hoch), hundertstel(s.preis_fein()));
        assert!(s.preis_fein() >= 40 << 32);
    }

    /// Der gewichtete Median: Gewicht zählt, ein Ausreißer nicht.
    #[test]
    fn der_median_laesst_sich_von_einem_nicht_verschieben() {
        assert_eq!(gewichteter_median(vec![]), None);
        assert_eq!(gewichteter_median(vec![(10, 0)]), None);
        assert_eq!(gewichteter_median(vec![(10, 1), (20, 1), (1_000_000, 1)]), Some(20));
        // Wer die Hälfte der Kapazität stellt, verschiebt ihn.
        assert_eq!(gewichteter_median(vec![(10, 1), (20, 1), (1_000, 2)]), Some(20));
        assert_eq!(gewichteter_median(vec![(10, 1), (20, 1), (1_000, 3)]), Some(1_000));
    }

    /// Bitgleich: dieselben Eingaben, derselbe Stand (kein Zustand
    /// außerhalb der Argumente).
    #[test]
    fn der_schritt_ist_eine_reine_funktion() {
        let a = schritt(start(), 3 * EINS / 2, Some(7 << 32), 1);
        let b = schritt(start(), 3 * EINS / 2, Some(7 << 32), 1);
        assert_eq!(a, b);
    }
}
