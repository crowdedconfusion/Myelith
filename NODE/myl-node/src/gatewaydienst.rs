//! **Das Gateway der getrennten Kenntnis im Knoten** (Rolle `gateway`,
//! 2026-12-05, Abwägung Gatewayort, delegiert vom Projektinhaber).
//!
//! # ⚑ Der Weg
//!
//! Ein Nutzer schickt über das Netz [`Nachforderung::GetrenntBeginnen`]: den
//! Kanal, den selbst gewählten Einstieg, den versiegelten Auftrag und die
//! Anzahlung. Das Gateway prüft die Zahlung ([`Vermittlung`]), unterschreibt
//! eine Freigabe und reicht [`Nachforderung::AnonymStarten`] an den Knoten
//! des Einstiegs. Das Stück des Pods geht unverändert zurück an den Nutzer;
//! er zahlt es ([`Nachforderung::GetrenntZahlen`]), dann geht
//! [`Nachforderung::AnonymWeiter`] an denselben Knoten. Nach dem letzten Stück
//! antwortet das Gateway mit [`Nachlieferung::Bezahlt`].
//!
//! Dieser Dienst ist reine Logik: Er sagt, was gesendet und was geantwortet
//! wird; das Senden tut der Knoten.
//!
//! # ⚑ Grenzen
//!
//! - Je Anfrage wartet höchstens eine Frage beim Pod; eine zweite Zahlung,
//!   bevor das Stück da ist, wird abgewiesen.
//! - Höchstens [`WARTEND_HOECHSTENS`] laufende Anfragen; was
//!   [`STILL_HOECHSTENS`] still liegt, wird abgelehnt und vergessen.
//! - Ein Stück zählt nur vom Knoten, an den gefragt wurde.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use myl_gateway::vermittlung::Vermittlung;
use myl_types::freigabe::{Anonymauftrag, Getrenntauftrag};
use myl_types::hash::Hash;
use myl_types::ids::{Address, SitzungId};
use myl_types::inferenzauftrag::Inferenzantwort;

use crate::nachschub::{Nachforderung, Nachlieferung};

/// So lange darf eine Anfrage stillliegen (wie die Stückfrist des Pods).
pub const STILL_HOECHSTENS: Duration = Duration::from_secs(600);

/// So viele Anfragen führt ein Gateway zugleich.
pub const WARTEND_HOECHSTENS: usize = 4_096;

/// Nach so langer Zeit ohne Wirkung auf der Kette wird eine Abrechnung neu
/// gesendet.
pub const ABRECHNUNG_ERNEUT: Duration = Duration::from_secs(60);

/// Was der Knoten als Nächstes tut.
#[derive(Debug)]
pub enum Schritt {
    /// Diese Nachforderung an diesen Knoten senden; die Antwort an den Nutzer
    /// folgt, wenn der Pod antwortet.
    AnPod { an: libp2p::PeerId, n: Nachforderung },
    /// Sofort dem Nutzer antworten.
    Antwort(Nachlieferung),
    /// Schon gefragt; die Antwort kommt mit der ersten.
    Warten,
}

#[derive(Debug)]
struct Lauf {
    pod: libp2p::PeerId,
    /// Die Marke des Nutzers, der auf das nächste Stück wartet.
    marke: Option<u64>,
    zuletzt: Instant,
}

fn abgelehnt(anfrage: u64) -> Nachlieferung {
    Nachlieferung::Inferenz(Inferenzantwort::Abgelehnt { sitzung: anfrage })
}

/// ⚑ **Das Gateway**: Vermittlung, laufende Anfragen, gesendete Abrechnungen.
pub struct Gatewaydienst {
    /// Warum zuletzt abgelehnt wurde, für das Protokoll des Knotens.
    pub letzter_grund: Option<String>,
    vermittlung: Vermittlung,
    laeufe: BTreeMap<u64, Lauf>,
    gesendet: BTreeMap<SitzungId, (u64, Instant)>,
    /// Ankündigungen je Einstieg mit ihrer Epoche; wer danach fragt, bekommt
    /// sie aus dem Speicher, solange die Epoche läuft.
    ankuendigungen: BTreeMap<myl_types::ids::MinerId, (u64, Nachlieferung)>,
    /// Nutzer, die auf die Ankündigung eines Knotens warten.
    wartet_auf_ankuendigung: BTreeMap<libp2p::PeerId, (myl_types::ids::MinerId, Vec<u64>, Instant)>,
}

