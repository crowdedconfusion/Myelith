//! Die Parameter-Registry (Punkt 1.1, Whitepaper Kap. 10.3).
//!
//! Alle Governance-Parameter an einem Ort, jeder mit seinem
//! **Änderbarkeits-Rang**.
//!
//! ## Was die Registry ist und was nicht
//!
//! Sie ist die maßgebliche Liste dessen, **worüber überhaupt abgestimmt
//! werden darf**, und der Ort, an dem der Rang steht. Sie ist **nicht**
//! die Stelle, an der die Werte im Betrieb gelesen werden: `myl-tokenomics`
//! rechnet weiter mit seinen eigenen Konstanten, `myl-consensus` mit
//! seinen. Diese Trennung ist Absicht, und sie hat einen Preis, der hier
//! genannt sein soll.
//!
//! **Der Preis:** Ein Wert steht damit an zwei Orten, und die Registry
//! kann davonlaufen. Genau dieses Muster hat das Projekt schon zweimal
//! bezahlt (A7: totes Stimmgewicht; Fund 44: die ganzzahligen
//! EMA-Konstanten lagen ungenutzt neben der Gleitkommarechnung).
//!
//! **Warum trotzdem so:** Die Alternative wäre, dass jedes Crate zur
//! Laufzeit eine Registry befragt, und damit hinge der Inferenz- und
//! Konsenspfad an einem veränderlichen Zustand, den er heute nicht hat.
//! Der Ausweg ist kein Vertrauen, sondern ein Test:
//! [`ParameterRegistry::vorgabe`] wird in `tests/gleichstand.rs` **gegen
//! die Konstanten der anderen Crates geprüft**. Läuft einer der beiden
//! Orte davon, schlägt der Test fehl. Ohne diesen Test wäre die Registry
//! genau die Art Artefakt, gegen die dieses Projekt seine Regeln
//! geschrieben hat.
//!
//! ## ⚑ Fund 48: „Gesamtangebot" ist ein Verfassungsrang ohne Gegenstand
//!
//! Kap. 10.3 nennt drei nicht änderbare Festlegungen: **Gesamtangebot**,
//! Burn-and-Mint-Prinzip, Determinismus-Pflicht der Runtime. Die ersten
//! beiden vertragen sich nicht:
//!
//! Burn-and-Mint hat **kein Gesamtangebot**. Der Umlauf ergibt sich aus
//! Prägung minus Verbrennung, und Anhang B.8.3 rechnet ausdrücklich
//! durch, was ein Emissionsdeckel bewirkt, mit dem Ergebnis: „Ein Deckel
//! wirkt damit nicht als Knappheitsgarantie, sondern als
//! Kapazitätsbremse." Der einzige Deckel, den das Protokoll kennt, ist
//! `M_max` je Epoche, und der steht in dieser Komponente als
//! **änderbarer** Parameter, der nie binden darf (A2, siehe
//! [`Parameter::PraegeObergrenze`]).
//!
//! Es gibt also drei mögliche Lesarten, und keine ist im Papier belegt:
//! (a) „Gesamtangebot" meint `M_max`, dann widerspricht Kap. 10.3 dem
//! Rest des Papiers; (b) es meint „die Regel, dass der Umlauf aus
//! Burn-and-Mint
//! folgt" — dann ist es dasselbe wie der zweite Punkt; (c) es ist ein
//! Rest aus einem früheren Entwurf mit fester Obergrenze.
//!
//! **Hier umgesetzt als (b)**, also als eigener Verfassungsschalter
//! [`Parameter::GesamtangebotFestgelegtDurchBurnAndMint`], der aussagt:
//! Es gibt keine andere Quelle von MYL als die Prägung gegen
//! verifizierte Arbeit. Das ist die einzige Lesart, die etwas
//! Durchsetzbares ergibt. **Festgelegt am 2026-11-10** (Lesart (b),
//! im Auftrag des Projektinhabers); ändert sie sich, ändert sich diese
//! Zeile.

use std::collections::{BTreeMap, BTreeSet};

use myl_types::hash::Hash;

/// Das Archivbudget je berechtigtem Miner zum Start (Konzept Archiv D):
/// 20 GiB. Der Ledger rechnet mit `myl_ledger::archiv::ARCHIV_BUDGET_BYTES`;
/// `tests/gleichstand.rs` hält beide zusammen.
pub const ARCHIVBUDGET_VORGABE: u64 = 20 << 30;

/// Der Änderbarkeits-Rang eines Parameters (Kap. 10.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aenderbarkeit {
    /// Per Abstimmung änderbar.
    Aenderbar,
    /// Verfassungsrang: nicht änderbar, auch nicht einstimmig.
    ///
    /// Ein Vorschlag dazu wird von [`crate::pruefe_vorschlag`]
    /// zurückgewiesen, **bevor** er zur Abstimmung kommt. Kap. 10.3
    /// verlangt das nicht ausdrücklich; die Design-Entscheidung 2 des
    /// dieser Komponente tut es, mit der Begründung, dass eine rein
    /// prozessuale Regel nur so stark ist wie die Disziplin der
    /// Beteiligten.
    Verfassungsrang,
}

/// Der Wert eines Parameters.
///
/// Ganzzahlig oder als Bruch, nie als Gleitkommazahl: Diese Werte gehen
/// in Ledger-Zustandsübergänge ein und müssen auf jedem Knoten bitgleich
/// nachrechenbar sein.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wert {
    /// Eine ganze Zahl (Beträge, Anzahlen, Sekunden).
    Ganzzahl(u64),
    /// Ein Bruch `zaehler/nenner` (Raten, Anteile).
    Bruch { zaehler: u64, nenner: u64 },
    /// Ein Schalter (die Verfassungsprinzipien).
    Schalter(bool),
    /// Eine Menge von Hashes (die Kernel-Whitelist).
    Hashmenge(BTreeSet<Hash>),
}

impl Wert {
    /// Der Wert als Bruch, falls er einer ist.
    pub fn als_bruch(&self) -> Option<(u64, u64)> {
        match self {
            Self::Bruch { zaehler, nenner } => Some((*zaehler, *nenner)),
            _ => None,
        }
    }

