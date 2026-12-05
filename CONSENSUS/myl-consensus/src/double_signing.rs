//! Double-Signing-Erkennung — Whitepaper Kap. 5.5.
//!
//! Erkennt und bestraft Validator, die in derselben Runde zwei verschiedene
//! Blöcke signiert haben (Double-Signing).
//!
//! **Beweislast:** Ein Double-Signing-Beweis ist nur dann etwas wert,
//! wenn er von jedem Dritten **nachprüfbar** ist. Ein Beweis besteht
//! daher aus zwei echten BLS-Signaturen desselben Validators über
//! dieselbe Runde, aber verschiedene Block-Hashes. Die Prüfung
//! ([`DoubleSignProof::verify`]) verlangt zwingend den öffentlichen
//! Schlüssel des Beschuldigten — eine Prüfung ohne Schlüssel kann
//! Double-Signing nicht von Verleumdung unterscheiden und darf es
//! daher auch nicht versuchen.
//!
//! **Konsens-Feld:** Die Double-Signing-Erkennung ist Teil des Konsensvertrags.
//! Änderungen nur über Governance (Kap. 10.3).

use crate::signing::vote_message;
use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::bls::{BlsPublicKey, BlsSignature};
use myl_types::hash::Hash;
use myl_types::ids::MinerId;

/// Ein Beweis für Double-Signing.
///
/// Enthält die beiden tatsächlich abgegebenen Signaturen. Ein Beweis
/// ohne echte Signaturen ist wertlos und wird von [`Self::verify`]
/// abgelehnt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct DoubleSignProof {
    /// Miner-ID des Validators.
    pub miner_id: MinerId,
    /// Runde, in der das Double-Signing auftrat.
    pub round: u64,
    /// Erster Block-Hash.
    pub block_hash_1: Hash,
    /// Zweiter Block-Hash (unterschiedlich vom ersten).
    pub block_hash_2: Hash,
    /// BLS-Signatur des Validators über `(Runde, block_hash_1)`.
    pub signature_1: BlsSignature,
    /// BLS-Signatur des Validators über `(Runde, block_hash_2)`.
    pub signature_2: BlsSignature,
}

/// Fehler bei der Double-Signing-Erkennung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubleSignError {
    /// Die beiden Block-Hashes sind identisch — kein Double-Signing.
    IdenticalBlocks,
    /// Die beiden Signaturen sind identisch — kein Double-Signing.
    IdenticalSignatures,
    /// Mindestens eine der beiden Signaturen ist unter dem angegebenen
    /// öffentlichen Schlüssel nicht gültig.
    InvalidSignature,
    /// Validator nicht gefunden.
    ValidatorNotFound,
    /// Die beiden Unterschriften stammen von verschiedenen Schlüsseln
    /// (2026-10-27, [`Doppelbeleg`]).
    VerschiedeneTaeter,
    /// Die beiden Werte nennen verschiedene Höhen (bei Blöcken: oder
    /// verschiedene Slots): kein Widerspruch.
    VerschiedeneHoehen,
}

impl std::fmt::Display for DoubleSignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IdenticalBlocks => {
                write!(f, "Kein Double-Signing: beide Block-Hashes identisch")
            }
            Self::IdenticalSignatures => {
                write!(f, "Kein Double-Signing: beide Signaturen identisch")
            }
            Self::InvalidSignature => {
                write!(f, "Ungültige Signatur im Double-Signing-Beweis")
            }
            Self::ValidatorNotFound => write!(f, "Validator nicht gefunden"),
            Self::VerschiedeneTaeter => write!(f, "Kein Doppelbeleg: zwei verschiedene Schlüssel"),
            Self::VerschiedeneHoehen => write!(f, "Kein Doppelbeleg: zwei verschiedene Höhen"),
        }
    }
}

impl std::error::Error for DoubleSignError {}

