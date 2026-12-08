//! Zustandsübergänge des Ledgers (Anhang A.5).
//!
//! Jeder Übergang ist eine reine Funktion `(State, …) → State` ohne
//! versteckten globalen Zustand; Fehler lassen den Zustand unverändert
//! (Übergänge prüfen zuerst und ändern erst dann).

use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::gegenstand::{Ablage, Manifest};
use myl_types::ids::{Address, EpochId, MerkleRoot, MinerId, SegmentId, SitzungId};
use myl_types::miner::{HardwareClass, MinerRegistration};
use myl_types::node_metadata::GeoRegion;
use myl_types::sitzung::{pruefe, Befund, Sitzungskontrakt, Sitzungszustand, Vorhaben, Waehrung};
use myl_types::{InferenceCredit, PoIBundle};

use crate::state::{LedgerState, Sitzung, SITZUNG_NACHFRIST};

/// Fehler eines Zustandsübergangs. Übergänge sind atomar: Tritt ein
/// Fehler auf, wurde der Zustand nicht verändert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionError {
    /// Betrag wäre 0 — sinnfreie Übergänge werden abgelehnt.
    ZeroAmount,
    /// Der Beleg gehört zu einem anderen Konto als dem beschuldigten.
    ///
    /// ⚑ **Ohne diese Prüfung wäre ein gültiger Beleg eine Waffe
    /// gegen Dritte:** Man legte den Beleg eines beliebigen Miners vor
    /// und nennte ein fremdes Konto.
    BelegPasstNichtZumKonto,
    /// Die Unterschrift des Belegs trägt nicht.
    BelegUngueltig,
    /// Das Konto hat nicht genug verfügbare MYL.
    InsufficientBalance { available: u64, required: u64 },
    /// Das Konto hat nicht genug Credits (oder nur verfallene).
    InsufficientCredits { available: u64, required: u64 },
    /// Das Konto hat keinen Stake (z. B. Verdict gegen einen
    /// Beteiligten ohne Hinterlegung).
    NoStake,
    /// Eine Buchung würde den `u64`-Bereich überschreiten.
    Overflow,
    /// Übergangs-Parameter sind ungültig (z. B. Bruch mit Nenner 0
    /// oder Zähler größer als Nenner).
    InvalidParameters,
    /// Unter dieser Adresse steht keine Session.
    SitzungUnbekannt,
    /// Unter dieser Adresse steht schon eine.
    SitzungExistiert,
    /// Der Kontrakt ist abgelaufen, bevor er eröffnet wurde.
    SitzungAbgelaufen,
    /// Nur der Inhaber darf widerrufen oder eröffnen, nicht der Agent.
    NichtDerInhaber,
    /// ⚑ Diese Gegenstandsart gehört nicht einzeln in den Zustand.
    ///
    /// Die Wissensdatenbank wächst mit der Nutzung, und
    /// [`LedgerState::commitment`] serialisiert den ganzen Zustand: Jeder
    /// Block zahlte sonst für die ganze Datenbank. Solche Gegenstände
    /// laufen über eine Wurzel (κ_v), und dieser Weg ist noch nicht
    /// gebaut. **Der Fehler benennt das, statt sie stillschweigend
    /// aufzunehmen** (STORAGE D7).
    GegenstandUeberWurzel,
    /// Unter dieser Wurzel steht schon ein Gegenstand.
    GegenstandExistiert,
    /// Unter dieser Wurzel steht keiner.
    GegenstandUnbekannt,
    /// ⚑ Wer das Auszahlungskonto ändern will, ist nicht das Konto.
    ///
    /// Die **erste** Eintragung darf der Miner selbst vornehmen; jede
    /// weitere gehört dem eingetragenen Konto. Damit leitet ein
    /// gestohlener heißer Schlüssel den Ertrag nicht um.
    NichtDasAuszahlungskonto,
    /// Der Unterzeichner ist nicht der Miner.
    NichtDerMiner,
    /// Der Miner ist nicht angemeldet.
    MinerUnbekannt,
    /// Der Schlüssel gehört nicht zu dieser Kennung.
    SchluesselPasstNicht,
    /// Die Netzadresse einer Anmeldung ist kein Punkt der Kurve Ed25519,
    /// also kein öffentlicher Schlüssel, unter dem jemand erreichbar wäre.
    NetzadresseKeinPunkt,
    /// Das Bündel gehört zu einer anderen Epoche als der laufenden.
    FremdeEpoche {
        /// Die Epoche im Bündel.
        buendel: EpochId,
        /// Die laufende Epoche des Zustands.
        laufend: EpochId,
    },
    /// Für diesen Pod liegt in dieser Epoche schon ein Bündel vor.
    BuendelExistiert,
    /// Der Einreichende ist nicht der Koordinator dieses Pods.
    NichtKoordinator,
    /// Zu dieser Pod-Kennung gibt es in dieser Epoche keine Besetzung.
    PodOhneMitglieder,
    /// Die Aggregatsignatur gilt nicht unter den Mitgliedsschlüsseln.
    AggregatUngueltig,
    /// Die Liste der Sitzungen im Bündel gilt nicht: zu lang, nicht
    /// aufsteigend, eine leere Sitzung, oder ihre Summe ist nicht die
    /// Segmentzahl des Bündels.
    SitzungslisteUngueltig,
    /// ⚑ Das Bündel trägt mehr als [`myl_types::MAX_SEGMENTE_JE_BUENDEL`]
    /// Segmente (Entscheidung des Projektinhabers vom 2026-11-23): Seine
    /// Spurablage käme bei keinem Mitglied an, und kein Prüfer könnte
    /// nachrechnen.
    ZuVieleSegmente,
    /// Dieser Pod war in dieser Epoche nicht zum Training bestellt.
    ///
    /// ⚑ **Die Kernprüfung des Trainingsweges.** Ohne sie könnte jeder
    /// Pod Trainingsarbeit einreichen, die er sich selbst ausgesucht
    /// hat, und die ganze Begründung der VRF-Zuweisung fiele: Wer keine
    /// Daten fälschen kann, kann immer noch auswählen.
    NichtZumTrainingBestellt,
    /// Für diesen Pod liegt in dieser Epoche schon ein Segment vor.
    SegmentExistiert,
    /// Das Segment ist in sich nicht schlüssig.
    SegmentUnbrauchbar(myl_types::trainingssegment::Segmentfehler),
    /// Das Segment weicht von dem ab, was der Plan verlangt hat.
    ///
    /// Genannt wird **welches Feld**, nicht der erwartete Wert: Der
    /// Erwartungswert steht ohnehin im Plan, und wer ihn zurückmeldet,
    /// baut eine Sonde für alle, die ihn nicht kennen.
    SegmentWeichtAb(&'static str),
    /// Der hinterlegte Einsatz deckt die Kündigung nicht.
    EinsatzReichtNicht { verfuegbar: u64, verlangt: u64 },
    /// Zu viele offene Kündigungen; siehe
    /// [`crate::einsatz::MAX_OFFENE_KUENDIGUNGEN`].
    ZuVieleKuendigungen { offen: usize },
    /// Keine Kündigung ist fällig.
    NichtsFaellig,
    /// Das Manifest nennt eine andere Wurzel, als unter der es abgelegt
    /// werden soll.
    ///
    /// Kann nicht vorkommen, solange der Aufrufer die Wurzel aus dem
    /// Manifest nimmt, und genau deshalb steht die Prüfung hier: Ein
    /// Eintrag, dessen Schlüssel nicht zu seinem Inhalt passt, wäre
    /// später von außen nicht mehr auffindbar.
    WurzelPasstNicht,
    /// ⚑ Der Einreicher ist nicht der Agent des Vorhabens.
    ///
    /// `myl_types::sitzung::pruefe` prüft, ob der **im Vorhaben
    /// genannte** Handelnde der Agent des Kontrakts ist. Wer das
    /// Vorhaben eingereicht hat, weiß es nicht. Ohne diese zweite
    /// Prüfung könnte jeder ein Vorhaben hinschreiben, in dem der echte
    /// Agent als Handelnder steht, und unter fremdem Kontrakt zahlen.
    NichtDerHandelnde,
    /// ⚑ Eine Überweisung an sich selbst.
    ///
    /// Sie bewegt nichts und ist deshalb sinnlos, aber sie wird nicht
    /// aus Ordnungsliebe abgewiesen: **Der naheliegende Weg, eine
    /// Überweisung zu schreiben, ist „vom Absender abziehen, beim
    /// Empfänger addieren", und bei gleichem Konto verdoppelt das den
    /// Betrag**, wenn der Absenderstand vorher gelesen wurde. Ein
    /// abgewiesener Sonderfall kann nicht falsch gerechnet werden.
    SelbstUeberweisung,
    /// Die Transaktionsnummer passt nicht zum Konto.
    FalscheNonce {
        /// Was das Konto erwartet.
        erwartet: u64,
        /// Was in der Transaktion stand.
        hatte: u64,
    },
    /// Der Kontrakt lässt dieses Vorhaben nicht zu (Whitepaper
    /// Kap. 8.2).
    ///
    /// ⚑ **Der Befund ist der reiche**, mit Zahlen, für den Knoten und
    /// den Client des Inhabers. Was der Agent erfährt, ist
    /// [`myl_types::sitzung::Befund::fuer_agenten`], und das ist ein
    /// Bit. Wer diesen Fehler unbesehen an den Agenten durchreicht,
    /// hebt die Anforderung aus Kap. 8.2 auf.
    KontraktVerbietet(Befund),
    /// Die Kapazitätszusage besteht ihre Prüfung nicht (Epoche, Form,
    /// Podmodell oder Unterschrift unter dem registrierten Schlüssel).
    ZusageUngueltig,
    /// Die Fristmeldung trägt nicht: falsche Epoche, kein Mitglied, zu
    /// wenige gültige Zeugnisse über der Frist.
    FristmeldungUngueltig,
    /// Für diesen Miner ist die Sperre der nächsten Epoche schon vermerkt.
    FristBereitsGemeldet,
    /// Der Absender ist nicht Archivkopie der laufenden Periode.
    NichtArchivkopie,
    /// Er hat in dieser Epoche schon belegt.
    ArchivBereitsBelegt,
    /// Der Archivbeleg trägt nicht: Zahl, Stellen, Blöcke oder Beweise.
    ArchivbelegUngueltig,
    /// ⚑ Getrennte Kenntnis (2026-12-05): Das genannte Konto ist kein
    /// angemeldetes Gateway, oder seine Schlüssel passen nicht.
    GatewayUnbekannt,
    /// ⚑ Getrennte Kenntnis (2026-12-05, Konzept 8.5): Der Einsatz des
    /// Gateways deckt die Kanäle nicht, die bei ihm offen wären.
    GatewayUngedeckt,
    /// Der Kanal fehlt, besteht schon, gehört einem anderen oder die Angaben
    /// tragen nicht (Glied, Frist, Länge, Empfängerliste).
    KanalUngueltig,
    /// Die Freigabe trägt nicht: Unterschrift, Epoche, Glied oder schon
    /// belegt.
    FreigabeUngueltig,
}

impl std::fmt::Display for TransitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroAmount => write!(f, "Übergang mit Betrag 0 abgelehnt"),
            Self::BelegPasstNichtZumKonto => {
                f.write_str("der Beleg gehoert zu einem anderen Konto als dem beschuldigten")
            }
            Self::BelegUngueltig => f.write_str("die Unterschrift des Belegs traegt nicht"),
            Self::InsufficientBalance { available, required } => write!(
                f,
                "Kontostand reicht nicht: verfügbar {}, benötigt {}",
                available, required
            ),
            Self::InsufficientCredits { available, required } => write!(
                f,
                "Credit-Guthaben reicht nicht: verfügbar {}, benötigt {}",
                available, required
            ),
            Self::NoStake => write!(f, "Konto hat keinen Stake"),
            Self::Overflow => write!(f, "Buchung würde den Wertebereich überschreiten"),
            Self::InvalidParameters => write!(f, "Übergangs-Parameter sind ungültig"),
            Self::SitzungUnbekannt => write!(f, "keine Session unter dieser Adresse"),
            Self::SitzungExistiert => write!(f, "unter dieser Adresse steht schon eine Session"),
            Self::SitzungAbgelaufen => write!(f, "Kontrakt ist bereits abgelaufen"),
            Self::NichtDerInhaber => write!(f, "nur der Inhaber darf eröffnen und widerrufen"),
            Self::NichtDerHandelnde => {
                write!(f, "Einreicher ist nicht der Handelnde des Vorhabens")
            }
            Self::SelbstUeberweisung => write!(f, "Überweisung an das eigene Konto"),
            Self::FalscheNonce { erwartet, hatte } => {
                write!(f, "Transaktionsnummer {hatte}, erwartet {erwartet}")
            }
            Self::KontraktVerbietet(b) => write!(f, "Session-Kontrakt: {b}"),
            Self::GegenstandUeberWurzel => write!(
                f,
                "diese Gegenstandsart läuft über eine Wurzel und gehört \
                 nicht einzeln in den Zustand"
            ),
            Self::GegenstandExistiert => {
                write!(f, "unter dieser Wurzel steht schon ein Gegenstand")
            }
            Self::GegenstandUnbekannt => {
                write!(f, "unter dieser Wurzel steht kein Gegenstand")
            }
            Self::NichtDasAuszahlungskonto => write!(
                f,
                "nur der Miner selbst darf erstmals eintragen, danach nur \
                 das eingetragene Konto"
            ),
            Self::NichtDerMiner => {
                f.write_str("nur der Miner selbst darf sich an- und abmelden")
            }
            Self::MinerUnbekannt => f.write_str("dieser Miner ist nicht angemeldet"),
            Self::ZusageUngueltig => f.write_str(
                "die Kapazitaetszusage gilt nicht: kuenftige Epoche, Form der Modelle, das Podmodell \
                 des Netzes und Unterschrift unter dem registrierten Schluessel muessen stimmen",
            ),
            Self::FristmeldungUngueltig => f.write_str(
                "die Fristmeldung traegt nicht: laufende Epoche, Mitglieder des Pods und eine Mehrheit \
                 gueltiger Zeugnisse ueber der Frist muessen stimmen",
            ),
            Self::FristBereitsGemeldet => {
                f.write_str("fuer diesen Miner ist die Fristsperre der naechsten Epoche schon vermerkt")
            }
            Self::NichtArchivkopie => f.write_str("der Absender ist nicht Archivkopie der laufenden Periode"),
            Self::ArchivBereitsBelegt => f.write_str("diese Kopie hat in dieser Epoche schon belegt"),
            Self::GatewayUnbekannt => f.write_str("das Konto ist kein angemeldetes Gateway, oder seine Schluessel passen nicht"),
            Self::GatewayUngedeckt => f.write_str("der Einsatz des Gateways deckt seine offenen Kanaele nicht"),
            Self::KanalUngueltig => f.write_str(
                "der Kanal fehlt, besteht schon oder gehoert einem anderen, oder Glied, Frist, Laenge oder Empfaengerliste tragen nicht",
            ),
            Self::FreigabeUngueltig => f.write_str("die Freigabe traegt nicht: Unterschrift, Epoche, Glied, oder schon belegt"),
            Self::ArchivbelegUngueltig => f.write_str(
                "der Archivbeleg traegt nicht: Zahl und Stellen der Stichproben, Bloecke und Beweise \
                 gegen die Historienwurzel der Grenze muessen stimmen",
            ),
            Self::NichtZumTrainingBestellt => {
                f.write_str("dieser Pod war in dieser Epoche nicht zum Training bestellt")
            }
            Self::SegmentExistiert => {
                f.write_str("fuer diesen Pod liegt schon ein Trainingssegment vor")
            }
            Self::SegmentUnbrauchbar(e) => write!(f, "das Trainingssegment ist unbrauchbar: {e}"),
            Self::SegmentWeichtAb(feld) => {
                write!(f, "das Trainingssegment weicht im Feld `{feld}` vom Plan ab")
            }
            Self::SchluesselPasstNicht => {
                f.write_str("der Schluessel gehoert nicht zu dieser Kennung")
            }
            Self::NetzadresseKeinPunkt => {
                f.write_str("die Netzadresse ist kein Ed25519-Schluessel")
            }
            Self::FremdeEpoche { buendel, laufend } => write!(
                f,
                "das Buendel gilt fuer Epoche {}, laufend ist {}",
                buendel.0, laufend.0
            ),
            Self::NichtKoordinator => f.write_str(
                "nur der Koordinator eines Pods darf dessen Buendel einreichen",
            ),
            Self::PodOhneMitglieder => f.write_str(
                "zu dieser Pod-Kennung gibt es in dieser Epoche keine Besetzung",
            ),
            Self::EinsatzReichtNicht { verfuegbar, verlangt } => write!(
                f,
                "hinterlegter Einsatz {verfuegbar} deckt die Kuendigung {verlangt} nicht"
            ),
            Self::ZuVieleKuendigungen { offen } => write!(
                f,
                "{offen} offene Kuendigungen; erst abholen, dann weiter kuendigen"
            ),
            Self::NichtsFaellig => {
                f.write_str("keine Kuendigung ist faellig")
            }
            Self::AggregatUngueltig => f.write_str(
                "die Aggregatsignatur gilt nicht unter den Mitgliedsschluesseln",
            ),
            Self::BuendelExistiert => {
                f.write_str("fuer diesen Pod liegt in dieser Epoche schon ein Buendel vor")
            }
            Self::SitzungslisteUngueltig => f.write_str("die Liste der Sitzungen im Buendel gilt nicht"),
            Self::ZuVieleSegmente => f.write_str("das Buendel traegt mehr Segmente, als ein Buendel tragen darf"),
            Self::WurzelPasstNicht => write!(
                f,
                "das Manifest nennt eine andere Wurzel als die, unter der \
                 es abgelegt werden soll"
            ),
        }
    }
}

impl std::error::Error for TransitionError {}

/// Ausgang eines Bisektions-Schiedsspruchs (Whitepaper Kap. 6.6,
/// Anhang A.4: `Verdict::SlashMiner` / `Verdict::SlashChecker`).
///
/// Minimaler Zwischen-Typ in `myl-ledger`, bis VERIFICATION den vollen
/// Challenge-/Verdict-Typ definiert (dokumentierte Übergangslösung).
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum VerdictOutcome {
    /// Der Miner hat falsch gerechnet: sein Stake wird geschlachtet,
    /// der Checker erhält das Kopfgeld.
    SlashMiner,
    /// Der Checker hat falsch beschuldigt: sein Stake wird geschlachtet,
    /// der Miner erhält das Kopfgeld.
    SlashChecker,
}

/// Schiedsspruch über ein Segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Verdict {
    /// Das strittige Segment.
    pub segment_id: SegmentId,
    /// Der beteiligte Shard-Miner.
    pub miner: Address,
    /// Der beteiligte Checker.
    pub checker: Address,
    /// Wer wurde für schuldig befunden.
    pub outcome: VerdictOutcome,
}

/// Slash-Parameter (Brüche als Ganzzahl-Paare — keine Gleitkomma).
/// Die Werte sind Start-/Testparameter; die endgültigen Werte legt
/// TOKENOMICS (Kap. 5.5) fest, die Verwaltung übernimmt GOVERNANCE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashParams {
    /// Anteil des Stakes, der geschlachtet wird (Zähler/Nenner, ≤ 1).
    pub slash_fraction_num: u64,
    /// Nenner des Slash-Anteils (> 0).
    pub slash_fraction_den: u64,
    /// Anteil des geschlachteten Betrags, der als Kopfgeld an die
    /// Gegenpartei ausgezahlt wird (Zähler/Nenner, ≤ 1). Der Rest
    /// verbleibt unverteilt (= faktisch verbrannt).
    pub bounty_fraction_num: u64,
    /// Nenner des Kopfgeld-Anteils (> 0).
    pub bounty_fraction_den: u64,
}

/// Ergebnis eines angewendeten Verdicts (für die weitere Abrechnung,
/// z. B. die vTFE-Rückbuchung beim Epochenabschluss in Phase 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerdictEffect {
    /// Geschlachteter Stake-Betrag.
    pub slashed: u64,
    /// Ausgezahltes Kopfgeld.
    pub bounty: u64,
    /// Verstöße des Schuldigen **vor** diesem Urteil, innerhalb von
    /// [`crate::state::VERSTOSS_FENSTER`] Epochen.
    ///
    /// **Der Stand, gegen den der Satz gilt**, nicht der danach. Die
    /// Staffelung der Slashing-Matrix zählt Vorverstöße: `0` ist der
    /// erste Verstoß. Wer den Wert nach dem Buchen abfragte, bekäme
    /// einen zu hohen und schlüge den nächsten Satz zu früh auf.
    ///
    /// Er steht hier, damit der Aufrufer belegen kann, welcher Satz zu
    /// gelten hatte — der Übergang selbst prüft das nicht, er bekommt
    /// die Anteile fertig.
    pub vorverstoesse: u64,
}

/// `apply_verdict(v) → Stake slashen, Kopfgeld auszahlen, vTFE
/// rückbuchen` (Anhang A.5).
///
/// Schlachtet den Stake der schuldigen Partei (Anteil gemäß
/// `slash_fraction`), zahlt der Gegenpartei das Kopfgeld (Anteil des
/// geschlachteten Betrags gemäß `bounty_fraction`) und lässt den Rest
/// unverteilt (faktisch verbrannt). Die vTFE-Rückbuchung des Segments
/// erfolgt beim Epochenabschluss (Phase 4); dieser Übergang liefert die
/// dafür nötigen Beträge im [`VerdictEffect`].
///
/// ⚑ **Er vermerkt außerdem einen Verstoß beim Schuldigen** (seit dem
/// 2026-08-27). Das ist die Vorgeschichte, aus der die Slashing-Matrix
/// ihre Staffelung zieht; sie steht im Konsenszustand, weil zwei Knoten
/// mit verschiedenen Vorgeschichten verschieden hoch schlachten und
/// damit auseinanderlaufen.
///
/// **Die Anteile bleiben Eingabe.** Dieser Übergang entscheidet nicht,
/// wie hoch geschlachtet wird — das tut `myl-tokenomics`, und
/// `myl_tokenomics::slashing::satz_aus_ledger` liest die Vorgeschichte
/// dafür aus genau diesem Zustand. Die Arbeitsteilung „wer / wie viel /
/// wie gebucht" bleibt unberührt.
pub fn apply_verdict(
    state: &mut LedgerState,
    verdict: &Verdict,
    params: &SlashParams,
) -> Result<VerdictEffect, TransitionError> {
    // Parameter-Prüfung.
    if params.slash_fraction_den == 0
        || params.bounty_fraction_den == 0
        || params.slash_fraction_num > params.slash_fraction_den
        || params.bounty_fraction_num > params.bounty_fraction_den
    {
        return Err(TransitionError::InvalidParameters);
    }
    let (guilty, innocent) = match verdict.outcome {
        VerdictOutcome::SlashMiner => (verdict.miner, verdict.checker),
        VerdictOutcome::SlashChecker => (verdict.checker, verdict.miner),
    };
    if guilty == innocent {
        return Err(TransitionError::InvalidParameters);
    }

    // Prüfphase: Ist überhaupt etwas da?
    //
    // ⚑ **Gekündigtes zählt mit** (Punkt B11). Wer falsch rechnet und
    // sofort kündigt, hätte den Betrag sonst aus `staked` heraus und
    // damit aus der Schlachtmasse, obwohl er noch haftet. Die
    // Sperrfrist verschiebt die Auszahlung, sie beendet die Haftung
    // nicht; siehe [`crate::einsatz::schlachtbar`]. Ohne diese Zeile
    // wäre die Kündigung genau der Fluchtweg, den die Frist schliessen
    // soll.
    let konto = state.account(&guilty);
    let staked = crate::einsatz::schlachtbar(konto.staked, &konto.gekuendigt);
    if staked == 0 {
        return Err(TransitionError::NoStake);
    }
    let slashed = staked
        .checked_mul(params.slash_fraction_num)
        .and_then(|v| v.checked_div(params.slash_fraction_den))
        .ok_or(TransitionError::Overflow)?;
    let bounty = slashed
        .checked_mul(params.bounty_fraction_num)
        .and_then(|v| v.checked_div(params.bounty_fraction_den))
        .ok_or(TransitionError::Overflow)?;
    let innocent_balance = state.account(&innocent).balance;
    innocent_balance
        .checked_add(bounty)
        .ok_or(TransitionError::Overflow)?;

    // Vorgeschichte **vor** dem Vermerk, damit der Aufrufer im Ergebnis
    // sieht, gegen welchen Stand der Satz gegolten hat. Danach zu lesen
    // wäre um eins zu hoch.
    let vorverstoesse = state.verstoesse_im_fenster(&guilty, crate::state::VERSTOSS_FENSTER);

    // Änderungsphase.
    // ⚑ **Genommen wird erst der hinterlegte Einsatz, dann die
    // Kündigungen in der Reihenfolge ihrer Freigabe**, also die zuerst,
    // die am nächsten an der Auszahlung ist. Das ist die Richtung, die
    // einem Fliehenden zuerst nimmt, was er zu retten versucht.
    {
        let k = state.account_mut(&guilty);
        let genommen = crate::einsatz::nimm_aus_der_masse(
            &mut k.staked,
            &mut k.gekuendigt,
            slashed,
        );
        debug_assert_eq!(
            genommen, slashed,
            "die Masse war vorher gross genug, also muss alles genommen worden sein"
        );
    }
    let jetzt = state.account(&guilty).staked;
    state.einsatz_spiegeln(&guilty, jetzt);
    state.account_mut(&innocent).balance = innocent_balance + bounty;
    // **Der Vermerk gehört hierher und nirgendwo sonst.** Ein Urteil,
    // das gebucht wird, ohne gezählt zu werden, macht die Staffelung zu
    // einer Absichtserklärung: Der nächste Verstoß wäre wieder der
    // erste. Weil er im selben Übergang steht, kann er nicht vergessen
    // werden.
    state.verstoss_vermerken(&guilty);
    Ok(VerdictEffect { slashed, bounty, vorverstoesse })
}

