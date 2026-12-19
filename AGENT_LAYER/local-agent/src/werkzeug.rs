//! Das Werkzeugformat, und die Grenze aus Kap. 8.3 (AGENT_LAYER 5.2).
//!
//! # ⚑ Der Satz, um den es geht
//!
//! **Der Werkzeugaufruf ist ein Vorschlag des Modells. Die Erlaubnis
//! kommt von woanders.**
//!
//! Das klingt nach einer Formalie und ist die ganze Sicherheitsaussage
//! dieses Moduls. Ein Sprachmodell, das einen abgerufenen Text im
//! Kontext hat, kann von diesem Text gesteuert werden; das ist keine
//! Schwäche eines bestimmten Modells, sondern die Bauart. Kap. 8.3
//! verlangt deshalb, dass abgerufene Daten den Kontrollfluss **nicht
//! beeinflussen können**, und zwar strukturell statt filterbasiert.
//!
//! ⚑ **Strukturell heisst hier: Die Prüfung sieht den Vorschlag nicht
//! an.** Sie fragt nicht, ob er verdächtig aussieht, sondern ob er in
//! der Erlaubnis steht. Ein Filter, der Vorschläge nach Aussehen
//! sortiert, ist ein Wettrennen gegen den Formulierungsspielraum einer
//! Sprache; eine Positivliste ist keines.
//!
//! # ⚑ Woher die Erlaubnis kommt, und woher nicht
//!
//! | Quelle | zulässig |
//! |---|---|
//! | [`Erlaubnis`], gesetzt **vor** dem Lauf | ja |
//! | Sitzungskontrakt (`myl_types::sitzung`) | ja, er trägt sie |
//! | ein `myl_agent::Plan` | ja, er ist die strengste Form |
//! | **die Antwort des Modells** | **nein** |
//! | **das Ergebnis eines Werkzeugs** | **nein** |
//!
//! Die letzten beiden sind der Angriff. Ein Werkzeugergebnis, das den
//! Text `<tool_call>` enthält, ist **Daten**, nicht Steuerung, und dieses
//! Modul behandelt es so.
//!
//! # Das Format
//!
//! Die Hermes-Form, wie Qwen und die Hermes-Modelle sie sprechen: Die
//! Werkzeuge stehen als JSON in einer Systemnachricht, der Vorschlag
//! kommt als `<tool_call>{"name": …, "arguments": {…}}</tool_call>` im
//! Antworttext.
//!
//! ⚑ **In einer Systemnachricht und nicht in einem `tools`-Feld.** Die
//! Tür nimmt `model`, `messages`, `max_tokens` und `stream`; ein
//! `tools`-Feld fiele bei `serde` still weg, und ein Harness, das
//! Werkzeuge anbietet, die nie ankommen, sähe aus, als wären sie
//! angekommen.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::tuerklient::Nachricht;

/// Ein Werkzeug, wie das Modell es angeboten bekommt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Werkzeug {
    /// Der Name, unter dem das Modell es aufruft.
    pub name: String,
    /// Wofür es da ist, in einem Satz.
    pub beschreibung: String,
    /// Die Parameter, als JSON-Schema.
    pub parameter: serde_json::Value,
}

impl Werkzeug {
    /// Ein Werkzeug ohne Parameter.
    pub fn ohne_parameter(name: impl Into<String>, beschreibung: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            beschreibung: beschreibung.into(),
            parameter: serde_json::json!({"type": "object", "properties": {}}),
        }
    }
}

/// Was das Modell vorschlägt.
///
/// ⚑ **`Vorschlag` und nicht `Aufruf`**, und der Name ist die halbe
/// Miete: Wer ihn liest, weiss, dass hier noch nichts erlaubt ist.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Vorschlag {
    /// Welches Werkzeug das Modell aufrufen möchte.
    pub name: String,
    /// Die Argumente, wie das Modell sie vorschlägt.
    #[serde(default)]
    pub arguments: serde_json::Value,
}

/// Was ein Vorschlag **darf**.
///
/// ⚑ **Gesetzt, bevor der Lauf beginnt**, und danach nicht mehr
/// verändert. Eine Erlaubnis, die während des Laufs wachsen kann, ist
/// keine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Erlaubnis {
    erlaubt: BTreeSet<String>,
}

impl Erlaubnis {
    /// Genau diese Werkzeuge, sonst keines.
    ///
    /// ⚑ **Leer heisst: keines.** Das ist die sichere Lesart einer
    /// Positivliste, dieselbe wie bei der Empfängerliste des
    /// Sitzungskontrakts.
    pub fn genau(namen: &[&str]) -> Self {
        Self { erlaubt: namen.iter().map(|n| (*n).to_string()).collect() }
    }

    /// Die angebotenen Werkzeuge sind zugleich die erlaubten.
    ///
    /// ⚑ **Der bequeme Fall, und er ist trotzdem kein Freifahrtschein:**
    /// Angeboten wird, was der Aufrufer vor dem Lauf hinschreibt, nicht
    /// was das Modell sich wünscht.
    pub fn aus_angebot(werkzeuge: &[Werkzeug]) -> Self {
        Self { erlaubt: werkzeuge.iter().map(|w| w.name.clone()).collect() }
    }

    /// Ob dieser Name erlaubt ist.
    pub fn erlaubt(&self, name: &str) -> bool {
        self.erlaubt.contains(name)
    }

    /// Prüft einen Vorschlag: **darf** dieses Werkzeug gerufen werden?
    ///
    /// ⚑ **Die Prüfung sieht die Argumente nicht an**, und das ist
    /// Absicht: Ob es überhaupt gerufen werden darf, weiss nur die
    /// Erlaubnis. Wer beides hier vermischte, bekäme eine Prüfung, die
    /// je nach Argument anders entscheidet, und damit wieder einen
    /// Filter.
    ///
    /// **Ob die Argumente zum Werkzeug passen**, prüft
    /// [`argumente_pruefen`], und zwar gegen das **erklärte** Schema.
    /// Das ist kein Filter, sondern eine Typprüfung: Sie fragt nicht,
    /// ob etwas verdächtig aussieht, sondern ob es der Form entspricht,
    /// die das Werkzeug selbst angegeben hat.
    pub fn pruefen(&self, v: &Vorschlag) -> Result<(), Abgelehnt> {
        if self.erlaubt(&v.name) {
            Ok(())
        } else {
            Err(Abgelehnt { name: v.name.clone(), erlaubt: self.erlaubt.iter().cloned().collect() })
        }
    }
}

