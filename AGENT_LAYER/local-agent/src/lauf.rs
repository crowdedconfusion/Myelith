//! Ein Agentenlauf, als **Daten** statt als Ausgabe.
//!
//! # ⚑ Warum das hier steht und nicht im Bedieninstrument
//!
//! Die Oberflaeche soll dieselben Unterbefehle rufen wie die
//! Kommandozeile, **ohne eigene Logik**. Solange der Lauf im
//! Binaerprogramm stand und dabei druckte, blieben der Oberflaeche
//! genau zwei Wege, und beide sind falsch:
//!
//! | Weg | Warum er nicht taugt |
//! |---|---|
//! | `myl` als Unterprozess starten | Dann muss sie eine Ausgabe **fuer Menschen** wieder zerlegen |
//! | den Lauf nachbauen | 📌 Zwei Wege zu derselben Sache laufen auseinander, und der zweite ist der schlechter geprueete |
//!
//! ⚑ **Deshalb gibt dieses Modul den Verlauf als Struktur heraus.** Wer
//! ihn druckt, druckt; wer ihn in ein Fenster schreibt, schreibt.
//! Gerechnet wird einmal.

use crate::ruestung::Ruestung;

/// Ein Schritt des Verlaufs, wie ihn beide Anzeigen brauchen.
///
/// ⚑ **Der Systemtext mit den Werkzeugschemata ist NICHT dabei.** Er
/// ist laenger als jede Antwort und gehoert in keine Anzeige; wer ihn
/// sehen will, nimmt [`Ausgang::nachrichten`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schritt {
    /// Was das Modell vor einem Werkzeugaufruf geschrieben hat.
    ///
    /// ⚑ **Gehoert dazu.** Ein Modell schreibt oft hin, was es vorhat,
    /// und genau daran erkennt man einen falschen Plan, **bevor** das
    /// Werkzeug ihn ausfuehrt.
    Plan(String),
    /// Was das Modell dabei ueberlegt hat.
    ///
    /// 📌 **Bis zum 2026-09-10 steckte das im Plan.** `ohne_aufrufe`
    /// schnitt die Werkzeugaufrufe heraus und den Denkblock nicht, und
    /// so stand die ganze Ueberlegung als Zeile in der Befehlsliste,
    /// gemeldet vom Projektinhaber. **Sie ist kein Befehl**, und sie
    /// gehoert in ihre eigene Klappe: Nach einem Werkzeugaufruf faengt
    /// das Modell neu an zu ueberlegen, und das ist ein neuer Block und
    /// keine Fortsetzung des alten.
    Denken(String),
    /// Ein Werkzeugaufruf, wie das Modell ihn vorschlug.
    Aufruf {
        /// Der Name des Werkzeugs.
        name: String,
        /// Die Argumente, schon lesbar gemacht.
        argumente: String,
        /// **Die Argumente genau so, wie sie ankamen**, als eingerucktes
        /// JSON, bis [`VOLLTEXT_GRENZE`] Zeichen. Die Anzeige klappt sie auf
        /// Wunsch aus (Auftrag des Projektinhabers, 2026-09-14).
        voll: String,
    },
    /// Ein Vorschlag, den niemand lesen konnte.
    Unlesbar(String),
    /// Was ein Werkzeug zurueckgab, **vollstaendig** bis
    /// [`VOLLTEXT_GRENZE`] Zeichen.
    ///
    /// 📌 **Bis zum 2026-09-14 eine Zeile von 200 Zeichen.** Die Anzeige
    /// zeigte damit, dass etwas zurueckkam, aber nicht was; wer wissen
    /// wollte, warum der Agent danach etwas Bestimmtes tat, konnte es
    /// nicht nachlesen.
    Ergebnis(String),
    /// Die Schlussantwort ohne Werkzeugaufruf.
    Antwort(String),
}

/// Was ein Lauf zurueckbringt.
pub struct Ausgang {
    /// Der Verlauf, wie ihn eine Anzeige braucht.
    pub verlauf: Vec<Schritt>,
    /// Die Schlussantwort, falls es eine gab.
    ///
    /// 📌 **`None` ist ein Befund und kein Nichts:** Der Lauf ist in
    /// Werkzeugaufrufen steckengeblieben oder an der Schrittgrenze
    /// gelandet.
    pub antwort: Option<String>,
    /// Die vollstaendigen Nachrichten, fuer den Fehlerfall.
    pub nachrichten: Vec<crate::tuerklient::Nachricht>,
    /// Warum es aufhoerte.
    pub ende: crate::schleife::Ende,
    /// Wie lange es dauerte.
    pub sekunden: f64,
    /// **Die Saat dieses Laufs**, wenn gezogen wurde. Mit ihr und demselben
    /// Verlauf davor laesst sich der Lauf Zeichen fuer Zeichen wiederholen.
    pub saat: Option<u64>,
}

