//! `myl`, das Bedieninstrument fuer den lokalen Betrieb (CLIENT 0.3).
//!
//! # ⚑ Warum ein Kommandozeilenwerkzeug vor der Oberflaeche
//!
//! **Die Oberflaeche soll dieselben Unterbefehle rufen wie dieses
//! Werkzeug, ohne eigene Logik.** Dann muessen die Unterbefehle zuerst
//! da sein. Eine Oberflaeche, die noch
//! nichts zu rufen hat, waere eine leere Huelle, und sie zoege
//! `wry`, `tao` und die WebKit-Bindungen herein, bevor irgendetwas
//! funktioniert.
//!
//! ⚑ **Dieses Werkzeug ist deshalb nicht der Vorlaeufer der Oberflaeche,
//! sondern ihr Inhalt.** Was hier steht, ruft Tauri spaeter auf.

use myl_client::einstellungen::Einstellungen;
use myl_client::Oertlichesmodell;

/// **Die Hilfe, mit den Feldern fuer `setzen` aus der Feldtabelle.**
///
/// 📌 **Die Liste stand bis zum 2026-09-28 von Hand im Text** und nannte
/// weder `agent.web_recherche` noch die Blick-Schalter, dafuer ein
/// `kap.beschleuniger`, das es in der Tabelle nicht gibt. Ein Nutzer, dessen
/// Agent „keinen Internetzugriff" hatte, fand den Schalter deshalb auch hier
/// nicht. Jetzt kommt sie aus `einstellungen::FELDER`, also von dort, wo
/// `setzen` sie auch prueft.
fn hilfe() -> String {
    let namen: Vec<&str> = myl_client::einstellungen::FELDER.iter().map(|f| f.name).collect();
    let mut zeilen = Vec::new();
    for gruppe in namen.chunks(3) {
        let z: Vec<String> = gruppe.iter().map(|n| format!("{n:<24}")).collect();
        zeilen.push(format!("  {}", z.join("").trim_end()));
    }
    HILFE.replace("{FELDER}", &zeilen.join("\n"))
}
use myl_local_agent::{Modellweg, Nachricht};

const HILFE: &str = "\
myl: lokaler Betrieb von Myelith

  myl ort                         Wo dieses Repositorium liegt
  myl frage <artefakt> <text>     Eine Frage an das lokale Modell
  myl fragen [artefakt] --datei P --aus Q
                                  Viele Fragen ohne Werkzeuge, Modell einmal geladen (JSONL, fortsetzbar)
  myl modell <artefakt>           Was in einem Artefakt steht
  myl agent [artefakt] <auftrag>  Die Agentenschleife, lokal
  myl sitzung [artefakt]          Viele Auftraege, Modell einmal geladen
  myl sitzung --tuer HOST:PORT [--agent NAME] [--nachkauf WALLET [--vorrat RUNDEN]]
                                  Dasselbe, das Modell im Netz, bezahlt mit der Vollmacht des Agenten;
                                  mit --nachkauf kauft der Klient Credits nach, hoechstens bis zum Rest des Sitzungsbudgets
  myl auftraege [artefakt] A B    Mehrere Auftraege NEBENLAEUFIG
  myl loop [ziel]                 Ein Vorhaben in Runden verfolgen (ohne Ziel: fortsetzen)
  myl tasks [add ZIEL [--abnahme BEFEHL]|abnahme ID BEFEHL|resume ID|pause ID|confirm ID|rework ID WO|answer ID TEXT]
                                  Die Tasks des Loops; confirm nimmt ein vorgelegtes Ergebnis ab, rework gibt es zurueck
  myl module                      Die Module: geprueft oder warum nicht, und was das eingestellte mitbringt
  myl skills [neu NAME]           Skills: wo sie liegen, was da ist; neu legt einen aus der Vorlage an
  myl anhaenge [--aufraeumen]     Angehaengte Dateien: was liegt, und weg damit
  myl sinne [datei|--sprich TEXT] Sehen, Hoeren, Sprechen: was geht, und eine Probe
  myl bild <datei> [--frage TEXT] [--genau]   Ein Bild in Worte fassen
  myl buch <datei> [--ziel ORDNER] [--modell ARTEFAKT]   Aus einem Werk wird ein Skill
  myl scan --auftrag <datei>      Gescannte Seiten und Abbildungen lesen (fuer myl buch)
  myl plan [artefakt]             Wie der Dispatcher diese Maschine belegen wuerde: Agent, Sehen, Hoeren
  myl eichen [artefakt]           Misst, was Agent, Sehen und Hoeren hier wirklich belegen (fuer den Plan)
  myl kennzeichen <datei.wav>     Prueft, ob eine Tondatei als KI-erzeugt gekennzeichnet ist
  myl verlauf [<von> <bis>]       Der Mitschnitt: Uebersicht oder Zeilen
  myl schlafen [ordner] [--ohne-modell] [--tag N]
                                  Der Schlaf jetzt: Gedaechtnis des Ordners ordnen, Vorhaben vordenken
  myl gedaechtnis [ordner] [suchtext] [--vergessen NR] [--auftrag TEXT]
                                  Das Gedaechtnis des Ordners: was es weiss, Suche, eine Erinnerung vergessen
  myl mining [start [--ort PFAD] [--volumen GIB] [--kerne N] [--gewichte]|stop]
                                  Mining: Stand, starten (Knoten laeuft weiter), beenden
  myl mining einstieg [ADRESSE|DATEI|aus]
  myl mining netz [probe|test-int4]
                                  Wohin der Knoten beitritt (etwa einstieg.txt des Probenetzes)
  myl mining stimmsatzzeile [GEWICHT]
                                  Die eigene Zeile fuer den Startsatz eines Netzes (Vorgabe 100),
                                  mit dem Konsensschluessel, mit dem dieser Knoten unterschreibt
  myl wallet [neu NAME|wiederherstellen NAME|waehle NAME|verlauf NAME]
                                  Testwallets: Liste, neu (12 Woerter nach BIP-39), aus Woertern, auswaehlen
  myl wallet credits NAME MYL | sitzung NAME AGENT [BUDGET] [EPOCHEN] | widerrufen NAME SITZUNG
  myl wallet ueberweisen NAME EMPFAENGER MYL [--ja]   zeigt erst, was unterschrieben wird
                                  Bezahlen: Credits kaufen, Sitzung mit Vollmacht fuer einen Agenten, Widerruf
  myl wallet oeffentlich NAME | beobachten NAME SCHLUESSEL
                                  Kaltes Konto: den oeffentlichen Schluessel zeigen, ein Wallet nur aus ihm
                                  anlegen (taugt als Auszahlungskonto; ueberweisen schreibt dann einen Auftrag)
  myl wallet unterschreiben NAME AUFTRAG | einreichen UNTERSCHRIFT
                                  Den Auftrag auf dem Geraet mit dem Schluessel unterschreiben, am Netz einreichen
  myl frage --tuer HOST:PORT --agent NAME TEXT
                                  Eine Frage ueber die Tuer eines Knotens, mit der Vollmacht des Agenten
  myl einstellungen               Zeigt die Einstellungen
  myl setzen <feld> <wert>        Aendert eine Einstellung

⚑ Steht in den Einstellungen ein Artefakt, darf es weggelassen werden.

Felder fuer `setzen`:
{FELDER}

Schalter fuer `frage`:
  --token N       Hoechstzahl erzeugter Token (Vorgabe 4096; der Agent nimmt nie weniger als 4000, mit grossem Kontext bis 8192)
  --denken        Denkmodus an (Vorgabe aus, siehe unten)
  --ohne-denken   Denkmodus aus, auch wenn die Einstellung ihn anschaltet
  --saat N        Mit dieser Saat ziehen; gleiche Saat, gleiche Antwort (Vorgabe: neu je Aktion)
  --gierig        Das wahrscheinlichste Token nehmen, statt zu ziehen

Schalter fuer `agent`, `sitzung` und `auftraege`, zusaetzlich zu denen
von `frage`:
  --schritte N    Hoechstzahl der Schritte
  --nur-verankert Sperrt die Dateiwerkzeuge fuer diesen Lauf, s.u.
  --chat          Nur `agent`: der Zuschnitt des Gespraechsfensters,
                  also Werkzeuge nur auf dem Anhangordner, dazu die
                  Web-Recherche, falls `agent.web_recherche` an ist
  --wurzel P      Haengt P ein, nur fuer diesen Lauf
  --schreiben     Erlaubt Schreiben, nur fuer diesen Lauf
  --roh           Der volle Nachrichtenverlauf statt der Kurzform
  --deutsch       Werkzeuge deutsch ansagen (Vergleichsschalter, s.u.)
  --werkzeuge S   `Base` (Vorgabe) oder `Advanced`, s.u.
  --kiste P       Werkzeugkiste aus dem Ordner P, nur fuer diesen Lauf
  --skills P      Skills zusaetzlich aus dem Ordner P (vor allen anderen), nur fuer diesen Lauf
  --datei P       Nur `auftraege` (je Zeile ein Auftrag) und `fragen` (je Zeile JSON mit `id` und `text`)
  --aus Q         Nur `fragen`: die Antwortdatei (JSONL); schon beantwortete Kennungen werden uebersprungen

⚑ Bei `auftraege` teilen sich alle Unteragenten EIN geladenes Modell,
und das Kernbudget aus `kap.kerne` wird durch ihre Zahl geteilt: Sonst
wollte jeder alle Kerne, und sie naehmen sie sich gegenseitig weg.

⚑ **Die Werkzeugkiste ist ein Ordner.** `agent.kistenordner` sagt
welcher; ohne Angabe der mitgelieferte `Base`-Ordner unter
`AGENT_LAYER/local-toolkits`. Sein **Name** ist der Name der Kiste und sagt
zugleich, welche eingebauten Werkzeuge dazukommen: `Base` die fuenf
Dateiwerkzeuge, `Advanced` zusaetzlich `run_command` und die drei
Werkzeuge fuer den Mitschnitt, ein anderer Name
`Base`. Bis zum 2026-09-15 stand daneben eine eigene Auswahl; zwei
Angaben fuer dieselbe Sache laufen auseinander.

⛔️ `run_command` fuehrt einen Shell-Befehl aus und haelt die
Einhaengegrenze **nicht** ein, die jedes Dateiwerkzeug einhaelt. Wer
einen Ordner `Advanced` nennt, bekommt es; das ist eine Entscheidung und
keine Panne.

⚑ Was als Manifest im Ordner liegt (JSON mit name, beschreibung,
parameter, befehl), bekommt das Modell zusaetzlich angesagt, ohne
Neubau. Ein solches Werkzeug laeuft ueber die Shell und braucht deshalb
die Schreiberlaubnis.

⚑ `--werkzeuge` ueberstimmt die eingebaute Auswahl fuer einen einzelnen
Lauf, `Base` oder `Advanced`.

⚑ `--deutsch` ist ein Vergleichsschalter und keine Einstellung. Die
Werkzeuge werden dem Modell sonst in genau der Form angesagt, auf die
es geschliffen wurde: englische Namen und der Wortlaut aus seiner
eigenen Vorlage. Die deutsche Fassung war bis zum 2026-09-09 die
einzige und steht nur noch da, damit die Agentenprobe beide messen
kann. Sie verschwindet, sobald der Vergleich gefallen ist.

⚑ Die Dateiwerkzeuge gibt es erst mit `agent.wurzel`, und sie sind
lokal, also bezeugt und nicht nachrechenbar. **Das eingehaengte
Verzeichnis ist die Zustimmung**, und ob geschrieben werden darf, sagt
`agent.schreiben`; welche Werkzeuge es ueberhaupt gibt, sagt die
Werkzeugkiste. `--nur-verankert` sperrt sie fuer einen einzelnen Lauf,
etwa zum Vergleichen.

📌 Bis zum 2026-09-11 war es umgekehrt: Ein Schalter `agent.bezeugtes`
musste erst gesetzt werden, sonst standen die Dateiwerkzeuge zwar in
der Ansage und liefen nicht. **Zwei Erlaubnisse fuer dieselbe Sache
sind eine zu viel**, und die zweite steht immer da, wenn jemand den
Fehler woanders sucht.

⚑ Der Denkmodus ist ausgeschaltet, weil ein Harness Werkzeugaufrufe
will und keine Ueberlegung, und weil jedes Denktoken dieselbe
Rechenzeit kostet wie ein Antworttoken.
";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // ⚑ **Meldungen ueber die Karten als Saetze** (2026-12-16), wie in der
    //   Konsole, auf der Fehlerausgabe.
    myl_client::kartentext::ziel_setzen(Some(std::sync::Arc::new(|m: &myl_client::kartentext::Kartenmeldung| {
        use myl_client::kartentext::Kartentext;
        match myl_client::kartentext::text(m) {
            Kartentext::Taetigkeit(t) => eprintln!("[myl] {t} …"),
            Kartentext::Zeile(t) => eprintln!("[myl] {t}"),
            Kartentext::Warnung(t) => eprintln!("[myl] ⚠️ {t}"),
            Kartentext::Nichts => {}
        }
    })));
    // ⛔️ **Wo ein Modell antwortet, steht vorher, dass es eines ist**
    //   (Art. 50 Abs. 1 KI-Verordnung), auf der Fehlerausgabe, damit die
    //   Antwort auf der Standardausgabe unberuehrt bleibt.
    if matches!(args.get(1).map(String::as_str), Some("frage" | "fragen" | "agent" | "sitzung" | "loop")) {
        let e = myl_client::Einstellungen::lesen(&myl_client::Einstellungen::vorgabepfad()).unwrap_or_default();
        eprintln!("{}", myl_client::kennzeichnung::zeile(e.oberflaeche.sprache));
        // ⚑ Der Debug-Log folgt der Einstellung `debug.log` (2026-10-12).
        e.debug_anwenden("myl", &format!("myl {} gestartet", args[1]));
    }
    let code = myl_hauptteil(&args);
    myl_local_agent::debuglog::setzen(false, "myl", "myl beendet");
    std::process::exit(code);
}

/// Der Befehl selbst; `main` umgibt ihn mit Kennzeichnung und Debug-Log.
fn myl_hauptteil(args: &[String]) -> i32 {
    match args.get(1).map(String::as_str) {
        Some("frage") => frage(&args[2..]),
        Some("fragen") => fragen(&args[2..]),
        Some("modell") => modell(&args[2..]),
        Some("agent") => agent(&args[2..]),
        Some("sitzung") => sitzung(&args[2..]),
        Some("auftraege") => auftraege(&args[2..]),
        Some("loop") => schleife(&args[2..]),
        Some("tasks") => tasks_befehl(&args[2..]),
        Some("module") => module_befehl(),
        Some("ort") => ort(),
        Some("einstellungen") => einstellungen(),
        Some("verlauf") => verlauf(&args[2..]),
        Some("schlafen") => schlafen(&args[2..]),
        Some("gedaechtnis") => gedaechtnis(&args[2..]),
        Some("skills") => skills(&args[2..]),
        Some("anhaenge") => anhaenge(&args[2..]),
        Some("sinne") => sinne(&args[2..]),
        Some("bild") => bild(&args[2..]),
        Some("scan") => scan(&args[2..]),
        Some("buch") => buch(&args[2..]),
        Some("plan") => plan_befehl(&args[2..]),
        Some("eichen") => eichen_befehl(&args[2..]),
        Some("kennzeichen") => kennzeichen(&args[2..]),
        Some("setzen") => setzen(&args[2..]),
        Some("mining") => mining(&args[2..]),
        Some("wallet") => wallet(&args[2..]),
        Some("getrennt") => getrennt(&args[2..]),
        // Die Hilfe ist hier eine Antwort und kein Fehler: Sie geht nach
        // stdout und gibt null zurueck.
        None | Some("--hilfe") | Some("-h") | Some("--help") | Some("hilfe") => {
            print!("{}", hilfe());
            0
        }
        // 📌 **Ein Tippfehler war bis hierher ein Erfolg.** Jeder
        // unbekannte Befehl fiel in denselben Zweig wie die Hilfe: Text
        // nach stdout, Rueckgabe null. Ein Skript, das `myl sitzng`
        // schreibt, bekam die Hilfe in seine Pipe und las daraus, alles
        // sei gutgegangen. Aufgefallen beim Bau der Startprobe fuer den
        // Freigabe-Job, die genau davon lebt, dass die Rueckgabe etwas
        // aussagt. Jetzt nach stderr und mit 2, wie es fuer einen
        // Aufruffehler ueblich ist.
        Some(unbekannt) => {
            eprintln!("myl: unbekannter Befehl `{unbekannt}`");
            eprint!("{}", hilfe());
            2
        }
    }
}

/// **Eine Frage über die Tür**: `--tuer HOST:PORT`, `--agent NAME` (seine
/// Vollmacht liegt bei den Wallets, aus einer eröffneten Sitzung).
/// Die Vollmacht des Agenten aus `--agent` (Vorgabe `agent`), wie
/// `myl wallet sitzung` sie abgelegt hat.
fn vollmacht_des_agenten(args: &[String]) -> Result<String, String> {
    let agent = args.iter().position(|a| a == "--agent").and_then(|j| args.get(j + 1)).cloned().unwrap_or_else(|| "agent".into());
    let datei = myl_client::bezahlen::agentenordner().join(format!("{agent}.vollmacht"));
    std::fs::read_to_string(&datei).map(|v| v.trim().to_string()).map_err(|_| {
        format!("keine Vollmacht für {agent} ({}); erst eine Sitzung eröffnen: myl wallet sitzung", datei.display())
    })
}

/// `HOST:PORT` hinter `--tuer`.
fn tuer_angabe(args: &[String], i: usize) -> Option<(String, u16)> {
    args.get(i + 1).and_then(|a| a.rsplit_once(':')).and_then(|(h, p)| Some((h.to_string(), p.parse::<u16>().ok()?)))
}

fn frage_ueber_die_tuer(args: &[String], i: usize, e: &Einstellungen) -> i32 {
    let Some((wirt, port)) = tuer_angabe(args, i) else {
        eprintln!("myl frage: --tuer erwartet HOST:PORT");
        return 2;
    };
    let vollmacht = match vollmacht_des_agenten(args) {
        Ok(v) => v,
        Err(f) => {
            eprintln!("myl frage: {f}");
            return 1;
        }
    };
    // Der Text ohne die Angaben zur Tür.
    let mut rest: Vec<String> = Vec::new();
    let mut k = 0;
    while k < args.len() {
        if matches!(args[k].as_str(), "--tuer" | "--agent" | "--token") {
            k += 2;
            continue;
        }
        rest.push(args[k].clone());
        k += 1;
    }
    let text = rest.join(" ");
    if text.trim().is_empty() {
        eprintln!("myl frage: es fehlt der Text");
        return 2;
    }
    if let Some(satz) = myl_client::schutzfilter::abweisen(&text, e.oberflaeche.sprache, "myl-frage") {
        eprintln!("{satz}");
        return 3;
    }
    let token = zahl(args, "--token").unwrap_or(e.modell.token) as u32;
    let klient = myl_local_agent::Tuerklient::neu(wirt, port, vollmacht);
    let anfang = std::time::Instant::now();
    match klient.chat("myelith", &[Nachricht::nutzer(text)], Some(token)) {
        Ok(a) => {
            println!("{}", myl_client::terminal::fuer_ausgabe(&a.text));
            eprintln!(
                "[myl] über die Tür: {} Token hinein, {} heraus, {:.1} s, Beleg {}{}",
                a.prompt_token,
                a.antwort_token,
                anfang.elapsed().as_secs_f64(),
                a.kennung,
                a.segment.map(|s| format!(", Segment {}", s.iter().take(8).map(|b| format!("{b:02x}")).collect::<String>())).unwrap_or_default()
            );
            0
        }
        Err(f) => {
            eprintln!("myl frage: die Tür antwortete nicht: {f:?}");
            1
        }
    }
}

/// **`myl mining`**: Stand, Start, Ende.
///
/// ⚑ **Von hier gestartet laeuft der Knoten weiter**, wenn `myl` endet:
/// Das ist der Weg fuer eine Maschine ohne Oberflaeche. Konsole und Fenster
/// beenden dagegen den Knoten, den sie gestartet haben, mit sich.
fn mining(args: &[String]) -> i32 {
    use myl_client::mining;
    let wert = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    match args.first().map(String::as_str) {
        None | Some("status") => match mining::zustand() {
            Some(mut z) => match mining::stand(&mut z) {
                Ok(s) => {
                    let jetzt = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    for zeile in mining::zusammenfassung(&z, &s, jetzt) {
                        println!("{zeile}");
                    }
                    0
                }
                Err(f) => {
                    eprintln!("myl mining: der Knoten antwortet nicht: {f}");
                    1
                }
            },
            None => {
                println!("Mining läuft nicht.");
                0
            }
        },
        Some("start") => {
            let e = Einstellungen::lesen(&Einstellungen::vorgabepfad()).unwrap_or_default();
            let orte = match myl_store_orte() {
                Ok(o) => o,
                Err(f) => {
                    eprintln!("myl mining: {f}");
                    return 1;
                }
            };
            let platten = mining::platten();
            let hw = myl_client::hardware::erheben(&myl_local_agent::ort::datenort());
            let werke = mining::werke(&hw, e.oberflaeche.sprache);
            let mut f = mining::Freigabe::vorschlag(&e, &orte, &platten, hw.kerne.max(1) as u32, &werke);
            if let Some(o) = wert("--ort") {
                let p = std::path::PathBuf::from(o);
                f.platte = p.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
                f.ordner = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            }
            if let Some(v) = wert("--volumen").and_then(|v| v.parse().ok()) {
                f.volumen_gib = v;
            }
            if let Some(k) = wert("--kerne").and_then(|v| v.parse().ok()) {
                f.kerne = k;
            }
            if args.iter().any(|a| a == "--gewichte") {
                f.gewichte = true;
            }
            // ⚑ Steht ein Wechsel des Auszahlungskontos an und liegt das alte
            //   als Keystore, braucht der Knoten dessen Unterschrift.
            if let (Some(alt), Some(neu)) = (myl_client::wallet::eingetragen(), myl_client::wallet::gewaehlt()) {
                if alt.name != neu.name {
                    if let Err(f) = entsperren_falls_noetig(&alt.name) {
                        eprintln!("myl mining: {f}");
                        return 1;
                    }
                }
            }
            match mining::starten(&f, "myl") {
                Ok(z) => {
                    println!("Mining läuft: Knoten {} unter {}, {} zugesagt.", z.pid, z.pfad.display(), mining::groesse_text(z.volumen_bytes));
                    0
                }
                Err(f) => {
                    eprintln!("myl mining: {f}");
                    1
                }
            }
        }
        Some("stop") => match mining::beenden() {
            Ok(true) => {
                println!("Mining beendet.");
                0
            }
            Ok(false) => {
                println!("Mining lief nicht.");
                0
            }
            Err(f) => {
                eprintln!("myl mining: {f}");
                1
            }
        },
        Some("stimmsatzzeile") => {
            let gewicht = match args.get(1).map(|g| g.parse::<u64>()) {
                None => 100,
                Some(Ok(g)) if g > 0 => g,
                _ => {
                    eprintln!("myl mining stimmsatzzeile: das Gewicht ist eine ganze Zahl ueber null");
                    return 2;
                }
            };
            match mining::stimmsatzzeile(gewicht) {
                Ok(zeile) => {
                    println!("{zeile}");
                    0
                }
                Err(f) => {
                    eprintln!("myl mining: {f}");
                    1
                }
            }
        }
        Some("netz") => {
            if let Some(name) = args.get(1) {
                if let Err(f) = mining::netz_setzen(name) {
                    eprintln!("myl mining: {f}");
                    return 1;
                }
            }
            let (netz, modell) = mining::gewaehltes_netz();
            println!("Netz: {netz} (Modell {modell})");
            0
        }
        Some("einstieg") => {
            let gesetzt = match args.get(1).map(String::as_str) {
                None => Ok(mining::einstieg()),
                Some("aus") => mining::einstieg_setzen(""),
                Some(angabe) => mining::einstieg_setzen(angabe),
            };
            let gesetzt = match gesetzt {
                Ok(g) => g,
                Err(f) => {
                    eprintln!("myl mining: {f}");
                    return 1;
                }
            };
            match gesetzt {
                Some(a) => println!("Einstieg: {a}"),
                None => println!("Kein Einstieg: Der Knoten erzeugt selbst und baut erst, wenn jemand zuhört."),
            }
            0
        }
        Some(anders) => {
            eprintln!("myl mining: unbekannt `{anders}`; status, start, stop, einstieg oder netz.");
            2
        }
    }
}