impl DoubleSignProof {
    /// Prüft den Double-Signing-Beweis vollständig.
    ///
    /// Ein Beweis gilt genau dann, wenn **alle** folgenden Punkte gelten:
    /// 1. Die beiden Block-Hashes sind verschieden (sonst kein Konflikt).
    /// 2. Die beiden Signaturen sind verschieden.
    /// 3. `signature_1` ist eine gültige BLS-Signatur von `pubkey` über
    ///    die kanonische Vote-Botschaft zu `(round, block_hash_1)`.
    /// 4. `signature_2` gilt entsprechend für `block_hash_2`.
    ///
    /// Punkt 3 und 4 sind der eigentliche Beweis: nur der Inhaber des
    /// privaten Schlüssels kann beide Signaturen erzeugt haben. Ohne
    /// diese Prüfung könnte jeder Beliebige einen „Beweis" gegen jeden
    /// beliebigen Validator fabrizieren.
    ///
    /// **Parameter:**
    /// - `pubkey`: öffentlicher BLS-Schlüssel des beschuldigten Validators
    ///   (aus der [`crate::ValidatorRegistry`])
    ///
    /// **Returns:** `Ok(())`, wenn das Double-Signing bewiesen ist.
    pub fn verify(&self, pubkey: &BlsPublicKey) -> Result<(), DoubleSignError> {
        if self.block_hash_1 == self.block_hash_2 {
            return Err(DoubleSignError::IdenticalBlocks);
        }

        if self.signature_1 == self.signature_2 {
            return Err(DoubleSignError::IdenticalSignatures);
        }

        let msg_1 = vote_message(self.round, &self.block_hash_1);
        if !pubkey.verify(&msg_1, &self.signature_1) {
            return Err(DoubleSignError::InvalidSignature);
        }

        let msg_2 = vote_message(self.round, &self.block_hash_2);
        if !pubkey.verify(&msg_2, &self.signature_2) {
            return Err(DoubleSignError::InvalidSignature);
        }

        Ok(())
    }

    /// Berechnet den Proof-Hash (für On-Chain-Referenz).
    ///
    /// Bindet auch die Signaturen ein, damit zwei Beweise mit gleichen
    /// Blöcken, aber verschiedenen Signaturen unterscheidbar bleiben.
    pub fn hash(&self) -> Hash {
        let mut data = Vec::new();
        data.extend_from_slice(self.miner_id.as_bytes());
        data.extend_from_slice(&self.round.to_le_bytes());
        data.extend_from_slice(self.block_hash_1.as_bytes());
        data.extend_from_slice(self.block_hash_2.as_bytes());
        data.extend_from_slice(&self.signature_1.0);
        data.extend_from_slice(&self.signature_2.0);
        Hash::sha256(&data)
    }
}

/// Ein Block, wie ihn ein [`Doppelbeleg`] trägt: Kopf, Rumpf als rohe Bytes
/// und die Unterschrift des Erzeugers.
///
/// ⚑ **Rohe Bytes statt eines `Block`**, mit Absicht: Ein Block enthält
/// Transaktionen, eine Transaktion kann einen Beleg enthalten, und ein Beleg
/// mit Blöcken wäre ein rekursiver Typ. Beliebig tief verschachtelte Belege
/// ließen beim Lesen den Stack wachsen. Für den Beleg reicht der Hash, und
/// der folgt aus Kopf und Rumpf ([`crate::block::Block::hash_aus_teilen`]).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Belegblock {
    /// Der Kopf, aus dem die Höhe kommt.
    pub kopf: crate::block::BlockHeader,
    /// `Block::rumpfbytes`.
    pub rumpf: Vec<u8>,
    /// Die Unterschrift des Erzeugers.
    pub unterschrift: crate::block::Erzeugerunterschrift,
    /// ⚑ Der ML-DSA-87-Schlüssel des Erzeugers (2026-12-04, 9.2): Die
    /// Unterschrift trägt nur seinen Fingerabdruck, und ein Beleg muss ohne
    /// weiteren Zustand prüfbar bleiben.
    pub pq_schluessel: myl_types::pq::MlDsaSchluessel,
}

impl Belegblock {
    /// Aus einem unterschriebenen Block und dem ML-DSA-Schlüssel seines
    /// Erzeugers; `None` ohne Unterschrift.
    pub fn aus_block(b: &crate::block::Block, pq_schluessel: myl_types::pq::MlDsaSchluessel) -> Option<Self> {
        Some(Self { kopf: b.header.clone(), rumpf: b.rumpfbytes(), unterschrift: b.unterschrift.clone()?, pq_schluessel })
    }

    fn hash(&self) -> Hash {
        crate::block::Block::hash_aus_teilen(&self.kopf, &self.rumpf)
    }

    fn unterschrift_traegt(&self) -> bool {
        self.unterschrift.traegt(&crate::block::erzeugernachricht_zum_hash(&self.hash()), Some(&self.pq_schluessel))
    }
}

