//! Sonde: die Vorbereitung auf der CPU, eine Matrix mal vielen Eingaben,
//! int8 gegen vier Bit, einkernig und verteilt.
//!
//! # ⚑ Die Frage (2026-12-25)
//!
//! Die Vorbereitung eines 8B auf der CPU allein schafft rund 0,35 Billionen
//! Multiplikationen je Sekunde, und eine breitere Kachel (die Matrizen
//! seltener aus dem Hauptspeicher) macht sie nicht schneller. Dann begrenzt
//! das Rechnen. Diese Sonde trennt die Matrix vom Rest des Modells: **Wie
//! viele Multiplikationen schafft der gebuendelte Weg
//! ([`linear_matrix_stapel`]) auf einem Kern und auf allen?**
//!
//! Die Gewichte liegen auf einem Vierbitgitter, also rechnen int8 und das
//! gepackte vier Bit dieselbe Zahl; das prueft die Sonde mit.
//!
//! Aufruf: `stapelprobe [zeilen] [spalten] [eingaben] [kerne,kerne,...]`
//! (Vorgabe 4096 4096 256 1,0; 0 heisst alle Kerne).
//!
//! Gleitkomma nur in der Anzeige der Zeiten (Messpfad, nicht Rechenpfad).

use integer_llm_kernels::linear::{kerngrenze_setzen, linear_matrix_stapel, Gewichtsmatrix};
use integer_llm_kernels::vierbit::{packen, Vierbitmatrix};
use std::time::Instant;

fn zufall(n: usize, saat: u64) -> Vec<u64> {
    let mut s = saat.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let zahl = |i: usize, v: usize| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(v);
    let (zeilen, spalten, eingaben) = (zahl(1, 4096), zahl(2, 4096), zahl(3, 256));
    let kerne: Vec<usize> = args
        .get(4)
        .map(|s| s.split(',').filter_map(|k| k.parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 0]);
    // Gewichte a * q + b mit q in 0..15 je Gruppe: packbar und int8 zugleich.
    let r = zufall(zeilen * spalten, 1);
    let w: Vec<i8> = r.iter().enumerate().map(|(i, v)| ((v & 15) as i32 * (1 + (i / 128 % 7) as i32) - 40) as i8).collect();
    let p = packen(&w, spalten).expect("vierbittig");
    let v = Vierbitmatrix::neu(&p.codes, &p.gitter, zeilen, spalten).expect("Form");
    let xs: Vec<Vec<i16>> = (0..eingaben).map(|k| zufall(spalten, 100 + k as u64).iter().map(|&x| x as i16 >> 2).collect()).collect();
    let xr: Vec<&[i16]> = xs.iter().map(|x| x.as_slice()).collect();
    let shifts = vec![6u8; zeilen];
    let macs = (zeilen * spalten * eingaben) as f64;
    println!("[stapelprobe] {zeilen} x {spalten}, {eingaben} Eingaben, {:.2} G Multiplikationen je Lauf", macs / 1e9);
    let mut bezug: Option<Vec<Vec<i16>>> = None;
    for &k in &kerne {
        kerngrenze_setzen(k);
        for (art, m) in [("int8", Gewichtsmatrix::Int8(&w)), ("vier Bit", Gewichtsmatrix::Vierbit(v))] {
            let _ = linear_matrix_stapel(&xr, m, spalten, &shifts, 4, 4);
            let t0 = Instant::now();
            let mut y = Vec::new();
            for _ in 0..3 {
                y = linear_matrix_stapel(&xr, m, spalten, &shifts, 4, 4);
            }
            let s = t0.elapsed().as_secs_f64() / 3.0;
            match &bezug {
                None => bezug = Some(y),
                Some(b) => assert!(*b == y, "{art}: andere Zahlen als int8"),
            }
            println!(
                "[stapelprobe] {} Kerne, {art}: {:.1} ms, {:.0} G Multiplikationen je Sekunde",
                if k == 0 { "alle".to_string() } else { k.to_string() },
                s * 1e3,
                macs / s / 1e9
            );
        }
    }
    println!("Fertig");
}
