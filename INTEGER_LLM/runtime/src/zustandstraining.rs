//! **Der Rueckwaertspass der rekurrenten Zustandsschicht**, eine Ebene,
//! ein Fenster ab leerem Zustand.
//!
//! # ⚑ Woraus er besteht
//!
//! Der Vorwaertspass ist der der Inferenz
//! ([`IntegerModel::zustandsschicht_mit_spur`]); er hinterlaesst eine
//! [`Zustandsspur`]. Rueckwaerts laeuft dieselbe Kette in umgekehrter
//! Reihenfolge, und jedes Glied ist ein Kern, der fuer sich gegen den
//! echten Vorwaertskern geprueft ist:
//!
//! | Schritt | Kern |
//! |---|---|
//! | `out_proj` | `linear_backward_summierend` |
//! | `silu(z) * normiert` | Produktregel, `silu_backward` |
//! | torgesteuerte Norm (mit Epsilon) | `rmsnorm_backward` |
//! | Rekurrenz, je Wertkopf | `zustandsrueckweg::kopf_rueckwaerts` |
//! | `beta` und Zerfall | `zustandsrueckweg::tore_rueckwaerts` |
//! | Einheitslaenge von `q` und `k` | `rmsnorm_backward` |
//! | Faltung mit SiLU | `faltung::rueckwaerts` |
//! | die vier Projektionen | `linear_backward_summierend` |
//!
//! # ⚑ Die Skala der Gradienten
//!
//! Wie im uebrigen Trainingspfad: Ein Gradient traegt die Bruchbits eines
//! **Busses**. Hereinkommend ist das `bus` (der Gradient nach der Ausgabe
//! von `out_proj`); innen tragen alle Gradienten denselben Bus, denn die
//! Kerne der Schicht leiten nach den **reellen** Werten ab und lassen die
//! Skala des Gradienten unberuehrt. Erst die vier Eingangsprojektionen
//! rechnen auf die Skala des Eingangs um, wie `linear_backward` es ueberall
//! tut. Der Gradient nach dem Eingang kommt also auf `norm_attn_frac`.
//!
//! ⚠️ **Nur int8-Gewichte.** Ternaer gepackte Projektionen der
//! Zustandsschicht haben im Training noch keinen Weg; der Aufruf meldet
//! das mit Namen statt still falsch zu rechnen.

use integer_llm_kernels::backward::{
    rmsnorm_backward, silu_backward, silu_grad_aus_lut, silu_grad_frac, Grad,
    Normskalen,
};
use integer_llm_kernels::drehung::gradient_zurueckdrehen;
use integer_llm_kernels::fixed_point::{rescale, rshift_round_i64};
use integer_llm_kernels::integer_math::silu_nachschlagen;
use integer_llm_kernels::rmsnorm::{inv_n_q20, Rmsnormspur};
use integer_llm_kernels::trainingsschritt::begrenze;
use integer_llm_kernels::zustandsrueckweg::{kopf_rueckwaerts, tore_rueckwaerts, Kopffolge};

use crate::model::{IntegerModel, QTensor, TransformerLayer, Zustandsschicht, Zustandsspur};

/// **Die Gradienten einer Zustandsschicht** ueber ein Fenster.
///
/// Die Gewichtsgradienten sind die aeusseren Produkte `g * x` wie bei
/// `linear_backward`, je Matrix flach und zeilenweise; die der Vorspanne
/// und der Faltung beziehen sich auf deren **reelle** Werte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zustandsgradienten {
    /// Nach dem normierten Eingang, je Token, auf `norm_attn_frac`.
    pub eingang: Vec<Vec<Grad>>,
    pub in_proj_qkv: Vec<i64>,
    pub in_proj_z: Vec<i64>,
    pub in_proj_b: Vec<i64>,
    pub in_proj_a: Vec<i64>,
    pub out_proj: Vec<i64>,
    /// Die Faltungsgewichte, `kanal * KERN + j`, wie die Matrizen: `g * x`
    /// mit `x` auf `qkv_frac`.
    pub faltung: Vec<i64>,
    /// Nach dem reellen Gamma der torgesteuerten Norm.
    pub norm_gamma: Vec<i64>,
    /// Nach den reellen Vorspannen, je Wertkopf.
    pub dt_bias: Vec<i64>,
    pub exp_a: Vec<i64>,
}