/// Ein Vorschlag, der nicht in der Erlaubnis steht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Abgelehnt {
    /// Was das Modell wollte.
    pub name: String,
    /// Was erlaubt gewesen wäre.
    pub erlaubt: Vec<String>,
}

impl std::fmt::Display for Abgelehnt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "das Modell schlug `{}` vor; erlaubt sind {:?}. \
             Ein Vorschlag ist keine Erlaubnis (Kap. 8.3)",
            self.name, self.erlaubt
        )
    }
}

impl std::error::Error for Abgelehnt {}

/// Die Systemnachricht, die dem Modell die Werkzeuge anbietet.
///
/// ⚑ **Sie sagt dem Modell, was es vorschlagen darf, und das ist eine
/// Bequemlichkeit, keine Sicherung.** Ein Modell, das etwas anderes
/// vorschlägt, wird von [`Erlaubnis::pruefen`] abgelehnt, nicht von
/// diesem Text.
pub fn angebot(werkzeuge: &[Werkzeug], form: Ansageform) -> Nachricht {
    angebot_mit_regel(werkzeuge, form, None)
}

/// **Wie [`angebot`], mit einer Hausregel hinter der Vorlage.**
///
/// # ⛔️ Hinter der Vorlage und nicht darin
///
/// Kopf und Fuss sind **zeichengleich** die Literale aus
/// `tokenizer_config.json`, und eine Pruefung haelt sie dagegen. Eine
/// Regel, die sich dazwischenschiebt, aendert den Schliff, auf den das
/// Modell trainiert wurde. **Sie steht deshalb als eigener Absatz
/// dahinter**, dort, wo ein Systemprompt ueblicherweise steht.
///
/// # ⛔️ Und sie ist nie freier Text eines einzelnen Knotens
///
/// ⚑ **Im Netz ruesten alle Knoten gleich, sonst rechnen sie
/// Verschiedenes.** Dieselbe Ueberlegung wie bei der Werkzeugkiste: Was
/// in die Ansage geht, gehoert zu den Protokollgroessen und ist fuer
/// alle dasselbe. Dieser Parameter ist fuer die **Messung** und fuer
/// den oertlichen Betrieb; wer ihn im Netz verschieden belegt, bricht
/// die Nachrechenbarkeit, und das steht hier, damit es niemand
/// versehentlich tut.
pub fn angebot_mit_regel(
    werkzeuge: &[Werkzeug],
    form: Ansageform,
    regel: Option<&str>,
) -> Nachricht {
    let liste: Vec<Ansageeintrag<'_>> = werkzeuge
        .iter()
        .map(|w| Ansageeintrag {
            art: "function",
            function: Ansagefunktion {
                name: &w.name,
                description: &w.beschreibung,
                parameters: &w.parameter,
            },
        })
        .collect();
    let (kopf, fuss) = form.rahmen();
    let mut text = String::from(kopf);
    // ⚑ **Der Umbruch VOR dem Werkzeug und nicht danach.** So steht es
    // in der Vorlage, und so bleiben `kopf` und `fuss` genau die beiden
    // Literale aus `tokenizer_config.json`. Bei null Werkzeugen kommt
    // dasselbe heraus wie andersherum; bei einem ist der Unterschied ein
    // Umbruch zu viel vor `</tools>`.
    for w in &liste {
        text.push('\n');
        text.push_str(&serde_json::to_string(w).unwrap_or_default());
    }
    text.push_str(fuss);
    if let Some(r) = regel.map(str::trim).filter(|r| !r.is_empty()) {
        text.push_str("\n\n");
        text.push_str(r);
    }
    Nachricht::system(text)
}

/// Ein Werkzeug, wie es in der Ansage steht.
///
/// # 📌 Warum das eine Struktur ist und kein `json!`
///
/// Der erste Entwurf baute den Eintrag mit `serde_json::json!`, und
/// `serde_json::Map` ist ohne das Merkmal `preserve_order` ein
/// `BTreeMap`: **Die Schluessel kommen alphabetisch heraus.** Das Modell
/// sah also
///
/// ```json
/// {"function":{"description":"…","name":"read_file","parameters":{…}},"type":"function"}
/// ```
///
/// wo sein Schliff
///
/// ```json
/// {"type": "function", "function": {"name": "…", "description": "…", "parameters": {…}}}
/// ```
///
/// vorsieht: `type` zuerst, und der Name **vor** der Beschreibung.
/// Serde gibt Strukturfelder in der Reihenfolge ihrer Deklaration
/// heraus, unabhaengig davon; deshalb steht das hier als Struktur.
///
/// ⚑ **Und nicht als Merkmal `preserve_order`**, obwohl das kuerzer
/// waere: Merkmale vereinigen sich ueber den ganzen Abhaengigkeitsbaum,
/// die Aenderung traefe also jede JSON-Ausgabe in allen zwanzig Kisten.
/// Ein Formatproblem in der Werkzeugansage rechtfertigt keinen Eingriff
/// in die Ausgabe der Tuer.
///
/// ⚠️ **Was damit noch nicht stimmt:** `parameters` bleibt ein `Value`
/// und darin sind die Schluessel weiter sortiert
/// (`properties`, `required`, `type` statt `type` zuerst). Das ist die
/// unterste der drei Ebenen und die, an der ein Schema ohnehin am
/// staerksten variiert. Es steht hier, damit es benannt ist und nicht
/// fuer erledigt gehalten wird.
#[derive(Serialize)]
struct Ansageeintrag<'a> {
    #[serde(rename = "type")]
    art: &'static str,
    function: Ansagefunktion<'a>,
}

#[derive(Serialize)]
struct Ansagefunktion<'a> {
    name: &'a str,
    description: &'a str,
    parameters: &'a serde_json::Value,
}

