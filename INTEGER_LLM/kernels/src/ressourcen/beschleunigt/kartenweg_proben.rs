//! **Die Proben der Kerne des Kartenwegs** (12.99i, Stufe 2b, 2026-12-13).
//!
//! Je Kern Faelle aus Puffern, Zahlen und Gitter, dazu je Ausgabepuffer die
//! Erwartung der CPU aus genau der Funktion, die der Kern nachbildet. Jeder
//! Fall laeuft auf jeder echten Karte in der Selbstpruefung
//! ([`kernproben_pruefen`]) und im C++-Nachbau (`nachbau.rs`, Fallart 10).
//! Die nachgebildeten Karten rechnen diese Kerne nicht; sie pruefen die
//! Ablaeufe, nicht die Kerne.

use super::treiber::Allgemein;

/// Ein Fall: Puffer, dann ein oder mehrere Starts nacheinander auf ihnen,
/// und je Ausgabepuffer (Index) die erwarteten Bytes.
pub(super) struct Kernprobe {
    pub name: String,
    pub puffer: Vec<Vec<u8>>,
    pub schritte: Vec<Kernschritt>,
    pub erwartet: Vec<(usize, Vec<u8>)>,
    /// Adresseintraege: in Puffer `.0` ab Byte `.1` die Adresse von Puffer
    /// `.2` plus `.3` Byte (fuer Tabellen, die Adressen tragen).
    pub adressen: Vec<(usize, usize, usize, u64)>,
}

/// Ein Start: der Kern, die Puffer seiner Adressen (Indizes, in der
/// Reihenfolge der Signatur), seine int32-Zahlen, Gitter und Fadengruppe.
#[derive(Clone)]
pub(super) struct Kernschritt {
    pub kern: Allgemein,
    pub adressen: Vec<usize>,
    pub zahlen: Vec<i32>,
    pub gitter: (u32, u32),
    pub gruppe: (u32, u32),
    /// Gruppen in z (eins ausser bei den Huellen `<kern>_z`).
    pub z: u32,
}

impl Kernprobe {
    /// Ein Fall mit einem Start ueber alle Puffer der Reihe nach.
    fn eins(
        name: String,
        kern: Allgemein,
        puffer: Vec<Vec<u8>>,
        zahlen: Vec<i32>,
        gitter: (u32, u32),
        gruppe: (u32, u32),
        erwartet: Vec<(usize, Vec<u8>)>,
    ) -> Self {
        let adressen = (0..puffer.len()).collect();
        Kernprobe {
            name,
            puffer,
            schritte: vec![Kernschritt {
                kern,
                adressen,
                zahlen,
                gitter,
                gruppe,
                z: 1,
            }],
            erwartet,
            adressen: Vec::new(),
        }
    }
}

struct Zufall(u64);

impl Zufall {
    fn naechste(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn bereich(&mut self, unten: i64, oben: i64) -> i64 {
        unten + (self.naechste() % (oben - unten + 1) as u64) as i64
    }
}

fn b16(v: &[i16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn b32(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn b8(v: &[i8]) -> Vec<u8> {
    v.iter().map(|&x| x as u8).collect()
}

/// Eine Tafel mit Werten wie eine echte (positiv, fallend), Laenge `n`.
fn tafel(z: &mut Zufall, n: usize) -> Vec<i16> {
    (0..n)
        .map(|i| (32767 - (i as i64 * 30000 / n as i64) - z.bereich(0, 9)) as i16)
        .collect()
}

/// Werte mit Nullen und Extremwerten.
fn werte(z: &mut Zufall, n: usize, grenze: i64) -> Vec<i16> {
    (0..n)
        .map(|i| match i % 37 {
            0 => 0,
            1 => i16::MAX,
            2 => i16::MIN,
            _ => z.bereich(-grenze, grenze) as i16,
        })
        .collect()
}

/// **Alle Faelle**, in fester Reihenfolge.
pub(super) fn kernproben() -> Vec<Kernprobe> {
    let mut z = Zufall(0x2545_f491_4f6c_dd1d);
    let mut f = Vec::new();
    rmsnorm_proben(&mut z, &mut f);
    residual_proben(&mut z, &mut f);
    silu_proben(&mut z, &mut f);
    tor_proben(&mut z, &mut f);
    faltung_proben(&mut z, &mut f);
    zustand_vor_proben(&mut z, &mut f);
    umskalieren_proben(&mut z, &mut f);
    router_proben(&mut z, &mut f);
    mischen_proben(&mut z, &mut f);
    teilsummen_proben(&mut z, &mut f);
    rope_proben(&mut z, &mut f);
    kopieren_proben(&mut z, &mut f);
    aufmerksamkeit_proben(&mut z, &mut f);
    residual_norm_proben(&mut z, &mut f);
    zustand_spalten_proben(&mut z, &mut f);
    zustand_vorbereiten_proben(&mut z, &mut f);
    achtung_vorbereiten_proben(&mut z, &mut f);
    mischen_teil_proben(&mut z, &mut f);
    sammel_teilsummen_proben(&mut z, &mut f);
    sammel_spalten_proben(&mut z, &mut f);
    sammel_silu_proben(&mut z, &mut f);
    ngramm_proben(&mut z, &mut f);
    auswahl_stueck_proben(&mut z, &mut f);
    kopf12_proben(&mut z, &mut f);
    sammel_paar_proben(&mut z, &mut f);
    stapel_proben(&mut z, &mut f);
    z_proben(&mut f);
    folge_proben(&mut f);
    mma_proben(&mut z, &mut f);
    strom_proben(&mut z, &mut f);
    zustand_spalten_proben_art(&mut z, &mut f, true);
    rmsnorm_breit_proben(&mut z, &mut f);
    blockauswahl_proben(&mut z, &mut f);
    blockwahl_gross_proben(&mut z, &mut f);
    f
}

/// **Die Norm mit vielen Faeden** (der schnelle Weg `rmsnorm_schnell`, bis
/// acht Werte je Faden): vier Zeilen zu 2560 wie die Norm je Strom der Bauart
/// mit vier Stroemen, mit 512 und 1024 Faeden, Skalen je Kanal weit gestreut,
/// eine Zeile mit kleinen Werten (eps gibt den Ausschlag) und eine Nullzeile.
fn rmsnorm_breit_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::rmsnorm::rmsnorm_i16_mit_eps;
    let lut = tafel(z, 1024);
    let (lut_ein, lut_aus) = (14u8, 13u8);
    let (zeilen, n) = (4usize, 2560usize);
    let inv_n = crate::rmsnorm::inv_n_q20(n);
    // `spitze`: je Zeile eine einzige groesste Skala (14 ueber 8 bis 12), nie
    // im ersten Warp (die Faeden 511, 211, 935 und 635), damit die Reduktion
    // ueber die Warps das Groesste finden muss.
    for (faeden, skalen, eps, spitze) in [
        (512u32, (8i64, 14i64), 1_099_511i64, false),
        (1024, (8, 14), 1_099_511, false),
        (1024, (0, 30), 1_099_511, false),
        (1024, (8, 14), 0, false),
        (1024, (8, 12), 1_099_511, true),
        // Skalen ueber RMS_R0 (40): der Weg darunter.
        (1024, (36, 46), 1_099_511, false),
    ] {
        let mut x = werte(z, zeilen * n, 30000);
        for v in &mut x[n..2 * n] {
            *v %= 7;
        }
        for v in &mut x[3 * n..4 * n] {
            *v = 0;
        }
        let mut xs: Vec<i32> = (0..zeilen * n)
            .map(|_| z.bereich(skalen.0, skalen.1) as i32)
            .collect();
        if spitze {
            for r in 0..zeilen {
                xs[r * n + n - 1 - 300 * r] = 14;
            }
        }
        let gamma: Vec<i8> = (0..zeilen * n).map(|_| z.naechste() as i8).collect();
        let gs: Vec<u8> = (0..zeilen * n).map(|_| z.bereich(0, 7) as u8).collect();
        let aus_frac = 12u8;
        let mut aus = vec![0i16; zeilen * n];
        for r in 0..zeilen {
            let b = r * n..(r + 1) * n;
            let sr: Vec<u8> = xs[b.clone()].iter().map(|&v| v as u8).collect();
            let y = rmsnorm_i16_mit_eps(
                &x[b.clone()],
                &sr,
                &gamma[b.clone()],
                &gs[b.clone()],
                &lut,
                lut_ein,
                lut_aus,
                inv_n,
                aus_frac,
                eps,
            );
            aus[b].copy_from_slice(&y);
        }
        f.push(Kernprobe::eins(
            format!(
                "RMSNorm je Strom, {faeden} Faeden, Skalen {}..{}, eps {eps}{}",
                skalen.0,
                skalen.1,
                if spitze { ", eine groesste Skala" } else { "" }
            ),
            Allgemein::Rmsnorm,
            vec![
                b16(&x),
                b32(&xs),
                b8(&gamma),
                gs,
                b16(&lut),
                vec![0u8; zeilen * n * 2],
            ],
            vec![
                n as i32,
                n as i32,
                n as i32,
                1,
                n as i32,
                n as i32,
                lut.len() as i32,
                i32::from(lut_ein),
                i32::from(lut_aus),
                inv_n as i32,
                eps as i32,
                i32::from(aus_frac),
            ],
            (zeilen as u32, 1),
            (faeden, 1),
            vec![(5, b16(&aus))],
        ));
    }
}

/// Ein Paar aus gate und up im Sammelkern (Merkbits 0x400 und 0x800): vier
/// Bit, beide auf derselben Eingabe, Abstaende mit Rechts- und Linksschieben,
/// dazu `silu_produkt`; Erwartung ueber `vierbit::zeile_skalar`, das
/// Umskalieren der CPU und `mlp::silu_element`. 45 Zeilen fuellen die letzte
/// Gruppe nicht.
fn sammel_paar_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use super::Sammelauftrag;
    use crate::fixed_point::{clamp_i16_from_i64, rshift_round_i64};
    let (zeilen, spalten) = (45usize, 256usize);
    let matrix = |z: &mut Zufall| {
        let mut w: Vec<i8> = Vec::with_capacity(zeilen * spalten);
        for _ in 0..zeilen * spalten / crate::vierbit::GRUPPE {
            let schritt = z.bereich(1, 7);
            let versatz = z.bereich(-120, 127 - 15 * schritt);
            w.extend(
                (0..crate::vierbit::GRUPPE).map(|_| (versatz + schritt * z.bereich(0, 15)) as i8),
            );
        }
        crate::vierbit::packen(&w, spalten).expect("packen")
    };
    let (gate, up) = (matrix(z), matrix(z));
    let mut x = werte(z, spalten, 32767);
    x[0] = i16::MIN;
    x[1] = i16::MAX;
    let abst =
        |z: &mut Zufall| -> Vec<i8> { (0..zeilen).map(|_| z.bereich(-3, 20) as i8).collect() };
    let (ag, au) = (abst(z), abst(z));
    let lut = tafel(z, 4096);
    let (silu_ein, versatz, silu_aus) = (8u8, 2048i16, 12u8);
    let (g_out, u_out, d_in) = (10u8, 11u8, 9u8);
    let umsk = |w: i64, a: i8| -> i16 {
        let v = if a < 0 {
            ((w as u64) << (-(a as i32))) as i64
        } else {
            rshift_round_i64(w, a as u8)
        };
        clamp_i16_from_i64(v)
    };
    let g4 = spalten / crate::vierbit::GRUPPE * crate::vierbit::GITTER_JE_GRUPPE;
    let zeile = |m: &crate::vierbit::Gepackt, r: usize| {
        crate::vierbit::zeile_skalar(
            &m.codes[r * spalten / 2..(r + 1) * spalten / 2],
            &m.gitter[r * g4..(r + 1) * g4],
            &x,
        )
    };
    let soll: Vec<i16> = (0..zeilen)
        .map(|r| {
            let g = umsk(zeile(&gate, r), ag[r]);
            let u = umsk(zeile(&up, r), au[r]);
            crate::mlp::silu_element(g, u, &lut, g_out, u_out, d_in, silu_ein, versatz, silu_aus)
        })
        .collect();
    let gesamt = super::Wegkarte::bloecke(zeilen, 2 | 0x400, spalten);
    let eintrag = |art: i32, block0: usize| Sammelauftrag {
        w: 0,
        hilf: 0,
        x: 0,
        abstaende: 0,
        aus: 0,
        zeilen: zeilen as i32,
        spalten: spalten as i32,
        art,
        block0: block0 as i32,
    };
    let tabelle = [eintrag(2 | 0x400, 0), eintrag(2 | 0x800, gesamt)];
    let bb = Sammelauftrag::BYTES;
    let mut roh = vec![0u8; 2 * bb];
    for (a, ziel) in tabelle
        .iter()
        .zip(roh.as_chunks_mut::<{ Sammelauftrag::BYTES }>().0)
    {
        a.schreiben(ziel);
    }
    // Die Werte der SiLU: Adresse der Tafel (eingetragen), dann sieben int32.
    let mut werte_silu = vec![0u8; 8];
    werte_silu.extend(b32(&[
        lut.len() as i32,
        i32::from(silu_ein),
        i32::from(versatz),
        i32::from(silu_aus),
        i32::from(g_out),
        i32::from(u_out),
        i32::from(d_in),
    ]));
    f.push(Kernprobe {
        name: "Sammelkern mit Paar aus gate und up".into(),
        puffer: vec![
            roh,
            gate.codes.clone(),
            gate.gitter.clone(),
            up.codes.clone(),
            up.gitter.clone(),
            b16(&x),
            b8(&ag),
            b8(&au),
            vec![0u8; zeilen * 2],
            werte_silu,
            b16(&lut),
        ],
        schritte: vec![Kernschritt {
            kern: Allgemein::Sammel,
            adressen: vec![0],
            zahlen: vec![2, gesamt as i32],
            gitter: (gesamt as u32, 1),
            gruppe: (32, super::treiber::SAMMEL_Y),
            z: 1,
        }],
        erwartet: vec![(8, b16(&soll))],
        adressen: vec![
            (0, 0, 1, 0),
            (0, 8, 2, 0),
            (0, 16, 5, 0),
            (0, 24, 6, 0),
            (0, 32, 8, 0),
            (0, bb, 3, 0),
            (0, bb + 8, 4, 0),
            (0, bb + 16, 5, 0),
            (0, bb + 24, 7, 0),
            (0, bb + 32, 9, 0),
            (9, 0, 10, 0),
        ],
    });
}

/// Der Kopf in 12 Bit: Werte +-m * 2^e mit allen Exponenten und den Grenzen
/// (+-32640, +-16384, +-255, +-1, 0), Eingaben mit den Grenzen von int16,
/// Abstaende mit Rechts- und Linksschieben, Kappen beidseitig; Zeilen, die
/// keine volle Fadengruppe fuellen. Erwartung wie `nachbaukarte::kopf_zeile`
/// ueber die ungepackten Werte.
fn kopf12_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    for (zeilen, spalten, zusatz) in [(77usize, 256usize, -12i32), (13, 2048, 0), (9, 40, 9)] {
        let mut w: Vec<i16> = (0..zeilen * spalten)
            .map(|_| {
                let m = z.bereich(0, 255) as i32;
                let e = z.bereich(0, 7) as u32;
                let v = (m << e) as i16;
                if z.bereich(0, 1) == 1 {
                    -v
                } else {
                    v
                }
            })
            .collect();
        for (k, g) in [32640i16, -32640, 16384, -16384, 255, -255, 1, -1, 0]
            .into_iter()
            .enumerate()
        {
            w[k] = g;
        }
        // Zeile 1 ganz gross, damit die Summe kappt.
        for k in 0..spalten {
            w[spalten + k] = if k % 2 == 0 { 32640 } else { -32640 };
        }
        let mut x = werte(z, spalten, 32767);
        x[0] = i16::MIN;
        x[1] = i16::MAX;
        let abst: Vec<u8> = (0..zeilen)
            .map(|r| if r == 1 { 0 } else { (r % 41) as u8 })
            .collect();
        let (m, se) = super::kopf12_packen(&w, spalten).expect("darstellbar");
        let erwartet: Vec<i32> = (0..zeilen)
            .map(|r| {
                super::nachbaukarte::kopf_zeile(
                    &w[r * spalten..(r + 1) * spalten],
                    &x,
                    abst[r],
                    zusatz,
                )
            })
            .collect();
        f.push(Kernprobe::eins(
            format!("Kopf12 {zeilen} x {spalten}, Zusatz {zusatz}"),
            Allgemein::Kopf12,
            vec![m, se, b16(&x), abst, vec![0u8; zeilen * 4]],
            vec![zeilen as i32, spalten as i32, zusatz],
            (zeilen.div_ceil(8) as u32, 1),
            (32, 8),
            vec![(4, b32(&erwartet))],
        ));
    }
    // Nicht darstellbar: zu viele signifikante Bits, -32768, Spalten nicht
    // durch 8 teilbar.
    assert!(super::kopf12_packen(&[257, 0, 0, 0, 0, 0, 0, 0], 8).is_none());
    assert!(super::kopf12_packen(&[i16::MIN, 0, 0, 0, 0, 0, 0, 0], 8).is_none());
    assert!(super::kopf12_packen(&[1, 2, 3, 4], 4).is_none());
}

/// RMSNorm: eine lange Zeile mit Skalen je Kanal und eps; Koepfe in einer
/// verschraenkten Ablage mit Skalen je Element (wie die Einheitslaenge); Koepfe
/// mit einer Skala je Zeile (wie die getorte Norm), darunter eine Nullzeile;
/// und eine feine Ausgangsskala, die links schiebt.
fn rmsnorm_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::rmsnorm::rmsnorm_i16_mit_eps;
    let lut = tafel(z, 1024);
    let (lut_ein, lut_aus) = (14u8, 13u8);
    // (Name, Zeilen, n, x_zeile, Skalenart, inv_n, eps, aus_frac)
    type Fall = (&'static str, usize, usize, usize, u8, i64, i64, u8);
    let faelle: [Fall; 4] = [
        (
            "eine Zeile",
            1,
            2048,
            2048,
            0,
            crate::rmsnorm::inv_n_q20(2048),
            1_099_511,
            12,
        ),
        ("verschraenkte Koepfe", 6, 128, 256, 0, 128 << 20, 0, 12),
        (
            "Skala je Zeile",
            4,
            96,
            96,
            1,
            crate::rmsnorm::inv_n_q20(96),
            1_099_511,
            9,
        ),
        (
            "feine Ausgabe",
            3,
            200,
            200,
            0,
            crate::rmsnorm::inv_n_q20(200),
            0,
            30,
        ),
    ];
    for (name, zeilen, n, x_zeile, art, inv_n, eps, aus_frac) in faelle {
        let mut x = werte(z, zeilen * x_zeile, 30000);
        if art == 1 {
            for v in &mut x[x_zeile..2 * x_zeile] {
                *v = 0;
            }
        }
        let (xs, xs_zeile, xs_elem): (Vec<i32>, i32, i32) = if art == 1 {
            ((0..zeilen).map(|_| z.bereich(8, 26) as i32).collect(), 1, 0)
        } else {
            (
                (0..zeilen * n).map(|_| z.bereich(12, 19) as i32).collect(),
                n as i32,
                1,
            )
        };
        let gamma_zeile = if zeilen > 1 { 0 } else { n };
        let gamma: Vec<i8> = (0..n).map(|_| z.naechste() as i8).collect();
        let gs: Vec<u8> = (0..n).map(|_| z.bereich(0, 7) as u8).collect();
        let mut aus = vec![0i16; zeilen * n];
        for r in 0..zeilen {
            let xr = &x[r * x_zeile..r * x_zeile + n];
            let sr: Vec<u8> = (0..n)
                .map(|i| xs[r * xs_zeile as usize + i * xs_elem as usize] as u8)
                .collect();
            let y = rmsnorm_i16_mit_eps(
                xr, &sr, &gamma, &gs, &lut, lut_ein, lut_aus, inv_n, aus_frac, eps,
            );
            aus[r * n..(r + 1) * n].copy_from_slice(&y);
        }
        f.push(Kernprobe::eins(
            format!("RMSNorm {name}"),
            Allgemein::Rmsnorm,
            vec![
                b16(&x),
                b32(&xs),
                b8(&gamma),
                gs.clone(),
                b16(&lut),
                vec![0u8; zeilen * n * 2],
            ],
            vec![
                n as i32,
                x_zeile as i32,
                xs_zeile,
                xs_elem,
                gamma_zeile as i32,
                n as i32,
                lut.len() as i32,
                i32::from(lut_ein),
                i32::from(lut_aus),
                inv_n as i32,
                eps as i32,
                i32::from(aus_frac),
            ],
            (zeilen as u32, 1),
            (256, 1),
            vec![(5, b16(&aus))],
        ));
    }
}

/// Residual: Skalen je Kanal mit Rechts- und Linksschieben und Kappen.
fn residual_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::fixed_point::{clamp_i16_from_i64, rescale_i64};
    let n = 1000usize;
    let a = werte(z, n, 32767);
    let b = werte(z, n, 32767);
    let fa: Vec<u8> = (0..n).map(|_| z.bereich(10, 20) as u8).collect();
    let facc: Vec<u8> = (0..n).map(|_| z.bereich(10, 20) as u8).collect();
    let fo: Vec<u8> = (0..n).map(|_| z.bereich(10, 20) as u8).collect();
    let aus: Vec<i16> = (0..n)
        .map(|i| {
            let h = rescale_i64(i64::from(a[i]), fa[i], facc[i]);
            clamp_i16_from_i64(rescale_i64(h + i64::from(b[i]), facc[i], fo[i]))
        })
        .collect();
    f.push(Kernprobe::eins(
        "Residual".into(),
        Allgemein::Residual,
        vec![b16(&a), fa, facc, b16(&b), fo, vec![0u8; n * 2]],
        vec![n as i32],
        (n.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(5, b16(&aus))],
    ));
}