    /// Der Wert als Ganzzahl, falls er eine ist.
    pub fn als_ganzzahl(&self) -> Option<u64> {
        match self {
            Self::Ganzzahl(n) => Some(*n),
            _ => None,
        }
    }

    /// Kurzname der Art, für Fehlermeldungen.
    fn art(&self) -> &'static str {
        match self {
            Self::Ganzzahl(_) => "Ganzzahl",
            Self::Bruch { .. } => "Bruch",
            Self::Schalter(_) => "Schalter",
            Self::Hashmenge(_) => "Hashmenge",
        }
    }
}

/// Die Governance-Parameter des Protokolls.
///
/// Aufgenommen ist, was im Whitepaper oder in einer
/// Design-Entscheidung ausdrücklich als Governance-Parameter benannt ist.
/// Die Fundstelle steht jeweils in der Dokumentation; **ein Parameter
/// ohne Fundstelle gehört nicht in diese Liste**, sonst entscheidet die
/// Registry über Dinge, über die niemand entschieden hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Parameter {
    // ---- änderbar, Kap. 10.3 wörtlich ----
    /// Stichprobenrate `p` der Stufe-2-Prüfung (Kap. 5.5, 10.3).
    Stichprobenrate,
    /// Subventionsrate `s` der Anlaufphase (Kap. 5.7, 10.3).
    Subventionsrate,
    /// Zugelassene Kernel-Versionen (Kap. 10.3).
    KernelWhitelist,
    /// Auslastungsziel `u*` der Preisbildung (Kap. 5.4, 10.3).
    Auslastungsziel,
    /// Streitfrist in Sekunden (Kap. 6.6, 10.3; Entwurf: 7 Tage).
    ///
    /// **In Sekunden und nicht in Epochen**, weil „7 Epochen" ohne
    /// festgelegte Epochenlänge keine Frist ist. Genau daran hing
    /// ⚑ Fund 50: `myl_consensus::epoch_close::DEFAULT_DISPUTE_EPOCHS`
    /// stand auf 7 mit dem Kommentar „entspricht der Design-Entscheidung
    /// 7 Tage", was Tages-Epochen unterstellt, während der Rest des
    /// Projekts mit Stunden-Epochen rechnet. Ein Faktor 24 in der Zeit,
    /// die für die Aufdeckung eines Betrugs bleibt.
    Streitfrist,

    // ---- änderbar, an anderer Stelle als Governance-Parameter benannt ----
    /// Preis-Sensitivität `κ` (Kap. 5.4).
    PreisSensitivitaet,
    // ⚑ Hier standen bis zum 2026-09-02 `Kontrollsegmentanteil` (gamma),
    // `Kontrollsegmentvorrat` und `Kontrollsegmentfenster`.
    //
    // **Sie sind mit ihrem Gegenstand entfallen** (Entscheidung A1): Die
    // Kontrollsegmente wurden abgeschafft, weil ihre Einschleusung einen
    // Einspeiser braucht, den es nicht geben kann, und weil Stufe 2
    // dieselbe Aufgabe ohne Vorrat und ohne Ununterscheidbarkeitsproblem
    // loest. Gamma ist in die Stichprobenrate aufgegangen.
    //
    // **Was mit ihnen verschwindet, ist Fund 58 als Schranke**, nicht
    // als Erkenntnis: Ein endlicher Vorrat in einem unbegrenzten
    // Auftragsstrom wiederholt Ids, und echte Arbeit tut das nie. Die
    // Erkenntnis gilt fuer jeden kuenftigen Vorrat, den jemand einfuehrt.
    /// Obergrenze der Trainingsvergütung als Anteil der Inferenzvergütung
    /// (Kap. 5.6, Entwurf: 70 %).
    TrainingsverguetungsAnteil,
    /// Präge-Obergrenze `M_max` je Epoche (Kap. 5.2, Anhang B.8.3).
    ///
    ///
    /// ⚑ **Änderbar, aber nie bindend** (A2 vom 2026-08-24, am 2026-11-10
    /// bestätigt): eine Notbremse gegen einen Fehler in der EMA oder einen
    /// Angriff auf die Verbrauchsmessung, kein Gesamtangebot (Kap. 5.7).
    /// ⚠️ **Die Invariante vergleicht nur beim Vorschlag** mit dem
    /// geglätteten Burn. Wächst die Nachfrage danach, bindet ein fester
    /// Deckel doch. Wer die Registry an die Kette bindet (Master W5), lässt
    /// die Prägung einen erreichten Deckel melden, statt still zu kappen.
    PraegeObergrenze,
    /// Glättungsfaktor `α` der Burn-EMA (Kap. 5.2, Entwurf: 2/31).
    ///
    /// Als Governance-Parameter aufgenommen wegen **Fund 47**: Ein α > 1
    /// führte in `myl-tokenomics` zu einem Umlauf, und die Behebung dort
    /// verweist ausdrücklich hierher.
    EmaGlaettung,
    /// Redundanzfaktor `r`, Pods je Segment (Kap. 4.4, Entwurf: 2).
    Redundanzfaktor,
    /// Shard-Zahl `k` je Pipeline (Kap. 4.1: „pro Modellversion
    /// konfigurierbar und unterliegt der Governance").
    Shardzahl,
    /// Größe des Validatoren-Komitees (Design-Entscheidung 2026-08-13,
    /// Entwurf: 21).
    Komiteegroesse,
    /// Blockzeit-Zielwert in Millisekunden (Entscheidung des
    /// Projektinhabers vom 2026-12-07: 6 s; vorher 2 s nach der
    /// Design-Entscheidung vom 2026-08-13).
    Blockzeit,
    /// Der geglättete Burn `B̄_e` der laufenden Epoche, in Kleinstbeträgen.
    ///
    /// **Kein Governance-Parameter im üblichen Sinn**, sondern der
    /// Zustand, den die EMA fortschreibt. Er steht in der Registry, weil
    /// [`crate::Invariante::PraegedeckelNichtBindend`] ihn braucht: Ohne
    /// den laufenden Wert lässt sich nicht sagen, ob ein vorgeschlagenes
    /// `M_max` bindend wäre.
    ///
    /// Änderbar ist er, weil er sich mit jeder Epoche ändert; ein
    /// Vorschlag, ihn zu setzen, ist keine Abstimmung, sondern die
    /// Fortschreibung durch den Epochenabschluss.
    GeglaetteterBurn,
    /// Untergrenze des Credit-Preises, Fixed-Point mit 32 Nachkommabits.
    ///
    /// Seit Fund 46 wird der Preis beschnitten statt umzulaufen, aber
    /// **null war zulässig**, und ein Preis von null heißt kostenlose
    /// Inferenz für alle. Der Startwert ist ein Kleinstbetrag: praktisch
    /// null, strukturell nicht null.
    ///
    /// Eine **inhaltlich** begründete Untergrenze, etwa aus den
    /// Realkosten, ist eine wirtschaftliche Entscheidung und offen;
    /// dieser Parameter hält nur die Null aus dem Weg.
    PreisUntergrenze,
    /// Stichprobenrate für **Trainingssegmente** (Kap. 5.5).
    ///
    /// **Eigener Parameter statt eines Faktors auf die Inferenzrate.**
    /// Die beiden werden aus verschiedenen Gründen bewegt: Die
    /// Inferenzrate sinkt planmäßig mit wachsendem Netz (Kap. 5.7), die
    /// Trainingsrate hängt am Schadensverhältnis und hat mit der
    /// Netzgröße nichts zu tun. Ein Faktor würde sie bei jeder
    /// planmäßigen Senkung mitziehen, und genau das soll nicht geschehen.
    ///
    /// Es bleibt die Invariante, dass sie **nie unter** der Inferenzrate
    /// liegt; sonst kehrt sich die Begründung aus Kap. 5.5 um.
    TrainingsStichprobenrate,
    /// Was ein Pod je Epoche an Rechenleistung liefert, in vTFE.
    ///
    /// ⚑ **Die fehlende Eingangsgrösse der Auslastung** (Fund 184,
    /// 2026-09-05). `calculate_utilization` braucht eine verfügbare
    /// Kapazität, und die ist Podzahl mal dieser Wert. Ohne ihn liess
    /// sich die Auslastung nicht ausrechnen, und ohne Auslastung nicht
    /// entscheiden, wie viel trainiert wird (Kap. 7.1).
    ///
    /// ⚑ **Ein Parameter und keine Konstante**, weil die Zahl vom Modell
    /// und von der zugelassenen Hardware-Klasse abhängt. Ein grösseres
    /// Modell senkt sie, schnellere Hardware hebt sie. Eine einbetonierte
    /// Zahl wäre ab dem ersten Modellwechsel falsch, ohne dass es jemandem
    /// auffiele.
    PodKapazitaet,
    /// Der Sockel der Trainingsmenge: Anteil der **Gesamtkapazität**,
    /// der auch bei voller Auslastung trainiert, in Basispunkten.
    ///
    /// ⚑ **Hier weicht der Bau vom Whitepaper ab, und das gehört
    /// benannt.** Kap. 7.1 bemisst die Trainingsmenge allein an der
    /// **freien** Kapazität; bei voller Auslastung wäre sie damit null,
    /// und Training hörte auf, sobald das Netz Erfolg hat. Der Sockel
    /// hält eine Untergrenze frei.
    ///
    /// **Null stellt das Whitepaper exakt wieder her.** Wer die
    /// Verdrängungsfreiheit aus Kap. 7.1 wörtlich will, setzt diesen
    /// Wert auf null; dann bleibt nur [`Parameter::TrainingsFreianteil`].
    TrainingsGrundrate,
    /// Der Zuschlag auf die **freie** Kapazität, in Basispunkten.
    ///
    /// Das ist γ_train aus Kap. 7.1, **aber nicht in der dort genannten
    /// Höhe**. Der Text nennt fünf bis zehn Prozent der freien
    /// Kapazität; hier stehen achtzig.
    ///
    /// ⚑ **Die Begründung dreht sich um** (2026-09-05). Kap. 7.1 fragt,
    /// wie wenig Training das Netz verträgt. Die andere Frage ist, was
    /// leerlaufende Miner sonst tun sollen, und die Antwort ist: nichts.
    /// Ein Netz ohne Nachfrage soll mit dem Grossteil seiner Pods
    /// trainieren.
    ///
    /// ⚑ **Warum nicht hundert Prozent der freien Kapazität.** Die
    /// Auslastung ist die der **Vorepoche**, gemessen über eine Stunde.
    /// Steigt die Nachfrage innerhalb der laufenden Epoche, können die
    /// Trainingspods sie nicht bedienen: Sie rechnen etwas anderes. Die
    /// fehlenden zwanzig Prozent sind **Luft für Nachfragewachstum**.
    ///
    /// **Wie viel Luft nötig ist, ist nicht gemessen** und hängt an der
    /// Schwankung der Nachfrage über eine Epoche. Deshalb ein Parameter.
    TrainingsFreianteil,
    /// Der Höchstsatz der **Trainingsabgabe** bei voller Auslastung, in
    /// Basispunkten der Prägung.
    ///
    /// ⚑ **Gerechnet und nicht gesetzt.** Sie folgt aus einer Bedingung:
    /// Am Auslastungsziel soll die Abgabe das Training genau tragen.
    /// Mit Shard-Anteil 76 Prozent, Trainingsanteil `0,02 + 0,8·(1−u)`
    /// und `u* = 0,8` ergibt das 1744 Basispunkte (bis 2026-12-05 bei 78 % 1790), siehe
    /// `myl_tokenomics::trainingsabgabe`.
    ///
    /// ⚑ **Die Abgabe ist kein Verlust für die Miner**, sondern eine
    /// Umschichtung zwischen zwei Arbeitsarten derselben Leute: Was bei
    /// hoher Auslastung abgeführt wird, kommt bei niedriger als
    /// Trainingsvergütung zurück.
    TrainingsAbgabeMax,
    /// Zähler der Arbeitsschwelle, als Bruchteil des Netzmedians.
    ///
    /// ⚑ **Ersetzt seit dem 2026-09-02 `Arbeitsbezug` und
    /// `Hoechstfaktor`.** Beide gehörten zu einer Formel, die Arbeit
    /// multiplikativ ins Stimmgewicht nahm; sie ist entfallen, weil ihr
    /// unterscheidender Bereich dreizehn Prozent breit war (Fund 135)
    /// und weil sie im Betrieb nie erreicht wurde (Fund 137). Seither
    /// gilt: Arbeit qualifiziert, Stake wiegt.
    ///
    /// **Der Bezug ist der Median des Netzes und keine feste Zahl.** Ein
    /// fester Bezug veraltet mit jeder Durchsatz-Optimierung, und genau
    /// das ist zweimal geschehen; ein relativer wandert mit.
    ///
    /// ⚑ **Der Startwert ist null**, und das ist der einzige, bei dem
    /// ein Netz ohne Arbeitshistorie anfangen kann. Wer ihn hebt, bevor
    /// bezeugte Arbeit die Validatoren erreicht, ändert nichts und hält
    /// es für eine Verschärfung.
    ArbeitsschwelleZaehler,
    /// Nenner der Arbeitsschwelle.
    ArbeitsschwelleNenner,
    /// Anteil der Gesamtstimmkraft, der sich beteiligen muss, damit
    /// eine Abstimmung überhaupt zählt (Promille).
    ///
    /// Ohne Quorum entscheidet, wer gerade wach ist. Mit einem zu hohen
    /// blockiert Abwesenheit jede Änderung; das ist die Abwägung, und
    /// die Zahl gehört deshalb hierher und nicht in den Quelltext.
    Abstimmungsquorum,
    /// Anteil der abgegebenen Ja- und Nein-Stimmen, der für einen
    /// Vorschlag stimmen muss (Promille).
    ///
    /// # ⚑ Dieser Parameter kann sich selbst ändern
    ///
    /// Er ist änderbar, und er entscheidet über Änderungen. Ohne
    /// Untergrenze könnte eine knappe Mehrheit ihn auf null setzen und
    /// danach alles beschließen, wofür sie sonst keine Mehrheit hätte,
    /// **einschließlich der Rücknahme jeder anderen Grenze**. Zwei
    /// Abstimmungen, und die Governance gehört einer Minderheit.
    ///
    /// [`crate::invarianten::Invariante::AbstimmungBleibtBindend`] hält
    /// ihn deshalb bei mindestens 500 Promille. Änderbar bleibt er,
    /// aber nicht unter die Hälfte: Eine Minderheit kann nie gewinnen.
    Abstimmungsmehrheit,
    /// Zahl der Epochen, die eine Abstimmung offen steht.
    Abstimmungsfenster,
    /// ⚑ **Welche Signaturverfahren gerade gelten** (0, 1 oder 2).
    ///
    /// Der Schalter für den Wechsel auf ein quantensicheres Verfahren.
    /// Drei Stufen und nicht zwei, weil ein Sprung von „nur klassisch"
    /// auf „nur quantensicher" jeden Validator ungültig machte, der
    /// seinen zweiten Schlüssel noch nicht veröffentlicht hat, und damit
    /// die Kette anhielte. Die Folge ist einbahnig: Ein Rückschritt
    /// öffnete das gebrochene Verfahren wieder, und genau dann, wenn
    /// jemand es gebrochen hat.
    ///
    /// **Änderbar, aber nur um einen Schritt nach vorn.** Die zweite
    /// Bedingung, dass alle Validatoren bereit sind, prüft der Konsens:
    /// Die Registry kennt Parameter, nicht Validatoren.
    Signaturstufe,
    /// ⚑ **Archivbudget je berechtigtem Miner, in Bytes** (2026-12-05,
    /// Konzept Archiv D). Die Kapazität des Archivs ist Berechtigte mal
    /// Budget; was der Löschcode darüber hinaus belegen würde, verfällt,
    /// die ältesten Abschnitte zuerst, und darunter dürfen auch Halter
    /// verdichten. Für immer bleiben Teilwurzeln und Historie.
    ///
    /// **Änderbar wie der Speichersatz:** Es hängt an Plattenpreisen. Ein
    /// höheres Budget verlängert den Horizont der Geschichte, ein
    /// niedrigeres lässt ältere Abschnitte früher verfallen; zurück kommen
    /// sie dann nur aus einem Vollarchiv.
    Archivbudget,
    /// ⚑ **Anteil der Gateways an der Prägung** (getrennte Kenntnis,
    /// 2026-12-05, Festlegung des Projektinhabers: Start mit 2 %, später
    /// nach gemessenen Kosten). Geht vom Teil der Shard-Miner ab und wird
    /// erst nach der Streitfrist nach endgültig bestätigtem Verbrauch
    /// verteilt. Ein höherer Satz verschiebt Prägung von denen, die
    /// rechnen, zu denen, die weiterreichen; am Selbsthandel ändert er
    /// nichts, weil beide zusammen bei 78 % bleiben.
    Gatewayanteil,
    /// Länge einer Epoche in Sekunden.
    ///
    /// **⚑ Fund 50: Dieser Parameter fehlte, und das war teuer.** Er
    /// steht in keinem Kapitel und in keiner Design-Entscheidung, wird
    /// aber überall gebraucht, sobald eine Frist oder eine Rate „je
    /// Epoche" gilt. Zwei Teile des Projekts haben ihn deshalb
    /// stillschweigend verschieden angenommen, siehe
    /// [`Parameter::Streitfrist`].
    ///
    /// Der Entwurf setzt **eine Stunde**, weil Anhang B.1 („Bei
    /// Stunden-Epochen: etwa ein Tag Einkommen als Pfand") und die
    /// Stimmgewichts-Kalibrierung vom 2026-08-23 („Faktor nach einer
    /// Stunden-Epoche") beide damit rechnen. Das ist die
    /// **verbreitetste** Annahme im Projekt, nicht eine getroffene
    /// Entscheidung; sie gehört bestätigt.
    Epochenlaenge,
    /// Hinterlegter Mindest-Stake je Kapazitätseinheit, in
    /// Kleinstbeträgen (Kap. 5.5).
    MindestStake,
    /// Recheneinheiten je Byte-Epoche: der Preis des Speicherns,
    /// ausgedrückt in Rechenarbeit (Punkt B4, entschieden 2026-09-02).
    ///
    /// ⚑ **Ein Verhältnis und kein fester Preis.** Der Credit-Preis für
    /// Rechenarbeit ist dynamisch; ein fester Speicherpreis daneben
    /// liefe ihm davon und wäre dann subventioniert, ohne dass jemand
    /// etwas entschieden hätte.
    ///
    /// ⚑ **Und ein Parameter und keine Konstante.** Er hängt an
    /// Hardwarepreisen, und die bewegen sich; eine Zahl, die sich als
    /// falsch herausstellt, muss korrigierbar sein. Herleitung und
    /// Anker in [`myl_tokenomics::speicherentgelt`].
    Speichersatz,
    /// Angenommener Betrugsgewinn `g` je Segment, in Kleinstbeträgen
    /// (Kap. 5.5). Geht mit `p` in `S_min = g/p²` ein.
    Betrugsgewinn,
    /// Kopfgeldanteil `b` am geschlachteten Betrag (Anhang B.3: 30 %).
    ///
    /// Der Rest bleibt unverteilt, ist also faktisch verbrannt. Ginge der
    /// volle Slash an den Checker, wäre eine erfolgreiche Anfechtung ein
    /// Geschäft, und ein Checker, der einen Miner zum Betrug verleiten
    /// kann, verdiente daran.
    Kopfgeldanteil,
    // 📌 Hier stand `Kostenanteil` (Realkostenanteil `c`, Anhang B.4). Seit
    // Fund 49 prüft die Self-Dealing-Grenze `s` gegen das untere Ende des
    // Bandes (`myl_tokenomics::sicherheit::KOSTENANTEIL_UNTEN_*`) und
    // nahm den Wert nicht mehr; er stand wirkungslos hier, das Muster von
    // A7, Fund 25 und Fund 44. `c` ist eine Beobachtung über die Welt und
    // keine Protokollgröße, und Kap. 10.3 zählt es nicht zu den
    // abstimmbaren. Am 2026-11-10 entfernt.

    // ---- Verfassungsrang, Kap. 10.3 wörtlich ----
    /// Es gibt keine andere Quelle von MYL als die Prägung gegen
    /// verifizierte Arbeit (Kap. 10.3, „Gesamtangebot"; zur Lesart siehe
    /// Fund 48 in der Modul-Dokumentation).
    GesamtangebotFestgelegtDurchBurnAndMint,
    /// Credits entstehen ausschließlich durch Verbrennen von MYL
    /// (Kap. 10.3, „Burn-and-Mint-Prinzip").
    BurnAndMintPrinzip,
    /// Die Runtime rechnet vollständig ganzzahlig (Kap. 10.3,
    /// „Determinismus-Pflicht der Runtime").
    DeterminismusPflicht,
}

