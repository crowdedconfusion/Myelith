//! **Hashketten für Zahlungen und Freigaben** (2026-12-05, Konzept
//! getrennte Kenntnis, Stufe G3).
//!
//! # ⚑ Wozu
//!
//! Ein Nutzer zahlt eine Antwort Stück für Stück, und das Gateway bestätigt
//! jede Zahlung dem Pod. Beides geschieht je Stück, also oft; eine
//! Unterschrift je Stück wäre mit ML-DSA-87 rund 4,6 KB und eine Prüfung,
//! die mehr kostet als das Stück. Eine Hashkette (PayWord, Rivest und Shamir
//! 1996) braucht eine Unterschrift **nur über die Wurzel**; jede weitere
//! Einheit ist das nächste Urbild und wird mit einem Hash geprüft.
//!
//! # ⚑ Aufbau
//!
//! Aus einem geheimen Startwert `s` und einer Länge `n`:
//! `w_n = s`, `w_{k-1} = H(w_k)`, die **Wurzel** ist `w_0 = Hⁿ(s)`. Wer
//! `w_k` offenlegt, hat `k` Einheiten gezahlt: Jeder prüft
//! `Hᵏ(w_k) = w_0`, und niemand kann aus `w_k` ein `w_{k+1}` errechnen.
//!
//! - **Rein hashbasiert**, also quantensicher: SHA3-256 mit eigenem
//!   Trennstring, rund 128 Bit gegen Grover.
//! - **Nur vorwärts:** Ein Glied mit kleinerer oder gleicher Stelle als das
//!   zuletzt anerkannte bringt nichts.
//! - **Die Prüfkosten sind beschränkt**, auf [`LAENGE_HOECHSTENS`] und auf
//!   eine Höchstzahl von Schritten je Prüfung, die der Aufrufer setzt.

use sha3::Digest;

use crate::hash::Hash;

/// Trennstring je Schritt.
pub const DST: &[u8] = b"MYELITH_HASHKETTE_v1";

/// ⚑ **Höchstens so viele Glieder** (Festlegung 2026-12-05, Konzept 8.5):
/// Wer mehr braucht, legt eine neue Kette an. Damit kostet die längste
/// Prüfung 65 536 Hashes.
pub const LAENGE_HOECHSTENS: u64 = 1 << 16;

/// Ein Schritt: `SHA3-256(DST ‖ x)`.
pub fn schritt(x: &Hash) -> Hash {
    let mut h = sha3::Sha3_256::new();
    h.update(DST);
    h.update(x.as_bytes());
    Hash::from_bytes(h.finalize().into())
}

/// `k` Schritte.
fn schritte(mut x: Hash, k: u64) -> Hash {
    for _ in 0..k {
        x = schritt(&x);
    }
    x
}

/// **Die Kette des Zahlenden**: Startwert und Länge, geheim.
#[derive(Clone)]
pub struct Hashkette {
    start: Hash,
    laenge: u64,
    /// Stützen alle [`STUETZE`] Glieder, damit ein Glied nicht jedes Mal
    /// vom Start an gerechnet werden muss.
    stuetzen: Vec<Hash>,
}

/// Abstand der Stützen.
const STUETZE: u64 = 256;

impl std::fmt::Debug for Hashkette {
    /// Ohne den Startwert.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hashkette").field("laenge", &self.laenge).finish_non_exhaustive()
    }
}

impl Hashkette {
    /// Eine Kette aus `start` mit `laenge` Gliedern; `None` ausserhalb von
    /// 1 bis [`LAENGE_HOECHSTENS`].
    pub fn neu(start: [u8; 32], laenge: u64) -> Option<Self> {
        if !(1..=LAENGE_HOECHSTENS).contains(&laenge) {
            return None;
        }
        // Stütze i ist w_{laenge − i·STUETZE}, vom Start aus gerechnet.
        let mut stuetzen = Vec::with_capacity((laenge / STUETZE + 1) as usize);
        let mut x = Hash::from_bytes(start);
        let mut i = 0u64;
        loop {
            stuetzen.push(x);
            if (i + 1) * STUETZE > laenge {
                break;
            }
            x = schritte(x, STUETZE);
            i += 1;
        }
        Some(Self { start: Hash::from_bytes(start), laenge, stuetzen })
    }

