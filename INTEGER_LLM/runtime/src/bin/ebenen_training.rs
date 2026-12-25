//! Training eines Modells **ohne vier Stroeme**: dicht (wie der Anker
//! `sparrow-0.6b`) oder ein Gemisch ohne Stroeme (wie `magpie-30b-a3b`). Die oberen Ebenen lernen,
//! beim Gemisch auf Wunsch nur die Experten einer Karte; der Ausstieg ist
//! derselbe wie in `vierstrom_training` (Antwortmaske, Kerngewichte,
//! Zielmass, Wache, bester Stand, Geduld), und die Zeilen `ZIELMASS`,
//! `BESTER STAND`, `HALTEMENGE`, `ABDRUCK` haben dieselbe Form, damit
//! Trainingsskript und Modul sie gleich lesen.
//!
//! Aufruf:
//!
//! ```text
//! ebenen_training <artefakt> <folgendatei> --haltedatei <datei> [--schritte N]
//!     [--ebenen N | --ab-ebene A] [--experten <karte.json>] [--auswahl alles|mlp|abwaerts|mischer]
//!     [--nenner B] [--zeilenweise] [--gemeinsam] [--je-durchgang N] [--mischen] [--erster-schritt S]
//!     [--stand-lesen P] [--stand-schreiben P] [--rauschen S] [--abgleich K]
//!     [--antwort-nach "<Token-IDs>"] [--warmlauf N] [--abfall E]
//!     [--zieldatei <datei> --alle K] [--wache <datei>] [--wache-grenze P]
//!     [--erhaltung <datei> [--erhaltung-kern <datei>]] [--erhaltung-grenze P] [--karte]
//!     [--kerndatei <datei>] [--lernkern <datei> --kerngewicht K [--kerngewicht-anfang K2]]
//!     [--bester-stand <pfad>] [--bester-nach antwort|kern] [--geduld P] [--mindestens D] [--fuehler P]
//! ```
//!
//! Die Schalter bedeuten dasselbe wie in `vierstrom_training`; dort steht,
//! warum es sie gibt. Hier nur, was anders ist:
//!
//! - `--ebenen N` (Vorgabe 1) oder `--ab-ebene A`: die Ebenen `L-N` bis zur
//!   letzten lernen. Die Ebenen darunter rechnet die Inferenz, einmal je
//!   Folge vor dem ersten Schritt (`strom_vor`); ihr Ausgang aendert sich
//!   nicht, weil sie nicht lernen.
//! - `--experten <karte.json>` (nur Gemisch): nur die Experten der Karte
//!   bekommen Master und lernen; Router, Achtsamkeit und alle uebrigen
//!   Experten rechnen aus dem Original (wie das Expertentraining am Modell
//!   mit vier Stroemen). Bei einem dichten Modell ist die Karte ein Fehler.
//! - `--auswahl`: welche Matrizen eines dichten Modells lernen (`alles`,
//!   `mlp`, `abwaerts` fuer `down_proj`, `mischer` fuer die Achtsamkeit).
//! - `--abgleich K`: Fuer die ersten K Lernfolgen wird der Strom vor der
//!   ersten lernenden Ebene zusaetzlich ueber den Mitschnitt aller Ebenen
//!   gerechnet (wie `trainingsguete`) und Zahl fuer Zahl verglichen; eine
//!   Abweichung bricht ab.
//! - `--karte` (nur im Bau mit `cuda` oder `rocm` wirksam): der Rueckweg der
//!   Projektionen und, bei einer Zustandsschicht mit dichtem Block, der Block
//!   gebuendelt auf der Karte (`shardtraining::karte_rueckwaerts_setzen`);
//!   gebuendelte Vorwaertsmatrizen gehen in diesem Bau von selbst dorthin.
//!   Dieselben Zahlen wie auf der CPU (Probe `zustand_dicht_karte_wie_cpu`).
//! - `--erhaltung <datei>` (mit dem Zielmass): allgemeine Fragen mit den
//!   Antworten des Modells **vor** dem Training, je Zeile Token-IDs in der
//!   Chatform (gebaut von `TRAINING/skripte/mappe/erhaltung.py`). Gemessen
//!   werden nur die Antworten: Perplexitaet und Token auf Rang 1, mit
//!   `--erhaltung-kern` (je Zeile die Spanne `a-b`, vom Skript neben der
//!   Datei abgelegt) nur die sichtbare Antwort ohne den leeren Denkblock der
//!   Vorlage, sonst alles ab der Marke. Ein Stand
//!   zaehlt nur, wenn die Perplexitaet hoechstens P Promille steigt und
//!   hoechstens P Promille der Rang-1-Token verloren gehen
//!   (`--erhaltung-grenze`, Vorgabe 50); die Zeile `ZIELMASS` traegt dazu
//!   `erhaltung` (mit `!`, wenn sie nicht haelt) und `erhaltungrang1`.
//!   📌 Die Wache allein sah am kleinsten Modell verlorenes Wissen nicht.
//!
//! ⚑ **Je Folge ein Vorwaertslauf mit Mitschnitt** (`shardtraining::vorwaerts`),
//! dann der Kopf je Position (`gradienten_je_position`), Antwortmaske und
//! Kerngewicht auf den Gradienten am Kopf, und der Rueckweg sammelt
//! (`rueckwaerts_mit`, `Fortschreibung::Sammeln`); angewandt wird je
//! Durchgang einmal (`sammlung_anwenden`, je Matrix oder Zeile normiert).
//!
//! ⚑ **Zustandsebenen mit dichtem Block** (wie bei `parrot-2b`) traegt der
//! Gewichtsstand seit dem 2026-12-24 (`Ebenenstand::ZustandDicht`); Proben
//! `zustand_dicht_wie_die_inferenz` und `zustand_dicht_lernt`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use integer_llm_runtime::loader::load_model;
use integer_llm_runtime::model::{Feedforward, IntegerModel};
use integer_llm_runtime::shardtraining::{
    rueckwaerts_gruppe, rueckwaerts_mit, sammlung_anwenden_ohne_abdruck, stand_lesen, vorwaerts_gruppe, stand_schreiben, vorwaerts, Auswahl, Fortschreibung, Sammlung, Shardgewichte,
    Shardmitschnitt, Shardvorgaben,
};
use integer_llm_runtime::trainingsschleife::{gradient_vom_ziel, Trainingsvorgaben};

#[path = "gemeinsam/ausstieg.rs"]
mod ausstieg;
use ausstieg::{antwort_ab, kernspalten, reihenfolge, spannen_lesen, spannen_lesen_getrennt, verlust_ab, Bestwahl, Erhaltung, Fuehler, Messwerte, Spannen, Urteil, LOGIT_FRAC};

const W: &str = "ebenen_training";

/// Teilzeiten in Mikrosekunden (vorwaerts, Kopf, rueckwaerts, anwenden), nur
/// mit `MYL_EBENEN_ZEIT=1` gemeldet.
static ZEIT: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