/// `burn(addr, syn) → mint_credits(addr, syn / preis_e)` (Anhang A.5).
///
/// Verbrennt `syn` MYL-Kleinstbeträge vom Konto und prägt dafür
/// Inferenz-Credits: `floor(syn / credit_price)` vTFE-Einheiten,
/// gültig bis einschließlich `credit_expiry` (Protokoll-Parameter,
/// später Governance). Die Division rundet abwärts — es werden niemals
/// mehr Credits geprägt, als der Burn deckt.
///
/// Liefert die Anzahl geprägter Credits zurück.
pub fn burn_to_credits(
    state: &mut LedgerState,
    addr: &Address,
    syn: u64,
    credit_expiry: EpochId,
) -> Result<u64, TransitionError> {
    if syn == 0 {
        return Err(TransitionError::ZeroAmount);
    }
    // Prüfphase: Deckung vorhanden?
    let available = state.account(addr).balance;
    if available < syn {
        return Err(TransitionError::InsufficientBalance {
            available,
            required: syn,
        });
    }
    let credit_price = state.credit_price;
    if credit_price == 0 {
        // Ein Credit-Preis von 0 ist ein Protokollfehler (Division durch
        // null); zu Genesis muss der Preis gesetzt sein.
        return Err(TransitionError::Overflow);
    }
    let minted = syn / credit_price;
    // ⛔️ **Ein Eintrag je Verfalls-Epoche, Verfallenes entsorgt**
    // (2026-10-30, die Klasse von Fund 144): Bis hierher hängte jeder Kauf
    // einen Eintrag an. 📌 Im langen Podlauf wuchsen so einzelne Konten des
    // Testverkehrs auf Hunderte KB, der Zustand von 32 KB auf 2,6 MB in
    // anderthalb Stunden, und jeder Zeuge, der ein solches Konto berührte,
    // trug die ganze Liste (Median 526 KB je Block); zustandslose Knoten
    // kamen nicht mehr nach. Verfallene Credits sind ohnehin unbrauchbar
    // (`credit_spend` übergeht sie); entsorgt wird in einem Übergang, nie
    // beim Lesen.
    let epoch = state.epoch;
    let gleiche = state.account(addr).credits.iter().find(|c| c.expiry == credit_expiry).map_or(0, |c| c.vtfe);
    if gleiche.checked_add(minted).is_none() {
        return Err(TransitionError::Overflow);
    }

    // Änderungsphase.
    let account = state.account_mut(addr);
    account.balance = available - syn;
    if minted > 0 {
        account.credits.retain(|c| c.expiry >= epoch);
        match account.credits.iter_mut().find(|c| c.expiry == credit_expiry) {
            Some(c) => c.vtfe += minted,
            None => account.credits.push(InferenceCredit {
                owner: *addr,
                vtfe: minted,
                expiry: credit_expiry,
            }),
        }
        // Ausgabereihenfolge-Invariante: Credits stehen aufsteigend nach
        // Verfalls-Epoche (siehe `credit_spend`).
        account.credits.sort_by_key(|c| c.expiry);
    }

    // ⚑ **Was verbrannt wurde, wird gezählt** (2026-08-31). Bis dahin
    // zerstörte dieser Übergang Münzen und vergaß sofort, wie viele es
    // waren. Kap. 5.2 leitet die Prägung aus dem geglätteten Burn ab und
    // den geglätteten aus dem Burn je Epoche; ohne diese Zeile hat die
    // Prägungsformel keine Eingabe im Zustand.
    //
    // Gezählt wird `syn`, das Verbrannte, nicht `minted`: Der
    // Rundungsrest bei der Umrechnung in Credits ist ebenfalls
    // vernichtet und gehört dazu.
    state.burn_epoche = state.burn_epoche.saturating_add(syn);

    // ⚑ **Was verbrannt wurde, wird gezählt** (2026-08-31). Bis dahin
    // zerstörte dieser Übergang Münzen und vergaß sofort, wie viele es
    // waren. Kap. 5.2 leitet die Prägung aus dem geglätteten Burn ab und
    // den geglätteten aus dem Burn je Epoche; ohne diese Zeile hat die
    // Prägungsformel keine Eingabe im Zustand.
    //
    // Gezählt wird `syn`, das Verbrannte, nicht `minted`: Der
    // Rundungsrest bei der Umrechnung in Credits ist ebenfalls
    // vernichtet und gehört dazu.
    Ok(minted)
}

/// Vermerkt einen Burn für den Deckel je Adresse (Whitepaper 5.6).
pub fn burn_vermerken(state: &mut LedgerState, addr: &Address, syn: u64) {
    let epoche = state.epoch.0;
    let account = state.account_mut(addr);
    let bisher = account.verbrannt_in(epoche);
    account.burn_stand = Some((epoche, bisher.saturating_add(syn)));
}

/// `credit_spend(session, vtfe) → Session-Budget abbuchen` (Anhang A.5).
///
/// Bucht `vtfe` Einheiten vom Credit-Guthaben des Kontos ab.
/// Ausgabe-Regeln (deterministisch und konsensrelevant):
/// - Verfallene Credits (`expiry` < aktuelle Epoche) sind unbrauchbar
///   und werden beim Abbuchen entsorgt.
/// - Verbrauch in Reihenfolge des frühesten Verfalls (Credits stehen
///   aufsteigend sortiert), Teilverbrauch kürzt den betroffenen Credit.
/// - Reicht das Guthaben nicht, wird der Übergang abgelehnt und der
///   Zustand nicht verändert (Session-Kontrakte behandeln das als
///   „Budget erschöpft").
///
/// Die Session-Zuordnung (welche Session zu welchem Konto bucht) ist
/// Aufgabe der AGENT_LAYER-Kontrakte; der Ledger kennt nur das Konto.
pub fn credit_spend(
    state: &mut LedgerState,
    owner: &Address,
    vtfe: u64,
) -> Result<(), TransitionError> {
    if vtfe == 0 {
        return Err(TransitionError::ZeroAmount);
    }
    let epoch = state.epoch;

    // Prüfphase: verfügbares (nicht verfallenes) Guthaben.
    let account = state.account(owner);
    let available = account
        .credits
        .iter()
        .filter(|c| c.expiry >= epoch)
        .fold(0u64, |sum, c| sum.saturating_add(c.vtfe));
    if available < vtfe {
        return Err(TransitionError::InsufficientCredits {
            available,
            required: vtfe,
        });
    }

    // ⚑ **Hier und nur hier wird die Nachfrage gezählt** (Fund 184).
    // Jede bezahlte Anfrage geht durch diesen Engpass, auch die über
    // `sitzung_ausgeben`. Eine zweite Zählstelle wäre eine zweite
    // Wahrheit über dieselbe Grösse.
    //
    // ⚑ **Nach der Prüfung und nicht davor.** Eine abgelehnte Ausgabe
    // ist keine bediente Nachfrage; wer sie mitzählte, liesse die
    // Auslastung durch fehlgeschlagene Versuche steigen, und das wäre
    // ein kostenloser Hebel auf die Trainingsmenge.
    state.vtfe_epoche = state.vtfe_epoche.saturating_add(vtfe);

    // Änderungsphase: verfallene entsorgen, dann FIFO verbrauchen.
    let account = state.account_mut(owner);
    let alt = std::mem::take(&mut account.credits);
    let mut remaining = vtfe;
    for credit in alt {
        if credit.expiry < epoch {
            continue; // verfallen — entsorgt
        }
        if remaining == 0 {
            account.credits.push(credit);
            continue;
        }
        if credit.vtfe <= remaining {
            remaining -= credit.vtfe; // vollständig verbraucht
        } else {
            account.credits.push(InferenceCredit {
                owner: credit.owner,
                vtfe: credit.vtfe - remaining,
                expiry: credit.expiry,
            });
            remaining = 0;
        }
    }
    Ok(())
}

/// Überweist MYL-Kleinstbeträge von einem Konto auf ein anderes.
///
/// ⚑ **Bis zum 2026-08-28 gab es diesen Übergang nicht** (Fund 83),
/// obwohl Whitepaper Kap. 8.2 ihn voraussetzt: Ein Session-Kontrakt
/// begrenzt Zahlungen, und ohne Zahlung ist die Grenze gegenstandslos.
///
/// **Gestaktes MYL ist nicht verfügbar.** Nur `balance` wird bewegt;
/// wer überweisen will, was er hinterlegt hat, muss es erst lösen.
///
/// **Die Überweisung an sich selbst wird abgewiesen**, siehe
/// [`TransitionError::SelbstUeberweisung`].
///
/// **Erst prüfen, dann ändern.** Ein Überlauf auf der Empfängerseite
/// wird vor jeder Buchung erkannt, sonst wäre beim Fehlschlag Geld
/// abgezogen und nicht angekommen.
pub fn transfer(
    state: &mut LedgerState,
    von: &Address,
    nach: &Address,
    betrag: u64,
) -> Result<(), TransitionError> {
    if betrag == 0 {
        return Err(TransitionError::ZeroAmount);
    }
    if von == nach {
        return Err(TransitionError::SelbstUeberweisung);
    }

    // Prüfphase.
    let absender = state.account(von);
    if absender.balance < betrag {
        return Err(TransitionError::InsufficientBalance {
            available: absender.balance,
            required: betrag,
        });
    }
    let empfaenger_neu = state
        .account(nach)
        .balance
        .checked_add(betrag)
        .ok_or(TransitionError::Overflow)?;

    // Änderungsphase.
    state.account_mut(von).balance -= betrag;
    state.account_mut(nach).balance = empfaenger_neu;
    Ok(())
}

/// Prüft und verbraucht die Transaktionsnummer eines Kontos.
///
/// ⚑ **Verbraucht wird sie auch dann, wenn die Anweisung danach
/// scheitert.** Sonst wäre eine Transaktion, die an fehlender Deckung
/// scheitert, unverändert gültig und beliebig oft einreichbar. Der
/// Aufrufer ruft dies deshalb **vor** der Anweisung und wertet deren
/// Ergebnis getrennt aus.
///
/// Nur der Kontoinhaber kann eine gültige Unterschrift leisten, also
/// kann auch nur er die eigene Nummer verbrauchen.
pub fn nonce_verbrauchen(
    state: &mut LedgerState,
    konto: &Address,
    nonce: u64,
) -> Result<(), TransitionError> {
    let erwartet = state.account(konto).nonce;
    if nonce != erwartet {
        return Err(TransitionError::FalscheNonce { erwartet, hatte: nonce });
    }
    let neu = erwartet.checked_add(1).ok_or(TransitionError::Overflow)?;
    state.account_mut(konto).nonce = neu;
    Ok(())
}

/// Eröffnet eine Agenten-Session (Whitepaper Kap. 8.2).
///
/// Der Kontrakt wird unter seiner eigenen Adresse abgelegt. **Er wird
/// hier nicht mehr geprüft**, weil [`Sitzungskontrakt::neu`] die
/// Normalform bereits erzwungen hat und ein Kontrakt, der es an dieser
/// Stelle noch einmal versuchte, ohnehin eine andere Adresse hätte.
///
/// **Kein Betrag wird reserviert.** Das Budget ist eine Obergrenze und
/// keine Hinterlegung; ob der Inhaber die Credits hat, entscheidet sich
/// beim Ausgeben.
///
/// **Ein bereits abgelaufener Kontrakt wird abgelehnt**, statt als
/// unbrauchbarer Eintrag Zustand zu belegen.
///
/// ⚑ **`wer` ist der Einreicher, und er muss der Inhaber sein.** Ohne
/// diese Prüfung eröffnete jeder eine Session, die ein fremdes Konto
/// belastet: Der Kontrakt nennt den Inhaber selbst, und
/// [`sitzung_ausgeben`] bucht bei ihm. Die Prüfung steht hier und nicht
/// im Aufrufer, damit kein zweiter Aufrufer sie vergessen kann.
pub fn sitzung_eroeffnen(
    state: &mut LedgerState,
    wer: &Address,
    kontrakt: Sitzungskontrakt,
) -> Result<SitzungId, TransitionError> {
    if kontrakt.inhaber != *wer {
        return Err(TransitionError::NichtDerInhaber);
    }
    let adresse = kontrakt.adresse();
    if state.sitzungen.contains_key(&adresse) {
        return Err(TransitionError::SitzungExistiert);
    }
    if kontrakt.gueltig_bis.0 < state.epoch.0 {
        return Err(TransitionError::SitzungAbgelaufen);
    }
    // In das Fach der Epoche, in der sie wegfällt (siehe
    // `sitzung_aufraeumen`).
    let weg_in = kontrakt.gueltig_bis.0.saturating_add(SITZUNG_NACHFRIST).saturating_add(1);
    state.sitzungsablauf.entry(weg_in).or_default().push(adresse);
    state
        .sitzungen
        .insert(adresse, Sitzung { kontrakt, zustand: Sitzungszustand::neu(), kanal: None });
    Ok(adresse)
}

/// Beendet eine Session vorzeitig. Nur der Inhaber.
///
/// ⚑ **Der Widerruf steht nicht im Whitepaper**, und er gehört
/// trotzdem hierher: Ohne ihn ist das Zeitfenster das einzige Mittel
/// gegen einen Agenten, der sich falsch verhält, und dieses Mittel
/// heißt warten.
///
/// **Wiederholter Widerruf ist kein Fehler.** Zwei Blöcke, die
/// denselben Widerruf tragen, dürfen nicht dazu führen, dass der zweite
/// ungültig wird; und ein Übergang, der ausschließlich Rechte entzieht,
/// schadet auch beim zweiten Mal nicht.
pub fn sitzung_widerrufen(
    state: &mut LedgerState,
    adresse: &SitzungId,
    wer: &Address,
) -> Result<(), TransitionError> {
    let sitzung = state
        .sitzungen
        .get_mut(adresse)
        .ok_or(TransitionError::SitzungUnbekannt)?;
    if sitzung.kontrakt.inhaber != *wer {
        return Err(TransitionError::NichtDerInhaber);
    }
    sitzung.zustand.widerrufen = true;
    Ok(())
}

/// Gibt unter einem Session-Kontrakt aus, in Credits oder in MYL
/// (Whitepaper Kap. 8.2, Durchsetzung beim Ausführen).
///
/// ⚑ **Das ist die Stelle, an der der Kontrakt etwas bedeutet.** Ein
/// Client, der die Grenzen selbst prüft, prüft sie freiwillig; hier
/// prüft sie jeder Knoten, bevor er den Zustand fortschreibt.
///
/// **Belastet wird das Konto des Inhabers**, nicht das des Agenten. Der
/// Agent ist ein Schlüssel mit einer Vollmacht, kein Kontoinhaber.
///
/// **Erst prüfen, dann ändern**, und der Verbrauchszähler wächst erst,
/// wenn wirklich etwas geflossen ist: Ein Kontrakt, dessen Budget an
/// einer fehlgeschlagenen Ausgabe schrumpfte, wäre über wiederholte
/// Fehlschläge leerzuräumen.
///
/// ⚑ **Die beiden Währungen sind hier nicht symmetrisch, und das ist
/// kein Versehen.** MYL wechselt den Besitzer: Der Empfänger aus dem
/// Vorhaben bekommt sie gutgeschrieben. **Credits werden verbraucht und
/// nicht übertragen** — sie sind ein Anrecht auf Inferenzarbeit, kein
/// Zahlungsmittel, und `credit_spend` löscht sie ersatzlos. Die
/// Empfängerliste gilt trotzdem für beide: Bei MYL sagt sie, wohin
/// gezahlt werden darf, bei Credits, wessen Dienst bezogen werden darf.
///
/// ⚑ **`wer` ist der Einreicher, und er muss der Handelnde sein.**
/// `pruefe` vergleicht den *im Vorhaben genannten* Handelnden mit dem
/// Agenten des Kontrakts; wer das Vorhaben tatsächlich eingereicht hat,
/// steht dort nicht. Ohne diesen Vergleich schriebe ein Fremder den
/// echten Agenten ins Feld und zahlte unter dessen Kontrakt.
pub fn sitzung_ausgeben(
    state: &mut LedgerState,
    wer: &Address,
    vorhaben: &Vorhaben,
    vollmacht: Option<&myl_types::vollmacht::Vollmacht>,
) -> Result<(), TransitionError> {
    // # ⚑ Zwei Wege zur Autorisierung, und der zweite ist der Grund,
    // warum es diese Funktion überhaupt in einem Block gibt
    //
    // **Der Agent selbst reicht ein** (der alte Weg), oder er hat eine
    // **Vollmacht** ausgestellt und ein anderer reicht ein. Ohne den
    // zweiten Weg kann eine gerechnete Anfrage nie abgebucht werden:
    // Ein Harness hält einen Bearer-Token und keinen Schlüssel, kann
    // also keine Kettentransaktion signieren. Genau das war der Befund
    // vom 2026-09-03: `sitzung_ausgeben` hatte ausserhalb der eigenen
    // Tests **keinen Aufrufer**, und das Budget eines Nutzers sank nie.
    //
    // ⚑ **Der Aufwand ist beschränkt**, und das gehört zur
    // Entscheidung: Eine Vollmacht hat höchstens
    // `myl_types::vollmacht::MAX_BLOECKE` Blöcke, also höchstens so
    // viele Signaturprüfungen je Transaktion.
    if vorhaben.handelnder != *wer {
        let Some(v) = vollmacht else {
            return Err(TransitionError::NichtDerHandelnde);
        };
        let rahmen = myl_types::vollmacht::Anfragerahmen {
            jetzt: state.epoch,
            sitzung: vorhaben.sitzung,
            credits: vorhaben.betrag,
            // ⚑ **Der Modellvorbehalt kann hier nicht geprüft werden**,
            // und deshalb steht ein Wert, der ihn niemals erfüllt: Die
            // Kette weiss nicht, welches Modell gerechnet hat. Wer
            // `NurModell` in seine Vollmacht schreibt, kann mit ihr
            // nicht abrechnen lassen, und das ist die sichere Richtung.
            modell: myl_types::hash::Hash([0u8; 32]),
        };
        v.pruefen(&vorhaben.handelnder, &rahmen)
            .map_err(|_| TransitionError::NichtDerHandelnde)?;
    }
    // Prüfphase.
    let (inhaber, befund, neu_verbraucht) = {
        let sitzung = state
            .sitzungen
            .get(&vorhaben.sitzung)
            .ok_or(TransitionError::SitzungUnbekannt)?;
        let befund = pruefe(&sitzung.kontrakt, &sitzung.zustand, state.epoch, vorhaben);
        let neu = sitzung
            .zustand
            .verbraucht(vorhaben.waehrung)
            .checked_add(vorhaben.betrag)
            .ok_or(TransitionError::Overflow)?;
        (sitzung.kontrakt.inhaber, befund, neu)
    };
    if !befund.erlaubt() {
        return Err(TransitionError::KontraktVerbietet(befund));
    }

    // Änderungsphase.
    match vorhaben.waehrung {
        Waehrung::Credits => credit_spend(state, &inhaber, vorhaben.betrag)?,
        Waehrung::Myl => transfer(state, &inhaber, &vorhaben.empfaenger, vorhaben.betrag)?,
    }
    let sitzung = state
        .sitzungen
        .get_mut(&vorhaben.sitzung)
        .expect("in der Prüfphase war sie da, und keiner der Übergänge rührt sie an");
    match vorhaben.waehrung {
        Waehrung::Credits => sitzung.zustand.verbraucht_credits = neu_verbraucht,
        Waehrung::Myl => sitzung.zustand.verbraucht_myl = neu_verbraucht,
    }
    // ⚑ **Der Riegel wird im selben Übergang gebucht.** `pruefe` hat
    // ihn geprüft; wer ihn erst später fortschriebe, liesse ein Fenster
    // offen, in dem dieselbe Nummer ein zweites Mal durchginge.
    // Dieselbe Haltung wie beim Verstossvermerk in `apply_verdict`.
    sitzung.zustand.hoechste_abrechnung = vorhaben.nummer;
    Ok(())
}

/// Trägt das Auszahlungskonto eines Miners ein oder ändert es.
///
/// # ⚑ Wer darf
///
/// | Lage | Wer unterschreibt |
/// |---|---|
/// | noch kein Eintrag | der **Miner selbst** |
/// | Eintrag vorhanden | das **eingetragene Konto** |
///
/// Die erste Eintragung darf der Miner vornehmen, er hat nichts zu
/// verlieren. Jede weitere gehört dem kalten Konto, damit ein
/// gestohlener Konsensschlüssel den Ertrag nicht umleiten kann. Es ist
/// die übliche Trennung von haltendem und arbeitendem Schlüssel, nur
/// ohne die Wartefrist, über die sonst jemand streiten könnte.
///
/// `unterzeichner` ist die Adresse, die aus dem Schlüssel der
/// Transaktion folgt; `miner` ist die Kennung, für die eingetragen wird.
pub fn auszahlungskonto_eintragen(
    state: &mut LedgerState,
    unterzeichner: &Address,
    miner: &MinerId,
    konto: Address,
) -> Result<(), TransitionError> {
    let darf = match state.auszahlung.get(miner) {
        // Erste Eintragung: der Miner selbst. Kennung und Adresse sind
        // verschiedene Typen über denselben Bytes, deshalb der Vergleich
        // über die Bytes und nicht über den Typ.
        None => unterzeichner.as_bytes() == miner.as_bytes(),
        // Jede weitere: das eingetragene Konto.
        Some(bisher) => unterzeichner == bisher,
    };
    if !darf {
        return Err(TransitionError::NichtDasAuszahlungskonto);
    }
    state.auszahlung.insert(*miner, konto);
    Ok(())
}