    /// Die Länge.
    pub fn laenge(&self) -> u64 {
        self.laenge
    }

    /// Die Wurzel `w_0`.
    pub fn wurzel(&self) -> Hash {
        self.glied(0).unwrap_or(self.start)
    }

    /// Das Glied `w_k`, das `k` Einheiten zahlt; `None` über der Länge.
    pub fn glied(&self, k: u64) -> Option<Hash> {
        if k > self.laenge {
            return None;
        }
        // w_k liegt laenge − k Schritte hinter dem Start.
        let abstand = self.laenge - k;
        let stuetze = (abstand / STUETZE).min(self.stuetzen.len() as u64 - 1);
        Some(schritte(self.stuetzen[stuetze as usize], abstand - stuetze * STUETZE))
    }
}

/// Warum ein Glied nicht gilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kettenfehler {
    /// Die Stelle liegt nicht hinter der bekannten.
    NichtVorwaerts,
    /// Hinter der Länge der Kette.
    UeberDerLaenge,
    /// Mehr Schritte, als diese Prüfung gehen darf.
    ZuWeit,
    /// Das Glied führt nicht auf das bekannte.
    Falsch,
}

/// ⚑ **Prüft ein neues Glied gegen ein bekanntes**: `neu = (k, w_k)` gilt
/// gegen `bekannt = (j, w_j)`, wenn `j < k ≤ laenge` und
/// `H^(k−j)(w_k) = w_j`. Bekannt ist anfangs die Wurzel `(0, w_0)`. Höchstens
/// `hoechstens` Schritte; wer mehr zu prüfen hat, prüft öfter.
pub fn pruefen(bekannt: (u64, &Hash), neu: (u64, &Hash), laenge: u64, hoechstens: u64) -> Result<(), Kettenfehler> {
    let (j, wj) = bekannt;
    let (k, wk) = neu;
    if k <= j {
        return Err(Kettenfehler::NichtVorwaerts);
    }
    if k > laenge || laenge > LAENGE_HOECHSTENS {
        return Err(Kettenfehler::UeberDerLaenge);
    }
    if k - j > hoechstens {
        return Err(Kettenfehler::ZuWeit);
    }
    if schritte(*wk, k - j) != *wj {
        return Err(Kettenfehler::Falsch);
    }
    Ok(())
}