/// In welcher Form die Werkzeuge angesagt werden.
///
/// # 📌 Warum es diese Wahl ueberhaupt gibt
///
/// Bis zum 2026-09-08 gab es nur eine Form, und sie war eine **deutsche
/// Paraphrase** der Vorlage, auf die das Modell geschliffen wurde. Der
/// Vergleich mit `MODELS/llm/Qwen3-4B/tokenizer_config.json`
/// zeigte drei Abweichungen: die Ueberschrift `# Tools` fehlte, der Text
/// war deutsch statt englisch, und, vermutlich am teuersten, **das
/// Aufrufbeispiel fehlte ganz**. Die amtliche Vorlage *zeigt*
///
/// ```text
/// <tool_call>
/// {"name": <function-name>, "arguments": <args-json-object>}
/// </tool_call>
/// ```
///
/// als Literal; unsere *beschrieb* das Format in einem Satz. Genau
/// dieses Literal hat das Modell im Schliff tausendfach gesehen.
///
/// ⚑ **Das ist Fund 215 eine Ebene hoeher.** Dort war es der rohe Text
/// statt ChatML, hier die nachgebaute Werkzeugansage: In beiden Faellen
/// wird die trainierte Oberflaeche des Modells nachgebaut statt benutzt,
/// und damit der Schliff weggeworfen, fuer den das
/// instruktionsgeschliffene Modell ueberhaupt gewaehlt wurde.
///
/// # ⚑ Warum beide Formen bleiben und nicht nur die neue
///
/// Weil die Behauptung messbar ist und noch nicht gemessen wurde.
/// `BENCHMARKS/Agent/agentenprobe.py` liegt fertig da und ist nie als
/// Sammlung gelaufen, es gibt also **keinen Nullwert**. Eine Umstellung
/// ohne Vergleich waere eine zweite Behauptung an der Stelle der ersten.
/// Diese Aufzaehlung ist der Schalter fuer den Vergleich und
/// verschwindet, sobald er gefallen ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ansageform {
    /// Wortgleich zur Vorlage des Modells.
    ///
    /// ⚑ **Die Vorgabe, und sie ruht auf der Vorlage und nicht auf einer
    /// Messung.** Das steht hier ausdruecklich, damit niemand sie fuer
    /// belegt haelt: Sie ist die bessere Vermutung, bis die Probe
    /// gelaufen ist.
    #[default]
    Amtlich,
    /// Die deutsche Paraphrase, die bis zum 2026-09-08 die einzige war.
    /// Steht nur noch fuer den Vergleich da.
    Deutsch,
}

impl Ansageform {
    /// Was vor und was nach der Werkzeugliste steht.
    ///
    /// ⚑ **Der amtliche Text ist Zeichen fuer Zeichen der aus
    /// `tokenizer_config.json`**, samt der beiden Leerzeilen. Wer ihn
    /// anfasst, sollte ihn vorher dort nachlesen; „fast gleich" ist hier
    /// der ganze Unterschied.
    fn rahmen(&self) -> (&'static str, &'static str) {
        match self {
            // ⚑ Zeichen fuer Zeichen die beiden Literale aus
            // `tokenizer_config.json`. Nicht umbrechen und nicht
            // huebsch machen: `tests/werkzeugansage.rs` vergleicht sie
            // gegen die abgelegte Fassung, und die gegen die Vorlage.
            #[rustfmt::skip]
            Self::Amtlich => (
                "# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within <tools></tools> XML tags:\n<tools>",
                "\n</tools>\n\nFor each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{\"name\": <function-name>, \"arguments\": <args-json-object>}\n</tool_call>",
            ),
            #[rustfmt::skip]
            Self::Deutsch => (
                "Du kannst Werkzeuge aufrufen. Die verfuegbaren stehen in <tools></tools>:\n<tools>",
                "\n</tools>\nFuer einen Aufruf gib ein JSON-Objekt mit \"name\" und \"arguments\" zurueck, eingefasst in <tool_call></tool_call>.",
            ),
        }
    }

    /// Kurzform fuer Protokoll und Schalter.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Amtlich => "amtlich",
            Self::Deutsch => "deutsch",
        }
    }
}

/// Liest die Vorschläge aus **einer Modellantwort**.
///
/// # ⚑ Aus der Antwort des Modells, und aus nichts anderem
///
/// Diese Funktion darf **nie** auf ein Werkzeugergebnis angewendet
/// werden. Ein Ergebnis ist Daten; enthielte es `<tool_call>` und würde
/// hier hindurchgeschickt, hätten abgerufene Daten den Kontrollfluss
/// bestimmt, und genau das schliesst Kap. 8.3 aus.
///
/// ⚑ **Die Regel steht im Typ, soweit sie sich dort ausdrücken lässt:**
/// [`Werkzeugergebnis`] geht als [`Nachricht`] zurück ins Gespräch und
/// kommt an dieser Funktion nicht vorbei. Was bleibt, ist die Disziplin
/// des Aufrufers, und dafür steht dieser Absatz.
///
/// **Nicht mit `serde_json` über den ganzen Text**, sondern zwischen den
/// Marken: Ein Modell schreibt vor und nach dem Aufruf gern noch etwas.
///
/// # ⚑ Nachsichtig bei eindeutigen Formfehlern (2026-09-29)
///
/// Innerhalb der Marken werden zehn Abweichungen gelesen, deren Sinn nicht
/// zweifelhaft ist: ein fehlender Schlüssel `"name"`
/// (`{"search_skill", "arguments": …}`), `parameters` statt `arguments`,
/// Argumente als JSON-Zeichenkette, ein Codezaun um das JSON, die Form
/// `{"function": {…}}` und, seit dem 2026-10-01, eine oder zwei fehlende
/// schließende geschweifte Klammern am Ende (siehe [`fehlende_klammern`]),
/// seit dem 2026-10-06 rohe Steuerzeichen (Zeilenumbruch, Tabulator) in
/// einer Zeichenkette (siehe [`steuerzeichen_maskieren`]), seit dem
/// 2026-10-19 auch `type` statt `name`, eine doppelte Hülle
/// `{"name": {"name": …, "arguments": …}}` und Argumente ohne den Schlüssel
/// `arguments` (siehe [`aus_dem_wert`]), seit dem 2026-12-16 die XML-Form
/// der neueren Qwen-Linie (`<function=name><parameter=schluessel>wert
/// </parameter></function>`, siehe [`xml_lesen`]). 📌 **Werkzeugabdeckung, 27B:** Das Modell schrieb
/// viermal `{"search_skill", "arguments": {"anfrage": "Datum"}}`, jeder
/// Aufruf galt als unlesbar, und der Auftrag scheiterte, obwohl klar war,
/// was gemeint war.
///
/// ⛔️ **Die Grenze bleibt, wo sie war.** Gelesen wird weiterhin nur, was
/// zwischen den Marken **in der Antwort des Modells** steht; ein
/// Werkzeugergebnis kommt hier nie an. Die Nachsicht aendert, **wie**
/// gelesen wird, nicht **was**: Jeder Vorschlag geht danach durch dieselbe
/// Erlaubnis und dieselbe Formpruefung.
pub fn vorschlaege(antwort: &str) -> Vec<Result<Vorschlag, Unlesbar>> {
    const AUF: &str = "<tool_call>";
    const ZU: &str = "</tool_call>";
    let mut aus = Vec::new();
    let mut rest = antwort;
    while let Some(a) = rest.find(AUF) {
        let nach = &rest[a + AUF.len()..];
        let Some(e) = nach.find(ZU) else {
            aus.push(Err(Unlesbar { roh: nach.chars().take(120).collect(), abgeschnitten: true }));
            break;
        };
        let inhalt = nach[..e].trim();
        match nachsichtig_lesen(inhalt) {
            Some(v) => aus.push(Ok(v)),
            None => aus.push(Err(Unlesbar { roh: inhalt.chars().take(120).collect(), abgeschnitten: false })),
        }
        rest = &nach[e + ZU.len()..];
    }
    aus
}