fn zeit_dazu(i: usize, seit: std::time::Instant) {
    ZEIT[i].fetch_add(seit.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
}

/// Der Residualstrom vor Ebene `von`, je Position: die Einbettung, darueber
/// die festen Ebenen `0..von` wie in der Inferenz.
///
/// 📌 **Im Stapel, nicht Token fuer Token** (2026-12-24): Tokenweise
/// (`run_layers`) brauchte der erste Lauf an `sparrow-0.6b` ueber zehn
/// Minuten fuer 116 000 Token durch 20 Ebenen, ohne fertig zu werden.
/// `ebenen_stapel` rechnet alle Positionen einer Folge Ebene fuer Ebene, mit
/// demselben Vorwaertspass in anderer Schleifenreihenfolge (dieselben Zahlen;
/// die Probe unten und `--abgleich` vergleichen mit dem Mitschnitt).
fn strom_vor(m: &IntegerModel, folge: &[usize], von: usize) -> Vec<Vec<i16>> {
    let eingebettet: Vec<Vec<i16>> = folge.iter().map(|t| m.embed_token(*t)).collect();
    if von == 0 {
        return eingebettet;
    }
    let mut cache = [integer_llm_runtime::kv_cache::KVCache::for_range(0, m.num_layers, m.num_kv_heads)];
    let belegung: Vec<integer_llm_runtime::model::Belegung> =
        (0..folge.len()).map(|position| integer_llm_runtime::model::Belegung { speicher: 0, position }).collect();
    m.ebenen_stapel(eingebettet, &belegung, &mut cache, 0, von).expect("Stapel ohne vier Stroeme")
}

/// Derselbe Strom Token fuer Token (`run_layers`), nur fuer die Probe.
#[cfg(test)]
fn strom_vor_tokenweise(m: &IntegerModel, folge: &[usize], von: usize) -> Vec<Vec<i16>> {
    let mut cache = integer_llm_runtime::kv_cache::KVCache::for_range(0, m.num_layers, m.num_kv_heads);
    folge.iter().enumerate().map(|(pos, t)| m.run_layers(m.embed_token(*t), pos, &mut cache, 0, von)).collect()
}

/// Derselbe Strom ueber den Mitschnitt aller Ebenen (der Weg von
/// `trainingsguete`), nur fuer `--abgleich`.
fn strom_vor_mitschnitt(m: &IntegerModel, folge: &[usize], von: usize) -> Vec<Vec<i16>> {
    if von == 0 {
        return folge.iter().map(|t| m.embed_token(*t)).collect();
    }
    let mut cache = integer_llm_runtime::kv_cache::KVCache::for_range(0, m.num_layers, m.num_kv_heads);
    let mut auf = integer_llm_runtime::mitschnitt::Zwischenwerte::neu();
    for (pos, t) in folge.iter().enumerate() {
        let _ = m.run_layers_mit_mitschnitt(m.embed_token(*t), pos, &mut cache, 0, m.num_layers, &mut auf);
    }
    (0..folge.len()).map(|p| auf.ebenen()[p * m.num_layers + von].residual_ein.clone()).collect()
}

/// Der Kopf je Position einer Folge (ohne die letzte, sie hat kein Ziel):
/// Logits und, mit `gewichte`, der Gradient am Residualstrom.
///
/// ⚑ **Nur wo der Verlust zaehlt** (2026-12-24): Positionen, deren Ziel vor
/// `ab` liegt (Systemauftrag und Frage unter der Antwortmaske), werden nicht
/// gerechnet: Gradient null, Logits leer (`verlust_ab` liest sie nicht). Am
/// kleinsten Modell sind drei Viertel der Positionen Prompt, und der Kopf
/// (Wortschatz mal Breite, vorwaerts und rueckwaerts) ist der groesste
/// Posten. Die uebrigen Positionen laufen ueber den Fadenpool (jede haengt
/// nur an ihrem Zustand; ein Aufruf aus einer Runde rechnet selbst), mit
/// derselben Rechnung wie `gradienten_je_position`.
///
/// `gewichte[p]`: Faktor des Gradienten an Position `p` (Kerngewicht des
/// Ziels `p + 1`); leer: nur Logits.
fn kopf_je_position(m: &IntegerModel, ys: &[Vec<i16>], folge: &[usize], ab: usize, gewichte: &[i32]) -> (Vec<Vec<i32>>, Vec<Vec<i32>>) {
    let n = ys.len().min(folge.len()).saturating_sub(1);
    let vorgabe = Trainingsvorgaben::vorgabe();
    let je: Vec<(Vec<i32>, Vec<i32>)> = integer_llm_kernels::fadenpool::verteilen(n, integer_llm_kernels::linear::kerngrenze(), |p| {
        if p + 1 < ab {
            return (Vec::new(), Vec::new());
        }
        if gewichte.is_empty() {
            return (m.head_logits_mit_spur(&ys[p], LOGIT_FRAC as u8, None), Vec::new());
        }
        let v = Trainingsvorgaben { ziel: folge[p + 1], ..vorgabe.clone() };
        let (logits, g) = gradient_vom_ziel(m, &ys[p], &v);
        match gewichte[p] {
            1 => (logits, g),
            w => (logits, g.into_iter().map(|x| x.saturating_mul(w)).collect()),
        }
    });
    let mut logits = Vec::with_capacity(n);
    let mut grad = Vec::with_capacity(ys.len());
    for (l, g) in je {
        logits.push(l);
        grad.push(if g.is_empty() { vec![0i32; m.hidden_size] } else { g });
    }
    grad.resize(ys.len(), vec![0i32; m.hidden_size]);
    (logits, grad)
}

/// Eine Messung ueber Folgen: Verlust ab `ab` (leer: alle), Treffer, Kern.
fn messen(m: &IntegerModel, gew: &mut Shardgewichte, v: &Shardvorgaben, folgen: &[Vec<usize>], stroeme: &[Vec<Vec<i16>>], ab: &[usize], spannen: &[Spannen]) -> Messwerte {
    let mut mw = Messwerte::default();
    // ⚑ **In Gruppen** (2026-12-24, `MYL_LERNGRUPPE_TOKEN` wie im Training):
    //   je Ebene einmal umgerechnet, der Block ueber alle Folgen der Gruppe.
    let budget = gruppen_budget();
    let mut f0 = 0usize;
    while f0 < folgen.len() {
        let (mut f1, mut token) = (f0, 0usize);
        while f1 < folgen.len() && (f1 == f0 || (budget > 0 && token + folgen[f1].len() <= budget)) {
            token += folgen[f1].len();
            f1 += 1;
        }
        let uhr = std::time::Instant::now();
        let refs: Vec<&[Vec<i16>]> = stroeme[f0..f1].iter().map(Vec::as_slice).collect();
        let mitschnitte = vorwaerts_gruppe(m, gew, v, &refs).expect("vorwaerts");
        zeit_dazu(0, uhr);
        for (f, ms) in (f0..f1).zip(mitschnitte) {
            let folge = &folgen[f];
            let uhr = std::time::Instant::now();
            let (lg, _) = kopf_je_position(m, &ms.ausgang, folge, ab.get(f).copied().unwrap_or(0), &[]);
            zeit_dazu(1, uhr);
            let a = ab.get(f).map(|&x| vec![x]).unwrap_or_default();
            let s = spannen.get(f).map(|x| vec![x.clone()]).unwrap_or_default();
            mw += verlust_ab(&[lg], std::slice::from_ref(folge), &a, &s);
        }
        f0 = f1;
    }
    mw
}

/// Das Tokenbudget einer Gruppe (`MYL_LERNGRUPPE_TOKEN`, Vorgabe 8 192; 0:
/// Folge fuer Folge).
fn gruppen_budget() -> usize {
    std::env::var("MYL_LERNGRUPPE_TOKEN").ok().and_then(|w| w.trim().parse().ok()).unwrap_or(8192)
}

fn mittel(m: &Messwerte) -> f64 {
    m.summe / m.anzahl.max(1) as f64
}

/// Der Wert hinter einem Schalter.
fn nimm(args: &[String], i: &mut usize, name: &str) -> String {
    *i += 1;
    args.get(*i).cloned().unwrap_or_else(|| panic!("{name} braucht einen Wert"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pfade: Vec<&String> = Vec::new();
    let (mut halte, mut schritte, mut rauschen, mut schreiben, mut lesen) = (None::<String>, 4u64, None::<i64>, None::<String>, None::<String>);
    let (mut zeilenweise, mut gemeinsam, mut mischen) = (false, false, false);
    let (mut je_durchgang, mut erster_schritt, mut abgleich) = (0usize, 0u64, 0usize);
    let (mut ebenen, mut ab_ebene) = (1usize, None::<usize>);
    let mut auswahl = Auswahl::Alles;
    let mut experten_karte: Option<String> = None;
    let mut nenner = Trainingsvorgaben::vorgabe().lr_nenner;
    let mut antwort_nach: Option<Vec<usize>> = None;
    let (mut kerndatei, mut lernkern) = (None::<String>, None::<String>);
    let (mut kerngewicht, mut kerngewicht_anfang) = (1i32, 0i32);
    let mut nach_kern = false;
    let (mut warmlauf, mut abfall) = (0u64, 1i64);
    let (mut zieldatei, mut alle) = (None::<String>, 0u64);
    let (mut wache, mut wache_grenze) = (None::<String>, 50i64);
    let (mut erhaltung, mut erhaltung_grenze) = (None::<String>, 50i64);
    let mut erhaltung_kern: Option<String> = None;
    let mut karte = false;
    let mut bester: Option<String> = None;
    let (mut geduld, mut mindestens) = (0u64, 0i64);
    let mut fuehler_prozent = 0u64;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        macro_rules! wert {
            () => {
                nimm(&args, &mut i, &a)
            };
        }
        match a.as_str() {
            "--haltedatei" => halte = Some(wert!()),
            "--schritte" => schritte = wert!().parse().expect("--schritte braucht eine Zahl"),
            "--rauschen" => rauschen = Some(wert!().parse().expect("--rauschen braucht eine Stufenzahl")),
            "--stand-schreiben" => schreiben = Some(wert!()),
            "--stand-lesen" => lesen = Some(wert!()),
            "--abgleich" => abgleich = wert!().parse().expect("--abgleich braucht eine Zahl"),
            "--zeilenweise" => zeilenweise = true,
            "--gemeinsam" => gemeinsam = true,
            "--mischen" => mischen = true,
            "--ebenen" => ebenen = wert!().parse().ok().filter(|&n| n >= 1).expect("--ebenen braucht eine Zahl ab 1"),
            "--ab-ebene" => ab_ebene = Some(wert!().parse().expect("--ab-ebene braucht eine Zahl")),
            "--experten" => experten_karte = Some(wert!()),
            "--auswahl" => {
                auswahl = match wert!().as_str() {
                    "alles" => Auswahl::Alles,
                    "mlp" => Auswahl::NurMlp,
                    "abwaerts" => Auswahl::NurAbwaerts,
                    "mischer" => Auswahl::NurMischer,
                    w => panic!("--auswahl: alles, mlp, abwaerts oder mischer (nicht {w:?})"),
                }
            }
            "--nenner" => nenner = wert!().parse().expect("--nenner braucht eine Zahl"),
            "--je-durchgang" => je_durchgang = wert!().parse().expect("--je-durchgang braucht eine Zahl"),
            "--erster-schritt" => erster_schritt = wert!().parse().expect("--erster-schritt braucht eine Zahl"),
            "--antwort-nach" => {
                antwort_nach = Some(wert!().split_whitespace().map(|t| t.parse().expect("--antwort-nach: Token-IDs")).collect());
            }
            "--warmlauf" => warmlauf = wert!().parse().expect("--warmlauf braucht eine Zahl"),
            "--abfall" => abfall = wert!().parse().ok().filter(|&n: &i64| n > 0).expect("--abfall braucht eine Zahl > 0"),
            "--zieldatei" => zieldatei = Some(wert!()),
            "--alle" => alle = wert!().parse().ok().filter(|&n| n > 0).expect("--alle braucht eine Zahl > 0"),
            "--wache" => wache = Some(wert!()),
            "--wache-grenze" => wache_grenze = wert!().parse().expect("--wache-grenze braucht Promille"),
            "--erhaltung" => erhaltung = Some(wert!()),
            "--erhaltung-kern" => erhaltung_kern = Some(wert!()),
            "--karte" => karte = true,
            "--erhaltung-grenze" => {
                erhaltung_grenze = wert!().parse().ok().filter(|p: &i64| (0..1000).contains(p)).expect("--erhaltung-grenze braucht Promille von 0 bis 999")
            }
            "--kerndatei" => kerndatei = Some(wert!()),
            "--lernkern" => lernkern = Some(wert!()),
            "--kerngewicht" => kerngewicht = wert!().parse().ok().filter(|&w: &i32| w >= 1).expect("--kerngewicht braucht eine ganze Zahl ab 1"),
            "--kerngewicht-anfang" => {
                kerngewicht_anfang = wert!().parse().ok().filter(|&w: &i32| w >= 1).expect("--kerngewicht-anfang braucht eine ganze Zahl ab 1")
            }
            "--bester-stand" => bester = Some(wert!()),
            "--bester-nach" => {
                nach_kern = match wert!().as_str() {
                    "kern" => true,
                    "antwort" => false,
                    _ => panic!("--bester-nach braucht antwort oder kern"),
                }
            }
            "--geduld" => geduld = wert!().parse().expect("--geduld braucht eine Zahl"),
            "--fuehler" => fuehler_prozent = wert!().parse().expect("--fuehler braucht Prozent"),
            "--mindestens" => mindestens = wert!().parse().expect("--mindestens braucht Promille"),
            _ => pfade.push(&args[i]),
        }
        i += 1;
    }
    if pfade.len() != 2 {
        eprintln!("Aufruf: {W} <artefakt> <folgendatei> --haltedatei <datei> [--schritte N] [--ebenen N] [--experten <karte>] ...");
        std::process::exit(2);
    }
    let Some(halte) = halte else {
        eprintln!("[{W}] ohne --haltedatei gibt es kein Urteil; abgebrochen");
        std::process::exit(2);
    };
    let artefakt = Path::new(pfade[0]);
    let m = load_model(artefakt).expect("Modell laedt");
    if m.vierstrom.is_some() {
        eprintln!("[{W}] das Modell hat vier Stroeme; dafuer ist vierstrom_training da");
        std::process::exit(2);
    }
    if zieldatei.is_some() && (antwort_nach.is_none() || alle == 0) {
        eprintln!("[{W}] --zieldatei braucht --antwort-nach und --alle");
        std::process::exit(2);
    }
    if (bester.is_some() || geduld > 0) && zieldatei.is_none() {
        eprintln!("[{W}] --bester-stand und --geduld brauchen das Zielmass (--zieldatei)");
        std::process::exit(2);
    }
    let lern = ausstieg::folgen_lesen(W, pfade[1], artefakt);
    let haltefolgen = ausstieg::folgen_lesen(W, &halte, artefakt);
    let marke = antwort_nach.clone().unwrap_or_default();
    let lern_ab: Vec<usize> = lern.iter().map(|f| if marke.is_empty() { 0 } else { antwort_ab(f, &marke).unwrap_or(0) }).collect();
    if !marke.is_empty() {
        let ohne = lern.iter().filter(|f| antwort_ab(f, &marke).is_none()).count();
        eprintln!("[{W}] Verlust nur auf der Antwort (nach {marke:?}); {ohne} Lernfolgen ohne Marke zaehlen ganz");
    }
    let zielfolgen = zieldatei.as_ref().map(|p| ausstieg::folgen_lesen(W, p, artefakt)).unwrap_or_default();
    let ziel_ab: Vec<usize> = zielfolgen
        .iter()
        .map(|f| antwort_ab(f, &marke).unwrap_or_else(|| panic!("Zielfolge ohne Marke {marke:?}: das Zielmass braucht eine Antwort")))
        .collect();
    let ziel_spannen: Vec<Spannen> = match &kerndatei {
        Some(p) => {
            let z: Vec<Spannen> = std::fs::read_to_string(p).expect("--kerndatei lesen").lines().map(spannen_lesen).collect();
            assert_eq!(z.len(), zielfolgen.len(), "--kerndatei: eine Zeile je Zielzeile");
            z
        }
        None => Vec::new(),
    };
    let mit_kern = !ziel_spannen.is_empty();
    if nach_kern && !mit_kern {
        eprintln!("[{W}] --bester-nach kern braucht einen Kern (--kerndatei)");
        std::process::exit(2);
    }
    let (lern_spannen, lern_anfang): (Vec<Spannen>, Vec<Spannen>) = match &lernkern {
        Some(p) => {
            let z: Vec<(Spannen, Spannen)> = std::fs::read_to_string(p).expect("--lernkern lesen").lines().map(spannen_lesen_getrennt).collect();
            assert_eq!(z.len(), lern.len(), "--lernkern: eine Zeile je Lernzeile");
            if kerngewicht_anfang > 0 {
                z.into_iter().unzip()
            } else {
                (
                    z.into_iter()
                        .map(|(k, a)| {
                            let mut x = [k, a].concat();
                            x.sort_unstable();
                            x
                        })
                        .collect(),
                    Vec::new(),
                )
            }
        }
        None => (Vec::new(), Vec::new()),
    };
    if kerngewicht > 1 || kerngewicht_anfang > 1 {
        if lern_spannen.is_empty() {
            eprintln!("[{W}] --kerngewicht braucht --lernkern");
            std::process::exit(2);
        }
        let n: usize = lern_spannen.iter().flatten().map(|&(a, b)| b - a).sum();
        eprintln!("[{W}] Entscheidungstoken mal {kerngewicht}: {n} Kerntoken in {} Lernzeilen", lern_spannen.iter().filter(|s| !s.is_empty()).count());
        if kerngewicht_anfang > 0 {
            let na: usize = lern_anfang.iter().flatten().map(|&(a, b)| b - a).sum();
            eprintln!("[{W}] Anfangstoken mal {kerngewicht_anfang}: {na} in {} Lernzeilen", lern_anfang.iter().filter(|s| !s.is_empty()).count());
        }
    }
    let wachefolgen = wache.as_ref().map(|p| ausstieg::folgen_lesen(W, p, artefakt)).unwrap_or_default();
    // Die Erhaltung: nur die Antworten, je Folge eine Spanne ueber die ganze Antwort.
    let erhaltungsfolgen = erhaltung.as_ref().map(|p| ausstieg::folgen_lesen(W, p, artefakt)).unwrap_or_default();
    if !erhaltungsfolgen.is_empty() && (marke.is_empty() || zielfolgen.is_empty()) {
        eprintln!("[{W}] --erhaltung braucht --antwort-nach und das Zielmass (--zieldatei)");
        std::process::exit(2);
    }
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
        eprintln!("[{W}] Erhaltung: {} Fragen, {n} Antworttoken, Grenze {erhaltung_grenze} Promille", erhaltungsfolgen.len());
    }

    integer_llm_runtime::shardtraining::karte_rueckwaerts_setzen(karte);
    if karte {
        eprintln!("[{W}] Rueckweg der Projektionen und dichten Bloecke auf der Karte (sofern dieser Bau eine kennt)");
    }
    // Der Ebenenbereich.
    let l = m.num_layers;
    if let Some(a) = ab_ebene {
        ebenen = l.checked_sub(a).filter(|&n| n >= 1).expect("--ab-ebene hinter der letzten Ebene");
    }
    let von = l.checked_sub(ebenen).expect("--ebenen groesser als das Modell");
    let gemisch = matches!(m.layers[l - 1].ffn, Feedforward::Moe(_));
    let gruppen_token: usize = gruppen_budget();
    let gruppenweg = gruppen_token > 0 && (von..l).all(|e| matches!(m.layers[e].ffn, Feedforward::Dense(_)));
    let mut gew = match Shardgewichte::aus_modell(&m, von, l) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[{W}] die Ebenen {von} bis {l} lassen sich nicht trainieren: {e}");
            std::process::exit(2);
        }
    };
    // `--experten <karte.json>`: nur die Experten der Karte, je Ebene.
    let experten_filter: Option<BTreeMap<usize, BTreeSet<u16>>> = experten_karte.as_ref().map(|p| {
        if !gemisch {
            eprintln!("[{W}] --experten gibt es nur bei einem Gemisch; dieses Modell ist dicht");
            std::process::exit(2);
        }
        let k: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).expect("Expertenkarte lesbar")).expect("Expertenkarte ist JSON");
        let mut f = BTreeMap::new();
        for (e, eintrag) in k["ebenen"].as_object().expect("Karte mit \"ebenen\"") {
            let e: usize = e.parse().expect("Ebene als Zahl");
            if e < von || e >= l {
                continue;
            }
            let menge: BTreeSet<u16> = eintrag["auswahl"].as_array().expect("auswahl").iter().filter_map(|x| x.as_u64()).map(|x| x as u16).collect();
            f.insert(e - von, menge);
        }
        eprintln!("[{W}] nur ausgewaehlte Experten: {}", f.iter().map(|(i, s)| format!("Ebene {} {}", von + i, s.len())).collect::<Vec<_>>().join(", "));
        f
    });
    if let Some(f) = &experten_filter {
        gew.nur_experten_setzen(f);
    }
    eprintln!(
        "[{W}] {} , Ebenen {von} bis {l}, Gewichtsform {:?}, {} Lern-, {} Haltefolgen, Schrittweite 1/{nenner}, {}",
        if gemisch { "Gemisch ohne Stroeme" } else { "dicht" },
        gew.form(),
        lern.len(),
        haltefolgen.len(),
        if zeilenweise { "je Zeile normiert" } else { "je Matrix normiert" }
    );
    if let Some(p) = &lesen {
        stand_lesen(&mut gew, Path::new(p)).expect("Stand lesen");
        eprintln!("[{W}] Stand gelesen aus {p}");
    }
    // ⚑ **Master nur fuer die gewaehlten Matrizen** (R10 a, 2026-12-25):
    //   Eine dichte Matrix, die `--auswahl` nicht lernen laesst, rechnet aus
    //   dem Original, ohne Master und Anfangsstand (dieselben Zahlen, siehe
    //   `Shardgewichte::nur_matrizen_setzen`). Nach dem Lesen eines Standes
    //   (nur was dort noch Original ist) und nicht mit `--rauschen`, das alle
    //   Matrizen stoert.
    if !matches!(auswahl, Auswahl::Alles) && rauschen.is_none() {
        let t = std::time::Instant::now();
        let (matrizen, gewichte) = gew.nur_matrizen_setzen(&m, auswahl);
        if matrizen > 0 {
            eprintln!(
                "[{W}] {matrizen} Matrizen ohne Master ({:.3} Mrd. Gewichte rechnen aus dem Original), gesetzt in {:.1} s",
                gewichte as f64 / 1e9,
                t.elapsed().as_secs_f64()
            );
        }
    }
    // ⚑ **Der Anfangsstand aus dem Modell** (R10 a, Stufe 2): statt einer
    //   Kopie je lernender dichter Matrix, Matrix fuer Matrix neu gebildet,
    //   wenn Δ oder bewegte Gewichte ihn brauchen (dieselben Zahlen).
    {
        let t = std::time::Instant::now();
        let (matrizen, gewichte) = gew.anfang_aus_modell(&m);
        if matrizen > 0 {
            eprintln!(
                "[{W}] Anfang von {matrizen} Matrizen aus dem Original ({:.3} Mrd. Gewichte ohne Kopie), gesetzt in {:.1} s",
                gewichte as f64 / 1e9,
                t.elapsed().as_secs_f64()
            );
        }
    }
    let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
    let zeilenbreiten = match &m.layers[l - 1].ffn {
        Feedforward::Moe(g) => integer_llm_runtime::shardtraining::zeilenbreiten_gemisch(&m, g.experts[0].gate_proj.shape[0], g.experts.len()),
        Feedforward::Dense(d) => integer_llm_runtime::shardtraining::zeilenbreiten_dicht(&m, d.gate_proj.shape[0]),
    };

    // Der Strom vor der ersten lernenden Ebene, je Folge einmal.
    let t0 = std::time::Instant::now();
    let stroeme = |folgen: &[Vec<usize>]| -> Vec<Vec<Vec<i16>>> { folgen.iter().map(|f| strom_vor(&m, f, von)).collect() };
    let lern_strom = stroeme(&lern);
    let halte_strom = stroeme(&haltefolgen);
    let ziel_strom = stroeme(&zielfolgen);
    let wache_strom = stroeme(&wachefolgen);
    let erhaltung_strom = stroeme(&erhaltungsfolgen);
    eprintln!("[{W}] Strom vor Ebene {von} gerechnet in {:.1} s", t0.elapsed().as_secs_f64());
    for (k, folge) in lern.iter().take(abgleich).enumerate() {
        if strom_vor_mitschnitt(&m, folge, von) != lern_strom[k] {
            eprintln!("ABBRUCH  Abgleich: Folge {k}: Strom vor Ebene {von} verschieden");
            std::process::exit(1);
        }
        eprintln!("[{W}] Abgleich Folge {k}: {} Positionen gleich", folge.len());
    }

    let messen_ziel = |gew: &mut Shardgewichte| -> (f64, Messwerte, Option<f64>, Option<Erhaltung>) {
        let mw = messen(&m, gew, &v, &zielfolgen, &ziel_strom, &ziel_ab, &ziel_spannen);
        let w = (!wachefolgen.is_empty()).then(|| mittel(&messen(&m, gew, &v, &wachefolgen, &wache_strom, &[], &[])).exp());
        let e = (!erhaltungsfolgen.is_empty())
            .then(|| Erhaltung::aus(&messen(&m, gew, &v, &erhaltungsfolgen, &erhaltung_strom, &erhaltung_ab, &erhaltung_spannen)));
        (mittel(&mw), mw, w, e)
    };
    let halte_messen = |gew: &mut Shardgewichte| -> f64 { mittel(&messen(&m, gew, &v, &haltefolgen, &halte_strom, &[], &[])) };

    let messen_an = schritte > 0 || rauschen.is_some();
    let vorher = if messen_an { halte_messen(&mut gew) } else { 0.0 };
    if messen_an {
        eprintln!("[{W}] Haltemenge vorher: Perplexitaet {:.4}", vorher.exp());
    }
    // Das Rauschen nach der Messung vorher (siehe `vierstrom_training`).
    if let Some(stufen) = rauschen {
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
        eprintln!("[{W}] RAUSCHEN: {beruehrt} Gewichte um bis zu {stufen} Stufen gestoert");
    }

    let plan = integer_llm_kernels::optimierer::Lernratenplan { nenner, warmlauf, gesamt: erster_schritt + schritte, endteiler: abfall };
    if !plan.ist_fest() {
        eprintln!(
            "[{W}] Lernratenplan: Warmlauf {warmlauf}, Abfall auf 1/{abfall}; Nenner {} (Schritt {erster_schritt}) bis {} (Schritt {})",
            plan.nenner_bei(erster_schritt),
            plan.nenner_bei(erster_schritt + schritte.saturating_sub(1)),
            erster_schritt + schritte.saturating_sub(1)
        );
    }
    let zielmass = !zielfolgen.is_empty();
    let mut wahl = Bestwahl::neu(nach_kern, mindestens, wache_grenze, warmlauf);
    wahl.erhaltung_grenze = erhaltung_grenze;
    if zielmass {
        let (verlust, mw, w, e) = messen_ziel(&mut gew);
        wahl.vorher(verlust, &mw, w, e);
        println!(
            "ZIELMASS\tschritt\t{erster_schritt}\tnenner\t-\tantwortverlust\t{verlust:.4}\ttreffer\t{}\tvon\t{}\twache\t{}\tbester\tvorher\t{}{}",
            mw.treffer,
            zielfolgen.len(),
            w.map_or("-".into(), |x| format!("{x:.4}")),
            kernspalten(mit_kern, &mw),
            e.map_or(String::new(), |e| format!("\t{}", e.spalten(true)))
        );
    }
    let mut abdruck_faellig = false;
    let fuehler = (fuehler_prozent > 0).then(|| Fuehler::neu(fuehler_prozent)).flatten();
    match (&fuehler, fuehler_prozent) {
        (Some(f), p) => eprintln!("[{W}] Fuehler: anhalten ab {p} % von {} MiB anonymem Speicher", f.budget() >> 20),
        (None, p) if p > 0 => eprintln!("[{W}] Fuehler: keine Speichergrenze der eigenen Einheit, aus"),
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
        if zeilenweise {
            sm.zeilenbreiten_setzen(zeilenbreiten.clone());
        }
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
        let mut mw = Messwerte::default();
        // ⚑ **Der Rueckweg fuer eine Gruppe von Folgen** (2026-12-24), wenn der
        //   Bereich nur dichte Ebenen und Zustandsebenen mit dichtem Block
        //   hat: vorwaerts und Kopf je Folge, dann je Ebene alle Folgen einer
        //   Gruppe auf einmal (auf den Karten jede Matrix einmal je Gruppe).
        //   Gruppen nach Tokenbudget (`MYL_LERNGRUPPE_TOKEN`, 0: Folge fuer Folge).
        if gruppenweg {
            let mut k0 = 0usize;
            while k0 < nummern.len() {
                let (mut k1, mut token) = (k0, 0usize);
                while k1 < nummern.len() && (k1 == k0 || token + lern[nummern[k1]].len() <= gruppen_token) {
                    token += lern[nummern[k1]].len();
                    k1 += 1;
                }
                let uhr = std::time::Instant::now();
                let refs: Vec<&[Vec<i16>]> = nummern[k0..k1].iter().map(|&j| lern_strom[j].as_slice()).collect();
                let mitschnitte: Vec<Shardmitschnitt> = vorwaerts_gruppe(&m, &mut gew, &vs, &refs).expect("vorwaerts der Gruppe");
                zeit_dazu(0, uhr);
                let mut g_alle: Vec<Vec<Vec<i32>>> = Vec::with_capacity(k1 - k0);
                for (k, &j) in nummern.iter().enumerate().take(k1).skip(k0) {
                    let folge = &lern[j];
                    let ms = &mitschnitte[k - k0];
                    let ab = sm.verlust_ab(k);
                    let gewichte: Vec<i32> = (0..folge.len()).map(|p| sm.kerngewicht(k, p + 1)).collect();
                    let uhr = std::time::Instant::now();
                    let (logits, g) = kopf_je_position(&m, &ms.ausgang, folge, ab, &gewichte);
                    zeit_dazu(1, uhr);
                    mw += verlust_ab(&[logits], std::slice::from_ref(folge), if marke.is_empty() { &[] } else { &auswahl_ab[k..k + 1] }, &[]);
                    g_alle.push(g);
                }
                let uhr = std::time::Instant::now();
                let refs: Vec<&Shardmitschnitt> = mitschnitte.iter().collect();
                rueckwaerts_gruppe(&m, &mut gew, &vs, &refs, &g_alle, &mut Fortschreibung::Sammeln(&mut sm)).expect("rueckwaerts der Gruppe");
                zeit_dazu(2, uhr);
                for _ in k0..k1 {
                    sm.folge_fertig();
                }
                k0 = k1;
            }
        }
        for (k, &j) in nummern.iter().enumerate() {
            if gruppenweg {
                break;
            }
            let folge = &lern[j];
            let uhr = std::time::Instant::now();
            let ms = vorwaerts(&m, &mut gew, &vs, &lern_strom[j]).expect("vorwaerts");
            zeit_dazu(0, uhr);
            // Antwortmaske und Kerngewicht am Kopf: Position `p` sagt `p + 1` voraus.
            let ab = sm.verlust_ab(k);
            let gewichte: Vec<i32> = (0..folge.len()).map(|p| sm.kerngewicht(k, p + 1)).collect();
            let uhr = std::time::Instant::now();
            let (logits, g) = kopf_je_position(&m, &ms.ausgang, folge, ab, &gewichte);
            zeit_dazu(1, uhr);
            let uhr = std::time::Instant::now();
            let erg = rueckwaerts_mit(&m, &mut gew, &vs, &ms, &g, &mut Fortschreibung::Sammeln(&mut sm)).expect("rueckwaerts");
            if let Some(ebene) = erg.aus_der_form {
                eprintln!("ABBRUCH  Ebene {ebene} hat die Uebertragungsform verlassen (Schritt {s})");
                std::process::exit(1);
            }
            zeit_dazu(2, uhr);
            sm.folge_fertig();
            mw += verlust_ab(&[logits], std::slice::from_ref(folge), if marke.is_empty() { &[] } else { &auswahl_ab[k..k + 1] }, &[]);
        }
        let uhr = std::time::Instant::now();
        // ⚑ Ohne Abdruck je Schritt (2026-12-24): gebraucht wird nur der
        //   letzte, und den gibt `Shardgewichte::abdruck` nach der Schleife.
        let erg = sammlung_anwenden_ohne_abdruck(sm, &mut gew, &vs);
        zeit_dazu(3, uhr);
        if let Some(ebene) = erg.aus_der_form {
            eprintln!("ABBRUCH  Ebene {ebene} hat die Uebertragungsform verlassen");
            std::process::exit(1);
        }
        if std::env::var("MYL_EBENEN_ZEIT").is_ok_and(|v| v == "1") {
            let z: Vec<f64> = ZEIT.iter().map(|x| x.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6).collect();
            eprintln!("[{W}] ZEIT bisher: vorwaerts {:.1} s, Kopf {:.1} s, rueckwaerts {:.1} s, anwenden {:.1} s", z[0], z[1], z[2], z[3]);
            let r = integer_llm_runtime::shardtraining::ebenen_teilzeiten().map(|x| x as f64 / 1e6);
            eprintln!("[{W}] ZEIT rueckwaerts: dichte Ebenen {:.1} s, Block der Zustandsebenen {:.1} s, Zustandsschicht {:.1} s", r[0], r[1], r[2]);
            let k = integer_llm_kernels::ressourcen::beschleunigt::rueckweg::zeit_nehmen().map(|x| x as f64 / 1e6);
            eprintln!("[{W}] ZEIT Karte rueckwaerts (dieser Schritt): hinauf {:.1} s, Kerne {:.1} s, herunter {:.1} s, addieren {:.1} s, {} Aufrufe", k[0], k[1], k[2], k[3], k[4] * 1e6);
        }
        abdruck_faellig = true;
        eprintln!(
            "[{W}] Durchgang {} von {}: {} Gewichte bewegt, Nenner {} | Perplexitaet der Lernfolgen{} vor dem Schritt {:.4}",
            s + 1,
            erster_schritt + schritte,
            erg.bewegte_gewichte,
            vs.lr_nenner,
            if marke.is_empty() { "" } else { " (nur Antwort)" },
            mittel(&mw).exp()
        );
        let gemacht = s + 1 - erster_schritt;
        if zielmass && (gemacht.is_multiple_of(alle) || gemacht == schritte) {
            let (verlust, mw, w, e) = messen_ziel(&mut gew);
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
                mw.treffer,
                zielfolgen.len(),
                w.map_or("-".into(), |x| format!("{x:.4}{}", if wache_gut { "" } else { "!" })),
                if neu { "ja" } else { "nein" },
                kernspalten(mit_kern, &mw),
                e.map_or(String::new(), |e| format!("\t{}", e.spalten(erhaltung_gut)))
            );
            if wahl.erschoepft(geduld) {
                eprintln!("[{W}] FRUEHABBRUCH nach Schritt {}: {geduld} Messungen ohne neuen Bestwert", s + 1);
                break;
            }
        }
        // ⚑ Der Fuehler (R10 d, siehe `ausstieg::Fuehler`).
        if let Some(anon) = fuehler.as_ref().and_then(Fuehler::ueber) {
            let budget = fuehler.as_ref().map_or(0, Fuehler::budget);
            eprintln!("[{W}] ANGEHALTEN nach Durchgang {}: {} von {} MiB anonymer Speicher", s + 1, anon >> 20, budget >> 20);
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
                if nach_kern { "Kernverlust" } else { "Antwortverlust" },
                wahl.bester_verlust,
                wahl.beste_treffer.0,
                zielfolgen.len(),
                if mit_kern && !nach_kern { wahl.beste_treffer.1.to_string() } else { "-".into() },
                bester.as_ref().map_or(String::new(), |p| format!(" -> {p}"))
            ),
            None => println!("BESTER STAND keiner: kein Stand besser als vor dem Training"),
        }
    }
    if messen_an {
        let nachher = halte_messen(&mut gew);
        eprintln!("[{W}] Haltemenge nachher: Perplexitaet {:.4}", nachher.exp());
        println!("HALTEMENGE {:.4} -> {:.4} ({:+.3} %)", vorher.exp(), nachher.exp(), (nachher.exp() / vorher.exp() - 1.0) * 100.0);
    } else {
        println!("HALTEMENGE nicht gemessen (keine Schritte, kein Rauschen)");
    }
    if !abdruck.is_empty() {
        println!("ABDRUCK {abdruck}");
    }
    if let Some(p) = &schreiben {
        stand_schreiben(&gew, Path::new(p)).expect("Stand schreiben");
        eprintln!("[{W}] Stand geschrieben nach {p}");
    }
}