/// SiLU-Produkt in drei Abschnitten mit eigenen Skalen; Eingaben ueber den
/// ganzen Bereich, also auch ober- und unterhalb der Tafel.
fn silu_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (abschnitt, teile) = (300usize, 3usize);
    let n = abschnitt * teile;
    let lut = tafel(z, 4096);
    let (silu_ein, versatz, silu_aus) = (8u8, 2048i16, 12u8);
    let g = werte(z, n, 32767);
    let u = werte(z, n, 32767);
    let skalen: Vec<i32> = (0..teile)
        .flat_map(|s| [10 + s as i32, 9 + 2 * s as i32, 11 - s as i32])
        .collect();
    let aus: Vec<i16> = (0..n)
        .map(|i| {
            let s = &skalen[3 * (i / abschnitt)..];
            crate::mlp::silu_element(
                g[i], u[i], &lut, s[0] as u8, s[1] as u8, s[2] as u8, silu_ein, versatz, silu_aus,
            )
        })
        .collect();
    f.push(Kernprobe::eins(
        "SiLU-Produkt".into(),
        Allgemein::SiluProdukt,
        vec![b16(&g), b16(&u), b32(&skalen), b16(&lut), vec![0u8; n * 2]],
        vec![
            n as i32,
            abschnitt as i32,
            lut.len() as i32,
            i32::from(silu_ein),
            i32::from(versatz),
            i32::from(silu_aus),
        ],
        (n.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(4, b16(&aus))],
    ));
}

/// **Die Kerne der vier Stroeme** (Stromweg): SiLU im Torblock, das Mischen
/// ueber die Stroeme und das Einspeisen, gegen `vierstrom` und
/// `integer_math::silu_zerlegt`; 4 Stroeme zu 300 (die letzte Fadengruppe
/// nicht voll), Werte mit Nullen und Extremen, Skalen je Kanal verschieden.
fn strom_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::fixed_point::clamp_i16_from_i64;
    use crate::vierstrom::{einspeisen, einspeisung_faktoren, tor_mischen, Sigmoidtafel};
    let (h, stroeme) = (300usize, 4usize);
    let n = h * stroeme;
    let lut = tafel(z, 4096);
    let (versatz, sig_ein, sig_aus) = (2048i16, 8u8, 15u8);
    let sig = Sigmoidtafel {
        lut: &lut,
        versatz,
        ein_frac: sig_ein,
        aus_frac: sig_aus,
    };

    let d = werte(z, n, 32767);
    let (ein_frac, aus_frac) = (13u8, 12u8);
    let aus: Vec<i16> = d
        .iter()
        .map(|&v| {
            clamp_i16_from_i64(crate::integer_math::silu_zerlegt(
                i64::from(v),
                ein_frac,
                &lut,
                versatz,
                sig_ein,
                sig_aus,
                aus_frac,
            ))
        })
        .collect();
    f.push(Kernprobe::eins(
        "Vier Stroeme: SiLU im Torblock".into(),
        Allgemein::StromSilu,
        vec![b16(&d), b16(&lut), vec![0u8; n * 2]],
        vec![
            n as i32,
            i32::from(ein_frac),
            lut.len() as i32,
            i32::from(versatz),
            i32::from(sig_ein),
            i32::from(sig_aus),
            i32::from(aus_frac),
        ],
        (n.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(2, b16(&aus))],
    ));

    let u = werte(z, n, 32767);
    let xn = werte(z, n, 32767);
    let (u_frac, summe_frac, tor_aus) = (12u8, 28u8, 12u8);
    let ein = tor_mischen(&u, u_frac, &xn, h, &sig, summe_frac, tor_aus);
    f.push(Kernprobe::eins(
        "Vier Stroeme: Mischen ueber die Stroeme".into(),
        Allgemein::StromTor,
        vec![b16(&u), b16(&xn), b16(&lut), vec![0u8; h * 2]],
        vec![
            h as i32,
            stroeme as i32,
            i32::from(u_frac),
            lut.len() as i32,
            i32::from(versatz),
            i32::from(sig_ein),
            i32::from(sig_aus),
            i32::from(summe_frac),
            i32::from(tor_aus),
        ],
        (h.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(3, b16(&ein))],
    ));

    let x = werte(z, n, 32767);
    let x_fracs: Vec<u8> = (0..n).map(|_| z.bereich(8, 14) as u8).collect();
    let t_roh = werte(z, stroeme, 32767);
    let a = werte(z, h, 32767);
    let a_fracs: Vec<u8> = (0..h).map(|_| z.bereich(8, 13) as u8).collect();
    let ziel: Vec<u8> = (0..n).map(|_| z.bereich(8, 14) as u8).collect();
    let t_roh_frac = 11u8;
    let t = einspeisung_faktoren(&t_roh, t_roh_frac, &sig);
    let neu = einspeisen(&x, &x_fracs, &t, sig_aus - 1, &a, &a_fracs, &ziel);
    f.push(Kernprobe::eins(
        "Vier Stroeme: Einspeisen".into(),
        Allgemein::StromEinspeisen,
        vec![
            b16(&x),
            x_fracs,
            b16(&t_roh),
            b16(&a),
            a_fracs,
            ziel,
            b16(&lut),
            vec![0u8; n * 2],
        ],
        vec![
            h as i32,
            stroeme as i32,
            i32::from(t_roh_frac),
            lut.len() as i32,
            i32::from(versatz),
            i32::from(sig_ein),
            i32::from(sig_aus),
        ],
        (n.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(7, b16(&neu))],
    ));
}

/// Das Tor: vier Koepfe zu 100, das Tor verschraenkt hinter der Abfrage.
fn tor_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (koepfe, d) = (4usize, 100usize);
    let n = koepfe * d;
    let lut = tafel(z, 2048);
    let (tor_frac, versatz, ein_frac, aus_frac) = (11u8, 1024i16, 8u8, 15u8);
    let a = werte(z, n, 32767);
    let roh = werte(z, 2 * n, 32767);
    let tor: Vec<i16> = (0..koepfe)
        .flat_map(|k| roh[k * 2 * d + d..(k + 1) * 2 * d].to_vec())
        .collect();
    let aus =
        crate::integer_math::tor_anwenden(&a, &tor, tor_frac, &lut, versatz, ein_frac, aus_frac);
    // Der Kern liest das Tor aus `roh` ab Wert d mit Zeilenabstand 2d.
    let mut tor_puffer = b16(&roh);
    tor_puffer.drain(..2 * d);
    f.push(Kernprobe::eins(
        "Tor".into(),
        Allgemein::Tor,
        vec![b16(&a), tor_puffer, b16(&lut), vec![0u8; n * 2]],
        vec![
            n as i32,
            d as i32,
            2 * d as i32,
            lut.len() as i32,
            i32::from(tor_frac),
            i32::from(versatz),
            i32::from(ein_frac),
            i32::from(aus_frac),
        ],
        (n.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(3, b16(&aus))],
    ));
}

fn b64(v: &[i64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn ganz(n: usize) -> u32 {
    u32::try_from(n).expect("passt")
}

/// Faltung: 300 Kanaele, Fenster und Eingang ueber den ganzen Bereich.
fn faltung_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::faltung::{Faltungsfenster, KERN};
    let c = 300usize;
    let lut = tafel(z, 4096);
    let (versatz, sig_ein, sig_aus, ein_frac) = (2048i16, 8u8, 15u8, 10u8);
    let gewicht: Vec<i8> = (0..c * KERN).map(|_| z.naechste() as i8).collect();
    let w_schieb: Vec<u8> = (0..c).map(|_| z.bereich(3, 9) as u8).collect();
    let aus_fracs: Vec<u8> = (0..c).map(|_| z.bereich(8, 14) as u8).collect();
    let alt = werte(z, c * (KERN - 1), 32767);
    let x = werte(z, c, 32767);
    let mut fenster = Faltungsfenster::leer(c, KERN);
    for k in 0..c {
        for j in 0..KERN - 1 {
            fenster.set(k, j, alt[k * (KERN - 1) + j]);
        }
    }
    let aus = crate::faltung::schritte_fenster(
        &mut fenster,
        &[&x],
        &gewicht,
        &w_schieb,
        ein_frac,
        &lut,
        versatz,
        sig_ein,
        sig_aus,
        &aus_fracs,
        1,
    );
    let neu: Vec<i16> = (0..c)
        .flat_map(|k| (0..KERN - 1).map(move |j| (k, j)))
        .map(|(k, j)| fenster.get(k, j))
        .collect();
    f.push(Kernprobe::eins(
        "Faltung".into(),
        Allgemein::Faltung,
        vec![
            b8(&gewicht),
            w_schieb,
            aus_fracs,
            b16(&lut),
            b16(&alt),
            b16(&x),
            vec![0u8; c * 2],
        ],
        vec![
            c as i32,
            i32::from(ein_frac),
            lut.len() as i32,
            i32::from(versatz),
            i32::from(sig_ein),
            i32::from(sig_aus),
        ],
        (ganz(c.div_ceil(256)), 1),
        (256, 1),
        vec![(6, b16(&aus[0])), (4, b16(&neu))],
    ));
}

/// Die Tore der Zustandsschicht: 40 Koepfe, Eingaben ueber den ganzen
/// Bereich, also auch jenseits der Tafeln.
fn zustand_vor_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let koepfe = 40usize;
    let sig = tafel(z, 4096);
    let softplus_rest: Vec<i32> = (0..3000)
        .map(|i| (3000 - i) * 37 + z.bereich(0, 5) as i32)
        .collect();
    let zerfall_exp: Vec<i32> = (0..48).map(|i| (1i32 << 28) >> (i / 3) as u32).collect();
    let dt_bias = werte(z, koepfe, 4000);
    let dt_s: Vec<u8> = (0..koepfe).map(|_| z.bereich(8, 12) as u8).collect();
    let exp_a: Vec<i16> = (0..koepfe).map(|_| z.bereich(1, 30000) as i16).collect();
    let exp_s: Vec<u8> = (0..koepfe).map(|_| z.bereich(12, 18) as u8).collect();
    let b_roh = werte(z, koepfe, 32767);
    let a_roh = werte(z, koepfe, 32767);
    let tore = crate::zustandsschicht::Zustandstore {
        sigmoid_lut: &sig,
        sigmoid_versatz: 2048,
        sigmoid_ein_frac: 8,
        sigmoid_aus_frac: 15,
        b_frac: 10,
        a_frac: 11,
        softplus_rest: &softplus_rest,
        softplus_ein_frac: 8,
        softplus_aus_frac: 20,
        zerfall_exp: &zerfall_exp,
        zerfall_raster_frac: 4,
        zerfall_aus_frac: 16,
        dt_bias: &dt_bias,
        dt_bias_shifts: &dt_s,
        exp_a: &exp_a,
        exp_a_shifts: &exp_s,
    };
    let w: Vec<crate::zustandsschicht::Torwerte> = (0..koepfe)
        .map(|h| tore.werte(h, b_roh[h], a_roh[h]))
        .collect();
    let beta: Vec<i16> = w.iter().map(|t| t.beta).collect();
    let g: Vec<i64> = w.iter().map(|t| t.g).collect();
    f.push(Kernprobe::eins(
        "Tore der Zustandsschicht".into(),
        Allgemein::ZustandVor,
        vec![
            b16(&b_roh),
            b16(&a_roh),
            b16(&sig),
            b32(&softplus_rest),
            b32(&zerfall_exp),
            b16(&dt_bias),
            dt_s,
            b16(&exp_a),
            exp_s,
            vec![0u8; koepfe * 2],
            vec![0u8; koepfe * 8],
        ],
        vec![
            koepfe as i32,
            sig.len() as i32,
            2048,
            8,
            15,
            10,
            11,
            softplus_rest.len() as i32,
            8,
            20,
            zerfall_exp.len() as i32,
            4,
            16,
            crate::zustandsschicht::WERT_FRAC as i32,
        ],
        (1, 1),
        (64, 1),
        vec![(9, b16(&beta)), (10, b64(&g))],
    ));
}

/// Umskalieren: je Wert breit (wie `rescale_i64`) und fest schmal (wie
/// `rescale`).
fn umskalieren_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::fixed_point::{clamp_i16, clamp_i16_from_i64, rescale, rescale_i64};
    let n = 700usize;
    let x = werte(z, n, 32767);
    let ein: Vec<u8> = (0..n).map(|_| z.bereich(4, 16) as u8).collect();
    let breit: Vec<i16> = (0..n)
        .map(|i| clamp_i16_from_i64(rescale_i64(i64::from(x[i]), ein[i], 8)))
        .collect();
    let schmal: Vec<i16> = x
        .iter()
        .map(|&v| clamp_i16(rescale(i32::from(v), 9, 12)))
        .collect();
    for (name, je, fest, aus, b, soll) in [
        ("breit", 1, 0, 8, 1, breit),
        ("schmal", 0, 9, 12, 0, schmal),
    ] {
        f.push(Kernprobe::eins(
            format!("Umskalieren {name}"),
            Allgemein::Umskalieren,
            vec![b16(&x), ein.clone(), vec![0u8; n * 2]],
            vec![n as i32, je, fest, aus, b],
            (ganz(n.div_ceil(256)), 1),
            (256, 1),
            vec![(2, b16(&soll))],
        ));
    }
}

/// Der Router: 256 Logits mit Gleichstaenden, k = 8, normiert und nicht;
/// dazu die Auftraege der gewaehlten Experten.
fn router_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use super::Sammelauftrag;
    let (n, k) = (256usize, 8usize);
    let lut = tafel(z, 1024);
    let (schieb, frac) = (3u8, 15u8);
    let logits: Vec<i16> = (0..n)
        .map(|i| {
            if i % 50 == 7 {
                9000
            } else {
                z.bereich(-12000, 9000) as i16
            }
        })
        .collect();
    let vorlagen: Vec<Sammelauftrag> = (0..3 * n)
        .map(|i| Sammelauftrag {
            w: 1000 + i as u64,
            hilf: 2000 + i as u64,
            x: 0,
            abstaende: 3000 + i as u64,
            aus: 0,
            zeilen: 500 + i as i32,
            spalten: 700 + i as i32,
            art: (i % 3) as i32,
            block0: 0,
        })
        .collect();
    let runde = |anzahl: usize, basis: u64| -> Vec<Sammelauftrag> {
        (0..anzahl)
            .map(|j| Sammelauftrag {
                w: 0,
                hilf: 0,
                x: basis + j as u64,
                abstaende: 0,
                aus: basis + 100 + j as u64,
                zeilen: 0,
                spalten: 0,
                art: 9,
                block0: 64 * j as i32,
            })
            .collect()
    };
    let roh = |v: &[Sammelauftrag]| -> Vec<u8> {
        let mut b = vec![0u8; v.len() * Sammelauftrag::BYTES];
        for (a, ziel) in v
            .iter()
            .zip(b.as_chunks_mut::<{ Sammelauftrag::BYTES }>().0)
        {
            a.schreiben(ziel);
        }
        b
    };
    // Mit 256 Faeden der Rang in einem Faden je Logit, mit 512 und 1024 in
    // zwei und vier Teilen.
    for (normieren, teil, teile, faeden) in [
        (true, 0usize, 1usize, 256u32),
        (false, 0, 1, 256),
        (true, 1, 2, 256),
        (true, 0, 1, 1024),
        (false, 0, 1, 512),
        (true, 1, 2, 1024),
    ] {
        let r = crate::moe::route_top_k(
            &logits.iter().map(|&l| i32::from(l)).collect::<Vec<_>>(),
            k,
            &lut,
            schieb,
            frac,
            normieren,
        );
        let (mut r1, mut r2) = (runde(2 * k, 50_000), runde(k, 60_000));
        let (v1, v2) = (roh(&r1), roh(&r2));
        for (j, &e) in r.experten.iter().enumerate() {
            // Nur die Plaetze des Anteils, dicht gelegt.
            if j % teile != teil {
                continue;
            }
            let j = j / teile;
            let e = e as usize;
            let uebernehmen = |ziel: &mut Sammelauftrag, v: &Sammelauftrag| {
                (
                    ziel.w,
                    ziel.hilf,
                    ziel.abstaende,
                    ziel.zeilen,
                    ziel.spalten,
                    ziel.art,
                ) = (v.w, v.hilf, v.abstaende, v.zeilen, v.spalten, v.art);
            };
            uebernehmen(&mut r1[2 * j], &vorlagen[3 * e]);
            uebernehmen(&mut r1[2 * j + 1], &vorlagen[3 * e + 1]);
            uebernehmen(&mut r2[j], &vorlagen[3 * e + 2]);
        }
        let experten: Vec<i32> = r.experten.iter().map(|&e| i32::from(e)).collect();
        f.push(Kernprobe::eins(
            format!("Router, normiert {normieren}, Anteil {teil} von {teile}, {faeden} Faeden"),
            Allgemein::Router,
            vec![
                b16(&logits),
                b16(&lut),
                vec![0u8; k * 4],
                vec![0u8; k * 4],
                roh(&vorlagen),
                v1,
                v2,
            ],
            vec![
                n as i32,
                k as i32,
                lut.len() as i32,
                i32::from(schieb),
                i32::from(frac),
                i32::from(normieren),
                teil as i32,
                teile as i32,
            ],
            (1, 1),
            (faeden, 1),
            vec![
                (2, b32(&experten)),
                (3, b32(&r.gewichte)),
                (5, roh(&r1)),
                (6, roh(&r2)),
            ],
        ));
    }
}

/// ⚑ **Die Teilsummen zweier Karten zusammen** (`myl_teilsummen_aus`, R11 Weg
/// B, 2026-12-25): Modus 2 wie das Umskalieren einer ganzen Zeile (Erwartung
/// wie im Sammelkern), Modus 3 wie `mische_experten` ueber alle acht Experten
/// (die Karten je ihre Plaetze, roh in int64) plus geteilter Experte mal Tor.
fn teilsummen_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::fixed_point::{clamp_i16_from_i64, rshift_round_i64};
    let umsk = |w: i64, a: i8| -> i16 {
        let v = if a < 0 { ((w as u64) << (-(a as i32))) as i64 } else { rshift_round_i64(w, a as u8) };
        clamp_i16_from_i64(v)
    };
    let (n, k, frac, teile) = (2048usize, 8usize, 15u8, 2usize);
    let lut = tafel(z, 2048);
    let (tor_frac, versatz, sig_ein, sig_aus) = (12u8, 1024i16, 8u8, 15u8);
    let abst: Vec<i8> = (0..n).map(|_| z.bereich(-3, 20) as i8).collect();
    let i64b = |v: &[i64]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let i8b = |v: &[i8]| -> Vec<u8> { v.iter().map(|&x| x as u8).collect() };
    // Modus 2: zwei Teilsummen je Zeile, auch ueber den Rand von int16 hinaus.
    let teil: Vec<i64> = (0..teile * n).map(|_| z.bereich(-30000, 30000) * z.bereich(0, 40000)).collect();
    let soll2: Vec<i16> = (0..n).map(|i| umsk(teil[i] + teil[n + i], abst[i])).collect();
    // Modus 3: acht Experten, Karte c rechnet die Plaetze c, c + 2, ...
    let ausgaben: Vec<Vec<i16>> = (0..k).map(|_| werte(z, n, 32767)).collect();
    let mut gewichte: Vec<i32> = (0..k).map(|_| z.bereich(1, 6000) as i32).collect();
    gewichte[0] = (1 << frac) - gewichte[1..].iter().sum::<i32>();
    let mut gemisch_teil = vec![0i64; teile * n];
    for c in 0..teile {
        for i in 0..n {
            gemisch_teil[c * n + i] = (c..k).step_by(teile).map(|j| i64::from(ausgaben[j][i]) * i64::from(gewichte[j])).sum();
        }
    }
    let geteilt_teil: Vec<i64> = (0..teile * n).map(|_| z.bereich(-30000, 30000) * z.bereich(0, 3000)).collect();
    let tor_roh = [z.bereich(-30000, 30000) as i16];
    let gemischt = crate::moe::mische_experten(&ausgaben, &gewichte, frac);
    let tor = crate::integer_math::sigmoid_nachschlagen(crate::fixed_point::rescale(i32::from(tor_roh[0]), tor_frac, sig_ein), &lut, versatz, sig_ein, sig_aus);
    let soll3: Vec<i16> = (0..n)
        .map(|i| {
            let g = umsk(geteilt_teil[i] + geteilt_teil[n + i], abst[i]);
            clamp_i16_from_i64(i64::from(gemischt[i]) + rshift_round_i64(i64::from(g) * tor, sig_aus))
        })
        .collect();
    for (misch, b, soll) in [(2, &teil, soll2), (3, &gemisch_teil, soll3)] {
        f.push(Kernprobe::eins(
            format!("Teilsummen zusammen, Modus {misch}"),
            Allgemein::TeilsummenAus,
            vec![i64b(b), i64b(&geteilt_teil), i8b(&abst), b16(&tor_roh), b16(&lut), vec![0u8; n * 2]],
            vec![
                n as i32,
                teile as i32,
                misch,
                i32::from(frac),
                i32::from(tor_frac),
                lut.len() as i32,
                i32::from(versatz),
                i32::from(sig_ein),
                i32::from(sig_aus),
            ],
            (ganz(n.div_ceil(256)), 1),
            (256, 1),
            vec![(5, b16(&soll))],
        ));
    }
}

