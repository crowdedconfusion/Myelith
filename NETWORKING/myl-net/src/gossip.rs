//! Gossip-Topic-Struktur (Punkt 1.3).
//!
//! Myelith nutzt getrennte Gossipsub-Topics je Nachrichtenklasse — das
//! hält die Verbreitungsmuster lesbar, erlaubt klassenspezifische
//! Validierung (Punkt 1.4) und verhindert, dass große PoI-Bündel den
//! Block-Gossip ausbremsen.
//!
//! **Konsens-Feld:** Die Topic-Namen sind Teil des Konsensvertrags.
//! Zwei Nodes, die nicht exakt dieselben Namen verwenden, tauschen
//! keine Nachrichten aus. Änderungen nur über Governance (Kap. 10.3);
//! die Endung `/1` ist die Namensschema-Version und wird bei
//! inkompatiblen Änderungen hochgezählt.
//!
//! Payload-Konvention: Die Nutzlast ist die Borsh-Serialisierung des
//! zugehörigen `myl-types`-Datentyps (z. B. `PoIBundle` für das
//! PoI-Bündel-Topic). Borsh ist kanonisch — dieselbe Struktur ergibt
//! auf jedem Node dieselben Bytes, Voraussetzung für alle Hashes und
//! Signaturen über Nachrichten.

use borsh::BorshSerialize;
use libp2p::gossipsub::{IdentTopic, MessageId, PublishError};
use libp2p::Swarm;

use crate::node::MylBehaviour;

