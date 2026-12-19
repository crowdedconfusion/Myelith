//! **Rueckwege der Bauart mit vier Stroemen**, ganzzahlig: die Bausteine, die
//! der Torblock und das Einspeisen vorwaerts rechnen ([`crate::vierstrom`]),
//! rueckwaerts.
//!
//! # ⚑ Konvention
//!
//! Wie in [`crate::backward`]: Ein Gradient ist [`Grad`] (`i32`) auf einer
//! mitgefuehrten Skala `g_frac`, also der reelle Gradient mal `2^g_frac`.
//! Summen laufen exakt in `i64` (Produkte mit `i128`, wo drei Faktoren
//! zusammenkommen), geteilt wird nur als [`rshift_round_i64`], gesaettigt
//! genau einmal am Ende.
//!
//! **Alle Bausteine rechnen im Reellen dieselbe Ableitung wie die
//! Vorwaertsfunktion**; die Skalen der Vorwaertsdarstellung (etwa `x_fracs`
//! gegen `ziel` beim Einspeisen) aendern nur die Darstellung, nicht die
//! Funktion, und tauchen deshalb hier nur dort auf, wo ein Faktor seinen Wert
//! hat.
//!
//! # Was hier steht (Stufe V1 des Trainings dieser Bauart)
//!
//! | Vorwaerts | Rueckwaerts |
//! |---|---|
//! | [`crate::vierstrom::einspeisen`]: `x_neu[s,j] = x[s,j] + t_s * aus_j` | [`einspeisen_rueckwaerts`] |
//! | [`crate::vierstrom::einspeisung_faktoren`]: `t = 2 sigmoid(roh)` | [`faktoren_rueckwaerts`] |
//! | [`crate::vierstrom::tor_mischen`]: `ein_j = sum_s sigmoid(u[s,j]) * xn[s,j]` | [`mischen_rueckwaerts`] |
//! | [`crate::integer_math::silu_zerlegt`]: `x * sigmoid(x)` | [`silu_zerlegt_rueckwaerts`] |
//!
//! Die linearen Stuecke (`ab`, `auf`, `einspeisung`) gehen ueber
//! [`crate::backward::linear_backward_eingang`], die Norm je Strom ueber
//! [`crate::backward::rmsnorm_backward`].

use crate::backward::Grad;
use crate::fixed_point::rshift_round_i64;
use crate::integer_math::{sigmoid_nachschlagen, torfaktor};
use crate::vierstrom::Sigmoidtafel;

fn saettigen(v: i64) -> Grad {
    v.clamp(i64::from(Grad::MIN), i64::from(Grad::MAX)) as Grad
}

fn runden_i128(v: i128, shift: u32) -> i64 {
    if shift == 0 {
        return v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    }
    let halb = 1i128 << (shift - 1);
    // Runden zur naechsten, Gleichstand zur geraden Zahl, wie `rshift_round`.
    let q = (v + halb) >> shift;
    let rest = (v + halb) & ((1i128 << shift) - 1);
    let q = if rest == 0 && (q & 1) == 1 { q - 1 } else { q };
    q.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// Was [`einspeisen_rueckwaerts`] liefert, alles auf der Skala des
/// eingehenden Gradienten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Einspeisgradienten {
    /// `dL/dx`, `S * h` lang (die Identitaet).
    pub dx: Vec<Grad>,
    /// `dL/d aus`, `h` lang: `sum_s t_s * d_neu[s,·]`.
    pub d_aus: Vec<Grad>,
    /// `dL/dt`, einer je Strom: `sum_j aus_j * d_neu[s,j]`.
    pub dt: Vec<Grad>,
}

