//! Netz-Konfiguration — die am 2026-08-13 entschiedenen Parameter.
//!
//! Die Latenz-Parameter sind bewusst Konstanten mit Dokumentation: Sie
//! werden später Parameter der Governance-Registry (GOVERNANCE Punkt 1.1)
//! und dann ohne Code-Änderung anpassbar. Alle Zeitwerte in
//! Ganzzahl-Millisekunden, die EMA-Glättung als Festkomma-Bruch — keine
//! Gleitkomma-Arithmetik (Projekt-Konvention, Konsensnähe).

use std::time::Duration;

use libp2p::connection_limits::ConnectionLimits;

use crate::limits::{standard_grenzen, MAX_JE_ADRESSBEREICH};
use crate::nat::NatKonfig;

/// Ping-Intervall je aktivem Peer (Design-Entscheidung 2026-08-13: 15 s).
pub const PING_INTERVAL: Duration = Duration::from_secs(15);

/// Intervall für signierte Latenz-Atteste ins Gossip
/// (Design-Entscheidung 2026-08-13: 5 Minuten).
pub const LATENCY_ATTEST_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// EMA-Glättung des RTT als Festkomma-Bruch α = 1/4 (= 0,25).
/// Update-Regel in Ganzzahlen:
/// `ema = ema + (sample - ema) * EMA_ALPHA_NUM / EMA_ALPHA_DEN`.
pub const EMA_ALPHA_NUM: u64 = 1;
/// Nenner des EMA-Glättungsfaktors (α = `EMA_ALPHA_NUM / EMA_ALPHA_DEN`).
pub const EMA_ALPHA_DEN: u64 = 4;

/// Protokoll-Version des Identify-Protokolls (Teil des Handshakes;
/// ändert sich bei Wire-Format-Änderungen).
pub const PROTOCOL_VERSION: &str = "myelith/0.1";

/// Agent-String des Identify-Protokolls (Anzeige/Diagnose, kein
/// Konsens-Feld).
pub const AGENT_VERSION: &str = "myl-net/0.6.0";

/// Maximale Größe einer Gossip-Nachricht in Bytes (Schutz gegen
/// Gossip-Spam; die Validierung in Punkt 1.4 prüft zusätzlich
/// Signaturen und Größenlimits je Topic). 4 MiB lassen Luft für
/// Blöcke und PoI-Bündel, begrenzen aber Missbrauch.
pub const MAX_GOSSIP_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

/// ⚑ **So viele Nachrichten haelt Gossipsub je Verbindung hoechstens zum
/// Senden bereit** (`connection_handler_queue_len`; Vorgabe von libp2p
/// 5 000, hier 500 seit dem 2026-12-08). Die Grenze zaehlt Nachrichten, nicht
/// Bytes, und jede Warteschlange haelt eine eigene Kopie. Eine Gegenstelle,
/// die langsam liest, ob ueberlastet oder mit Absicht, bindet so je Verbindung
/// bis zu so viele weitergeleitete Nachrichten; bei Transaktionen von rund
/// 7,4 KB und Bloecken bis 1 MB mit 5 000 Hunderte MB.
///
/// 📌 Podlauf `lang-d5c` (jeder zweite Miner mit 500): Gossipsub meldete an
/// allen Knoten volle Warteschlangen, auch mit 5 000. Nach drei Laststufen
/// hielten die Knoten mit 500 im Mittel 404 MB, die mit 5 000 730 MB (bis
/// 1 009 MB); in `lang-d5` und `lang-d5b` beendete der OOM-Killer Knoten bei
/// 1,2 bis 1,4 GB. Was eine volle Warteschlange verwirft, erreicht die
/// Gegenstelle ohnehin nicht rechtzeitig: Weitergeleitetes verfaellt nach
/// 1 s, Eigenes nach 5 s.
pub const GOSSIP_WARTESCHLANGE: usize = 500;

/// ⚑ **Der Eilweg: eine zweite Gossipsub-Instanz fuer Bloecke und
/// Konsensrunden** (NETWORKING 4.1, 2026-12-08), unter diesem Protokollnamen.
///
/// In Gossipsub teilen sich Veroeffentlichen und Weiterreichen je Verbindung
/// eine Warteschlange ohne Vorrang. Unter Transaktionslast warteten Bloecke
/// hinter Hunderten Transaktionen, und Weitergereichtes verfaellt dort nach
/// 1 s; im Podlauf `lang-u1` lief daraus bei 40 Transaktionen je Sekunde
/// eine Gabel ueber 120 Bloecke. Eine eigene Instanz hat je Verbindung eine
/// eigene Warteschlange und einen eigenen Strom; der Multiplexer verteilt
/// die Leitung zwischen beiden Stroemen, ein Block wartet also hoechstens auf
/// Bloecke und Stimmen.
///
/// ⚠️ Ein eigener Protokollname geht in libp2p-gossipsub 0.50.1 nur mit der
/// Fassung 1.1; IDONTWANT (1.2) fehlt auf dem Eilweg. Die Transaktionen
/// behalten es auf dem gewoehnlichen Weg.
pub const EILWEG_PROTOKOLL: &str = "/myelith/eilweg/1.1.0";

