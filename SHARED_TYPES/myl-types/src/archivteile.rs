//! **Die Splitter der Geschichte** (Archivknoten, Stufe A7, 2026-10-23):
//! Reed-Solomon-Teile je Gruppe von Blöcken, ihre Wurzeln und Beweise.
//!
//! # ⚑ Die Einheit ist die Gruppe der Historie
//!
//! Eine **Gruppe** sind die 1024 Höhen `g · 1024 ..` (Stufe
//! [`crate::historie::GRUPPENSTUFE`]), dieselbe Einteilung wie im Merkle
//! Mountain Range; Höhe 0 ist der Startwert und trägt keinen Block. Jede
//! Gruppe wird für sich codiert: ihre Blöcke als Bytes hintereinander, in
//! `k` Daten- und `n − k` Paritätsteile je [`Code`]
//! ([`crate::erasure`], Cauchy über GF(2⁸)). Splitter `i` hält Teil `i`
//! jeder Gruppe einer Periode.
//!
//! - **Codieren braucht nur die eine Gruppe**, nie die ganze Periode: Wer die
//!   Blöcke hat, liefert jeden Teil auf Anfrage, ohne Vorrat auf der Platte.
//! - **Aus beliebigen `k` der `n` Teile kommt die Gruppe zurück**, und ihre
//!   Blöcke prüft man wie jede nachgeladene Geschichte gegen die Historie.
//!
//! # ⚑ Die Teilwurzel
//!
//! Je Gruppe ein Merkle-Baum über die 64 Teile ([`gruppenwurzel`]), je
//! Periode einer über die Gruppenwurzeln ([`teilwurzel`]). Ein Teil
//! belegt sich mit zwei Pfaden ([`Teilbeweis`]) gegen die Teilwurzel, die
//! der Zustand festhält.

use borsh::{BorshDeserialize, BorshSerialize};

use crate::erasure::{ErasureCoder, Fragment};
use crate::hash::Hash;
use crate::merkle::{MerkleProof, MerkleTree};

/// ⚑ **Der Code einer Periode** (2026-12-05, Konzept Archiv C): `k` aus `n`
/// Teilen genügen, `n` ist die Zahl der Splitter der Periode.
///
/// ⚑ **Die Regel** ([`Code::fuer`]): ab 24 Teilen `k = n/4` (Überhang 4: Ein
/// böswilliges Drittel, der Ausfall der zwei grössten Zonen und ein Abgang
/// von 60 % zwischen zwei Reparaturen bleiben tragbar); darunter das kleinere
/// `k`, mit dem ein Abschnitt bei 10 % Ausfall zwischen zwei Reparaturen
/// höchstens mit 10⁻¹² verloren geht (gerechnet, Tabelle). Unter
/// [`TEILE_MINDESTENS`] gibt es keinen Code; dann tragen die Kopien.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code {
    /// Wie viele Teile genügen.
    pub k: usize,
    /// Wie viele es gibt.
    pub n: usize,
}

/// Unter so vielen Splittern gibt es keinen Code.
pub const TEILE_MINDESTENS: usize = 16;
/// Höchstens so viele Teile: GF(2⁸) trägt bis 255, und 252 ist durch 4 teilbar.
pub const TEILE_HOECHSTENS: usize = 252;
/// `k` für `n` = 16 bis 23 (gerechnet: Verlust ≤ 10⁻¹² bei 10 % Ausfall).
const KLEINE_K: [usize; 8] = [3, 3, 4, 4, 5, 5, 5, 5];

impl Code {
    /// Der Code für `n` Teile; `None` ausserhalb von
    /// [`TEILE_MINDESTENS`] bis [`TEILE_HOECHSTENS`].
    pub fn fuer(n: usize) -> Option<Self> {
        if !(TEILE_MINDESTENS..=TEILE_HOECHSTENS).contains(&n) {
            return None;
        }
        let k = if n < 24 { KLEINE_K[n - TEILE_MINDESTENS] } else { n / 4 };
        Some(Self { k, n })
    }

    fn coder(&self) -> ErasureCoder {
        ErasureCoder::new(self.k, self.n - self.k).expect("k und n liegen in den Grenzen von Code::fuer")
    }
}

/// Höhen je Gruppe.
pub const GRUPPE_HOEHEN: u64 = 1 << crate::historie::GRUPPENSTUFE;