/// ⚑ **Ein Beleg für eine Doppelunterschrift** (Festlegung des
/// Projektinhabers vom 2026-10-27, CONSENSUS 7.6): zwei Unterschriften
/// desselben Schlüssels für zwei verschiedene Werte, wo es nur einen geben
/// darf. Jeder Dritte kann ihn ohne weiteren Zustand prüfen
/// ([`Self::schuldiger`]).
///
/// - **Erzeuger:** zwei Blöcke derselben Höhe und desselben Slots vom
///   selben Erzeuger (der Slot seit 2026-11-04, Erzeugerplan). Das ist
///   der Fall, in dem zwischen zwei Prüfpunkten nur die Unterschrift des
///   Erzeugers gilt.
/// - **Prüfpunkt:** zwei Prüfpunktstimmen desselben Wählers, die sich
///   widersprechen ([`crate::pruefpunkt::widersprechen`]): dieselbe Höhe mit
///   anderem Block, anderer Bindung oder anderer Quelle, oder eine Stimme,
///   die die andere umschliesst (seit 2026-11-04). Zwei
///   endgültige Pruefpunkte auf zwei Zweigen brauchen ein Drittel solcher
///   Stimmen; dieser Beleg macht sie teuer.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Doppelbeleg {
    /// Zwei Blöcke derselben Höhe vom selben Erzeuger (in einer `Box`,
    /// weil sie viel grösser sind als zwei Stimmen; die Kodierung ist
    /// dieselbe).
    Erzeuger(Box<Belegblock>, Box<Belegblock>),
    /// Zwei Stimmen desselben Wählers, die sich widersprechen.
    Pruefpunkt {
        /// Die erste Stimme.
        erste: Box<crate::pruefpunkt::Pruefpunktstimme>,
        /// Die zweite Stimme.
        zweite: Box<crate::pruefpunkt::Pruefpunktstimme>,
        /// Der BLS-Schlüssel des Wählers; seine Kennung muss aus ihm und
        /// [`Self::Pruefpunkt::pq_schluessel`] folgen.
        schluessel: BlsPublicKey,
        /// ⚑ Der ML-DSA-87-Schlüssel des Wählers (2026-12-04): Beide
        /// Unterschriften jeder Stimme müssen tragen, sonst ist der Beleg
        /// keiner (Vorlage E8a, Punkt 6).
        pq_schluessel: myl_types::pq::MlDsaSchluessel,
    },
}

impl Doppelbeleg {
    /// **Prüft den Beleg und nennt den Schlüssel des Schuldigen.**
    ///
    /// Gilt genau dann, wenn beide Unterschriften unter demselben Schlüssel
    /// tragen und die beiden Werte sich widersprechen: beim Erzeuger zwei
    /// Blöcke derselben Höhe, bei Stimmen nach
    /// [`crate::pruefpunkt::widersprechen`].
    ///
    /// ⚑ Seit 2026-12-04 der **Kennschlüssel** (BLS und Fingerabdruck des
    /// ML-DSA-Schlüssels), aus dem die Kennung des Schuldigen folgt.
    pub fn schuldiger(&self) -> Result<myl_types::pq::Kennschluessel, DoubleSignError> {
        match self {
            Self::Erzeuger(a, b) => {
                if a.unterschrift.kennschluessel() != b.unterschrift.kennschluessel() {
                    return Err(DoubleSignError::VerschiedeneTaeter);
                }
                // ⚑ Derselbe Slot (2026-11-04, Erzeugerplan): Nach einem
                //   Zweigwechsel baut ein ehrlicher Erzeuger an derselben
                //   Hoehe womoeglich noch einmal, aber nie im selben Slot.
                if a.kopf.height != b.kopf.height || a.kopf.slot != b.kopf.slot {
                    return Err(DoubleSignError::VerschiedeneHoehen);
                }
                if a.hash() == b.hash() {
                    return Err(DoubleSignError::IdenticalBlocks);
                }
                if !a.unterschrift_traegt() || !b.unterschrift_traegt() {
                    return Err(DoubleSignError::InvalidSignature);
                }
                Ok(a.unterschrift.kennschluessel())
            }
            Self::Pruefpunkt { erste, zweite, schluessel, pq_schluessel } => {
                let kenn = myl_types::pq::Kennschluessel::neu(*schluessel, pq_schluessel);
                if erste.waehler != zweite.waehler || MinerId::aus_schluessel(&kenn) != erste.waehler {
                    return Err(DoubleSignError::VerschiedeneTaeter);
                }
                // ⚑ Auch eine andere Bindung oder Quelle bei gleichem Block
                //   ist ein Widerspruch (2026-11-04), und eine Stimme, die
                //   eine andere umschliesst.
                if !crate::pruefpunkt::widersprechen(erste, zweite) {
                    return Err(if erste.hoehe == zweite.hoehe {
                        DoubleSignError::IdenticalBlocks
                    } else {
                        DoubleSignError::VerschiedeneHoehen
                    });
                }
                let traegt = |s: &crate::pruefpunkt::Pruefpunktstimme| s.traegt_unter(schluessel, pq_schluessel);
                if !traegt(erste) || !traegt(zweite) {
                    return Err(DoubleSignError::InvalidSignature);
                }
                Ok(kenn)
            }
        }
    }