/// Meldet einen Miner an oder ändert seine Hardware-Klasse (Punkt 40, 3a).
///
/// # ⚑ Wer darf
///
/// Nur der Miner selbst: Der Unterzeichner muss der Schlüssel hinter der
/// Kennung sein. Kennung und Adresse sind verschiedene Typen über
/// denselben Bytes, deshalb der Vergleich über die Bytes; dasselbe
/// Muster wie bei [`auszahlungskonto_eintragen`].
///
/// **Anders als beim Auszahlungskonto gibt es hier kein kaltes Konto.**
/// Eine Anmeldung ist keine Vermögensverfügung: Wer den heißen Schlüssel
/// hat, rechnet ohnehin unter dieser Kennung, und ihn daran zu hindern,
/// sich anzumelden, schützte nichts.
///
/// # ⚑ Die Zone ist eine Angabe, und sie steht hier statt im Gossip
///
/// Sie entscheidet, in welchem Topf ein Miner gemischt wird
/// (Entscheidung 3b vom 2026-09-01). Wer eine falsche nennt, wird nicht
/// ertappt; **vorwärts bestraft es sich selbst**, denn er bremst die
/// Zone, in die er sich setzt, und die Vergütung folgt der Arbeit.
/// Rückwärts nicht, und das ist Fund 108.
///
/// **Anders als `NodeMetadata::region` steht sie im Konsenszustand**,
/// ist also für jeden Leser dieselbe. Das ist der eigentliche Gewinn:
/// nicht Wahrheit, sondern Gleichheit.
///
/// # ⚑ Die Registrierungsepoche setzt die Kette, nicht der Antragsteller
///
/// Sie ist die **laufende** Epoche des Zustands und kein Feld aus der
/// Anweisung. Ein selbst gewähltes Datum wäre eine Behauptung, und der
/// Registrierungsschluss (Epoche `e-2`, Anhang A.2) soll gerade
/// verhindern, dass sich jemand kurzfristig anmeldet, um eine Zuteilung
/// zu beeinflussen. Wer sein Datum selbst schriebe, hätte den Schluss
/// aufgehoben.
///
/// # Eine bestehende Anmeldung behält ihr Datum
///
/// Wer die Hardware-Klasse ändert, bleibt so alt, wie er ist.
/// ⚑ **Sonst wäre die Klassenänderung ein Weg, den Registrierungsschluss
/// zu umgehen**, und zwar in die falsche Richtung: Ein Wechsel machte
/// den Miner **jünger** und damit für die nächste Zuteilung
/// unqualifiziert; ein Angreifer könnte so einen ehrlichen Miner nicht
/// treffen, wohl aber sich selbst aus einer Zuteilung nehmen, in die er
/// nicht wollte.
pub fn miner_anmelden(
    state: &mut LedgerState,
    unterzeichner: &Address,
    miner: &MinerId,
    hardware: HardwareClass,
    zone: GeoRegion,
    schluessel: myl_types::pq::Doppelschluessel,
    netzadresse: myl_types::latency_attest::PeerIdBytes,
) -> Result<(), TransitionError> {
    if unterzeichner.as_bytes() != miner.as_bytes() {
        return Err(TransitionError::NichtDerMiner);
    }
    // ⚑ **Der Schlüssel muss zur Kennung passen.** Sonst trüge das
    // Register einen fremden Schlüssel unter dieser Kennung, und die
    // Aggregatprüfung eines Pods liefe gegen den falschen.
    //
    // ⚑ **Und damit ist die Anmeldung ihr eigener Besitznachweis**
    // (geprüft 2026-11-15): Unterzeichner, Kennung und Schlüssel hängen
    // über SHA-256 am selben Schlüssel, also ist die Transaktion mit genau
    // ihm unterschrieben. Einen Rogue Key (`g^x · pk_opfer⁻¹`, siehe
    // `myl_types::bls`) kann niemand anmelden, weil niemand unter ihm
    // unterschreiben kann. Das trägt nur, solange keine andere
    // Unterschriftsart dieselben Bytes unterschreibt wie eine Transaktion;
    // jede hat ihr eigenes Präfix (`DST_TRANSAKTION` gegen
    // `DST_PRUEFPUNKT` und die übrigen). Ein eigener Besitznachweis im
    // Register wäre nötig, wenn je Schlüssel ohne diese Transaktion in
    // einen Satz kämen.
    // ⚑ **Seit 2026-12-04 mit dem ML-DSA-Schlüssel** (E8a): Die Kennung
    // folgt aus beiden, und der zweite kommt aus der Transaktion selbst
    // (`Transaktion::pq`, bei einer Anmeldung immer voll), die auch mit ihm unterschrieben ist.
    // Damit trägt dieselbe Überlegung für beide Schlüssel.
    if MinerId::aus_schluessel(&schluessel.kennschluessel()) != *miner {
        return Err(TransitionError::SchluesselPasstNicht);
    }
    // ⚑ **Die Netzadresse muss ein Schlüssel sein** (Fund 701, 2026-11-11):
    // Rund die Hälfte aller Folgen von 32 Bytes ist kein Punkt der Kurve.
    // Die Kette nahm sie an, der Knoten fand daraus keine `PeerId`, und der
    // Miner stand im Register, in Pods und im Stimmsatz, ohne dass ihn
    // jemand erreichen konnte. Dieselbe Regel wie im Knoten
    // (`PeerIdBytes::ist_ed25519_punkt`).
    if !netzadresse.ist_ed25519_punkt() {
        return Err(TransitionError::NetzadresseKeinPunkt);
    }
    let seit = state
        .miner
        .get(miner)
        .map(|r| r.registration_epoch)
        .unwrap_or(state.epoch.0);
    state.miner.insert(
        *miner,
        MinerRegistration {
            miner_id: *miner,
            hardware_class: hardware,
            registration_epoch: seit,
            zone,
            schluessel: schluessel.bls,
            netzadresse,
            pq_schluessel: schluessel.pq,
        },
    );
    // Wer wegen Inaktivitaet ruht, kommt mit der Neuanmeldung wieder in
    // Frage (7.8), unter der Wechselgrenze.
    crate::stimmsatz::wieder_bereit(state, miner);
    Ok(())
}

/// Meldet einen Miner ab.
///
/// ⚑ **Und die Abmeldung wirkt sofort, nicht erst zur nächsten
/// Zuteilung.** Wer geht, geht; ihn bis zum Epochenwechsel in der Liste
/// zu führen hieße, ihn in Pods zu setzen, die er nicht mehr besetzt.
/// Der Registrierungsschluss schützt die Zuteilung vor **Zugängen**, die
/// sie beeinflussen wollen, nicht vor Abgängen.
///
/// ⛔️ **Das Auszahlungskonto bleibt eingetragen, und das ist Absicht**
/// (Festlegung des Projektinhabers vom 2026-10-27). Würde es mit der
/// Anmeldung gelöscht, könnte ein Dieb mit dem heissen Schlüssel abmelden,
/// sich mit derselben Kennung neu anmelden und als „erste Eintragung“ sein
/// eigenes Konto setzen. Wer bestohlen wurde, meldet sich mit einem
/// **neuen** Konsensschlüssel an. Probe:
/// `abmelden_und_neu_anmelden_leitet_den_ertrag_nicht_um`.
pub fn miner_abmelden(
    state: &mut LedgerState,
    unterzeichner: &Address,
    miner: &MinerId,
) -> Result<(), TransitionError> {
    if unterzeichner.as_bytes() != miner.as_bytes() {
        return Err(TransitionError::NichtDerMiner);
    }
    if state.miner.remove(miner).is_none() {
        return Err(TransitionError::MinerUnbekannt);
    }
    Ok(())
}

/// ⛔️ **So weit voraus darf eine Zusage gelten** (2026-10-30, die Klasse
/// von Fund 144): Je Miner bleibt von den geltenden nur die jüngste, die
/// künftigen aber waren unbegrenzt; ein Miner konnte je Gebühr eine weitere
/// für jetzt+1, +2 … stapeln, in einer Sammlung, die jeder zustandslose
/// Knoten ganz hält. Der Knoten selbst sagt für die nächste Epoche zu; mit
/// diesem Vorlauf bleiben je Miner höchstens neun Einträge.
pub const ZUSAGE_VORLAUF_EPOCHEN: u64 = 8;

/// Nimmt eine Kapazitätszusage auf (Stufe 4 des Dispatchers, 2026-10-21).
///
/// **Vier Schritte, billig vor teuer:** Der Einreichende ist der Halter; er
/// ist angemeldet; die Zusage besteht ihre Prüfung (künftige Epoche, Form der
/// Modelle) unter dem **registrierten** Schlüssel; dann wird sie eingereiht.
/// Eine Zusage für dieselbe Epoche ersetzt die frühere; überholte, deren
/// Nachfolgerin schon gilt, fallen weg.
pub fn zusage_einreichen(
    state: &mut LedgerState,
    unterzeichner: &Address,
    zusage: &myl_types::zusage::Kapazitaetszusage,
) -> Result<(), TransitionError> {
    if unterzeichner.as_bytes() != zusage.halter.as_bytes() {
        return Err(TransitionError::NichtDerMiner);
    }
    let Some(reg) = state.miner.get(&zusage.halter) else {
        return Err(TransitionError::MinerUnbekannt);
    };
    if zusage.ab_epoche.0 > state.epoch.0.saturating_add(ZUSAGE_VORLAUF_EPOCHEN) {
        return Err(TransitionError::ZusageUngueltig);
    }
    // ⚑ **Gegen das Podmodell** (6.6, 2026-10-22): nur das Modell des
    //   Netzes, höchstens seine Ebenen samt Kopf. Ohne Podmodell gilt nur
    //   eine Zusage ohne Modelle, also reiner Speicher.
    match &state.podmodell {
        Some(pm) => zusage.pruefen_im_netz(&reg.kennschluessel(), state.epoch, pm),
        None if zusage.modelle.is_empty() => zusage.pruefen(&reg.kennschluessel(), state.epoch),
        None => Err(myl_types::zusage::Zusagefehler::ModellNichtImNetz),
    }
    .map_err(|_| TransitionError::ZusageUngueltig)?;
    let jetzt = state.epoch;
    let liste = state.zusagen.entry(zusage.halter).or_default();
    liste.retain(|z| z.ab_epoche != zusage.ab_epoche);
    liste.push(zusage.clone());
    liste.sort_by_key(|z| z.ab_epoche);
    // Von denen, die schon gelten, bleibt nur die jüngste.
    let geltende = liste.iter().filter(|z| z.ab_epoche <= jetzt).count();
    if geltende > 1 {
        liste.drain(..geltende - 1);
    }
    Ok(())
}

/// **Die Zusage, die für `miner` in `epoche` gilt**: die jüngste mit
/// `ab_epoche ≤ epoche`, oder `None`.
pub fn geltende_zusage<'a>(
    state: &'a LedgerState,
    miner: &MinerId,
    epoche: EpochId,
) -> Option<&'a myl_types::zusage::Kapazitaetszusage> {
    // ⚑ **Eine Fristsperre nimmt die Zusage für eine Epoche weg** (6.8):
    //   Der Miner kommt in dieser Epoche in keinen Pod.
    if state.fristsperren.get(miner) == Some(&epoche) {
        return None;
    }
    state.zusagen.get(miner)?.iter().rev().find(|z| z.ab_epoche <= epoche)
}

/// **Was `miner` in `epoche` für das Podmodell zusagt**, oder `None`: ohne
/// Podmodell, ohne geltende Zusage oder ohne Eintrag für dieses Modell.
/// Das ist die Eingabe der Pod-Bildung und des Schnitts.
pub fn modellzusage_der_epoche(
    state: &LedgerState,
    miner: &MinerId,
    epoche: EpochId,
) -> Option<myl_types::zusage::Modellzusage> {
    let pm = state.podmodell?;
    geltende_zusage(state, miner, epoche)?.modell(&pm.abdruck).copied()
}

/// Was die Kette über den Pod eines Gemeldeten weiß, abgeleitet aus
/// Zuteilung und Schnitt der laufenden Epoche (der Ledger kennt beide
/// nicht; der Knoten rechnet sie, wie die Strafsätze).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fristkontext {
    /// Alle Mitglieder des Pods: Positionen und Reserve.
    pub mitglieder: Vec<MinerId>,
    /// Wie viele Ebenen der Gemeldete in dieser Epoche rechnet.
    pub ebenen: u32,
    /// Trägt er den Kopf?
    pub mit_kopf: bool,
}

/// **Nimmt eine Fristmeldung auf** (6.8, Festlegung des Projektinhabers vom
/// 2026-10-22): Ein Mitglied hat seinen Bereich langsamer gerechnet, als es
/// zugesagt hat.
///
/// Geprüft wird billig vor teuer: die laufende Epoche; der Einreichende
/// ist ein Zeuge; Gemeldeter und Zeugen sind Mitglieder des Pods, kein
/// Zeuge doppelt, keiner der Gemeldete; dann je Zeugnis die Unterschrift
/// unter dem registrierten Schlüssel und die Zahl gegen die Frist
/// ([`myl_types::zusage::Modellzusage::frist_us`], der Kopf mit
/// `kopf_zeit` Ebenenzeiten). ⚑ **Es zählen nur Zeugnisse über der
/// Frist**, und es braucht davon eine Mehrheit der übrigen Mitglieder
/// ([`myl_types::gegenzeichnung::mindestzeichner`]).
///
/// Die Folge: Die Zusage des Gemeldeten gilt in der nächsten Epoche nicht,
/// und sein Konto bekommt einen Verstoß.
pub fn fristverstoss_einreichen(
    state: &mut LedgerState,
    unterzeichner: &Address,
    meldung: &myl_types::fristmeldung::Fristmeldung,
    kontext: &Fristkontext,
) -> Result<(), TransitionError> {
    use myl_types::fristmeldung::ZEUGNISSE_HOECHSTENS;
    let ungueltig = TransitionError::FristmeldungUngueltig;
    if meldung.epoche != state.epoch || meldung.zeugnisse.len() > ZEUGNISSE_HOECHSTENS {
        return Err(ungueltig);
    }
    let gemeldeter = meldung.gemeldeter;
    if !kontext.mitglieder.contains(&gemeldeter) || kontext.ebenen == 0 {
        return Err(ungueltig);
    }
    if !meldung.zeugnisse.iter().any(|z| z.zeuge.as_bytes() == unterzeichner.as_bytes()) {
        return Err(TransitionError::NichtDerMiner);
    }
    let naechste = EpochId(state.epoch.0.saturating_add(1));
    if state.fristsperren.get(&gemeldeter) == Some(&naechste) {
        return Err(TransitionError::FristBereitsGemeldet);
    }
    let pm = state.podmodell.ok_or(TransitionError::FristmeldungUngueltig)?;
    let zusage = modellzusage_der_epoche(state, &gemeldeter, state.epoch).ok_or(TransitionError::FristmeldungUngueltig)?;
    let ebenen = kontext.ebenen + if kontext.mit_kopf { pm.kopf_zeit } else { 0 };
    let frist = zusage.frist_us(ebenen);
    let mut gesehen = std::collections::BTreeSet::new();
    let mut ueber = 0usize;
    for z in &meldung.zeugnisse {
        if z.zeuge == gemeldeter || !kontext.mitglieder.contains(&z.zeuge) || !gesehen.insert(z.zeuge) {
            return Err(ungueltig);
        }
        let Some(reg) = state.miner.get(&z.zeuge) else {
            return Err(ungueltig);
        };
        if !z.ist_vom_zeugen(&reg.kennschluessel(), meldung) {
            return Err(ungueltig);
        }
        if z.gemessen_us > frist {
            ueber += 1;
        }
    }
    if ueber < myl_types::gegenzeichnung::mindestzeichner(kontext.mitglieder.len()) {
        return Err(ungueltig);
    }
    let jetzt = state.epoch;
    state.fristsperren.retain(|_, e| *e >= jetzt);
    state.fristsperren.insert(gemeldeter, naechste);
    state.verstoss_vermerken(&Address::new(*gemeldeter.as_bytes()));
    Ok(())
}

/// Die angemeldeten Miner in kanonischer Ordnung.
///
/// ⚑ **Kanonisch, weil daran die Pod-Bildung hängt.** Eine
/// `BTreeMap` liefert ihre Schlüssel sortiert; eine `HashMap` täte es
/// nicht, und zwei Knoten kämen zu verschiedenen Zuteilungen, ohne dass
/// etwas kaputt wäre.
pub fn angemeldete_miner(state: &LedgerState) -> Vec<MinerRegistration> {
    state.miner.values().cloned().collect()
}

// ⚑ **`arbeitsverteilung_setzen` ist am 2026-09-03 entfernt worden**
// (Fund 161). Es war keine `Anweisung`-Variante, sondern eine nackte
// Methode, die den Zustand direkt mutierte, ausserhalb jeder
// Blockanwendung: Auf einem echten Knoten aufgerufen, hätte sie die
// Zustandswurzel sofort von jeder anderen getrennt. Die Gewichte, die
// sie trug, werden seither **gerechnet**, nicht gesetzt:
// `myl_tokenomics::vtfe::arbeitsverteilung_probe`.

/// Nimmt ein PoI-Bündel in die laufende Epoche auf (Punkt 40, Glied 1).
///
/// # Was hier geprüft wird
///
/// **Fünf Schritte, billig vor teuer:**
///
/// 1. Der Einreichende ist ein **angemeldeter Miner**.
/// 2. Das Bündel gehört zur **laufenden** Epoche.
/// 3. Für diesen Pod liegt in dieser Epoche **noch keines** vor.
/// 4. Der Einreichende ist der **Koordinator** dieses Pods.
/// 5. Das **Aggregat** gilt unter **allen** Mitgliedsschlüsseln.
///
/// # ⚑ Fund 144: Bis zum 2026-09-02 waren es drei
///
/// Mitgliedschaft, Koordinator und Aggregatsignatur wurden hier
/// **nicht** geprüft, sondern erst beim Epochenabschluss, also eine
/// ganze Epoche später. Die vollständige Prüfung gab es im Baum sogar
/// zweimal, und die vollständige Hälfte war die **ungenutzte**:
/// `myl_consensus::poi::PoIRegistry::submit` prüft alle fünf Schritte
/// und hatte außerhalb von Tests keinen einzigen Aufrufer.
///
/// ⚑ **Die Folge war Zustandswachstum, nicht nur eine späte Prüfung.**
/// `state.buendel` ist nach `PodId` geschlüsselt, und die Kennung wählt
/// der Einreichende frei: Jeder angemeldete Miner konnte den Zustand bis
/// zur Blockgrenze mit Bündeln für **erfundene** Pods füllen, rund 212
/// Bytes je Stück, und jedes davon steckte bis zum Epochenwechsel in
/// jeder Zustandswurzel.
///
/// # ⚑ Woher die Mitglieder kommen, und woher nie
///
/// **Aus der Zuteilung des Schedulers, nie aus dem Bündel.** Wer sie
/// aus dem Bündel nähme, ließe den Einreichenden bestimmen, gegen
/// welche Schlüssel geprüft wird, und die Prüfung prüfte nichts.
///
/// Der Aufrufer schlägt den Pod zu `buendel.pod` in der Zuteilung nach
/// und übergibt, was dort steht. **Er kann das nicht umgehen:** Ein
/// erfundener Mitgliedersatz besteht Schritt 5 nur, wenn seine Inhaber
/// unterschrieben haben, und dann sind es keine erfundenen.
///
/// # Warum die Botschaft nicht hier gebaut wird
///
/// Sie steht in [`myl_types::poi_botschaft`], zusammen mit dem Typ, den
/// sie kodiert. Eine zweite Kodierung wäre eine zweite Meinung darüber,
/// was unterschrieben wurde.
pub fn buendel_einreichen(
    state: &mut LedgerState,
    unterzeichner: &Address,
    buendel: PoIBundle,
    koordinator: &MinerId,
    mitglieder: &[(MinerId, myl_types::bls::BlsPublicKey)],
) -> Result<(), TransitionError> {
    let kennung = MinerId::new(*unterzeichner.as_bytes());
    if !state.miner.contains_key(&kennung) {
        return Err(TransitionError::MinerUnbekannt);
    }
    if buendel.epoch != state.epoch {
        return Err(TransitionError::FremdeEpoche {
            buendel: buendel.epoch,
            laufend: state.epoch,
        });
    }
    if state.buendel.contains_key(&buendel.pod) {
        return Err(TransitionError::BuendelExistiert);
    }
    // ⚑ **Nur der Koordinator reicht ein.** Sonst könnte jedes
    // Mitglied dasselbe Bündel einreichen, und die Dublettensperre
    // entschiede nach Reihenfolge statt nach Zuständigkeit.
    if kennung != *koordinator {
        return Err(TransitionError::NichtKoordinator);
    }
    // ⚑ **Ein leerer Mitgliedersatz gilt nie.** `fast_aggregate_verify`
    // weist ihn selbst ab, aber eine eigene Ablehnung sagt, was fehlt,
    // statt „Signatur ungültig" zu melden, wenn gar keine geprüft
    // werden konnte.
    if mitglieder.is_empty() {
        return Err(TransitionError::PodOhneMitglieder);
    }
    // ⚑ **Die Liste der Sitzungen muss gelten** (Stufe 1 je Sitzung,
    // 2026-11-16), vor der teuren Signaturprüfung: Nach ihr rechnet die
    // Kette am Wechsel ab, und die Summe bindet sie an die Segmentzahl,
    // aus der die Stichprobe zieht. Leer gilt (keine Liste).
    if myl_types::sitzungsliste_pruefen(&buendel.sitzungen, buendel.segmente).is_err() {
        return Err(TransitionError::SitzungslisteUngueltig);
    }
    // ⚑ **Der Deckel je Bündel** (2026-11-23), ebenfalls vor der Signatur:
    //   Ohne ihn konnte ein Pod sein Bündel so groß machen, dass es der
    //   Stichprobe entging.
    if buendel.segmente > myl_types::MAX_SEGMENTE_JE_BUENDEL {
        return Err(TransitionError::ZuVieleSegmente);
    }
    let schluessel: Vec<myl_types::bls::BlsPublicKey> =
        mitglieder.iter().map(|(_, k)| *k).collect();
    let botschaft = myl_types::poi_botschaft::bundle_message(&buendel);
    if !myl_types::bls::fast_aggregate_verify(
        &schluessel,
        &botschaft,
        &buendel.aggregate_sig.as_aggregate(),
    ) {
        return Err(TransitionError::AggregatUngueltig);
    }
    state.buendel.insert(buendel.pod, buendel);
    Ok(())
}

/// Was der Plan von einem Trainingssegment verlangt.
///
/// ⚑ **Der Ledger rechnet den Plan nicht selbst aus**, denn
/// `myl-scheduler` hängt an ihm und nicht umgekehrt. Dieselbe
/// Arbeitsteilung wie bei `koordinator` und `mitglieder` in
/// [`buendel_einreichen`]: Der Aufrufer legt vor, der Übergang prüft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segmentvorgabe {
    /// Der Datenstand, den der Plan diesem Pod zugewiesen hat.
    pub charge: myl_types::hash::Hash,
    /// Die Modellfassung, an der gearbeitet wird.
    pub modell_version: myl_types::ids::MerkleRoot,
    /// Zähler der Lernrate.
    pub lr_zaehler: i64,
    /// Nenner der Lernrate.
    pub lr_nenner: i64,
}

/// `TrainingssegmentEinreichen`: Ein Pod liefert seine Trainingsarbeit ab.
///
/// # ⚑ Was hier geprüft wird, und warum jede Prüfung nötig ist
///
/// 1. **Der Unterzeichner ist ein angemeldeter Miner** und der
///    **Koordinator** dieses Pods. Sonst reichte jedes Mitglied
///    dasselbe Segment ein, und die Dublettensperre entschiede nach
///    Reihenfolge statt nach Zuständigkeit.
/// 2. **Der Pod war zum Training bestellt.** Das ist die Kernprüfung:
///    Ohne sie könnte jeder Pod Arbeit einreichen, die er sich selbst
///    ausgesucht hat, und die ganze Begründung der VRF-Zuweisung fiele.
/// 3. **Noch kein Segment für diesen Pod**, wie bei den Bündeln.
/// 4. **Das Segment ist in sich schlüssig** (`Trainingssegment::pruefen`).
/// 5. **Charge, Modellfassung und Lernrate stimmen mit dem Plan
///    überein.** Ein Pod, der seine eigene Lernrate wählte, wählte
///    seinen eigenen Arbeitsaufwand; einer, der seine eigene Charge
///    wählte, wählte die Datenzusammensetzung des Modells.
/// 6. **Die Aggregatsignatur gilt** unter den Mitgliedsschlüsseln.
///
/// # ⚑ Was hier **nicht** geprüft wird
///
/// Ob das `delta_commitment` das Ergebnis einer richtigen Rechnung ist.
/// Das kann der Konsens nicht sehen und soll er auch nicht: Dafür gibt
/// es die Redundanz und die Bisektion, genau wie bei der Inferenz. Der
/// Übergang stellt fest, dass **jemand Zuständiges etwas Wohlgeformtes
/// zum richtigen Auftrag** abgeliefert hat.
#[allow(clippy::too_many_arguments)]
pub fn trainingssegment_einreichen(
    state: &mut LedgerState,
    unterzeichner: &Address,
    pod: myl_types::ids::PodId,
    segment: myl_types::trainingssegment::Trainingssegment,
    bestellt: bool,
    koordinator: &MinerId,
    mitglieder: &[(MinerId, myl_types::bls::BlsPublicKey)],
    vorgabe: &Segmentvorgabe,
) -> Result<(), TransitionError> {
    let kennung = MinerId::new(*unterzeichner.as_bytes());
    if !state.miner.contains_key(&kennung) {
        return Err(TransitionError::MinerUnbekannt);
    }
    if kennung != *koordinator {
        return Err(TransitionError::NichtKoordinator);
    }
    if !bestellt {
        return Err(TransitionError::NichtZumTrainingBestellt);
    }
    if state.trainingssegmente.contains_key(&pod) {
        return Err(TransitionError::SegmentExistiert);
    }
    segment.pruefen().map_err(TransitionError::SegmentUnbrauchbar)?;
    if segment.charge != vorgabe.charge {
        return Err(TransitionError::SegmentWeichtAb("charge"));
    }
    if segment.modell_version != vorgabe.modell_version {
        return Err(TransitionError::SegmentWeichtAb("modell_version"));
    }
    if segment.lr_zaehler != vorgabe.lr_zaehler || segment.lr_nenner != vorgabe.lr_nenner {
        return Err(TransitionError::SegmentWeichtAb("lernrate"));
    }
    if mitglieder.is_empty() {
        return Err(TransitionError::PodOhneMitglieder);
    }
    let schluessel: Vec<myl_types::bls::BlsPublicKey> =
        mitglieder.iter().map(|(_, k)| *k).collect();
    // ⚑ **Ein Segment traegt eine Unterschrift je Mitglied**, anders als
    // ein PoI-Buendel, das ein fertiges Aggregat traegt.
    // `Trainingssegment::pruefen` verlangt `signaturen.len() ==
    // pod_pfad.len()`, und diese Form bleibt: Sie sagt, **wer** haftet,
    // und laesst spaeter eine Teilbesetzung zu, die ein fertiges
    // Aggregat nicht hergibt.
    //
    // ⚑ **Geprueft wird trotzdem nur einmal.** Alle unterschreiben
    // dieselbe Botschaft, also lassen sich die Signaturen zu einer
    // zusammenfassen und mit `fast_aggregate_verify` in **einem**
    // Pairing pruefen. Sie einzeln zu pruefen kostete das Sechsfache und
    // saehe genauso aus.
    if segment.signaturen.len() != schluessel.len() {
        return Err(TransitionError::AggregatUngueltig);
    }
    let Ok(aggregat) = myl_types::bls::aggregate_signatures(&segment.signaturen) else {
        return Err(TransitionError::AggregatUngueltig);
    };
    let botschaft = segment.botschaft();
    if !myl_types::bls::fast_aggregate_verify(&schluessel, &botschaft, &aggregat) {
        return Err(TransitionError::AggregatUngueltig);
    }
    state.trainingssegmente.insert(pod, segment);
    Ok(())
}