/// Mischen: acht Experten, mit und ohne geteilten Experten.
fn mischen_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (n, k, frac) = (2048usize, 8usize, 15u8);
    let lut = tafel(z, 2048);
    let (tor_frac, versatz, sig_ein, sig_aus) = (12u8, 1024i16, 8u8, 15u8);
    let ausgaben: Vec<Vec<i16>> = (0..k).map(|_| werte(z, n, 32767)).collect();
    let mut gewichte: Vec<i32> = (0..k).map(|_| z.bereich(1, 6000) as i32).collect();
    gewichte[0] = (1 << frac) - gewichte[1..].iter().sum::<i32>();
    let geteilt = werte(z, n, 32767);
    let tor_roh = [z.bereich(-30000, 30000) as i16];
    let gemischt = crate::moe::mische_experten(&ausgaben, &gewichte, frac);
    let tor = crate::integer_math::sigmoid_nachschlagen(
        crate::fixed_point::rescale(i32::from(tor_roh[0]), tor_frac, sig_ein),
        &lut,
        versatz,
        sig_ein,
        sig_aus,
    );
    let mit: Vec<i16> = gemischt
        .iter()
        .zip(&geteilt)
        .map(|(&g, &s)| {
            let beitrag = crate::fixed_point::rshift_round_i64(i64::from(s) * tor, sig_aus);
            crate::fixed_point::clamp_i16_from_i64(i64::from(g) + beitrag)
        })
        .collect();
    let flach: Vec<i16> = ausgaben.concat();
    for (mit_geteilt, soll) in [(1, mit), (0, gemischt)] {
        f.push(Kernprobe::eins(
            format!("Mischen, geteilt {mit_geteilt}"),
            Allgemein::Mischen,
            vec![
                b16(&flach),
                b32(&gewichte),
                b16(&geteilt),
                b16(&tor_roh),
                b16(&lut),
                vec![0u8; n * 2],
            ],
            vec![
                n as i32,
                k as i32,
                i32::from(frac),
                mit_geteilt,
                i32::from(tor_frac),
                lut.len() as i32,
                i32::from(versatz),
                i32::from(sig_ein),
                i32::from(sig_aus),
            ],
            (ganz(n.div_ceil(256)), 1),
            (256, 1),
            vec![(5, b16(&soll))],
        ));
    }
}

/// RoPE: sechs Koepfe zu 256 im Abstand 512, halbe Drehbreite 32, Tafeln
/// mit Extremwerten (die Produkte laufen in int32 um).
fn rope_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (koepfe, d, zeile, halb, pos, frac) = (6usize, 256usize, 512usize, 32usize, 7usize, 14u8);
    let v = werte(z, koepfe * zeile, 32767);
    let cos = werte(z, 10 * halb, 32767);
    let sin = werte(z, 10 * halb, 32767);
    let mut soll = v.clone();
    for h in 0..koepfe {
        let kopf = &v[h * zeile..h * zeile + d];
        let neu = crate::rope::rotate_half_split_i16(
            kopf,
            &cos[pos * halb..(pos + 1) * halb],
            &sin[pos * halb..(pos + 1) * halb],
            frac,
        );
        soll[h * zeile..h * zeile + d].copy_from_slice(&neu);
    }
    f.push(Kernprobe::eins(
        "RoPE".into(),
        Allgemein::Rope,
        vec![b16(&v), b16(&cos), b16(&sin)],
        vec![
            koepfe as i32,
            zeile as i32,
            halb as i32,
            pos as i32,
            i32::from(frac),
        ],
        (ganz((koepfe * halb).div_ceil(256)), 1),
        (256, 1),
        vec![(0, b16(&soll))],
    ));
}

/// Kopieren: drei Zeilen zu 100 aus dem Abstand 300 in den Abstand 150.
fn kopieren_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let quelle = werte(z, 900, 32767);
    let ziel_vorher = werte(z, 450, 32767);
    let mut soll = ziel_vorher.clone();
    for r in 0..3 {
        soll[r * 150..r * 150 + 100].copy_from_slice(&quelle[r * 300..r * 300 + 100]);
    }
    f.push(Kernprobe::eins(
        "Kopieren".into(),
        Allgemein::Kopieren,
        vec![b16(&quelle), b16(&ziel_vorher)],
        vec![3, 100, 300, 150],
        (2, 1),
        (256, 1),
        vec![(1, b16(&soll))],
    ));
}

/// Die Aufmerksamkeit: vier Abfragekoepfe auf zwei Schluesselkoepfen, 64
/// Werte je Kopf, 37 von 50 Positionen belegt, die Abfragen verschraenkt.
fn aufmerksamkeit_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    // Zwei Faelle: grosse Werte (die Softmax waehlt fast nur eine Position)
    // und kleine (viele Positionen tragen; erst dort faellt eine kleine
    // Verschiebung der Punkte auf).
    for (grenze, art) in [(3000i64, ""), (24, ", weiche Softmax")] {
        let (koepfe, kv, d, n, kap, q_zeile) =
            (4usize, 2usize, 64usize, 37usize, 50usize, 128usize);
        let lut = tafel(z, 1024);
        let (lut_schieb, frac) = (4u8, 15u8);
        let mut q = werte(z, koepfe * q_zeile, grenze);
        let mut k = werte(z, kv * kap * d, grenze);
        // `werte` setzt jeden 37. Wert auf die Grenzen von int16; im weichen Fall
        // nicht.
        if grenze < 3000 {
            for x in q.iter_mut().chain(k.iter_mut()) {
                *x = (*x).clamp(-grenze as i16, grenze as i16);
            }
        }
        let v = werte(z, kv * kap * d, 32767);
        let mult = crate::fixed_point::inv_sqrt_q15(d);
        let punkt_schieb = 20u8;
        let soll_fuer = |frac: u8| -> Vec<i16> {
            let mut soll = vec![0i16; koepfe * d];
            for h in 0..koepfe {
                let g = h / (koepfe / kv);
                let ks = &k[g * kap * d..g * kap * d + n * d];
                let vs = &v[g * kap * d..g * kap * d + n * d];
                let a = crate::attention::aufmerksamkeit_einer_abfrage(
                    &q[h * q_zeile..h * q_zeile + d],
                    ks,
                    vs,
                    mult,
                    punkt_schieb,
                    &lut,
                    lut_schieb,
                    frac,
                    None,
                );
                soll[h * d..(h + 1) * d].copy_from_slice(&a);
            }
            soll
        };
        let soll = soll_fuer(frac);
        // 64 Faeden: ein Faden je Dimension; 256 und 1024: vier und sechzehn
        // Teile der Positionen.
        for faeden in [64u32, 256, 1024] {
            f.push(Kernprobe::eins(
                format!("Aufmerksamkeit, {faeden} Faeden{art}"),
                Allgemein::Aufmerksamkeit,
                vec![
                    b16(&q),
                    b16(&k),
                    b16(&v),
                    b16(&lut),
                    vec![0u8; koepfe * kap * 4],
                    vec![0u8; koepfe * d * 2],
                ],
                vec![
                    q_zeile as i32,
                    (koepfe / kv) as i32,
                    d as i32,
                    n as i32,
                    kap as i32,
                    mult as i32,
                    i32::from(punkt_schieb),
                    lut.len() as i32,
                    i32::from(lut_schieb),
                    i32::from(frac),
                ],
                (koepfe as u32, 1),
                (faeden, 1),
                vec![(5, b16(&soll))],
            ));
        }
        // Ueber die Positionen geteilt: Abschnitte zu 8 und zu 16 Positionen (der
        // letzte unvollstaendig), 64 und 256 Faeden; dieselbe Erwartung. Dazu
        // ein Abschnitt zu 37 (P mal V auf den Tensor Cores: zwei Schritte zu 32
        // Positionen, der zweite angebrochen) und derselbe mit 16 Bit je
        // Wahrscheinlichkeit (bei grossen Werten traegt ein Kopf 2^16, die
        // Fadengruppe nimmt dann den Weg ohne Tensor Cores).
        for (c, faeden, frac) in [
            (8usize, 64u32, frac),
            (16, 256, frac),
            (37, 256, frac),
            (37, 256, 16u8),
        ] {
            let soll = soll_fuer(frac);
            let abschnitte = n.div_ceil(c);
            let teile = vec![0u8; koepfe * abschnitte * 8 + koepfe * abschnitte * d * 8];
            let gitter = (koepfe as u32, abschnitte as u32);
            let gitter_kv = (kv as u32, abschnitte as u32);
            f.push(Kernprobe {
                name: format!(
                    "Aufmerksamkeit geteilt, Abschnitte zu {c}, {faeden} Faeden, {frac} Bit{art}"
                ),
                puffer: vec![
                    b16(&q),
                    b16(&k),
                    b16(&v),
                    b16(&lut),
                    vec![0u8; koepfe * kap * 4],
                    vec![0u8; koepfe * d * 2],
                    teile,
                ],
                schritte: vec![
                    Kernschritt {
                        kern: Allgemein::AchtungPunkte,
                        adressen: vec![0, 1, 4, 6],
                        zahlen: vec![
                            q_zeile as i32,
                            (koepfe / kv) as i32,
                            d as i32,
                            n as i32,
                            kap as i32,
                            mult as i32,
                            i32::from(punkt_schieb),
                            c as i32,
                            abschnitte as i32,
                        ],
                        gitter: gitter_kv,
                        gruppe: (faeden, 1),
                        z: 1,
                    },
                    Kernschritt {
                        kern: Allgemein::AchtungExp,
                        adressen: vec![4, 6, 3],
                        zahlen: vec![
                            n as i32,
                            kap as i32,
                            lut.len() as i32,
                            i32::from(lut_schieb),
                            c as i32,
                            abschnitte as i32,
                        ],
                        gitter,
                        gruppe: (faeden, 1),
                        z: 1,
                    },
                    Kernschritt {
                        kern: Allgemein::AchtungPv,
                        adressen: vec![2, 4, 6],
                        zahlen: vec![
                            (koepfe / kv) as i32,
                            d as i32,
                            n as i32,
                            kap as i32,
                            i32::from(frac),
                            c as i32,
                            abschnitte as i32,
                        ],
                        gitter: gitter_kv,
                        gruppe: (faeden, 1),
                        z: 1,
                    },
                    Kernschritt {
                        kern: Allgemein::AchtungSumme,
                        adressen: vec![6, 5],
                        zahlen: vec![d as i32, abschnitte as i32, i32::from(frac)],
                        gitter: (koepfe as u32, 1),
                        gruppe: (faeden, 1),
                        z: 1,
                    },
                ],
                erwartet: vec![(5, b16(&soll))],
                adressen: Vec::new(),
            });
        }
        // In Kacheln (`myl_kachel_*`): zwei Token mit derselben Abfrage, eines mit
        // 37 und eines mit 20 Positionen (die Maske), je eigene Ablage, Hilfe und
        // Ziel; danach die Hilfe wieder im Anfangszustand. P mal V mit 15 Bit
        // ueber `myl_kachel_pv`, mit 14 Bit ueber `myl_kachel_pv4` (512 Faeden).
        for (kern_pv, frac, pv_faeden, tc) in [
            (Allgemein::KachelPv, frac, 256u32, false),
            (Allgemein::KachelPv4, 14u8, 512, false),
            (Allgemein::KachelPv4, 14u8, 512, true),
        ] {
            let n2 = 20usize;
            let mut soll = vec![0i16; koepfe * d];
            for h in 0..koepfe {
                let g = h / (koepfe / kv);
                let a = crate::attention::aufmerksamkeit_einer_abfrage(
                    &q[h * q_zeile..h * q_zeile + d],
                    &k[g * kap * d..g * kap * d + n * d],
                    &v[g * kap * d..g * kap * d + n * d],
                    mult,
                    punkt_schieb,
                    &lut,
                    lut_schieb,
                    frac,
                    None,
                );
                soll[h * d..(h + 1) * d].copy_from_slice(&a);
            }
            let mut soll2 = vec![0i16; koepfe * d];
            for h in 0..koepfe {
                let g = h / (koepfe / kv);
                let a = crate::attention::aufmerksamkeit_einer_abfrage(
                    &q[h * q_zeile..h * q_zeile + d],
                    &k[g * kap * d..g * kap * d + n2 * d],
                    &v[g * kap * d..g * kap * d + n2 * d],
                    mult,
                    punkt_schieb,
                    &lut,
                    lut_schieb,
                    frac,
                    None,
                );
                soll2[h * d..(h + 1) * d].copy_from_slice(&a);
            }
            const KA_KOEPFE: usize = 32;
            // Wie `KACHEL_HILFE`: Groesstes, Summen, P mal V (je Kopf 256 Werte),
            // die zerlegten Abfragen und ihre festen Glieder.
            let mut hilfe =
                vec![
                    0u8;
                    8 * KA_KOEPFE + KA_KOEPFE * 256 * 8 + KA_KOEPFE * 128 * 4 + 8 * KA_KOEPFE
                ];
            for h in 0..KA_KOEPFE {
                hilfe[4 * h..4 * h + 4].copy_from_slice(&i32::MIN.to_le_bytes());
            }
            let mut zeilen = vec![0u8; 2 * 5 * 8];
            zeilen[4 * 8..5 * 8].copy_from_slice(&(n as u64).to_le_bytes());
            zeilen[9 * 8..10 * 8].copy_from_slice(&(n2 as u64).to_le_bytes());
            let tokens = 2i32;
            f.push(Kernprobe {
                name: format!(
                    "Aufmerksamkeit in Kacheln{art}, {frac} Bit{}",
                    if tc { ", Tensor Cores" } else { "" }
                ),
                puffer: vec![
                    zeilen,
                    b16(&k),
                    b16(&v),
                    b16(&lut),
                    b16(&q),
                    // Die Ablage, dahinter die zerlegten Wahrscheinlichkeiten.
                    vec![0u8; koepfe * kap * 6],
                    vec![0u8; koepfe * kap * 6],
                    hilfe.clone(),
                    hilfe.clone(),
                    vec![0u8; koepfe * d * 2],
                    vec![0u8; koepfe * d * 2],
                ],
                schritte: tc
                    .then(|| Kernschritt {
                        kern: Allgemein::TcQ,
                        adressen: vec![0],
                        zahlen: vec![d as i32, q_zeile as i32],
                        gitter: (koepfe as u32, 1),
                        gruppe: ((d / 4) as u32, 1),
                        z: 2,
                    })
                    .into_iter()
                    .chain([
                        Kernschritt {
                            kern: if tc {
                                Allgemein::TcPunkte
                            } else {
                                Allgemein::KachelPunkte
                            },
                            adressen: vec![0, 1],
                            zahlen: vec![
                                tokens,
                                (koepfe / kv) as i32,
                                d as i32,
                                kap as i32,
                                q_zeile as i32,
                                mult as i32,
                                i32::from(punkt_schieb),
                            ],
                            gitter: (kv as u32, n.div_ceil(32) as u32),
                            gruppe: (256, 1),
                            z: 1,
                        },
                        Kernschritt {
                            kern: Allgemein::KachelExp,
                            adressen: vec![0, 3],
                            // Mit den Tensor Cores nur die Summe (die Normierung
                            // bildet die Exponenten neu).
                            zahlen: vec![
                                kap as i32,
                                lut.len() as i32,
                                i32::from(lut_schieb),
                                i32::from(!tc),
                            ],
                            gitter: (koepfe as u32, 1),
                            gruppe: (256, 1),
                            z: 2,
                        },
                        if tc {
                            Kernschritt {
                                kern: Allgemein::KachelNorm,
                                adressen: vec![0, 3],
                                zahlen: vec![
                                    kap as i32,
                                    i32::from(frac),
                                    lut.len() as i32,
                                    i32::from(lut_schieb),
                                ],
                                gitter: (koepfe as u32, 1),
                                gruppe: (256, 1),
                                z: 2,
                            }
                        } else {
                            Kernschritt {
                                kern: kern_pv,
                                adressen: vec![0, 2],
                                zahlen: vec![
                                    tokens,
                                    (koepfe / kv) as i32,
                                    d as i32,
                                    kap as i32,
                                    i32::from(frac),
                                ],
                                gitter: (kv as u32, 1),
                                gruppe: (pv_faeden, 1),
                                z: 1,
                            }
                        },
                        Kernschritt {
                            kern: if tc {
                                Allgemein::TcPv
                            } else {
                                Allgemein::KachelSumme
                            },
                            adressen: if tc { vec![0, 2] } else { vec![0] },
                            zahlen: if tc {
                                vec![tokens, (koepfe / kv) as i32, d as i32, kap as i32]
                            } else {
                                vec![d as i32, i32::from(frac)]
                            },
                            gitter: if tc {
                                (kv as u32, 1)
                            } else {
                                (koepfe as u32, 1)
                            },
                            gruppe: (256, 1),
                            z: if tc { (d / 64) as u32 } else { 2 },
                        },
                    ])
                    .chain(tc.then(|| Kernschritt {
                        kern: Allgemein::KachelSumme,
                        adressen: vec![0],
                        zahlen: vec![d as i32, i32::from(frac)],
                        gitter: (koepfe as u32, 1),
                        gruppe: (256, 1),
                        z: 2,
                    }))
                    .collect(),
                // Mit den Tensor Cores bleiben die zerlegten Abfragen in der Hilfe
                // stehen; dort nur die Ziele.
                erwartet: if tc {
                    vec![(9, b16(&soll)), (10, b16(&soll2))]
                } else {
                    vec![
                        (9, b16(&soll)),
                        (10, b16(&soll2)),
                        (7, hilfe.clone()),
                        (8, hilfe),
                    ]
                },
                adressen: vec![
                    (0, 0, 4, 0),
                    (0, 8, 5, 0),
                    (0, 16, 7, 0),
                    (0, 24, 9, 0),
                    (0, 40, 4, 0),
                    (0, 48, 6, 0),
                    (0, 56, 8, 0),
                    (0, 64, 10, 0),
                ],
            });
        }
    }
}