    /// Die Höhe, um die es geht: Block oder Prüfpunkt; beim Umschliessen
    /// das spätere Ziel.
    pub fn hoehe(&self) -> u64 {
        match self {
            Self::Erzeuger(a, _) => a.kopf.height,
            Self::Pruefpunkt { erste, zweite, .. } => erste.hoehe.max(zweite.hoehe),
        }
    }

    /// Die Art, als Zahl für den Vermerk im Zustand: 0 Erzeuger, 1 zwei
    /// Stimmen für denselben Prüfpunkt, 2 eine umschliessende Stimme.
    pub fn art(&self) -> u8 {
        match self {
            Self::Erzeuger(..) => 0,
            Self::Pruefpunkt { erste, zweite, .. } if erste.hoehe == zweite.hoehe => 1,
            Self::Pruefpunkt { .. } => 2,
        }
    }
}

/// Registry für signierte Blöcke pro Validator.
///
/// Hält zu jedem `(Validator, Runde)` den signierten Block-Hash **und
/// die zugehörige Signatur**. Nur so kann bei einem Konflikt ein
/// nachprüfbarer Beweis entstehen; ohne die gespeicherte Signatur
/// wäre die Erkennung eine Behauptung ohne Beleg.
#[derive(Debug, Clone, Default)]
pub struct SignedBlocksRegistry {
    /// Signierte Blöcke pro Validator: MinerId → (Runde → (Hash, Signatur)).
    signed_blocks:
        std::collections::HashMap<MinerId, std::collections::HashMap<u64, (Hash, BlsSignature)>>,
}

impl SignedBlocksRegistry {
    /// Erstellt eine neue, leere Registry.
    pub fn new() -> Self {
        Self {
            signed_blocks: std::collections::HashMap::new(),
        }
    }

    /// Registriert einen signierten Block.
    ///
    /// **Parameter:**
    /// - `miner_id`: Validator, der signiert hat
    /// - `round`: Rundennummer
    /// - `block_hash`: signierter Block
    /// - `signature`: die abgegebene BLS-Signatur über die kanonische
    ///   Vote-Botschaft (siehe [`crate::signing::vote_message`])
    ///
    /// **Returns:** `Some(DoubleSignProof)`, wenn derselbe Validator in
    /// derselben Runde bereits einen **anderen** Block signiert hat. Der
    /// zurückgegebene Beweis enthält beide echten Signaturen und besteht
    /// [`DoubleSignProof::verify`] gegen den Schlüssel des Validators.
    pub fn register_signed_block(
        &mut self,
        miner_id: MinerId,
        round: u64,
        block_hash: Hash,
        signature: BlsSignature,
    ) -> Option<DoubleSignProof> {
        let validator_blocks = self.signed_blocks.entry(miner_id).or_default();

        // Prüfe, ob der Validator in dieser Runde bereits einen anderen Block signiert hat
        if let Some((existing_hash, existing_sig)) = validator_blocks.get(&round) {
            if *existing_hash != block_hash {
                // Double-Signing erkannt — mit beiden echten Signaturen.
                return Some(DoubleSignProof {
                    miner_id,
                    round,
                    block_hash_1: *existing_hash,
                    block_hash_2: block_hash,
                    signature_1: *existing_sig,
                    signature_2: signature,
                });
            }
            // Gleicher Block erneut signiert: kein Konflikt, Ersteintrag behalten.
            return None;
        }

        validator_blocks.insert(round, (block_hash, signature));
        None
    }

    /// Gibt die Anzahl registrierter Validatoren zurück.
    pub fn validator_count(&self) -> usize {
        self.signed_blocks.len()
    }

