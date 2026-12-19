//! Der Lauf: die Teile, von Anfang bis Ende (AGENT_LAYER Phase 5).
//!
//! # ⚑ Was hier zum ersten Mal zusammenkommt
//!
//! Bis zum 2026-09-05 gab es die Teile und keinen Lauf: Die
//! [`crate::Erlaubnis`] erlaubte, die
//! [`crate::werkzeug::argumente_pruefen`] prüfte die Form,
//! [`crate::ausfuehrung::Werkzeugkasten`] konnte ausführen, und
//! **nichts rief sie in einer Reihenfolge**. Ein Harness aus Teilen, die
//! nie zusammen gelaufen sind, ist genau die Lage, aus der die Funde 173
//! bis 175 entstanden sind.
//!
//! # Die Reihenfolge, und jede Stufe hat ihren Grund
//!
//! ```text
//! 1. Schrittzahl        Sitzungskontrakt: max_schritte
//! 2. Modell fragen      die Tuer
//! 3. Vorschlaege lesen  aus der ANTWORT, aus nichts sonst
//! 4. Erlaubnis          steht der Name in der Positivliste?
//! 5. Argumentform       passt es zum erklaerten Schema?
//! 6. Betriebsart        darf ein Schritt dieser Stufe laufen?
//! 7. Ausfuehren         und erst jetzt
//! 8. In den Strom       samt allem, was abgelehnt wurde
//! ```
//!
//! ⚑ **Die Betriebsart steht auf Stufe 6 und nicht auf Stufe 2.** Der
//! Modellaufruf selbst benutzt kein Werkzeug; seine Stufe ist erst
//! bestimmt, wenn feststeht, **welches** Werkzeug laufen soll. Sie davor
//! zu prüfen hiesse, sie zu erraten.
//!
//! ⚑ **Und sie steht vor Stufe 7 und nicht danach.** Ein Segment, das
//! niemand nachrechnen kann, hinterher auszuweisen, ist zu spät.
//!
//! # ⚑ Was der Lauf nicht tut
//!
//! **Er filtert nichts.** Kein Schritt sieht sich an, ob ein Text
//! verdächtig aussieht. Jede Ablehnung folgt aus einer Liste oder einer
//! erklärten Form, und jede steht im Strom.

use myl_agent::registratur::{Benutzt, Registratur, Segmentstufe};
use myl_types::hash::Hash;

use crate::ausfuehrung::Werkzeugkasten;
use crate::betrieb::Betriebsart;
use crate::strom::{Entscheidung, Sitzungsstrom};
use crate::tuerklient::{Modellweg, Nachricht, Tuerfehler};
use crate::vollmacht_grenzen::{Grenzfehler, Sitzungsgrenzen};
use crate::werkzeug::{
    angebot_mit_regel, argumente_pruefen, huelle_aufloesen, vorschlaege, Erlaubnis, Werkzeugergebnis,
};

/// Ab wie vielen verbleibenden Schritten die Schleife daran erinnert.
pub const BUDGETHINWEIS_AB: u32 = 3;

/// **Der Satz, den die Schleife bei knappem Schrittbudget anhaengt.**
pub fn budgethinweis(bleiben: u32, form: crate::werkzeug::Ansageform) -> String {
    match (form, bleiben) {
        (crate::werkzeug::Ansageform::Deutsch, 0) => "\n[Schleife: Das war der letzte Schritt dieser Runde. \
            Antworte jetzt mit dem, was du hast.]"
            .into(),
        (crate::werkzeug::Ansageform::Deutsch, k) => format!(
            "\n[Schleife: Noch {k} Schritt(e) in dieser Runde. Sichere jetzt dein Ergebnis: \
             schreib die Datei, die das Ziel verlangt, oder halte fest, was die naechste Runde braucht.]"
        ),
        (_, 0) => "\n[Loop: That was the last step of this round. Answer now with what you have.]".into(),
        (_, k) => format!(
            "\n[Loop: {k} step(s) left in this round. Secure your result now: write the file the \
             goal asks for, or record what the next round needs.]"
        ),
    }
}

/// Was ein Lauf braucht.
pub struct Lauf<'a> {
    /// Woher die Modellantwort kommt: die Tuer eines Knotens oder ein
    /// Modell auf derselben Maschine.
    ///
    /// ⚑ **Seit dem 2026-09-08 ein Merkmal statt eines Klienten**, damit
    /// derselbe Agent mit und ohne Netz laeuft (CLIENT 0.2).
    pub klient: &'a dyn Modellweg,
    /// Eine Hausregel, die hinter der Werkzeugansage steht.
    ///
    /// ⚑ **`None` ist die Vorgabe und der Normalfall.** Sie ist
    /// gemessen worden und nicht geraten: Ohne sie ruft ein 0,6B in 27
    /// Laeufen kein einziges Werkzeug. ⛔️ **Im Netz muss sie fuer alle
    /// Knoten dieselbe sein**, sonst ruesten zwei Knoten am selben
    /// Auftrag verschieden.
    pub hausregel: Option<&'a str>,
    /// Welches Modell.
    pub modell: &'a str,
    /// Die Grenzen aus dem Sitzungskontrakt.
    pub grenzen: &'a Sitzungsgrenzen,
    /// Was der Nutzer zulässt.
    pub betriebsart: Betriebsart,
    /// Worauf die Werkzeuge zugreifen durften, fuer das Protokoll.
    ///
    /// ⚑ **`None` heisst: kein Dateizugriff**, nicht „unbekannt". Wer
    /// den Strom spaeter liest, soll den Unterschied sehen.
    pub einhaengung: Option<crate::strom::Einhaengungsmarke>,
    /// Die Werkzeuge samt Ausführung.
    pub kasten: &'a Werkzeugkasten,
    /// Wo die Manifeste stehen, für die Stufe je Schritt.
    pub registratur: &'a Registratur,
    /// Welche Manifestadresse zu welchem Werkzeugnamen gehört.
    ///
    /// ⚑ **Von aussen und nicht geraten.** Die Registratur kennt
    /// Adressen, das Modell kennt Namen, und die Zuordnung ist eine
    /// Angabe des Aufrufers. Wer sie hier erriete, könnte einem lokalen
    /// Werkzeug die Adresse eines verankerten zuordnen.
    pub adressen: &'a dyn Fn(&str) -> Option<myl_types::ids::MerkleRoot>,
    /// Der Anker der Kette.
    pub anker: Hash,
    /// Höchstzahl der Modellaufrufe, zusätzlich zur Schrittzahl.
    pub max_tokens: Option<u32>,
    /// In welcher Form die Werkzeuge angesagt werden.
    ///
    /// ⚑ **Die Vorgabe ist die amtliche Form**, also die des Modells
    /// selbst; siehe [`crate::werkzeug::Ansageform`] fuer die
    /// Herleitung und dafuer, warum die deutsche Fassung als Schalter
    /// stehen bleibt, bis die Agentenprobe gelaufen ist.
    pub ansageform: crate::werkzeug::Ansageform,
    /// **Wohin die Urfassung geht, bevor im Lauf verdichtet wird**: der
    /// Arbeitsordner und die Kennung dieses Laufs. `None`: kein Mitschnitt.
    ///
    /// 📌 **Fund 565 (2026-10-18):** Den Mitschnitt schrieb nur die
    /// Verdichtung des Gespraechs (`gespraech::verdichten_mit_mitschnitt`).
    /// Verdichtete ein Agentenlauf in sich, war die Urfassung weg, und
    /// `read_history` sagte trotzdem zu, sie „nach der Zusammenfassung“ zu
    /// lesen. Im Szenario „Nadel im Heuhaufen“ suchte der Agent richtig
    /// (`search_history` mit dem genauen Zeitstempel) und bekam „Nothing has
    /// been recorded in this folder yet“.
    pub mitschnitt: Option<(&'a std::path::Path, &'a str)>,
    /// Wer zusehen will, waehrend es geschieht.
    ///
    /// # ⚑ Warum das eine Meldung ist und keine Rueckfrage
    ///
    /// **Der Melder bekommt zu sehen und entscheidet nichts.** Er gibt
    /// nichts zurueck, und er wird an Stellen gerufen, an denen die
    /// Entscheidung schon gefallen ist. Ein Haken, der den Lauf
    /// beeinflussen koennte, waere eine zweite Quelle fuer Erlaubnisse
    /// neben [`Erlaubnis`] und [`Betriebsart`], und genau die darf es
    /// nicht geben: Diese Kiste traegt eine Vollmacht.
    ///
    /// 📌 **`None` heisst: niemand sieht zu**, und der Lauf ist dann
    /// Zeichen fuer Zeichen derselbe. `ein_melder_aendert_den_lauf_nicht`
    /// haelt das fest.
    pub melder: Option<&'a dyn Fn(Meldung<'_>)>,
}