/// **Der Rueckwaertspass einer Zustandsschicht.**
///
/// `d_aus[t]` ist der Gradient nach der Ausgabe von `out_proj` auf dem
/// Bus `bus`; `spur` kommt aus [`IntegerModel::zustandsschicht_mit_spur`]
/// fuer dieselbe Ebene und dieselben Gewichte `zs`. `abstand` ist der Abstand der gehaltenen Zustaende
/// in der Rekurrenz; er aendert keine Zahl, nur Speicher und Zeit.
///
/// # Panics
///
/// Wenn die Ebene nicht rekurrent ist, eine ihrer Projektionen ternaer
/// gepackt ist oder Spur und Gradient nicht zusammenpassen.
pub fn rueckwaerts(
    m: &IntegerModel,
    layer: &TransformerLayer,
    zs: &Zustandsschicht,
    spur: &Zustandsspur,
    d_aus: &[Vec<Grad>],
    bus: u8,
    abstand: usize,
) -> Zustandsgradienten {
    rueckwaerts_eingang_auf(m, layer, zs, spur, d_aus, bus, abstand, layer.scales.norm_attn_frac)
}

/// Wie [`rueckwaerts`], der Gradient nach dem Eingang aber auf
/// `eingang_frac` Bruchbits.
///
/// 📌 **Warum waehlbar** (2026-12-18): Auf `norm_attn_frac` (14 Bit am Modell
/// mit vier Stroemen) war der Eingangsgradient gegen endliche Differenzen fast
/// ueberall 0 oder 1, der Weg durch die Schicht also stumm; das Training
/// mehrerer Ebenen holt ihn deshalb feiner. Die Gewichtsgradienten aendert das
/// nicht.
#[allow(clippy::too_many_arguments)]
pub fn rueckwaerts_eingang_auf(
    m: &IntegerModel,
    layer: &TransformerLayer,
    zs: &Zustandsschicht,
    spur: &Zustandsspur,
    d_aus: &[Vec<Grad>],
    bus: u8,
    abstand: usize,
    eingang_frac: u8,
) -> Zustandsgradienten {
    let (mut eingaenge, mut gr) = rueckwaerts_gruppe(m, layer, zs, &[spur], &[d_aus], bus, abstand, eingang_frac, true);
    gr.eingang = eingaenge.pop().expect("eine Folge");
    gr
}

/// Was die Mitte des Rueckwegs je Folge liefert (zwischen out_proj und in_proj).
struct Zustandsmitte {
    d_qkv: Vec<Vec<Grad>>,
    d_z: Vec<Vec<Grad>>,
    d_b: Vec<Vec<Grad>>,
    d_a: Vec<Vec<Grad>>,
    faltung: Vec<i64>,
    norm_gamma: Vec<i64>,
    dt_bias: Vec<i64>,
    exp_a: Vec<i64>,
}