/// Die Trainingssegmente der laufenden Epoche, in kanonischer Ordnung.
pub fn trainingssegmente_der_epoche(
    state: &LedgerState,
) -> Vec<myl_types::trainingssegment::Trainingssegment> {
    state.trainingssegmente.values().cloned().collect()
}

/// Räumt die Trainingssegmente der abgerechneten Epoche weg.
///
/// ⚑ **Aus demselben Grund wie bei den Bündeln:** Ohne dies wüchse der
/// Zustand unbegrenzt und Entscheidung D7 wäre gebrochen. Die Historie
/// steht in den Blöcken.
pub fn trainingssegmente_leeren(state: &mut LedgerState) -> usize {
    let n = state.trainingssegmente.len();
    state.trainingssegmente.clear();
    n
}

/// Hinterlegt `betrag` als Einsatz (Punkt B11).
///
/// # ⚑ Warum es das bis zum 2026-09-02 nicht gab (Fund 145)
///
/// `staked` stand seit Langem im Zustand, und der ganze wirtschaftliche
/// Sicherheitsbau hing daran. **Nur schrieb es niemand**, also war es
/// im Betrieb immer null, also schlachtete [`apply_verdict`] immer
/// null, also hatte `MindestStake` nichts zu begrenzen.
///
/// # Was hier geprüft wird
///
/// - Der Betrag ist nicht null.
/// - Das **verfügbare** Guthaben deckt ihn.
///
/// ⚑ **Sofort wirksam, ohne Frist.** Wer haften will, darf das ohne
/// Wartezeit; die Frist steht auf der anderen Seite, beim Abziehen.
pub fn einsatz_hinterlegen(
    state: &mut LedgerState,
    wer: &Address,
    betrag: u64,
) -> Result<(), TransitionError> {
    if betrag == 0 {
        return Err(TransitionError::ZeroAmount);
    }
    let konto = state.account(wer);
    if konto.balance < betrag {
        return Err(TransitionError::InsufficientBalance {
            available: konto.balance,
            required: betrag,
        });
    }
    let k = state.account_mut(wer);
    k.balance -= betrag;
    k.staked += betrag;
    let jetzt = k.staked;
    state.einsatz_spiegeln(wer, jetzt);
    Ok(())
}

/// Kündigt `betrag` vom hinterlegten Einsatz (Punkt B11).
///
/// Der Betrag verlässt `staked` und liegt bis zur Freigabe-Epoche in
/// [`AccountState::gekuendigt`].
///
/// ⚑ **Er haftet dort weiter.** Die Frist verschiebt die Auszahlung,
/// sie beendet die Haftung nicht; siehe
/// [[`crate::einsatz::schlachtbar`]]. Andernfalls wäre die
/// Kündigung der Fluchtweg, den die Frist gerade schliessen soll.
///
/// # Was hier geprüft wird
///
/// - Der Betrag ist nicht null.
/// - Der hinterlegte Einsatz deckt ihn.
/// - Das Konto hat nicht zu viele offene Kündigungen.
///
/// **Kündigungen derselben Freigabe-Epoche werden zusammengelegt.** Das
/// ist die Schranke, die den Zustand begrenzt: höchstens ein Eintrag je
/// Epoche.
pub fn einsatz_kuendigen(
    state: &mut LedgerState,
    wer: &Address,
    betrag: u64,
) -> Result<u64, TransitionError> {
    if betrag == 0 {
        return Err(TransitionError::ZeroAmount);
    }
    let konto = state.account(wer);
    if konto.staked < betrag {
        return Err(TransitionError::EinsatzReichtNicht {
            verfuegbar: konto.staked,
            verlangt: betrag,
        });
    }
    let frei_ab = crate::einsatz::freigabe_epoche(state.epoch.0);
    let schon_da = konto.gekuendigt.contains_key(&frei_ab);
    if !schon_da && konto.gekuendigt.len() >= crate::einsatz::MAX_OFFENE_KUENDIGUNGEN {
        return Err(TransitionError::ZuVieleKuendigungen {
            offen: konto.gekuendigt.len(),
        });
    }
    let k = state.account_mut(wer);
    k.staked -= betrag;
    *k.gekuendigt.entry(frei_ab).or_insert(0) += betrag;
    let jetzt = k.staked;
    state.einsatz_spiegeln(wer, jetzt);
    Ok(frei_ab)
}

/// Holt fälligen gekündigten Einsatz ins Guthaben (Punkt B11).
///
/// Gibt zurück, wie viel geholt wurde.
///
/// # ⚑ Warum das eine eigene Anweisung ist
///
/// Freigewordenen Einsatz beim Epochenwechsel automatisch
/// zurückzubuchen hiesse, **jedes Konto in jeder Epoche anzufassen**:
/// eine Arbeit in der Grösse des Netzes für einen Vorgang, der einzelne
/// betrifft. Wer sein Geld will, holt es.
pub fn einsatz_abholen(
    state: &mut LedgerState,
    wer: &Address,
) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    let konto = state.account(wer);
    let summe = crate::einsatz::faellig(&konto.gekuendigt, jetzt);
    if summe == 0 {
        return Err(TransitionError::NichtsFaellig);
    }
    let k = state.account_mut(wer);
    k.gekuendigt.retain(|frei_ab, _| *frei_ab > jetzt);
    k.balance += summe;
    Ok(summe)
}

/// Die Bündel der laufenden Epoche in kanonischer Ordnung.
pub fn buendel_der_epoche(state: &LedgerState) -> Vec<PoIBundle> {
    state.buendel.values().cloned().collect()
}

/// Leert die Bündel, weil die Epoche abgerechnet ist.
///
/// ⚑ **Ohne diesen Aufruf wächst der Zustand unbegrenzt**, und
/// Entscheidung D7 wäre gebrochen. Er gehört in denselben Zug wie der
/// Epochenabschluss; **die Historie steht in den Blöcken**, nicht hier.
///
/// Gibt zurück, wie viele geleert wurden, damit ein Aufrufer die Zahl
/// protokollieren kann statt sie zu raten.
pub fn buendel_leeren(state: &mut LedgerState) -> usize {
    let n = state.buendel.len();
    state.buendel.clear();
    n
}

/// Schreibt geprägte MYL einem Konto gut.
///
/// # ⚑ Die einzige Stelle, an der MYL entsteht
///
/// Jeder andere Übergang schiebt Guthaben oder vernichtet es;
/// hier allein wächst die Menge. Das ist der Grund, aus dem diese
/// Funktion so klein ist und keine Bedingung selbst prüft: **Wer prägen
/// darf und wie viel, entscheidet die Wirtschaftsrechnung**
/// (`myl_tokenomics::ausschuettung`), nicht das Kontenbuch. Ein Ledger,
/// das die Prägeformel kennte, hätte zwei Orte für dieselbe Wahrheit.
///
/// Bis zum 2026-08-31 gab es sie nicht. Der Burn wurde gezählt, der
/// geglättete Wert fortgeschrieben, die Prägung gerechnet, und dann
/// endete der Weg: **Es gab keinen Übergang, der ein Konto erhöht.**
///
/// # Was geprüft wird
///
/// Ein Betrag von null ist ein Fehler, kein Nichtstun: Wer null prägt,
/// hat sich verrechnet, und ein stiller Erfolg verdeckt das. Ein
/// Überlauf gibt [`TransitionError::Overflow`] zurück, statt zu sättigen;
/// gesättigte Prägung wäre stillschweigend eine andere Geldmenge.
pub fn praegen(
    state: &mut LedgerState,
    konto: &Address,
    betrag: u64,
) -> Result<(), TransitionError> {
    if betrag == 0 {
        return Err(TransitionError::ZeroAmount);
    }
    let neu = state
        .account(konto)
        .balance
        .checked_add(betrag)
        .ok_or(TransitionError::Overflow)?;
    state.account_mut(konto).balance = neu;
    Ok(())
}

/// ⚑ **Höchstens so viele vorgemerkte Auszahlungen bucht ein Block**
/// (verteilte Ausschüttung, 2026-10-30). Ein Block berührt damit höchstens so viele Konten aus
/// Ausschüttungen, und sein Zeuge bleibt begrenzt; eine Million Miner sind
/// nach rund 245 Blöcken bezahlt.
pub const AUSZAHLUNGEN_JE_BLOCK: usize = 4096;

/// Merkt `betrag` für `konto` vor (zusammengefasst je Konto).
pub fn auszahlung_vormerken(state: &mut LedgerState, konto: &Address, betrag: u64) {
    if betrag > 0 {
        let e = state.auszahlungen_offen.entry(*konto).or_insert(0);
        *e = e.saturating_add(betrag);
    }
}

/// ⚑ **Bucht höchstens `hoechstens` vorgemerkte Auszahlungen**, nach Adresse,
/// und liefert, wie viele es waren. Gebucht wird wie `praegen` (das Geld
/// ist mit der Vormerkung entstanden oder aus dem Bestand der Treasury
/// genommen); ein Überlauf, der bei `u64` praktisch nicht vorkommt, kappt.
pub fn auszahlungen_buchen(state: &mut LedgerState, hoechstens: usize) -> usize {
    let faellig: Vec<(Address, u64)> = state.auszahlungen_offen.iter().take(hoechstens).map(|(a, b)| (*a, *b)).collect();
    for (konto, betrag) in &faellig {
        state.auszahlungen_offen.remove(konto);
        let k = state.account_mut(konto);
        k.balance = k.balance.saturating_add(*betrag);
    }
    faellig.len()
}

/// Wohin dieser Miner bezahlt wird, falls er es gesagt hat.
///
/// ⚑ **`None` heißt: kein Anteil.** Wer nichts eingetragen hat, wird bei
/// der Verteilung übergangen und sein Gewicht zählt nicht. So sammelt
/// sich nie ein Ertrag unter einem heißen Schlüssel an, und der Fehler
/// fällt sofort auf, weil nichts ankommt.
pub fn auszahlungskonto(state: &LedgerState, miner: &MinerId) -> Option<Address> {
    state.auszahlung.get(miner).copied()
}

/// Nimmt einen Gegenstand in das Speicherregister auf.
///
/// # Was geprüft wird, und in welcher Reihenfolge
///
/// Erst die **Ablage**: Wissensklassen gehören nicht einzeln in den
/// Zustand (STORAGE D7). Dann die **Wurzel**, dann die **Doppelung**.
/// Die Reihenfolge benennt den grundsätzlichen Einwand zuerst; ein
/// Wissensstück soll nicht erst an einer Doppelung scheitern und dann
/// beim zweiten Versuch an der Ablage.
///
/// # ⚑ Kein Guthaben, und das ist kein Vergessen
///
/// Ein Eintrag trägt hier **kein** Speicherguthaben. Jede Art mit
/// [`myl_types::gegenstand::Ablage::Direkt`] ist
/// [`myl_types::gegenstand::Finanzierung::Treasury`]: Was unmittelbar im
/// Zustand steht, trägt die Allgemeinheit, und was ein Einleger
/// bezahlt, läuft über die Wurzel. Ein Test in `myl-types` hält diesen
/// Zusammenhang fest, damit eine künftig ergänzte Art nicht still in die
/// Lücke fällt.
pub fn speicher_aufnehmen(
    state: &mut LedgerState,
    manifest: Manifest,
    wurzel: MerkleRoot,
) -> Result<(), TransitionError> {
    if manifest.art.ablage() != Ablage::Direkt {
        return Err(TransitionError::GegenstandUeberWurzel);
    }
    if manifest.wurzel != wurzel {
        return Err(TransitionError::WurzelPasstNicht);
    }
    if state.speicher.contains_key(&wurzel) {
        return Err(TransitionError::GegenstandExistiert);
    }
    state.speicher.insert(wurzel, manifest);
    Ok(())
}

/// Nimmt einen Gegenstand aus dem Register.
///
/// Für ausgemusterte Modellfassungen. **Ein Governance-Akt**, kein
/// Vorgang eines einzelnen Halters: Was hier verschwindet, findet ein
/// beitretender Miner nicht mehr.
pub fn speicher_entfernen(
    state: &mut LedgerState,
    wurzel: &MerkleRoot,
) -> Result<Manifest, TransitionError> {
    state
        .speicher
        .remove(wurzel)
        .ok_or(TransitionError::GegenstandUnbekannt)
}

/// Räumt Sessions weg, deren Fenster länger als
/// [`SITZUNG_NACHFRIST`] Epochen zurückliegt, und liefert sie.
///
/// **Ein Übergang und kein Nebenher.** Würde beim Lesen aufgeräumt,
/// hinge der Zustand daran, wer wann gelesen hat; dieselbe Lehre wie
/// bei der Verstoßhistorie.
///
/// ⚑ **Aus den Ablauffächern** (Skalierung, 2026-10-29): Gelesen werden
/// nur die Fächer der Epochen seit dem letzten Aufräumen, nicht alle
/// Sitzungen. Bis hierher lief ein `retain` über alle; bei einer
/// Milliarde Teilnehmern je Epoche ein Durchlauf über den ganzen Bestand.
pub fn sitzung_aufraeumen(state: &mut LedgerState) -> Vec<SitzungId> {
    sitzung_aufraeumen_hoechstens(state, SITZUNGEN_JE_AUFRAEUMEN)
}

/// ⚑ **Höchstens so viele Sitzungen räumt ein Epochenwechsel auf**
/// (zustandslose Validierung, 2026-10-29): Der Rest rückt in das Fach der
/// nächsten Epoche. Ohne Grenze könnte jemand viele Sitzungen mit derselben
/// Ablaufepoche eröffnen und den Zeugen des Wechselblocks über die Grenze
/// der Zeugenstücke treiben; zustandslose Knoten blieben dort hängen. Eine
/// abgelaufene Sitzung gibt ohnehin nichts mehr aus; sie fällt nur später
/// weg.
pub const SITZUNGEN_JE_AUFRAEUMEN: usize = 10_000;

/// ⛔️ **Gebuchte Doppelbelege fallen nach der Sperrfrist weg** (2026-10-30,
/// die Klasse von Fund 144): Bis hierher blieb jeder für immer im kleinen
/// Register, das jeder zustandslose Knoten ganz hält. Gebraucht wird ein
/// Eintrag nur, damit derselbe Widerspruch nicht zweimal schlachtet; ein
/// Beleg, dessen Tat vor der Sperrfrist liegt, wird ohnehin abgewiesen. Die
/// Buchung liegt nie vor der Tat; ist also `gebucht + SPERRFRIST < jetzt`,
/// dann auch die Tat, und der Eintrag schützt nichts mehr. Ein Übergang am
/// Epochenwechsel, nie beim Lesen.
pub fn doppelbelege_aufraeumen(state: &mut LedgerState) {
    let jetzt = state.epoch.0;
    state.doppelbelege.retain(|_, b| b.epoche.saturating_add(crate::einsatz::SPERRFRIST_EPOCHEN) >= jetzt);
}

/// ⚑ **Eine gebuchte Doppelsignatur** (2026-11-03): die Epoche der Buchung,
/// die Schlachtmasse davor und was bisher für sie genommen wurde. Daraus
/// rechnet die Korrelationsstrafe nach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Doppelbuchung {
    /// Die Epoche der Buchung.
    pub epoche: u64,
    /// Was vor der Buchung haftete, hinterlegt und gekündigt.
    pub masse: u64,
    /// Was für diesen Widerspruch genommen wurde, Grundsatz und Zuschlag.
    pub genommen: u64,
}

/// **Nimmt bis zu `betrag` aus der Schlachtmasse von `konto` und
/// verbrennt es** (Zuschlag der Korrelationsstrafe, ohne Kopfgeld). Gibt
/// zurück, was genommen wurde.
pub fn einsatz_verbrennen(state: &mut LedgerState, konto: &Address, betrag: u64) -> u64 {
    let k = state.account_mut(konto);
    let genommen = crate::einsatz::nimm_aus_der_masse(&mut k.staked, &mut k.gekuendigt, betrag);
    let jetzt = k.staked;
    state.einsatz_spiegeln(konto, jetzt);
    genommen
}

/// **Hält die Kündigungen von `konto` bis mindestens `bis` fest**: Wer
/// geschlachtet wurde, haftet für eine spätere Korrelationsstrafe; sonst
/// holte er seinen Einsatz ab, bevor die Mittäter gemeldet sind.
pub fn kuendigungen_festhalten(state: &mut LedgerState, konto: &Address, bis: u64) {
    let k = state.account_mut(konto);
    let frueher: u64 = k.gekuendigt.range(..bis).map(|(_, b)| *b).fold(0u64, |s, b| s.saturating_add(b));
    if frueher > 0 {
        k.gekuendigt.retain(|e, _| *e >= bis);
        let e = k.gekuendigt.entry(bis).or_insert(0);
        *e = e.saturating_add(frueher);
    }
}

/// Wie [`sitzung_aufraeumen`] mit einer anderen Grenze (für Tests).
pub fn sitzung_aufraeumen_hoechstens(state: &mut LedgerState, hoechstens: usize) -> Vec<SitzungId> {
    let jetzt = state.epoch.0;
    let mut weg = Vec::new();
    let mut uebrig = Vec::new();
    let mut arbeit = 0usize;
    for fach in state.sitzungsablauf_bis.saturating_add(1)..=jetzt {
        for id in state.sitzungsablauf.remove(&fach).unwrap_or_default() {
            if arbeit >= hoechstens {
                uebrig.push(id);
                continue;
            }
            // ⚑ **Ein Fach nennt auch Kanäle, die auflösbar werden**
            //   (Entscheidung vom 2026-12-07, Podlauf `lang-s4g`): Steht die
            //   Sitzung noch, löst die Kette nur den Kanal auf. 📌 Vorher
            //   blieb ein abgelaufener Kanal bis zum Wegfall der Sitzung,
            //   [`SITZUNG_NACHFRIST`] Epochen, und sein Rest band die
            //   Deckung des Gateways; neue Kanäle wurden abgewiesen
            //   (`GatewayUngedeckt`).
            let faellig = state.sitzungen.get(&id).map(|s| s.kontrakt.gueltig_bis.0.saturating_add(SITZUNG_NACHFRIST) < jetzt);
            if faellig == Some(false) {
                if crate::getrennt::kanal_abwickeln(state, &id).is_some() {
                    arbeit += 1;
                }
                continue;
            }
            if let Some(s) = state.sitzungen.remove(&id) {
                arbeit += 1;
                // ⚑ Getrennte Kenntnis (2026-12-05): Ein Kanal geht nicht
                //   mit seinen gesperrten Credits unter; der Rest geht an
                //   den Inhaber zurück.
                if let Some(k) = s.kanal {
                    crate::getrennt::rest_zurueck(state, &s.kontrakt.inhaber, &k);
                }
                weg.push(id);
            }
        }
    }
    if !uebrig.is_empty() {
        state.sitzungsablauf.entry(jetzt.saturating_add(1)).or_default().extend(uebrig);
    }
    state.sitzungsablauf_bis = state.sitzungsablauf_bis.max(jetzt);
    weg
}


