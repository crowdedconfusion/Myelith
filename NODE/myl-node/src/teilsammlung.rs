//! **Eine Gruppe aus `k` Teilen zurückholen** (2026-12-05, Konzept Archiv,
//! offener Punkt 1).
//!
//! # ⚑ Wozu
//!
//! Bis hierher holte ein Nachrücker seinen Teil bei einem Knoten, der die
//! Blöcke hat, und wer die Geschichte nachlud, holte Blöcke. Fallen alle
//! Kopien und alle Knoten mit der Geschichte weg, ist sie in den Teilen der
//! Splitter rechnerisch erhalten; diese Sammlung setzt sie zusammen.
//!
//! # ⚑ Wie geprüft wird
//!
//! - **Jeder Teil für sich** gegen die Teilwurzel des Abschnitts im Zustand
//!   ([`myl_types::archivteile::Teilbeweis::pruefen`]), sofort beim Eingang;
//!   wer Falsches liefert, wird für diese Sammlung gesperrt.
//! - **Alle Teile derselben Gruppe** tragen dieselbe Gruppenwurzel; ein Teil
//!   mit einer anderen gilt nicht.
//! - **Das Ergebnis** nur, wenn die neu kodierten Teile die Gruppenwurzel
//!   treffen ([`myl_types::archivteile::wiederherstellen`]).
//!
//! Gefragt wird je Index der Splitter, der ihn hält: Er liefert seinen Teil
//! aus der Ablage, auch ohne die Blöcke.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use myl_types::archivteile::{Code, Teilbeweis};
use myl_types::hash::Hash;

/// So viele Teile werden zugleich erfragt.
pub const ZUGLEICH: usize = 8;

/// Nach so langer Zeit ohne Antwort gilt eine Anfrage als verloren: die
/// Frist des Netzes und ein Rand, damit die Antwort nie einen fremden
/// Eintrag trifft.
pub const FRIST: Duration = Duration::from_secs(35);

/// Eine laufende Sammlung für die Gruppe an Stelle `stelle` des Abschnitts
/// der Grenze `grenze`.
#[derive(Debug)]
pub struct Teilsammlung {
    pub grenze: u64,
    pub stelle: u64,
    teilwurzel: Hash,
    code: Code,
    teile: BTreeMap<usize, Vec<u8>>,
    /// Ein geprüfter Beweis der Gruppe: Gruppenwurzel und Pfad zur
    /// Teilwurzel, für den eigenen Teil wiederverwendet.
    beweis: Option<Teilbeweis>,
    laufend: Vec<(libp2p::PeerId, usize, Instant)>,
    gesperrt: HashSet<libp2p::PeerId>,
}

impl Teilsammlung {
    pub fn neu(grenze: u64, stelle: u64, teilwurzel: Hash, code: Code) -> Self {
        Self {
            grenze,
            stelle,
            teilwurzel,
            code,
            teile: BTreeMap::new(),
            beweis: None,
            laufend: Vec::new(),
            gesperrt: HashSet::new(),
        }
    }

    /// Ob bei `von` eine Anfrage dieser Sammlung läuft.
    pub fn fragt(&self, von: &libp2p::PeerId) -> bool {
        self.laufend.iter().any(|(p, _, _)| p == von)
    }

    /// Wie viele geprüfte Teile vorliegen.
    pub fn anzahl(&self) -> usize {
        self.teile.len()
    }

    /// Ob genug Teile für die Gruppe vorliegen.
    pub fn genug(&self) -> bool {
        self.teile.len() >= self.code.k
    }

    /// **Der nächste zu fragende Teil**: aus `halter` (Index, Gegenstelle)
    /// einer, der weder vorliegt noch läuft, bei einer Gegenstelle, die
    /// nicht gesperrt ist und gerade nichts für diese Sammlung liefert.
    /// Vermerkt die Anfrage.
    pub fn naechste(&mut self, halter: &[(usize, libp2p::PeerId)]) -> Option<(usize, libp2p::PeerId)> {
        self.laufend.retain(|(_, _, seit)| seit.elapsed() <= FRIST);
        if self.laufend.len() >= ZUGLEICH || self.genug() {
            return None;
        }
        let (i, p) = halter.iter().copied().find(|(i, p)| {
            *i < self.code.n
                && !self.teile.contains_key(i)
                && !self.gesperrt.contains(p)
                && !self.laufend.iter().any(|(q, j, _)| q == p || j == i)
        })?;
        self.laufend.push((p, i, Instant::now()));
        Some((i, p))
    }

    /// `von` hatte nichts: für diese Sammlung gesperrt.
    pub fn nichts(&mut self, von: &libp2p::PeerId) {
        self.laufend.retain(|(p, _, _)| p != von);
        self.gesperrt.insert(*von);
    }

    /// **Ein Teil kommt an.** `Some(true)`, wenn er gilt; `Some(false)`,
    /// wenn er abgewiesen ist (die Gegenstelle ist dann gesperrt); `None`,
    /// wenn ihn diese Sammlung nicht erfragt hat.
    pub fn aufnehmen(&mut self, von: &libp2p::PeerId, grenze: u64, stueck: Vec<u8>, beweis: &Teilbeweis) -> Option<bool> {
        let i = self.laufend.iter().position(|(p, j, _)| p == von && *j as u64 == beweis.teil)?;
        self.laufend.remove(i);
        let gut = grenze == self.grenze
            && beweis.stelle == self.stelle
            && beweis.pruefen(&self.teilwurzel, &stueck, self.code.n)
            && self.beweis.as_ref().is_none_or(|b| b.gruppenwurzel == beweis.gruppenwurzel);
        if !gut {
            self.gesperrt.insert(*von);
            return Some(false);
        }
        self.beweis.get_or_insert_with(|| beweis.clone());
        self.teile.insert(beweis.teil as usize, stueck);
        Some(true)
    }