/// Die Art einer Meldung fuer den Debug-Log.
fn meldungsart(m: &Meldung<'_>) -> &'static str {
    match m {
        Meldung::Schritt(_) => "Schritt",
        Meldung::Aufruf { .. } => "Werkzeugaufruf",
        Meldung::Ergebnis { .. } => "Werkzeugergebnis",
        Meldung::Abgelehnt { .. } => "Abgelehnt",
        Meldung::Verdichtet { .. } => "Verdichtet",
        Meldung::Ausgeblendet { .. } => "Ausgeblendet",
    }
}

/// Der volle Text einer Meldung fuer den Debug-Log.
fn meldungstext(m: &Meldung<'_>) -> String {
    match m {
        Meldung::Schritt(n) => format!("{n}"),
        Meldung::Aufruf { name, argumente } => format!("{name} {argumente}"),
        Meldung::Ergebnis { name, text } => format!("{name}\n{text}"),
        Meldung::Abgelehnt { name, grund } => format!("{name}: {grund}"),
        Meldung::Verdichtet { vorher, nachher } => format!("{vorher} -> {nachher} Token"),
        Meldung::Ausgeblendet { ergebnisse, vorher, nachher } => {
            format!("{ergebnisse} Werkzeugausgaben, {vorher} -> {nachher} Token")
        }
    }
}

/// Alle Nachrichten eines Gespraechs fuer den Debug-Log, je mit Rolle.
pub fn nachrichten_text(nachrichten: &[Nachricht]) -> String {
    nachrichten.iter().map(|n| format!("--- {} ---\n{}", n.role, n.content)).collect::<Vec<_>>().join("\n")
}

/// Was waehrend eines Laufs geschieht, waehrend es geschieht.
///
/// ⚑ **Fuer eine Anzeige und nicht fuer ein Protokoll.** Das Protokoll
/// ist der Sitzungsstrom; er ist vollstaendig, kommt am Ende und ist
/// die Grundlage jeder Nachrechnung. Diese Meldungen sind der Blick
/// waehrenddessen, und deshalb tragen sie geliehene Zeichenketten:
/// Wer sie behalten will, kopiert sie selbst.
#[derive(Debug, Clone, Copy)]
pub enum Meldung<'a> {
    /// Das Modell wird zum `n`-ten Mal gefragt.
    Schritt(u32),
    /// Ein Werkzeug wird jetzt ausgefuehrt.
    Aufruf {
        name: &'a str,
        argumente: &'a serde_json::Value,
    },
    /// Was es zurueckgab.
    Ergebnis { name: &'a str, text: &'a str },
    /// Ein Vorschlag wurde abgewiesen, mit dem Grund.
    ///
    /// ⚑ **Gehoert in die Anzeige.** Ein Agent, dessen Werkzeug
    /// abgelehnt wurde, sieht fuer den Nutzer aus wie einer, der nichts
    /// tut; der Grund steht sonst nur im Strom.
    Abgelehnt { name: &'a str, grund: &'a str },
    /// **Der Verlauf passte nicht mehr in den Kontext und wurde
    /// verdichtet**, mit den belegten Token davor und danach.
    ///
    /// ⚑ **Gehoert in die Anzeige**, denn der Agent weiss danach weniger
    /// woertlich als davor, und das soll niemand erst an einer Antwort
    /// merken.
    Verdichtet { vorher: usize, nachher: usize },
    /// **Alte Werkzeugausgaben wurden ausgeblendet**, statt den Verlauf
    /// zusammenzufassen: wie viele, und die belegten Token davor und danach.
    ///
    /// ⚑ **Gehoert in die Anzeige** wie [`Meldung::Verdichtet`]: Das Modell
    /// sieht danach weniger woertlich, wenn auch nur die alten Ausgaben.
    Ausgeblendet { ergebnisse: usize, vorher: usize, nachher: usize },
}

/// **Wie viele Runden hintereinander nichts laufen darf, bevor der Lauf
/// endet.**
///
/// ⚑ **Zwei, und das ist eine Abwaegung.** Bei null (dem Stand bis zum
/// 2026-09-23) kostet ein einzelner Tippfehler im Schema den ganzen
/// Lauf, auch wenn das Werkzeug genau gesagt hat, was fehlte. Ohne
/// Grenze liefe ein Modell, das immer wieder dasselbe Verbotene
/// vorschlaegt, bis die Schrittzahl aufgebraucht ist, und der Nutzer
/// bezahlte jede Runde.
///
/// ⚠️ **Gezaehlt wird hintereinander, nicht im ganzen Lauf.** Ein
/// ausgefuehrtes Werkzeug setzt den Zaehler zurueck, denn danach ist das
/// Modell nachweislich wieder auf Kurs.
pub const HOECHSTZAHL_BERICHTIGUNGEN: usize = 2;