impl Gatewaydienst {
    /// Für das Gateway mit diesem Schlüsselbund.
    pub fn neu(bund: myl_types::pq::Schluesselbund) -> Option<Self> {
        Some(Self {
            letzter_grund: None,
            vermittlung: Vermittlung::neu(bund)?,
            laeufe: BTreeMap::new(),
            gesendet: BTreeMap::new(),
            ankuendigungen: BTreeMap::new(),
            wartet_auf_ankuendigung: BTreeMap::new(),
        })
    }

    /// Die Adresse des Gateways.
    pub fn gateway(&self) -> Address {
        self.vermittlung.gateway()
    }

    /// Wie viele Anfragen laufen.
    pub fn laufend(&self) -> usize {
        self.laeufe.len()
    }

    /// ⚑ **Eine Anfrage beginnen.** `start`: frischer Zufall für die
    /// Freigabekette.
    pub fn beginnen(&mut self, zustand: &myl_ledger::state::LedgerState, marke: u64, g: Getrenntauftrag, start: [u8; 32]) -> Schritt {
        let anfrage = g.auftrag.sitzung;
        if self.laeufe.len() >= WARTEND_HOECHSTENS || self.laeufe.contains_key(&anfrage) {
            return Schritt::Antwort(abgelehnt(anfrage));
        }
        let Some(an) = zustand.miner.get(&g.einstieg).and_then(|r| myl_net::peer_id_aus_bytes(&r.netzadresse).ok()) else {
            self.letzter_grund = Some("Einstieg unbekannt".into());
            return Schritt::Antwort(abgelehnt(anfrage));
        };
        if let Some(k) = zustand.sitzungen.get(&g.kanal).and_then(|s| s.kanal.as_ref()) {
            self.vermittlung.kanal_aus_der_kette(g.kanal, k);
        }
        match self.vermittlung.beginnen(anfrage, g.kanal, g.prompt_token, g.pod, zustand.epoch, start, g.index, &g.glied) {
            Ok((freigabe, index, glied)) => {
                self.laeufe.insert(anfrage, Lauf { pod: an, marke: Some(marke), zuletzt: Instant::now() });
                let a = Anonymauftrag { auftrag: g.auftrag, prompt_token: g.prompt_token, freigabe, index, glied };
                Schritt::AnPod { an, n: Nachforderung::AnonymStarten(Box::new(a)) }
            }
            Err(f) => {
                self.letzter_grund = Some(format!("{f:?}"));
                Schritt::Antwort(abgelehnt(anfrage))
            }
        }
    }

    /// ⚑ **Die Ankündigung eines Einstiegs** für den Nutzer: aus dem
    /// Speicher, wenn sie für die laufende Epoche gilt, sonst beim Knoten des
    /// Einstiegs erfragt. Geprüft wird beim Nutzer, gegen die Kennung des
    /// Miners; das Gateway kann sie nicht fälschen.
    pub fn ankuendigung(&mut self, zustand: &myl_ledger::state::LedgerState, marke: u64, einstieg: myl_types::ids::MinerId) -> Schritt {
        let epoche = zustand.epoch.0;
        if let Some((e, l)) = self.ankuendigungen.get(&einstieg) {
            if *e == epoche {
                return Schritt::Antwort(l.clone());
            }
        }
        let Some(an) = zustand.miner.get(&einstieg).and_then(|r| myl_net::peer_id_aus_bytes(&r.netzadresse).ok()) else {
            return Schritt::Antwort(Nachlieferung::Nichts);
        };
        let w = self.wartet_auf_ankuendigung.entry(an).or_insert((einstieg, Vec::new(), Instant::now()));
        if w.1.len() >= 64 {
            return Schritt::Antwort(Nachlieferung::Nichts);
        }
        let erste = w.1.is_empty();
        w.1.push(marke);
        if erste {
            Schritt::AnPod { an, n: Nachforderung::PodAnkuendigung }
        } else {
            Schritt::Warten
        }
    }

    /// ⚑ **Der Nutzer zahlt das gelesene Stück.**
    pub fn zahlen(&mut self, marke: u64, anfrage: u64, index: u64, glied: &Hash) -> Schritt {
        let Some(lauf) = self.laeufe.get(&anfrage) else {
            return Schritt::Antwort(abgelehnt(anfrage));
        };
        if lauf.marke.is_some() {
            return Schritt::Antwort(abgelehnt(anfrage));
        }
        let pod = lauf.pod;
        match self.vermittlung.bezahlen(anfrage, index, glied) {
            Ok(Some(w)) => {
                self.laeufe.insert(anfrage, Lauf { pod, marke: Some(marke), zuletzt: Instant::now() });
                Schritt::AnPod { an: pod, n: Nachforderung::AnonymWeiter(w) }
            }
            Ok(None) => {
                self.vergessen(anfrage);
                Schritt::Antwort(Nachlieferung::Bezahlt { anfrage })
            }
            Err(f) => {
                self.letzter_grund = Some(format!("{f:?}"));
                Schritt::Antwort(abgelehnt(anfrage))
            }
        }
    }

