//! **Die Relaisleitung**: zwischen einem Knoten und einem Koordinator auf
//! derselben Maschine (2026-10-26).
//!
//! # ⚑ Warum eine eigene Leitung
//!
//! Ein Pod rechnet über die Shards seiner Mitglieder, und jedes Mitglied
//! ist ein eigener Knoten. Der Koordinator, der die Pipeline fährt, braucht
//! deshalb den Weg über die Knoten: Er fragt seinen Knoten, der Knoten
//! reicht über das Netz an den Knoten des Mitglieds, und der an seinen
//! Shard. **Der Knoten rechnet dabei nichts**: Er kennt die Kette und das
//! Netz, die Rechenlaufzeit bleibt im Koordinator und in den Shards.
//!
//! # ⚑ Was über die Leitung geht
//!
//! - [`Relaisfrage::Podbild`]: die Pods der laufenden Epoche aus der Kette,
//!   je Mitglied Netzadresse und Ebenenbereich in Shardreihenfolge.
//! - [`Relaisfrage::Shard`]: eine Shardanfrage in Borsh an ein Mitglied;
//!   zurück kommt die Antwort des Shards, unverändert.
//!
//! Rahmen mit Ausweis wie die Ortsleitung
//! ([`crate::zeitprobe::rahmen_senden_mit_ausweis`]); der Ausweis liegt beim
//! Knoten in einer Datei mit Rechten `0600`, 64 Hexzeichen.

use borsh::{BorshDeserialize, BorshSerialize};

use crate::latency_attest::PeerIdBytes;

/// Die Größengrenze einer Nachricht auf der Leitung: dieselbe wie zwischen
/// zwei Knoten, denn jede Shardanfrage geht danach über das Netz.
pub const MAX_RELAIS_BYTES: usize = crate::protocol::MAX_ANFRAGE_BYTES;