/// **Wie viele Antworten hintereinander an der Tokengrenze abbrechen
/// dürfen**, bevor der Lauf endet; gezählt getrennt von den abgelehnten
/// Aufrufen ([`HOECHSTZAHL_BERICHTIGUNGEN`]).
///
/// 📌 **Fund 718 (Simulation vom 2026-11-20):** Bis dahin fielen beide in
/// einen Zähler. Das 35B hatte die Dienstreise gelöst (Hin- und Rückfahrt,
/// Preis), zwei Antworten endeten beim Überlegen an der Grenze von 512
/// Token, dann rief es `write_file` mit den Feldern einer Vorlage; das war
/// der dritte vergebliche Schritt, und der Lauf endete, bevor das Modell
/// die Berichtigung lesen konnte. Getrennt hat jede Art ihre eigene
/// Kostenschranke, und keine verbraucht die Gelegenheiten der anderen.
pub const HOECHSTZAHL_ABSCHNITTE: usize = 2;

/// **Wie oft eine Antwort weitergeschrieben wird**, die mitten in einem
/// Werkzeugaufruf an der Laenge endete (Fund 569).
///
/// ⚑ **Zweimal, also hoechstens die dreifache Antwortlaenge fuer einen
/// Aufruf.** Ein Aufruf, der auch dann nicht endet, ist keine lange Datei
/// mehr, sondern ein Modell, das nicht aufhoert; dann erfaehrt es das und
/// teilt die Arbeit auf.
pub const FORTSETZUNGEN_HOECHSTENS: usize = 2;

/// Steht am Ende des Textes ein `<tool_call>` ohne `</tool_call>`?
fn aufruf_offen(text: &str) -> bool {
    text.rfind("<tool_call>").is_some_and(|a| !text[a..].contains("</tool_call>"))
}

/// **Beim wievielten gleichen Schritt der Agent erfaehrt, dass er sich im
/// Kreis dreht.**
///
/// ⚑ **Die Loop-Erkennung** (Wunsch des Projektinhabers, 2026-10-17): Seit
/// die Schritte je Auftrag ohne Grenze sind, haelt nichts mehr einen Lauf an,
/// der dieselben Aufrufe mit denselben Ergebnissen wiederholt. **Gleich heisst
/// hier: dieselben Werkzeuge, dieselben Argumente und dieselben Ergebnisse.**
/// Liest der Agent eine Datei zweimal, weil er sie dazwischen geaendert hat,
/// ist das Ergebnis ein anderes, und es zaehlt nicht.
///
/// ⚠️ **Gezaehlt wird im ganzen Lauf und nicht hintereinander**, anders als
/// bei [`HOECHSTZAHL_BERICHTIGUNGEN`]. Ein Modell, das zwischen zwei
/// Aufrufen hin und her pendelt, wiederholt keinen davon unmittelbar und
/// dreht sich trotzdem im Kreis.
pub const KREIS_HINWEIS_AB: usize = 3;

/// **Beim wievielten gleichen Schritt der Lauf endet**, siehe
/// [`KREIS_HINWEIS_AB`]. Dazwischen liegt eine Gelegenheit, den Hinweis zu
/// lesen und anders vorzugehen.
pub const KREIS_ENDE_AB: usize = 5;

/// **Der Satz, den die Schleife anhaengt, wenn sich ein Schritt wiederholt.**
///
/// 📌 **Eine schaerfere letzte Warnung ist gemessen und verworfen.** Verlangt
/// ein Auftrag ausdruecklich mehr gleiche Schritte, als die Erkennung zulaesst,
/// endet der Lauf am echten Modell an derselben Stelle, ob der letzte Hinweis
/// das Ende ankuendigt oder nicht: Der Auftrag wiegt schwerer als ein Satz im
/// Werkzeugergebnis. Der Hinweis bleibt deshalb bei einem Wortlaut.
pub fn kreishinweis(wiederholt: usize, form: crate::werkzeug::Ansageform) -> String {
    match form {
        crate::werkzeug::Ansageform::Deutsch => format!(
            "\n[Schleife: Diesen Schritt hast du jetzt {wiederholt}-mal gemacht, mit denselben \
             Argumenten und demselben Ergebnis. Er bringt nichts Neues. Geh anders vor oder \
             antworte mit dem, was du hast.]"
        ),
        _ => format!(
            "\n[Loop: You have now taken this step {wiederholt} times, with the same arguments \
             and the same result. It brings nothing new. Take a different approach or answer \
             with what you have.]"
        ),
    }
}

/// **Der Fingerabdruck eines Schritts**: Werkzeuge, Argumente und Ergebnisse.
///
/// ⚑ **Kein kryptographischer Hash**, denn es geht um Wiederholung im eigenen
/// Lauf und nicht um einen Beleg; ein Zusammenstoss kostete hoechstens einen
/// Hinweis zu frueh.
fn fingerabdruck<'v>(
    aufrufe: impl Iterator<Item = &'v crate::werkzeug::Vorschlag>,
    ergebnisse: &[String],
) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in aufrufe {
        v.name.hash(&mut h);
        v.arguments.to_string().hash(&mut h);
    }
    ergebnisse.hash(&mut h);
    h.finish()
}

/// Warum ein Lauf endete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ende {
    /// Das Modell hat kein Werkzeug mehr vorgeschlagen.
    ///
    /// **Der normale Ausgang.**
    Fertig,
    /// **Das Modell hat mehrfach hintereinander einen Aufruf
    /// hinterlassen, der nicht laufen konnte.**
    ///
    /// ⛔️ **Eigener Ausgang und nicht [`Ende::Fertig`]** (Fund 444).
    /// Ein Lauf, der an einem Tippfehler im Schema stirbt, sah vorher
    /// genauso aus wie einer, der seine Arbeit getan hat. 📌 **Schweigen
    /// sieht aus wie Erfolg**, und genau daran ist am 2026-09-23 eine
    /// fertige Recherche verlorengegangen: Die richtige Antwort stand
    /// in den Argumenten des abgelehnten Aufrufs.
    Steckengeblieben {
        /// Wie viele Runden hintereinander nichts lief.
        versuche: usize,
    },
    /// **Der Agent hat sich im Kreis gedreht**: Derselbe Schritt kam
    /// [`KREIS_ENDE_AB`]-mal, siehe [`KREIS_HINWEIS_AB`].
    ///
    /// ⚑ **Eigener Ausgang, aus demselben Grund wie
    /// [`Ende::Steckengeblieben`]**: Ein Lauf, der sich verrennt, darf nicht
    /// aussehen wie einer, der fertig ist.
    Kreislauf {
        /// Wie oft derselbe Schritt kam.
        wiederholt: usize,
    },
    /// Der Sitzungskontrakt lässt keine weiteren Schritte zu.
    Grenze(Grenzfehler),
    /// Die Tür hat nicht geantwortet.
    Tuer(Tuerfehler),
}

impl std::fmt::Display for Ende {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fertig => f.write_str("fertig"),
            Self::Steckengeblieben { versuche } => write!(
                f,
                "steckengeblieben: {versuche} Aufrufe hintereinander konnten nicht laufen"
            ),
            Self::Kreislauf { wiederholt } => write!(
                f,
                "im Kreis: derselbe Schritt kam {wiederholt}-mal, mit denselben Ergebnissen"
            ),
            Self::Grenze(g) => write!(f, "Grenze erreicht: {g}"),
            Self::Tuer(t) => write!(f, "die Tuer: {t}"),
        }
    }
}

