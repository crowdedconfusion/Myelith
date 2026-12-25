//! Training eines Modells der Bauart mit vier Stroemen, Stufe V1a: Das
//! Gemisch der letzten Ebene (Router, gewaehlte Experten, geteilter Experte)
//! lernt, alles davor rechnet die Inferenz.
//!
//! Aufruf:
//!
//! ```text
//! vierstrom_training <artefakt> <folgendatei> --haltedatei <datei> [--schritte N]
//!     [--rauschen S] [--stand-schreiben P] [--stand-lesen P] [--abgleich K]
//!     [--zeilenweise] [--gemeinsam] [--nenner B] [--je-durchgang N] [--mischer] [--ebenen N | --ab-ebene A]
//! ```
//!
//! `--karte-rueckwaerts` (Stufe V2): der Rueckweg des Gemischblocks (Experten,
//! geteilter Experte) je Experte gebuendelt auf der Karte, dieselben Zahlen
//! wie auf der CPU (`gemischbloecke_rueckwaerts_stapel`; ohne Karte rechnet
//! die CPU). Nur mit `--ebenen` (V2).
//!
//! `--nenner-mischer B`: eigene Schrittweite `1/B` fuer die Mischer
//! (Aufmerksamkeit, Zustand). ⚠️ Der normierte Schritt bewegt das groesste
//! Gewicht einer Zeile um `1/B` seines eigenen Betrags (bei int8 und 127 und
//! `B = 32` rund vier Rasterstufen); `o_proj` vertrug am Modell mit vier
//! Stroemen `1/32` nicht (Haltemenge +529 % nach einem Schritt).
//!
//! `--auswahl NAME` (Messwerkzeug): nur diese Matrizen bewegen (`mischer`,
//! `q`, `k`, `v`, `o`; Vorgabe `alles`).
//!
//! `--ab-ebene A`: wie `--ebenen L-A`. Mit `--experten` bekommen nur die
//! Experten der Karte Master und Summen; alle uebrigen rechnen aus dem
//! Original, so passen auch mittlere Ebenen in den Speicher.
//! `--ebenen N` (Stufe V2): die oberen `N` Ebenen lernen (Gemisch; mit
//! `--mischer` auch die Mischer, Aufmerksamkeit wie Zustand). Der Eingang der
//! Ebene `L-N` kommt aus dem Abgriff, alles darueber rechnet das Werkzeug mit
//! Spur selbst, und der Gradient laeuft Ebene fuer Ebene zurueck
//! (`vierstrom_ebenen_lernen`). Ohne den Schalter (oder `--ebenen 1` ohne
//! `--mischer`) die Stufen V1a/V1b wie bisher. ⛔️ Ebenen mit N-Gramm (die
//! zweite) gehen nicht.
//!
//! `--mischer` (Stufe V1b): auch der Mischer der letzten Ebene lernt
//! (Aufmerksamkeit q, k, v, o). Dazu kommen je Position der Eingang der Ebene
//! (Abgriff) und der eigene Vorwaertsweg bis zum Gemisch; die Haltemenge wird
//! auf demselben Weg gemessen.
//!
//! Folgen- und Haltedatei: eine Folge je Zeile, Token-IDs durch Leerzeichen
//! oder Text (etwa aus `buchkorpus.py`), der dann mit dem Wortschatz des
//! Artefakts zerlegt wird.
//! ⚠️ Folgen ueber 2048 Token werden gekuerzt: Darueber waehlt die
//! Aufmerksamkeit Bloecke aus, und deren Rueckweg ist eine spaetere Stufe.
//!
//! Je Durchgang werden die Gradienten ueber alle Lernfolgen gesammelt und je
//! Matrix auf ihr Betragsmaximum normiert angewandt (wie `trainingsguete
//! --normiert`). Gemessen wird die Perplexitaet der Haltemenge vor und nach
//! dem Training.
//!
//! ⚑ **Ein Urteil braucht den Rauschnullpunkt**: derselbe Aufruf mit
//! `--schritte 0 --rauschen 1` stoert die Master um bis zu eine Stufe ohne
//! Gradient; erst der Abstand dazu zaehlt (dieselbe Regel und derselbe Wuerfel
//! wie in `trainingsguete`).
//!
//! `--gemeinsam` (mit `--zeilenweise`): ein Gradientbezug fuer alle lernenden
//! Matrizen statt je Matrix; Experten mit kleinem Gradienten bewegen sich
//! anteilig weniger (Expertentraining).
//! `--zeilenweise` normiert je Zeile statt je Matrix (wie `trainingsguete
//! --zeilenweise`, Fund 206, Breiten aus `zeilenbreiten_gemisch`); `--nenner B`
//! setzt die Schrittweite `1/B` (Vorgabe wie `trainingsguete`).
//! 📌 **Je Matrix normiert war der Schritt an einem 35B mit vier Stroemen zu gross**
//! (2026-12-18): Nach dem ersten Schritt sprang die Perplexitaet der
//! Lernfolgen von 13,5 auf 1,25 Millionen.
//!
//! `--je-durchgang N`: Minibatch wie in `trainingsguete`: Durchgang `k` nimmt
//! die Lernfolgen `k·N` bis `k·N+N` aus dem Vorrat, umlaufend; ohne den
//! Schalter jede Folge in jedem Durchgang.
//!
//! `--erster-schritt S` (2026-12-19): die Durchgaenge zaehlen ab `S` statt ab 0,
//! fuer die Fortsetzung eines Laufs mit `--stand-lesen`: Dann nimmt Durchgang
//! `S` die Lernfolgen ab `S·N` und das stochastische Runden die Zufallsfolge von
//! Schritt `S`, als waere der Lauf nicht unterbrochen worden.
//!
//! `--abgleich K`: Die Zustaende vor dem letzten Gemisch kommen, wo es geht,
//! von den Karten (gebuendelter Vorlauf mit Abgriff). Fuer die ersten K
//! Lernfolgen werden sie zusaetzlich Token fuer Token auf der CPU gerechnet
//! und Zahl fuer Zahl verglichen; eine Abweichung bricht ab.
//!
//! ⚑ **Der Ausstieg** (Expertentraining, 2026-12-21):
//!
//! - `--antwort-nach "<Token-IDs>"`: Verlust und Gradient erst nach dem
//!   letzten Vorkommen dieser Marke (Beginn der Assistentenrunde); Systemauftrag
//!   und Frage tragen nichts bei. Auch die gemeldete Lern-Perplexitaet zaehlt
//!   dann nur die Antwort. Nur Stufe V2.
//! - `--warmlauf N --abfall E`: Lernratenplan (`optimierer::Lernratenplan`,
//!   wie `trainingsguete`): N Schritte steigend, dann linear auf `1/E` der
//!   vollen Schrittweite im letzten Schritt. 📌 Der normierte Schritt wird am
//!   Minimum nicht von selbst kleiner (Pilot 6 lief ohne Abfall davon).
//! - `--zieldatei <datei> --alle K`: das **Zielmass** vor dem ersten und nach
//!   jedem K-ten Schritt auf nie gelernten Fragen (braucht `--antwort-nach`):
//!   mittlerer Verlust der Antworttoken und Zahl der Antworten, deren Token
//!   alle Rang 1 haben (gierig richtig unter Lehrerzwang). Zeile `ZIELMASS`.
//! - `--erhaltung <datei> [--erhaltung-kern <datei>] [--erhaltung-grenze P]`
//!   (2026-12-24): allgemeine Fragen mit den Antworten der Quelle vor dem
//!   Training, wie in `ebenen_training`; ein Stand zaehlt nur, wenn ihre
//!   Perplexitaet und ihre Rang-1-Token hoechstens P Promille nachgeben (Vorgabe
//!   50). Der beste Stand kommt seitdem aus dem gemeinsamen Teil
//!   (`ausstieg::Bestwahl`, dieselbe Regel wie zuvor hier).
//! - `--wache <datei> [--wache-grenze P]`: dieselbe Messung (alle Token) auf
//!   allgemeinem Text; liegt die Perplexitaet mehr als P Promille (Vorgabe
//!   50) ueber der vor dem Training, zaehlt der Stand nicht als bester.
//! - `--kern "<Token-IDs>"`: zum Zielmass die Zahl der Antworten, in denen
//!   der Kern (etwa der Name) bei jedem Vorkommen ab seinem zweiten Token
//!   Rang 1 hat (Spalte `kern`). Bei langen, freien Antworten ist „alle
//!   Token Rang 1“ kaum erreichbar (Pilot 7: 0 von 48); der Kern misst, ob
//!   das Gelernte sitzt.
//! - `--kerndatei <datei>` (2026-12-22, statt `--kern`): je Zielzeile die
//!   Tokenbereiche des Kerns `a-b` (b ausschliesslich), wie sie `zerlegen.py`
//!   aus dem Lernziel der Mappe ableitet; damit ist nichts am Kern an einem
//!   Namen oder einem Modell festgemacht. Gezaehlt wird ab dem ersten
//!   Kerntoken. Die Zeile `ZIELMASS` traegt dann zusaetzlich `kernverlust`
//!   (mittlerer Verlust der Kerntoken, das glatte Mass) und `kernrang1`
//!   (Kerntoken auf Rang 1 von allen).
//! - `--lernkern <datei> --kerngewicht K` (Pilot 9): je Lernzeile die
//!   Kernbereiche (`kern/lern.txt` der zerlegten Mappe); sagt eine Position
//!   ein Kerntoken voraus, zaehlt ihr Gradient K-fach (die
//!   Entscheidungstoken gingen in Pilot 8 im mittleren Verlust unter; nach
//!   Critical Token Fine-tuning, arXiv 2510.10974, und Rho-1, 2404.07965).
//! - `--kerngewicht-anfang K2` (mit `--lernkern`, 2026-12-23): Bereiche der
//!   Kerndatei mit `:a` (`a-b:a`, das Ja oder Nein am Antwortanfang) zaehlen
//!   K2-fach, die uebrigen K-fach. Ohne die Option zaehlen sie wie der Kern.
//! - `--routing <ordner>` (mit `--lernkern`): statt zu trainieren das
//!   Routing an den Entscheidungsstellen der Lernzeilen (Position vor dem
//!   ersten Token jedes Kernbereichs) im Format von `expertenmitschnitt`, fuer
//!   die Expertenkarte (`expertenkarte.py`).
//! - `--bester-nach kern`: der beste Stand und die Geduld nach dem Kernverlust
//!   (glatt) statt nach Kerntreffern und Antwortverlust.
//! - `--bester-stand <pfad>`: der beste Stand nach Zielmass (mehr Treffer,
//!   dann mehr Kerntreffer, bei Gleichstand kleinerer Verlust um mindestens
//!   `--mindestens D` Promille) wird dorthin geschrieben; nur wenn er besser
//!   ist als vorher.
//! - `--geduld P`: Abbruch nach P Messungen ohne neuen Bestwert (erst nach
//!   dem Warmlauf).
//! - `--fuehler P`: nach jedem Durchgang anhalten, sobald der anonyme Speicher
//!   der eigenen Einheit P Prozent ihres Budgets erreicht (`memory.high`, sonst
//!   `memory.max`; Zeile `ANGEHALTEN`); ohne Grenze aus. Vorgabe aus.
//! - `--mischen`: die Lernfolgen jede Runde neu gemischt (fester Wuerfel),
//!   statt in jeder Runde derselben Reihenfolge.
//!
//! Die Form der Gewichte folgt dem Artefakt: Vierbitexperten lernen in vier
//! Bit, alles andere in int8 (`Formregel`).

