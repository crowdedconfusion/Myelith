//! Training eines Modells der Bauart mit vier Stroemen, Stufe V1a: Das
//! Gemisch der letzten Ebene (Router, gewaehlte Experten, geteilter Experte)
//! lernt, alles davor rechnet die Inferenz.
//!
//! Aufruf:
//!
//! ```text
//! vierstrom_training <artefakt> <folgendatei> --haltedatei <datei> [--schritte N]
//!     [--rauschen S] [--stand-schreiben P] [--stand-lesen P] [--abgleich K]
//!     [--zeilenweise] [--nenner B] [--je-durchgang N] [--mischer] [--ebenen N]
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
//! Die Form der Gewichte folgt dem Artefakt: Vierbitexperten lernen in vier
//! Bit, alles andere in int8 (`Formregel`).

use integer_llm_runtime::loader::load_model;
use integer_llm_runtime::shardtraining::{
    sammlung_anwenden, stand_lesen, stand_schreiben, vierstrom_abgriffe_ab, vierstrom_ebenen_lernen, vierstrom_letzte_ebene_lernen, vierstrom_letztes_gemisch_lernen, vierstrom_mitten, Fortschreibung, Sammlung,
    Shardgewichte, Shardvorgaben,
};
use std::path::Path;

const LOGIT_FRAC: u32 = 16;
const HOECHSTENS: usize = 2048;

/// Eine Folge je Zeile: Token-IDs durch Leerzeichen, oder Text (wie
/// `buchkorpus.py` ihn schreibt), dann mit dem Tokenizer des Artefakts
/// zerlegt. Erkannt wird wie in `trainingsguete` an den ersten Zeilen.
///
/// ⛔️ **Mit dem Wortschatz des Artefakts und keinem anderen**: Ein fremder
/// ergaebe Nummern, die das Modell nie gesehen hat.
fn folgen_lesen(pfad: &str, artefakt: &Path) -> Vec<Vec<usize>> {
    let text = std::fs::read_to_string(pfad).unwrap_or_else(|e| panic!("{pfad}: {e}"));
    let zeilen: Vec<&str> = text.lines().filter(|z| !z.trim().is_empty()).collect();
    let token_ids = zeilen.iter().take(4).all(|z| z.split_whitespace().all(|t| t.parse::<usize>().is_ok()));
    let wortschatz = (!token_ids).then(|| {
        integer_llm_runtime::tokenizer::Tokenizer::from_file(artefakt.join("tokenizer.json").to_str().expect("Pfad")).expect("Wortschatz des Artefakts")
    });
    let mut gekuerzt = 0usize;
    let folgen: Vec<Vec<usize>> = zeilen
        .iter()
        .map(|z| {
            let mut f: Vec<usize> = match &wortschatz {
                None => z
                    .split_whitespace()
                    .map(|t| t.parse().unwrap_or_else(|_| panic!("{pfad}: `{t}` ist keine Token-ID")))
                    .collect(),
                Some(w) => w.encode(z),
            };
            if f.len() > HOECHSTENS {
                gekuerzt += 1;
                f.truncate(HOECHSTENS);
            }
            f
        })
        .filter(|f| f.len() >= 2)
        .collect();
    let token: usize = folgen.iter().map(Vec::len).sum();
    eprintln!(
        "[vierstrom_training] {pfad}: {} Folgen, {token} Token, {}{}",
        folgen.len(),
        if token_ids { "Token-IDs" } else { "Text, mit dem Wortschatz des Artefakts zerlegt" },
        if gekuerzt > 0 { format!(", {gekuerzt} auf {HOECHSTENS} Token gekuerzt") } else { String::new() }
    );
    folgen
}