/// Residual und Norm in einem Start: ohne und mit Gemisch davor, mit und
/// ohne Norm danach, Skalen je Kanal.
fn residual_norm_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::fixed_point::{clamp_i16_from_i64, rescale_i64, rshift_round_i64};
    let (n, k, frac) = (2048usize, 8usize, 15u8);
    let sig = tafel(z, 2048);
    let rsqrt = tafel(z, 1024);
    let (tor_frac, versatz, sig_ein, sig_aus, lut_ein, lut_aus, aus_frac) =
        (12u8, 1024i16, 8u8, 15u8, 14u8, 13u8, 11u8);
    let a = werte(z, n, 32767);
    let fa: Vec<u8> = (0..n).map(|_| z.bereich(14, 19) as u8).collect();
    let facc: Vec<u8> = (0..n).map(|_| z.bereich(13, 18) as u8).collect();
    let fo: Vec<u8> = (0..n).map(|_| z.bereich(14, 19) as u8).collect();
    let ausgaben: Vec<Vec<i16>> = (0..k).map(|_| werte(z, n, 32767)).collect();
    let mut gewichte: Vec<i32> = (0..k).map(|_| z.bereich(1, 6000) as i32).collect();
    gewichte[0] = (1 << frac) - gewichte[1..].iter().sum::<i32>();
    let geteilt = werte(z, n, 32767);
    let tor_roh = [z.bereich(-30000, 30000) as i16];
    let gamma: Vec<i8> = (0..n).map(|_| z.naechste() as i8).collect();
    let gs: Vec<u8> = (0..n).map(|_| z.bereich(0, 7) as u8).collect();
    let direkt = werte(z, n, 32767);
    let tor = crate::integer_math::sigmoid_nachschlagen(
        crate::fixed_point::rescale(i32::from(tor_roh[0]), tor_frac, sig_ein),
        &sig,
        versatz,
        sig_ein,
        sig_aus,
    );
    let gemischt: Vec<i16> = crate::moe::mische_experten(&ausgaben, &gewichte, frac)
        .iter()
        .zip(&geteilt)
        .map(|(&g, &s)| {
            clamp_i16_from_i64(i64::from(g) + rshift_round_i64(i64::from(s) * tor, sig_aus))
        })
        .collect();
    let bezug = i32::from(*fo.iter().max().expect("Kanaele"));
    // Teilsummen zweier Karten fuer die Formen 2 und 3.
    let teil_abst: Vec<i8> = (0..n).map(|_| z.bereich(-3, 20) as i8).collect();
    let teilsummen = |z: &mut Zufall| -> Vec<i64> {
        (0..2 * n).map(|_| z.bereich(-(1 << 34), 1 << 34)).collect()
    };
    let (p_o, p_s, p_q) = (teilsummen(z), teilsummen(z), teilsummen(z));
    let summe = |p: &[i64], i: usize| p[i] + p[n + i];
    let schieben = |v: i64, a: i8| -> i16 {
        clamp_i16_from_i64(rescale_i64(v, (i16::from(a) + 30) as u8, 30))
    };
    let form2: Vec<i16> = (0..n)
        .map(|i| schieben(summe(&p_o, i), teil_abst[i]))
        .collect();
    let form3: Vec<i16> = (0..n)
        .map(|i| {
            let g = clamp_i16_from_i64(rshift_round_i64(summe(&p_s, i), frac));
            let q = schieben(summe(&p_q, i), teil_abst[i]);
            clamp_i16_from_i64(i64::from(g) + rshift_round_i64(i64::from(q) * tor, sig_aus))
        })
        .collect();
    let i64b = |v: &[i64]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    for (misch, mit_norm, schnell) in [
        (0i32, 1i32, false),
        (1, 1, false),
        (1, 0, false),
        (0, 1, true),
        (1, 1, true),
        (2, 1, true),
        (3, 1, true),
    ] {
        let b = match misch {
            1 => &gemischt,
            2 => &form2,
            3 => &form3,
            _ => &direkt,
        };
        let r: Vec<i16> = (0..n)
            .map(|i| {
                let h = rescale_i64(i64::from(a[i]), fa[i], facc[i]);
                clamp_i16_from_i64(rescale_i64(h + i64::from(b[i]), facc[i], fo[i]))
            })
            .collect();
        let normiert = crate::rmsnorm::rmsnorm_i16(
            &r,
            &fo,
            &gamma,
            &gs,
            &rsqrt,
            lut_ein,
            lut_aus,
            crate::rmsnorm::inv_n_q20(n),
            aus_frac,
        );
        let b_puffer = match misch {
            1 => b16(&ausgaben.concat()),
            2 => i64b(&p_o),
            3 => i64b(&p_s),
            _ => b16(&direkt),
        };
        let geteilt_puffer = if misch == 3 {
            i64b(&p_q)
        } else {
            b16(&geteilt)
        };
        let mut erwartet = vec![(9, b16(&r))];
        if mit_norm == 1 {
            erwartet.push((13, b16(&normiert)));
        }
        f.push(Kernprobe::eins(
            format!("Residual und Norm, Gemisch {misch}, Norm {mit_norm}, schnell {schnell}"),
            Allgemein::ResidualNorm,
            vec![
                b16(&a),
                fa.clone(),
                facc.clone(),
                b_puffer,
                b32(&gewichte),
                geteilt_puffer,
                b16(&tor_roh),
                b16(&sig),
                fo.clone(),
                vec![0u8; n * 2],
                b8(&gamma),
                gs.clone(),
                b16(&rsqrt),
                vec![0u8; n * 2],
                vec![0u8; 8],
                vec![0u8; 8],
                b8(&teil_abst),
            ],
            vec![
                n as i32,
                misch,
                k as i32,
                i32::from(frac),
                i32::from(tor_frac),
                sig.len() as i32,
                i32::from(versatz),
                i32::from(sig_ein),
                i32::from(sig_aus),
                mit_norm,
                rsqrt.len() as i32,
                i32::from(lut_ein),
                i32::from(lut_aus),
                crate::rmsnorm::inv_n_q20(n) as i32,
                i32::from(aus_frac),
                if schnell { bezug } else { -1 },
                2,
            ],
            // Mehrere Fadengruppen: Die letzte rechnet die Norm.
            (n.div_ceil(256) as u32, 1),
            (256, 1),
            erwartet,
        ));
    }
}

/// Der Zustand in Spaltenbloecken und sein Ausgang: der Fall der
/// Selbstpruefung ([`super::pruefung::zustandsfall`]), drei Token
/// nacheinander, je Token beide Kerne; gegen `schritte_fenster`, die getorte
/// Norm und `silu_produkt` der CPU, dazu der Zustand am Ende.
fn zustand_spalten_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    zustand_spalten_proben_art(z, f, false);
}

/// Wie oben; mit `sigmoid` der Ausgang mit Sigmoid-Tor (`myl_zustand_aus_sig`,
/// gegen `torfaktor(z) * normiert` mit einer Rundung, wie die Laufzeit es bei
/// `zustandstor_sigmoid` rechnet).
fn zustand_spalten_proben_art(z: &mut Zufall, f: &mut Vec<Kernprobe>, sigmoid: bool) {
    use crate::zustandsschicht as zk;
    let zf = super::pruefung::zustandsfall();
    let (koepfe, sd, wd) = (zf.koepfe, zf.sd, zf.wd);
    let (erwartet, ende) = zf.erwartet();
    let rsqrt = tafel(z, 1024);
    let silu = tafel(z, 4096);
    let (lut_ein, lut_aus, eps, zwischen, z_frac, norm_aus) =
        (14u8, 13u8, 1_099_511i64, 12u8, 11u8, 10u8);
    let (silu_ein, silu_versatz, silu_aus) = (8u8, 2048i16, 12u8);
    let gamma: Vec<i8> = (0..wd).map(|_| z.naechste() as i8).collect();
    let gs: Vec<u8> = (0..wd).map(|_| z.bereich(0, 6) as u8).collect();
    let tore: Vec<Vec<i16>> = (0..zf.schritte.len())
        .map(|_| werte(z, koepfe * wd, 32767))
        .collect();
    let mut puffer: Vec<Vec<u8>> = vec![
        zf.anfang
            .iter()
            .flat_map(|s| s.werte().iter().flat_map(|w| w.to_le_bytes()))
            .collect(),
        vec![0u8; koepfe * wd * 16],
        b8(&gamma),
        gs.clone(),
        b16(&rsqrt),
        b16(&silu),
        b32(&[i32::from(z_frac), i32::from(zwischen), i32::from(norm_aus)]),
        vec![0u8; koepfe * 4],
    ];
    let mut schritte = Vec::new();
    let mut ziele = Vec::new();
    for (t, ((q, k, v, g, beta), (aus, fracs))) in zf.schritte.iter().zip(&erwartet).enumerate() {
        let basis = puffer.len();
        puffer.extend([
            b16(q),
            b16(k),
            b16(v),
            b64(g),
            b16(beta),
            b16(&tore[t]),
            vec![0u8; koepfe * wd * 2],
        ]);
        schritte.push(Kernschritt {
            kern: Allgemein::ZustandSpalten,
            adressen: vec![0, basis, basis + 1, basis + 2, basis + 3, basis + 4, 1],
            zahlen: vec![
                sd as i32,
                wd as i32,
                zf.faecher as i32,
                zk::ZERFALL_FRAC as i32,
                (zk::ZUSTAND_FRAC + zk::NORM_FRAC - zk::INTERN_FRAC) as i32,
                (zk::INTERN_FRAC - zk::WERT_FRAC) as i32,
                zk::WERT_FRAC as i32,
                (zk::ZUSTAND_FRAC - zk::NORM_FRAC - zk::INTERN_FRAC) as i32,
            ],
            gitter: (koepfe as u32, (wd / 32) as u32),
            gruppe: (32, 16),
            z: 1,
        });
        schritte.push(Kernschritt {
            kern: if sigmoid {
                Allgemein::ZustandAusSig
            } else {
                Allgemein::ZustandAus
            },
            adressen: vec![1, basis + 5, 2, 3, 4, 5, 6, basis + 6, 7],
            zahlen: vec![
                wd as i32,
                (zk::ZUSTAND_FRAC + zk::NORM_FRAC) as i32,
                rsqrt.len() as i32,
                i32::from(lut_ein),
                i32::from(lut_aus),
                crate::rmsnorm::inv_n_q20(wd) as i32,
                eps as i32,
                silu.len() as i32,
                i32::from(silu_ein),
                i32::from(silu_versatz),
                i32::from(silu_aus),
            ],
            gitter: (koepfe as u32, 1),
            gruppe: (128, 1),
            z: 1,
        });
        let mut getort = Vec::with_capacity(koepfe * wd);
        for h in 0..koepfe {
            let normiert = crate::rmsnorm::rmsnorm_i16_mit_eps(
                &aus[h * wd..(h + 1) * wd],
                &vec![fracs[h]; wd],
                &gamma,
                &gs,
                &rsqrt,
                lut_ein,
                lut_aus,
                crate::rmsnorm::inv_n_q20(wd),
                zwischen,
                eps,
            );
            if sigmoid {
                getort.extend(tore[t][h * wd..(h + 1) * wd].iter().zip(&normiert).map(
                    |(&g, &n)| {
                        let fk = crate::integer_math::torfaktor(
                            g,
                            z_frac,
                            &silu,
                            silu_versatz,
                            silu_ein,
                            silu_aus,
                        );
                        crate::fixed_point::clamp_i16_from_i64(crate::fixed_point::rescale_i64(
                            i64::from(n) * fk,
                            zwischen + silu_aus,
                            norm_aus,
                        ))
                    },
                ));
                continue;
            }
            getort.extend(crate::mlp::silu_produkt(
                &tore[t][h * wd..(h + 1) * wd],
                &normiert,
                &silu,
                z_frac,
                zwischen,
                norm_aus,
                silu_ein,
                silu_versatz,
                silu_aus,
            ));
        }
        ziele.push((basis + 6, b16(&getort)));
    }
    ziele.push((
        0,
        ende.iter()
            .flat_map(|s| s.werte().iter().flat_map(|w| w.to_le_bytes()))
            .collect(),
    ));
    f.push(Kernprobe {
        name: if sigmoid {
            "Zustand in Spaltenbloecken, Ausgang mit Sigmoid-Tor".into()
        } else {
            "Zustand in Spaltenbloecken und Ausgang".into()
        },
        puffer,
        schritte,
        erwartet: ziele,
        adressen: Vec::new(),
    });
}

/// Die Vorbereitung der Zustandsschicht in einem Start: vier
/// Schluesselkoepfe zu 40, acht Wertkoepfe zu 50 (zwei Bloecke Wertkanaele mit
/// Rest); gegen Faltung, Einheitslaenge, Tore und Wertskala der CPU, dazu das
/// Fenster danach.
fn zustand_vorbereiten_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::faltung::{Faltungsfenster, KERN};
    let (sk, sd, wk, wd) = (4usize, 40usize, 8usize, 50usize);
    let kb = sk * sd;
    let c = 2 * kb + wk * wd;
    let sig = tafel(z, 4096);
    let rsqrt = tafel(z, 1024);
    let (versatz, sig_ein, sig_aus, qkv_frac, lut_ein, lut_aus, norm_frac) =
        (2048i16, 8u8, 15u8, 10u8, 14u8, 13u8, 12u8);
    let gewicht: Vec<i8> = (0..c * KERN).map(|_| z.naechste() as i8).collect();
    let w_schieb: Vec<u8> = (0..c).map(|_| z.bereich(3, 9) as u8).collect();
    let aus_fracs: Vec<u8> = (0..c).map(|_| z.bereich(8, 14) as u8).collect();
    let alt = werte(z, c * (KERN - 1), 32767);
    let x = werte(z, c, 32767);
    let v_fin: Vec<u8> = aus_fracs[2 * kb..].to_vec();
    let mut fenster = Faltungsfenster::leer(c, KERN);
    for k in 0..c {
        for j in 0..KERN - 1 {
            fenster.set(k, j, alt[k * (KERN - 1) + j]);
        }
    }
    let gefaltet = crate::faltung::schritte_fenster(
        &mut fenster,
        &[&x],
        &gewicht,
        &w_schieb,
        qkv_frac,
        &sig,
        versatz,
        sig_ein,
        sig_aus,
        &aus_fracs,
        1,
    )
    .pop()
    .expect("ein Token");
    let neu: Vec<i16> = (0..c)
        .flat_map(|k| (0..KERN - 1).map(move |j| (k, j)))
        .map(|(k, j)| fenster.get(k, j))
        .collect();
    let einheit = |teil: &[i16], fracs: &[u8], inv: i64| -> Vec<i16> {
        (0..sk)
            .flat_map(|h| {
                crate::rmsnorm::rmsnorm_i16(
                    &teil[h * sd..(h + 1) * sd],
                    &fracs[h * sd..(h + 1) * sd],
                    &vec![1i8; sd],
                    &vec![0u8; sd],
                    &rsqrt,
                    lut_ein,
                    lut_aus,
                    inv,
                    norm_frac,
                )
            })
            .collect()
    };
    let qn = einheit(&gefaltet[..kb], &aus_fracs[..kb], (sd as i64) << 20);
    let kn = einheit(&gefaltet[kb..2 * kb], &aus_fracs[kb..2 * kb], 1 << 20);
    let wf = crate::zustandsschicht::WERT_FRAC as u8;
    let vw: Vec<i16> = gefaltet[2 * kb..]
        .iter()
        .zip(&v_fin)
        .map(|(&g, &fr)| {
            crate::fixed_point::clamp_i16_from_i64(crate::fixed_point::rescale_i64(
                i64::from(g),
                fr,
                wf,
            ))
        })
        .collect();
    let softplus_rest: Vec<i32> = (0..3000)
        .map(|i| (3000 - i) * 37 + z.bereich(0, 5) as i32)
        .collect();
    let zerfall_exp: Vec<i32> = (0..48).map(|i| (1i32 << 28) >> (i / 3) as u32).collect();
    let dt_bias = werte(z, wk, 4000);
    let dt_s: Vec<u8> = (0..wk).map(|_| z.bereich(8, 12) as u8).collect();
    let exp_a: Vec<i16> = (0..wk).map(|_| z.bereich(1, 30000) as i16).collect();
    let exp_s: Vec<u8> = (0..wk).map(|_| z.bereich(12, 18) as u8).collect();
    let b_roh = werte(z, wk, 32767);
    let a_roh = werte(z, wk, 32767);
    let tore = crate::zustandsschicht::Zustandstore {
        sigmoid_lut: &sig,
        sigmoid_versatz: versatz,
        sigmoid_ein_frac: sig_ein,
        sigmoid_aus_frac: sig_aus,
        b_frac: 10,
        a_frac: 11,
        softplus_rest: &softplus_rest,
        softplus_ein_frac: 8,
        softplus_aus_frac: 20,
        zerfall_exp: &zerfall_exp,
        zerfall_raster_frac: 4,
        zerfall_aus_frac: 16,
        dt_bias: &dt_bias,
        dt_bias_shifts: &dt_s,
        exp_a: &exp_a,
        exp_a_shifts: &exp_s,
    };
    let torwerte: Vec<crate::zustandsschicht::Torwerte> =
        (0..wk).map(|h| tore.werte(h, b_roh[h], a_roh[h])).collect();
    let beta: Vec<i16> = torwerte.iter().map(|t| t.beta).collect();
    let g: Vec<i64> = torwerte.iter().map(|t| t.g).collect();
    let xs32 = |v: &[u8]| -> Vec<i32> { v.iter().map(|&x| i32::from(x)).collect() };
    let zahlen = vec![
        c as i32,
        i32::from(qkv_frac),
        sig.len() as i32,
        i32::from(versatz),
        i32::from(sig_ein),
        i32::from(sig_aus),
        sk as i32,
        sd as i32,
        wk as i32,
        rsqrt.len() as i32,
        i32::from(lut_ein),
        i32::from(lut_aus),
        i32::from(norm_frac),
        softplus_rest.len() as i32,
        8,
        20,
        zerfall_exp.len() as i32,
        4,
        16,
        i32::from(wf),
        10,
        11,
    ];
    let vbloecke = (wk * wd).div_ceil(256);
    f.push(Kernprobe::eins(
        "Vorbereitung der Zustandsschicht".into(),
        Allgemein::ZustandVorbereiten,
        vec![
            b8(&gewicht),
            w_schieb,
            aus_fracs.clone(),
            b16(&sig),
            b16(&alt),
            b16(&x),
            b32(&xs32(&aus_fracs[..kb])),
            b32(&xs32(&aus_fracs[kb..2 * kb])),
            b8(&vec![1i8; sd]),
            vec![0u8; sd],
            b16(&rsqrt),
            vec![0u8; kb * 2],
            vec![0u8; kb * 2],
            v_fin,
            vec![0u8; wk * wd * 2],
            b16(&b_roh),
            b16(&a_roh),
            b32(&softplus_rest),
            b32(&zerfall_exp),
            b16(&dt_bias),
            dt_s,
            b16(&exp_a),
            exp_s,
            vec![0u8; wk * 2],
            vec![0u8; wk * 8],
            b32(&zahlen),
        ],
        Vec::new(),
        ((2 * sk + vbloecke + 1) as u32, 1),
        (256, 1),
        vec![
            (11, b16(&qn)),
            (12, b16(&kn)),
            (14, b16(&vw)),
            (23, b16(&beta)),
            (24, b64(&g)),
            (4, b16(&neu)),
        ],
    ));
}

/// Die Vorbereitung der Aufmerksamkeit: vier Abfragekoepfe (verschraenkt mit
/// dem Tor), zwei KV-Koepfe, 64 Werte je Kopf, halbe Drehbreite 16, Position
/// 5 von 8; gegen q/k-Norm, RoPE und das Ablegen der CPU.
fn achtung_vorbereiten_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (koepfe, kv, d, q_zeile, halb, pos, kap) =
        (4usize, 2usize, 64usize, 128usize, 16usize, 5usize, 8usize);
    let (q_frac, k_frac, q_out, k_out, rope_frac, lut_ein, lut_aus) =
        (11u8, 12u8, 13u8, 12u8, 14u8, 14u8, 13u8);
    let rsqrt = tafel(z, 1024);
    let qr = werte(z, koepfe * q_zeile, 32767);
    let kr = werte(z, kv * d, 32767);
    let vr = werte(z, kv * d, 32767);
    let qg: Vec<i8> = (0..d).map(|_| z.naechste() as i8).collect();
    let qgs: Vec<u8> = (0..d).map(|_| z.bereich(0, 6) as u8).collect();
    let kg: Vec<i8> = (0..d).map(|_| z.naechste() as i8).collect();
    let kgs: Vec<u8> = (0..d).map(|_| z.bereich(0, 6) as u8).collect();
    let cos = werte(z, 10 * halb, 32767);
    let sin = werte(z, 10 * halb, 32767);
    let kc_vorher = werte(z, kv * kap * d, 32767);
    let vc_vorher = werte(z, kv * kap * d, 32767);
    let inv = crate::rmsnorm::inv_n_q20(d);
    let vor = |x: &[i16], g: &[i8], gs: &[u8], fr: u8, aus: u8| -> Vec<i16> {
        let n =
            crate::rmsnorm::rmsnorm_i16(x, &vec![fr; d], g, gs, &rsqrt, lut_ein, lut_aus, inv, aus);
        crate::rope::rotate_half_split_i16(
            &n,
            &cos[pos * halb..(pos + 1) * halb],
            &sin[pos * halb..(pos + 1) * halb],
            rope_frac,
        )
    };
    let qn: Vec<i16> = (0..koepfe)
        .flat_map(|h| vor(&qr[h * q_zeile..h * q_zeile + d], &qg, &qgs, q_frac, q_out))
        .collect();
    let mut kc = kc_vorher.clone();
    let mut vc = vc_vorher.clone();
    let mut ablage = vec![0i16; 2 * kv * d];
    for h in 0..kv {
        let k = vor(&kr[h * d..(h + 1) * d], &kg, &kgs, k_frac, k_out);
        let stelle = h * kap * d + pos * d;
        kc[stelle..stelle + d].copy_from_slice(&k);
        vc[stelle..stelle + d].copy_from_slice(&vr[h * d..(h + 1) * d]);
        ablage[h * d..(h + 1) * d].copy_from_slice(&k);
        ablage[(kv + h) * d..(kv + h + 1) * d].copy_from_slice(&vr[h * d..(h + 1) * d]);
    }
    f.push(Kernprobe::eins(
        "Vorbereitung der Aufmerksamkeit".into(),
        Allgemein::AchtungVorbereiten,
        vec![
            b16(&qr),
            b16(&kr),
            b16(&vr),
            b8(&qg),
            qgs,
            b8(&kg),
            kgs,
            b16(&rsqrt),
            b16(&cos),
            b16(&sin),
            vec![0u8; koepfe * d * 2],
            b16(&kc_vorher),
            b16(&vc_vorher),
            vec![0u8; 2 * kv * d * 2],
        ],
        vec![
            koepfe as i32,
            kv as i32,
            d as i32,
            q_zeile as i32,
            i32::from(q_frac),
            i32::from(k_frac),
            i32::from(q_out),
            i32::from(k_out),
            halb as i32,
            pos as i32,
            i32::from(rope_frac),
            kap as i32,
            rsqrt.len() as i32,
            i32::from(lut_ein),
            i32::from(lut_aus),
            inv as i32,
        ],
        ((koepfe + kv) as u32, 1),
        (256, 1),
        vec![
            (10, b16(&qn)),
            (11, b16(&kc)),
            (12, b16(&vc)),
            (13, b16(&ablage)),
        ],
    ));
}