#[cfg(test)]
mod proben {
    use super::*;
    use integer_llm_runtime::shardtraining::sammlung_anwenden;

    /// ⚑ Der Strom vor der ersten lernenden Ebene: ueber die festen Ebenen
    /// gerechnet und ueber den Mitschnitt aller Ebenen derselbe (am Anker,
    /// wenn er da ist; sonst nichts zu pruefen).
    #[test]
    fn strom_vor_gleicht_dem_mitschnitt() {
        let a = Path::new(env!("CARGO_MANIFEST_DIR")).join("../artifacts/sparrow-0.6b-int8");
        if !a.is_dir() {
            eprintln!("Anker fehlt, Probe uebersprungen");
            return;
        }
        let m = load_model(&a).expect("Anker laedt");
        let folge = [9707usize, 374, 264, 1273, 315, 279];
        for von in [0, 1, m.num_layers / 2, m.num_layers - 1] {
            let mitschnitt = strom_vor_mitschnitt(&m, &folge, von);
            assert_eq!(strom_vor(&m, &folge, von), mitschnitt, "Stapel, von {von}");
            if von > 0 {
                assert_eq!(strom_vor_tokenweise(&m, &folge, von), mitschnitt, "tokenweise, von {von}");
            }
        }
    }

    /// Der kleine Hybride (Zustandsebenen mit dichtem Block), wenn er da ist.
    fn hybrid() -> Option<IntegerModel> {
        let a = Path::new(env!("CARGO_MANIFEST_DIR")).join("../artifacts/parrot-2b-int8");
        if !a.is_dir() {
            eprintln!("kleiner Hybride fehlt, Probe uebersprungen");
            return None;
        }
        let m = load_model(&a).expect("Hybride laedt");
        let von = m.num_layers - 4;
        assert!(
            m.layers[von..].iter().any(|e| matches!(e.mischer, integer_llm_runtime::model::Mischer::Zustand(_)) && matches!(e.ffn, Feedforward::Dense(_))),
            "die Probe braucht eine Zustandsebene mit dichtem Block unter den obersten vier"
        );
        Some(m)
    }