/// ⚑ **Eine Strecke in Stufen** (Entscheidung vom 2026-12-07): von der
/// gebuchten Stelle `von` bis zum bekannten Glied `bekannt = (k, w_k)`, je
/// Stufe höchstens `hoechstens` Schritte. Gibt `(von_i, index_i, glied_i)` in
/// aufsteigender Reihenfolge; jede Stufe beginnt, wo die vorige endet.
///
/// Wer `w_k` kennt, kennt jedes Glied darunter (`w_j = H^(k−j)(w_k)`); ein
/// Zwischenstand braucht also keine eigene Offenlegung. Leer, wenn `k ≤ von`
/// oder `hoechstens` null ist. Kostet `k − von` Hashes.
pub fn stufen(von: u64, bekannt: (u64, &Hash), hoechstens: u64) -> Vec<(u64, u64, Hash)> {
    let (k, wk) = bekannt;
    if k <= von || hoechstens == 0 {
        return Vec::new();
    }
    // Rückwärts vom bekannten Glied: die Grenzen von oben nach unten.
    let mut aus = Vec::with_capacity(((k - von).div_ceil(hoechstens)) as usize);
    let mut oben = k;
    let mut glied = *wk;
    while oben > von {
        let unten = oben.saturating_sub(hoechstens).max(von);
        aus.push((unten, oben, glied));
        glied = schritte(glied, oben - unten);
        oben = unten;
    }
    aus.reverse();
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚑ **Die Stufen tragen einzeln**: Jede Stufe prüft gegen das Glied der
    /// vorigen, keine geht weiter als erlaubt, zusammen decken sie die Strecke.
    #[test]
    fn die_stufen_tragen_einzeln() {
        let k = Hashkette::neu([3; 32], 10_000).expect("Kette");
        for (von, bis, h) in [(0u64, 10_000u64, 4096u64), (100, 4196, 4096), (100, 4197, 4096), (7, 8, 4096), (0, 9_999, 1000)] {
            let st = stufen(von, (bis, &k.glied(bis).expect("Glied")), h);
            assert_eq!(st.first().map(|s| s.0), Some(von));
            assert_eq!(st.last().map(|s| s.1), Some(bis));
            let mut bekannt = (von, k.glied(von).expect("Glied"));
            for (v, i, g) in &st {
                assert_eq!(*v, bekannt.0, "lückenlos");
                assert!(i - v <= h);
                assert_eq!(Some(*g), k.glied(*i));
                pruefen((bekannt.0, &bekannt.1), (*i, g), k.laenge(), h).expect("trägt");
                bekannt = (*i, *g);
            }
            assert_eq!(st.len() as u64, (bis - von).div_ceil(h));
        }
        assert!(stufen(5, (5, &k.glied(5).expect("Glied")), 4096).is_empty());
        assert!(stufen(0, (5, &k.glied(5).expect("Glied")), 0).is_empty());
    }

    /// ⚑ **Jedes Glied führt auf die Wurzel**, auch über die Stützen
    /// hinweg, und vom vorigen Glied genau einen Schritt.
    #[test]
    fn jedes_glied_fuehrt_auf_die_wurzel() {
        for laenge in [1u64, 255, 256, 257, 1000, 4096] {
            let k = Hashkette::neu([7; 32], laenge).expect("Kette");
            let w0 = k.wurzel();
            assert_eq!(k.glied(laenge), Some(Hash::from_bytes([7; 32])), "das letzte Glied ist der Start");
            for i in [1, laenge / 3 + 1, laenge / 2 + 1, laenge] {
                let wi = k.glied(i).expect("Glied");
                assert_eq!(pruefen((0, &w0), (i, &wi), laenge, laenge), Ok(()), "Länge {laenge}, Glied {i}");
                let vorher = k.glied(i - 1).expect("Glied");
                assert_eq!(schritt(&wi), vorher);
            }
            assert_eq!(k.glied(laenge + 1), None);
        }
    }

    /// ⛔️ **Nicht fälschen, nicht rückwärts, nicht doppelt, nicht zu weit.**
    #[test]
    fn faelschen_und_rueckwaerts_schlagen_fehl() {
        let k = Hashkette::neu([3; 32], 1000).expect("Kette");
        let w0 = k.wurzel();
        let w10 = k.glied(10).expect("Glied");
        let w20 = k.glied(20).expect("Glied");
        assert_eq!(pruefen((0, &w0), (10, &w10), 1000, 1000), Ok(()));
        assert_eq!(pruefen((10, &w10), (20, &w20), 1000, 1000), Ok(()));
        assert_eq!(pruefen((10, &w10), (10, &w10), 1000, 1000), Err(Kettenfehler::NichtVorwaerts), "doppelt");
        assert_eq!(pruefen((20, &w20), (10, &w10), 1000, 1000), Err(Kettenfehler::NichtVorwaerts), "rückwärts");
        assert_eq!(pruefen((0, &w0), (11, &w10), 1000, 1000), Err(Kettenfehler::Falsch), "falsche Stelle");
        assert_eq!(pruefen((0, &w0), (10, &Hash::sha256(b"x")), 1000, 1000), Err(Kettenfehler::Falsch));
        assert_eq!(pruefen((0, &w0), (20, &w20), 1000, 19), Err(Kettenfehler::ZuWeit));
        assert_eq!(pruefen((0, &w0), (1001, &w20), 1000, 5000), Err(Kettenfehler::UeberDerLaenge));
        let fremd = Hashkette::neu([4; 32], 1000).expect("Kette");
        assert_eq!(pruefen((0, &w0), (10, &fremd.glied(10).expect("Glied")), 1000, 1000), Err(Kettenfehler::Falsch));
        assert!(Hashkette::neu([1; 32], 0).is_none());
        assert!(Hashkette::neu([1; 32], LAENGE_HOECHSTENS + 1).is_none());
        assert!(!format!("{k:?}").contains("start"), "der Startwert steht in der Ausgabe");
    }
}