/// ⚑ **`myl getrennt <wallet> --gateway <adresse> --artefakt <ordner>
/// [--max-token N] [--credits N] [--epochen N] [--einstieg <miner>] "<prompt>"`** (getrennte
/// Kenntnis, 2026-12-05): Das Gateway kennt dich, sieht aber nur
/// Geheimtext; der Pod rechnet, kennt dich aber nicht. Beim ersten Mal wird
/// ein Kanal zu dem Gateway eröffnet (`--credits`, Vorgabe 4 096), danach
/// zahlt jede Frage aus ihm, Stück für Stück nach Erhalt.
fn getrennt(args: &[String]) -> i32 {
    let wert = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let ergebnis = (|| -> Result<String, String> {
        let name = args.first().ok_or("myl getrennt <wallet> --gateway <adresse> --artefakt <ordner> \"<prompt>\"")?;
        let prompt = args.last().filter(|p| !p.starts_with("--") && args.len() > 1).ok_or("kein Prompt")?;
        let gateway_hex = wert("--gateway").ok_or("--gateway <adresse> fehlt")?;
        let roh: Vec<u8> = (0..gateway_hex.len() / 2)
            .filter_map(|i| u8::from_str_radix(gateway_hex.get(2 * i..2 * i + 2)?, 16).ok())
            .collect();
        let gateway = myl_types::ids::Address::new(<[u8; 32]>::try_from(roh.as_slice()).map_err(|_| "--gateway: 64 Hexzeichen")?);
        let artefakt = std::path::PathBuf::from(wert("--artefakt").ok_or("--artefakt <ordner> fehlt (für die Zählung der Prompt-Token)")?);
        let max_token: u32 = wert("--max-token").map(|t| t.parse()).transpose().map_err(|_| "--max-token: Zahl")?.unwrap_or(64);
        let credits: u64 = wert("--credits").map(|t| t.parse()).transpose().map_err(|_| "--credits: Zahl")?.unwrap_or(4_096);
        let epochen: u64 = wert("--epochen").map(|t| t.parse()).transpose().map_err(|_| "--epochen: Zahl")?.unwrap_or(40);
        // ⚑ Den Einstieg selbst wählen (Entscheidung vom 2026-12-07): Den
        //   kann das Gateway nicht lenken, er braucht keine frische Stimme.
        let gewaehlt = match wert("--einstieg") {
            Some(h) => {
                let roh: Vec<u8> = (0..h.len() / 2).filter_map(|i| u8::from_str_radix(h.get(2 * i..2 * i + 2)?, 16).ok()).collect();
                Some(myl_types::ids::MinerId::new(<[u8; 32]>::try_from(roh.as_slice()).map_err(|_| "--einstieg: 64 Hexzeichen")?))
            }
            None => None,
        };
        let l = leitung(args)?;
        let prompt_token = myl_client::getrennt::prompt_token_zaehlen(&artefakt, prompt)?;
        let w = myl_client::wallet::laden(name)?;
        let epoche_jetzt = l.kontostand(&w.adresse)?.epoche;
        let mut kanal = match myl_client::getrennt::Kanalablage::laden(&w.adresse, &gateway) {
            // Ein abgelegter Kanal gilt nur, wenn er in der Kette steht (Fund 742).
            Some(k)
                if k.verfall > epoche_jetzt
                    && k.laenge.saturating_sub(k.offen) >= myl_types::inferenzauftrag::preis(prompt_token, u64::from(max_token))
                    && myl_client::getrennt::kanal_steht(&l, k.sitzung, gateway) =>
            {
                k
            }
            _ => {
                entsperren_falls_noetig(name)?;
                eprintln!("Eröffne einen Kanal zum Gateway mit {credits} Credits …");
                myl_client::getrennt::kanal_eroeffnen(&l, &w, gateway, credits, epochen)?
            }
        };
        let e = myl_client::getrennt::frage_stellen(&l, &mut kanal, prompt, prompt_token, max_token, gewaehlt)?;
        eprintln!(
            "getrennt: {} Token in {} Stücken, {} Credits bezahlt, Pod {}, Übergaben {}, Abweichungen des Gateways {}, im Kanal noch {}",
            e.token,
            e.stuecke,
            e.gezahlt,
            e.pod,
            e.uebergaben,
            e.abweichungen,
            kanal.laenge.saturating_sub(kanal.offen)
        );
        Ok(e.text)
    })();
    match ergebnis {
        Ok(t) => {
            println!("{t}");
            0
        }
        Err(f) => {
            eprintln!("myl getrennt: {f}");
            1
        }
    }
}

/// Die Leitung zum Knoten: aus `--relais ADDR --relaisausweis DATEI`, sonst
/// die des eigenen Mining-Knotens.
fn leitung(args: &[String]) -> Result<myl_client::bezahlen::Knotenleitung, String> {
    let wert = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    match (wert("--relais"), wert("--relaisausweis")) {
        (Some(a), Some(d)) => Ok(myl_client::bezahlen::Knotenleitung {
            adresse: a.parse().map_err(|_| format!("keine Adresse: {a}"))?,
            ausweis: myl_types::relais::ausweis_lesen(std::path::Path::new(&d)).map_err(|e| e.to_string())?,
        }),
        _ => myl_client::bezahlen::eigene_leitung(),
    }
}

/// MYL als Zahl mit Komma (`5` oder `0,5`) in Kleinstbeträge.
fn myl_betrag(t: &str) -> Result<u64, String> {
    let (ganz, rest) = t.split_once([',', '.']).unwrap_or((t, ""));
    let ganz: u64 = ganz.parse().map_err(|_| format!("kein Betrag: {t}"))?;
    let mut nach = rest.to_string();
    if nach.len() > 6 {
        return Err("höchstens sechs Nachkommastellen".into());
    }
    while nach.len() < 6 {
        nach.push('0');
    }
    let nach: u64 = nach.parse().map_err(|_| format!("kein Betrag: {t}"))?;
    ganz.checked_mul(1_000_000).and_then(|g| g.checked_add(nach)).ok_or_else(|| "Betrag zu groß".into())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn hex32(t: &str) -> Option<[u8; 32]> {
    if t.len() != 64 {
        return None;
    }
    let mut b = [0u8; 32];
    for (i, x) in b.iter_mut().enumerate() {
        *x = u8::from_str_radix(t.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(b)
}

/// Liest eine Zeile von der Eingabe, ohne Zeilenende.
fn zeile_lesen(frage: &str) -> Option<String> {
    use std::io::Write;
    print!("{frage}");
    let _ = std::io::stdout().flush();
    let mut z = String::new();
    std::io::stdin().read_line(&mut z).ok()?;
    Some(z.trim().to_string())
}

/// **Ein neues Wallet** (Festlegung des Projektinhabers, 2026-10-26): erst im
/// Netz suchen, dann die zwoelf Woerter, dann doppelt bestaetigen, erst dann
/// speichern. Wer abbricht, hat nichts angelegt.
fn wallet_neu(name: &str) -> Result<(), String> {
    use myl_client::wallet;
    use std::io::IsTerminal;
    wallet::name_pruefen(name)?;
    if !std::io::stdin().is_terminal() {
        return Err("Ein neues Wallet braucht ein Terminal: Die Wörter werden gezeigt und abgefragt.".into());
    }
    let e = wallet::entwerfen()?;
    let befund = wallet::im_netz_suchen(&e.adresse);
    println!("{}", befund.satz());
    if matches!(befund, wallet::Netzbefund::Bekannt { .. }) {
        return Err("Diese Adresse hat schon Spuren im Netz; es wird nichts angelegt.".into());
    }
    println!();
    println!("Dein Wiederherstellungsschlüssel (BIP-39, zwölf Wörter). Schreib sie in dieser");
    println!("Reihenfolge auf Papier; wer sie hat, hat das Wallet. Sie werden nie wieder gezeigt.");
    println!();
    for (i, w) in e.woerter().iter().enumerate() {
        println!("  {:>2}. {w}", i + 1);
    }
    println!();
    let ja = zeile_lesen("Hast du alle zwölf Wörter notiert? (ja/nein) ").unwrap_or_default();
    if !matches!(ja.to_lowercase().as_str(), "ja" | "j" | "yes" | "y") {
        return Err("Abgebrochen; es wurde nichts angelegt.".into());
    }
    // Die Woerter vom Schirm nehmen, bevor gefragt wird.
    print!("[2J[H");
    let (a, b) = e.abfrage();
    let wa = zeile_lesen(&format!("Zur Bestätigung: Wort {a}? ")).unwrap_or_default();
    let wb = zeile_lesen(&format!("Und Wort {b}? ")).unwrap_or_default();
    if !e.bestaetigt(&[(a, &wa), (b, &wb)]) {
        return Err("Die Wörter stimmen nicht; es wurde nichts angelegt. Neu beginnen mit: myl wallet neu".into());
    }
    let pw = neues_passwort()?;
    let w = wallet::speichern_mit(name, &e, pw.as_deref().map(String::as_str))?;
    println!("Wallet {} angelegt: {} Rohform {}", w.name, w.adresse_text(), w.adresse_hex());
    Ok(())
}

/// Fragt ohne Echo, wenn ein Terminal dran ist.
fn verdeckt_lesen(frage: &str) -> String {
    use std::io::IsTerminal;
    let terminal = std::io::stdin().is_terminal() && cfg!(unix);
    let stty = |a: &str| std::process::Command::new("stty").arg(a).stdin(std::process::Stdio::inherit()).status().is_ok_and(|s| s.success());
    let aus = terminal && stty("-echo");
    let z = zeile_lesen(frage).unwrap_or_default();
    if aus {
        stty("echo");
        println!();
    }
    z
}

/// `None`: ohne Passwort, also unverschluesselt wie bisher.
fn neues_passwort() -> Result<Option<zeroize::Zeroizing<String>>, String> {
    let p = zeroize::Zeroizing::new(verdeckt_lesen("Passwort für den Keystore (leer: unverschlüsselt): "));
    if p.is_empty() {
        println!("Ohne Passwort liegt der Schlüssel im Klartext. Nur für Spielgeld.");
        return Ok(None);
    }
    let q = zeroize::Zeroizing::new(verdeckt_lesen("Noch einmal: "));
    if *p != *q {
        return Err("Die Passwörter stimmen nicht überein; es wurde nichts angelegt.".into());
    }
    Ok(Some(p))
}

/// Oeffnet ein verschluesseltes Wallet, bevor unterschrieben wird.
fn entsperren_falls_noetig(name: &str) -> Result<(), String> {
    use myl_client::wallet;
    if wallet::ist_verschluesselt(name) && !wallet::ist_entsperrt(name) {
        let p = zeroize::Zeroizing::new(verdeckt_lesen(&format!("Passwort für „{name}“: ")));
        wallet::entsperren(name, &p)?;
    }
    Ok(())
}

/// **Ein Wallet aus zwoelf Woertern**, mit Suche im Netz.
fn wallet_wiederherstellen(name: &str) -> Result<(), String> {
    use myl_client::wallet;
    wallet::name_pruefen(name)?;
    let text = zeile_lesen("Die zwölf Wörter, durch Leerzeichen getrennt: ").unwrap_or_default();
    let e = wallet::aus_woertern(&text)?;
    println!("{}", wallet::im_netz_suchen(&e.adresse).satz());
    let pw = neues_passwort()?;
    let w = wallet::speichern_mit(name, &e, pw.as_deref().map(String::as_str))?;
    println!("Wallet {} wiederhergestellt: {} Rohform {}", w.name, w.adresse_text(), w.adresse_hex());
    Ok(())
}

/// **`myl wallet`**: Testwallets anlegen, auflisten, auswaehlen. Das
/// ausgewaehlte bekommt beim naechsten Start des Minings die Ertraege.
fn wallet(args: &[String]) -> i32 {
    use myl_client::{mining, wallet};
    let name = args.get(1).map(String::as_str).unwrap_or("");
    let ergebnis = match args.first().map(String::as_str) {
        None | Some("liste") => Ok(()),
        Some("neu") => wallet_neu(name),
        Some("verschluesseln") => {
            wallet::name_pruefen(name).and_then(|_| neues_passwort()).and_then(|p| match p {
                None => Err("Ohne Passwort gibt es nichts zu verschlüsseln.".to_string()),
                Some(p) => wallet::verschluesseln(name, &p).map(|_| {
                    println!("„{name}“ liegt jetzt als Keystore; die Klartextdatei ist entfernt.");
                    println!("Auf einer SSD und in Sicherungen kann sie wiederherstellbar bleiben. Wer das ausschließen will, legt ein neues Wallet an und zieht um.");
                }),
            })
        }
        Some("wiederherstellen") => wallet_wiederherstellen(name),
        Some("credits") => leitung(args).and_then(|l| {
            let w = wallet::laden(name)?;
            entsperren_falls_noetig(name)?;
            let betrag = myl_betrag(args.get(2).map(String::as_str).unwrap_or(""))?;
            myl_client::bezahlen::credits_kaufen(&l, &w, betrag).map(|z| println!("Credits gekauft ({z})."))
        }),
        Some("sitzung") => leitung(args).and_then(|l| {
            let w = wallet::laden(name)?;
            entsperren_falls_noetig(name)?;
            let agent = args.get(2).cloned().unwrap_or_else(|| "agent".into());
            // ⚑ **Seit Fund 711 kostet eine Anfrage Prompt und Ausgabe**, im
            //   Auftragslauf rund das Fünfundzwanzigfache: also das alte
            //   Budget von 10 000 mal 25, das Einzellimit ein Zehntel davon.
            let budget: u64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(myl_client::bezahlen::SITZUNGSBUDGET);
            let epochen: u64 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(20);
            myl_client::bezahlen::sitzung_eroeffnen(&l, &w, &agent, budget, budget.div_ceil(10).max(1), epochen).map(|s| {
                println!("Sitzung {} für {agent}: Budget {budget} Credits, bis Epoche {}.", hex(s.id.as_bytes()), s.gueltig_bis);
                println!("Die Vollmacht liegt unter {}.", myl_client::bezahlen::agentenordner().join(format!("{agent}.vollmacht")).display());
            })
        }),
        Some("ueberweisen") => leitung(args).and_then(|l| {
            let w = wallet::laden(name)?;
            entsperren_falls_noetig(name)?;
            let an = myl_types::adresstext::aus_text(args.get(2).map(String::as_str).unwrap_or(""), myl_types::adresstext::PRAEFIX_TESTNETZ).map_err(|f| format!("Empfänger: {f}"))?;
            let betrag = myl_betrag(args.get(3).map(String::as_str).unwrap_or(""))?;
            let v = myl_client::bezahlen::ueberweisung_vorschauen(&l, &w, an, betrag)?;
            // ⚑ CLIENT 7.12: Ein kaltes Wallet unterschreibt hier nicht; es
            //   schreibt den Auftrag für das Gerät mit dem Schlüssel.
            if wallet::ist_kalt(name) {
                let auftrag = myl_client::bezahlen::ueberweisung_als_auftrag(&v, wallet::oeffentlicher_schluessel(name)?)?;
                let datei = args
                    .iter()
                    .position(|a| a == "--datei")
                    .and_then(|i| args.get(i + 1))
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| std::path::PathBuf::from(format!("{name}-nonce{}.auftrag", auftrag.nonce)));
                std::fs::write(&datei, auftrag.als_text()).map_err(|e| format!("{}: {e}", datei.display()))?;
                println!("{}", auftrag.beschreibung());
                println!("Auftrag geschrieben: {}", datei.display());
                println!("Weiter auf dem Gerät mit dem Schlüssel: myl wallet unterschreiben <name> {}", datei.display());
                println!("Danach hier: myl wallet einreichen <unterschrift>");
                return Ok(());
            }
            println!("Überweisung, noch nicht unterschrieben:");
            println!("  von      {} ({})", myl_types::adresstext::als_text(&v.von, myl_types::adresstext::PRAEFIX_TESTNETZ), w.name);
            println!("  an       {}", myl_types::adresstext::als_text(&v.an, myl_types::adresstext::PRAEFIX_TESTNETZ));
            println!("  Betrag   {} MYL", mining::myl_text(v.betrag));
            println!("  Gebühr   {} MYL (höchstens {})", mining::myl_text(v.gebuehr), mining::myl_text(v.max_gebuehr));
            if v.aufschlag > 0 {
                println!("  Aufschlag {} MYL (neues Konto, einmal)", mining::myl_text(v.aufschlag));
            }
            println!("  danach   {} MYL", mining::myl_text(v.guthaben - v.betrag - v.gebuehr - v.aufschlag));
            println!("  Nonce    {}", v.nonce());
            println!("  Netz     {}", &hex(v.netzwert().as_bytes())[..16]);
            let ja = args.iter().any(|a| a == "--ja")
                || zeile_lesen("Unterschreiben und senden? [j/N] ").is_some_and(|z| z.trim().eq_ignore_ascii_case("j"));
            if !ja {
                println!("Nichts unterschrieben.");
                return Ok(());
            }
            myl_client::bezahlen::ueberweisen(&l, &w, &v).map(|z| println!("Überweisung verbreitet ({z})."))
        }),
        Some("widerrufen") => leitung(args).and_then(|l| {
            let w = wallet::laden(name)?;
            entsperren_falls_noetig(name)?;
            let id = args.get(2).and_then(|t| hex32(t)).ok_or("erwartet die Sitzung als 64 Hexzeichen")?;
            myl_client::bezahlen::sitzung_widerrufen(&l, &w, myl_types::ids::SitzungId::new(id)).map(|z| println!("Widerruf verbreitet ({z})."))
        }),
        Some("oeffentlich") => wallet::oeffentlicher_schluessel(name).map(|pk| {
            println!("{}", wallet::kennschluessel_hex(&pk));
            eprintln!("Öffentlich; auf dem Rechner, der mint: myl wallet beobachten <name> <diese Zeile>");
        }),
        Some("beobachten") => wallet::beobachten(name, args.get(2).map(String::as_str).unwrap_or("")).map(|w| {
            println!("Kaltes Wallet {} angelegt: {}", w.name, w.adresse_text());
            println!("Es taugt als Auszahlungskonto (myl wallet waehle {}); Überweisungen werden auf dem Gerät mit dem Schlüssel unterschrieben.", w.name);
        }),
        Some("unterschreiben") => (|| {
            let datei = args.get(2).ok_or("erwartet die Auftragsdatei")?;
            let text = std::fs::read_to_string(datei).map_err(|e| format!("{datei}: {e}"))?;
            let auftrag = myl_client::kalt::Auftrag::aus_text(&text)?;
            entsperren_falls_noetig(name)?;
            println!("{}", auftrag.beschreibung());
            let ja = args.iter().any(|a| a == "--ja")
                || zeile_lesen("Genau das unterschreiben? [j/N] ").is_some_and(|z| z.trim().eq_ignore_ascii_case("j"));
            if !ja {
                println!("Nichts unterschrieben.");
                return Ok(());
            }
            let tx = myl_client::bezahlen::kalt_unterschreiben(name, &auftrag)?;
            let ziel = datei.strip_suffix(".auftrag").map(|s| format!("{s}.unterschrift")).unwrap_or_else(|| format!("{datei}.unterschrift"));
            std::fs::write(&ziel, myl_client::kalt::unterschrift_als_text(&auftrag.netzwert, &tx)).map_err(|e| format!("{ziel}: {e}"))?;
            println!("Unterschrift geschrieben: {ziel}. Am Rechner mit dem Netz: myl wallet einreichen {ziel}");
            Ok::<(), String>(())
        })(),
        Some("einreichen") => leitung(args).and_then(|l| {
            // Hier ist der zweite Wert die Datei, nicht ein Name.
            let text = std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"))?;
            let (_, tx) = myl_client::kalt::unterschrift_aus_text(&text)?;
            myl_client::bezahlen::einreichen(&l, &tx).map(|z| println!("Eingereicht ({z})."))
        }),
        Some("verlauf") => wallet::laden(name).and_then(|w| {
            let zeilen = wallet::verlauf(&w.adresse)?;
            for z in &zeilen {
                println!("{}", z.text());
            }
            println!("{} Einträge. {}", zeilen.len(), wallet::VERLAUF_GRENZE);
            Ok(())
        }),
        Some("waehle") => wallet::waehlen(name).map(|w| {
            println!("Wallet {} ausgewählt.", w.name);
            if mining::zustand().is_some() {
                println!("Es gilt ab dem nächsten Start des Minings (myl mining stop, dann start).");
            }
        }),
        Some(anders) => {
            eprintln!("myl wallet: unbekannt `{anders}`; liste, neu, wiederherstellen, waehle, verlauf, credits, sitzung, widerrufen, ueberweisen.");
            return 2;
        }
    };
    if let Err(f) = ergebnis {
        eprintln!("myl wallet: {f}");
        return 1;
    }
    let gewaehlt = wallet::gewaehlt().map(|w| w.name);
    let eingetragen = wallet::eingetragen().map(|w| w.name);
    // ⚑ Das Guthaben **jedes** Wallets (2026-10-27): über die
    //   Leitung eines Knotens, den eigenen oder `--relais`. Ohne Knoten bleibt
    //   die Liste ohne Zahlen, statt alte zu zeigen.
    let stand_von = |w: &wallet::Wallet| leitung(args).ok().and_then(|l| l.kontostand(&w.adresse).ok());
    let liste = wallet::liste();
    if liste.is_empty() {
        println!("Noch kein Wallet. Anlegen mit: myl wallet neu <name>");
    }
    for w in liste {
        let mut zeile = format!(
            "{} {:<16} {}",
            if Some(&w.name) == gewaehlt.as_ref() { "*" } else { " " },
            w.name,
            w.adresse_text()
        );
        if let Some(k) = stand_von(&w) {
            zeile.push_str(&format!("  {} MYL, {} Credits, {} gesendet", mining::myl_text(k.guthaben), k.credits, wallet::gesendet(k.nonce)));
        }
        if Some(&w.name) == eingetragen.as_ref() {
            zeile.push_str("  (Auszahlungskonto)");
        }
        println!("{zeile}");
    }
    println!("Testwallets auf der Probekette: Spielgeld. Ohne Passwort liegen die Schlüssel unverschlüsselt unter {}; mit `myl wallet verschluesseln <name>` als Keystore.", wallet::ordner().display());
    0
}

/// Die Speicherorte aus ihrer Datei.
fn myl_store_orte() -> Result<myl_client::mining::Speicherorte, String> {
    myl_client::mining::Speicherorte::lesen(&myl_client::mining::speicherorte_pfad()).map_err(|e| e.to_string())
}

/// 📌 **Der Freitext ohne Schalter UND ohne deren Werte.**
///
/// Die erste Fassung filterte nur Argumente, die mit `--` beginnen.
/// Damit landete `--token 128` als „128" im Auftrag, und das Modell
/// bekam eine Frage mit angehaengten Zahlen. Ein Filter, der die Haelfte
/// eines Schalters stehen laesst, ist schlimmer als keiner: Er sieht
/// aus, als taete er etwas.
/// Die Schalter, hinter denen ein **Wert** steht.
///
/// 📌 **Diese Liste stand bis zum 2026-09-08 nur in `freitext`**, und
/// beim Einbau von `--wurzel` fehlte sie dort prompt: Der Pfad wanderte
/// in den Auftragstext, und der Agent bekam einen Auftrag, der auf ein
/// Verzeichnis endete. **Ein vergessener Eintrag stuerzt nicht ab, er
/// verschiebt still eine Bedeutung**, und das ist die schlechtere
/// Sorte Fehler.
///
/// Wer einen Schalter mit Wert hinzufuegt, traegt ihn hier ein;
/// `kein_wertschalter_fehlt` haelt es fest.
const MIT_WERT: [&str; 9] =
    ["--token", "--saat", "--schritte", "--wurzel", "--datei", "--werkzeuge", "--kiste", "--skills", "--aus"];

/// Wie breit die Namensspalte der Einstellungsliste sein muss.
///
/// 📌 Sie stand auf 21, und `agent.blick_bildschirm` ist 22 Zeichen
/// lang: Der Wert klebte am Namen. ⚑ **Eine Breite, die aus der Liste
/// selbst kommt**, geht bei jedem neuen Feld von allein mit; eine
/// festgeschriebene Zahl ist dieselbe Angabe an zwei Orten.
fn spaltenbreite() -> usize {
    myl_client::einstellungen::FELDER
        .iter()
        .map(|f| f.name.chars().count())
        .max()
        .unwrap_or(20)
        + 1
}

/// Die Ruestung dieses Laufs: Arbeitsordner oder Chatzuschnitt.
///
/// ⚑ **`--chat` fährt genau das, was das Fenster im Gespräch fährt:**
/// die fünf Dateiwerkzeuge auf dem Anhangordner statt auf dem
/// Arbeitsordner, kein Manifest, kein `run_command`, und dazu die
/// Web-Recherche, falls sie eingeschaltet ist. 📌 **Ohne diesen
/// Schalter liesse sich der Chatzuschnitt nur durch das Fenster
/// prüfen**, also nur von Hand und nur auf einem Rechner mit
/// Oberfläche.
fn ruestung_fuer_diesen_lauf(
    e: &Einstellungen,
    args: &[String],
    auftrag: &str,
) -> Result<myl_local_agent::ruestung::Ruestung, String> {
    if !args.iter().any(|a| a == "--chat") {
        // ⚑ Der Auftrag ist die Saat der Web-Recherche, wie im Chat.
        let mut agent = agent_fuer_diesen_lauf(e, args);
        agent.netzsaat = Some(auftrag.to_string());
        return myl_local_agent::ruestung::ruesten(
            &agent,
            form_fuer_diesen_lauf(args),
            satz_fuer_diesen_lauf(e, args),
            vec![werkzeug_uhr()],
        );
    }
    let agent = agent_fuer_diesen_lauf(e, args);
    let wurzel = agent
        .wurzel
        .clone()
        .or_else(Einstellungen::standard_wurzel)
        .ok_or_else(|| "fuer --chat fehlt ein Arbeitsordner, in dem die Anhaenge liegen".to_string())?;
    let anhangordner = std::path::Path::new(&wurzel).join(myl_client::anhang::unterordner());
    std::fs::create_dir_all(&anhangordner)
        .map_err(|f| format!("der Anhangordner liess sich nicht anlegen: {f}"))?;
    // ⛔️ **Der Auftrag ist die Saat des Zielkreises**, nichts sonst:
    //    Genau wie im Fenster zaehlt nur, was der Mensch geschrieben
    //    hat.
    let netz = (e.agent.web_recherche && myl_local_agent::netzwerkzeuge::curl_vorhanden())
        .then_some(auftrag);
    myl_local_agent::ruestung::ruesten_fuer_anhaenge(
        &anhangordner,
        form_fuer_diesen_lauf(args),
        netz,
        vec![werkzeug_uhr()],
        None,
    )
}

fn freitext(args: &[String]) -> String {
    let mit_wert = MIT_WERT;
    let mut aus = Vec::new();
    let mut ueberspringen = false;
    for a in args {
        if ueberspringen {
            ueberspringen = false;
            continue;
        }
        if a.starts_with("--") {
            ueberspringen = mit_wert.contains(&a.as_str());
            continue;
        }
        aus.push(a.clone());
    }
    aus.join(" ")
}

/// ⚑ **Das Artefakt darf aus den Einstellungen kommen.**
///
/// Ein Werkzeug, das bei jedem Aufruf denselben langen Pfad verlangt,
/// wird nicht benutzt. Genannt schlaegt eingestellt: Wer es hinschreibt,
/// meint es.
fn artefakt_und_rest<'a>(
    args: &'a [String],
    e: &Einstellungen,
) -> (Option<String>, &'a [String]) {
    match args.first() {
        Some(a) if !a.starts_with("--") && std::path::Path::new(a).is_dir() => {
            (Some(a.clone()), &args[1..])
        }
        // 📌 **Gegen die Wurzel aufgeloest, seit dem 2026-09-10.** In
        // den Einstellungen steht `INTEGER_LLM/artifacts/pigeon-4b-int8`,
        // und das ist relativ. Aus einem anderen Arbeitsverzeichnis
        // heraus meldete `myl` deshalb „es fehlt das
        // Artefaktverzeichnis", obwohl es dalag; die Oberflaeche loeste
        // denselben Pfad auf, das Bedieninstrument nicht. **Zwei
        // Programme desselben Klienten, zwei Antworten auf dieselbe
        // Frage.**
        _ if !e.modell.artefakt.is_empty() => {
            (Some(myl_local_agent::ort::absolut(&e.modell.artefakt)), args)
        }
        _ => (None, args),
    }
}

/// **Wo dieses Repositorium liegt, und woher wir das wissen.**
///
/// ⚑ **Es gibt ihn, damit das Startskript nicht raten muss.** Wo die
/// Ablage liegt, entscheidet `myl-client` je nach Betriebssystem; ein
/// Shell-Skript, das denselben Pfad noch einmal zusammensetzt, waere
/// die zweite Stelle, an der diese Entscheidung faellt.
///
/// ⚑ **Und der Aufruf merkt sich den Ort nebenbei.** `ort::wurzel`
/// schreibt den Zettel, sobald sie faendig wird; ein Aufruf aus dem
/// Klon heraus richtet damit auch das installierte Programm wieder
/// aus, das von sich aus nichts faende.
fn ort() -> i32 {
    match myl_local_agent::ort::wurzel() {
        Some(w) => {
            println!("{}", w.display());
            0
        }
        None => {
            eprintln!(
                "myl ort: kein Klon gefunden.\n\
                 Gesucht wurde ab dem Arbeitsverzeichnis und ab diesem Programm \
                 nach `{}`.",
                myl_local_agent::ort::MARKE
            );
            1
        }
    }
}

fn einstellungen() -> i32 {
    let p = Einstellungen::vorgabepfad();
    match Einstellungen::lesen(&p) {
        Ok(e) => {
            println!("Datei: {}", p.display());
            // ⚑ Nicht nur, was gespeichert ist, sondern was **gilt**:
            // Eine Grenze ueber der Maschine hebt sie nicht an.
            kapazitaet_anwenden(&e);
            let kerne = integer_llm_runtime::kapazitaet::kerne();
            for zeile in uebersicht(&e, kerne) {
                println!("{zeile}");
            }
            // ⚑ **Die Rechenwerke kommen aus dem Scan und nicht aus der
            // Ablage** (Auftrag des Projektinhabers, 2026-09-16). Wer
            // nichts eingestellt hat, hat alles freigegeben, und dann
            // stuende hier nichts, obwohl eine GPU da ist. **Der Scan
            // kostet einen Unterprozess**, und dieser Befehl ist eine
            // Auskunft an einen Menschen, der darauf wartet.
            for zeile in rechenwerkzeilen(&e) {
                println!("{zeile}");
            }
            0
        }
        Err(m) => {
            eprintln!("myl einstellungen: {m}");
            1
        }
    }
}

/// Eine Zeile je Feld, in der Reihenfolge des Katalogs.
///
/// # 📌 Fund 312, und es ist dieselbe Klasse wie Fund 280
///
/// **Diese Liste war von Hand gefuehrt und kannte zehn Felder, waehrend
/// der Katalog dreizehn fuehrte.** `oberflaeche.sprache`,
/// `agent.werkzeuge` und `ausgabe.ordner` liessen sich setzen, und
/// danach standen sie nirgends: `myl setzen` bestaetigte den neuen
/// Wert, `myl einstellungen` schwieg darueber. Fund 280 war derselbe
/// Fehler im Fenster, nur mit `undefined` statt mit Schweigen.
///
/// ⚑ **Jetzt kommt die Liste aus dem Katalog und die Werte aus
/// [`Einstellungen::wert`]**, also aus denselben zwei Quellen wie im
/// Fenster. **Eine Anzeige, die neben ihrer Quelle gefuehrt wird, ist
/// keine Anzeige, sondern eine zweite Behauptung.**
///
/// `kerne` ist die **wirksame** Kernzahl, gemessen vom Aufrufer.
fn uebersicht(e: &Einstellungen, kerne: usize) -> Vec<String> {
    use myl_client::einstellungen::{Feldwert, FELDER};

    let mut zeilen = Vec::new();
    for f in FELDER.iter() {
        let wert = match e.wert(f.name) {
            Ok(w) => w,
            // Ein Feld im Katalog, das die Einstellungen nicht kennen,
            // ist ein Fund und kein Grund, die Zeile wegzulassen.
            Err(m) => {
                zeilen.push(format!("  {:<breite$}({m})", f.name, breite = spaltenbreite()));
                continue;
            }
        };
        let text = match wert {
            Feldwert::Zahl(n) => format!("{n}{}", einheit(f)),
            Feldwert::Schalter(b) => b.to_string(),
            Feldwert::Text(t) if t.is_empty() => ohne_wert(f).to_string(),
            Feldwert::Text(t) => t,
            Feldwert::Leer => ohne_wert(f).to_string(),
        };
        let text = if f.name == "kap.kerne" { format!("{text} (wirksam: {kerne})") } else { text };
        zeilen.push(format!("  {:<breite$}{text}", f.name, breite = spaltenbreite()));
    }

    zeilen
}

/// Eine Zeile je **gefundenem** Rechenwerk, mit Rechenweg und Anteil.
///
/// # ⚑ Warum sie nicht in [`uebersicht`] steht
///
/// Jene Funktion rechnet aus der Ablage und sonst nichts, und deshalb
/// laesst sie sich pruefen. **Diese hier fragt die Maschine**, mit einem
/// Unterprozess je Aufruf; zusammengelegt haette jede Pruefung der
/// Uebersicht eine Grafikkarte gebraucht.
///
/// 📌 **Bis zum 2026-09-16 stand hier nur, was in der Ablage steht**,
/// und seit „kein Eintrag" ganz freigegeben heisst, waere das auf einer
/// Maschine mit GPU eine leere Liste gewesen. **Eine Anzeige, die den
/// Normalfall verschweigt, zeigt nur die Ausnahme.**
fn rechenwerkzeilen(e: &Einstellungen) -> Vec<String> {
    use myl_client::hardware::Freigabemaske;
    let h = myl_client::hardware::Hardware {
        kerne: 0,
        speicher_bytes: None,
        speicher_frei_bytes: None,
        platte: None,
        rechenwerke: myl_client::hardware::Hardware::rechenwerke(),
    };
    let werke: Vec<_> = h
        .regler(e)
        .into_iter()
        .filter(|r| r.name.starts_with(myl_client::einstellungen::RECHENWERK_PRAEFIX))
        .collect();
    // ⚑ **Die Spalte richtet sich nach dem laengsten Namen**, nicht nach
    // einer getippten Einundzwanzig. Eine Geraetekennung ist so lang wie
    // der Geraetename, und bei `kap.rechenwerk.apple-m5-pro` klebte der
    // Wert am Namen.
    let breite = werke.iter().map(|r| r.name.chars().count()).max().unwrap_or(0).max(19) + 2;
    werke
        .into_iter()
        .map(|r| {
            let wert = match r.wert {
                Some(0) => r.links.clone().unwrap_or_else(|| "0 %".to_string()),
                Some(n) => format!("{n} %"),
                None => r.rechts.clone(),
            };
            // ⚑ **Ein gesperrtes Werk sagt es in derselben Zeile.**
            // Sonst laese jemand einen Anteil und erwartete Rechenzeit,
            // die nirgends entsteht.
            let zusatz = if r.sperrgrund.is_some() { "  (rechnet hier nicht)" } else { "" };
            format!("  {:<breite$}{:<14}{}{zusatz}", r.name, wert, r.titel)
        })
        .collect()
}

/// Die Einheit hinter einer Zahl, abgeleitet aus der Beschriftung.
///
/// ⚑ **Der Katalog fuehrt keine Einheit als eigenes Merkmal**, er
/// schreibt sie in die Beschriftung („Arbeitsspeicher in GiB"). Von
/// dort wird sie geholt, statt hier eine zweite Liste zu fuehren: Ein
/// neues Feld in Gibibyte bekommt sie damit von selbst.
fn einheit(f: &myl_client::einstellungen::Feld) -> &'static str {
    if f.titel.ends_with(" in GiB") {
        " GiB"
    } else {
        ""
    }
}

