//! ⚑ **Kompaktbloecke** (NETWORKING 4.1, 2026-12-08): ein Block, der statt
//! seiner Transaktionen nur deren Kennungen traegt.
//!
//! # Warum
//!
//! Jede Transaktion kommt zweimal ueber jede Leitung: zuerst als Transaktion,
//! dann noch einmal im Block. 📌 Im Podlauf `lang-e2` (40 Transaktionen je
//! Sekunde zu rund 7,4 KB, Slot 600 ms) wog ein Block rund 180 KB, und ein
//! Erzeuger reichte ihn an jede Gegenstelle; auf Leitungen von 20 Mbit/s lief
//! auch die eigene Warteschlange der Bloecke voll, eine Gabel ging 107 Bloecke
//! tief, und die Knoten fanden erst nach 274 s wieder zusammen. Ein
//! Kompaktblock wiegt dort rund 6 KB, meist die Unterschrift des Erzeugers.
//!
//! # Wie
//!
//! Der Empfaenger sucht jede Kennung im eigenen Mempool und im Puffer der
//! noch ungeprueften Transaktionen. Fehlt etwas, fragt er den, von dem der
//! Kompaktblock kam, nach genau diesen Stellen
//! ([`crate::nachschub::Nachforderung::KompaktTeile`]). Der antwortet aus
//! seinem [`Teilspeicher`]: Weitergereicht hat er nur, was er selbst
//! zusammengesetzt und geprueft hatte, also haelt er den ganzen Block.
//!
//! ⛔️ **Weitergereicht wird erst der zusammengesetzte, gepruefte Block.** Der
//! Blockhash deckt die Transaktionen selbst, nicht eine Wurzel im Kopf; ein
//! Kompaktblock laesst sich also erst pruefen, wenn er vollstaendig ist. Wer
//! nur die Unterschrift gegen einen mitgeschickten Hash pruefte und dann
//! weiterreichte, liesse einen Angreifer beliebig viele falsche
//! Kennungslisten unter einer echten Unterschrift verbreiten.
//!
//! Der Block selbst, sein Hash und seine Pruefung bleiben, wie sie sind:
//! Der Kompaktblock ist nur die Form auf dem Weg.

use std::collections::{HashMap, VecDeque};

use borsh::{BorshDeserialize, BorshSerialize};
use myl_consensus::block::{Block, BlockHeader, Erzeugerunterschrift, Transaktion};
use myl_ledger::transitions::Verdict;
use myl_types::challenge::Challenge;
use myl_types::core_types::PoIBundle;
use myl_types::Hash;

/// So viele zusammengesetzte Bloecke haelt ein Knoten, um Fehlendes
/// nachzuliefern. Bei einem Slot von 600 ms sind das rund 20 s; wer spaeter
/// fragt, holt ueber das gewoehnliche Nachholen.
pub const TEILSPEICHER_BLOECKE: usize = 32;

/// So viele Kompaktbloecke warten hoechstens zugleich auf fehlende Teile.
/// Mehr wartende hiessen, dass der Knoten weit zurueckliegt; dann holt das
/// gewoehnliche Nachholen ganze Bloecke.
pub const WARTENDE_HOECHSTENS: usize = 16;

/// So lange wartet ein Kompaktblock auf seine fehlenden Teile.
pub const WARTEN_HOECHSTENS: std::time::Duration = std::time::Duration::from_secs(10);

/// So viele Stellen fragt eine Nachforderung hoechstens.
pub const TEILE_JE_ANFRAGE: usize = 4096;

/// Ein Block mit den Kennungen seiner Transaktionen.
///
/// Dieselben Felder wie [`Block`], `txs` durch `kennungen` ersetzt, dazu der
/// Hash des Blocks: Mit ihm fragt der Empfaenger nach fehlenden Teilen, und
/// gegen ihn wird der zusammengesetzte Block geprueft.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Kompaktblock {
    pub hash: Hash,
    pub header: BlockHeader,
    /// Die Kennungen der Transaktionen ([`Transaktion::kennung`]), in der
    /// Reihenfolge des Blocks.
    pub kennungen: Vec<Hash>,
    pub poi_bundles: Vec<PoIBundle>,
    pub challenges: Vec<Challenge>,
    pub verdicts: Vec<Verdict>,
    pub unterschrift: Option<Erzeugerunterschrift>,
}

