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
//!
//! # ⚑ Lange Stücke (Fund 734, 735, 738; 2026-12-06)
//!
//! Eine Anfrage im Netz endet nach 30 Sekunden, ein Stück braucht oft länger.
//! Der Pod antwortet deshalb nach höchstens
//! [`myl_types::freigabe::HALTEN_HOECHSTENS`] mit [`Nachlieferung::Laeuft`],
//! das Gateway reicht es durch, und der Nutzer holt mit
//! [`Nachforderung::GetrenntAbholen`] nach. Ein Stück, das ankommt, während
//! niemand wartet, **bleibt liegen**, bis es bezahlt ist (bis dahin ging es
//! verloren, Fund 738). Ein Nutzer, dessen Antwort im Netz verloren ging,
//! schickt dieselbe Frage noch einmal: Ein wiederholter Beginn und eine
//! wiederholte Zahlung (dasselbe Glied) wirken wie das Abholen. Nur der
//! Knoten, der die Anfrage begann, darf zahlen und abholen.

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
    /// Der Knoten, über den der Nutzer die Anfrage begann.
    nutzer: libp2p::PeerId,
    /// Die Marke des Nutzers, der auf das nächste Stück wartet.
    marke: Option<u64>,
    /// Das angenommene, noch nicht bezahlte Stück (Fund 738).
    liegt: Option<myl_types::freigabe::Stueckmeldung>,
    /// Wie viele Stücke angenommen sind.
    stuecke: u32,
    /// Index und Glied der letzten angenommenen Zahlung: Kommt dieselbe noch
    /// einmal, ging die Antwort verloren, und es wird abgeholt.
    letzte_zahlung: Option<(u64, Hash)>,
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
    /// `nutzer`: der Knoten, über den gefragt wird. Derselbe Beginn noch
    /// einmal (die Antwort ging verloren) wirkt wie [`Self::abholen`].
    pub fn beginnen(
        &mut self,
        zustand: &myl_ledger::state::LedgerState,
        nutzer: libp2p::PeerId,
        marke: u64,
        g: Getrenntauftrag,
        start: [u8; 32],
    ) -> Schritt {
        let anfrage = g.auftrag.sitzung;
        if self.laeufe.get(&anfrage).is_some_and(|l| l.nutzer == nutzer) {
            return self.abholen(nutzer, marke, anfrage);
        }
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
        // ⛔️ **Fund 746: freigegeben wird dem Pod, der rechnet**, dem
        //    kanonischen der Sitzung, nicht dem aus der Ankündigung (`g.pod`,
        //    die Kennung für den Umschlag). Sonst belegte der Einstieg für
        //    einen Pod, der nichts rechnete, und die Kette nähme es nicht an.
        let Some(pod) = myl_ledger::getrennt::kanonischer_pod(zustand, zustand.epoch.0, anfrage) else {
            self.letzter_grund = Some("kein Pod rechnet in dieser Epoche".into());
            return Schritt::Antwort(abgelehnt(anfrage));
        };
        match self.vermittlung.beginnen(anfrage, g.kanal, g.prompt_token, pod, zustand.epoch, start, g.index, &g.glied) {
            Ok((freigabe, index, glied)) => {
                self.laeufe.insert(
                    anfrage,
                    Lauf { pod: an, nutzer, marke: Some(marke), liegt: None, stuecke: 0, letzte_zahlung: None, zuletzt: Instant::now() },
                );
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

    /// ⚑ **Der Nutzer zahlt das gelesene Stück.** Dieselbe Zahlung noch
    /// einmal (die Antwort ging verloren) wirkt wie [`Self::abholen`].
    pub fn zahlen(&mut self, nutzer: libp2p::PeerId, marke: u64, anfrage: u64, index: u64, glied: &Hash) -> Schritt {
        let Some(lauf) = self.laeufe.get(&anfrage) else {
            return Schritt::Antwort(abgelehnt(anfrage));
        };
        if lauf.nutzer != nutzer {
            return Schritt::Antwort(abgelehnt(anfrage));
        }
        if lauf.letzte_zahlung == Some((index, *glied)) {
            return self.abholen(nutzer, marke, anfrage);
        }
        if lauf.marke.is_some() || lauf.liegt.is_none() {
            return Schritt::Antwort(abgelehnt(anfrage));
        }
        let pod = lauf.pod;
        match self.vermittlung.bezahlen(anfrage, index, glied) {
            Ok(Some(w)) => {
                if let Some(l) = self.laeufe.get_mut(&anfrage) {
                    l.marke = Some(marke);
                    l.liegt = None;
                    l.letzte_zahlung = Some((index, *glied));
                    l.zuletzt = Instant::now();
                }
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

    /// ⚑ **Der Nutzer holt nach** (Fund 735): das liegende Stück sofort,
    /// sonst wird der Pod gefragt ([`Nachforderung::AnonymAbholen`]); eine
    /// ältere wartende Marke ist damit aufgegeben (ihr Fragender hat im Netz
    /// schon aufgegeben).
    pub fn abholen(&mut self, nutzer: libp2p::PeerId, marke: u64, anfrage: u64) -> Schritt {
        let Some(lauf) = self.laeufe.get_mut(&anfrage) else {
            return Schritt::Antwort(abgelehnt(anfrage));
        };
        if lauf.nutzer != nutzer {
            return Schritt::Antwort(abgelehnt(anfrage));
        }
        lauf.zuletzt = Instant::now();
        if let Some(s) = &lauf.liegt {
            lauf.marke = None;
            return Schritt::Antwort(Nachlieferung::Stueck(s.clone()));
        }
        lauf.marke = Some(marke);
        Schritt::AnPod { an: lauf.pod, n: Nachforderung::AnonymAbholen { anfrage } }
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
        // ⚑ G.1: Eine Absage geht wie Schweigen an alle Wartenden, aber
        //   unverändert: Das Gateway kann sie weder fälschen noch prüfen muss
        //   es sie; das tut der Nutzer. Gemerkt wird sie nicht (die Höhe darin
        //   veraltet).
        if matches!(l, Nachlieferung::Nichts | Nachlieferung::EinstiegAbgesagt { .. }) {
            let (_, marken, _) = self.wartet_auf_ankuendigung.remove(von)?;
            return Some(marken.into_iter().map(|m| (m, l.clone())).collect());
        }
        let anfrage = match l {
            Nachlieferung::Stueck(s) => s.anfrage,
            Nachlieferung::Inferenz(i) => i.sitzung(),
            Nachlieferung::Laeuft { anfrage } => *anfrage,
            _ => return None,
        };
        let lauf = self.laeufe.get_mut(&anfrage)?;
        if lauf.pod != *von {
            return None;
        }
        lauf.zuletzt = Instant::now();
        // ⚑ Was der Pod antwortet, gehört hierher, auch wenn gerade niemand
        //   wartet (Fund 738): sonst ginge es an das Nachholen der Blöcke.
        let an = |marke: Option<u64>, l: Nachlieferung| marke.map(|m| vec![(m, l)]).unwrap_or_default();
        match l {
            Nachlieferung::Laeuft { .. } => Some(an(lauf.marke.take(), l.clone())),
            Nachlieferung::Stueck(s) if s.nummer < lauf.stuecke => {
                // Schon angenommen (erneut abgeholt): nicht ein zweites Mal
                // zählen; liegt es noch, bekommt es der Wartende.
                let liegt = lauf.liegt.clone().filter(|x| x.nummer == s.nummer);
                Some(match liegt {
                    Some(x) => an(lauf.marke.take(), Nachlieferung::Stueck(x)),
                    None => Vec::new(),
                })
            }
            Nachlieferung::Stueck(s) if s.nummer == lauf.stuecke && self.vermittlung.stueck(s).is_ok() => {
                let lauf = self.laeufe.get_mut(&anfrage)?;
                lauf.stuecke += 1;
                lauf.liegt = Some(s.clone());
                Some(an(lauf.marke.take(), Nachlieferung::Stueck(s.clone())))
            }
            _ => {
                let marke = lauf.marke.take();
                self.vergessen(anfrage);
                Some(an(marke, abgelehnt(anfrage)))
            }
        }
    }

    /// ⚑ **Der Pod war nicht zu erreichen**: Wer auf seine Ankündigung
    /// wartet, bekommt `Nichts` (der Nutzer nimmt den nächsten Einstieg), wer
    /// auf ein Stück wartet, `Laeuft` (er holt nach; das Abholen fragt den
    /// Pod erneut).
    pub fn pod_gescheitert(&mut self, pod: &libp2p::PeerId) -> Vec<(u64, Nachlieferung)> {
        let mut aus: Vec<(u64, Nachlieferung)> = self
            .wartet_auf_ankuendigung
            .remove(pod)
            .map(|(_, marken, _)| marken.into_iter().map(|m| (m, Nachlieferung::Nichts)).collect())
            .unwrap_or_default();
        for (anfrage, lauf) in self.laeufe.iter_mut().filter(|(_, l)| l.pod == *pod) {
            if let Some(m) = lauf.marke.take() {
                aus.push((m, Nachlieferung::Laeuft { anfrage: *anfrage }));
            }
        }
        aus
    }

    /// ⚑ Ohne ein angenommenes Stück wird die Anzahlung zurückgenommen
    /// (`Vermittlung::zuruecknehmen`): Der Nutzer hört „abgelehnt“ und setzt
    /// seine Kette ebenso zurück.
    fn vergessen(&mut self, anfrage: u64) {
        match self.laeufe.remove(&anfrage) {
            Some(l) if l.stuecke == 0 => {
                self.vermittlung.zuruecknehmen(anfrage);
            }
            _ => self.vermittlung.beenden(anfrage),
        }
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
        // ⚑ Je Kanal alle Stufen auf einmal (Entscheidung vom 2026-12-07):
        //   Sie tragen aufeinanderfolgende Nonces und gehen in einen Block.
        let mut aus = Vec::new();
        for (sitzung, von, index, glied) in self.vermittlung.abzurechnen() {
            if self.gesendet.get(&sitzung).is_some_and(|(i, t)| *i >= index && t.elapsed() < ABRECHNUNG_ERNEUT) {
                continue;
            }
            aus.push((sitzung, myl_consensus::block::Anweisung::KanalAbrechnen { sitzung, epoche: zustand.epoch.0, von, index, glied }, index));
        }
        for (sitzung, _, index) in &aus {
            let e = self.gesendet.entry(*sitzung).or_insert((0, Instant::now()));
            if *index >= e.0 {
                *e = (*index, Instant::now());
            }
        }
        aus.into_iter().map(|(_, a, _)| a).collect()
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
        // Ein Pod in Epoche 0; er rechnet jede Sitzung (Fund 746).
        z.getrennt.paare.insert(0, vec![myl_types::relais::Paarglied { pod_index: 0, kennung: PodId::new([1; 32]), zwilling: None }]);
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
        let k = libp2p::PeerId::random();
        let Schritt::AnPod { an, n: Nachforderung::AnonymStarten(a) } = d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]) else {
            panic!("an den Pod");
        };
        assert_eq!(an, peer);
        assert_eq!((a.index, a.prompt_token), (10, 10));
        // ⛔️ Fund 746: freigegeben dem Pod, der rechnet, nicht dem aus der Ankündigung.
        assert_eq!(a.freigabe.zusage.pod, PodId::new([1; 32]));
        // Ein fremder Knoten liefert nichts hierher.
        let stueck = |nummer: u32, token: u32, letztes: bool| Nachlieferung::Stueck(Stueckmeldung { anfrage: 42, nummer, token, letztes, umschlag: vec![9] });
        assert!(d.vom_pod(&libp2p::PeerId::random(), &stueck(0, 16, false)).is_none());
        let (marke, l) = d.vom_pod(&peer, &stueck(0, 16, false)).expect("Stück");
        assert_eq!(marke, 1);
        assert!(matches!(l, Nachlieferung::Stueck(_)));
        assert!(d.vom_pod(&peer, &stueck(0, 16, false)).is_none(), "niemand wartet");
        let Schritt::AnPod { n: Nachforderung::AnonymWeiter(w), .. } = d.zahlen(k, 2, 42, 25, &nutzer.glied(25).expect("Glied")) else {
            panic!("weiter");
        };
        assert_eq!((w.nummer, w.index), (1, 25));
        assert!(matches!(d.zahlen(k, 3, 42, 26, &nutzer.glied(26).expect("Glied")), Schritt::Antwort(Nachlieferung::Inferenz(_))), "noch kein Stück");
        let (marke, _) = d.vom_pod(&peer, &stueck(1, 4, true)).expect("Stück");
        assert_eq!(marke, 2, "eine abgelehnte Zahlung ersetzt die wartende Marke nicht");
        assert!(matches!(d.zahlen(k, 4, 42, 29, &nutzer.glied(29).expect("Glied")), Schritt::Antwort(Nachlieferung::Bezahlt { anfrage: 42 })));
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
        let a = myl_siegel::Epochenankuendigung::fuer_punkte(&bund, EpochId(0), &s.gegenpunkte()).expect("ankündigen");
        let l = Nachlieferung::PodAnkuendigung { ankuendigung: borsh::to_vec(&a).expect("kodieren"), pipeline: Hash::sha256(b"p"), pod: PodId::new([2; 32]) };
        assert!(d.vom_pod_alle(&libp2p::PeerId::random(), &l).is_none());
        let alle = d.vom_pod_alle(&peer, &l).expect("Wartende");
        assert_eq!(alle.iter().map(|(m, _)| *m).collect::<Vec<_>>(), vec![1, 2]);
        assert!(matches!(d.ankuendigung(&z, 3, miner), Schritt::Antwort(Nachlieferung::PodAnkuendigung { .. })), "aus dem Speicher");
        assert!(matches!(d.ankuendigung(&z, 4, MinerId::new([9; 32])), Schritt::Antwort(Nachlieferung::Nichts)));
    }

    /// ⚑ **G.1: Eine Absage geht unverändert an alle Wartenden** und wird
    /// nicht gemerkt: Die nächste Frage geht wieder an den Knoten.
    #[test]
    fn eine_absage_geht_an_alle_und_wird_nicht_gemerkt() {
        let (mut d, z, _, _, miner, peer) = aufbau();
        assert!(matches!(d.ankuendigung(&z, 1, miner), Schritt::AnPod { .. }));
        assert!(matches!(d.ankuendigung(&z, 2, miner), Schritt::Warten));
        let bund = myl_types::pq::Schluesselbund::probe(2);
        let a = myl_siegel::absage::Einstiegsabsage::neu(&bund, EpochId(0), 5).expect("absagen");
        let l = Nachlieferung::EinstiegAbgesagt { absage: borsh::to_vec(&a).expect("kodieren") };
        let alle = d.vom_pod_alle(&peer, &l).expect("Wartende");
        assert_eq!(alle.iter().map(|(m, _)| *m).collect::<Vec<_>>(), vec![1, 2]);
        assert!(alle.iter().all(|(_, x)| *x == l), "unverändert");
        assert!(matches!(d.ankuendigung(&z, 3, miner), Schritt::AnPod { .. }), "nicht gemerkt");
    }

    /// ⚑ **Fund 734, 735, 738: ein langes Stück.** Der Pod meldet `Laeuft`,
    /// das Gateway reicht es durch; das Stück kommt, während niemand wartet,
    /// und liegt, bis der Nutzer es abholt, auch zweimal, bis er zahlt.
    #[test]
    fn ein_langes_stueck_wird_abgeholt() {
        let (mut d, z, nutzer, kanal, miner, peer) = aufbau();
        let k = libp2p::PeerId::random();
        assert!(matches!(d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::AnPod { .. }));
        let alle = d.vom_pod_alle(&peer, &Nachlieferung::Laeuft { anfrage: 42 }).expect("gehört hierher");
        assert!(matches!(alle.as_slice(), [(1, Nachlieferung::Laeuft { anfrage: 42 })]));
        let s0 = Stueckmeldung { anfrage: 42, nummer: 0, token: 16, letztes: false, umschlag: vec![9] };
        let alle = d.vom_pod_alle(&peer, &Nachlieferung::Stueck(s0.clone())).expect("gehört hierher, auch ohne Wartenden");
        assert!(alle.is_empty());
        for marke in [2, 3] {
            let Schritt::Antwort(Nachlieferung::Stueck(x)) = d.abholen(k, marke, 42) else { panic!("liegt") };
            assert_eq!(x, s0);
        }
        // Liefert der Pod dasselbe Stück noch einmal, zählt es nicht doppelt.
        assert!(d.vom_pod_alle(&peer, &Nachlieferung::Stueck(s0)).expect("hierher").is_empty());
        assert!(matches!(d.zahlen(k, 4, 42, 25, &nutzer.glied(25).expect("Glied")), Schritt::AnPod { n: Nachforderung::AnonymWeiter(_), .. }));
        // Jetzt liegt nichts mehr: Abholen fragt den Pod.
        assert!(matches!(d.abholen(k, 5, 42), Schritt::AnPod { n: Nachforderung::AnonymAbholen { anfrage: 42 }, .. }));
    }

    /// ⚑ **Eine Antwort ging verloren**: Derselbe Beginn und dieselbe Zahlung
    /// noch einmal holen ab, statt abgelehnt zu werden; ⛔️ ein anderer Knoten
    /// darf weder zahlen noch abholen.
    #[test]
    fn wiederholte_frage_holt_ab_und_fremde_nicht() {
        let (mut d, z, nutzer, kanal, miner, peer) = aufbau();
        let k = libp2p::PeerId::random();
        let fremd = libp2p::PeerId::random();
        assert!(matches!(d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::AnPod { n: Nachforderung::AnonymStarten(_), .. }));
        assert!(matches!(d.beginnen(&z, k, 2, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::AnPod { n: Nachforderung::AnonymAbholen { .. }, .. }));
        assert!(matches!(d.beginnen(&z, fremd, 3, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::Antwort(Nachlieferung::Inferenz(_))));
        assert!(matches!(d.abholen(fremd, 4, 42), Schritt::Antwort(Nachlieferung::Inferenz(_))));
        let s0 = Nachlieferung::Stueck(Stueckmeldung { anfrage: 42, nummer: 0, token: 16, letztes: false, umschlag: vec![9] });
        let (marke, _) = d.vom_pod(&peer, &s0).expect("Stück");
        assert_eq!(marke, 2, "die jüngste Frage bekommt es");
        let glied = nutzer.glied(25).expect("Glied");
        assert!(matches!(d.zahlen(fremd, 5, 42, 25, &glied), Schritt::Antwort(Nachlieferung::Inferenz(_))), "fremd zahlt nicht");
        assert!(matches!(d.zahlen(k, 6, 42, 25, &glied), Schritt::AnPod { n: Nachforderung::AnonymWeiter(_), .. }));
        assert!(matches!(d.zahlen(k, 7, 42, 25, &glied), Schritt::AnPod { n: Nachforderung::AnonymAbholen { anfrage: 42 }, .. }), "dieselbe Zahlung holt ab");
        assert_eq!(d.laufend(), 1);
    }

    /// ⚑ **Der Pod war nicht zu erreichen**: Wartende auf ein Stück hören
    /// `Laeuft`, Wartende auf eine Ankündigung `Nichts`; die Anfrage lebt.
    #[test]
    fn ein_unerreichbarer_pod_schickt_die_wartenden_weiter() {
        let (mut d, z, nutzer, kanal, miner, peer) = aufbau();
        let k = libp2p::PeerId::random();
        assert!(matches!(d.ankuendigung(&z, 7, miner), Schritt::AnPod { .. }));
        assert!(matches!(d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::AnPod { .. }));
        assert!(d.pod_gescheitert(&libp2p::PeerId::random()).is_empty());
        let mut alle = d.pod_gescheitert(&peer);
        alle.sort_by_key(|(m, _)| *m);
        assert!(matches!(alle.as_slice(), [(1, Nachlieferung::Laeuft { anfrage: 42 }), (7, Nachlieferung::Nichts)]));
        assert!(d.pod_gescheitert(&peer).is_empty(), "jede Marke einmal");
        assert_eq!(d.laufend(), 1);
        assert!(matches!(d.abholen(k, 2, 42), Schritt::AnPod { n: Nachforderung::AnonymAbholen { .. }, .. }));
    }

    /// ⛔️ **Unbekannter Einstieg, Ablehnung des Pods.**
    #[test]
    fn unbekannter_einstieg_und_ablehnung() {
        let (mut d, mut z, nutzer, kanal, miner, peer) = aufbau();
        let k = libp2p::PeerId::random();
        assert!(matches!(d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, MinerId::new([9; 32]), 10), [5; 32]), Schritt::Antwort(_)));
        // ⛔️ Fund 746: Ohne Pod in dieser Epoche wird nichts freigegeben.
        let paare = z.getrennt.paare.remove(&0).expect("Paare");
        assert!(matches!(d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::Antwort(_)));
        z.getrennt.paare.insert(0, paare);
        assert!(matches!(d.beginnen(&z, k, 1, auftrag(&nutzer, kanal, miner, 10), [5; 32]), Schritt::AnPod { .. }));
        let (marke, l) = d.vom_pod(&peer, &abgelehnt(42)).expect("Ablehnung");
        assert_eq!(marke, 1);
        assert!(matches!(l, Nachlieferung::Inferenz(Inferenzantwort::Abgelehnt { sitzung: 42 })));
        assert_eq!(d.laufend(), 0);
    }
}
