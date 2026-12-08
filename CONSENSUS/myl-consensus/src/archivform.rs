//! **Die Archivform einer Gruppe von Bloecken** (2026-12-05, Konzept Archiv,
//! Teil B).
//!
//! # ⚑ Wozu
//!
//! Das Archiv haelt Bloecke in der gekuerzten Form (H7: Zeugen nur als Hash,
//! keine Erzeugerunterschrift). Auch die ist noch zu gross fuer eine lange
//! Geschichte, weil jeder Block Felder traegt, die beim Lesen ohnehin folgen:
//! Hoehe, Epoche, Vorgaengerhash, leere Laengen. Die Archivform laesst sie
//! weg und schreibt den Rest dicht: Slot und Zeitstempel als Differenzen,
//! Absender und Unterzeichner als Verweis in ein Verzeichnis der Gruppe.
//!
//! # ⚑ Verlustfrei fuer die Pruefung
//!
//! [`dekodieren`] gibt genau die gekuerzten Bloecke zurueck
//! ([`crate::block::Block::gekuerzt`]), also dieselben Blockhashes. Was sich
//! nicht dicht schreiben laesst (eine Hoehe, die nicht um eins waechst, eine
//! Epoche, die nicht aus der Hoehe folgt, ein Vorgaenger, der nicht der
//! vorige Block ist, ein Slot, der faellt), geht als roher Block mit. So ist
//! die Form fuer jede Folge von Bloecken richtig, nicht nur fuer eine gute.
//!
//! # ⚑ Kanonisch
//!
//! Dieselben Bloecke geben dieselben Bytes, gleich in welcher Form (voll oder
//! gekuerzt) ein Knoten sie haelt: Kodiert wird immer die gekuerzte Form.
//! Darauf beruht, dass alle Halter einer Gruppe dieselbe Teilwurzel rechnen.
//!
//! # Format (Fassung 1)
//!
//! ```text
//! Kopf:      Fassung u8 | Hoehe des ersten Blocks | Anzahl | Vorgaengerhash 32
//! Verzeichnis der Adressen:   Anzahl | je 32 Byte, in der Folge des ersten Auftretens
//! Verzeichnis der Kennungen:  Anzahl | je 32 Byte, ebenso
//! je Block:  Merkmale u8, dann je nach Merkmal
//!            roh:   Laenge | Borsh des gekuerzten Blocks
//!            dicht: Slot (Differenz) | Zeitstempel (Zickzack-Differenz) |
//!                   Zustandswurzel 32 | [Zertifikat] | [Transaktionen] |
//!                   [PoI-Buendel] | [Challenges] | [Urteile]
//! ```
//!
//! Zahlen ohne Angabe sind LEB128.

use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::hash::Hash;
use myl_types::ids::{Address, MinerId};

use crate::block::{epoche_fuer_hoehe, Anweisung, Block, BlockHeader, Transaktion, TxZeuge};
use crate::pruefpunkt::{Pruefpunktzertifikat, Quelle};

/// Die Fassung des Formats.
pub const FASSUNG: u8 = 1;

const M_TXS: u8 = 1;
const M_POI: u8 = 1 << 1;
const M_CHALLENGES: u8 = 1 << 2;
const M_URTEILE: u8 = 1 << 3;
const M_ZERTIFIKAT: u8 = 1 << 4;
const M_ROH: u8 = 1 << 7;

/// Hoechstens so viele Bloecke in einer Gruppe (eine Gruppe der Historie hat
/// 1 024; die Grenze schuetzt nur das Lesen fremder Bytes).
pub const GRUPPE_HOECHSTENS: u64 = 1 << 16;

fn schreib_zahl(aus: &mut Vec<u8>, mut x: u64) {
    loop {
        let b = (x & 0x7f) as u8;
        x >>= 7;
        if x == 0 {
            aus.push(b);
            return;
        }
        aus.push(b | 0x80);
    }
}

fn zickzack(x: i64) -> u64 {
    ((x << 1) ^ (x >> 63)) as u64
}

fn zurueck_zickzack(x: u64) -> i64 {
    ((x >> 1) as i64) ^ -((x & 1) as i64)
}

/// Ein Leser ueber Bytes, der bei jedem Fehler `None` gibt, nie panisch wird.
struct Leser<'a> {
    rest: &'a [u8],
}

impl<'a> Leser<'a> {
    fn byte(&mut self) -> Option<u8> {
        let (&b, rest) = self.rest.split_first()?;
        self.rest = rest;
        Some(b)
    }