/// **Der Rueckwaertspass einer Zustandsschicht fuer eine Gruppe von Folgen**
/// (2026-12-18): `out_proj` und die vier Eingangsprojektionen je Matrix als
/// ein Stapel ueber alle Token aller Folgen (auf der Karte, wenn das Training
/// es einschaltet), die Mitte (SiLU-Tor, Norm, Rekurrenz, qk-Norm, Faltung) je
/// Folge. Die Gewichtsgradienten sind die exakten Summen ueber die Gruppe; je
/// Folge der Gradient nach dem Eingang. 📌 Je Folge und Matrix die volle
/// Gewichtssumme herunterzuladen kostete am 35B mit vier Stroemen mehr als die
/// Rekurrenz.
#[allow(clippy::too_many_arguments)]
pub fn rueckwaerts_gruppe(
    m: &IntegerModel,
    layer: &TransformerLayer,
    zs: &Zustandsschicht,
    spuren: &[&Zustandsspur],
    d_aus: &[&[Vec<Grad>]],
    bus: u8,
    abstand: usize,
    eingang_frac: u8,
    mit_gewichten: bool,
) -> (Vec<Vec<Vec<Grad>>>, Zustandsgradienten) {
    assert!(layer.ist_rekurrent(), "Ebene {} mischt nicht rekurrent", layer.layer_idx);
    assert_eq!(spuren.len(), d_aus.len(), "eine Spur je Folge");
    let sk = &zs.skalen;
    for (name, t) in [
        ("in_proj_qkv", &zs.in_proj_qkv),
        ("in_proj_z", &zs.in_proj_z),
        ("in_proj_b", &zs.in_proj_b),
        ("in_proj_a", &zs.in_proj_a),
        ("out_proj", &zs.out_proj),
    ] {
        assert!(
            !t.ist_ternaer(),
            "Ebene {}: {name} ist ternaer gepackt, und dafuer hat der Rueckwaertspass der \
             Zustandsschicht noch keinen Weg",
            layer.layer_idx
        );
    }
    for (spur, d) in spuren.iter().zip(d_aus) {
        assert_eq!(d.len(), spur.normen.len(), "ein Ausgangsgradient je Token");
    }
    let zeitspur = std::env::var_os("MYL_V2_ZEIT").is_some();
    let uhr = std::time::Instant::now();
    // --- 1. out_proj, alle Token aller Folgen als ein Stapel
    // ⚑ `mit_gewichten` falsch (fester Mischer, 2026-12-21): leere Summen der
    //   Projektionen, nur `dL/dx`; der Kern fuer `dL/dW` und dessen
    //   Herunterladen entfallen (dieselben Eingangsgradienten).
    let breite = |n: usize| if mit_gewichten { n } else { 0 };
    let mut gw_out = vec![0i64; breite(zs.out_proj.n_elements())];
    let getort_alle: Vec<&[i16]> = spuren.iter().flat_map(|s| s.getort.iter().map(Vec::as_slice)).collect();
    let d_aus_alle: Vec<&[Grad]> = d_aus.iter().flat_map(|d| d.iter().map(Vec::as_slice)).collect();
    let d_getort_alle = projektion_rueckwaerts_stapel(&zs.out_proj, &getort_alle, sk.norm_aus_frac, &d_aus_alle, bus, bus, &mut gw_out);
    let t_out = uhr.elapsed().as_millis();
    let uhr = std::time::Instant::now();
    // --- 2. bis 5. je Folge
    let mut vorne = Vec::with_capacity(spuren.len());
    let mut anfang = 0usize;
    for spur in spuren {
        let n = spur.normen.len();
        vorne.push(mitte_vorne(m, zs, spur, &d_getort_alle[anfang..anfang + n], bus));
        anfang += n;
    }
    let t_vorne = uhr.elapsed().as_millis();
    let d_rohe: Vec<Vec<Vec<Grad>>> = vorne.iter_mut().map(|v| std::mem::take(&mut v.1)).collect();
    let je_folge = rekurrenz_rueckwaerts(m, zs, spuren, &d_rohe, abstand);
    let t_rekurrenz = uhr.elapsed().as_millis() - t_vorne;
    // ⚑ Die Folgen gleichzeitig (2026-12-24; jede fuer sich, dieselben Zahlen
    //   in der Reihenfolge der Folgen).
    let mitten: Vec<Zustandsmitte> = std::thread::scope(|bereich| {
        let griffe: Vec<_> = spuren
            .iter()
            .zip(vorne)
            .zip(&je_folge)
            .map(|((spur, (d_z, _, gw_gamma)), je_kopf)| bereich.spawn(move || mitte_hinten(m, zs, spur, d_z, gw_gamma, je_kopf, bus)))
            .collect();
        griffe.into_iter().map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
    });
    let t_mitte = uhr.elapsed().as_millis();
    let uhr = std::time::Instant::now();
    // --- 6. die vier Eingangsprojektionen, je Matrix ein Stapel ueber alle Token
    let ein_frac = layer.scales.norm_attn_frac;
    let mut gw_qkv = vec![0i64; breite(zs.in_proj_qkv.n_elements())];
    let mut gw_z = vec![0i64; breite(zs.in_proj_z.n_elements())];
    let mut gw_b = vec![0i64; breite(zs.in_proj_b.n_elements())];
    let mut gw_a = vec![0i64; breite(zs.in_proj_a.n_elements())];
    let x_alle: Vec<&[i16]> = spuren.iter().flat_map(|s| s.normen.iter().map(Vec::as_slice)).collect();
    let alle = |f: fn(&Zustandsmitte) -> &Vec<Vec<Grad>>| -> Vec<&[Grad]> { mitten.iter().flat_map(|mi| f(mi).iter().map(Vec::as_slice)).collect() };
    // Die vier Projektionen sind unabhaengig: je eine in einem Faden, reihum
    // auf die bereiten Karten (bei einer Karte nacheinander auf ihr). Jede
    // schreibt nur ihre eigene Summe, also dieselben Zahlen.
    let (g_qkv, g_z, g_b, g_a) = (alle(|mi| &mi.d_qkv), alle(|mi| &mi.d_z), alle(|mi| &mi.d_b), alle(|mi| &mi.d_a));
    let teile: [Vec<Vec<Grad>>; 4] = std::thread::scope(|bereich| {
        let x = &x_alle;
        let a = bereich.spawn(|| projektion_rueckwaerts_stapel_auf(0, &zs.in_proj_qkv, x, ein_frac, &g_qkv, bus, eingang_frac, &mut gw_qkv));
        let b = bereich.spawn(|| projektion_rueckwaerts_stapel_auf(1, &zs.in_proj_z, x, ein_frac, &g_z, bus, eingang_frac, &mut gw_z));
        let c = bereich.spawn(|| projektion_rueckwaerts_stapel_auf(2, &zs.in_proj_b, x, ein_frac, &g_b, bus, eingang_frac, &mut gw_b));
        let d = bereich.spawn(|| projektion_rueckwaerts_stapel_auf(3, &zs.in_proj_a, x, ein_frac, &g_a, bus, eingang_frac, &mut gw_a));
        [a, b, c, d].map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
    });
    // Je Position verteilt (2026-12-24), dieselben Zahlen.
    let laengen: Vec<usize> = spuren.iter().map(|s| s.normen.len()).collect();
    let anfaenge: Vec<usize> = laengen.iter().scan(0usize, |a, n| { let b = *a; *a += n; Some(b) }).collect();
    let eingaenge: Vec<Vec<Vec<Grad>>> = integer_llm_kernels::trainingsschritt::je_position_verteilt(&laengen, |s, nr| {
        let t = anfaenge[s] + nr;
        (0..spuren[s].normen[nr].len()).map(|j| begrenze(teile.iter().map(|g| i64::from(g[t][j])).sum())).collect()
    });
    if zeitspur {
        eprintln!(
            "[V2 Zeit] Zustand {}: out_proj {t_out} ms, Mitte {t_mitte} ms (vorne {t_vorne}, Rekurrenz {t_rekurrenz}), in_proj {} ms ({} Folgen)",
            layer.layer_idx,
            uhr.elapsed().as_millis(),
            spuren.len()
        );
    }
    // Die Gewichtsgradienten der Mitte, exakt ueber die Folgen summiert.
    let summe = |f: fn(&Zustandsmitte) -> &Vec<i64>| -> Vec<i64> {
        let mut s = vec![0i64; f(&mitten[0]).len()];
        for mi in &mitten {
            for (z, v) in s.iter_mut().zip(f(mi)) {
                *z += *v;
            }
        }
        s
    };
    let gr = Zustandsgradienten {
        eingang: Vec::new(),
        in_proj_qkv: gw_qkv,
        in_proj_z: gw_z,
        in_proj_b: gw_b,
        in_proj_a: gw_a,
        out_proj: gw_out,
        faltung: summe(|mi| &mi.faltung),
        norm_gamma: summe(|mi| &mi.norm_gamma),
        dt_bias: summe(|mi| &mi.dt_bias),
        exp_a: summe(|mi| &mi.exp_a),
    };
    (eingaenge, gr)
}