/// Das Ergebnis eines Laufs.
pub struct Ergebnis {
    /// Der Beleg.
    pub strom: Sitzungsstrom,
    /// Die Unterhaltung, wie sie am Ende dastand.
    pub nachrichten: Vec<Nachricht>,
    /// Warum es aufhörte.
    pub ende: Ende,
}

impl<'a> Lauf<'a> {
    /// Fährt den Lauf.
    ///
    /// ⚑ **Der Strom entsteht dabei und wird auch bei einem Abbruch
    /// zurückgegeben.** Ein Lauf, der an einer Grenze endet, ist genau
    /// der interessante Fall; ein Beleg, den es nur bei Erfolg gibt, ist
    /// keiner.
    pub fn fahren(&self, auftrag: &str) -> Ergebnis {
        self.fahren_mit_verlauf(auftrag, &[])
    }

    /// **Wie [`Lauf::fahren`], mit dem bisherigen Gespraech vor dem
    /// Auftrag.**
    ///
    /// # ⚑ Entscheidung C2, beantwortet am 2026-09-14
    ///
    /// Bis hierher stand jeder Auftrag fuer sich. Die Sorge dahinter: Ein
    /// Gespraech, das ueber Auftraege weiterlaeuft und den Schrittzaehler
    /// jedes Mal zuruecksetzt, macht aus der Obergrenze eine Empfehlung.
    ///
    /// **Das trifft nicht zu, solange jeder Auftrag ein eigener Lauf
    /// bleibt**, und genau so ist es gebaut: Schrittbudget und Belegkette
    /// beginnen hier neu, wie vorher. Die Obergrenze schuetzt vor einem
    /// Agenten, der **innerhalb** eines Auftrags nicht aufhoert; einen
    /// neuen Auftrag gibt nur der Mensch, und das ist eine neue Freigabe.
    /// Der Verlauf ist **Eingabe** dieses Laufs: Das Commitment des ersten
    /// Schritts ueber die Nachrichten an das Modell bindet ihn mit, wie jede
    /// andere Nachricht.
    ///
    /// ⚠️ **Systemnachrichten im Verlauf werden nicht uebernommen.** Die
    /// Werkzeugansage gehoert diesem Lauf und steht vorn; eine alte aus dem
    /// Verlauf versprache Werkzeuge, die es jetzt vielleicht nicht gibt.
    pub fn fahren_mit_verlauf(&self, auftrag: &str, verlauf: &[Nachricht]) -> Ergebnis {
        let mut strom = Sitzungsstrom::neu_mit_einhaengung(
            self.anker,
            self.betriebsart,
            self.einhaengung,
        );
        // 📌 **Fund 568 zurueckgenommen** (2026-10-22, AGENT_LAYER 5.27):
        //   Ohne die verankerten Werkzeuge in der Ansage bestand
        //   `x_werkzeug_bauen` in Phase 2 7 von 14 Mal, mit ihnen 13 von 14.
        //   Mit ihnen liest das Modell seine Ergebnisdatei zurueck und
        //   bessert sie nach; ohne sie in keinem Lauf. Angesagt wird wieder
        //   alles, was der Kasten anbietet.
        let erlaubnis = Erlaubnis::aus_angebot(self.kasten.angebote());
        let mut nachrichten =
            vec![angebot_mit_regel(self.kasten.angebote(), self.ansageform, self.hausregel)];
        nachrichten.extend(verlauf.iter().filter(|n| n.role != "system").cloned());
        // Wo der Auftrag steht; das Verdichten laesst ihn woertlich stehen.
        let mut auftrag_bei = nachrichten.len();
        nachrichten.push(Nachricht::nutzer(auftrag));
        let mut getan: u32 = 0;
        // ⚑ **Wie viele Runden hintereinander nichts lief.** Siehe
        //   [`HOECHSTZAHL_BERICHTIGUNGEN`] und Fund 444.
        let mut vergebliche: usize = 0;
        // ⚑ Wie viele Antworten hintereinander an der Tokengrenze endeten
        //   (Fund 718, [`HOECHSTZAHL_ABSCHNITTE`]).
        let mut abschnitte: usize = 0;
        // ⚑ **Wie oft jeder Schritt kam**, je Fingerabdruck. Siehe
        //   [`KREIS_HINWEIS_AB`].
        let mut gesehen: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();

        // ⚑ Der Melder wird ueber eine Hilfe gerufen und nicht an
        // jeder Stelle ausgepackt: Ein `if let Some(...)` je Meldung
        // waere fuenfmal dieselbe Zeile.
        let melden = |m: Meldung<'_>| {
            // ⚑ **Der Debug-Log sieht jede Meldung**, bevor sie weitergeht:
            //   Werkzeug samt Argumenten, sein volles Ergebnis, Ablehnungen,
            //   Verdichtungen. Ausgeschaltet kostet das eine Abfrage.
            crate::debuglog::eintrag_mit(meldungsart(&m), || meldungstext(&m));
            if let Some(f) = self.melder {
                f(m);
            }
        };
        crate::debuglog::eintrag_mit("Lauf beginnt", || nachrichten_text(&nachrichten));