    fn zahl(&mut self) -> Option<u64> {
        let mut x = 0u64;
        for i in 0..10 {
            let b = self.byte()?;
            let teil = u64::from(b & 0x7f);
            // Die zehnte Stelle darf nur noch ein Bit tragen.
            if i == 9 && teil > 1 {
                return None;
            }
            x |= teil << (7 * i);
            if b & 0x80 == 0 {
                return Some(x);
            }
        }
        None
    }

    fn bytes32(&mut self) -> Option<[u8; 32]> {
        if self.rest.len() < 32 {
            return None;
        }
        let (kopf, rest) = self.rest.split_at(32);
        self.rest = rest;
        kopf.try_into().ok()
    }

    fn borsh<T: BorshDeserialize>(&mut self) -> Option<T> {
        T::deserialize(&mut self.rest).ok()
    }

    fn stueck(&mut self, n: u64) -> Option<&'a [u8]> {
        let n = usize::try_from(n).ok()?;
        if self.rest.len() < n {
            return None;
        }
        let (kopf, rest) = self.rest.split_at(n);
        self.rest = rest;
        Some(kopf)
    }
}

/// Ein Verzeichnis: Eintraege in der Folge des ersten Auftretens.
struct Verzeichnis {
    eintraege: Vec<[u8; 32]>,
    index: std::collections::HashMap<[u8; 32], u64>,
}

impl Verzeichnis {
    fn neu() -> Self {
        Self { eintraege: Vec::new(), index: std::collections::HashMap::new() }
    }

    fn aufnehmen(&mut self, x: [u8; 32]) {
        if !self.index.contains_key(&x) {
            self.index.insert(x, self.eintraege.len() as u64);
            self.eintraege.push(x);
        }
    }

    fn schreiben(&self, aus: &mut Vec<u8>) {
        schreib_zahl(aus, self.eintraege.len() as u64);
        for e in &self.eintraege {
            aus.extend_from_slice(e);
        }
    }

    fn lesen(l: &mut Leser<'_>) -> Option<Vec<[u8; 32]>> {
        let n = l.zahl()?;
        // Mehr Eintraege, als Bytes da sind, gibt es nicht.
        if n > (l.rest.len() / 32) as u64 {
            return None;
        }
        (0..n).map(|_| l.bytes32()).collect()
    }
}

/// Laesst sich der Block dicht schreiben? Hoehe, Epoche und Vorgaenger
/// muessen beim Lesen folgen, der Slot darf nicht fallen.
fn dicht(b: &Block, hoehe: u64, vorher: &Hash, voriger_slot: u64) -> bool {
    b.header.height == hoehe
        && b.header.epoch == epoche_fuer_hoehe(hoehe)
        && b.header.prev_block_hash == *vorher
        && b.header.slot >= voriger_slot
        && b.unterschrift.is_none()
}