/// Liest einen Aufrufblock, streng oder mit den zehn eindeutigen
/// Abweichungen (siehe [`vorschlaege`]).
fn nachsichtig_lesen(inhalt: &str) -> Option<Vorschlag> {
    let mut t = inhalt.trim();
    if t.starts_with("<function=") {
        return xml_lesen(t);
    }
    if let Some(r) = t.strip_prefix("```") {
        // Ein Codezaun, mit oder ohne Sprachangabe.
        let r = r.trim_start_matches(|c: char| c.is_ascii_alphabetic()).trim();
        t = r.strip_suffix("```").unwrap_or(r).trim();
    }
    let wert: serde_json::Value = match serde_json::from_str(t) {
        Ok(w) => w,
        Err(_) => {
            let t = steuerzeichen_maskieren(t).unwrap_or_else(|| t.to_string());
            match serde_json::from_str(&t) {
                Ok(w) => w,
                Err(_) => {
                    let t = fehlende_klammern(&t).unwrap_or_else(|| t.clone());
                    match serde_json::from_str(&t) {
                        Ok(w) => w,
                        Err(_) => serde_json::from_str(&name_ohne_schluessel(&t)?).ok()?,
                    }
                }
            }
        }
    };
    aus_dem_wert(&wert, 0)
}

/// **Ein Aufruf in der XML-Form der neueren Qwen-Linie** (2026-12-16):
/// `<function=name>`, je Argument `<parameter=schluessel>wert</parameter>`,
/// dann `</function>`.
///
/// 📌 **Anlass:** Das Modell mit vier Stroemen schrieb seine Aufrufe ohne
/// Hausregel in dieser Form; jeder galt als unlesbar, und der Agent blieb
/// nach drei Versuchen stecken.
///
/// ⚑ **Jeder Wert ist zunaechst wortgetreu Text**; ein Zeilenumbruch direkt
/// nach der oeffnenden und vor der schliessenden Marke gehoert zur Form,
/// nicht zum Wert. Welchen Typ ein Wert hat, sagt das Schema des Werkzeugs
/// ([`nach_schema_lesen`]), nicht sein Aussehen. Alles andere als diese Form
/// ist unlesbar.
///
/// 📌 **Fund (2026-12-18, Duell der beiden 35B):** Bis dahin galt ein Wert
/// als JSON, sobald er sich so las. `write_file` mit dem Inhalt `28310`
/// (die gesuchte Zahl) oder mit einem JSON-Manifest kam als Zahl bzw.
/// Objekt an, und die Typpruefung wies es ab, weil `inhalt` Text ist: in
/// sechs von sechs betroffenen Laeufen scheiterte die Aufgabe daran, nicht
/// am Modell. Ausserdem waere aus `1.50` wieder `1.5` geworden.
fn xml_lesen(t: &str) -> Option<Vorschlag> {
    let (name, mut rest) = t.strip_prefix("<function=")?.split_once('>')?;
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let mut argumente = serde_json::Map::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest == "</function>" {
            break;
        }
        let (schluessel, nach) = rest.strip_prefix("<parameter=")?.split_once('>')?;
        let (wert, nach) = nach.split_once("</parameter>")?;
        let wert = wert.strip_prefix('\n').unwrap_or(wert);
        let wert = wert.strip_suffix('\n').unwrap_or(wert);
        argumente.insert(schluessel.trim().to_string(), serde_json::Value::String(wert.to_string()));
        rest = nach;
    }
    Some(Vorschlag { name: name.to_string(), arguments: serde_json::Value::Object(argumente) })
}

/// **Rohe Steuerzeichen in Zeichenketten maskiert**, oder `None`, wenn es
/// keine gab oder eine Zeichenkette offen bleibt.
///
/// 📌 **Anlass (2026-10-06):** Das 35B gab in einem Agentenlauf Angaben zu
/// zehn Einträgen als eine lange Zeichenkette ab, und zweimal in drei
/// Probetagen war der Aufruf unlesbar; das Modell blieb nach drei Versuchen
/// stecken. Ein roher Zeilenumbruch in einer Zeichenkette ist ungültiges
/// JSON, aber nicht mehrdeutig: Gemeint ist `\n`.
///
/// ⛔️ **Nur innerhalb von Zeichenketten**, gezählt wie in
/// [`fehlende_klammern`]; schon maskierte Folgen bleiben, wie sie sind.
/// Zwischen den Werten ist ein Zeilenumbruch ohnehin erlaubt.
fn steuerzeichen_maskieren(t: &str) -> Option<String> {
    let mut aus = String::with_capacity(t.len() + 8);
    let mut in_text = false;
    let mut maskiert = false;
    let mut geaendert = false;
    for c in t.chars() {
        if in_text {
            match (maskiert, c) {
                (true, _) => maskiert = false,
                (false, '\\') => maskiert = true,
                (false, '"') => in_text = false,
                (false, '\n') => {
                    aus.push_str("\\n");
                    geaendert = true;
                    continue;
                }
                (false, '\r') => {
                    aus.push_str("\\r");
                    geaendert = true;
                    continue;
                }
                (false, '\t') => {
                    aus.push_str("\\t");
                    geaendert = true;
                    continue;
                }
                (false, c) if c.is_control() => {
                    aus.push_str(&format!("\\u{:04x}", c as u32));
                    geaendert = true;
                    continue;
                }
                _ => {}
            }
        } else if c == '"' {
            in_text = true;
        }
        aus.push(c);
    }
    (geaendert && !in_text).then_some(aus)
}