/// Was ein Koordinator seinen Knoten fragt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Relaisfrage {
    /// Welche Pods hat die laufende Epoche?
    Podbild,
    /// Reiche diese Shardanfrage an das Mitglied mit dieser Netzadresse.
    Shard {
        /// Die Netzadresse des Mitglieds, wie in seiner Anmeldung.
        an: PeerIdBytes,
        /// Die Shardanfrage in Borsh.
        anfrage: Vec<u8>,
    },
    /// ⚑ **Reiche dieses unterschriebene PoI-Bündel ein** (Borsh eines
    /// `PoIBundle`). Einreichen darf nur der Koordinator des Pods laut Kette,
    /// also die erste Position; der Knoten gibt das Bündel an deren Knoten,
    /// wenn er es nicht selbst ist. Angehängt.
    BuendelEinreichen {
        /// Das Bündel in Borsh.
        buendel: Vec<u8>,
    },
    /// ⚑ **Was die Kette über ein Konto weiß, und womit man für sie
    /// unterschreibt** (2026-10-26): Nonce, Guthaben, Netzwert, dazu das
    /// Konto des Knotens selbst (der Betreiber einer Tür). Für ein Wallet,
    /// das eine Transaktion bauen will. Angehängt.
    Konto {
        /// Welches Konto.
        adresse: crate::ids::Address,
    },
    /// Eine unterschriebene Kettentransaktion (Borsh); der Knoten prüft
    /// Unterschrift und Netz und verbreitet sie. Angehängt.
    Transaktion {
        /// Die Transaktion in Borsh.
        tx: Vec<u8>,
    },
    /// ⚑ **Lege bei diesem Mitglied die Spuren eines Bündels ab** (Stufe 2,
    /// 2026-10-28): damit es auf eine Spuranfrage antworten kann, nachdem
    /// sein Shard mit der Epoche endete. Angehängt.
    SpurenAblegen {
        /// Die Netzadresse des Mitglieds.
        an: PeerIdBytes,
        /// Die Ablage.
        ablage: crate::Spurablage,
    },
    /// ⚑ **Lass dieses Reservemitglied eine Position übernehmen**
    /// (Whitepaper 6.8, 2026-10-28). Angehängt.
    Uebernahme {
        /// Die Netzadresse des Reservemitglieds.
        an: PeerIdBytes,
        /// Die Epoche.
        epoche: u64,
        /// Der Pod (Index).
        pod: u32,
        /// Die Position.
        position: u32,
    },
    /// ⚑ **Ein Differenzbeweis zweier Zwillinge** (2026-10-29), vom
    /// Ortsdienst, der beide rechnete: Der Knoten reicht ihn an die
    /// Koordinatoren beider Pods, und jeder meldet ihn mit seinem Schlüssel.
    /// Angehängt.
    DifferenzMelden {
        /// Die Epoche der Bündel.
        epoche: u64,
        /// Pod `a` und `b` des Beweises.
        pod_a: crate::ids::PodId,
        pod_b: crate::ids::PodId,
        /// Der Beweis (in einer `Box`: Er ist viel grösser als die übrigen
        /// Fragen; die Kodierung ist dieselbe).
        beweis: Box<crate::core_types::Differenzbeweis>,
    },
    /// ⚑ **Viele Transaktionen auf einmal** (2026-10-29), höchstens
    /// [`TRANSAKTIONEN_JE_FRAGE`]: Der Knoten prüft die Unterschriften als
    /// Stapel (rund 90 statt 470 µs je Stück) und verbreitet, was gilt. Wie
    /// ein Gateway viele Nutzer bündelt; einzeln war die Leitung selbst der
    /// Engpass (eine Verbindung und eine Einzelprüfung je Transaktion).
    /// Die Antwort nennt `angenommen <a> von <n>`. Angehängt.
    Transaktionen {
        /// Je Transaktion ihr Borsh.
        txs: Vec<Vec<u8>>,
    },
    /// ⚑ **Ein Stück einer Spurablage für dieses Mitglied** (T6,
    /// 2026-11-05): Die Ablage einer Epoche wächst mit ihren Segmenten und
    /// passte ab einigen Tausend nicht mehr in eine Nachricht; dann wurde sie
    /// gar nicht abgelegt, und niemand lieferte den Verlauf. Grösse und
    /// Abdruck (SHA-256) der ganzen Ablage in Borsh, die Bytes ab `ab`,
    /// höchstens [`ABLAGE_STUECK_BYTES`]. Angehängt.
    SpurenAblegenTeil {
        /// Die Netzadresse des Mitglieds.
        an: PeerIdBytes,
        /// Die Grösse der ganzen Ablage in Bytes.
        gesamt: u32,
        /// Ihr Abdruck.
        abdruck: crate::Hash,
        /// Ab welchem Byte.
        ab: u32,
        /// Die Bytes.
        daten: Vec<u8>,
    },
    /// ⚑ **Wie steht diese Sitzung, und was kostet ein Credit** (Fund 707,
    /// 2026-11-16): Budget und Verbrauch des Kontrakts, die Credits des
    /// Inhabers und der Preis der laufenden Epoche. Damit kauft ein Klient
    /// innerhalb des Sitzungsbudgets nach, statt mitten im Auftrag ohne
    /// Deckung zu stehen. Angehängt; [`Kontostand`] bleibt, wie er war,
    /// und wer ihn liest, liest ihn weiter.
    Sitzung {
        /// Welche Sitzung.
        id: crate::ids::SitzungId,
    },
    /// ⚑ **Getrennte Kenntnis** (2026-12-05, Abwägung Gatewayort): Reiche
    /// diese Frage an das Gateway mit dieser Adresse (Netzadresse aus seiner
    /// Anmeldung auf der Kette). Versiegelt und bezahlt hat der Klient; der
    /// Knoten reicht nur weiter. Angehängt.
    Gateway {
        gateway: crate::ids::Address,
        frage: Gatewayfrage,
    },
}