/// **Kodiert eine Gruppe aufeinanderfolgender Bloecke**, gleich in welcher
/// Form sie vorliegen (gekuerzt wird hier). Leer ergibt nur den Kopf.
pub fn kodieren(bloecke: &[Block]) -> Vec<u8> {
    let kurz: Vec<Block> = bloecke.iter().map(Block::gekuerzt).collect();
    let mut aus = vec![FASSUNG];
    let ab = kurz.first().map_or(0, |b| b.header.height);
    schreib_zahl(&mut aus, ab);
    schreib_zahl(&mut aus, kurz.len() as u64);
    let vorher = kurz.first().map_or(Hash::from_bytes([0; 32]), |b| b.header.prev_block_hash);
    aus.extend_from_slice(vorher.as_bytes());

    let mut adressen = Verzeichnis::neu();
    let mut kennungen = Verzeichnis::neu();
    for b in &kurz {
        for t in &b.txs {
            adressen.aufnehmen(*t.absender.as_bytes());
        }
        if let Some(z) = &b.header.pruefpunkt {
            for m in &z.unterzeichner {
                kennungen.aufnehmen(*m.as_bytes());
            }
        }
    }
    adressen.schreiben(&mut aus);
    kennungen.schreiben(&mut aus);

    let mut vorher = vorher;
    let (mut slot, mut zeit) = (0u64, 0u64);
    for (i, b) in kurz.iter().enumerate() {
        let hoehe = ab.saturating_add(i as u64);
        if !dicht(b, hoehe, &vorher, slot) {
            aus.push(M_ROH);
            let roh = borsh::to_vec(b).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
            schreib_zahl(&mut aus, roh.len() as u64);
            aus.extend_from_slice(&roh);
        } else {
            let mut m = 0u8;
            if !b.txs.is_empty() {
                m |= M_TXS;
            }
            if !b.poi_bundles.is_empty() {
                m |= M_POI;
            }
            if !b.challenges.is_empty() {
                m |= M_CHALLENGES;
            }
            if !b.verdicts.is_empty() {
                m |= M_URTEILE;
            }
            if b.header.pruefpunkt.is_some() {
                m |= M_ZERTIFIKAT;
            }
            aus.push(m);
            schreib_zahl(&mut aus, b.header.slot - slot);
            schreib_zahl(&mut aus, zickzack(b.header.timestamp_ms.wrapping_sub(zeit) as i64));
            aus.extend_from_slice(b.header.state_root.as_bytes());
            if let Some(z) = &b.header.pruefpunkt {
                schreib_zahl(&mut aus, z.hoehe);
                aus.extend_from_slice(z.block_hash.as_bytes());
                aus.extend_from_slice(z.bindung.as_bytes());
                schreib_zahl(&mut aus, z.quelle.hoehe);
                aus.extend_from_slice(z.quelle.block_hash.as_bytes());
                schreib_zahl(&mut aus, z.unterzeichner.len() as u64);
                for u in &z.unterzeichner {
                    schreib_zahl(&mut aus, kennungen.index[u.as_bytes()]);
                }
                z.aggregat.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
                z.signaturen_pq.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
            }
            if !b.txs.is_empty() {
                schreib_zahl(&mut aus, b.txs.len() as u64);
                for t in &b.txs {
                    schreib_zahl(&mut aus, adressen.index[t.absender.as_bytes()]);
                    schreib_zahl(&mut aus, t.nonce);
                    schreib_zahl(&mut aus, t.max_gebuehr);
                    t.anweisung.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
                    t.zeuge.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
                }
            }
            if !b.poi_bundles.is_empty() {
                b.poi_bundles.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
            }
            if !b.challenges.is_empty() {
                b.challenges.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
            }
            if !b.verdicts.is_empty() {
                b.verdicts.serialize(&mut aus).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
            }
        }
        slot = b.header.slot;
        zeit = b.header.timestamp_ms;
        vorher = b.hash();
    }
    aus
}

