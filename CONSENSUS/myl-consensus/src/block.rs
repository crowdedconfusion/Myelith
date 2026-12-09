//! Blockstruktur — Whitepaper Kap. 3.5, Anhang A.5.
//!
//! Ein Block enthält Transaktionen, PoI-Bündel, Challenges und
//! Verdicts (Anhang A.5) sowie die Epochen-Metadaten, die ihn in die
//! Kette einhängen.
//!
//! ## Kanonische Typen statt Dubletten (Fund A8)
//!
//! Bis v0.4.0 definierte diese Datei **eigene** Fassungen von
//! `PoiBundle`, `Challenge` und `Verdict` — mit anderen Feldern als die
//! Typen, die die übrigen Komponenten tatsächlich produzieren:
//!
//! | hier (alt) | kanonisch |
//! |---|---|
//! | `PoiBundle { segment_id, commitment_hash, pod_id: [u8;32], signature: [u8;96] }` | `myl_types::PoIBundle { epoch, pod, segments_root, vtfe_claimed, aggregate_sig }` |
//! | `Challenge { segment_id, first_divergence, challenger, accused }` | `myl_types::Challenge` (mit beiden Pods **und** beiden Hashes) |
//! | `Verdict { segment_id, winner, loser, slash_amount }` | `myl_ledger::Verdict { segment_id, miner, checker, outcome }` |
//!
//! Die Folge war eine stille Integrationslücke: `myl-pod` erzeugt
//! `myl_types::PoIBundle` (das Epochen-Aggregat aus Anhang A.1), aber
//! `Block::add_poi_bundle` nahm eine per-Segment-Struktur — der Pfad
//! Pod → Block war nicht verdrahtet, obwohl beide Seiten als
//! „vollständig" geführt wurden. Ebenso hätte kein `Verdict` des
//! Verifiers je in den Ledger gebucht werden können.
//!
//! Diese Datei definiert deshalb keine Protokolltypen mehr, sondern
//! verwendet die kanonischen. Rohe `[u8; 32]`/`[u8; 96]`-Felder sind
//! durch die Newtypes aus `myl-types` ersetzt — genau dafür gibt es
//! SHARED_TYPES.
//!
//! **Konsens-Feld:** Die Blockkodierung ist Teil des Konsensvertrags.
//! Änderungen nur über Governance (Kap. 10.3).

use borsh::{BorshDeserialize, BorshSerialize};
use myl_ledger::transitions::Verdict;
use myl_types::bls::{BlsPublicKey, BlsSignature};
use myl_types::miner::HardwareClass;
use myl_types::node_metadata::GeoRegion;
use myl_types::ids::SitzungId;
use myl_types::sitzung::{Sitzungskontrakt, Vorhaben};
use myl_types::challenge::Challenge;
use myl_types::core_types::PoIBundle;
use myl_types::hash::Hash;
use myl_types::ids::{Address, MinerId};

/// Wie viele Blöcke auf eine Epoche gehen.
///
/// **Abgeleitet, nicht gesetzt:** Epochenlänge geteilt durch Blockzeit,
/// also 3600 s / 6 s.
///
/// ⚑ **Seit dem 2026-12-07 6 s statt 2 s** (Entscheidung des
/// Projektinhabers nach Abwägung der Sicherheit): Ein voller Block braucht
/// weltweit rund 2,3 s bis zu allen Knoten; bei 2 s entstehen vor der
/// Endgültigkeit regelmässig Gabeln, teure Blöcke drängen die Prüfung über
/// den Slot, und eine Uhrabweichung von einer Sekunde ist ein halber Slot.
/// Die Stunde je Epoche bleibt, also 600 Blöcke. Beide sind Governance-Parameter
/// (`myl_governance::Parameter::{Epochenlaenge, Blockzeit}`), und ein
/// Test dort hält diese Zahl gegen sie.
///
/// ⚑ **Der Wert steht hier als Konstante und nicht als Abfrage der
/// Registry**, und das ist Absicht: Die Zuordnung Höhe → Epoche geht in
/// die Blockprüfung ein, und eine Blockprüfung, die einen abstimmbaren
/// Wert liest, macht die Gültigkeit eines Blocks von einem Zustand
/// abhängig, der sich ändern kann, während der Block schon in der Kette
/// steht. Wer die Epochenlänge ändern will, ändert damit einen
/// Konsensvertrag und nicht einen Parameter.
pub const BLOECKE_JE_EPOCHE: u64 = 600;

/// Die Epoche, zu der eine Blockhöhe gehört.
///
/// **Die Epoche folgt aus der Höhe, nicht aus der Uhr.** Eine
/// Zuordnung über Zeitstempel wäre nicht deterministisch: Zwei ehrliche
/// Knoten mit leicht verschiedenen Uhren ordneten denselben Block
/// verschiedenen Epochen zu, und damit fiele die Zustandswurzel
/// auseinander. Die Höhe ist die einzige Größe, über die sich alle
/// einig sind, bevor sie sich einig sein müssen.
///
/// **Was das kostet, gehört dazugesagt:** Stehen die Blöcke still,
/// stehen auch die Epochen still. Prägung, EMA und Fristen hängen dann
/// am Fortschritt der Kette und nicht an der Wanduhr. Für ein
/// Protokoll, dessen Arbeit ohnehin in Blöcken abgerechnet wird, ist das
/// die richtige Richtung; für eine Frist, die in Sekunden gedacht ist,
/// ist es eine Näherung, die man kennen muss.
pub fn epoche_fuer_hoehe(hoehe: u64) -> u64 {
    hoehe / BLOECKE_JE_EPOCHE
}

/// Der Kopf eines Blocks.
///
/// ⚑ **Hieß bis zum 2026-08-27 `BlockHeader`, und der Name war der
/// Fehler.** Er trug kein Höhenfeld, und die Probekette hat deshalb die
/// Höhe in `epoch` geschrieben — eine Doppelbelegung, die trägt, solange
/// eine Epoche ein Block ist, und bricht, sobald es das nicht mehr ist.
/// Ein Kopf, der die Höhe führt, heißt nicht nach der Epoche.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct BlockHeader {
    /// Blockhöhe: die Stellung in der Kette, um genau eins wachsend.
    ///
    /// **Der Genesis-Block hat Höhe 0.** Die Höhe ist die Größe, an der
    /// ein Nachzügler seine Lücke abzählt, und sie ist die einzige, die
    /// das darf: Sie wächst um eins je Block, ohne Ausnahme.
    pub height: u64,
    /// Epochennummer.
    ///
    /// **Folgt aus der Höhe** ([`epoche_fuer_hoehe`]) und wird beim
    /// Übernehmen dagegen geprüft. Sie steht trotzdem im Kopf, damit ein
    /// Block für sich lesbar bleibt — wer ihn aus dem Speicher holt,
    /// soll nicht erst die Umrechnung kennen müssen. Ein mitgeführter
    /// Wert, der geprüft wird, ist keine zweite Wahrheit, sondern eine
    /// Prüfsumme; einer, der es nicht wird, ist eine Einladung.
    pub epoch: u64,
    /// Vorheriger Block-Hash.
    pub prev_block_hash: Hash,
    /// Zeitstempel (Unix-Millisekunden), **unverbindlich**.
    ///
    /// ⛔️ **Nie im Rechenpfad** (2026-11-03): Der Erzeuger setzt ihn frei,
    /// und niemand prüft ihn. Eine Untergrenze (nie früher als der
    /// Vorgänger) schützte nichts, denn jeder spätere Wert bliebe frei, und
    /// eine Obergrenze hinge an der Uhr des Prüfenden, wäre also nicht
    /// deterministisch. Zeit im Protokoll ist die Höhe; wer eine Frist
    /// braucht, rechnet in Blöcken oder Epochen. Er bleibt für Menschen und
    /// Werkzeuge, die einen Block lesen.
    pub timestamp_ms: u64,
    /// Commitment über den Ledger-Zustand **nach** Anwendung dieses
    /// Blocks (`myl_ledger::LedgerState::commitment()`).
    ///
    /// Ohne dieses Feld kann ein Validator nur prüfen, ob die Bytes des
    /// Blocks gleich sind — nicht, ob der Vorschlagende die
    /// Zustandsübergänge korrekt angewendet hat. Ein Leader könnte einen
    /// syntaktisch einwandfreien Block mit falsch gebuchtem Slashing
    /// vorschlagen, und das Komitee hätte nichts, woran es den Fehler
    /// festmachen könnte.
    pub state_root: Hash,
    /// ⚑ **Das Zertifikat eines Prüfpunkts** (Festlegung des
    /// Projektinhabers vom 2026-10-27, ersetzt `saatquelle`): der Beleg,
    /// dass mehr als zwei Drittel des Stimmsatzes den Block an einer Höhe
    /// `150 · n` bestätigt haben ([`crate::pruefpunkt`]). Ein späterer Block
    /// trägt es, sobald es beisammen ist.
    ///
    /// **Aus ihm kommt die Saat der Stichprobe**: Das Zertifikat des
    /// Epochenwechsels entsteht erst, nachdem die Bündel der Epoche
    /// feststehen, also kann es niemand beim Einreichen kennen. Der Rückfall
    /// auf den Blockhash (Fund 120, unbegrenzter Mahlraum) entfällt; hängt
    /// die Abstimmung, wartet die Ziehung auf das nächste Zertifikat.
    ///
    /// 📌 Hier stand bis zum 2026-10-27 `saatquelle: Option<Vec<u8>>`, rohe
    /// Bytes eines Commitzertifikats, die den Vorgänger bestätigten: ein
    /// Feld, das erst gelesen werden musste, um zu wissen, ob es überhaupt
    /// ein Zertifikat war. Ein typisiertes Feld kennt diesen Fall nicht.
    pub pruefpunkt: Option<crate::pruefpunkt::Pruefpunktzertifikat>,
    /// ⚑ **Der Slot des Blocks** (2026-11-04, Erzeugerplan): Wer
    /// unterschreibt, muss für ihn gezogen sein
    /// ([`crate::erzeugerplan::ziehen`]), und er liegt nach dem Slot des
    /// Vorgängers. Ein Zeitabschnitt fester Länge je Netz ab der Unix-Zeit;
    /// die Kette rechnet nie mit der Uhr, nur der Knoten prüft beim
    /// Annehmen, dass der Slot begonnen hat. Angehängt, die
    /// Feldreihenfolge ist Konsensvertrag.
    pub slot: u64,
}

impl BlockHeader {
    /// ⚑ **Die Kernform des Kopfs** (2026-12-04, H7): das Zertifikat mit
    /// gekürzter ML-DSA-Liste. Was der Blockhash deckt; für den vollen und
    /// den gekürzten Kopf dieselben Bytes.
    pub fn kern(&self) -> Self {
        let mut k = self.clone();
        if let Some(z) = k.pruefpunkt.as_mut() {
            z.signaturen_pq = z.signaturen_pq.gekuerzt();
        }
        k
    }
}

/// Trennzeichen für die Transaktionsunterschrift.
pub const DST_TRANSAKTION: &[u8] = b"MYELITH_TRANSAKTION_v1";

/// Trennzeichen für die Unterschrift des Erzeugers unter einem Block.
pub const DST_BLOCK_ERZEUGER: &[u8] = b"MYELITH_BLOCK_ERZEUGER_v1";

/// Die Botschaft des Erzeugers zu einem Blockhash: `DST_BLOCK_ERZEUGER ‖ Hash`.
pub fn erzeugernachricht_zum_hash(hash: &Hash) -> Vec<u8> {
    let mut m = DST_BLOCK_ERZEUGER.to_vec();
    m.extend_from_slice(hash.as_bytes());
    m
}

/// **Die Unterschrift des Erzeugers** (2026-10-27).
///
/// # ⚑ Warum der Schlüssel mitkommt und keine Kennung
///
/// Eine Kennung ist der Hash eines Schlüssels, und aus einem Hash folgt
/// kein Schlüssel. Ein Übernehmer ohne Stimmsatz könnte eine Unterschrift
/// unter einer blossen Kennung nie prüfen; mit dem Schlüssel kann er es
/// immer, und mit Stimmsatz prüft er zusätzlich, dass es **der** Schlüssel
/// dieses Mitglieds ist. Die Kennung folgt daraus
/// ([`Erzeugerunterschrift::erzeuger`]), ein zweites Feld dafür liesse sich
/// abweichend füllen.
///
/// ⚑ **Zwei Unterschriften, beide Pflicht** (2026-12-04, E8a C2): BLS und
/// ML-DSA-87 über dieselbe Botschaft, die zweite im Kontext
/// [`myl_types::pq::kontext::ERZEUGER`]. Ohne das zweite Bein übernähme, wer
/// BLS bricht, Erzeugerplätze (Inhalt und Reihenfolge der Blöcke).
///
/// ⚑ **Vom ML-DSA-Schlüssel nur der Fingerabdruck** (2026-12-04, H7 und
/// CONSENSUS 9.2): Die Kennung folgt aus BLS-Schlüssel und Fingerabdruck; den
/// ganzen Schlüssel (2 592 Byte, ein Drittel eines leeren Blocks) trägt der
/// Stimmsatz, und der Prüfer reicht ihn herein. Mit sich führt ihn die
/// Unterschrift nur auf einem Netz, das seinen Erzeuger aus dem ersten Block
/// lernt und keinen Satz hat ([`Self::pq_schluessel`]).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Erzeugerunterschrift {
    /// Der öffentliche BLS-Schlüssel des Erzeugers.
    pub schluessel: BlsPublicKey,
    /// Die BLS-Unterschrift über [`Block::erzeugernachricht`].
    pub signatur: BlsSignature,
    /// SHA3-256 über den ML-DSA-87-Schlüssel des Erzeugers.
    pub pq_fingerabdruck: [u8; 32],
    /// Der ganze ML-DSA-87-Schlüssel, nur wo kein Satz ihn trägt (ein Netz,
    /// das seinen Erzeuger lernt); sonst `None`.
    pub pq_schluessel: Option<myl_types::pq::MlDsaSchluessel>,
    /// Die ML-DSA-87-Unterschrift über dieselbe Botschaft.
    pub signatur_pq: myl_types::pq::MlDsaSignatur,
}

impl Erzeugerunterschrift {
    /// Unterschreibt `nachricht` mit beiden Schlüsseln, ohne den ganzen
    /// ML-DSA-Schlüssel mitzuführen.
    pub fn neu(bund: &myl_types::pq::Schluesselbund, nachricht: &[u8]) -> Result<Self, myl_types::bls::BlsError> {
        Self::neu_mit(bund, nachricht, false)
    }

    /// Wie [`Self::neu`]; mit `schluessel_mit` führt sie den ganzen
    /// ML-DSA-Schlüssel mit (ein Netz, das seinen Erzeuger lernt).
    pub fn neu_mit(bund: &myl_types::pq::Schluesselbund, nachricht: &[u8], schluessel_mit: bool) -> Result<Self, myl_types::bls::BlsError> {
        let pq = bund.pq.oeffentlich();
        Ok(Self {
            schluessel: bund.bls.public_key()?,
            signatur: bund.bls.sign(nachricht)?,
            pq_fingerabdruck: pq.fingerabdruck(),
            pq_schluessel: schluessel_mit.then(|| pq.clone()),
            signatur_pq: bund.pq.signiere(myl_types::pq::kontext::ERZEUGER, nachricht),
        })
    }

