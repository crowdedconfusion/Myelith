//! **Der anonyme Einweg-Umschlag** (2026-12-05, Konzept getrennte Kenntnis,
//! Stufe G1).
//!
//! # ⚑ Wozu
//!
//! Der [`crate::Kanal`] verbindet zwei **angekündigte** Endpunkte: Beide
//! Seiten unterschreiben ihren Epochenpunkt mit Konsensschlüsseln, und ihr
//! Endpunkt ist der Hash dieser Schlüssel. Für einen Nutzer, den der Pod
//! nicht kennen soll, ist das genau falsch: Seine Ankündigung wäre seine
//! Identität. Dieser Umschlag hat einen **Absender ohne Identität**: einen
//! X25519-Schlüssel, der für genau diese eine Anfrage gezogen und danach
//! vergessen wird, und eine ML-KEM-1024-Kapsel gegen den Kapselpunkt des
//! Pods. Authentisiert ist nur der Empfänger, über seine Ankündigung, die
//! der Nutzer selbst prüft.
//!
//! # ⚑ Die Antwort folgt aus der Anfrage
//!
//! Wie bei Oblivious HTTP (RFC 9458, Abschnitt 4.4): Aus demselben
//! gemeinsamen Geheimnis entsteht ein **Rückweg**, und der Pod leitet mit
//! einer frisch gezogenen Antwortnonce die Schlüssel der Antwort ab. Öffnen
//! kann sie nur, wer die Anfrage versiegelt hat. Die Antwort kommt **in
//! Stücken**, jedes mit Nummer und Endmarke, beide authentisiert: Wer
//! Stücke vertauscht, weglässt oder die Antwort abschneidet, fällt beim
//! Leser auf ([`Antwortleser`]).
//!
//! # ⚑ Ein Weg, beide Zweige
//!
//! Dieselbe Hybridregel wie im Kanal: X25519 und ML-KEM-1024 gehen
//! verkettet in eine HKDF-Ableitung, also muss ein Angreifer beide brechen.
//! Der Kopf (Verfahren, Epoche, Pod, Einmalpunkt, Kapsel) geht als
//! authentisierte Daten in das AEAD; wer ein Byte ändert, ändert den Tag.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key};
use hkdf::Hkdf;
use myl_types::ids::{EpochId, PodId};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::{nonce, salz, Epochenschluessel, Gegenpunkte, SitzungsFehler, KAPSEL_LEN, SCHLUESSEL_LEN, TAG_LEN};

/// ⚑ **Das Verfahrenskennzeichen des Einweg-Umschlags**: eigenes Byte, damit
/// ein Umschlag nie als Kanalnachricht gelesen wird und umgekehrt. Hybrid
/// X25519 und ML-KEM-1024, HKDF-SHA256, ChaCha20-Poly1305.
///
/// ⚑ **Seit 2026-12-07 `5`** (S6): Die Ableitung bindet zusätzlich den
/// Abdruck des Punktsatzes des Empfängers ([`Gegenpunkte::abdruck`]). Der
/// Kanal hat `4`; `3` wird abgewiesen, nicht falsch gelesen.
pub const EINWEG_VERFAHREN: u8 = 5;

/// Länge des Kopfes: Verfahren, Epoche, Pod, Einmalpunkt, Kapsel.
pub const EINWEG_KOPF_LEN: usize = 1 + 8 + 32 + 32 + KAPSEL_LEN;

/// Länge des Kopfes eines Antwortstücks: Verfahren, Antwortnonce, Nummer,
/// Endmarke.
pub const STUECK_KOPF_LEN: usize = 1 + 32 + 4 + 1;

/// Grösster Klartext einer Anfrage: wie im Kanal.
pub const EINWEG_KLARTEXT_HOECHSTENS: usize = crate::MAX_KLARTEXT_BYTES;

const INFO_ANFRAGE: &[u8] = b"myelith-einweg-anfrage-v1";
const INFO_RUECKWEG: &[u8] = b"myelith-einweg-rueckweg-v1";
const INFO_ANTWORT: &[u8] = b"myelith-einweg-antwort-v1";