/// Was dasteht, wenn nichts dasteht.
///
/// ⚑ **Eine Grenze, die es nicht gibt, ist keine Null**, und ein
/// Arbeitsordner, den es nicht gibt, ist mehr als eine Luecke.
///
/// # 📌 Und beim Arbeitsordner steht hier nicht mehr „keine" (2026-09-15)
///
/// Bis zum 2026-09-15 stand an dieser Stelle fest „(keine, ohne
/// Dateiwerkzeuge)". Seit es eine **Vorgabe** gibt (`WORK_DIR`), war das
/// eine Falschauskunft: Der Agent bekam einen Ordner, und die Uebersicht
/// sagte, er bekaeme keinen. **Eine Uebersicht, die den Wert nicht
/// nachrechnet, den sie anzeigt, zeigt den Wert von gestern.** Sie fragt
/// jetzt dieselbe Funktion, die auch die Ruestung fragt.
fn ohne_wert(f: &myl_client::einstellungen::Feld) -> String {
    use myl_client::einstellungen::Feldart;
    if f.name == "agent.wurzel" {
        return match myl_client::Einstellungen::standard_wurzel() {
            Some(p) => format!("(Vorgabe: {p})"),
            None => "(keine, ohne Dateiwerkzeuge)".to_string(),
        };
    }
    match f.art {
        Feldart::Grenze | Feldart::Budget => "ohne Grenze".to_string(),
        _ => "(nicht gesetzt)".to_string(),
    }
}

/// **`myl kennzeichen`: traegt eine Tondatei die KI-Kennzeichnung?**
///
/// ⚑ Alle Marken einzeln (Art. 50 Abs. 2 KI-Verordnung): die Metadaten, das
/// signierte Manifest nach C2PA und das Wasserzeichen im Signal. Rueckgabe
/// null, wenn eine davon gefunden ist; eins, wenn keine; zwei bei einem
/// Fehler. So kann ein Skript es abfragen.
fn kennzeichen(args: &[String]) -> i32 {
    let Some(datei) = args.first() else {
        eprintln!("myl kennzeichen braucht eine Datei");
        return 2;
    };
    // ⚑ **Text nach C2PA 2.4, Anhang A.8** (2026-11-13): Was kein WAV ist und
    //   sich als UTF-8 liest, wird als Text geprueft.
    if let Ok(roh) = std::fs::read(datei) {
        if !roh.starts_with(b"RIFF") {
            if let Ok(text) = std::str::from_utf8(&roh) {
                use myl_senses::kennzeichnung::Herkunft;
                return match myl_senses::kennzeichnung::text_herkunft(text) {
                    Herkunft::Gueltig => {
                        println!("Signierte Herkunft (C2PA, Text): ja, KI-erzeugt, Text unveraendert (Signierer nicht auf der C2PA-Vertrauensliste)");
                        0
                    }
                    Herkunft::Fehlt => {
                        println!("Signierte Herkunft (C2PA, Text): nein");
                        1
                    }
                    Herkunft::Ungueltig(f) => {
                        println!("Signierte Herkunft (C2PA, Text): ungueltig, {f}");
                        1
                    }
                };
            }
        }
    }
    match myl_senses::kennzeichnung::pruefen(std::path::Path::new(datei)) {
        Ok(b) => {
            println!("Metadaten (IPTC trainedAlgorithmicMedia): {}", if b.metadaten { "ja" } else { "nein" });
            let c2pa_gueltig = b.herkunft == myl_senses::kennzeichnung::Herkunft::Gueltig;
            match &b.herkunft {
                myl_senses::kennzeichnung::Herkunft::Fehlt => println!("Signierte Herkunft (C2PA): nein"),
                myl_senses::kennzeichnung::Herkunft::Gueltig => {
                    println!("Signierte Herkunft (C2PA): ja, KI-erzeugt, Ton und Angaben unveraendert (Signierer nicht auf der C2PA-Vertrauensliste)")
                }
                myl_senses::kennzeichnung::Herkunft::Ungueltig(f) => println!("Signierte Herkunft (C2PA): ungueltig, {f}"),
            }
            let hundertstel = |x: i64| format!("{}{},{:02}", if x < 0 { "-" } else { "" }, x.abs() / 100, x.abs() % 100);
            println!(
                "Wasserzeichen: {} (Korrelation {} am Anfang, {} gesucht, in Standardabweichungen)",
                if b.wasserzeichen() { "ja" } else { "nein" },
                hundertstel(b.am_anfang),
                hundertstel(b.gesucht)
            );
            if b.metadaten || c2pa_gueltig || b.wasserzeichen() { 0 } else { 1 }
        }
        Err(f) => {
            eprintln!("myl kennzeichen: {f}");
            2
        }
    }
}

/// **`myl sinne`: was dieser Rechner sehen, hoeren und sprechen kann.**
///
/// ⚑ **Und mit einer Datei ist es eine Probe.** Ein Stand, der sagt
/// „alles da", und ein Werkzeug, das dann doch nicht laeuft, waeren zwei
/// Auskuenfte; hier ist es dieselbe. **Der kuerzeste Weg von der
/// Behauptung zum Beleg.**
/// **Wie der Dispatcher diese Maschine belegen wuerde**, mit den
/// Einstellungen, wie sie sind: das eingestellte (oder genannte) Artefakt,
/// der Arbeitskontext, die Freigabe des Besitzers und die Sinne, die
/// gefunden werden.
///
/// ⚑ **Ein Trockenlauf**: Nichts wird geladen oder gesetzt. Gemeint ist die
/// Maschine **ohne** die geplanten Lasten; laeuft schon ein Modell, ist
/// sein Speicher nicht frei, und der Plan faellt knapper aus.
///
/// Rueckgabe 0 mit einem Plan (auch einem, der etwas ablehnt), 1 wenn sich
/// das Artefakt oder die Maschine nicht lesen laesst, 2 bei falschem Aufruf.
fn plan_befehl(args: &[String]) -> i32 {
    use myl_dispatcher::local::{bedarf, plan};
    let e = Einstellungen::lesen(&Einstellungen::vorgabepfad()).unwrap_or_default();
    let (artefakt, rest) = artefakt_und_rest(args, &e);
    if let Some(x) = rest.first() {
        eprintln!("myl plan: unerwartet: {x}");
        return 2;
    }
    // Gemessen, falls `myl eichen` lief, sonst die Vorgaben.
    let buch = myl_client::hardware::eichbuch();
    let fremd = |name: &str, vorrang, bytes| plan::Last {
        name: name.to_string(),
        vorrang,
        gewichte: plan::Gewichte::Fremd { bytes },
        zuschlag_bytes: buch.zuschlag_fremd(name, bytes),
        kontext_mindestens: 0,
        kontext_soll: 0,
        kerne_mindestens: 1,
        profil: None,
    };
    let mut lasten = Vec::new();
    // ⚑ **Netz vor Mensch** (Stufe 4, P8): Rechnet dieser Rechner einen Shard
    //   für das Netz, steht er im Plan zuerst.
    if let Some(netz) = myl_client::mining::netzlast().and_then(|nl| myl_client::mining::netzlast_im_plan(&nl)) {
        lasten.push(netz);
    }
    match &artefakt {
        Some(a) => match bedarf::Modellbedarf::aus_artefakt(std::path::Path::new(a)) {
            Ok(b) => lasten.push(plan::Last {
                name: b.name.clone(),
                vorrang: plan::Vorrang::Agent,
                // ⚑ Ohne Einstellung „die ganze Laenge, die das Modell kann“.
                kontext_soll: e.modell.kontext.map_or(b.hoechstkontext, |k| k as u64),
                kontext_mindestens: myl_client::einstellungen::KONTEXT_MINDESTENS as u64,
                zuschlag_bytes: buch.zuschlag_eigen(&b),
                // Das Profil, das der Betrieb auf dieser Maschine geschrieben hat.
                profil: myl_client::hardware::expertenprofil(&b.name),
                gewichte: plan::Gewichte::Eigen(b),
                kerne_mindestens: 1,
            }),
            Err(f) => {
                eprintln!("myl plan: {f}");
                return 1;
            }
        },
        None => eprintln!("myl plan: kein Artefakt eingestellt oder genannt; geplant werden nur die Sinne"),
    }
    let sinne = myl_senses::Sinne::finden();
    if let Ok(s) = &sinne.sehen {
        // Die genaue Sprosse: Sie ist die groessere, und der Werkzeugaufruf nimmt sie.
        let z = s.fuer(myl_senses::Stufe::Genau);
        if let Ok(bytes) = bedarf::fremd_aus_dateien(&[&z.modell, &z.projektor]) {
            lasten.push(fremd("Sehen", plan::Vorrang::Vision, bytes));
        }
    }
    if let Ok(h) = &sinne.hoeren {
        if let Ok(bytes) = bedarf::fremd_aus_dateien(&[&h.modell]) {
            lasten.push(fremd("Hören", plan::Vorrang::Sprache, bytes));
        }
    }
    let h = myl_client::hardware::erheben(&myl_local_agent::ort::datenort());
    let freigabe = plan::Freigabe {
        kerne: e.kapazitaet.kerne,
        ram_bytes: e.kapazitaet.speicher_gib.map(|g| u64::from(g) * myl_client::hardware::GIB),
        karten_aus: e.kapazitaet.rechenwerke.iter().filter(|(_, p)| **p == 0).map(|(k, _)| k.clone()).collect(),
    };
    let regeln = plan::Regeln::default();
    let angebot = match plan::Angebot::aus(&h, &freigabe, &regeln) {
        Ok(a) => a,
        Err(g) => {
            eprintln!("myl plan: {g}");
            return 1;
        }
    };
    println!("{}", plan::bericht(&angebot, &lasten, &regeln, &plan::belegen(&angebot, &lasten, &regeln)));
    0
}

/// **Misst, was Agent, Sehen und Hoeren auf dieser Maschine belegen**, und
/// legt es im Eichbuch neben den Einstellungen ab
/// ([`myl_client::hardware::eichbuch_pfad`]). Der Plan, die Schranke beim
/// Laden und die Wache der Sinne lesen es dann statt der Vorgabe.
///
/// ⚑ **Mit den Wegen des Betriebs**: Der Agent ueber `myl frage`, Sehen
/// und Hoeren ueber `myl sinne` mit einem kleinen Bild und einem kurzen Ton,
/// die hier geschrieben werden. Was gemessen wird, ist also das, was spaeter
/// laeuft, samt allem, was `myl` dazulegt.
///
/// ⚑ **Jede Messung in einem eigenen Prozess** (`myl eichen --einzeln`):
/// Die Spitze kommt aus `RUSAGE_CHILDREN`, und die gilt fuer alle Kinder
/// eines Prozesses; drei Messungen in einem saehen jede die Spitze der
/// vorigen.
///
/// Rueckgabe 0, wenn mindestens eine Messung gelang und das Buch
/// geschrieben ist; 1 sonst; 2 bei falschem Aufruf.
fn eichen_befehl(args: &[String]) -> i32 {
    use myl_dispatcher::local::eichung::{messen, Eichbuch, Eichung};
    if args.first().map(String::as_str) == Some("--einzeln") {
        let (Some(last), Some(kontext)) = (args.get(1), args.get(2).and_then(|k| k.parse().ok())) else {
            eprintln!("myl eichen --einzeln <last> <kontext> -- <befehl>");
            return 2;
        };
        let befehl: Vec<String> = args.iter().skip_while(|a| *a != "--").skip(1).cloned().collect();
        return match messen(last, kontext, &befehl) {
            Ok(e) => match serde_json::to_string(&e) {
                // ⚑ Die letzte Zeile ist die Messung; davor darf der Befehl schreiben.
                Ok(json) => {
                    println!("\n{json}");
                    0
                }
                Err(f) => {
                    eprintln!("{f}");
                    1
                }
            },
            Err(g) => {
                eprintln!("{g}");
                1
            }
        };
    }
    let e = Einstellungen::lesen(&Einstellungen::vorgabepfad()).unwrap_or_default();
    let (artefakt, rest) = artefakt_und_rest(args, &e);
    if let Some(x) = rest.first() {
        eprintln!("myl eichen: unerwartet: {x}");
        return 2;
    }
    let pfad = myl_client::hardware::eichbuch_pfad();
    let mut buch = match Eichbuch::lesen(&pfad) {
        Ok(b) => b,
        Err(g) => {
            eprintln!("myl eichen: das Eichbuch ist unlesbar und wird nicht ueberschrieben: {g}");
            return 1;
        }
    };
    let Ok(selbst) = std::env::current_exe() else {
        eprintln!("myl eichen: das eigene Programm ist nicht zu finden");
        return 1;
    };
    let selbst = selbst.display().to_string();
    let ort = std::env::temp_dir().join(format!("myl-eichen-{}", std::process::id()));
    if let Err(f) = std::fs::create_dir_all(&ort) {
        eprintln!("myl eichen: {}: {f}", ort.display());
        return 1;
    }
    let (bild, ton) = (ort.join("probe.bmp"), ort.join("probe.wav"));
    let mut laeufe: Vec<(String, u64, Vec<String>)> = Vec::new();
    if let Some(a) = &artefakt {
        let name = std::path::Path::new(a).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let befehl = [selbst.as_str(), "frage", a, "Die Hauptstadt von Frankreich ist", "--token", "8", "--gierig"];
        // ⚑ Kontext 0: Der Lauf liest Systemansage und Frage (beim 0,6B gut
        //   800 Token), und deren KV abzuziehen hiesse, ihn zu kennen. Ohne
        //   Abzug steckt er im Zuschlag; das ist vorsichtig, nie zu knapp.
        laeufe.push((name, 0, befehl.iter().map(|s| s.to_string()).collect()));
    }
    let sinne = myl_senses::Sinne::finden();
    if sinne.sehen.is_ok() && std::fs::write(&bild, probebild()).is_ok() {
        laeufe.push(("Sehen".into(), 0, vec![selbst.clone(), "sinne".into(), bild.display().to_string()]));
    }
    if sinne.hoeren.is_ok() && std::fs::write(&ton, probeton()).is_ok() {
        laeufe.push(("Hören".into(), 0, vec![selbst.clone(), "sinne".into(), ton.display().to_string()]));
    }
    if laeufe.is_empty() {
        eprintln!("myl eichen: nichts zu messen (kein Artefakt, keine eingerichteten Sinne)");
        let _ = std::fs::remove_dir_all(&ort);
        return 1;
    }
    let mut gelungen = 0;
    for (last, kontext, befehl) in laeufe {
        eprintln!("== {last}");
        let aus = std::process::Command::new(&selbst)
            .args(["eichen", "--einzeln", &last, &kontext.to_string(), "--"])
            .args(&befehl)
            .stderr(std::process::Stdio::inherit())
            .output();
        let messung = aus.ok().filter(|a| a.status.success()).and_then(|a| {
            let text = String::from_utf8_lossy(&a.stdout).to_string();
            text.lines().rev().find(|z| z.starts_with('{')).and_then(|z| serde_json::from_str::<Eichung>(z).ok())
        });
        match messung {
            Some(mut m) => {
                // ⚑ **Die Ebenenzeit des eigenen Artefakts** (Stufe 4 des
                //   Dispatchers): im eigenen Prozess gemessen, denn die
                //   Spitze des Speichers ist dann schon abgelesen.
                if let Some(a) = artefakt.as_deref().filter(|a| std::path::Path::new(a).file_name().is_some_and(|n| n.to_string_lossy() == last)) {
                    match integer_llm_runtime::loader::load_model(std::path::Path::new(a))
                        .and_then(|modell| integer_llm_runtime::ebenenzeit::messen(&modell))
                    {
                        Ok(z) => {
                            m.ebenenzeit_us = Some(z.je_ebene_us);
                            m.rechenweg = Some(integer_llm_runtime::rechenwege::vorhanden().join("+"));
                            println!(
                                "{last}: Ebenenzeit {} µs je Ebene (ein Token {} µs, {} Ebenen; mit Kopf {} µs, der Kopf wie {} Ebenen)",
                                z.je_ebene_us, z.token_us, z.ebenen, z.mit_kopf_us, z.kopf_ebenenzeiten
                            );
                        }
                        Err(f) => println!("{last}: Ebenenzeit nicht gemessen: {f}"),
                    }
                }
                let gib = |b: u64| myl_dispatcher::local::plan::gib(b);
                println!(
                    "{last}: Spitze {}, fest {}, in {} ms",
                    gib(m.spitze_bytes),
                    m.fest_bytes.map_or("nicht messbar".to_string(), gib),
                    m.dauer_ms
                );
                buch.eintragen(m);
                gelungen += 1;
            }
            None => println!("{last}: Messung gescheitert (siehe oben); es gilt weiter, was im Buch steht, sonst die Vorgabe"),
        }
    }
    let _ = std::fs::remove_dir_all(&ort);
    if gelungen == 0 {
        return 1;
    }
    match buch.schreiben(&pfad) {
        Ok(()) => {
            println!("Eichbuch: {}", pfad.display());
            0
        }
        Err(g) => {
            eprintln!("myl eichen: {g}");
            1
        }
    }
}

