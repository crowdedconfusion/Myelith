//! Swarm-Aufbau: die libp2p-Stack-Integration (Punkt 1.1, Kademlia ab 1.2).
//!
//! Kombination der Behaviours für Phase 1:
//! - **Gossipsub** — Nachrichtenaustausch (Topics ab Punkt 1.3,
//!   Validierung ab Punkt 1.4), signierte Nachrichten
//!   (`MessageAuthenticity::Signed`). Zweimal: der gewoehnliche Weg und der
//!   Eilweg fuer Bloecke und Konsensrunden (Punkt 4.1).
//! - **Kademlia-DHT** — Peer-Discovery (Punkt 1.2), unter dem
//!   Myelith-eigenen Protokoll-Namen [`crate::discovery::KAD_PROTOCOL`].
//! - **Identify** — Protokoll-/Agent-Version und Adressen-Austausch
//!   beim Verbindungsaufbau.
//! - **Ping** — Grundlage der Paarlatenzmessung (Phase 2); das
//!   Intervall ist der entschiedene Parameter (15 s).
//! - **Verbindungsgrenzen** ([`crate::limits`], Punkt 4.3): Deckel je
//!   Peer, je Richtung und insgesamt. Schließt Fund 53.
//! - **Adressvielfalt** ([`crate::limits::Adressvielfalt`]): eingehende
//!   Verbindungen je IPv4-/24 bzw. IPv6-/64.
//!
//! **Reihenfolge der Felder ist bedeutsam.** Der `NetworkBehaviour`-
//! Ableiter fragt die Behaviours in Feldreihenfolge, ob eine Verbindung
//! angenommen wird. Die beiden Grenzen stehen deshalb **vorn**: Eine
//! abgelehnte Verbindung soll abgelehnt sein, bevor Gossipsub oder
//! Kademlia Zustand für sie anlegen.
//!
//! - **Relais-Client, DCUtR, AutoNAT** ([`crate::nat`], Punkt 3.4):
//!   Erreichbarkeit hinter NAT. Die Server-Rollen (Relais, AutoNAT)
//!   sind `Toggle` und nur aktiv, wenn der Knoten sich dazu erklärt.
//!
//! Transport: TCP **und QUIC**, beide mit Noise bzw. TLS. QUIC ist
//! nicht Beiwerk: Lochstanzen über TCP („simultaneous open") scheitert
//! an vielen verbreiteten NAT-Bauarten, über UDP gelingt es zuverlässig.
//! Begründung im Kopf von [`crate::nat`]. Yamux multiplext den
//! TCP-Pfad; QUIC bringt Streams selbst mit.
//! Quantum-Vermerk: Noise/X25519 ist Shor-anfällig (Hop-für-Hop-Schutz);
//! der Inhaltsschutz liegt auf der verpflichtenden Session-E2E-Schicht
//! (Phase 3), beide als Migrationspunkte dokumentiert.

use std::time::Duration;

use libp2p::allow_block_list;
use libp2p::swarm::behaviour::toggle::Toggle;
use libp2p::swarm::NetworkBehaviour;
use libp2p::{
    autonat, connection_limits, dcutr, gossipsub, identify, kad, mdns, noise, ping, relay, tcp, yamux,
    StreamProtocol, Swarm, SwarmBuilder,
};

use crate::config::{
    NetConfig, AGENT_VERSION, EILWEG_PROTOKOLL, EILWEG_WARTESCHLANGE, MAX_GOSSIP_MESSAGE_BYTES, PROTOCOL_VERSION,
};
use crate::gossip::GossipTopic;
use crate::discovery::KAD_PROTOCOL;
use crate::identity::NodeIdentity;
use crate::limits::Adressvielfalt;
use crate::scoring;