/// **Der Rückweg**: das Geheimnis, aus dem die Antwort ihre Schlüssel
/// bekommt. Beide Seiten halten ihn nach dem Versiegeln und Öffnen der
/// Anfrage, sonst niemand.
pub struct Rueckweg {
    geheimnis: Zeroizing<[u8; SCHLUESSEL_LEN]>,
    /// Der Abdruck des Kopfes: bindet die Antwort an genau diese Anfrage.
    kopfabdruck: [u8; 32],
}

impl std::fmt::Debug for Rueckweg {
    /// Ohne das Geheimnis.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rueckweg").finish_non_exhaustive()
    }
}

/// Die Kennung einer Anfrage: der Abdruck ihres Kopfes. Der Pod hält sie
/// je Epoche gegen Wiedereinspielung (Stufe G5).
pub fn anfragekennung(roh: &[u8]) -> Option<[u8; 32]> {
    Some(Sha256::digest(roh.get(..EINWEG_KOPF_LEN)?).into())
}

fn kopf(epoche: EpochId, pod: &PodId, einmalpunkt: &[u8; 32], kapsel: &[u8]) -> Vec<u8> {
    let mut k = Vec::with_capacity(EINWEG_KOPF_LEN);
    k.push(EINWEG_VERFAHREN);
    k.extend_from_slice(&epoche.0.to_le_bytes());
    k.extend_from_slice(pod.as_ref());
    k.extend_from_slice(einmalpunkt);
    k.extend_from_slice(kapsel);
    k
}

/// Beide Schlüssel aus beiden Geheimnissen: der der Anfrage und der Rückweg.
///
/// ⚑ **Mit dem Punktsatz des Empfängers** (S6): Der Kopf trägt Einmalpunkt
/// und Kapsel, `empfaenger` den Abdruck von Punkt, Kapselpunkt und
/// Prüfschlüssel, gegen die versiegelt wurde: Die Ableitung haengt so auch
/// am Empfaenger, nicht nur an den beiden Geheimnissen.
fn ableiten(
    dh: &[u8; 32],
    kem: &[u8],
    epoche: EpochId,
    pod: &PodId,
    kopf: &[u8],
    empfaenger: &[u8; 32],
) -> Result<(Zeroizing<[u8; SCHLUESSEL_LEN]>, Rueckweg), SitzungsFehler> {
    let mut eingang = Zeroizing::new([0u8; 2 * SCHLUESSEL_LEN]);
    eingang[..SCHLUESSEL_LEN].copy_from_slice(dh);
    eingang[SCHLUESSEL_LEN..].copy_from_slice(kem.get(..SCHLUESSEL_LEN).ok_or(SitzungsFehler::UnleserlicherRahmen)?);
    let kopfabdruck: [u8; 32] = Sha256::new().chain_update(kopf).chain_update(empfaenger).finalize().into();
    let hk = Hkdf::<Sha256>::new(Some(&salz(epoche, pod)), eingang.as_ref());
    let mut anfrage = Zeroizing::new([0u8; SCHLUESSEL_LEN]);
    let mut rueck = Zeroizing::new([0u8; SCHLUESSEL_LEN]);
    let info = |was: &[u8]| [was, &kopfabdruck[..]].concat();
    hk.expand(&info(INFO_ANFRAGE), anfrage.as_mut()).map_err(|_| SitzungsFehler::UnleserlicherRahmen)?;
    hk.expand(&info(INFO_RUECKWEG), rueck.as_mut()).map_err(|_| SitzungsFehler::UnleserlicherRahmen)?;
    Ok((anfrage, Rueckweg { geheimnis: rueck, kopfabdruck }))
}