/// **Ein kleines Bild fuer die Eichung**: 64 mal 64 Bildpunkte, grauer
/// Verlauf, als unkomprimiertes BMP (24 Bit). So braucht es keine
/// Bildbibliothek, und die Sinne erkennen es an `BM`.
fn probebild() -> Vec<u8> {
    const SEITE: u32 = 64;
    let zeile = SEITE * 3; // 192, durch vier teilbar, also ohne Fuellbytes
    let daten = zeile * SEITE;
    let mut b = Vec::with_capacity(54 + daten as usize);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&(54 + daten).to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&SEITE.to_le_bytes());
    b.extend_from_slice(&SEITE.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&daten.to_le_bytes());
    b.extend_from_slice(&[0; 16]);
    for y in 0..SEITE {
        for x in 0..SEITE {
            let g = ((x + y) * 2) as u8;
            b.extend_from_slice(&[g, g, g]);
        }
    }
    b
}

/// **Ein kurzer Ton fuer die Eichung**: eine Sekunde Stille, 16 kHz, mono,
/// 16 Bit, als WAV. Mehr braucht das Mitschreiben nicht, um sein Modell zu
/// laden und einmal zu rechnen.
fn probeton() -> Vec<u8> {
    const RATE: u32 = 16_000;
    let daten = RATE * 2;
    let mut b = Vec::with_capacity(44 + daten as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + daten).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&daten.to_le_bytes());
    b.resize(44 + daten as usize, 0);
    b
}

/// Das Werkzeug liegt im Programm, damit eine Installation ohne Klon es auch hat.
const BOOK2SKILL: &str = include_str!("../../../../AGENT_LAYER/werkzeuge/book2skill.py");

/// Ein Python ab 3.9, in der Reihenfolge der Systeme.
fn python_finden() -> Option<&'static str> {
    ["python3", "python", "py"].into_iter().find(|p| {
        std::process::Command::new(p).arg("-c").arg("import sys; sys.exit(0 if sys.version_info >= (3, 9) else 1)").output().is_ok_and(|a| a.status.success())
    })
}

/// **`myl buch`: aus einem Werk wird ein Skill**, nach `.AGENT/skills` des
/// Arbeitsordners oder, ohne Arbeitsordner, zu den eigenen Skills.
fn buch(args: &[String]) -> i32 {
    let Some(datei) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("myl buch <datei> [--ziel ORDNER] [--literatur ORDNER] [--modell ARTEFAKT | --ohne-modell] [--schrift NAME] [--sprache de|en | --ohne-uebersetzung] [--uebersetzer ARTEFAKT] [--scan-immer] [--keine-bilder]");
        return 2;
    };
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl buch: {m}");
            return 1;
        }
    };
    let Some(python) = python_finden() else {
        eprintln!("myl buch: es braucht Python ab 3.9, gefunden wurde keines");
        return 4;
    };
    let mut rest: Vec<String> = args[1..].to_vec();
    // Ohne Arbeitsordner gilt der, in dem das Programm gerufen wurde.
    let wurzel = e.agent.wurzel.as_ref().map(std::path::PathBuf::from).or_else(|| std::env::current_dir().ok()).unwrap_or_default();
    let ziel = match rest.iter().position(|a| a == "--ziel") {
        Some(i) if i + 1 < rest.len() => {
            let z = rest.remove(i + 1);
            rest.remove(i);
            std::path::PathBuf::from(z)
        }
        Some(_) => {
            eprintln!("myl buch: --ziel braucht einen Ordner");
            return 2;
        }
        None => wurzel.join(myl_local_agent::buchwerkzeug::SKILLORDNER),
    };
    if !rest.iter().any(|a| a == "--literatur") {
        rest.extend(["--literatur".to_string(), wurzel.join(myl_local_agent::buchwerkzeug::LITERATUR).display().to_string()]);
    }
    // ⚑ Das eingestellte Modell verdichtet, ausser es wurde ein anderes oder keines verlangt.
    match rest.iter().position(|a| a == "--ohne-modell") {
        Some(i) => {
            rest.remove(i);
        }
        None if !rest.iter().any(|a| a == "--modell") => {
            if let (Some(a), _) = artefakt_und_rest(&[], &e) {
                rest.extend(["--modell".to_string(), a]);
            }
        }
        None => {}
    }
    // ⚑ Uebersetzen kann ein eigenes kleines Modell, wenn es hier liegt; es ist rund dreimal so schnell.
    if !rest.iter().any(|a| a == "--uebersetzer" || a == "--ohne-uebersetzung") {
        let ordner = myl_client::modelle::UEBERSETZER_ORDNER;
        match myl_client::modelle::kandidaten(&e).into_iter().find(|k| std::path::Path::new(&k.pfad).file_name().is_some_and(|n| n == ordner)) {
            Some(k) => rest.extend(["--uebersetzer".to_string(), k.pfad]),
            None => eprintln!("[myl buch] Das Übersetzungsmodell {ordner} liegt hier nicht; es lässt sich in der Modellwahl holen. Bis dahin übersetzt das eingestellte Modell, langsamer."),
        }
    }
    // ⚑ Das Werk liegt danach auch in der Sprache des Nutzers vor, und der Skill entsteht daraus.
    if !rest.iter().any(|a| a == "--sprache" || a == "--ohne-uebersetzung") {
        rest.extend(["--sprache".to_string(), e.oberflaeche.sprache.kennung().to_string()]);
    }
    let skript = myl_senses::laufwerk::heimat().join("bin").join("book2skill.py");
    let schreiben = || -> std::io::Result<()> {
        if let Some(o) = skript.parent() {
            std::fs::create_dir_all(o)?;
        }
        std::fs::create_dir_all(&ziel)?;
        std::fs::write(&skript, BOOK2SKILL)
    };
    if let Err(f) = schreiben() {
        eprintln!("myl buch: {f}");
        return 1;
    }
    let Ok(selbst) = std::env::current_exe() else {
        eprintln!("myl buch: das eigene Programm ist nicht zu finden");
        return 1;
    };
    if let Some(k) = e.kapazitaet.kerne {
        rest.extend(["--kerne".to_string(), k.to_string()]);
    }
    let status = std::process::Command::new(python)
        .arg(&skript)
        .arg(datei)
        .arg(&ziel)
        .arg("--myl")
        .arg(&selbst)
        .args(&rest)
        .env("PYTHONUTF8", "1")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .status();
    match status {
        Ok(s) => s.code().unwrap_or(1),
        Err(f) => {
            eprintln!("myl buch: {f}");
            1
        }
    }
}

/// **Gescannte Seiten und Abbildungen lesen**, der Auftrag kommt von `book2skill`.
#[cfg(feature = "scan")]
fn scan(args: &[String]) -> i32 {
    if let Some(pdf) = wert(args, "--seitenzahl") {
        return match std::fs::read(&pdf).map_err(|f| f.to_string()).and_then(myl_scan::seitenzahl) {
            Ok(n) => {
                println!("{n}");
                0
            }
            Err(m) => {
                eprintln!("myl scan: {m}");
                1
            }
        };
    }
    let Some(auftrag) = wert(args, "--auftrag") else {
        eprintln!("myl scan --auftrag <datei> | --seitenzahl <pdf>");
        return 2;
    };
    match myl_scan::ausfuehren(std::path::Path::new(&auftrag)) {
        Ok(myl_scan::Ende::Fertig) => 0,
        // ⚑ **3 heisst: eine Seite hing** und liegt als unlesbar im
        //   Arbeitsordner. Der Faden, der sie rendert, laesst sich nicht
        //   anhalten; erst das Ende des Prozesses (`main` ruft `exit`) stoppt
        //   ihn. `book2skill` ruft dann neu auf und setzt nach ihr fort.
        Ok(myl_scan::Ende::Haengt(n)) => {
            eprintln!("myl scan: Seite {n} rendert laenger als erlaubt, als unlesbar abgelegt; ein neuer Aufruf setzt fort");
            3
        }
        Err(m) => {
            eprintln!("myl scan: {m}");
            1
        }
    }
}

#[cfg(not(feature = "scan"))]
fn scan(_args: &[String]) -> i32 {
    eprintln!("myl scan: dieses Programm ist ohne die Erkennung gebaut");
    5
}

/// **Ein Bild in Worte fassen**, derselbe Weg wie im Chat und im Werkzeug.
///
/// ⚑ `--genau` nimmt nur das genaue Sehmodell und endet sonst mit 4, damit ein
/// Skript nicht still bei dem kleinen landet, das Grafiken nicht lesen kann.
fn bild(args: &[String]) -> i32 {
    let frage = wert(args, "--frage");
    let genau = args.iter().any(|a| a == "--genau");
    let Some(datei) = args
        .iter()
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && !(*i > 0 && args[*i - 1] == "--frage"))
        .map(|(_, a)| a)
    else {
        eprintln!("myl bild: es fehlt die Datei");
        return 2;
    };
    let frage = frage.unwrap_or_else(|| myl_senses::sehen::VORGABEFRAGE.to_string());
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl bild: {m}");
            return 1;
        }
    };
    if let Some(satz) = myl_client::schutzfilter::abweisen(&frage, e.oberflaeche.sprache, "myl-bild") {
        eprintln!("{satz}");
        return 3;
    }
    let s = myl_senses::Sinne::finden();
    let sehen = match s.sehen.as_ref() {
        Ok(z) => z,
        Err(m) => {
            eprintln!("myl bild: {}", m.bericht());
            return 4;
        }
    };
    if genau && sehen.genau.is_none() {
        eprintln!("myl bild: kein genaues Sehmodell gefunden");
        return 4;
    }
    let stufe = if genau { myl_senses::Stufe::Genau } else { myl_senses::Stufe::Schnell };
    let zeug = sehen.fuer(stufe);
    // ⚑ Dieselbe Pruefung wie im Agenten: Passt das Sehmodell gerade nicht, bleibt es aus.
    let gewichte = [&zeug.modell, &zeug.projektor].iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum();
    if let Err(m) = myl_client::oertlich::sehen_passt(gewichte) {
        eprintln!("{m}");
        return 4;
    }
    match myl_senses::sehen::beschreiben(zeug, std::path::Path::new(datei), &frage) {
        Ok(t) => {
            println!("{t}");
            0
        }
        Err(m) => {
            eprintln!("myl bild: {m}");
            1
        }
    }
}

fn sinne(args: &[String]) -> i32 {
    let s = myl_senses::Sinne::finden();
    // ⚑ **Die Orte werden aufgezaehlt und nicht zusammengefasst** (seit
    // dem Umzug am 2026-09-21). Hier stand eine Zeile mit der Heimat,
    // und die trug seither nur noch den `bin`-Ordner und die
    // Stimmprobe: 📌 **Eine Auskunft, die nach dem Umzug noch dasteht,
    // nennt den falschen Ort und sieht aus wie vorher.**
    let orte = myl_senses::laufwerk::gewichtsorte();
    println!("Gewichte gesucht in (erster Treffer gewinnt):");
    for o in &orte {
        println!("  {}", o.display());
    }
    println!("Betrieb in {}", myl_senses::laufwerk::heimat().display());
    let zeile = |was: &str, stand: Result<String, &myl_senses::Mangel>| match stand {
        Ok(gut) => println!("  {was:<10} ✓ {gut}"),
        Err(m) => {
            println!("  {was:<10} ✗");
            for z in m.bericht().lines().skip(1) {
                println!("      {z}");
            }
        }
    };
    zeile(
        "Sehen",
        s.sehen.as_ref().map(|z| {
            let stufen = if z.zweistufig() { "schnell und genau" } else { "eine Sprosse" };
            format!("{} ({stufen})", z.fuer(myl_senses::Stufe::Schnell).programm.display())
        }),
    );
    zeile("Hoeren", s.hoeren.as_ref().map(|z| z.programm.display().to_string()));
    zeile("Sprechen", s.sprechen.as_ref().map(|z| z.name()));
    zeile("Aufnehmen", s.aufnehmen.as_ref().map(|z| z.programm.display().to_string()));
    // ⚑ **Die beiden Blicke gehoeren in dieselbe Uebersicht** (2026-09-23).
    //   📌 Am 2026-09-18 standen die Sinneswerkzeuge schon einmal in der
    //   Ruestung und in keiner Liste, und der Kopf von `main.rs` haelt
    //   fest, was das kostet: **dieselbe Frage an zwei Orten, und der
    //   zweite meldet sich nicht.**
    zeile("Bildschirm", s.bildschirm.as_ref().map(|z| z.programm.display().to_string()));
    zeile(
        "Kamera",
        s.kamera.as_ref().map(|z| format!("{} ({} {})", z.programm.display(), z.quelle.0, z.quelle.1)),
    );
    // ⚑ **Schrift gehoert in dieselbe Uebersicht**, aus demselben
    //   Grund: Wer sich fragt, warum ein PDF nicht gelesen wird, schaut
    //   hier nach und nicht in den Quelltext.
    zeile(
        "Schrift",
        s.schrift.as_ref().map(|z| match &z.weg {
            myl_senses::schrift::Schriftweg::Pdftotext(p) => format!("{} (PDF)", p.display()),
            myl_senses::schrift::Schriftweg::Mutool(p) => format!("{} (PDF)", p.display()),
            myl_senses::schrift::Schriftweg::Python(p) => {
                format!("{} mit pypdf oder fitz (PDF)", p.display())
            }
        }),
    );
    // ⛔️ **Das Geraet ist nicht die Erlaubnis.** Wer hier zwei Haken
    //    sieht und nicht liest, dass beide Werkzeuge trotzdem fehlen,
    //    sucht den Fehler danach an der falschen Stelle.
    // ⚑ **Dieselbe Ableitung wie die Ruestung**, samt
    //   Umgebungsuebersteuerung. Eine eigene Lesart hier zeigte einen
    //   Stand, den der Agent nicht hat.
    let b = match myl_client::Einstellungen::lesen(&myl_client::Einstellungen::vorgabepfad()) {
        Ok(e) => myl_local_agent::sinneswerkzeuge::Blickbefugnis::aus_einstellung(&e.agent),
        Err(_) => myl_local_agent::sinneswerkzeuge::Blickbefugnis::fuer(
            myl_local_agent::sinneswerkzeuge::Blickbefugnis::keine(),
        ),
    };
    let stand = |an: bool| if an { "scharf" } else { "AUS" };
    println!(
        "  {:<10} Bildschirm {} (agent.blick_bildschirm), Kamera {} (agent.blick_kamera)",
        "Blicken",
        stand(b.bildschirm),
        stand(b.kamera)
    );
    if !b.bildschirm && !b.kamera {
        println!("      Ohne Scharfstellung bietet der Agent bildschirm_ansehen und");
        println!("      kamera_ansehen nicht an, auch wenn die Geraete da sind.");
    }
    if let Some(h) = s.stimmhinweis() {
        println!();
        println!("⚠️ {h}");
    }

    // ⚑ **Die Probe fuers Sprechen geht ueber denselben Vorleser wie im
    // Fenster**, samt Dauerlaeufer und satzweiser Zerlegung. Eine Probe,
    // die einen anderen Weg nimmt als der Betrieb, prueft den Betrieb
    // nicht.
    if let Some(i) = args.iter().position(|a| a == "--sprich") {
        let text = args[i + 1..].join(" ");
        if text.trim().is_empty() {
            eprintln!("myl sinne --sprich braucht einen Text");
            return 1;
        }
        let Ok(zeug) = s.sprechen.as_ref() else {
            eprintln!("myl sinne: es ist kein Sprechmodell eingerichtet");
            return 1;
        };
        println!();
        println!("Spricht ueber {} ({}){}", zeug.name(),
            if zeug.dauerhaft() { "Dauerlaeufer" } else { "je Satz ein Aufruf" },
            if zeug.probe.is_some() { ", mit eigener Stimme" } else { "" });
        let anfang = std::time::Instant::now();
        let mut vorleser = myl_senses::sprechen::Vorleser::neu(zeug);
        vorleser.schub(&text);
        let fehler = vorleser.abschliessen();
        for f in &fehler {
            eprintln!("  {f}");
        }
        println!("  in {:.1} s", anfang.elapsed().as_secs_f64());
        return if fehler.is_empty() { 0 } else { 1 };
    }

    let Some(datei) = args.first().filter(|a| !a.starts_with("--")) else {
        println!();
        println!("`myl sinne <datei>` schickt eine Datei hindurch und zeigt, was herauskommt.");
        println!("`myl sinne --sprich <text>` laesst ihn vorlesen, satzweise wie im Fenster.");
        println!("Eingerichtet wird mit `sh SYSTEM/install/sinne-einrichten.sh`.");
        return 0;
    };
    let pfad = std::path::Path::new(datei);
    let anfang = {
        use std::io::Read;
        let mut puffer = vec![0u8; 4096];
        match std::fs::File::open(pfad).and_then(|mut f| f.read(&mut puffer)) {
            Ok(n) => {
                puffer.truncate(n);
                puffer
            }
            Err(f) => {
                eprintln!("myl sinne: {datei}: {f}");
                return 1;
            }
        }
    };
    let art = myl_client::anhang::art_bestimmen(&anfang, datei);
    println!();
    println!("Probe: {datei} ({})", art.wort(true));
    let anfang_zeit = std::time::Instant::now();
    // ⚑ **Die genaue Sprosse**, wie beim Werkzeugaufruf: Wer ausdruecklich
    // fragt, will die bessere Antwort.
    match myl_senses::auswerten(&s, pfad, art, None, myl_senses::Stufe::Genau) {
        None => println!("  Fuer diese Art sieht hier niemand hin; `read_file` liest sie, wenn sie Text ist."),
        Some(Ok(text)) => {
            println!("  in {:.1} s:", anfang_zeit.elapsed().as_secs_f64());
            for z in text.lines() {
                println!("  {z}");
            }
        }
        Some(Err(grund)) => {
            for z in grund.lines() {
                eprintln!("  {z}");
            }
            return 1;
        }
    }
    0
}

/// **`myl anhaenge`: was der Nutzer angehaengt hat, und wie es wieder
/// weggeht.**
///
/// ⚑ **Weil nichts von selbst aufraeumt.** Der Mitschnitt hat eine
/// Obergrenze, weil er von selbst entsteht; eine Datei hat der Nutzer
/// ausdruecklich hergegeben, und sie stillschweigend wegzuwerfen waere
/// eine Ueberraschung. Also liegt sie, bis jemand es sagt, und dieser
/// Befehl ist die Stelle, an der man es sagt.
///
/// ⚠️ **`--aufraeumen` fragt nicht nach.** Es nennt vorher, was es
/// loeschen wird, und wer es tippt, hat die Liste gesehen.
fn anhaenge(args: &[String]) -> i32 {
    use myl_client::anhang;
    let Some(wurzel) = myl_client::Einstellungen::lesen(&myl_client::Einstellungen::vorgabepfad())
        .ok()
        .and_then(|e| e.agent.wurzel.clone())
        .or_else(myl_client::Einstellungen::standard_wurzel)
        .map(std::path::PathBuf::from)
    else {
        eprintln!("myl anhaenge: es ist kein Arbeitsordner gesetzt (`myl setzen agent.wurzel <pfad>`)");
        return 1;
    };
    let ordner = wurzel.join(myl_local_agent::verlauf::ORDNER).join(anhang::ORDNER);
    let liste = anhang::vorhandene(&wurzel);
    println!("Anhaenge in {}", ordner.display());
    if liste.is_empty() {
        println!("  (nichts)");
        println!();
        println!("Angehaengt wird in der Konsole mit `/datei <pfad>` oder im Fenster");
        println!("mit dem Knopf und per Ziehen.");
        return 0;
    }
    let gesamt: u64 = liste.iter().map(|(_, b)| b).sum();
    for (name, bytes) in &liste {
        println!("  {:<40} {:>9}", name, anhang::menschlich(*bytes));
    }
    println!();
    println!("{} Datei(en), {} zusammen.", liste.len(), anhang::menschlich(gesamt));

    if args.iter().any(|a| a == "--aufraeumen") {
        // ⚑ **Genau die Dateien, die oben standen**, und nicht der Ordner
        // mit allem darin. Wer die Liste gesehen hat, hat gesehen, was
        // weggeht; ein `remove_dir_all` naehme auch mit, was seither
        // dazukam oder nie in der Liste stand.
        let mut weg = 0;
        for (name, _) in &liste {
            match std::fs::remove_file(ordner.join(name)) {
                Ok(()) => weg += 1,
                Err(f) => eprintln!("myl anhaenge: {name}: {f}"),
            }
        }
        println!("Geloescht: {weg} von {} Datei(en).", liste.len());
        if weg < liste.len() {
            return 1;
        }
    } else {
        println!("`myl anhaenge --aufraeumen` loescht sie alle.");
    }
    0
}

/// **Die Wissensmappen fuer einen Menschen**: wo sie liegen, was da ist.
///
/// # ⚑ Warum es diesen Befehl gibt
///
/// Der allgemeine Ordner liegt neben den Einstellungen, und dieser Pfad
/// haengt am Betriebssystem. **Ein Ordner, den der Nutzer fuellen soll,
/// dessen Ort er aber raten muss, wird nicht gefuellt.** Der Befehl
/// nennt beide Orte und legt den allgemeinen auf Wunsch an.
fn skills(args: &[String]) -> i32 {
    use myl_local_agent::skills;
    let allgemein = skills::allgemeiner_ordner();
    let wurzel = myl_client::Einstellungen::lesen(&myl_client::Einstellungen::vorgabepfad())
        .ok()
        .and_then(|e| e.agent.wurzel.clone())
        .or_else(myl_client::Einstellungen::standard_wurzel)
        .map(std::path::PathBuf::from);

    if args.iter().any(|a| a == "--anlegen") {
        if let Err(f) = std::fs::create_dir_all(&allgemein) {
            eprintln!("myl skills: {} : {f}", allgemein.display());
            return 1;
        }
        println!("Angelegt: {}", allgemein.display());
    }

    // ⚑ `myl skills neu <name>`: die Vorlage unter die eigenen Skills
    //   kopieren. Ein Name wie `a/b` oder `..` ist keiner.
    if args.first().map(String::as_str) == Some("neu") {
        let Some(name) = args.get(1) else {
            eprintln!("myl skills neu <name>   (klein, mit Bindestrichen, etwa rechnung-pruefen)");
            return 2;
        };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            eprintln!("myl skills: \"{name}\" ist kein Skillname (klein, Ziffern, Bindestriche)");
            return 2;
        }
        let Some(vorlage) = skills::mitgelieferter_ordner().map(|m| m.join("skill-erstellen/vorlagen/SKILL.md")) else {
            eprintln!("myl skills: die Vorlage liegt im Repositorium, und das ist nicht zu finden (`myl ort`)");
            return 1;
        };
        let ziel = allgemein.join(name);
        if ziel.exists() {
            eprintln!("myl skills: {} gibt es schon", ziel.display());
            return 1;
        }
        let ergebnis = std::fs::create_dir_all(&ziel).and_then(|_| std::fs::copy(&vorlage, ziel.join("SKILL.md")));
        if let Err(f) = ergebnis {
            eprintln!("myl skills: {}: {f}", ziel.display());
            return 1;
        }
        println!("Angelegt: {}", ziel.join("SKILL.md").display());
        println!("Jetzt die Vorlage ausfuellen: beschreibung, stichworte, Wann, Vorgehen, Fallen.");
        return 0;
    }

    println!("Projekt (dieser Ordner):   {}", match &wurzel {
        Some(w) => skills::projektordner(w).display().to_string(),
        None => "keiner, es ist kein Arbeitsordner gesetzt".to_string(),
    });
    println!("Eigene (gelten ueberall):  {}", allgemein.display());
    println!("Mitgeliefert:              {}", match skills::mitgelieferter_ordner() {
        Some(m) => m.display().to_string(),
        None => "nicht gefunden (`myl ort`)".to_string(),
    });
    println!();

    let alle = skills::alle(wurzel.as_deref());
    if alle.is_empty() {
        println!("Kein Skill gefunden. `myl skills neu <name>` legt einen an.");
        return 0;
    }
    for m in &alle {
        println!("  {:<24} {:<13} {}", m.name, m.herkunft.wort(), m.satz);
    }
    println!();
    println!(
        "{} Skill(s). Der Agent sucht mit `search_skill` und lernt mit `learn_skill`; \
         `myl skills neu <name>` legt einen eigenen aus der Vorlage an.",
        alle.len()
    );
    0
}