    /// Der Kennschlüssel des Erzeugers.
    pub fn kennschluessel(&self) -> myl_types::pq::Kennschluessel {
        myl_types::pq::Kennschluessel { bls: self.schluessel, pq: self.pq_fingerabdruck }
    }

    /// Die Kennung des Erzeugers: aus beiden Schlüsseln.
    pub fn erzeuger(&self) -> MinerId {
        MinerId::aus_schluessel(&self.kennschluessel())
    }

    /// ⚑ **Tragen beide Unterschriften über `nachricht`?** (UND)
    ///
    /// `pq` ist der ML-DSA-Schlüssel aus dem Satz; ohne ihn gilt der
    /// mitgeführte. Welcher es auch ist: Sein Fingerabdruck muss der
    /// genannte sein, sonst gäbe ein fremder Schlüssel die Kennung des Opfers.
    pub fn traegt(&self, nachricht: &[u8], pq: Option<&myl_types::pq::MlDsaSchluessel>) -> bool {
        let Some(pq) = pq.or(self.pq_schluessel.as_ref()) else {
            return false;
        };
        pq.fingerabdruck() == self.pq_fingerabdruck
            && self.schluessel.verify(nachricht, &self.signatur)
            && pq.gilt(myl_types::pq::kontext::ERZEUGER, nachricht, &self.signatur_pq)
    }
}

/// Eine Unterschrift unter einem Block, die nicht trägt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnterschriftTraegtNicht;

/// Höchstens so viele Festlegungen oder Aufdeckungen trägt eine
/// Transaktion; mehr weist die Kette als Ganzes ab.
pub const PRUEFUNGEN_JE_TX: usize = 64;

/// Was eine Transaktion anweist.
///
/// ⚑ **Kein Absenderfeld.** Wer die Anweisung erteilt, steht in
/// [`Transaktion::absender`] und wird aus dem Schlüssel abgeleitet, mit
/// dem unterschrieben wurde. Ein zusätzliches Feld „Absender" ließe sich
/// abweichend füllen, und dann unterschriebe A für B.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Anweisung {
    /// MYL verbrennen und dafür Inferenz-Credits erhalten (Kap. 5).
    Burn {
        /// Betrag in MYL-Kleinstbeträgen.
        betrag: u64,
    },
    /// MYL an ein anderes Konto überweisen.
    Ueberweisung {
        /// Empfängerkonto.
        nach: Address,
        /// Betrag in MYL-Kleinstbeträgen.
        betrag: u64,
    },
    /// Einen Session-Kontrakt eröffnen (Kap. 8.2).
    SitzungEroeffnen {
        /// Die Grenzen.
        kontrakt: Sitzungskontrakt,
    },
    /// Eine Session vorzeitig beenden. Nur der Inhaber.
    SitzungWiderrufen {
        /// Welche.
        sitzung: SitzungId,
    },
    /// Unter einer Session ausgeben. Nur der Agent.
    SitzungAusgeben {
        /// Was.
        vorhaben: Vorhaben,
        /// Die Vollmacht, falls nicht der Agent selbst einreicht.
        ///
        /// ⚑ **Angehängt und nicht eingefügt** (2026-09-03): Die
        /// Feldreihenfolge ist Protokollvertrag.
        ///
        /// **Ohne dieses Feld kann eine gerechnete Anfrage nicht
        /// abgebucht werden.** Ein Harness hält einen Bearer-Token und
        /// keinen Schlüssel; es kann keine Kettentransaktion signieren,
        /// also muss der Betreiber einreichen und die Kette die
        /// Vollmacht des Agenten anerkennen.
        vollmacht: Option<myl_types::vollmacht::Vollmacht>,
    },
    /// Sich als Miner anmelden oder die Hardware-Klasse ändern
    /// (Punkt 40, Glied 3a).
    ///
    /// ⚑ **Kein Feld für die Registrierungsepoche.** Sie setzt die
    /// Kette aus ihrem eigenen Zustand; ein selbst gewähltes Datum
    /// hübe den Registrierungsschluss aus Anhang A.2 auf, der gerade
    /// verhindern soll, dass sich jemand kurzfristig anmeldet, um eine
    /// Zuteilung zu beeinflussen.
    ///
    /// ⚑ **Und kein Feld für die Kennung.** Sie folgt aus dem
    /// Schlüssel, mit dem unterschrieben wurde, wie beim Absender: Ein
    /// zusätzliches Feld ließe sich abweichend füllen, und dann meldete
    /// A für B an.
    MinerAnmelden {
        /// Die Hardware-Klasse, in der gearbeitet wird.
        hardware: HardwareClass,
        /// Die Zone, in der gerechnet wird (Entscheidung 3b).
        ///
        /// ⚑ **Eine Angabe, keine Messung.** Sie entscheidet, in welchem
        /// Topf der Miner gemischt wird; wer eine falsche nennt, bremst
        /// die Zone, in die er sich setzt, und die Vergütung folgt der
        /// Arbeit. Der Gewinn gegenüber einer gegossipten Region ist
        /// nicht Wahrheit, sondern **Gleichheit**: Sie steht im
        /// Konsenszustand und ist für jeden Leser dieselbe.
        zone: GeoRegion,
        /// Wo der Miner im Netz erreichbar ist (Punkt 46).
        netzadresse: myl_types::latency_attest::PeerIdBytes,
    },
    /// Sich als Miner abmelden.
    ///
    /// **Angehängt und nicht eingefügt**, wie `ProposeMitPolka` im
    /// Rundenwechsel: Die Reihenfolge der Marken ist Teil des
    /// Konsensvertrags, und Borsh kodiert sie als Zahl.
    MinerAbmelden,
    /// Ein PoI-Bündel für die laufende Epoche einreichen
    /// (Punkt 40, Glied 1).
    ///
    /// ⚑ **Das Bündel trägt die Leistung des Pods, nicht die des
    /// Einzelnen.** `vtfe_claimed` gilt für den ganzen Pod; wer davon
    /// welchen Anteil bekommt, wird aus Besetzung und Zuschnitt
    /// **abgeleitet** (Festlegung vom 2026-08-31). Ein Feld „mein
    /// Anteil" gäbe es hier nicht, auch wenn jemand eines wollte: Ein
    /// Pod könnte damit intern umverteilen, und niemand außerhalb
    /// könnte widersprechen.
    /// Hinterlegt einen Einsatz (Punkt B11).
    ///
    /// ⚑ **Bis zum 2026-09-03 gab es keinen Weg dorthin** (Fund 145).
    /// `staked` stand im Zustand, der ganze wirtschaftliche
    /// Sicherheitsbau hing daran, und keine Anweisung schrieb es.
    ///
    /// **Additiv angehängt, nie eingefügt:** Die Reihenfolge der
    /// Varianten ist Konsensvertrag.
    EinsatzHinterlegen {
        /// In MYL-Kleinstbeträgen.
        betrag: u64,
    },
    /// Kündigt einen Teil des Einsatzes (Punkt B11).
    ///
    /// ⚑ **Der Betrag haftet weiter**, bis er abgeholt ist; die
    /// Sperrfrist verschiebt die Auszahlung, sie beendet die Haftung
    /// nicht.
    EinsatzKuendigen {
        /// In MYL-Kleinstbeträgen.
        betrag: u64,
    },
    /// Holt fälligen gekündigten Einsatz ins Guthaben (Punkt B11).
    EinsatzAbholen,
    BuendelEinreichen {
        /// Das Bündel.
        buendel: PoIBundle,
    },
    /// Trägt das Auszahlungskonto eines Miners ein oder ändert es
    /// (Fund 167).
    ///
    /// # ⚑ Warum es diese Variante geben muss
    ///
    /// `myl_ledger::transitions::auszahlungskonto_eintragen` gab es seit
    /// dem 2026-09-01, mit vollständiger Berechtigungsregel und eigenen
    /// Tests. **Nur führte kein Weg dorthin:** Ausserhalb der Tests rief
    /// sie niemand, weil keine `Anweisung` sie trug. **Ohne Eintrag kein
    /// Anteil**, und damit hätte auf einem echten Netz kein einziger
    /// Miner je etwas bekommen, ohne dass irgendwo ein Fehler entstanden
    /// wäre. Gefunden bei der Auswertung des Gesamtlaufs.
    ///
    /// ⚑ **Angehängt und nicht eingefügt.** Die Reihenfolge der
    /// Varianten ist Protokollvertrag: Borsh kodiert sie als Index, und
    /// eine eingeschobene Variante verschöbe jede dahinter.
    ///
    /// # ⚑ Warum die Kennung ein Feld ist, anders als bei `MinerAnmelden`
    ///
    /// Bei der Anmeldung folgt die Kennung aus dem Absender, denn nur
    /// der Miner selbst darf. **Hier nicht:** Jede weitere Eintragung
    /// gehört dem **eingetragenen kalten Konto**, und das ist gerade
    /// nicht die Kennung. Ohne das Feld liesse sich ein Auszahlungskonto
    /// nach der ersten Eintragung nie wieder ändern, und genau dafür ist
    /// die Trennung da.
    ///
    /// Ein falsch gefülltes Feld ist ungefährlich: Der Übergang prüft
    /// den Unterzeichner gegen die genannte Kennung und weist ab.
    AuszahlungskontoEintragen {
        /// Für welchen Miner.
        kennung: MinerId,
        /// Wohin die Erträge gehen.
        konto: Address,
    },
    /// `TrainingssegmentEinreichen`: Ein Pod liefert seine
    /// Trainingsarbeit ab (Whitepaper Kap. 7.2).
    ///
    /// ⚑ **Angehängt und nicht eingefügt**, wie jede Variante seit dem
    /// 2026-09-03: Borsh kodiert sie als Index, und eine eingeschobene
    /// Variante verschöbe jede dahinter.
    ///
    /// # ⚑ Warum es diese Variante geben muss
    ///
    /// `myl_types::trainingssegment::Trainingssegment` steht seit dem
    /// 2026-09-05 als Arbeitsklasse da, und **kein Weg führte dorthin**:
    /// Ein Pod konnte rechnen, aber nichts abliefern. Dieselbe Lage wie
    /// bei `AuszahlungskontoEintragen` (Fund 167) und bei der ganzen
    /// Kiste `myl-train` (Fund 183).
    ///
    /// # ⚑ Der Pod steht im Klartext, das Segment nennt ihn nicht
    ///
    /// `Trainingssegment` trägt einen `pod_pfad` aus Miner-Kennungen,
    /// aber keine `PodId`. Der Übergang braucht sie, um Dubletten zu
    /// sperren und um gegen den Trainingsplan zu prüfen.
    ///
    /// **Ein falsch gefülltes Feld ist ungefährlich:** Der Übergang
    /// leitet Koordinator und Besetzung aus dieser Kennung ab und prüft
    /// den Unterzeichner dagegen.
    TrainingssegmentEinreichen {
        /// Welcher Pod.
        pod: myl_types::ids::PodId,
        /// Das Segment.
        segment: myl_types::trainingssegment::Trainingssegment,
    },
    /// `SchuldspruchEinreichen`: Ein Streitfall endet, **mit Beleg**
    /// (Whitepaper Kap. 6.6, Anhang B.3).
    ///
    /// ⚑ **Angehängt und nicht eingefügt**, aus demselben Grund wie
    /// oben.
    ///
    /// # ⚑ Warum der Beleg in der Anweisung steht
    ///
    /// `Block::verdicts` gab es seit jeher, und das Feld trug einen
    /// Schuldspruch **ohne Nachweis**: Täter und Kopfgeldempfänger als
    /// blosse Namen. Bis zum 2026-09-06 wandte die Kette es nicht an,
    /// und **allein das** hat davor geschützt, dass ein Blockerzeuger
    /// jeden schlachten kann (Fund 192).
    ///
    /// Hier trägt die Anweisung den Beleg mit sich, und der Beleg trägt
    /// sich selbst: Er ist die **eigene Unterschrift des Beschuldigten**
    /// über den strittigen Übergang, in der Rolle Shard. Wer ihn nicht
    /// hat, kann niemanden benennen.
    ///
    /// ⚑ **Was er belegt und was nicht.** Er belegt die
    /// **Urheberschaft**, also wen es trifft. Dass die Rechnung falsch
    /// war, entscheidet die Bisektion; diese Anweisung setzt sie
    /// voraus, statt sie zu ersetzen.
    SchuldspruchEinreichen {
        /// Das strittige Segment.
        segment: myl_types::ids::SegmentId,
        /// Der Beleg, der den Ausgang trägt.
        beleg: myl_types::schuldbeleg::Belegart,
        /// Das Konto, das den Einsatz verliert.
        beschuldigt: myl_types::ids::Address,
        /// Das Konto, das das Kopfgeld erhält.
        anzeigend: myl_types::ids::Address,
    },
    /// ⚑ **Eine Kapazitätszusage einreichen** (Stufe 4 des Dispatchers,
    /// 2026-10-21): je Netzmodell Ebenen und Ebenenzeit, gültig ab einer
    /// künftigen Epoche. **Angehängt und nicht eingefügt**: Die Reihenfolge
    /// der Marken ist Teil des Konsensvertrags.
    ///
    /// Die Unterschrift in der Zusage gilt unter dem **registrierten**
    /// Schlüssel des Miners; die Transaktion selbst beweist nur, wer sie
    /// einreicht.
    ZusageEinreichen {
        /// Die Zusage, vom Halter unterschrieben.
        zusage: myl_types::zusage::Kapazitaetszusage,
    },
    /// ⚑ **Eine Fristmeldung einreichen** (Stufe 4, 6.8, 2026-10-22): Ein
    /// Mitglied hat seinen Bereich langsamer gerechnet, als es zugesagt hat,
    /// und eine Mehrheit der übrigen hat das je selbst gemessen.
    /// **Angehängt und nicht eingefügt**, aus demselben Grund wie oben.
    ///
    /// Einreichen darf nur ein Zeuge der Meldung; Pod und Bereich des
    /// Gemeldeten leitet die Kette selbst ab, aus Zuteilung und Schnitt der
    /// laufenden Epoche.
    FristverstossEinreichen {
        /// Die Meldung samt Zeugnissen.
        meldung: myl_types::fristmeldung::Fristmeldung,
    },
    /// ⚑ **Ein Archivbeleg** (Archivknoten, 2026-10-23): die Blöcke der
    /// Stichproben des Absenders in dieser Epoche, als Bytes, und je ein
    /// Beweis gegen die Historienwurzel der Langzeitgrenze. Angehängt.
    ///
    /// Die Blöcke stehen als Bytes und nicht als `Block`, denn ein Block
    /// trägt Transaktionen; der Ledger braucht nur ihren Hash, und der ist
    /// der Hash genau dieser Bytes.
    ArchivBelegen {
        /// Die Blöcke, in der Folge der Stichproben.
        bloecke: Vec<Vec<u8>>,
        /// Je Block der Beweis.
        beweise: Vec<myl_types::historie::Beweis>,
    },
    /// ⚑ **Ein Mitglied des Gremiums nennt die Teilwurzel** des Abschnitts,
    /// den die Splitter halten (2026-10-23; seit 2026-12-05 Kopien und
    /// Splitter). Angehängt.
    ArchivTeilwurzel {
        /// Die Wurzel über die Gruppenwurzeln des Abschnitts.
        wurzel: myl_types::hash::Hash,
        /// ⚑ Die Grösse des Abschnitts in der Archivform, in Bytes
        /// (2026-12-05, Konzept Archiv D): gilt nur zusammen mit der Wurzel,
        /// und aus ihr folgt die Kapazität, die das Archiv belegt.
        bytes: u64,
    },
    /// ⚑ **Ein Splitter belegt seinen Teil** der gezogenen Gruppe
    /// (2026-10-23). Angehängt.
    ArchivTeilBelegen {
        /// Der Teil.
        stueck: Vec<u8>,
        /// Die Pfade zur Teilwurzel.
        beweis: myl_types::archivteile::Teilbeweis,
    },
    /// ⚑ **Ein Beleg für eine Doppelunterschrift** (2026-10-27, CONSENSUS
    /// 7.6): zwei Blöcke derselben Höhe vom selben Erzeuger oder zwei
    /// Prüfpunktstimmen eines Wählers für dieselbe Höhe. Die Kette prüft
    /// ihn und schlachtet nach der Matrix (Validator, Doppelsignatur), der
    /// Melder bekommt das Kopfgeld. Angehängt.
    DoppelbelegEinreichen {
        /// Der Beleg (in einer `Box`: Er ist viel grösser als die übrigen
        /// Anweisungen; die Kodierung ist dieselbe).
        beleg: Box<crate::double_signing::Doppelbeleg>,
    },
    /// ⚑ **Checker legen sich fest** (Stufe 2, Festlegung des
    /// Projektinhabers vom 2026-10-29): je Ziehung (gezogene Epoche, Pod,
    /// Segment) der Hash über den Befund, bevor irgendwer aufdeckt
    /// ([`myl_ledger::pruefung::festlegung`]). Gebündelt, höchstens
    /// [`PRUEFUNGEN_JE_TX`] je Transaktion: Ein Pod allein wird voll
    /// gezogen, und eine Transaktion je Ziehung sprengte die Grenze je
    /// Absender im Mempool. Angehängt.
    PruefungFestlegen {
        /// Je Ziehung die Festlegung.
        festlegungen: Vec<(u64, myl_types::ids::PodId, u32, myl_types::hash::Hash)>,
    },
    /// ⚑ **Checker decken auf** (2026-10-29): je Ziehung Befund und Salz zu
    /// ihrer Festlegung, gebündelt wie oben. Angehängt.
    PruefungAufdecken {
        /// Je Ziehung Befund und Salz.
        aufdeckungen: Vec<(u64, myl_types::ids::PodId, u32, myl_ledger::pruefung::Pruefbefund, [u8; 32])>,
    },
    /// ⚑ **Eine Schiedsstimme** (T6d, Whitepaper 6.6, Festlegung des
    /// Projektinhabers vom 2026-10-29): Ein Validator hat die strittige
    /// Layer an der strittigen Position nachgerechnet. `pod_falsch` heisst,
    /// der Ausgang des Pods weicht ab. Zählen nur Mitglieder des Stimmsatzes;
    /// mehr als zwei Drittel des Gewichts entscheiden. Angehängt.
    SchiedsstimmeAbgeben {
        /// Die gezogene Epoche.
        epoche: u64,
        /// Der Pod.
        pod: myl_types::ids::PodId,
        /// Das Segment.
        segment: u32,
        /// Das Ergebnis des Nachrechnens.
        pod_falsch: bool,
    },
    /// ⚑ **Ein Differenzbeweis zweier Zwillinge** (Whitepaper 6.4 und 6.6,
    /// Festlegung des Projektinhabers vom 2026-10-29): dasselbe Segment,
    /// zwei Ausgaben, je mit Beweis gegen die Bündel. Die Kette legt für
    /// genau dieses Segment in beiden Pods einen Prüfauftrag an
    /// ([`myl_ledger::pruefung::differenz_melden`]). Angehängt.
    DifferenzMelden {
        /// Die Epoche der Bündel.
        epoche: u64,
        /// Pod `a` und `b` des Beweises.
        pod_a: myl_types::ids::PodId,
        pod_b: myl_types::ids::PodId,
        /// Der Beweis (in einer `Box`: Er ist grösser als die übrigen
        /// Anweisungen; die Kodierung ist dieselbe).
        beweis: Box<myl_types::Differenzbeweis>,
    },
    /// ⚑ **Eine Prüfpunktstimme als Transaktion** (2026-11-03, 7.8): Ein
    /// Mitglied des Stimmsatzes bezeugt den Prüfpunkt an `hoehe` mit dem
    /// Hash, den die Kette dort hat; die Unterschrift der Transaktion ist
    /// seine. Für Stimmen, die nicht im Zertifikat stehen: zu spät, vom
    /// Erzeuger weggelassen, oder es kam keines zustande. Zählt für Teilnahme
    /// und Topf, je Prüfpunkt einmal, in der laufenden und der vorigen
    /// Epoche. Angehängt.
    PruefpunktBezeugen {
        /// Die Höhe des Prüfpunkts.
        hoehe: u64,
        /// Der Hash des Blocks an dieser Höhe.
        block_hash: Hash,
    },
    /// ⚑ **Den Verschluesselungsschluessel eintragen** (2026-11-03): An ihn
    /// gehen die Werte der verteilten Schluesselerzeugung fuer die Saat
    /// (`myl_ledger::saat`). Er gilt fuer Runden, die danach angelegt werden;
    /// eine laufende behaelt den festgehaltenen. Angehaengt.
    SaatschluesselEintragen {
        /// Der oeffentliche Schluessel (ristretto255).
        schluessel: myl_types::anteilchiffre::Verschluesselungsschluessel,
    },
    /// ⚑ **Austeilen fuer die Saat der Epoche `epoche`** (2026-11-03), im
    /// ersten Drittel der Epoche davor: Bindung, Kenntnisnachweis und je
    /// Sitz eine Chiffre. Angehaengt.
    SaatAusteilen {
        /// Die Zielepoche.
        epoche: u64,
        /// Die Austeilung (in einer `Box`: Sie ist gross).
        austeilung: Box<myl_ledger::saat::Austeilung>,
    },
    /// ⚑ **Beschwerde gegen eine Austeilung** (2026-11-03): Der Absender
    /// findet fuer seinen Sitz `nummer` bei `austeiler` keinen passenden
    /// Wert. Im zweiten Drittel. Angehaengt.
    SaatBeschweren {
        /// Die Zielepoche.
        epoche: u64,
        /// Gegen wen.
        austeiler: myl_types::MinerId,
        /// Der eigene Sitz.
        nummer: u64,
    },
    /// ⚑ **Offenlegen auf eine Beschwerde** (2026-11-03): Der Austeiler legt
    /// den Wert fuer Sitz `nummer` offen; nur ein passender kommt hinein.
    /// Angehaengt.
    SaatOffenlegen {
        /// Die Zielepoche.
        epoche: u64,
        /// Der Sitz.
        nummer: u64,
        /// Der Wert, 32 Bytes, hoechstwertiges zuerst.
        wert: [u8; 32],
    },
    /// ⚑ **Signaturanteile fuer `β` der Epoche `epoche`** (2026-11-03), je
    /// Sitz des Absenders einer. Angehaengt.
    SaatAnteile {
        /// Die Epoche der Saat.
        epoche: u64,
        /// Sitznummer und Anteil.
        teile: Vec<(u64, BlsSignature)>,
    },
    /// ⚑ **Festlegung fuer die hybride Saat der Epoche `epoche`** (E8b,
    /// 2026-12-04): `SHA3-256(DST ‖ e ‖ Kennung ‖ r)`, im ersten Drittel der
    /// Epoche davor. Als Transaktion mit BLS und ML-DSA-87 unterschrieben,
    /// also auch nach einem Bruch von BLS nicht faelschbar. Angehaengt.
    SaatFestlegen {
        /// Die Zielepoche.
        epoche: u64,
        /// Die Festlegung.
        festlegung: [u8; 32],
    },
    /// ⚑ **Aufdeckung des festgelegten Werts** (E8b), im letzten Drittel
    /// der Epoche davor. Angehaengt.
    SaatAufdecken {
        /// Die Zielepoche.
        epoche: u64,
        /// Der Wert `r`.
        wert: [u8; 32],
    },
    /// ⚑ **Der Beleg eines Teils aus einem vergangenen Abschnitt**
    /// (2026-12-05, Konzept Archiv C2): Je Epoche zieht der Zustand Proben
    /// über alle vergangenen Abschnitte; der Halter des gezogenen Teils
    /// belegt ihn gegen die Teilwurzel des Abschnitts. Angehängt.
    ArchivAltteilBelegen {
        /// Die Grenze des Abschnitts.
        grenze: u64,
        /// Der Teil.
        stueck: Vec<u8>,
        /// Die Pfade zur Teilwurzel des Abschnitts.
        beweis: myl_types::archivteile::Teilbeweis,
    },
    /// ⚑ **Ein Konto meldet sich als Gateway an** (getrennte Kenntnis,
    /// 2026-12-05): mit beiden öffentlichen Schlüsseln, die genau dieses
    /// Konto ergeben müssen. In der Anweisung und nicht aus dem Zeugen, damit
    /// sie das Kürzen nach der Sperrfrist überleben. Angehängt.
    GatewayAnmelden {
        schluessel: myl_types::pq::Doppelschluessel,
        /// Wo Nutzer das Gateway im Netz erreichen.
        netzadresse: myl_types::latency_attest::PeerIdBytes,
    },
    /// Der Inhaber eines Sitzungskontrakts sperrt Credits in einem Kanal zu
    /// einem Gateway. Angehängt.
    KanalEroeffnen {
        eroeffnung: myl_types::kanal::Kanaleroeffnung,
    },
    /// Das Gateway rechnet einen Kanal bis zu einem offengelegten Glied ab,
    /// zugeordnet der Epoche der Anfragen. Angehängt.
    ///
    /// ⚑ `von` ist die Untergrenze des schon Abgerechneten (Entscheidung vom
    /// 2026-12-07): gültig bei `von ≤ abgerechnet < index`; die Gebühr zählt
    /// `index − von`, die Kette prüft vom gespeicherten Glied aus.
    KanalAbrechnen {
        sitzung: myl_types::ids::SitzungId,
        epoche: u64,
        von: u64,
        index: u64,
        glied: myl_types::hash::Hash,
    },
    /// Der Inhaber schliesst einen Kanal; danach läuft die Frist. Angehängt.
    KanalSchliessen {
        sitzung: myl_types::ids::SitzungId,
    },
    /// Löst einen Kanal nach der Frist auf; jeder darf. Angehängt.
    KanalAufloesen {
        sitzung: myl_types::ids::SitzungId,
    },
    /// Ein Pod belegt die Freigabe eines Gateways mit dem höchsten Glied, das
    /// er bekam. Angehängt.
    ///
    /// ⚑ `von` wie bei [`Anweisung::KanalAbrechnen`]: gültig bei `von ≤
    /// belegt < index`, Gebühr nach `index − von`.
    FreigabeBelegen {
        freigabe: myl_types::freigabe::Freigabe,
        von: u64,
        index: u64,
        glied: myl_types::hash::Hash,
    },
    /// ⚑ **Die Tür bucht auf Epoche, Pod und Sitzung der Arbeit**
    /// (Fund 745): wie [`Anweisung::SitzungAusgeben`], dazu als bezahlt
    /// gezählt für `pod` in `epoche` (die laufende oder die vorige). Die
    /// Kette nimmt nur den kanonischen Pod der Sitzung an (Fund 746), also
    /// den, der sie rechnet. Angehängt.
    SitzungAusgebenFuer {
        vorhaben: Vorhaben,
        vollmacht: Option<myl_types::vollmacht::Vollmacht>,
        epoche: u64,
        pod: myl_types::ids::PodId,
        sitzung: u64,
    },
}