/// Topic für Blöcke (BFT-Blockproduktion, CONSENSUS).
pub const TOPIC_BLOCKS: &str = "/myelith/blocks/1";
/// Topic für Transaktionen (u. a. Burn-Transaktionen für Credits).
pub const TOPIC_TRANSACTIONS: &str = "/myelith/transactions/1";
/// Topic für PoI-Bündel (pro Pod und Epoche, Anhang A.1).
pub const TOPIC_POI_BUNDLES: &str = "/myelith/poi-bundles/1";
/// Topic für Challenges (Bisektions-Spiel, VERIFICATION).
pub const TOPIC_CHALLENGES: &str = "/myelith/challenges/1";
/// Topic für signierte Latenz-Atteste (Phase 2).
///
/// ⚑ **Nicht mehr Grundlage der Pod-Bildung.** Hier stand bis zum
/// 2026-09-01 „Grundlage des LatencyGraph für die Pod-Bildung"; die
/// Entscheidung 3b hat die gemessene Latenz aus der Pod-Bildung
/// genommen, weil wer wählt, mit wem er attestiert, mitformt, in
/// welchem Topf er gemischt wird. Pods entstehen seither je **Zone**
/// aus dem Konsenszustand. Die Atteste bleiben als Messung des Netzes;
/// **sie bestimmen nichts mehr.**
pub const TOPIC_LATENCY_ATTESTS: &str = "/myelith/latency-attests/1";
/// Topic für die BFT-Runden selbst: Propose, Vote, Commit.
///
/// **Getrennt von [`TOPIC_BLOCKS`], und das ist eine Entscheidung, keine
/// Ergänzung** (Projektinhaber, 2026-08-25). Beide Klassen tragen
/// Konsensverkehr, aber sie verhalten sich entgegengesetzt: Ein Block
/// ist groß, selten und für jeden interessant; eine Stimme ist 170 Bytes,
/// rundengebunden und nach der Runde wertlos. In einem gemeinsamen Topic
/// teilen sie Mesh, Bandbreite und **Bewertung** — wer das Topic mit
/// Stimmen flutet, trifft die Blockverbreitung mit, und ein Knoten, der
/// wegen Stimmenverhaltens aus dem Mesh fliegt, bekommt auch keine
/// Blöcke mehr. Zwei Topics kosten ein sechstes Mesh und trennen dafür
/// die beiden Fehlerfälle.
pub const TOPIC_CONSENSUS: &str = "/myelith/consensus/1";
/// Topic für Ausfallmeldungen innerhalb eines Pods (COMPUTE_PIPELINE 3.5).
///
/// Ein Mitglied behauptet, eine Position sei ausgefallen; die übrigen
/// zeichnen gegen, und ab [`myl_pod::ausfallmeldung::MINDESTENS_ZEICHNER`]
/// gilt der Ausfall als beschlossen. **Ohne Verbreitung erreicht die
/// Behauptung die Gegenzeichner nicht**, und genau die fehlte bis zum
/// 2026-09-01.
///
/// ⚑ **Ein eigenes Topic und nicht `PoiBundles`**, aus demselben Grund,
/// aus dem Stimmen nicht zu den Blöcken gehören: Eine Ausfallmeldung ist
/// klein, kurzlebig und nur für einen Pod interessant, ein Bündel ist
/// groß, endgültig und für jeden. Im selben Topic teilten sie Mesh,
/// Bandbreite und Bewertung, und wer mit Meldungen flutet, träfe die
/// Abrechnung mit.
pub const TOPIC_POD_FAILURES: &str = "/myelith/pod-failures/1";
/// ⚑ **Topic für die Zeugen der Blöcke** (zustandslose Validierung,
/// 2026-10-29), in unterschriebenen Stücken.
///
/// **Ein eigenes Topic, und nur zustandslose Knoten abonnieren es**
/// ([`subscribe_rolle`]): Ein Zeuge ist bei vollen Blöcken grösser als der
/// Block selbst, und ein voller Knoten braucht ihn nicht. Der Erzeuger
/// veröffentlicht, ohne zu abonnieren.
pub const TOPIC_ZEUGEN: &str = "/myelith/zeugen/1";
/// ⚑ **Topic fuer Kompaktbloecke** (NETWORKING 4.1, 2026-12-08): ein Block mit
/// den Kennungen seiner Transaktionen statt der Transaktionen selbst. Der
/// Empfaenger setzt ihn aus dem eigenen Mempool zusammen und holt Fehlendes
/// beim Absender nach.
///
/// **Volle Knoten abonnieren nur dieses, zustandslose nur [`TOPIC_BLOCKS`]**
/// ([`Rolle::topics`]): Ein voller Block trug jede Transaktion ein zweites
/// Mal ueber jede Leitung, nachdem sie schon als Transaktion gekommen war. Im
/// Podlauf `lang-e2` (40 Transaktionen je Sekunde) waren das rund 180 KB je
/// Block und Nachbar, und die Warteschlange der Bloecke lief voll. Ein
/// zustandsloser Knoten haelt keinen Mempool und braucht den vollen Block;
/// der Erzeuger veroeffentlicht beides.
pub const TOPIC_KOMPAKTBLOECKE: &str = "/myelith/kompaktbloecke/1";

/// Alle Protokoll-Topics in kanonischer Reihenfolge.
pub const ALL_TOPICS: [&str; 9] = [
    TOPIC_BLOCKS,
    TOPIC_TRANSACTIONS,
    TOPIC_POI_BUNDLES,
    TOPIC_CHALLENGES,
    TOPIC_LATENCY_ATTESTS,
    TOPIC_CONSENSUS,
    TOPIC_POD_FAILURES,
    TOPIC_ZEUGEN,
    TOPIC_KOMPAKTBLOECKE,
];

/// Die Nachrichtenklassen des Protokolls (ein Wert je Topic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GossipTopic {
    Blocks,
    Transactions,
    PoiBundles,
    Challenges,
    LatencyAttests,
    /// Propose, Vote und Commit einer BFT-Runde.
    Consensus,
    /// Ausfallmeldungen innerhalb eines Pods, mit Gegenzeichnung.
    ///
    /// **Additiv angehängt, nie eingefügt:** Die Reihenfolge der
    /// Varianten ist Konsensvertrag.
    PodFailures,
    /// Stücke der Zeugen, für zustandslose Knoten.
    Zeugen,
    /// Bloecke mit den Kennungen ihrer Transaktionen, fuer volle Knoten.
    Kompaktbloecke,
}