/// Kombiniertes Verhalten eines Myelith-Nodes.
#[derive(NetworkBehaviour)]
pub struct MylBehaviour {
    /// Gesperrte Gegenstellen.
    ///
    /// **Steht als Erstes**, und das ist keine Ordnungsfrage: Ein
    /// `NetworkBehaviour` aus mehreren Teilen fragt sie der Reihe nach,
    /// und wer eine Verbindung ablehnen soll, muss vor denen stehen, die
    /// sie annehmen wollen.
    ///
    /// **Wozu:** Eine Sperre trennt zwei Knoten **unabhängig von der
    /// Adresse**. Genau das braucht ein Partitionstest, denn `identify`
    /// und `kad` verteilen die echten Horchadressen weiter; ein Proxy
    /// dazwischen wäre umgehbar, und ein Test, der die Umgehung nicht
    /// bemerkt, misst nichts.
    ///
    /// Für den Betrieb ist es dieselbe Sache aus dem anderen Blickwinkel:
    /// Wer eine Gegenstelle als böswillig erkannt hat, will sie
    /// loswerden, und nicht nur ihre gerade benutzte Adresse.
    pub sperrliste: allow_block_list::Behaviour<allow_block_list::BlockedPeers>,
    /// Zahlengrenzen: je Peer, je Richtung, insgesamt (Fund 53).
    pub grenzen: connection_limits::Behaviour,
    /// Herkunftsgrenze: eingehende Verbindungen je Adressbereich.
    pub adressvielfalt: Adressvielfalt,
    /// Der gewoehnliche Weg: Transaktionen, Buendel, Atteste und alles
    /// uebrige ausser dem Eilweg.
    pub gossipsub: gossipsub::Behaviour,
    /// ⚑ **Der Eilweg** ([`crate::config::EILWEG_PROTOKOLL`],
    /// NETWORKING 4.1): Bloecke und Konsensrunden in einer eigenen
    /// Gossipsub-Instanz, mit eigener Warteschlange je Verbindung. Welches
    /// Topic wohin gehoert, sagt [`crate::gossip::GossipTopic::eilig`].
    pub eilweg: gossipsub::Behaviour,
    pub kad: kad::Behaviour<kad::store::MemoryStore>,
    pub identify: identify::Behaviour,
    pub ping: ping::Behaviour,
    /// Relais-**Client**: über ein fremdes Relais erreichbar werden.
    /// Immer aktiv, denn ein Knoten weiß beim Start noch nicht, ob er
    /// hinter NAT sitzt.
    pub relay_client: relay::client::Behaviour,
    /// Lochstanzen auf einer vermittelten Verbindung. Immer aktiv: Jede
    /// direkt gemachte Verbindung nimmt dem Relais seinen Hebel.
    pub dcutr: dcutr::Behaviour,
    /// AutoNAT-**Client**: die eigene Erreichbarkeit feststellen.
    pub autonat_client: autonat::v2::client::Behaviour,
    /// Relais-**Server**. Nur wenn der Knoten sich dazu erklärt: Ein
    /// Relais bezahlt fremden Verkehr mit eigener Bandbreite.
    pub relay_server: Toggle<relay::Behaviour>,
    /// AutoNAT-**Server**. Setzt dasselbe voraus wie der Relais-Dienst,
    /// nämlich öffentliche Erreichbarkeit, und hängt am selben Schalter.
    pub autonat_server: Toggle<autonat::v2::server::Behaviour>,
    /// Punkt-zu-Punkt-Anfragen ([`crate::anfrage`]). Trägt undurchsichtige
    /// Bytes: Was sie bedeuten, entscheidet die Anwendung.
    pub anfrage: crate::anfrage::AnfrageBehaviour,
    /// Suche im lokalen Netz (mDNS). Nur mit `NetConfig::lokale_suche`.
    pub mdns: Toggle<mdns::tokio::Behaviour>,
}

impl MylBehaviour {
    /// Die Gossipsub-Instanz, ueber die ein Topic geht (Eilweg oder
    /// gewoehnlicher Weg).
    pub fn gossip_fuer(&mut self, topic: GossipTopic) -> &mut gossipsub::Behaviour {
        if topic.eilig() {
            &mut self.eilweg
        } else {
            &mut self.gossipsub
        }
    }

    /// Wie [`Self::gossip_fuer`], nur lesend.
    pub fn gossip_von(&self, topic: GossipTopic) -> &gossipsub::Behaviour {
        if topic.eilig() {
            &self.eilweg
        } else {
            &self.gossipsub
        }
    }
}