/// Die Bytes, über die der Absender unterschreibt.
///
/// ⚑ **Die Kennung der Kette steht mit darin und nicht in der
/// Transaktion.** Eine Transaktion, die für Kette A unterschrieben
/// wurde, scheitert damit auf Kette B an der Prüfung, ohne dass 32
/// zusätzliche Bytes durch jedes Netz wandern. Ohne diese Bindung wäre
/// jede Testnetz-Überweisung auf dem Hauptnetz gültig.
///
/// **Und die Nummer steht mit darin**, sonst wäre dieselbe Unterschrift
/// beliebig oft einlösbar.
///
/// ⚑ **Beide Schluessel des Absenders stehen darin** (2026-12-04, E8c): der
/// BLS-Schluessel und der Fingerabdruck des ML-DSA-Schluessels, also genau
/// das, woraus die Adresse folgt. Dieselben Bytes unterschreiben beide
/// Verfahren.
pub fn transaktionsbytes(
    netz: &Hash,
    absender: &myl_types::pq::Kennschluessel,
    nonce: u64,
    max_gebuehr: u64,
    anweisung: &Anweisung,
) -> Vec<u8> {
    let kodiert = borsh::to_vec(anweisung).expect("Anweisung ist stets serialisierbar");
    let mut msg = Vec::with_capacity(DST_TRANSAKTION.len() + 32 + 48 + 32 + 16 + kodiert.len());
    msg.extend_from_slice(DST_TRANSAKTION);
    msg.extend_from_slice(netz.as_bytes());
    msg.extend_from_slice(&absender.bls.0);
    msg.extend_from_slice(&absender.pq);
    msg.extend_from_slice(&nonce.to_le_bytes());
    msg.extend_from_slice(&max_gebuehr.to_le_bytes());
    msg.extend_from_slice(&kodiert);
    msg
}

/// Warum eine Transaktion nicht gilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransaktionsFehler {
    /// Die Unterschrift passt nicht zu Schlüssel, Kette, Nummer oder
    /// Anweisung.
    SignaturStimmtNicht,
    /// ⚑ Die ML-DSA-87-Unterschrift passt nicht (2026-12-04). Unter UND
    /// genügt die BLS-Unterschrift allein nicht.
    QuantensichereSignaturStimmtNicht,
    /// Der öffentliche Schlüssel ist kein gültiger Gruppenpunkt.
    SchluesselUngueltig,
    /// ⚑ Der gekürzte Zeuge (`TxZeuge::Bekannt`) braucht die Schlüssel im
    /// Konto, und dort stehen keine (CONSENSUS 9.4, 2026-12-08).
    SchluesselNichtImKonto,
}

impl std::fmt::Display for TransaktionsFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SignaturStimmtNicht => write!(f, "Unterschrift stimmt nicht"),
            Self::QuantensichereSignaturStimmtNicht => write!(f, "ML-DSA-Unterschrift stimmt nicht"),
            Self::SchluesselUngueltig => write!(f, "Schlüssel ist kein gültiger Gruppenpunkt"),
            Self::SchluesselNichtImKonto => write!(f, "das Konto trägt keine Schlüssel; die erste Transaktion geht voll"),
        }
    }
}