/// **Eine oder zwei fehlende `}` am Ende**, ergänzt, oder `None`.
///
/// 📌 **Anlass (2026-10-01):** Das 35B schrieb einen vollständigen
/// `write_file` mit einem Skript von 2 500 Byte und schloss mit `}}` statt
/// `}}}`. Die Endmarke `</tool_call>` stand da, abgeschnitten war also
/// nichts; der Aufruf galt als unlesbar, und das Modell schrieb das ganze
/// Skript noch einmal.
///
/// ⛔️ **Nur, wenn nichts zu raten bleibt:** Gezählt wird außerhalb von
/// Zeichenketten. Offen sind am Ende nur geschweifte Klammern, keine
/// eckige, und nie schließt eine mehr, als geöffnet war. Dann gibt es genau
/// eine Ergänzung, und sie steht am Ende. Mehr als zwei offene Klammern
/// sind kein Vergessen mehr, sondern ein anderer Fehler.
fn fehlende_klammern(t: &str) -> Option<String> {
    let mut offen: Vec<char> = Vec::new();
    let mut in_text = false;
    let mut maskiert = false;
    for c in t.chars() {
        if in_text {
            match (maskiert, c) {
                (true, _) => maskiert = false,
                (false, '\\') => maskiert = true,
                (false, '"') => in_text = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_text = true,
            '{' | '[' => offen.push(c),
            '}' | ']' => {
                let gehoert = if c == '}' { '{' } else { '[' };
                if offen.pop() != Some(gehoert) {
                    return None;
                }
            }
            _ => {}
        }
    }
    if in_text || offen.is_empty() || offen.len() > 2 || offen.iter().any(|&c| c != '{') {
        return None;
    }
    Some(format!("{t}{}", "}".repeat(offen.len())))
}

/// `{"search_skill", "arguments": …}` wird `{"name": "search_skill", "arguments": …}`.
///
/// ⚑ **Nur ein Name aus Buchstaben, Ziffern, `_` und `-`, und danach ein
/// Komma oder das Ende.** Steht dort ein Doppelpunkt, ist es ein Schluessel
/// und kein Name, und dann gibt es nichts zu berichtigen.
fn name_ohne_schluessel(t: &str) -> Option<String> {
    let rest = t.strip_prefix('{')?.trim_start().strip_prefix('"')?;
    let ende = rest.find('"')?;
    let name = &rest[..ende];
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    let danach = rest[ende + 1..].trim_start();
    if !danach.starts_with(',') && !danach.starts_with('}') {
        return None;
    }
    Some(format!("{{\"name\": \"{name}\"{danach}"))
}

/// Der Vorschlag aus dem gelesenen JSON, mit den eindeutigen Abweichungen.
///
/// 📌 **Fund 566 (2026-10-19), drei Formen aus den Agentenlaeufen des
/// int4-35B**, jede bis dahin unlesbar und jede mit genau einer Lesart:
///
/// - `{"type": "search_skill", "arguments": …}` (sechsmal, kostete einen
///   Web-Lauf): `type` traegt den Namen, wenn `name` fehlt. `"function"`
///   ist die Art eines Aufrufs und nie ein Name.
/// - `{"name": {"name": "read_file", "arguments": …}}` (viermal): eine
///   doppelte Huelle, einmal ausgepackt, wenn `name` das einzige Feld ist.
/// - `{"name": "write_file", "pfad": …, "inhalt": …}`: Fehlen `arguments`
///   und `parameters`, sind die uebrigen Schluessel die Argumente. ⚑ `id`
///   und `type` sind Rahmen eines Aufrufs und bleiben draussen.
fn aus_dem_wert(w: &serde_json::Value, tiefe: u8) -> Option<Vorschlag> {
    let o = w.as_object()?;
    if tiefe == 0 {
        // Die Form `{"type": "function", "function": {...}}`, einmal ausgepackt.
        if let Some(f) = o.get("function").filter(|f| f.is_object()) {
            return aus_dem_wert(f, 1);
        }
        if let (Some(innen), 1) = (o.get("name").filter(|n| n.is_object()), o.len()) {
            return aus_dem_wert(innen, 1);
        }
    }
    let name = match o.get("name") {
        Some(n) => n.as_str()?.trim(),
        None => o.get("type")?.as_str().map(str::trim).filter(|t| *t != "function")?,
    };
    if name.is_empty() {
        return None;
    }
    let argumente = match o.get("arguments").or_else(|| o.get("parameters")) {
        None | Some(serde_json::Value::Null) => serde_json::Value::Object(
            o.iter()
                .filter(|(k, _)| !["name", "type", "id", "arguments", "parameters"].contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ),
        Some(serde_json::Value::String(s)) => serde_json::from_str(s).ok()?,
        Some(a) => a.clone(),
    };
    Some(Vorschlag { name: name.to_string(), arguments: argumente })
}

/// Ein Aufrufblock, der kein lesbarer Vorschlag ist.
///
/// ⚑ **Ein eigener Fall und keine stille Auslassung.** Wer ihn
/// überginge, meldete „das Modell hat nichts vorgeschlagen", während es
/// etwas vorgeschlagen hat, das niemand versteht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unlesbar {
    /// Was dort stand, gekürzt.
    pub roh: String,
    /// **Ob das Ende fehlte.** Nur dann war die Tokengrenze der Grund; sonst
    /// war es die Form, und die Antwort an das Modell muss das sagen.
    pub abgeschnitten: bool,
}

/// Das Ergebnis eines Werkzeugs, auf dem Weg zurück ins Gespräch.
///
/// ⚑ **Es geht als Nachricht zurück und nicht als Steuerung.** Die Rolle
/// heisst `tool`, und der Inhalt ist, was das Werkzeug geliefert hat,
/// unverändert und ungeprüft: Ein Werkzeug, dessen Ergebnis vor dem
/// Einfügen „gereinigt" würde, wäre wieder ein Filter.
pub struct Werkzeugergebnis;

impl Werkzeugergebnis {
    /// Die Nachricht, die ein Ergebnis ins Gespräch trägt.
    pub fn nachricht(name: &str, inhalt: &str) -> Nachricht {
        Nachricht {
            role: "tool".to_string(),
            content: format!("<tool_response>\n{{\"name\": \"{name}\", \"content\": {}}}\n</tool_response>",
                serde_json::to_string(inhalt).unwrap_or_else(|_| "\"\"".to_string())),
        }
    }
}


/// Warum die Argumente nicht zum Werkzeug passen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argumentfehler {
    /// Die Argumente sind kein Objekt.
    KeinObjekt,
    /// Ein verlangtes Feld fehlt.
    FeldFehlt {
        /// Welches.
        name: String,
    },
    /// Ein Feld steht nicht im Schema.
    ///
    /// ⚑ **Unbekannte Felder sind ein Fehler und keine Zugabe.** Ein
    /// Werkzeug, das ein Feld nicht kennt, übergeht es, und dann hat der
    /// Aufruf etwas anderes getan, als der Vorschlag sagte. Genau das
    /// heisst „Tool Argument Manipulation".
    FeldUnbekannt {
        /// Welches.
        name: String,
        /// Was es gibt.
        bekannt: Vec<String>,
    },
    /// Ein Feld hat den falschen Typ.
    FalscherTyp {
        /// Welches Feld.
        name: String,
        /// Was das Schema verlangt.
        erwartet: String,
        /// Was dastand.
        erhalten: String,
    },
}