/// Der Anteil einer Karte am Gemisch: acht Plaetze, Anteil 1 von 2.
fn mischen_teil_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (n, k, teil, teile) = (1000usize, 8usize, 1usize, 2usize);
    let eigene: Vec<Vec<i16>> = (0..k / teile).map(|_| werte(z, n, 32767)).collect();
    let gewichte: Vec<i32> = (0..k).map(|_| z.bereich(1, 9000) as i32).collect();
    let soll: Vec<i64> = (0..n)
        .map(|i| {
            (0..k / teile)
                .map(|jj| i64::from(eigene[jj][i]) * i64::from(gewichte[jj * teile + teil]))
                .sum()
        })
        .collect();
    let i64b = |v: &[i64]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    f.push(Kernprobe::eins(
        "Anteil am Gemisch".into(),
        Allgemein::MischenTeil,
        vec![
            b16(&eigene.concat()),
            b32(&gewichte),
            vec![0u8; n * 8],
            vec![0u8; n * 8],
        ],
        vec![n as i32, k as i32, teil as i32, teile as i32],
        (ganz(n.div_ceil(256)), 1),
        (256, 1),
        vec![(2, i64b(&soll)), (3, i64b(&soll))],
    ));
}

/// **Der Sammelkern mit Spaltenteilung** (Merkbit 0x1000): int8 mit
/// 37 x 1000 (250 Woerter, also ein Rest hinter den 128 Faeden der Gruppe)
/// umskaliert, 5 x 2056 als Teilsumme an zwei Ziele (0x100) und dahinter ein
/// Auftrag ohne Merkbit (70 x 224), damit die Fadengruppen hinter den
/// geteilten Zeilen stimmen. Erwartung: `dot_i8_i16` und Umskalieren.
fn sammel_spalten_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use super::Sammelauftrag;
    use crate::fixed_point::{clamp_i16_from_i64, rshift_round_i64};
    let umsk = |w: i64, a: i8| -> i16 {
        let v = if a < 0 {
            ((w as u64) << (-(a as i32))) as i64
        } else {
            rshift_round_i64(w, a as u8)
        };
        clamp_i16_from_i64(v)
    };
    let mut daten = |zeilen: usize, spalten: usize| {
        let w: Vec<i8> = (0..zeilen * spalten).map(|_| z.naechste() as i8).collect();
        let mut x = werte(z, spalten, 32767);
        x[0] = i16::MIN;
        x[1] = i16::MAX;
        let a: Vec<i8> = (0..zeilen).map(|_| z.bereich(-3, 20) as i8).collect();
        let summen: Vec<i64> = (0..zeilen)
            .map(|r| crate::dot::dot_i8_i16(&w[r * spalten..(r + 1) * spalten], &x))
            .collect();
        (w, x, a, summen)
    };
    let (za, sa) = (37usize, 1000usize);
    let (zb, sb) = (5usize, 2056usize);
    let (zc, sc) = (70usize, 224usize);
    let (wa, xa, aa, suma) = daten(za, sa);
    let (wb, xb, _, sumb) = daten(zb, sb);
    let (wc, xc, ac, sumc) = daten(zc, sc);
    let solla: Vec<i16> = suma.iter().zip(&aa).map(|(s, a)| umsk(*s, *a)).collect();
    let sollc: Vec<i16> = sumc.iter().zip(&ac).map(|(s, a)| umsk(*s, *a)).collect();
    let arten = [0x1000, 0x1000 | 0x100, 0];
    let masse = [(za, sa), (zb, sb), (zc, sc)];
    let mut block0 = 0usize;
    let mut roh = vec![0u8; 3 * Sammelauftrag::BYTES];
    for ((art, (zeilen, spalten)), ziel) in arten
        .iter()
        .zip(masse)
        .zip(roh.as_chunks_mut::<{ Sammelauftrag::BYTES }>().0)
    {
        Sammelauftrag {
            w: 0,
            hilf: 0,
            x: 0,
            abstaende: 0,
            aus: 0,
            zeilen: zeilen as i32,
            spalten: spalten as i32,
            art: *art,
            block0: block0 as i32,
        }
        .schreiben(ziel);
        block0 += zeilen.div_ceil(super::treiber::sammel_zeilen(*art, spalten));
    }
    assert_eq!(
        block0,
        za + zb + zc.div_ceil(super::treiber::sammel_zeilen(0, sc))
    );
    let i64b = |v: &[i64]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let bb = Sammelauftrag::BYTES;
    f.push(Kernprobe {
        name: "Sammelkern mit Spaltenteilung".into(),
        puffer: vec![
            roh,
            b8(&wa),
            b16(&xa),
            b8(&aa),
            vec![0u8; za * 2],
            b8(&wb),
            b16(&xb),
            vec![0u8; zb * 8],
            vec![0u8; zb * 8],
            b8(&wc),
            b16(&xc),
            b8(&ac),
            vec![0u8; zc * 2],
        ],
        schritte: vec![Kernschritt {
            kern: Allgemein::Sammel,
            adressen: vec![0],
            zahlen: vec![3, block0 as i32],
            gitter: (block0 as u32, 1),
            gruppe: (32, super::treiber::SAMMEL_Y),
            z: 1,
        }],
        erwartet: vec![
            (4, b16(&solla)),
            (7, i64b(&sumb)),
            (8, i64b(&sumb)),
            (12, b16(&sollc)),
        ],
        adressen: vec![
            (0, 0, 1, 0),
            (0, 16, 2, 0),
            (0, 24, 3, 0),
            (0, 32, 4, 0),
            (0, bb, 5, 0),
            (0, bb + 16, 6, 0),
            (0, bb + 24, 8, 0),
            (0, bb + 32, 7, 0),
            (0, 2 * bb, 9, 0),
            (0, 2 * bb + 16, 10, 0),
            (0, 2 * bb + 24, 11, 0),
            (0, 2 * bb + 32, 12, 0),
        ],
    });
}

/// **Die N-Gramm-Ebene auf der Karte** (`myl_ngramm_tor`,
/// `myl_ngramm_faltung`): 4 Stroeme zu 300 (die letzte Fadengruppe nicht
/// voll), je ein Strom mit g null, sicher negativ und sicher positiv;
/// gegen `vierstrom::vorzeichenwurzel`, `sigmoid_nachschlagen`,
/// `Abstandsfaltung::schritt` (Puffer vorher gefuellt, nachher verglichen) und
/// `silu_zerlegt`, wie `IntegerModel::ngramm_addieren` sie zusammensetzt.
fn ngramm_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::fixed_point::{clamp_i16_from_i64, rescale_i64, rshift_round_i64};
    use crate::vierstrom::{kehrwert_vierte_wurzel_q16, vorzeichenwurzel, Abstandsfaltung};
    let (h, stroeme) = (300usize, 4usize);
    let c_n = h * stroeme;
    let lut = tafel(z, 4096);
    let (versatz, sig_ein, sig_aus) = (2048i16, 8u8, 15u8);
    // Das Tor: einmal wie im Modell, einmal mit kleinen Werten, g_frac 48
    // und c_q16 = i32::MAX, damit ein Runden der Wurzel um eins im Ergebnis
    // ankommt (mit c_q16 um 2^14 verschluckt es der Shift um 32 fast immer)
    // und dom im Bereich der Tafel liegt.
    for (grenze, g_frac, c_q16, name) in [
        (
            32767i64,
            25u32,
            kehrwert_vierte_wurzel_q16(h as u64),
            "wie im Modell",
        ),
        (60, 48, i32::MAX as u64, "Runden der Wurzel"),
    ] {
        // Strom 0 zufaellig, 1 null, 2 sicher negativ (kn = -qn), 3 sicher positiv.
        // `werte` streut Extreme ein; der kleine Fall braucht Werte ohne sie.
        let klein = |z: &mut Zufall| -> Vec<i16> {
            (0..c_n)
                .map(|_| z.bereich(-grenze, grenze) as i16)
                .collect()
        };
        let (mut kn, qn) = if grenze < 1000 {
            (klein(z), klein(z))
        } else {
            (werte(z, c_n, grenze), werte(z, c_n, grenze))
        };
        for j in 0..h {
            kn[h + j] = 0;
            kn[2 * h + j] = qn[2 * h + j].saturating_neg();
            kn[3 * h + j] = qn[3 * h + j];
        }
        let v = werte(z, h, 32767);
        let mut gv = Vec::with_capacity(c_n);
        for s in 0..stroeme {
            let r = s * h..(s + 1) * h;
            let g: i128 = kn[r.clone()]
                .iter()
                .zip(&qn[r])
                .map(|(&a, &b)| i128::from(a) * i128::from(b))
                .sum();
            let dom = vorzeichenwurzel(g, g_frac, c_q16, u32::from(sig_ein));
            let sig =
                crate::integer_math::sigmoid_nachschlagen(dom, &lut, versatz, sig_ein, sig_aus);
            gv.extend(
                v.iter()
                    .map(|&w| clamp_i16_from_i64(rshift_round_i64(sig * i64::from(w), sig_aus))),
            );
        }
        f.push(Kernprobe::eins(
            format!("N-Gramm: Tor je Strom, {name}"),
            Allgemein::NgrammTor,
            vec![b16(&kn), b16(&qn), b16(&v), b16(&lut), vec![0u8; c_n * 2]],
            vec![
                h as i32,
                g_frac as i32,
                c_q16 as i32,
                lut.len() as i32,
                i32::from(versatz),
                i32::from(sig_ein),
                i32::from(sig_aus),
            ],
            (stroeme as u32, 1),
            (1024, 1),
            vec![(4, b16(&gv))],
        ));
    }
    // Die Faltung und die Summe.
    let (kern, abstand) = (4usize, 3usize);
    let (n_frac, faltung_frac, wert_frac) = (12u8, 10u8, 11u8);
    let n = werte(z, c_n, 32767);
    let gewichte: Vec<i8> = (0..c_n * kern).map(|_| z.naechste() as i8).collect();
    let shifts: Vec<u8> = (0..c_n).map(|_| z.bereich(0, 6) as u8).collect();
    let mut faltung = Abstandsfaltung::leer(c_n, kern, abstand);
    let vorher = werte(z, faltung.verlauf().len(), 32767);
    faltung.verlauf_setzen(&vorher);
    let x = werte(z, c_n, 32767);
    let ein_fracs: Vec<u8> = (0..c_n).map(|_| z.bereich(8, 14) as u8).collect();
    let gv2 = werte(z, c_n, 32767);
    let ziel: Vec<u8> = (0..c_n).map(|_| z.bereich(8, 14) as u8).collect();
    let gefaltet = faltung.schritt(&n, n_frac, &gewichte, &shifts, faltung_frac);
    let neu: Vec<i16> = (0..c_n)
        .map(|c| {
            let fz = ein_fracs[c].max(wert_frac).max(faltung_frac).max(ziel[c]);
            let a = crate::integer_math::silu_zerlegt(
                gefaltet[c],
                faltung_frac,
                &lut,
                versatz,
                sig_ein,
                sig_aus,
                fz,
            );
            let summe = (i64::from(x[c]) << (fz - ein_fracs[c]))
                + (i64::from(gv2[c]) << (fz - wert_frac))
                + a;
            clamp_i16_from_i64(rescale_i64(summe, fz, ziel[c]))
        })
        .collect();
    f.push(Kernprobe::eins(
        "N-Gramm: Faltung mit Abstand und Summe".into(),
        Allgemein::NgrammFaltung,
        vec![
            b16(&n),
            b8(&gewichte),
            shifts.clone(),
            b16(&vorher),
            b16(&x),
            ein_fracs.clone(),
            b16(&gv2),
            ziel.clone(),
            b16(&lut),
            vec![0u8; c_n * 2],
        ],
        vec![
            c_n as i32,
            kern as i32,
            abstand as i32,
            i32::from(n_frac),
            i32::from(faltung_frac),
            i32::from(wert_frac),
            lut.len() as i32,
            i32::from(versatz),
            i32::from(sig_ein),
            i32::from(sig_aus),
        ],
        (c_n.div_ceil(256) as u32, 1),
        (256, 1),
        vec![(9, b16(&neu)), (3, b16(faltung.verlauf()))],
    ));
    // Drei Token nacheinander auf demselben Puffer (daraus macht
    // `folge_proben` einen Start fuer alle, `myl_ngramm_faltung_folge`).
    let mut faltung3 = Abstandsfaltung::leer(c_n, kern, abstand);
    let vorher3 = werte(z, faltung3.verlauf().len(), 32767);
    faltung3.verlauf_setzen(&vorher3);
    let mut puffer = vec![
        b8(&gewichte),
        shifts.clone(),
        b16(&vorher3),
        ein_fracs.clone(),
        ziel.clone(),
        b16(&lut),
    ];
    let mut schritte = Vec::new();
    let mut erwartet = Vec::new();
    for _ in 0..3 {
        let n3 = werte(z, c_n, 32767);
        let x3 = werte(z, c_n, 32767);
        let gv3 = werte(z, c_n, 32767);
        let gefaltet = faltung3.schritt(&n3, n_frac, &gewichte, &shifts, faltung_frac);
        let neu3: Vec<i16> = (0..c_n)
            .map(|c| {
                let fz = ein_fracs[c].max(wert_frac).max(faltung_frac).max(ziel[c]);
                let a = crate::integer_math::silu_zerlegt(
                    gefaltet[c],
                    faltung_frac,
                    &lut,
                    versatz,
                    sig_ein,
                    sig_aus,
                    fz,
                );
                let summe = (i64::from(x3[c]) << (fz - ein_fracs[c]))
                    + (i64::from(gv3[c]) << (fz - wert_frac))
                    + a;
                clamp_i16_from_i64(rescale_i64(summe, fz, ziel[c]))
            })
            .collect();
        let b = puffer.len();
        puffer.extend([b16(&n3), b16(&x3), b16(&gv3), vec![0u8; c_n * 2]]);
        schritte.push(Kernschritt {
            kern: Allgemein::NgrammFaltung,
            adressen: vec![b, 0, 1, 2, b + 1, 3, b + 2, 4, 5, b + 3],
            zahlen: vec![
                c_n as i32,
                kern as i32,
                abstand as i32,
                i32::from(n_frac),
                i32::from(faltung_frac),
                i32::from(wert_frac),
                lut.len() as i32,
                i32::from(versatz),
                i32::from(sig_ein),
                i32::from(sig_aus),
            ],
            gitter: (c_n.div_ceil(256) as u32, 1),
            gruppe: (256, 1),
            z: 1,
        });
        erwartet.push((b + 3, b16(&neu3)));
    }
    erwartet.push((2, b16(faltung3.verlauf())));
    f.push(Kernprobe {
        name: "N-Gramm: Faltung ueber drei Token".into(),
        puffer,
        schritte,
        erwartet,
        adressen: Vec::new(),
    });
}

/// **Der Sammelkern mit SiLU nach dem Schreiben** (Merkbit 0x2000): int8
/// 40 x 300 (Zeile je Warp) und 6 x 2048 mit Spaltenteilung (0x1000), beide
/// mit derselben Tafel der Parameter, dahinter ein Auftrag ohne Merkbit
/// (10 x 224). Erwartung: `dot_i8_i16`, Umskalieren auf int16, dann
/// `silu_zerlegt` wie `myl_strom_silu`.
fn sammel_silu_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use super::Sammelauftrag;
    use crate::fixed_point::{clamp_i16_from_i64, rshift_round_i64};
    let umsk = |w: i64, a: i8| -> i16 {
        let v = if a < 0 {
            ((w as u64) << (-(a as i32))) as i64
        } else {
            rshift_round_i64(w, a as u8)
        };
        clamp_i16_from_i64(v)
    };
    let lut = tafel(z, 4096);
    let (versatz, sig_ein, sig_aus) = (2048i16, 8u8, 15u8);
    let (ein_frac, aus_frac) = (13u8, 12u8);
    let silu = |d: i16| {
        clamp_i16_from_i64(crate::integer_math::silu_zerlegt(
            i64::from(d),
            ein_frac,
            &lut,
            versatz,
            sig_ein,
            sig_aus,
            aus_frac,
        ))
    };
    let mut daten = |zeilen: usize, spalten: usize| {
        let w: Vec<i8> = (0..zeilen * spalten).map(|_| z.naechste() as i8).collect();
        let mut x = werte(z, spalten, 32767);
        x[0] = i16::MIN;
        x[1] = i16::MAX;
        let a: Vec<i8> = (0..zeilen).map(|_| z.bereich(-3, 20) as i8).collect();
        let d: Vec<i16> = (0..zeilen)
            .map(|r| {
                umsk(
                    crate::dot::dot_i8_i16(&w[r * spalten..(r + 1) * spalten], &x),
                    a[r],
                )
            })
            .collect();
        (w, x, a, d)
    };
    let masse = [(40usize, 300usize), (6, 2048), (10, 224)];
    let arten = [0x2000, 0x2000 | 0x1000, 0];
    let (wa, xa, aa, da) = daten(masse[0].0, masse[0].1);
    let (wb, xb, ab, db) = daten(masse[1].0, masse[1].1);
    let (wc, xc, ac, dc) = daten(masse[2].0, masse[2].1);
    let solla: Vec<i16> = da.iter().map(|&d| silu(d)).collect();
    let sollb: Vec<i16> = db.iter().map(|&d| silu(d)).collect();
    let mut block0 = 0usize;
    let mut roh = vec![0u8; 3 * Sammelauftrag::BYTES];
    for ((art, (zeilen, spalten)), ziel) in arten
        .iter()
        .zip(masse)
        .zip(roh.as_chunks_mut::<{ Sammelauftrag::BYTES }>().0)
    {
        Sammelauftrag {
            w: 0,
            hilf: 0,
            x: 0,
            abstaende: 0,
            aus: 0,
            zeilen: zeilen as i32,
            spalten: spalten as i32,
            art: *art,
            block0: block0 as i32,
        }
        .schreiben(ziel);
        block0 += zeilen.div_ceil(super::treiber::sammel_zeilen(*art, spalten));
    }
    // Die Tafel der Parameter: Adresse der Sigmoid, dann sechs int32.
    let mut param = vec![0u8; 8];
    for v in [
        i32::from(ein_frac),
        lut.len() as i32,
        i32::from(versatz),
        i32::from(sig_ein),
        i32::from(sig_aus),
        i32::from(aus_frac),
    ] {
        param.extend(v.to_le_bytes());
    }
    let bb = Sammelauftrag::BYTES;
    f.push(Kernprobe {
        name: "Sammelkern mit SiLU nach dem Schreiben".into(),
        puffer: vec![
            roh,
            b8(&wa),
            b16(&xa),
            b8(&aa),
            vec![0u8; masse[0].0 * 2],
            b8(&wb),
            b16(&xb),
            b8(&ab),
            vec![0u8; masse[1].0 * 2],
            param,
            b16(&lut),
            b8(&wc),
            b16(&xc),
            b8(&ac),
            vec![0u8; masse[2].0 * 2],
        ],
        schritte: vec![Kernschritt {
            kern: Allgemein::Sammel,
            adressen: vec![0],
            zahlen: vec![3, block0 as i32],
            gitter: (block0 as u32, 1),
            gruppe: (32, super::treiber::SAMMEL_Y),
            z: 1,
        }],
        erwartet: vec![(4, b16(&solla)), (8, b16(&sollb)), (14, b16(&dc))],
        adressen: vec![
            (0, 0, 1, 0),
            (0, 8, 9, 0),
            (0, 16, 2, 0),
            (0, 24, 3, 0),
            (0, 32, 4, 0),
            (0, bb, 5, 0),
            (0, bb + 8, 9, 0),
            (0, bb + 16, 6, 0),
            (0, bb + 24, 7, 0),
            (0, bb + 32, 8, 0),
            (9, 0, 10, 0),
            (0, 2 * bb, 11, 0),
            (0, 2 * bb + 16, 12, 0),
            (0, 2 * bb + 24, 13, 0),
            (0, 2 * bb + 32, 14, 0),
        ],
    });
}