impl Parameter {
    /// Alle Parameter, in fester Reihenfolge.
    ///
    /// **Ein neuer Parameter darf mitten hinein.** `Parameter` leitet
    /// `Ord` aus der Deklarationsreihenfolge ab, und die
    /// [`ParameterRegistry`] hält ihre Werte in einer `BTreeMap`; eine
    /// eingeschobene Variante verschiebt damit die Sortierung. Das ist
    /// hier folgenlos, und der Grund gehört aufgeschrieben, damit ihn
    /// niemand neu prüfen muss: Der Typ wird **nirgends serialisiert**
    /// (keine Borsh-, keine Serde-Ableitung), es gibt **keinen
    /// kanonischen Hash** über die Registry, und jede Prüfung läuft
    /// über diese Liste statt über die Kartenreihenfolge. Käme eines
    /// der drei hinzu, wäre das Einschieben eine Protokolländerung.
    pub fn alle() -> [Parameter; 36] {
        use Parameter::*;
        [
            Stichprobenrate,
            Subventionsrate,
            KernelWhitelist,
            Auslastungsziel,
            Streitfrist,
            PreisSensitivitaet,
            TrainingsverguetungsAnteil,
            PraegeObergrenze,
            EmaGlaettung,
            Redundanzfaktor,
            Shardzahl,
            Komiteegroesse,
            Abstimmungsquorum,
            Abstimmungsmehrheit,
            Abstimmungsfenster,
            Blockzeit,
            GeglaetteterBurn,
            PreisUntergrenze,
            TrainingsStichprobenrate,
            PodKapazitaet,
            TrainingsGrundrate,
            TrainingsFreianteil,
            TrainingsAbgabeMax,
            ArbeitsschwelleZaehler,
            ArbeitsschwelleNenner,
            Epochenlaenge,
            MindestStake,
            Speichersatz,
            Betrugsgewinn,
            Kopfgeldanteil,
            GesamtangebotFestgelegtDurchBurnAndMint,
            BurnAndMintPrinzip,
            DeterminismusPflicht,
            Signaturstufe,
            Archivbudget,
            Gatewayanteil,
        ]
    }