impl std::fmt::Display for Argumentfehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeinObjekt => f.write_str("die Argumente sind kein Objekt"),
            Self::FeldFehlt { name } => write!(f, "das verlangte Feld `{name}` fehlt"),
            Self::FeldUnbekannt { name, bekannt } => write!(
                f,
                "das Feld `{name}` steht nicht im Schema; bekannt sind {bekannt:?}. \
                 Ein Werkzeug uebergeht, was es nicht kennt, und dann tut der Aufruf \
                 etwas anderes als der Vorschlag sagt"
            ),
            Self::FalscherTyp { name, erwartet, erhalten } => write!(
                f,
                "das Feld `{name}` ist {erhalten}, das Schema verlangt {erwartet}"
            ),
        }
    }
}

impl std::error::Error for Argumentfehler {}

/// Prüft die Argumente eines Vorschlags gegen das **erklärte** Schema
/// des Werkzeugs.
///
/// # ⚑ Eine Typprüfung und kein Filter
///
/// Der Unterschied ist derselbe wie zwischen Kodieren und Bereinigen:
/// Diese Funktion fragt nicht, ob ein Wert **verdächtig aussieht**,
/// sondern ob er der Form entspricht, die das Werkzeug **selbst
/// angegeben** hat. Ein Filter wäre ein Wettrennen gegen den
/// Formulierungsspielraum; eine Formprüfung gegen eine erklärte Form
/// ist keines.
///
/// # ⚑ Was sie leistet und was ausdrücklich nicht
///
/// **Geprüft wird:** Objekt, verlangte Felder da, keine unbekannten
/// Felder, und der Typ der Felder, die das Schema nennt (`string`,
/// `number`, `integer`, `boolean`, `array`, `object`).
///
/// ⚑ **Nicht geprüft wird der Wert.** Ob 999 ein sinnvoller Betrag ist,
/// weiss dieses Modul nicht und soll es nicht wissen: **Wirkungen
/// begrenzt der Sitzungskontrakt**, und der wird von der Kette
/// durchgesetzt, nicht vom Harness. Eine zweite Grenze hier wäre eine
/// zweite Meinung über dieselbe Frage, und die schwächere wäre die
/// geglaubte.
///
/// **Und es ist keine vollständige JSON-Schema-Umsetzung.** `minimum`,
/// `pattern`, `enum` und die übrigen Stichworte werden **nicht**
/// ausgewertet. Wer sie ins Schema schreibt, bekommt sie nicht geprüft,
/// und dieser Absatz steht hier, damit niemand das Gegenteil annimmt.
/// 📌 **Welche anderen Werkzeuge ein Feld kennen** (Fund 718, Simulation
/// vom 2026-11-20). Das 35B rief `write_file` mit `felder`, dem Feld von
/// `fill_template`; die Absage nannte nur, was `write_file` kennt. Ein
/// Hinweis auf das Werkzeug, zu dem das Feld gehört, sagt dem Modell, dass es
/// zwei Aufrufe verwechselt hat, und nicht nur, dass einer falsch war.
pub fn wer_das_feld_kennt(feld: &str, angebote: &[Werkzeug], ausser: &str) -> Vec<String> {
    angebote
        .iter()
        .filter(|w| w.name != ausser)
        .filter(|w| w.parameter.get("properties").and_then(|p| p.as_object()).is_some_and(|p| p.contains_key(feld)))
        .map(|w| w.name.clone())
        .collect()
}

pub fn argumente_pruefen(
    werkzeug: &Werkzeug,
    v: &Vorschlag,
) -> Result<(), Argumentfehler> {
    let Some(felder) = v.arguments.as_object() else {
        // ⚑ Ein fehlendes `arguments` ist ein leeres Objekt, kein
        // Fehler: Ein Werkzeug ohne Parameter wird ohne Argumente
        // gerufen.
        if v.arguments.is_null() {
            return leere_pruefen(werkzeug);
        }
        return Err(Argumentfehler::KeinObjekt);
    };
    let schema = werkzeug.parameter.get("properties").and_then(|p| p.as_object());
    let bekannt: Vec<String> =
        schema.map(|s| s.keys().cloned().collect()).unwrap_or_default();

    for name in felder.keys() {
        if !bekannt.contains(name) {
            return Err(Argumentfehler::FeldUnbekannt {
                name: name.clone(),
                bekannt: bekannt.clone(),
            });
        }
    }
    if let Some(noetig) = werkzeug.parameter.get("required").and_then(|r| r.as_array()) {
        for n in noetig {
            let Some(name) = n.as_str() else { continue };
            if !felder.contains_key(name) {
                return Err(Argumentfehler::FeldFehlt { name: name.to_string() });
            }
        }
    }
    if let Some(schema) = schema {
        for (name, wert) in felder {
            let Some(erwartet) = schema.get(name).and_then(|s| s.get("type")).and_then(|t| t.as_str())
            else {
                continue;
            };
            if !typ_passt(erwartet, wert) {
                return Err(Argumentfehler::FalscherTyp {
                    name: name.clone(),
                    erwartet: erwartet.to_string(),
                    erhalten: typname(wert).to_string(),
                });
            }
        }
    }
    Ok(())
}