    /// ⚑ **Die Zustandsschicht mit dichtem Block rechnet im Trainingsweg wie
    /// die Inferenz** (2026-12-24): am kleinen Hybriden die obersten vier
    /// Ebenen (Zustandsebenen mit dichtem Block und eine mit Achtsamkeit), vom
    /// Strom davor bis zum Ausgang, Wert fuer Wert.
    #[test]
    fn zustand_dicht_wie_die_inferenz() {
        let Some(m) = hybrid() else { return };
        let (l, folge) = (m.num_layers, [9707usize, 374, 264, 1273, 315, 279, 1879, 13]);
        let von = l - 4;
        let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("traegt Zustandsebenen mit dichtem Block");
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let ms = vorwaerts(&m, &mut gew, &v, &strom_vor(&m, &folge, von)).expect("vorwaerts");
        assert_eq!(ms.ausgang, strom_vor(&m, &folge, l), "Ausgang der obersten vier Ebenen anders als in der Inferenz");
    }

    /// ⚑ **Und der Rueckweg ist verdrahtet** (2026-12-24): Ein Schritt auf eine
    /// Folge senkt deren Verlust, und in der Zustandsebene mit dichtem Block
    /// bewegen sich die grossen Projektionen der Zustandsschicht und alle drei
    /// Matrizen des Blocks.
    #[test]
    fn zustand_dicht_lernt() {
        use integer_llm_runtime::shardtraining::{zeilenbreiten_dicht, Ebenenstand};
        let Some(m) = hybrid() else { return };
        let l = m.num_layers;
        let von = l - 4;
        let folge: Vec<usize> = vec![9707, 374, 264, 1273, 315, 279, 1879, 13, 576, 3974, 13876, 38835, 34208, 916, 279, 15678, 5562, 13];
        let strom = strom_vor(&m, &folge, von);
        let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("traegt Zustandsebenen mit dichtem Block");
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let verlust = |gew: &mut Shardgewichte| -> f64 {
            let ms = vorwaerts(&m, gew, &v, &strom).expect("vorwaerts");
            let (lg, _) = kopf_je_position(&m, &ms.ausgang, &folge, 0, &[]);
            mittel(&verlust_ab(&[lg], std::slice::from_ref(&folge), &[], &[]))
        };
        let vorher = verlust(&mut gew);
        let is = match &m.layers[l - 1].ffn {
            Feedforward::Dense(d) => d.gate_proj.shape[0],
            Feedforward::Moe(_) => unreachable!("dicht"),
        };
        let mut sm = Sammlung::normiert();
        sm.zeilenbreiten_setzen(zeilenbreiten_dicht(&m, is));
        let ms = vorwaerts(&m, &mut gew, &v, &strom).expect("vorwaerts");
        let (_, g) = kopf_je_position(&m, &ms.ausgang, &folge, 0, &vec![1; folge.len()]);
        rueckwaerts_mit(&m, &mut gew, &v, &ms, &g, &mut Fortschreibung::Sammeln(&mut sm)).expect("rueckwaerts");
        sm.folge_fertig();
        sammlung_anwenden(&sm, &mut gew, &v);
        let nachher = verlust(&mut gew);
        assert!(nachher < vorher, "der Verlust der Folge fiel nicht: {vorher:.4} -> {nachher:.4}");

        let i = gew.master.iter().position(|s| matches!(s, Ebenenstand::ZustandDicht { .. })).expect("eine Zustandsebene mit dichtem Block");
        let (_, anfang, jetzt) = &gew.paare_mit_anfang(&m)[i];
        assert_eq!(anfang.len(), 9, "sechs Matrizen der Zustandsschicht und drei des Blocks");
        let bewegt: Vec<bool> = anfang.iter().zip(jetzt.iter()).map(|(a, b)| a.as_slice() != *b).collect();
        // in_proj_qkv, in_proj_z, out_proj und Gate, Up, Down.
        for k in [0usize, 1, 4, 6, 7, 8] {
            assert!(bewegt[k], "Matrix {k} der Zustandsebene hat sich nicht bewegt ({bewegt:?})");
        }
    }