impl std::error::Error for TransaktionsFehler {}

/// Eine unterschriebene Anweisung an das Ledger.
///
/// ⚑ **Bis zum 2026-08-28 trug eine Transaktion keine Unterschrift**
/// (Fund 85). Es gab nur `Burn`, und ein fremder Burn zerstört nur das
/// Geld des Opfers, statt es zu nehmen; das machte die Lücke unauffällig
/// und nicht harmlos. **Mit einer Überweisung wäre daraus Diebstahl
/// geworden:** Jeder hätte jedes Konto leeren können, indem er die
/// Anweisung einfach hinschreibt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Transaktion {
    /// ⚑ **Das Konto, das anweist** (seit H7, 2026-12-04: die Adresse statt
    /// des BLS-Schlüssels). Sie folgt aus beiden Schlüsseln im Zeugen
    /// ([`Address::aus_schluessel`]); [`Self::pruefe`] hält sie dagegen. Ein
    /// anderer Schlüssel ergibt ein anderes Konto.
    pub absender: Address,
    /// Fortlaufende Nummer dieses Kontos, gegen Wiedereinspielung.
    pub nonce: u64,
    /// ⚑ **Höchstens so viel Gebühr zahlt der Absender** (2026-10-27,
    /// Festlegung des Projektinhabers, G1): Liegt Grundpreis mal Bytes
    /// darüber, wartet die Transaktion, statt teurer zu werden, als der
    /// Absender unterschrieben hat. `u64::MAX` heisst: ohne Grenze.
    /// Unterschrieben wie alles andere.
    pub max_gebuehr: u64,
    /// Was getan werden soll.
    pub anweisung: Anweisung,
    /// ⚑ **Schlüssel und Unterschriften, voll oder gekürzt** ([`TxZeuge`]).
    pub zeuge: TxZeuge,
}

/// ⚑ **Der Zeuge einer Transaktion** (2026-12-04, H7): beide Schlüssel und
/// beide Unterschriften über [`transaktionsbytes`], BLS und ML-DSA-87 im
/// Kontext [`myl_types::pq::kontext::TRANSAKTION`], beide Pflicht (UND). Wer
/// BLS bricht, bewegt damit kein Konto.
///
/// Kennung und Blockhash decken ihn nur über [`TxZeuge::zeugenhash`]; ein
/// Archiv ersetzt ihn nach Endgültigkeit und Sperrfrist durch diesen Hash.
/// Prüfen lässt sich nur die volle Form.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum TxZeuge {
    /// Alles, was die Prüfung braucht.
    Voll {
        /// Der BLS-Schlüssel des Absenders.
        bls: BlsPublicKey,
        /// Seine BLS-Unterschrift.
        signatur: BlsSignature,
        /// Sein ML-DSA-87-Schlüssel.
        pq: myl_types::pq::MlDsaSchluessel,
        /// Seine ML-DSA-87-Unterschrift.
        signatur_pq: myl_types::pq::MlDsaSignatur,
    },
    /// Was davon bleibt: der Zeugenhash der vollen Form.
    Gekuerzt([u8; 32]),
    /// ⚑ **Nur die beiden Unterschriften** (CONSENSUS 9.4, Festlegung des
    /// Projektinhabers vom 2026-12-08): Die Schlüssel stehen im Konto
    /// (`AccountState::schluessel`, abgelegt mit der ersten vollen
    /// Transaktion), und geprüft wird gegen sie. 2 640 Byte weniger je
    /// Transaktion. ⛔️ Gilt nur, wenn das Konto die Schlüssel **zu Beginn
    /// des Blocks** trägt; eine volle Transaktion desselben Kontos weiter
    /// vorn im Block genügt nicht, sonst hinge die Gültigkeit an der
    /// Reihenfolge der Prüfung.
    Bekannt {
        /// Die BLS-Unterschrift.
        signatur: BlsSignature,
        /// Die ML-DSA-87-Unterschrift.
        signatur_pq: myl_types::pq::MlDsaSignatur,
    },
    /// Was von [`Self::Bekannt`] bleibt: ihr Zeugenhash.
    BekanntGekuerzt([u8; 32]),
    /// ⚑ **Was von [`Self::Voll`] als erster eines Kontos bleibt: die
    /// Schlüssel und der Zeugenhash** (2026-12-08). ⛔️ Die erste Transaktion
    /// eines Kontos ([`Transaktion::ist_erste_des_kontos`]) legt seine
    /// Schlüssel ins Konto (CONSENSUS 9.4), und der Zustand
    /// hängt an ihnen; ohne sie käme das Nachrechnen gekürzter Geschichte zu
    /// einer anderen Wurzel (Probe
    /// `eine_gekuerzte_datei_rechnet_zum_selben_stand_nach`). Jede spätere
    /// verliert die Schlüssel beim Kürzen, so bleibt die Archivform klein.
    /// Prüfen lässt sich die Form nicht; die Zustandswurzel des Blocks bindet
    /// die Schlüssel. Die Kennung ist dieselbe wie die der vollen Form
    /// ([`Self::kern`]).
    GekuerztMitSchluessel {
        /// Der BLS-Schlüssel des Absenders.
        bls: BlsPublicKey,
        /// Sein ML-DSA-87-Schlüssel.
        pq: myl_types::pq::MlDsaSchluessel,
        /// Der Zeugenhash der vollen Form.
        zeugenhash: [u8; 32],
    },
}

impl TxZeuge {
    /// Borsh-Länge der vollen Form.
    pub const VOLL_BYTES: u64 = 1
        + myl_types::bls::BLS_PK_LEN as u64
        + myl_types::bls::BLS_SIG_LEN as u64
        + myl_types::pq::ML_DSA_87_PK_LEN as u64
        + myl_types::pq::ML_DSA_87_SIG_LEN as u64;
    /// Borsh-Länge der gekürzten Form.
    pub const GEKUERZT_BYTES: u64 = 1 + 32;
    /// Borsh-Länge der gekürzten Form mit Schlüsseln.
    pub const GEKUERZT_MIT_SCHLUESSEL_BYTES: u64 =
        1 + myl_types::bls::BLS_PK_LEN as u64 + myl_types::pq::ML_DSA_87_PK_LEN as u64 + 32;
    /// Borsh-Länge der Form ohne Schlüssel.
    pub const BEKANNT_BYTES: u64 = 1 + myl_types::bls::BLS_SIG_LEN as u64 + myl_types::pq::ML_DSA_87_SIG_LEN as u64;

    /// Der Zeugenhash, in beiden Formen derselbe.
    pub fn zeugenhash(&self) -> [u8; 32] {
        match self {
            Self::Voll { bls, signatur, pq, signatur_pq } => {
                myl_types::pq::zeugenhash(&[&bls.0[..], &signatur.0[..], &pq.bytes()[..], &signatur_pq.bytes()[..]])
            }
            Self::Gekuerzt(z) | Self::BekanntGekuerzt(z) | Self::GekuerztMitSchluessel { zeugenhash: z, .. } => *z,
            // Drei Teile statt vier und ein eigenes erstes: keine Kollision
            // mit der vollen Form (die Längen gehen mit in den Hash).
            Self::Bekannt { signatur, signatur_pq } => {
                myl_types::pq::zeugenhash(&[b"bekannt", &signatur.0[..], &signatur_pq.bytes()[..]])
            }
        }
    }

    /// Die gekürzte Form, ohne Schlüssel.
    pub fn gekuerzt(&self) -> Self {
        match self {
            Self::Voll { .. } => Self::Gekuerzt(self.zeugenhash()),
            Self::Bekannt { .. } => Self::BekanntGekuerzt(self.zeugenhash()),
            andere => andere.clone(),
        }
    }

    /// Die gekürzte Form, die volle mit ihren Schlüsseln
    /// ([`Self::GekuerztMitSchluessel`]); für die erste Transaktion eines
    /// Kontos ([`Transaktion::gekuerzt`]).
    pub fn gekuerzt_mit_schluessel(&self) -> Self {
        match self {
            Self::Voll { bls, pq, .. } => Self::GekuerztMitSchluessel { bls: *bls, pq: pq.clone(), zeugenhash: self.zeugenhash() },
            andere => andere.gekuerzt(),
        }
    }

    /// ⚑ **Die Form in der Kennung**: nur der Zeugenhash, für jede Form
    /// derselben Transaktion dieselbe.
    pub fn kern(&self) -> Self {
        if self.ist_bekannt() {
            Self::BekanntGekuerzt(self.zeugenhash())
        } else {
            Self::Gekuerzt(self.zeugenhash())
        }
    }

    /// Ist es eine gekürzte Form?
    pub fn ist_gekuerzt(&self) -> bool {
        matches!(self, Self::Gekuerzt(_) | Self::BekanntGekuerzt(_) | Self::GekuerztMitSchluessel { .. })
    }

    /// Ohne Schlüssel, geprüft gegen das Konto?
    pub fn ist_bekannt(&self) -> bool {
        matches!(self, Self::Bekannt { .. } | Self::BekanntGekuerzt(_))
    }

    /// Beide öffentlichen Schlüssel, nur in der vollen Form.
    pub fn schluessel(&self) -> Option<myl_types::pq::Doppelschluessel> {
        match self {
            Self::Voll { bls, pq, .. } | Self::GekuerztMitSchluessel { bls, pq, .. } => {
                Some(myl_types::pq::Doppelschluessel { bls: *bls, pq: pq.clone() })
            }
            _ => None,
        }
    }

    /// Der Kennschlüssel, nur in der vollen Form.
    pub fn kennschluessel(&self) -> Option<myl_types::pq::Kennschluessel> {
        match self {
            Self::Voll { bls, pq, .. } | Self::GekuerztMitSchluessel { bls, pq, .. } => Some(myl_types::pq::Kennschluessel::neu(*bls, pq)),
            _ => None,
        }
    }
}

/// ⚑ **Die Kernform einer Transaktion** (2026-12-04, H7): dieselben Felder in
/// derselben Folge, der Zeuge immer gekürzt. Die Bytes sind die einer
/// gekürzten Transaktion, für beide Formen dieselben.
#[derive(BorshSerialize)]
struct TxKern<'a> {
    absender: &'a Address,
    nonce: u64,
    max_gebuehr: u64,
    anweisung: &'a Anweisung,
    zeuge: TxZeuge,
}

impl Transaktion {
    /// **Die Kennung einer Transaktion**: SHA-256 über ihre Kernform
    /// ([`Self::kernbytes`]). Zwei gleiche Kennungen sind dieselbe
    /// Transaktion. Über den Zeugenhash bindet sie beide Schlüssel und beide
    /// Unterschriften, und sie ist für volle und gekürzte Form dieselbe.
    pub fn kennung(&self) -> Hash {
        Hash::sha256(&self.kernbytes())
    }

    /// ⚑ **Die Bytes, die Kennung und Blockhash decken** (H7): die
    /// Transaktion mit gekürztem Zeugen.
    pub fn kernbytes(&self) -> Vec<u8> {
        borsh::to_vec(&self.kern()).expect("Borsh-Serialisierung sollte nicht fehlschlagen")
    }