/// Was der Rueckweg der Rekurrenz je Wertkopf liefert: die Gradienten nach
/// `q`, `k`, `v`, Zerfall und `beta`, und je Token die der Tore.
type Kopfrueckweg = (integer_llm_kernels::zustandsrueckweg::Kopfgradienten, Vec<integer_llm_kernels::zustandsrueckweg::Torgradienten>);

/// Die Mitte des Rueckwegs einer Folge (die Gruppe mit einer Folge).
#[allow(dead_code)]
fn mitte_rueckwaerts(
    m: &IntegerModel,
    zs: &Zustandsschicht,
    spur: &Zustandsspur,
    d_getort: &[Vec<Grad>],
    bus: u8,
    abstand: usize,
) -> Zustandsmitte {
    let (d_z, d_roh, gw_gamma) = mitte_vorne(m, zs, spur, d_getort, bus);
    let je_kopf = rekurrenz_rueckwaerts(m, zs, &[spur], &[d_roh], abstand).pop().expect("eine Folge");
    mitte_hinten(m, zs, spur, d_z, gw_gamma, &je_kopf, bus)
}

/// Vor der Rekurrenz: SiLU-Tor und torgesteuerte Norm. Liefert `dL/dz`, den
/// Gradienten nach dem Ausgang der Rekurrenz (`d_roh`) und den der Gammas.
#[allow(clippy::type_complexity)]
fn mitte_vorne(
    m: &IntegerModel,
    zs: &Zustandsschicht,
    spur: &Zustandsspur,
    d_getort: &[Vec<Grad>],
    bus: u8,
) -> (Vec<Vec<Grad>>, Vec<Vec<Grad>>, Vec<i64>) {
    let masse = m.zustandsmasse.as_ref().expect("ein rekurrentes Modell traegt Zustandsmasse");
    let sk = &zs.skalen;
    let n = spur.normen.len();
    let wd = masse.wert_dim;
    let wk_koepfe = masse.wert_koepfe;
    let faeden = integer_llm_kernels::fadenpool::faeden();
    // --- 2. `getort = silu(z) * normiert`
    let grad_lut = silu_grad_aus_lut(&m.silu_lut);
    let grad_frac = silu_grad_frac(m.config.silu_in_frac, m.config.silu_out_frac);
    // ⚑ Je Token unabhaengig, also ueber die Token verteilt (2026-12-19);
    // dieselben Zahlen wie der Reihe nach.
    assert_eq!(d_getort.len(), n, "ein Gradient je Token");
    let paare = integer_llm_kernels::fadenpool::verteilen(n, faeden, |t| {
        let (z, normiert, d_get) = (&spur.z[t], &spur.normiert[t], &d_getort[t]);
        let mut d_akt = Vec::with_capacity(z.len());
        let mut d_nm = Vec::with_capacity(z.len());
        for ((g, &z_i), &n_i) in d_get.iter().zip(z).zip(normiert) {
            let dom = rescale(i32::from(z_i), sk.z_frac, m.config.silu_in_frac);
            let aktiv = silu_nachschlagen(dom, &m.silu_lut, m.config.silu_lut_offset, m.config.silu_in_frac, m.config.silu_out_frac);
            let g = i64::from(*g);
            d_nm.push(begrenze(rshift_round_i64(g * aktiv, m.config.silu_out_frac)));
            d_akt.push(begrenze(rshift_round_i64(g * i64::from(n_i), spur.zwischen_frac)));
        }
        let dz = silu_backward(&d_akt, z, &grad_lut, sk.z_frac, m.config.silu_in_frac, m.config.silu_lut_offset, grad_frac, bus, bus);
        (dz, d_nm)
    });
    let (d_z, d_normiert): (Vec<Vec<Grad>>, Vec<Vec<Grad>>) = paare.into_iter().unzip();

    // --- 3. die torgesteuerte Norm, je Wertkopf
    let inv_n_wert = inv_n_q20(wd);
    // Je Token verteilt; die Gammasumme danach exakt in i64.
    let je_token = integer_llm_kernels::fadenpool::verteilen(n, faeden, |t| {
        let mut aus = Vec::with_capacity(wk_koepfe * wd);
        let mut gamma = vec![0i64; wd];
        for h in 0..wk_koepfe {
            let x = &spur.roh_aus[t][h * wd..(h + 1) * wd];
            let g = &d_normiert[t][h * wd..(h + 1) * wd];
            let x_shifts = vec![spur.roh_fracs[t][h]; wd];
            let (gx, gg) = norm_rueckwaerts(
                g, x, &x_shifts, &zs.norm_gamma.data, &zs.norm_gamma.shifts, spur.normiert_spur[t][h],
                inv_n_wert, bus,
            );
            for (s, v) in gamma.iter_mut().zip(gg) {
                *s += v;
            }
            aus.extend(gx);
        }
        (aus, gamma)
    });
    let mut gw_gamma = vec![0i64; wd];
    let mut d_roh: Vec<Vec<Grad>> = Vec::with_capacity(n);
    for (aus, gamma) in je_token {
        for (s, v) in gw_gamma.iter_mut().zip(gamma) {
            *s += v;
        }
        d_roh.push(aus);
    }

    (d_z, d_roh, gw_gamma)
}