use integer_llm_runtime::loader::load_model;
use integer_llm_runtime::shardtraining::{
    sammlung_anwenden_ohne_abdruck, stand_lesen, stand_schreiben, vierstrom_abgriffe_ab, vierstrom_ebenen_lernen, vierstrom_letzte_ebene_lernen, vierstrom_letztes_gemisch_lernen, vierstrom_mitten, Fortschreibung, Sammlung,
    Shardgewichte, Shardvorgaben,
};
use std::path::Path;

#[path = "gemeinsam/ausstieg.rs"]
mod ausstieg;
use ausstieg::{antwort_ab, gruppengrenzen, messgruppe, messtoken, reihenfolge, spannen_der_folge, spannen_lesen, spannen_lesen_getrennt, verlust_ab, Bestwahl, Erhaltung, Fuehler, Messwerte, Spannen, Urteil};

/// Je Folge und Position ein Zustand (Eingaenge oder Mitten).
type Abgriffe = Vec<Vec<Vec<i16>>>;

/// Folgen lesen (siehe `ausstieg::folgen_lesen`).
fn folgen_lesen(pfad: &str, artefakt: &Path) -> Vec<Vec<usize>> {
    ausstieg::folgen_lesen("vierstrom_training", pfad, artefakt)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pfade: Vec<&String> = Vec::new();
    let (mut halte, mut schritte, mut rauschen, mut schreiben, mut lesen) = (None, 4u64, None::<i64>, None, None);
    let mut abgleich = 0usize;
    let mut zeilenweise = false;
    let mut gemeinsam = false;
    let mut je_durchgang = 0usize;
    let mut erster_schritt = 0u64;
    let mut mit_mischer = false;
    let mut ebenen = 1usize;
    let mut ab_ebene: Option<usize> = None;
    let mut nenner_mischer: Option<i64> = None;
    let mut karte_rueckwaerts = false;
    let mut auswahl = integer_llm_runtime::shardtraining::Auswahl::Alles;
    let mut experten_karte: Option<String> = None;
    let mut nenner = integer_llm_runtime::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
    let mut antwort_nach: Option<Vec<usize>> = None;
    let mut kern: Vec<usize> = Vec::new();
    let mut kerndatei: Option<String> = None;
    let mut lernkern: Option<String> = None;
    let mut kerngewicht = 1i32;
    let mut kerngewicht_anfang = 0i32;
    let mut auswahl_kern = false;
    let mut routing: Option<String> = None;
    let (mut warmlauf, mut abfall) = (0u64, 1i64);
    let (mut zieldatei, mut alle) = (None::<String>, 0u64);
    let (mut wache, mut wache_grenze) = (None::<String>, 50i64);
    let (mut erhaltung, mut erhaltung_kern, mut erhaltung_grenze) = (None::<String>, None::<String>, 50i64);
    let mut bester: Option<String> = None;
    let (mut geduld, mut mindestens) = (0u64, 0i64);
    let mut fuehler_prozent = 0u64;
    let mut mischen = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--haltedatei" => {
                i += 1;
                halte = args.get(i).cloned();
            }
            "--schritte" => {
                i += 1;
                schritte = args.get(i).and_then(|s| s.parse().ok()).expect("--schritte braucht eine Zahl");
            }
            "--rauschen" => {
                i += 1;
                rauschen = Some(args.get(i).and_then(|s| s.parse().ok()).expect("--rauschen braucht eine Stufenzahl"));
            }
            "--stand-schreiben" => {
                i += 1;
                schreiben = args.get(i).cloned();
            }
            "--abgleich" => {
                i += 1;
                abgleich = args.get(i).and_then(|s| s.parse().ok()).expect("--abgleich braucht eine Zahl");
            }
            "--zeilenweise" => zeilenweise = true,
            "--gemeinsam" => gemeinsam = true,
            "--mischer" => mit_mischer = true,
            "--auswahl" => {
                use integer_llm_runtime::shardtraining::Auswahl;
                i += 1;
                auswahl = match args.get(i).map(String::as_str) {
                    Some("alles") => Auswahl::Alles,
                    Some("mischer") => Auswahl::NurMischer,
                    Some("q") => Auswahl::NurAufmerksamkeit(0),
                    Some("k") => Auswahl::NurAufmerksamkeit(1),
                    Some("v") => Auswahl::NurAufmerksamkeit(2),
                    Some("o") => Auswahl::NurAufmerksamkeit(3),
                    w => panic!("--auswahl: alles, mischer, q, k, v oder o (nicht {w:?})"),
                };
            }
            "--karte-rueckwaerts" => karte_rueckwaerts = true,
            "--nenner-mischer" => {
                i += 1;
                nenner_mischer = Some(args.get(i).and_then(|s| s.parse().ok()).filter(|&n: &i64| n > 0).expect("--nenner-mischer braucht eine Zahl > 0"));
            }
            "--ab-ebene" => {
                i += 1;
                ab_ebene = Some(args.get(i).and_then(|s| s.parse().ok()).expect("--ab-ebene braucht eine Zahl"));
            }
            "--ebenen" => {
                i += 1;
                ebenen = args.get(i).and_then(|s| s.parse().ok()).filter(|&n| n >= 1).expect("--ebenen braucht eine Zahl ab 1");
            }
            "--experten" => {
                i += 1;
                experten_karte = args.get(i).cloned();
            }
            "--erster-schritt" => {
                i += 1;
                erster_schritt = args.get(i).and_then(|s| s.parse().ok()).expect("--erster-schritt braucht eine Zahl");
            }
            "--je-durchgang" => {
                i += 1;
                je_durchgang = args.get(i).and_then(|s| s.parse().ok()).expect("--je-durchgang braucht eine Zahl");
            }
            "--nenner" => {
                i += 1;
                nenner = args.get(i).and_then(|s| s.parse().ok()).expect("--nenner braucht eine Zahl");
            }
            "--stand-lesen" => {
                i += 1;
                lesen = args.get(i).cloned();
            }
            "--antwort-nach" => {
                i += 1;
                antwort_nach = Some(
                    args.get(i).expect("--antwort-nach braucht Token-IDs").split_whitespace().map(|t| t.parse().expect("--antwort-nach: Token-IDs")).collect(),
                );
            }
            "--warmlauf" => {
                i += 1;
                warmlauf = args.get(i).and_then(|s| s.parse().ok()).expect("--warmlauf braucht eine Zahl");
            }
            "--abfall" => {
                i += 1;
                abfall = args.get(i).and_then(|s| s.parse().ok()).filter(|&n: &i64| n > 0).expect("--abfall braucht eine Zahl > 0");
            }
            "--zieldatei" => {
                i += 1;
                zieldatei = args.get(i).cloned();
            }
            "--alle" => {
                i += 1;
                alle = args.get(i).and_then(|s| s.parse().ok()).filter(|&n| n > 0).expect("--alle braucht eine Zahl > 0");
            }
            "--wache" => {
                i += 1;
                wache = args.get(i).cloned();
            }
            "--erhaltung" => {
                i += 1;
                erhaltung = args.get(i).cloned();
            }
            "--erhaltung-kern" => {
                i += 1;
                erhaltung_kern = args.get(i).cloned();
            }
            "--erhaltung-grenze" => {
                i += 1;
                erhaltung_grenze = args.get(i).and_then(|s| s.parse().ok()).filter(|p: &i64| (0..1000).contains(p)).expect("--erhaltung-grenze braucht Promille von 0 bis 999");
            }
            "--wache-grenze" => {
                i += 1;
                wache_grenze = args.get(i).and_then(|s| s.parse().ok()).expect("--wache-grenze braucht Promille");
            }
            "--bester-stand" => {
                i += 1;
                bester = args.get(i).cloned();
            }
            "--geduld" => {
                i += 1;
                geduld = args.get(i).and_then(|s| s.parse().ok()).expect("--geduld braucht eine Zahl");
            }
            "--fuehler" => {
                i += 1;
                fuehler_prozent = args.get(i).and_then(|s| s.parse().ok()).expect("--fuehler braucht Prozent");
            }
            "--mindestens" => {
                i += 1;
                mindestens = args.get(i).and_then(|s| s.parse().ok()).expect("--mindestens braucht Promille");
            }
            "--mischen" => mischen = true,
            "--kerndatei" => {
                i += 1;
                kerndatei = args.get(i).cloned();
            }
            "--lernkern" => {
                i += 1;
                lernkern = args.get(i).cloned();
            }
            "--kerngewicht-anfang" => {
                i += 1;
                kerngewicht_anfang = args.get(i).and_then(|s| s.parse().ok()).filter(|&w: &i32| w >= 1).expect("--kerngewicht-anfang braucht eine ganze Zahl ab 1");
            }
            "--kerngewicht" => {
                i += 1;
                kerngewicht = args.get(i).and_then(|s| s.parse().ok()).filter(|&w: &i32| w >= 1).expect("--kerngewicht braucht eine ganze Zahl ab 1");
            }
            "--routing" => {
                i += 1;
                routing = args.get(i).cloned();
            }
            "--bester-nach" => {
                i += 1;
                auswahl_kern = match args.get(i).map(String::as_str) {
                    Some("kern") => true,
                    Some("antwort") => false,
                    _ => panic!("--bester-nach braucht antwort oder kern"),
                };
            }
            "--kern" => {
                i += 1;
                kern = args.get(i).expect("--kern braucht Token-IDs").split_whitespace().map(|t| t.parse().expect("--kern: Token-IDs")).collect();
            }
            _ => pfade.push(&args[i]),
        }
        i += 1;
    }
    if pfade.len() != 2 {
        eprintln!("Aufruf: vierstrom_training <artefakt> <folgendatei> --haltedatei <datei> [--schritte N] [--rauschen S] [--stand-schreiben P] [--stand-lesen P] [--erster-schritt S]");
        std::process::exit(2);
    }
    let Some(halte) = halte else {
        eprintln!("[vierstrom_training] ohne --haltedatei gibt es kein Urteil; abgebrochen");
        std::process::exit(2);
    };
    let m = load_model(Path::new(pfade[0])).expect("Modell laedt");
    if m.vierstrom.is_none() {
        eprintln!("[vierstrom_training] das Modell hat keine vier Stroeme; dafuer ist trainingsguete da");
        std::process::exit(2);
    }
    let lern = folgen_lesen(pfade[1], Path::new(pfade[0]));
    let haltefolgen = folgen_lesen(&halte, Path::new(pfade[0]));
    if zieldatei.is_some() && (antwort_nach.is_none() || alle == 0) {
        eprintln!("[vierstrom_training] --zieldatei braucht --antwort-nach und --alle");
        std::process::exit(2);
    }
    if (bester.is_some() || geduld > 0) && zieldatei.is_none() {
        eprintln!("[vierstrom_training] --bester-stand und --geduld brauchen das Zielmass (--zieldatei)");
        std::process::exit(2);
    }
    let marke = antwort_nach.clone().unwrap_or_default();
    // Je Lernfolge die erste zaehlende Position (ohne Marke: alle).
    let lern_ab: Vec<usize> = lern.iter().map(|f| if marke.is_empty() { 0 } else { antwort_ab(f, &marke).unwrap_or(0) }).collect();
    if !marke.is_empty() {
        let ohne = lern.iter().filter(|f| antwort_ab(f, &marke).is_none()).count();
        eprintln!("[vierstrom_training] Verlust nur auf der Antwort (nach {marke:?}); {ohne} Lernfolgen ohne Marke zaehlen ganz");
    }
    let zielfolgen = zieldatei.as_ref().map(|p| folgen_lesen(p, Path::new(pfade[0]))).unwrap_or_default();
    let ziel_ab: Vec<usize> = zielfolgen
        .iter()
        .map(|f| antwort_ab(f, &marke).unwrap_or_else(|| panic!("Zielfolge ohne Marke {marke:?}: das Zielmass braucht eine Antwort")))
        .collect();
    // ⚑ Der Kern je Zielzeile: aus der Kerndatei (je Zeile Tokenbereiche, vom
    //   Zerlegen der Mappe) oder, alte Form, aus einer Kernfolge.
    let ziel_spannen: Vec<Spannen> = match (&kerndatei, kern.is_empty()) {
        (Some(p), _) => {
            let z: Vec<Spannen> = std::fs::read_to_string(p).expect("--kerndatei lesen").lines().map(spannen_lesen).collect();
            assert_eq!(z.len(), zielfolgen.len(), "--kerndatei: eine Zeile je Zielzeile");
            z
        }
        (None, false) => zielfolgen.iter().zip(&ziel_ab).map(|(f, &a)| spannen_der_folge(f, a, &kern)).collect(),
        (None, true) => Vec::new(),
    };
    let mit_kern = !ziel_spannen.is_empty();
    if auswahl_kern && !mit_kern {
        eprintln!("[vierstrom_training] --bester-nach kern braucht einen Kern (--kerndatei oder --kern)");
        std::process::exit(2);
    }
    // Je Lernzeile die Kernbereiche (Gewicht der Entscheidungstoken).
    // Ohne `--kerngewicht-anfang` zaehlen Anfangsbereiche (`a-b:a`) wie der Kern.
    let (lern_spannen, lern_anfang): (Vec<Spannen>, Vec<Spannen>) = match &lernkern {
        Some(p) => {
            let z: Vec<(Spannen, Spannen)> = std::fs::read_to_string(p).expect("--lernkern lesen").lines().map(spannen_lesen_getrennt).collect();
            assert_eq!(z.len(), lern.len(), "--lernkern: eine Zeile je Lernzeile");
            if kerngewicht_anfang > 0 {
                z.into_iter().unzip()
            } else {
                (z.into_iter().map(|(k, a)| { let mut x = [k, a].concat(); x.sort_unstable(); x }).collect(), Vec::new())
            }
        }
        None => (Vec::new(), Vec::new()),
    };
    if kerngewicht > 1 || kerngewicht_anfang > 1 {
        if lern_spannen.is_empty() {
            eprintln!("[vierstrom_training] --kerngewicht braucht --lernkern");
            std::process::exit(2);
        }
        let n: usize = lern_spannen.iter().flatten().map(|&(a, b)| b - a).sum();
        eprintln!("[vierstrom_training] Entscheidungstoken mal {kerngewicht}: {n} Kerntoken in {} Lernzeilen", lern_spannen.iter().filter(|s| !s.is_empty()).count());
        if kerngewicht_anfang > 0 {
            let na: usize = lern_anfang.iter().flatten().map(|&(a, b)| b - a).sum();
            eprintln!("[vierstrom_training] Anfangstoken mal {kerngewicht_anfang}: {na} in {} Lernzeilen", lern_anfang.iter().filter(|s| !s.is_empty()).count());
        }
    }
    let wachefolgen = wache.as_ref().map(|p| folgen_lesen(p, Path::new(pfade[0]))).unwrap_or_default();
    // Die Erhaltung (2026-12-24, wie in `ebenen_training`): allgemeine Fragen mit
    // den Antworten der Quelle vor dem Training, gemessen nur die Antwort.
    let erhaltungsfolgen = erhaltung.as_ref().map(|p| folgen_lesen(p, Path::new(pfade[0]))).unwrap_or_default();
    let erhaltung_ab: Vec<usize> = erhaltungsfolgen
        .iter()
        .map(|f| antwort_ab(f, &marke).unwrap_or_else(|| panic!("Erhaltungsfolge ohne Marke {marke:?}: sie braucht eine Antwort")))
        .collect();
    let erhaltung_spannen: Vec<Spannen> = match &erhaltung_kern {
        Some(p) => {
            let z: Vec<Spannen> = std::fs::read_to_string(p).expect("--erhaltung-kern lesen").lines().map(spannen_lesen).collect();
            assert_eq!(z.len(), erhaltungsfolgen.len(), "--erhaltung-kern: eine Zeile je Erhaltungsfolge");
            z
        }
        None => erhaltungsfolgen.iter().zip(&erhaltung_ab).map(|(f, &a)| vec![(a, f.len())]).collect(),
    };
    if !erhaltungsfolgen.is_empty() {
        let n: usize = erhaltung_spannen.iter().flatten().map(|&(a, b)| b - a).sum();
        eprintln!("[vierstrom_training] Erhaltung: {} Fragen, {n} Antworttoken, Grenze {erhaltung_grenze} Promille", erhaltungsfolgen.len());
    }
    integer_llm_runtime::shardtraining::karte_rueckwaerts_setzen(karte_rueckwaerts);
    let l = m.num_layers;
    // `--ab-ebene A`: der Bereich A bis zur letzten Ebene (wie `--ebenen L-A`).
    if let Some(a) = ab_ebene {
        ebenen = l.checked_sub(a).filter(|&n| n >= 1).expect("--ab-ebene hinter der letzten Ebene");
    }
    let von = l.checked_sub(ebenen).expect("--ebenen groesser als das Modell");
    let mehrere = ebenen > 1;
    let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("Gewichte der oberen Ebenen");
    let stufe = match (mehrere, mit_mischer) {
        (true, true) => format!("V2 ({ebenen} Ebenen, Mischer und Gemisch)"),
        (true, false) => format!("V2 ({ebenen} Ebenen, Gemisch; Mischer fest)"),
        (false, true) => "V1b (Mischer und Gemisch)".to_string(),
        (false, false) => "V1a (Gemisch)".to_string(),
    };
    eprintln!(
        "[vierstrom_training] Stufe {stufe}, Ebenen ab {} von {l}, Gewichtsform {:?}, {} Lern-, {} Haltefolgen, Schrittweite 1/{nenner}, {}",
        von,
        gew.form(),
        lern.len(),
        haltefolgen.len(),
        if zeilenweise { "je Zeile normiert" } else { "je Matrix normiert" }
    );
    if let Some(p) = &lesen {
        stand_lesen(&mut gew, Path::new(p)).expect("Stand lesen");
        eprintln!("[vierstrom_training] Stand gelesen aus {p}");
    }
    let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
    // `--experten <karte.json>` (expertenkarte.py): nur die dort ausgewaehlten
    // Experten lernen, je Ebene; alles andere bleibt (Expertentraining).
    let experten_filter: Option<std::collections::BTreeMap<usize, std::collections::BTreeSet<u16>>> = experten_karte.as_ref().map(|p| {
        let k: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).expect("Expertenkarte lesbar")).expect("Expertenkarte ist JSON");
        let mut f = std::collections::BTreeMap::new();
        for (e, eintrag) in k["ebenen"].as_object().expect("Karte mit \"ebenen\"") {
            let e: usize = e.parse().expect("Ebene als Zahl");
            if e < von || e >= l {
                continue;
            }
            let m: std::collections::BTreeSet<u16> = eintrag["auswahl"].as_array().expect("auswahl").iter().filter_map(|x| x.as_u64()).map(|x| x as u16).collect();
            f.insert(e - von, m);
        }
        eprintln!("[vierstrom_training] nur ausgewaehlte Experten: {}", f.iter().map(|(i, m)| format!("Ebene {} {}", von + i, m.len())).collect::<Vec<_>>().join(", "));
        f
    });
    // ⚑ Master nur fuer die Experten der Karte, schon vor der ersten Messung.
    if let Some(f) = &experten_filter {
        gew.nur_experten_setzen(f);
    }
    let t0 = std::time::Instant::now();
    // Mit `--mischer` dazu die Eingaenge der letzten Ebene (derselbe Vorlauf).
    // Mit `--ebenen N` der Eingang der Ebene `L-N`.
    let mit_eingaengen = mit_mischer || mehrere;
    let (lern_eingaenge, lern_mitten, halte_eingaenge, halte_mitten) = if mit_eingaengen {
        let (le, lm) = vierstrom_abgriffe_ab(&m, &lern, von);
        let (he, hm) = vierstrom_abgriffe_ab(&m, &haltefolgen, von);
        (le, lm, he, hm)
    } else {
        (Vec::new(), vierstrom_mitten(&m, &lern), Vec::new(), vierstrom_mitten(&m, &haltefolgen))
    };
    // Zielmass und Wache: dieselben Abgriffe (einmal gerechnet).
    let abgriffe = |folgen: &[Vec<usize>]| -> (Abgriffe, Abgriffe) {
        if folgen.is_empty() {
            (Vec::new(), Vec::new())
        } else if mit_eingaengen {
            vierstrom_abgriffe_ab(&m, folgen, von)
        } else {
            (Vec::new(), vierstrom_mitten(&m, folgen))
        }
    };
    let (ziel_eingaenge, ziel_mitten) = abgriffe(&zielfolgen);
    let (wache_eingaenge, wache_mitten) = abgriffe(&wachefolgen);
    let (erhaltung_eingaenge, erhaltung_mitten) = abgriffe(&erhaltungsfolgen);
    // Drei Wege: nur das Gemisch (V1a), die ganze letzte Ebene (V1b),
    // mehrere Ebenen (V2).
    let lernen = |gew: &mut Shardgewichte, vs: &Shardvorgaben, folgen: &[Vec<usize>], eingaenge: &[Vec<Vec<i16>>], mitten: &[Vec<Vec<i16>>], fort: &mut Fortschreibung<'_>| {
        if mehrere {
            vierstrom_ebenen_lernen(&m, gew, vs, folgen, eingaenge, mit_mischer, fort)
        } else if mit_mischer {
            vierstrom_letzte_ebene_lernen(&m, gew, vs, folgen, eingaenge, mitten, fort)
        } else {
            vierstrom_letztes_gemisch_lernen(&m, gew, vs, folgen, mitten, fort)
        }
    };
    eprintln!("[vierstrom_training] Zustaende vor dem letzten Gemisch gerechnet in {:.1} s", t0.elapsed().as_secs_f64());
    for (k, (folge, mitte)) in lern.iter().zip(&lern_mitten).take(abgleich).enumerate() {
        let mut cache = integer_llm_runtime::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
        for (pos, x) in mitte.iter().enumerate() {
            // Mitte der letzten Ebene und, wo gebraucht, der Eingang der Ebene `von`.
            let (ein, c) = m.vierstrom_eingang_ab(folge[pos], pos, &mut cache, von);
            if &c != x || (mit_eingaengen && ein != lern_eingaenge[k][pos]) {
                eprintln!("ABBRUCH  Abgleich: Folge {k}, Position {pos}: Karte und CPU verschieden");
                std::process::exit(1);
            }
        }
        eprintln!("[vierstrom_training] Abgleich Folge {k}: {} Positionen gleich", mitte.len());
    }
    // Eine Messung in Gruppen: mittlerer Verlust (ab `ab`, leer: alle) und
    // Zahl der gierig richtigen Folgen.
    let messen_auf = |gew: &mut Shardgewichte, alle_folgen: &[Vec<usize>], eingaenge: &[Vec<Vec<i16>>], mitten: &[Vec<Vec<i16>>], ab: &[usize], spannen: &[Spannen]| -> Messwerte {
        let mut m = Messwerte::default();
        let laengen: Vec<usize> = alle_folgen.iter().map(Vec::len).collect();
        for (anfang, ende) in gruppengrenzen(&laengen, messgruppe(), messtoken()) {
            let folgen = &alle_folgen[anfang..ende];
            let ein = if eingaenge.is_empty() { eingaenge } else { &eingaenge[anfang..ende] };
            let mit = if mitten.is_empty() { mitten } else { &mitten[anfang..ende] };
            let lg = lernen(gew, &v, folgen, ein, mit, &mut Fortschreibung::Messen).expect("Messung");
            m += verlust_ab(
                &lg,
                folgen,
                if ab.is_empty() { ab } else { &ab[anfang..ende] },
                if spannen.is_empty() { spannen } else { &spannen[anfang..ende] },
            );
        }
        m
    };
    let mittel = |m: &Messwerte| m.summe / m.anzahl.max(1) as f64;
    let halte_messen = |gew: &mut Shardgewichte| -> f64 { mittel(&messen_auf(gew, &haltefolgen, &halte_eingaenge, &halte_mitten, &[], &[])) };
    // Zielmass (Verlust der Antwort, Treffer, Kern) und Wache (Perplexitaet).
    let ziel_messen = |gew: &mut Shardgewichte| -> (f64, (usize, usize), Option<f64>, Messwerte, Option<Erhaltung>) {
        let m = messen_auf(gew, &zielfolgen, &ziel_eingaenge, &ziel_mitten, &ziel_ab, &ziel_spannen);
        let w = (!wachefolgen.is_empty()).then(|| mittel(&messen_auf(gew, &wachefolgen, &wache_eingaenge, &wache_mitten, &[], &[])).exp());
        let e = (!erhaltungsfolgen.is_empty())
            .then(|| Erhaltung::aus(&messen_auf(gew, &erhaltungsfolgen, &erhaltung_eingaenge, &erhaltung_mitten, &erhaltung_ab, &erhaltung_spannen)));
        (mittel(&m), (m.treffer, m.kerntreffer), w, m, e)
    };
    // Die Kernspalten der Zeile ZIELMASS: Kerntreffer, mittlerer Verlust der
    // Kerntoken, Kerntoken auf Rang 1 von allen.
    let kernspalten = |m: &Messwerte| -> String {
        if mit_kern {
            format!("kern\t{}\tkernverlust\t{:.4}\tkernrang1\t{}/{}", m.kerntreffer, m.kern_summe / m.kern_anzahl.max(1) as f64, m.kern_rang1, m.kern_anzahl)
        } else {
            "kern\t-".into()
        }
    };
    // Ohne Schritte und ohne Rauschen (nur den Stand schreiben, etwa fuer den
    // Nachweis wertgleich) gibt es nichts zu messen.
    // ⚑ `--routing <ordner>` (Pilot 9): kein Training, sondern das Routing an
    //   den Entscheidungsstellen der Lernzeilen (die Position vor dem ersten
    //   Token jedes Kernbereichs, in der Antwort) im Format von
    //   `expertenmitschnitt` (`wahl_<e>.bin`, `token.bin` mit dem Kerntoken,
    //   `kopf.json`), fuer `expertenkarte.py`.
    if let Some(ziel) = &routing {
        let ziel = Path::new(ziel);
        if lern_spannen.is_empty() {
            eprintln!("[vierstrom_training] --routing braucht --lernkern");
            std::process::exit(2);
        }
        std::fs::create_dir_all(ziel).expect("Routingordner");
        let laengen: Vec<usize> = lern.iter().map(Vec::len).collect();
        let mut eintraege = Vec::new();
        for (anfang, ende) in gruppengrenzen(&laengen, messgruppe(), messtoken()) {
            integer_llm_runtime::shardtraining::routing_mitschnitt_beginnen();
            let ein = if lern_eingaenge.is_empty() { &lern_eingaenge[..] } else { &lern_eingaenge[anfang..ende] };
            lernen(&mut gew, &v, &lern[anfang..ende], ein, &lern_mitten[anfang..ende], &mut Fortschreibung::Messen).expect("Routing");
            eintraege.extend(integer_llm_runtime::shardtraining::routing_mitschnitt_nehmen().into_iter().map(|(e, f, p, x)| (e, anfang + f, p, x)));
        }
        // Die Entscheidungsstellen je Lernzeile: Position a - 1 fuer jeden Bereich [a, b) in der Antwort.
        let lab = &lern_ab;
        let stellen: std::collections::BTreeSet<(usize, usize)> = lern_spannen
            .iter()
            .enumerate()
            .flat_map(|(j, sp)| sp.iter().filter(move |&&(a, _)| a >= 1 && a >= lab[j]).map(move |&(a, _)| (j, a - 1)))
            .collect();
        let mut je_ebene: std::collections::BTreeMap<usize, Vec<(usize, usize, Vec<u16>)>> = Default::default();
        for (e, j, p, x) in eintraege {
            if stellen.contains(&(j, p)) {
                je_ebene.entry(e).or_default().push((j, p, x));
            }
        }
        let mut top_k = 0;
        let mut token_ids: Vec<u32> = Vec::new();
        for (n, (e, liste)) in je_ebene.iter_mut().enumerate() {
            liste.sort_by_key(|t| (t.0, t.1));
            top_k = liste.first().map_or(0, |t| t.2.len());
            let roh: Vec<u8> = liste.iter().flat_map(|t| t.2.iter().flat_map(|x| x.to_le_bytes())).collect();
            std::fs::write(ziel.join(format!("wahl_{e}.bin")), roh).expect("wahl schreiben");
            if n == 0 {
                token_ids = liste.iter().map(|&(j, p, _)| lern[j][p + 1] as u32).collect();
            }
        }
        std::fs::write(ziel.join("token.bin"), token_ids.iter().flat_map(|t| t.to_le_bytes()).collect::<Vec<u8>>()).expect("token schreiben");
        let kopf = format!(
            "{{\n  \"artefakt\": \"{}\",\n  \"ebenen\": [{}],\n  \"folge\": 0,\n  \"token\": {},\n  \"top_k\": {top_k},\n  \"stellen\": \"Entscheidungsstellen der Lernzeilen\"\n}}\n",
            Path::new(pfade[0]).file_name().map_or(String::new(), |x| x.to_string_lossy().to_string()),
            je_ebene.keys().map(|e| e.to_string()).collect::<Vec<_>>().join(", "),
            token_ids.len()
        );
        std::fs::write(ziel.join("kopf.json"), kopf).expect("kopf schreiben");
        println!("ROUTING {} Entscheidungsstellen in {} Ebenen -> {}", token_ids.len(), je_ebene.len(), ziel.display());
        return;
    }
    let messen = schritte > 0 || rauschen.is_some();
    let vorher = if messen { halte_messen(&mut gew) } else { 0.0 };
    if messen {
        eprintln!("[vierstrom_training] Haltemenge vorher: Perplexitaet {:.4}", vorher.exp());
    }
    // 📌 **Das Rauschen kommt NACH der Messung vorher** (2026-12-18), wie in
    // `trainingsguete`: Davor gestoert hiess vorher und nachher dieselben
    // gestoerten Gewichte, und der Rauschnullpunkt war immer +0,000 %.
    if let Some(stufen) = rauschen {
        // Derselbe Wuerfel wie `trainingsguete --rauschen`.
        let mut beruehrt = 0u64;
        for (i, stand) in gew.master.iter_mut().enumerate() {
            let ebene = (von + i) as u32;
            let mut versatz = 0u64;
            for mat in stand.matrizen_veraenderlich() {
                for (j, w) in mat.iter_mut().enumerate() {
                    let z = integer_llm_kernels::optimierer::wuerfel(ebene, 0, versatz + j as u64);
                    let d = (z % (2 * stufen as u64 + 1)) as i64 - stufen;
                    if d != 0 {
                        *w = (*w as i64).saturating_add(d) as i32;
                        beruehrt += 1;
                    }
                }
                versatz += mat.len() as u64;
            }
        }
        eprintln!("[vierstrom_training] RAUSCHEN: {beruehrt} Gewichte um bis zu {stufen} Stufen gestoert");
    }

    let mut abdruck_faellig = false;
    let plan = integer_llm_kernels::optimierer::Lernratenplan { nenner, warmlauf, gesamt: erster_schritt + schritte, endteiler: abfall };
    if !plan.ist_fest() {
        eprintln!(
            "[vierstrom_training] Lernratenplan: Warmlauf {warmlauf}, Abfall auf 1/{abfall}; Nenner {} (Schritt {erster_schritt}) bis {} (Schritt {})",
            plan.nenner_bei(erster_schritt),
            plan.nenner_bei(erster_schritt + schritte.saturating_sub(1)),
            erster_schritt + schritte.saturating_sub(1)
        );
    }
    // ⚑ Zielmass vor dem ersten Schritt: der Bezug fuer den besten Stand und
    //   die Wache. Ein Stand zaehlt nur, wenn er besser ist als das Original.
    let zielmass = !zielfolgen.is_empty();
    // ⚑ **Der beste Stand ueber den gemeinsamen Teil** (2026-12-24,
    //   `ausstieg::Bestwahl`, dieselbe Regel wie bisher hier, Probe
    //   `bestwahl_wie_im_vierstromwerkzeug`), dazu die Erhaltung.
    let mut wahl = Bestwahl::neu(auswahl_kern, mindestens, wache_grenze, warmlauf);
    wahl.erhaltung_grenze = erhaltung_grenze;
    if zielmass {
        let (verlust, treffer, w, mw, e) = ziel_messen(&mut gew);
        wahl.vorher(verlust, &mw, w, e);
        println!(
            "ZIELMASS\tschritt\t{erster_schritt}\tnenner\t-\tantwortverlust\t{verlust:.4}\ttreffer\t{}\tvon\t{}\twache\t{}\tbester\tvorher\t{}{}",
            treffer.0,
            zielfolgen.len(),
            w.map_or("-".into(), |x| format!("{x:.4}")),
            kernspalten(&mw),
            e.map_or(String::new(), |e| format!("\t{}", e.spalten(true)))
        );
    }
    let fuehler = (fuehler_prozent > 0).then(|| Fuehler::neu(fuehler_prozent)).flatten();
    match (&fuehler, fuehler_prozent) {
        (Some(f), p) => eprintln!("[vierstrom_training] Fuehler: anhalten ab {p} % von {} MiB anonymem Speicher", f.budget() >> 20),
        (None, p) if p > 0 => eprintln!("[vierstrom_training] Fuehler: keine Speichergrenze der eigenen Einheit, aus"),
        _ => {}
    }
    for s in erster_schritt..erster_schritt + schritte {
        let vs = Shardvorgaben { schritt: s, lr_nenner: plan.nenner_bei(s), ..v };
        let mut sm = Sammlung::normiert();
        sm.auswahl_setzen(auswahl);
        if let Some(f) = &experten_filter {
            sm.experten_filter_setzen(f.clone());
        }
        sm.gemeinsamer_bezug_setzen(gemeinsam);
        if let Some(n) = nenner_mischer {
            sm.mischer_nenner_setzen(n);
        }
        if zeilenweise {
            if let integer_llm_runtime::model::Feedforward::Moe(g) = &m.layers[l - 1].ffn {
                sm.zeilenbreiten_setzen(integer_llm_runtime::shardtraining::zeilenbreiten_gemisch(&m, g.experts[0].gate_proj.shape[0], g.experts.len()));
            }
        }
        // Minibatch: die Folgen dieses Durchgangs (umlaufend), sonst alle.
        let nummern: Vec<usize> = if je_durchgang > 0 && je_durchgang < lern.len() {
            (0..je_durchgang)
                .map(|k| {
                    let q = s as usize * je_durchgang + k;
                    if mischen {
                        reihenfolge(lern.len(), (q / lern.len()) as u64)[q % lern.len()]
                    } else {
                        q % lern.len()
                    }
                })
                .collect()
        } else {
            (0..lern.len()).collect()
        };
        let auswahl: Vec<Vec<usize>> = nummern.iter().map(|&j| lern[j].clone()).collect();
        let auswahl_mitten: Vec<Vec<Vec<i16>>> = nummern.iter().map(|&j| lern_mitten[j].clone()).collect();
        let auswahl_eingaenge: Vec<Vec<Vec<i16>>> = if mit_eingaengen { nummern.iter().map(|&j| lern_eingaenge[j].clone()).collect() } else { Vec::new() };
        let auswahl_ab: Vec<usize> = nummern.iter().map(|&j| lern_ab[j]).collect();
        if !marke.is_empty() {
            sm.verlust_ab_setzen(auswahl_ab.clone());
        }
        if kerngewicht > 1 {
            sm.kern_setzen(nummern.iter().map(|&j| lern_spannen[j].clone()).collect(), kerngewicht);
        }
        if kerngewicht_anfang > 1 {
            sm.kern_anfang_setzen(nummern.iter().map(|&j| lern_anfang[j].clone()).collect(), kerngewicht_anfang);
        }
        let lg = lernen(&mut gew, &vs, &auswahl, &auswahl_eingaenge, &auswahl_mitten, &mut Fortschreibung::Sammeln(&mut sm)).expect("Durchgang");
        // ⚑ Ohne Abdruck je Schritt (2026-12-24): gebraucht wird nur der
        //   letzte, und den gibt `Shardgewichte::abdruck` nach der Schleife.
        let erg = sammlung_anwenden_ohne_abdruck(sm, &mut gew, &vs);
        if let Some(ebene) = erg.aus_der_form {
            eprintln!("ABBRUCH  Ebene {ebene} hat die Uebertragungsform verlassen");
            std::process::exit(1);
        }
        abdruck_faellig = true;
        let mw = verlust_ab(&lg, &auswahl, if marke.is_empty() { &[] } else { &auswahl_ab }, &[]);
        let (lv, ln) = (mw.summe, mw.anzahl);
        eprintln!(
            "[vierstrom_training] Durchgang {} von {}: {} Gewichte bewegt, {} Experten beruehrt, Nenner {} | Perplexitaet der Lernfolgen{} vor dem Schritt {:.4}",
            s + 1,
            erster_schritt + schritte,
            erg.bewegte_gewichte,
            gew.master.iter().filter_map(|e| e.beruehrte_experten()).sum::<usize>(),
            vs.lr_nenner,
            if marke.is_empty() { "" } else { " (nur Antwort)" },
            (lv / ln.max(1) as f64).exp()
        );
        let gemacht = s + 1 - erster_schritt;
        if zielmass && (gemacht.is_multiple_of(alle) || gemacht == schritte) {
            let (verlust, treffer, w, mw, e) = ziel_messen(&mut gew);
            // ⚑ Mit `--bester-nach kern` entscheidet nach den Treffern der glatte
            //   Kernverlust (die Kerntreffer sind bei kleinen Zahlen verrauscht:
            //   Pilot 8 brach so nach 65 Schritten ab, obwohl der Verlust fiel).
            let Urteil { neu, wache_gut, erhaltung_gut } = wahl.nach_schritt(s + 1, verlust, &mw, w, e.as_ref());
            if neu {
                if let Some(p) = &bester {
                    stand_schreiben(&gew, Path::new(p)).expect("besten Stand schreiben");
                }
            }
            println!(
                "ZIELMASS\tschritt\t{}\tnenner\t{}\tantwortverlust\t{verlust:.4}\ttreffer\t{}\tvon\t{}\twache\t{}\tbester\t{}\t{}{}",
                s + 1,
                vs.lr_nenner,
                treffer.0,
                zielfolgen.len(),
                w.map_or("-".into(), |x| format!("{x:.4}{}", if wache_gut { "" } else { "!" })),
                if neu { "ja" } else { "nein" },
                kernspalten(&mw),
                e.map_or(String::new(), |e| format!("\t{}", e.spalten(erhaltung_gut)))
            );
            if wahl.erschoepft(geduld) {
                eprintln!("[vierstrom_training] FRUEHABBRUCH nach Schritt {}: {geduld} Messungen ohne neuen Bestwert", s + 1);
                break;
            }
        }
        // ⚑ Der Fuehler (R10 d): nach dem Durchgang anhalten, wenn der anonyme
        //   Speicher die Grenze erreicht hat; der Rest laeuft wie nach dem
        //   letzten Schritt.
        if let Some(anon) = fuehler.as_ref().and_then(Fuehler::ueber) {
            let budget = fuehler.as_ref().map_or(0, Fuehler::budget);
            eprintln!("[vierstrom_training] ANGEHALTEN nach Durchgang {}: {} von {} MiB anonymer Speicher", s + 1, anon >> 20, budget >> 20);
            println!("ANGEHALTEN\tschritt\t{}\tanon_mib\t{}\tbudget_mib\t{}", s + 1, anon >> 20, budget >> 20);
            break;
        }
    }
    // Der Abdruck des Stands nach dem letzten Schritt (die Messungen danach
    // schreiben keinen Master).
    let abdruck = if abdruck_faellig { gew.abdruck() } else { String::new() };
    if zielmass {
        match wahl.bester_schritt {
            Some(b) => println!(
                "BESTER STAND Schritt {b}: {} {:.4}, Treffer {} von {}, Kern {}{}",
                if auswahl_kern { "Kernverlust" } else { "Antwortverlust" },
                wahl.bester_verlust,
                wahl.beste_treffer.0,
                zielfolgen.len(),
                if mit_kern && !auswahl_kern { wahl.beste_treffer.1.to_string() } else { "-".into() },
                bester.as_ref().map_or(String::new(), |p| format!(" -> {p}"))
            ),
            None => println!("BESTER STAND keiner: kein Stand besser als vor dem Training"),
        }
    }
    if messen {
        let nachher = halte_messen(&mut gew);
        eprintln!("[vierstrom_training] Haltemenge nachher: Perplexitaet {:.4}", nachher.exp());
        println!("HALTEMENGE {:.4} -> {:.4} ({:+.3} %)", vorher.exp(), nachher.exp(), (nachher.exp() / vorher.exp() - 1.0) * 100.0);
    } else {
        println!("HALTEMENGE nicht gemessen (keine Schritte, kein Rauschen)");
    }
    if !abdruck.is_empty() {
        println!("ABDRUCK {abdruck}");
    }
    if let Some(p) = &schreiben {
        stand_schreiben(&gew, Path::new(p)).expect("Stand schreiben");
        eprintln!("[vierstrom_training] Stand geschrieben nach {p}");
    }
}