/// Was ein Klient über seinen Knoten ein Gateway fragt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Gatewayfrage {
    /// Die Ankündigung dieses Einstiegs (die Punkte seines Shards).
    Ankuendigung { einstieg: crate::ids::MinerId },
    /// Eine Anfrage beginnen.
    Beginnen(Box<crate::freigabe::Getrenntauftrag>),
    /// Das gelesene Stück zahlen.
    Zahlen { anfrage: u64, index: u64, glied: crate::hash::Hash },
    /// ⚑ **Nachholen**, nach [`Gatewayantwort::Laeuft`] oder einer Anfrage,
    /// die im Netz verloren ging: Das Gateway gibt das liegende Stück oder
    /// fragt den Pod erneut (Fund 734, 735). Angehängt.
    Abholen { anfrage: u64 },
}

/// So beginnt die Absage des Knotens, wenn das Gateway im Netz nicht
/// antwortete. Der Klient holt dann nach, statt aufzugeben (Fund 737).
pub const GATEWAY_NICHT_ERREICHT: &str = "Gateway nicht erreicht";

/// Was das Gateway antwortet.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Gatewayantwort {
    /// Die Ankündigung (Borsh einer `Epochenankuendigung`) und der
    /// Pipeline-Stand des Shards.
    Ankuendigung { ankuendigung: Vec<u8>, pipeline: crate::hash::Hash, pod: crate::ids::PodId },
    /// Ein Stück der Antwort.
    Stueck(crate::freigabe::Stueckmeldung),
    /// Die letzte Zahlung ist angenommen.
    Bezahlt { anfrage: u64 },
    /// Abgelehnt (ohne Grund).
    Abgelehnt,
    /// Nichts da.
    Nichts,
    /// ⚑ **Der Pod rechnet noch**: nach [`crate::freigabe::HALTEN_HOECHSTENS`]
    /// ohne Stück; der Nutzer holt mit [`Gatewayfrage::Abholen`] nach.
    /// Angehängt.
    Laeuft { anfrage: u64 },
    /// ⚑ **Der Einstieg sagt ab** (GATEWAY G.1, 2026-12-08): „kein Einstieg in
    /// Epoche e“, unterschrieben vom Miner (Borsh einer
    /// `myl_siegel::absage::Einstiegsabsage`). Der Nutzer prüft sie und zieht
    /// weiter, ohne das Gateway zu belasten. Angehängt.
    Abgesagt { absage: Vec<u8> },
}

/// So gross ist ein Stück einer Spurablage höchstens, unter der Grenze
/// einer Nachricht mit Platz für den Rahmen.
pub const ABLAGE_STUECK_BYTES: usize = 3 * 1024 * 1024;

/// Höchstens so viele Transaktionen trägt [`Relaisfrage::Transaktionen`].
pub const TRANSAKTIONEN_JE_FRAGE: usize = 512;

/// Was der Knoten darauf antwortet.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Relaisantwort {
    /// Die Pods der laufenden Epoche.
    Podbild(Podbild),
    /// Die Antwort des Shards in Borsh.
    Shard(Vec<u8>),
    /// Nicht weitergereicht oder keine Antwort; der Grund.
    Fehler(String),
    /// Erledigt, mit einer Zeile, was geschah. Angehängt.
    Erledigt(String),
    /// Die Antwort auf [`Relaisfrage::Konto`]. Angehängt.
    Konto(Kontostand),
    /// Die Antwort auf [`Relaisfrage::Sitzung`]. Angehängt.
    Sitzung(Sitzungsstand),
    /// Die Antwort auf [`Relaisfrage::Gateway`]. Angehängt.
    Gateway(Gatewayantwort),
}