/// ⚑ **So viele Nachrichten haelt der Eilweg je Verbindung hoechstens zum
/// Senden bereit.** Bei einem Slot von 600 ms sind das ueber 30 s an Bloecken,
/// samt den Stimmen der Pruefpunkte; Weitergereichtes verfaellt nach 1 s,
/// Eigenes nach 5 s. Mehr Platz hielte nur Kopien, die zu spaet kaemen, bis
/// zu [`crate::validation::MAX_BLOCKS_BYTES`] je Stueck.
pub const EILWEG_WARTESCHLANGE: usize = 64;

/// Netz-Konfiguration eines Nodes.
#[derive(Debug, Clone)]
pub struct NetConfig {
    /// Listen-Adresse (Multiaddr-Format, z. B. `/ip4/0.0.0.0/tcp/4150`).
    pub listen_addr: String,
    /// Bootstrap-Peers (Multiaddr mit `p2p/…`-Anteil) für den Einstieg
    /// ins Netz (Punkt 1.2).
    pub bootstrap_peers: Vec<String>,
    /// Ping-Intervall (Standard: [`PING_INTERVAL`]).
    pub ping_interval: Duration,
    /// Attest-Intervall (Standard: [`LATENCY_ATTEST_INTERVAL`]).
    pub latency_attest_interval: Duration,
    /// Verbindungsgrenzen gegen Eclipse-Fluten (Fund 53). Standard:
    /// [`crate::limits::standard_grenzen`]. Die Herleitung der Zahlen
    /// steht im Kopf von [`crate::limits`].
    pub grenzen: ConnectionLimits,
    /// Eingehende Verbindungen je Adressbereich, IPv4 /24 und IPv6 /64
    /// (Standard: [`crate::limits::MAX_JE_ADRESSBEREICH`]). Tests, die
    /// den Mechanismus statt der Zahl prüfen, setzen hier eine kleine
    /// Grenze.
    pub adressbereich_grenze: usize,
    /// NAT-Überwindung: ob der Knoten als Relais dient und über welche
    /// Relais er erreichbar sein will (Vorgabe: keines von beidem, ein
    /// Knoten mit öffentlicher Adresse braucht nichts davon).
    pub nat: NatKonfig,
    /// ⚑ **Suche im lokalen Netz** (mDNS, seit dem 2026-10-22): Knoten im
    /// selben Heim- oder Firmennetz finden einander ohne jede Angabe.
    /// Vorgabe aus, denn Proben auf derselben Maschine faenden sich sonst
    /// gegenseitig und verfaelschten ihre Zaehlungen; ein echtes Netz
    /// schaltet sie ein.
    pub lokale_suche: bool,
    /// ⚑ **Die AS-Zuordnung des Betreibers** (Audit A9, seit dem
    /// 2026-11-19): Ausgehende Verbindungen zählen je AS statt je /16
    /// ([`crate::netzgruppe`]). Vorgabe keine.
    pub as_zuordnung: Option<std::sync::Arc<crate::netzgruppe::AsZuordnung>>,
    /// Wie viele Nachrichten Gossipsub je Verbindung zum Senden bereithaelt
    /// (Standard: [`GOSSIP_WARTESCHLANGE`]).
    pub gossip_warteschlange: usize,
}

impl Default for NetConfig {
    fn default() -> Self {
        Self {
            listen_addr: "/ip4/0.0.0.0/tcp/4150".to_string(),
            bootstrap_peers: Vec::new(),
            ping_interval: PING_INTERVAL,
            latency_attest_interval: LATENCY_ATTEST_INTERVAL,
            grenzen: standard_grenzen(),
            adressbereich_grenze: MAX_JE_ADRESSBEREICH,
            nat: NatKonfig::default(),
            lokale_suche: false,
            as_zuordnung: None,
            gossip_warteschlange: GOSSIP_WARTESCHLANGE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ema_festkomma_ist_viertel() {
        // α = 1/4: ein Sample von 1000 ms zieht einen EMA von 0 auf 250 ms.
        let ema: u64 = 0;
        let sample: u64 = 1000;
        let updated = ema + (sample - ema) * EMA_ALPHA_NUM / EMA_ALPHA_DEN;
        assert_eq!(updated, 250);
    }

    #[test]
    fn standardwerte_sind_die_entschiedenen() {
        let cfg = NetConfig::default();
        assert_eq!(cfg.ping_interval, Duration::from_secs(15));
        assert_eq!(cfg.latency_attest_interval, Duration::from_secs(300));
        assert!(cfg.bootstrap_peers.is_empty());
        assert_eq!(cfg.adressbereich_grenze, MAX_JE_ADRESSBEREICH);
    }

    #[test]
    fn die_vorgabe_bringt_verbindungsgrenzen_mit() {
        // Ein Knoten mit Vorgabe-Konfiguration muss gegen Fund 53
        // geschützt sein, ohne dass jemand daran denken muss. Wäre das
        // Feld leer, hinge der Schutz daran, dass die Verdrahtung ihn
        // setzt, und genau solche Nähte reißen.
        let cfg = NetConfig::default();
        let text = format!("{:?}", cfg.grenzen);
        assert!(
            text.contains(&crate::limits::MAX_EINGEHEND.to_string()),
            "Vorgabe-Grenzen ohne eingehendes Limit: {text}"
        );
    }
}