    /// Der Änderbarkeits-Rang.
    ///
    /// **Am Typ festgemacht, nicht am Datensatz.** Stünde der Rang als
    /// Feld in der Registry, ließe er sich mit einem Vorschlag ändern,
    /// der den Rang selbst zum Gegenstand hat — und damit wäre der
    /// Verfassungsrang eine Vereinbarung statt einer Schranke.
    pub fn rang(&self) -> Aenderbarkeit {
        use Parameter::*;
        match self {
            GesamtangebotFestgelegtDurchBurnAndMint
            | BurnAndMintPrinzip
            | DeterminismusPflicht => Aenderbarkeit::Verfassungsrang,
            _ => Aenderbarkeit::Aenderbar,
        }
    }

    /// Kurzname für Fehlermeldungen und Protokolle.
    pub fn name(&self) -> &'static str {
        use Parameter::*;
        match self {
            Stichprobenrate => "Stichprobenrate p",
            Subventionsrate => "Subventionsrate s",
            KernelWhitelist => "Kernel-Whitelist",
            Auslastungsziel => "Auslastungsziel u*",
            Streitfrist => "Streitfrist",
            PreisSensitivitaet => "Preis-Sensitivität kappa",
            TrainingsverguetungsAnteil => "Trainingsvergütungs-Anteil",
            PraegeObergrenze => "Präge-Obergrenze M_max",
            EmaGlaettung => "EMA-Glättung alpha",
            Redundanzfaktor => "Redundanzfaktor r",
            Shardzahl => "Shardzahl k",
            Komiteegroesse => "Komiteegröße",
            Abstimmungsquorum => "Abstimmungsquorum",
            Abstimmungsmehrheit => "Abstimmungsmehrheit",
            Abstimmungsfenster => "Abstimmungsfenster",
            Signaturstufe => "Signaturstufe",
            Archivbudget => "Archivbudget je Miner",
            Gatewayanteil => "Anteil der Gateways an der Prägung",
            Blockzeit => "Blockzeit",
            Epochenlaenge => "Epochenlänge",
            GeglaetteterBurn => "geglätteter Burn B_e",
            PreisUntergrenze => "Preis-Untergrenze",
            TrainingsStichprobenrate => "Trainings-Stichprobenrate",
            PodKapazitaet => "Pod-Kapazität je Epoche (vTFE)",
            TrainingsGrundrate => "Trainings-Grundrate (Basispunkte der Gesamtkapazität)",
            TrainingsFreianteil => "Trainings-Freianteil γ_train (Basispunkte der freien Kapazität)",
            TrainingsAbgabeMax => "Trainingsabgabe bei voller Auslastung (Basispunkte)",
            ArbeitsschwelleZaehler => "Arbeitsschwelle des Stimmgewichts, Zähler",
            ArbeitsschwelleNenner => "Arbeitsschwelle des Stimmgewichts, Nenner",
            MindestStake => "Mindest-Stake S",
            Speichersatz => "Speichersatz je Byte-Epoche",
            Betrugsgewinn => "Betrugsgewinn g",
            Kopfgeldanteil => "Kopfgeldanteil b",
            GesamtangebotFestgelegtDurchBurnAndMint => "Gesamtangebot (Burn-and-Mint)",
            BurnAndMintPrinzip => "Burn-and-Mint-Prinzip",
            DeterminismusPflicht => "Determinismus-Pflicht der Runtime",
        }
    }
}