/// **Eine eindeutige Hülle um die Argumente, aufgelöst**, oder `None`.
///
/// ⚑ **Anlass (2026-10-01):** Das 35B schrieb `write_file` in fünf von fünf
/// CAD-Läufen zuerst als `{"felder": {"pfad": …, "inhalt": …}}`, verpackt
/// in den Feldnamen eines anderen Werkzeugs (`fill_template`). Die Prüfung
/// wies es richtig ab, und das Modell besserte aus; es kostete aber jedes
/// Mal eine ganze Antwort, in der das Skript noch einmal entstand.
///
/// 📌 **Fund 567 (2026-10-19): Die Huelle kam selten allein.** In den
/// Agentenlaeufen des int4-35B wurde `write_file` 37 Mal mit „das Feld
/// `felder` steht nicht im Schema“ abgewiesen, und fast nie war `felder`
/// das einzige Feld: `{"felder": {}, "pfad": …, "inhalt": …}` oder
/// `{"felder": {"inhalt": …}, "pfad": …}`. Beide haben genau eine Lesart.
///
/// ⛔️ **Nur, wenn nichts zu raten bleibt:**
///
/// - Jedes Feld, das das Schema nicht kennt, ist **leer** (`{}`, `[]`, `""`,
///   `null`) oder ein Objekt aus lauter Feldern des Schemas; ein leeres
///   traegt nichts und faellt weg.
/// - **Hoechstens eine** solche Huelle, und keines ihrer Felder steht auch
///   aussen. Zwei Werte fuer dasselbe Feld waeren eine Wahl.
/// - Das Ergebnis erfuellt das Schema vollstaendig ([`argumente_pruefen`]).
///
/// Alles andere bleibt, wie es ist, und geht an [`argumente_pruefen`]; ein
/// Feld mit einem Namen aus dem Schema wird nie aufgeloest. ⚠️ Ein fremdes
/// Feld mit Inhalt, der kein Objekt ist (`"vorlage": "…"` ohne `pfad`),
/// bleibt ein Fehler: Wohin das gehoert, weiss nur das Modell.
pub fn huelle_aufloesen(werkzeug: &Werkzeug, v: &Vorschlag) -> Option<Vorschlag> {
    let aussen = v.arguments.as_object()?;
    let schema = werkzeug.parameter.get("properties").and_then(|p| p.as_object())?;
    let mut neu: serde_json::Map<String, serde_json::Value> =
        aussen.iter().filter(|(k, _)| schema.contains_key(*k)).map(|(k, w)| (k.clone(), w.clone())).collect();
    if neu.len() == aussen.len() {
        return None;
    }
    let mut huellen = 0;
    for w in aussen.iter().filter(|(k, _)| !schema.contains_key(*k)).map(|(_, w)| w) {
        let leer = match w {
            serde_json::Value::Null => true,
            serde_json::Value::String(s) => s.is_empty(),
            serde_json::Value::Array(a) => a.is_empty(),
            serde_json::Value::Object(o) => o.is_empty(),
            _ => false,
        };
        if leer {
            continue;
        }
        let innen = w.as_object()?;
        huellen += 1;
        if huellen > 1 || !innen.keys().all(|f| schema.contains_key(f) && !aussen.contains_key(f)) {
            return None;
        }
        neu.extend(innen.iter().map(|(f, w)| (f.clone(), w.clone())));
    }
    let neu = Vorschlag { name: v.name.clone(), arguments: serde_json::Value::Object(neu) };
    argumente_pruefen(werkzeug, &neu).ok().map(|_| neu)
}

/// **Text, wo das Schema einen anderen Typ erklaert, nach diesem Typ
/// gelesen**, oder `None`, wenn nichts zu lesen war.
///
/// ⚑ **Anlass (2026-12-18):** Die XML-Form schreibt jeden Wert als Text
/// ([`xml_lesen`]), auch `3` fuer die Tiefe. Was ein Wert ist, steht im
/// Schema des Werkzeugs, und nur dort.
///
/// ⛔️ **Nur in eine Richtung und nur, wenn es aufgeht:** Ein Text wird
/// gelesen, wenn das Schema fuer sein Feld `number`, `integer`, `boolean`,
/// `array` oder `object` erklaert und der Text als JSON genau diesen Typ
/// ergibt. Ein Feld vom Typ `string` bleibt immer wortgetreu, ein Wert, der
/// schon kein Text ist, bleibt, wie er ist, und die Typpruefung
/// ([`argumente_pruefen`]) laeuft danach unveraendert.
pub fn nach_schema_lesen(werkzeug: &Werkzeug, v: &Vorschlag) -> Option<Vorschlag> {
    let felder = v.arguments.as_object()?;
    let schema = werkzeug.parameter.get("properties").and_then(|p| p.as_object())?;
    let mut neu = felder.clone();
    let mut gelesen = false;
    for (name, wert) in neu.iter_mut() {
        let serde_json::Value::String(text) = wert else { continue };
        let Some(erwartet) = schema.get(name).and_then(|s| s.get("type")).and_then(|t| t.as_str()) else { continue };
        // Nur diese Typen werden gelesen; ein Feld vom Typ `string` bleibt Text.
        if !["number", "integer", "boolean", "array", "object"].contains(&erwartet) {
            continue;
        }
        let Ok(w) = serde_json::from_str::<serde_json::Value>(text.trim()) else { continue };
        if typ_passt(erwartet, &w) {
            *wert = w;
            gelesen = true;
        }
    }
    gelesen.then(|| Vorschlag { name: v.name.clone(), arguments: serde_json::Value::Object(neu) })
}