/// Eine Sitzung, wie der Knoten sie in der Kette sieht, samt dem, was ein
/// Nachkauf wissen muss (Fund 707).
///
/// ⚑ **Zwei Zahlen für die Credits.** `credits` gilt jetzt; `credits_haltbar`
/// gilt auch noch nach dem nächsten Epochenwechsel. Eine Runde, die über
/// den Wechsel rechnet, wird erst danach abgebucht: Was dann verfallen ist,
/// deckt sie nicht. Wie nah der Wechsel ist, sagen `bloecke_bis_wechsel` und
/// `slot_ms`.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Sitzungsstand {
    /// Die Höhe, auf der geantwortet wurde.
    pub hoehe: u64,
    /// Die laufende Epoche.
    pub epoche: u64,
    /// So viele Blöcke bis zum nächsten Epochenwechsel, mindestens einer.
    pub bloecke_bis_wechsel: u64,
    /// Die Slotzeit dieses Netzes in Millisekunden.
    pub slot_ms: u64,
    /// Kleinstbeträge je Credit in der laufenden Epoche.
    pub credit_preis: u64,
    /// Der Inhaber des Kontrakts; von seinem Konto wird abgebucht.
    pub inhaber: crate::ids::Address,
    /// Seine Credits, die jetzt gelten ...
    pub credits: u64,
    /// ... und die davon, die auch die nächste Epoche noch gelten.
    pub credits_haltbar: u64,
    /// Sein Guthaben in Kleinstbeträgen.
    pub guthaben: u64,
    /// Budget des Kontrakts in Credits ...
    pub budget: u64,
    /// ... sein Einzellimit ...
    pub einzellimit: u64,
    /// ... und was die Kette davon schon abgebucht hat.
    pub verbraucht: u64,
    /// Die höchste abgerechnete Nummer.
    pub hoechste_abrechnung: u64,
    /// Die letzte Epoche, in der die Sitzung gilt.
    pub gueltig_bis: u64,
    /// Vom Inhaber widerrufen.
    pub widerrufen: bool,
    /// 📌 **Fund 742 (2026-12-06): das Gateway des Kanals**, falls auf dieser
    /// Sitzung einer eröffnet ist. Daran sieht der Klient, dass sein Kanal in
    /// der Kette steht; die gestiegene Nonce sagte nur, dass eine Transaktion
    /// ankam, und ein Gateway, das den Kanal nicht kannte, lehnte den Beginn
    /// ab (`KanalUnbekannt`).
    pub kanal_gateway: Option<crate::ids::Address>,
}

/// Ein Konto, wie der Knoten es sieht, und was eine Unterschrift braucht.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Kontostand {
    /// Die Höhe, auf der geantwortet wurde.
    pub hoehe: u64,
    /// Die laufende Epoche.
    pub epoche: u64,
    pub guthaben: u64,
    /// Die nächste Nonce: die im Zustand.
    pub nonce: u64,
    /// Inferenz-Credits des Kontos.
    pub credits: u64,
    /// Der Netzwert, gegen den Transaktionen unterschrieben werden.
    pub netzwert: crate::hash::Hash,
    /// Das Konto dieses Knotens (Empfänger, wenn er eine Tür betreibt).
    pub betreiber: crate::ids::Address,
    /// ⚑ **Gebühren** (2026-10-27): der Grundpreis des nächsten Blocks je
    /// Gebühreneinheit, in Tausendsteln eines Kleinstbetrags (seit dem
    /// 2026-12-08; Gebühr = Preis mal Einheiten durch 1 000, aufgerundet) ...
    pub grundpreis_milli: u64,
    /// ... ob das Konto schon im Zustand steht (an ein neues zahlt der
    /// Absender den Aufschlag) ...
    pub bekannt: bool,
    /// ... und wie hoch der Aufschlag in diesem Netz ist.
    pub aufschlag_konto: u64,
    /// ⚑ **Ob das Konto seine Schlüssel schon im Zustand trägt**
    /// (CONSENSUS 9.4, 2026-12-08). Dann unterschreibt das Wallet ohne
    /// Schlüssel im Zeugen (2 640 Byte weniger), sonst voll.
    pub schluessel_im_konto: bool,
    /// ⚑ **Was ein neuer Kanal bei diesem Konto als Gateway noch belegen
    /// darf**, in Credits (2026-12-09, F14): Deckung (Einsatz durch
    /// Credit-Preis) weniger offene Kanäle; null für ein Konto, das kein
    /// Gateway ist. Damit nennt der Klient den Grund, bevor er sendet.
    /// Angehängt.
    pub deckung_frei: u64,
}