        let ende = loop {
            // 1. Schrittzahl.
            if let Err(g) = self.grenzen.schritt_erlaubt(getan) {
                break Ende::Grenze(g);
            }
            melden(Meldung::Schritt(getan + 1));

            // 1b. Passt der naechste Schritt noch in den Kontext?
            //
            // ⚑ **Hier und nicht erst am Fehler der Tuer**: Eine Antwort,
            // die an der Kontextgrenze abbricht, ist ein halber
            // Werkzeugaufruf. Freigehalten wird deshalb die ganze
            // Antwortlaenge.
            if let Err(e) = self.platz_schaffen(&mut nachrichten, &mut auftrag_bei, &melden) {
                break Ende::Tuer(e);
            }

            // 2. Das Modell fragen.
            let antwort = match self
                .klient
                .chat(self.modell, &nachrichten, self.max_tokens)
                .and_then(|a| self.offenen_aufruf_weiterschreiben(&nachrichten, a))
            {
                Ok(a) => a,
                Err(e) => break Ende::Tuer(e),
            };
            getan += 1;
            crate::debuglog::eintrag_mit("Modellantwort", || {
                format!(
                    "Schritt {getan}, Abschluss {}, Token hinein {} heraus {}\n{}",
                    antwort.abschlussgrund.as_deref().unwrap_or("-"),
                    antwort.prompt_token,
                    antwort.antwort_token,
                    antwort.text
                )
            });
            let gefragt = nachrichten.clone();
            nachrichten.push(Nachricht::modell(antwort.text.clone()));

            // 3. Vorschlaege, aus der ANTWORT und aus nichts sonst.
            let roh = vorschlaege(&antwort.text);
            // ⛔️ **Fund 512: Eine Antwort, die an der Tokengrenze endet und
            //    keinen Vorschlag traegt, ist nicht das Ende der Arbeit.**
            //    Das 35B ueberlegte am 2026-09-30 so lange, dass die Antwort
            //    mitten im Denken abbrach; die Schleife meldete „fertig“, und
            //    keine Datei war geschrieben. ⚑ Das Modell erfaehrt es und
            //    darf es noch einmal versuchen; der Schritt zaehlt als
            //    vergeblich, damit eine Wiederholung ohne Ende an
            //    [`HOECHSTZAHL_BERICHTIGUNGEN`] haelt.
            let abgeschnitten_ohne_vorschlag =
                roh.is_empty() && antwort.abschlussgrund.as_deref() == Some("length");
            let mut entschieden = Vec::new();
            let mut ergebnisse: Vec<String> = Vec::new();
            let mut benutzt: Vec<myl_types::ids::MerkleRoot> = Vec::new();
            // ⛔️ **Ein unlesbarer Aufruf bekommt eine Antwort** (Fund
            //    444). Vorher stand hier `.flatten()`, und das warf
            //    jedes `Err` wortlos weg: Danach war kein Werkzeug
            //    gelaufen, der Schritt galt als fertig, und das Modell
            //    erfuhr nie, dass es einen Tippfehler gemacht hatte.
            //    ⚑ **Ein Fehler, den niemand meldet, wird nicht
            //    berichtigt**, und derselbe gilt fuer jedes weitere
            //    Modell an derselben Stelle.
            let mut lesbare = Vec::new();
            let mut unlesbar = 0usize;
            if abgeschnitten_ohne_vorschlag {
                unlesbar += 1;
                let text = "deine Antwort endete an der Tokengrenze, bevor ein Werkzeugaufruf oder eine \
                            Antwort kam, vermutlich noch beim Ueberlegen. Ueberlege kuerzer und handle \
                            jetzt: rufe das naechste Werkzeug auf oder antworte."
                    .to_string();
                melden(Meldung::Abgelehnt { name: "(abgeschnitten)", grund: &text });
                nachrichten.push(Werkzeugergebnis::nachricht("(abgeschnitten)", &text));
                ergebnisse.push(text);
            }
            for r in roh {
                match r {
                    Ok(v) => lesbare.push(v),
                    Err(u) => {
                        unlesbar += 1;
                        // 📌 **Die Meldung sagt den wirklichen Grund** (2026-09-29).
                        //    Bis hierher hiess es immer „vermutlich an der
                        //    Tokengrenze abgeschnitten". Das 27B schrieb einen
                        //    vollstaendigen Aufruf mit falscher Form, glaubte der
                        //    Meldung, kuerzte seine Suchfrage viermal und
                        //    wiederholte denselben Formfehler bis zum Abbruch.
                        // 📌 **Fund 569: Ohne `</tool_call>` heisst nicht
                        //    abgeschnitten.** Endete die Antwort von selbst,
                        //    fehlte nur die Endmarke, und „fass dich kuerzer“
                        //    war der falsche Rat. An der Grenze endet ein
                        //    Aufruf hier erst nach dem Weiterschreiben.
                        let an_der_grenze = antwort.abschlussgrund.as_deref() == Some("length");
                        let text = if u.abgeschnitten && an_der_grenze {
                            format!(
                                "dieser Aufruf endet ohne </tool_call>: Er war auch nach {FORTSETZUNGEN_HOECHSTENS} \
                                 Fortsetzungen nicht zu Ende. Er fing so an: {} Teil den Inhalt auf: \
                                 schreib zuerst einen Teil der Datei mit {} \
                                 und ergaenze den Rest mit {}.",
                                u.roh,
                                crate::werkzeuge::Dateiwerkzeug::Schreiben.name(self.ansageform),
                                crate::werkzeuge::Dateiwerkzeug::Aendern.name(self.ansageform),
                            )
                        } else if u.abgeschnitten {
                            format!(
                                "dieser Aufruf endet ohne </tool_call>; deine Antwort hoerte vor der \
                                 Endmarke auf. Er fing so an: {} Ruf erneut auf und schliess den \
                                 Aufruf mit </tool_call>.",
                                u.roh
                            )
                        } else {
                            format!(
                                "dieser Aufruf hat nicht die verlangte Form. Er lautete: {} \
                                 Richtig ist genau: <tool_call>{{\"name\": \"<Werkzeug>\", \
                                 \"arguments\": {{...}}}}</tool_call>, mit dem Werkzeugnamen im \
                                 Feld \"name\" und gueltigem JSON.",
                                u.roh
                            )
                        };
                        melden(Meldung::Abgelehnt { name: "(unlesbar)", grund: &text });
                        nachrichten.push(Werkzeugergebnis::nachricht("(unlesbar)", &text));
                        ergebnisse.push(text);
                    }
                }
            }

            for v in lesbare {
                // 4. Erlaubnis.
                if let Err(a) = erlaubnis.pruefen(&v) {
                    let text = a.to_string();
                    melden(Meldung::Abgelehnt { name: &v.name, grund: &text });
                    entschieden.push((v.clone(), Entscheidung::Abgelehnt(a)));
                    nachrichten.push(Werkzeugergebnis::nachricht(&v.name, &text));
                    ergebnisse.push(text);
                    continue;
                }
                // 5. Die Form der Argumente.
                let angebot = self.kasten.angebot(&v.name).expect("erlaubt heisst angeboten");
                // ⚑ Eine eindeutige Huelle wird aufgeloest, sonst nichts
                //   (`huelle_aufloesen`).
                let v = huelle_aufloesen(angebot, &v).unwrap_or(v);
                // ⚑ Text nach dem Typ des Schemas gelesen (`nach_schema_lesen`,
                //   die XML-Form schreibt jeden Wert als Text).
                let v = crate::werkzeug::nach_schema_lesen(angebot, &v).unwrap_or(v);
                if let Err(f) = argumente_pruefen(angebot, &v) {
                    let mut text = f.to_string();
                    // Fund 718: das Werkzeug nennen, zu dem das Feld gehört.
                    if let crate::werkzeug::Argumentfehler::FeldUnbekannt { name, .. } = &f {
                        let andere = crate::werkzeug::wer_das_feld_kennt(name, self.kasten.angebote(), &v.name);
                        if !andere.is_empty() {
                            text.push_str(&format!(
                                ". `{name}` gehoert zu {}; das ist ein eigener Aufruf",
                                andere.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
                            ));
                        }
                    }
                    melden(Meldung::Abgelehnt { name: &v.name, grund: &text });
                    entschieden.push((
                        v.clone(),
                        Entscheidung::Abgelehnt(crate::werkzeug::Abgelehnt {
                            name: v.name.clone(),
                            erlaubt: vec![format!("Form: {text}")],
                        }),
                    ));
                    nachrichten.push(Werkzeugergebnis::nachricht(&v.name, &text));
                    ergebnisse.push(text);
                    continue;
                }
                // 6. Die Betriebsart, VOR der Ausfuehrung.
                let adresse = (self.adressen)(&v.name);
                let stufe = match adresse {
                    Some(a) => self
                        .registratur
                        .stufe(&Benutzt { skills: Vec::new(), werkzeuge: vec![a] }),
                    // ⚑ Ohne Adresse ist die Herkunft unbekannt, und
                    // `Unbekannt` sperrt in JEDER Betriebsart.
                    None => Segmentstufe::Unbekannt { welche: Vec::new() },
                };
                if let Err(g) = self.betriebsart.pruefen(&stufe) {
                    let text = g.to_string();
                    melden(Meldung::Abgelehnt { name: &v.name, grund: &text });
                    entschieden.push((
                        v.clone(),
                        Entscheidung::Abgelehnt(crate::werkzeug::Abgelehnt {
                            name: v.name.clone(),
                            erlaubt: vec![format!("Betriebsart: {text}")],
                        }),
                    ));
                    nachrichten.push(Werkzeugergebnis::nachricht(&v.name, &text));
                    ergebnisse.push(text);
                    continue;
                }
                if let Some(a) = adresse {
                    benutzt.push(a);
                }

                // 7. Und erst jetzt ausfuehren.
                //
                // ⚑ **Gemeldet wird davor und danach**, und beides ist
                // noetig: Ein Werkzeug, das eine Datei durchsucht,
                // laeuft merklich lange, und wer nur das Ergebnis
                // meldet, zeigt in dieser Zeit ein Fenster, das
                // stillsteht.
                melden(Meldung::Aufruf { name: &v.name, argumente: &v.arguments });
                let text = match self.kasten.ausfuehren_ungeprueft(&v.name, &v.arguments) {
                    Some(Ok(t)) => t,
                    Some(Err(e)) => e.grund,
                    None => "das Werkzeug hat keine Ausfuehrung".to_string(),
                };
                melden(Meldung::Ergebnis { name: &v.name, text: &text });
                entschieden.push((v.clone(), Entscheidung::Erlaubt));
                nachrichten.push(ohne_doppel(&nachrichten, &v.name, &text));
                ergebnisse.push(text);
            }

            // 7b. ⚑ **Der Budgethinweis** (2026-09-29): Bleiben nach diesem
            //     Schritt hoechstens `BUDGETHINWEIS_AB` Schritte, steht das
            //     am letzten Werkzeugergebnis.
            //     📌 Im Loop-Szenario recherchierte das 27B in Runde 1 alles
            //     richtig, dann war das Schrittbudget der Runde verbraucht,
            //     bevor es den Bericht schrieb. Die naechste Runde kannte nur
            //     die Notizen, recherchierte von vorn und endete wieder vor dem
            //     Schreiben; viermal hintereinander dieselbe Runde. Wer weiss,
            //     dass die Runde gleich endet, sichert sein Ergebnis.
            let bleiben = self.grenzen.kontrakt().max_schritte.saturating_sub(getan);
            if bleiben <= BUDGETHINWEIS_AB {
                if let Some(letzte) = nachrichten.last_mut().filter(|n| n.role == "tool") {
                    letzte.content.push_str(&budgethinweis(bleiben, self.ansageform));
                }
            }

            // 7c. ⚑ **Die Loop-Erkennung**, siehe [`KREIS_HINWEIS_AB`].
            //     Gezaehlt wird nur ein Schritt, in dem etwas lief; einer, in
            //     dem nichts lief, zaehlt schon [`HOECHSTZAHL_BERICHTIGUNGEN`].
            let mut wiederholt = 0usize;
            if entschieden.iter().any(|(_, e)| e.erlaubt()) {
                let abdruck = fingerabdruck(entschieden.iter().map(|(v, _)| v), &ergebnisse);
                let zahl = gesehen.entry(abdruck).or_insert(0);
                *zahl += 1;
                wiederholt = *zahl;
                if (KREIS_HINWEIS_AB..KREIS_ENDE_AB).contains(&wiederholt) {
                    crate::debuglog::eintrag("Loop-Erkennung", &format!("Schritt {wiederholt}-mal gleich"));
                    if let Some(letzte) = nachrichten.last_mut().filter(|n| n.role == "tool") {
                        letzte.content.push_str(&kreishinweis(wiederholt, self.ansageform));
                    }
                }
            }

            // 8. In den Strom, samt allem, was abgelehnt wurde.
            let stufe = self
                .registratur
                .stufe(&Benutzt { skills: Vec::new(), werkzeuge: benutzt });
            // ⚑ **Drei Faelle, und sie waren bisher einer.**
            //   1. Kein Vorschlag im Schritt: Das Modell ist durch.
            //   2. Etwas lief: weiter, wie immer.
            //   3. Vorgeschlagen, aber nichts lief: Das ist ein Fehler
            //      und kein Ende. Siehe [`HOECHSTZAHL_BERICHTIGUNGEN`].
            let versucht = !entschieden.is_empty() || unlesbar > 0;
            let lief_etwas = entschieden.iter().any(|(_, e)| e.erlaubt());
            strom.anhaengen(Sitzungsstrom::schritt_aus(
                &gefragt,
                &antwort,
                entschieden,
                &ergebnisse,
                stufe,
            ));

            // ⚑ **Zwischenrufe des Menschen** (Wunsch des Projektinhabers,
            //   2026-10-12): Was er waehrend der Arbeit getippt hat, steht
            //   nach diesem Schritt als seine Nachricht da. Hat das Modell
            //   gerade abgeschlossen, bekommt es sie trotzdem und arbeitet
            //   weiter; das Schrittbudget gilt wie fuer jeden Schritt.
            let zurufe = crate::zwischenruf::fuer_die_schleife();
            let zugerufen = !zurufe.is_empty();
            // ⚑ **Ein Zwischenruf ist neue Lage**: Was vorher im Kreis lief,
            //   darf danach noch einmal laufen.
            if zugerufen {
                gesehen.clear();
                wiederholt = 0;
            }
            for z in zurufe {
                crate::debuglog::eintrag("Zwischenruf an das Modell", &z);
                nachrichten.push(Nachricht::nutzer(crate::zwischenruf::nachricht(&z)));
            }

            // ⚑ **Fertig heisst: das Modell hat nichts mehr
            // vorgeschlagen.** Das ist der normale Ausgang.
            if !versucht {
                if zugerufen {
                    continue;
                }
                break Ende::Fertig;
            }
            if wiederholt >= KREIS_ENDE_AB {
                break Ende::Kreislauf { wiederholt };
            }
            if lief_etwas {
                // ⚑ **Zurueck auf null.** Das Modell ist nachweislich
                //   wieder auf Kurs; ein spaeterer Patzer faengt von
                //   vorn an.
                vergebliche = 0;
                abschnitte = 0;
            } else if abgeschnitten_ohne_vorschlag {
                // Fund 718: eine eigene Schranke für Abschnitte.
                abschnitte += 1;
                if abschnitte > HOECHSTZAHL_ABSCHNITTE {
                    break Ende::Steckengeblieben { versuche: abschnitte };
                }
            } else {
                vergebliche += 1;
                // ⛔️ **Die Kostenschranke bleibt.** Ein Modell, das
                //    immer wieder dasselbe Verbotene vorschlaegt, liefe
                //    sonst bis zur Schrittgrenze, und der Nutzer
                //    bezahlte jede Runde. Neu ist nur, dass es vorher
                //    zwei Gelegenheiten bekommt, den Grund zu lesen und
                //    es besser zu machen.
                if vergebliche > HOECHSTZAHL_BERICHTIGUNGEN {
                    break Ende::Steckengeblieben { versuche: vergebliche };
                }
            }
        };