/// Der Sammelkern mit Teilsummen: int8 (70 x 200) und vier Bit (40 x 256),
/// die rohe Summe je Zeile an zwei Ziele.
fn sammel_teilsummen_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use super::Sammelauftrag;
    let (z8, s8, z4, s4) = (70usize, 200usize, 40usize, 256usize);
    let w8: Vec<i8> = (0..z8 * s8).map(|_| z.naechste() as i8).collect();
    let x8 = werte(z, s8, 32767);
    // Je Gruppe zu 128 Werten a * q + b mit 16 Stufen, wie `packen` es verlangt.
    let mut w4: Vec<i8> = Vec::with_capacity(z4 * s4);
    for _ in 0..z4 * s4 / crate::vierbit::GRUPPE {
        let schritt = z.bereich(1, 7);
        let versatz = z.bereich(-120, 127 - 15 * schritt);
        w4.extend(
            (0..crate::vierbit::GRUPPE).map(|_| (versatz + schritt * z.bereich(0, 15)) as i8),
        );
    }
    let gepackt = crate::vierbit::packen(&w4, s4).expect("packen");
    let x4 = werte(z, s4, 32767);
    let soll8: Vec<i64> = (0..z8)
        .map(|r| crate::dot::dot_i8_i16(&w8[r * s8..(r + 1) * s8], &x8))
        .collect();
    let g4 = s4 / crate::vierbit::GRUPPE * crate::vierbit::GITTER_JE_GRUPPE;
    let soll4: Vec<i64> = (0..z4)
        .map(|r| {
            crate::vierbit::zeile_skalar(
                &gepackt.codes[r * s4 / 2..(r + 1) * s4 / 2],
                &gepackt.gitter[r * g4..(r + 1) * g4],
                &x4,
            )
        })
        .collect();
    let b1 = super::treiber::sammel_zeilen(0, s8);
    let bloecke1 = z8.div_ceil(b1);
    let b2 = super::treiber::sammel_zeilen(2, s4);
    let gesamt = bloecke1 + z4.div_ceil(b2);
    let leer = |zeilen: usize, spalten: usize, art: i32, block0: usize| Sammelauftrag {
        w: 0,
        hilf: 0,
        x: 0,
        abstaende: 0,
        aus: 0,
        zeilen: zeilen as i32,
        spalten: spalten as i32,
        art: art | 0x100,
        block0: block0 as i32,
    };
    let tabelle = [leer(z8, s8, 0, 0), leer(z4, s4, 2, bloecke1)];
    let mut roh = vec![0u8; 2 * Sammelauftrag::BYTES];
    for (a, ziel) in tabelle
        .iter()
        .zip(roh.as_chunks_mut::<{ Sammelauftrag::BYTES }>().0)
    {
        a.schreiben(ziel);
    }
    let i64b = |v: &[i64]| -> Vec<u8> { v.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let bb = Sammelauftrag::BYTES;
    f.push(Kernprobe {
        name: "Sammelkern mit Teilsummen".into(),
        puffer: vec![
            roh,
            b8(&w8),
            b16(&x8),
            vec![0u8; z8 * 8],
            vec![0u8; z8 * 8],
            gepackt.codes.clone(),
            gepackt.gitter.clone(),
            b16(&x4),
            vec![0u8; z4 * 8],
            vec![0u8; z4 * 8],
        ],
        schritte: vec![Kernschritt {
            kern: Allgemein::Sammel,
            adressen: vec![0],
            zahlen: vec![2, gesamt as i32],
            gitter: (gesamt as u32, 1),
            gruppe: (32, super::treiber::SAMMEL_Y),
            z: 1,
        }],
        erwartet: vec![
            (3, i64b(&soll8)),
            (4, i64b(&soll8)),
            (8, i64b(&soll4)),
            (9, i64b(&soll4)),
        ],
        adressen: vec![
            (0, 0, 1, 0),
            (0, 16, 2, 0),
            (0, 24, 4, 0),
            (0, 32, 3, 0),
            (0, bb, 5, 0),
            (0, bb + 8, 6, 0),
            (0, bb + 16, 7, 0),
            (0, bb + 24, 9, 0),
            (0, bb + 32, 8, 0),
        ],
    });
}

/// **Jeder Fall auf der Karte `k`**: Puffer belegen und hinauf, starten,
/// warten, die Ausgaben herunter und gegen die CPU.
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub(super) fn kernproben_pruefen(k: &super::treiber::Karte) -> Result<(), String> {
    for p in kernproben() {
        let mut belegt = Vec::new();
        let ergebnis = (|| -> Result<(), String> {
            let _tor = super::weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            k.aktivieren()?;
            for b in &p.puffer {
                belegt.push(k.belegen(b.len().max(8))?);
            }
            let mut inhalt = p.puffer.clone();
            for &(puffer, versatz, ziel, dazu) in &p.adressen {
                inhalt[puffer][versatz..versatz + 8]
                    .copy_from_slice(&(belegt[ziel] + dazu).to_le_bytes());
            }
            for (z, b) in belegt.iter().zip(&inhalt) {
                k.hoch(*z, b)?;
            }
            for st in &p.schritte {
                let adressen: Vec<u64> = st.adressen.iter().map(|&i| belegt[i]).collect();
                k.starten_allgemein_z_in(
                    0,
                    st.kern,
                    &adressen,
                    &st.zahlen,
                    (st.gitter.0, st.gitter.1, st.z),
                    st.gruppe,
                )?;
            }
            k.warten()?;
            for (i, soll) in &p.erwartet {
                let mut ist = vec![0u8; soll.len()];
                k.runter(&mut ist, belegt[*i])?;
                if let Some(stelle) = ist.iter().zip(soll).position(|(a, b)| a != b) {
                    return Err(format!("{}: Puffer {i}, zuerst Byte {stelle}", p.name));
                }
            }
            Ok(())
        })();
        for z in belegt {
            k.freigeben(z);
        }
        ergebnis?;
    }
    Ok(())
}

/// **Der Sammelkern im Stapel** (`myl_mv_stapel`): int8 (70 x 200, fuenf
/// Token), vier Bit mit vorbereiteten Eingaben (40 x 256, drei Token), ein
/// Paar aus gate und up mit SiLU (45 x 256, vier Token) und ein Auftrag ohne
/// Token, dessen Ziel unberuehrt bleiben muss; je Fadengruppe zwei Token,
/// also drei Gruppen in y und unvollstaendige letzte. Erwartung je Token wie
/// beim Sammelkern: `dot_i8_i16`, `vierbit::zeile_skalar`, Umskalieren und
/// `mlp::silu_element`.
fn stapel_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use super::Sammelauftrag;
    use crate::fixed_point::{clamp_i16_from_i64, rshift_round_i64};
    let umsk = |w: i64, a: i8| -> i16 {
        let v = if a < 0 {
            ((w as u64) << (-(a as i32))) as i64
        } else {
            rshift_round_i64(w, a as u8)
        };
        clamp_i16_from_i64(v)
    };
    let vierbit = |z: &mut Zufall, zeilen: usize, spalten: usize| {
        let mut w: Vec<i8> = Vec::with_capacity(zeilen * spalten);
        for _ in 0..zeilen * spalten / crate::vierbit::GRUPPE {
            let schritt = z.bereich(1, 7);
            let versatz = z.bereich(-120, 127 - 15 * schritt);
            w.extend(
                (0..crate::vierbit::GRUPPE).map(|_| (versatz + schritt * z.bereich(0, 15)) as i8),
            );
        }
        crate::vierbit::packen(&w, spalten).expect("packen")
    };
    let zeile4 = |m: &crate::vierbit::Gepackt, spalten: usize, r: usize, x: &[i16]| {
        let g4 = spalten / crate::vierbit::GRUPPE * crate::vierbit::GITTER_JE_GRUPPE;
        crate::vierbit::zeile_skalar(
            &m.codes[r * spalten / 2..(r + 1) * spalten / 2],
            &m.gitter[r * g4..(r + 1) * g4],
            x,
        )
    };
    let abst =
        |z: &mut Zufall, n: usize| -> Vec<i8> { (0..n).map(|_| z.bereich(-3, 20) as i8).collect() };
    let eingaben = |z: &mut Zufall, n: usize, spalten: usize| -> Vec<Vec<i16>> {
        (0..n)
            .map(|_| {
                let mut x = werte(z, spalten, 32767);
                x[0] = i16::MIN;
                x[1] = i16::MAX;
                x
            })
            .collect()
    };
    let flach = |v: &[Vec<i16>]| -> Vec<u8> { v.iter().flat_map(|x| b16(x)).collect() };

    // int8
    let (z8, s8, n8) = (70usize, 224usize, 19usize);
    let w8: Vec<i8> = (0..z8 * s8).map(|_| z.naechste() as i8).collect();
    let a8 = abst(z, z8);
    let x8 = eingaben(z, n8, s8);
    let soll8: Vec<Vec<i16>> = x8
        .iter()
        .map(|x| {
            (0..z8)
                .map(|r| umsk(crate::dot::dot_i8_i16(&w8[r * s8..(r + 1) * s8], x), a8[r]))
                .collect()
        })
        .collect();
    // vier Bit
    let (z4, s4, n4) = (40usize, 256usize, 3usize);
    let m4 = vierbit(z, z4, s4);
    let a4 = abst(z, z4);
    let x4 = eingaben(z, n4, s4);
    let soll4: Vec<Vec<i16>> = x4
        .iter()
        .map(|x| {
            (0..z4)
                .map(|r| umsk(zeile4(&m4, s4, r, x), a4[r]))
                .collect()
        })
        .collect();
    // Paar
    let (zp, sp, np) = (45usize, 256usize, 4usize);
    let (gate, up) = (vierbit(z, zp, sp), vierbit(z, zp, sp));
    let (ag, au) = (abst(z, zp), abst(z, zp));
    let xp = eingaben(z, np, sp);
    let lut = tafel(z, 4096);
    let (silu_ein, versatz, silu_aus) = (8u8, 2048i16, 12u8);
    let (g_out, u_out, d_in) = (10u8, 11u8, 9u8);
    let sollp: Vec<Vec<i16>> = xp
        .iter()
        .map(|x| {
            (0..zp)
                .map(|r| {
                    let g = umsk(zeile4(&gate, sp, r, x), ag[r]);
                    let u = umsk(zeile4(&up, sp, r, x), au[r]);
                    crate::mlp::silu_element(
                        g, u, &lut, g_out, u_out, d_in, silu_ein, versatz, silu_aus,
                    )
                })
                .collect()
        })
        .collect();
    // ⚑ int8 breit (8192 Spalten, 2026-12-17: ueber den 4096, bis zu denen
    // Kachel- und Tensorkerne vorher zugelassen waren), mit den Extremen der
    // Schranke: Zeile 0 nur -128, Zeile 1 nur 127, ein Token nur -32768.
    let (zb, sb, nb) = (6usize, 8192usize, 3usize);
    let mut wb: Vec<i8> = (0..zb * sb).map(|_| z.naechste() as i8).collect();
    wb[..sb].iter_mut().for_each(|w| *w = -128);
    wb[sb..2 * sb].iter_mut().for_each(|w| *w = 127);
    let ab = abst(z, zb);
    let mut xb = eingaben(z, nb, sb);
    xb[0].iter_mut().for_each(|x| *x = i16::MIN);
    let sollb: Vec<Vec<i16>> = xb
        .iter()
        .map(|x| {
            (0..zb)
                .map(|r| umsk(crate::dot::dot_i8_i16(&wb[r * sb..(r + 1) * sb], x), ab[r]))
                .collect()
        })
        .collect();
    // ohne Token
    let (zl, sl) = (10usize, 64usize);
    let wl: Vec<i8> = (0..zl * sl).map(|_| z.naechste() as i8).collect();
    let al = abst(z, zl);

    let alle = n8 + n4 + np + nb;
    let mut werte_silu = vec![0u8; 8];
    werte_silu.extend(b32(&[
        lut.len() as i32,
        i32::from(silu_ein),
        i32::from(versatz),
        i32::from(silu_aus),
        i32::from(g_out),
        i32::from(u_out),
        i32::from(d_in),
    ]));
    // Die Puffer ab 4 (0 bis 3: Tabelle, Listen, Eingaben, Ziele).
    let puffer = vec![
        Vec::new(),
        Vec::new(),
        vec![0u8; alle * 8],    // 2 xs
        vec![0u8; alle * 8],    // 3 auss
        b8(&w8),                // 4
        b8(&a8),                // 5
        flach(&x8),             // 6
        vec![0u8; n8 * z8 * 2], // 7
        m4.codes.clone(),       // 8
        m4.gitter.clone(),      // 9
        b8(&a4),                // 10
        flach(&x4),             // 11
        vec![0u8; n4 * z4 * 2], // 12
        gate.codes.clone(),     // 13
        gate.gitter.clone(),    // 14
        up.codes.clone(),       // 15
        up.gitter.clone(),      // 16
        b8(&ag),                // 17
        b8(&au),                // 18
        flach(&xp),             // 19
        vec![0u8; np * zp * 2], // 20
        werte_silu,             // 21
        b16(&lut),              // 22
        b8(&wl),                // 23
        b8(&al),                // 24
        vec![0u8; zl * 2],      // 25
        b8(&wb),                // 26
        b8(&ab),                // 27
        flach(&xb),             // 28
        vec![0u8; nb * zb * 2], // 29
    ];
    // Je Auftrag: Zeilen, Spalten, Art, Gewichte, Hilfspuffer, Abstaende,
    // festes Ziel (das up eines Paars), Token (Eingabepuffer, Spalten,
    // Zielpuffer, Zeilen), Erwartung.
    struct Auftrag {
        zeilen: usize,
        spalten: usize,
        art: i32,
        w: usize,
        hilf: Option<usize>,
        abst: usize,
        fest: Option<usize>,
        token: usize,
        ein: usize,
        ziel: usize,
        soll: Option<Vec<u8>>,
    }
    let flach16 = |v: &[Vec<i16>]| -> Vec<u8> { v.iter().flat_map(|x| b16(x)).collect() };
    let auftraege = [
        Auftrag {
            zeilen: z8,
            spalten: s8,
            art: 0,
            w: 4,
            hilf: None,
            abst: 5,
            fest: None,
            token: n8,
            ein: 6,
            ziel: 7,
            soll: Some(flach16(&soll8)),
        },
        Auftrag {
            zeilen: z4,
            spalten: s4,
            art: 2,
            w: 8,
            hilf: Some(9),
            abst: 10,
            fest: None,
            token: n4,
            ein: 11,
            ziel: 12,
            soll: Some(flach16(&soll4)),
        },
        Auftrag {
            zeilen: zp,
            spalten: sp,
            art: 2 | 0x400,
            w: 13,
            hilf: Some(14),
            abst: 17,
            fest: None,
            token: np,
            ein: 19,
            ziel: 20,
            soll: Some(flach16(&sollp)),
        },
        Auftrag {
            zeilen: zp,
            spalten: sp,
            art: 2 | 0x800,
            w: 15,
            hilf: Some(16),
            abst: 18,
            fest: Some(21),
            token: 0,
            ein: 0,
            ziel: 0,
            soll: None,
        },
        Auftrag {
            zeilen: zl,
            spalten: sl,
            art: 0,
            w: 23,
            hilf: None,
            abst: 24,
            fest: Some(25),
            token: 0,
            ein: 0,
            ziel: 0,
            soll: Some(vec![0u8; zl * 2]),
        },
        Auftrag {
            zeilen: zb,
            spalten: sb,
            art: 0,
            w: 26,
            hilf: None,
            abst: 27,
            fest: None,
            token: nb,
            ein: 28,
            ziel: 29,
            soll: Some(flach16(&sollb)),
        },
    ];
    let je_gruppe = 2usize;
    let bb = Sammelauftrag::BYTES;
    for (name, kern, welche) in [
        (
            "Sammelkern im Stapel",
            Allgemein::Stapel,
            vec![0usize, 1, 2, 3, 4, 5],
        ),
        (
            "Kachelkern des Stapels",
            Allgemein::StapelMm,
            vec![0usize, 1, 2, 3, 4, 5],
        ),
        ("Kachelkern int8", Allgemein::StapelMm8, vec![0usize, 4, 5]),
        ("Kachelkern vier Bit", Allgemein::StapelMm4, vec![1usize]),
        ("Kachelkern Paar", Allgemein::StapelMm4p, vec![2usize, 3]),
        ("Tensor Cores int8", Allgemein::TcMm8, vec![0usize, 4, 5]),
        ("Tensor Cores int8 in Kacheln", Allgemein::TcMm8K, vec![0usize, 4, 5]),
        ("Tensor Cores vier Bit", Allgemein::TcMm4, vec![1usize]),
        ("Tensor Cores vier Bit in Kacheln", Allgemein::TcMm4K, vec![1usize]),
        ("Tensor Cores Paar", Allgemein::TcMm4p, vec![2usize, 3]),
        ("Tensor Cores Paar in Kacheln", Allgemein::TcMm4pK, vec![2usize, 3]),
    ] {
        let tc = matches!(
            kern,
            Allgemein::TcMm8 | Allgemein::TcMm8K | Allgemein::TcMm4 | Allgemein::TcMm4K | Allgemein::TcMm4p | Allgemein::TcMm4pK
        );
        // Die Kachelkerne legen dicht an (`Wegkarte::tc_dicht`).
        let dicht = match kern {
            Allgemein::TcMm8K => Some(super::Wegkarte::TCK_TOKEN),
            Allgemein::TcMm4K => Some(super::Wegkarte::TC_TOKEN),
            Allgemein::TcMm4pK => Some(super::Wegkarte::TC4PK_TOKEN),
            _ => None,
        };
        let mm = tc
            || matches!(
                kern,
                Allgemein::StapelMm
                    | Allgemein::StapelMm8
                    | Allgemein::StapelMm4
                    | Allgemein::StapelMm4p
            );
        let mut puffer = puffer.clone();
        let mut vorher: Vec<Kernschritt> = Vec::new();
        let mut roh = vec![0u8; welche.len() * bb];
        let mut listen = Vec::new();
        let mut adressen = vec![(21, 0, 22, 0)];
        let mut erwartet = Vec::new();
        let (mut block0, mut platz, mut groesser) = (0usize, 0usize, 0usize);
        for (nr, &a) in welche.iter().enumerate() {
            let f = &auftraege[a];
            Sammelauftrag {
                w: 0,
                hilf: 0,
                x: 0,
                abstaende: 0,
                aus: 0,
                zeilen: f.zeilen as i32,
                spalten: f.spalten as i32,
                art: f.art,
                block0: block0 as i32,
            }
            .schreiben(&mut roh[nr * bb..(nr + 1) * bb]);
            block0 += if let Some(token) = dicht {
                super::Wegkarte::tc_bloecke(f.zeilen, f.art) * f.token.div_ceil(token)
            } else if tc {
                super::Wegkarte::tc_bloecke(f.zeilen, f.art)
            } else if mm {
                super::Wegkarte::mm_bloecke(f.zeilen, f.art)
            } else {
                super::Wegkarte::bloecke(f.zeilen, f.art, f.spalten)
            };
            adressen.push((0, nr * bb, f.w, 0));
            if let Some(h) = f.hilf {
                adressen.push((0, nr * bb + 8, h, 0));
            }
            adressen.push((0, nr * bb + 24, f.abst, 0));
            if let Some(z) = f.fest {
                adressen.push((0, nr * bb + 32, z, 0));
            }
            listen.extend([platz as i32, f.token as i32]);
            // Auf den Tensor Cores zeigen die Eingaben auf ihre zerlegten
            // Woerter: je Auftrag eine Liste und ein Zwischenpuffer, davor ein
            // Start von `myl_tc_x`.
            let zerlegt = if tc && f.token > 0 {
                let liste = puffer.len();
                puffer.push(vec![0u8; f.token * 8]);
                let zwischen = puffer.len();
                puffer.push(vec![0u8; f.token * f.spalten * 2]);
                for t in 0..f.token {
                    adressen.push((liste, 8 * t, f.ein, (t * f.spalten * 2) as u64));
                }
                vorher.push(Kernschritt {
                    kern: Allgemein::TcX,
                    adressen: vec![liste, zwischen],
                    zahlen: vec![f.spalten as i32, i32::from(f.art & 0xff == 2)],
                    gitter: ((f.spalten / 4).div_ceil(256) as u32, f.token as u32),
                    gruppe: (256, 1),
                    z: 1,
                });
                Some(zwischen)
            } else {
                None
            };
            for t in 0..f.token {
                match zerlegt {
                    Some(z) => adressen.push((2, 8 * platz, z, (t * f.spalten * 2) as u64)),
                    None => adressen.push((2, 8 * platz, f.ein, (t * f.spalten * 2) as u64)),
                }
                adressen.push((3, 8 * platz, f.ziel, (t * f.zeilen * 2) as u64));
                platz += 1;
            }
            groesser = groesser.max(f.token);
            if let Some(soll) = &f.soll {
                erwartet.push((
                    if f.token == 0 {
                        f.fest.unwrap_or(f.ziel)
                    } else {
                        f.ziel
                    },
                    soll.clone(),
                ));
            }
        }
        puffer[0] = roh;
        puffer[1] = b32(&listen);
        f.push(Kernprobe {
            name: name.into(),
            puffer,
            schritte: vorher
                .into_iter()
                .chain([Kernschritt {
                    kern,
                    adressen: vec![0, 1, 2, 3],
                    zahlen: if mm {
                        vec![welche.len() as i32, block0 as i32]
                    } else {
                        vec![welche.len() as i32, block0 as i32, je_gruppe as i32]
                    },
                    gitter: (
                        block0 as u32,
                        if dicht.is_some() { 1 } else { groesser.div_ceil(if tc {
                            super::Wegkarte::TC_TOKEN
                        } else if mm {
                            super::Wegkarte::MM_TOKEN
                        } else {
                            je_gruppe
                        }) as u32 },
                    ),
                    gruppe: if tc {
                        (256, 1)
                    } else if mm {
                        (128, 1)
                    } else {
                        (32, super::treiber::SAMMEL_Y)
                    },
                    z: 1,
                }])
                .collect(),
            erwartet,
            adressen,
        });
    }
}