    /// ⛔️ **Der Kopf auf der Karte, aus vielen Faeden zugleich** (2026-12-24):
    /// dieselben Logits wie nacheinander. Bis dahin ueberschrieben sich
    /// gleichzeitige Aufrufe die Puffer auf der Karte (15 von 16 Positionen
    /// anders), und das Training im Bau mit Karte rechnete mit fremden
    /// Logits: Ein Schritt hob den Verlust, statt ihn zu senken.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[test]
    fn kopf_auf_der_karte_gleichzeitig_wie_nacheinander() {
        let Some(m) = hybrid() else { return };
        let l = m.num_layers;
        let folge: Vec<usize> = vec![9707, 374, 264, 1273, 315, 279, 1879, 13, 576, 3974, 13876, 38835, 34208, 916, 279, 15678];
        let ys = strom_vor(&m, &folge, l);
        let nacheinander: Vec<Vec<i32>> = ys.iter().map(|y| m.head_logits_mit_spur(y, LOGIT_FRAC as u8, None)).collect();
        for _ in 0..3 {
            let zugleich: Vec<Vec<i32>> =
                integer_llm_kernels::fadenpool::verteilen(ys.len(), integer_llm_kernels::linear::kerngrenze(), |p| m.head_logits_mit_spur(&ys[p], LOGIT_FRAC as u8, None));
            let anders = nacheinander.iter().zip(&zugleich).filter(|(a, b)| a != b).count();
            assert_eq!(anders, 0, "{anders} von {} Positionen anders als nacheinander", ys.len());
        }
    }