/// Fehler beim Umgang mit der Registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryFehler {
    /// Der neue Wert hat eine andere Art als der bisherige.
    ///
    /// Ein Vorschlag, der aus einer Rate einen Schalter macht, ist kein
    /// Parametervorschlag, sondern eine Protokolländerung.
    ArtPasstNicht {
        parameter: Parameter,
        erwartet: &'static str,
        bekommen: &'static str,
    },
}

impl std::fmt::Display for RegistryFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ArtPasstNicht { parameter, erwartet, bekommen } => write!(
                f,
                "{}: erwartet {}, bekommen {}",
                parameter.name(),
                erwartet,
                bekommen
            ),
        }
    }
}

impl std::error::Error for RegistryFehler {}

/// Der Satz gültiger Parameterwerte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterRegistry {
    werte: BTreeMap<Parameter, Wert>,
}

impl ParameterRegistry {
    /// Die Vorgabewerte des Entwurfs.
    ///
    /// **Jeder Wert hier hat eine Fundstelle** im Whitepaper oder in einer
    /// datierten Design-Entscheidung; `tests/gleichstand.rs` prüft sie
    /// gegen die Konstanten der anderen Crates, damit die beiden Orte
    /// nicht auseinanderlaufen.
    pub fn vorgabe() -> Self {
        use Parameter::*;
        let mut werte = BTreeMap::new();
        // Kap. 5.5: p = 2 %.
        // ⚑ Kap. 5.5 nannte 2 %. Seit dem 2026-09-02 sind es **5 %**,
        // und die Zahl ist hergeleitet und nicht gesetzt.
        //
        // Mit der Entscheidung A1 entfallen die Kontrollsegmente; ihr
        // Anteil gamma geht in diese Rate. **Der naive Ansatz
        // `p + gamma - p*gamma = 3,96 %` ist zu klein**, denn die beiden
        // Stufen sind nicht symmetrisch: Ein Kontrollsegment wird gegen
        // eine hinterlegte Antwort geprueft, eine Stichprobe von einem
        // **Checker**, und der kann dem Angreifer gehoeren (Fund 138).
        //
        // Gleichwertig ist `gamma/(1-c) + p*(1-gamma)`. Fuer `c` nimmt
        // die Herleitung die byzantinische Schranke des Protokolls
        // selbst, also ein Drittel; jeder andere Wert waere frei
        // gewaehlt. Das ergibt 4,96 %, aufgerundet auf 5 %.
        //
        // Gerechnet und zugesichert in `security_sim.py`, Abschnitt 8.
        // ⚑ **Aus `myl_tokenomics` und nicht als Literal** (Fund 171).
        // Die Zahl stand hier, in `Kette::STICHPROBE_BP` und ein
        // drittes Mal als Literal in der Vorgabe von `MindestStake`;
        // die Kette lief mit 2 %, die Registry mit 5 %.
        werte.insert(
            Stichprobenrate,
            Wert::Bruch {
                zaehler: myl_tokenomics::STICHPROBE_ZAEHLER,
                nenner: myl_tokenomics::STICHPROBE_NENNER,
            },
        );
        // Die Rate zum Start des Anlaufplans (`myl_tokenomics::ANLAUFPLAN`);
        // ein Test im Knoten hält beide zusammen.
        werte.insert(Subventionsrate, Wert::Bruch { zaehler: 1, nenner: 1 });
        // Leer bis zum Genesis-Manifest (GOVERNANCE 3.4).
        werte.insert(KernelWhitelist, Wert::Hashmenge(BTreeSet::new()));
        // Kap. 5.4: Auslastungsziel 0,8. 📌 Bis zum 2026-11-10 stand hier
        // 0,7 mit derselben Quellenangabe (Fund 668); das Papier und die
        // Preisbildung im Knoten (`CREDIT_PREIS_ZIEL`) sagen 0,8.
        werte.insert(Auslastungsziel, Wert::Bruch { zaehler: 8, nenner: 10 });
        // Design-Entscheidung 2026-08-13: 7 Tage.
        werte.insert(Streitfrist, Wert::Ganzzahl(7 * 24 * 60 * 60));
        // Kap. 5.4: kappa = 0,1.
        werte.insert(PreisSensitivitaet, Wert::Bruch { zaehler: 1, nenner: 10 });
        // Kap. 5.6: höchstens 70 % (myl-tokenomics: TRAINING_CAP_BPS).
        werte.insert(TrainingsverguetungsAnteil, Wert::Bruch { zaehler: 7_000, nenner: 10_000 });
        // Anhang B.8.3: ohne bindenden Deckel im Entwurf.
        werte.insert(PraegeObergrenze, Wert::Ganzzahl(u64::MAX));
        // myl-tokenomics: EMA_ALPHA_NUM/DEN = 2/31 (30-Epochen-Fenster).
        werte.insert(EmaGlaettung, Wert::Bruch { zaehler: 2, nenner: 31 });
        // Kap. 4.4: r = 2.
        werte.insert(Redundanzfaktor, Wert::Ganzzahl(2));
        // Kap. 4.1: k = 8.
        werte.insert(Shardzahl, Wert::Ganzzahl(8));
        // Design-Entscheidung 2026-08-13: 21 Validatoren.
        werte.insert(Komiteegroesse, Wert::Ganzzahl(21));
        // ⚑ Entwurfswerte, keine getroffene Entscheidung: Kap. 10.2
        // legt das Stimmgewicht fest, aber nicht das Verfahren
        // (Design-Entscheidung 1, offen). Die Invariante hält die
        // strukturelle Grenze, diese drei Zahlen sind Politik.
        werte.insert(Abstimmungsquorum, Wert::Ganzzahl(crate::abstimmung::QUORUM_VORGABE));
        werte.insert(
            Abstimmungsmehrheit,
            Wert::Ganzzahl(crate::abstimmung::MEHRHEIT_VORGABE),
        );
        werte.insert(
            Abstimmungsfenster,
            Wert::Ganzzahl(crate::abstimmung::FENSTER_VORGABE),
        );
        // ⚑ **`Beide` ab Genesis** (2026-12-04): Prüfpunktstimmen,
        // Erzeugerunterschriften, Transaktionen und Ankündigungen tragen BLS
        // **und** ML-DSA-87, beide Pflicht. Bis dahin stand hier „nur
        // klassisch“, weil es kein zweites Verfahren gab. Der einzige
        // erlaubte Schritt ist jetzt der nach `NurQuantensicher`.
        werte.insert(
            Signaturstufe,
            Wert::Ganzzahl(myl_types::pq::Signaturstufe::Beide.zahl()),
        );
        // Konzept Archiv D, 2026-12-05: 20 GiB je Berechtigtem; ein Test
        // hält es gegen `myl_ledger::archiv::ARCHIV_BUDGET_BYTES`.
        werte.insert(Archivbudget, Wert::Ganzzahl(ARCHIVBUDGET_VORGABE));
        // Getrennte Kenntnis, 2026-12-05: 2 % (gegen
        // `myl_tokenomics::distribute::SHARE_GATEWAYS_BPS` geprüft).
        werte.insert(
            Gatewayanteil,
            Wert::Bruch { zaehler: myl_tokenomics::distribute::SHARE_GATEWAYS_BPS, nenner: 10_000 },
        );
        // Design-Entscheidung 2026-08-13: 2 s.
        werte.insert(Blockzeit, Wert::Ganzzahl(6_000));
        // Anhang B.1 und die Stimmgewichts-Kalibrierung: eine Stunde.
        werte.insert(Epochenlaenge, Wert::Ganzzahl(60 * 60));
        // Startzustand: noch kein Burn beobachtet.
        werte.insert(GeglaetteterBurn, Wert::Ganzzahl(0));
        // Ein Kleinstbetrag: praktisch null, strukturell nicht null.
        werte.insert(PreisUntergrenze, Wert::Ganzzahl(1));
        // Kap. 5.5: erhöhte Rate für Trainingssegmente; Entwurf 10 %.
        werte.insert(TrainingsStichprobenrate, Wert::Bruch { zaehler: 10, nenner: 100 });
        // ⚑ **Startwert mit Herkunft, keine geratene Zahl.** Der
        // Gesamtlauf vom 2026-09-05 bucht für acht Token über vierzehn
        // Segmente 13 999 998 vTFE ab, also rund 1,0 Mio. je Segment.
        // Ein Pod, der eine Epoche (3600 s) mit einem Segment je Sekunde
        // fährt, liefert damit rund 3,6 Mrd. vTFE.
        //
        // **Die Zahl ist eine Grössenordnung und kein Messwert**, denn
        // die Segmente je Sekunde sind nicht gemessen. Sie steht als
        // Parameter genau deshalb hier: Wer misst, hebt sie an, ohne das
        // Protokoll anzufassen.
        werte.insert(PodKapazitaet, Wert::Ganzzahl(3_600_000_000));
        // Kap. 7.1: der Sockel. 200 Basispunkte sind zwei Prozent der
        // Gesamtkapazität. Null stellt das Whitepaper wörtlich her.
        werte.insert(TrainingsGrundrate, Wert::Ganzzahl(200));
        // ⚑ **8000 und nicht die 1000 aus Kap. 7.1** (2026-09-05). Der
        // Text nennt „fünf bis zehn Prozent der freien Kapazität", und
        // das ist falsch herum gedacht: Ein Netz ohne Nachfrage hat
        // nichts anderes zu tun, als zu trainieren.
        //
        // **Warum nicht 10000:** Die Auslastung ist die der Vorepoche.
        // Steigt die Nachfrage innerhalb der laufenden Epoche, können
        // die Trainingspods sie nicht bedienen. Die fehlenden zwanzig
        // Prozent der freien Kapazität sind Luft, kein Rundungsrest.
        werte.insert(TrainingsFreianteil, Wert::Ganzzahl(8_000));
        // ⚑ **Aus der Bilanzbedingung gerechnet** (2026-09-06): Am
        // Auslastungsziel u* = 0,8 trägt die Abgabe das Training genau.
        werte.insert(TrainingsAbgabeMax, Wert::Ganzzahl(1_744));
        // myl-consensus: Arbeitsschwelle als Bruchteil des Netzmedians,
        // Startwert null (Entscheidung 2026-09-02).
        werte.insert(
            ArbeitsschwelleZaehler,
            Wert::Ganzzahl(myl_consensus::voting_weight::ARBEITSSCHWELLE_ZAEHLER_VORGABE),
        );
        werte.insert(
            ArbeitsschwelleNenner,
            Wert::Ganzzahl(myl_consensus::voting_weight::ARBEITSSCHWELLE_NENNER_VORGABE),
        );
        // Anhang B.1: g = 0,5 MYL.
        let g = myl_tokenomics::UNITS_PER_MYL / 2;
        werte.insert(Betrugsgewinn, Wert::Ganzzahl(g));
        // ⚑ **Gerechnet, nicht geschrieben** (Fund 146, 2026-09-02).
        //
        // Hier stand `1_250 * UNITS_PER_MYL`, und das war `g/p²` bei
        // `p = 2 %`. Am selben Tag stieg `p` auf 5 %, und damit fiel
        // `S_min` auf **200 MYL**. Die Zahl blieb stehen.
        //
        // ⚑ **Die Invariante hat das nicht gemerkt, und zwar zu
        // Recht:** Sie prüft `S ≥ S_min`, und 1250 ist größer als 200.
        // **Eine Untergrenze fängt einen zu hohen Wert nicht**, und ein
        // zu hoher Mindest-Stake ist kein Sicherheitsproblem, sondern
        // eine Eintrittshürde, die niemand beschlossen hat.
        //
        // **Deshalb steht hier jetzt die Rechnung.** Wer `p` oder `g`
        // ändert, ändert die Vorgabe mit; eine abgeschriebene Zahl kann
        // das nicht. Governance darf weiterhin höher setzen, die
        // Invariante lässt das zu; sie darf nur nicht mehr **versehentlich**
        // höher stehen.
        //
        // ⚑ **Und `p` kommt aus derselben Quelle wie oben, nicht als
        // Literal** (Fund 171, 2026-09-04). Bis dahin stand hier
        // `s_min(g, 5, 100)`, und der Kommentar darüber versprach: „Wer
        // `p` oder `g` ändert, ändert die Vorgabe mit." **Für `g`
        // stimmte das, für `p` nicht**, denn `p` war abgeschrieben. Der
        // Fund, der eine kopierte Zahl beseitigen sollte, hat dabei eine
        // zweite eingeführt.
        //
        // `expect` bleibt zulässig: Zähler und Nenner sind Konstanten,
        // also kann die Rechnung nicht scheitern. Ein `unwrap_or` mit
        // erfundenem Ersatzwert wäre schlimmer, denn er stünde dann als
        // Mindest-Stake da.
        let s_min_vorgabe = myl_tokenomics::s_min(
            g,
            myl_tokenomics::STICHPROBE_ZAEHLER,
            myl_tokenomics::STICHPROBE_NENNER,
        )
        .expect("die Stichprobenrate ist eine Konstante und g > 0");
        werte.insert(MindestStake, Wert::Ganzzahl(s_min_vorgabe));
        // Punkt B4, entschieden 2026-09-02: 9 000 Recheneinheiten je
        // Byte-Epoche, also 1,49 je TB-Monat und damit die Ankerrate
        // eines vergleichbaren Netzes. Herleitung und Anker stehen in
        // `myl_tokenomics::speicherentgelt`; hier steht nur der Verweis,
        // damit es die Zahl nicht zweimal gibt.
        werte.insert(
            Speichersatz,
            Wert::Ganzzahl(myl_tokenomics::SPEICHERSATZ_VORGABE),
        );
        // Anhang B.3: b = 30 % des geschlachteten Betrags.
        werte.insert(
            Kopfgeldanteil,
            Wert::Bruch {
                zaehler: myl_tokenomics::slashing::KOPFGELD_ZAEHLER,
                nenner: myl_tokenomics::slashing::KOPFGELD_NENNER,
            },
        );
        // Kap. 10.3, Verfassungsrang.
        werte.insert(GesamtangebotFestgelegtDurchBurnAndMint, Wert::Schalter(true));
        werte.insert(BurnAndMintPrinzip, Wert::Schalter(true));
        werte.insert(DeterminismusPflicht, Wert::Schalter(true));
        Self { werte }
    }