/// **Die Huellen in z** (`<kern>_z`): jede Probe eines Kerns mit Huelle noch
/// einmal fuer zwei Token, jedes mit eigener Kopie aller Puffer und seiner
/// Zeile in der Tabelle (die Argumente des Einzelstarts, Zahlen auf 64 Bit
/// erweitert); jedes Token muss genau die Erwartung des Einzelstarts treffen.
/// Schriebe ein Token in die Puffer des anderen, bliebe ein Ziel null.
fn z_proben(f: &mut Vec<Kernprobe>) {
    let neu: Vec<Kernprobe> = f
        .iter()
        .filter_map(|p| {
            // Jeder Start braucht eine Huelle; je Start eine eigene Tafel
            // (Puffer 0 bis s - 1), danach die Puffer beider Token.
            if p.schritte.iter().any(|st| st.kern.z().is_none()) {
                return None;
            }
            let s = p.schritte.len();
            let k = p.puffer.len();
            let mut puffer = Vec::new();
            let mut adressen = Vec::new();
            let mut schritte = Vec::new();
            for (nr, st) in p.schritte.iter().enumerate() {
                let zeile = st.adressen.len() + st.zahlen.len();
                let mut tafel = vec![0u8; 2 * zeile * 8];
                for tok in 0..2 {
                    for (i, &b) in st.adressen.iter().enumerate() {
                        adressen.push((nr, 8 * (tok * zeile + i), s + tok * k + b, 0));
                    }
                    for (j, &v) in st.zahlen.iter().enumerate() {
                        let o = 8 * (tok * zeile + st.adressen.len() + j);
                        tafel[o..o + 8].copy_from_slice(&i64::from(v).to_le_bytes());
                    }
                }
                puffer.push(tafel);
                schritte.push(Kernschritt {
                    kern: st.kern.z()?,
                    adressen: vec![nr],
                    zahlen: vec![zeile as i32],
                    gitter: st.gitter,
                    gruppe: st.gruppe,
                    z: 2,
                });
            }
            for tok in 0..2 {
                for &(pb, v, ziel, dazu) in &p.adressen {
                    adressen.push((s + tok * k + pb, v, s + tok * k + ziel, dazu));
                }
            }
            puffer.extend(p.puffer.iter().cloned());
            puffer.extend(p.puffer.iter().cloned());
            let erwartet = (0..2)
                .flat_map(|tok| {
                    p.erwartet
                        .iter()
                        .map(move |(i, w)| (s + tok * k + i, w.clone()))
                })
                .collect();
            Some(Kernprobe {
                name: format!("{} (in z)", p.name),
                puffer,
                schritte,
                erwartet,
                adressen,
            })
        })
        .collect();
    assert!(
        neu.len() >= 11,
        "jede Huelle in z hat eine Probe ({} gefunden)",
        neu.len()
    );
    f.extend(neu);
}

/// **Die Kerne fuer eine Folge** (`<kern>_folge`): jede Probe, deren Starts
/// eines solchen Kerns aufeinander folgen, noch einmal mit einem Start fuer
/// alle, je Start eine Zeile der Tabelle. Beim Zustandsschritt bekommt jedes
/// Token eigene Summen (sonst laese der Ausgang nur die des letzten), und die
/// Ausgaenge laufen danach; erwartet wird dasselbe, auch der Zustand am Ende
/// (drei Token nacheinander gegen die CPU).
fn folge_proben(f: &mut Vec<Kernprobe>) {
    // Der Zustandsschritt schmal (`myl_zustand_spalten_schmal`): dieselben
    // Proben, je Block 4 statt 16 Warps, viermal so viele Bloecke.
    let schmal: Vec<Kernprobe> = f
        .iter()
        .filter(|p| p.schritte.first().is_some_and(|s| s.kern == Allgemein::ZustandSpalten && s.gruppe == (32, 16)))
        .map(|p| Kernprobe {
            name: format!("{} schmal", p.name),
            puffer: p.puffer.clone(),
            schritte: p
                .schritte
                .iter()
                .map(|s| {
                    let mut s = s.clone();
                    if s.kern == Allgemein::ZustandSpalten {
                        s.kern = Allgemein::ZustandSpaltenSchmal;
                        s.gitter = (s.gitter.0, s.gitter.1 * 4);
                        s.gruppe = (32, 4);
                    }
                    s
                })
                .collect(),
            erwartet: p.erwartet.clone(),
            adressen: p.adressen.clone(),
        })
        .collect();
    f.extend(schmal);
    let mut neu = Vec::new();
    for p in f.iter() {
        let Some(kern) = p.schritte.first().and_then(|s| s.kern.folge()) else {
            continue;
        };
        let basis = p.schritte[0].kern;
        let eigene: Vec<&Kernschritt> = p.schritte.iter().filter(|s| s.kern == basis).collect();
        let zeile = eigene[0].adressen.len() + eigene[0].zahlen.len();
        let mut puffer = vec![vec![0u8; eigene.len() * zeile * 8]];
        puffer.extend(p.puffer.iter().cloned());
        let mut adressen: Vec<(usize, usize, usize, u64)> = p
            .adressen
            .iter()
            .map(|&(a, v, z, d)| (a + 1, v, z + 1, d))
            .collect();
        let mut danach = Vec::new();
        let mut summen: Option<usize> = None;
        let mut nr = 0usize;
        for s in &p.schritte {
            if s.kern == basis {
                let mut a: Vec<usize> = s.adressen.iter().map(|i| i + 1).collect();
                if basis == Allgemein::ZustandSpalten {
                    // Eigene Summen je Token (Adresse 6).
                    puffer.push(vec![0u8; p.puffer[s.adressen[6]].len()]);
                    a[6] = puffer.len() - 1;
                    summen = Some(a[6]);
                }
                for (i, &b) in a.iter().enumerate() {
                    adressen.push((0, 8 * (nr * zeile + i), b, 0));
                }
                for (j, &v) in s.zahlen.iter().enumerate() {
                    let o = 8 * (nr * zeile + a.len() + j);
                    puffer[0][o..o + 8].copy_from_slice(&i64::from(v).to_le_bytes());
                }
                nr += 1;
            } else {
                let mut a: Vec<usize> = s.adressen.iter().map(|i| i + 1).collect();
                if basis == Allgemein::ZustandSpalten && s.kern == Allgemein::ZustandAus {
                    a[0] = summen
                        .ok_or("Ausgang vor dem Schritt")
                        .expect("Reihenfolge der Probe");
                }
                danach.push(Kernschritt {
                    kern: s.kern,
                    adressen: a,
                    zahlen: s.zahlen.clone(),
                    gitter: s.gitter,
                    gruppe: s.gruppe,
                    z: s.z,
                });
            }
        }
        let mut schritte: Vec<Kernschritt> = kern
            .folge_starts(eigene[0].gitter, eigene[0].gruppe, nr as u32)
            .into_iter()
            .map(|(kern, gitter, gruppe)| Kernschritt {
                kern,
                adressen: vec![0],
                zahlen: vec![zeile as i32, nr as i32],
                gitter,
                gruppe,
                z: 1,
            })
            .collect();
        schritte.extend(danach);
        neu.push(Kernprobe {
            name: format!("{} (in Folge)", p.name),
            puffer,
            schritte,
            erwartet: p.erwartet.iter().map(|(i, s)| (i + 1, s.clone())).collect(),
            adressen,
        });
    }
    assert!(
        neu.len() >= 2,
        "jeder Kern fuer eine Folge hat eine Probe ({} gefunden)",
        neu.len()
    );
    f.extend(neu);
}

/// **Der Baustein der Tensor Cores** (`myl_mma_s8`, m16n8k32, int8 mal int8,
/// Summen in int32): A 32 x 64 und B 64 x 16 mit den Grenzen von int8, gegen
/// die ganzzahlige Matrixmultiplikation der CPU. Auf einer Karte ab sm_80 der
/// Befehl, sonst und im Nachbau der Ersatz ueber Nachbarbahnen; beide muessen
/// dieselbe Lage der Fragmente treffen.
fn mma_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    let (m, n, k) = (32usize, 16usize, 64usize);
    let mut a: Vec<i8> = (0..m * k).map(|_| z.naechste() as i8).collect();
    let mut b: Vec<i8> = (0..k * n).map(|_| z.naechste() as i8).collect();
    a[0] = i8::MIN;
    a[1] = i8::MAX;
    b[0] = i8::MIN;
    b[1] = i8::MIN;
    // Eine Zeile und eine Spalte ganz an der Grenze (groesste Summe).
    for x in &mut a[k..2 * k] {
        *x = i8::MIN;
    }
    for x in &mut b[k..2 * k] {
        *x = i8::MIN;
    }
    // Alle vier Arten (`myl_mma_vz`): Bit 0 die Bytes von A ohne Vorzeichen,
    // Bit 1 die von B; dieselben Bytes, anders gelesen (i8::MIN als 128).
    for art in 0..4i32 {
        let wa = |x: i8| {
            if art & 1 != 0 {
                i32::from(x as u8)
            } else {
                i32::from(x)
            }
        };
        let wb = |x: i8| {
            if art & 2 != 0 {
                i32::from(x as u8)
            } else {
                i32::from(x)
            }
        };
        let mut c = vec![0i32; m * n];
        for r in 0..m {
            for s in 0..n {
                c[r * n + s] = (0..k).map(|i| wa(a[r * k + i]) * wb(b[s * k + i])).sum();
            }
        }
        f.push(Kernprobe::eins(
            format!("Tensor Cores m16n8k32 (Art {art})"),
            Allgemein::MmaProbe,
            vec![b8(&a), b8(&b), vec![0u8; m * n * 4]],
            vec![m as i32, n as i32, k as i32, art],
            ((n / 8) as u32, (m / 16) as u32),
            (32, 1),
            vec![(2, b32(&c))],
        ));
    }
}

/// **Die Blockauswahl auf der Karte**, alle fuenf Kerne hintereinander gegen
/// die CPU (`blockmittel`, `blockwertung`, `blockauswahl`, die Norm mit eps,
/// die Drehung, die Aufmerksamkeit ueber die zusammengelegten Positionen).
/// Faelle: ueber der Grenze mit angebrochenem Block, ueber der Grenze mit eben
/// vollem Block (die Karte bildet seinen Schluessel), Gleichstand an der
/// Schwelle (viele Wertungen null: die frueheren Bloecke gewinnen) und unter
/// der Grenze (die Auswahl ruht, die Aufmerksamkeit liest alle).
fn blockauswahl_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::vierstrom::{blockauswahl, blockmittel, blockwertung};
    let (koepfe_i, kd, r, k, halb) = (2usize, 32usize, 4usize, 3usize, 8usize);
    let (koepfe, kvn, d, kap) = (4usize, 2usize, 64usize, 40usize);
    let kap2 = (k + 1) * r;
    let max_b = kap / r;
    let (q_frac, k_frac, q_out, k_out, rope_frac, lut_ein, lut_aus) =
        (11u8, 12u8, 13u8, 12u8, 14u8, 14u8, 13u8);
    let eps: i64 = 1_099_512;
    let (lut_schieb, frac, punkt_schieb) = (4u8, 15u8, 20u8);
    let mult = crate::fixed_point::inv_sqrt_q15(d);
    for (pos, nullen, name) in [
        (22usize, false, "ueber der Grenze, Block angebrochen"),
        (23, false, "ueber der Grenze, Block eben voll"),
        (22, true, "Gleichstand an der Schwelle"),
        (10, false, "unter der Grenze"),
    ] {
        let rsqrt = tafel(z, 1024);
        let lut = tafel(z, 1024);
        let cos = werte(z, kap * halb, 32767);
        let sin = werte(z, kap * halb, 32767);
        let iq = werte(z, koepfe_i * kd, 32767);
        let kroh = werte(z, kd, 32767);
        let qg: Vec<i8> = (0..kd).map(|_| z.naechste() as i8).collect();
        let qgs: Vec<u8> = (0..kd).map(|_| z.bereich(0, 6) as u8).collect();
        let kg: Vec<i8> = (0..kd).map(|_| z.naechste() as i8).collect();
        let kgs: Vec<u8> = (0..kd).map(|_| z.bereich(0, 6) as u8).collect();
        let ring_vorher = werte(z, r * kd, 32767);
        let mut bloecke_vorher = werte(z, max_b * kd, 3000);
        if nullen {
            // Alle Bloecke null bis auf einen: die Wertungen sind null, die
            // Schwelle ist null, und die vordersten Nullen gewinnen.
            bloecke_vorher.iter_mut().for_each(|x| *x = 0);
            for j in 0..kd {
                bloecke_vorher[3 * kd + j] = 2000;
            }
        }
        let kp = werte(z, kvn * kap * d, 3000);
        let vp = werte(z, kvn * kap * d, 32767);
        let q = werte(z, koepfe * d, 3000);
        let inv = crate::rmsnorm::inv_n_q20(kd);
        let norm_dreh = |x: &[i16], g: &[i8], gs: &[u8], fr: u8, aus: u8, an: usize| -> Vec<i16> {
            let n = crate::rmsnorm::rmsnorm_i16_mit_eps(
                x,
                &vec![fr; kd],
                g,
                gs,
                &rsqrt,
                lut_ein,
                lut_aus,
                inv,
                aus,
                eps,
            );
            crate::rope::rotate_half_split_i16(
                &n,
                &cos[an * halb..(an + 1) * halb],
                &sin[an * halb..(an + 1) * halb],
                rope_frac,
            )
        };
        // Die CPU.
        let iqn: Vec<i16> = (0..koepfe_i)
            .flat_map(|h| norm_dreh(&iq[h * kd..(h + 1) * kd], &qg, &qgs, q_frac, q_out, pos))
            .collect();
        let mut ring = ring_vorher.clone();
        ring[(pos % r) * kd..(pos % r + 1) * kd].copy_from_slice(&kroh);
        let mut bloecke = bloecke_vorher.clone();
        let n = pos + 1;
        if n % r == 0 {
            let b = n / r - 1;
            let zeilen: Vec<&[i16]> = (0..r).map(|j| &ring[j * kd..(j + 1) * kd]).collect();
            let mittel = blockmittel(&zeilen);
            bloecke[b * kd..(b + 1) * kd].copy_from_slice(&norm_dreh(
                &mittel,
                &kg,
                &kgs,
                k_frac,
                k_out,
                b * r,
            ));
        }
        let voll = n / r;
        let mut wertung = vec![0i64; max_b];
        let mut wahl = vec![0i32; kap2];
        let mut kc = vec![0i16; kvn * kap2 * d];
        let mut vc = vec![0i16; kvn * kap2 * d];
        let positionen: Vec<usize> = if voll > k {
            for (b, w) in wertung.iter_mut().enumerate().take(voll) {
                *w = blockwertung(&iqn, kd, &bloecke[b * kd..(b + 1) * kd]);
            }
            let mut p: Vec<usize> = blockauswahl(&wertung[..voll], k)
                .into_iter()
                .flat_map(|b| b * r..(b + 1) * r)
                .collect();
            p.extend(voll * r..n);
            for (i, &x) in p.iter().enumerate() {
                wahl[i] = x as i32;
                for h in 0..kvn {
                    kc[(h * kap2 + i) * d..(h * kap2 + i + 1) * d]
                        .copy_from_slice(&kp[(h * kap + x) * d..(h * kap + x + 1) * d]);
                    vc[(h * kap2 + i) * d..(h * kap2 + i + 1) * d]
                        .copy_from_slice(&vp[(h * kap + x) * d..(h * kap + x + 1) * d]);
                }
            }
            p
        } else {
            (0..n).collect()
        };
        let mut aus = vec![0i16; koepfe * d];
        for h in 0..koepfe {
            let g = h / (koepfe / kvn);
            let ks: Vec<i16> = positionen
                .iter()
                .flat_map(|&x| kp[(g * kap + x) * d..(g * kap + x + 1) * d].to_vec())
                .collect();
            let vs: Vec<i16> = positionen
                .iter()
                .flat_map(|&x| vp[(g * kap + x) * d..(g * kap + x + 1) * d].to_vec())
                .collect();
            let a = crate::attention::aufmerksamkeit_einer_abfrage(
                &q[h * d..(h + 1) * d],
                &ks,
                &vs,
                mult,
                punkt_schieb,
                &lut,
                lut_schieb,
                frac,
                None,
            );
            aus[h * d..(h + 1) * d].copy_from_slice(&a);
        }
        // Die Karte.
        let puffer = vec![
            b16(&iq),                      // 0
            b16(&kroh),                    // 1
            b8(&qg),                       // 2
            qgs,                           // 3
            b8(&kg),                       // 4
            kgs,                           // 5
            b16(&rsqrt),                   // 6
            b16(&cos),                     // 7
            b16(&sin),                     // 8
            vec![0u8; koepfe_i * kd * 2],  // 9 iqn
            b16(&ring_vorher),             // 10
            b16(&bloecke_vorher),          // 11
            b32(&[pos as i32, 0, 0, 0]),   // 12 Position
            vec![0u8; max_b * 8],          // 13 Wertung
            vec![0u8; kap2 * 4],           // 14 Wahl
            b16(&kp),                      // 15
            b16(&vp),                      // 16
            vec![0u8; kvn * kap2 * d * 2], // 17 kc
            vec![0u8; kvn * kap2 * d * 2], // 18 vc
            b16(&q),                       // 19
            b16(&lut),                     // 20
            vec![0u8; koepfe * kap * 4],   // 21 Ablage
            vec![0u8; koepfe * d * 2],     // 22 aus
        ];
        let schritt = |kern,
                       adressen: Vec<usize>,
                       zahlen: Vec<i32>,
                       gitter: (u32, u32),
                       gruppe: (u32, u32)| Kernschritt {
            kern,
            adressen,
            zahlen,
            gitter,
            gruppe,
            z: 1,
        };
        let vorne = vec![
            schritt(
                Allgemein::IndexVorbereiten,
                vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
                vec![
                    koepfe_i as i32,
                    kd as i32,
                    r as i32,
                    i32::from(q_frac),
                    i32::from(k_frac),
                    i32::from(q_out),
                    i32::from(k_out),
                    halb as i32,
                    i32::from(rope_frac),
                    rsqrt.len() as i32,
                    i32::from(lut_ein),
                    i32::from(lut_aus),
                    inv as i32,
                    eps as i32,
                ],
                ((koepfe_i + 1) as u32, 1),
                (256, 1),
            ),
            schritt(
                Allgemein::IndexWertung,
                vec![9, 11, 13, 12],
                vec![koepfe_i as i32, kd as i32, r as i32, k as i32],
                (max_b.div_ceil(8) as u32, 1),
                (256, 1),
            ),
            schritt(
                Allgemein::IndexWaehlen,
                vec![13, 14, 12],
                vec![r as i32, k as i32],
                (1, 1),
                (1024, 1),
            ),
            schritt(
                Allgemein::IndexSammeln,
                vec![14, 15, 16, 17, 18, 12],
                vec![
                    kvn as i32,
                    d as i32,
                    kap as i32,
                    kap2 as i32,
                    r as i32,
                    k as i32,
                ],
                (kap2 as u32, 1),
                (256, 1),
            ),
        ];
        let erwartet = vec![
            (9, b16(&iqn)),
            (10, b16(&ring)),
            (11, b16(&bloecke)),
            (13, b64(&wertung)),
            (14, b32(&wahl)),
            (17, b16(&kc)),
            (18, b16(&vc)),
            (22, b16(&aus)),
        ];
        // ⚑ Einmal als ein Start je Kopf, dann ueber die Positionen geteilt
        // (`myl_achtung_*_w`) mit Abschnitten zu 3 (mehrere, der letzte
        // angebrochen) und zu 16 Positionen (einer); dieselben Zahlen.
        for c in [None, Some(3usize), Some(16)] {
            let mut schritte = vorne.clone();
            let mut puffer = puffer.clone();
            match c {
                None => schritte.push(schritt(
                    Allgemein::AufmerksamkeitWahl,
                    vec![19, 15, 16, 17, 18, 20, 21, 22, 12],
                    vec![
                        d as i32,
                        (koepfe / kvn) as i32,
                        d as i32,
                        kap as i32,
                        kap2 as i32,
                        mult as i32,
                        i32::from(punkt_schieb),
                        lut.len() as i32,
                        i32::from(lut_schieb),
                        i32::from(frac),
                        r as i32,
                        k as i32,
                    ],
                    (koepfe as u32, 1),
                    (1024, 1),
                )),
                Some(c) => {
                    let abschnitte = kap2.div_ceil(c);
                    // 23: je Kopf und Abschnitt Groesstes und Summe (int32), dann P mal V (int64 je Wert).
                    puffer.push(vec![0u8; koepfe * abschnitte * (8 + 8 * d)]);
                    let (ci, ri, ki) = (c as i32, r as i32, k as i32);
                    let gruppe = (koepfe / kvn) as i32;
                    schritte.push(schritt(
                        Allgemein::AchtungPunkteW,
                        vec![19, 15, 14, 21, 23, 12],
                        vec![
                            d as i32,
                            gruppe,
                            d as i32,
                            kap as i32,
                            kap2 as i32,
                            mult as i32,
                            i32::from(punkt_schieb),
                            ci,
                            ri,
                            ki,
                        ],
                        (kvn as u32, abschnitte as u32),
                        (256, 1),
                    ));
                    schritte.push(schritt(
                        Allgemein::AchtungExpW,
                        vec![21, 23, 20, 12],
                        vec![
                            kap as i32,
                            kap2 as i32,
                            lut.len() as i32,
                            i32::from(lut_schieb),
                            ci,
                            ri,
                            ki,
                        ],
                        (koepfe as u32, abschnitte as u32),
                        (256, 1),
                    ));
                    schritte.push(schritt(
                        Allgemein::AchtungPvW,
                        vec![16, 14, 21, 23, 12],
                        vec![
                            gruppe,
                            d as i32,
                            kap as i32,
                            kap2 as i32,
                            i32::from(frac),
                            ci,
                            ri,
                            ki,
                        ],
                        (kvn as u32, abschnitte as u32),
                        (256, 1),
                    ));
                    schritte.push(schritt(
                        Allgemein::AchtungSummeW,
                        vec![23, 22, 12],
                        vec![d as i32, i32::from(frac), ci, ri, ki],
                        (koepfe as u32, 1),
                        (256, 1),
                    ));
                }
            }
            let art = c.map_or("ein Start je Kopf".to_string(), |c| {
                format!("geteilt zu {c}")
            });
            f.push(Kernprobe {
                name: format!("Blockauswahl auf der Karte, {name}, {art}"),
                puffer,
                schritte,
                erwartet: erwartet.clone(),
                adressen: Vec::new(),
            });
        }
    }
}