    /// Gibt die Anzahl signierter Blöcke für einen Validator zurück.
    pub fn signed_block_count(&self, miner_id: &MinerId) -> usize {
        self.signed_blocks.get(miner_id).map_or(0, |m| m.len())
    }
}

#[cfg(test)]
mod belegtests {
    use super::*;
    use crate::block::{Block, BlockHeader};
    use crate::pruefpunkt::{Pruefpunktstimme, Quelle};

    fn sk(b: u8) -> myl_types::pq::Schluesselbund {
        myl_types::pq::Schluesselbund::probe(b)
    }

    fn pq(b: u8) -> myl_types::pq::MlDsaSchluessel {
        sk(b).pq.oeffentlich().clone()
    }

    fn block(hoehe: u64, zeit: u64, wer: u8) -> Belegblock {
        block_im_slot(hoehe, 0, zeit, wer)
    }

    fn block_im_slot(hoehe: u64, slot: u64, zeit: u64, wer: u8) -> Belegblock {
        let mut b = Block::new(BlockHeader {
            height: hoehe,
            epoch: 0,
            prev_block_hash: Hash::sha256(b"vorher"),
            timestamp_ms: zeit,
            state_root: Hash::sha256(b"wurzel"),
            pruefpunkt: None,
            slot,
        });
        b.unterschreiben(&sk(wer)).expect("unterschreiben");
        Belegblock::aus_block(&b, sk(wer).pq.oeffentlich().clone()).expect("unterschrieben")
    }

    /// ⚑ **Zwei Blöcke derselben Höhe vom selben Erzeuger sind ein Beleg**
    /// (CONSENSUS 7.6), seit 2026-11-04 nur im selben Slot; verschiedene
    /// Höhen oder Slots, verschiedene Erzeuger, derselbe
    /// Block zweimal und eine gefälschte Unterschrift sind keiner.
    #[test]
    fn zwei_bloecke_derselben_hoehe_belegen_den_erzeuger() {
        let pk = sk(7).kennschluessel().expect("pk");
        let erz = |a: Belegblock, b: Belegblock| Doppelbeleg::Erzeuger(Box::new(a), Box::new(b));
        let beleg = erz(block(10, 1, 7), block(10, 2, 7));
        assert_eq!(beleg.schuldiger(), Ok(pk));
        assert_eq!(beleg.hoehe(), 10);
        // ⛔️ Gegenproben.
        assert_eq!(erz(block(10, 1, 7), block(11, 2, 7)).schuldiger(), Err(DoubleSignError::VerschiedeneHoehen));
        assert_eq!(erz(block(10, 1, 7), block_im_slot(10, 1, 2, 7)).schuldiger(), Err(DoubleSignError::VerschiedeneHoehen));
        assert!(erz(block_im_slot(10, 3, 1, 7), block_im_slot(10, 3, 2, 7)).schuldiger().is_ok());
        assert_eq!(erz(block(10, 1, 7), block(10, 2, 8)).schuldiger(), Err(DoubleSignError::VerschiedeneTaeter));
        assert_eq!(erz(block(10, 1, 7), block(10, 1, 7)).schuldiger(), Err(DoubleSignError::IdenticalBlocks));
        let mut gefaelscht = block(10, 2, 8);
        gefaelscht.unterschrift.schluessel = pk.bls;
        gefaelscht.unterschrift.pq_fingerabdruck = pq(7).fingerabdruck();
        gefaelscht.pq_schluessel = pq(7);
        assert_eq!(erz(block(10, 1, 7), gefaelscht).schuldiger(), Err(DoubleSignError::InvalidSignature));
        // Ein veränderter Rumpf trägt die Unterschrift nicht mehr.
        let mut anderer_rumpf = block(10, 2, 7);
        anderer_rumpf.rumpf.push(0);
        assert_eq!(erz(block(10, 1, 7), anderer_rumpf).schuldiger(), Err(DoubleSignError::InvalidSignature));
        // ⚑ UND (2026-12-04): Ein Block mit gültiger BLS- und falscher
        //   ML-DSA-Unterschrift belegt nichts.
        let mut halb = block(10, 2, 7);
        halb.unterschrift.signatur_pq = block(10, 3, 7).unterschrift.signatur_pq;
        assert_eq!(erz(block(10, 1, 7), halb).schuldiger(), Err(DoubleSignError::InvalidSignature));
        // ⚑ 9.2: Ein Beleg mit einem fremden ML-DSA-Schlüssel belegt nichts,
        //   auch wenn dessen Unterschrift trüge.
        let mut fremder_schluessel = block(10, 2, 7);
        fremder_schluessel.pq_schluessel = pq(8);
        assert_eq!(erz(block(10, 1, 7), fremder_schluessel).schuldiger(), Err(DoubleSignError::InvalidSignature));
    }