/// ⚑ **Versiegelt eine Anfrage an einen Pod**, ohne Identität des
/// Absenders. `pod_punkte` kommen aus einer Ankündigung, die der Absender
/// **selbst geprüft** hat; wer ungeprüfte Punkte nimmt, versiegelt für den,
/// der sie ihm gab. Gibt den Umschlag und den Rückweg für die Antwort.
pub fn anfrage_schliessen(
    pod_punkte: &Gegenpunkte,
    epoche: EpochId,
    pod: PodId,
    klartext: &[u8],
) -> Result<(Vec<u8>, Rueckweg), SitzungsFehler> {
    if klartext.len() > EINWEG_KLARTEXT_HOECHSTENS {
        return Err(SitzungsFehler::ZuGross { bytes: klartext.len(), grenze: EINWEG_KLARTEXT_HOECHSTENS });
    }
    let einmal = StaticSecret::random_from_rng(rand_core::OsRng);
    let einmalpunkt = PublicKey::from(&einmal).to_bytes();
    let dh = einmal.diffie_hellman(&PublicKey::from(*pod_punkte.punkt.bytes()));
    if !dh.was_contributory() {
        return Err(SitzungsFehler::PunktOhneBeitrag);
    }
    use ml_kem::kem::Encapsulate;
    let (kapsel, kem) = pod_punkte.kapselpunkt.schluessel()?.encapsulate();
    let k = kopf(epoche, &pod, &einmalpunkt, &kapsel[..]);
    let (schluessel, rueckweg) = ableiten(dh.as_bytes(), &kem[..], epoche, &pod, &k, &pod_punkte.abdruck())?;
    let geheim = ChaCha20Poly1305::new(Key::from_slice(schluessel.as_ref()))
        .encrypt(&nonce(0), Payload { msg: klartext, aad: &k })
        .map_err(|_| SitzungsFehler::TagStimmtNicht)?;
    let mut roh = k;
    roh.extend_from_slice(&geheim);
    Ok((roh, rueckweg))
}

/// ⚑ **Öffnet eine Anfrage beim Pod**: mit dem eigenen Epochenschlüssel,
/// für den eigenen Pod. Gibt den Klartext und den Rückweg. Ein Kopf für
/// eine andere Epoche oder einen anderen Pod geht nicht auf.
pub fn anfrage_oeffnen(eigener: &Epochenschluessel, pod: PodId, roh: &[u8]) -> Result<(Vec<u8>, Rueckweg), SitzungsFehler> {
    if roh.len() < EINWEG_KOPF_LEN + TAG_LEN {
        return Err(SitzungsFehler::UnleserlicherRahmen);
    }
    let (k, geheim) = roh.split_at(EINWEG_KOPF_LEN);
    if k[0] != EINWEG_VERFAHREN {
        return Err(SitzungsFehler::UnbekanntesVerfahren { verfahren: k[0] });
    }
    let epoche = EpochId(u64::from_le_bytes(k[1..9].try_into().map_err(|_| SitzungsFehler::UnleserlicherRahmen)?));
    if epoche != eigener.epoche {
        return Err(SitzungsFehler::EpocheVorbei { kopf: epoche, kanal: eigener.epoche });
    }
    if k[9..41] != *pod.as_ref() {
        return Err(SitzungsFehler::KopfPasstNicht);
    }
    let einmalpunkt: [u8; 32] = k[41..73].try_into().map_err(|_| SitzungsFehler::UnleserlicherRahmen)?;
    let dh = eigener.geheim.diffie_hellman(&PublicKey::from(einmalpunkt));
    if !dh.was_contributory() {
        return Err(SitzungsFehler::PunktOhneBeitrag);
    }
    use ml_kem::kem::Decapsulate;
    let feld = ml_kem::array::Array::try_from(&k[73..]).map_err(|_| SitzungsFehler::UnleserlicherRahmen)?;
    let kem = eigener.kem_geheim.decapsulate(&feld);
    let (schluessel, rueckweg) = ableiten(dh.as_bytes(), &kem[..], epoche, &pod, k, &eigener.gegenpunkte().abdruck())?;
    let klartext = ChaCha20Poly1305::new(Key::from_slice(schluessel.as_ref()))
        .decrypt(&nonce(0), Payload { msg: geheim, aad: k })
        .map_err(|_| SitzungsFehler::TagStimmtNicht)?;
    Ok((klartext, rueckweg))
}