/// Was beim Zusammensetzen herauskam.
#[derive(Debug)]
pub enum Zusammengesetzt {
    /// Vollstaendig, und der Hash stimmt.
    Fertig(Box<Block>),
    /// Diese Stellen fehlen noch.
    Fehlend(Vec<u32>),
    /// Vollstaendig, aber der Hash stimmt nicht: Die Kennungen gehoeren nicht
    /// zu diesem Block. Ein ehrlicher Knoten reicht so etwas nie weiter.
    Falsch,
}

impl Kompaktblock {
    /// Die kompakte Form eines Blocks.
    pub fn aus_block(block: &Block) -> Self {
        Self {
            hash: block.hash(),
            header: block.header.clone(),
            kennungen: block.txs.iter().map(Transaktion::kennung).collect(),
            poi_bundles: block.poi_bundles.clone(),
            challenges: block.challenges.clone(),
            verdicts: block.verdicts.clone(),
            unterschrift: block.unterschrift.clone(),
        }
    }

    /// Als Bytes fuers Gossip.
    pub fn als_bytes(&self) -> Option<Vec<u8>> {
        borsh::to_vec(self).ok()
    }

    /// Aus Bytes zurueck; `None` bei allem, was nicht passt, auch bei
    /// Anhaengseln.
    pub fn aus_bytes(daten: &[u8]) -> Option<Self> {
        let mut rest = daten;
        match Self::deserialize(&mut rest) {
            Ok(k) if rest.is_empty() => Some(k),
            _ => None,
        }
    }

    /// Setzt den Block aus den gefundenen Transaktionen zusammen; `txs` hat
    /// eine Stelle je Kennung.
    pub fn zusammensetzen(&self, txs: Vec<Option<Transaktion>>) -> Zusammengesetzt {
        let fehlend: Vec<u32> = txs.iter().enumerate().filter(|(_, t)| t.is_none()).map(|(i, _)| i as u32).collect();
        if txs.len() != self.kennungen.len() {
            return Zusammengesetzt::Falsch;
        }
        if !fehlend.is_empty() {
            return Zusammengesetzt::Fehlend(fehlend);
        }
        let block = Block {
            header: self.header.clone(),
            txs: txs.into_iter().flatten().collect(),
            poi_bundles: self.poi_bundles.clone(),
            challenges: self.challenges.clone(),
            verdicts: self.verdicts.clone(),
            unterschrift: self.unterschrift.clone(),
        };
        if block.hash() != self.hash {
            return Zusammengesetzt::Falsch;
        }
        Zusammengesetzt::Fertig(Box::new(block))
    }
}

/// ⚑ **Die zuletzt zusammengesetzten oder selbst gebauten Bloecke**, nach
/// Hash, damit ein Knoten nachliefern kann, was er weitergereicht hat.
#[derive(Default)]
pub struct Teilspeicher {
    bloecke: VecDeque<(Hash, Block)>,
}

impl Teilspeicher {
    /// Merkt sich einen Block; der aelteste faellt, wenn voll.
    pub fn merken(&mut self, hash: Hash, block: Block) {
        if self.bloecke.iter().any(|(h, _)| *h == hash) {
            return;
        }
        if self.bloecke.len() >= TEILSPEICHER_BLOECKE {
            self.bloecke.pop_front();
        }
        self.bloecke.push_back((hash, block));
    }

    /// Ob der Block bekannt ist.
    pub fn kennt(&self, hash: &Hash) -> bool {
        self.bloecke.iter().any(|(h, _)| h == hash)
    }

    /// Die Transaktionen an diesen Stellen, so viele, wie in `budget` Bytes
    /// passen; `None`, wenn der Block nicht bekannt ist.
    pub fn teile(&self, hash: &Hash, stellen: &[u32], budget: usize) -> Option<Vec<(u32, Transaktion)>> {
        let (_, block) = self.bloecke.iter().find(|(h, _)| h == hash)?;
        let mut aus = Vec::new();
        let mut bytes = 0usize;
        for &i in stellen.iter().take(TEILE_JE_ANFRAGE) {
            let Some(tx) = block.txs.get(i as usize) else {
                continue;
            };
            let n = borsh::object_length(tx).unwrap_or(usize::MAX);
            if bytes.saturating_add(n) > budget {
                break;
            }
            bytes += n;
            aus.push((i, tx.clone()));
        }
        Some(aus)
    }
}