    /// Zwei Prüfpunktstimmen desselben Wählers für dieselbe Höhe und
    /// verschiedene Blöcke; die Kennung muss aus dem Schlüssel folgen.
    #[test]
    fn zwei_pruefpunktstimmen_belegen_den_waehler() {
        let pk = sk(3).kennschluessel().expect("pk");
        let wer = MinerId::aus_schluessel(&pk);
        let stimme_von = |h: &[u8], hoehe: u64, quelle: u64| {
            let quelle = if quelle == 0 { Quelle::GENESIS } else { Quelle { hoehe: quelle, block_hash: Hash::sha256(&quelle.to_le_bytes()) } };
            Box::new(Pruefpunktstimme::unterschreiben(hoehe, Hash::sha256(h), Hash::sha256(b"bindung"), quelle, wer, &sk(3)).expect("Stimme"))
        };
        let stimme = |h: &[u8], hoehe: u64| stimme_von(h, hoehe, 0);
        let beleg = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: stimme(b"b", 150), schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(beleg.schuldiger(), Ok(pk));
        // ⛔️ Gegenproben.
        let gleich = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: stimme(b"a", 150), schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(gleich.schuldiger(), Err(DoubleSignError::IdenticalBlocks));
        let hoehen = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: stimme(b"b", 300), schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(hoehen.schuldiger(), Err(DoubleSignError::VerschiedeneHoehen), "nacheinander, gleiche Quelle");
        // ⚑ Eine umschliessende Stimme (7.7 Schritt 1): Genesis nach 600
        //   um 150 nach 450.
        let umschliessend = Doppelbeleg::Pruefpunkt { erste: stimme_von(b"a", 450, 150), zweite: stimme_von(b"b", 600, 0), schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(umschliessend.schuldiger(), Ok(pk));
        assert_eq!((umschliessend.hoehe(), umschliessend.art()), (600, 2));
        assert_eq!(beleg.art(), 1);
        let andere_quelle = Doppelbeleg::Pruefpunkt { erste: stimme_von(b"a", 300, 150), zweite: stimme_von(b"a", 300, 0), schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(andere_quelle.schuldiger(), Ok(pk), "dasselbe Ziel mit anderer Quelle");
        let fremder = sk(4).bls.public_key().expect("pk");
        let falscher_schluessel = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: stimme(b"b", 150), schluessel: fremder, pq_schluessel: pq(3) };
        assert_eq!(falscher_schluessel.schuldiger(), Err(DoubleSignError::VerschiedeneTaeter));
        // ⚑ Ein fremder ML-DSA-Schlüssel: Die Kennung folgt nicht daraus.
        let falscher_schluessel = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: stimme(b"b", 150), schluessel: pk.bls, pq_schluessel: pq(4) };
        assert_eq!(falscher_schluessel.schuldiger(), Err(DoubleSignError::VerschiedeneTaeter));
        // ⚑ Derselbe Block, eine andere Bindung: auch ein Widerspruch.
        let andere_bindung =
            Box::new(Pruefpunktstimme::unterschreiben(150, Hash::sha256(b"a"), Hash::sha256(b"andere"), Quelle::GENESIS, wer, &sk(3)).expect("Stimme"));
        let bindung = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: andere_bindung, schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(bindung.schuldiger(), Ok(pk));
        let mut verfaelscht = stimme(b"b", 150);
        verfaelscht.block_hash = Hash::sha256(b"c");
        let unecht = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: verfaelscht, schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(unecht.schuldiger(), Err(DoubleSignError::InvalidSignature));
        // ⚑ UND: gültiges BLS-Bein, falsches ML-DSA-Bein.
        let mut halb = stimme(b"b", 150);
        halb.signatur_pq = stimme(b"c", 150).signatur_pq;
        let halb = Doppelbeleg::Pruefpunkt { erste: stimme(b"a", 150), zweite: halb, schluessel: pk.bls, pq_schluessel: pq(3) };
        assert_eq!(halb.schuldiger(), Err(DoubleSignError::InvalidSignature));
    }