/// **Der Mitschnitt fuer einen Menschen**: Uebersicht, Zeilen, Loeschen.
///
/// # ⚑ Warum es diesen Befehl gibt, obwohl der Agent sein Werkzeug hat
///
/// Der Agent liest ueber `read_history` und `list_history`, und beide
/// sehen nur, was unter der Einhaengegrenze liegt. **Ein Mensch
/// braucht drei Dinge, die kein Werkzeug leistet**: zu sehen, wie viel
/// da liegt und wie viel Platz es nimmt; **einen ausdruecklichen
/// Loeschweg**, denn der Mitschnitt ist Klartext und gehoert dem
/// Ordner, also nimmt ihn kein Aufraeumen der Gespraechsliste mit; und
/// eine Stelle, an der die Zeilennummern des Verzeichnisses von Hand
/// nachpruefbar sind. ⚑ **Dieselben Zahlen wie `sed -n`, `grep -n`
/// und der Sprung im Editor**, denn es sind Zeilen der Datei.
/// **Der Arbeitsordner fuer `verlauf`, `schlafen` und `gedaechtnis`**: der
/// genannte, sonst das Arbeitsverzeichnis mit `.AGENT`, sonst der
/// eingestellte, sonst die Vorgabe.
fn arbeitsordner(erster: Option<&String>) -> Option<std::path::PathBuf> {
    // Der erste freie Wert ist ein Ordner, wenn es ihn gibt.
    erster
        .map(|a| std::path::PathBuf::from(a.as_str()))
        .filter(|p| p.is_dir())
        // ⛔️ **Danach das Arbeitsverzeichnis, aber nur, wenn dort
        // wirklich ein Mitschnitt liegt.** Die Konsole schreibt in
        // ihr Arbeitsverzeichnis („Wer `myelith` hier tippt, hat die
        // Frage beantwortet"), das Fenster in den eingestellten
        // Ordner. **Ohne diesen Schritt fragt man im selben
        // Verzeichnis nach und bekommt „kein Mitschnitt" zu sehen,
        // waehrend die Datei danebenliegt**, weil die Einstellung auf
        // einen anderen Ordner zeigt. ⚑ **Die Bedingung ist der
        // vorhandene Ordner und nicht das Verzeichnis selbst**: Sonst
        // uebernaehme das Arbeitsverzeichnis jeden Aufruf und der
        // eingestellte Ordner waere nur noch aus Zufall erreichbar.
        .or_else(|| {
            let hier = std::env::current_dir().ok()?;
            hier.join(myl_local_agent::verlauf::ORDNER).is_dir().then_some(hier)
        })
        .or_else(|| {
            myl_client::Einstellungen::lesen(&myl_client::Einstellungen::vorgabepfad())
                .ok()
                .and_then(|e| e.agent.wurzel.clone())
                .map(std::path::PathBuf::from)
        })
        .or_else(|| myl_client::Einstellungen::standard_wurzel().map(std::path::PathBuf::from))
}

fn verlauf(args: &[String]) -> i32 {
    use myl_local_agent::verlauf;

    let loeschen = args.iter().any(|a| a == "--loeschen");
    let rest: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();

    let wurzel = arbeitsordner(rest.first().copied());
    let Some(wurzel) = wurzel else {
        eprintln!("myl verlauf: kein Arbeitsordner. Einen angeben oder `agent.wurzel` setzen.");
        return 1;
    };

    // ⛔️ **Loeschen ist eine eigene Handlung**, und sie sagt, was sie
    // getan hat. Ohne Sitzung geht der ganze Ordner.
    if loeschen {
        let sitzung = rest.get(1).map(|s| s.as_str());
        return match verlauf::loeschen(&wurzel, sitzung) {
            Ok(0) => {
                println!("Nichts zu loeschen.");
                0
            }
            Ok(n) => {
                println!("{n} Sitzung(en) geloescht.");
                0
            }
            Err(f) => {
                eprintln!("myl verlauf: {f}");
                1
            }
        };
    }

    let u = verlauf::uebersicht(&wurzel);
    if u.episoden == 0 {
        println!("Kein Mitschnitt unter {}/{}.", wurzel.display(), verlauf::ORDNER);
        println!("Er entsteht beim Verdichten des Gespraechs.");
        return 0;
    }

    // Zwei Zahlen: die Zeilen des juengsten Mitschnitts.
    let zahlen: Vec<usize> = args.iter().filter_map(|a| a.parse::<usize>().ok()).collect();
    if zahlen.len() >= 2 {
        let Some((pfad, _)) = &u.juengste else {
            eprintln!("myl verlauf: der juengste Mitschnitt ist nicht lesbar.");
            return 1;
        };
        return match verlauf::zeilen(pfad, zahlen[0], zahlen[1]) {
            Ok(t) => {
                print!("{}", myl_client::terminal::fuer_ausgabe(&t));
                0
            }
            Err(f) => {
                eprintln!("myl verlauf: {f}");
                1
            }
        };
    }

    // ⚑ **Was man sieht, raeumt man.** Zahl und Platz stehen deshalb
    // oben, nicht nur der Inhalt.
    println!(
        "{} Episoden aus {} Sitzungen, {:.1} KiB, hoechstens {} Sitzungen.",
        u.episoden,
        u.sitzungen,
        u.bytes as f64 / 1024.0,
        verlauf::HOECHSTENS_SITZUNGEN
    );
    for s in verlauf::sitzungen(&wurzel) {
        let n = std::fs::read_dir(&s).into_iter().flatten().count();
        println!(
            "  {:<24} {n} Episode(n)",
            s.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
        );
    }
    if let Some((pfad, v)) = &u.juengste {
        println!();
        println!("Juengste: {} ({}), Sitzung {}", v.datum, v.modell, v.sitzung);
        println!("  {}", pfad.display());
        println!();
        for a in &v.abschnitte {
            println!("  {:>5}-{:<5} {:<10} {}", a.von, a.bis, a.rolle, a.kopf);
        }
    }
    println!();
    println!("Zeilen lesen:  myl verlauf <von> <bis>");
    println!("Loeschen:      myl verlauf --loeschen [<sitzung>]");
    0
}

/// **`myl schlafen`: der Schlaf von Hand**, ueber die Mitschnitte des
/// Ordners und die wartenden Vorhaben. Ohne Gespraech, also auch ohne
/// Vorwaermen: Dieser Prozess endet danach.
fn schlafen(args: &[String]) -> i32 {
    let rest = ohne_schalter(args, &["--tag"]);
    let Some(wurzel) = arbeitsordner(rest.first().copied()) else {
        eprintln!("myl schlafen: kein Arbeitsordner. Einen angeben oder `agent.wurzel` setzen.");
        return 1;
    };
    let e = Einstellungen::lesen(&Einstellungen::vorgabepfad()).unwrap_or_default();
    // ⚑ Der Debug-Log sieht jede Frage und Antwort des Schlafs.
    e.debug_anwenden("myl", "myl schlafen gestartet");
    let deutsch = e.oberflaeche.sprache == myl_client::einstellungen::Sprache::De;
    let ohne = args.iter().any(|a| a == "--ohne-modell");
    // ⚑ Von Hand gerufen gilt der Akku-Vorbehalt trotzdem: Wer auf dem Akku
    //   ausdruecklich will, sagt es mit `schlaf.nur_am_netz aus`.
    let m = if ohne || !e.schlaf.darf_rechnen() {
        None
    } else {
        kapazitaet_anwenden(&e);
        let artefakt = myl_local_agent::ort::absolut(&e.modell.artefakt);
        match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
            Ok(mut m) => {
                // ⚑ **Gierig und ohne Ueberlegen**: Was verdichtet wird, soll
                //   bei demselben Material dasselbe sein, und eine Erinnerung
                //   braucht keine Ueberlegung, nur einen Satz.
                m.denken = false;
                m.gierig = true;
                Some(m)
            }
            Err(f) => {
                eprintln!("myl schlafen: {f}; nur geordnet, ohne Modell.");
                None
            }
        }
    };
    let ablage = myl_local_agent::vorhaben::Ablage::vorgabe();
    let auftrag = myl_local_agent::schlaf::Ruheauftrag {
        wurzel: &wurzel,
        gespraeche: Vec::new(),
        vorhaben: Some(&ablage),
        vorwaermen: None,
        deutsch,
        // ⚑ `--tag N` (Tage seit 1970) schlaeft als ein anderer Tag, fuer
        //   Proben ueber Wochen: Verblassen und Archivieren haengen am Tag.
        tag: wert(args, "--tag").and_then(|t| t.parse().ok()).unwrap_or_else(myl_local_agent::gedaechtnis::heute),
    };
    let anfang = std::time::Instant::now();
    let b = myl_local_agent::schlaf::schlafen(m.as_ref().map(|m| m as &dyn Modellweg), &auftrag, &myl_local_agent::schlaf::Wecker::neu());
    println!("{}", b.zeile(deutsch));
    println!(
        "  {} Abschnitte gelesen, {} Modellaufrufe, {:.1} s; Ordner {}",
        b.abschnitte,
        b.modellaufrufe,
        anfang.elapsed().as_secs_f64(),
        wurzel.display()
    );
    i32::from(b.fehler.is_some())
}

/// **`myl gedaechtnis`: was der Ordner weiss.** Mit Suchtext die Treffer
/// (auch Archiviertes), ohne die staerksten fuenfzig; `--vergessen NR`
/// nimmt eine Erinnerung heraus.
fn gedaechtnis(args: &[String]) -> i32 {
    use myl_local_agent::gedaechtnis::{self, Gedaechtnis};
    let rest = ohne_schalter(args, &["--vergessen", "--auftrag"]);
    let (wurzel, suchtext) = match rest.first().map(|a| std::path::Path::new(a.as_str()).is_dir()) {
        Some(true) => (arbeitsordner(rest.first().copied()), rest[1..].iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ")),
        _ => (arbeitsordner(None), rest.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ")),
    };
    let Some(wurzel) = wurzel else {
        eprintln!("myl gedaechtnis: kein Arbeitsordner. Einen angeben oder `agent.wurzel` setzen.");
        return 1;
    };
    // ⚑ **`--auftrag TEXT`: genau der Block, den ein Auftrag bekaeme**, und
    //   als Abruf vermerkt wie bei einem echten Lauf. So prueft eine Probe,
    //   was ein Auftrag erfaehrt, ohne ein Modell zu laden.
    if let Some(text) = wert(args, "--auftrag") {
        let deutsch = Einstellungen::lesen(&Einstellungen::vorgabepfad())
            .map(|e| e.oberflaeche.sprache == myl_client::einstellungen::Sprache::De)
            .unwrap_or(true);
        match gedaechtnis::hinweis_fuer_auftrag(&wurzel, &text, deutsch) {
            Some((block, nrs)) => {
                println!("{}", block.trim());
                gedaechtnis::abruf_vermerken(&wurzel, &nrs);
            }
            None => println!("(kein Erinnerungsblock)"),
        }
        return 0;
    }
    if let Some(nr) = wert(args, "--vergessen") {
        let Ok(nr) = nr.parse::<u64>() else {
            eprintln!("myl gedaechtnis: --vergessen braucht eine Nummer");
            return 1;
        };
        return match gedaechtnis::vergessen(&wurzel, nr) {
            Ok(true) => {
                println!("Erinnerung {nr} vergessen.");
                0
            }
            Ok(false) => {
                println!("Keine Erinnerung {nr}.");
                0
            }
            Err(f) => {
                eprintln!("myl gedaechtnis: {f}");
                1
            }
        };
    }
    let g = match Gedaechtnis::laden(&wurzel) {
        Ok(g) => g,
        Err(f) => {
            eprintln!("myl gedaechtnis: {f}");
            return 1;
        }
    };
    let aktiv = g.aktive().count();
    println!(
        "{aktiv} aktive Erinnerungen, {} insgesamt, unter {}",
        g.eintraege.len(),
        gedaechtnis::ordner(&wurzel).display()
    );
    let liste: Vec<&gedaechtnis::Eintrag> = if suchtext.trim().is_empty() {
        let mut alle: Vec<&gedaechtnis::Eintrag> = g.eintraege.iter().collect();
        alle.sort_by_key(|e| (std::cmp::Reverse(e.aktiv()), std::cmp::Reverse(e.staerke), e.nr));
        alle.into_iter().take(50).collect()
    } else {
        g.passende(&suchtext, 20, false, true)
    };
    for e in liste {
        println!("  {}", gedaechtnis::zeile(e, true));
    }
    0
}

fn setzen(args: &[String]) -> i32 {
    let (Some(feld), Some(wert)) = (args.first(), args.get(1)) else {
        eprintln!("myl setzen: es fehlt Feld oder Wert");
        eprintln!("myl setzen: bekannte Felder:");
        // ⚑ **In derselben Sprache wie das Fenster.** Es ist dieselbe
        // Einstellung und dasselbe Programm; ein Bedieninstrument, das
        // sie nicht kennt, waere die zweite Stelle, an der sie gilt.
        //
        // 📌 **Eine unlesbare Ablage kostet hier nichts.** Wer die
        // Feldliste sehen will, soll sie sehen, auch wenn die Datei
        // kaputt ist; dann eben auf Deutsch.
        let sprache = Einstellungen::lesen(&Einstellungen::vorgabepfad())
            .map(|e| e.oberflaeche.sprache)
            .unwrap_or_default();
        for f in myl_client::einstellungen::FELDER {
            let f = f.in_sprache(sprache);
            eprintln!("  {:<20} {:<8} {}", f.name, format!("{:?}", f.art), f.titel);
        }
        return 2;
    };
    let p = Einstellungen::vorgabepfad();
    let mut e = match Einstellungen::lesen(&p) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl setzen: {m}");
            return 1;
        }
    };
    // ⚑ Die Kiste weiss, was `aus` heisst und welche Felder es gibt.
    // Zwei Stellen, die das wissen, laufen auseinander.
    let war_auto = e.agent.modus == myl_client::einstellungen::Agentenmodus::Auto;
    if let Err(m) = e.setzen(feld, wert) {
        eprintln!("myl setzen: {m}");
        return 2;
    }
    // ⛔️ **Die Sicherheitsmeldung vor `auto`** (Festlegung des
    //    Projektinhabers, 2026-09-26). Am Terminal wird bestaetigt; in
    //    einem Skript ohne Terminal steht sie auf der Fehlerausgabe, denn
    //    ein Skript, das auf eine Antwort wartet, haengt nur.
    if !war_auto && e.agent.modus == myl_client::einstellungen::Agentenmodus::Auto {
        use std::io::{BufRead, IsTerminal, Write};
        let w = myl_client::einstellungen::autowarnung(e.oberflaeche.sprache);
        eprintln!("⚠️  {}", w.titel);
        for p in w.punkte {
            eprintln!("   - {p}");
        }
        if std::io::stdin().is_terminal() {
            eprint!("{}", w.frage);
            let _ = std::io::stderr().flush();
            let mut z = String::new();
            let _ = std::io::stdin().lock().read_line(&mut z);
            if !matches!(z.trim().to_lowercase().as_str(), "j" | "ja" | "y" | "yes") {
                eprintln!("myl setzen: nicht umgestellt");
                return 1;
            }
        }
    }
    match e.schreiben(&p) {
        Ok(()) => {
            println!("{feld} = {wert}");
            0
        }
        Err(m) => {
            eprintln!("myl setzen: {m}");
            1
        }
    }
}

fn zahl(args: &[String], name: &str) -> Option<usize> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1)?.parse().ok()
}

/// **Saat und Ziehart des geladenen Modells.** `--saat N` geht vor
/// `modell.saat`, sonst bleibt die beim Laden gezogene; `--gierig` waehlt
/// das wahrscheinlichste Token statt zu ziehen.
///
/// **Denkmodus fuer diesen Aufruf**: `--ohne-denken` schaltet aus, auch
/// gegen die Einstellung; `--denken` schaltet an; sonst gilt die Einstellung.
///
/// 📌 Bis 2026-09-30 liess er sich nur anschalten. Eine Messung auf einer
/// Maschine, deren Einstellung Denken anschaltet, konnte es nicht abstellen
/// und mass still mit Denken (die des Projektinhabers tut das).
fn denken_gewaehlt(args: &[String], e: &Einstellungen) -> bool {
    if args.iter().any(|a| a == "--ohne-denken") {
        return false;
    }
    e.modell.denken || args.iter().any(|a| a == "--denken")
}

/// **Der Arbeitskontext aus `modell.kontext`**, wie in Konsole und Fenster.
///
/// 📌 **Fund 563 (2026-10-18):** `myl` uebernahm von den
/// Modelleinstellungen nur Laenge, Denkmodus und Saat. `modell.kontext`
/// galt in Konsole und Fenster (`Oertlichesmodell::uebernehmen`) und in
/// `myl plan` als Arbeitskontext, in `myl agent` aber nicht: Ein Lauf mit
/// `modell.kontext = 12288` las zehn Protokolle mit rund 20 000 Token in
/// einen Kontext, ohne je zu verdichten. Dieselbe Angabe an drei Orten,
/// zwei Bedeutungen. ⚠️ Temperatur, top-p und top-k bleiben hier draussen;
/// ob `myl` sie uebernehmen soll, ist eine eigene Frage, denn ein Messskript
/// ohne `--ab-werk` zoege dann mit den Werten aus dem Ausgabefeld des
/// Fensters. ⚑ Ohne Einstellung gilt die Vorgabe 65 536, wie in Konsole und
/// Fenster; vorher bekam `myl` die ganze Laenge, die Modell und Plan zuliessen.
fn arbeitskontext_setzen(m: &mut Oertlichesmodell, e: &Einstellungen) {
    m.kontextbudget = e.modell.kontext;
    // ⚑ Der Weg auf die Karten entsteht schon, waehrend Werkzeuge und
    //   Prompt vorbereitet werden (2026-12-16).
    m.karten_vorbereiten();
}

/// ⚑ **Die Saat steht danach auf der Fehlerausgabe**, bei jedem Laden: Nur
/// mit ihr laesst sich ein Lauf wiederholen, und genau das war der Einwand
/// gegen das Ziehen (Regel des Projektinhabers, 2026-09-29).
fn saat_setzen(m: &mut Oertlichesmodell, args: &[String], e: &Einstellungen) {
    m.saat_fest = e.modell.saat;
    m.temperatur = e.modell.temperatur;
    m.top_p = e.modell.top_p;
    m.top_k = e.modell.top_k;
    if let Some(s) = wert(args, "--saat").and_then(|w| w.parse().ok()) {
        m.saat_fest = Some(s);
    }
    m.gierig = args.iter().any(|a| a == "--gierig");
    match (m.waehlt_gierig(), m.saat_fest) {
        (true, _) => eprintln!("[myl] gierig, ohne Saat"),
        (false, Some(s)) => eprintln!("[myl] Saat fest {s}, {}", m.parameterzeile()),
        (false, None) => eprintln!("[myl] Saat: neu je Aktion, {}", m.parameterzeile()),
    }
}

/// **Die Saat der gerade beendeten Aktion**, so dass sie sich wiederholen
/// laesst.
fn saat_nennen(saat: Option<u64>) {
    if let Some(s) = saat {
        eprintln!("[myl] Saat {s} (wiederholen mit --saat {s})");
    }
}

/// Ein Textwert hinter einem Schalter.
/// Die Argumente ohne Schalter und ohne die Werte der genannten Schalter.
///
/// 📌 Bis zum 2026-10-13 galt alles ohne Strich als Ordner oder Suchtext,
/// also auch die Nummer hinter `--vergessen`.
fn ohne_schalter<'a>(args: &'a [String], mit_wert: &[&str]) -> Vec<&'a String> {
    let mut aus = Vec::new();
    let mut ueberspringen = false;
    for a in args {
        if ueberspringen {
            ueberspringen = false;
            continue;
        }
        if mit_wert.contains(&a.as_str()) {
            ueberspringen = true;
            continue;
        }
        if !a.starts_with('-') {
            aus.push(a);
        }
    }
    aus
}

fn wert(args: &[String], name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.get(i + 1).cloned()
}

/// Die Agenteneinstellung fuer **diesen** Lauf.
///
/// # ⚑ Warum das ueberhaupt Schalter braucht
///
/// Eine Messung, die die Ablage des Nutzers umschreibt, ist keine
/// Messung, sondern ein Eingriff: Sie laesst den Rechner anders
/// zurueck, als sie ihn vorgefunden hat, und wer sie zweimal faehrt,
/// misst beim zweiten Mal etwas anderes.
///
/// ⚑ **Genannt schlaegt eingestellt**, wie bei `--token` und
/// `--denken`, und `--schreiben` gilt nur zusammen mit einer
/// genannten Wurzel: Wer eine fremde Einhaengung erbt, soll sie nicht
/// nebenbei beschreibbar machen.
/// Die Ansageform dieses Laufs.
///
/// ⚑ **Ein Schalter je Lauf und keine Einstellung.** Er dient dem
/// Vergleich in `BENCHMARKS/Agent/` und nicht dem taeglichen Betrieb;
/// eine dauerhafte Einstellung dafuer waere Ballast, den nachher
/// niemand wieder wegraeumt.
/// Welche Werkzeugkiste fuer diesen Lauf.
///
/// ⚑ Wie `--deutsch` ein **Vergleichsschalter** und keine Einstellung:
/// `search_files` und `edit_file` schliessen echte Luecken, aber fuenf
/// Werkzeuge im Kontext machen die Auswahl fuer ein 4B-Modell schwerer
/// als drei. Welches ueberwiegt, sagt die Agentenprobe und nicht diese
/// Datei.
///
/// 📌 **Der Schalter nimmt dieselben Woerter wie die Einstellung**, und
/// er nimmt sie aus derselben Funktion. Bis zum 2026-09-11 kannte er
/// nur `voll` und verglich es von Hand, waehrend die Hilfe darueber
/// `knapp` nannte: **ein Wort, das es nie gab.**
fn satz_fuer_diesen_lauf(
    e: &Einstellungen,
    args: &[String],
) -> myl_local_agent::werkzeuge::Werkzeugkiste {
    use myl_local_agent::werkzeuge::Werkzeugkiste;
    // 📌 **Hier stand `Werkzeugkiste::default()` als Vorgabe**, also
    // `Base`, ohne die Einstellung ueberhaupt anzusehen. Wer seine Kiste
    // auf `advanced` stellte und `myl agent` ohne Schalter rief, bekam
    // trotzdem `Base`: Die Manifeste kamen aus dem eingestellten Ordner,
    // die eingebauten Werkzeuge aus einer anderen Quelle. **Dieselbe
    // Wahl an zwei Orten**, und die zweite meldet sich nicht.
    let Some(wort) = args.windows(2).find(|p| p[0] == "--werkzeuge").map(|p| p[1].clone()) else {
        // ⚑ Mit `--kiste` sagt deren `kiste.json`, welche eingebauten dazugehoeren.
        return myl_local_agent::kisten::kiste_der_gilt(&agent_fuer_diesen_lauf(e, args));
    };
    // ⚑ Der Schalter ueberstimmt fuer diesen einen Lauf, und er nimmt
    // dieselben Woerter wie der Ordnername.
    match wort.trim().to_ascii_lowercase().as_str() {
        "base" | "advanced" | "1337" => Werkzeugkiste::aus_ordnername(&wort),
        _ => {
            // ⛔️ **Abbruch und kein Rueckfall** (Fund 437, 2026-09-23).
            //
            // Bis hierher wurde gewarnt und mit der **eingestellten**
            // Kiste weitergefahren. Wer `--werkzeuge` setzt, sagt aber
            // gerade, dass die eingestellte nicht gelten soll; er
            // bekommt dann das Gegenteil dessen, wonach er gefragt hat.
            //
            // 📌 **Gefunden von der Agentenmessung**, die `voll`
            // uebergab und darueber „Werkzeugsatz: voll" schrieb. `myl`
            // warnte in eine Datei, die niemand las, und mass **Base**;
            // `run_command` war in keinem Lauf im Angebot. **Eine
            // Warnung, nach der es weitergeht, ist ein Kommentar mit
            // Laufzeit.**
            eprintln!("myl: --werkzeuge {wort} kenne ich nicht, moeglich sind Base, Advanced");
            std::process::exit(2);
        }
    }
}