/// **Blockauswahl und Aufmerksamkeit im Stueck** (gebuendelter Vorlauf):
/// zwoelf aufeinanderfolgende Positionen (9 bis 20 bei r = 4, k = 3), die
/// ueber die Grenze laufen und Bloecke abschliessen, deren Rohschluessel
/// teils vor dem Stueck liegen (im Ring). Erwartet wird, was die CPU Token
/// fuer Token rechnet; die Karte rechnet `myl_index_vorbereiten_stueck`, den
/// Ring, dann Wertung, Wahl und die vier Starts der Aufmerksamkeit je als
/// Huelle in z, jedes Token mit eigener Wertung, Wahl, Ablage und Teilen.
fn auswahl_stueck_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    // Zweimal: ueber die Grenze (Positionen 9 bis 20), und laenger (33 bis
    // 46, bis 11 volle Bloecke: die Zeilen 8 bis 15 der Tensorkern-Wertung).
    auswahl_stueck_probe(z, f, 9, 12, 40);
    auswahl_stueck_probe(z, f, 33, 14, 64);
}

fn auswahl_stueck_probe(z: &mut Zufall, f: &mut Vec<Kernprobe>, p0: usize, nt: usize, kap: usize) {
    use crate::vierstrom::{blockauswahl, blockmittel, blockwertung};
    let (koepfe_i, kd, r, k, halb) = (4usize, 32usize, 4usize, 3usize, 8usize);
    let (koepfe, kvn, d) = (4usize, 2usize, 64usize);
    let kap2 = (k + 1) * r;
    let max_b = kap / r;
    let (q_frac, k_frac, q_out, k_out, rope_frac, lut_ein, lut_aus) =
        (11u8, 12u8, 13u8, 12u8, 14u8, 14u8, 13u8);
    let eps: i64 = 1_099_512;
    let (lut_schieb, frac, punkt_schieb) = (4u8, 15u8, 20u8);
    let mult = crate::fixed_point::inv_sqrt_q15(d);
    let c = 3usize;
    let abschnitte = kap2.div_ceil(c);
    let rsqrt = tafel(z, 1024);
    let lut = tafel(z, 1024);
    // Drehtafeln wie echte in Q14 (hoechstens 2^14): Mit den Extremen von
    // `werte` laeuft die Summe der Drehung in int32 ueber.
    let mut q14 =
        |n: usize| -> Vec<i16> { (0..n).map(|_| z.bereich(-16384, 16384) as i16).collect() };
    let cos = q14(kap * halb);
    let sin = q14(kap * halb);
    let qg: Vec<i8> = (0..kd).map(|_| z.naechste() as i8).collect();
    let qgs: Vec<u8> = (0..kd).map(|_| z.bereich(0, 6) as u8).collect();
    let kg: Vec<i8> = (0..kd).map(|_| z.naechste() as i8).collect();
    let kgs: Vec<u8> = (0..kd).map(|_| z.bereich(0, 6) as u8).collect();
    let kp = werte(z, kvn * kap * d, 3000);
    let vp = werte(z, kvn * kap * d, 32767);
    let inv = crate::rmsnorm::inv_n_q20(kd);
    let norm_dreh = |x: &[i16], g: &[i8], gs: &[u8], fr: u8, aus: u8, an: usize| -> Vec<i16> {
        let n = crate::rmsnorm::rmsnorm_i16_mit_eps(
            x,
            &vec![fr; kd],
            g,
            gs,
            &rsqrt,
            lut_ein,
            lut_aus,
            inv,
            aus,
            eps,
        );
        crate::rope::rotate_half_split_i16(
            &n,
            &cos[an * halb..(an + 1) * halb],
            &sin[an * halb..(an + 1) * halb],
            rope_frac,
        )
    };
    // Vor dem Stueck: Ring (Positionen 8 im Platz 0, die anderen Plaetze
    // alt) und die beiden vollen Bloecke 0 und 1.
    let ring_vorher = werte(z, r * kd, 32767);
    let bloecke_vorher = werte(z, max_b * kd, 3000);
    let iq: Vec<Vec<i16>> = (0..nt).map(|_| werte(z, koepfe_i * kd, 32767)).collect();
    let kroh: Vec<Vec<i16>> = (0..nt).map(|_| werte(z, kd, 32767)).collect();
    let q: Vec<Vec<i16>> = (0..nt).map(|_| werte(z, koepfe * d, 3000)).collect();
    // Die CPU, Token fuer Token.
    let mut ring = ring_vorher.clone();
    let mut bloecke = bloecke_vorher.clone();
    let mut iqn_soll = Vec::new();
    let mut aus_soll = Vec::new();
    // Die Wertung je Token (unter der Grenze und hinter den vollen Bloecken
    // bleibt sie null): auch eine Wertung, die die Wahl nicht aendert (ein
    // fester Versatz je Kopf), faellt so auf.
    let mut wertung_soll = vec![0i64; nt * max_b];
    for t in 0..nt {
        let pos = p0 + t;
        let iqn: Vec<i16> = (0..koepfe_i)
            .flat_map(|h| norm_dreh(&iq[t][h * kd..(h + 1) * kd], &qg, &qgs, q_frac, q_out, pos))
            .collect();
        ring[(pos % r) * kd..(pos % r + 1) * kd].copy_from_slice(&kroh[t]);
        let n = pos + 1;
        if n.is_multiple_of(r) {
            let b = n / r - 1;
            let zeilen: Vec<&[i16]> = (0..r).map(|j| &ring[j * kd..(j + 1) * kd]).collect();
            let mittel = blockmittel(&zeilen);
            bloecke[b * kd..(b + 1) * kd].copy_from_slice(&norm_dreh(
                &mittel,
                &kg,
                &kgs,
                k_frac,
                k_out,
                b * r,
            ));
        }
        let voll = n / r;
        let positionen: Vec<usize> = if voll > k {
            let wertung: Vec<i64> = (0..voll)
                .map(|b| blockwertung(&iqn, kd, &bloecke[b * kd..(b + 1) * kd]))
                .collect();
            wertung_soll[t * max_b..t * max_b + voll].copy_from_slice(&wertung);
            let mut p: Vec<usize> = blockauswahl(&wertung, k)
                .into_iter()
                .flat_map(|b| b * r..(b + 1) * r)
                .collect();
            p.extend(voll * r..n);
            p
        } else {
            (0..n).collect()
        };
        let mut aus = vec![0i16; koepfe * d];
        for h in 0..koepfe {
            let g = h / (koepfe / kvn);
            let ks: Vec<i16> = positionen
                .iter()
                .flat_map(|&x| kp[(g * kap + x) * d..(g * kap + x + 1) * d].to_vec())
                .collect();
            let vs: Vec<i16> = positionen
                .iter()
                .flat_map(|&x| vp[(g * kap + x) * d..(g * kap + x + 1) * d].to_vec())
                .collect();
            let a = crate::attention::aufmerksamkeit_einer_abfrage(
                &q[t][h * d..(h + 1) * d],
                &ks,
                &vs,
                mult,
                punkt_schieb,
                &lut,
                lut_schieb,
                frac,
                None,
            );
            aus[h * d..(h + 1) * d].copy_from_slice(&a);
        }
        iqn_soll.extend(iqn);
        aus_soll.extend(aus);
    }
    // Die Karte. Puffer: 0..=7 die Tafeln, dann die Daten; je Token ein
    // eigener Abschnitt in den Puffern mit `je_*` Byte.
    let (je_iq, je_kroh, je_q) = (koepfe_i * kd * 2, kd * 2, koepfe * d * 2);
    let (je_iqn, je_pos, je_wert, je_wahl, je_abl, je_teile, je_aus) = (
        koepfe_i * kd * 2,
        16usize,
        max_b * 8,
        kap2 * 4,
        koepfe * kap2 * 4,
        koepfe * abschnitte * (8 + 8 * d),
        koepfe * d * 2,
    );
    let daten = vec![
        iq.iter().flat_map(|v| b16(v)).collect::<Vec<u8>>(), // 8
        kroh.iter().flat_map(|v| b16(v)).collect(),          // 9
        b8(&qg),                                             // 10
        qgs,                                                 // 11
        b8(&kg),                                             // 12
        kgs,                                                 // 13
        b16(&rsqrt),                                         // 14
        b16(&cos),                                           // 15
        b16(&sin),                                           // 16
        vec![0u8; nt * je_iqn],                              // 17 iqn
        b16(&ring_vorher),                                   // 18 Ring
        b16(&bloecke_vorher),                                // 19 Bloecke
        (0..nt)
            .flat_map(|t| b32(&[(p0 + t) as i32, 0, 0, 0]))
            .collect(), // 20 Positionen
        vec![0u8; nt * je_wert],                             // 21
        vec![0u8; nt * je_wahl],                             // 22
        b16(&kp),                                            // 23
        b16(&vp),                                            // 24
        q.iter().flat_map(|v| b16(v)).collect(),             // 25
        b16(&lut),                                           // 26
        vec![0u8; nt * je_abl],                              // 27
        vec![0u8; nt * je_teile],                            // 28
        vec![0u8; nt * je_aus],                              // 29
    ];
    let ii = |v: i64| v.to_le_bytes();
    let mut tafeln: Vec<Vec<u8>> = vec![Vec::new(); 8];
    let mut adressen: Vec<(usize, usize, usize, u64)> = Vec::new();
    // Eine Zeile: Adressen (Puffer, je Token Abstand) und Zahlen.
    let mut zeile = |nr: usize, t: usize, a: &[(usize, usize)], zahlen: &[i64]| {
        let breite = a.len() + zahlen.len();
        let o = tafeln[nr].len();
        tafeln[nr].resize(o + breite * 8, 0);
        for (i, &(puf, je)) in a.iter().enumerate() {
            adressen.push((nr, o + 8 * i, puf, (t * je) as u64));
        }
        for (j, &v) in zahlen.iter().enumerate() {
            tafeln[nr][o + 8 * (a.len() + j)..o + 8 * (a.len() + j) + 8].copy_from_slice(&ii(v));
        }
        breite
    };
    let vor_z = [
        koepfe_i as i64,
        kd as i64,
        r as i64,
        i64::from(q_frac),
        i64::from(k_frac),
        i64::from(q_out),
        i64::from(k_out),
        halb as i64,
        i64::from(rope_frac),
        rsqrt.len() as i64,
        i64::from(lut_ein),
        i64::from(lut_aus),
        inv,
        eps,
    ];
    let vor_a = |_: usize| {
        [
            (8, je_iq),
            (9, je_kroh),
            (10, 0),
            (11, 0),
            (12, 0),
            (13, 0),
            (14, 0),
            (15, 0),
            (16, 0),
            (17, je_iqn),
            (18, 0),
            (19, 0),
            (20, je_pos),
        ]
    };
    let mut breiten = [0usize; 8];
    for t in 0..nt {
        breiten[0] = zeile(0, t, &vor_a(t), &vor_z);
        if t + r >= nt {
            breiten[1] = zeile(1, t, &vor_a(t), &vor_z);
        }
        breiten[2] = zeile(
            2,
            t,
            &[(17, je_iqn), (19, 0), (21, je_wert), (20, je_pos)],
            &[koepfe_i as i64, kd as i64, r as i64, k as i64],
        );
        breiten[3] = zeile(
            3,
            t,
            &[(21, je_wert), (22, je_wahl), (20, je_pos)],
            &[r as i64, k as i64],
        );
        let gruppe = (koepfe / kvn) as i64;
        let (ci, ri, ki) = (c as i64, r as i64, k as i64);
        breiten[4] = zeile(
            4,
            t,
            &[
                (25, je_q),
                (23, 0),
                (22, je_wahl),
                (27, je_abl),
                (28, je_teile),
                (20, je_pos),
            ],
            &[
                d as i64,
                gruppe,
                d as i64,
                kap as i64,
                kap2 as i64,
                mult,
                i64::from(punkt_schieb),
                ci,
                ri,
                ki,
            ],
        );
        breiten[5] = zeile(
            5,
            t,
            &[(27, je_abl), (28, je_teile), (26, 0), (20, je_pos)],
            &[
                kap as i64,
                kap2 as i64,
                lut.len() as i64,
                i64::from(lut_schieb),
                ci,
                ri,
                ki,
            ],
        );
        breiten[6] = zeile(
            6,
            t,
            &[
                (24, 0),
                (22, je_wahl),
                (27, je_abl),
                (28, je_teile),
                (20, je_pos),
            ],
            &[
                gruppe,
                d as i64,
                kap as i64,
                kap2 as i64,
                i64::from(frac),
                ci,
                ri,
                ki,
            ],
        );
        breiten[7] = zeile(
            7,
            t,
            &[(28, je_teile), (29, je_aus), (20, je_pos)],
            &[d as i64, i64::from(frac), ci, ri, ki],
        );
    }
    let mut puffer = tafeln;
    puffer.extend(daten);
    let ntu = nt as u32;
    let st = |kern, nr: usize, gitter: (u32, u32), z: u32, gruppe: (u32, u32)| Kernschritt {
        kern,
        adressen: vec![nr],
        zahlen: vec![breiten[nr] as i32],
        gitter,
        gruppe,
        z,
    };
    let schritte = vec![
        st(
            Allgemein::IndexVorbereitenStueck,
            0,
            ((koepfe_i + 1) as u32, 1),
            ntu,
            (256, 1),
        ),
        st(
            Allgemein::IndexRingStueck,
            1,
            (1, 1),
            r.min(nt) as u32,
            (256, 1),
        ),
        st(
            Allgemein::IndexWertungZ,
            2,
            (max_b.div_ceil(8) as u32, 1),
            ntu,
            (256, 1),
        ),
        st(Allgemein::IndexWaehlenZ, 3, (1, 1), ntu, (1024, 1)),
        st(
            Allgemein::AchtungPunkteWZ,
            4,
            (kvn as u32, abschnitte as u32),
            ntu,
            (256, 1),
        ),
        st(
            Allgemein::AchtungExpWZ,
            5,
            (koepfe as u32, abschnitte as u32),
            ntu,
            (256, 1),
        ),
        st(
            Allgemein::AchtungPvWZ,
            6,
            (kvn as u32, abschnitte as u32),
            ntu,
            (256, 1),
        ),
        st(
            Allgemein::AchtungSummeWZ,
            7,
            (koepfe as u32, 1),
            ntu,
            (256, 1),
        ),
    ];
    let ring_soll = b16(&ring);
    let erwartet = vec![
        (8 + 9, b16(&iqn_soll)),
        (8 + 10, ring_soll),
        (8 + 11, b16(&bloecke)),
        (8 + 13, b64(&wertung_soll)),
        (8 + 21, b16(&aus_soll)),
    ];
    // ⚑ Dieselbe Probe mit der Wertung auf den Tensor Cores
    // (`myl_index_wertung_tc`: Paare von Token, 64 Bloecke je Fadengruppe).
    let mut schritte_tc = schritte.clone();
    schritte_tc[2] = Kernschritt {
        kern: Allgemein::IndexWertungTc,
        adressen: vec![2],
        zahlen: vec![breiten[2] as i32, nt as i32],
        gitter: (max_b.div_ceil(64) as u32, 1),
        gruppe: (128, 1),
        z: nt.div_ceil(2) as u32,
    };
    f.push(Kernprobe {
        name: format!(
            "Blockauswahl und Aufmerksamkeit im Stueck ab {p0}, Wertung auf den Tensor Cores"
        ),
        puffer: puffer.clone(),
        schritte: schritte_tc,
        erwartet: erwartet.clone(),
        adressen: adressen.clone(),
    });
    f.push(Kernprobe {
        name: format!("Blockauswahl und Aufmerksamkeit im Stueck ab {p0}"),
        puffer,
        schritte,
        erwartet,
        adressen,
    });
}

/// **Die Wahl bei langem Kontext**: viele Bloecke, Wertungen ueber mehrere
/// Ziffern, viele Gleichstaende (auch an der Schwelle), gegen `blockauswahl`.
/// Faelle: weit gestreut, wenige Werte (viele Gleichstaende), alle gleich,
/// alle null, und genau k Wertungen in einem Fach der obersten Ziffer (die
/// Summe der Faecher ab dort ist genau die Zahl der noch zu nehmenden).
fn blockwahl_gross_proben(z: &mut Zufall, f: &mut Vec<Kernprobe>) {
    use crate::vierstrom::blockauswahl;
    let (r, k) = (4usize, 512usize);
    for (voll, art) in [(6000usize, 0u8), (6000, 1), (2500, 2), (1500, 3), (3000, 4)] {
        let wertung: Vec<i64> = (0..voll)
            .map(|i| match art {
                0 => (z.naechste() >> 22) as i64,
                1 => (z.naechste() % 7) as i64 * 1_000_000_007,
                2 => 123_456,
                3 => 0,
                _ if i % 5 == 0 && i / 5 < k => (1i64 << 20) + i as i64,
                _ => (z.naechste() % 4096) as i64,
            })
            .collect();
        let pos = voll * r + 2;
        let n = pos + 1;
        let mut soll: Vec<i32> = blockauswahl(&wertung, k)
            .into_iter()
            .flat_map(|b| (b * r..(b + 1) * r).map(|p| p as i32))
            .collect();
        soll.extend((voll * r..n).map(|p| p as i32));
        let kap2 = (k + 1) * r;
        soll.resize(kap2, 0);
        f.push(Kernprobe {
            name: format!("Blockwahl bei langem Kontext, {voll} Bloecke, Art {art}"),
            puffer: vec![
                b64(&wertung),
                vec![0u8; kap2 * 4],
                b32(&[pos as i32, 0, 0, 0]),
            ],
            schritte: vec![Kernschritt {
                kern: Allgemein::IndexWaehlen,
                adressen: vec![0, 1, 2],
                zahlen: vec![r as i32, k as i32],
                gitter: (1, 1),
                gruppe: (1024, 1),
                z: 1,
            }],
            erwartet: vec![(1, b32(&soll))],
            adressen: Vec::new(),
        });
    }
}
