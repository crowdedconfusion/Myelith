//! **Der Rueckweg der Mischerhaelfte am echten Modell** (Bauart mit vier
//! Stroemen): sagt der Gradient nach dem Eingang einer Ebene die Aenderung
//! voraus, die ueber Torblock und Mischer laeuft?
//!
//! Aufruf:
//!
//! ```text
//! vierstrom_rueckprobe <artefakt> <folgendatei> [--ebene E] [--zeile N] [--token T] [--klein K]
//! ```
//!
//! `--klein K` verkleinert `r` um `2^K`: Im Training sind die Gradienten klein,
//! und ein zu grob ausgegebener Eingangsgradient rundet erst dort weg (so fiel
//! am 2026-12-18 der Eingangsgradient des Zustandsmischers auf 14 Bit auf).
//!
//! Verlust `L = sum_p sum_c r_pc * x_mitte_pc` mit festem Zufall `r` (reell
//! bis +-0,25), also die Mischerhaelfte allein (Torblock vor dem Mischer,
//! Mischer, Einspeisen) ohne das Gemisch, dessen Expertenwahl bei jeder
//! Stoerung kippt. Gemessen wird mittig, `(L(+d) - L(-d)) / 2`, an einer
//! Position in der Mitte der Folge, und der Anteil ueber die Identitaet des
//! Einspeisens (`rest`, linear) wird abgezogen. Zwei Messungen:
//!
//! 1. **Zufaellige Richtungen senkrecht zu `rest`** (40, Stoerung 1024 Stufen):
//!    Steigung und Zusammenhang der Regression gemessen gegen vorhergesagt.
//! 2. **Gegen den Gradienten** wie `zustandsrueckprobe`: hoechstens ein Achtel
//!    der Eintraege, ohne das oberste Prozent der Betraege, Schritte 1 bis 32;
//!    gemeldet `gemessen / vorhergesagt`.
//!
//! ⚑ Fuer den Zustandsmischer, den die Proben am Zufallsmodell nicht pruefen
//! koennen (dort springt sein ganzzahliger Vorwaertsweg). Gleitkomma nur in
//! der Auswertung dieses Werkzeugs.