        crate::debuglog::eintrag_mit("Lauf endet", || format!("{ende}"));
        Ergebnis { strom, nachrichten, ende }
    }

    /// **Legt den ganzen Verlauf als Mitschnitt ab** (ohne die
    /// Werkzeugansage) und gibt den Verweis zurueck, mit dem das Modell ihn
    /// findet; `None` ohne Ort oder wenn das Schreiben scheitert. Ein
    /// gescheiterter Mitschnitt haelt die Verdichtung nicht auf (dieselbe
    /// Regel wie im Gespraech), er steht im Debug-Log.
    fn mitschnitt_ablegen(&self, nachrichten: &[Nachricht]) -> Option<String> {
        let (wurzel, sitzung) = self.mitschnitt?;
        let abschnitte: Vec<(String, String)> =
            nachrichten.iter().skip(1).map(|n| (n.role.clone(), n.content.clone())).collect();
        match crate::verlauf::schreiben(wurzel, sitzung, self.modell, &abschnitte) {
            Ok(name) => {
                let nachlesen = self.kasten.angebote().iter().any(|w| w.name == "read_history");
                Some(if nachlesen {
                    crate::gespraech::verweis(wurzel, &name)
                } else {
                    crate::gespraech::verweis_ohne_nachlesen(&name)
                })
            }
            Err(f) => {
                crate::debuglog::eintrag("Mitschnitt", &f.to_string());
                None
            }
        }
    }

    /// **Schreibt eine Antwort weiter, die mitten in einem Werkzeugaufruf an
    /// der Laenge endete**, hoechstens [`FORTSETZUNGEN_HOECHSTENS`] Mal.
    ///
    /// 📌 **Fund 569 (2026-10-19).** Bis hierher war ein solcher Aufruf
    /// verloren: Das Modell bekam „vermutlich abgeschnitten“ und schrieb
    /// denselben Inhalt in der naechsten Antwort noch einmal, an derselben
    /// Grenze. Weitergeschrieben entsteht nur der Rest.
    ///
    /// ⚑ **Nur mit Platz fuer eine weitere ganze Laenge**, wie vor jeder
    /// Antwort (`platz_schaffen`); sonst bleibt es beim Teil, und die
    /// Meldung sagt dem Modell, dass es aufteilen soll. Ein Weg, der nicht
    /// weiterschreiben kann, liefert die Antwort unveraendert.
    fn offenen_aufruf_weiterschreiben(
        &self,
        nachrichten: &[Nachricht],
        mut antwort: crate::tuerklient::Antwort,
    ) -> Result<crate::tuerklient::Antwort, Tuerfehler> {
        let reserve = self.max_tokens.unwrap_or(0) as usize;
        for runde in 1..=FORTSETZUNGEN_HOECHSTENS {
            if antwort.abschlussgrund.as_deref() != Some("length") || !aufruf_offen(&antwort.text) {
                break;
            }
            let mit: Vec<Nachricht> =
                nachrichten.iter().cloned().chain([Nachricht::modell(antwort.text.clone())]).collect();
            if self.klient.kontext(&mit).is_some_and(|s| !s.passt(reserve)) {
                break;
            }
            let weiter = match self.klient.weiterschreiben(self.modell, nachrichten, &antwort.text, self.max_tokens) {
                None | Some(Err(Tuerfehler::KontextVoll { .. })) => break,
                Some(Err(e)) => return Err(e),
                Some(Ok(w)) => w,
            };
            crate::debuglog::eintrag_mit("Weitergeschrieben", || {
                format!(
                    "Fortsetzung {runde}, Abschluss {}, Token heraus {}",
                    weiter.abschlussgrund.as_deref().unwrap_or("-"),
                    weiter.antwort_token
                )
            });
            antwort.text.push_str(&weiter.text);
            antwort.abschlussgrund = weiter.abschlussgrund;
            antwort.antwort_token = antwort.antwort_token.saturating_add(weiter.antwort_token);
        }
        Ok(antwort)
    }

    /// **Verdichtet den Verlauf, wenn der naechste Schritt nicht mehr
    /// hineinpasst.** Woertlich bleiben die Werkzeugansage, der Auftrag und
    /// der letzte Schritt; alles andere wird zusammengefasst, und die
    /// Zusammenfassung steht vor dem Auftrag.
    ///
    /// Ohne Auskunft ueber den Kontext (siehe [`Modellweg::kontext`])
    /// geschieht nichts.
    fn platz_schaffen(
        &self,
        nachrichten: &mut Vec<Nachricht>,
        auftrag_bei: &mut usize,
        melden: &dyn Fn(Meldung<'_>),
    ) -> Result<(), Tuerfehler> {
        let reserve = self.max_tokens.unwrap_or(0) as usize;
        let Some(vorher) = self.klient.kontext(nachrichten) else {
            return Ok(());
        };
        if vorher.passt(reserve) {
            return Ok(());
        }
        // ⚑ **Erst die Urfassung ablegen** (Fund 565): Ausblenden,
        //   Zusammenfassen und Kuerzen nehmen dem Kontext etwas weg, und nur
        //   jetzt ist es noch ganz da. Der Verweis kommt dorthin, wo das
        //   Modell als Naechstes hinsieht.
        let verweis = self.mitschnitt_ablegen(nachrichten);
        // ⚑ **Erst ausblenden, dann zusammenfassen** (siehe Modulkopf von
        //   `verdichtung`). Reicht das Ausblenden nicht fuer ein Viertel
        //   Luft, wird der Verlauf wie zuvor zusammengefasst, und zwar der
        //   ungekuerzte: Die Zusammenfassung soll aus den Ausgaben schoepfen
        //   koennen, die gerade erst verschwinden wuerden.
        let (ausgeblendet, zahl) = crate::verdichtung::ausblenden(nachrichten, 1);
        if zahl > 0 {
            if let Some(stand) = self.klient.kontext(&ausgeblendet) {
                if crate::verdichtung::luft_genug(stand, reserve) {
                    *nachrichten = ausgeblendet;
                    verweis_anhaengen(nachrichten, verweis.as_deref(), *auftrag_bei + 1);
                    melden(Meldung::Ausgeblendet { ergebnisse: zahl, vorher: vorher.belegt, nachher: stand.belegt });
                    return Ok(());
                }
            }
        }
        // Der letzte Schritt: ab der letzten Antwort des Modells, sofern sie
        // hinter dem Auftrag steht.
        let letzter = nachrichten
            .iter()
            .rposition(|n| n.role == "assistant")
            .filter(|&i| i > *auftrag_bei)
            .unwrap_or(nachrichten.len());
        let mitte: Vec<Nachricht> = nachrichten[1..*auftrag_bei]
            .iter()
            .chain(&nachrichten[*auftrag_bei + 1..letzter])
            .cloned()
            .collect();
        if !mitte.is_empty() {
            let text = crate::verdichtung::zusammenfassen(
                self.klient,
                self.modell,
                &mitte,
                crate::verdichtung::antwortlaenge(vorher.grenze),
            )?;
            let text = match &verweis {
                Some(v) => format!("{text}{v}"),
                None => text,
            };
            let mut neu = vec![nachrichten[0].clone(), crate::verdichtung::als_nachricht(&text, &mitte)];
            neu.push(nachrichten[*auftrag_bei].clone());
            neu.extend(nachrichten[letzter..].iter().cloned());
            *nachrichten = neu;
            *auftrag_bei = 2;
        }
        // 📌 **Passt der letzte Schritt allein nicht**, etwa weil ein
        // Werkzeug eine sehr lange Datei zurueckgab, werden seine
        // Werkzeugantworten in der Mitte gekuerzt, die laengste zuerst.
        // Sehen koennte das Modell sie ohnehin nicht, und ohne Kuerzung
        // endete der Lauf hier. Der Auftrag und die Antworten des Modells
        // bleiben woertlich.
        // Ohne Zusammenfassung traegt die letzte Werkzeugantwort den
        // Verweis. Er kommt **nach** dem Kuerzen dazu (sonst schnitte es ihn
        // in der Mitte heraus), und das Kuerzen haelt seinen Platz frei.
        let nachtrag = if mitte.is_empty() { verweis.clone() } else { None };
        let platz = nachtrag
            .as_deref()
            .and_then(|v| self.klient.kontext(&[Nachricht::nutzer(v)]))
            .map_or(0, |s| s.belegt);
        let reserve_mit_nachtrag = reserve + platz;
        let mut nachher = self.klient.kontext(nachrichten).unwrap_or(vorher);
        if !nachher.passt(reserve_mit_nachtrag) {
            // 📌 **Fund 564 (2026-10-18): alle Werkzeugantworten, nicht nur
            //   die laengste.** Liest das Modell zehn Dateien in einem
            //   Schritt, liegen zehn Antworten hinter dem letzten Schritt.
            //   Hier wurde nur die laengste gekuerzt, und reichte das nicht,
            //   endete der Lauf mit „Kontext voll“ (34 620 Token bei 12 288
            //   Positionen, Szenario Nadel im Heuhaufen).
            if let Some(stand) =
                crate::verdichtung::werkzeugantworten_kuerzen(
                    self.klient,
                    nachrichten,
                    *auftrag_bei + 1,
                    reserve_mit_nachtrag,
                )?
            {
                nachher = stand;
            }
        }
        if nachtrag.is_some() {
            verweis_anhaengen(nachrichten, nachtrag.as_deref(), *auftrag_bei + 1);
            nachher = self.klient.kontext(nachrichten).unwrap_or(nachher);
        }
        if nachher == vorher {
            return Err(Tuerfehler::KontextVoll { belegt: vorher.belegt, grenze: vorher.grenze });
        }
        melden(Meldung::Verdichtet { vorher: vorher.belegt, nachher: nachher.belegt });
        if nachher.passt(reserve) {
            Ok(())
        } else {
            Err(Tuerfehler::KontextVoll { belegt: nachher.belegt, grenze: nachher.grenze })
        }
    }
}