    fn kern(&self) -> TxKern<'_> {
        TxKern {
            absender: &self.absender,
            nonce: self.nonce,
            max_gebuehr: self.max_gebuehr,
            anweisung: &self.anweisung,
            zeuge: self.zeuge.kern(),
        }
    }

    /// ⚑ **Die gekürzte Form** (H7): dieselbe Kennung, ohne Schlüssel und
    /// Unterschriften; prüfen lässt sie sich nicht mehr.
    ///
    /// ⛔️ **Eine Anmeldung bleibt voll:** Sie legt beide Schlüssel im Zustand
    /// ab, und ohne sie ließe sich der Zustand beim Nachrechnen nicht
    /// herstellen. Anmeldungen sind selten. ⛔️ **Die erste eines Kontos
    /// ([`Self::ist_erste_des_kontos`]) behält ihre Schlüssel** aus demselben
    /// Grund: Sie legt sie ins Konto (CONSENSUS 9.4).
    pub fn gekuerzt(&self) -> Self {
        if matches!(self.anweisung, Anweisung::MinerAnmelden { .. }) {
            return self.clone();
        }
        let zeuge = if self.ist_erste_des_kontos() { self.zeuge.gekuerzt_mit_schluessel() } else { self.zeuge.gekuerzt() };
        Self { zeuge, ..self.clone() }
    }

    /// ⚑ **Die erste Transaktion eines Kontos** (CONSENSUS 9.4): Ein Konto
    /// beginnt mit dem Nonce-Boden `Epoche · 2³²` (`AccountState::neu`), und
    /// die Nummern gehen lückenlos; die erste hat also die unteren 32 Bit
    /// null. ⛔️ Nicht `nonce == 0`: Das gilt nur für Konten aus Epoche 0
    /// (📌 gefunden im Vorlauf vom 2026-12-09). Nach 2³² Transaktionen eines
    /// Kontos träfe es wieder eine; die legt dann nichts mehr ab (die
    /// Schlüssel stehen schon) und behält beim Kürzen nur ihre Schlüssel,
    /// beides an derselben Regel, also dieselbe Wurzel.
    pub fn ist_erste_des_kontos(&self) -> bool {
        self.nonce & 0xFFFF_FFFF == 0
    }

    /// Der Kennschlüssel des Absenders (BLS und Fingerabdruck des
    /// ML-DSA-Schlüssels), nur in der vollen Form.
    pub fn absender_kennschluessel(&self) -> Option<myl_types::pq::Kennschluessel> {
        self.zeuge.kennschluessel()
    }

    /// Das Konto, das belastet wird.
    ///
    /// **Abgeleitet und nicht angegeben** (siehe [`Anweisung`]): In der vollen
    /// Form prüft [`Self::pruefe`], dass es aus den Schlüsseln folgt.
    pub fn absender_adresse(&self) -> Address {
        self.absender
    }

    /// Unterschreibt eine Anweisung, ohne Grenze für die Gebühr.
    pub fn signiere(
        netz: &Hash,
        schluessel: &myl_types::pq::Schluesselbund,
        nonce: u64,
        anweisung: Anweisung,
    ) -> Result<Self, myl_types::bls::BlsError> {
        Self::signiere_mit_grenze(netz, schluessel, nonce, u64::MAX, anweisung)
    }

    /// Unterschreibt eine Anweisung mit einer Grenze für die Gebühr (G1),
    /// mit beiden Schlüsseln über dieselben Bytes.
    pub fn signiere_mit_grenze(
        netz: &Hash,
        schluessel: &myl_types::pq::Schluesselbund,
        nonce: u64,
        max_gebuehr: u64,
        anweisung: Anweisung,
    ) -> Result<Self, myl_types::bls::BlsError> {
        let kenn = schluessel.kennschluessel()?;
        let bytes = transaktionsbytes(netz, &kenn, nonce, max_gebuehr, &anweisung);
        let signatur = schluessel.bls.sign(&bytes)?;
        let signatur_pq = schluessel.pq.signiere(myl_types::pq::kontext::TRANSAKTION, &bytes);
        Ok(Self {
            absender: Address::aus_schluessel(&kenn),
            nonce,
            max_gebuehr,
            anweisung,
            zeuge: TxZeuge::Voll { bls: kenn.bls, signatur, pq: schluessel.pq.oeffentlich().clone(), signatur_pq },
        })
    }

    /// ⚑ **Unterschreibt mit dem Zeugen ohne Schlüssel** (CONSENSUS 9.4):
    /// nur, wenn das Konto seine Schlüssel schon im Zustand trägt
    /// (`Kontostand::schluessel_im_konto`); sonst gilt sie nicht.
    pub fn signiere_bekannt_mit_grenze(
        netz: &Hash,
        schluessel: &myl_types::pq::Schluesselbund,
        nonce: u64,
        max_gebuehr: u64,
        anweisung: Anweisung,
    ) -> Result<Self, myl_types::bls::BlsError> {
        let voll = Self::signiere_mit_grenze(netz, schluessel, nonce, max_gebuehr, anweisung)?;
        let TxZeuge::Voll { signatur, signatur_pq, .. } = voll.zeuge else {
            unreachable!("signiere_mit_grenze baut die volle Form")
        };
        Ok(Self { zeuge: TxZeuge::Bekannt { signatur, signatur_pq }, ..voll })
    }

    /// Wie viele Bytes die Gebühr zählt: die kodierte Transaktion.
    ///
    /// ⚑ Seit H7 (2026-12-04) immer die volle Form: Eine gekürzte zählt, was
    /// sie voll gewogen hätte, sonst ließe sich der Zustand aus dem Archiv
    /// nicht nachrechnen.
    pub fn gebuehrenbytes(&self) -> u64 {
        let zusatz = match self.zeuge {
            TxZeuge::Gekuerzt(_) => TxZeuge::VOLL_BYTES - TxZeuge::GEKUERZT_BYTES,
            TxZeuge::GekuerztMitSchluessel { .. } => TxZeuge::VOLL_BYTES - TxZeuge::GEKUERZT_MIT_SCHLUESSEL_BYTES,
            TxZeuge::BekanntGekuerzt(_) => TxZeuge::BEKANNT_BYTES - TxZeuge::GEKUERZT_BYTES,
            _ => 0,
        };
        borsh::to_vec(self).map_or(u64::MAX, |b| (b.len() as u64).saturating_add(zusatz))
    }

    /// ⚑ **Die Einheiten der Gebühr** (2026-10-28, Festlegung des
    /// Projektinhabers): Bytes plus [`PRUEFEINHEIT`] je Unterschrift.
    /// ⚑ Eine Transaktion trägt zwei (BLS und ML-DSA-87, seit 2026-12-04).
    ///
    /// ⚑ **Dazu je Prüfung, die die Anweisung selbst verlangt** (2026-11-03):
    /// eine Austeilung je Bindungspunkt und den Kenntnisnachweis,
    /// Signaturanteile je Anteil, eine Offenlegung einmal. Sonst wäre eine
    /// Paarungsprüfung im Block zum Preis von Bytes zu haben.
    pub fn gebuehreneinheiten(&self) -> u64 {
        let pruefungen: u64 = match &self.anweisung {
            Anweisung::SaatAusteilen { austeilung, .. } => austeilung.bindung.punkte.len() as u64 + 1,
            Anweisung::SaatAnteile { teile, .. } => teile.len() as u64,
            Anweisung::SaatOffenlegen { .. } => 1,
            // ⚑ Getrennte Kenntnis: zwei Unterschriften des Gateways und je
            //   256 Glieder eine Prüfeinheit, damit Hashketten im Block nicht
            //   zum Preis von Bytes zu haben sind.
            // ⚑ **Nach der Strecke `index − von`** (Entscheidung vom
            //   2026-12-07): Die Kette prüft vom gebuchten Glied aus, und `von`
            //   ist dessen Untergrenze. 📌 Bis dahin zählte der absolute Index:
            //   Eine späte Abrechnung eines langen Kanals kostete bis zum
            //   Sechzehnfachen dessen, was sie prüfen liess.
            Anweisung::FreigabeBelegen { von, index, .. } => 2 + index.saturating_sub(*von) / 256,
            Anweisung::KanalAbrechnen { von, index, .. } => index.saturating_sub(*von) / 256 + 1,
            _ => 0,
        };
        self.gebuehrenbytes().saturating_add(PRUEFEINHEIT.saturating_mul(pruefungen.saturating_add(2)))
    }

    /// Die Bytes, über die beide Unterschriften gehen; nur in der vollen Form.
    pub fn bytes_zum_signieren(&self, netz: &Hash) -> Option<Vec<u8>> {
        let kenn = self.absender_kennschluessel()?;
        Some(transaktionsbytes(netz, &kenn, self.nonce, self.max_gebuehr, &self.anweisung))
    }

    /// Prüft beide Unterschriften gegen diese Kette (UND) und dass das Konto
    /// aus beiden Schlüsseln folgt. Nur die volle Form; für den Zeugen ohne
    /// Schlüssel [`Self::pruefe_mit`].
    pub fn pruefe(self, netz: &Hash) -> Result<GepruefteTransaktion, TransaktionsFehler> {
        self.pruefe_mit(netz, None)
    }

    /// ⚑ **Prüft mit den Schlüsseln des Kontos** (CONSENSUS 9.4): `konto`
    /// sind die Schlüssel, die der Zustand für den Absender führt
    /// (`AccountState::schluessel`), gebraucht nur für [`TxZeuge::Bekannt`].
    pub fn pruefe_mit(
        self,
        netz: &Hash,
        konto: Option<&myl_types::pq::Doppelschluessel>,
    ) -> Result<GepruefteTransaktion, TransaktionsFehler> {
        let teile = self.teile(netz, konto)?;
        if !teile.bls.verify(&teile.bytes, &teile.signatur) {
            return Err(TransaktionsFehler::SignaturStimmtNicht);
        }
        if !teile.pq.gilt(myl_types::pq::kontext::TRANSAKTION, &teile.bytes, &teile.signatur_pq) {
            return Err(TransaktionsFehler::QuantensichereSignaturStimmtNicht);
        }
        Ok(GepruefteTransaktion(self))
    }

    /// Schlüssel, Unterschriften und Bytes zur Prüfung, nachdem das Konto
    /// aus den Schlüsseln folgt; aus dem Zeugen (voll) oder dem Konto
    /// (bekannt).
    fn teile(
        &self,
        netz: &Hash,
        konto: Option<&myl_types::pq::Doppelschluessel>,
    ) -> Result<Pruefteile, TransaktionsFehler> {
        let (schluessel, signatur, signatur_pq) = match &self.zeuge {
            TxZeuge::Voll { bls, signatur, pq, signatur_pq } => {
                (myl_types::pq::Doppelschluessel { bls: *bls, pq: pq.clone() }, *signatur, signatur_pq.clone())
            }
            TxZeuge::Bekannt { signatur, signatur_pq } => {
                let Some(k) = konto else {
                    return Err(TransaktionsFehler::SchluesselNichtImKonto);
                };
                (k.clone(), *signatur, signatur_pq.clone())
            }
            TxZeuge::Gekuerzt(_) | TxZeuge::BekanntGekuerzt(_) | TxZeuge::GekuerztMitSchluessel { .. } => {
                return Err(TransaktionsFehler::QuantensichereSignaturStimmtNicht)
            }
        };
        let kenn = schluessel.kennschluessel();
        if Address::aus_schluessel(&kenn) != self.absender {
            return Err(TransaktionsFehler::SignaturStimmtNicht);
        }
        let bytes = transaktionsbytes(netz, &kenn, self.nonce, self.max_gebuehr, &self.anweisung);
        Ok(Pruefteile { bls: schluessel.bls, pq: schluessel.pq, signatur, signatur_pq, bytes })
    }
}

/// Was die Prüfung einer Transaktion braucht.
struct Pruefteile {
    bls: BlsPublicKey,
    pq: myl_types::pq::MlDsaSchluessel,
    signatur: BlsSignature,
    signatur_pq: myl_types::pq::MlDsaSignatur,
    bytes: Vec<u8>,
}

/// Eine Transaktion, deren Unterschrift geprüft wurde.
///
/// ⚑ **Es gibt keinen anderen Weg hierher als [`Transaktion::pruefe`].**
/// Dasselbe Muster wie bei der Gateway-Attestierung: Eine ungeprüfte
/// Transaktion sieht aus wie eine geprüfte, und ein Aufrufer, der es
/// vergisst, merkt nichts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GepruefteTransaktion(Transaktion);

/// ⚑ **Die Prüfeinheit** (2026-10-28, Festlegung des Projektinhabers): so
/// viele Gebühreneinheiten kostet eine Unterschrift zusätzlich zu den Bytes.
/// Anlass: Eine Unterschrift zu prüfen kostet gemessen 88 µs (im Stapel),
/// die Bytes einer Überweisung fast nichts; bis hierher stieg der
/// Grundpreis erst bei rund 3 000 Transaktionen je Block. ⚠️ Vorläufig bis
/// zur Messung der Prüfrate auf der kleinsten zugelassenen Maschine.
pub const PRUEFEINHEIT: u64 = 1_000;

/// ⚑ **Der Grundpreis zählt in Tausendsteln** eines Kleinstbetrags je
/// Gebühreneinheit (2026-12-08, Podläufe `lang-d5` bis `lang-d5e`). 📌 Mit
/// einem Boden von 1 je Einheit war der Boden zugleich die kleinste Stufe:
/// Der Preis nach dem Überschuss (`boden · exp(überschuss / F)`, abgerundet)
/// verließ ihn erst bei `ln 2 · F`, rund 150 volle Blöcke ohne Pause, und
/// stieg dann gleich auf das Doppelte. Ein ganzzahliger Preis braucht einen
/// Boden weit über eins, damit er in kleinen Schritten folgen kann. Hier
/// bleibt die Gebühr am Boden dieselbe, nur die Auflösung wird feiner: Der
/// Preis reagiert schon auf ein Tausendstel von `F`.
pub const PREIS_TEILE: u64 = 1_000;

/// **Die Gebühr** für `einheiten` Gebühreneinheiten beim Grundpreis
/// `preis_milli` (Tausendstel je Einheit), aufgerundet: Kette, Mempool und
/// Wallets rechnen sie gleich.
pub fn gebuehr_fuer(preis_milli: u64, einheiten: u64) -> u64 {
    let g = (u128::from(preis_milli) * u128::from(einheiten)).div_ceil(u128::from(PREIS_TEILE));
    u64::try_from(g).unwrap_or(u64::MAX)
}

/// ⚑ **Prüft die Unterschriften vieler Transaktionen auf einmal**
/// (2026-10-28): erst als Stapel ([`myl_types::bls::verify_batch`]); trägt
/// er, gelten alle als geprüft. Sonst einzeln, mit genau dem Ergebnis von
/// [`Transaktion::pruefe`] je Transaktion. Das Ergebnis ist also dasselbe wie
/// einzeln, bis auf eine Fehlerwahrscheinlichkeit von 2⁻⁶⁴ je Stapel.
///
/// Gemessen am 2026-10-28: Ein Block mit 4 096 Transaktionen brauchte beim
/// Anwenden 1 909 ms, fast nur für die Unterschriften (rund 470 µs je
/// Stück); als Stapel rund 90 µs je Stück. Ein Block mit falschen
/// Unterschriften kostet so viel wie bisher: Stapel und danach jede einzeln.
/// **Wie [`pruefe_alle`], ohne die schon geprüften** (Skalierung,
/// 2026-10-29): `schon` sagt je Transaktion, ob dieser Knoten genau diese
/// Bytes samt Unterschrift schon geprüft hat (bei der Aufnahme in den
/// Mempool). Das Ergebnis ist dasselbe: Die Prüfung hängt nur an den Bytes.
/// 📌 Seit der Prüfung vor dem Mempool prüfte jeder Knoten jede
/// Transaktion zweimal; im Durchsatzlauf mit 14 Knoten auf einem Rechner
/// sank die Decke von rund 1750 auf rund 1040 je Sekunde.
pub fn pruefe_alle_ausser(txs: &[Transaktion], netz: &Hash, schon: &dyn Fn(&Transaktion) -> bool) -> Vec<Option<GepruefteTransaktion>> {
    pruefe_alle_ausser_mit(txs, netz, schon, &|_| None)
}

/// ⚑ **Wie [`pruefe_alle_ausser`], mit den Schlüsseln der Konten**
/// (CONSENSUS 9.4). ⛔️ Eine Transaktion mit [`TxZeuge::Bekannt`] wird
/// **immer** geprüft, auch wenn `schon` sie kennt: Ihre Gültigkeit hängt an
/// den Schlüsseln im Zustand zu Beginn des Blocks, und ein Knoten, der sie im
/// Mempool gegen einen anderen Stand geprüft hat, käme sonst zu einem
/// anderen Ergebnis als einer, der sie zum ersten Mal sieht.
pub fn pruefe_alle_ausser_mit(
    txs: &[Transaktion],
    netz: &Hash,
    schon: &dyn Fn(&Transaktion) -> bool,
    konto: &dyn Fn(&Address) -> Option<myl_types::pq::Doppelschluessel>,
) -> Vec<Option<GepruefteTransaktion>> {
    // ⛔️ Nur die ungekürzte: Eine gekürzte lässt sich nicht mehr prüfen und
    //   gilt beim Nachrechnen unter dem Anker über `schon`.
    let offen: Vec<usize> =
        (0..txs.len()).filter(|i| matches!(txs[*i].zeuge, TxZeuge::Bekannt { .. }) || !schon(&txs[*i])).collect();
    let zu_pruefen: Vec<Transaktion> = offen.iter().map(|i| txs[*i].clone()).collect();
    let mut aus: Vec<Option<GepruefteTransaktion>> = txs.iter().map(|t| Some(GepruefteTransaktion(t.clone()))).collect();
    for (i, g) in offen.into_iter().zip(pruefe_alle_mit(&zu_pruefen, netz, konto)) {
        aus[i] = g;
    }
    aus
}

pub fn pruefe_alle(txs: &[Transaktion], netz: &Hash) -> Vec<Option<GepruefteTransaktion>> {
    pruefe_alle_mit(txs, netz, &|_| None)
}

/// Wie [`pruefe_alle`], mit den Schlüsseln der Konten für
/// [`TxZeuge::Bekannt`] (CONSENSUS 9.4).
pub fn pruefe_alle_mit(
    txs: &[Transaktion],
    netz: &Hash,
    konto: &dyn Fn(&Address) -> Option<myl_types::pq::Doppelschluessel>,
) -> Vec<Option<GepruefteTransaktion>> {
    let schluessel_von = |t: &Transaktion| if t.zeuge.ist_bekannt() { konto(&t.absender) } else { None };
    // ⚑ Im Stapel nur, wenn bei jeder das Konto aus den Schlüsseln folgt
    //   (aus dem Zeugen oder dem Konto); sonst einzeln, und die eine fällt
    //   heraus.
    let teile: Option<Vec<Pruefteile>> = txs.iter().map(|t| t.teile(netz, schluessel_von(t).as_ref()).ok()).collect();
    if let (true, Some(teile)) = (txs.len() >= 2, teile) {
        let msgs: Vec<&[u8]> = teile.iter().map(|p| p.bytes.as_slice()).collect();
        let pks: Vec<BlsPublicKey> = teile.iter().map(|p| p.bls).collect();
        let sigs: Vec<BlsSignature> = teile.iter().map(|p| p.signatur).collect();
        if myl_types::bls::verify_batch(&pks, &msgs, &sigs) {
            // ⚑ Das BLS-Bein trägt als Stapel; das ML-DSA-Bein wird je
            // Transaktion geprüft (es aggregiert nicht, 0,06 ms je Stück).
            return txs
                .iter()
                .zip(&teile)
                .map(|(t, p)| {
                    p.pq.gilt(myl_types::pq::kontext::TRANSAKTION, &p.bytes, &p.signatur_pq)
                        .then(|| GepruefteTransaktion(t.clone()))
                })
                .collect();
        }
    }
    txs.iter().map(|t| t.clone().pruefe_mit(netz, schluessel_von(t).as_ref()).ok()).collect()
}