    /// ⚑ **Eine Antwort eines Pods**: die Marke des wartenden Nutzers und was
    /// er bekommt, oder `None`, wenn die Antwort nicht hierher gehört.
    pub fn vom_pod(&mut self, von: &libp2p::PeerId, l: &Nachlieferung) -> Option<(u64, Nachlieferung)> {
        self.vom_pod_alle(von, l).and_then(|mut v| v.pop())
    }

    /// Wie [`Self::vom_pod`], für alle Wartenden (eine Ankündigung kann
    /// mehrere Nutzer bedienen).
    pub fn vom_pod_alle(&mut self, von: &libp2p::PeerId, l: &Nachlieferung) -> Option<Vec<(u64, Nachlieferung)>> {
        if let Nachlieferung::PodAnkuendigung { ankuendigung, .. } = l {
            let (einstieg, marken, _) = self.wartet_auf_ankuendigung.remove(von)?;
            if let Ok(a) = borsh::from_slice::<myl_siegel::Epochenankuendigung>(ankuendigung) {
                self.ankuendigungen.insert(einstieg, (a.epoche().0, l.clone()));
            }
            return Some(marken.into_iter().map(|m| (m, l.clone())).collect());
        }
        if matches!(l, Nachlieferung::Nichts) {
            let (_, marken, _) = self.wartet_auf_ankuendigung.remove(von)?;
            return Some(marken.into_iter().map(|m| (m, Nachlieferung::Nichts)).collect());
        }
        let anfrage = match l {
            Nachlieferung::Stueck(s) => s.anfrage,
            Nachlieferung::Inferenz(i) => i.sitzung(),
            _ => return None,
        };
        let lauf = self.laeufe.get_mut(&anfrage)?;
        if lauf.pod != *von {
            return None;
        }
        let marke = lauf.marke.take()?;
        lauf.zuletzt = Instant::now();
        match l {
            Nachlieferung::Stueck(s) if self.vermittlung.stueck(s).is_ok() => Some(vec![(marke, Nachlieferung::Stueck(s.clone()))]),
            _ => {
                self.vergessen(anfrage);
                Some(vec![(marke, abgelehnt(anfrage))])
            }
        }
    }

    fn vergessen(&mut self, anfrage: u64) {
        self.laeufe.remove(&anfrage);
        self.vermittlung.beenden(anfrage);
    }

    /// ⚑ **Still liegende Anfragen**: abgelehnt und vergessen; gibt die
    /// Antworten an wartende Nutzer.
    pub fn aufraeumen(&mut self) -> Vec<(u64, Nachlieferung)> {
        let still: Vec<u64> = self.laeufe.iter().filter(|(_, l)| l.zuletzt.elapsed() > STILL_HOECHSTENS).map(|(a, _)| *a).collect();
        let mut aus = Vec::new();
        let alt: Vec<libp2p::PeerId> =
            self.wartet_auf_ankuendigung.iter().filter(|(_, (_, _, t))| t.elapsed() > Duration::from_secs(30)).map(|(p, _)| *p).collect();
        for p in alt {
            if let Some((_, marken, _)) = self.wartet_auf_ankuendigung.remove(&p) {
                aus.extend(marken.into_iter().map(|m| (m, Nachlieferung::Nichts)));
            }
        }
        for a in still {
            if let Some(marke) = self.laeufe.get(&a).and_then(|l| l.marke) {
                aus.push((marke, abgelehnt(a)));
            }
            self.vergessen(a);
        }
        aus
    }