/// Baut eine Gossipsub-Instanz; `protokoll` `None` heisst die Protokollnamen
/// der Bibliothek (bis Fassung 1.3), sonst genau dieser Name in Fassung 1.1.
///
/// - `max_transmit_size`: hartes Transport-Groessenlimit.
/// - `validate_messages()`: Nachrichten werden gehalten, bis die
///   Validierung (Punkt 1.4, `validation::report`) sie freigibt; nichts
///   Ungueltiges wird weiterverbreitet.
/// - `ValidationMode::Strict`: jede Nachricht muss einen gueltigen Absender
///   mit Signatur tragen; unsignierte oder imitierte Nachrichten scheitern
///   auf Protokollebene.
/// - Peer-Scoring (Punkt 4.3): begrenzt, was eine Verbindung dem Angreifer
///   nuetzt, nachdem `connection_limits` begrenzt hat, wie viele er bekommt.
///   Begruendung der Werte in `crate::scoring`.
fn baue_gossip(
    identity: &NodeIdentity,
    protokoll: Option<&'static str>,
    warteschlange: usize,
) -> Result<gossipsub::Behaviour, Box<dyn std::error::Error + Send + Sync>> {
    let mut bauplan = gossipsub::ConfigBuilder::default();
    bauplan
        .max_transmit_size(MAX_GOSSIP_MESSAGE_BYTES)
        .validate_messages()
        .validation_mode(gossipsub::ValidationMode::Strict)
        .connection_handler_queue_len(warteschlange.max(1));
    if let Some(name) = protokoll {
        bauplan.protocol_id(name, gossipsub::Version::V1_1);
    }
    let gossip_config = bauplan.build().map_err(|e| format!("Gossipsub-Konfiguration fehlgeschlagen: {}", e))?;
    let mut gossip = gossipsub::Behaviour::new(gossipsub::MessageAuthenticity::Signed(identity.keypair().clone()), gossip_config)
        .map_err(|e| format!("Gossipsub-Verhalten fehlgeschlagen: {}", e))?;
    gossip
        .with_peer_score(scoring::standard_parameter(), scoring::standard_schwellen())
        .map_err(|e| format!("Gossipsub-Peer-Scoring fehlgeschlagen: {}", e))?;
    Ok(gossip)
}