impl Ausgang {
    /// Ob der Lauf regulaer endete.
    pub fn fertig(&self) -> bool {
        matches!(self.ende, crate::schleife::Ende::Fertig)
    }
}

/// Der Sitzungskontrakt eines Auftrags.
///
/// ⚑ **Er ist kein Vertrag mit jemandem**, sondern die Schranke, an der
/// die Schleife haelt: Schrittzahl und Budget. Ohne ihn liefe ein
/// Agent, dessen Modell sich verrennt, unbegrenzt weiter.
///
/// 📌 **Panik statt Fehlerwert**, und das ist hier vertretbar: Die Werte
/// sind fest verdrahtet, also kann `neu` nur scheitern, wenn dieser
/// Quelltext falsch ist, und nicht wegen einer Eingabe.
pub fn kontrakt_fuer(schritte: usize) -> myl_types::sitzung::Sitzungskontrakt {
    let grenze = || myl_types::sitzung::Grenzen {
        budget: 1000,
        einzellimit: 100,
        schwelle: u64::MAX,
        zeugenleiter: Vec::new(),
    };
    myl_types::sitzung::Sitzungskontrakt::neu(
        myl_types::ids::Address::new([1u8; 32]),
        myl_types::ids::Address::new([2u8; 32]),
        grenze(),
        grenze(),
        vec![myl_types::ids::Address::new([9u8; 32])],
        myl_types::ids::EpochId(0),
        myl_types::ids::EpochId(u64::MAX),
        // ⚑ Mehr, als der Kontrakt fasst, heisst ohne Grenze und nicht eine
        //   abgeschnittene Zahl.
        u32::try_from(schritte).unwrap_or(u32::MAX),
    )
    .expect("der Sitzungskontrakt ist fest verdrahtet und kann nicht an einer Eingabe scheitern")
}

/// Faehrt einen Auftrag und gibt den Verlauf heraus.
pub fn fahren(
    modell: &dyn crate::tuerklient::Modellweg,
    ruestung: &Ruestung,
    schritte: usize,
    bezeugtes: bool,
    max_tokens: u32,
    auftrag: &str,
) -> Ausgang {
    fahren_beobachtet(modell, ruestung, schritte, bezeugtes, max_tokens, auftrag, None)
}