impl Rueckweg {
    fn antwortschluessel(&self, antwortnonce: &[u8; 32]) -> Zeroizing<[u8; SCHLUESSEL_LEN]> {
        let hk = Hkdf::<Sha256>::new(Some(antwortnonce), self.geheimnis.as_ref());
        let mut s = Zeroizing::new([0u8; SCHLUESSEL_LEN]);
        hk.expand(&[INFO_ANTWORT, &self.kopfabdruck[..]].concat(), s.as_mut())
            .expect("32 Bytes liegen weit unter der HKDF-Grenze");
        s
    }

    /// Zieht die Antwortnonce einer Antwort, beim Pod je Anfrage einmal.
    pub fn antwortnonce_ziehen() -> [u8; 32] {
        let mut n = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut n);
        n
    }

    /// ⚑ **Versiegelt Stück `nummer` der Antwort** (Pod); `letztes` markiert
    /// das Ende. Alle Stücke einer Antwort tragen dieselbe Antwortnonce.
    pub fn stueck_schliessen(&self, antwortnonce: &[u8; 32], nummer: u32, letztes: bool, klartext: &[u8]) -> Vec<u8> {
        let mut k = Vec::with_capacity(STUECK_KOPF_LEN + klartext.len() + TAG_LEN);
        k.push(EINWEG_VERFAHREN);
        k.extend_from_slice(antwortnonce);
        k.extend_from_slice(&nummer.to_le_bytes());
        k.push(u8::from(letztes));
        let s = self.antwortschluessel(antwortnonce);
        let geheim = ChaCha20Poly1305::new(Key::from_slice(s.as_ref()))
            .encrypt(&nonce(u64::from(nummer)), Payload { msg: klartext, aad: &k })
            .expect("ChaCha20-Poly1305 versiegelt jede Länge unter der Grenze");
        k.extend_from_slice(&geheim);
        k
    }
}

/// ⚑ **Der Leser einer Antwort beim Nutzer**: nimmt die Stücke in Folge,
/// prüft Nummer, Antwortnonce und Endmarke, und weiss, wann die Antwort
/// vollständig ist.
#[derive(Debug)]
pub struct Antwortleser {
    rueckweg: Rueckweg,
    antwortnonce: Option<[u8; 32]>,
    naechstes: u32,
    fertig: bool,
}

impl Antwortleser {
    pub fn neu(rueckweg: Rueckweg) -> Self {
        Self { rueckweg, antwortnonce: None, naechstes: 0, fertig: false }
    }

    /// Ob das letzte Stück gelesen ist.
    pub fn fertig(&self) -> bool {
        self.fertig
    }

    /// Wie viele Stücke gelesen sind.
    pub fn gelesen(&self) -> u32 {
        self.naechstes
    }