/// Die Höhen der Gruppe `g` mit Block: ohne Höhe 0.
pub fn gruppenhoehen(g: u64) -> std::ops::RangeInclusive<u64> {
    (g * GRUPPE_HOEHEN).max(1)..=(g * GRUPPE_HOEHEN + GRUPPE_HOEHEN - 1)
}

/// Die Gruppen, deren letzte Höhe in `(vorige_grenze, grenze]` liegt: der
/// Abschnitt, den die Splitter der Grenze `grenze` halten. Halboffen,
/// `(ab, bis)`.
pub fn abschnitt(vorige_grenze: u64, grenze: u64) -> (u64, u64) {
    // Gruppe g endet mit Höhe (g + 1) · 1024 − 1 und ist fertig, sobald
    // diese Höhe in der Historie steht, also bei (g + 1) · 1024 Blättern.
    (vorige_grenze / GRUPPE_HOEHEN, grenze / GRUPPE_HOEHEN)
}

/// Die Bytes einer Gruppe: Anzahl, dann je Block Länge und Inhalt.
fn gruppenbytes(bloecke: &[Vec<u8>]) -> Vec<u8> {
    let mut aus = Vec::with_capacity(8 + bloecke.iter().map(|b| b.len() + 4).sum::<usize>());
    aus.extend_from_slice(&(bloecke.len() as u32).to_le_bytes());
    for b in bloecke {
        aus.extend_from_slice(&(b.len() as u32).to_le_bytes());
        aus.extend_from_slice(b);
    }
    aus
}

fn aus_gruppenbytes(bytes: &[u8]) -> Option<Vec<Vec<u8>>> {
    let zahl = |at: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let n = zahl(0)?;
    if n as u64 > GRUPPE_HOEHEN {
        return None;
    }
    let mut at = 4;
    let mut aus = Vec::with_capacity(n);
    for _ in 0..n {
        let l = zahl(at)?;
        at += 4;
        aus.push(bytes.get(at..at.checked_add(l)?)?.to_vec());
        at += l;
    }
    // Hinter dem letzten Block nur Auffüllung.
    bytes[at..].iter().all(|&b| b == 0).then_some(aus)
}

/// **Codiert eine Gruppe** in `code.n` Teile gleicher Länge.
pub fn kodieren(bloecke: &[Vec<u8>], code: Code) -> Vec<Vec<u8>> {
    code.coder()
        .encode(&gruppenbytes(bloecke))
        .expect("die Gruppenbytes sind nie leer")
        .into_iter()
        .map(|f| f.data)
        .collect()
}

/// **Setzt eine Gruppe zusammen** aus mindestens `code.k` Teilen,
/// `(Index, Teil)`. `None`, wenn es zu wenige sind oder sie nicht
/// zusammenpassen.
pub fn dekodieren(teile: &[(usize, Vec<u8>)], code: Code) -> Option<Vec<Vec<u8>>> {
    let laenge = teile.first()?.1.len();
    if teile.iter().any(|(i, t)| t.len() != laenge || *i >= code.n) {
        return None;
    }
    let fragmente: Vec<Fragment> =
        teile.iter().take(code.k).map(|(i, t)| Fragment { index: *i, data: t.clone() }).collect();
    aus_gruppenbytes(&code.coder().decode(&fragmente).ok()?)
}

/// Alle `n` Teile einer Gruppe und ihre Blöcke.
pub type Wiederhergestellt = (Vec<Vec<u8>>, Vec<Vec<u8>>);

/// ⚑ **Eine Gruppe aus `k` geprüften Teilen zurückholen** (2026-12-05,
/// Konzept Archiv, offener Punkt 1): setzt zusammen, kodiert neu und gibt
/// alle `n` Teile samt den Blöcken der Gruppe zurück, nur wenn die neu
/// kodierten Teile `gruppenwurzel` treffen.
///
/// ⛔️ **Ohne die Gegenprobe** hinge das Ergebnis an der Auswahl der Teile:
/// Hätten die Kopien eine Teilwurzel über Teile genannt, die kein Codewort
/// bilden, gäbe jede Auswahl von `k` belegten Teilen eine andere Gruppe,
/// und zwei Nachrücker hielten Verschiedenes. Mit ihr gilt eine Gruppe nur,
/// wenn sie genau die genannten Teile ergibt.
pub fn wiederherstellen(teile: &[(usize, Vec<u8>)], code: Code, gruppenwurzel_soll: &Hash) -> Option<Wiederhergestellt> {
    let bloecke = dekodieren(teile, code)?;
    let alle = kodieren(&bloecke, code);
    (gruppenwurzel(&alle)? == *gruppenwurzel_soll).then_some((alle, bloecke))
}