/// **Rueckwaerts durch das Einspeisen** `x_neu[s,j] = x[s,j] + t_s * aus_j`.
///
/// `d_neu` (`S * h`), `t` auf `t_frac` (wie vorwaerts uebergeben), `aus` mit
/// einer Skala je Kanal. `dt` wird je Strom exakt auf der feinsten Skala von
/// `aus` summiert und einmal gerundet.
pub fn einspeisen_rueckwaerts(
    d_neu: &[Grad],
    t: &[i64],
    t_frac: u8,
    aus: &[i16],
    aus_fracs: &[u8],
) -> Einspeisgradienten {
    let h = aus.len();
    assert_eq!(
        aus_fracs.len(),
        h,
        "einspeisen_rueckwaerts: eine Skala je Kanal"
    );
    assert_eq!(
        d_neu.len(),
        t.len() * h,
        "einspeisen_rueckwaerts: S * h Gradienten"
    );
    let f = aus_fracs.iter().copied().max().unwrap_or(0);
    let d_aus = (0..h)
        .map(|j| {
            let summe: i128 = t
                .iter()
                .enumerate()
                .map(|(s, &ts)| i128::from(ts) * i128::from(d_neu[s * h + j]))
                .sum();
            saettigen(runden_i128(summe, u32::from(t_frac)))
        })
        .collect();
    let dt = (0..t.len())
        .map(|s| {
            let summe: i128 = (0..h)
                .map(|j| (i128::from(aus[j]) * i128::from(d_neu[s * h + j])) << (f - aus_fracs[j]))
                .sum();
            saettigen(runden_i128(summe, u32::from(f)))
        })
        .collect();
    Einspeisgradienten {
        dx: d_neu.to_vec(),
        d_aus,
        dt,
    }
}

/// **Rueckwaerts durch die Einspeisefaktoren** `t = 2 sigmoid(roh)`.
///
/// `t` wie vorwaerts geliefert, auf `t_frac` (das ist `sig.aus_frac - 1`).
/// Die Ableitung `dt/droh = 2 sigmoid (1 - sigmoid) = t (1 - t/2)`, ganzzahlig
/// `D = t - rshift_round(t * t, t_frac + 1)` auf `t_frac`.
pub fn faktoren_rueckwaerts(dt: &[Grad], t: &[i64], t_frac: u8) -> Vec<Grad> {
    assert_eq!(
        dt.len(),
        t.len(),
        "faktoren_rueckwaerts: ein Gradient je Faktor"
    );
    dt.iter()
        .zip(t)
        .map(|(&g, &ts)| {
            let d = ts - rshift_round_i64(ts * ts, t_frac + 1);
            saettigen(rshift_round_i64(i64::from(g) * d, t_frac))
        })
        .collect()
}

/// Was [`mischen_rueckwaerts`] liefert, auf der Skala des eingehenden
/// Gradienten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mischgradienten {
    /// `dL/d xn`, `S * h`.
    pub dxn: Vec<Grad>,
    /// `dL/du`, `S * h`.
    pub du: Vec<Grad>,
}

/// **Rueckwaerts durch das Mischen** `ein_j = sum_s g(u[s,j]) * xn[s,j]` mit
/// `g = sigmoid` ([`torfaktor`], auf `sig.aus_frac`).
///
/// `dxn[s,j] = g * d_ein_j`, `du[s,j] = d_ein_j * xn[s,j] * g (1 - g)`.
pub fn mischen_rueckwaerts(
    d_ein: &[Grad],
    u: &[i16],
    u_frac: u8,
    xn: &[i16],
    xn_frac: u8,
    sig: &Sigmoidtafel<'_>,
) -> Mischgradienten {
    let h = d_ein.len();
    assert_eq!(
        u.len(),
        xn.len(),
        "mischen_rueckwaerts: Breiten verschieden"
    );
    assert!(
        h > 0 && xn.len().is_multiple_of(h),
        "mischen_rueckwaerts: S * h"
    );
    let gf = sig.aus_frac;
    let mut dxn = Vec::with_capacity(xn.len());
    let mut du = Vec::with_capacity(xn.len());
    for c in 0..xn.len() {
        let d = i64::from(d_ein[c % h]);
        let g = torfaktor(u[c], u_frac, sig.lut, sig.versatz, sig.ein_frac, gf);
        let gp = g - rshift_round_i64(g * g, gf);
        dxn.push(saettigen(rshift_round_i64(g * d, gf)));
        du.push(saettigen(runden_i128(
            i128::from(d) * i128::from(xn[c]) * i128::from(gp),
            u32::from(xn_frac) + u32::from(gf),
        )));
    }
    Mischgradienten { dxn, du }
}