/// **Liest eine Gruppe zurueck**: die gekuerzten Bloecke, mit denselben
/// Hashes. `None` bei jedem Fehler, bei Bytes hinter dem letzten Block und
/// bei jeder Form, die nicht die kanonische ist.
pub fn dekodieren(bytes: &[u8]) -> Option<Vec<Block>> {
    let mut l = Leser { rest: bytes };
    if l.byte()? != FASSUNG {
        return None;
    }
    let ab = l.zahl()?;
    let anzahl = l.zahl()?;
    if anzahl > GRUPPE_HOECHSTENS {
        return None;
    }
    let mut vorher = Hash::from_bytes(l.bytes32()?);
    let adressen = Verzeichnis::lesen(&mut l)?;
    let kennungen = Verzeichnis::lesen(&mut l)?;
    // Jeder Block braucht mindestens ein Byte; mehr Platz vorab gibt es
    // nicht (sonst reservierten wenige Bytes Platz fuer 65 536 Bloecke).
    let mut aus = Vec::with_capacity(anzahl.min(l.rest.len() as u64) as usize);
    let (mut slot, mut zeit) = (0u64, 0u64);
    for i in 0..anzahl {
        let m = l.byte()?;
        let b = if m == M_ROH {
            let n = l.zahl()?;
            let roh = l.stueck(n)?;
            let b: Block = borsh::from_slice(roh).ok()?;
            // Roh heisst gekuerzt; eine volle Form gehoert nicht ins Archiv.
            if b != b.gekuerzt() {
                return None;
            }
            b
        } else {
            if m & !(M_TXS | M_POI | M_CHALLENGES | M_URTEILE | M_ZERTIFIKAT) != 0 {
                return None;
            }
            let hoehe = ab.checked_add(i)?;
            let s = slot.checked_add(l.zahl()?)?;
            let z = zeit.wrapping_add(zurueck_zickzack(l.zahl()?) as u64);
            let state_root = Hash::from_bytes(l.bytes32()?);
            let pruefpunkt = if m & M_ZERTIFIKAT != 0 {
                let hoehe = l.zahl()?;
                let block_hash = Hash::from_bytes(l.bytes32()?);
                let bindung = Hash::from_bytes(l.bytes32()?);
                let quelle = Quelle { hoehe: l.zahl()?, block_hash: Hash::from_bytes(l.bytes32()?) };
                let n = l.zahl()?;
                if n > kennungen.len() as u64 {
                    return None;
                }
                let unterzeichner = (0..n)
                    .map(|_| l.zahl().and_then(|x| kennungen.get(usize::try_from(x).ok()?)).map(|k| MinerId::new(*k)))
                    .collect::<Option<Vec<_>>>()?;
                Some(Pruefpunktzertifikat {
                    hoehe,
                    block_hash,
                    bindung,
                    quelle,
                    unterzeichner,
                    aggregat: l.borsh()?,
                    signaturen_pq: l.borsh()?,
                })
            } else {
                None
            };
            let mut b = Block::new(BlockHeader {
                height: hoehe,
                epoch: epoche_fuer_hoehe(hoehe),
                prev_block_hash: vorher,
                timestamp_ms: z,
                state_root,
                pruefpunkt,
                slot: s,
            });
            if m & M_TXS != 0 {
                let n = l.zahl()?;
                if n == 0 || n > l.rest.len() as u64 {
                    return None;
                }
                for _ in 0..n {
                    let absender = Address::new(*adressen.get(usize::try_from(l.zahl()?).ok()?)?);
                    let nonce = l.zahl()?;
                    let max_gebuehr = l.zahl()?;
                    let anweisung: Anweisung = l.borsh()?;
                    let zeuge: TxZeuge = l.borsh()?;
                    b.txs.push(Transaktion { absender, nonce, max_gebuehr, anweisung, zeuge });
                }
            }
            if m & M_POI != 0 {
                b.poi_bundles = l.borsh()?;
            }
            if m & M_CHALLENGES != 0 {
                b.challenges = l.borsh()?;
            }
            if m & M_URTEILE != 0 {
                b.verdicts = l.borsh()?;
            }
            // Eine leere Liste wird nie mit Merkmal geschrieben; sonst gaebe
            // es fuer denselben Block zwei Bytefolgen.
            if (m & M_POI != 0 && b.poi_bundles.is_empty())
                || (m & M_CHALLENGES != 0 && b.challenges.is_empty())
                || (m & M_URTEILE != 0 && b.verdicts.is_empty())
                || b != b.gekuerzt()
            {
                return None;
            }
            b
        };
        slot = b.header.slot;
        zeit = b.header.timestamp_ms;
        vorher = b.hash();
        aus.push(b);
    }
    // ⚑ Nur die kanonische Form gilt: Ueberlange Zahlen, ungenutzte
    //   Eintraege im Verzeichnis oder ein roher Block, der dicht haette stehen
    //   koennen, gaeben sonst fuer dieselben Bloecke mehrere Bytefolgen, und
    //   die Teilwurzel einer Gruppe waere nicht mehr eindeutig.
    (l.rest.is_empty() && kodieren(&aus) == bytes).then_some(aus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::Anweisung;

    fn netz() -> Hash {
        Hash::sha256(b"archivform")
    }

    /// Eine Kette von `n` Bloecken mit einer Ueberweisung je dritten Block,
    /// einem Zertifikat an Hoehe 150 und voller Erzeugerunterschrift.
    fn kette(n: u64) -> Vec<Block> {
        kette_mit(n, true)
    }

    fn kette_mit(n: u64, mit_tx: bool) -> Vec<Block> {
        let erzeuger = myl_types::pq::Schluesselbund::probe(1);
        let mut vorher = Hash::sha256(b"genesis");
        let mut aus = Vec::new();
        for h in 1..=n {
            let mut b = Block::new(BlockHeader {
                height: h,
                epoch: epoche_fuer_hoehe(h),
                prev_block_hash: vorher,
                timestamp_ms: 1_700_000_000_000 + h * 2_000 + (h % 7),
                state_root: Hash::sha256(&h.to_le_bytes()),
                pruefpunkt: None,
                slot: h + h / 10,
            });
            if mit_tx && h % 3 == 0 {
                let bund = myl_types::pq::Schluesselbund::probe((h % 5) as u8 + 2);
                let nach = Address::new([9; 32]);
                b.add_transaction(
                    Transaktion::signiere(&netz(), &bund, h, Anweisung::Ueberweisung { nach, betrag: h }).expect("signieren"),
                );
            }
            if mit_tx && h == 150 {
                let stimmen: Vec<crate::pruefpunkt::Pruefpunktstimme> = (1..=3u8)
                    .map(|i| {
                        let k = myl_types::pq::Schluesselbund::probe(i + 20);
                        let wer = MinerId::aus_schluessel(&k.kennschluessel().expect("pk"));
                        crate::pruefpunkt::Pruefpunktstimme::unterschreiben(
                            150,
                            Hash::sha256(b"z"),
                            Hash::sha256(b"b"),
                            Quelle { hoehe: 0, block_hash: Hash::sha256(b"genesis") },
                            wer,
                            &k,
                        )
                        .expect("Stimme")
                    })
                    .collect();
                b.header.pruefpunkt = Some(Pruefpunktzertifikat::aus_stimmen(&stimmen).expect("Zertifikat"));
            }
            b.unterschreiben(&erzeuger).expect("unterschreiben");
            vorher = b.hash();
            aus.push(b);
        }
        aus
    }

    /// ⚑ **Hin und zurueck dieselben gekuerzten Bloecke, dieselben Hashes**,
    /// gleich ob voll oder gekuerzt kodiert (kanonisch).
    #[test]
    fn hin_und_zurueck_dieselben_bloecke_und_hashes() {
        let voll = kette(300);
        let bytes = kodieren(&voll);
        let kurz: Vec<Block> = voll.iter().map(Block::gekuerzt).collect();
        assert_eq!(kodieren(&kurz), bytes, "kanonisch: voll und gekuerzt ergeben dieselben Bytes");
        let zurueck = dekodieren(&bytes).expect("lesen");
        assert_eq!(zurueck, kurz);
        for (a, b) in zurueck.iter().zip(&voll) {
            assert_eq!(a.hash(), b.hash());
        }
        assert_eq!(dekodieren(&kodieren(&[])), Some(vec![]));
    }

    /// ⚑ **Klein:** Ein leerer Block braucht unter 40 Byte, eine
    /// Ueberweisung unter 130.
    #[test]
    fn die_archivform_ist_klein() {
        let leer = kette_mit(300, false);
        let n = leer.len() as u64;
        let je_leer = (kodieren(&leer).len() as u64) / n;
        assert!(je_leer < 40, "leerer Block {je_leer} Byte");
        let gekuerzt: u64 = leer.iter().map(|b| borsh::object_length(&b.gekuerzt()).expect("l") as u64).sum::<u64>() / n;
        assert!(je_leer * 2 < gekuerzt, "Archivform {je_leer} gegen gekuerzt {gekuerzt}");
        // Dieselbe Kette mit und ohne Ueberweisungen (die Zustandswurzeln
        // haengen hier nicht an ihnen): der Unterschied je Ueberweisung.
        let mit_tx: Vec<Block> = kette_mit(149, true);
        let tx = mit_tx.iter().map(|b| b.txs.len() as u64).sum::<u64>();
        let je_tx = (kodieren(&mit_tx).len() as u64 - kodieren(&kette_mit(149, false)).len() as u64) / tx;
        assert!(je_tx < 130, "Ueberweisung {je_tx} Byte");
        eprintln!("[archivform] leerer Block {je_leer} Byte (gekuerzt {gekuerzt}), Ueberweisung {je_tx} Byte");
    }

    /// ⚑ **Was nicht dicht passt, geht roh mit, und richtig:** eine Luecke in
    /// der Hoehe, ein fremder Vorgaenger, ein fallender Slot.
    #[test]
    fn was_nicht_passt_geht_roh_und_richtig() {
        let mut bloecke = kette(40);
        bloecke[10].header.slot = 1;
        bloecke[20].header.prev_block_hash = Hash::sha256(b"fremd");
        bloecke.remove(30);
        let kurz: Vec<Block> = bloecke.iter().map(Block::gekuerzt).collect();
        assert_eq!(dekodieren(&kodieren(&bloecke)), Some(kurz));
    }

    /// ⛔️ **Beschaedigte Bytes geben `None`, nie eine Panik und nie still
    /// einen anderen Block mit gleicher Laenge.** Jedes einzelne gekippte
    /// Byte und jedes Abschneiden.
    #[test]
    fn beschaedigte_bytes_geben_nichts_falsches() {
        let voll = kette(60);
        let bytes = kodieren(&voll);
        let echt = dekodieren(&bytes).expect("lesen");
        for i in 0..bytes.len() {
            let mut b = bytes.clone();
            b[i] ^= 0x41;
            if let Some(x) = dekodieren(&b) {
                // Ein gekipptes Byte kann eine andere, gueltige Gruppe ergeben;
                // dann muss sie sich in Hashes unterscheiden.
                assert_ne!(x.iter().map(Block::hash).collect::<Vec<_>>(), echt.iter().map(Block::hash).collect::<Vec<_>>(), "Byte {i}");
            }
        }
        for n in 0..bytes.len() {
            assert_eq!(dekodieren(&bytes[..n]), None, "abgeschnitten bei {n}");
        }
        let mut mehr = bytes.clone();
        mehr.push(0);
        assert_eq!(dekodieren(&mehr), None, "Bytes hinter dem letzten Block");
    }
}