/// Die Wurzel über die Teile einer Gruppe.
pub fn gruppenwurzel(teile: &[Vec<u8>]) -> Option<Hash> {
    let blaetter: Vec<&[u8]> = teile.iter().map(Vec::as_slice).collect();
    Some(MerkleTree::new(&blaetter).ok()?.root())
}

/// Die Teilwurzel eines Abschnitts über seine Gruppenwurzeln.
pub fn teilwurzel(gruppenwurzeln: &[Hash]) -> Option<Hash> {
    let blaetter: Vec<&[u8]> = gruppenwurzeln.iter().map(|h| h.as_bytes().as_slice()).collect();
    Some(MerkleTree::new(&blaetter).ok()?.root())
}

/// **Ein Beweis für einen Teil**: Teil `teil` der Gruppe an Stelle
/// `stelle` des Abschnitts.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Teilbeweis {
    /// Die Stelle der Gruppe im Abschnitt, ab null.
    pub stelle: u64,
    /// Welcher der Teile.
    pub teil: u64,
    /// Die Wurzel der Gruppe.
    pub gruppenwurzel: Hash,
    /// Der Pfad des Teils zur Gruppenwurzel.
    pub teilpfad: MerkleProof,
    /// Der Pfad der Gruppenwurzel zur Teilwurzel.
    pub gruppenpfad: MerkleProof,
}

impl Teilbeweis {
    /// Baut den Beweis aus allen Teilen der Gruppe und allen Gruppenwurzeln
    /// des Abschnitts.
    pub fn bauen(teile: &[Vec<u8>], teil: usize, gruppenwurzeln: &[Hash], stelle: usize) -> Option<Self> {
        let blaetter: Vec<&[u8]> = teile.iter().map(Vec::as_slice).collect();
        let baum = MerkleTree::new(&blaetter).ok()?;
        let gw: Vec<&[u8]> = gruppenwurzeln.iter().map(|h| h.as_bytes().as_slice()).collect();
        let gbaum = MerkleTree::new(&gw).ok()?;
        if gruppenwurzeln.get(stelle) != Some(&baum.root()) {
            return None;
        }
        Some(Self {
            stelle: stelle as u64,
            teil: teil as u64,
            gruppenwurzel: baum.root(),
            teilpfad: baum.proof(teil).ok()?,
            gruppenpfad: gbaum.proof(stelle).ok()?,
        })
    }

    /// ⚑ **Der Beweis für einen anderen Teil derselben Gruppe** (2026-12-05):
    /// Der Pfad der Gruppe zur Teilwurzel ist für alle ihre Teile derselbe;
    /// neu ist nur der Pfad im Baum der Gruppe, aus allen ihren Teilen. Wer
    /// seinen Teil aus `k` fremden zusammensetzt, belegt ihn so, ohne die
    /// übrigen Gruppen des Abschnitts zu kennen. `None`, wenn `alle` nicht
    /// die Gruppenwurzel dieses Beweises treffen.
    pub fn fuer_teil(&self, alle: &[Vec<u8>], teil: usize) -> Option<Self> {
        let blaetter: Vec<&[u8]> = alle.iter().map(Vec::as_slice).collect();
        let baum = MerkleTree::new(&blaetter).ok()?;
        if baum.root() != self.gruppenwurzel {
            return None;
        }
        Some(Self { teil: teil as u64, teilpfad: baum.proof(teil).ok()?, ..self.clone() })
    }