    /// **Setzt die Gruppe zusammen**: alle `n` Teile und die Blöcke der
    /// Gruppe (in Archivform), nur wenn sie die Gruppenwurzel treffen.
    pub fn zusammensetzen(&self) -> Option<myl_types::archivteile::Wiederhergestellt> {
        if !self.genug() {
            return None;
        }
        let gw = self.beweis.as_ref()?.gruppenwurzel;
        let wahl: Vec<(usize, Vec<u8>)> = self.teile.iter().map(|(i, t)| (*i, t.clone())).collect();
        myl_types::archivteile::wiederherstellen(&wahl, self.code, &gw)
    }

    /// Der Beweis für Teil `teil` aus allen Teilen der Gruppe.
    pub fn beweis_fuer(&self, alle: &[Vec<u8>], teil: usize) -> Option<Teilbeweis> {
        self.beweis.as_ref()?.fuer_teil(alle, teil)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_types::archivteile::{gruppenwurzel, kodieren, teilwurzel};

    fn abschnitt(code: Code) -> (Vec<Vec<Vec<u8>>>, Vec<Hash>, Hash) {
        let gruppen: Vec<Vec<Vec<u8>>> =
            (0..3u8).map(|s| vec![(0..900).map(|j| (j as u8).wrapping_mul(s + 3)).collect()]).collect();
        let teile: Vec<Vec<Vec<u8>>> = gruppen.iter().map(|g| kodieren(g, code)).collect();
        let wurzeln: Vec<Hash> = teile.iter().map(|t| gruppenwurzel(t).expect("Wurzel")).collect();
        let tw = teilwurzel(&wurzeln).expect("Teilwurzel");
        (teile, wurzeln, tw)
    }

    /// ⚑ **Aus `k` Haltern kommt der eigene Teil**, belegt wie von einem
    /// Halter der Blöcke; ein Lügner wird gesperrt und zählt nicht, wer
    /// nichts hat, auch nicht.
    #[test]
    fn aus_k_haltern_kommt_der_eigene_teil() {
        let code = Code::fuer(24).expect("Code");
        let (teile, wurzeln, tw) = abschnitt(code);
        let stelle = 1usize;
        let peers: Vec<libp2p::PeerId> = (0..code.n).map(|_| libp2p::PeerId::random()).collect();
        let eigener = 5usize;
        let halter: Vec<(usize, libp2p::PeerId)> = (0..code.n).filter(|i| *i != eigener).map(|i| (i, peers[i])).collect();
        let mut s = Teilsammlung::neu(77, stelle as u64, tw, code);
        let mut runden = 0;
        while !s.genug() {
            runden += 1;
            assert!(runden < 20, "kommt nicht zu k");
            let mut gefragt = Vec::new();
            while let Some(x) = s.naechste(&halter) {
                gefragt.push(x);
            }
            assert!(gefragt.len() <= ZUGLEICH);
            for (i, p) in gefragt {
                let bw = Teilbeweis::bauen(&teile[stelle], i, &wurzeln, stelle).expect("Beweis");
                match i {
                    // Der Lügner liefert einen fremden Teil unter seinem Index.
                    0 => assert_eq!(s.aufnehmen(&p, 77, teile[stelle][1].clone(), &bw), Some(false)),
                    1 => s.nichts(&p),
                    _ => assert_eq!(s.aufnehmen(&p, 77, teile[stelle][i].clone(), &bw), Some(true)),
                }
            }
        }
        assert!(!s.teile.contains_key(&0) && !s.teile.contains_key(&1));
        assert!(s.naechste(&halter).is_none(), "genug: nichts mehr fragen");
        let (alle, _) = s.zusammensetzen().expect("zusammen");
        assert_eq!(alle, teile[stelle]);
        let bw = s.beweis_fuer(&alle, eigener).expect("Beweis");
        assert!(bw.pruefen(&tw, &alle[eigener], code.n));
    }

    /// ⛔️ **Nur Erfragtes zählt**, und nur für die Stelle und Grenze der
    /// Sammlung.
    #[test]
    fn nur_erfragtes_zaehlt() {
        let code = Code::fuer(16).expect("Code");
        let (teile, wurzeln, tw) = abschnitt(code);
        let p = libp2p::PeerId::random();
        let mut s = Teilsammlung::neu(9, 2, tw, code);
        let bw = Teilbeweis::bauen(&teile[2], 4, &wurzeln, 2).expect("Beweis");
        assert_eq!(s.aufnehmen(&p, 9, teile[2][4].clone(), &bw), None, "nicht erfragt");
        assert_eq!(s.naechste(&[(4, p)]), Some((4, p)));
        assert_eq!(s.aufnehmen(&p, 8, teile[2][4].clone(), &bw), Some(false), "andere Grenze");
        let q = libp2p::PeerId::random();
        assert_eq!(s.naechste(&[(4, p), (6, q)]), Some((6, q)), "der Lügner bleibt gesperrt");
        let andere_stelle = Teilbeweis::bauen(&teile[1], 6, &wurzeln, 1).expect("Beweis");
        assert_eq!(s.aufnehmen(&q, 9, teile[1][6].clone(), &andere_stelle), Some(false), "andere Stelle");
        assert_eq!(s.anzahl(), 0);
    }
}