/// Wie [`fahren`], meldet aber **waehrend** des Laufs, was geschieht.
///
/// # ⚑ Wofuer das da ist
///
/// Ein Werkzeug, das ein Verzeichnis durchsucht, laeuft merklich lange.
/// Wer erst am Ende anzeigt, zeigt in dieser Zeit ein Fenster, das
/// stillsteht, und ein stehendes Fenster sieht aus wie ein
/// abgestuerztes.
///
/// ⚑ **Der Melder sieht zu und entscheidet nichts.** Er wird an
/// Stellen gerufen, an denen die Entscheidung schon gefallen ist, und
/// gibt nichts zurueck. Ein Haken, der den Lauf beeinflussen koennte,
/// waere eine zweite Quelle fuer Erlaubnisse neben Erlaubnis und
/// Betriebsart.
///
/// 📌 **Und der laufende Text kommt nicht von hier**, sondern vom
/// Modell selbst: `Oertlichesmodell::beobachter` meldet jedes Token,
/// sobald es dasteht. Die Schleife weiss davon nichts, und sie soll es
/// auch nicht wissen.
pub fn fahren_beobachtet(
    modell: &dyn crate::tuerklient::Modellweg,
    ruestung: &Ruestung,
    schritte: usize,
    bezeugtes: bool,
    max_tokens: u32,
    auftrag: &str,
    melder: Option<&dyn Fn(crate::schleife::Meldung<'_>)>,
) -> Ausgang {
    fahren_im_gespraech(modell, ruestung, schritte, bezeugtes, max_tokens, &[], auftrag, melder)
}

/// **Wie [`fahren_beobachtet`], mit dem bisherigen Gespraech vor dem
/// Auftrag** (Entscheidung C2, siehe
/// `crate::schleife::Lauf::fahren_mit_verlauf`).
///
/// Die Nachrichten des Ausgangs tragen das Gespraech danach, samt einer
/// Verdichtung, falls eine noetig war; [`crate::gespraech::Gespraech`]
/// uebernimmt sie.
#[allow(clippy::too_many_arguments)]
pub fn fahren_im_gespraech(
    modell: &dyn crate::tuerklient::Modellweg,
    ruestung: &Ruestung,
    schritte: usize,
    bezeugtes: bool,
    max_tokens: u32,
    verlauf: &[crate::Nachricht],
    auftrag: &str,
    melder: Option<&dyn Fn(crate::schleife::Meldung<'_>)>,
) -> Ausgang {
    // ⛔️ **Der vorgegebene Systemprompt, geprueft, oder kein Lauf**
    //    (`crate::systemprompt`). Die Fassung und ihr voller SHA-256 stehen
    //    im Debug-Log, wenn er laeuft.
    // ⛔️ **Die Herkunft der frueheren Runden zuerst** (2026-10-14): Die
    //    Ruestung ist frisch, das Gespraech nicht. Was dort fremd oder privat
    //    war, ist es weiter (`secure_flow::label_aus_verlauf`).
    let (bisher, privat) = crate::secure_flow::label_aus_verlauf(verlauf);
    ruestung.fluss.fortsetzen(bisher, privat);
    // ⚑ **Ein experimentelles privates Modell laeuft ohne Hausregel**
    //   (Festlegung des Projektinhabers, 2026-12-15): nur die
    //   Werkzeugvorlage, damit sich ein solches Modell so zeigt, wie es ist.
    //   Den Schalter legt das Modell um ([`Modellweg::hausregel`]), keine
    //   Einstellung.
    if !modell.hausregel() {
        crate::debuglog::eintrag("Systemprompt", "aus: experimentelles privates Modell");
        return fahren_mit_hausregel(modell, ruestung, schritte, bezeugtes, max_tokens, verlauf, auftrag, melder, None);
    }
    let (datei, text) = crate::systemprompt::fassung(ruestung.form);
    let regel = match crate::systemprompt::geprueft(ruestung.form) {
        Ok(t) => t,
        Err(grund) => {
            crate::debuglog::eintrag("Systemprompt", &format!("{datei} {} abgewiesen", crate::systemprompt::sha256(text)));
            return Ausgang {
                verlauf: Vec::new(),
                antwort: None,
                nachrichten: Vec::new(),
                ende: crate::schleife::Ende::Tuer(crate::tuerklient::Tuerfehler::Abgelehnt {
                    status: 0,
                    rumpf: grund,
                }),
                sekunden: 0.0,
                saat: None,
            };
        }
    };
    // ⚑ **Welche Fassung der Regeln lief**, im Debug-Log, wenn er laeuft.
    crate::debuglog::eintrag("Systemprompt", &format!("{datei} {}", crate::systemprompt::sha256(text)));
    fahren_mit_hausregel(
        modell,
        ruestung,
        schritte,
        bezeugtes,
        max_tokens,
        verlauf,
        auftrag,
        melder,
        Some(regel),
    )
}

/// **Der Auftrag, dazu die Skills, die zu ihm passen** (siehe
/// `skills::hinweis_fuer_auftrag`), wenn die Ruestung `learn_skill` hat.
///
/// ⚑ **Die Suche sieht, was die Einhaengung sieht**: den Projektordner
/// darin, dazu die eigenen und die mitgelieferten Skills.
fn mit_skillhinweis(ruestung: &Ruestung, auftrag: &str) -> String {
    let lernen = crate::werkzeuge::Dateiwerkzeug::SkillLernen.name(ruestung.form);
    let hat_lernen = ruestung.kasten.angebot(lernen).is_some_and(|a| !crate::abgeschaltet::ist_platzhalter(a));
    if !hat_lernen {
        return auftrag.to_string();
    }
    let wurzel = ruestung.einhaengung.as_ref().map(|e| e.wurzel());
    let deutsch = matches!(ruestung.form, crate::werkzeug::Ansageform::Deutsch);
    let suchtext = ruestung.skillsuche.as_deref().unwrap_or(auftrag);
    match crate::skills::hinweis_fuer_auftrag(wurzel, suchtext, lernen, deutsch) {
        Some(h) => format!("{auftrag}{h}"),
        None => auftrag.to_string(),
    }
}

/// **Dass es gelesene Buecher gibt und womit man darin sucht**, wenn die
/// Ruestung `search_files` hat (siehe `bibliothek::hinweis`).
fn buchhinweis(ruestung: &Ruestung) -> Option<String> {
    let suchen = crate::werkzeuge::Dateiwerkzeug::Suchen.name(ruestung.form);
    let hat_suchen = ruestung.kasten.angebot(suchen).is_some_and(|a| !crate::abgeschaltet::ist_platzhalter(a));
    let wurzel = ruestung.einhaengung.as_ref().filter(|_| hat_suchen)?.wurzel();
    let deutsch = matches!(ruestung.form, crate::werkzeug::Ansageform::Deutsch);
    crate::bibliothek::hinweis(wurzel, suchen, deutsch)
}

/// **Der Auftrag, wie das Modell ihn bekommt**: mit den passenden Skills
/// (siehe [`mit_skillhinweis`]), den gelesenen Buechern
/// (siehe [`buchhinweis`]) und dem heutigen Datum
/// (`crate::uhr::heute_zeile`).
fn mit_kontext(ruestung: &Ruestung, auftrag: &str) -> String {
    let deutsch = matches!(ruestung.form, crate::werkzeug::Ansageform::Deutsch);
    let mut s = format!(
        "{}{}{}",
        mit_skillhinweis(ruestung, auftrag),
        buchhinweis(ruestung).unwrap_or_default(),
        crate::uhr::heute_zeile(deutsch)
    );
    // ⚑ **Die Erinnerungen des Ordners zuletzt** (`crate::gedaechtnis`),
    //   damit der Schlaf sie beim naechsten Lesen an ihrer Marke
    //   abschneiden kann und nicht fuer eine Aussage des Nutzers haelt.
    //   Nur vertraute; sie fliessen als privat und vertraut ins Gespraech.
    if let Some(w) = ruestung.einhaengung.as_ref().map(|e| e.wurzel()) {
        if let Some((block, nrs)) = crate::gedaechtnis::hinweis_fuer_auftrag(w, auftrag, deutsch) {
            let label = crate::secure_flow::Label::neu(crate::secure_flow::Leser::Privat, crate::secure_flow::Vertrauen::Vertraut);
            s.push_str(&ruestung.fluss.vorab("gedaechtnis", label, &block));
            crate::gedaechtnis::abruf_vermerken(w, &nrs);
        }
    }
    s
}

/// **Wie [`fahren_im_gespraech`], mit einer Hausregel hinter der
/// Werkzeugansage.**
///
/// ⚑ **Gebaut fuer die Messung**, weil „hilft ein strengerer
/// Systemprompt?" eine Frage ist, die man beantwortet und nicht
/// bespricht. ⛔️ **Im Netz muss die Regel fuer alle Knoten dieselbe
/// sein**, sonst ruesten zwei Knoten am selben Auftrag verschieden;
/// oertlich ist sie eine Einstellung wie die Kiste.
#[allow(clippy::too_many_arguments)]
pub fn fahren_mit_hausregel(
    modell: &dyn crate::tuerklient::Modellweg,
    ruestung: &Ruestung,
    schritte: usize,
    bezeugtes: bool,
    max_tokens: u32,
    verlauf: &[crate::Nachricht],
    auftrag: &str,
    melder: Option<&dyn Fn(crate::schleife::Meldung<'_>)>,
    hausregel: Option<&str>,
) -> Ausgang {
    let anfang = std::time::Instant::now();
    // ⚑ **Ein Lauf ist eine Aktion**: alle Schritte aus einer Saat
    // (Regel des Projektinhabers, 2026-09-29). Liegt schon eine offen,
    // etwa eine Loop-Runde samt Pruefung, gilt deren Saat.
    let saat = modell.aktion_beginnen();
    let grenzen = crate::vollmacht_grenzen::Sitzungsgrenzen::neu(
        kontrakt_fuer(schritte),
        ruestung.kasten.angebote(),
    );
    let zuordnung = ruestung.zuordnung();
    // ⚑ **Jeder Lauf ist eine Sitzung im Mitschnitt des Ordners** (Fund 565):
    //   Verdichtet er, liegt die Urfassung unter `.AGENT/lauf-…/`, und
    //   `read_history` findet sie. Die laufende Nummer trennt Unteragenten
    //   eines Prozesses, die in derselben Sekunde beginnen.
    static LAEUFE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sitzung = format!(
        "lauf-{}-{}-{}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        std::process::id(),
        LAEUFE.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    );
    let erg = crate::schleife::Lauf {
        hausregel,
        mitschnitt: ruestung.einhaengung.as_ref().map(|e| (e.wurzel(), sitzung.as_str())),
        // ⚡ Was die Werkzeuge erreichen durften, gehoert ins
        // Protokoll: Sonst steht dort nur, DASS ein Schreibwerkzeug
        // erlaubt war, und nicht, worauf es zeigte.
        einhaengung: ruestung.einhaengung.as_ref().map(|e| e.marke()),
        ansageform: ruestung.form,
        klient: modell,
        modell: "lokal",
        grenzen: &grenzen,
        // ⚑ Die enge Vorgabe gilt, bis der Nutzer sie aufhebt.
        betriebsart: if bezeugtes {
            crate::betrieb::Betriebsart::Alles
        } else {
            crate::betrieb::Betriebsart::NurVerankert
        },
        kasten: &ruestung.kasten,
        registratur: &ruestung.registratur,
        adressen: &zuordnung,
        anker: myl_types::hash::Hash::from_bytes([0u8; 32]),
        // ⛔️ **Nie unter der Untergrenze des Agenten** (Fund 505, seit dem
        // 2026-09-30 bei 4 000), und seit dem 2026-10-19 mit dem Kontext
        // wachsend (`agentenwahl::agent_antwortlaenge`): Ein Werkzeugaufruf,
        // der an der Laenge abreisst, kostet eine Fortsetzung; eine kurze
        // Antwort endet von selbst. Alle Agentenlaeufe kommen hier an.
        max_tokens: Some(crate::agentenwahl::agent_antwortlaenge(
            max_tokens,
            modell.kontext(&[]).map(|s| s.grenze),
        )),
        melder,
    }
    .fahren_mit_verlauf(&mit_kontext(ruestung, auftrag), verlauf);
    modell.aktion_beenden();

    let (verlauf, antwort) = verlauf_aus(&erg.nachrichten);
    Ausgang {
        verlauf,
        antwort,
        nachrichten: erg.nachrichten,
        ende: erg.ende,
        sekunden: anfang.elapsed().as_secs_f64(),
        saat,
    }
}

/// Zerlegt die Nachrichten in den Verlauf und die Schlussantwort.
pub fn verlauf_aus(
    nachrichten: &[crate::tuerklient::Nachricht],
) -> (Vec<Schritt>, Option<String>) {
    let mut aus = Vec::new();
    let mut letzte: Option<String> = None;
    for n in nachrichten {
        match n.role.as_str() {
            "assistant" => {
                // ⚑ **Zerlegt wird mit demselben Werkzeug wie im
                // laufenden Strom**, und das ist der ganze Grund, warum
                // es hier steht: Zwei Lesarten derselben Antwort liefen
                // auseinander, und die Anzeige zeigte je nach Weg
                // etwas anderes.
                let (denken, prosa) = denken_und_prosa(&n.content);

                let rufe = crate::werkzeug::vorschlaege(&n.content);
                if rufe.is_empty() {
                    // ⚑ Auch eine Schlussantwort kann eine Ueberlegung
                    // vor sich haben; sie gehoert in ihre Klappe und
                    // nicht in die Antwort.
                    if !denken.is_empty() {
                        aus.push(Schritt::Denken(denken));
                    }
                    if !prosa.is_empty() {
                        letzte = Some(prosa);
                    }
                    continue;
                }
                if !denken.is_empty() {
                    aus.push(Schritt::Denken(denken));
                }
                let dazwischen = eine_zeile(&prosa, 200);
                if !dazwischen.is_empty() {
                    aus.push(Schritt::Plan(dazwischen));
                }
                for r in &rufe {
                    match r {
                        Ok(v) => aus.push(Schritt::Aufruf {
                            name: v.name.clone(),
                            argumente: kurzform(&v.arguments),
                            voll: volltext_der_argumente(&v.arguments),
                        }),
                        Err(u) => aus.push(Schritt::Unlesbar(u.roh.clone())),
                    }
                }
            }
            "tool" => aus.push(Schritt::Ergebnis(bis_zur_grenze(&n.content, VOLLTEXT_GRENZE))),
            _ => {}
        }
    }
    if let Some(t) = &letzte {
        aus.push(Schritt::Antwort(t.clone()));
    }
    (aus, letzte)
}

/// Ueberlegung und Prosa einer Modellantwort, getrennt.
///
/// ⚑ **Ueber denselben Zerleger wie der laufende Strom.** Eine zweite
/// Lesart derselben Antwort liefe auseinander, und die Anzeige zeigte
/// je nach Weg etwas anderes.
///
/// ⚑ **Ein fertiger Text sagt selbst, ob er im Denkblock begann**
/// (Fund 431, 2026-09-22). Vorlagen wie `ChatMlDenkblock` oeffnen
/// `<think>` in der Aufforderung; das Modell schreibt dann nur noch das
/// schliessende `</think>`. Ein wohlgeformter Strom traegt das Oeffnen
/// **vor** dem Schliessen, also heisst ein `</think>` ohne ein `<think>`
/// davor genau eines: Der Block stand beim ersten Zeichen schon offen.
///
/// ⚠️ **Das geht hier und im laufenden Strom nicht.** Dort ist das
/// Schliessen noch nicht eingetroffen, und wer auf es wartet, hat die
/// Ueberlegung laengst als Antworttext ausgegeben. Der Strom bekommt
/// die Auskunft deshalb von der Vorlage (`Vorlage::oeffnet_denkblock`),
/// nicht aus dem Text. **Zwei Wege, dieselbe Antwort**, und genau
/// deshalb steht hier, warum sie verschieden fragen duerfen.
pub fn denken_und_prosa(inhalt: &str) -> (String, String) {
    let schliesst = inhalt.find("</think>");
    let oeffnet = inhalt.find("<think>");
    let begann_im_denken = match (schliesst, oeffnet) {
        (Some(_), None) => true,
        (Some(z), Some(a)) => z < a,
        (None, _) => false,
    };
    let mut z = crate::textstrom::Zerleger::neu_im_denken(begann_im_denken);
    let mut stuecke = z.schluck(inhalt);
    stuecke.extend(z.abschluss());
    let sammeln = |waehle: fn(&crate::textstrom::Stueck) -> Option<&str>| -> String {
        stuecke.iter().filter_map(waehle).collect::<String>().trim().to_string()
    };
    (
        sammeln(|s| match s {
            crate::textstrom::Stueck::Denken(t) => Some(t.as_str()),
            _ => None,
        }),
        sammeln(|s| match s {
            crate::textstrom::Stueck::Text(t) => Some(t.as_str()),
            _ => None,
        }),
    )
}

/// Der Text einer Antwort **ohne** die Werkzeugaufrufe darin.
///
/// ⚑ Geschnitten wird an denselben Marken, an denen
/// `werkzeug::vorschlaege` liest; alles andere waere eine zweite,
/// abweichende Lesart derselben Antwort.
pub fn ohne_aufrufe(t: &str) -> String {
    let mut aus = String::new();
    let mut rest = t;
    while let Some(a) = rest.find("<tool_call>") {
        aus.push_str(&rest[..a]);
        rest = match rest[a..].find("</tool_call>") {
            Some(e) => &rest[a + e + "</tool_call>".len()..],
            None => "",
        };
    }
    aus.push_str(rest);
    eine_zeile(&aus, 200)
}

/// Argumente in einer Zeile, ohne die JSON-Klammern.
pub fn kurzform(a: &serde_json::Value) -> String {
    let Some(o) = a.as_object() else { return eine_zeile(&a.to_string(), 80) };
    o.iter()
        .map(|(k, v)| {
            let w = v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string());
            format!("{k}={}", eine_zeile(&w, 40))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// **Wie viele Zeichen eines Befehls oder einer Werkzeugantwort die Anzeige
/// bekommt.**
///
/// ⚑ **Eine Grenze und kein Volltext um jeden Preis.** Das Fenster legt
/// seine Gespraeche im Browserspeicher ab, und der fasst wenige Megabyte;
/// ein Werkzeug, das eine grosse Datei liest, fuellte ihn mit einer
/// einzigen Antwort. Was darueber hinausgeht, steht mit Vermerk da.
pub const VOLLTEXT_GRENZE: usize = 4000;

/// Die Argumente eines Aufrufs als eingerucktes JSON, bis zur Grenze.
pub fn volltext_der_argumente(a: &serde_json::Value) -> String {
    bis_zur_grenze(&serde_json::to_string_pretty(a).unwrap_or_else(|_| a.to_string()), VOLLTEXT_GRENZE)
}

/// Text mit allen Zeilen, aber hoechstens `n` Zeichen, mit Vermerk.
pub fn bis_zur_grenze(t: &str, n: usize) -> String {
    let zeichen = t.chars().count();
    if zeichen <= n {
        return t.to_string();
    }
    let vorn: String = t.chars().take(n).collect();
    format!("{vorn}\n… ({} Zeichen mehr)", zeichen - n)
}

/// Text auf eine Zeile und auf `n` Zeichen, mit sichtbarer Kuerzung.
///
/// ⚑ **Gezaehlt wird in Zeichen und nicht in Bytes.** Ein Schnitt
/// mitten durch eine Mehrbytefolge erzeugte ein Ersatzzeichen, das im
/// Text gar nicht steht.
pub fn eine_zeile(t: &str, n: usize) -> String {
    let flach: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if flach.chars().count() <= n {
        return flach;
    }
    let gekuerzt: String = flach.chars().take(n).collect();
    format!("{gekuerzt}…")
}

#[cfg(test)]
mod anzeige {
    use super::*;

    /// ⚑ **Gezaehlt wird in Zeichen, nicht in Bytes.** Ein Umlaut ist
    /// zwei Bytes; wer nach Bytes schneidet, trifft irgendwann die
    /// Mitte einer Folge und schreibt ein Ersatzzeichen hin, das im
    /// Text nicht steht.
    #[test]
    fn gekuerzt_wird_nach_zeichen() {
        let t = "ä".repeat(50);
        let aus = eine_zeile(&t, 10);
        assert_eq!(aus.chars().count(), 11, "zehn Zeichen und das Kuerzungszeichen");
        assert!(!aus.contains('\u{FFFD}'), "eine Mehrbytefolge wurde zerschnitten");
    }

    #[test]
    fn der_text_neben_dem_aufruf_bleibt() {
        let t = "Ich sehe zuerst nach. <tool_call>{\"name\":\"x\"}</tool_call> Danach mehr.";
        assert_eq!(ohne_aufrufe(t), "Ich sehe zuerst nach. Danach mehr.");
    }

    #[test]
    fn ohne_aufruf_bleibt_alles() {
        assert_eq!(ohne_aufrufe("nur Text"), "nur Text");
    }

    /// ⚑ Eine abgeschnittene Marke darf nicht den Rest verschlucken
    /// **und** nicht in eine Endlosschleife laufen.
    #[test]
    fn eine_offene_marke_endet() {
        assert_eq!(ohne_aufrufe("davor <tool_call>{\"name\""), "davor");
    }

    #[test]
    fn kurzes_bleibt_ganz() {
        assert_eq!(eine_zeile("kurz", 40), "kurz");
    }

    /// Zeilenumbrueche einer Werkzeugantwort duerfen die Uebersicht
    /// nicht sprengen.
    #[test]
    fn mehrere_zeilen_werden_eine() {
        assert_eq!(eine_zeile("a\n  b\n\nc", 40), "a b c");
    }

    #[test]
    fn argumente_werden_lesbar() {
        let a = serde_json::json!({"pfad": "unter/x.txt", "inhalt": "kurz"});
        let k = kurzform(&a);
        assert!(k.contains("pfad=unter/x.txt"), "{k}");
        assert!(k.contains("inhalt=kurz"), "{k}");
    }

    /// ⚑ Ein langes Argument wird gekuerzt und nicht weggelassen: Wer
    /// eine Datei schreibt, will sehen **welche**, nicht den Inhalt.
    #[test]
    fn ein_langes_argument_wird_gekuerzt() {
        let a = serde_json::json!({"inhalt": "x".repeat(200)});
        assert!(kurzform(&a).chars().count() < 60);
    }
}

#[cfg(test)]
mod denkschritte {
    use super::*;

    fn nachricht(rolle: &str, inhalt: &str) -> crate::tuerklient::Nachricht {
        crate::tuerklient::Nachricht {
            role: rolle.to_string(),
            content: inhalt.to_string(),
        }
    }

    /// ⛔️ **Der gemeldete Fehler vom 2026-09-22** (Fund 431).
    ///
    /// Beim hybriden 35B oeffnet die **Aufforderung** den Denkblock, das
    /// Modell sendet nur noch `</think>`. Die ganze Ueberlegung stand
    /// damit als Antworttext im Fenster, samt Entwuerfen und
    /// Selbstgespraech, statt in einer Klappe.
    #[test]
    fn ein_schliessendes_ohne_oeffnendes_heisst_der_block_stand_offen() {
        let (denken, prosa) =
            denken_und_prosa("Ich pruefe die Frage.</think>Hallo! Mein Wissen reicht weit.");
        assert_eq!(denken, "Ich pruefe die Frage.");
        assert_eq!(prosa, "Hallo! Mein Wissen reicht weit.");
    }

    /// ⚑ **Die Gegenprobe: ein wohlgeformter Text darf sich NICHT
    /// anders verhalten.** Steht das Oeffnen vor dem Schliessen, gilt
    /// die gewoehnliche Lesart. Ohne diese Probe koennte die neue Regel
    /// jeden Text als Denkblock lesen und niemandem fiele es auf.
    #[test]
    fn ein_wohlgeformter_text_wird_unveraendert_gelesen() {
        let (denken, prosa) = denken_und_prosa("<think>Kurz ueberlegt.</think>Die Antwort.");
        assert_eq!(denken, "Kurz ueberlegt.");
        assert_eq!(prosa, "Die Antwort.");
    }

    /// ⚑ **Und ein Text ohne jede Marke bleibt ganz Antwort.**
    #[test]
    fn ein_text_ohne_marken_ist_ganz_antwort() {
        let (denken, prosa) = denken_und_prosa("Schlicht geantwortet.");
        assert_eq!(denken, "");
        assert_eq!(prosa, "Schlicht geantwortet.");
    }

    /// 📌 **Der gemeldete Fehler vom 2026-09-10.**
    ///
    /// Die Ueberlegung stand als Zeile in der Befehlsliste, weil
    /// `ohne_aufrufe` nur die Werkzeugaufrufe herausschnitt und den
    /// Denkblock stehen liess. **Sie ist kein Befehl.**
    #[test]
    fn die_ueberlegung_ist_kein_befehl() {
        let inhalt = "<think>Ich muss das Verzeichnis lesen.</think>Ich sehe nach. \
                      <tool_call>{\"name\":\"verzeichnis\",\"arguments\":{}}</tool_call>";
        let (verlauf, _) = verlauf_aus(&[nachricht("assistant", inhalt)]);

        let denken: Vec<_> = verlauf
            .iter()
            .filter_map(|s| match s {
                Schritt::Denken(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(denken, ["Ich muss das Verzeichnis lesen."], "das Denken fehlt als eigener Schritt");

        for s in &verlauf {
            if let Schritt::Plan(t) = s {
                assert!(
                    !t.contains("Ich muss das Verzeichnis lesen"),
                    "die Ueberlegung steht immer noch im Plan: {t}"
                );
                assert_eq!(t, "Ich sehe nach.");
            }
        }
    }

    /// ⚑ **Nach einem Werkzeugaufruf ist es ein NEUER Block.**
    ///
    /// Das Modell faengt dort neu an zu ueberlegen; zwei Ueberlegungen
    /// in einer Klappe waeren die Behauptung, es sei ein Gedankengang
    /// gewesen.
    #[test]
    fn nach_dem_werkzeug_beginnt_eine_neue_ueberlegung() {
        let verlauf = vec![
            nachricht("assistant", "<think>Erst nachsehen.</think><tool_call>{\"name\":\"zeit\",\"arguments\":{}}</tool_call>"),
            nachricht("tool", "12:00"),
            nachricht("assistant", "<think>Jetzt kann ich antworten.</think>Es ist zwölf."),
        ];
        let (schritte, antwort) = verlauf_aus(&verlauf);

        let denken: Vec<_> = schritte
            .iter()
            .filter_map(|s| match s {
                Schritt::Denken(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            denken,
            ["Erst nachsehen.", "Jetzt kann ich antworten."],
            "die beiden Ueberlegungen sind nicht getrennt"
        );

        // ⚑ Und die zweite steht **nach** dem Ergebnis, nicht davor.
        let i = schritte.iter().position(|s| matches!(s, Schritt::Ergebnis(_))).expect("Ergebnis");
        let j = schritte
            .iter()
            .rposition(|s| matches!(s, Schritt::Denken(_)))
            .expect("zweite Ueberlegung");
        assert!(i < j, "die zweite Ueberlegung steht vor dem Werkzeugergebnis");

        assert_eq!(antwort.as_deref(), Some("Es ist zwölf."), "die Antwort traegt das Denken mit");
    }

    /// ⚑ **Befehl und Werkzeugantwort kommen vollstaendig an**, bis zur
    /// Anzeigegrenze, mit allen Zeilen (Auftrag des Projektinhabers,
    /// 2026-09-14: aufklappen, was genau gerufen wurde und was zurueckkam).
    #[test]
    fn befehl_und_antwort_kommen_vollstaendig_an() {
        let lang = format!("Zeile 1\nZeile 2\n{}", "x".repeat(VOLLTEXT_GRENZE));
        let verlauf = vec![
            nachricht("assistant", "<tool_call>{\"name\":\"read_file\",\"arguments\":{\"path\":\"src/main.rs\",\"bis\":40}}</tool_call>"),
            nachricht("tool", &lang),
        ];
        let (schritte, _) = verlauf_aus(&verlauf);
        let Some(Schritt::Aufruf { voll, .. }) = schritte.iter().find(|s| matches!(s, Schritt::Aufruf { .. })) else {
            panic!("kein Aufruf: {schritte:?}");
        };
        assert!(voll.contains("\"path\": \"src/main.rs\"") && voll.contains('\n'), "eingeruecktes JSON: {voll}");
        let Some(Schritt::Ergebnis(text)) = schritte.iter().find(|s| matches!(s, Schritt::Ergebnis(_))) else {
            panic!("kein Ergebnis");
        };
        assert!(text.starts_with("Zeile 1\nZeile 2\n"), "die Zeilen bleiben");
        assert!(text.ends_with("… (16 Zeichen mehr)"), "{}", &text[text.len() - 40..]);
        assert_eq!(bis_zur_grenze("kurz", 10), "kurz");
        assert_eq!(bis_zur_grenze("äöüäöü", 3), "äöü\n… (3 Zeichen mehr)", "in Zeichen, nicht in Bytes");
    }

    /// ⚑ **Und eine Antwort ohne Denkblock bleibt, was sie war.**
    #[test]
    fn ohne_denkblock_aendert_sich_nichts() {
        let (schritte, antwort) = verlauf_aus(&[nachricht("assistant", "Schlicht geantwortet.")]);
        assert_eq!(antwort.as_deref(), Some("Schlicht geantwortet."));
        assert!(
            !schritte.iter().any(|s| matches!(s, Schritt::Denken(_))),
            "es wurde eine Ueberlegung erfunden"
        );
    }
}