    /// Ist `stueck` Teil `teil` der Gruppe an Stelle `stelle` unter
    /// `teilwurzel`, bei `n` Teilen je Gruppe?
    pub fn pruefen(&self, teilwurzel: &Hash, stueck: &[u8], n: usize) -> bool {
        self.teilpfad.leaf_count == n as u64
            && self.teilpfad.verify(&self.gruppenwurzel, stueck, self.teil)
            && self.gruppenpfad.verify(teilwurzel, self.gruppenwurzel.as_bytes(), self.stelle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gruppe(n: usize, saat: u8) -> Vec<Vec<u8>> {
        (0..n).map(|i| (0..(i * 7 + saat as usize) % 300 + 1).map(|j| (i ^ j) as u8 ^ saat).collect()).collect()
    }

    /// ⚑ **Die Regel des Codes**: Grenzen, Tabelle, Überhang 4 ab 24.
    #[test]
    fn die_regel_des_codes() {
        assert_eq!(Code::fuer(15), None);
        assert_eq!(Code::fuer(253), None);
        assert_eq!(Code::fuer(16), Some(Code { k: 3, n: 16 }));
        assert_eq!(Code::fuer(23), Some(Code { k: 5, n: 23 }));
        assert_eq!(Code::fuer(24), Some(Code { k: 6, n: 24 }));
        assert_eq!(Code::fuer(64), Some(Code { k: 16, n: 64 }));
        assert_eq!(Code::fuer(252), Some(Code { k: 63, n: 252 }));
        for n in TEILE_MINDESTENS..=TEILE_HOECHSTENS {
            let c = Code::fuer(n).expect("Code");
            assert!(c.k >= 3 && c.k * 4 <= n, "n = {n}: k = {}", c.k);
        }
    }

    /// ⚑ **Aus beliebigen `k` der `n` Teile kommt die Gruppe zurück**, für
    /// kleine, mittlere und die grössten Codes: die ersten `k`, die letzten,
    /// jeder vierte und 100 Mischungen; mit `k − 1` nicht.
    #[test]
    fn aus_beliebigen_k_von_n_kommt_die_gruppe_zurueck() {
        let g = gruppe(1023, 3);
        let mut x = 0x9e37_79b9_u64;
        for n in [16, 23, 24, 64, 157, 252] {
            let code = Code::fuer(n).expect("Code");
            let teile = kodieren(&g, code);
            assert_eq!(teile.len(), n);
            let mut auswahlen: Vec<Vec<usize>> =
                vec![(0..code.k).collect(), (n - code.k..n).collect(), (0..n).step_by(4).take(code.k).collect()];
            for _ in 0..100 {
                let mut alle: Vec<usize> = (0..n).collect();
                for i in (1..alle.len()).rev() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    alle.swap(i, (x % (i as u64 + 1)) as usize);
                }
                auswahlen.push(alle[..code.k].to_vec());
            }
            for a in auswahlen {
                let wahl: Vec<(usize, Vec<u8>)> = a.iter().map(|&i| (i, teile[i].clone())).collect();
                assert_eq!(dekodieren(&wahl, code).as_ref(), Some(&g), "n = {n}, Auswahl {a:?}");
            }
            let zu_wenig: Vec<(usize, Vec<u8>)> = (0..code.k - 1).map(|i| (i, teile[i].clone())).collect();
            assert_eq!(dekodieren(&zu_wenig, code), None, "n = {n}");
            // ⛔️ Ein Index ausserhalb des Codes gilt nicht.
            let mut fremd: Vec<(usize, Vec<u8>)> = (0..code.k).map(|i| (i, teile[i].clone())).collect();
            fremd[0].0 = n;
            assert_eq!(dekodieren(&fremd, code), None, "n = {n}");
        }
    }

    /// ⚑ **Ein Teil belegt sich gegen die Teilwurzel**, ein verfälschter
    /// oder vertauschter nicht, und nicht unter einer anderen Zahl der Teile.
    #[test]
    fn ein_teil_belegt_sich_gegen_die_teilwurzel() {
        let code = Code::fuer(64).expect("Code");
        let gruppen: Vec<Vec<Vec<u8>>> = (0..5).map(|s| gruppe(1024, s)).collect();
        let teile: Vec<Vec<Vec<u8>>> = gruppen.iter().map(|g| kodieren(g, code)).collect();
        let wurzeln: Vec<Hash> = teile.iter().map(|t| gruppenwurzel(t).expect("Wurzel")).collect();
        let tw = teilwurzel(&wurzeln).expect("Teilwurzel");
        let bw = Teilbeweis::bauen(&teile[3], 17, &wurzeln, 3).expect("Beweis");
        assert!(bw.pruefen(&tw, &teile[3][17], 64));
        assert!(!bw.pruefen(&tw, &teile[3][17], 63), "andere Zahl der Teile");
        assert!(!bw.pruefen(&tw, &teile[3][18], 64), "anderer Teil");
        assert!(!bw.pruefen(&tw, &teile[2][17], 64), "andere Gruppe");
        let mut x = bw.clone();
        x.teil = 18;
        assert!(!x.pruefen(&tw, &teile[3][17], 64), "andere Stelle im Teil");
        assert!(!bw.pruefen(&Hash::sha256(b"x"), &teile[3][17], 64), "fremde Teilwurzel");
        assert!(Teilbeweis::bauen(&teile[3], 17, &wurzeln, 2).is_none(), "Gruppe an falscher Stelle");
    }

    /// ⛔️ **Eine verfälschte Auffüllung fällt auf**: Aus den Datenteilen
    /// allein kommt sonst eine Gruppe mit Anhang zurück.
    #[test]
    fn eine_verfaelschte_auffuellung_faellt_auf() {
        let code = Code::fuer(64).expect("Code");
        let g = gruppe(10, 1);
        let mut teile = kodieren(&g, code);
        let laenge: usize = 4 + g.iter().map(|b| b.len() + 4).sum::<usize>();
        assert!(teile[0].len() * code.k > laenge, "die Probe braucht Auffüllung");
        let letzter = teile[code.k - 1].len() - 1;
        teile[code.k - 1][letzter] ^= 1;
        let wahl: Vec<(usize, Vec<u8>)> = (0..code.k).map(|i| (i, teile[i].clone())).collect();
        assert_eq!(dekodieren(&wahl, code), None);
    }

    /// ⚑ **Ein Teil aus `k` fremden** (offener Punkt 1): Aus beliebigen `k`
    /// belegten Teilen kommt der eigene zurück, mit einem Beweis, der gegen
    /// die Teilwurzel hält, und gleich dem, den ein Halter der Blöcke baut.
    #[test]
    fn ein_teil_kommt_aus_k_fremden_zurueck() {
        let code = Code::fuer(40).expect("Code");
        let gruppen: Vec<Vec<Vec<u8>>> = (0..4).map(|s| gruppe(300, s)).collect();
        let teile: Vec<Vec<Vec<u8>>> = gruppen.iter().map(|g| kodieren(g, code)).collect();
        let wurzeln: Vec<Hash> = teile.iter().map(|t| gruppenwurzel(t).expect("Wurzel")).collect();
        let tw = teilwurzel(&wurzeln).expect("Teilwurzel");
        let fremde: Vec<usize> = (20..20 + code.k).collect();
        let wahl: Vec<(usize, Vec<u8>)> = fremde.iter().map(|&i| (i, teile[2][i].clone())).collect();
        let (alle, bloecke) = wiederherstellen(&wahl, code, &wurzeln[2]).expect("zurück");
        assert_eq!(bloecke, gruppen[2]);
        let fremder_beweis = Teilbeweis::bauen(&teile[2], 21, &wurzeln, 2).expect("Beweis");
        let eigener = fremder_beweis.fuer_teil(&alle, 3).expect("eigener Beweis");
        assert!(eigener.pruefen(&tw, &alle[3], code.n));
        assert_eq!(eigener, Teilbeweis::bauen(&teile[2], 3, &wurzeln, 2).expect("Beweis"));
        assert!(fremder_beweis.fuer_teil(&teile[1], 3).is_none(), "Teile einer anderen Gruppe");
        assert!(wiederherstellen(&wahl, code, &wurzeln[1]).is_none(), "andere Gruppenwurzel");
    }

    /// ⛔️ **Teile, die kein Codewort bilden, ergeben nichts**: Nennt die
    /// Teilwurzel Teile, von denen einer nicht zum Code passt, belegt sich
    /// jeder einzeln, aber zusammengesetzt trifft keine Auswahl die
    /// Gruppenwurzel, auch nicht eine ohne den falschen.
    #[test]
    fn teile_ohne_codewort_ergeben_nichts() {
        let code = Code::fuer(24).expect("Code");
        let mut teile = kodieren(&gruppe(50, 9), code);
        teile[code.n - 1][0] ^= 1;
        let gw = gruppenwurzel(&teile).expect("Wurzel");
        let mit: Vec<(usize, Vec<u8>)> = (code.n - code.k..code.n).map(|i| (i, teile[i].clone())).collect();
        let ohne: Vec<(usize, Vec<u8>)> = (0..code.k).map(|i| (i, teile[i].clone())).collect();
        assert!(wiederherstellen(&mit, code, &gw).is_none());
        assert!(wiederherstellen(&ohne, code, &gw).is_none());
    }

    #[test]
    fn der_abschnitt_umfasst_die_in_der_periode_fertigen_gruppen() {
        assert_eq!(abschnitt(0, 115_200), (0, 112));
        assert_eq!(abschnitt(115_200, 230_400), (112, 225));
        assert_eq!(gruppenhoehen(0), 1..=1023);
        assert_eq!(gruppenhoehen(2), 2048..=3071);
    }
}