/// Die Pods einer Epoche, wie die Kette sie zuteilt.
#[derive(Debug, Clone, PartialEq, Eq, Default, BorshSerialize, BorshDeserialize)]
pub struct Podbild {
    /// Die Epoche.
    pub epoche: u64,
    /// Die Höhe, auf der der Knoten geantwortet hat.
    pub hoehe: u64,
    /// Wie viele Blöcke eine Epoche hat, aus der Kette des Knotens.
    pub bloecke_je_epoche: u64,
    /// Die Pods, nach Index.
    pub pods: Vec<Podeintrag>,
}

/// Ein Pod der Epoche.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Podeintrag {
    /// Sein Index in der Zuteilung.
    pub pod_index: u32,
    /// Seine Kennung (`pod_kennung(epoche, pod_index)`).
    pub kennung: crate::ids::PodId,
    /// Die rechnenden Mitglieder in Shardreihenfolge.
    pub mitglieder: Vec<Podmitglied>,
    /// ⚑ **Sein Zwilling** (Stufe 1, 2026-10-28): der Index des Pods, der
    /// dieselben Segmente rechnet, aus denselben Paaren, nach denen die
    /// Kette vergütet. `None`: ohne Zwilling (allein oder in Bereitschaft).
    /// Angehängt.
    pub zwilling: Option<u32>,
    /// ⚑ **Die Reserve des Pods** (Whitepaper 6.8, 2026-10-28): wer eine
    /// ausgefallene Position übernehmen darf, in der Folge der Kette. Die
    /// Ebenen `von..bis` sind hier null; sie folgen aus der übernommenen
    /// Position. Angehängt.
    pub reserve: Vec<Podmitglied>,
}

/// Ein rechnendes Mitglied.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Podmitglied {
    /// Seine Kennung als Miner.
    pub miner: crate::ids::MinerId,
    /// Seine Netzadresse.
    pub netzadresse: PeerIdBytes,
    /// Der Ebenenbereich, den die Kette ihm zuteilt, `von..bis`.
    pub von: u32,
    pub bis: u32,
    /// ⚑ **Sein Lebenszeichen** (Entscheidung vom 2026-12-07, S5): die Höhe
    /// des jüngsten Prüfpunkts, für den der antwortende Knoten eine geprüfte
    /// Stimme dieses Miners hat, aus Zertifikaten oder aus dem Netz; null,
    /// wenn keine. Keine neue Datenlast: Gestimmt wird ohnehin. Angehängt.
    pub stimme: u64,
}

/// ⚑ **So lange gilt eine Stimme als frisch**: 150 Blöcke, drei Abstände
/// der Prüfpunkte (50 Blöcke seit CONSENSUS 0.102.0). Ein Miner, der zwei
/// Prüfpunkte hintereinander nicht gestimmt hat, gilt als still.
pub const STIMME_FRISCH_BLOECKE: u64 = 150;

impl Podmitglied {
    /// ⚑ Ob er laut dem antwortenden Knoten lebt: eine Stimme, höchstens
    /// [`STIMME_FRISCH_BLOECKE`] unter `hoehe`.
    pub fn lebt(&self, hoehe: u64) -> bool {
        self.stimme > 0 && self.stimme.saturating_add(STIMME_FRISCH_BLOECKE) >= hoehe
    }
}