/// **Rueckwaerts durch `silu_zerlegt`** (`x * sigmoid(x)`): je Eintrag
/// `silu'(x) = s (1 + x (1 - s))` mit `s = sigmoid(x)` aus derselben Tafel wie
/// vorwaerts.
///
/// ⛔️ **Nicht die Gradiententafel der SiLU-Tabelle** ([`crate::backward::silu_backward`]):
/// Der Torblock rechnet vorwaerts die Zerlegung (Fund 417), und die Ableitung
/// gehoert zur Funktion, die gerechnet wird.
///
/// `x` auf `x_frac`; der Eingang der Tafel wird wie vorwaerts auf
/// `sig.ein_frac` gebracht.
pub fn silu_zerlegt_rueckwaerts(
    g: &[Grad],
    x: &[i16],
    x_frac: u8,
    sig: &Sigmoidtafel<'_>,
) -> Vec<Grad> {
    assert_eq!(
        g.len(),
        x.len(),
        "silu_zerlegt_rueckwaerts: Laengen verschieden"
    );
    let sf = sig.aus_frac;
    g.iter()
        .zip(x)
        .map(|(&gi, &xi)| {
            let arg = crate::fixed_point::rescale_i64(i64::from(xi), x_frac, sig.ein_frac);
            let arg = arg.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let s = sigmoid_nachschlagen(arg, sig.lut, sig.versatz, sig.ein_frac, sf);
            // 1 - s auf sf, x (1 - s) auf x_frac + sf, dann auf sf.
            let eins = 1i64 << sf;
            let x_mal = runden_i128(i128::from(xi) * i128::from(eins - s), u32::from(x_frac));
            let ableitung = runden_i128(i128::from(s) * i128::from(eins + x_mal), u32::from(sf));
            saettigen(rshift_round_i64(i64::from(gi) * ableitung, sf))
        })
        .collect()
}

#[cfg(test)]
mod proben {
    use super::*;
    use crate::vierstrom::{einspeisen, einspeisung_faktoren, tor_mischen};

    /// Dieselbe Tafel wie die Proben der Zustandsschicht: Eingang auf 9 Bit,
    /// Ausgang auf 14, Versatz 8192.
    fn tafel() -> Vec<i16> {
        (0..2 * 8192)
            .map(|i| {
                let x = (i as f64 - 8192.0) / 512.0;
                (1.0 / (1.0 + (-x).exp()) * 16384.0).round() as i16
            })
            .collect()
    }