impl GossipTopic {
    /// Alle Nachrichtenklassen des Protokolls.
    ///
    /// Neben [`ALL_TOPICS`], das die **Namen** führt: Wer über Topics
    /// rechnet statt über Zeichenketten, braucht die Werte. Eine neue
    /// Variante fällt hier auf, weil der Test unten die Länge prüft.
    pub const ALLE: [GossipTopic; 9] = [
        Self::Blocks,
        Self::Transactions,
        Self::PoiBundles,
        Self::Challenges,
        Self::LatencyAttests,
        Self::Consensus,
        Self::PodFailures,
        Self::Zeugen,
        Self::Kompaktbloecke,
    ];

    /// Der kanonische Topic-Name (Konsens-Feld).
    pub fn name(&self) -> &'static str {
        match self {
            Self::Blocks => TOPIC_BLOCKS,
            Self::Transactions => TOPIC_TRANSACTIONS,
            Self::PoiBundles => TOPIC_POI_BUNDLES,
            Self::Challenges => TOPIC_CHALLENGES,
            Self::LatencyAttests => TOPIC_LATENCY_ATTESTS,
            Self::Consensus => TOPIC_CONSENSUS,
            Self::PodFailures => TOPIC_POD_FAILURES,
            Self::Zeugen => TOPIC_ZEUGEN,
            Self::Kompaktbloecke => TOPIC_KOMPAKTBLOECKE,
        }
    }

    /// Alle Topic-Varianten in kanonischer Reihenfolge.
    ///
    /// ⚑ **Zwei Aufzählungen derselben Menge, und sie sind schon einmal
    /// auseinandergelaufen** (2026-09-01: `ALLE` hatte sieben,
    /// `all()` sechs). `all()` gibt deshalb `ALLE` zurück statt die
    /// Liste ein zweites Mal zu schreiben.
    pub fn all() -> [GossipTopic; 9] {
        Self::ALLE
    }

    /// Das zugehörige Gossipsub-Topic (Hash des Namens).
    pub fn topic(&self) -> IdentTopic {
        IdentTopic::new(self.name())
    }

    /// ⚑ **Ob das Topic ueber den Eilweg geht** (NETWORKING 4.1,
    /// [`crate::config::EILWEG_PROTOKOLL`]): Bloecke in beiden Formen und
    /// Konsensrunden. Alle verlieren ihren Wert, wenn sie spaet kommen, und
    /// alle sind wenige Nachrichten je Slot.
    ///
    /// **Nicht die Zeugen**, obwohl sie zum Block gehoeren: Ein Zeuge ist bei
    /// vollen Bloecken groesser als der Block selbst, und nur zustandslose
    /// Knoten brauchen ihn. Auf dem Eilweg hielte er die Bloecke der vollen
    /// Knoten auf.
    ///
    /// Die Zuordnung ist Teil des Drahtformats: Ein Knoten, der Bloecke auf
    /// dem gewoehnlichen Weg erwartet, hoert die eines Knotens mit Eilweg
    /// nicht.
    pub fn eilig(&self) -> bool {
        matches!(self, Self::Blocks | Self::Kompaktbloecke | Self::Consensus)
    }
}

/// Fehler der Gossip-Operationen.
#[derive(Debug)]
pub enum GossipError {
    /// Das Subscribe auf ein Topic ist fehlgeschlagen.
    SubscribeFailed(String),
    /// Die Serialisierung der Nutzlast ist fehlgeschlagen.
    SerializeFailed,
    /// Das Publizieren ist fehlgeschlagen (z. B. zu wenige Peers).
    PublishFailed(String),
}

impl std::fmt::Display for GossipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SubscribeFailed(t) => write!(f, "Subscribe fehlgeschlagen: {}", t),
            Self::SerializeFailed => write!(f, "Nutzlast-Serialisierung fehlgeschlagen"),
            Self::PublishFailed(e) => write!(f, "Publish fehlgeschlagen: {}", e),
        }
    }
}