/// ⚑ **Ein Pod für die Paarwahl** (Fund 746): Index, Kennung, Zwilling.
/// So legt die Kette die Pods der vorigen Epoche ab, und so wählt jeder
/// dasselbe Paar wie der Ortsdienst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Paarglied {
    /// Sein Index in der Zuteilung.
    pub pod_index: u32,
    /// Seine Kennung.
    pub kennung: crate::ids::PodId,
    /// Der Index seines Zwillings, falls er einen hat.
    pub zwilling: Option<u32>,
}

/// ⚑ **Das Paar, das eine Sitzung rechnet** (Whitepaper 6.4, Stufe 1 je
/// Sitzung; gemeinsam seit Fund 746): gelost aus allen Kennungen der Epoche
/// und der Sitzungsnummer, unter den Paaren nach Index. Ohne Paar der erste
/// Pod allein. Der erste Pod des Paars ist der **kanonische**: Nur für ihn
/// nimmt die Kette eine Zahlung dieser Sitzung an.
///
/// Rein und deterministisch: Ortsdienst, Gateway, Kette und jedes Mitglied
/// kommen auf dasselbe Paar.
pub fn paar_zulosen(pods: &[Paarglied], sitzung: u64) -> Option<(Paarglied, Option<Paarglied>)> {
    let finden = |i: u32| pods.iter().find(|p| p.pod_index == i).copied();
    let mut paare: Vec<(Paarglied, Paarglied)> = pods
        .iter()
        .filter_map(|p| p.zwilling.filter(|&z| z > p.pod_index).and_then(finden).map(|z| (*p, z)))
        .collect();
    if paare.is_empty() {
        return pods.first().map(|p| (*p, None));
    }
    paare.sort_by_key(|(p, _)| p.pod_index);
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    sha2::Digest::update(&mut h, b"myelith-paarwahl-v1");
    for p in pods {
        sha2::Digest::update(&mut h, p.kennung.as_bytes());
    }
    sha2::Digest::update(&mut h, sitzung.to_le_bytes());
    let d = sha2::Digest::finalize(h);
    let zahl = u64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]);
    let (p, z) = paare[(zahl % paare.len() as u64) as usize];
    Some((p, Some(z)))
}

/// Der kanonische Pod einer Sitzung ([`paar_zulosen`]).
pub fn kanonischer_pod(pods: &[Paarglied], sitzung: u64) -> Option<crate::ids::PodId> {
    paar_zulosen(pods, sitzung).map(|(p, _)| p.kennung)
}

impl Podbild {
    /// Die Pods als Paarglieder, in derselben Folge.
    pub fn paarglieder(&self) -> Vec<Paarglied> {
        self.pods.iter().map(|p| Paarglied { pod_index: p.pod_index, kennung: p.kennung, zwilling: p.zwilling }).collect()
    }
}

impl Relaisfrage {
    pub fn als_bytes(&self) -> Option<Vec<u8>> {
        borsh::to_vec(self).ok()
    }

    /// Aus Bytes zurück; `None` bei allem, was nicht passt, auch bei
    /// Anhängseln.
    pub fn aus_bytes(daten: &[u8]) -> Option<Self> {
        let mut rest = daten;
        Self::deserialize(&mut rest).ok().filter(|_| rest.is_empty())
    }
}

impl Relaisantwort {
    pub fn als_bytes(&self) -> Option<Vec<u8>> {
        borsh::to_vec(self).ok()
    }

    pub fn aus_bytes(daten: &[u8]) -> Option<Self> {
        let mut rest = daten;
        Self::deserialize(&mut rest).ok().filter(|_| rest.is_empty())
    }
}

/// Liest einen Ausweis aus einer Datei: 64 Hexzeichen, Leerraum zählt nicht.
pub fn ausweis_lesen(pfad: &std::path::Path) -> std::io::Result<[u8; crate::zeitprobe::AUSWEIS_LEN]> {
    let text = std::fs::read_to_string(pfad)?;
    let hex = text.trim();
    let falsch = || std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{}: kein Ausweis", pfad.display()));
    if hex.len() != crate::zeitprobe::AUSWEIS_LEN * 2 {
        return Err(falsch());
    }
    let mut a = [0u8; crate::zeitprobe::AUSWEIS_LEN];
    for (i, b) in a.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2).ok_or_else(falsch)?, 16).map_err(|_| falsch())?;
    }
    Ok(a)
}