impl GepruefteTransaktion {
    /// Die zugrunde liegende Transaktion.
    pub fn inhalt(&self) -> &Transaktion {
        &self.0
    }
}

/// Ein Block im Myelith-Netzwerk.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Block {
    /// Epochen-Metadaten.
    pub header: BlockHeader,
    /// Transaktionen, jede mit Unterschrift und Nummer.
    pub txs: Vec<Transaktion>,
    /// PoI-Bündel (Anhang A.1 — je Epoche und Pod eines).
    pub poi_bundles: Vec<PoIBundle>,
    /// Challenges (Anhang A.4).
    pub challenges: Vec<Challenge>,
    /// Verdicts — dieselbe Struktur, die `myl_ledger::apply_verdict`
    /// verarbeitet.
    pub verdicts: Vec<Verdict>,
    /// Die Unterschrift des Erzeugers (2026-10-27).
    ///
    /// ⚑ **Nicht im Blockhash.** Sie unterschreibt den Hash und kann ihn
    /// deshalb nicht enthalten; der Hash ist damit derselbe wie vor dem
    /// Feld, und keine Unterschrift verändert, welcher Block gemeint ist.
    /// **Additiv angehängt:** Die Feldreihenfolge ist Konsensvertrag.
    pub unterschrift: Option<Erzeugerunterschrift>,
}

impl Block {
    /// Erstellt einen neuen, leeren Block.
    pub fn new(header: BlockHeader) -> Self {
        Self {
            header,
            txs: Vec::new(),
            poi_bundles: Vec::new(),
            challenges: Vec::new(),
            verdicts: Vec::new(),
            unterschrift: None,
        }
    }

    /// Fügt eine Transaktion hinzu.
    pub fn add_transaction(&mut self, tx: Transaktion) {
        self.txs.push(tx);
    }

    /// Fügt ein PoI-Bündel hinzu.
    pub fn add_poi_bundle(&mut self, bundle: PoIBundle) {
        self.poi_bundles.push(bundle);
    }

    /// Fügt eine Challenge hinzu.
    pub fn add_challenge(&mut self, challenge: Challenge) {
        self.challenges.push(challenge);
    }

    /// Fügt ein Verdict hinzu.
    pub fn add_verdict(&mut self, verdict: Verdict) {
        self.verdicts.push(verdict);
    }

    /// Berechnet den Block-Hash (SHA-256 über kanonisches Borsh).
    ///
    /// Der Hash deckt `state_root` mit ab — eine Manipulation der
    /// gebuchten Zustandsübergänge verändert damit den Hash, über den
    /// abgestimmt wird.
    ///
    /// ⚑ **Ohne die Unterschrift des Erzeugers**: dieselben
    /// Bytes wie vor dem Feld, in derselben Reihenfolge.
    pub fn hash(&self) -> Hash {
        Hash::sha256(&self.hashbytes())
    }

    /// **Die Bytes, die der Blockhash deckt**: der Block ohne die
    /// Unterschrift des Erzeugers.
    ///
    /// 📌 Wer einen Block als Bytes weitergibt, die gegen seinen Hash geprüft
    /// werden (der Archivbeleg, `myl_ledger::archiv::archiv_belegen`), gibt
    /// **diese** Bytes, nicht die volle Kodierung. Bis zur Unterschrift des
    /// Erzeugers waren beide dasselbe, und genau darauf verliess sich der
    /// Archivbeleg still; mit ihr trug er nicht mehr, und kein Knoten
    /// verdichtete (gefunden an `tests/verdichtung.rs` im Knoten).
    ///
    /// ⚑ **Seit H7 (2026-12-04) die Kernform:** Transaktionen und Zertifikat
    /// mit gekürztem PQ-Teil (`kopf ‖ rumpf`, [`Self::rumpfbytes`]); volle
    /// und gekürzte Blöcke haben denselben Hash.
    pub fn hashbytes(&self) -> Vec<u8> {
        let mut b = borsh::to_vec(&self.header.kern()).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
        b.extend_from_slice(&self.rumpfbytes());
        b
    }

    /// **Der Rumpf**: die Bytes des Blockhashes ohne den Kopf. Borsh kodiert
    /// das Tupel als Folge seiner Teile, also gilt
    /// `hashbytes = borsh(Kopf) ‖ Rumpf` (2026-10-27, für den
    /// [`crate::double_signing::Doppelbeleg`]).
    pub fn rumpfbytes(&self) -> Vec<u8> {
        let kerne: Vec<TxKern<'_>> = self.txs.iter().map(Transaktion::kern).collect();
        borsh::to_vec(&(&kerne, &self.poi_bundles, &self.challenges, &self.verdicts))
            .expect("Borsh-Serialisierung sollte nicht fehlschlagen")
    }

    /// ⚑ **Die gekürzte Form des Blocks** (H7): Transaktionen mit gekürztem
    /// Zeugen, das Zertifikat mit gekürzter ML-DSA-Liste, ohne
    /// Erzeugerunterschrift. Derselbe Hash; prüfen lassen sich die
    /// Unterschriften nicht mehr, nur Hashkette und Zustand (und das
    /// BLS-Aggregat des Zertifikats).
    pub fn gekuerzt(&self) -> Self {
        self.gekuerzt_mit(false)
    }

    /// Wie [`Self::gekuerzt`]; mit `zertifikat_voll` bleibt das Zertifikat im
    /// Kopf ganz (der Anker an einem Langzeitabzug).
    pub fn gekuerzt_mit(&self, zertifikat_voll: bool) -> Self {
        let mut b = self.clone();
        b.txs = self.txs.iter().map(Transaktion::gekuerzt).collect();
        if !zertifikat_voll {
            b.header = self.header.kern();
        }
        // Die Erzeugerunterschrift liegt ausserhalb des Blockhashes und geht
        // nicht in den Zustand ein; gekürzt fällt sie ganz weg.
        b.unterschrift = None;
        b
    }

    /// Trägt dieser Block irgendwo einen gekürzten Teil? Ein Block ohne
    /// Erzeugerunterschrift zählt dazu.
    pub fn ist_gekuerzt(&self) -> bool {
        self.txs.iter().any(|t| t.zeuge.ist_gekuerzt())
            || self.header.pruefpunkt.as_ref().is_some_and(|z| z.signaturen_pq.voll().is_none())
            || self.unterschrift.is_none()
    }

    /// Der Blockhash aus Kopf und Rumpf, ohne den Rumpf zu zerlegen.
    pub fn hash_aus_teilen(kopf: &BlockHeader, rumpf: &[u8]) -> Hash {
        let mut b = borsh::to_vec(&kopf.kern()).expect("Borsh-Serialisierung sollte nicht fehlschlagen");
        b.extend_from_slice(rumpf);
        Hash::sha256(&b)
    }

    /// Was der Erzeuger unterschreibt: `DST_BLOCK_ERZEUGER ‖ Blockhash`.
    /// Der Hash bindet Höhe, Vorgänger und damit Kette und Netz.
    pub fn erzeugernachricht(&self) -> Vec<u8> {
        erzeugernachricht_zum_hash(&self.hash())
    }

    /// Unterschreibt den Block als Erzeuger, mit beiden Schlüsseln.
    pub fn unterschreiben(&mut self, bund: &myl_types::pq::Schluesselbund) -> Result<(), myl_types::bls::BlsError> {
        self.unterschrift = Some(Erzeugerunterschrift::neu(bund, &self.erzeugernachricht())?);
        Ok(())
    }

    /// **Wer diesen Block erzeugt hat, belegt durch seine Unterschrift.**
    ///
    /// `Ok(None)`: unsigniert. `Ok(Some(kennung))`: die Unterschrift trägt
    /// unter dem mitgeführten Schlüssel. `Err`: Sie steht da und trägt
    /// nicht; ein solcher Block ist abzuweisen, denn was im Block steht,
    /// muss geprüft werden oder darf nicht drin stehen (Fund 192).
    ///
    /// ⚠️ **Das belegt, wer, nicht dass er durfte.** Ob der Erzeuger zum
    /// Stimmsatz gehört, prüft der Übernehmer gegen seinen Satz.
    ///
    /// Nur mit mitgeführtem ML-DSA-Schlüssel; sonst [`Self::erzeuger_mit`].
    pub fn erzeuger(&self) -> Result<Option<MinerId>, UnterschriftTraegtNicht> {
        self.erzeuger_mit(|_| None)
    }

    /// Wie [`Self::erzeuger`], mit dem ML-DSA-Schlüssel des genannten
    /// Erzeugers aus dem Satz des Prüfers (seit 2026-12-04, 9.2).
    pub fn erzeuger_mit(
        &self,
        pq_von: impl FnOnce(&MinerId) -> Option<myl_types::pq::MlDsaSchluessel>,
    ) -> Result<Option<MinerId>, UnterschriftTraegtNicht> {
        let Some(u) = &self.unterschrift else {
            return Ok(None);
        };
        let wer = u.erzeuger();
        let pq = pq_von(&wer);
        if !u.traegt(&self.erzeugernachricht(), pq.as_ref()) {
            return Err(UnterschriftTraegtNicht);
        }
        Ok(Some(wer))
    }

    /// Gibt die Gesamtanzahl der Einträge zurück.
    pub fn total_entries(&self) -> usize {
        self.txs.len() + self.poi_bundles.len() + self.challenges.len() + self.verdicts.len()
    }

    /// Strukturelle Plausibilitätsprüfung der enthaltenen Challenges.
    ///
    /// Verwirft Blöcke mit offensichtlich unsinnigen Challenges (gleiche
    /// Miner, gleiche Hashes), ohne die Segment-Spuren zu kennen. Die
    /// vollständige Prüfung leistet VERIFICATION.
    pub fn validate_challenges(&self) -> Result<(), myl_types::ChallengeStructureError> {
        for c in &self.challenges {
            c.validate_structure()?;
        }
        Ok(())
    }