    fn sig(lut: &[i16]) -> Sigmoidtafel<'_> {
        Sigmoidtafel {
            lut,
            versatz: 8192,
            ein_frac: 9,
            aus_frac: 14,
        }
    }

    fn zufall(n: usize, saat: u64, spanne: i64) -> Vec<i64> {
        let mut s = saat.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s % (2 * spanne as u64 + 1)) as i64 - spanne
            })
            .collect()
    }

    /// Mittig gemessene Ableitung eines reellen Verlusts gegen die
    /// Vorhersage: Verhaeltnis nahe eins.
    fn nahe(gemessen: f64, vorhergesagt: f64, toleranz: f64, was: &str) {
        let skala = gemessen.abs().max(vorhergesagt.abs()).max(1e-9);
        assert!(
            (gemessen - vorhergesagt).abs() / skala < toleranz,
            "{was}: gemessen {gemessen}, vorhergesagt {vorhergesagt}"
        );
    }

    /// ⛔️ **Endliche Differenzen am ganzzahligen Vorwaertsweg**: Verlust
    /// `L = sum w * x_neu` (reell), gestoert wird je ein Eingang.
    #[test]
    fn einspeisen_rueckwaerts_trifft_die_endlichen_differenzen() {
        let (s_n, h) = (4usize, 16usize);
        // ⚠️ Werte so, dass kein Ausgang auf `ziel` klemmt; sonst misst die
        //   Differenz die Saettigung und nicht die Ableitung.
        let x: Vec<i16> = zufall(s_n * h, 3, 1500).iter().map(|&v| v as i16).collect();
        let x_fracs = vec![10u8; s_n * h];
        let aus: Vec<i16> = zufall(h, 5, 2000).iter().map(|&v| v as i16).collect();
        let aus_fracs: Vec<u8> = (0..h).map(|j| 9 + (j % 3) as u8).collect();
        let t_frac = 13u8;
        let t: Vec<i64> = zufall(s_n, 7, 8000)
            .iter()
            .map(|&v| v.abs() + 100)
            .collect();
        let ziel = vec![12u8; s_n * h];
        let g_frac = 16u8;
        let w: Vec<i64> = zufall(s_n * h, 11, 1 << 14);
        let verlust = |x: &[i16], t: &[i64], aus: &[i16]| -> f64 {
            einspeisen(x, &x_fracs, t, t_frac, aus, &aus_fracs, &ziel)
                .iter()
                .zip(&w)
                .map(|(&v, &wi)| f64::from(v) / 4096.0 * (wi as f64) / f64::from(1u32 << g_frac))
                .sum()
        };
        let d_neu: Vec<Grad> = w.iter().map(|&v| v as Grad).collect();
        let r = einspeisen_rueckwaerts(&d_neu, &t, t_frac, &aus, &aus_fracs);
        for j in [0usize, 5, 11] {
            let k = 64i16;
            let mut a1 = aus.clone();
            a1[j] += k;
            let mut a2 = aus.clone();
            a2[j] -= k;
            let gemessen = (verlust(&x, &t, &a1) - verlust(&x, &t, &a2))
                / (2.0 * f64::from(k) / f64::from(1u32 << aus_fracs[j]));
            nahe(
                gemessen,
                f64::from(r.d_aus[j]) / f64::from(1u32 << g_frac),
                0.02,
                &format!("d_aus[{j}]"),
            );
        }
        for s in 0..s_n {
            let k = 256i64;
            let mut t1 = t.clone();
            t1[s] += k;
            let mut t2 = t.clone();
            t2[s] -= k;
            let gemessen = (verlust(&x, &t1, &aus) - verlust(&x, &t2, &aus))
                / (2.0 * k as f64 / f64::from(1u32 << t_frac));
            nahe(
                gemessen,
                f64::from(r.dt[s]) / f64::from(1u32 << g_frac),
                0.02,
                &format!("dt[{s}]"),
            );
        }
        for c in [0usize, 17, 63] {
            let k = 64i16;
            let mut x1 = x.clone();
            x1[c] += k;
            let mut x2 = x.clone();
            x2[c] -= k;
            let gemessen = (verlust(&x1, &t, &aus) - verlust(&x2, &t, &aus))
                / (2.0 * f64::from(k) / f64::from(1u32 << x_fracs[c]));
            nahe(
                gemessen,
                f64::from(r.dx[c]) / f64::from(1u32 << g_frac),
                0.02,
                &format!("dx[{c}]"),
            );
        }
    }

    #[test]
    fn faktoren_rueckwaerts_trifft_die_endlichen_differenzen() {
        let lut = tafel();
        let sg = sig(&lut);
        let roh_frac = 10u8;
        let t_frac = sg.aus_frac - 1;
        let g_frac = 16u8;
        for (i, &roh) in [-3000i16, -400, 0, 250, 1800, 4000].iter().enumerate() {
            let t = einspeisung_faktoren(&[roh], roh_frac, &sg);
            let w = 1i64 << g_frac; // dL/dt = 1
            let d = faktoren_rueckwaerts(&[w as Grad], &t, t_frac);
            let k = 32i16;
            let t1 = einspeisung_faktoren(&[roh + k], roh_frac, &sg)[0] as f64
                / f64::from(1u32 << t_frac);
            let t2 = einspeisung_faktoren(&[roh - k], roh_frac, &sg)[0] as f64
                / f64::from(1u32 << t_frac);
            let gemessen = (t1 - t2) / (2.0 * f64::from(k) / f64::from(1u32 << roh_frac));
            nahe(
                gemessen,
                f64::from(d[0]) / f64::from(1u32 << g_frac),
                0.03,
                &format!("roh {i}"),
            );
        }
    }

    #[test]
    fn mischen_rueckwaerts_trifft_die_endlichen_differenzen() {
        let lut = tafel();
        let sg = sig(&lut);
        let (s_n, h) = (4usize, 8usize);
        let (u_frac, xn_frac, summe_frac, aus_frac, g_frac) = (10u8, 11u8, 14 + 11, 12u8, 16u8);
        let u: Vec<i16> = zufall(s_n * h, 13, 2500)
            .iter()
            .map(|&v| v as i16)
            .collect();
        let xn: Vec<i16> = zufall(s_n * h, 17, 4000)
            .iter()
            .map(|&v| v as i16)
            .collect();
        let w: Vec<i64> = zufall(h, 19, 1 << 14);
        let verlust = |u: &[i16], xn: &[i16]| -> f64 {
            tor_mischen(u, u_frac, xn, h, &sg, summe_frac, aus_frac)
                .iter()
                .zip(&w)
                .map(|(&v, &wi)| {
                    f64::from(v) / f64::from(1u32 << aus_frac) * (wi as f64)
                        / f64::from(1u32 << g_frac)
                })
                .sum()
        };
        let d_ein: Vec<Grad> = w.iter().map(|&v| v as Grad).collect();
        let r = mischen_rueckwaerts(&d_ein, &u, u_frac, &xn, xn_frac, &sg);
        for c in [0usize, 9, 20, 31] {
            let k = 48i16;
            let (mut x1, mut x2) = (xn.clone(), xn.clone());
            x1[c] += k;
            x2[c] -= k;
            let gemessen = (verlust(&u, &x1) - verlust(&u, &x2))
                / (2.0 * f64::from(k) / f64::from(1u32 << xn_frac));
            nahe(
                gemessen,
                f64::from(r.dxn[c]) / f64::from(1u32 << g_frac),
                0.03,
                &format!("dxn[{c}]"),
            );
            let (mut u1, mut u2) = (u.clone(), u.clone());
            u1[c] += k;
            u2[c] -= k;
            let gemessen = (verlust(&u1, &xn) - verlust(&u2, &xn))
                / (2.0 * f64::from(k) / f64::from(1u32 << u_frac));
            nahe(
                gemessen,
                f64::from(r.du[c]) / f64::from(1u32 << g_frac),
                0.05,
                &format!("du[{c}]"),
            );
        }
    }

    #[test]
    fn silu_zerlegt_rueckwaerts_trifft_die_endlichen_differenzen() {
        let lut = tafel();
        let sg = sig(&lut);
        // Ausgang fein genug, dass auch die kleinen Ableitungen weit links messbar sind.
        let (x_frac, aus_frac, g_frac) = (10u8, 18u8, 16u8);
        for &x in &[-6000i16, -1500, -200, 0, 300, 1200, 5000] {
            let f = |v: i16| -> f64 {
                crate::integer_math::silu_zerlegt(
                    i64::from(v),
                    x_frac,
                    sg.lut,
                    sg.versatz,
                    sg.ein_frac,
                    sg.aus_frac,
                    aus_frac,
                ) as f64
                    / f64::from(1u32 << aus_frac)
            };
            let k = 40i16;
            let gemessen = (f(x + k) - f(x - k)) / (2.0 * f64::from(k) / f64::from(1u32 << x_frac));
            let d = silu_zerlegt_rueckwaerts(&[1 << g_frac], &[x], x_frac, &sg);
            let vorhergesagt = f64::from(d[0]) / f64::from(1u32 << g_frac);
            // ⚑ Weit links ist die Ableitung klein und die Messung durch die
            //   Tafel begrenzt (sigmoid um 0,003 in Stufen von 1/16384, ueber
            //   die Stoerung knapp zwei Stufen): dort gilt ein absoluter
            //   Abstand. Die Vorhersage selbst liegt an der wahren Ableitung
            //   (x = -5,86: -0,0139 gegen -0,0137).
            if (gemessen - vorhergesagt).abs() > 0.004 {
                nahe(gemessen, vorhergesagt, 0.04, &format!("x {x}"));
            }
        }
    }

    /// ⛔️ **Skalenprobe** (Fund 179): Ein Faktor zwei an einer Skala muss als
    /// doppelter Gradient herauskommen, sonst traegt der Baustein eine
    /// falsche Einheit weiter.
    #[test]
    fn eine_doppelte_skala_halbiert_die_ableitung_nach_dem_wert() {
        let lut = tafel();
        let sg = sig(&lut);
        let (s_n, h) = (4usize, 8usize);
        let u: Vec<i16> = zufall(s_n * h, 23, 2500)
            .iter()
            .map(|&v| v as i16)
            .collect();
        let xn: Vec<i16> = zufall(s_n * h, 29, 4000)
            .iter()
            .map(|&v| v as i16)
            .collect();
        let d_ein: Vec<Grad> = zufall(h, 31, 1 << 14).iter().map(|&v| v as Grad).collect();
        // Dieselben reellen xn, einmal mit einer Stelle mehr dargestellt.
        let xn2: Vec<i16> = xn.iter().map(|&v| v.saturating_mul(2)).collect();
        let a = mischen_rueckwaerts(&d_ein, &u, 10, &xn, 11, &sg);
        let b = mischen_rueckwaerts(&d_ein, &u, 10, &xn2, 12, &sg);
        for c in 0..s_n * h {
            assert!(
                (a.du[c] - b.du[c]).abs() <= 1,
                "du[{c}]: {} gegen {}",
                a.du[c],
                b.du[c]
            );
        }
    }
}