/// Wendet einen Schuldspruch an, **nachdem** sein Beleg geprüft wurde.
///
/// # ⚑ Warum diese Funktion neben `apply_verdict` steht
///
/// [`apply_verdict`] bewegt Guthaben und fragt nicht, woher das Urteil
/// kommt. Das war richtig, solange es keinen Aufrufer gab, und es war
/// gefährlich, sobald einer entstünde: Ein `Verdict` nennt Täter und
/// Kopfgeldempfänger und trägt **keinen Nachweis** (Fund 192).
///
/// Diese Funktion ist die Naht dazwischen. Sie nimmt den Beleg, prüft
/// ihn, leitet daraus **beides** ab, den Ausgang und wen es trifft, und
/// reicht erst dann weiter.
///
/// ⚑ **Der Beschuldigte wird aus dem Beleg abgeleitet und nicht
/// geglaubt.** Die Anweisung nennt zwar ein Konto, aber die Kennung des
/// Unterzeichners steht im Schlüssel des Belegs; passen sie nicht
/// zusammen, wird abgewiesen. Sonst könnte man einen gültigen Beleg
/// vorlegen und einen Dritten benennen.
pub fn schuldspruch_einreichen(
    state: &mut LedgerState,
    segment: myl_types::ids::SegmentId,
    beleg: &myl_types::schuldbeleg::Belegart,
    beschuldigt: &Address,
    anzeigend: &Address,
    params: &SlashParams,
) -> Result<VerdictEffect, TransitionError> {
    use myl_types::schuldbeleg::Belegart;
    // Billig vor teuer: Zuordnung erst, Kryptografie zuletzt. Eine
    // Signaturprüfung als erste Hürde wäre eine Rechenlast, die jeder
    // mit einem falsch adressierten Beleg auslösen kann.
    if beschuldigt == anzeigend {
        return Err(TransitionError::InvalidParameters);
    }
    let (kennung, outcome) = match beleg {
        Belegart::PrimaerHatGerechnet(b) => (b.unterzeichner(), VerdictOutcome::SlashMiner),
        Belegart::HerausfordererHatAngefochten(b) => (
            myl_types::ids::MinerId::aus_schluessel(&b.schluessel),
            VerdictOutcome::SlashChecker,
        ),
    };
    // ⚑ **Die Kennung des Unterzeichners muss das beschuldigte Konto
    // sein.** Ein Miner ist über seinen Schlüssel an sein Konto
    // gebunden; wer hier nicht prüfte, könnte mit fremdem Beleg einen
    // Dritten schlachten.
    if kennung.as_bytes() != beschuldigt.as_bytes() {
        return Err(TransitionError::BelegPasstNichtZumKonto);
    }
    if !beleg.ist_gueltig() {
        return Err(TransitionError::BelegUngueltig);
    }
    let verdict = Verdict {
        segment_id: segment,
        // ⚑ Bei `SlashMiner` verliert `miner`, bei `SlashChecker` der
        // `checker`; beide Male ist der Verlierer der Beschuldigte.
        miner: if matches!(outcome, VerdictOutcome::SlashMiner) { *beschuldigt } else { *anzeigend },
        checker: if matches!(outcome, VerdictOutcome::SlashMiner) { *anzeigend } else { *beschuldigt },
        outcome,
    };
    apply_verdict(state, &verdict, params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::VERSTOSS_FENSTER;
    use myl_types::ids::EpochId;

    fn adresse(byte: u8) -> Address {
        Address::new([byte; 32])
    }

    fn state_mit_guthaben(addr: &Address, balance: u64, credit_price: u64) -> LedgerState {
        let mut state = LedgerState::genesis(credit_price);
        state.account_mut(addr).balance = balance;
        state
    }

    #[test]
    fn burn_praegt_credits_mit_boden_division() {
        let addr = adresse(1);
        let mut state = state_mit_guthaben(&addr, 1_000, 7);
        // 1000 / 7 = 142 (abgerundet), Rest 6 verbrannt ohne Gegenwert.
        let minted = burn_to_credits(&mut state, &addr, 1_000, EpochId(10)).expect("burn");
        assert_eq!(minted, 142);
        assert_eq!(state.account(&addr).balance, 0);
        assert_eq!(state.account(&addr).credits.len(), 1);
        assert_eq!(state.account(&addr).credits[0].vtfe, 142);
        assert_eq!(state.account(&addr).credits[0].expiry, EpochId(10));
        assert_eq!(state.account(&addr).credits[0].owner, addr);
    }

    #[test]
    fn burn_ohne_deckung_wird_abgelehnt() {
        let addr = adresse(1);
        let mut state = state_mit_guthaben(&addr, 50, 7);
        let davor = state.commitment();
        assert_eq!(
            burn_to_credits(&mut state, &addr, 100, EpochId(10)),
            Err(TransitionError::InsufficientBalance {
                available: 50,
                required: 100,
            })
        );
        // Zustand unverändert (atomarer Übergang).
        assert_eq!(state.commitment(), davor);
    }

    #[test]
    fn burn_mit_null_wird_abgelehnt() {
        let addr = adresse(1);
        let mut state = state_mit_guthaben(&addr, 50, 7);
        assert_eq!(
            burn_to_credits(&mut state, &addr, 0, EpochId(10)),
            Err(TransitionError::ZeroAmount)
        );
    }

    #[test]
    fn burn_unter_einem_credit_preis_praegt_null() {
        let addr = adresse(1);
        let mut state = state_mit_guthaben(&addr, 6, 7);
        // 6 / 7 = 0: verbrannt, aber kein Credit geprägt.
        let minted = burn_to_credits(&mut state, &addr, 6, EpochId(10)).expect("burn");
        assert_eq!(minted, 0);
        assert!(state.account(&addr).credits.is_empty());
        assert_eq!(state.account(&addr).balance, 0);
    }

    #[test]
    fn mehrere_burns_ansammlung_in_ablaufreihenfolge() {
        let addr = adresse(1);
        let mut state = state_mit_guthaben(&addr, 300, 10);
        burn_to_credits(&mut state, &addr, 100, EpochId(30)).expect("burn 1");
        burn_to_credits(&mut state, &addr, 100, EpochId(20)).expect("burn 2");
        burn_to_credits(&mut state, &addr, 100, EpochId(25)).expect("burn 3");
        let credits = &state.account(&addr).credits;
        assert_eq!(credits.len(), 3);
        // Aufsteigend nach Verfall sortiert (Invariante).
        assert_eq!(credits[0].expiry, EpochId(20));
        assert_eq!(credits[1].expiry, EpochId(25));
        assert_eq!(credits[2].expiry, EpochId(30));
        assert_eq!(state.account(&addr).balance, 0);
    }

    // --- apply_verdict ------------------------------------------------

    fn standard_params() -> SlashParams {
        // 50 % des Stakes slashen, davon 100 % als Kopfgeld.
        SlashParams {
            slash_fraction_num: 1,
            slash_fraction_den: 2,
            bounty_fraction_num: 1,
            bounty_fraction_den: 1,
        }
    }

    fn verdict(outcome: VerdictOutcome) -> Verdict {
        Verdict {
            segment_id: SegmentId::new([9u8; 32]),
            miner: adresse(1),
            checker: adresse(2),
            outcome,
        }
    }

    #[test]
    fn verdict_slasht_miner_und_zahlt_kopfgeld() {
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(1)).staked = 1_000;
        let davor_checker = state.account(&adresse(2)).balance;
        let effect =
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &standard_params())
                .expect("Verdict");
        assert_eq!(effect, VerdictEffect { slashed: 500, bounty: 500, vorverstoesse: 0 });
        assert_eq!(state.account(&adresse(1)).staked, 500);
        assert_eq!(state.account(&adresse(2)).balance, davor_checker + 500);
    }

    #[test]
    fn verdict_slasht_checker_symmetrisch() {
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(2)).staked = 800;
        let effect =
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashChecker), &standard_params())
                .expect("Verdict");
        assert_eq!(effect, VerdictEffect { slashed: 400, bounty: 400, vorverstoesse: 0 });
        assert_eq!(state.account(&adresse(2)).staked, 400);
        assert_eq!(state.account(&adresse(1)).balance, 400);
    }

    #[test]
    fn verdict_rest_verbleibt_unverteilt() {
        // Kopfgeld nur 50 % des geschlachteten Betrags.
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(1)).staked = 1_000;
        let params = SlashParams {
            slash_fraction_num: 1,
            slash_fraction_den: 1,
            bounty_fraction_num: 1,
            bounty_fraction_den: 2,
        };
        let effect =
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &params)
                .expect("Verdict");
        assert_eq!(effect, VerdictEffect { slashed: 1_000, bounty: 500, vorverstoesse: 0 });
        assert_eq!(state.account(&adresse(1)).staked, 0);
        assert_eq!(state.account(&adresse(2)).balance, 500);
        // Die übrigen 500 sind nirgends gutgeschrieben (faktisch verbrannt).
    }

    /// **Gebucht heisst gezaehlt, und zwar beim Schuldigen.**
    ///
    /// Wuerde der Unschuldige mitgezaehlt, waere ein erfolgreicher
    /// Checker nach drei gewonnenen Anfechtungen ein Wiederholungstaeter
    /// — die Staffelung traefe genau den, der sie ausgeloest hat.
    #[test]
    fn ein_gebuchtes_urteil_zaehlt_beim_schuldigen() {
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(1)).staked = 1_000;
        state.epoch = EpochId(4);

        let effekt =
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &standard_params())
                .expect("Verdict");
        assert_eq!(effekt.vorverstoesse, 0, "der erste Verstoss hat keine Vorgeschichte");
        assert_eq!(state.verstoesse_im_fenster(&adresse(1), VERSTOSS_FENSTER), 1);
        assert_eq!(
            state.verstoesse_im_fenster(&adresse(2), VERSTOSS_FENSTER),
            0,
            "der Unschuldige wurde mitgezaehlt"
        );
    }

    /// `vorverstoesse` ist der Stand **vor** dem Urteil.
    ///
    /// Der Satz der Slashing-Matrix haengt daran: `0` ist der erste
    /// Verstoss. Waere es der Stand danach, begaenne die Staffelung eine
    /// Stufe zu hoch, und der erste Ausfall waere schon der zweite.
    #[test]
    fn vorverstoesse_zaehlt_den_stand_vor_dem_urteil() {
        let mut state = LedgerState::genesis(10);
        state.epoch = EpochId(2);
        let params = SlashParams {
            slash_fraction_num: 1,
            slash_fraction_den: 100,
            bounty_fraction_num: 0,
            bounty_fraction_den: 1,
        };
        for erwartet in 0..4u64 {
            state.account_mut(&adresse(1)).staked = 1_000_000;
            let effekt =
                apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &params)
                    .expect("Verdict");
            assert_eq!(
                effekt.vorverstoesse, erwartet,
                "beim {}. Urteil wurden {} Vorverstoesse gemeldet",
                erwartet + 1,
                effekt.vorverstoesse
            );
        }
    }

    /// **Ein abgelehntes Urteil zaehlt nicht.**
    ///
    /// Sonst waere „ohne Deckung anklagen" ein Weg, die Vorgeschichte
    /// eines anderen zu fuellen, ohne dass je etwas geschlachtet wurde.
    /// Die Pruefphase liegt deshalb vollstaendig vor der Aenderungsphase,
    /// und der Vermerk gehoert zur Aenderungsphase.
    #[test]
    fn ein_abgelehntes_urteil_zaehlt_nicht() {
        let mut state = LedgerState::genesis(10);
        state.epoch = EpochId(7);
        // Kein Stake: der Uebergang scheitert.
        assert!(apply_verdict(
            &mut state,
            &verdict(VerdictOutcome::SlashMiner),
            &standard_params()
        )
        .is_err());
        assert_eq!(state.verstoesse_im_fenster(&adresse(1), VERSTOSS_FENSTER), 0);

        // Und mit unbrauchbaren Anteilen ebenso wenig.
        state.account_mut(&adresse(1)).staked = 1_000;
        let kaputt = SlashParams {
            slash_fraction_num: 2,
            slash_fraction_den: 1,
            bounty_fraction_num: 1,
            bounty_fraction_den: 1,
        };
        assert!(apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &kaputt).is_err());
        assert_eq!(state.verstoesse_im_fenster(&adresse(1), VERSTOSS_FENSTER), 0);
    }

    /// Ein geschlachteter Checker ist ebenso ein Wiederholungstaeter.
    #[test]
    fn auch_der_geschlachtete_checker_wird_gezaehlt() {
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(2)).staked = 1_000;
        let _ = apply_verdict(
            &mut state,
            &verdict(VerdictOutcome::SlashChecker),
            &standard_params(),
        )
        .expect("Verdict");
        assert_eq!(state.verstoesse_im_fenster(&adresse(2), VERSTOSS_FENSTER), 1);
        assert_eq!(state.verstoesse_im_fenster(&adresse(1), VERSTOSS_FENSTER), 0);
    }

    #[test]
    fn verdict_ohne_stake_wird_abgelehnt() {
        let mut state = LedgerState::genesis(10);
        let davor = state.commitment();
        assert_eq!(
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &standard_params()),
            Err(TransitionError::NoStake)
        );
        assert_eq!(state.commitment(), davor);
    }

    #[test]
    fn verdict_mit_selbstbeteiligung_wird_abgelehnt() {
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(1)).staked = 100;
        let selbst = Verdict {
            segment_id: SegmentId::new([9u8; 32]),
            miner: adresse(1),
            checker: adresse(1),
            outcome: VerdictOutcome::SlashMiner,
        };
        assert_eq!(
            apply_verdict(&mut state, &selbst, &standard_params()),
            Err(TransitionError::InvalidParameters)
        );
    }

    #[test]
    fn verdict_mit_ungueltigen_bruechen_wird_abgelehnt() {
        let mut state = LedgerState::genesis(10);
        state.account_mut(&adresse(1)).staked = 100;
        let null_nenner = SlashParams {
            slash_fraction_num: 1,
            slash_fraction_den: 0,
            bounty_fraction_num: 1,
            bounty_fraction_den: 1,
        };
        assert_eq!(
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &null_nenner),
            Err(TransitionError::InvalidParameters)
        );
        let ueber_eins = SlashParams {
            slash_fraction_num: 3,
            slash_fraction_den: 2,
            bounty_fraction_num: 1,
            bounty_fraction_den: 1,
        };
        assert_eq!(
            apply_verdict(&mut state, &verdict(VerdictOutcome::SlashMiner), &ueber_eins),
            Err(TransitionError::InvalidParameters)
        );
    }

    // --- credit_spend -------------------------------------------------

    fn state_mit_credits(owner: &Address, credits: &[(u64, u64)], epoch: u64) -> LedgerState {
        // (vtfe, expiry)-Paare.
        let mut state = LedgerState::genesis(10);
        state.epoch = EpochId(epoch);
        let account = state.account_mut(owner);
        for &(vtfe, expiry) in credits {
            account.credits.push(InferenceCredit {
                owner: *owner,
                vtfe,
                expiry: EpochId(expiry),
            });
        }
        account.credits.sort_by_key(|c| c.expiry);
        state
    }

    #[test]
    fn doppelbelege_fallen_nach_der_sperrfrist() {
        let mut state = LedgerState::genesis(1);
        let a = Address::new([3u8; 32]);
        state.doppelbelege.insert((a, 0, 10), Doppelbuchung { epoche: 1, ..Default::default() });
        state.doppelbelege.insert((a, 0, 11), Doppelbuchung { epoche: 5, ..Default::default() });
        state.epoch = EpochId(1 + crate::einsatz::SPERRFRIST_EPOCHEN);
        doppelbelege_aufraeumen(&mut state);
        assert_eq!(state.doppelbelege.len(), 2, "genau an der Grenze bleibt er");
        state.epoch = EpochId(2 + crate::einsatz::SPERRFRIST_EPOCHEN);
        doppelbelege_aufraeumen(&mut state);
        assert_eq!(state.doppelbelege.keys().copied().collect::<Vec<_>>(), vec![(a, 0, 11)]);
    }

    #[test]
    fn credits_bleiben_begrenzt() {
        // ⛔️ Tausend Käufe mit demselben Verfall ergeben einen Eintrag, und
        //    ein Kauf entsorgt Verfallenes.
        let addr = Address::new([7u8; 32]);
        let mut state = LedgerState::genesis(1);
        state.account_mut(&addr).balance = 1_000_000;
        for _ in 0..1000 {
            burn_to_credits(&mut state, &addr, 3, EpochId(5)).expect("burn");
        }
        assert_eq!(state.account(&addr).credits.len(), 1);
        assert_eq!(state.account(&addr).credits[0].vtfe, 3000);
        burn_to_credits(&mut state, &addr, 2, EpochId(4)).expect("burn");
        assert_eq!(state.account(&addr).credits.iter().map(|c| c.expiry.0).collect::<Vec<_>>(), vec![4, 5], "aufsteigend");
        state.epoch = EpochId(5);
        burn_to_credits(&mut state, &addr, 1, EpochId(6)).expect("burn");
        assert_eq!(state.account(&addr).credits.iter().map(|c| (c.expiry.0, c.vtfe)).collect::<Vec<_>>(), vec![(5, 3000), (6, 1)], "Epoche 4 verfallen");
        // Ein Überlauf ändert nichts.
        state.account_mut(&addr).credits[1].vtfe = u64::MAX;
        let vorher = state.account(&addr).clone();
        assert_eq!(burn_to_credits(&mut state, &addr, 1, EpochId(6)), Err(TransitionError::Overflow));
        assert_eq!(state.account(&addr), vorher);
    }

    #[test]
    fn credit_spend_verbraucht_fifo_nach_verfall() {
        let addr = adresse(1);
        // Credits: 10 bis Epoche 20, 30 bis Epoche 30.
        let mut state = state_mit_credits(&addr, &[(10, 20), (30, 30)], 5);
        credit_spend(&mut state, &addr, 15).expect("spend");
        let credits = &state.account(&addr).credits;
        // Die ersten 10 sind vollständig verbraucht, von den zweiten 5.
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0].vtfe, 25);
        assert_eq!(credits[0].expiry, EpochId(30));
    }

    #[test]
    fn credit_spend_verfallene_credits_sind_unbrauchbar() {
        let addr = adresse(1);
        // 100 Einheiten, aber in Epoche 50 bereits verfallen (expiry 20).
        let mut state = state_mit_credits(&addr, &[(100, 20)], 50);
        let davor = state.commitment();
        assert_eq!(
            credit_spend(&mut state, &addr, 1),
            Err(TransitionError::InsufficientCredits {
                available: 0,
                required: 1,
            })
        );
        // Zustand unverändert (Prüfphase lehnt vor Änderung ab).
        assert_eq!(state.commitment(), davor);
    }

    #[test]
    fn credit_spend_exakt_verfuegbar() {
        let addr = adresse(1);
        let mut state = state_mit_credits(&addr, &[(7, 20), (8, 30)], 5);
        credit_spend(&mut state, &addr, 15).expect("spend");
        assert!(state.account(&addr).credits.is_empty());
    }

    #[test]
    fn credit_spend_unzureichend_wird_abgelehnt() {
        let addr = adresse(1);
        let mut state = state_mit_credits(&addr, &[(5, 20)], 5);
        assert_eq!(
            credit_spend(&mut state, &addr, 6),
            Err(TransitionError::InsufficientCredits {
                available: 5,
                required: 6,
            })
        );
    }

    #[test]
    fn credit_spend_null_wird_abgelehnt() {
        let addr = adresse(1);
        let mut state = state_mit_credits(&addr, &[(5, 20)], 5);
        assert_eq!(credit_spend(&mut state, &addr, 0), Err(TransitionError::ZeroAmount));
    }

    #[test]
    fn credit_spend_teilverbrauch_erhaelt_reihenfolge() {
        let addr = adresse(1);
        let mut state = state_mit_credits(&addr, &[(10, 20), (10, 30), (10, 40)], 5);
        credit_spend(&mut state, &addr, 5).expect("spend");
        let credits = &state.account(&addr).credits;
        assert_eq!(credits.len(), 3);
        assert_eq!(credits[0].vtfe, 5);
        assert_eq!(credits[0].expiry, EpochId(20));
        assert_eq!(credits[1].vtfe, 10);
        assert_eq!(credits[2].vtfe, 10);
    }

    // ---- Session-Kontrakte (Whitepaper Kap. 8.2) ----

    fn grenzen(budget: u64, einzel: u64, schwelle: u64) -> myl_types::sitzung::Grenzen {
        myl_types::sitzung::Grenzen {
            budget,
            einzellimit: einzel,
            schwelle,
            zeugenleiter: Vec::new(),
        }
    }

    /// Inhaber 1, Agent 2, 1000 Credits Budget, 300 je Vorgang, keine
    /// Bestätigungsschwelle, Empfänger 10, Epochen 0 bis 100.
    fn kontrakt() -> Sitzungskontrakt {
        Sitzungskontrakt::neu(
            adresse(1),
            adresse(2),
            grenzen(1_000, 300, u64::MAX),
            myl_types::sitzung::Grenzen::gesperrt(),
            vec![adresse(10)],
            EpochId(0),
            EpochId(100),16,
        )
        .expect("gültiger Kontrakt")
    }

    fn vorhaben(sitzung: SitzungId, betrag: u64) -> Vorhaben {
        vorhaben_nr(sitzung, betrag, 1)
    }

    /// Wie [`vorhaben`], mit ausdrücklicher Abrechnungsnummer.
    ///
    /// ⚑ **Seit dem 2026-09-03 muss sie steigen.** Eine Folge von
    /// Abbuchungen unter derselben Sitzung braucht deshalb steigende
    /// Nummern; das ist der Riegel gegen die zweite Abbuchung.
    fn vorhaben_nr(sitzung: SitzungId, betrag: u64, nummer: u64) -> Vorhaben {
        Vorhaben {
            sitzung,
            handelnder: adresse(2),
            waehrung: Waehrung::Credits,
            betrag,
            empfaenger: adresse(10),
            empfaenger_beweis: myl_types::sitzung::empfaengerbeweis(&[adresse(10)], &adresse(10)).expect("gelistet"),
            bestaetigt_ausgeliefert: false,
            nummer,
        }
    }

    /// Zustand mit Credits beim Inhaber und einer offenen Session.
    fn state_mit_sitzung(credits: u64) -> (LedgerState, SitzungId) {
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).credits.push(InferenceCredit {
            owner: adresse(1),
            vtfe: credits,
            expiry: EpochId(1_000),
        });
        let id = sitzung_eroeffnen(&mut state, &adresse(1), kontrakt()).expect("eröffnen");
        (state, id)
    }

    /// ⚑ **Der Betreiber reicht ein, die Kette erkennt die Vollmacht des
    /// Agenten an.**
    ///
    /// Ohne diesen Weg kann eine gerechnete Anfrage **nie** abgebucht
    /// werden: Ein Harness hält einen Bearer-Token und keinen Schlüssel,
    /// kann also keine Kettentransaktion signieren. Genau deshalb hatte
    /// `sitzung_ausgeben` bis zum 2026-09-03 ausserhalb der eigenen
    /// Tests keinen Aufrufer, und das Budget eines Nutzers sank nie.
    #[test]
    fn eine_vollmacht_autorisiert_die_abbuchung_durch_einen_fremden() {
        use myl_types::vollmacht::{Vollmacht, Vorbehalt};

        // ⚑ **Der Agent muss hier aus einem Schlüssel stammen**, denn
        // die Vollmacht wird gegen `Address::aus_schluessel` geprüft.
        // Die üblichen `adresse(n)` sind gesetzte Bytes und gehören zu
        // keinem Schlüssel.
        let agent_sk =
            myl_types::bls::BlsSecretKey::key_gen(&[3u8; 32]).expect("Schluessel");
        let agent_k = myl_types::pq::Kennschluessel::probe(agent_sk.public_key().expect("pk"));
        let agent = Address::aus_schluessel(&agent_k);
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).credits.push(InferenceCredit {
            owner: adresse(1),
            vtfe: 10_000,
            expiry: EpochId(1_000),
        });
        let k = Sitzungskontrakt::neu(
            adresse(1),
            agent,
            grenzen(1_000, 300, u64::MAX),
            myl_types::sitzung::Grenzen::gesperrt(),
            vec![adresse(10)],
            EpochId(0),
            EpochId(100),
            16,
        )
        .expect("gueltiger Kontrakt");
        let id = sitzung_eroeffnen(&mut state, &adresse(1), k).expect("eroeffnen");
        let plan = |betrag: u64, nummer: u64| Vorhaben {
            sitzung: id,
            handelnder: agent,
            waehrung: Waehrung::Credits,
            betrag,
            empfaenger: adresse(10),
            empfaenger_beweis: myl_types::sitzung::empfaengerbeweis(&[adresse(10)], &adresse(10)).expect("gelistet"),
            bestaetigt_ausgeliefert: false,
            nummer,
        };
        let vollmacht = Vollmacht::ausstellen(
            &agent_sk,
            &agent_k.pq,
            vec![
                Vorbehalt::NurSitzung(id),
                Vorbehalt::HoechstensCredits(300),
                Vorbehalt::GueltigBis(EpochId(100)),
            ],
            [42u8; 32],
        )
        .expect("ausstellen");

        // Ein Fremder reicht ein, ohne Vollmacht: nein.
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(3), &plan(200, 1), None),
            Err(TransitionError::NichtDerHandelnde)
        );
        // Mit Vollmacht: ja.
        sitzung_ausgeben(
            &mut state,
            &adresse(3),
            &plan(200, 1),
            Some(&vollmacht),
        )
        .expect("die Vollmacht autorisiert");
        assert_eq!(
            state.sitzung(&id).expect("da").zustand.verbraucht_credits,
            200,
            "es wurde nicht abgebucht"
        );

        // ⚑ **Der Riegel gilt auch für den Vollmachtsweg**, und das ist
        // der Punkt: Solange nur der Agent einreichen konnte, schadete
        // eine zweite Einreichung ihm selbst. Jetzt reicht ein Fremder
        // ein.
        assert_eq!(
            sitzung_ausgeben(
                &mut state,
                &adresse(3),
                &plan(200, 1),
                Some(&vollmacht)
            ),
            Err(TransitionError::KontraktVerbietet(Befund::NummerVerbraucht {
                nummer: 1,
                zuletzt: 1
            })),
            "dieselbe Abrechnung ging ein zweites Mal durch"
        );
        assert_eq!(
            state.sitzung(&id).expect("da").zustand.verbraucht_credits,
            200,
            "es wurde doppelt abgebucht"
        );

        // ⚑ **Der Vorbehalt bindet den Betrag.** Über 300 trägt diese
        // Vollmacht nicht, auch wenn der Kontrakt mehr erlaubte.
        assert_eq!(
            sitzung_ausgeben(
                &mut state,
                &adresse(3),
                &plan(301, 2),
                Some(&vollmacht)
            ),
            Err(TransitionError::NichtDerHandelnde),
            "eine Vollmacht ueber 300 hat 301 durchgelassen"
        );

        // Und eine Vollmacht eines Fremden trägt nicht.
        let fremde = Vollmacht::ausstellen(
            &myl_types::bls::BlsSecretKey::key_gen(&[9u8; 32]).expect("Schluessel"),
            &[9u8; 32],
            vec![Vorbehalt::NurSitzung(id)],
            [7u8; 32],
        )
        .expect("ausstellen");
        assert_eq!(
            sitzung_ausgeben(
                &mut state,
                &adresse(3),
                &plan(100, 2),
                Some(&fremde)
            ),
            Err(TransitionError::NichtDerHandelnde),
            "eine fremde Vollmacht hat autorisiert"
        );
    }

    #[test]
    fn eine_session_bucht_vom_konto_des_inhabers() {
        let (mut state, id) = state_mit_sitzung(500);
        sitzung_ausgeben(&mut state, &adresse(2), &vorhaben(id, 200), None).expect("erlaubt");

        // Die Credits kommen vom Inhaber, nicht vom Agenten.
        assert_eq!(state.account(&adresse(1)).credits[0].vtfe, 300);
        assert!(state.account(&adresse(2)).credits.is_empty());
        assert_eq!(state.sitzung(&id).expect("da").zustand.verbraucht_credits, 200);
    }

    #[test]
    fn eine_session_kann_nicht_zweimal_unter_derselben_adresse_stehen() {
        let (mut state, _) = state_mit_sitzung(500);
        assert_eq!(
            sitzung_eroeffnen(&mut state, &adresse(1), kontrakt()),
            Err(TransitionError::SitzungExistiert)
        );
    }

    #[test]
    fn ein_abgelaufener_kontrakt_wird_gar_nicht_erst_eroeffnet() {
        let mut state = LedgerState::genesis(1);
        state.epoch = EpochId(101);
        assert_eq!(
            sitzung_eroeffnen(&mut state, &adresse(1), kontrakt()),
            Err(TransitionError::SitzungAbgelaufen)
        );
        assert!(state.sitzungen.is_empty());
    }

    /// ⚑ **Der zentrale Test der Phase.** Der Agent darf zahlen, aber
    /// nur innerhalb der Grenzen, und er kann die Grenzen nicht
    /// bewegen: Ein Kontrakt mit anderen Zahlen ist ein anderer
    /// Kontrakt und steht unter einer anderen Adresse.
    #[test]
    fn ein_agent_kommt_ueber_die_grenzen_nicht_hinaus() {
        let (mut state, id) = state_mit_sitzung(10_000);

        // Über dem Einzellimit.
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben(id, 301), None),
            Err(TransitionError::KontraktVerbietet(
                Befund::EinzellimitUeberschritten { limit: 300 }
            ))
        );
        // An einen Empfänger, der nicht gelistet ist.
        let woanders = Vorhaben { empfaenger: adresse(99), ..vorhaben(id, 100) };
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &woanders, None),
            Err(TransitionError::KontraktVerbietet(Befund::EmpfaengerNichtGelistet))
        );
        // ⚑ Drei Wege, unter fremdem Namen zu handeln, und alle drei
        // sind zu. Erstens: Der Agent reicht ein Vorhaben ein, das
        // jemand anderen als Handelnden nennt.
        let fremder_name = Vorhaben { handelnder: adresse(3), ..vorhaben(id, 100) };
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &fremder_name, None),
            Err(TransitionError::NichtDerHandelnde)
        );
        // Zweitens, und das ist die Luecke, die der Einreicher-Vergleich
        // schliesst: Ein Fremder schreibt den **echten** Agenten ins
        // Feld. Der Kontrakt allein saehe daran nichts.
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(3), &vorhaben(id, 100), None),
            Err(TransitionError::NichtDerHandelnde)
        );
        // Drittens: Einreicher und Feld stimmen ueberein, nur ist der
        // Genannte nicht der Agent dieses Kontrakts.
        let konsequent = Vorhaben { handelnder: adresse(3), ..vorhaben(id, 100) };
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(3), &konsequent, None),
            Err(TransitionError::KontraktVerbietet(Befund::FalscherHandelnder))
        );

        // Und der Inhaber kann keine Session eroeffnen, die ein fremdes
        // Konto belastet.
        let auf_fremde_rechnung = Sitzungskontrakt::neu(
            adresse(1),
            adresse(9),
            grenzen(1_000, 300, u64::MAX),
            myl_types::sitzung::Grenzen::gesperrt(),
            vec![adresse(10)],
            EpochId(0),
            EpochId(100),16,
        )
        .expect("gueltig");
        assert_eq!(
            sitzung_eroeffnen(&mut state, &adresse(9), auf_fremde_rechnung),
            Err(TransitionError::NichtDerInhaber)
        );

        // Und der Zustand ist durch all das unberührt geblieben.
        assert_eq!(state.account(&adresse(1)).credits[0].vtfe, 10_000);
        assert_eq!(state.sitzung(&id).expect("da").zustand.verbraucht_credits, 0);

        // Das Budget ist nach vier vollen Vorgängen erschöpft, obwohl
        // das Konto noch reichlich Credits trägt.
        //
        // ⚑ **Steigende Nummern**, seit der Riegel gegen die zweite
        // Abbuchung steht: Eine Folge von Abbuchungen ist eine Folge und
        // keine Wiederholung.
        for n in 1..=3u64 {
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben_nr(id, 300, n), None)
                .expect("erlaubt");
        }
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben_nr(id, 300, 4), None),
            Err(TransitionError::KontraktVerbietet(Befund::BudgetErschoepft { rest: 100 }))
        );
        sitzung_ausgeben(&mut state, &adresse(2), &vorhaben_nr(id, 100, 4), None)
            .expect("die letzten 100");
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben_nr(id, 1, 5), None),
            Err(TransitionError::KontraktVerbietet(Befund::BudgetErschoepft { rest: 0 }))
        );
        assert_eq!(state.account(&adresse(1)).credits[0].vtfe, 9_000);
    }

    /// ⚑ Gegenprobe: Ein Kontrakt mit weiteren Grenzen ist kein
    /// geweiteter Kontrakt, sondern ein zweiter. Er kann eröffnet
    /// werden, aber er greift nicht auf die Session zu, unter der der
    /// Agent schon läuft.
    #[test]
    fn ein_zweiter_kontrakt_weitet_den_ersten_nicht() {
        let (mut state, id) = state_mit_sitzung(10_000);
        let weit = Sitzungskontrakt::neu(
            adresse(1),
            adresse(2),
            grenzen(1_000_000, 1_000_000, u64::MAX),
            myl_types::sitzung::Grenzen::gesperrt(),
            vec![adresse(10)],
            EpochId(0),
            EpochId(100),16,
        )
        .expect("gültig");
        let id2 = sitzung_eroeffnen(&mut state, &adresse(1), weit).expect("eröffnen");
        assert_ne!(id, id2);

        // Unter der alten Adresse gelten weiter die alten Grenzen.
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben(id, 5_000), None),
            Err(TransitionError::KontraktVerbietet(
                Befund::EinzellimitUeberschritten { limit: 300 }
            ))
        );
        // Und der zweite Kontrakt braucht seine eigene Adresse im
        // Vorhaben; die alte zu nennen hilft nicht.
        assert_eq!(state.sitzung(&id).expect("da").kontrakt.credits.budget, 1_000);
    }

    #[test]
    fn nur_der_inhaber_widerruft_und_zweimal_schadet_nicht() {
        let (mut state, id) = state_mit_sitzung(500);
        assert_eq!(
            sitzung_widerrufen(&mut state, &id, &adresse(2)),
            Err(TransitionError::NichtDerInhaber)
        );
        sitzung_widerrufen(&mut state, &id, &adresse(1)).expect("Inhaber");
        sitzung_widerrufen(&mut state, &id, &adresse(1)).expect("nochmal, und das ist kein Fehler");
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben(id, 10), None),
            Err(TransitionError::KontraktVerbietet(Befund::Widerrufen))
        );
        assert_eq!(
            sitzung_widerrufen(&mut state, &SitzungId::new([7u8; 32]), &adresse(1)),
            Err(TransitionError::SitzungUnbekannt)
        );
    }

    /// Der Kontrakt erlaubt 1000, das Konto trägt nur 50. Der Kontrakt
    /// ist eine Obergrenze und keine Deckungszusage.
    #[test]
    fn ein_erlaubtes_vorhaben_scheitert_trotzdem_an_leeren_credits() {
        let (mut state, id) = state_mit_sitzung(50);
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben(id, 100), None),
            Err(TransitionError::InsufficientCredits { available: 50, required: 100 })
        );
        // ⚑ Und das Budget ist dabei **nicht** geschrumpft: Sonst wäre
        // ein Kontrakt über wiederholte Fehlschläge leerzuräumen.
        assert_eq!(state.sitzung(&id).expect("da").zustand.verbraucht_credits, 0);
    }

    #[test]
    fn eine_unbekannte_sitzung_zahlt_nicht() {
        let mut state = LedgerState::genesis(1);
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben(SitzungId::new([9u8; 32]), 1), None),
            Err(TransitionError::SitzungUnbekannt)
        );
    }

    // ---- Ueberweisung (Fund 83, seit 2026-08-28) ----

    #[test]
    fn eine_ueberweisung_bewegt_und_erzeugt_nichts() {
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).balance = 1_000;
        state.account_mut(&adresse(2)).balance = 5;

        transfer(&mut state, &adresse(1), &adresse(2), 400).expect("gedeckt");
        assert_eq!(state.account(&adresse(1)).balance, 600);
        assert_eq!(state.account(&adresse(2)).balance, 405);

        // Die Summe ist erhalten: Kein Uebergang praegt hier MYL.
        let summe: u64 = state.accounts.values().map(|k| k.balance).sum();
        assert_eq!(summe, 1_005);
    }

    /// ⚑ Der Sonderfall, der still Geld erzeugte, wenn man ihn nicht
    /// abweist: erst lesen, dann beim Empfaenger addieren, dann beim
    /// Absender schreiben. Bei gleichem Konto verdoppelt das.
    #[test]
    fn eine_ueberweisung_an_sich_selbst_wird_abgewiesen() {
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).balance = 100;
        assert_eq!(
            transfer(&mut state, &adresse(1), &adresse(1), 40),
            Err(TransitionError::SelbstUeberweisung)
        );
        assert_eq!(state.account(&adresse(1)).balance, 100);
    }

    #[test]
    fn eine_ungedeckte_ueberweisung_aendert_nichts() {
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).balance = 100;
        state.account_mut(&adresse(1)).staked = 900; // gestaktes zaehlt nicht
        assert_eq!(
            transfer(&mut state, &adresse(1), &adresse(2), 500),
            Err(TransitionError::InsufficientBalance { available: 100, required: 500 })
        );
        assert_eq!(state.account(&adresse(1)).balance, 100);
        assert!(!state.accounts.contains_key(&adresse(2)));

        assert_eq!(
            transfer(&mut state, &adresse(1), &adresse(2), 0),
            Err(TransitionError::ZeroAmount)
        );
    }

    /// Der Ueberlauf wird **vor** jeder Buchung erkannt, sonst waere
    /// beim Fehlschlag Geld abgezogen und nicht angekommen.
    #[test]
    fn ein_ueberlauf_beim_empfaenger_nimmt_nichts_weg() {
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).balance = 10;
        state.account_mut(&adresse(2)).balance = u64::MAX;
        assert_eq!(
            transfer(&mut state, &adresse(1), &adresse(2), 10),
            Err(TransitionError::Overflow)
        );
        assert_eq!(state.account(&adresse(1)).balance, 10);
        assert_eq!(state.account(&adresse(2)).balance, u64::MAX);
    }

    /// ⚑ Die Transaktionsnummer wird auch dann verbraucht, wenn die
    /// Anweisung danach scheitert. Sonst waere eine ungedeckte
    /// Ueberweisung unveraendert gueltig und beliebig oft einreichbar.
    #[test]
    fn die_nonce_geht_streng_der_reihe_nach() {
        let mut state = LedgerState::genesis(1);
        assert_eq!(state.account(&adresse(1)).nonce, 0);

        assert_eq!(
            nonce_verbrauchen(&mut state, &adresse(1), 1),
            Err(TransitionError::FalscheNonce { erwartet: 0, hatte: 1 })
        );
        nonce_verbrauchen(&mut state, &adresse(1), 0).expect("die erste");
        assert_eq!(state.account(&adresse(1)).nonce, 1);
        assert_eq!(
            nonce_verbrauchen(&mut state, &adresse(1), 0),
            Err(TransitionError::FalscheNonce { erwartet: 1, hatte: 0 }),
            "dieselbe Nummer darf nicht zweimal gelten"
        );
        nonce_verbrauchen(&mut state, &adresse(1), 1).expect("die zweite");
        assert_eq!(state.account(&adresse(1)).nonce, 2);

        // Konten zaehlen getrennt.
        assert_eq!(state.account(&adresse(2)).nonce, 0);
        nonce_verbrauchen(&mut state, &adresse(2), 0).expect("fremdes Konto faengt bei 0 an");
    }

    /// ⚑ Unter einem Kontrakt zahlt der Inhaber, und der Empfaenger
    /// bekommt es wirklich gutgeschrieben. Bis zum 2026-08-28 wies der
    /// Kontrakt jedes MYL-Vorhaben ab, weil es keine Ueberweisung gab.
    #[test]
    fn eine_session_zahlt_myl_an_den_gelisteten_empfaenger() {
        let mut state = LedgerState::genesis(1);
        state.account_mut(&adresse(1)).balance = 10_000;
        let k = Sitzungskontrakt::neu(
            adresse(1),
            adresse(2),
            myl_types::sitzung::Grenzen::gesperrt(),
            grenzen(1_000, 300, u64::MAX),
            vec![adresse(10)],
            EpochId(0),
            EpochId(100),16,
        )
        .expect("gueltig");
        let id = sitzung_eroeffnen(&mut state, &adresse(1), k).expect("eroeffnen");

        let zahlung =
            Vorhaben { waehrung: Waehrung::Myl, ..vorhaben(id, 250) };
        sitzung_ausgeben(&mut state, &adresse(2), &zahlung, None).expect("erlaubt");
        assert_eq!(state.account(&adresse(1)).balance, 9_750);
        assert_eq!(state.account(&adresse(10)).balance, 250);
        assert_eq!(state.sitzung(&id).expect("da").zustand.verbraucht_myl, 250);
        assert_eq!(state.sitzung(&id).expect("da").zustand.verbraucht_credits, 0);

        // Credits sind unter diesem Kontrakt gesperrt.
        //
        // ⚑ **Mit der nächsten Nummer**, sonst fiele der Versuch schon
        // am Riegel gegen die zweite Abbuchung und sagte über die
        // Sperre nichts. Genau das ist die Reihenfolge, die `pruefe`
        // hält: Der Riegel steht vor allen Grenzen.
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &vorhaben_nr(id, 1, 2), None),
            Err(TransitionError::KontraktVerbietet(
                Befund::EinzellimitUeberschritten { limit: 0 }
            ))
        );
        // Und die Gegenprobe auf den Riegel selbst: dieselbe Nummer
        // noch einmal kommt nicht durch.
        let nochmal = Vorhaben { waehrung: Waehrung::Myl, ..vorhaben_nr(id, 100, 1) };
        assert_eq!(
            sitzung_ausgeben(&mut state, &adresse(2), &nochmal, None),
            Err(TransitionError::KontraktVerbietet(Befund::NummerVerbraucht {
                nummer: 1,
                zuletzt: 1
            }))
        );
        assert_eq!(state.account(&adresse(10)).balance, 250, "es wurde zweimal gezahlt");
    }

    #[test]
    fn aufgeraeumt_wird_erst_nach_der_nachfrist() {
        let (mut state, id) = state_mit_sitzung(500);
        state.epoch = EpochId(100 + SITZUNG_NACHFRIST);
        assert_eq!(sitzung_aufraeumen(&mut state).len(), 0);
        assert!(state.sitzung(&id).is_some());

        state.epoch = EpochId(100 + SITZUNG_NACHFRIST + 1);
        assert_eq!(sitzung_aufraeumen(&mut state), vec![id]);
        assert!(state.sitzung(&id).is_none());
        assert_eq!(sitzung_aufraeumen(&mut state).len(), 0);
        assert!(state.sitzungsablauf.anzahl() == 0, "das Fach ist leer und fällt weg");
    }

    /// Sessions gehen in die Zustandsverpflichtung ein — sonst könnten
    /// zwei Knoten verschiedene Grenzen führen und trotzdem denselben
    /// Zustand behaupten.
    #[test]
    fn sitzungen_gehen_in_das_commitment_ein() {
        let (mit, _) = state_mit_sitzung(500);
        let mut ohne = LedgerState::genesis(1);
        ohne.account_mut(&adresse(1)).credits.push(InferenceCredit {
            owner: adresse(1),
            vtfe: 500,
            expiry: EpochId(1_000),
        });
        assert_ne!(mit.commitment(), ohne.commitment());

        // Und der Verbrauch zählt mit.
        let mut nachher = mit.clone();
        let id = *nachher.sitzungen.keys().next().expect("eine");
        sitzung_ausgeben(&mut nachher, &adresse(2), &vorhaben(id, 10), None).expect("erlaubt");
        assert_ne!(mit.commitment(), nachher.commitment());
    }

    // ── Speicherregister (STORAGE D7) ───────────────────────────────

    fn manifest_mit(art: myl_types::gegenstand::Gegenstandsart) -> Manifest {
        use myl_types::gegenstand::{teile_bilden, Redundanzform};
        let teile = teile_bilden(b"ein kleiner Gegenstand").expect("Teile");
        Manifest::neu(art, 1, &teile, Redundanzform::Kopien { anzahl: 3 }).expect("Manifest")
    }

    #[test]
    fn ein_shardgewicht_kommt_in_den_zustand() {
        use myl_types::gegenstand::Gegenstandsart;
        let mut st = LedgerState::genesis(1);
        let m = manifest_mit(Gegenstandsart::Shardgewichte);
        let w = m.wurzel;
        assert_eq!(speicher_aufnehmen(&mut st, m.clone(), w), Ok(()));
        assert_eq!(st.speicher.get(&w), Some(&m));
    }

    /// ⚑ **Die Grenze aus D7, und sie wird erzwungen statt beschrieben.**
    ///
    /// Beide Wissensklassen gehören über eine Wurzel, und zwar aus
    /// verschiedenen Gründen dieselbe Folge: Ein Wissensstück zahlt sein
    /// Einleger, Netzwerkwissen trägt die Allgemeinheit, **aber beide
    /// wachsen mit der Nutzung**. `commitment()` serialisiert den ganzen
    /// Zustand; jeder Block zahlte sonst für die ganze Datenbank.
    #[test]
    fn wissen_gehoert_nicht_einzeln_in_den_zustand() {
        use myl_types::gegenstand::Gegenstandsart;
        for art in [Gegenstandsart::Wissensstueck, Gegenstandsart::Netzwerkwissen] {
            let mut st = LedgerState::genesis(1);
            let m = manifest_mit(art);
            let w = m.wurzel;
            assert_eq!(
                speicher_aufnehmen(&mut st, m, w),
                Err(TransitionError::GegenstandUeberWurzel),
                "{art:?} kam in den Zustand"
            );
            assert!(st.speicher.is_empty(), "{art:?} hinterliess einen Eintrag");
        }
    }

    #[test]
    fn derselbe_gegenstand_zweimal_wird_abgewiesen() {
        use myl_types::gegenstand::Gegenstandsart;
        let mut st = LedgerState::genesis(1);
        let m = manifest_mit(Gegenstandsart::Skalenpaket);
        let w = m.wurzel;
        speicher_aufnehmen(&mut st, m.clone(), w).expect("erste Aufnahme");
        assert_eq!(
            speicher_aufnehmen(&mut st, m, w),
            Err(TransitionError::GegenstandExistiert)
        );
    }

    /// Ein Eintrag, dessen Schlüssel nicht zu seinem Inhalt passt, wäre
    /// später von außen nicht mehr auffindbar.
    #[test]
    fn eine_fremde_wurzel_wird_abgewiesen() {
        use myl_types::gegenstand::Gegenstandsart;
        let mut st = LedgerState::genesis(1);
        let m = manifest_mit(Gegenstandsart::Shardgewichte);
        let fremd = MerkleRoot::new([9u8; 32]);
        assert_ne!(m.wurzel, fremd);
        assert_eq!(
            speicher_aufnehmen(&mut st, m, fremd),
            Err(TransitionError::WurzelPasstNicht)
        );
    }

    #[test]
    fn entfernen_geht_nur_was_dasteht() {
        use myl_types::gegenstand::Gegenstandsart;
        let mut st = LedgerState::genesis(1);
        let m = manifest_mit(Gegenstandsart::Sonstiges);
        let w = m.wurzel;
        assert_eq!(
            speicher_entfernen(&mut st, &w),
            Err(TransitionError::GegenstandUnbekannt)
        );
        speicher_aufnehmen(&mut st, m.clone(), w).expect("Aufnahme");
        assert_eq!(speicher_entfernen(&mut st, &w), Ok(m));
        assert!(st.speicher.is_empty());
    }

    /// ⚑ **Das Register ist Konsensgegenstand, nicht Beiwerk.**
    ///
    /// Änderte es den Zustandshash nicht, wären sich zwei Knoten über
    /// den Inhalt einig, ohne es zu sein: Der eine hätte das
    /// Shardgewicht, der andere nicht, und beide meldeten dieselbe
    /// Zustandswurzel.
    #[test]
    fn das_register_geht_in_den_zustandshash_ein() {
        use myl_types::gegenstand::Gegenstandsart;
        let leer = LedgerState::genesis(1);
        let mut mit = LedgerState::genesis(1);
        let m = manifest_mit(Gegenstandsart::Shardgewichte);
        let w = m.wurzel;
        speicher_aufnehmen(&mut mit, m, w).expect("Aufnahme");
        assert_ne!(leer.commitment(), mit.commitment());

        speicher_entfernen(&mut mit, &w).expect("Entfernen");
        assert_eq!(leer.commitment(), mit.commitment(), "nicht rueckstandsfrei");
    }

    // ── Auszahlungskonto (Entscheidung 2026-08-31) ──────────────────

    fn miner(b: u8) -> MinerId {
        MinerId::new([b; 32])
    }

    #[test]
    fn der_miner_traegt_sich_erstmals_selbst_ein() {
        let mut st = LedgerState::genesis(1);
        let m = miner(1);
        let selbst = Address::new([1u8; 32]);
        let kalt = Address::new([9u8; 32]);
        assert_eq!(auszahlungskonto_eintragen(&mut st, &selbst, &m, kalt), Ok(()));
        assert_eq!(auszahlungskonto(&st, &m), Some(kalt));
    }

    /// ⚑ **Ein Fremder trägt nicht für einen Miner ein.**
    ///
    /// Ohne diese Prüfung könnte jeder das Auszahlungskonto eines
    /// anderen setzen und dessen Ertrag zu sich lenken.
    #[test]
    fn ein_fremder_traegt_nicht_ein() {
        let mut st = LedgerState::genesis(1);
        let m = miner(1);
        let fremd = Address::new([7u8; 32]);
        assert_eq!(
            auszahlungskonto_eintragen(&mut st, &fremd, &m, Address::new([9u8; 32])),
            Err(TransitionError::NichtDasAuszahlungskonto)
        );
        assert_eq!(auszahlungskonto(&st, &m), None);
    }

    /// ⚑ **Der Kern der Entscheidung: Nach der ersten Eintragung
    /// gehört die Änderung dem kalten Konto.**
    ///
    /// Ein gestohlener Konsensschlüssel kann den Ertrag damit nicht
    /// umleiten. Das ist ein Fehler, den andere Netze gemacht und
    /// später mit einer ökosystemweiten Migration korrigiert haben.
    #[test]
    fn nach_der_ersten_eintragung_darf_nur_noch_das_konto() {
        let mut st = LedgerState::genesis(1);
        let m = miner(1);
        let selbst = Address::new([1u8; 32]);
        let kalt = Address::new([9u8; 32]);
        auszahlungskonto_eintragen(&mut st, &selbst, &m, kalt).expect("erste Eintragung");

        // Der heisse Schluessel des Miners darf jetzt nicht mehr.
        assert_eq!(
            auszahlungskonto_eintragen(&mut st, &selbst, &m, Address::new([6u8; 32])),
            Err(TransitionError::NichtDasAuszahlungskonto),
            "der heisse Schluessel konnte den Ertrag umleiten"
        );
        assert_eq!(auszahlungskonto(&st, &m), Some(kalt));

        // Das kalte Konto darf.
        let neu = Address::new([5u8; 32]);
        assert_eq!(auszahlungskonto_eintragen(&mut st, &kalt, &m, neu), Ok(()));
        assert_eq!(auszahlungskonto(&st, &m), Some(neu));
    }

    /// ⛔️ **Abmelden und mit derselben Kennung neu anmelden leitet den
    /// Ertrag nicht um** (2026-10-27): Der Auszahlungseintrag überlebt die
    /// Abmeldung, also gehört die nächste Änderung weiter dem kalten Konto.
    #[test]
    fn abmelden_und_neu_anmelden_leitet_den_ertrag_nicht_um() {
        let mut st = LedgerState::genesis(1);
        let anmelden = |st: &mut LedgerState| {
            miner_anmelden(st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
        };
        anmelden(&mut st).expect("Anmeldung");
        let kalt = Address::new([9u8; 32]);
        auszahlungskonto_eintragen(&mut st, &miner_adresse(1), &kennung(1), kalt).expect("erste Eintragung");
        miner_abmelden(&mut st, &miner_adresse(1), &kennung(1)).expect("Abmeldung");
        anmelden(&mut st).expect("Neuanmeldung mit derselben Kennung");
        assert_eq!(
            auszahlungskonto_eintragen(&mut st, &miner_adresse(1), &kennung(1), Address::new([6u8; 32])),
            Err(TransitionError::NichtDasAuszahlungskonto),
            "der heisse Schluessel leitete den Ertrag nach Ab- und Neuanmeldung um"
        );
        assert_eq!(auszahlungskonto(&st, &kennung(1)), Some(kalt));
    }

    /// Ohne Eintrag kein Konto, und damit kein Anteil.
    #[test]
    fn ohne_eintrag_gibt_es_kein_konto() {
        let st = LedgerState::genesis(1);
        assert_eq!(auszahlungskonto(&st, &miner(3)), None);
    }

    /// Das Register geht in den Zustandshash ein, sonst wären sich zwei
    /// Knoten über die Empfänger einig, ohne es zu sein.
    #[test]
    fn das_auszahlungsregister_geht_in_den_zustandshash_ein() {
        let leer = LedgerState::genesis(1);
        let mut mit = LedgerState::genesis(1);
        auszahlungskonto_eintragen(
            &mut mit,
            &Address::new([1u8; 32]),
            &miner(1),
            Address::new([9u8; 32]),
        )
        .expect("Eintragung");
        assert_ne!(leer.commitment(), mit.commitment());
    }

    /// Prägung erhöht das Guthaben, und zwar genau um den Betrag.
    #[test]
    fn praegung_erreicht_das_konto() {
        let mut state = LedgerState::genesis(1);
        let konto = adresse(7);
        praegen(&mut state, &konto, 4_200).expect("Praegung");
        assert_eq!(state.account(&konto).balance, 4_200);
        praegen(&mut state, &konto, 800).expect("zweite Praegung");
        assert_eq!(state.account(&konto).balance, 5_000);
    }

    /// Gegenprobe: null zu prägen ist ein Fehler und kein stilles
    /// Nichtstun. Wer null prägt, hat sich verrechnet.
    #[test]
    fn null_zu_praegen_ist_ein_fehler() {
        let mut state = LedgerState::genesis(1);
        assert_eq!(
            praegen(&mut state, &adresse(1), 0),
            Err(TransitionError::ZeroAmount)
        );
    }

    /// Gegenprobe: ein Überlauf wird gemeldet, nicht gesättigt. Eine
    /// gesättigte Prägung wäre stillschweigend eine andere Geldmenge.
    #[test]
    fn ueberlauf_wird_gemeldet_und_nicht_gesaettigt() {
        let mut state = LedgerState::genesis(1);
        let konto = adresse(2);
        state.account_mut(&konto).balance = u64::MAX - 5;
        assert_eq!(
            praegen(&mut state, &konto, 6),
            Err(TransitionError::Overflow)
        );
        assert_eq!(
            state.account(&konto).balance,
            u64::MAX - 5,
            "der Zustand wurde trotz Fehler veraendert"
        );
    }

    /// Die Prägung geht in die Zustandsverpflichtung ein.
    #[test]
    fn praegung_veraendert_das_commitment() {
        let vorher = LedgerState::genesis(1);
        let mut nachher = LedgerState::genesis(1);
        praegen(&mut nachher, &adresse(3), 1).expect("Praegung");
        assert_ne!(vorher.commitment(), nachher.commitment());
    }

    // --- Punkt 40, Glied 3a: das Miner-Register ---

    /// ⚑ **Echte Schlüssel, nicht erfundene Bytes.**
    ///
    /// Die Anmeldung prüft seit dem 2026-09-01, dass die Kennung aus dem
    /// Schlüssel folgt. `MinerId::new([b; 32])` konnte das nie
    /// erfüllen, denn zu einem gewürfelten Hash gibt es kein Urbild;
    /// **ein Test damit hätte belegt, dass die Prüfung nicht greift**.
    fn probeschluessel(b: u8) -> myl_types::bls::BlsPublicKey {
        let sk = myl_types::bls::BlsSecretKey::key_gen(&[b.wrapping_add(1); 32])
            .expect("Schluessel");
        sk.public_key().expect("pk")
    }

    /// Der ML-DSA-Schluessel zu `probeschluessel(b)`.
    fn pqprobe(b: u8) -> myl_types::pq::MlDsaSchluessel {
        myl_types::pq::MlDsaSchluessel::probe(b)
    }

    fn doppel(b: u8) -> myl_types::pq::Doppelschluessel {
        myl_types::pq::Doppelschluessel { bls: probeschluessel(b), pq: pqprobe(b) }
    }

    fn kennschluessel(b: u8) -> myl_types::pq::Kennschluessel {
        myl_types::pq::Kennschluessel::neu(probeschluessel(b), &pqprobe(b))
    }

    fn kennung(b: u8) -> MinerId {
        MinerId::aus_schluessel(&kennschluessel(b))
    }

    /// Die Adresse desselben Schlüssels. Kennung und Adresse sind
    /// verschiedene Typen über denselben Bytes.
    fn miner_adresse(b: u8) -> Address {
        Address::aus_schluessel(&kennschluessel(b))
    }

    /// ⚑ **Die Kapazitätszusage im Zustand** (Stufe 4, 2026-10-21): nur vom
    /// Halter, nur angemeldet, nur mit Unterschrift unter dem registrierten
    /// Schlüssel und nur für eine künftige Epoche; sie gilt ab ihrer Epoche,
    /// und von den geltenden bleibt nur die jüngste.
    #[test]
    fn eine_zusage_gilt_ab_ihrer_epoche_unter_dem_registrierten_schluessel() {
        use myl_types::zusage::{Kapazitaetszusage, Modellzusage};
        let sk = |b: u8| myl_types::bls::BlsSecretKey::key_gen(&[b.wrapping_add(1); 32]).expect("Schluessel");
        let modell = Modellzusage { abdruck: [7; 32], ebenen_hoechstens: 20, ebenenzeit_us: 900, gehalten: None };
        let zusage = |ab: u64, mit: u8| {
            let mut z = Kapazitaetszusage::neu(kennung(1), EpochId(ab), 0).mit_modell(modell);
            z.signiere(&sk(mit)).expect("signieren");
            z
        };
        let mut st = LedgerState::genesis(1);
        st.podmodell = Some(myl_types::podmodell::Podmodell { abdruck: [7; 32], ebenen: 40, kopf_platz: 4, kopf_zeit: 1 });
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(1), &zusage(1, 1)), Err(TransitionError::MinerUnbekannt));
        miner_anmelden(&mut st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(2), &zusage(1, 1)), Err(TransitionError::NichtDerMiner));
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(1), &zusage(1, 2)), Err(TransitionError::ZusageUngueltig), "fremder Schluessel");
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(1), &zusage(0, 1)), Err(TransitionError::ZusageUngueltig), "laufende Epoche");
        zusage_einreichen(&mut st, &miner_adresse(1), &zusage(1, 1)).expect("Zusage");
        assert!(geltende_zusage(&st, &kennung(1), EpochId(0)).is_none());
        assert_eq!(geltende_zusage(&st, &kennung(1), EpochId(1)).and_then(|z| z.modell(&[7; 32])).map(|m| m.ebenen_hoechstens), Some(20));
        st.epoch = EpochId(3);
        zusage_einreichen(&mut st, &miner_adresse(1), &zusage(4, 1)).expect("Zusage");
        assert_eq!(geltende_zusage(&st, &kennung(1), EpochId(3)).map(|z| z.ab_epoche), Some(EpochId(1)), "die laufende bleibt");
        st.epoch = EpochId(5);
        zusage_einreichen(&mut st, &miner_adresse(1), &zusage(6, 1)).expect("Zusage");
        let liste: Vec<u64> = st.zusagen[&kennung(1)].iter().map(|z| z.ab_epoche.0).collect();
        assert_eq!(liste, [4, 6], "von den geltenden bleibt nur die juengste");
        // ⛔️ Nicht weiter voraus als der Vorlauf: je Miner bleibt die Liste
        //    begrenzt.
        assert_eq!(
            zusage_einreichen(&mut st, &miner_adresse(1), &zusage(5 + ZUSAGE_VORLAUF_EPOCHEN + 1, 1)),
            Err(TransitionError::ZusageUngueltig),
            "zu weit voraus"
        );
        for ab in 6..=5 + ZUSAGE_VORLAUF_EPOCHEN {
            zusage_einreichen(&mut st, &miner_adresse(1), &zusage(ab, 1)).expect("im Vorlauf");
        }
        assert!(st.zusagen[&kennung(1)].len() as u64 <= ZUSAGE_VORLAUF_EPOCHEN + 1);
    }

    /// ⚑ **Gegen das Podmodell** (6.6, 2026-10-22): ein fremdes Modell und
    /// zu viele Ebenen weist die Kette ab; ohne Podmodell gilt nur reiner
    /// Speicher.
    #[test]
    fn die_kette_prueft_die_zusage_gegen_ihr_podmodell() {
        use myl_types::zusage::{Kapazitaetszusage, Modellzusage};
        let sk = myl_types::bls::BlsSecretKey::key_gen(&[2; 32]).expect("Schluessel");
        let zusage = |m: Option<Modellzusage>| {
            let mut z = Kapazitaetszusage::neu(kennung(1), EpochId(1), 1024);
            z.modelle.extend(m);
            z.signiere(&sk).expect("signieren");
            z
        };
        let modell = |abdruck: u8, ebenen_hoechstens: u32| Modellzusage { abdruck: [abdruck; 32], ebenen_hoechstens, ebenenzeit_us: 900, gehalten: None };
        let mut st = LedgerState::genesis(1);
        angemeldet(&mut st, 1);
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(1), &zusage(Some(modell(7, 20)))), Err(TransitionError::ZusageUngueltig), "ohne Podmodell");
        zusage_einreichen(&mut st, &miner_adresse(1), &zusage(None)).expect("reiner Speicher");
        st.podmodell = Some(myl_types::podmodell::Podmodell { abdruck: [7; 32], ebenen: 40, kopf_platz: 4, kopf_zeit: 1 });
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(1), &zusage(Some(modell(8, 20)))), Err(TransitionError::ZusageUngueltig), "fremdes Modell");
        assert_eq!(zusage_einreichen(&mut st, &miner_adresse(1), &zusage(Some(modell(7, 45)))), Err(TransitionError::ZusageUngueltig), "mehr als 44");
        zusage_einreichen(&mut st, &miner_adresse(1), &zusage(Some(modell(7, 44)))).expect("alle samt Kopf");
        assert_eq!(modellzusage_der_epoche(&st, &kennung(1), EpochId(1)).map(|m| m.ebenen_hoechstens), Some(44));
    }

    /// ⚑ **Die Fristmeldung** (6.8, 2026-10-22): Drei von fünf übrigen
    /// Mitgliedern messen über der Frist, dann gilt die Zusage in der
    /// nächsten Epoche nicht, und der Gemeldete bekommt einen Verstoß. Zwei
    /// Zeugnisse über der Frist reichen nicht, ein Zeugnis unter der Frist
    /// zählt nicht, ein Fremder und ein doppelter Zeuge machen die Meldung
    /// ungültig, und dieselbe Sperre gibt es nur einmal.
    #[test]
    fn eine_fristmeldung_sperrt_die_zusage_der_naechsten_epoche() {
        use myl_types::fristmeldung::{Fristmeldung, Fristzeugnis};
        use myl_types::zusage::{Kapazitaetszusage, Modellzusage};
        let sk = |b: u8| myl_types::bls::BlsSecretKey::key_gen(&[b.wrapping_add(1); 32]).expect("Schluessel");
        let mut st = LedgerState::genesis(1);
        st.podmodell = Some(myl_types::podmodell::Podmodell { abdruck: [7; 32], ebenen: 40, kopf_platz: 4, kopf_zeit: 1 });
        for b in 1..=7u8 {
            angemeldet(&mut st, b);
        }
        let mut z = Kapazitaetszusage::neu(kennung(1), EpochId(1), 0).mit_modell(Modellzusage {
            abdruck: [7; 32],
            ebenen_hoechstens: 20,
            ebenenzeit_us: 100,
            gehalten: None,
        });
        z.signiere(&sk(1)).expect("signieren");
        zusage_einreichen(&mut st, &miner_adresse(1), &z).expect("Zusage");
        st.epoch = EpochId(2);
        // Zehn Ebenen samt Kopf (1): elf Ebenenzeiten zu 100 µs, doppelt: 2200 µs.
        let kontext = Fristkontext { mitglieder: (1..=6).map(kennung).collect(), ebenen: 10, mit_kopf: true };
        let zeugnis = |b: u8, us: u64| Fristzeugnis::neu(&sk(b), kennung(b), EpochId(2), 0, &kennung(1), us).expect("Zeugnis");
        let meldung = |zs: Vec<Fristzeugnis>| Fristmeldung { epoche: EpochId(2), pod: 0, gemeldeter: kennung(1), zeugnisse: zs };
        let zwei = meldung(vec![zeugnis(2, 2201), zeugnis(3, 5000), zeugnis(4, 2200)]);
        assert_eq!(fristverstoss_einreichen(&mut st, &miner_adresse(2), &zwei, &kontext), Err(TransitionError::FristmeldungUngueltig), "nur zwei ueber der Frist");
        let fremd = meldung(vec![zeugnis(2, 9000), zeugnis(3, 9000), zeugnis(7, 9000)]);
        assert_eq!(fristverstoss_einreichen(&mut st, &miner_adresse(2), &fremd, &kontext), Err(TransitionError::FristmeldungUngueltig), "ein Fremder zeugt");
        let doppelt = meldung(vec![zeugnis(2, 9000), zeugnis(3, 9000), zeugnis(3, 9000)]);
        assert_eq!(fristverstoss_einreichen(&mut st, &miner_adresse(2), &doppelt, &kontext), Err(TransitionError::FristmeldungUngueltig), "doppelt");
        let drei = meldung(vec![zeugnis(2, 2201), zeugnis(3, 5000), zeugnis(5, 9000)]);
        assert_eq!(fristverstoss_einreichen(&mut st, &miner_adresse(6), &drei, &kontext), Err(TransitionError::NichtDerMiner), "nur ein Zeuge reicht ein");
        fristverstoss_einreichen(&mut st, &miner_adresse(2), &drei, &kontext).expect("Meldung");
        assert!(modellzusage_der_epoche(&st, &kennung(1), EpochId(2)).is_some(), "die laufende Epoche bleibt");
        assert!(modellzusage_der_epoche(&st, &kennung(1), EpochId(3)).is_none(), "die naechste ist gesperrt");
        assert!(modellzusage_der_epoche(&st, &kennung(1), EpochId(4)).is_some(), "danach gilt sie wieder");
        assert_eq!(st.verstoesse_im_fenster(&miner_adresse(1), crate::state::VERSTOSS_FENSTER), 1);
        assert_eq!(fristverstoss_einreichen(&mut st, &miner_adresse(2), &drei, &kontext), Err(TransitionError::FristBereitsGemeldet));
    }

    /// Eine Anmeldung steht danach im Register, mit der laufenden Epoche.
    #[test]
    fn eine_anmeldung_steht_im_register() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(7);
        miner_anmelden(&mut st, &miner_adresse(3), &kennung(3), HardwareClass::MediumGpu, GeoRegion::Europe, doppel(3), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
        let eintrag = st.miner.get(&kennung(3)).expect("eingetragen");
        assert_eq!(eintrag.hardware_class, HardwareClass::MediumGpu);
        assert_eq!(eintrag.registration_epoch, 7);
    }

    /// ⚑ **Die Registrierungsepoche setzt die Kette.** Ein selbst
    /// gewähltes Datum hübe den Registrierungsschluss auf.
    #[test]
    fn die_epoche_kommt_aus_dem_zustand() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(42);
        miner_anmelden(&mut st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
        assert_eq!(st.miner[&kennung(1)].registration_epoch, 42);
    }

    /// ⚑ **Eine Klassenänderung behält das Datum.** Sonst machte sie den
    /// Miner jünger und damit für die nächste Zuteilung unqualifiziert.
    #[test]
    fn eine_klassenaenderung_behaelt_das_datum() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(5);
        miner_anmelden(&mut st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("erste");
        st.epoch = EpochId(50);
        miner_anmelden(&mut st, &miner_adresse(1), &kennung(1), HardwareClass::LargeGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("zweite");
        let eintrag = st.miner[&kennung(1)].clone();
        assert_eq!(eintrag.hardware_class, HardwareClass::LargeGpu);
        assert_eq!(eintrag.registration_epoch, 5, "das Datum wanderte mit");
    }

    /// Gegenprobe: Ein Fremder meldet niemanden an.
    #[test]
    fn ein_fremder_meldet_niemanden_an() {
        let mut st = LedgerState::genesis(1);
        assert_eq!(
            miner_anmelden(&mut st, &miner_adresse(9), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32])),
            Err(TransitionError::NichtDerMiner)
        );
        assert!(st.miner.is_empty(), "der Fremde hat eingetragen");
    }

    /// Die Abmeldung wirkt sofort.
    #[test]
    fn eine_abmeldung_wirkt_sofort() {
        let mut st = LedgerState::genesis(1);
        miner_anmelden(&mut st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
        miner_abmelden(&mut st, &miner_adresse(1), &kennung(1)).expect("Abmeldung");
        assert!(st.miner.is_empty());
    }

    /// Gegenprobe: Ein Fremder meldet niemanden ab.
    #[test]
    fn ein_fremder_meldet_niemanden_ab() {
        let mut st = LedgerState::genesis(1);
        miner_anmelden(&mut st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
        assert_eq!(
            miner_abmelden(&mut st, &miner_adresse(9), &kennung(1)),
            Err(TransitionError::NichtDerMiner)
        );
        assert_eq!(st.miner.len(), 1, "der Fremde hat abgemeldet");
    }

    /// Wer nicht angemeldet ist, kann sich nicht abmelden, und das wird
    /// benannt statt stillschweigend hingenommen.
    #[test]
    fn ein_unbekannter_kann_sich_nicht_abmelden() {
        let mut st = LedgerState::genesis(1);
        assert_eq!(
            miner_abmelden(&mut st, &miner_adresse(1), &kennung(1)),
            Err(TransitionError::MinerUnbekannt)
        );
    }

    /// ⚑ **Die Liste ist kanonisch geordnet**, denn daran hängt die
    /// Pod-Bildung: Zwei Knoten mit verschiedener Reihenfolge kämen zu
    /// verschiedenen Zuteilungen, ohne dass etwas kaputt wäre.
    #[test]
    fn die_minerliste_ist_kanonisch_geordnet() {
        let mut st = LedgerState::genesis(1);
        for b in [9u8, 2, 7, 1] {
            miner_anmelden(&mut st, &miner_adresse(b), &kennung(b), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(b), myl_types::latency_attest::PeerIdBytes([0; 32]))
                .expect("Anmeldung");
        }
        let ids: Vec<MinerId> = angemeldete_miner(&st).iter().map(|r| r.miner_id).collect();
        let mut sortiert = ids.clone();
        sortiert.sort();
        assert_eq!(ids, sortiert);
    }

    /// Das Register geht in die Zustandsverpflichtung ein.
    #[test]
    fn das_register_veraendert_das_commitment() {
        let leer = LedgerState::genesis(1);
        let mut mit = LedgerState::genesis(1);
        miner_anmelden(&mut mit, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe, doppel(1), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
        assert_ne!(leer.commitment(), mit.commitment());
    }

    // --- Punkt B11: der Einsatz ---------------------------------------

    /// ⚑ **Es gibt einen Weg, MYL zu hinterlegen** (Fund 145).
    ///
    /// Bis zum 2026-09-03 gab es keinen: `staked` stand im Zustand, und
    /// keine der acht Anweisungen schrieb es.
    #[test]
    fn ein_einsatz_wird_hinterlegt() {
        let mut st = LedgerState::genesis(1);
        st.account_mut(&adresse(1)).balance = 1_000;
        einsatz_hinterlegen(&mut st, &adresse(1), 400).expect("hinterlegen");
        assert_eq!(st.account(&adresse(1)).balance, 600);
        assert_eq!(st.account(&adresse(1)).staked, 400);
    }

    /// Wer nichts hat, hinterlegt nichts.
    #[test]
    fn ohne_deckung_wird_nichts_hinterlegt() {
        let mut st = LedgerState::genesis(1);
        st.account_mut(&adresse(1)).balance = 100;
        assert_eq!(
            einsatz_hinterlegen(&mut st, &adresse(1), 101),
            Err(TransitionError::InsufficientBalance {
                available: 100,
                required: 101
            })
        );
        assert_eq!(st.account(&adresse(1)).staked, 0);
    }

    /// ⚑ **Gekündigtes ist nicht sofort da**, sonst wäre der Einsatz
    /// keiner.
    #[test]
    fn gekuendigtes_liegt_bis_zur_freigabe() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(10);
        st.account_mut(&adresse(1)).balance = 1_000;
        einsatz_hinterlegen(&mut st, &adresse(1), 1_000).expect("hinterlegen");

        let frei_ab = einsatz_kuendigen(&mut st, &adresse(1), 600).expect("kuendigen");
        assert_eq!(frei_ab, 10 + crate::einsatz::SPERRFRIST_EPOCHEN);
        assert_eq!(st.account(&adresse(1)).staked, 400);
        assert_eq!(st.account(&adresse(1)).balance, 0, "das Geld ist noch nicht zurueck");
        assert_eq!(st.account(&adresse(1)).gekuendigt[&frei_ab], 600);

        // Eine Epoche vor der Freigabe ist nichts zu holen.
        st.epoch = EpochId(frei_ab - 1);
        assert_eq!(
            einsatz_abholen(&mut st, &adresse(1)),
            Err(TransitionError::NichtsFaellig)
        );
        // Und in der Freigabe-Epoche schon.
        st.epoch = EpochId(frei_ab);
        assert_eq!(einsatz_abholen(&mut st, &adresse(1)), Ok(600));
        assert_eq!(st.account(&adresse(1)).balance, 600);
        assert!(st.account(&adresse(1)).gekuendigt.is_empty());
    }

    /// Kündigungen derselben Epoche werden zusammengelegt: das ist die
    /// Schranke, die den Zustand begrenzt.
    #[test]
    fn kuendigungen_derselben_epoche_werden_zusammengelegt() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(5);
        st.account_mut(&adresse(1)).balance = 1_000;
        einsatz_hinterlegen(&mut st, &adresse(1), 1_000).expect("hinterlegen");
        for _ in 0..10 {
            einsatz_kuendigen(&mut st, &adresse(1), 50).expect("kuendigen");
        }
        assert_eq!(
            st.account(&adresse(1)).gekuendigt.len(),
            1,
            "zehn Kuendigungen in einer Epoche ergaben zehn Eintraege"
        );
        assert_eq!(st.account(&adresse(1)).gekuendigt.values().sum::<u64>(), 500);
    }

    /// ⚑ **Der Fluchtweg ist zu** (Punkt B11).
    ///
    /// Wer falsch rechnet und sofort kündigt, hätte den Betrag aus
    /// `staked` heraus. Er haftet trotzdem: `apply_verdict` zählt das
    /// Gekündigte mit und nimmt es zuerst, weil es der Auszahlung am
    /// nächsten ist.
    #[test]
    fn wer_kuendigt_entzieht_sich_der_schlachtung_nicht() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(1);
        st.account_mut(&adresse(1)).balance = 1_000;
        einsatz_hinterlegen(&mut st, &adresse(1), 1_000).expect("hinterlegen");
        // Alles kuendigen: `staked` ist danach null.
        einsatz_kuendigen(&mut st, &adresse(1), 1_000).expect("kuendigen");
        assert_eq!(st.account(&adresse(1)).staked, 0);

        // Und trotzdem wird geschlachtet.
        apply_verdict(
            &mut st,
            &verdict(VerdictOutcome::SlashMiner),
            &standard_params(),
        )
        .expect("das Urteil muss greifen");
        let rest: u64 = st.account(&adresse(1)).gekuendigt.values().sum();
        assert!(
            rest < 1_000,
            "die Kuendigung blieb unangetastet, der Fluchtweg ist offen"
        );
        assert_eq!(
            st.account(&adresse(1)).balance,
            0,
            "geschlachtet wurde aus dem Guthaben statt aus der Masse"
        );
    }

    /// Die Gegenprobe zur vorigen: **ohne jeden Einsatz gibt es nichts
    /// zu schlachten**, und das ist eine eigene Antwort und kein
    /// Durchwinken.
    #[test]
    fn ohne_einsatz_greift_kein_urteil() {
        let mut st = LedgerState::genesis(1);
        assert_eq!(
            apply_verdict(
                &mut st,
                &verdict(VerdictOutcome::SlashMiner),
                &standard_params()
            ),
            Err(TransitionError::NoStake)
        );
    }

    // --- Punkt 40, Glied 1: das Bündel in der Kette ---

    fn pod(b: u8) -> myl_types::ids::PodId {
        myl_types::ids::PodId::new([b; 32])
    }

    fn buendel(p: u8, epoche: u64, vtfe: u64) -> PoIBundle {
        PoIBundle {
            epoch: EpochId(epoche),
            pod: pod(p),
            segments_root: MerkleRoot::new([7; 32]),
            vtfe_claimed: vtfe,
            aggregate_sig: myl_types::bls::BlsSignature([0; 96]),
            segmente: 1,
            ausgabenwurzel: myl_types::MerkleRoot::new([0u8; 32]),
            vertreter: Vec::new(),
            sitzungen: Vec::new(),
        }
    }

    fn geheim(b: u8) -> myl_types::bls::BlsSecretKey {
        myl_types::bls::BlsSecretKey::key_gen(&[b.wrapping_add(1); 32]).expect("Schluessel")
    }

    /// Die Mitglieder eines Probe-Pods: die Miner `b` bis `b+n-1`, der
    /// erste ist Koordinator.
    fn besetzung(b: u8, n: u8) -> Vec<(MinerId, myl_types::bls::BlsPublicKey)> {
        (b..b + n).map(|x| (kennung(x), probeschluessel(x))).collect()
    }

    /// Unterschreibt ein Bündel mit **allen** Mitgliedern, wie ein
    /// echter Pod es täte.
    fn unterschreiben(b: &mut PoIBundle, von: u8, n: u8) {
        let msg = myl_types::poi_botschaft::bundle_message(b);
        let sigs: Vec<myl_types::bls::BlsSignature> = (von..von + n)
            .map(|x| geheim(x).sign(&msg).expect("signieren"))
            .collect();
        let agg = myl_types::bls::aggregate_signatures(&sigs).expect("aggregieren");
        b.aggregate_sig = myl_types::bls::BlsSignature(agg.0);
    }

    /// Ein unterschriebenes Bündel des Pods `p`, Mitglieder `von..von+n`.
    fn signiertes_buendel(p: u8, epoche: u64, vtfe: u64, von: u8, n: u8) -> PoIBundle {
        let mut b = buendel(p, epoche, vtfe);
        unterschreiben(&mut b, von, n);
        b
    }

    fn angemeldet(st: &mut LedgerState, b: u8) {
        miner_anmelden(
            st,
            &miner_adresse(b),
            &kennung(b),
            HardwareClass::MediumGpu,
            GeoRegion::Europe,
            doppel(b), myl_types::latency_attest::PeerIdBytes([0; 32]))
            .expect("Anmeldung");
    }

    /// Ein Bündel eines angemeldeten Miners für die laufende Epoche
    /// wird aufgenommen.
    #[test]
    fn ein_buendel_wird_aufgenommen() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        buendel_einreichen(
            &mut st,
            &miner_adresse(1),
            signiertes_buendel(9, 4, 500, 1, 3),
            &kennung(1),
            &besetzung(1, 3),
        )
        .expect("Einreichung");
        assert_eq!(buendel_der_epoche(&st).len(), 1);
        assert_eq!(st.buendel[&pod(9)].vtfe_claimed, 500);
    }

    /// Gegenprobe: Wer nicht angemeldet ist, reicht nichts ein.
    #[test]
    fn ein_unangemeldeter_reicht_nichts_ein() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(9, 4, 500, 1, 3),
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::MinerUnbekannt)
        );
        assert!(st.buendel.is_empty());
    }

    /// ⚑ Gegenprobe: Ein Bündel einer anderen Epoche gilt nicht. Ohne
    /// diese Schranke ließe sich Arbeit aus einer alten Epoche in einer
    /// neuen abrechnen.
    #[test]
    fn ein_buendel_fremder_epoche_gilt_nicht() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        angemeldet(&mut st, 1);
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(9, 3, 500, 1, 3),
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::FremdeEpoche {
                buendel: EpochId(3),
                laufend: EpochId(4)
            })
        );
    }

    /// ⚑ **Stufe 1 je Sitzung:** Ein Bündel mit einer gültigen,
    /// mitunterschriebenen Liste der Sitzungen wird aufgenommen; eine Liste,
    /// deren Summe nicht die Segmentzahl ist, und eine nach dem
    /// Unterschreiben veränderte werden abgewiesen.
    #[test]
    fn die_liste_der_sitzungen_muss_gelten_und_unterschrieben_sein() {
        let z = |s: u64, n: u32| myl_types::Sitzungszeugnis { sitzung: s, segmente: n, wurzel: MerkleRoot::new([s as u8; 32]) };
        let mit = |liste: Vec<myl_types::Sitzungszeugnis>, segmente: u32| {
            let mut b = buendel(9, 4, 500);
            b.segmente = segmente;
            b.sitzungen = liste;
            unterschreiben(&mut b, 1, 3);
            b
        };
        let frisch = || {
            let mut st = LedgerState::genesis(1);
            st.epoch = EpochId(4);
            for b in 1..4u8 {
                angemeldet(&mut st, b);
            }
            st
        };
        let ein = |st: &mut LedgerState, b: PoIBundle| buendel_einreichen(st, &miner_adresse(1), b, &kennung(1), &besetzung(1, 3));
        let mut st = frisch();
        ein(&mut st, mit(vec![z(3, 2), z(8, 5)], 7)).expect("gültige Liste");
        assert_eq!(st.buendel[&pod(9)].sitzungen.len(), 2);
        // ⛔️ Gegenproben, jede richtig unterschrieben: falsche Summe,
        //    nicht aufsteigend, leere Sitzung.
        for (liste, segmente) in [(vec![z(3, 2), z(8, 5)], 8), (vec![z(8, 5), z(3, 2)], 7), (vec![z(3, 0), z(8, 7)], 7)] {
            let mut st = frisch();
            assert_eq!(ein(&mut st, mit(liste, segmente)), Err(TransitionError::SitzungslisteUngueltig));
            assert!(st.buendel.is_empty());
        }
        // ⛔️ Nach dem Unterschreiben verändert (zwei Segmente von der
        //    einen Sitzung zur anderen, die Summe stimmt weiter) oder
        //    gestrichen: Das Aggregat trägt nicht mehr.
        // ⛔️ Über dem Deckel je Bündel, richtig unterschrieben, die Liste
        //    stimmt: abgewiesen. Gegenprobe: genau der Deckel geht.
        let mut st = frisch();
        let n = myl_types::MAX_SEGMENTE_JE_BUENDEL;
        assert_eq!(ein(&mut st, mit(vec![z(3, n + 1)], n + 1)), Err(TransitionError::ZuVieleSegmente));
        assert!(st.buendel.is_empty());
        let mut st = frisch();
        ein(&mut st, mit(vec![z(3, n)], n)).expect("genau der Deckel");
        let mut verschoben = mit(vec![z(3, 2), z(8, 5)], 7);
        verschoben.sitzungen = vec![z(3, 4), z(8, 3)];
        let mut st = frisch();
        assert_eq!(ein(&mut st, verschoben), Err(TransitionError::AggregatUngueltig));
        let mut gestrichen = mit(vec![z(3, 2), z(8, 5)], 7);
        gestrichen.sitzungen.clear();
        assert_eq!(ein(&mut st, gestrichen), Err(TransitionError::AggregatUngueltig));
        assert!(st.buendel.is_empty());
    }

    /// ⚑ Gegenprobe: Zweimal für denselben Pod geht nicht. Sonst
    /// rechnete ein Pod seine Arbeit mehrfach ab.
    #[test]
    fn zweimal_fuer_denselben_pod_geht_nicht() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        buendel_einreichen(
            &mut st,
            &miner_adresse(1),
            signiertes_buendel(9, 4, 500, 1, 3),
            &kennung(1),
            &besetzung(1, 3),
        )
        .expect("erste");
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(9, 4, 900, 1, 3),
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::BuendelExistiert)
        );
        assert_eq!(st.buendel[&pod(9)].vtfe_claimed, 500, "das zweite hat ueberschrieben");
    }

    /// Verschiedene Pods dürfen nebeneinander stehen.
    #[test]
    fn verschiedene_pods_stehen_nebeneinander() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        for p in [1u8, 5, 9] {
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(p, 4, 100, 1, 3),
                &kennung(1),
                &besetzung(1, 3),
            )
            .expect("Einreichung");
        }
        assert_eq!(buendel_der_epoche(&st).len(), 3);
    }

    /// ⚑ **Das Leeren gehört zum Abschluss.** Ohne es wüchse der
    /// Zustand unbegrenzt, und D7 wäre gebrochen.
    #[test]
    fn das_leeren_gibt_die_zahl_zurueck() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        for p in [1u8, 5] {
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(p, 4, 100, 1, 3),
                &kennung(1),
                &besetzung(1, 3),
            )
            .expect("Einreichung");
        }
        assert_eq!(buendel_leeren(&mut st), 2);
        assert!(st.buendel.is_empty());
        assert_eq!(buendel_leeren(&mut st), 0, "das zweite Leeren fand noch etwas");
    }

    /// ⚑ **Nur der Koordinator reicht ein** (Fund 144).
    ///
    /// Sonst könnte jedes Mitglied dasselbe Bündel einreichen, und die
    /// Dublettensperre entschiede nach Reihenfolge statt nach
    /// Zuständigkeit.
    #[test]
    fn ein_anderes_mitglied_reicht_nicht_ein() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        assert_eq!(
            buendel_einreichen(
                &mut st,
                // Miner 2 ist Mitglied, aber nicht Koordinator.
                &miner_adresse(2),
                signiertes_buendel(9, 4, 500, 1, 3),
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::NichtKoordinator)
        );
        assert!(st.buendel.is_empty());
    }

    /// ⚑ **Ohne Besetzung wird nichts aufgenommen** (Fund 144).
    ///
    /// Das ist der Normalfall bei einer erfundenen Pod-Kennung: Die
    /// Zuteilung kennt sie nicht, der Aufrufer hat nichts zu übergeben.
    #[test]
    fn ein_pod_ohne_besetzung_wird_abgewiesen() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        angemeldet(&mut st, 1);
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(9, 4, 500, 1, 3),
                &kennung(1),
                &[],
            ),
            Err(TransitionError::PodOhneMitglieder)
        );
    }

    /// ⚑ **Die Aggregatsignatur wird bei der Aufnahme geprüft**
    /// (Fund 144), nicht erst beim Epochenabschluss.
    ///
    /// Bis zum 2026-09-02 kam ein Bündel mit einer Attrappe als
    /// Unterschrift in den Zustand und blieb dort bis zum
    /// Epochenwechsel. Jeder angemeldete Miner konnte den Zustand so mit
    /// Bündeln für erfundene Pods füllen.
    #[test]
    fn eine_attrappe_als_unterschrift_kommt_nicht_hinein() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                // Nicht unterschrieben: die Nullsignatur.
                buendel(9, 4, 500),
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::AggregatUngueltig)
        );
        assert!(st.buendel.is_empty(), "das Buendel steht trotzdem im Zustand");
    }

    /// ⚑ **Und eine Unterschrift der falschen Leute gilt auch nicht.**
    ///
    /// Die Gegenprobe zur vorigen: Ein vollständig und richtig
    /// unterschriebenes Bündel, aber von einem anderen Mitgliedersatz
    /// als dem, der zu diesem Pod gehört. **Das ist der eigentliche
    /// Angriff**, denn eine Nullsignatur fällt jedem auf.
    #[test]
    fn eine_fremde_besetzung_traegt_die_unterschrift_nicht() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..7u8 {
            angemeldet(&mut st, b);
        }
        // Unterschrieben von 4,5,6; geprüft gegen 1,2,3.
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                signiertes_buendel(9, 4, 500, 4, 3),
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::AggregatUngueltig)
        );
        // Und mit der richtigen Besetzung geht dasselbe Bündel durch:
        // sonst prüfte der Test nur, dass irgendetwas scheitert.
        buendel_einreichen(
            &mut st,
            &miner_adresse(4),
            signiertes_buendel(9, 4, 500, 4, 3),
            &kennung(4),
            &besetzung(4, 3),
        )
        .expect("mit der richtigen Besetzung");
    }

    /// ⚑ **Ein nachträglich erhöhter Anspruch bricht die Unterschrift.**
    ///
    /// `vtfe_claimed` steht in der Signierbotschaft, damit der
    /// Koordinator die beanspruchte Arbeitsmenge nach dem Einsammeln
    /// der Unterschriften nicht erhöhen kann. Der Test hält fest, dass
    /// die **Aufnahme** das jetzt merkt.
    #[test]
    fn ein_nachtraeglich_erhoehter_anspruch_faellt_durch() {
        let mut st = LedgerState::genesis(1);
        st.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut st, b);
        }
        let mut b = signiertes_buendel(9, 4, 500, 1, 3);
        b.vtfe_claimed = 5_000_000;
        assert_eq!(
            buendel_einreichen(
                &mut st,
                &miner_adresse(1),
                b,
                &kennung(1),
                &besetzung(1, 3),
            ),
            Err(TransitionError::AggregatUngueltig)
        );
    }

    /// Bündel gehen in die Zustandsverpflichtung ein.
    #[test]
    fn ein_buendel_veraendert_das_commitment() {
        let mut ohne = LedgerState::genesis(1);
        ohne.epoch = EpochId(4);
        for b in 1..4u8 {
            angemeldet(&mut ohne, b);
        }
        let mut mit = ohne.clone();
        buendel_einreichen(
            &mut mit,
            &miner_adresse(1),
            signiertes_buendel(9, 4, 500, 1, 3),
            &kennung(1),
            &besetzung(1, 3),
        )
        .expect("Einreichung");
        assert_ne!(ohne.commitment(), mit.commitment());
    }

    // ⚑ **Die Testreihe zur Arbeitsverteilung ist am 2026-09-03
    // entfernt worden** (Fund 161), zusammen mit der Methode, die sie
    // prüfte: `arbeitsverteilung_setzen` war nie über eine `Anweisung`
    // erreichbar und hätte auf einem echten Knoten die Zustandswurzel
    // gespalten. Die Gegenprobe dazu steht jetzt in
    // `myl-tokenomics/src/vtfe.rs`, wo die Gewichte **gerechnet** und
    // nicht mehr gesetzt werden.

    /// ⚑ **Ein Schlüssel, der nicht zur Kennung gehört, wird
    /// abgewiesen.** Sonst trüge das Register einen fremden Schlüssel
    /// unter dieser Kennung, und die Aggregatprüfung eines Pods liefe
    /// gegen den falschen.
    #[test]
    fn ein_fremder_schluessel_wird_abgewiesen() {
        let mut st = LedgerState::genesis(1);
        assert_eq!(
            miner_anmelden(
                &mut st,
                &miner_adresse(1),
                &kennung(1),
                HardwareClass::SmallGpu,
                GeoRegion::Europe,
                doppel(2), myl_types::latency_attest::PeerIdBytes([0; 32])),
            Err(TransitionError::SchluesselPasstNicht)
        );
        assert!(st.miner.is_empty());
    }

    /// ⚑ **Eine Netzadresse, die kein Ed25519-Punkt ist, wird abgewiesen**
    /// (Fund 701), bei der ersten Anmeldung wie bei einer Neuanmeldung; die
    /// bestehende bleibt dann unverändert.
    #[test]
    fn eine_netzadresse_ohne_punkt_wird_abgewiesen() {
        use myl_types::latency_attest::PeerIdBytes;
        let kein_punkt = (0u8..=255)
            .map(|i| PeerIdBytes([i; 32]))
            .find(|p| !p.ist_ed25519_punkt())
            .expect("unter 256 gleichen Folgen ist einer kein Punkt");
        let mut st = LedgerState::genesis(1);
        let anmelden = |st: &mut LedgerState, adresse| {
            miner_anmelden(st, &miner_adresse(1), &kennung(1), HardwareClass::SmallGpu, GeoRegion::Europe,
                doppel(1), adresse)
        };
        assert_eq!(anmelden(&mut st, kein_punkt), Err(TransitionError::NetzadresseKeinPunkt));
        assert!(st.miner.is_empty(), "eine abgewiesene Anmeldung hat das Register veraendert");
        anmelden(&mut st, PeerIdBytes([0; 32])).expect("ein Punkt");
        assert_eq!(anmelden(&mut st, kein_punkt), Err(TransitionError::NetzadresseKeinPunkt));
        assert_eq!(st.miner[&kennung(1)].netzadresse, PeerIdBytes([0; 32]));
    }

    /// Der eingetragene Schlüssel ist der, mit dem unterschrieben wurde.
    #[test]
    fn der_eingetragene_schluessel_ist_der_unterschreibende() {
        let mut st = LedgerState::genesis(1);
        angemeldet(&mut st, 3);
        assert_eq!(st.miner[&kennung(3)].schluessel, probeschluessel(3));
    }

    /// ⚑ **Ein Prüfer ohne die grossen Sammlungen rechnet denselben Block**
    /// (zustandslose Validierung, 2026-10-29): Der Erzeuger hält alles,
    /// zeichnet auf und gibt den Zeugen heraus; der Prüfer hält die kleinen
    /// Sammlungen und vom grossen Baum nur die Wurzel. Der Block überweist
    /// an ein bestehendes und an ein neues Konto, leert eines (es fällt
    /// weg), eröffnet eine Sitzung und räumt eine abgelaufene samt Fach
    /// auf. Beide kommen zur selben Wurzel, auch danach noch.
    #[test]
    fn ein_pruefer_ohne_grosse_sammlungen_rechnet_denselben_block() {
        let (mut voll, alt) = state_mit_sitzung(500);
        for i in 20..220u8 {
            voll.account_mut(&adresse(i)).balance = 1_000 + u64::from(i);
        }
        voll.epoch = EpochId(100 + SITZUNG_NACHFRIST + 1);
        let block = |z: &mut LedgerState| {
            transfer(z, &adresse(20), &adresse(21), 5).expect("bestehend");
            transfer(z, &adresse(22), &adresse(240), 7).expect("neu");
            let alles = z.account(&adresse(23)).balance;
            transfer(z, &adresse(23), &adresse(24), alles).expect("leer");
            let k = Sitzungskontrakt::neu(adresse(25), adresse(2), grenzen(1_000, 300, u64::MAX), myl_types::sitzung::Grenzen::gesperrt(), vec![adresse(10)], EpochId(0), EpochId(400), 16).expect("gültig");
            sitzung_eroeffnen(z, &adresse(25), k).expect("eröffnen");
            assert_eq!(sitzung_aufraeumen(z).len(), 1);
            z.leere_konten_entfernen();
        };
        let mut pruefer = voll.zustandslos();
        assert_eq!(pruefer.wurzel(), voll.wurzel(), "derselbe Stand");
        assert_eq!(pruefer.accounts.anzahl(), 0, "der Prüfer hält keine Konten");
        let mut ohne_konto = pruefer.clone();
        let mut gefaelscht_bei = pruefer.clone();

        voll.aufzeichnen_beginnen();
        block(&mut voll);
        let zeuge = voll.zeuge_nehmen().expect("bezeugbar");
        let nachher = voll.wurzel();
        assert!(!voll.accounts.contains_key(&adresse(23)), "das leere Konto fiel weg");
        assert!(voll.sitzung(&alt).is_none());
        let zeuge: crate::state::Zeuge = borsh::from_slice(&borsh::to_vec(&zeuge).unwrap()).unwrap();

        pruefer.zeuge_einsetzen(&zeuge).expect("trägt");
        block(&mut pruefer);
        assert_eq!(pruefer.wurzel(), nachher, "dieselbe Wurzel");
        assert!(pruefer.zeuge_eingehalten());
        pruefer.zeuge_abschliessen(true);
        assert_eq!(pruefer.wurzel(), nachher, "auch nur mit der Wurzel");
        assert_eq!(pruefer.accounts.anzahl(), 0);

        // Gegenproben. Der Zeuge gehört zum Stand vor dem Block: Ein
        // Prüfer von danach nimmt ihn nicht.
        assert_eq!(voll.zustandslos().zeuge_einsetzen(&zeuge), Err(crate::state::Zeugenfehler::FremdeWurzel));
        // Fehlt ein berührtes Konto, fällt der Zugriff auf.
        let mut ohne = zeuge.clone();
        ohne.accounts.retain(|(a, _)| *a != adresse(21));
        let vorher = ohne_konto.wurzel();
        let sicherung = ohne_konto.sichern();
        ohne_konto.zeuge_einsetzen(&ohne).expect("was drin ist, passt");
        block(&mut ohne_konto);
        ohne_konto.wurzel();
        assert!(!ohne_konto.zeuge_eingehalten(), "ein Zugriff daneben fällt auf");
        // Abgewiesen: der Rest über die Sicherung, der grosse Baum hier.
        ohne_konto.zuruecksetzen(sicherung);
        ohne_konto.zeuge_abschliessen(false);
        assert_eq!(ohne_konto.wurzel(), vorher, "abgewiesen: zurück auf davor");
        // Ein gefälschtes Guthaben passt nicht zum Teilbaum.
        let mut gefaelscht = zeuge.clone();
        if let Some((_, Some(k))) = gefaelscht.accounts.iter_mut().find(|(a, _)| *a == adresse(20)) {
            k.balance += 1_000_000;
        }
        assert_eq!(gefaelscht_bei.zeuge_einsetzen(&gefaelscht), Err(crate::state::Zeugenfehler::EintragFalsch));
    }

    /// ⚑ **Die leichte Form und die Kontobeweise** (2026-10-29): Aus der
    /// leichten Form entsteht ein zustandsloser Stand mit derselben Wurzel,
    /// der den nächsten Block mit Zeugen rechnet. ⛔️ Ein Konto, in die
    /// grosse Sammlung der leichten Form geschmuggelt, wird abgewiesen, ein
    /// Anhängsel ebenso. Kontobeweise eines vollen Knotens tragen gegen die
    /// Wurzel des leichten Stands, gefälschte nicht, auch nicht für das
    /// Fehlen eines vorhandenen Kontos.
    #[test]
    fn die_leichte_form_und_kontobeweise() {
        let (mut voll, _) = state_mit_sitzung(500);
        for i in 20..120u8 {
            voll.account_mut(&adresse(i)).balance = 1_000 + u64::from(i);
        }
        let bytes = voll.leicht_bytes();
        let mut leicht = LedgerState::aus_leicht(&bytes).expect("lesbar");
        assert_eq!(leicht.wurzel(), voll.wurzel(), "dieselbe Wurzel");
        assert_eq!(leicht.accounts.anzahl(), 0);
        // Weiter mit Zeugen.
        voll.aufzeichnen_beginnen();
        transfer(&mut voll, &adresse(20), &adresse(21), 5).unwrap();
        let zeuge = voll.zeuge_nehmen().unwrap();
        leicht.zeuge_einsetzen(&zeuge).expect("trägt");
        transfer(&mut leicht, &adresse(20), &adresse(21), 5).unwrap();
        assert_eq!(leicht.wurzel(), voll.wurzel());
        assert!(leicht.zeuge_eingehalten());
        leicht.zeuge_abschliessen(true);
        // Geschmuggelt.
        let (z, w) = bytes.split_at(bytes.len() - 32);
        let mut geschmuggelt: LedgerState = borsh::from_slice(z).unwrap();
        geschmuggelt.accounts.insert(adresse(99), crate::state::AccountState { balance: 1 << 40, ..crate::state::AccountState::neu(EpochId(0)) });
        let mut b = borsh::to_vec(&geschmuggelt).unwrap();
        b.extend_from_slice(w);
        assert!(LedgerState::aus_leicht(&b).is_none(), "ein geschmuggeltes Konto");
        let mut anhang = z.to_vec();
        anhang.push(0);
        anhang.extend_from_slice(w);
        assert!(LedgerState::aus_leicht(&anhang).is_none(), "ein Anhängsel");
        // Kontobeweise.
        let beweise = voll.kontobeweise(&[adresse(20), adresse(21), adresse(250)]).unwrap();
        for k in &beweise {
            assert!(leicht.kontobeweis_traegt(k), "{:?}", k.adresse);
        }
        assert!(beweise[2].konto.is_none(), "das Fehlen ist belegt");
        let mut falsch = beweise[0].clone();
        falsch.konto.as_mut().unwrap().balance += 1;
        assert!(!leicht.kontobeweis_traegt(&falsch));
        let mut weg = beweise[1].clone();
        weg.konto = None;
        assert!(!leicht.kontobeweis_traegt(&weg), "Fehlen eines vorhandenen");
        assert!(leicht.kontobeweise(&[adresse(20)]).is_none(), "ein leichter Stand stellt keine aus");
    }

    /// ⚑ **Das Aufräumen ist begrenzt** (2026-10-29): Über der Grenze rückt
    /// der Rest in das Fach der nächsten Epoche und fällt dort weg.
    #[test]
    fn das_aufraeumen_ist_begrenzt() {
        let mut state = LedgerState::genesis(1);
        let mut ids = Vec::new();
        for i in 0..5u8 {
            let k = Sitzungskontrakt::neu(adresse(1), adresse(2), grenzen(1_000, 300, u64::MAX), myl_types::sitzung::Grenzen::gesperrt(), vec![adresse(10 + i)], EpochId(0), EpochId(100), 16).expect("gültig");
            ids.push(sitzung_eroeffnen(&mut state, &adresse(1), k).expect("eröffnen"));
        }
        state.epoch = EpochId(100 + SITZUNG_NACHFRIST + 1);
        assert_eq!(sitzung_aufraeumen_hoechstens(&mut state, 2).len(), 2);
        assert_eq!(state.sitzungen.anzahl(), 3);
        state.epoch = EpochId(100 + SITZUNG_NACHFRIST + 2);
        assert_eq!(sitzung_aufraeumen_hoechstens(&mut state, 2).len(), 2);
        state.epoch = EpochId(100 + SITZUNG_NACHFRIST + 3);
        assert_eq!(sitzung_aufraeumen_hoechstens(&mut state, 2).len(), 1);
        assert_eq!(state.sitzungen.anzahl(), 0);
        assert_eq!(state.sitzungsablauf.anzahl(), 0, "kein Fach bleibt liegen");
    }

    /// ⚑ **Vorgemerkte Auszahlungen werden begrenzt je Block gebucht**
    /// (2026-10-30): zusammengefasst je Konto, nach Adresse, höchstens die
    /// Grenze; die Summe bleibt.
    #[test]
    fn vorgemerkte_auszahlungen_werden_begrenzt_gebucht() {
        let mut state = LedgerState::genesis(1);
        for i in 0..10u8 {
            auszahlung_vormerken(&mut state, &adresse(i), 100);
        }
        auszahlung_vormerken(&mut state, &adresse(3), 5);
        auszahlung_vormerken(&mut state, &adresse(4), 0);
        assert_eq!(state.auszahlungen_offen.anzahl(), 10);
        assert_eq!(auszahlungen_buchen(&mut state, 4), 4);
        assert_eq!(state.account(&adresse(3)).balance, 105, "zusammengefasst");
        assert_eq!(state.account(&adresse(4)).balance, 0, "noch nicht dran");
        assert_eq!(auszahlungen_buchen(&mut state, 4), 4);
        assert_eq!(auszahlungen_buchen(&mut state, 4), 2);
        assert_eq!(auszahlungen_buchen(&mut state, 4), 0);
        let summe: u64 = (0..10u8).map(|i| state.account(&adresse(i)).balance).sum();
        assert_eq!(summe, 1_005);
    }

    /// ⚑ **Ausgelagert ist derselbe Zustand** (2026-10-30): Ein Zustand mit
    /// ausgelagertem grossen Baum und einer im Speicher rechnen über viele
    /// Blöcke dieselbe Wurzel und geben Byte für Byte denselben Zeugen und
    /// dieselben Kontobeweise; ausgelagert steht nur ein Bruchteil des
    /// Baums im Speicher.
    #[test]
    fn ausgelagert_ist_derselbe_zustand() {
        let mut speicher = LedgerState::genesis(1);
        for i in 0..3_000u32 {
            let mut b = [0u8; 32];
            b[..4].copy_from_slice(&i.to_le_bytes());
            speicher.account_mut(&Address::new(b)).balance = 1_000;
        }
        let mut platte = speicher.clone();
        let pfad = std::env::temp_dir().join(format!("myl-zustand-seiten-{}", std::process::id()));
        platte.baum_auslagern(&pfad).expect("Ablage");
        assert_eq!(platte.wurzel(), speicher.wurzel());
        let (im_speicher, belegt) = platte.baum_groessen();
        assert!(im_speicher < 600 && belegt > 0, "{im_speicher} Knoten im Speicher, {belegt} Bytes ausgelagert");
        let adr = |i: u32| {
            let mut b = [0u8; 32];
            b[..4].copy_from_slice(&i.to_le_bytes());
            Address::new(b)
        };
        for runde in 0..20u32 {
            let block = |z: &mut LedgerState| {
                for j in 0..25u32 {
                    let von = adr((runde * 131 + j * 17) % 3_000);
                    let nach = adr((runde * 71 + j * 29) % 3_500);
                    let _ = transfer(z, &von, &nach, 1 + u64::from(j));
                }
                let leer = adr((runde * 13) % 3_000);
                let alles = z.account(&leer).balance;
                let _ = transfer(z, &leer, &adr(1), alles);
                z.leere_konten_entfernen();
            };
            speicher.aufzeichnen_beginnen();
            platte.aufzeichnen_beginnen();
            block(&mut speicher);
            block(&mut platte);
            let a = speicher.zeuge_nehmen().expect("Zeuge");
            let b = platte.zeuge_nehmen().expect("Zeuge");
            assert_eq!(a, b, "Runde {runde}: der Zeuge");
            assert_eq!(platte.wurzel(), speicher.wurzel(), "Runde {runde}");
            let k = [adr(runde), adr(4_000)];
            assert_eq!(platte.kontobeweise(&k), speicher.kontobeweise(&k));
        }
        assert_eq!(platte.commitment(), speicher.commitment());
        std::fs::remove_file(&pfad).ok();
    }
}