    /// ⚑ **Die Gruppe rechnet wie Folge fuer Folge** (2026-12-24): drei Folgen
    /// des kleinen Hybriden, einmal je Folge gesammelt, einmal als Gruppe; nach
    /// dem Anwenden derselbe Abdruck (ohne Saettigung, wie hier).
    #[test]
    fn gruppe_wie_je_folge() {
        use integer_llm_runtime::shardtraining::zeilenbreiten_dicht;
        let Some(m) = hybrid() else { return };
        let l = m.num_layers;
        let von = l - 4;
        let folgen: Vec<Vec<usize>> = vec![
            vec![9707, 374, 264, 1273, 315, 279, 1879, 13, 576, 3974],
            vec![13876, 38835, 34208, 916, 279, 15678, 5562, 13],
            vec![576, 3974, 9707, 374, 264, 1273, 13876, 38835, 34208, 916, 279],
        ];
        let stroeme: Vec<Vec<Vec<i16>>> = folgen.iter().map(|f| strom_vor(&m, f, von)).collect();
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let is = match &m.layers[l - 1].ffn {
            Feedforward::Dense(d) => d.gate_proj.shape[0],
            Feedforward::Moe(_) => unreachable!("dicht"),
        };
        let lauf = |gruppe: bool| -> String {
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("traegt");
            let mut sm = Sammlung::normiert();
            sm.zeilenbreiten_setzen(zeilenbreiten_dicht(&m, is));
            let mut ms_alle = Vec::new();
            let mut g_alle = Vec::new();
            for (f, strom) in folgen.iter().zip(&stroeme) {
                let ms = vorwaerts(&m, &mut gew, &v, strom).expect("vorwaerts");
                let (_, g) = kopf_je_position(&m, &ms.ausgang, f, 0, &vec![1; f.len()]);
                if gruppe {
                    ms_alle.push(ms);
                    g_alle.push(g);
                } else {
                    rueckwaerts_mit(&m, &mut gew, &v, &ms, &g, &mut Fortschreibung::Sammeln(&mut sm)).expect("rueckwaerts");
                    sm.folge_fertig();
                }
            }
            if gruppe {
                let refs: Vec<&Shardmitschnitt> = ms_alle.iter().collect();
                rueckwaerts_gruppe(&m, &mut gew, &v, &refs, &g_alle, &mut Fortschreibung::Sammeln(&mut sm)).expect("Gruppe");
                for _ in &folgen {
                    sm.folge_fertig();
                }
            }
            sammlung_anwenden(&sm, &mut gew, &v).abdruck
        };
        assert_eq!(lauf(false), lauf(true), "Gruppe und Folge fuer Folge verschieden");
    }