/// **Stellt eine Frage über die Leitung** und wartet auf die Antwort.
///
/// Blockierend, für einen Koordinator in seinem eigenen Faden.
pub fn fragen(
    adresse: std::net::SocketAddr,
    ausweis: &[u8; crate::zeitprobe::AUSWEIS_LEN],
    frage: &Relaisfrage,
    frist: std::time::Duration,
) -> Result<Relaisantwort, String> {
    let mut strom = std::net::TcpStream::connect_timeout(&adresse, frist)
        .map_err(|e| format!("Relais {adresse} nicht erreichbar: {e}"))?;
    strom.set_read_timeout(Some(frist)).map_err(|e| e.to_string())?;
    strom.set_write_timeout(Some(frist)).map_err(|e| e.to_string())?;
    let nutzlast = frage.als_bytes().ok_or("Frage nicht serialisierbar")?;
    crate::zeitprobe::rahmen_senden_mit_ausweis(&mut strom, ausweis, &nutzlast, MAX_RELAIS_BYTES)?;
    let roh = crate::zeitprobe::rahmen_empfangen(&mut strom, MAX_RELAIS_BYTES)?;
    Relaisantwort::aus_bytes(&roh).ok_or_else(|| "Relais antwortete unlesbar".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚑ **Frisch ist, wer innerhalb von drei Prüfpunkten gestimmt hat**
    /// (Entscheidung vom 2026-12-07); ohne Stimme lebt niemand.
    #[test]
    fn ein_mitglied_lebt_mit_frischer_stimme() {
        let m = |stimme: u64| Podmitglied { miner: crate::ids::MinerId::new([1; 32]), netzadresse: PeerIdBytes([2; 32]), von: 0, bis: 1, stimme };
        assert!(!m(0).lebt(0), "ohne Stimme");
        assert!(m(100).lebt(100 + STIMME_FRISCH_BLOECKE));
        assert!(!m(100).lebt(101 + STIMME_FRISCH_BLOECKE), "still");
        assert!(m(u64::MAX).lebt(u64::MAX), "kein Überlauf");
    }

    fn glied(i: u32, zwilling: Option<u32>) -> Paarglied {
        Paarglied { pod_index: i, kennung: crate::pod_kennung(4, i), zwilling }
    }

    /// ⚑ **Die Paarwahl** (Fund 746): nur Paare, solange es welche gibt,
    /// deterministisch, und der kanonische Pod ist das erste Glied; ohne
    /// Paar der erste Pod allein.
    #[test]
    fn paar_zulosen_waehlt_nur_paare_und_ist_kanonisch() {
        let pods = [glied(0, Some(1)), glied(1, Some(0)), glied(2, Some(3)), glied(3, Some(2)), glied(4, None)];
        let mut gesehen = std::collections::BTreeSet::new();
        for s in 0..200u64 {
            let (p, z) = paar_zulosen(&pods, s).expect("ein Paar");
            let z = z.expect("Zwilling");
            assert_eq!(p.zwilling, Some(z.pod_index));
            assert!(p.pod_index < z.pod_index && p.pod_index != 4, "Bereitschaft wird nicht gewählt");
            assert_eq!(paar_zulosen(&pods, s), Some((p, Some(z))), "deterministisch");
            assert_eq!(kanonischer_pod(&pods, s), Some(p.kennung));
            gesehen.insert(p.pod_index);
        }
        assert_eq!(gesehen.len(), 2, "beide Paare kommen dran");
        assert_eq!(paar_zulosen(&[glied(7, None)], 3).map(|(p, z)| (p.pod_index, z)), Some((7, None)));
        assert_eq!(paar_zulosen(&[], 3), None);
    }

    #[test]
    fn fragen_und_antworten_gehen_hin_und_zurueck() {
        let f = Relaisfrage::Shard { an: PeerIdBytes([7; 32]), anfrage: vec![1, 2, 3] };
        assert_eq!(Relaisfrage::aus_bytes(&f.als_bytes().unwrap()), Some(f));
        let bild = Podbild {
            epoche: 3,
            hoehe: 1800,
            bloecke_je_epoche: 600,
            pods: vec![Podeintrag {
                pod_index: 0,
                kennung: crate::miner::pod_kennung(3, 0),
                mitglieder: vec![Podmitglied { miner: crate::ids::MinerId::new([1; 32]), netzadresse: PeerIdBytes([2; 32]), von: 0, bis: 14, stimme: 50 }],
                zwilling: Some(1),
                reserve: Vec::new(),
            }],
        };
        let a = Relaisantwort::Podbild(bild);
        assert_eq!(Relaisantwort::aus_bytes(&a.als_bytes().unwrap()), Some(a));
        let s = Relaisantwort::Sitzung(Sitzungsstand {
            hoehe: 1801,
            epoche: 3,
            bloecke_bis_wechsel: 599,
            slot_ms: 6000,
            credit_preis: 67,
            inhaber: crate::ids::Address::new([4; 32]),
            credits: 900,
            credits_haltbar: 500,
            guthaben: 1_000_000,
            budget: 4000,
            einzellimit: 1000,
            verbraucht: 120,
            hoechste_abrechnung: 2,
            gueltig_bis: 9,
            widerrufen: false,
            kanal_gateway: Some(crate::ids::Address::new([5; 32])),
        });
        assert_eq!(Relaisantwort::aus_bytes(&s.als_bytes().unwrap()), Some(s));
        let mut mit_rest = Relaisfrage::Podbild.als_bytes().unwrap();
        mit_rest.push(0);
        assert_eq!(Relaisfrage::aus_bytes(&mit_rest), None, "ein Anhängsel wurde angenommen");
    }

    /// ⚑ **Angehängt heisst: Die alten Marken bleiben.** Ein Knoten oder
    /// Klient vor der Sitzungsfrage liest alles Ältere weiter. Gegenprobe:
    /// Wer die neue Variante nicht ans Ende stellt, verschiebt eine Marke,
    /// und eine der Zahlen hier stimmt nicht mehr.
    #[test]
    fn die_sitzungsfrage_ist_angehaengt() {
        let id = crate::ids::SitzungId::new([1; 32]);
        assert_eq!(Relaisfrage::Podbild.als_bytes().unwrap()[0], 0);
        assert_eq!(Relaisfrage::Konto { adresse: crate::ids::Address::new([0; 32]) }.als_bytes().unwrap()[0], 3);
        assert_eq!(Relaisfrage::Transaktionen { txs: Vec::new() }.als_bytes().unwrap()[0], 8);
        assert_eq!(Relaisfrage::Sitzung { id }.als_bytes().unwrap()[0], 10);
        assert_eq!(Relaisantwort::Erledigt(String::new()).als_bytes().unwrap()[0], 3);
        let k = Relaisantwort::Fehler("x".into()).als_bytes().unwrap();
        assert_eq!(k[0], 2);
        assert_eq!(Relaisfrage::aus_bytes(&Relaisfrage::Sitzung { id }.als_bytes().unwrap()), Some(Relaisfrage::Sitzung { id }));
    }

    #[test]
    fn ein_ausweis_braucht_64_hexzeichen() {
        let d = std::env::temp_dir().join(format!("myl-relaisausweis-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a");
        std::fs::write(&p, format!("{}\n", "0f".repeat(32))).unwrap();
        assert_eq!(ausweis_lesen(&p).unwrap(), [0x0f; 32]);
        std::fs::write(&p, "0f0f").unwrap();
        assert!(ausweis_lesen(&p).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