/// **Die Rekurrenz rueckwaerts fuer alle Wertkoepfe aller Folgen** einer
/// Ebene: auf der Karte in einem Aufruf (je Paar aus Folge und Kopf ein Block,
/// `beschleunigt::rueckweg::zustand_koepfe_rueckwaerts`, dieselben Zahlen), wenn
/// das Training den Rueckweg auf der Karte eingeschaltet hat; sonst je Folge
/// ueber die Koepfe verteilt auf der CPU. Die Tore danach je Kopf auf der CPU.
fn rekurrenz_rueckwaerts(
    m: &IntegerModel,
    zs: &Zustandsschicht,
    spuren: &[&Zustandsspur],
    d_rohe: &[Vec<Vec<Grad>>],
    abstand: usize,
) -> Vec<Vec<Kopfrueckweg>> {
    let masse = m.zustandsmasse.as_ref().expect("ein rekurrentes Modell traegt Zustandsmasse");
    let (sd, wd) = (masse.schluessel_dim, masse.wert_dim);
    let wk_koepfe = masse.wert_koepfe;
    let faecher = masse.auffaecherung();
    let faeden = integer_llm_kernels::fadenpool::faeden();
    let tore = zs.tore(masse, m);
    let folge_und_d = |spur: &Zustandsspur, d_roh: &[Vec<Grad>], h: usize| {
        let n = spur.normen.len();
        let s_kopf = h / faecher;
        let werte: Vec<_> = (0..n).map(|t| tore.werte(h, spur.b_roh[t][h], spur.a_roh[t][h])).collect();
        let folge = Kopffolge {
            schluessel_dim: sd,
            wert_dim: wd,
            q: (0..n).map(|t| spur.q_norm[t][s_kopf * sd..(s_kopf + 1) * sd].to_vec()).collect(),
            k: (0..n).map(|t| spur.k_norm[t][s_kopf * sd..(s_kopf + 1) * sd].to_vec()).collect(),
            v: (0..n).map(|t| spur.v_wert[t][h * wd..(h + 1) * wd].to_vec()).collect(),
            g: werte.iter().map(|w| w.g).collect(),
            beta: werte.iter().map(|w| w.beta).collect(),
        };
        let d: Vec<Vec<Grad>> = (0..n).map(|t| d_roh[t][h * wd..(h + 1) * wd].to_vec()).collect();
        (folge, d, werte)
    };
    let mit_toren = |werte: &[integer_llm_kernels::zustandsschicht::Torwerte], h: usize, gr: integer_llm_kernels::zustandsrueckweg::Kopfgradienten| -> Kopfrueckweg {
        let torgr: Vec<_> = (0..werte.len()).map(|t| tore_rueckwaerts(&tore, h, &werte[t], gr.beta[t], gr.g[t])).collect();
        (gr, torgr)
    };
    if integer_llm_kernels::ressourcen::beschleunigt::rueckweg::an() {
        let paare: Vec<_> = spuren
            .iter()
            .zip(d_rohe)
            .flat_map(|(spur, d_roh)| (0..wk_koepfe).map(move |h| (spur, d_roh, h)))
            .collect();
        let gebaut = integer_llm_kernels::fadenpool::verteilen(paare.len(), faeden, |i| {
            let (spur, d_roh, h) = paare[i];
            folge_und_d(spur, d_roh, h)
        });
        let folgen: Vec<&Kopffolge> = gebaut.iter().map(|(f, _, _)| f).collect();
        let ds: Vec<&[Vec<Grad>]> = gebaut.iter().map(|(_, d, _)| d.as_slice()).collect();
        if let Ok(grads) = integer_llm_kernels::ressourcen::beschleunigt::rueckweg::zustand_koepfe_rueckwaerts(0, &folgen, &ds) {
            let mut alle = grads.into_iter().zip(&gebaut).enumerate().map(|(i, (gr, (_, _, werte)))| mit_toren(werte, i % wk_koepfe, gr));
            return spuren.iter().map(|_| alle.by_ref().take(wk_koepfe).collect()).collect();
        }
    }
    spuren
        .iter()
        .zip(d_rohe)
        .map(|(spur, d_roh)| {
            integer_llm_kernels::fadenpool::verteilen(wk_koepfe, faeden, |h| {
                let (folge, d, werte) = folge_und_d(spur, d_roh, h);
                mit_toren(&werte, h, kopf_rueckwaerts(&folge, &d, abstand))
            })
        })
        .collect()
}