/// Ein Kompaktblock, der auf fehlende Teile wartet.
pub struct Wartend {
    pub kompakt: Kompaktblock,
    pub txs: Vec<Option<Transaktion>>,
    pub marke: Option<myl_net::Pruefmarke>,
    pub von: libp2p::PeerId,
    pub seit: std::time::Instant,
}

/// Die wartenden Kompaktbloecke, nach Hash, hoechstens [`WARTENDE_HOECHSTENS`].
#[derive(Default)]
pub struct Wartende {
    je_hash: HashMap<Hash, Wartend>,
}

impl Wartende {
    /// Legt einen wartenden ab; zurueck kommt er, wenn kein Platz ist oder
    /// derselbe Block schon wartet (seine Pruefmarke braucht dann ein
    /// Urteil).
    pub fn ablegen(&mut self, w: Wartend) -> Result<(), Box<Wartend>> {
        if self.je_hash.len() >= WARTENDE_HOECHSTENS || self.je_hash.contains_key(&w.kompakt.hash) {
            return Err(Box::new(w));
        }
        self.je_hash.insert(w.kompakt.hash, w);
        Ok(())
    }

    /// Fuellt die gelieferten Teile ein, wenn sie von der gefragten
    /// Gegenstelle kommen und ihre Kennung stimmt; gibt den wartenden
    /// zurueck, sobald nichts mehr fehlt, und mit `false`, wenn danach noch
    /// etwas fehlt (dann ist er ebenfalls entnommen: Eine zweite Frage
    /// stellt der Knoten nicht, das Nachholen uebernimmt).
    pub fn einfuellen(&mut self, hash: &Hash, von: &libp2p::PeerId, teile: Vec<(u32, Transaktion)>) -> Option<(Wartend, bool)> {
        if self.je_hash.get(hash).is_none_or(|w| w.von != *von) {
            return None;
        }
        let mut w = self.je_hash.remove(hash)?;
        for (i, tx) in teile {
            let i = i as usize;
            if w.kompakt.kennungen.get(i) == Some(&tx.kennung()) {
                if let Some(platz) = w.txs.get_mut(i) {
                    *platz = Some(tx);
                }
            }
        }
        let vollstaendig = w.txs.iter().all(Option::is_some);
        Some((w, vollstaendig))
    }

    /// Ob irgendein Block wartet.
    pub fn ist_leer(&self) -> bool {
        self.je_hash.is_empty()
    }

    /// ⚑ **Aus dem Gossip ergaenzen** (2026-12-08): Die fehlenden
    /// Transaktionen sind oft schon unterwegs, wenn der Kompaktblock ueber
    /// den Eilweg ankommt, und unter Last ist die Antwort auf die
    /// Nachforderung langsamer als sie (in `lang-k2` in der Mitte 1,2 s).
    /// Jede gepruefte Transaktion fuellt deshalb passende Stellen; zurueck
    /// kommen die Bloecke, denen nichts mehr fehlt. Was zuerst da ist,
    /// zaehlt; eine spaetere Antwort findet keinen Wartenden mehr.
    pub fn aus_dem_gossip(&mut self, neu: &HashMap<Hash, Transaktion>) -> Vec<Wartend> {
        let mut fertig = Vec::new();
        for (hash, w) in self.je_hash.iter_mut() {
            let mut voll = true;
            for (platz, kennung) in w.txs.iter_mut().zip(&w.kompakt.kennungen) {
                if platz.is_none() {
                    *platz = neu.get(kennung).cloned();
                    voll &= platz.is_some();
                }
            }
            if voll {
                fertig.push(*hash);
            }
        }
        fertig.into_iter().filter_map(|h| self.je_hash.remove(&h)).collect()
    }

    /// Nimmt alle, die bei `von` warten (die Anfrage dorthin ist
    /// gescheitert).
    pub fn von_nehmen(&mut self, von: &libp2p::PeerId) -> Vec<Wartend> {
        let hashes: Vec<Hash> = self.je_hash.iter().filter(|(_, w)| w.von == *von).map(|(h, _)| *h).collect();
        hashes.into_iter().filter_map(|h| self.je_hash.remove(&h)).collect()
    }