impl std::error::Error for GossipError {}

impl From<PublishError> for GossipError {
    fn from(e: PublishError) -> Self {
        Self::PublishFailed(e.to_string())
    }
}

/// Abonniert alle Protokoll-Topics. Ein Node, der am Netzverkehr
/// teilnehmen will, abonniert die vollständige Topic-Liste; reine
/// Beobachter-Rollen (z. B. ein Client ohne Validator-Funktion) können
/// gezielt einzelne Topics abonnieren.
pub fn subscribe_all(swarm: &mut Swarm<MylBehaviour>) -> Result<(), GossipError> {
    for topic in GossipTopic::all() {
        subscribe(swarm, topic)?;
    }
    Ok(())
}

/// ⚑ **Die Rolle eines Knotens im Gossip** (zustandslose Validierung,
/// 2026-10-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rolle {
    /// Haelt den ganzen Zustand: alles ausser den Zeugen, und Bloecke nur
    /// kompakt (NETWORKING 4.1).
    Voll,
    /// Hält die grossen Sammlungen nicht: alles ausser den Transaktionen,
    /// dazu die Zeugen. ⚑ **Keine Transaktionen**, weil er ihre Nummern
    /// nicht prüfen kann: Er reichte sonst alte, gültig unterschriebene
    /// Transaktionen weiter, die ein Angreifer kostenlos wiederholt. Bloecke
    /// voll, denn ohne Mempool setzt er keinen Kompaktblock zusammen.
    Zustandslos,
}

impl Rolle {
    /// Die Topics dieser Rolle.
    pub fn topics(self) -> Vec<GossipTopic> {
        GossipTopic::ALLE
            .into_iter()
            .filter(|t| match self {
                Rolle::Voll => !matches!(t, GossipTopic::Zeugen | GossipTopic::Blocks),
                Rolle::Zustandslos => !matches!(t, GossipTopic::Transactions | GossipTopic::Kompaktbloecke),
            })
            .collect()
    }
}

/// Abonniert die Topics einer [`Rolle`].
pub fn subscribe_rolle(swarm: &mut Swarm<MylBehaviour>, rolle: Rolle) -> Result<(), GossipError> {
    for topic in rolle.topics() {
        subscribe(swarm, topic)?;
    }
    Ok(())
}

/// Abonniert ein einzelnes Topic.
pub fn subscribe(swarm: &mut Swarm<MylBehaviour>, topic: GossipTopic) -> Result<(), GossipError> {
    swarm
        .behaviour_mut()
        .gossip_fuer(topic)
        .subscribe(&topic.topic())
        .map_err(|e| GossipError::SubscribeFailed(format!("{}: {}", topic.name(), e)))?;
    Ok(())
}

