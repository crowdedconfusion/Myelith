//! ⚑ **Die unterschriebene Absage eines Einstiegs** (Festlegung des
//! Projektinhabers vom 2026-12-08, GATEWAY G.1).
//!
//! Ein Miner, dessen Knoten in einer Epoche keinen Ortsdienst ankündigt,
//! schwieg bis hierher. Der Klient konnte ehrliches Schweigen nicht von
//! einem Gateway unterscheiden, das die Ankündigung unterschlägt, und
//! rechnete es nach zwei Versuchen dem Gateway an (Entscheidung 6). Jetzt
//! antwortet der Knoten „kein Einstieg in Epoche e“, unterschrieben mit
//! beiden Konsensschlüsseln; das Gateway reicht die Absage weiter und kann
//! sie nicht fälschen, der Klient prüft sie gegen die Kennung des Miners und
//! zieht ohne Belastung des Gateways weiter.
//!
//! ⛔️ **Epoche und Höhe stehen in der Unterschrift.** Ohne Epoche gälte eine
//! Absage aus einer früheren Epoche für immer. Ohne Höhe könnte ein Gateway
//! eine echte Absage vom Anfang der Epoche (der Shard startete noch) später
//! wiederholen, wenn der Miner längst ankündigt, und den Klienten so von
//! ehrlichen Einstiegen weglenken (die Klasse von Fund 737). Der Klient
//! nimmt deshalb nur eine Absage an, deren Höhe höchstens
//! [`ABSAGE_FRISCH_BLOECKE`] unter der seines eigenen Knotens liegt.
//!
//! Aufbau der unterschriebenen Bytes:
//! `DST ‖ u64_le(epoche) ‖ u64_le(hoehe) ‖ bls ‖ pq_fingerabdruck`.

use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::bls::{BlsPublicKey, BlsSignature};
use myl_types::ids::EpochId;
use myl_types::pq::{kontext, Kennschluessel, MlDsaSchluessel, MlDsaSignatur, Schluesselbund};

use crate::{endpunkt_aus_schluessel, Endpunkt, SitzungsFehler};

/// Das Trennzeichen der Absage.
pub const DST_ABSAGE: &[u8] = b"MYELITH_EINSTIEGSABSAGE_v1";

/// ⚑ So viele Blöcke darf die Absage hinter dem Knoten des Klienten liegen:
/// ein Zehntel einer Epoche (6 min bei 6 s je Block). Eine ältere geht wie
/// Schweigen zulasten des Gateways.
pub const ABSAGE_FRISCH_BLOECKE: u64 = 60;

/// „Kein Einstieg in Epoche e“, Stand Höhe h, von beiden Konsensschlüsseln
/// eines Miners unterschrieben.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Einstiegsabsage {
    epoche: EpochId,
    hoehe: u64,
    pubkey: BlsPublicKey,
    signatur: BlsSignature,
    pq_schluessel: MlDsaSchluessel,
    signatur_pq: MlDsaSignatur,
}

fn absagebytes(epoche: EpochId, hoehe: u64, kenn: &Kennschluessel) -> Vec<u8> {
    let mut msg = Vec::with_capacity(DST_ABSAGE.len() + 16 + kenn.bls.0.len() + 32);
    msg.extend_from_slice(DST_ABSAGE);
    msg.extend_from_slice(&epoche.0.to_le_bytes());
    msg.extend_from_slice(&hoehe.to_le_bytes());
    msg.extend_from_slice(&kenn.bls.0);
    msg.extend_from_slice(&kenn.pq);
    msg
}

impl Einstiegsabsage {
    /// Sagt für `epoche` ab, Stand `hoehe`.
    pub fn neu(konsens: &Schluesselbund, epoche: EpochId, hoehe: u64) -> Result<Self, SitzungsFehler> {
        let kenn = konsens.kennschluessel().map_err(|_| SitzungsFehler::SignierenGescheitert)?;
        let bytes = absagebytes(epoche, hoehe, &kenn);
        let signatur = konsens.bls.sign(&bytes).map_err(|_| SitzungsFehler::SignierenGescheitert)?;
        let signatur_pq = konsens.pq.signiere(kontext::ABSAGE, &bytes);
        Ok(Self { epoche, hoehe, pubkey: kenn.bls, signatur, pq_schluessel: konsens.pq.oeffentlich().clone(), signatur_pq })
    }

    /// Die Epoche, ungeprüft.
    pub fn epoche(&self) -> EpochId {
        self.epoche
    }