    /// Alle in diesem Block genannten Miner (aus Challenges und Verdicts
    /// lässt sich nicht direkt auf `MinerId` schließen — Verdicts führen
    /// Adressen). Liefert die Miner der Challenges.
    pub fn challenged_miners(&self) -> Vec<MinerId> {
        let mut out = Vec::new();
        for c in &self.challenges {
            out.push(c.primary_miner);
            out.push(c.redundant_miner);
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_ledger::transitions::VerdictOutcome;

    /// ⚑ **`pruefe_alle` gibt dasselbe wie die Einzelprüfung**: alle gültig,
    /// alle geprüft; eine verfälschte fällt heraus und nur sie; unter einem
    /// anderen Netz trägt keine.
    #[test]
    fn pruefe_alle_gibt_dasselbe_wie_einzeln() {
        let netz = Hash::sha256(b"netz");
        let txs: Vec<Transaktion> = (1..=8u8)
            .map(|i| {
                let sk = myl_types::pq::Schluesselbund::probe(i);
                Transaktion::signiere(&netz, &sk, u64::from(i), Anweisung::Burn { betrag: 1 }).expect("signieren")
            })
            .collect();
        assert!(pruefe_alle(&txs, &netz).iter().all(Option::is_some), "alle gültig");
        let mut falsch = txs.clone();
        falsch[5].nonce += 1;
        let ergebnis = pruefe_alle(&falsch, &netz);
        for (i, e) in ergebnis.iter().enumerate() {
            assert_eq!(e.is_some(), i != 5, "Transaktion {i}");
            assert_eq!(e.is_some(), falsch[i].clone().pruefe(&netz).is_ok(), "anders als einzeln bei {i}");
        }
        assert!(pruefe_alle(&txs, &Hash::sha256(b"anderes netz")).iter().all(Option::is_none), "fremdes Netz");
        assert_eq!(pruefe_alle(&txs[..1], &netz).len(), 1, "eine einzelne geht den Einzelweg");
    }

    /// ⚑ **Die Unterschrift des Erzeugers**: Sie trägt unter
    /// ihrem Schlüssel, ändert den Blockhash nicht, und weder ein
    /// veränderter Block noch ein untergeschobener Schlüssel kommen durch.
    #[test]
    fn die_unterschrift_des_erzeugers_traegt_und_bindet_den_block() {
        let sk = myl_types::pq::Schluesselbund::probe(3u8);
        let mut block = Block::new(test_meta());
        assert_eq!(block.erzeuger(), Ok(None), "unsigniert ist kein Fehler");
        let vorher = block.hash();
        block.unterschreiben(&sk).expect("unterschreiben");
        assert_eq!(block.hash(), vorher, "die Unterschrift ändert den Blockhash");
        let kennung = MinerId::aus_schluessel(&sk.kennschluessel().expect("pk"));
        let pq = || Some(sk.pq.oeffentlich().clone());
        assert_eq!(block.erzeuger_mit(|_| pq()), Ok(Some(kennung)));
        // ⚑ 9.2: Ohne den Schlüssel aus dem Satz lässt sich nichts prüfen,
        //   und ein Schlüssel mit anderem Fingerabdruck gilt nicht.
        assert_eq!(block.erzeuger(), Err(UnterschriftTraegtNicht), "ohne ML-DSA-Schlüssel geprüft");
        let anderer_pq = myl_types::pq::Schluesselbund::probe(9u8).pq.oeffentlich().clone();
        assert_eq!(block.erzeuger_mit(|_| Some(anderer_pq)), Err(UnterschriftTraegtNicht), "fremder ML-DSA-Schlüssel trug");
        let mit = Erzeugerunterschrift::neu_mit(&sk, &block.erzeugernachricht(), true).expect("mit");
        let mut lernend = block.clone();
        lernend.unterschrift = Some(mit);
        assert_eq!(lernend.erzeuger(), Ok(Some(kennung)), "der mitgeführte Schlüssel trägt");
        assert!(
            borsh::object_length(&block).expect("l") + 2_592 <= borsh::object_length(&lernend).expect("l"),
            "ohne Schlüssel ist der Block um den Schlüssel kleiner"
        );
        // Kanonisch und rundweg: dieselben Bytes zurück.
        let bytes = borsh::to_vec(&block).expect("Borsh");
        let zurueck: Block = borsh::from_slice(&bytes).expect("lesen");
        assert_eq!(zurueck, block);
        // Die Bytes des Hashes sind die Kodierung ohne das letzte Feld.
        assert_eq!(Hash::sha256(&block.hashbytes()), block.hash());
        assert!(bytes.starts_with(&block.hashbytes()) && bytes.len() > block.hashbytes().len());

        // ⛔️ Gegenproben: ein veränderter Block, ein fremder Schlüssel.
        let mut veraendert = block.clone();
        veraendert.header.timestamp_ms += 1;
        assert_eq!(veraendert.erzeuger_mit(|_| pq()), Err(UnterschriftTraegtNicht), "ein veränderter Block trug die Unterschrift");
        let fremd = myl_types::pq::Schluesselbund::probe(4u8);
        let mut untergeschoben = block.clone();
        if let Some(u) = untergeschoben.unterschrift.as_mut() {
            u.schluessel = fremd.bls.public_key().expect("pk");
        }
        assert_eq!(untergeschoben.erzeuger_mit(|_| pq()), Err(UnterschriftTraegtNicht), "ein fremder Schlüssel trug die Unterschrift");
    }
    use myl_types::bls::BlsSignature;
    use myl_types::ids::{EpochId, MerkleRoot, PodId, SegmentId};

    fn test_hash(byte: u8) -> Hash {
        Hash::sha256(&[byte])
    }

    fn test_meta() -> BlockHeader {
        BlockHeader {
            // Höhe und Epoche passen zueinander: 42 · 1800.
            height: 42 * BLOECKE_JE_EPOCHE,
            epoch: 42,
            prev_block_hash: test_hash(0),
            timestamp_ms: 1_700_000_000_000,
            state_root: test_hash(99),
            pruefpunkt: None,
            slot: 0,
        }
    }

    fn test_bundle() -> PoIBundle {
        PoIBundle {
            epoch: EpochId(42),
            pod: PodId::new([7u8; 32]),
            segments_root: MerkleRoot::new([8u8; 32]),
            vtfe_claimed: 1234,
            aggregate_sig: BlsSignature([9u8; 96]),
            segmente: 1,
            ausgabenwurzel: myl_types::MerkleRoot::new([0u8; 32]),
            vertreter: Vec::new(),
            sitzungen: Vec::new(),
        }
    }

    fn test_challenge() -> Challenge {
        Challenge {
            segment_id: SegmentId::new([1u8; 32]),
            first_divergence: 3,
            primary_miner: MinerId::new([1u8; 32]),
            redundant_miner: MinerId::new([2u8; 32]),
            primary_hash: test_hash(1),
            redundant_hash: test_hash(2),
            timestamp_ms: 1_700_000_000_000,
            // Unsigniert: Dieser Test prueft die Struktur- und
            // Groessenpruefung, nicht die Unterschrift (Fund 96).
            signature: myl_types::bls::BlsSignature([0u8; 96]),
        }
    }

    fn test_verdict() -> Verdict {
        Verdict {
            segment_id: SegmentId::new([1u8; 32]),
            miner: Address::new([3u8; 32]),
            checker: Address::new([4u8; 32]),
            outcome: VerdictOutcome::SlashMiner,
        }
    }

    #[test]
    fn block_creation() {
        let block = Block::new(test_meta());
        assert_eq!(block.header.epoch, 42);
        assert_eq!(block.total_entries(), 0);
    }

    fn netz() -> Hash {
        Hash::sha256(b"Testkette")
    }

    fn schluessel(n: u8) -> myl_types::pq::Schluesselbund {
        myl_types::pq::Schluesselbund::probe(n)
    }

    fn burn(n: u8, betrag: u64) -> Transaktion {
        Transaktion::signiere(&netz(), &schluessel(n), 0, Anweisung::Burn { betrag })
            .expect("signieren")
    }

    fn bekannt(n: u8, nonce: u64) -> Transaktion {
        Transaktion::signiere_bekannt_mit_grenze(&netz(), &schluessel(n), nonce, u64::MAX, Anweisung::Burn { betrag: 5 })
            .expect("signieren")
    }

    fn konto(n: u8) -> myl_types::pq::Doppelschluessel {
        schluessel(n).doppelschluessel().expect("Schluessel")
    }

    /// ⚑ **CONSENSUS 9.4: Der Zeuge ohne Schlüssel gilt mit den Schlüsseln
    /// des Kontos und nur mit ihnen.** Ohne Schlüssel im Konto sagt die
    /// Prüfung, dass die erste Transaktion voll gehen muss; mit den
    /// Schlüsseln eines anderen Kontos folgt die Adresse nicht.
    #[test]
    fn bekannt_gilt_nur_mit_den_schluesseln_des_kontos() {
        let tx = bekannt(3, 1);
        assert!(tx.clone().pruefe_mit(&netz(), Some(&konto(3))).is_ok());
        assert_eq!(tx.clone().pruefe(&netz()), Err(TransaktionsFehler::SchluesselNichtImKonto));
        assert_eq!(tx.clone().pruefe_mit(&netz(), Some(&konto(4))), Err(TransaktionsFehler::SignaturStimmtNicht));
        assert!(tx.clone().pruefe_mit(&Hash::sha256(b"anderes netz"), Some(&konto(3))).is_err());
        let mut gekippt = tx.clone();
        gekippt.nonce += 1;
        assert!(gekippt.pruefe_mit(&netz(), Some(&konto(3))).is_err());
        // ⚑ Unter UND trägt kein Bein allein.
        let mut ohne_pq = tx.clone();
        if let TxZeuge::Bekannt { signatur_pq, .. } = &mut ohne_pq.zeuge {
            *signatur_pq = match &burn(3, 5).zeuge {
                TxZeuge::Voll { signatur_pq, .. } => signatur_pq.clone(),
                _ => panic!("voll"),
            };
        }
        assert_eq!(ohne_pq.pruefe_mit(&netz(), Some(&konto(3))), Err(TransaktionsFehler::QuantensichereSignaturStimmtNicht));
    }

    /// ⚑ **Der Stapel prüft beide Formen gemischt**, und eine Bekannte ohne
    /// Schlüssel im Konto fällt heraus, ohne die anderen mitzunehmen.
    #[test]
    fn der_stapel_traegt_volle_und_bekannte() {
        let txs = vec![burn(1, 5), bekannt(2, 1), bekannt(3, 1), burn(4, 5)];
        let kennt = |a: &Address| (1..=4u8).find(|n| Address::aus_schluessel(&konto(*n).kennschluessel()) == *a).filter(|n| *n != 3).map(konto);
        let aus = pruefe_alle_mit(&txs, &netz(), &kennt);
        assert_eq!(aus.iter().map(Option::is_some).collect::<Vec<_>>(), vec![true, true, false, true]);
        assert!(pruefe_alle(&txs, &netz())[1].is_none(), "ohne Konten gilt keine Bekannte");
    }

    /// ⛔️ **Eine Bekannte wird immer geprüft**, auch wenn der Knoten sie im
    /// Mempool schon geprüft hat: Ihre Gültigkeit hängt am Zustand zu Beginn
    /// des Blocks, nicht an den Bytes allein.
    #[test]
    fn eine_bekannte_wird_auch_im_mempool_fall_geprueft() {
        let txs = vec![burn(1, 5), bekannt(2, 1)];
        let aus = pruefe_alle_ausser_mit(&txs, &netz(), &|_| true, &|_| None);
        assert!(aus[0].is_some(), "die volle gilt als geprueft");
        assert!(aus[1].is_none(), "die bekannte ohne Schluessel im Konto gilt nicht");
    }

    /// Kennung, Zeugenhash und Gebühr der neuen Form: 2 640 Byte weniger,
    /// die gekürzte zählt, was die bekannte wog, und die Kennung bleibt
    /// beim Kürzen dieselbe.
    #[test]
    fn bekannt_ist_kleiner_und_kuerzt_wie_die_volle() {
        let voll = burn(3, 5);
        let mut b = bekannt(3, 0);
        b.max_gebuehr = voll.max_gebuehr;
        assert_eq!(voll.gebuehrenbytes() - b.gebuehrenbytes(), (myl_types::bls::BLS_PK_LEN + myl_types::pq::ML_DSA_87_PK_LEN) as u64);
        assert_eq!(b.gekuerzt().gebuehrenbytes(), b.gebuehrenbytes());
        assert_eq!(b.gekuerzt().kennung(), b.kennung());
        assert!(matches!(b.gekuerzt().zeuge, TxZeuge::BekanntGekuerzt(_)));
        assert_ne!(b.zeuge.zeugenhash(), voll.zeuge.zeugenhash());
        assert_ne!(b.kennung(), voll.kennung(), "zwei Formen, zwei Kennungen");
        let rund: Transaktion = borsh::from_slice(&borsh::to_vec(&b).expect("kodieren")).expect("lesen");
        assert_eq!(rund, b);
        assert!(b.zeuge.schluessel().is_none() && b.zeuge.ist_bekannt() && !b.zeuge.ist_gekuerzt());
    }

    /// ⚑ **Entscheidung 7: Die Gebühr einer Abrechnung zählt die Strecke
    /// `index − von`, nicht den absoluten Index.** Gleich lang kodiert, also
    /// gleiche Bytes; der Unterschied sind genau die Prüfeinheiten.
    #[test]
    fn die_abrechnung_zahlt_nach_der_strecke() {
        let abrechnung = |von: u64| {
            Transaktion::signiere(
                &netz(),
                &schluessel(4),
                0,
                Anweisung::KanalAbrechnen { sitzung: myl_types::ids::SitzungId::new([1; 32]), epoche: 0, von, index: 4_096, glied: Hash::sha256(b"g") },
            )
            .expect("signieren")
        };
        let (lang, kurz) = (abrechnung(0), abrechnung(4_000));
        assert_eq!(lang.gebuehrenbytes(), kurz.gebuehrenbytes());
        assert_eq!(lang.gebuehreneinheiten() - kurz.gebuehreneinheiten(), 16 * PRUEFEINHEIT, "17 gegen eine Prüfeinheit");
    }

    /// ⚑ **H7: Ein gekürzter Block hat denselben Hash wie der volle**, mit
    /// Transaktionen und Zertifikat, und ist um die ML-DSA-Teile kleiner.
    /// Jede Unterschrift geht über den Zeugenhash in den Hash ein.
    #[test]
    fn ein_gekuerzter_block_hat_denselben_hash() {
        let stimmen: Vec<crate::pruefpunkt::Pruefpunktstimme> = (1..=3u8)
            .map(|i| {
                let k = schluessel(i);
                let wer = MinerId::aus_schluessel(&k.kennschluessel().expect("pk"));
                let q = crate::pruefpunkt::Quelle { hoehe: 0, block_hash: test_hash(7) };
                crate::pruefpunkt::Pruefpunktstimme::unterschreiben(150, test_hash(8), test_hash(9), q, wer, &k).expect("Stimme")
            })
            .collect();
        let mut kopf = test_meta();
        kopf.pruefpunkt = Some(crate::pruefpunkt::Pruefpunktzertifikat::aus_stimmen(&stimmen).expect("Zertifikat"));
        let mut voll = Block::new(kopf);
        voll.add_transaction(burn(1, 5));
        voll.add_transaction(burn(2, 6));
        voll.unterschreiben(&schluessel(3)).expect("unterschreiben");
        let kurz = voll.gekuerzt();
        assert!(kurz.ist_gekuerzt() && !voll.ist_gekuerzt());
        assert_eq!(kurz.hash(), voll.hash());
        assert_eq!(kurz.hashbytes(), voll.hashbytes());
        assert_eq!(Block::hash_aus_teilen(&voll.header, &voll.rumpfbytes()), voll.hash());
        assert_eq!(kurz.gekuerzt(), kurz, "zweimal gekürzt ist einmal gekürzt");
        let (v, k) = (borsh::object_length(&voll).expect("l"), borsh::object_length(&kurz).expect("l"));
        // Je Transaktion fallen die beiden Unterschriften weg (die Schlüssel
        // bleiben), je Stimme die ML-DSA-Unterschrift.
        assert!(k + 2 * 4_700 + 3 * 4_600 < v, "gekürzt {k} Byte, voll {v} Byte");
        // ⚑ Die Schlüssel bleiben in der gekürzten Transaktion, die Kennung ist
        //   dieselbe.
        assert_eq!(kurz.txs[0].zeuge.schluessel(), voll.txs[0].zeuge.schluessel());
        assert!(kurz.txs[0].zeuge.schluessel().is_some());
        assert_eq!(kurz.txs[0].kennung(), voll.txs[0].kennung());
        assert_eq!(kurz.txs[0].gebuehrenbytes(), voll.txs[0].gebuehrenbytes());
        assert!(kurz.txs[0].clone().pruefe(&test_hash(0)).is_err(), "eine gekürzte lässt sich nicht prüfen");
        // ⛔️ Gegenproben: Ein gekipptes Byte in einer ML-DSA-Unterschrift
        //   (Transaktion oder Zertifikat) ändert den Hash.
        let mut tx_gekippt = voll.clone();
        if let TxZeuge::Voll { signatur_pq, .. } = &mut tx_gekippt.txs[1].zeuge {
            let mut b = *signatur_pq.bytes();
            b[0] ^= 1;
            *signatur_pq = myl_types::pq::MlDsaSignatur::aus_bytes(&b).expect("l");
        }
        assert_ne!(tx_gekippt.hash(), voll.hash(), "der Hash bindet die ML-DSA-Unterschrift der Transaktion nicht");
        let mut z_gekippt = voll.clone();
        if let Some(z) = z_gekippt.header.pruefpunkt.as_mut() {
            let mut l = z.signaturen_pq.voll().expect("voll").to_vec();
            let mut b = *l[0].bytes();
            b[4626] ^= 1;
            l[0] = myl_types::pq::MlDsaSignatur::aus_bytes(&b).expect("l");
            z.signaturen_pq = myl_types::pq::PqListe::Voll(l);
        }
        assert_ne!(z_gekippt.hash(), voll.hash(), "der Hash bindet die ML-DSA-Unterschriften des Zertifikats nicht");
    }

    #[test]
    fn eine_unterschrift_bindet_kette_nummer_und_anweisung() {
        let tx = burn(1, 1_000);
        assert!(tx.clone().pruefe(&netz()).is_ok());

        // Fremde Kette.
        assert_eq!(
            tx.clone().pruefe(&Hash::sha256(b"andere Kette")),
            Err(TransaktionsFehler::SignaturStimmtNicht)
        );
        // Andere Nummer.
        let mut umnummeriert = tx.clone();
        umnummeriert.nonce = 1;
        assert_eq!(
            umnummeriert.pruefe(&netz()),
            Err(TransaktionsFehler::SignaturStimmtNicht)
        );
        // Anderer Betrag.
        let mut erhoeht = tx.clone();
        erhoeht.anweisung = Anweisung::Burn { betrag: 2_000 };
        assert_eq!(erhoeht.pruefe(&netz()), Err(TransaktionsFehler::SignaturStimmtNicht));
        // Fremder Schlüssel davorgesetzt.
        let mut untergeschoben = tx.clone();
        untergeschoben.absender = Address::aus_schluessel(&schluessel(2).kennschluessel().expect("Schlüssel"));
        assert_eq!(
            untergeschoben.pruefe(&netz()),
            Err(TransaktionsFehler::SignaturStimmtNicht)
        );
    }

    /// ⚑ **UND (E8c, C3):** Eine Transaktion mit gültiger BLS-Unterschrift
    /// und falscher, fremder oder gekippter ML-DSA-Unterschrift gilt nicht;
    /// ein untergeschobener ML-DSA-Schlüssel auch nicht (er ändert die
    /// unterschriebenen Bytes und die Adresse). Im Stapel genauso.
    #[test]
    fn beide_unterschriften_einer_transaktion_sind_pflicht() {
        let tx = burn(1, 1_000);
        let fremd = burn(2, 1_000);
        let sig = |t: &Transaktion| match &t.zeuge {
            TxZeuge::Voll { signatur_pq, .. } => signatur_pq.clone(),
            _ => panic!("voll"),
        };
        let schl = |t: &Transaktion| match &t.zeuge {
            TxZeuge::Voll { pq, .. } => pq.clone(),
            _ => panic!("voll"),
        };
        let setze = |t: &mut Transaktion, k: myl_types::pq::MlDsaSchluessel, s: myl_types::pq::MlDsaSignatur| {
            if let TxZeuge::Voll { pq, signatur_pq, .. } = &mut t.zeuge {
                *pq = k;
                *signatur_pq = s;
            }
        };
        let mut pq_fremd = tx.clone();
        setze(&mut pq_fremd, schl(&tx), sig(&fremd));
        assert_eq!(pq_fremd.clone().pruefe(&netz()), Err(TransaktionsFehler::QuantensichereSignaturStimmtNicht));
        for stelle in [0usize, 1234, 4626] {
            let mut k = tx.clone();
            let mut b = *sig(&k).bytes();
            b[stelle] ^= 0x80;
            setze(&mut k, schl(&tx), myl_types::pq::MlDsaSignatur::aus_bytes(&b).expect("Laenge"));
            assert_eq!(k.pruefe(&netz()), Err(TransaktionsFehler::QuantensichereSignaturStimmtNicht), "Byte {stelle}");
        }
        // Ein fremder ML-DSA-Schlüssel samt passender Unterschrift über
        // dieselben Bytes: Die Bytes nennen den alten Fingerabdruck, also
        // scheitert schon BLS, und die Adresse wäre eine andere.
        let mut schluessel_fremd = tx.clone();
        setze(&mut schluessel_fremd, schl(&fremd), sig(&tx));
        assert!(schluessel_fremd.clone().pruefe(&netz()).is_err());
        // Seit H7 steht die Adresse in der Kernform; die aus den Schlüsseln
        // folgende ist eine andere, und daran scheitert die Prüfung.
        let abgeleitet = schluessel_fremd.absender_kennschluessel().map(|k| Address::aus_schluessel(&k));
        assert_ne!(abgeleitet, Some(tx.absender_adresse()));
        // Im Stapel: das BLS-Bein trägt als Stapel, das ML-DSA-Bein nicht.
        let stapel = vec![tx.clone(), pq_fremd, burn(3, 5)];
        let aus = pruefe_alle(&stapel, &netz());
        assert_eq!(aus.iter().map(Option::is_some).collect::<Vec<_>>(), vec![true, false, true]);
        // ⚑ H7: Die gekürzte Form hat dieselbe Kennung, gilt aber nie, auch
        //   nicht im Stapel; jeder Teil des Zeugen geht in die Kennung ein.
        let kurz = tx.gekuerzt();
        assert_eq!(kurz.kennung(), tx.kennung());
        assert_eq!(kurz.gebuehrenbytes(), tx.gebuehrenbytes(), "die Gebühr hängt an der Form");
        assert_eq!(kurz.gebuehreneinheiten(), tx.gebuehreneinheiten());
        assert_eq!(kurz.absender_adresse(), tx.absender_adresse());
        // Nonce 0: Die Schlüssel bleiben, die Unterschriften fallen weg; ab
        // Nonce 1 fällt beides.
        assert!(matches!(kurz.zeuge, TxZeuge::GekuerztMitSchluessel { .. }));
        assert!(borsh::object_length(&kurz).expect("l") + 4_600 < borsh::object_length(&tx).expect("l"));
        let spaeter = Transaktion::signiere(&netz(), &schluessel(1), 1, Anweisung::Burn { betrag: 1_000 }).expect("signieren");
        assert!(matches!(spaeter.gekuerzt().zeuge, TxZeuge::Gekuerzt(_)));
        assert_eq!(spaeter.gekuerzt().kennung(), spaeter.kennung());
        assert!(borsh::object_length(&spaeter.gekuerzt()).expect("l") + 7_000 < borsh::object_length(&spaeter).expect("l"));
        // ⛔️ Ein Konto aus Epoche 5 beginnt bei 5 · 2³²: Dessen erste behält
        //   die Schlüssel, die nächste nicht (📌 Vorlauf vom 2026-12-09).
        let boden = 5u64 << 32;
        let erste = Transaktion::signiere(&netz(), &schluessel(1), boden, Anweisung::Burn { betrag: 1_000 }).expect("signieren");
        let zweite = Transaktion::signiere(&netz(), &schluessel(1), boden + 1, Anweisung::Burn { betrag: 1_000 }).expect("signieren");
        assert!(erste.ist_erste_des_kontos() && !zweite.ist_erste_des_kontos() && !spaeter.ist_erste_des_kontos());
        assert!(matches!(erste.gekuerzt().zeuge, TxZeuge::GekuerztMitSchluessel { .. }));
        assert!(matches!(zweite.gekuerzt().zeuge, TxZeuge::Gekuerzt(_)));
        assert_eq!(kurz.clone().pruefe(&netz()), Err(TransaktionsFehler::QuantensichereSignaturStimmtNicht));
        let aus = pruefe_alle(&[tx.clone(), kurz, burn(3, 5)], &netz());
        assert_eq!(aus.iter().map(Option::is_some).collect::<Vec<_>>(), vec![true, false, true]);
        let mut gekippt = tx.clone();
        let mut b = *sig(&tx).bytes();
        b[9] ^= 1;
        setze(&mut gekippt, schl(&tx), myl_types::pq::MlDsaSignatur::aus_bytes(&b).expect("Laenge"));
        assert_ne!(gekippt.kennung(), tx.kennung(), "die Kennung bindet die ML-DSA-Unterschrift nicht");
    }

    /// ⚑ Die Adresse wird aus dem Schlüssel gerechnet und steht nicht
    /// daneben. Sonst unterschriebe A und belastete B.
    #[test]
    fn die_adresse_folgt_aus_dem_schluessel() {
        let tx = burn(7, 1);
        let k = schluessel(7).kennschluessel().expect("Schlüssel");
        assert_eq!(tx.absender_adresse(), Address::new(k.kennung()));
        assert_ne!(tx.absender_adresse(), burn(8, 1).absender_adresse());
    }

    #[test]
    fn block_nimmt_kanonische_typen_auf() {
        let mut block = Block::new(test_meta());
        block.add_transaction(burn(1, 1_000));
        block.add_poi_bundle(test_bundle());
        block.add_challenge(test_challenge());
        block.add_verdict(test_verdict());

        assert_eq!(block.total_entries(), 4);
    }

    /// Der Kern von Fund A8: Was `myl-pod` produziert, muss in den Block
    /// passen. Vorher war `Block::add_poi_bundle` auf eine andere
    /// Struktur typisiert und der Pfad Pod → Block nicht verdrahtet.
    #[test]
    fn poi_buendel_aus_myl_types_passt_in_den_block() {
        let bundle: PoIBundle = test_bundle();
        let mut block = Block::new(test_meta());
        block.add_poi_bundle(bundle.clone());
        assert_eq!(block.poi_bundles[0], bundle);
    }

    /// Das Verdict des Blocks muss der Ledger direkt verarbeiten können.
    #[test]
    fn verdict_ist_der_ledger_typ() {
        let v: myl_ledger::transitions::Verdict = test_verdict();
        let mut block = Block::new(test_meta());
        block.add_verdict(v);
        assert_eq!(block.verdicts[0].outcome, VerdictOutcome::SlashMiner);
    }

    #[test]
    fn block_hash_deterministisch() {
        let block = Block::new(test_meta());
        assert_eq!(block.hash(), block.hash());
    }

    #[test]
    fn block_hash_aendert_sich_mit_inhalt() {
        let mut a = Block::new(test_meta());
        let b = a.clone();
        a.add_challenge(test_challenge());
        assert_ne!(a.hash(), b.hash());
    }

    /// `state_root` muss in den Block-Hash eingehen — sonst könnte ein
    /// Leader die gebuchten Zustandsübergänge fälschen, ohne dass sich
    /// der Hash ändert, über den abgestimmt wird.
    #[test]
    fn state_root_geht_in_den_blockhash_ein() {
        let a = Block::new(test_meta());
        let mut meta_b = test_meta();
        meta_b.state_root = test_hash(100);
        let b = Block::new(meta_b);
        assert_ne!(a.hash(), b.hash());
    }

    #[test]
    fn prev_block_hash_geht_in_den_blockhash_ein() {
        let a = Block::new(test_meta());
        let mut meta_b = test_meta();
        meta_b.prev_block_hash = test_hash(50);
        let b = Block::new(meta_b);
        assert_ne!(a.hash(), b.hash());
    }

    #[test]
    fn block_borsh_roundtrip() {
        let mut block = Block::new(test_meta());
        block.add_poi_bundle(test_bundle());
        block.add_challenge(test_challenge());
        block.add_verdict(test_verdict());

        let bytes = borsh::to_vec(&block).unwrap();
        let decoded: Block = borsh::from_slice(&bytes).unwrap();
        assert_eq!(block, decoded);
    }

    #[test]
    fn unsinnige_challenge_wird_erkannt() {
        let mut block = Block::new(test_meta());
        let mut c = test_challenge();
        c.redundant_miner = c.primary_miner;
        block.add_challenge(c);
        assert!(block.validate_challenges().is_err());
    }

    #[test]
    fn gueltige_challenges_passieren() {
        let mut block = Block::new(test_meta());
        block.add_challenge(test_challenge());
        assert!(block.validate_challenges().is_ok());
    }

    #[test]
    fn challenged_miners_sind_sortiert_und_eindeutig() {
        let mut block = Block::new(test_meta());
        block.add_challenge(test_challenge());
        block.add_challenge(test_challenge());
        let miners = block.challenged_miners();
        assert_eq!(miners.len(), 2);
        assert!(miners.windows(2).all(|w| w[0] < w[1]));
    }

    /// ⚑ **Schon Geprüftes wird übersprungen, alles andere geprüft**
    /// (Skalierung, 2026-10-29): Eine Transaktion mit falscher Unterschrift
    /// fällt, wenn sie nicht als geprüft gilt; die Kennung hängt an der
    /// Unterschrift.
    #[test]
    fn schon_gepruefte_werden_uebersprungen() {
        let netz = Hash::sha256(b"netz");
        let sk = myl_types::pq::Schluesselbund::probe(7u8);
        let gut = Transaktion::signiere(&netz, &sk, 0, Anweisung::Burn { betrag: 1 }).expect("signieren");
        let mut schlecht = Transaktion::signiere(&netz, &sk, 1, Anweisung::Burn { betrag: 1 }).expect("signieren");
        if let (TxZeuge::Voll { signatur: s, .. }, TxZeuge::Voll { signatur: g, .. }) = (&mut schlecht.zeuge, &gut.zeuge) {
            *s = *g;
        }
        assert_ne!(gut.kennung(), schlecht.kennung());
        let txs = vec![gut.clone(), schlecht.clone()];
        let keins = pruefe_alle_ausser(&txs, &netz, &|_| false);
        assert!(keins[0].is_some() && keins[1].is_none(), "ohne Speicher wird geprüft");
        let k = schlecht.kennung();
        let beide = pruefe_alle_ausser(&txs, &netz, &|t| t.kennung() == k);
        assert!(beide[0].is_some() && beide[1].is_some(), "als geprüft gemerkt, also übersprungen");
    }
}

#[cfg(test)]
mod korpussaat {
    use super::*;

    /// Schreibt Saatkörner für den Fuzzer, wenn `KORPUS_NACH` gesetzt ist.
    ///
    /// ⚑ **Ein Test und kein Binary**, damit er mit dem Typ wandert. Er
    /// erzeugt gültige Kodierungen der **neuen** Varianten; der Fuzzer
    /// findet von dort aus die Nachbarschaft, was er aus zufälligen
    /// Bytes nie täte: Eine Anweisung mit Beleg hat rund zweihundert
    /// Bytes Struktur, und die trifft kein Zufall.
    #[test]
    fn saatkoerner_fuer_den_fuzzer() {
        let Ok(ziel) = std::env::var("KORPUS_NACH") else {
            return;
        };
        let d = std::path::PathBuf::from(&ziel);
        std::fs::create_dir_all(&d).expect("Verzeichnis");
        let beleg = myl_types::schuldbeleg::Belegart::PrimaerHatGerechnet(
            myl_types::schuldbeleg::Schuldbeleg {
                uebergang: myl_types::uebergang::TransitionSig {
                    segment_id: myl_types::ids::SegmentId::new([5u8; 32]),
                    shard_index: 2,
                    position: 7,
                    prev_hash: [1u8; 32],
                    next_hash: [2u8; 32],
                },
                schluessel: myl_types::pq::Kennschluessel { bls: myl_types::bls::BlsPublicKey([3u8; 48]), pq: [5u8; 32] },
                signatur: myl_types::bls::BlsSignature([4u8; 96]),
            },
        );
        let proben = [Anweisung::SchuldspruchEinreichen {
            segment: myl_types::ids::SegmentId::new([5u8; 32]),
            beleg,
            beschuldigt: myl_types::ids::Address::new([6u8; 32]),
            anzeigend: myl_types::ids::Address::new([7u8; 32]),
        }];
        for (i, p) in proben.iter().enumerate() {
            let bytes = borsh::to_vec(p).expect("kodierbar");
            std::fs::write(d.join(format!("schuldspruch-{i}")), &bytes).expect("schreiben");
            eprintln!("[korpussaat] {} Bytes nach {}", bytes.len(), ziel);
        }
    }

    /// Schreibt Transaktionen mit `max_gebuehr` (G1), wenn
    /// `KORPUS_TRANSAKTION_NACH` gesetzt ist: ohne Grenze und mit.
    #[test]
    fn transaktionen_fuer_den_fuzzer() {
        let Ok(ziel) = std::env::var("KORPUS_TRANSAKTION_NACH") else {
            return;
        };
        let d = std::path::PathBuf::from(&ziel);
        std::fs::create_dir_all(&d).expect("Verzeichnis");
        let netz = Hash::sha256(b"korpus");
        let sk = myl_types::pq::Schluesselbund::probe(7u8);
        let nach = myl_types::ids::Address::new([8u8; 32]);
        let proben = [
            Transaktion::signiere(&netz, &sk, 0, Anweisung::Ueberweisung { nach, betrag: 1 }).expect("signieren"),
            Transaktion::signiere_mit_grenze(&netz, &sk, 3, 600, Anweisung::Burn { betrag: 9 }).expect("signieren"),
        ];
        for (i, p) in proben.iter().enumerate() {
            let bytes = borsh::to_vec(p).expect("kodierbar");
            std::fs::write(d.join(format!("gebuehr-{i}")), &bytes).expect("schreiben");
        }
    }
}