/// Publiziert eine Borsh-serialisierte Nachricht auf einem Topic.
///
/// Die Nutzlast muss der zum Topic gehörende `myl-types`-Datentyp sein
/// (Konvention, ab Punkt 1.4 durch Validierung erzwungen).
pub fn publish<T: BorshSerialize>(
    swarm: &mut Swarm<MylBehaviour>,
    topic: GossipTopic,
    data: &T,
) -> Result<MessageId, GossipError> {
    let bytes = borsh::to_vec(data).map_err(|_| GossipError::SerializeFailed)?;
    let id = swarm.behaviour_mut().gossip_fuer(topic).publish(topic.topic(), bytes)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn die_werte_und_die_namen_decken_sich() {
        // Zwei Listen derselben Sache. Wächst eine, muss die andere
        // mitwachsen, sonst rechnet die eine Hälfte des Crates über
        // vier Topics und die andere über fünf.
        use super::{GossipTopic, ALL_TOPICS};
        assert_eq!(GossipTopic::ALLE.len(), ALL_TOPICS.len());
        // ⚑ Und die Namen sind verschieden: Zwei Topics mit demselben
        // Namen teilten ein Mesh, ohne dass es jemand sähe.
        let mut namen: Vec<&str> = GossipTopic::ALLE.iter().map(|t| t.name()).collect();
        namen.sort_unstable();
        let vorher = namen.len();
        namen.dedup();
        assert_eq!(namen.len(), vorher, "zwei Topics tragen denselben Namen");
        for t in GossipTopic::ALLE {
            assert!(
                ALL_TOPICS.contains(&t.name()),
                "{:?} fehlt in ALL_TOPICS",
                t
            );
        }
    }

    use super::*;
    use crate::config::NetConfig;
    use crate::identity::NodeIdentity;
    use crate::node::build_swarm;
    use futures::StreamExt;
    use libp2p::gossipsub;
    use libp2p::swarm::SwarmEvent;
    use myl_types::ids::{EpochId, PodId, SegmentId};
    use myl_types::{segments_root, BlsSecretKey, PoIBundle};
    use std::time::Duration;

    #[test]
    fn topic_namen_sind_fest() {
        // Die Topic-Namen sind Konsens-Felder — dieser Test fixiert sie.
        assert_eq!(GossipTopic::Blocks.name(), "/myelith/blocks/1");
        assert_eq!(GossipTopic::Transactions.name(), "/myelith/transactions/1");
        assert_eq!(GossipTopic::PoiBundles.name(), "/myelith/poi-bundles/1");
        assert_eq!(GossipTopic::Challenges.name(), "/myelith/challenges/1");
        assert_eq!(GossipTopic::LatencyAttests.name(), "/myelith/latency-attests/1");
        assert_eq!(GossipTopic::Consensus.name(), "/myelith/consensus/1");
        assert_eq!(GossipTopic::Kompaktbloecke.name(), "/myelith/kompaktbloecke/1");
        assert_eq!(ALL_TOPICS.len(), GossipTopic::all().len());
    }

    #[test]
    fn subscribe_all_abonniert_alle_topics() {
        let identity = NodeIdentity::generate();
        let mut swarm = build_swarm(&identity, &NetConfig::default()).expect("Swarm");
        subscribe_all(&mut swarm).expect("Subscribe");
        let abonniert = |g: &gossipsub::Behaviour| -> Vec<String> { g.topics().map(|t| t.to_string()).collect() };
        let gewoehnlich = abonniert(&swarm.behaviour().gossipsub);
        let eilweg = abonniert(&swarm.behaviour().eilweg);
        for topic in GossipTopic::all() {
            // ⚑ Jedes Topic auf genau einem Weg (NETWORKING 4.1): Auf beiden
            //   hiesse jede Nachricht doppelt ueber die Leitung.
            let (soll, nicht) = if topic.eilig() { (&eilweg, &gewoehnlich) } else { (&gewoehnlich, &eilweg) };
            let name = topic.name().to_string();
            assert!(soll.contains(&name), "Topic {name} muss auf seinem Weg abonniert sein");
            assert!(!nicht.contains(&name), "Topic {name} ist auf beiden Wegen abonniert");
        }
    }

    /// ⚑ **Bloecke und Konsensrunden gehen ueber den Eilweg, alles andere
    /// nicht** (NETWORKING 4.1). Wer hier ein Topic verschiebt, aendert das
    /// Drahtformat.
    #[test]
    fn der_eilweg_traegt_bloecke_und_konsensrunden() {
        let eilig: Vec<GossipTopic> = GossipTopic::ALLE.into_iter().filter(|t| t.eilig()).collect();
        assert_eq!(eilig, vec![GossipTopic::Blocks, GossipTopic::Consensus, GossipTopic::Kompaktbloecke]);
        assert_ne!(crate::config::EILWEG_PROTOKOLL, "/meshsub/1.1.0");
        assert!(crate::config::EILWEG_PROTOKOLL.starts_with("/myelith/"));
    }

    /// ⚑ **Der Eilweg traegt wirklich** (NETWORKING 4.1): Zwei Knoten
    /// tauschen eine Konsensnachricht ueber die zweite Instanz aus, und der
    /// gewoehnliche Weg sieht sie nicht. Ohne diese Probe koennte der eigene
    /// Protokollname still an der Aushandlung scheitern.
    #[tokio::test]
    async fn zwei_nodes_tauschen_ueber_den_eilweg_aus() {
        let identity_a = NodeIdentity::generate();
        let identity_b = NodeIdentity::generate();
        let mut swarm_a = build_swarm(&identity_a, &NetConfig::default()).expect("Swarm A");
        swarm_a.listen_on("/ip4/127.0.0.1/tcp/0".parse().expect("Multiaddr")).expect("Listen");
        let addr_a = wait_for_listen_addr(&mut swarm_a).await.with_p2p(identity_a.peer_id()).expect("p2p");
        let config_b = NetConfig { bootstrap_peers: vec![addr_a.to_string()], ..Default::default() };
        let mut swarm_b = build_swarm(&identity_b, &config_b).expect("Swarm B");
        crate::discovery::bootstrap_from_config(&mut swarm_b, &config_b).expect("Bootstrap");
        subscribe(&mut swarm_a, GossipTopic::Consensus).expect("Subscribe A");
        subscribe(&mut swarm_b, GossipTopic::Consensus).expect("Subscribe B");
        let nutzlast = vec![0x5au8; 200];
        let mut publiziert = false;
        let empfangen = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                tokio::select! {
                    ev_a = swarm_a.next() => match ev_a {
                        Some(SwarmEvent::Behaviour(crate::node::MylBehaviourEvent::Eilweg(gossipsub::Event::Message { message, .. }))) => {
                            break message;
                        }
                        Some(SwarmEvent::Behaviour(crate::node::MylBehaviourEvent::Gossipsub(gossipsub::Event::Message { .. }))) => {
                            panic!("eine Konsensnachricht kam über den gewöhnlichen Weg");
                        }
                        _ => {}
                    },
                    ev_b = swarm_b.next() => {
                        let _ = ev_b;
                        if !publiziert && swarm_b.is_connected(&identity_a.peer_id())
                            && swarm_b.behaviour_mut().gossip_fuer(GossipTopic::Consensus).publish(GossipTopic::Consensus.topic(), nutzlast.clone()).is_ok() {
                                publiziert = true;
                            }
                    }
                }
            }
        })
        .await
        .expect("über den Eilweg kam nichts an");
        assert_eq!(empfangen.topic, GossipTopic::Consensus.topic().hash());
        assert_eq!(empfangen.data, nutzlast);
    }

    /// Segment-Ids zu Zeugnissen, mit einer aus der Id abgeleiteten
    /// Spurwurzel.
    ///
    /// ⚑ Seit Fund 100 bezeugt die Bündelwurzel `Id ‖ Spurwurzel`, nicht
    /// mehr die bloße Id. Für diesen Test ist der Inhalt der Spur
    /// gleichgültig, ihre Anwesenheit nicht.
    fn zeugnisse(ids: &[SegmentId]) -> Vec<myl_types::Segmentzeugnis> {
        ids.iter()
            .map(|id| myl_types::Segmentzeugnis {
                id: *id,
                spurwurzel: myl_types::spurwurzel(&[*id.as_bytes()]).expect("Wurzel"),
            })
            .collect()
    }

    /// Baut ein Beispiel-PoI-Bündel aus myl-types-Bausteinen.
    fn beispiel_bundle() -> PoIBundle {
        let sk = BlsSecretKey::key_gen(&[0x7au8; 32]).expect("KeyGen");
        let sig = sk.sign(b"poi").expect("Signatur");
        let ids = [SegmentId::new([1u8; 32]), SegmentId::new([2u8; 32])];
        PoIBundle {
            epoch: EpochId(7),
            pod: PodId::new([9u8; 32]),
            segments_root: segments_root(&zeugnisse(&ids)).expect("Wurzel"),
            vtfe_claimed: 123_456,
            aggregate_sig: sig,
            segmente: 1,
            ausgabenwurzel: myl_types::MerkleRoot::new([0u8; 32]),
            vertreter: Vec::new(),
            sitzungen: Vec::new(),
        }
    }

    /// Wartet auf die erste Listen-Adresse eines Swarms.
    async fn wait_for_listen_addr(swarm: &mut Swarm<MylBehaviour>) -> libp2p::Multiaddr {
        loop {
            if let SwarmEvent::NewListenAddr { address, .. } = swarm.next().await.expect("Event") {
                return address;
            }
        }
    }

    #[tokio::test]
    async fn zwei_nodes_empfangen_gossip_auf_topic() {
        let identity_a = NodeIdentity::generate();
        let identity_b = NodeIdentity::generate();
        let config = NetConfig::default();

        // Node A hört, Node B bootstrappt zu A.
        let mut swarm_a = build_swarm(&identity_a, &config).expect("Swarm A");
        swarm_a
            .listen_on("/ip4/127.0.0.1/tcp/0".parse().expect("Multiaddr"))
            .expect("Listen");
        let addr_a = wait_for_listen_addr(&mut swarm_a).await;
        let addr_a = addr_a.with_p2p(identity_a.peer_id()).expect("p2p");

        let config_b = NetConfig {
            bootstrap_peers: vec![addr_a.to_string()],
            ..Default::default()
        };
        let mut swarm_b = build_swarm(&identity_b, &config_b).expect("Swarm B");
        crate::discovery::bootstrap_from_config(&mut swarm_b, &config_b).expect("Bootstrap");

        // Beide abonnieren das PoI-Bündel-Topic.
        subscribe(&mut swarm_a, GossipTopic::PoiBundles).expect("Subscribe A");
        subscribe(&mut swarm_b, GossipTopic::PoiBundles).expect("Subscribe B");

        let bundle = beispiel_bundle();
        let erwartet = borsh::to_vec(&bundle).expect("Serialisierung");

        // Treiben, bis B publizieren kann (Mesh-Aufbau braucht ein, zwei
        // Heartbeats) und A die Nachricht empfängt.
        let mut publiziert = false;
        let empfangen = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                tokio::select! {
                    ev_a = swarm_a.next() => {
                        if let Some(SwarmEvent::Behaviour(
                            crate::node::MylBehaviourEvent::Gossipsub(
                                gossipsub::Event::Message { message, .. },
                            ),
                        )) = ev_a
                        {
                            if message.topic == GossipTopic::PoiBundles.topic().hash() {
                                break message.data;
                            }
                        }
                    }
                    ev_b = swarm_b.next() => {
                        let _ = ev_b;
                        if !publiziert && swarm_b.is_connected(&identity_a.peer_id())
                            && publish(&mut swarm_b, GossipTopic::PoiBundles, &bundle).is_ok() {
                                publiziert = true;
                            }
                    }
                }
            }
        })
        .await;

        let daten = empfangen.expect("Gossip-Nachricht lief in den Timeout");
        assert_eq!(daten, erwartet);
    }

    /// ⚑ Ein voller Knoten abonniert die Zeugen nicht, ein zustandsloser
    /// keine Transaktionen.
    #[test]
    fn die_rollen_trennen_zeugen_und_transaktionen() {
        use super::{GossipTopic, Rolle};
        let voll = Rolle::Voll.topics();
        let los = Rolle::Zustandslos.topics();
        assert!(voll.contains(&GossipTopic::Transactions) && !voll.contains(&GossipTopic::Zeugen));
        assert!(los.contains(&GossipTopic::Zeugen) && !los.contains(&GossipTopic::Transactions));
        // ⚑ Bloecke: der volle Knoten kompakt, der zustandslose voll
        //   (NETWORKING 4.1); keiner beide, sonst kaemen sie doppelt.
        assert!(voll.contains(&GossipTopic::Kompaktbloecke) && !voll.contains(&GossipTopic::Blocks));
        assert!(los.contains(&GossipTopic::Blocks) && !los.contains(&GossipTopic::Kompaktbloecke));
    }
}