/// Haengt den Verweis auf den Mitschnitt an die letzte Werkzeugantwort ab
/// `ab`, wenn es keine Zusammenfassung gibt, die ihn tragen koennte.
fn verweis_anhaengen(nachrichten: &mut [Nachricht], verweis: Option<&str>, ab: usize) {
    let Some(v) = verweis else { return };
    if let Some(n) = nachrichten.iter_mut().skip(ab).rev().find(|n| n.role != "assistant") {
        n.content.push_str(v);
    }
}

/// Ab dieser Laenge (Zeichen) wird ein Ergebnis, das schon wortgleich im
/// Verlauf steht, durch einen Verweis ersetzt; kuerzere kosten kaum Kontext.
const DOPPEL_AB: usize = 400;

/// **Ein Werkzeugergebnis fuer den Verlauf, ohne Doppel** (2026-12-16,
/// Auftrag des Projektinhabers: der Kontext soll nicht durch Duplikate
/// vorschnell volllaufen).
///
/// Steht dasselbe Ergebnis desselben Werkzeugs schon **sichtbar** im Verlauf
/// (etwa dieselbe Datei zweimal gelesen), kommt statt des Inhalts ein kurzer
/// Verweis darauf. 📌 Am Modell mit vier Stroemen kostete eine gelesene
/// Datei von 32 KB rund 10 000 Token und Minuten an Vorlauf, jedes Mal.
///
/// ⚑ **Ersetzt wird das neue, nicht das alte**: Der Anfang des Verlaufs
/// bleibt gleich, und der KV-Speicher setzt ihn fort; ein geaendertes altes
/// Ergebnis erzwaenge eine neue Vorbereitung von dort an. Ein ausgeblendetes
/// altes Ergebnis ([`crate::verdichtung::ausblenden`]) ist nicht mehr
/// wortgleich, dann kommt das neue wieder ganz.
fn ohne_doppel(verlauf: &[Nachricht], name: &str, text: &str) -> Nachricht {
    let neu = Werkzeugergebnis::nachricht(name, text);
    if text.chars().count() < DOPPEL_AB {
        return neu;
    }
    let mut nummer = 0;
    for n in verlauf.iter().filter(|n| n.role == "tool") {
        nummer += 1;
        if n.content == neu.content {
            return Werkzeugergebnis::nachricht(
                name,
                &format!(
                    "(Dasselbe Ergebnis wie die {nummer}. Werkzeugausgabe in diesem Verlauf, unveraendert; der Inhalt steht dort vollstaendig und wird nicht wiederholt.)"
                ),
            );
        }
    }
    neu
}

#[cfg(test)]
mod doppelprobe {
    use super::*;

    /// ⚑ Dasselbe lange Ergebnis ein zweites Mal wird ein Verweis; ein
    /// anderes, ein kurzes oder das eines anderen Werkzeugs kommt ganz.
    #[test]
    fn doppelte_ergebnisse_werden_verweise() {
        let lang = "x".repeat(DOPPEL_AB + 10);
        let verlauf = vec![
            Werkzeugergebnis::nachricht("read_file", "kurz"),
            Werkzeugergebnis::nachricht("read_file", &lang),
        ];
        let zweit = ohne_doppel(&verlauf, "read_file", &lang);
        assert!(zweit.content.contains("2. Werkzeugausgabe"), "{}", zweit.content);
        assert!(!zweit.content.contains(&lang));
        assert_eq!(ohne_doppel(&verlauf, "read_file", "kurz").content, Werkzeugergebnis::nachricht("read_file", "kurz").content);
        let anders = "y".repeat(DOPPEL_AB + 10);
        assert!(ohne_doppel(&verlauf, "read_file", &anders).content.contains(&anders));
        assert!(ohne_doppel(&verlauf, "search_files", &lang).content.contains(&lang), "anderes Werkzeug");
    }
}