    #[test]
    fn der_beleg_ueberlebt_borsh() {
        let beleg = Doppelbeleg::Erzeuger(Box::new(block(10, 1, 7)), Box::new(block(10, 2, 7)));
        let bytes = borsh::to_vec(&beleg).expect("borsh");
        assert_eq!(borsh::from_slice::<Doppelbeleg>(&bytes).expect("lesen"), beleg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_types::bls::BlsSecretKey;

    fn test_miner(byte: u8) -> MinerId {
        MinerId::new([byte; 32])
    }

    fn test_hash(byte: u8) -> Hash {
        Hash::sha256(&[byte])
    }

    /// Deterministisches Schlüsselpaar für Tests.
    fn keypair(byte: u8) -> (BlsSecretKey, BlsPublicKey) {
        let sk = BlsSecretKey::key_gen(&[byte; 32]).expect("key_gen");
        let pk = sk.public_key().expect("public_key");
        (sk, pk)
    }

    fn sign_vote(sk: &BlsSecretKey, round: u64, hash: &Hash) -> BlsSignature {
        sk.sign(&vote_message(round, hash)).expect("sign")
    }

    #[test]
    fn echter_beweis_wird_akzeptiert() {
        let (sk, pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sign_vote(&sk, 10, &test_hash(1)),
            signature_2: sign_vote(&sk, 10, &test_hash(2)),
        };

        assert!(proof.verify(&pk).is_ok());
    }

    #[test]
    fn gleiche_blockhashes_sind_kein_double_signing() {
        let (sk, pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(1),
            signature_1: sign_vote(&sk, 10, &test_hash(1)),
            signature_2: sign_vote(&sk, 10, &test_hash(1)),
        };

        assert_eq!(proof.verify(&pk), Err(DoubleSignError::IdenticalBlocks));
    }

    #[test]
    fn gleiche_signaturen_sind_kein_double_signing() {
        let (sk, pk) = keypair(1);
        let sig = sign_vote(&sk, 10, &test_hash(1));
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sig,
            signature_2: sig,
        };

        assert_eq!(proof.verify(&pk), Err(DoubleSignError::IdenticalSignatures));
    }

    #[test]
    fn erfundene_signaturen_werden_abgelehnt() {
        // Der zentrale Angriff: Ohne BLS-Pruefung koennte jeder einen
        // "Beweis" gegen jeden Validator fabrizieren.
        let (_sk, pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: BlsSignature([1u8; 96]),
            signature_2: BlsSignature([2u8; 96]),
        };

        assert_eq!(proof.verify(&pk), Err(DoubleSignError::InvalidSignature));
    }

    #[test]
    fn nullsignaturen_werden_abgelehnt() {
        let (_sk, pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: BlsSignature([0u8; 96]),
            signature_2: BlsSignature([1u8; 96]),
        };

        assert_eq!(proof.verify(&pk), Err(DoubleSignError::InvalidSignature));
    }

    #[test]
    fn signatur_eines_fremden_schluessels_wird_abgelehnt() {
        let (sk_a, _pk_a) = keypair(1);
        let (_sk_b, pk_b) = keypair(2);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sign_vote(&sk_a, 10, &test_hash(1)),
            signature_2: sign_vote(&sk_a, 10, &test_hash(2)),
        };

        assert_eq!(proof.verify(&pk_b), Err(DoubleSignError::InvalidSignature));
    }

    #[test]
    fn signatur_aus_anderer_runde_wird_abgelehnt() {
        // Ein Validator, der in Runde 10 und Runde 11 je einen Block
        // signiert, hat nichts Verbotenes getan.
        let (sk, pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sign_vote(&sk, 10, &test_hash(1)),
            signature_2: sign_vote(&sk, 11, &test_hash(2)),
        };

        assert_eq!(proof.verify(&pk), Err(DoubleSignError::InvalidSignature));
    }

    #[test]
    fn commit_signatur_taugt_nicht_als_vote_beweis() {
        // Domain-Separation: eine Commit-Signatur darf nicht als Beleg
        // fuer eine Vote durchgehen.
        use crate::signing::commit_message;
        let (sk, pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sk.sign(&commit_message(10, &test_hash(1))).unwrap(),
            signature_2: sign_vote(&sk, 10, &test_hash(2)),
        };

        assert_eq!(proof.verify(&pk), Err(DoubleSignError::InvalidSignature));
    }