/// Nach der Rekurrenz: Zusammenfuehren je Schluesselkopf, Einheitslaenge von
/// `q` und `k`, Faltung.
fn mitte_hinten(
    m: &IntegerModel,
    zs: &Zustandsschicht,
    spur: &Zustandsspur,
    d_z: Vec<Vec<Grad>>,
    gw_gamma: Vec<i64>,
    je_kopf: &[Kopfrueckweg],
    bus: u8,
) -> Zustandsmitte {
    let masse = m.zustandsmasse.as_ref().expect("ein rekurrentes Modell traegt Zustandsmasse");
    let sk = &zs.skalen;
    let n = spur.normen.len();
    let (sd, wd) = (masse.schluessel_dim, masse.wert_dim);
    let (sk_koepfe, wk_koepfe) = (masse.schluessel_koepfe, masse.wert_koepfe);
    let k_breite = sd * sk_koepfe;
    let faecher = masse.auffaecherung();
    let faeden = integer_llm_kernels::fadenpool::faeden();
    // Zusammenfuehren: `q` und `k` je Schluesselkopf ueber seine Wertkoepfe
    // summiert, `v` je Wertkopf, die Tore je Token und Wertkopf.
    let mut d_q = vec![vec![0i64; k_breite]; n];
    let mut d_k = vec![vec![0i64; k_breite]; n];
    let mut d_v = vec![vec![0 as Grad; wk_koepfe * wd]; n];
    let mut d_b = vec![vec![0 as Grad; wk_koepfe]; n];
    let mut d_a = vec![vec![0 as Grad; wk_koepfe]; n];
    let mut gw_dt = vec![0i64; wk_koepfe];
    let mut gw_ea = vec![0i64; wk_koepfe];
    for (h, (gr, torgr)) in je_kopf.iter().enumerate() {
        let s_kopf = h / faecher;
        for t in 0..n {
            for (ziel, &g) in d_q[t][s_kopf * sd..(s_kopf + 1) * sd].iter_mut().zip(&gr.q[t]) {
                *ziel += i64::from(g);
            }
            for (ziel, &g) in d_k[t][s_kopf * sd..(s_kopf + 1) * sd].iter_mut().zip(&gr.k[t]) {
                *ziel += i64::from(g);
            }
            d_v[t][h * wd..(h + 1) * wd].copy_from_slice(&gr.v[t]);
            d_b[t][h] = torgr[t].b;
            d_a[t][h] = torgr[t].a;
            gw_dt[h] += i64::from(torgr[t].dt_bias);
            gw_ea[h] += i64::from(torgr[t].exp_a);
        }
    }

    // --- 6. Einheitslaenge von `q` und `k`, je Schluesselkopf; `v` geht
    //     durch die Umskalierung unveraendert, denn sie aendert den
    //     reellen Wert nicht.
    let einsen = (vec![1i8; sd], vec![0u8; sd]);
    let d_gefaltet: Vec<Vec<Grad>> = integer_llm_kernels::fadenpool::verteilen(n, faeden, |t| {
            let mut aus = Vec::with_capacity(spur.gefaltet[t].len());
            for (teil, d_teil, spuren, inv_n) in [
                (0usize, &d_q[t], &spur.q_normspur[t], (sd as i64) << 20),
                (1, &d_k[t], &spur.k_normspur[t], 1i64 << 20),
            ] {
                for kopf in 0..sk_koepfe {
                    let basis = teil * k_breite + kopf * sd;
                    let x = &spur.gefaltet[t][basis..basis + sd];
                    let x_shifts = &sk.konv_fracs[basis..basis + sd];
                    let g: Vec<Grad> = d_teil[kopf * sd..(kopf + 1) * sd].iter().map(|&v| begrenze(v)).collect();
                    aus.extend(norm_rueckwaerts(&g, x, x_shifts, &einsen.0, &einsen.1, spuren[kopf], inv_n, bus).0);
                }
            }
            aus.extend_from_slice(&d_v[t]);
            aus
        });

    // --- 7. die Faltung mit SiLU
    let qkv_zeilen: Vec<&[i16]> = spur.qkv.iter().map(Vec::as_slice).collect();
    let fg = integer_llm_kernels::faltung::rueckwaerts(
        &qkv_zeilen,
        &zs.conv1d.data,
        &zs.conv1d.shifts,
        sk.qkv_frac,
        &m.sigmoid_lut,
        m.sigmoid_versatz,
        m.sigmoid_ein_frac,
        m.sigmoid_aus_frac,
        &d_gefaltet,
    );

    // --- 8. die vier Eingangsprojektionen; ihr Eingang bekommt die Summe.
    Zustandsmitte {
        d_qkv: fg.ein,
        d_z,
        d_b,
        d_a,
        faltung: fg.gewicht,
        norm_gamma: gw_gamma,
        dt_bias: gw_dt,
        exp_a: gw_ea,
    }
}