    /// ⚑ **Was abzurechnen ist**, als Anweisungen: Kanäle erst aus der Kette
    /// nachgeführt, je Kanal das höchste Glied; ein schon gesendetes erst nach
    /// [`ABRECHNUNG_ERNEUT`] wieder.
    pub fn abrechnen(&mut self, zustand: &myl_ledger::state::LedgerState) -> Vec<myl_consensus::block::Anweisung> {
        for s in self.vermittlung.kanaele() {
            if let Some(k) = zustand.sitzungen.get(&s).and_then(|x| x.kanal.as_ref()) {
                self.vermittlung.kanal_aus_der_kette(s, k);
            }
        }
        let mut aus = Vec::new();
        for (sitzung, index, glied) in self.vermittlung.abzurechnen() {
            if self.gesendet.get(&sitzung).is_some_and(|(i, t)| *i >= index && t.elapsed() < ABRECHNUNG_ERNEUT) {
                continue;
            }
            self.gesendet.insert(sitzung, (index, Instant::now()));
            aus.push(myl_consensus::block::Anweisung::KanalAbrechnen { sitzung, epoche: zustand.epoch.0, index, glied });
        }
        aus
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_types::freigabe::Stueckmeldung;
    use myl_types::hashkette::Hashkette;
    use myl_types::ids::{EpochId, MinerId, PodId};

    /// Zustand mit einem Kanal des Nutzers zu diesem Gateway und einem Miner.
    fn aufbau() -> (Gatewaydienst, myl_ledger::state::LedgerState, Hashkette, SitzungId, MinerId, libp2p::PeerId) {
        let d = Gatewaydienst::neu(myl_types::pq::Schluesselbund::probe(11)).expect("Dienst");
        let nutzer = Hashkette::neu([1; 32], 2_000).expect("Kette");
        let mut z = myl_ledger::state::LedgerState::genesis(10);
        let sitzung = SitzungId::new([7; 32]);
        let kontrakt = myl_types::sitzung::Sitzungskontrakt::neu(
            Address::new([1; 32]),
            Address::new([2; 32]),
            myl_types::sitzung::Grenzen { budget: 600, einzellimit: 600, schwelle: u64::MAX, zeugenleiter: Vec::new() },
            myl_types::sitzung::Grenzen::gesperrt(),
            vec![d.gateway()],
            EpochId(0),
            EpochId(40),
            16,
        )
        .expect("Kontrakt");
        let s = myl_ledger::state::Sitzung { kontrakt, zustand: Default::default(), kanal: Some(myl_types::kanal::Kanal {
            gateway: d.gateway(),
            gesperrt: 500,
            verfall: EpochId(100),
            wurzel: nutzer.wurzel(),
            laenge: nutzer.laenge(),
            abgerechnet: 0,
            glied: nutzer.wurzel(),
            laeuft_bis: 30,
            aufloesbar_ab: None,
        }) };
        z.sitzungen.insert(sitzung, s);
        let kp = libp2p::identity::Keypair::generate_ed25519();
        let peer = kp.public().to_peer_id();
        let miner = MinerId::new([3; 32]);
        z.miner.insert(
            miner,
            myl_types::miner::MinerRegistration {
                miner_id: miner,
                hardware_class: myl_types::miner::HardwareClass::MediumGpu,
                registration_epoch: 0,
                zone: myl_types::node_metadata::GeoRegion::Europe,
                schluessel: myl_types::bls::BlsPublicKey([0; 48]),
                netzadresse: myl_types::latency_attest::PeerIdBytes(kp.public().try_into_ed25519().expect("ed25519").to_bytes()),
                pq_schluessel: myl_types::pq::MlDsaSchluessel::probe(0),
            },
        );
        (d, z, nutzer, sitzung, miner, peer)
    }

    fn auftrag(nutzer: &Hashkette, kanal: SitzungId, einstieg: MinerId, index: u64) -> Getrenntauftrag {
        Getrenntauftrag {
            kanal,
            einstieg,
            pod: PodId::new([2; 32]),
            prompt_token: 10,
            auftrag: myl_types::inferenzauftrag::Inferenzauftrag {
                sitzung: 42,
                bindung: myl_types::sitzung::Anfragebindung::gesalzen(42, &[0; 32], b"x", EpochId(0)),
                prompt_versiegelt: vec![1],
                max_token: 64,
                pipeline: Hash::sha256(b"p"),
                hoechstens: u64::MAX,
            },
            index,
            glied: nutzer.glied(index).expect("Glied"),
        }
    }

    /// ⚑ **Der ganze Weg ohne Netz**: Anzahlung, Stück vom richtigen Pod,
    /// Zahlung, nächstes Stück, letzte Zahlung, Abrechnung genau einmal.
    #[test]
    fn beginnen_stueck_zahlen_abrechnen() {
        let (mut d, z, nutzer, kanal, miner, peer) = aufbau();
        let Schritt::AnPod { an, n: Nachforderung::AnonymStarten(a) } = d.beginnen(&z, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]) else {
            panic!("an den Pod");
        };
        assert_eq!(an, peer);
        assert_eq!((a.index, a.prompt_token), (10, 10));
        // Ein fremder Knoten liefert nichts hierher.
        let stueck = |nummer: u32, token: u32, letztes: bool| Nachlieferung::Stueck(Stueckmeldung { anfrage: 42, nummer, token, letztes, umschlag: vec![9] });
        assert!(d.vom_pod(&libp2p::PeerId::random(), &stueck(0, 16, false)).is_none());
        let (marke, l) = d.vom_pod(&peer, &stueck(0, 16, false)).expect("Stück");
        assert_eq!(marke, 1);
        assert!(matches!(l, Nachlieferung::Stueck(_)));
        assert!(d.vom_pod(&peer, &stueck(0, 16, false)).is_none(), "niemand wartet");
        let Schritt::AnPod { n: Nachforderung::AnonymWeiter(w), .. } = d.zahlen(2, 42, 25, &nutzer.glied(25).expect("Glied")) else {
            panic!("weiter");
        };
        assert_eq!((w.nummer, w.index), (1, 25));
        assert!(matches!(d.zahlen(3, 42, 26, &nutzer.glied(26).expect("Glied")), Schritt::Antwort(Nachlieferung::Inferenz(_))), "noch kein Stück");
        let (marke, _) = d.vom_pod(&peer, &stueck(1, 4, true)).expect("Stück");
        assert_eq!(marke, 2);
        assert!(matches!(d.zahlen(4, 42, 29, &nutzer.glied(29).expect("Glied")), Schritt::Antwort(Nachlieferung::Bezahlt { anfrage: 42 })));
        assert_eq!(d.laufend(), 0);
        let a = d.abrechnen(&z);
        assert!(matches!(a.as_slice(), [myl_consensus::block::Anweisung::KanalAbrechnen { index: 29, .. }]));
        assert!(d.abrechnen(&z).is_empty(), "nicht zweimal in der Frist");
    }