    #[test]
    fn proof_hash_ist_deterministisch() {
        let (sk, _pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sign_vote(&sk, 10, &test_hash(1)),
            signature_2: sign_vote(&sk, 10, &test_hash(2)),
        };

        assert_eq!(proof.hash(), proof.hash());
    }

    #[test]
    fn registry_ohne_double_signing() {
        let (sk, _pk) = keypair(1);
        let mut registry = SignedBlocksRegistry::new();
        let miner = test_miner(1);

        let result =
            registry.register_signed_block(miner, 10, test_hash(1), sign_vote(&sk, 10, &test_hash(1)));
        assert!(result.is_none());

        assert_eq!(registry.validator_count(), 1);
        assert_eq!(registry.signed_block_count(&miner), 1);
    }

    /// Die Regression zu Fund A4: Der von der Erkennung erzeugte Beweis
    /// muss die eigene Pruefung bestehen. Vorher enthielt er
    /// Platzhalter-Nullsignaturen und wurde von `validate()` verworfen —
    /// die Erkennung konnte also nie einen verwertbaren Beweis liefern.
    #[test]
    fn erkannter_beweis_besteht_die_eigene_pruefung() {
        let (sk, pk) = keypair(1);
        let mut registry = SignedBlocksRegistry::new();
        let miner = test_miner(1);

        registry.register_signed_block(miner, 10, test_hash(1), sign_vote(&sk, 10, &test_hash(1)));
        let proof = registry
            .register_signed_block(miner, 10, test_hash(2), sign_vote(&sk, 10, &test_hash(2)))
            .expect("Double-Signing muss erkannt werden");

        assert_eq!(proof.miner_id, miner);
        assert_eq!(proof.round, 10);
        assert_eq!(proof.block_hash_1, test_hash(1));
        assert_eq!(proof.block_hash_2, test_hash(2));
        assert!(
            proof.verify(&pk).is_ok(),
            "der erkannte Beweis muss gegen den Schluessel des Validators gelten"
        );
    }

    #[test]
    fn gleicher_block_erneut_signiert_ist_kein_double_signing() {
        let (sk, _pk) = keypair(1);
        let mut registry = SignedBlocksRegistry::new();
        let miner = test_miner(1);
        let sig = sign_vote(&sk, 10, &test_hash(1));

        registry.register_signed_block(miner, 10, test_hash(1), sig);
        let result = registry.register_signed_block(miner, 10, test_hash(1), sig);
        assert!(result.is_none());
        assert_eq!(registry.signed_block_count(&miner), 1);
    }

    #[test]
    fn verschiedene_runden_sind_kein_double_signing() {
        let (sk, _pk) = keypair(1);
        let mut registry = SignedBlocksRegistry::new();
        let miner = test_miner(1);

        registry.register_signed_block(miner, 10, test_hash(1), sign_vote(&sk, 10, &test_hash(1)));
        let result =
            registry.register_signed_block(miner, 11, test_hash(2), sign_vote(&sk, 11, &test_hash(2)));

        assert!(result.is_none());
        assert_eq!(registry.signed_block_count(&miner), 2);
    }

    #[test]
    fn mehrere_validatoren_werden_getrennt_gefuehrt() {
        let (sk1, _) = keypair(1);
        let (sk2, _) = keypair(2);
        let mut registry = SignedBlocksRegistry::new();
        let miner1 = test_miner(1);
        let miner2 = test_miner(2);

        registry.register_signed_block(miner1, 10, test_hash(1), sign_vote(&sk1, 10, &test_hash(1)));
        registry.register_signed_block(miner2, 10, test_hash(2), sign_vote(&sk2, 10, &test_hash(2)));

        assert_eq!(registry.validator_count(), 2);
        assert_eq!(registry.signed_block_count(&miner1), 1);
        assert_eq!(registry.signed_block_count(&miner2), 1);
    }

    #[test]
    fn proof_borsh_roundtrip() {
        let (sk, _pk) = keypair(1);
        let proof = DoubleSignProof {
            miner_id: test_miner(1),
            round: 10,
            block_hash_1: test_hash(1),
            block_hash_2: test_hash(2),
            signature_1: sign_vote(&sk, 10, &test_hash(1)),
            signature_2: sign_vote(&sk, 10, &test_hash(2)),
        };

        let bytes = borsh::to_vec(&proof).unwrap();
        let decoded: DoubleSignProof = borsh::from_slice(&bytes).unwrap();

        assert_eq!(proof, decoded);
    }
}