/// **Eine Projektion rueckwaerts fuer alle Token**: je Token `dL/dW` in
/// `summe` addiert und `dL/dx` auf `gx_frac`, bei gedreht lesender Matrix
/// zurueckgedreht; die Matrix als ein Stapel
/// (`beschleunigt::rueckweg::projektion_stapel`: auf der Karte, wenn das Training es
/// einschaltet, sonst je Token auf der CPU; dieselben Zahlen).
///
/// ⚑ **Dieselbe Eingabe wie vorwaerts** ([`QTensor::eingang`]): `dL/dW`
/// gilt dem, was die Matrix gelesen hat.
fn projektion_rueckwaerts_stapel(
    t: &QTensor,
    xs: &[&[i16]],
    x_frac: u8,
    gs: &[&[Grad]],
    g_frac: u8,
    gx_frac: u8,
    summe: &mut [i64],
) -> Vec<Vec<Grad>> {
    projektion_rueckwaerts_stapel_auf(0, t, xs, x_frac, gs, g_frac, gx_frac, summe)
}

/// Wie [`projektion_rueckwaerts_stapel`], auf der Karte `karte` (umlaufend
/// unter den bereiten).
#[allow(clippy::too_many_arguments)]
fn projektion_rueckwaerts_stapel_auf(
    karte: usize,
    t: &QTensor,
    xs: &[&[i16]],
    x_frac: u8,
    gs: &[&[Grad]],
    g_frac: u8,
    gx_frac: u8,
    summe: &mut [i64],
) -> Vec<Vec<Grad>> {
    let eingaben: Vec<std::borrow::Cow<'_, [i16]>> = xs.iter().map(|x| t.eingang(x, x_frac).0).collect();
    let gx = integer_llm_kernels::ressourcen::beschleunigt::rueckweg::projektion_stapel_auf(
        karte,
        gs,
        &eingaben.iter().map(|e| e.as_ref()).collect::<Vec<_>>(),
        &t.data,
        t.cols(),
        &t.shifts,
        g_frac,
        gx_frac,
        summe,
    );
    match &t.drehung {
        Some(d) => gx
            .into_iter()
            .map(|g| {
                let breit: Vec<i64> = g.iter().map(|&v| i64::from(v)).collect();
                gradient_zurueckdrehen(&breit, &d.vorzeichen).into_iter().map(begrenze).collect()
            })
            .collect(),
        None => gx,
    }
}


/// **Eine RMSNorm rueckwaerts** mit der Spur des Vorwaertspasses; ein Kopf,
/// der vorwaerts null war, hat kein `r` und bekommt keinen Gradienten.
#[allow(clippy::too_many_arguments)]
fn norm_rueckwaerts(
    g: &[Grad],
    x: &[i16],
    x_shifts: &[u8],
    gamma: &[i8],
    gamma_shifts: &[u8],
    spur: Rmsnormspur,
    inv_n: i64,
    bus: u8,
) -> (Vec<Grad>, Vec<i64>) {
    let Rmsnormspur::Wert { r, norm_frac, ref_shift } = spur else {
        return (vec![0; x.len()], vec![0; x.len()]);
    };
    rmsnorm_backward(
        g,
        x,
        x_shifts,
        gamma,
        gamma_shifts,
        Normskalen { r, norm_frac, ref_shift, inv_n_q20: inv_n, g_frac: bus, gx_frac: bus },
    )
}