/// Baut den Swarm aus Identität und Konfiguration.
///
/// Führt kein `listen_on` aus — das entscheidet der Aufruufer (Tests
/// binden ephemere Ports, Produktiv-Nodes die konfigurierte Adresse).
pub fn build_swarm(
    identity: &NodeIdentity,
    config: &NetConfig,
) -> Result<Swarm<MylBehaviour>, Box<dyn std::error::Error + Send + Sync>> {
    let gossipsub = baue_gossip(identity, None, config.gossip_warteschlange)?;
    let eilweg = baue_gossip(identity, Some(EILWEG_PROTOKOLL), EILWEG_WARTESCHLANGE)?;

    // Kademlia unter eigenem Protokoll-Namen (Protokoll-Isolation,
    // kein Mitsprechen in fremden Kademlia-Netzen auf demselben Port).
    let kad_config = kad::Config::new(StreamProtocol::new(KAD_PROTOCOL));
    let mut kad = kad::Behaviour::with_config(
        identity.peer_id(),
        kad::store::MemoryStore::new(identity.peer_id()),
        kad_config,
    );
    // ⚑ **Fest als Server** (Fund 587, 2026-10-22). Ohne Angabe schaltet
    //   Kademlia erst in den Servermodus, wenn eine äußere Adresse bestätigt
    //   ist; bis dahin beantwortet ein Knoten keine Suche und sagt das
    //   Protokoll nicht an. In einem Netz, dessen Knoten zu Beginn alle
    //   ohne bestätigte Adresse sind (Rückschleife, NAT), fand so niemand
    //   jemanden außer seiner Bootstrap-Gegenstelle.
    kad.set_mode(Some(kad::Mode::Server));

    let identify = identify::Behaviour::new(
        identify::Config::new(PROTOCOL_VERSION.to_string(), identity.keypair().public())
            .with_agent_version(AGENT_VERSION.to_string())
            // 📌 **Kein eigener Adressspeicher** (Fund 594, 2026-10-22).
            //    Identify hielt sonst die zuletzt gemeldeten Adressen von
            //    hundert Gegenstellen ungefiltert und bot sie beim Waehlen
            //    an, die Rueckschleife des anderen eingeschlossen. Adressen
            //    kommen damit nur aus Kademlia, und dort gefiltert
            //    (`discovery::fuer_das_adressbuch`): eine Quelle statt zwei.
            .with_cache_size(0),
    );

    let ping = ping::Behaviour::new(ping::Config::new().with_interval(config.ping_interval));

    let grenzen = connection_limits::Behaviour::new(config.grenzen.clone());
    let adressvielfalt =
        Adressvielfalt::mit_grenze(config.adressbereich_grenze).mit_as_zuordnung(config.as_zuordnung.clone());
    let peer_id = identity.peer_id();
    let dient_als_relais = config.nat.dient_als_relais;
    let lokal = if config.lokale_suche { Some(mdns::tokio::Behaviour::new(mdns::Config::default(), peer_id)?) } else { None };

    let swarm = SwarmBuilder::with_existing_identity(identity.keypair().clone())
        .with_tokio()
        .with_quic()
        // ⚑ **TCP mit Ausweichport** (Fund 591): aufgerüstet wie mit
        //   `with_tcp`, aber eine Wahl vom Horchport, deren Adressenpaar
        //   belegt ist, wird von einem neuen Port wiederholt.
        .with_other_transport(|schluessel| -> Result<_, Box<dyn std::error::Error + Send + Sync>> {
            use libp2p::core::muxing::StreamMuxerBox;
            use libp2p::core::Transport as _;
            Ok(crate::portwahl::MitAusweichport(tcp::tokio::Transport::new(tcp::Config::default()))
                .upgrade(libp2p::core::upgrade::Version::V1Lazy)
                .authenticate(noise::Config::new(schluessel)?)
                .multiplex(yamux::Config::default())
                .map(|(p, c), _| (p, StreamMuxerBox::new(c))))
        })?
        // ⚑ **Namen statt Adressen** (2026-11-18): `/dns4/…` und `/dns6/…`
        //   werden ueber die Einstellungen des Systems aufgeloest. Die
        //   Einstiegsliste eines Netzes nennt Namen, damit ein Umzug kein
        //   Release braucht. Ein falscher DNS-Eintrag schiebt keinen fremden
        //   Knoten unter: Die Adresse traegt die Peer-ID, und der
        //   Noise-Handshake prueft sie; er verhindert hoechstens die
        //   Verbindung. 📌 Bis hierher fehlte das Merkmal `dns`, und eine
        //   Adresse mit Namen wurde gelesen, aber nie gewaehlt.
        .with_dns()?
        // Der Relais-Client kommt aus dem Builder, weil er einen eigenen
        // Transport mitbringt: Über ihn laufen die vermittelten
        // Verbindungen.
        .with_relay_client(noise::Config::new, yamux::Config::default)?
        .with_behaviour(|_key, relay_client| {
            Ok(MylBehaviour {
                sperrliste: allow_block_list::Behaviour::default(),
                grenzen,
                adressvielfalt,
                gossipsub,
                eilweg,
                kad,
                identify,
                ping,
                relay_client,
                dcutr: dcutr::Behaviour::new(peer_id),
                autonat_client: autonat::v2::client::Behaviour::default(),
                relay_server: Toggle::from(
                    dient_als_relais.then(|| relay::Behaviour::new(peer_id, relay::Config::default())),
                ),
                autonat_server: Toggle::from(
                    dient_als_relais.then(autonat::v2::server::Behaviour::default),
                ),
                anfrage: crate::anfrage::baue_anfragekanal(),
                mdns: Toggle::from(lokal),
            })
        })?
        .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(60)))
        .build();

    Ok(swarm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swarm_uebernimmt_die_node_identitaet() {
        let identity = NodeIdentity::generate();
        let config = NetConfig::default();
        let swarm = build_swarm(&identity, &config).expect("Swarm-Aufbau");
        assert_eq!(swarm.local_peer_id(), &identity.peer_id());
    }

    #[test]
    fn zwei_nodes_haben_unterschiedliche_identitaeten() {
        let a = NodeIdentity::generate();
        let b = NodeIdentity::generate();
        assert_ne!(a.peer_id(), b.peer_id());
        let config = NetConfig::default();
        let swarm_a = build_swarm(&a, &config).expect("Swarm A");
        let swarm_b = build_swarm(&b, &config).expect("Swarm B");
        assert_ne!(swarm_a.local_peer_id(), swarm_b.local_peer_id());
    }
}