fn form_fuer_diesen_lauf(args: &[String]) -> myl_local_agent::werkzeug::Ansageform {
    if args.iter().any(|a| a == "--deutsch") {
        myl_local_agent::werkzeug::Ansageform::Deutsch
    } else {
        myl_local_agent::werkzeug::Ansageform::Amtlich
    }
}

fn agent_fuer_diesen_lauf(
    e: &Einstellungen,
    args: &[String],
) -> myl_client::einstellungen::Agenteneinstellung {
    let mut a = e.agent.clone();
    // ⚑ Eine Werkzeugkiste nur fuer diesen Lauf, wie `--wurzel`.
    if let Some(k) = wert(args, "--kiste") {
        a.kistenordner = Some(k);
    }
    if let Some(w) = wert(args, "--wurzel") {
        a.wurzel = Some(w);
        a.schreiben = args.iter().any(|x| x == "--schreiben");
    } else if args.iter().any(|x| x == "--schreiben") {
        a.schreiben = true;
    }
    a
}

fn frage(args: &[String]) -> i32 {
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl frage: {m}");
            return 1;
        }
    };
    // ⚑ **Über die Tür eines Knotens** (2026-10-26): mit der Vollmacht des
    //   Agenten aus dem Wallet, kein Modell auf dieser Maschine.
    if let Some(i) = args.iter().position(|a| a == "--tuer") {
        return frage_ueber_die_tuer(args, i, &e);
    }
    kapazitaet_anwenden(&e);
    let (artefakt, rest) = artefakt_und_rest(args, &e);
    let Some(artefakt) = artefakt else {
        eprintln!(
            "myl frage: es fehlt das Artefaktverzeichnis, und in den \
             Einstellungen steht keines. `myl setzen modell.artefakt <pfad>`"
        );
        return 2;
    };
    let text = freitext(rest);
    if text.trim().is_empty() {
        eprintln!("myl frage: es fehlt der Text");
        return 2;
    }
    // ⛔️ Der Schutzfilter (Art. 5 KI-Verordnung): abgewiesen, bevor ein
    //   Modell laedt. Rueckgabe 3, damit ein Skript es unterscheidet.
    if let Some(satz) = myl_client::schutzfilter::abweisen(&text, e.oberflaeche.sprache, "myl-frage") {
        eprintln!("{satz}");
        return 3;
    }
    let mut m = match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("myl frage: {e}");
            return 1;
        }
    };
    m.grenze = zahl(args, "--token").unwrap_or(e.modell.token);
    arbeitskontext_setzen(&mut m, &e);
    m.denken = denken_gewaehlt(args, &e);
    saat_setzen(&mut m, args, &e);

    let anfang = std::time::Instant::now();
    // ⛔️ Auch der Chat ohne Werkzeuge steht unter den Grundsaetzen, ausser
    //    bei einem experimentellen privaten Modell (`Oertlichesmodell::grundsaetze`).
    let grundsaetze = match m.grundsaetze(e.oberflaeche.sprache) {
        Ok(g) => g,
        Err(f) => {
            eprintln!("myl: {f}");
            return 1;
        }
    };
    let nachrichten: Vec<Nachricht> = grundsaetze.map(Nachricht::system).into_iter().chain([Nachricht::nutzer(text)]).collect();
    match m.chat("lokal", &nachrichten, Some(m.grenze as u32)) {
        Ok(a) => {
            println!("{}", myl_client::terminal::fuer_ausgabe(&a.text));
            saat_nennen(if m.waehlt_gierig() { None } else { m.letzte_saat() });
            // ⚑ Die Zahlen auf den Fehlerkanal, damit die Antwort
            // weiterverarbeitbar bleibt.
            eprintln!(
                "[myl] {} Token hinein, {} heraus, {:.1} s ({:.1} Token/s)",
                a.prompt_token,
                a.antwort_token,
                anfang.elapsed().as_secs_f64(),
                f64::from(a.antwort_token) / anfang.elapsed().as_secs_f64()
            );
            0
        }
        Err(e) => {
            eprintln!("myl frage: {e}");
            1
        }
    }
}

/// **Bereits beantwortete Kennungen** einer Antwortdatei (fuer das
/// Fortsetzen); unlesbare Zeilen zaehlen nicht.
fn beantwortet(text: &str) -> std::collections::HashSet<String> {
    text.lines()
        .filter_map(|z| myl_client::serde_json::from_str::<myl_client::serde_json::Value>(z).ok())
        .filter_map(|v| v["id"].as_str().map(str::to_string))
        .collect()
}

/// **Die offenen Fragen** einer Eingabedatei: je Zeile `{"id", "text"}`,
/// wahlweise mit `"vorspann"` (ein fester Teil, der als eigene Nachricht
/// vor dem Text steht und dessen gerechneter Zustand wiederverwendet wird),
/// ohne die schon beantworteten. Eine unlesbare Zeile ist ein Fehler mit
/// Zeilennummer, kein stilles Auslassen.
fn offene_fragen(eingabe: &str, erledigt: &std::collections::HashSet<String>) -> Result<Vec<OffeneFrage>, String> {
    let mut aus = Vec::new();
    for (n, z) in eingabe.lines().enumerate().filter(|(_, z)| !z.trim().is_empty()) {
        let v: myl_client::serde_json::Value = myl_client::serde_json::from_str(z).map_err(|f| format!("Zeile {}: {f}", n + 1))?;
        let (Some(id), Some(text)) = (v["id"].as_str(), v["text"].as_str()) else {
            return Err(format!("Zeile {}: es fehlt \"id\" oder \"text\"", n + 1));
        };
        if !erledigt.contains(id) {
            // Wahlweise `"verlauf": [["user", "..."], ["assistant", "..."]]`:
            // ein Gespraech davor, etwa fuer eine Folgefrage.
            let verlauf = v["verlauf"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            aus.push((id.to_string(), v["vorspann"].as_str().unwrap_or("").to_string(), verlauf, text.to_string()));
        }
    }
    Ok(aus)
}

/// **`myl fragen`**: viele Fragen ohne Werkzeuge, das Modell einmal geladen.
///
/// ⚑ Fuer Stapel wie das Einstufen Tausender Meldungen. `myl frage` laedt
/// das Modell je Frage, und beim 35B ist das Laden der teuerste Teil;
/// `myl sitzung` faehrt Agenten mit Werkzeugen. Hier: je Zeile der
/// Eingabe eine Frage, je Frage eine Zeile in der Antwortdatei, sofort
/// geschrieben. **Fortsetzbar:** Was schon beantwortet ist, wird
/// uebersprungen; ein abgebrochener Nachtlauf macht dort weiter.
///
/// ⛔️ Dieselben Grundsaetze und derselbe Schutzfilter wie bei `frage`, je
/// Frage. Eine abgewiesene Frage bekommt eine Zeile mit `fehler`.
/// 📌 Ein Uebersetzungsmodell kennt keine Rolle: Mit den Grundsaetzen schrieb es
/// Ueberlegungen oder Saetze ueber Myelith statt der Uebersetzung.
/// Die Nachrichten einer Frage: Grundsaetze, Vorspann, der Verlauf eines
/// Gespraechs davor (je `(rolle, inhalt)`, Rollen `user`, `assistant`,
/// `system`), dann die Frage.
fn fragen_nachrichten(grundsaetze: Option<&str>, vorspann: &str, verlauf: &[(String, String)], text: &str) -> Vec<Nachricht> {
    let mut n: Vec<Nachricht> = grundsaetze.map(|g| Nachricht::system(g.to_string())).into_iter().collect();
    if !vorspann.trim().is_empty() {
        n.push(Nachricht::nutzer(vorspann.to_string()));
    }
    for (rolle, inhalt) in verlauf {
        n.push(match rolle.as_str() {
            "assistant" => Nachricht::modell(inhalt.clone()),
            "system" => Nachricht::system(inhalt.clone()),
            _ => Nachricht::nutzer(inhalt.clone()),
        });
    }
    n.push(Nachricht::nutzer(text.to_string()));
    n
}

/// Eine offene Frage: Kennung, Vorspann, Verlauf, Text.
type OffeneFrage = (String, String, Vec<(String, String)>, String);

fn fragen(args: &[String]) -> i32 {
    use std::io::Write;
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl fragen: {m}");
            return 1;
        }
    };
    kapazitaet_anwenden(&e);
    let (artefakt, _) = artefakt_und_rest(args, &e);
    let Some(artefakt) = artefakt else {
        eprintln!("myl fragen: es fehlt das Artefaktverzeichnis");
        return 2;
    };
    let (Some(ein), Some(aus)) = (wert(args, "--datei"), wert(args, "--aus")) else {
        eprintln!("myl fragen: --datei <eingabe.jsonl> und --aus <antworten.jsonl> sind noetig");
        return 2;
    };
    let erledigt = beantwortet(&std::fs::read_to_string(&aus).unwrap_or_default());
    let offen = match std::fs::read_to_string(&ein).map_err(|f| format!("{ein}: {f}")).and_then(|t| offene_fragen(&t, &erledigt)) {
        Ok(o) => o,
        Err(f) => {
            eprintln!("myl fragen: {f}");
            return 2;
        }
    };
    eprintln!("[myl] {} Fragen offen, {} schon beantwortet", offen.len(), erledigt.len());
    if offen.is_empty() {
        return 0;
    }
    let mut m = match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("myl fragen: {f}");
            return 1;
        }
    };
    m.grenze = zahl(args, "--token").unwrap_or(e.modell.token);
    arbeitskontext_setzen(&mut m, &e);
    m.denken = denken_gewaehlt(args, &e);
    saat_setzen(&mut m, args, &e);
    let grundsaetze = match m.grundsaetze(e.oberflaeche.sprache) {
        Ok(g) => g,
        Err(f) => {
            eprintln!("myl: {f}");
            return 1;
        }
    };
    let mut datei = match std::fs::OpenOptions::new().create(true).append(true).open(&aus) {
        Ok(d) => d,
        Err(f) => {
            eprintln!("myl fragen: {aus}: {f}");
            return 1;
        }
    };
    let ohne_grundsaetze = args.iter().any(|a| a == "--ohne-grundsaetze");
    let beginn = std::time::Instant::now();
    for (i, (id, vorspann, verlauf, text)) in offen.iter().enumerate() {
        let anfang = std::time::Instant::now();
        let zeile = match myl_client::schutzfilter::abweisen(text, e.oberflaeche.sprache, "myl-fragen") {
            Some(satz) => myl_client::serde_json::json!({"id": id, "fehler": satz}),
            None => match m.chat("lokal", &{
                fragen_nachrichten(grundsaetze.as_deref().filter(|_| !ohne_grundsaetze), vorspann, verlauf, text)
            }, Some(m.grenze as u32)) {
                Ok(a) => myl_client::serde_json::json!({"id": id, "antwort": a.text, "prompt_token": a.prompt_token, "antwort_token": a.antwort_token, "millisekunden": anfang.elapsed().as_millis() as u64}),
                Err(f) => myl_client::serde_json::json!({"id": id, "fehler": f.to_string()}),
            },
        };
        if writeln!(datei, "{zeile}").and_then(|_| datei.flush()).is_err() {
            eprintln!("myl fragen: {aus}: nicht schreibbar");
            return 1;
        }
        eprintln!("[myl] {}/{} {id} ({} s)", i + 1, offen.len(), anfang.elapsed().as_secs());
    }
    eprintln!("[myl] Fertig: {} Fragen in {} s", offen.len(), beginn.elapsed().as_secs());
    0
}

fn modell(args: &[String]) -> i32 {
    let Some(artefakt) = args.first() else {
        eprintln!("myl modell: es fehlt das Artefaktverzeichnis");
        return 2;
    };
    // ⚑ `myl modell` gibt Auskunft ueber ein Artefakt, das der
    // Aufrufer ausdruecklich nennt, und ist keine Inbetriebnahme. Die
    // Freigabe wird trotzdem gelesen und nicht umgangen: Wer sein
    // Budget kleiner gesetzt hat, als das Artefakt gross ist, soll das
    // hier genauso erfahren wie beim Fragen.
    let kap = Einstellungen::lesen(&Einstellungen::vorgabepfad())
        .map(|e| e.kapazitaet)
        .unwrap_or_default();
    match Oertlichesmodell::laden(artefakt, &kap) {
        Ok(m) => {
            println!("Artefakt:  {artefakt}");
            println!("Vorlage:   {:?}", m.vorlage());
            // ⚑ Die Vorlage ist die Angabe, die am haeufigsten falsch
            // vermutet wird: Drei der vier Artefakte dieses Projekts
            // stammen aus Basisrepositorien und kennen keine
            // Rollenmarken.
            println!("Denkmodus: {}", if m.denken { "an" } else { "aus" });
            0
        }
        Err(e) => {
            eprintln!("myl modell: {e}");
            1
        }
    }
}


// --- ⚑ Die Agentenschleife, lokal -------------------------------------

/// Ein Werkzeug, das die Uhrzeit sagt.
///
/// ⚑ **Es steht hier als der einfachste ehrliche Fall.** Der Agent soll
/// beweisen, dass er ein Werkzeug **ruft**, und dafuer taugt eine
/// Auskunft, die das Modell selbst nicht haben kann. Ein Werkzeug, das
/// etwas ausrechnet, was das Modell auch raten koennte, belegt nichts.
struct Uhr;

/// Der Name der Uhr, an einer Stelle fuer Angebot und Ausfuehrung.
const UHR: &str = "current_time";

impl myl_local_agent::ausfuehrung::Werkzeugausfuehrung for Uhr {
    fn name(&self) -> &str {
        UHR
    }
    fn ausfuehren(
        &self,
        _argumente: &serde_json::Value,
    ) -> Result<String, myl_local_agent::ausfuehrung::Werkzeugfehler> {
        let jetzt = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok(format!("{} ({jetzt} seconds since 1970)", myl_local_agent::uhr::utc_text(jetzt)))
    }
}

fn agent(args: &[String]) -> i32 {
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl agent: {m}");
            return 1;
        }
    };
    kapazitaet_anwenden(&e);
    let (artefakt, rest) = artefakt_und_rest(args, &e);
    let Some(artefakt) = artefakt else {
        eprintln!("myl agent: es fehlt das Artefaktverzeichnis");
        return 2;
    };
    let auftrag = freitext(rest);
    if auftrag.trim().is_empty() {
        eprintln!("myl agent: es fehlt der Auftrag");
        return 2;
    }
    if let Some(s) = wert(args, "--skills") {
        myl_local_agent::skills::modusordner_setzen(Some(std::path::PathBuf::from(s)));
    }
    // ⛔️ Der Schutzfilter, wie bei `myl frage`.
    if let Some(satz) = myl_client::schutzfilter::abweisen(&auftrag, e.oberflaeche.sprache, "myl-agent") {
        eprintln!("{satz}");
        return 3;
    }
    let mut m = match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("myl agent: {e}");
            return 1;
        }
    };
    m.grenze = zahl(args, "--token").unwrap_or(e.modell.token);
    arbeitskontext_setzen(&mut m, &e);
    m.denken = denken_gewaehlt(args, &e);
    saat_setzen(&mut m, args, &e);

    // ⚑ Die Verdrahtung liegt in der Kiste und nicht hier, damit ein
    // Pruefstand sie **ohne geladenes Modell** fahren kann; siehe
    // `ruestung.rs`.
    let ruestung = match ruestung_fuer_diesen_lauf(&e, args, &auftrag) {
        Ok(r) => r,
        Err(m) => {
            eprintln!("myl agent: {m}");
            return 1;
        }
    };
    if let Some(ein) = ruestung.einhaengung.as_ref() {
        eprintln!(
            "[myl] eingehaengt: {} ({})",
            ein.wurzel().display(),
            if ein.darf_schreiben() { "lesen und schreiben" } else { "nur lesen" }
        );
    }
    let bezeugtes = !args.iter().any(|a| a == "--nur-verankert");
    let schritte = zahl(args, "--schritte").unwrap_or(e.agent.schrittgrenze());
    hinweis_betriebsart(bezeugtes, ruestung.kasten.angebote().len());
    let roh = args.iter().any(|a| a == "--roh");
    einen_auftrag(&m, m.grenze as u32, &ruestung, schritte, bezeugtes, roh, &auftrag)
}

/// Eine Sitzung: **das Modell einmal laden, dann viele Auftraege.**
///
/// # ⚑ Warum das der Unterschied zwischen brauchbar und unbrauchbar ist
///
/// Bei `myl agent` kostet jeder Auftrag das Laden des Artefakts, und
/// bei einem Modell dieser Groesse ist das die teuerste Zeit im ganzen
/// Ablauf: Sie faellt vor jedem Wort an und haengt an der Plattengroesse
/// des Modells, nicht an der Laenge der Frage. Wer damit **arbeiten**
/// will, zahlt sie einmal.
///
/// ⚑ **Fortgesetzt wird das Modell, nicht das Gespraech**, siehe
/// [`einen_auftrag`]: Jeder Auftrag bleibt eine eigene Sitzung mit
/// eigenem Schrittbudget.
fn sitzung(args: &[String]) -> i32 {
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl sitzung: {m}");
            return 1;
        }
    };
    // ⚑ **Über die Tür eines Knotens** (2026-11-15): kein Modell auf dieser
    //   Maschine, die Werkzeuge schon.
    if let Some(i) = args.iter().position(|a| a == "--tuer") {
        return sitzung_ueber_die_tuer(args, i, &e);
    }
    kapazitaet_anwenden(&e);
    let (artefakt, rest) = artefakt_und_rest(args, &e);
    let Some(artefakt) = artefakt else {
        eprintln!("myl sitzung: es fehlt das Artefaktverzeichnis");
        return 2;
    };
    let anfang = std::time::Instant::now();
    let mut m = match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("myl sitzung: {f}");
            return 1;
        }
    };
    m.grenze = zahl(rest, "--token").unwrap_or(e.modell.token);
    arbeitskontext_setzen(&mut m, &e);
    m.denken = denken_gewaehlt(rest, &e);
    saat_setzen(&mut m, rest, &e);
    let geladen = anfang.elapsed();

    let ruestung = match myl_local_agent::ruestung::ruesten(
        &agent_fuer_diesen_lauf(&e, rest),
        form_fuer_diesen_lauf(rest),
        satz_fuer_diesen_lauf(&e, rest),
        vec![werkzeug_uhr()],
    ) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("myl sitzung: {msg}");
            return 1;
        }
    };
    let bezeugtes = !rest.iter().any(|a| a == "--nur-verankert");
    let schritte = zahl(rest, "--schritte").unwrap_or(e.agent.schrittgrenze());
    let roh = rest.iter().any(|a| a == "--roh");

    println!("myl Sitzung");
    println!("  Modell:      {artefakt} ({:?}), in {:.1} s geladen", m.vorlage(), geladen.as_secs_f64());
    match ruestung.einhaengung.as_ref() {
        Some(ein) => println!(
            "  Eingehaengt: {} ({})",
            ein.wurzel().display(),
            if ein.darf_schreiben() { "lesen und schreiben" } else { "nur lesen" }
        ),
        None => println!("  Eingehaengt: nichts, also keine Dateiwerkzeuge"),
    }
    // ⚑ Befehle gibt es nur mit Schreiberlaubnis; dann steht hier, unter
    // welcher Grenze sie laufen.
    if let Some(ein) = ruestung.einhaengung.as_ref().filter(|ein| ein.darf_schreiben()) {
        println!("  Sandbox:     {}", myl_local_agent::sandkasten::ansage(ein.sandkasten()));
    }
    println!(
        "  Werkzeuge:   {} ({})",
        ruestung.kasten.angebote().len(),
        ruestung
            .kasten
            .angebote()
            .iter()
            .map(|w| w.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "  Betriebsart: {}",
        if bezeugtes { "Alles, bezeugte Werkzeuge laufen" } else { "NurVerankert, lokale Werkzeuge gesperrt" }
    );
    sitzungsschleife(&m, m.grenze as u32, &ruestung, schritte, bezeugtes, roh, &|| ())
}

/// **`myl sitzung --tuer HOST:PORT [--agent NAME] [--frist S] [--nachkauf
/// WALLET [--vorrat RUNDEN]]`**: der Agent
/// mit Werkzeugen auf dieser Maschine, das Modell im Netz (2026-11-15).
///
/// ⚑ Jede Runde geht als fertiger Prompt in der Vorlage des Modells an die
/// Tür ([`myl_client::tuerweg`]) und wird mit der Vollmacht des Agenten
/// bezahlt. Je Auftrag steht auf dem Fehlerkanal, wie viele Runden und Token
/// über die Tür gingen; die Token heraus sind die abgebuchten Credits.
/// ⚑ **Die Werkzeugkiste nach dem Netzmodell** (Festlegung des
/// Projektinhabers vom 2026-11-16): Ohne `--werkzeuge` und ohne eigens
/// eingestellte Kiste bekommt ein großes Netzmodell über die Tür `Advanced`,
/// wie ein großes eigenes Artefakt; die Größe steht im Namen, den die Tür
/// nennt. 📌 Im Auftragslauf rechnete das 35B mit `Base` und konnte nichts
/// ausrechnen lassen; drei Aufträge scheiterten am Kopfrechnen.
///
/// ⚑ **`Advanced` heißt `run_command`**, und die Zeile im Protokoll sagt,
/// unter welcher Grenze es läuft (`myl_local_agent::sandkasten`).
fn kiste_ueber_die_tuer(e: &Einstellungen, rest: &[String], tuer: &myl_local_agent::Tuerklient) -> myl_local_agent::werkzeuge::Werkzeugkiste {
    let ausdruecklich = rest.iter().any(|a| a == "--werkzeuge") || agent_fuer_diesen_lauf(e, rest).kistenordner.is_some();
    if ausdruecklich {
        return satz_fuer_diesen_lauf(e, rest);
    }
    match tuer.modelle() {
        Ok(namen) if !namen.is_empty() => {
            let (kiste, grund) = myl_local_agent::werkzeuge::Werkzeugkiste::fuer_modellname(&namen[0]);
            println!("  Werkzeuge:   {} nach dem Netzmodell ({grund})", kiste.name());
            if kiste == myl_local_agent::werkzeuge::Werkzeugkiste::Advanced {
                println!("  Sandbox:     {}", myl_local_agent::sandkasten::ansage(agent_fuer_diesen_lauf(e, rest).sandkasten));
            }
            kiste
        }
        _ => satz_fuer_diesen_lauf(e, rest),
    }
}

fn sitzung_ueber_die_tuer(args: &[String], i: usize, e: &Einstellungen) -> i32 {
    let Some((wirt, port)) = tuer_angabe(args, i) else {
        eprintln!("myl sitzung: --tuer erwartet HOST:PORT");
        return 2;
    };
    let vollmacht = match vollmacht_des_agenten(args) {
        Ok(v) => v,
        Err(f) => {
            eprintln!("myl sitzung: {f}");
            return 1;
        }
    };
    let rest: Vec<String> = {
        let mut aus = Vec::new();
        let mut k = 0;
        while k < args.len() {
            if matches!(args[k].as_str(), "--tuer" | "--agent" | "--frist" | "--nachkauf" | "--vorrat" | "--relais" | "--relaisausweis") {
                k += 2;
                continue;
            }
            aus.push(args[k].clone());
            k += 1;
        }
        aus
    };
    // ⚑ **Eine halbe Stunde je Runde.** Über Pods mit dem 35B rechnet ein
    //   langer Prompt Minuten, und eine abgebrochene Runde ist bezahlt.
    let frist = std::time::Duration::from_secs(zahl(args, "--frist").unwrap_or(1800) as u64);
    // ⚑ **Nachkauf** (Fund 707): mit `--nachkauf WALLET` kauft der Klient vor
    //   einer Runde Credits nach, wenn das Guthaben sie nicht deckt, nie über
    //   den Rest des Sitzungsbudgets. Das Wallet wird hier entsperrt, bevor
    //   die Sitzung beginnt; der Agent bekommt den Schlüssel nicht.
    let nachkauf = match args.iter().position(|a| a == "--nachkauf").map(|j| args.get(j + 1).cloned().unwrap_or_default()) {
        None => None,
        Some(name) => {
            let vorrat = zahl(args, "--vorrat").map(|v| v as u64).unwrap_or(myl_client::bezahlen::VORRAT_RUNDEN);
            let bereit = leitung(args).and_then(|l| {
                let w = myl_client::wallet::laden(&name)?;
                entsperren_falls_noetig(&name)?;
                myl_client::bezahlen::Nachkaeufer::neu(l, w, &vollmacht, vorrat)
            });
            match bereit {
                Ok(n) => Some((name, vorrat, n)),
                Err(f) => {
                    eprintln!("myl sitzung: Nachkauf: {f}");
                    return 1;
                }
            }
        }
    };
    let nachkaufzeile = nachkauf.as_ref().map(|(name, vorrat, _)| format!("aus „{name}“, Vorrat {vorrat} Runden, höchstens bis zum Rest des Sitzungsbudgets"));
    let tuer = myl_local_agent::Tuerklient::neu(wirt.clone(), port, vollmacht).mit_frist(frist);
    // ⚑ Im Netz rechnet nur das 35B (Netzliste), dessen Familie die Vorlage
    //   mit Denkblock hat; ohne Denken sind beide ChatML-Formen gleich.
    let grenze = zahl(&rest, "--token").unwrap_or(e.modell.token) as u32;
    let kiste = kiste_ueber_die_tuer(e, &rest, &tuer);
    let mut weg = myl_client::tuerweg::Vorlagentuer::neu(tuer, myl_client::oertlich::Vorlage::ChatMlDenkblock, "myelith")
        .mit_deckel(grenze);
    if let Some((_, _, kaeufer)) = nachkauf {
        weg = weg.mit_vorlauf(Box::new(move |lage| {
            use myl_client::bezahlen::{Nachkaufbericht, RUNDE_GESCHAETZT};
            let runde = if lage.laengste_runde.is_zero() { RUNDE_GESCHAETZT } else { lage.laengste_runde };
            match kaeufer.vor_der_runde(lage.bedarf.max(1), lage.je_runde, lage.abgerechnet, runde, lage.abgelehnt)? {
                Nachkaufbericht::Genug => {}
                Nachkaufbericht::Gekauft { credits, myl, preis, epoche } => eprintln!(
                    "[myl] Nachkauf: {credits} Credits für {} MYL (Preis {preis}, Epoche {epoche})",
                    myl_client::mining::myl_text(myl)
                ),
            }
            Ok(())
        }));
    }
    let ruestung = match myl_local_agent::ruestung::ruesten(
        &agent_fuer_diesen_lauf(e, &rest),
        form_fuer_diesen_lauf(&rest),
        kiste,
        vec![werkzeug_uhr()],
    ) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("myl sitzung: {msg}");
            return 1;
        }
    };
    let bezeugtes = !rest.iter().any(|a| a == "--nur-verankert");
    let schritte = zahl(&rest, "--schritte").unwrap_or(e.agent.schrittgrenze());
    let roh = rest.iter().any(|a| a == "--roh");
    println!("myl Sitzung");
    println!("  Modell:      im Netz, über die Tür {wirt}:{port}, je Runde höchstens {grenze} Token");
    if let Some(z) = &nachkaufzeile {
        println!("  Nachkauf:    {z}");
    }
    match ruestung.einhaengung.as_ref() {
        Some(ein) => println!(
            "  Eingehaengt: {} ({})",
            ein.wurzel().display(),
            if ein.darf_schreiben() { "lesen und schreiben" } else { "nur lesen" }
        ),
        None => println!("  Eingehaengt: nichts, also keine Dateiwerkzeuge"),
    }
    let melden = || {
        let s = weg.stand();
        eprintln!("[myl] über die Tür: {} Runden, {} Token hinein, {} heraus", s.runden, s.hinein, s.heraus);
    };
    sitzungsschleife(&weg, grenze, &ruestung, schritte, bezeugtes, roh, &melden)
}