    /// ⚑ **Ohne Master fuer die nicht gewaehlten Matrizen dieselben Zahlen**
    /// (R10 a, 2026-12-25): am kleinen Hybriden die obersten vier Ebenen
    /// (Zustandsebenen mit dichtem Block und eine mit Achtsamkeit), je
    /// Auswahl ein Schritt aus zwei Folgen; Abdruck, Δ-Abdruck, bewegte und
    /// gesamte Gewichte und die geschriebene Standdatei wie mit allen Mastern,
    /// mit Stufe 2 (Anfang aus dem Original) auch der Zug zum Anfang, die
    /// Deltas und der Abdruck danach.
    #[test]
    fn feste_matrizen_wie_master() {
        use integer_llm_runtime::shardtraining::zeilenbreiten_dicht;
        let Some(m) = hybrid() else { return };
        let l = m.num_layers;
        let von = l - 4;
        let folgen: Vec<Vec<usize>> = vec![vec![9707, 374, 264, 1273, 315, 279, 1879, 13, 576, 3974], vec![13876, 38835, 34208, 916, 279, 15678, 5562, 13]];
        let stroeme: Vec<Vec<Vec<i16>>> = folgen.iter().map(|f| strom_vor(&m, f, von)).collect();
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let is = match &m.layers[l - 1].ffn {
            Feedforward::Dense(d) => d.gate_proj.shape[0],
            Feedforward::Moe(_) => unreachable!("dicht"),
        };
        let lauf = |auswahl: Auswahl, fest: bool, gruppe: bool| -> (String, String, usize, usize, Vec<u8>, (u64, String, usize)) {
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("traegt");
            let abdruck_vorher = gew.abdruck();
            if fest {
                let (n, _) = gew.nur_matrizen_setzen(&m, auswahl);
                assert!(n > 0 || auswahl == Auswahl::Alles, "{auswahl:?}: keine Matrix ohne Master");
                // Stufe 2 dazu: der Anfang aus dem Original.
                let (a, _) = gew.anfang_aus_modell(&m);
                assert!(a > 0, "{auswahl:?}: kein Anfang aus dem Original");
                assert_eq!(gew.abdruck(), abdruck_vorher, "{auswahl:?}: Abdruck vor dem Schritt anders");
            }
            let mut sm = Sammlung::normiert();
            sm.auswahl_setzen(auswahl);
            sm.zeilenbreiten_setzen(zeilenbreiten_dicht(&m, is));
            let mut ms_alle = Vec::new();
            let mut g_alle = Vec::new();
            for (f, strom) in folgen.iter().zip(&stroeme) {
                let ms = vorwaerts(&m, &mut gew, &v, strom).expect("vorwaerts");
                let (_, g) = kopf_je_position(&m, &ms.ausgang, f, 0, &vec![1; f.len()]);
                if gruppe {
                    ms_alle.push(ms);
                    g_alle.push(g);
                } else {
                    rueckwaerts_mit(&m, &mut gew, &v, &ms, &g, &mut Fortschreibung::Sammeln(&mut sm)).expect("rueckwaerts");
                    sm.folge_fertig();
                }
            }
            if gruppe {
                let refs: Vec<&Shardmitschnitt> = ms_alle.iter().collect();
                rueckwaerts_gruppe(&m, &mut gew, &v, &refs, &g_alle, &mut Fortschreibung::Sammeln(&mut sm)).expect("Gruppe");
                for _ in &folgen {
                    sm.folge_fertig();
                }
            }
            let erg = sammlung_anwenden(&sm, &mut gew, &v);
            let pfad = std::env::temp_dir().join(format!("myl-feste-{}-{fest}-{gruppe}.stand", std::process::id()));
            stand_schreiben(&gew, &pfad).expect("Stand schreiben");
            let stand = std::fs::read(&pfad).expect("Stand lesen");
            let _ = std::fs::remove_file(&pfad);
            // Der Anfang auch beim Ziehen zum Anfang und in den Deltas.
            let bewegte = gew.bewegte_gewichte();
            let gezogen = integer_llm_runtime::shardtraining::zum_anfang_ziehen(&mut gew, 1);
            let nach_zug = (gezogen, gew.abdruck(), bewegte + gew.deltas().iter().flatten().filter(|d| **d != 0).count());
            (erg.abdruck, erg.delta_commitment, erg.bewegte_gewichte, erg.gewichte_gesamt, stand, nach_zug)
        };
        for (auswahl, gruppe) in [(Auswahl::NurMlp, false), (Auswahl::NurAbwaerts, true), (Auswahl::NurMischer, true), (Auswahl::Alles, true)] {
            let mit = lauf(auswahl, false, gruppe);
            let ohne = lauf(auswahl, true, gruppe);
            assert!(mit.2 > 0, "{auswahl:?}: nichts bewegt");
            assert_eq!(mit.0, ohne.0, "{auswahl:?}: Abdruck");
            assert_eq!(mit.1, ohne.1, "{auswahl:?}: Δ-Abdruck");
            assert_eq!((mit.2, mit.3), (ohne.2, ohne.3), "{auswahl:?}: bewegte und gesamte Gewichte");
            assert!(mit.4 == ohne.4, "{auswahl:?}: Standdatei anders");
            assert!(mit.5.0 > 0, "{auswahl:?}: der Zug zum Anfang bewegte nichts");
            assert_eq!(mit.5, ohne.5, "{auswahl:?}: Zug zum Anfang, Abdruck danach, bewegte Gewichte und Deltas");
        }
    }