    /// ⚑ **Prüft die Absage gegen den erwarteten Miner und die Epoche** und
    /// gibt ihre Höhe heraus; ob die frisch genug ist, entscheidet der
    /// Klient ([`Self::frisch`]). Beide Unterschriften (UND).
    pub fn pruefe(&self, erwarteter: Endpunkt, erwartete_epoche: EpochId) -> Result<u64, SitzungsFehler> {
        if self.epoche != erwartete_epoche {
            return Err(SitzungsFehler::AnkuendigungFuerAndereEpoche { ankuendigung: self.epoche, erwartet: erwartete_epoche });
        }
        if self.pubkey.validate().is_err() {
            return Err(SitzungsFehler::SchluesselUngueltig);
        }
        let kenn = Kennschluessel::neu(self.pubkey, &self.pq_schluessel);
        let bekommen = endpunkt_aus_schluessel(&kenn);
        if bekommen != erwarteter {
            return Err(SitzungsFehler::EndpunktPasstNicht { erwartet: erwarteter, bekommen });
        }
        let bytes = absagebytes(self.epoche, self.hoehe, &kenn);
        if !self.pubkey.verify(&bytes, &self.signatur) || !self.pq_schluessel.gilt(kontext::ABSAGE, &bytes, &self.signatur_pq) {
            return Err(SitzungsFehler::SignaturStimmtNicht);
        }
        Ok(self.hoehe)
    }

    /// Ob eine Absage an Höhe `absage` neben dem eigenen Knoten an Höhe
    /// `eigene` frisch ist.
    pub fn frisch(absage: u64, eigene: u64) -> bool {
        absage.saturating_add(ABSAGE_FRISCH_BLOECKE) >= eigene
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bund(n: u8) -> Schluesselbund {
        Schluesselbund::probe(n)
    }

    fn endpunkt(n: u8) -> Endpunkt {
        endpunkt_aus_schluessel(&bund(n).kennschluessel().expect("Schluessel"))
    }

    /// ⚑ **Die Absage gilt für ihren Miner und ihre Epoche, sonst nicht**,
    /// und eine veränderte Höhe bricht die Unterschrift.
    #[test]
    fn die_absage_gilt_nur_fuer_miner_und_epoche() {
        let a = Einstiegsabsage::neu(&bund(1), EpochId(7), 4_210).expect("absagen");
        assert_eq!(a.pruefe(endpunkt(1), EpochId(7)), Ok(4_210));
        assert!(matches!(a.pruefe(endpunkt(2), EpochId(7)), Err(SitzungsFehler::EndpunktPasstNicht { .. })));
        assert!(matches!(a.pruefe(endpunkt(1), EpochId(8)), Err(SitzungsFehler::AnkuendigungFuerAndereEpoche { .. })));
        let mut spaeter = a.clone();
        spaeter.hoehe += 100;
        assert_eq!(spaeter.pruefe(endpunkt(1), EpochId(7)), Err(SitzungsFehler::SignaturStimmtNicht));
        let rund: Einstiegsabsage = borsh::from_slice(&borsh::to_vec(&a).expect("kodieren")).expect("lesen");
        assert_eq!(rund, a);
    }

    /// ⚑ UND: Eine fremde ML-DSA-Unterschrift trägt nicht, auch wenn das
    /// BLS-Bein stimmt; und eine Ankündigungsunterschrift ist keine Absage.
    #[test]
    fn ein_bein_allein_traegt_nicht() {
        let a = Einstiegsabsage::neu(&bund(1), EpochId(7), 10).expect("absagen");
        let mut b = a.clone();
        b.signatur_pq = bund(1).pq.signiere(kontext::ANKUENDIGUNG, &absagebytes(EpochId(7), 10, &bund(1).kennschluessel().expect("k")));
        assert_eq!(b.pruefe(endpunkt(1), EpochId(7)), Err(SitzungsFehler::SignaturStimmtNicht));
    }

    /// Frisch heisst: höchstens [`ABSAGE_FRISCH_BLOECKE`] hinter dem eigenen
    /// Knoten; eine Absage vor dem eigenen Knoten ist frisch.
    #[test]
    fn frisch_ist_ein_zehntel_der_epoche() {
        assert!(Einstiegsabsage::frisch(1_000, 1_060));
        assert!(!Einstiegsabsage::frisch(1_000, 1_061));
        assert!(Einstiegsabsage::frisch(1_100, 1_000));
    }
}