    /// ⚑ **Öffnet das nächste Stück.** Ein Stück ausser der Reihe, einer
    /// fremden Antwort, nach dem Ende oder mit verändertem Kopf wird
    /// abgewiesen; der Leser bleibt dann, wo er war.
    pub fn lesen(&mut self, roh: &[u8]) -> Result<Vec<u8>, SitzungsFehler> {
        if roh.len() < STUECK_KOPF_LEN + TAG_LEN {
            return Err(SitzungsFehler::UnleserlicherRahmen);
        }
        let (k, geheim) = roh.split_at(STUECK_KOPF_LEN);
        if k[0] != EINWEG_VERFAHREN {
            return Err(SitzungsFehler::UnbekanntesVerfahren { verfahren: k[0] });
        }
        let antwortnonce: [u8; 32] = k[1..33].try_into().map_err(|_| SitzungsFehler::UnleserlicherRahmen)?;
        let nummer = u32::from_le_bytes(k[33..37].try_into().map_err(|_| SitzungsFehler::UnleserlicherRahmen)?);
        let letztes = match k[37] {
            0 => false,
            1 => true,
            _ => return Err(SitzungsFehler::UnleserlicherRahmen),
        };
        if self.fertig || nummer != self.naechstes {
            return Err(SitzungsFehler::Wiedereinspielung { zaehler: u64::from(nummer), gesehen_bis: u64::from(self.naechstes) });
        }
        if self.antwortnonce.is_some_and(|n| n != antwortnonce) {
            return Err(SitzungsFehler::KopfPasstNicht);
        }
        let s = self.rueckweg.antwortschluessel(&antwortnonce);
        let klartext = ChaCha20Poly1305::new(Key::from_slice(s.as_ref()))
            .decrypt(&nonce(u64::from(nummer)), Payload { msg: geheim, aad: k })
            .map_err(|_| SitzungsFehler::TagStimmtNicht)?;
        self.antwortnonce = Some(antwortnonce);
        self.naechstes += 1;
        self.fertig = letztes;
        Ok(klartext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pod() -> PodId {
        PodId::new([5; 32])
    }

    fn schluessel() -> (Epochenschluessel, Gegenpunkte) {
        let s = Epochenschluessel::probe(EpochId(4), [9; 32]);
        let p = s.gegenpunkte();
        (s, p)
    }

    /// ⚑ **Hin und zurück**: nur der Pod öffnet die Anfrage, nur der Absender
    /// die Antwort; kein Klartext im Umschlag, und dieselbe Anfrage zweimal
    /// versiegelt sieht verschieden aus.
    #[test]
    fn der_miner_buergt_fuer_die_punkte_seines_shards() {
        // ⚑ Der Knoten unterschreibt die Punkte des Shards; der Nutzer prüft
        //   gegen die Kennung des Miners und versiegelt; nur der Shard öffnet.
        let (s, p) = schluessel();
        let bund = myl_types::pq::Schluesselbund::probe(3);
        let kennung = myl_types::ids::Address::aus_schluessel(&bund.kennschluessel().expect("Schlüssel"));
        let a = crate::Epochenankuendigung::fuer_punkte(&bund, EpochId(4), &p).expect("ankündigen");
        let a: crate::Epochenankuendigung = borsh::from_slice(&borsh::to_vec(&a).expect("kodieren")).expect("lesen");
        let punkte = a.pruefe(crate::Endpunkt::aus_bytes(*kennung.as_bytes()), EpochId(4)).expect("trägt");
        assert_eq!(punkte, p);
        assert!(a.pruefe(crate::Endpunkt::aus_bytes([0; 32]), EpochId(4)).is_err(), "fremde Kennung");
        assert!(a.pruefe(crate::Endpunkt::aus_bytes(*kennung.as_bytes()), EpochId(5)).is_err(), "fremde Epoche");
        let (roh, _) = anfrage_schliessen(&punkte, EpochId(4), pod(), b"x").expect("schliessen");
        assert!(anfrage_oeffnen(&s, pod(), &roh).is_ok());
    }

    #[test]
    fn hin_und_zurueck() {
        let (s, p) = schluessel();
        let (roh, rueck_nutzer) = anfrage_schliessen(&p, EpochId(4), pod(), b"wie heisst die hauptstadt").expect("schliessen");
        assert!(!roh.windows(10).any(|f| f == b"hauptstadt"));
        let (roh2, _) = anfrage_schliessen(&p, EpochId(4), pod(), b"wie heisst die hauptstadt").expect("schliessen");
        assert_ne!(roh, roh2);
        assert_ne!(anfragekennung(&roh), anfragekennung(&roh2));
        let (klartext, rueck_pod) = anfrage_oeffnen(&s, pod(), &roh).expect("öffnen");
        assert_eq!(klartext, b"wie heisst die hauptstadt");
        let n = Rueckweg::antwortnonce_ziehen();
        let a = rueck_pod.stueck_schliessen(&n, 0, false, b"Paris");
        let b = rueck_pod.stueck_schliessen(&n, 1, true, b" ist es.");
        assert!(!a.windows(5).any(|f| f == b"Paris"));
        let mut leser = Antwortleser::neu(rueck_nutzer);
        assert_eq!(leser.lesen(&a).expect("Stück 0"), b"Paris");
        assert!(!leser.fertig());
        assert_eq!(leser.lesen(&b).expect("Stück 1"), b" ist es.");
        assert!(leser.fertig());
        assert!(leser.lesen(&b).is_err(), "nach dem Ende");
    }

    /// ⛔️ **Wer den Kopf ändert, an einen anderen Pod oder in einer anderen
    /// Epoche öffnet, bekommt nichts**; ebensowenig ein anderer Schlüssel.
    #[test]
    fn veraenderte_oder_fremde_anfragen_gehen_nicht_auf() {
        let (s, p) = schluessel();
        let (roh, _) = anfrage_schliessen(&p, EpochId(4), pod(), b"frage").expect("schliessen");
        for i in [0usize, 5, 20, 50, 100, EINWEG_KOPF_LEN - 1, EINWEG_KOPF_LEN + 2, roh.len() - 1] {
            let mut x = roh.clone();
            x[i] ^= 1;
            assert!(anfrage_oeffnen(&s, pod(), &x).is_err(), "Byte {i} gekippt und doch offen");
        }
        assert_eq!(anfrage_oeffnen(&s, PodId::new([6; 32]), &roh).err(), Some(SitzungsFehler::KopfPasstNicht));
        let spaeter = Epochenschluessel::probe(EpochId(5), [9; 32]);
        assert!(matches!(anfrage_oeffnen(&spaeter, pod(), &roh), Err(SitzungsFehler::EpocheVorbei { .. })));
        let fremd = Epochenschluessel::probe(EpochId(4), [8; 32]);
        assert_eq!(anfrage_oeffnen(&fremd, pod(), &roh).err(), Some(SitzungsFehler::TagStimmtNicht));
        assert!(anfrage_oeffnen(&s, pod(), &roh[..100]).is_err());
    }

    /// ⛔️ **Vertauschen, Weglassen, Abschneiden, Mischen** fällt beim Leser
    /// auf; ein Stück einer anderen Anfrage geht nicht auf.
    #[test]
    fn stuecke_nur_in_folge_und_nur_die_eigenen() {
        let (s, p) = schluessel();
        let (roh, rueck_nutzer) = anfrage_schliessen(&p, EpochId(4), pod(), b"eins").expect("schliessen");
        let (_, rueck_pod) = anfrage_oeffnen(&s, pod(), &roh).expect("öffnen");
        let (roh_b, _) = anfrage_schliessen(&p, EpochId(4), pod(), b"zwei").expect("schliessen");
        let (_, rueck_b) = anfrage_oeffnen(&s, pod(), &roh_b).expect("öffnen");
        let n = Rueckweg::antwortnonce_ziehen();
        let s0 = rueck_pod.stueck_schliessen(&n, 0, false, b"a");
        let s1 = rueck_pod.stueck_schliessen(&n, 1, false, b"b");
        let mut leser = Antwortleser::neu(rueck_nutzer);
        assert!(leser.lesen(&s1).is_err(), "Stück 1 vor Stück 0");
        assert!(leser.lesen(&rueck_b.stueck_schliessen(&n, 0, false, b"x")).is_err(), "Stück einer anderen Anfrage");
        let mut gekippt = s0.clone();
        gekippt[33] ^= 1;
        assert!(leser.lesen(&gekippt).is_err(), "Nummer im Kopf geändert");
        let mut ende = s0.clone();
        ende[37] = 1;
        assert!(leser.lesen(&ende).is_err(), "Endmarke gesetzt");
        assert_eq!(leser.lesen(&s0).expect("Stück 0"), b"a");
        let anders = Rueckweg::antwortnonce_ziehen();
        assert_eq!(leser.lesen(&rueck_pod.stueck_schliessen(&anders, 1, false, b"b")).err(), Some(SitzungsFehler::KopfPasstNicht), "andere Antwortnonce");
        assert_eq!(leser.lesen(&s1).expect("Stück 1"), b"b");
        assert!(!leser.fertig(), "ohne Endmarke ist die Antwort nicht vollständig");
        assert_eq!(leser.gelesen(), 2);
    }
}