/// Mittlerer Verlust `-ln p(naechstes Token)` ueber alle Positionen, aus den
/// ganzzahligen Logits (nur zur Anzeige, nicht im Rechenweg).
fn mittlerer_verlust(logits: &[Vec<Vec<i32>>], folgen: &[Vec<usize>]) -> f64 {
    let (mut summe, mut anzahl) = (0.0f64, 0usize);
    let skala = f64::from(1u32 << LOGIT_FRAC);
    for (lf, folge) in logits.iter().zip(folgen) {
        for (pos, l) in lf.iter().enumerate() {
            let w: Vec<f64> = l.iter().map(|&v| f64::from(v) / skala).collect();
            let mx = w.iter().cloned().fold(f64::MIN, f64::max);
            let z: f64 = w.iter().map(|v| (v - mx).exp()).sum();
            summe += -(w[folge[pos + 1]] - mx - z.ln());
            anzahl += 1;
        }
    }
    summe / anzahl.max(1) as f64
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pfade: Vec<&String> = Vec::new();
    let (mut halte, mut schritte, mut rauschen, mut schreiben, mut lesen) = (None, 4u64, None::<i64>, None, None);
    let mut abgleich = 0usize;
    let mut zeilenweise = false;
    let mut je_durchgang = 0usize;
    let mut erster_schritt = 0u64;
    let mut mit_mischer = false;
    let mut ebenen = 1usize;
    let mut nenner_mischer: Option<i64> = None;
    let mut karte_rueckwaerts = false;
    let mut auswahl = integer_llm_runtime::shardtraining::Auswahl::Alles;
    let mut nenner = integer_llm_runtime::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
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
            "--ebenen" => {
                i += 1;
                ebenen = args.get(i).and_then(|s| s.parse().ok()).filter(|&n| n >= 1).expect("--ebenen braucht eine Zahl ab 1");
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
    integer_llm_runtime::shardtraining::karte_rueckwaerts_setzen(karte_rueckwaerts);
    let l = m.num_layers;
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
    let halte_messen = |gew: &mut Shardgewichte| -> f64 {
        let lg = lernen(gew, &v, &haltefolgen, &halte_eingaenge, &halte_mitten, &mut Fortschreibung::Messen).expect("Haltemenge");
        mittlerer_verlust(&lg, &haltefolgen)
    };
    // Ohne Schritte und ohne Rauschen (nur den Stand schreiben, etwa fuer den
    // Nachweis wertgleich) gibt es nichts zu messen.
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

    let mut abdruck = String::new();
    for s in erster_schritt..erster_schritt + schritte {
        let vs = Shardvorgaben { schritt: s, ..v };
        let mut sm = Sammlung::normiert();
        sm.auswahl_setzen(auswahl);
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
            (0..je_durchgang).map(|k| (s as usize * je_durchgang + k) % lern.len()).collect()
        } else {
            (0..lern.len()).collect()
        };
        let auswahl: Vec<Vec<usize>> = nummern.iter().map(|&j| lern[j].clone()).collect();
        let auswahl_mitten: Vec<Vec<Vec<i16>>> = nummern.iter().map(|&j| lern_mitten[j].clone()).collect();
        let auswahl_eingaenge: Vec<Vec<Vec<i16>>> = if mit_eingaengen { nummern.iter().map(|&j| lern_eingaenge[j].clone()).collect() } else { Vec::new() };
        let lg = lernen(&mut gew, &vs, &auswahl, &auswahl_eingaenge, &auswahl_mitten, &mut Fortschreibung::Sammeln(&mut sm)).expect("Durchgang");
        let erg = sammlung_anwenden(&sm, &mut gew, &vs);
        if let Some(ebene) = erg.aus_der_form {
            eprintln!("ABBRUCH  Ebene {ebene} hat die Uebertragungsform verlassen");
            std::process::exit(1);
        }
        abdruck = erg.abdruck.clone();
        eprintln!(
            "[vierstrom_training] Durchgang {} von {}: {} Gewichte bewegt, {} Experten beruehrt | Perplexitaet der Lernfolgen vor dem Schritt {:.4}",
            s + 1,
            erster_schritt + schritte,
            erg.bewegte_gewichte,
            gew.master.iter().filter_map(|e| e.beruehrte_experten()).sum::<usize>(),
            mittlerer_verlust(&lg, &auswahl).exp()
        );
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