/// Die Schleife einer Sitzung: je Zeile ein Auftrag, bis `:ende` oder
/// Dateiende. `danach` läuft nach jedem Auftrag.
fn sitzungsschleife(
    weg: &dyn myl_local_agent::Modellweg,
    grenze: u32,
    ruestung: &myl_local_agent::ruestung::Ruestung,
    schritte: usize,
    bezeugtes: bool,
    roh: bool,
    danach: &dyn Fn(),
) -> i32 {
    println!("  `:hilfe` zeigt die Befehle, `:ende` beendet.\n");

    let eingabe = std::io::stdin();
    loop {
        // ⚑ Der Zeilenanfang muss **vor** dem Lesen sichtbar sein,
        // sonst sitzt der Nutzer vor einem leeren Schirm und haelt die
        // Sitzung fuer haengend.
        print!("myl> ");
        if std::io::Write::flush(&mut std::io::stdout()).is_err() {
            return 1;
        }
        let mut zeile = String::new();
        match std::io::BufRead::read_line(&mut eingabe.lock(), &mut zeile) {
            // Dateiende: der uebliche Weg hinaus.
            Ok(0) => {
                println!();
                return 0;
            }
            Ok(_) => {}
            Err(f) => {
                eprintln!("myl sitzung: {f}");
                return 1;
            }
        }
        let auftrag = match deuten(&zeile) {
            Zeile::Leer => continue,
            Zeile::Ende => return 0,
            Zeile::Hilfe => {
                println!("  :werkzeuge  Was der Agent rufen kann");
                println!("  :ende       Sitzung beenden (auch Strg-D)");
                println!("  alles andere ist ein Auftrag.");
                continue;
            }
            Zeile::Werkzeuge => {
                for w in ruestung.kasten.angebote() {
                    println!("  {:<16} {}", w.name, w.beschreibung);
                }
                continue;
            }
            Zeile::Auftrag(a) => a.to_string(),
        };
        let anfang = std::time::Instant::now();
        einen_auftrag(weg, grenze, ruestung, schritte, bezeugtes, roh, &auftrag);
        danach();
        eprintln!("[myl] {:.1} s", anfang.elapsed().as_secs_f64());
    }
}

/// Was von einem Lauf auf dem Schirm landet.
///
/// # ⚑ Warum nicht einfach alle Nachrichten
///
/// Der rohe Verlauf enthaelt die **Systemnachricht mit den
/// Werkzeugschemata**, und die ist laenger als jede Antwort. Sie bei
/// jedem Auftrag mitzudrucken macht aus einer Sitzung eine Wand aus
/// JSON, in der die eigentliche Antwort untergeht.
///
/// ⚑ **Gezeigt wird der Weg, nicht das Protokoll:** je Werkzeugaufruf
/// eine Zeile, am Ende die Antwort. `--roh` gibt den vollen Verlauf,
/// denn wer einen Fehler sucht, braucht ihn.
fn zeigen(nachrichten: &[myl_local_agent::tuerklient::Nachricht], roh: bool) {
    if roh {
        for n in nachrichten {
            println!("[{}] {}", n.role, myl_client::terminal::fuer_ausgabe(&n.content));
        }
        return;
    }
    // Die letzte Antwort des Modells ohne Werkzeugaufruf ist das
    // Ergebnis; alles davor ist der Weg dorthin.
    let mut letzte: Option<&str> = None;
    for n in nachrichten {
        match n.role.as_str() {
            "assistant" => {
                let rufe = myl_local_agent::werkzeug::vorschlaege(&n.content);
                if rufe.is_empty() {
                    letzte = Some(n.content.trim());
                } else {
                    // ⚑ **Der Text neben dem Aufruf gehoert dazu.** Ein
                    // Modell schreibt vor dem Werkzeug oft hin, was es
                    // vorhat, und genau daran erkennt man einen falschen
                    // Plan, bevor das Werkzeug ihn ausfuehrt. Ihn
                    // wegzulassen zeigte nur, DASS etwas gerufen wurde.
                    let dazwischen = myl_local_agent::lauf::ohne_aufrufe(&n.content);
                    if !dazwischen.is_empty() {
                        println!("  {}", myl_client::terminal::fuer_ausgabe(&dazwischen));
                    }
                    for r in &rufe {
                        match r {
                            Ok(v) => println!("  → {} {}", v.name, myl_client::terminal::fuer_ausgabe(&myl_local_agent::lauf::kurzform(&v.arguments))),
                            Err(u) => println!("  → unlesbarer Aufruf: {}", myl_client::terminal::fuer_ausgabe(&u.roh)),
                        }
                    }
                }
            }
            "tool" => println!("  ← {}", myl_client::terminal::fuer_ausgabe(&myl_local_agent::lauf::eine_zeile(&n.content, 100))),
            _ => {}
        }
    }
    match letzte {
        Some(t) if !t.is_empty() => println!("{}", myl_client::terminal::fuer_ausgabe(t)),
        // ⚑ **Kein stilles Nichts.** Ein Lauf ohne Schlussantwort ist
        // ein Befund: Das Modell ist in Werkzeugaufrufen steckengeblieben
        // oder an der Schrittgrenze gelandet.
        _ => println!("(keine Schlussantwort; `--roh` zeigt den vollen Verlauf)"),
    }
}




/// Setzt um, was der Nutzer an Kapazitaet freigegeben hat.
///
/// # ⚑ Warum eine Einstellung wirken muss oder verschwinden
///
/// `kap.kerne` liess sich bis zum 2026-09-08 setzen, anzeigen und
/// abspeichern, und **gelesen hat sie niemand**: Der Rechenpfad fragte
/// `available_parallelism` und nahm die ganze Maschine. Eine
/// Einstellung, die nichts bewirkt, ist schlimmer als keine, denn sie
/// sieht aus wie eine Zusage.
///
/// ⚑ **Sie aendert kein Ergebnis, nur die Laufzeit.** Der Beleg ist
/// die Pruefung `dieselbe_antwort_bei_jeder_kernzahl` in der Kernkiste.
fn kapazitaet_anwenden(e: &Einstellungen) {
    // ⚑ **Umgesetzt wird in der Kiste** (seit dem 2026-09-16). Hier
    // stand dieselbe Zeile wie im Fenster, und in der Konsole stand
    // gar keine (Fund 381). **Drei Bedieninstrumente, eine Freigabe.**
    myl_client::hardware::anwenden(e);
}

/// Was eine eingegebene Zeile bedeutet.
///
/// ⚑ **Getrennt von der Schleife, damit sie pruefbar ist.** Solange die
/// Deutung mitten in einer Ein- und Ausgabeschleife stand, war der
/// einzige Weg zu ihr eine Sitzung mit geladenem Modell, und deshalb
/// wurde sie nie geprueft.
#[derive(Debug, PartialEq, Eq)]
enum Zeile<'a> {
    Leer,
    Ende,
    Hilfe,
    Werkzeuge,
    Auftrag(&'a str),
}

/// ⚑ **Ein Doppelpunkt am Anfang ist ein Befehl, sonst nichts.** Ein
/// unbekannter Befehl geht deshalb NICHT als Auftrag durch: `:wekzeuge`
/// mit Tippfehler an ein Modell zu schicken, das damit nichts anfangen
/// kann, kostet einen Ladevorgang und ergibt Unsinn.
fn deuten(zeile: &str) -> Zeile<'_> {
    let z = zeile.trim();
    if z.is_empty() {
        return Zeile::Leer;
    }
    match z {
        ":ende" | ":beenden" | ":q" => Zeile::Ende,
        ":hilfe" | ":h" | ":?" => Zeile::Hilfe,
        ":werkzeuge" | ":w" => Zeile::Werkzeuge,
        andere if andere.starts_with(':') => Zeile::Hilfe,
        andere => Zeile::Auftrag(andere),
    }
}

/// Die Uhr als Paar aus Angebot und Ausfuehrung.
fn werkzeug_uhr() -> (
    myl_local_agent::werkzeug::Werkzeug,
    Box<dyn myl_local_agent::ausfuehrung::Werkzeugausfuehrung>,
) {
    (
        myl_local_agent::werkzeug::Werkzeug::ohne_parameter(
            UHR,
            "Returns the current date, time (UTC) and weekday.",
        ),
        Box::new(Uhr),
    )
}

/// ⚑ **Derselbe Satz fuer den Menschen, den das Modell ohnehin
/// bekommt.** Ein lokales Werkzeug ist nicht nachrechenbar, also
/// bezeugt, also in der Vorgabebetriebsart gesperrt. Der Harness sagt
/// das dem Modell als Werkzeugantwort und laeuft weiter; der Nutzer
/// sieht sonst nur einen Agenten, der seine Werkzeuge nicht benutzt,
/// und haelt es fuer ein Modellproblem.
fn hinweis_betriebsart(bezeugtes: bool, wieviele: usize) {
    if !bezeugtes {
        eprintln!(
            "[myl] Betriebsart NurVerankert: die {wieviele} lokalen Werkzeuge sind \
             angemeldet, aber gesperrt, denn lokal heisst bezeugt und nicht \
             nachrechenbar. Ohne `--nur-verankert` laufen sie."
        );
    }
}

/// Ein Auftrag, von der Vollmacht bis zur Antwort.
///
/// ⚑ **Jeder Auftrag ist eine eigene Sitzung**, auch innerhalb von
/// `myl sitzung`. Das ist eine Entscheidung und keine Bequemlichkeit:
/// Schrittbudget und Belegkette des Sitzungskontrakts gelten **je
/// Sitzung**, und eine fortlaufende Unterhaltung, die den Zaehler bei
/// jedem Auftrag zurueckstellte, machte aus einer Obergrenze eine
/// Empfehlung. Was ueber Auftraege hinweg traegt, sind die
/// **geschriebenen Dateien** und nicht das Gespraechsprotokoll.
fn einen_auftrag(
    m: &dyn myl_local_agent::Modellweg,
    grenze: u32,
    ruestung: &myl_local_agent::ruestung::Ruestung,
    schritte: usize,
    bezeugtes: bool,
    roh: bool,
    auftrag: &str,
) -> i32 {
    // ⚑ **Jeder Auftrag bekommt sein Nachschlagebudget neu**
    // (2026-09-17): Die naechste Frage des Nutzers ist ein neuer Anlass
    // nachzulesen.
    ruestung.nachschlagebudget_zuruecksetzen();
    // ⚑ **Ueber den gemeinsamen Weg** (`myl_local_agent::lauf`), 2026-09-29.
    //   📌 Hier stand eine eigene Kopie der Schleife: dieselbe Vollmacht,
    //   derselbe Systemprompt, aber `ansageform: Default::default()` statt
    //   der Form der Ruestung, und ohne das, was der gemeinsame Weg dem
    //   Auftrag mitgibt (passende Skills, das heutige Datum). Aufgefallen
    //   ist es, weil das 30B in den mehrstufigen Auftraegen den Skill-
    //   Hinweis nie bekam, obwohl er gebaut und geprueft war. Zwei Wege
    //   zu derselben Schleife laufen auseinander, und der zweite meldet
    //   sich nicht.
    let erg = myl_local_agent::lauf::fahren(m, ruestung, schritte, bezeugtes, grenze, auftrag);
    zeigen(&erg.nachrichten, roh);
    saat_nennen(erg.saat);
    eprintln!("[myl] Ende: {:?}, {} Nachrichten", erg.ende, erg.nachrichten.len());
    match erg.ende {
        myl_local_agent::schleife::Ende::Fertig => 0,
        _ => 1,
    }
}

/// Die Auftraege eines nebenlaeufigen Laufs.
///
/// ⚑ **Ein Wort ist hier kein Auftrag, ein Argument ist einer.**
/// [`freitext`] fuegt alle Woerter zu **einem** Auftrag zusammen, und
/// genau das ist hier falsch: `myl auftraege "Lies A" "Lies B"` sind
/// zwei, nicht einer mit vier Woertern.
///
/// `--datei P` liest sie stattdessen zeilenweise; leere Zeilen und
/// solche mit `#` am Anfang fallen weg.
fn auftragsliste(args: &[String]) -> Result<Vec<String>, String> {
    if let Some(pfad) = wert(args, "--datei") {
        let inhalt = std::fs::read_to_string(&pfad).map_err(|e| format!("{pfad}: {e}"))?;
        return Ok(inhalt
            .lines()
            .map(str::trim)
            .filter(|z| !z.is_empty() && !z.starts_with('#'))
            .map(str::to_string)
            .collect());
    }
    let mut aus = Vec::new();
    let mut ueberspringen = false;
    for a in args {
        if ueberspringen {
            ueberspringen = false;
            continue;
        }
        if a.starts_with("--") {
            ueberspringen = MIT_WERT.contains(&a.as_str());
            continue;
        }
        aus.push(a.clone());
    }
    Ok(aus)
}

fn auftraege(args: &[String]) -> i32 {
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl auftraege: {m}");
            return 1;
        }
    };
    kapazitaet_anwenden(&e);
    let (artefakt, rest) = artefakt_und_rest(args, &e);
    let Some(artefakt) = artefakt else {
        eprintln!("myl auftraege: es fehlt das Artefaktverzeichnis");
        return 2;
    };
    let liste = match auftragsliste(rest) {
        Ok(l) => l,
        Err(m) => {
            eprintln!("myl auftraege: {m}");
            return 2;
        }
    };
    if liste.is_empty() {
        eprintln!("myl auftraege: es fehlen die Auftraege (je einer als Argument, oder --datei P)");
        return 2;
    }
    let mut m = match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("myl auftraege: {f}");
            return 1;
        }
    };
    m.grenze = zahl(rest, "--token").unwrap_or(e.modell.token);
    arbeitskontext_setzen(&mut m, &e);
    m.denken = denken_gewaehlt(rest, &e);
    saat_setzen(&mut m, rest, &e);
    let ruestung = match myl_local_agent::ruestung::ruesten(
        &agent_fuer_diesen_lauf(&e, rest),
        form_fuer_diesen_lauf(rest),
        satz_fuer_diesen_lauf(&e, rest),
        vec![werkzeug_uhr()],
    ) {
        Ok(r) => r,
        Err(msg) => {
            eprintln!("myl auftraege: {msg}");
            return 1;
        }
    };
    let bezeugtes = !rest.iter().any(|a| a == "--nur-verankert");
    let roh = rest.iter().any(|a| a == "--roh");
    let schritte = zahl(rest, "--schritte").unwrap_or(e.agent.schrittgrenze());
    hinweis_betriebsart(bezeugtes, ruestung.kasten.angebote().len());
    viele_auftraege(&m, &ruestung, schritte, bezeugtes, roh, &liste)
}


/// Mehrere Auftraege nebenlaeufig, ueber **ein** geladenes Modell.
///
/// # ⚑ Warum ein Modell fuer alle reicht
///
/// [`Modellweg::chat`] nimmt `&self`, die Gewichte liegen hinter einem
/// `Arc`, und der Rechenpfad haelt keinen veraenderlichen Zustand;
/// `das_modell_laesst_sich_ueber_faeden_teilen` haelt das als
/// Uebersetzungsfehler fest. Ein 4B-Artefakt je Unteragent waere kein
/// Nebenlaeufigkeitsentwurf, sondern eine Speichersperre.
///
/// # ⚑ Und warum das Kernbudget geteilt werden MUSS
///
/// Der Rechenpfad verteilt eine Matrixmultiplikation selbst ueber
/// mehrere Faeden, bis zur Kerngrenze. Laufen `k` Unteragenten, will
/// jeder von ihnen bis zu `n` Faeden, und die Maschine bekommt `k · n`.
/// **Das ist nicht schneller, sondern langsamer:** Die Faeden nehmen
/// sich gegenseitig die Kerne weg, und dazu kommt der Startaufwand je
/// Matrix.
///
/// Deshalb wird die Grenze **vor** dem Start auf `n / k` gesetzt,
/// mindestens eins. 📌 Sie gilt fuer den ganzen Prozess und wird
/// danach **nicht** zurueckgesetzt: Wer sie zuruecksetzte, waehrend
/// noch ein Faden rechnet, aenderte dessen Aufteilung mitten im Lauf.
fn viele_auftraege(
    m: &Oertlichesmodell,
    ruestung: &myl_local_agent::ruestung::Ruestung,
    schritte: usize,
    bezeugtes: bool,
    roh: bool,
    auftraege: &[String],
) -> i32 {
    let kerne = integer_llm_runtime::kapazitaet::kerne();
    let je_agent = (kerne / auftraege.len().max(1)).max(1);
    integer_llm_runtime::kapazitaet::kerne_setzen(je_agent);
    eprintln!(
        "[myl] {} Auftraege nebenlaeufig, {kerne} Kerne, {je_agent} je Auftrag",
        auftraege.len()
    );

    // ⚑ **Gesammelt statt gedruckt.** Zwei Faeden, die gleichzeitig
    // schreiben, ergeben eine Ausgabe, in der keine Antwort mehr einem
    // Auftrag zuzuordnen ist. Gedruckt wird nach dem Zusammenlaufen,
    // in der Reihenfolge der Auftraege.
    let ergebnisse: Vec<(usize, myl_local_agent::lauf::Ausgang)> = std::thread::scope(|s| {
        let griffe: Vec<_> = auftraege
            .iter()
            .enumerate()
            .map(|(i, a)| s.spawn(move || (i, myl_local_agent::lauf::fahren(m, ruestung, schritte, bezeugtes, m.grenze as u32, a))))
            .collect();
        griffe.into_iter().filter_map(|g| g.join().ok()).collect()
    });

    let mut sortiert = ergebnisse;
    sortiert.sort_by_key(|(i, _)| *i);
    let mut fehler = 0;
    for (i, aus) in &sortiert {
        println!("\n=== Auftrag {} : {}", i + 1, auftraege[*i]);
        zeigen(&aus.nachrichten, roh);
        eprintln!("[myl] Auftrag {}: {:?}, {:.1} s", i + 1, aus.ende, aus.sekunden);
        saat_nennen(aus.saat);
        if !matches!(aus.ende, myl_local_agent::schleife::Ende::Fertig) {
            fehler += 1;
        }
    }
    if fehler > 0 {
        eprintln!("[myl] {fehler} von {} Auftraegen nicht fertig", sortiert.len());
        return 1;
    }
    0
}



#[cfg(test)]
mod schalter {
    use super::*;

    fn worte(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    fn grund() -> Einstellungen {
        Einstellungen {
            agent: myl_client::einstellungen::Agenteneinstellung {
                schritte: Some(6),
                wurzel: Some("/vorher".into()),
                schreiben: true,
                kistenordner: None,
                warnung: true,
                modus: Default::default(),
                blick_bildschirm: false,
                blick_kamera: false,
                web_recherche: false,
                text_kennzeichnen: true,
                sandkasten: true,
                netzsaat: None,
                modul: None,
                modulkiste: None,
            },
            ..Einstellungen::default()
        }
    }

    #[test]
    fn ohne_schalter_gilt_die_ablage() {
        let a = agent_fuer_diesen_lauf(&grund(), &worte(&["irgendein Auftrag"]));
        assert_eq!(a.wurzel.as_deref(), Some("/vorher"));
        assert!(a.schreiben);
    }

    /// ⚑ **Eine genannte Wurzel bringt ihre Schreibrechte selbst mit
    /// oder gar nicht.** Sonst erbte eine fremde Einhaengung nebenbei
    /// die Erlaubnis, die fuer eine andere gedacht war.
    #[test]
    fn eine_genannte_wurzel_erbt_das_schreiben_nicht() {
        let a = agent_fuer_diesen_lauf(&grund(), &worte(&["--wurzel", "/neu"]));
        assert_eq!(a.wurzel.as_deref(), Some("/neu"));
        assert!(!a.schreiben, "die genannte Wurzel hat das Schreiben geerbt");
    }

    #[test]
    fn genannte_wurzel_mit_genanntem_schreiben() {
        let a = agent_fuer_diesen_lauf(&grund(), &worte(&["--wurzel", "/neu", "--schreiben"]));
        assert_eq!(a.wurzel.as_deref(), Some("/neu"));
        assert!(a.schreiben);
    }

    /// Ohne genannte Wurzel darf `--schreiben` die eingestellte
    /// freischalten: Sie ist die, die der Nutzer selbst gewaehlt hat.
    #[test]
    fn schreiben_allein_gilt_der_eingestellten_wurzel() {
        let mut e = grund();
        e.agent.schreiben = false;
        let a = agent_fuer_diesen_lauf(&e, &worte(&["--schreiben"]));
        assert_eq!(a.wurzel.as_deref(), Some("/vorher"));
        assert!(a.schreiben);
    }

    /// Die Hilfe nennt jedes Feld, das `setzen` kennt.
    #[test]
    fn die_hilfe_nennt_jedes_feld() {
        let h = hilfe();
        assert!(!h.contains("{FELDER}"), "der Platzhalter blieb stehen");
        for f in myl_client::einstellungen::FELDER.iter() {
            assert!(h.contains(f.name), "{} fehlt in der Hilfe", f.name);
        }
    }

    /// ⚑ **Jeder Schalter, hinter dem ein Wert steht, muss in
    /// `MIT_WERT` stehen**, sonst haelt `freitext` den Wert fuer einen
    /// Teil des Auftrags. Geprueft wird gegen die Hilfe, denn dort
    /// steht die Liste fuer den Menschen.
    #[test]
    fn kein_wertschalter_fehlt() {
        // In der Hilfe steht ein Schalter mit Wert als `--name X`.
        let mut aus_der_hilfe: Vec<String> = Vec::new();
        for zeile in HILFE.lines() {
            let z = zeile.trim();
            let mut teile = z.split_whitespace();
            let (Some(a), Some(b)) = (teile.next(), teile.next()) else { continue };
            if a.starts_with("--") && !b.starts_with("--") && b.len() <= 2 {
                aus_der_hilfe.push(a.to_string());
            }
        }
        aus_der_hilfe.sort();
        aus_der_hilfe.dedup();
        assert!(!aus_der_hilfe.is_empty(), "die Hilfe nennt keinen Schalter mit Wert");
        for schalter in &aus_der_hilfe {
            assert!(
                MIT_WERT.contains(&schalter.as_str()),
                "{schalter} nimmt laut Hilfe einen Wert, steht aber nicht in MIT_WERT"
            );
        }
        // ⚑ Und die Gegenrichtung: ein Eintrag in `MIT_WERT`, den die
        // Hilfe nicht nennt, ist ein Schalter, den niemand findet.
        let mut soll: Vec<&str> = MIT_WERT.to_vec();
        soll.sort();
        assert_eq!(
            aus_der_hilfe, soll,
            "Hilfe und MIT_WERT nennen nicht dieselben Schalter"
        );
    }

    /// 📌 Der Fall, der den Eintrag noetig machte.
    #[test]
    fn ein_pfad_wandert_nicht_in_den_auftrag() {
        let a = worte(&["Lies die Datei.", "--wurzel", "/tmp/x", "--bezeugtes"]);
        assert_eq!(freitext(&a), "Lies die Datei.");
    }

    #[test]
    fn ein_schalter_ohne_wert_aendert_nichts() {
        let a = agent_fuer_diesen_lauf(&grund(), &worte(&["--wurzel"]));
        assert_eq!(a.wurzel.as_deref(), Some("/vorher"));
    }
}

#[cfg(test)]
mod eichproben {
    use super::*;