    /// Nimmt alle, die laenger als [`WARTEN_HOECHSTENS`] warten.
    pub fn abgelaufen(&mut self, jetzt: std::time::Instant) -> Vec<Wartend> {
        let hashes: Vec<Hash> =
            self.je_hash.iter().filter(|(_, w)| jetzt.duration_since(w.seit) > WARTEN_HOECHSTENS).map(|(h, _)| *h).collect();
        hashes.into_iter().filter_map(|h| self.je_hash.remove(&h)).collect()
    }

    /// Ob dieser Block schon wartet.
    pub fn wartet(&self, hash: &Hash) -> bool {
        self.je_hash.contains_key(hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_consensus::block::Block;

    /// Ein echter Block der Probekette mit `n` unterschriebenen Burns.
    fn block_mit(n: usize) -> Block {
        use myl_consensus::block::Anweisung;
        let mut k = crate::kette::Kette::probestand();
        for i in 0..n {
            let wer = (i % 4) as u8 + 1;
            let tx = Transaktion::signiere(&crate::kette::Kette::startwert(), &crate::kette::probeschluessel(wer), (i / 4) as u64, Anweisung::Burn { betrag: 1 })
                .expect("signieren");
            assert!(k.aufnehmen(tx));
        }
        let b = k.baue_block();
        assert_eq!(b.txs.len(), n);
        b
    }

    /// ⚑ Hin und zurueck: Aus der kompakten Form und den Transaktionen
    /// entsteht derselbe Block mit demselben Hash.
    #[test]
    fn ein_kompaktblock_wird_wieder_derselbe_block() {
        let b = block_mit(5);
        let k = Kompaktblock::aus_block(&b);
        assert_eq!(k.kennungen.len(), 5);
        let txs = b.txs.iter().cloned().map(Some).collect();
        match k.zusammensetzen(txs) {
            Zusammengesetzt::Fertig(z) => {
                assert_eq!(z.hash(), b.hash());
                assert_eq!(*z, b);
            }
            andere => panic!("nicht fertig: {andere:?}"),
        }
        assert_eq!(Kompaktblock::aus_bytes(&k.als_bytes().expect("Bytes")), Some(k));
    }

    /// Was fehlt, wird mit seiner Stelle genannt.
    #[test]
    fn fehlende_stellen_werden_genannt() {
        let b = block_mit(4);
        let k = Kompaktblock::aus_block(&b);
        let mut txs: Vec<Option<Transaktion>> = b.txs.iter().cloned().map(Some).collect();
        txs[1] = None;
        txs[3] = None;
        match k.zusammensetzen(txs) {
            Zusammengesetzt::Fehlend(f) => assert_eq!(f, vec![1, 3]),
            andere => panic!("{andere:?}"),
        }
    }

    /// ⛔️ Eine Kennungsliste, die nicht zum Hash passt, ergibt keinen Block,
    /// auch wenn jede Transaktion fuer sich echt ist.
    #[test]
    fn vertauschte_transaktionen_ergeben_keinen_block() {
        let b = block_mit(3);
        let mut k = Kompaktblock::aus_block(&b);
        k.kennungen.swap(0, 1);
        let txs = vec![Some(b.txs[1].clone()), Some(b.txs[0].clone()), Some(b.txs[2].clone())];
        assert!(matches!(k.zusammensetzen(txs), Zusammengesetzt::Falsch));
    }

    /// Ein Kompaktblock ist viel kleiner als sein Block.
    #[test]
    fn ein_kompaktblock_ist_klein() {
        let b = block_mit(24);
        let voll = borsh::to_vec(&b).expect("Bytes").len();
        let kompakt = Kompaktblock::aus_block(&b).als_bytes().expect("Bytes").len();
        assert!(kompakt * 4 < voll, "kompakt {kompakt}, voll {voll}");
    }

    /// Nachgeliefert wird nur aus Bekanntem, und nur Teile mit passender
    /// Kennung kommen in den wartenden Block, nur von der gefragten
    /// Gegenstelle.
    #[test]
    fn nachgeliefert_wird_nur_was_passt() {
        let b = block_mit(4);
        let k = Kompaktblock::aus_block(&b);
        let mut speicher = Teilspeicher::default();
        assert!(speicher.teile(&k.hash, &[0], usize::MAX).is_none());
        speicher.merken(k.hash, b.clone());
        let teile = speicher.teile(&k.hash, &[2, 3, 99], usize::MAX).expect("bekannt");
        assert_eq!(teile.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![2, 3]);

        let von = libp2p::PeerId::random();
        let mut wartende = Wartende::default();
        let mut txs: Vec<Option<Transaktion>> = b.txs.iter().cloned().map(Some).collect();
        txs[2] = None;
        txs[3] = None;
        assert!(wartende.ablegen(Wartend { kompakt: k.clone(), txs, marke: None, von, seit: std::time::Instant::now() }).is_ok());
        // Von einer anderen Gegenstelle: nichts.
        assert!(wartende.einfuellen(&k.hash, &libp2p::PeerId::random(), teile.clone()).is_none());
        // Eine falsche Transaktion an Stelle 2: bleibt leer.
        let falsch = vec![(2u32, b.txs[0].clone()), (3u32, b.txs[3].clone())];
        let (w, fertig) = wartende.einfuellen(&k.hash, &von, falsch).expect("wartet");
        assert!(!fertig);
        assert!(w.txs[2].is_none() && w.txs[3].is_some());
        assert!(!wartende.wartet(&k.hash));
    }

    /// Der Speicher vergisst den aeltesten, die Wartenden sind gedeckelt.
    /// Fehlende Stellen fuellen sich aus dem Gossip; fertig ist ein Block
    /// erst, wenn keine mehr fehlt, und eine spaetere Antwort findet ihn
    /// nicht mehr.
    #[test]
    fn fehlendes_kommt_auch_aus_dem_gossip() {
        let b = block_mit(3);
        let k = Kompaktblock::aus_block(&b);
        let von = libp2p::PeerId::random();
        let mut wartende = Wartende::default();
        let txs = vec![Some(b.txs[0].clone()), None, None];
        assert!(wartende.ablegen(Wartend { kompakt: k.clone(), txs, marke: None, von, seit: std::time::Instant::now() }).is_ok());
        let eine: HashMap<Hash, Transaktion> = [(b.txs[1].kennung(), b.txs[1].clone())].into_iter().collect();
        assert!(wartende.aus_dem_gossip(&eine).is_empty(), "eine Stelle fehlt noch");
        assert!(wartende.wartet(&k.hash));
        let andere: HashMap<Hash, Transaktion> = [(b.txs[2].kennung(), b.txs[2].clone())].into_iter().collect();
        let mut fertig = wartende.aus_dem_gossip(&andere);
        assert_eq!(fertig.len(), 1);
        let w = fertig.pop().expect("fertig");
        assert!(matches!(w.kompakt.zusammensetzen(w.txs), Zusammengesetzt::Fertig(z) if *z == b));
        assert!(wartende.ist_leer());
        assert!(wartende.einfuellen(&k.hash, &von, vec![(1, b.txs[1].clone())]).is_none(), "die spaete Antwort findet niemanden");
    }

    #[test]
    fn speicher_und_wartende_sind_gedeckelt() {
        let mut speicher = Teilspeicher::default();
        for i in 0..(TEILSPEICHER_BLOECKE + 1) {
            let mut b = block_mit(0);
            b.header.height = i as u64;
            speicher.merken(b.hash(), b);
        }
        let mut erster = block_mit(0);
        erster.header.height = 0;
        assert!(!speicher.kennt(&erster.hash()));
        let mut wartende = Wartende::default();
        for i in 0..(WARTENDE_HOECHSTENS + 1) {
            let mut b = block_mit(0);
            b.header.height = 100 + i as u64;
            let k = Kompaktblock::aus_block(&b);
            let ok = wartende.ablegen(Wartend { kompakt: k, txs: Vec::new(), marke: None, von: libp2p::PeerId::random(), seit: std::time::Instant::now() }).is_ok();
            assert_eq!(ok, i < WARTENDE_HOECHSTENS);
        }
    }
}