use integer_llm_runtime::loader::load_model;
use integer_llm_runtime::shardtraining::{vierstrom_abgriffe_ab, Mischerhaelftenprobe, VIERSTROM_G_FRAC};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Aufruf: vierstrom_rueckprobe <artefakt> <folgendatei> [--ebene E] [--zeile N] [--token T] [--klein K]");
        std::process::exit(2);
    }
    let wert = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|w| w.parse::<usize>().ok());
    let artefakt = Path::new(&args[1]);
    let m = load_model(artefakt).expect("Artefakt laden");
    let l = m.num_layers;
    let e = wert("--ebene").unwrap_or(l - 2);
    let zeile = wert("--zeile").unwrap_or(0);
    let hoechstens = wert("--token").unwrap_or(96);
    let text = std::fs::read_to_string(&args[2]).expect("Folgendatei");
    let z = text.lines().filter(|z| !z.trim().is_empty()).nth(zeile).expect("so viele Zeilen gibt es nicht");
    let mut folge: Vec<usize> = if z.split_whitespace().all(|t| t.parse::<usize>().is_ok()) {
        z.split_whitespace().map(|t| t.parse().expect("ID")).collect()
    } else {
        integer_llm_runtime::tokenizer::Tokenizer::from_file(artefakt.join("tokenizer.json").to_str().expect("Pfad"))
            .expect("Wortschatz")
            .encode(z)
    };
    folge.truncate(hoechstens + 1);
    let art = if m.layers[e].ist_rekurrent() { "Zustand" } else { "Aufmerksamkeit" };
    eprintln!("[vierstrom_rueckprobe] Ebene {e} von {l} ({art}), {} Token", folge.len());
    let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &[folge.clone()], e);
    let x = &eingaenge[0];
    let probe = Mischerhaelftenprobe::neu(&m, e).expect("Ebene");
    let (fx, fm) = probe.skalen(&m);
    let g_skala = f64::from(1u32 << VIERSTROM_G_FRAC);
    let mut zustand = 0x2545_f491_4f6c_dd1du64 ^ e as u64;
    let mut zufall = || {
        zustand = zustand.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        zustand >> 33
    };
    let klein = wert("--klein").unwrap_or(0) as u8;
    let halb = 1i64 << (VIERSTROM_G_FRAC - 2 - klein);
    let r: Vec<Vec<i32>> = (0..x.len()).map(|_| (0..fm.len()).map(|_| ((zufall() as i64 % (2 * halb)) - halb) as i32).collect()).collect();
    let verlust = |xs: &[Vec<i16>]| -> f64 {
        let mitten = probe.mitten(&m, xs).expect("vorwaerts");
        mitten
            .iter()
            .zip(&r)
            .map(|(mz, rz)| mz.iter().zip(rz).zip(&fm).map(|((&w, &g), &f)| f64::from(g) / g_skala * f64::from(w) / f64::from(1u32 << f)).sum::<f64>())
            .sum()
    };
    let [dx, rest] = probe.gradient(&m, x, &r).expect("rueckwaerts");
    let p0 = x.len() / 2;
    let w_rest: Vec<f64> = rest[p0].iter().zip(&fx).map(|(&g, &f)| f64::from(g) / g_skala / f64::from(1u32 << f)).collect();
    let w_misch: Vec<f64> = dx[p0].iter().zip(&rest[p0]).zip(&fx).map(|((&a, &b), &f)| f64::from(a - b) / g_skala / f64::from(1u32 << f)).collect();
    let mittig = |d: &[i32]| -> f64 {
        let seite = |vz: i32| {
            let mut xs = x.clone();
            for (w, dc) in xs[p0].iter_mut().zip(d) {
                *w = (i32::from(*w) + vz * dc).clamp(-32768, 32767) as i16;
            }
            verlust(&xs)
        };
        (seite(1) - seite(-1)) / 2.0
    };
    let skalar = |d: &[i32], w: &[f64]| -> f64 { d.iter().zip(w).map(|(&a, b)| f64::from(a) * b).sum() };

    // 1. Zufaellige Richtungen senkrecht zu rest.
    let ww: f64 = w_rest.iter().map(|v| v * v).sum();
    let (mut vorher, mut gemessen) = (Vec::new(), Vec::new());
    for _ in 0..40 {
        let roh: Vec<f64> = (0..fx.len()).map(|_| if zufall() & 1 == 1 { 1024.0 } else { -1024.0 }).collect();
        let anteil: f64 = roh.iter().zip(&w_rest).map(|(a, b)| a * b).sum::<f64>() / ww;
        let d: Vec<i32> = roh.iter().zip(&w_rest).map(|(a, b)| (a - anteil * b).round() as i32).collect();
        gemessen.push(mittig(&d) - skalar(&d, &w_rest));
        vorher.push(skalar(&d, &w_misch));
    }
    let k = vorher.len() as f64;
    let (mx, my) = (vorher.iter().sum::<f64>() / k, gemessen.iter().sum::<f64>() / k);
    let sxy: f64 = vorher.iter().zip(&gemessen).map(|(a, b)| (a - mx) * (b - my)).sum();
    let sxx: f64 = vorher.iter().map(|a| (a - mx) * (a - mx)).sum();
    let syy: f64 = gemessen.iter().map(|b| (b - my) * (b - my)).sum();
    println!("ZUFAELLIG Ebene {e} ({art}): Steigung {:.3}, Zusammenhang {:.3}", sxy / sxx, sxy / (sxx * syy).sqrt());

    // 2. Gegen den Gradienten (Mischerweg), ein Achtel, ohne das oberste Prozent.
    let mut ord: Vec<usize> = (0..w_misch.len()).collect();
    ord.sort_by(|&a, &b| w_misch[b].abs().total_cmp(&w_misch[a].abs()));
    let oben = w_misch.len() / 100;
    let wahl = &ord[oben..oben + w_misch.len() / 8];
    for schritt in [1i32, 2, 4, 8, 16, 32] {
        let mut d = vec![0i32; w_misch.len()];
        for &c in wahl {
            d[c] = if w_misch[c] > 0.0 { -schritt } else { schritt };
        }
        let gem = mittig(&d) - skalar(&d, &w_rest);
        let vor = skalar(&d, &w_misch);
        println!("GEGEN Ebene {e} ({art}) Schritt {schritt}: gemessen/vorhergesagt {:.3} ({gem:.3e} / {vor:.3e})", gem / vor);
    }
}