    /// ⚑ **Testbild und Testton sind, was sie sein sollen**: Die Sinne
    /// erkennen sie an ihren Kopfbytes, und die Groessen stimmen mit dem Kopf.
    #[test]
    fn bild_und_ton_der_eichung_werden_erkannt() {
        let bild = probebild();
        assert_eq!(myl_client::anhang::art_bestimmen(&bild, "probe.bmp"), myl_senses::Art::Bild);
        assert_eq!(u32::from_le_bytes(bild[2..6].try_into().unwrap()) as usize, bild.len());
        let ton = probeton();
        assert_eq!(myl_client::anhang::art_bestimmen(&ton, "probe.wav"), myl_senses::Art::Ton);
        assert_eq!(u32::from_le_bytes(ton[4..8].try_into().unwrap()) as usize + 8, ton.len());
    }
}

#[cfg(test)]
mod auftragsliste_probe {
    use super::*;

    fn worte(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    /// ⚑ **Ein Argument ist ein Auftrag, nicht ein Wort.**
    /// `freitext` fuegt alles zu einem zusammen, und das waere hier
    /// genau falsch.
    #[test]
    fn jedes_argument_ist_ein_eigener_auftrag() {
        let a = worte(&["Lies die Datei A.", "Schreibe nach B."]);
        assert_eq!(
            auftragsliste(&a).expect("Liste"),
            vec!["Lies die Datei A.".to_string(), "Schreibe nach B.".to_string()]
        );
    }

    #[test]
    fn schalter_und_ihre_werte_fallen_heraus() {
        let a = worte(&["Auftrag A", "--schritte", "8", "--bezeugtes", "Auftrag B", "--roh"]);
        assert_eq!(
            auftragsliste(&a).expect("Liste"),
            vec!["Auftrag A".to_string(), "Auftrag B".to_string()]
        );
    }

    #[test]
    fn ohne_auftrag_bleibt_die_liste_leer() {
        assert!(auftragsliste(&worte(&["--roh"])).expect("Liste").is_empty());
    }

    /// Aus einer Datei, mit Kommentaren und Leerzeilen.
    #[test]
    fn eine_datei_wird_zeilenweise_gelesen() {
        let d = tempfile::tempdir().expect("Verzeichnis");
        let p = d.path().join("auftraege.txt");
        std::fs::write(&p, "# ein Kommentar\nErster Auftrag\n\n  Zweiter Auftrag  \n")
            .expect("schreiben");
        let a = worte(&["--datei", p.to_str().expect("Pfad")]);
        assert_eq!(
            auftragsliste(&a).expect("Liste"),
            vec!["Erster Auftrag".to_string(), "Zweiter Auftrag".to_string()]
        );
    }

    /// 📌 Eine fehlende Datei ist ein Fehler und keine leere Liste: Ein
    /// Lauf ohne Auftraege saehe aus wie ein Lauf, in dem nichts zu tun
    /// war.
    #[test]
    fn eine_fehlende_datei_meldet_sich() {
        assert!(auftragsliste(&worte(&["--datei", "/gibtesnicht/x.txt"])).is_err());
    }
}

#[cfg(test)]
mod fragen_tests {
    use super::*;

    #[test]
    fn fragen_laesst_die_grundsaetze_auf_wunsch_weg() {
        let mit = fragen_nachrichten(Some("Regeln"), "", &[], "Text");
        assert_eq!(mit.iter().map(|n| n.role.as_str()).collect::<Vec<_>>(), ["system", "user"]);
        let ohne = fragen_nachrichten(None, "Vorspann", &[], "Text");
        assert_eq!(ohne.iter().map(|n| n.role.as_str()).collect::<Vec<_>>(), ["user", "user"]);
        // Mit Verlauf: das Gespraech davor in seiner Reihenfolge, dann die Frage.
        let verlauf = [("user".to_string(), "Frage 1".to_string()), ("assistant".to_string(), "Antwort 1".to_string())];
        let folge = fragen_nachrichten(Some("Regeln"), "", &verlauf, "Frage 2");
        assert_eq!(folge.iter().map(|n| n.role.as_str()).collect::<Vec<_>>(), ["system", "user", "assistant", "user"]);
        assert_eq!(folge[2].content, "Antwort 1");
    }

    #[test]
    fn fragen_setzt_fort_und_meldet_unlesbares() {
        let eingabe = "{\"id\": \"a\", \"text\": \"Eins\"}\n\n{\"id\": \"b\", \"text\": \"Zwei\"}\n";
        let erledigt = beantwortet("{\"id\": \"a\", \"antwort\": \"x\"}\nkaputt\n");
        let offen = offene_fragen(eingabe, &erledigt).expect("lesbar");
        assert_eq!(offen, vec![("b".to_string(), String::new(), Vec::new(), "Zwei".to_string())], "a ist schon beantwortet");
        // Mit Vorspann: er steht getrennt neben dem Text.
        let mit = offene_fragen("{\"id\": \"c\", \"vorspann\": \"Fest.\", \"text\": \"Drei\"}", &Default::default()).expect("lesbar");
        assert_eq!(mit, vec![("c".to_string(), "Fest.".to_string(), Vec::new(), "Drei".to_string())]);
        // Mit Verlauf.
        let v = offene_fragen("{\"id\": \"d\", \"verlauf\": [[\"user\", \"F\"], [\"assistant\", \"A\"]], \"text\": \"Vier\"}", &Default::default()).expect("lesbar");
        assert_eq!(v[0].2, vec![("user".to_string(), "F".to_string()), ("assistant".to_string(), "A".to_string())]);
        // Gegenproben: eine unlesbare Zeile und eine ohne Text sind Fehler mit Zeilennummer.
        assert!(offene_fragen("{\"id\": \"a\"}", &Default::default()).unwrap_err().contains("Zeile 1"));
        assert!(offene_fragen("x\n{\"id\":1}", &Default::default()).unwrap_err().contains("Zeile 1"));
    }
}

#[cfg(test)]
mod sitzungsdeutung {
    use super::*;

    #[test]
    fn leere_zeilen_sind_kein_auftrag() {
        assert_eq!(deuten(""), Zeile::Leer);
        assert_eq!(deuten("   \n"), Zeile::Leer);
    }

    #[test]
    fn die_befehle_werden_erkannt() {
        assert_eq!(deuten(":ende"), Zeile::Ende);
        assert_eq!(deuten("  :q  "), Zeile::Ende);
        assert_eq!(deuten(":hilfe"), Zeile::Hilfe);
        assert_eq!(deuten(":werkzeuge"), Zeile::Werkzeuge);
    }

    /// ⚑ Ein vertippter Befehl darf nicht als Auftrag an das Modell
    /// gehen: Das kostet einen Ladevorgang und ergibt Unsinn.
    #[test]
    fn ein_vertippter_befehl_wird_kein_auftrag() {
        assert_eq!(deuten(":wekzeuge"), Zeile::Hilfe);
        assert_eq!(deuten(":"), Zeile::Hilfe);
    }

    #[test]
    fn ein_auftrag_bleibt_ein_auftrag() {
        assert_eq!(deuten("  Lies die Datei.  "), Zeile::Auftrag("Lies die Datei."));
        assert_eq!(deuten("Merke: das Wort"), Zeile::Auftrag("Merke: das Wort"));
    }

    /// **Jedes Feld des Katalogs steht in der Uebersicht.**
    ///
    /// 📌 **Fund 312.** Sie war von Hand gefuehrt und kannte zehn von
    /// dreizehn Feldern: `oberflaeche.sprache`, `agent.werkzeuge` und
    /// `ausgabe.ordner` liessen sich setzen und standen danach
    /// nirgends. **Wer ein Feld anlegt, soll es nicht an zwei Stellen
    /// anlegen muessen**, und wer es doch tut, soll es hier merken.
    #[test]
    fn die_uebersicht_zeigt_jedes_feld() {
        let e = Einstellungen::default();
        let zeilen = uebersicht(&e, 4);
        for f in myl_client::einstellungen::FELDER.iter() {
            assert!(
                zeilen.iter().any(|z| z.contains(f.name)),
                "`{}` fehlt in der Uebersicht von `myl einstellungen`",
                f.name
            );
        }
        assert_eq!(zeilen.len(), myl_client::einstellungen::FELDER.len());
    }

    /// **Und keine Zeile behauptet einen Wert, den es nicht gibt.**
    ///
    /// ⚑ Eine Grenze, die nicht gesetzt ist, ist keine Null. Beim
    /// Arbeitsordner steht die **Vorgabe**, die wirklich greift, und
    /// nur ohne Vorgabe „gar keine Dateiwerkzeuge".
    ///
    /// 📌 Bis zum 2026-09-15 stand hier fest „keine, ohne
    /// Dateiwerkzeuge", auch als die Vorgabe schon griff.
    #[test]
    fn was_nicht_gesetzt_ist_steht_als_solches_da() {
        let zeilen = uebersicht(&Einstellungen::default(), 4);
        let zeile = |name: &str| {
            zeilen.iter().find(|z| z.contains(name)).cloned().unwrap_or_default()
        };
        assert!(zeile("kap.speicher").contains("ohne Grenze"), "{}", zeile("kap.speicher"));
        let w = zeile("agent.wurzel");
        match myl_client::Einstellungen::standard_wurzel() {
            Some(p) => assert!(w.contains(&p) && w.contains("Vorgabe"), "{w}"),
            None => assert!(w.contains("keine, ohne Dateiwerkzeuge"), "{w}"),
        }
        assert!(zeile("modell.artefakt").contains("(nicht gesetzt)"), "{}", zeile("modell.artefakt"));
    }

    /// **Die Einheit kommt aus der Beschriftung und nicht aus einer
    /// zweiten Liste.**
    #[test]
    fn eine_grenze_in_gibibyte_traegt_ihre_einheit() {
        let mut e = Einstellungen::default();
        e.kapazitaet.speicher_gib = Some(12);
        e.kapazitaet.kerne = Some(4);
        let zeilen = uebersicht(&e, 4);
        let zeile = |name: &str| zeilen.iter().find(|z| z.contains(name)).cloned().unwrap_or_default();
        assert!(zeile("kap.speicher").contains("12 GiB"), "{}", zeile("kap.speicher"));
        assert!(!zeile("kap.kerne").contains("GiB"), "{}", zeile("kap.kerne"));
    }
}

// ── Der Loop ────────────────────────────────────────────────────────

/// Strg-C, ein geschlossenes Terminal oder `kill`: sauber schliessen.
///
/// ⚑ **Schliessen, nicht Notaus** (Festlegung des Projektinhabers):
/// Das Vorhaben bleibt, wie es war, und `myl loop` macht beim naechsten
/// Aufruf genau dort weiter.
#[cfg(unix)]
fn schliessen_bei_signal() {
    extern "C" fn behandeln(_: libc::c_int) {
        // Nur atomare Speicherzugriffe: in einem Signalbehandler erlaubt.
        myl_local_agent::vorhaben::schliessen_anfordern();
    }
    // SAFETY: Der Behandler ruft nur `schliessen_anfordern`, das zwei
    // atomare Werte setzt.
    unsafe {
        for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(s, behandeln as extern "C" fn(libc::c_int) as libc::sighandler_t);
        }
    }
}

#[cfg(not(unix))]
fn schliessen_bei_signal() {}

fn schleife(args: &[String]) -> i32 {
    let e = match Einstellungen::lesen(&Einstellungen::vorgabepfad()) {
        Ok(e) => e,
        Err(m) => {
            eprintln!("myl loop: {m}");
            return 1;
        }
    };
    kapazitaet_anwenden(&e);
    let ablage = myl_local_agent::vorhaben::Ablage::vorgabe();
    // ⚑ Ein Lauf, der hart endete (Absturz, `kill`), hat seinen Task nicht
    //   mehr angehalten; das geschieht hier (siehe `nach_dem_schliessen`).
    if let Some(v) = ablage.nach_dem_schliessen(e.oberflaeche.sprache) {
        eprintln!("[myl] {} wurde beim Schließen angehalten. Fortsetzen: myl tasks resume {}", v.anzeigename(), v.kennung);
    }
    let ziel = freitext(args);
    if !ziel.trim().is_empty() {
        if let Some(satz) = myl_client::schutzfilter::abweisen(&ziel, e.oberflaeche.sprache, "myl-loop") {
            eprintln!("{satz}");
            return 3;
        }
        match ablage.anlegen(&ziel, myl_local_agent::vorhaben::jetzt()) {
            Ok(v) => eprintln!("[myl] Vorhaben {} angelegt: {}", v.kennung, v.ziel),
            Err(m) => {
                eprintln!("myl loop: {m}");
                return 1;
            }
        }
    }
    if let Some(h) = myl_local_agent::vorhaben::hinweis_vorgaben(&e.schleife, e.agent.modus, e.oberflaeche.sprache) {
        eprintln!("[myl] {h}");
    }
    let laeufer = match myl_local_agent::vorhaben::Laeufer::oeffnen(ablage, "myl loop") {
        Ok(l) => l,
        Err(m) => {
            eprintln!("myl loop: {m}");
            return 1;
        }
    };
    if laeufer.aktive() == 0 {
        eprintln!("[myl] Kein aktives Vorhaben. Anlegen mit: myl loop <ziel>");
        vorgelegte_nennen(&laeufer.ablage);
        return 0;
    }
    // ⚑ Die Marke steht, solange der Loop laeuft; so findet der naechste
    //   Start nach einem harten Ende den Task, der lief.
    let _ = laeufer.ablage.loop_aktiv_setzen(true);
    let artefakt = myl_local_agent::ort::absolut(&e.modell.artefakt);
    let mut m = match Oertlichesmodell::laden(&artefakt, &e.kapazitaet) {
        Ok(m) => m,
        Err(f) => {
            eprintln!("myl loop: {f}");
            return 1;
        }
    };
    m.grenze = zahl(args, "--token").unwrap_or(e.modell.token);
    arbeitskontext_setzen(&mut m, &e);
    m.denken = denken_gewaehlt(args, &e);
    saat_setzen(&mut m, args, &e);
    schliessen_bei_signal();

    let ruester = |mut zusaetzlich: myl_local_agent::vorhaben::Zusatzwerkzeuge, v: &myl_local_agent::vorhaben::Vorhaben| {
        zusaetzlich.push(werkzeug_uhr());
        let agent = v.agent_fuer(&agent_fuer_diesen_lauf(&e, args));
        myl_local_agent::ruestung::ruesten(
            &agent,
            form_fuer_diesen_lauf(args),
            satz_fuer_diesen_lauf(&e, args),
            zusaetzlich,
        )
    };
    let melden = |ev: myl_local_agent::vorhaben::Ereignis| {
        use myl_local_agent::vorhaben::Ereignis;
        match ev {
            Ereignis::Beginnt { kennung, ziel, runde } => eprintln!("\n[myl] {kennung}, Runde {runde}: {ziel}"),
            Ereignis::Geendet { vorhaben, bericht, pruefung, saat } => {
                println!("{}", myl_client::terminal::fuer_ausgabe(bericht.trim()));
                saat_nennen(saat);
                if let Some(p) = pruefung {
                    eprintln!("[myl] Prüfung: Fortschritt {}, erreicht {}. {}", ja_nein(p.fortschritt), ja_nein(p.erreicht), p.grund);
                }
                let zustand = myl_local_agent::vorhaben::zustandswort(&vorhaben, e.oberflaeche.sprache);
                eprintln!("[myl] {}: {zustand}", vorhaben.kennung);
            }
            Ereignis::Wartet { bis } => eprintln!(
                "[myl] Nichts fällig; die nächste Runde in {} Minuten. Strg-C schließt, `myl loop` macht dort weiter.",
                bis.saturating_sub(myl_local_agent::vorhaben::jetzt()).div_ceil(60)
            ),
            Ereignis::Fehler { kennung, grund } => eprintln!("[myl] {kennung} angehalten: {grund}"),
            Ereignis::OhneModell { grund } => eprintln!("[myl] Ohne Modell: {grund}"),
        }
    };
    myl_local_agent::vorhaben::fahren(
        &laeufer,
        &|runde| {
            runde(&m);
            Ok(())
        },
        &ruester,
        &e.schleife,
        e.oberflaeche.sprache,
        u32::try_from(m.grenze).unwrap_or(u32::MAX),
        &melden,
        &|| false,
        Some(&|m: myl_local_agent::schleife::Meldung<'_>| {
            if let myl_local_agent::schleife::Meldung::Aufruf { name, argumente } = m {
                let kurz: String = argumente.to_string().chars().take(100).collect();
                eprintln!("[werkzeug] {name} {kurz}");
            }
        }),
    );
    let geschlossen = myl_local_agent::vorhaben::schliessen_angefordert();
    let ablage = laeufer.ablage.clone();
    drop(laeufer);
    if geschlossen {
        // ⚑ **Schliessen haelt an** (Festlegung des Projektinhabers,
        //   2026-10-12), und weiter geht es nur auf Wunsch.
        match ablage.nach_dem_schliessen(e.oberflaeche.sprache) {
            Some(v) => eprintln!("\n[myl] Geschlossen; {} angehalten. Fortsetzen: myl tasks resume {}", v.anzeigename(), v.kennung),
            None => eprintln!("\n[myl] Geschlossen."),
        }
    } else {
        let _ = ablage.loop_aktiv_setzen(false);
        if myl_local_agent::notaus::ausgeloest() {
            eprintln!("\n[myl] Notaus. Fortsetzen mit `myl tasks resume <ID>`.");
        }
    }
    vorgelegte_nennen(&ablage);
    0
}

/// **Was auf den Menschen wartet** (eine Bestaetigung oder eine Antwort),
/// mit den Befehlen dazu.
fn vorgelegte_nennen(ablage: &myl_local_agent::vorhaben::Ablage) {
    for v in ablage.fortsetzbare() {
        if let myl_local_agent::vorhaben::Zustand::Vorgelegt { ergebnis, einwand } = &v.zustand {
            eprintln!("[myl] {} ({}) meldet das Ziel als erreicht: {ergebnis}", v.anzeigename(), v.kennung);
            if let Some(e) = einwand {
                eprintln!("[myl]   Die Prüfung widerspricht: {e}");
            }
            eprintln!("[myl]   Richtig? myl tasks confirm {k}   Weiterarbeiten: myl tasks rework {k} <wo>", k = v.kennung);
        }
        if let myl_local_agent::vorhaben::Zustand::Frage { frage } = &v.zustand {
            eprintln!("[myl] {} ({}) fragt dich: {frage}", v.anzeigename(), v.kennung);
            eprintln!("[myl]   Antworten: myl tasks answer {} <antwort>", v.kennung);
        }
    }
}

/// **`myl module`**: jedes gefundene Modul, geprueft oder mit Grund, und
/// was das eingestellte (`agent.modul`) einem Lauf mitbringt.
fn module_befehl() -> i32 {
    let wahl = myl_client::module::wahl();
    if wahl.is_empty() {
        println!("Keine Module. Sie liegen in {} an der Wurzel oder in {}.", myl_client::module::MODULORDNER, myl_client::module::einstellungsordner().join(myl_client::module::NUTZERMODULE).display());
    }
    for w in &wahl {
        match &w.grund {
            None => println!("{}  geprueft  {}", w.name, w.was),
            Some(g) => println!("{}  abgelehnt  {g}", w.name),
        }
    }
    let e = Einstellungen::lesen(&Einstellungen::vorgabepfad()).unwrap_or_default();
    match myl_client::module::eingestellter_zusatz(&e.agent) {
        None => println!("\nEingestellt: kein Modul (myl setzen agent.modul <name>)."),
        Some(Err(f)) => {
            println!("\nEingestellt: {f}");
            return 1;
        }
        Some(Ok(z)) => {
            println!("\nEingestellt: {}", z.name);
            let zeig = |p: &Option<std::path::PathBuf>| p.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".into());
            println!("  Kiste (ergaenzt die gewaehlte): {}", zeig(&z.kiste));
            println!("  Skills: {}", zeig(&z.skills));
            println!("  Programmkopie fuer die Werkzeuge: {}", zeig(&z.programm));
            println!("  Ohne Nachfrage: {}", if z.ohne_nachfrage.is_empty() { "-".into() } else { z.ohne_nachfrage.join(", ") });
        }
    }
    0
}

fn ja_nein(b: bool) -> &'static str {
    if b { "ja" } else { "nein" }
}

fn tasks_befehl(args: &[String]) -> i32 {
    let ablage = myl_local_agent::vorhaben::Ablage::vorgabe();
    let sprache = myl_client::Einstellungen::lesen(&myl_client::Einstellungen::vorgabepfad())
        .map(|e| e.oberflaeche.sprache)
        .unwrap_or_default();
    match (args.first().map(String::as_str), args.get(1)) {
        (None, _) => {
            let zeilen = ablage.liste(sprache);
            if zeilen.is_empty() {
                println!("Keine Tasks. Anlegen mit: myl loop <ziel>");
            }
            for z in zeilen {
                println!("{z}");
            }
            0
        }
        // ⚑ Anlegen, ohne zu fahren: So stehen mehrere Tasks in der
        //   Schlange, bevor `myl loop` beginnt.
        (Some("add"), Some(_)) => {
            // ⚑ `--abnahme <befehl>`: alles danach ist der Befehl (Punkt 4.7).
            let (ziel_teile, abnahme) = match args[1..].iter().position(|a| a == "--abnahme") {
                Some(i) => (&args[1..1 + i], Some(args[2 + i..].join(" "))),
                None => (&args[1..], None),
            };
            let ziel = ziel_teile.join(" ");
            if let Some(satz) = myl_client::schutzfilter::abweisen(&ziel, sprache, "myl-tasks") {
                eprintln!("{satz}");
                return 1;
            }
            match ablage.anlegen(&ziel, myl_local_agent::vorhaben::jetzt()) {
                Ok(v) => {
                    if let Some(b) = abnahme.filter(|b| !b.trim().is_empty()) {
                        if let Err(m) = ablage.abnahme_setzen(&v.kennung, &b) {
                            eprintln!("myl tasks: {m}");
                            return 1;
                        }
                    }
                    println!("{}", v.kennung);
                    0
                }
                Err(m) => {
                    eprintln!("myl tasks: {m}");
                    1
                }
            }
        }
        (Some("abnahme"), Some(k)) => match ablage.abnahme_setzen(k, &args[2..].join(" ")) {
            Ok(v) => {
                println!("{k}: Abnahme {}", v.abnahme.as_deref().unwrap_or("(keine)"));
                0
            }
            Err(m) => {
                eprintln!("myl tasks: {m}");
                1
            }
        },
        // ⚑ **Das vorgelegte Ergebnis abnehmen oder zurueckgeben**
        //   (2026-10-12): `confirm` macht fertig und beginnt eine Kette,
        //   `rework` sagt, wo weitergearbeitet werden soll.
        (Some("confirm"), Some(k)) => match ablage.bestaetigen(k, sprache) {
            Ok(neue) => {
                println!("{k}: fertig");
                for n in neue {
                    println!("{}: Kette beginnt: {}", n.kennung, n.ziel);
                }
                0
            }
            Err(m) => {
                eprintln!("myl tasks: {m}");
                1
            }
        },
        // ⚑ Die Antwort auf eine Frage des Modells (`ask_human`).
        (Some("answer"), Some(k)) => match ablage.antworten(k, &args[2..].join(" "), sprache) {
            Ok(_) => {
                println!("{k}: beantwortet. `myl loop` fährt ihn weiter.");
                0
            }
            Err(m) => {
                eprintln!("myl tasks: {m}");
                1
            }
        },
        (Some("rework"), Some(k)) => match ablage.nachbessern(k, &args[2..].join(" "), sprache) {
            Ok(_) => {
                println!("{k}: weiter. `myl loop` fährt ihn.");
                0
            }
            Err(m) => {
                eprintln!("myl tasks: {m}");
                1
            }
        },
        (Some(was @ ("resume" | "pause")), Some(k)) => {
            let r = if was == "resume" { ablage.weitermachen(k) } else { ablage.stoppen(k, sprache) };
            match r {
                Ok(_) => {
                    println!("{k}: {was}");
                    0
                }
                Err(m) => {
                    eprintln!("myl tasks: {m}");
                    1
                }
            }
        }
        _ => {
            eprintln!(
                "myl tasks [add <ziel> [--abnahme <befehl>] | abnahme <ID> <befehl> | resume <ID> | pause <ID> | confirm <ID> | rework <ID> <wo> | answer <ID> <antwort>]"
            );
            2
        }
    }
}