    /// ⚑ **Ankündigungen**: einmal beim Knoten gefragt, alle Wartenden
    /// bedient, danach aus dem Speicher, solange die Epoche läuft.
    #[test]
    fn ankuendigung_einmal_gefragt_allen_gegeben() {
        let (mut d, z, _, _, miner, peer) = aufbau();
        assert!(matches!(d.ankuendigung(&z, 1, miner), Schritt::AnPod { n: Nachforderung::PodAnkuendigung, .. }));
        assert!(matches!(d.ankuendigung(&z, 2, miner), Schritt::Warten));
        let s = myl_siegel::Epochenschluessel::probe(EpochId(0), [4; 32]);
        let bund = myl_types::pq::Schluesselbund::probe(2);
        let a = myl_siegel::Epochenankuendigung::fuer_punkte(&bund, EpochId(0), s.punkt(), s.kapselpunkt()).expect("ankündigen");
        let l = Nachlieferung::PodAnkuendigung { ankuendigung: borsh::to_vec(&a).expect("kodieren"), pipeline: Hash::sha256(b"p"), pod: PodId::new([2; 32]) };
        assert!(d.vom_pod_alle(&libp2p::PeerId::random(), &l).is_none());
        let alle = d.vom_pod_alle(&peer, &l).expect("Wartende");
        assert_eq!(alle.iter().map(|(m, _)| *m).collect::<Vec<_>>(), vec![1, 2]);
        assert!(matches!(d.ankuendigung(&z, 3, miner), Schritt::Antwort(Nachlieferung::PodAnkuendigung { .. })), "aus dem Speicher");
        assert!(matches!(d.ankuendigung(&z, 4, MinerId::new([9; 32])), Schritt::Antwort(Nachlieferung::Nichts)));
    }

    /// ⛔️ **Unbekannter Einstieg, Ablehnung des Pods.**
    #[test]
    fn unbekannter_einstieg_und_ablehnung() {
        let (mut d, z, nutzer, kanal, miner, peer) = aufbau();
        assert!(matches!(d.beginnen(&z, 1, auftrag(&nutzer, kanal, MinerId::new([9; 32]), 10), [5; 32]), Schritt::Antwort(_)));
        assert!(matches!(d.beginnen(&z, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::AnPod { .. }));
        let (marke, l) = d.vom_pod(&peer, &abgelehnt(42)).expect("Ablehnung");
        assert_eq!(marke, 1);
        assert!(matches!(l, Nachlieferung::Inferenz(Inferenzantwort::Abgelehnt { sitzung: 42 })));
        assert_eq!(d.laufend(), 0);
    }
}