    /// Der Wert eines Parameters.
    ///
    /// Kann nicht fehlen: [`Self::vorgabe`] setzt jeden Parameter, und
    /// [`Self::mit`] ändert nur bestehende. Der Test
    /// `jeder_parameter_hat_einen_wert` hält das fest.
    pub fn wert(&self, p: Parameter) -> &Wert {
        self.werte
            .get(&p)
            .expect("die Registry trägt jeden Parameter; siehe vorgabe()")
    }

    /// Eine Kopie mit einem geänderten Wert.
    ///
    /// Prüft **nur die Art**, nicht den Rang und nicht die Invarianten:
    /// Das tut [`crate::pruefe_vorschlag`]. Diese Trennung erlaubt es,
    /// einen Vorschlag probeweise anzuwenden und den **entstehenden
    /// Zustand** zu prüfen, statt den Parameter für sich allein zu
    /// beurteilen. Invarianten wie `s < c/(1−c)` verbinden zwei
    /// Parameter; wer nur den geänderten ansieht, kann sie nicht prüfen.
    pub fn mit(&self, p: Parameter, neu: Wert) -> Result<Self, RegistryFehler> {
        let bisher = self.wert(p);
        if std::mem::discriminant(bisher) != std::mem::discriminant(&neu) {
            return Err(RegistryFehler::ArtPasstNicht {
                parameter: p,
                erwartet: bisher.art(),
                bekommen: neu.art(),
            });
        }
        let mut werte = self.werte.clone();
        werte.insert(p, neu);
        Ok(Self { werte })
    }
}

impl Default for ParameterRegistry {
    fn default() -> Self {
        Self::vorgabe()
    }
}