    /// ⚑ **Auch die dichte Ebene rechnet auf der Karte wie auf der CPU**
    /// (2026-12-24, nur im Bau mit Karte): am kleinsten Modell die obersten
    /// vier Ebenen, Block vorwaerts gebuendelt und rueckwaerts auf der Karte.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[test]
    fn dicht_karte_wie_cpu() {
        use integer_llm_runtime::shardtraining::karte_rueckwaerts_setzen;
        let a = Path::new(env!("CARGO_MANIFEST_DIR")).join("../artifacts/sparrow-0.6b-int8");
        if !a.is_dir() {
            return;
        }
        let m = load_model(&a).expect("Anker laedt");
        let l = m.num_layers;
        let von = l - 4;
        let folge: Vec<usize> = vec![9707, 374, 264, 1273, 315, 279, 1879, 13, 576, 3974, 13876, 38835, 34208, 916, 279, 15678, 5562, 13];
        let strom = strom_vor(&m, &folge, von);
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let lauf = |mit_karte: bool| {
            karte_rueckwaerts_setzen(mit_karte);
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("dicht");
            let ms = vorwaerts(&m, &mut gew, &v, &strom).expect("vorwaerts");
            let (_, g) = kopf_je_position(&m, &ms.ausgang, &folge, 0, &vec![1; folge.len()]);
            let erg = rueckwaerts_mit(&m, &mut gew, &v, &ms, &g, &mut Fortschreibung::Sofort).expect("rueckwaerts");
            (ms.ausgang, erg.abdruck, erg.eingang)
        };
        let cpu = lauf(false);
        let mit_karte = lauf(true);
        karte_rueckwaerts_setzen(false);
        assert!(cpu == mit_karte, "Karte und CPU verschieden");
    }

    /// ⚑ **Karte und CPU rechnen denselben Schritt** (2026-12-24, nur im Bau
    /// mit Karte): Rueckweg einer Folge ueber die obersten vier Ebenen des
    /// kleinen Hybriden, einmal mit Karte, einmal ohne; Abdruck nach dem
    /// Schritt und Gradient am Eingang gleich.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[test]
    fn zustand_dicht_karte_wie_cpu() {
        use integer_llm_runtime::shardtraining::karte_rueckwaerts_setzen;
        let Some(m) = hybrid() else { return };
        let l = m.num_layers;
        let von = l - 4;
        let folge: Vec<usize> = vec![9707, 374, 264, 1273, 315, 279, 1879, 13, 576, 3974, 13876, 38835, 34208, 916, 279, 15678, 5562, 13];
        let strom = strom_vor(&m, &folge, von);
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let lauf = |mit_karte: bool| {
            karte_rueckwaerts_setzen(mit_karte);
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("traegt Zustandsebenen mit dichtem Block");
            let ms = vorwaerts(&m, &mut gew, &v, &strom).expect("vorwaerts");
            let (_, g) = kopf_je_position(&m, &ms.ausgang, &folge, 0, &vec![1; folge.len()]);
            let erg = rueckwaerts_mit(&m, &mut gew, &v, &ms, &g, &mut Fortschreibung::Sofort).expect("rueckwaerts");
            (erg.abdruck, erg.eingang)
        };
        let cpu = lauf(false);
        let mit_karte = lauf(true);
        karte_rueckwaerts_setzen(false);
        assert!(cpu == mit_karte, "Karte und CPU verschieden");
    }
}