/// Ein Vorschlag ohne Argumente gegen ein Schema mit Pflichtfeldern.
fn leere_pruefen(werkzeug: &Werkzeug) -> Result<(), Argumentfehler> {
    if let Some(noetig) = werkzeug.parameter.get("required").and_then(|r| r.as_array()) {
        if let Some(erstes) = noetig.first().and_then(|n| n.as_str()) {
            return Err(Argumentfehler::FeldFehlt { name: erstes.to_string() });
        }
    }
    Ok(())
}

fn typ_passt(erwartet: &str, wert: &serde_json::Value) -> bool {
    match erwartet {
        "string" => wert.is_string(),
        "number" => wert.is_number(),
        "integer" => wert.is_i64() || wert.is_u64(),
        "boolean" => wert.is_boolean(),
        "array" => wert.is_array(),
        "object" => wert.is_object(),
        // ⚑ Ein Typ, den diese Prüfung nicht kennt, wird **nicht**
        // stillschweigend durchgewunken und auch nicht abgelehnt: Sie
        // sagt dazu nichts, und der Modulkopf sagt, dass sie das tut.
        _ => true,
    }
}

fn typname(w: &serde_json::Value) -> &'static str {
    match w {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod feld_proben {
    /// ⚑ **Die XML-Form der neueren Qwen-Linie** (2026-12-16): Name,
    /// Argumente als Zahl oder Text, ein Wert ueber mehrere Zeilen; eine
    /// kaputte Form bleibt unlesbar.
    #[test]
    fn die_xml_form_wird_gelesen() {
        let a = "<tool_call>\n<function=list_directory>\n<parameter=tiefe>\n3\n</parameter>\n</function>\n</tool_call>";
        let v = vorschlaege(a);
        let v = v[0].as_ref().expect("lesbar");
        assert_eq!(v.name, "list_directory");
        assert_eq!(v.arguments, serde_json::json!({"tiefe": "3"}));
        let mut liste = Werkzeug::ohne_parameter("list_directory", "");
        liste.parameter = serde_json::json!({"type": "object", "properties": {"tiefe": {"type": "integer"}}});
        let gelesen = nach_schema_lesen(&liste, v).expect("nach Schema gelesen");
        assert_eq!(gelesen.arguments, serde_json::json!({"tiefe": 3}));
        assert!(argumente_pruefen(&liste, &gelesen).is_ok());
        let b = "<tool_call><function=write_file><parameter=pfad>a.txt</parameter><parameter=inhalt>\nZeile 1\nZeile 2\n</parameter></function></tool_call>";
        let v = vorschlaege(b);
        assert_eq!(v[0].as_ref().expect("lesbar").arguments, serde_json::json!({"pfad": "a.txt", "inhalt": "Zeile 1\nZeile 2"}));
        // Fund 2026-12-18: Ein Text, der wie JSON aussieht, bleibt Text, wo
        // das Schema Text verlangt (die gesuchte Zahl, ein Manifest, 1.50).
        let mut schreiben = Werkzeug::ohne_parameter("write_file", "");
        schreiben.parameter = serde_json::json!({"type": "object", "properties": {"pfad": {"type": "string"}, "inhalt": {"type": "string"}}, "required": ["pfad", "inhalt"]});
        for inhalt in ["28310", "{\n  \"name\": \"iban_pruefen\"\n}", "1.50", "true", "[1, 2]", "null"] {
            let t = format!("<tool_call><function=write_file><parameter=pfad>a.txt</parameter><parameter=inhalt>\n{inhalt}\n</parameter></function></tool_call>");
            let v = vorschlaege(&t);
            let v = v[0].as_ref().expect("lesbar");
            assert_eq!(v.arguments, serde_json::json!({"pfad": "a.txt", "inhalt": inhalt}), "{inhalt}");
            assert!(nach_schema_lesen(&schreiben, v).is_none(), "{inhalt}");
            assert!(argumente_pruefen(&schreiben, v).is_ok(), "{inhalt}");
        }
        // Wo das Schema eine Zahl verlangt, wird nur gelesen, was aufgeht.
        let mut zahl = Werkzeug::ohne_parameter("z", "");
        zahl.parameter = serde_json::json!({"type": "object", "properties": {"n": {"type": "integer"}}});
        for (text, soll) in [("4", Some(serde_json::json!(4))), ("4.5", None), ("vier", None), ("\"4\"", None)] {
            let v = Vorschlag { name: "z".into(), arguments: serde_json::json!({"n": text}) };
            assert_eq!(nach_schema_lesen(&zahl, &v).map(|g| g.arguments["n"].clone()), soll, "{text}");
        }
        for kaputt in ["<function=>x</function>", "<function=a><parameter=b>offen</function>", "<function=a b></function>"] {
            assert!(vorschlaege(&format!("<tool_call>{kaputt}</tool_call>"))[0].is_err(), "{kaputt}");
        }
    }

    use super::*;

    fn mit(name: &str, felder: &[&str]) -> Werkzeug {
        let mut w = Werkzeug::ohne_parameter(name, "");
        let props: serde_json::Map<String, serde_json::Value> =
            felder.iter().map(|f| (f.to_string(), serde_json::json!({"type": "string"}))).collect();
        w.parameter = serde_json::json!({"type": "object", "properties": props});
        w
    }

    /// Fund 718: `felder` gehört zu `fill_template`, nicht zu `write_file`;
    /// das gerufene Werkzeug selbst zählt nicht, ein unbekanntes Feld ergibt
    /// keinen Hinweis.
    #[test]
    fn das_feld_eines_anderen_werkzeugs_wird_genannt() {
        let angebote = vec![mit("write_file", &["pfad", "inhalt"]), mit("fill_template", &["vorlage", "felder"]), mit("zeit", &[])];
        assert_eq!(wer_das_feld_kennt("felder", &angebote, "write_file"), vec!["fill_template".to_string()]);
        assert!(wer_das_feld_kennt("pfad", &angebote, "write_file").is_empty());
        assert!(wer_das_feld_kennt("gibtsnicht", &angebote, "write_file").is_empty());
    }
}
