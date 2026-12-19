//! **Der Rechenweg der Bauart mit vier Stroemen** (Qwen3.8-Flash-Next, seit
//! dem 2026-10-19).
//!
//! # Was anders ist als bei jedem Modell davor
//!
//! - **Vier Stroeme statt eines Residualstroms.** Der Zustand eines Tokens
//!   ist `S * H` breit (`S` Stroeme zu `H`). Vor dem Mischer und vor dem
//!   Gemisch jeder Ebene steht ein [`Torblock`]: Er normiert jeden Strom,
//!   mischt sie ueber eine Niedrigrangprojektion zu einem Eingang der Breite
//!   `H` und gibt je Strom einen Faktor, mit dem der Ausgang in diesen Strom
//!   zurueckfliesst. **Eine Norm vor Mischer oder Gemisch gibt es nicht**,
//!   und am Ende keine Schlussnorm, sondern einen letzten Torblock.
//! - **Eine N-Gramm-Einbettung** ([`Ngrammeinbettung`]) in einer Ebene: 16
//!   Tabellenzeilen je Token aus Bi- und Trigrammen, ein Tor je Strom und eine
//!   Faltung, die jede dritte Position liest.
//! - **Eine Blockauswahl** ([`Blockauswahl`]) in den Aufmerksamkeitsebenen:
//!   Ab einer bestimmten Laenge sieht jede Abfrage nur die besten Viererbloecke
//!   und den Rest am Ende.
//!
//! ⚑ **Mischer und Gemisch sind dieselben wie beim 35B**, Zeile fuer Zeile:
//! Die Achtsamkeit, die Zustandsschicht und das Expertengemisch bekommen hier
//! ihren Eingang auf einer kalibrierten Skala und liefern ihren Ausgang auf
//! einer Skala je Kanal. Neu ist, was davor und dahinter steht.
//!
//! ⚑ **Ganzzahlig von vorn bis hinten.** Die Vorlage rechnet die Mittel ueber
//! die Stroeme, die Wurzel des N-Gramm-Tors und die Blockwertung in float32;
//! hier ist jede davon eine ganze Zahl mit festgelegter Rundung.

use super::*;
use integer_llm_kernels::backward::Grad;
use integer_llm_kernels::fixed_point::{clamp_i16_from_i64, rescale, rescale_i64, rshift_round_i64};
use integer_llm_kernels::integer_math::{sigmoid_nachschlagen, silu_zerlegt};
use integer_llm_kernels::rmsnorm::{inv_n_q20, rmsnorm_i16_mit_eps};
use integer_llm_kernels::rope::rotate_half_split_i16;
use integer_llm_kernels::vierstrom::{blockauswahl, blockmittel, blockwertung, einspeisung_faktoren, tor_mischen, vorzeichenwurzel, Abstandsfaltung, Ngrammmasse};

/// **Ein Torblock**: Norm je Strom, Mischen ueber die Stroeme, und (vor
/// Mischer und Gemisch) die Faktoren, mit denen der Ausgang zurueckfliesst.
pub struct Torblock {
    /// Gamma der Norm, `S * H` lang (der Versatz `1 + w` steckt schon drin).
    pub norm: QTensor,
    /// `[R, S*H]` und `[S*H, R]`: die Niedrigrangprojektion der Mischgewichte.
    pub ab: QTensor,
    pub auf: QTensor,
    /// `[S, S*H]`: die Faktoren je Strom. `None` beim letzten Block.
    pub einspeisung: Option<QTensor>,
    /// Die Skala des Zustands vor diesem Block, je Kanal (`S * H`).
    pub ein_fracs: Vec<u8>,
    pub norm_frac: u8,
    pub ab_frac: u8,
    /// Eingang von `auf`, also `silu(ab / S)`.
    pub auf_ein_frac: u8,
    pub auf_frac: u8,
    pub einspeisung_frac: u8,
    /// Der gemischte Eingang von Mischer bzw. Gemisch bzw. Kopf.
    pub aus_frac: u8,
}

/// **Die N-Gramm-Einbettung einer Ebene.**
pub struct Ngrammeinbettung {
    pub masse: Ngrammmasse,
    pub eos: u64,
    /// `[zeilen, kopfbreite]`, int8 mit einer Skala je Zeile; eingeblendet.
    pub tabelle: QTensor,
    pub kopfbreite: usize,
    /// `[S*H, E]` und `[H, E]`.
    pub schluessel: QTensor,
    pub wert: QTensor,
    /// Die drei Normen, je `S * H` lang.
    pub norm_schluessel: QTensor,
    pub norm_abfrage: QTensor,
    pub norm_faltung: QTensor,
    /// `[S*H, kern]`, tiefenweise.
    pub faltung: QTensor,
    pub kern: usize,
    pub abstand: usize,
    /// `round(2^16 / H^(1/4))`, fuer das Tor (siehe [`vorzeichenwurzel`]).
    pub c_q16: u64,
    /// Skala des Zustands vor der Einbettung, je Kanal (`S * H`).
    pub ein_fracs: Vec<u8>,
    pub e_frac: u8,
    pub schluessel_frac: u8,
    pub schluessel_norm_frac: u8,
    pub wert_frac: u8,
    pub abfrage_norm_frac: u8,
    pub faltung_norm_frac: u8,
    pub faltung_frac: u8,
}

/// **Die Blockauswahl einer Aufmerksamkeitsebene.**
pub struct Blockauswahl {
    /// `[(koepfe + 1) * kopf_dim, H]`: erst die Abfragekoepfe, dann ein
    /// Schluessel.
    pub qk: QTensor,
    pub q_norm: QTensor,
    pub k_norm: QTensor,
    pub koepfe: usize,
    pub kopf_dim: usize,
    /// Wie viele Bloecke eine Abfrage sieht (`budget / verdichtung`).
    pub bloecke: usize,
    /// Token je Block.
    pub verdichtung: usize,
    pub q_frac: u8,
    pub k_frac: u8,
    pub q_norm_frac: u8,
    pub k_norm_frac: u8,
}

/// **Die Zwischenwerte eines Torblocks** fuer den Rueckweg
/// ([`IntegerModel::torblock_mit_spur`]).
pub struct Torblockspur {
    /// Der Zustand vor dem Block (`S * H`, auf `Torblock::ein_fracs`).
    pub x: Vec<i16>,
    /// Die Spur der Norm je Strom.
    pub normspuren: Vec<integer_llm_kernels::rmsnorm::Rmsnormspur>,
    /// Normiert, auf `norm_frac`.
    pub xn: Vec<i16>,
    /// `ab · xn` auf `ab_frac` (vor der Teilung durch S und der SiLU).
    pub d: Vec<i16>,
    /// `auf · silu(d / S)` auf `auf_frac`.
    pub u: Vec<i16>,
    /// Die Faktoren `2 sigmoid(roh / S)` auf `sigmoid_aus_frac - 1`.
    pub t: Option<Vec<i64>>,
}

/// Was eine Ebene dieser Bauart mehr hat als die Ebene selbst.
pub struct Vierstromebene {
    pub ngramm: Option<Ngrammeinbettung>,
    pub vor_mischer: Torblock,
    /// Skala des Mischerausgangs je Kanal (`H`).
    pub mischer_aus_fracs: Vec<u8>,
    pub blockauswahl: Option<Blockauswahl>,
    pub vor_gemisch: Torblock,
    pub gemisch_aus_fracs: Vec<u8>,
}

/// **Alles, was ein Modell dieser Bauart mehr hat**, einmal am Modell.
pub struct Vierstrom {
    pub stroeme: usize,
    pub ebenen: Vec<Vierstromebene>,
    pub schluss: Torblock,
    /// `2^20 / H`, fuer die Norm je Strom.
    pub inv_n_strom: i64,
}

impl Vierstrom {
    /// Die Skala des Zustands am Eingang von Ebene `i` (je Kanal), oder am
    /// Schlussblock fuer `i == Ebenen`.
    pub fn eingang(&self, i: usize) -> &[u8] {
        match self.ebenen.get(i) {
            Some(e) => match &e.ngramm {
                Some(n) => &n.ein_fracs,
                None => &e.vor_mischer.ein_fracs,
            },
            None => &self.schluss.ein_fracs,
        }
    }

    fn log2_stroeme(&self) -> u8 {
        self.stroeme.trailing_zeros() as u8
    }
}

/// Der Zustand der N-Gramm-Einbettung ueber die Folge: die Vorgaenger des
/// naechsten Tokens und das Fenster der Faltung.
#[derive(Clone, Debug)]
pub struct Ngrammzustand {
    pub kontext: Vec<u64>,
    pub faltung: Abstandsfaltung,
}

impl IntegerModel {
    fn vierstrom_teile(&self) -> &Vierstrom {
        self.vierstrom.as_deref().expect("dieses Modell hat keine vier Stroeme")
    }

    /// **Norm je Strom**: jeder der `S` Abschnitte fuer sich, mit seinem Teil
    /// der Skalen und des Gammas.
    ///
    /// ⛔️ **Mit Epsilon, wie jede Norm dieser Bauart.** Am Zufallsmodell lag
    /// `sigmoid(g) * v` vor der Faltungsnorm bei 0,005; das mittlere Quadrat
    /// war damit von der Groessenordnung `eps = 1e-6`, und ohne es wich die
    /// Norm um 30 % ab (2026-10-19). 📌 Dieselbe Lehre wie Fund 419: Eine
    /// Annahme ueber Groessenordnungen gilt fuer den Zweig, fuer den sie
    /// geprueft wurde.
    fn norm_je_strom(&self, x: &[i16], x_fracs: &[u8], gamma: &QTensor, aus_frac: u8) -> Vec<i16> {
        let vs = self.vierstrom_teile();
        let h = self.hidden_size;
        let cfg = &self.config;
        assert_eq!(x.len(), vs.stroeme * h, "Norm je Strom: Breite passt nicht");
        let mut aus = Vec::with_capacity(x.len());
        for s in 0..vs.stroeme {
            let r = s * h..(s + 1) * h;
            aus.extend(rmsnorm_i16_mit_eps(
                &x[r.clone()],
                &x_fracs[r.clone()],
                &gamma.data[r.clone()],
                &gamma.shifts[r],
                &self.rsqrt_lut,
                cfg.rsqrt_input_shift,
                cfg.rsqrt_output_frac,
                vs.inv_n_strom,
                aus_frac,
                self.norm_eps_q40,
            ));
        }
        aus
    }

    /// **Ein Torblock**: der gemischte Eingang auf `aus_frac`, und die Faktoren
    /// je Strom auf `sigmoid_aus_frac - 1` (der Wert ist `2 * sigmoid`).
    pub(crate) fn torblock(&self, tb: &Torblock, x: &[i16]) -> (Vec<i16>, Option<Vec<i64>>) {
        let vs = self.vierstrom_teile();
        let (h, ls) = (self.hidden_size, vs.log2_stroeme());
        let xn = self.norm_je_strom(x, &tb.ein_fracs, &tb.norm, tb.norm_frac);

        // `silu(ab(xn) / S)`: die Teilung ist eine Skala, kein Rechenschritt.
        // ⛔️ **`silu_zerlegt` und nicht die Silu-Tabelle** (Fund 417): Die
        //   Tabelle rastert ihren Eingang auf 1/64, und hier kommen Werte um
        //   0,05 an. Am Zufallsmodell wich schon der erste gemischte Eingang
        //   um 1,3 % ab, mit identischen Gewichten.
        let d = projektion_fuer_alle(&[&xn], &tb.ab, tb.norm_frac, tb.ab_frac).pop().expect("eine Eingabe");
        let s_val: Vec<i16> = d
            .iter()
            .map(|&v| {
                clamp_i16_from_i64(silu_zerlegt(
                    i64::from(v), tb.ab_frac + ls, &self.sigmoid_lut, self.sigmoid_versatz,
                    self.sigmoid_ein_frac, self.sigmoid_aus_frac, tb.auf_ein_frac,
                ))
            })
            .collect();
        let u = projektion_fuer_alle(&[&s_val], &tb.auf, tb.auf_ein_frac, tb.auf_frac).pop().expect("eine Eingabe");

        // Mittel ueber die Stroeme von `sigmoid(u) * xn`, in i64.
        let sig = self.sigmoidtafel();
        let ein = tor_mischen(&u, tb.auf_frac, &xn, h, &sig, self.sigmoid_aus_frac + tb.norm_frac + ls, tb.aus_frac);

        // `2 * sigmoid`: derselbe Tabellenwert, eine Stelle groeber gelesen.
        let faktoren = tb.einspeisung.as_ref().map(|einsp| {
            let roh = projektion_fuer_alle(&[&xn], einsp, tb.norm_frac, tb.einspeisung_frac).pop().expect("eine Eingabe");
            einspeisung_faktoren(&roh, tb.einspeisung_frac + ls, &sig)
        });
        (ein, faktoren)
    }

    /// **Ein Torblock mit Spur fuer den Rueckweg** (Training, Stufe V1):
    /// dieselbe Rechnung wie [`Self::torblock`], dazu die Zwischenwerte.
    ///
    /// ⛔️ Muss Zahl fuer Zahl dasselbe liefern wie [`Self::torblock`]; eine
    /// Probe haelt das fest. Die Norm rechnet hier mit Spur
    /// (`rmsnorm_i16_mit_eps_und_spur`), sonst ist der Weg derselbe.
    pub fn torblock_mit_spur(&self, tb: &Torblock, x: &[i16]) -> (Vec<i16>, Option<Vec<i64>>, Torblockspur) {
        let vs = self.vierstrom_teile();
        let (h, ls) = (self.hidden_size, vs.log2_stroeme());
        let cfg = &self.config;
        let mut normspuren = Vec::with_capacity(vs.stroeme);
        let mut xn = Vec::with_capacity(x.len());
        for s in 0..vs.stroeme {
            let r = s * h..(s + 1) * h;
            let mut sp = integer_llm_kernels::rmsnorm::Rmsnormspur::default();
            xn.extend(integer_llm_kernels::rmsnorm::rmsnorm_i16_mit_eps_und_spur(
                &x[r.clone()],
                &tb.ein_fracs[r.clone()],
                &tb.norm.data[r.clone()],
                &tb.norm.shifts[r],
                &self.rsqrt_lut,
                cfg.rsqrt_input_shift,
                cfg.rsqrt_output_frac,
                vs.inv_n_strom,
                tb.norm_frac,
                self.norm_eps_q40,
                Some(&mut sp),
            ));
            normspuren.push(sp);
        }
        let d = projektion_fuer_alle(&[&xn], &tb.ab, tb.norm_frac, tb.ab_frac).pop().expect("eine Eingabe");
        let s_val: Vec<i16> = d
            .iter()
            .map(|&v| {
                clamp_i16_from_i64(silu_zerlegt(
                    i64::from(v), tb.ab_frac + ls, &self.sigmoid_lut, self.sigmoid_versatz,
                    self.sigmoid_ein_frac, self.sigmoid_aus_frac, tb.auf_ein_frac,
                ))
            })
            .collect();
        let u = projektion_fuer_alle(&[&s_val], &tb.auf, tb.auf_ein_frac, tb.auf_frac).pop().expect("eine Eingabe");
        let sig = self.sigmoidtafel();
        let ein = tor_mischen(&u, tb.auf_frac, &xn, h, &sig, self.sigmoid_aus_frac + tb.norm_frac + ls, tb.aus_frac);
        let roh = tb.einspeisung.as_ref().map(|einsp| projektion_fuer_alle(&[&xn], einsp, tb.norm_frac, tb.einspeisung_frac).pop().expect("eine Eingabe"));
        let faktoren = roh.as_ref().map(|r| einspeisung_faktoren(r, tb.einspeisung_frac + ls, &sig));
        let spur = Torblockspur { x: x.to_vec(), normspuren, xn, d, u, t: faktoren.clone() };
        (ein, faktoren, spur)
    }

    /// **Torblock mit Spur fuer viele Zeilen** (2026-12-19): die Norm je
    /// Zeile ueber den Fadenpool, die drei Projektionen (`ab`, `auf`,
    /// Einspeisung) je ein Aufruf ueber alle Zeilen. Zahl fuer Zahl dasselbe
    /// wie [`Self::torblock_mit_spur`] je Zeile (jede Ausgabezeile ist ihr
    /// eigenes Skalarprodukt).
    #[allow(clippy::type_complexity)]
    pub fn torblock_mit_spur_stapel(&self, tb: &Torblock, xs: &[&[i16]]) -> Vec<(Vec<i16>, Option<Vec<i64>>, Torblockspur)> {
        if xs.len() < 2 {
            return xs.iter().map(|x| self.torblock_mit_spur(tb, x)).collect();
        }
        let vs = self.vierstrom_teile();
        let (h, ls) = (self.hidden_size, vs.log2_stroeme());
        let cfg = &self.config;
        let faeden = integer_llm_kernels::fadenpool::faeden();
        let normiert = integer_llm_kernels::fadenpool::verteilen(xs.len(), faeden, |i| {
            let x = xs[i];
            let mut normspuren = Vec::with_capacity(vs.stroeme);
            let mut xn = Vec::with_capacity(x.len());
            for s in 0..vs.stroeme {
                let r = s * h..(s + 1) * h;
                let mut sp = integer_llm_kernels::rmsnorm::Rmsnormspur::default();
                xn.extend(integer_llm_kernels::rmsnorm::rmsnorm_i16_mit_eps_und_spur(
                    &x[r.clone()],
                    &tb.ein_fracs[r.clone()],
                    &tb.norm.data[r.clone()],
                    &tb.norm.shifts[r],
                    &self.rsqrt_lut,
                    cfg.rsqrt_input_shift,
                    cfg.rsqrt_output_frac,
                    vs.inv_n_strom,
                    tb.norm_frac,
                    self.norm_eps_q40,
                    Some(&mut sp),
                ));
                normspuren.push(sp);
            }
            (xn, normspuren)
        });
        let xn_alle: Vec<&[i16]> = normiert.iter().map(|(xn, _)| xn.as_slice()).collect();
        let d_alle = projektion_fuer_alle(&xn_alle, &tb.ab, tb.norm_frac, tb.ab_frac);
        let s_alle: Vec<Vec<i16>> = d_alle
            .iter()
            .map(|d| {
                d.iter()
                    .map(|&v| {
                        clamp_i16_from_i64(silu_zerlegt(
                            i64::from(v), tb.ab_frac + ls, &self.sigmoid_lut, self.sigmoid_versatz,
                            self.sigmoid_ein_frac, self.sigmoid_aus_frac, tb.auf_ein_frac,
                        ))
                    })
                    .collect()
            })
            .collect();
        let u_alle = projektion_fuer_alle(&s_alle.iter().map(Vec::as_slice).collect::<Vec<_>>(), &tb.auf, tb.auf_ein_frac, tb.auf_frac);
        let roh_alle = tb.einspeisung.as_ref().map(|einsp| projektion_fuer_alle(&xn_alle, einsp, tb.norm_frac, tb.einspeisung_frac));
        let sig = self.sigmoidtafel();
        let mut roh_rest = roh_alle.map(Vec::into_iter);
        normiert
            .into_iter()
            .zip(d_alle)
            .zip(u_alle)
            .zip(xs)
            .map(|((((xn, normspuren), d), u), x)| {
                let ein = tor_mischen(&u, tb.auf_frac, &xn, h, &sig, self.sigmoid_aus_frac + tb.norm_frac + ls, tb.aus_frac);
                let roh = roh_rest.as_mut().map(|r| r.next().expect("eine Einspeisung je Zeile"));
                let faktoren = roh.as_ref().map(|r| einspeisung_faktoren(r, tb.einspeisung_frac + ls, &sig));
                let spur = Torblockspur { x: x.to_vec(), normspuren, xn, d, u, t: faktoren.clone() };
                (ein, faktoren, spur)
            })
            .collect()
    }

    /// **Rueckwaerts durch einen Torblock**: aus `dL/d ein` (Breite `H`) und,
    /// vor Mischer und Gemisch, `dL/dt` (einer je Strom) der Gradient nach dem
    /// Zustand `x` (`S * H`), alles auf `g_frac`. Die Gewichte des Blocks
    /// bleiben fest (Stufe V1).
    ///
    /// ⚑ **Drei Teilungen durch `S` stehen vorwaerts nur in der Skala** (das
    /// Mittel ueber die Stroeme, der SiLU-Eingang, die Faktoren); rueckwaerts
    /// ist jede ein `rshift_round` um `log2 S` am jeweiligen Gradienten.
    pub fn torblock_rueckwaerts(&self, tb: &Torblock, spur: &Torblockspur, d_ein: &[Grad], dt: Option<&[Grad]>, g_frac: u8) -> Vec<Grad> {
        use integer_llm_kernels::backward::linear_backward_eingang;
        use integer_llm_kernels::vierstrom_rueckweg::{faktoren_rueckwaerts, mischen_rueckwaerts};
        let vs = self.vierstrom_teile();
        let (h, ls) = (self.hidden_size, vs.log2_stroeme());
        let n = vs.stroeme * h;
        assert_eq!(d_ein.len(), h, "Torblock rueckwaerts: d_ein hat die Breite H");
        for t in [Some(&tb.ab), Some(&tb.auf), tb.einspeisung.as_ref()].into_iter().flatten() {
            assert!(t.drehung.is_none(), "Torblock rueckwaerts: gedrehte Gewichte kennt dieser Weg nicht");
        }
        let teilen = |v: Grad| -> Grad { rshift_round_i64(i64::from(v), ls).clamp(i64::from(Grad::MIN), i64::from(Grad::MAX)) as Grad };
        let sig = self.sigmoidtafel();
        // Mischen: `ein` ist das Mittel, also die Summe geteilt durch S.
        let m = mischen_rueckwaerts(d_ein, &spur.u, tb.auf_frac, &spur.xn, tb.norm_frac, &sig);
        let mut dxn: Vec<i64> = m.dxn.iter().map(|&v| i64::from(teilen(v))).collect();
        let du: Vec<Grad> = m.du.iter().map(|&v| teilen(v)).collect();
        for (z, v) in dxn.iter_mut().zip(self.niedrigrang_rueckwaerts(tb, spur, &du, g_frac)) {
            *z += i64::from(v);
        }
        // Einspeisefaktoren: t = 2 sigmoid(roh / S).
        if let (Some(einsp), Some(dt), Some(t)) = (tb.einspeisung.as_ref(), dt, spur.t.as_ref()) {
            let droh: Vec<Grad> = faktoren_rueckwaerts(dt, t, self.sigmoid_aus_frac - 1).iter().map(|&v| teilen(v)).collect();
            for (z, v) in dxn.iter_mut().zip(linear_backward_eingang(&droh, &einsp.data, einsp.cols(), &einsp.shifts, g_frac, g_frac)) {
                *z += i64::from(v);
            }
        }
        let dxn: Vec<Grad> = dxn.into_iter().map(|v| v.clamp(i64::from(Grad::MIN), i64::from(Grad::MAX)) as Grad).collect();
        // Norm je Strom.
        let mut dx = Vec::with_capacity(n);
        for s in 0..vs.stroeme {
            let r = s * h..(s + 1) * h;
            dx.extend(integer_llm_kernels::trainingsschritt::normrueckwaerts(
                &dxn[r.clone()],
                &spur.x[r.clone()],
                &tb.ein_fracs[r.clone()],
                &tb.norm.data[r.clone()],
                &tb.norm.shifts[r],
                &spur.normspuren[s],
                vs.inv_n_strom,
                g_frac,
                g_frac,
            ));
        }
        dx
    }

    /// **Der Kopf rueckwaerts** (Training, Stufe V1): vom Zustand nach der
    /// letzten Ebene (`S * H`, auf der Skala des Schlussblocks) ueber den
    /// Schlusstorblock und die Logits zum Verlust `-ln p(ziel)`; zurueck kommen
    /// die Logits (auf `logit_frac`) und `dL/dx` auf `g_frac`.
    ///
    /// ⚑ **Wie im bisherigen Training rueckwaerts ueber die int8-Kopie des
    /// Kopfes** (`lm_head`), vorwaerts rechnet er mit der genaueren, wo es sie
    /// gibt (`gradient_gegen` in der Trainingsschleife tut dasselbe).
    pub fn vierstrom_kopf_gradient(&self, x: &[i16], ziel: usize, logit_frac: u8, prob_frac: u8, g_frac: u8) -> (Vec<i32>, Vec<Grad>) {
        let (logits, spur) = self.vierstrom_kopf_logits(x, logit_frac);
        let dx = self.vierstrom_kopf_rueckwaerts(&logits, &spur, ziel, logit_frac, prob_frac, g_frac);
        (logits, dx)
    }

    /// Erste Haelfte von [`Self::vierstrom_kopf_gradient`]: Schluss-Torblock
    /// mit Spur und die Logits (auf der Karte, wenn sie bereit ist). ⚠️ Nicht
    /// aus mehreren Faeden zugleich: Die Logits der Karte teilen Puffer.
    pub fn vierstrom_kopf_logits(&self, x: &[i16], logit_frac: u8) -> (Vec<i32>, Torblockspur) {
        let vs = self.vierstrom_teile();
        let (ein, _, spur) = self.torblock_mit_spur(&vs.schluss, x);
        (self.logits_aus_normiertem(&ein, logit_frac), spur)
    }

    /// Zweite Haelfte: Softmax, Kreuzentropie, `lm_head` und Schluss-Torblock
    /// rueckwaerts; nur CPU, aus vielen Faeden zugleich moeglich.
    pub fn vierstrom_kopf_rueckwaerts(&self, logits: &[i32], spur: &Torblockspur, ziel: usize, logit_frac: u8, prob_frac: u8, g_frac: u8) -> Vec<Grad> {
        let vs = self.vierstrom_teile();
        let p = integer_llm_kernels::softmax::softmax_ueber_vokabular(logits, logit_frac, &self.exp_lut, self.config.exp_input_frac, prob_frac);
        let g_logits = integer_llm_kernels::backward::kreuzentropie_gradient(&p, ziel, prob_frac);
        let d_ein = integer_llm_kernels::backward::linear_backward_eingang(&g_logits, &self.lm_head.data, self.hidden_size, &self.lm_head.shifts, prob_frac, g_frac);
        self.torblock_rueckwaerts(&vs.schluss, spur, &d_ein, None, g_frac)
    }

    /// **Rueckwaerts durch den Niedrigrangzweig** `u = auf · silu(ab · xn / S)`:
    /// aus `dL/du` (`S * H`) der Anteil an `dL/d xn`, auf `g_frac`.
    pub fn niedrigrang_rueckwaerts(&self, tb: &Torblock, spur: &Torblockspur, du: &[Grad], g_frac: u8) -> Vec<Grad> {
        use integer_llm_kernels::backward::linear_backward_eingang;
        use integer_llm_kernels::vierstrom_rueckweg::silu_zerlegt_rueckwaerts;
        let ls = self.vierstrom_teile().log2_stroeme();
        let sig = self.sigmoidtafel();
        // `auf`: u = auf · silu(...).
        let ds = linear_backward_eingang(du, &tb.auf.data, tb.auf.cols(), &tb.auf.shifts, g_frac, g_frac);
        // SiLU auf `d / S`: die Ableitung nach `d / S`, dann geteilt durch S.
        let dz = silu_zerlegt_rueckwaerts(&ds, &spur.d, tb.ab_frac + ls, &sig);
        let dd: Vec<Grad> = dz.iter().map(|&v| rshift_round_i64(i64::from(v), ls).clamp(i64::from(Grad::MIN), i64::from(Grad::MAX)) as Grad).collect();
        linear_backward_eingang(&dd, &tb.ab.data, tb.ab.cols(), &tb.ab.shifts, g_frac, g_frac)
    }

    /// **`X[s] + t[s] * aus`, in alle Stroeme**, mit einer Rundung je Kanal.
    ///
    /// ⚑ Beide Summanden werden exakt auf die feinste der beteiligten Skalen
    /// gehoben (nur Linksshifts), addiert und **einmal** auf die Zielskala
    /// gebracht (Fund 31: nie einzeln klemmen, dann addieren).
    pub(crate) fn einspeisen(&self, x: &[i16], x_fracs: &[u8], t: &[i64], aus: &[i16], aus_fracs: &[u8], ziel: &[u8]) -> Vec<i16> {
        let vs = self.vierstrom_teile();
        assert_eq!(t.len(), vs.stroeme, "Einspeisen: ein Faktor je Strom");
        assert_eq!(aus.len(), self.hidden_size, "Einspeisen: Ausgang der Breite H");
        integer_llm_kernels::vierstrom::einspeisen(x, x_fracs, t, self.sigmoid_aus_frac - 1, aus, aus_fracs, ziel)
    }

    /// Die Sigmoid-Tafel des Modells mit ihren Skalen.
    pub(crate) fn sigmoidtafel(&self) -> integer_llm_kernels::vierstrom::Sigmoidtafel<'_> {
        integer_llm_kernels::vierstrom::Sigmoidtafel {
            lut: &self.sigmoid_lut,
            versatz: self.sigmoid_versatz,
            ein_frac: self.sigmoid_ein_frac,
            aus_frac: self.sigmoid_aus_frac,
        }
    }

    /// **Der Beitrag der N-Gramm-Einbettung, schon addiert**: `X + gv +
    /// silu(faltung(norm(gv)))`, auf der Skala des folgenden Torblocks.
    pub(crate) fn ngramm_addieren(&self, ne: &Ngrammeinbettung, ebene: usize, x: &[i16], token: usize, cache: &mut KVCache, ziel: &[u8]) -> Vec<i16> {
        let vs = self.vierstrom_teile();
        let (h, s_n) = (self.hidden_size, vs.stroeme);
        let breite = s_n * h;
        let zustand = self.ngrammzustand(cache, ebene, ne);
        let kennungen = ne.masse.kennungen(token as u64, &zustand.kontext);
        let e = Self::ngramm_zeilen(ne, &kennungen);
        let spos = zustand_laenge(cache);
        spur(spos, ebene, "ple_e", &e, &[ne.e_frac]);
        let k_roh = projektion_fuer_alle(&[&e], &ne.schluessel, ne.e_frac, ne.schluessel_frac).pop().expect("eine Eingabe");
        let kn = self.norm_je_strom(&k_roh, &vec![ne.schluessel_frac; breite], &ne.norm_schluessel, ne.schluessel_norm_frac);
        let v = projektion_fuer_alle(&[&e], &ne.wert, ne.e_frac, ne.wert_frac).pop().expect("eine Eingabe");
        let qn = self.norm_je_strom(x, &ne.ein_fracs, &ne.norm_abfrage, ne.abfrage_norm_frac);
        spur(spos, ebene, "ple_kn", &kn, &[ne.schluessel_norm_frac]);
        spur(spos, ebene, "ple_v", &v, &[ne.wert_frac]);
        spur(spos, ebene, "ple_qn", &qn, &[ne.abfrage_norm_frac]);

        // Das Tor je Strom: sigmoid(sign(g) sqrt(|g| / sqrt(H))).
        let g_frac = u32::from(ne.schluessel_norm_frac) + u32::from(ne.abfrage_norm_frac);
        let mut gv = Vec::with_capacity(breite);
        for s in 0..s_n {
            let r = s * h..(s + 1) * h;
            let g: i128 = kn[r.clone()].iter().zip(&qn[r]).map(|(&a, &b)| i128::from(a) * i128::from(b)).sum();
            let dom = vorzeichenwurzel(g, g_frac, ne.c_q16, u32::from(self.sigmoid_ein_frac));
            let sig = sigmoid_nachschlagen(dom, &self.sigmoid_lut, self.sigmoid_versatz, self.sigmoid_ein_frac, self.sigmoid_aus_frac);
            gv.extend(v.iter().map(|&w| clamp_i16_from_i64(rshift_round_i64(sig * i64::from(w), self.sigmoid_aus_frac))));
        }
        let n = self.norm_je_strom(&gv, &vec![ne.wert_frac; breite], &ne.norm_faltung, ne.faltung_norm_frac);
        spur(spos, ebene, "ple_gv", &gv, &[ne.wert_frac]);
        spur(spos, ebene, "ple_n", &n, &[ne.faltung_norm_frac]);

        // Faltung und Kontext schreiten fort; der Zustand gehoert der Folge.
        let zustand = self.ngrammzustand(cache, ebene, ne);
        let gefaltet = zustand.faltung.schritt(&n, ne.faltung_norm_frac, &ne.faltung.data, &ne.faltung.shifts, ne.faltung_frac);
        zustand.kontext = Ngrammmasse::weiter(&zustand.kontext, token as u64, ne.eos);
        let g16: Vec<i16> = gefaltet.iter().map(|&v| clamp_i16_from_i64(v)).collect();
        spur(spos, ebene, "ple_faltung", &g16, &[ne.faltung_frac]);

        // X + gv + silu(gefaltet), exakt auf der feinsten Skala, einmal gerundet.
        // ⚑ Silu wieder zerlegt (Fund 417), und gleich auf die Summenskala.
        let mut neu = Vec::with_capacity(breite);
        for c in 0..breite {
            let f = ne.ein_fracs[c].max(ne.wert_frac).max(ne.faltung_frac).max(ziel[c]);
            let a = silu_zerlegt(
                gefaltet[c], ne.faltung_frac, &self.sigmoid_lut, self.sigmoid_versatz,
                self.sigmoid_ein_frac, self.sigmoid_aus_frac, f,
            );
            let summe = (i64::from(x[c]) << (f - ne.ein_fracs[c])) + (i64::from(gv[c]) << (f - ne.wert_frac)) + a;
            neu.push(clamp_i16_from_i64(rescale_i64(summe, f, ziel[c])));
        }
        neu
    }

    /// Die Zeilen der Tabelle zu den Kennungen, aneinander, auf `e_frac`.
    fn ngramm_zeilen(ne: &Ngrammeinbettung, kennungen: &[u64]) -> Vec<i16> {
        let mut e = Vec::with_capacity(kennungen.len() * ne.kopfbreite);
        for &k in kennungen {
            let zeile = k as usize;
            let w = ne.tabelle.row(zeile);
            let shift = ne.tabelle.shifts[zeile];
            e.extend(w.iter().map(|&v| clamp_i16_from_i64(rescale_i64(i64::from(v), shift, ne.e_frac))));
        }
        e
    }

    /// **Die N-Gramm-Ebene auf der Karte, Teil der CPU vor dem Token**
    /// (2026-12-17, Stromweg): die Zeilen der Tabelle (sie liegen im
    /// Arbeitsspeicher) und der Puffer der Faltung zum Hinaufladen; der
    /// Kontext schreitet fort wie in [`Self::ngramm_addieren`]. Den Puffer nach
    /// dem Token setzt [`Self::ngramm_verlauf_setzen`].
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) fn ngramm_karte_vorbereiten(&self, ne: &Ngrammeinbettung, ebene: usize, token: usize, cache: &mut KVCache) -> (Vec<i16>, Vec<i16>) {
        let verlauf = self.ngrammzustand(cache, ebene, ne).faltung.verlauf().to_vec();
        (self.ngramm_karte_zeilen(ne, ebene, token, cache), verlauf)
    }

    /// Nur die Zeilen der Tabelle (der Kontext schreitet fort), ohne den
    /// Puffer der Faltung: im gebuendelten Vorlauf je Token (den Puffer
    /// braucht dort nur das erste; je Token kopiert waren es bei 25 000 Token
    /// 3,7 GB).
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) fn ngramm_karte_zeilen(&self, ne: &Ngrammeinbettung, ebene: usize, token: usize, cache: &mut KVCache) -> Vec<i16> {
        let zustand = self.ngrammzustand(cache, ebene, ne);
        let kennungen = ne.masse.kennungen(token as u64, &zustand.kontext);
        let e = Self::ngramm_zeilen(ne, &kennungen);
        zustand.kontext = Ngrammmasse::weiter(&zustand.kontext, token as u64, ne.eos);
        e
    }

    /// [`Self::ngramm_karte_zeilen`] fuer viele Token: die Kontexte der Reihe
    /// nach (jeder haengt nur an den Token davor), die Zeilen der Tabelle dann
    /// auf mehreren Faeden; dieselben Zeilen, derselbe Kontext am Ende.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) fn ngramm_karte_zeilen_viele(&self, ne: &Ngrammeinbettung, ebene: usize, tokens: &[usize], cache: &mut KVCache) -> Vec<Vec<i16>> {
        let zustand = self.ngrammzustand(cache, ebene, ne);
        let mut kontexte = Vec::with_capacity(tokens.len());
        let mut kontext = zustand.kontext.clone();
        for &t in tokens {
            let weiter = Ngrammmasse::weiter(&kontext, t as u64, ne.eos);
            kontexte.push(std::mem::replace(&mut kontext, weiter));
        }
        zustand.kontext = kontext;
        let faeden = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
        let je = tokens.len().div_ceil(faeden).max(1);
        std::thread::scope(|sc| {
            let teile: Vec<_> = tokens
                .chunks(je)
                .zip(kontexte.chunks(je))
                .map(|(ts, ks)| sc.spawn(move || ts.iter().zip(ks).map(|(&t, k)| Self::ngramm_zeilen(ne, &ne.masse.kennungen(t as u64, k))).collect::<Vec<_>>()))
                .collect();
            teile.into_iter().flat_map(|h| h.join().expect("ein Faden der N-Gramm-Zeilen ist abgestuerzt")).collect()
        })
    }

    /// Der Puffer der Faltung von der Karte zurueck in den Zustand.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) fn ngramm_verlauf_setzen(&self, ne: &Ngrammeinbettung, ebene: usize, cache: &mut KVCache, verlauf: &[i16]) {
        self.ngrammzustand(cache, ebene, ne).faltung.verlauf_setzen(verlauf);
    }

    /// Der Zustand der N-Gramm-Einbettung einer Ebene, bei Bedarf angelegt.
    fn ngrammzustand<'c>(&self, cache: &'c mut KVCache, ebene: usize, ne: &Ngrammeinbettung) -> &'c mut Ngrammzustand {
        let masse = self.zustandsmasse.as_ref().expect("die Bauart mit vier Stroemen hat rekurrente Ebenen");
        let rekurrent: Vec<bool> = self.layers.iter().map(|l| l.ist_rekurrent()).collect();
        let speicher = cache.zustand_bereit(&rekurrent, masse.wert_koepfe, masse.schluessel_dim, masse.wert_dim, masse.kanaele);
        let breite = self.vierstrom_teile().stroeme * self.hidden_size;
        speicher.ngramm_bereit(ebene, || Ngrammzustand {
            kontext: vec![ne.eos; ne.masse.ngramm - 1],
            faltung: Abstandsfaltung::leer(breite, ne.kern, ne.abstand),
        })
    }

    /// **Welche Positionen die Abfrage sieht**, oder `None` fuer alle.
    ///
    /// Schreibt den rohen Indexschluessel dieser Position und, wenn damit ein
    /// Block voll wird, dessen Schluessel.
    fn blockauswahl_rechnen(&self, ba: &Blockauswahl, ebene: usize, ein: &[i16], ein_frac: u8, pos: usize, cache: &mut KVCache) -> Option<Vec<usize>> {
        let cfg = &self.config;
        let (d, nq, r) = (ba.kopf_dim, ba.koepfe * ba.kopf_dim, ba.verdichtung);
        let mut aus_fracs = vec![ba.q_frac; nq];
        aus_fracs.extend(std::iter::repeat_n(ba.k_frac, d));
        let qk = projektion_pc_fuer_alle(&[ein], &ba.qk, ein_frac, &aus_fracs).pop().expect("eine Eingabe");
        self.blockindex_fortschreiben(ba, ebene, &qk[nq..], pos, cache);

        let half = self.drehbreite / 2;
        let inv_n = inv_n_q20(d);
        let n = pos + 1;
        let voll = n / r;
        if voll <= ba.bloecke {
            return None;
        }
        let mut q = Vec::with_capacity(nq);
        for k in 0..ba.koepfe {
            let normiert = rmsnorm_i16_mit_eps(&qk[k * d..(k + 1) * d], &vec![ba.q_frac; d], &ba.q_norm.data, &ba.q_norm.shifts, &self.rsqrt_lut, cfg.rsqrt_input_shift, cfg.rsqrt_output_frac, inv_n, ba.q_norm_frac, self.norm_eps_q40);
            q.extend(rotate_half_split_i16(&normiert, &self.cos_lut[pos * half..(pos + 1) * half], &self.sin_lut[pos * half..(pos + 1) * half], cfg.rope_frac_bits));
        }
        let wertungen: Vec<i64> = (0..voll).map(|b| blockwertung(&q, d, cache.index_block(ebene, b))).collect();
        let mut positionen = Vec::with_capacity(ba.bloecke * r + r);
        for b in blockauswahl(&wertungen, ba.bloecke) {
            positionen.extend(b * r..(b + 1) * r);
        }
        positionen.extend(voll * r..n);
        if std::env::var_os("MYL_VIERSTROM_SPUR").is_some() {
            eprintln!("{{\"auswahl\":{positionen:?},\"pos\":{pos},\"ebene\":{ebene}}}");
        }
        Some(positionen)
    }

    /// **Der Index der Blockauswahl, fortgeschrieben**: der rohe Schluessel
    /// `k` dieser Position (auf `k_frac`) in den Speicher und, wenn damit ein
    /// Block voll wird, dessen verdichteter Schluessel. Auch dann, wenn noch
    /// nicht ausgewaehlt wird (der Index muss von Anfang an stehen).
    pub(crate) fn blockindex_fortschreiben(&self, ba: &Blockauswahl, ebene: usize, k: &[i16], pos: usize, cache: &mut KVCache) {
        let cfg = &self.config;
        let (d, r) = (ba.kopf_dim, ba.verdichtung);
        cache.index_schreiben(ebene, pos, k);
        let half = self.drehbreite / 2;
        let inv_n = inv_n_q20(d);
        let voll = (pos + 1) / r;
        if voll > cache.index_bloecke(ebene) {
            let b = voll - 1;
            let roh: Vec<&[i16]> = (b * r..(b + 1) * r).map(|p| cache.index_roh(ebene, p)).collect();
            let mittel = blockmittel(&roh);
            let normiert = rmsnorm_i16_mit_eps(&mittel, &vec![ba.k_frac; d], &ba.k_norm.data, &ba.k_norm.shifts, &self.rsqrt_lut, cfg.rsqrt_input_shift, cfg.rsqrt_output_frac, inv_n, ba.k_norm_frac, self.norm_eps_q40);
            let start = b * r;
            let gedreht = rotate_half_split_i16(&normiert, &self.cos_lut[start * half..(start + 1) * half], &self.sin_lut[start * half..(start + 1) * half], cfg.rope_frac_bits);
            cache.index_block_schreiben(ebene, b, &gedreht);
        }
    }

    /// **Der Mischer einer Ebene dieser Bauart**: Achtsamkeit (mit
    /// Blockauswahl) oder Zustandsschicht, Ausgang auf `mischer_aus_fracs`.
    fn vierstrom_mischer(&self, layer: &TransformerLayer, ve: &Vierstromebene, ein: &[i16], pos: usize, cache: &mut KVCache) -> Vec<i16> {
        match &layer.mischer {
            Mischer::Zustand(zs) => self
                .zustandsmischer(layer, zs, &[ein], cache, &ve.mischer_aus_fracs)
                .pop()
                .expect("ein Token ergibt genau eine Ausgabe"),
            Mischer::Achtsamkeit(_) => {
                let [q_roh, k_flat, v_flat] =
                    self.projektionen_qkv(layer, &[ein]).pop().expect("eine Eingabe ergibt genau eine Projektion");
                let (q_flat, tor) = if self.achtsamkeit_mit_tor {
                    let (q, g) = abfrage_und_tor_trennen(&q_roh, self.num_heads, self.head_dim);
                    (q, Some(g))
                } else {
                    (q_roh, None)
                };
                let (q_heads, k_heads, v_heads) = self.koepfe_drehen(layer, &q_flat, &k_flat, &v_flat, pos);
                self.kv_schreiben(layer, &k_heads, &v_heads, pos, cache);
                let auswahl = ve
                    .blockauswahl
                    .as_ref()
                    .and_then(|ba| self.blockauswahl_rechnen(ba, layer.layer_idx, ein, layer.scales.norm_attn_frac, pos, cache));
                let attn = self.aufmerksamkeit_lesen_auswahl(layer, &q_heads, pos, cache, auswahl.as_deref());
                let attn = match tor {
                    Some(g) => self.tor_anwenden(&attn, &g, layer),
                    None => attn,
                };
                self.projektion_o(layer, &[attn.as_slice()], &ve.mischer_aus_fracs)
                    .pop()
                    .expect("eine Eingabe ergibt genau eine Projektion")
            }
        }
    }

    /// **Die erste Haelfte einer Ebene**: N-Gramm (falls die Ebene eine hat),
    /// Torblock vor dem Mischer, Mischer, Einspeisen, bis zum Zustand vor dem
    /// Torblock des Gemischs (`x_mitte`, auf `vor_gemisch.ein_fracs`).
    ///
    /// ⚑ Herausgeloest (2026-12-18), damit der Trainingsweg der letzten Ebene
    /// dieselbe Rechnung nimmt wie die Inferenz.
    pub(crate) fn vierstrom_bis_mitte(&self, layer: &TransformerLayer, ve: &Vierstromebene, x: Vec<i16>, token: usize, pos: usize, cache: &mut KVCache) -> Vec<i16> {
        let i = layer.layer_idx;
        let x = match &ve.ngramm {
            Some(ne) => {
                let x = self.ngramm_addieren(ne, i, &x, token, cache, &ve.vor_mischer.ein_fracs);
                spur(pos, i, "nach_ngramm", &x, &ve.vor_mischer.ein_fracs);
                x
            }
            None => x,
        };
        let (ein, t) = self.torblock(&ve.vor_mischer, &x);
        spur(pos, i, "ein_mischer", &ein, &[ve.vor_mischer.aus_frac]);
        let o = self.vierstrom_mischer(layer, ve, &ein, pos, cache);
        spur(pos, i, "mischer", &o, &ve.mischer_aus_fracs);
        let x_mitte = self.einspeisen(&x, &ve.vor_mischer.ein_fracs, &t.expect("vor dem Mischer gibt es Faktoren"), &o, &ve.mischer_aus_fracs, &ve.vor_gemisch.ein_fracs);
        spur(pos, i, "mitte", &x_mitte, &ve.vor_gemisch.ein_fracs);
        x_mitte
    }

    /// [`Self::vierstrom_bis_zum_letzten_gemisch`] fuer Werkzeuge ausserhalb
    /// der Kiste (der Abgleich von `vierstrom_training`).
    pub fn vierstrom_bis_zum_letzten_gemisch_oeffentlich(&self, token: usize, pos: usize, cache: &mut KVCache) -> Vec<i16> {
        self.vierstrom_bis_zum_letzten_gemisch(token, pos, cache)
    }

    /// **Die Zustaende vor dem Gemisch der letzten Ebene, auf den Karten**
    /// (Training, Stufe V1a): der gebuendelte Vorlauf des Stromwegs ueber
    /// `folge[..n-1]` mit eingeschaltetem Abgriff. `None`, wenn es keinen
    /// Stromweg gibt oder der Vorlauf nicht gebuendelt lief (dann nimmt der
    /// Aufrufer den Weg ueber [`Self::vierstrom_bis_zum_letzten_gemisch`]).
    ///
    /// ⛔️ Dieselben Zahlen wie auf der CPU; eine Probe haelt das fest.
    pub fn vierstrom_mitten_auf_karten(&self, folge: &[usize]) -> Option<Vec<Vec<i16>>> {
        self.vierstrom_abgriff_auf_karten(folge).map(|(_, mitte)| mitte)
    }

    /// Wie [`Self::vierstrom_mitten_auf_karten`], dazu je Token der Eingang der
    /// letzten Ebene (fuer den Mischer im Training, Stufe V1b).
    pub fn vierstrom_abgriff_auf_karten(&self, folge: &[usize]) -> Option<(Vec<Vec<i16>>, Vec<Vec<i16>>)> {
        self.vierstrom_abgriff_ab(folge, self.num_layers - 1)
    }

    /// Wie [`Self::vierstrom_abgriff_auf_karten`], der Eingang aber an der
    /// Ebene `von` (Training mehrerer Ebenen, Stufe V2).
    pub fn vierstrom_abgriff_ab(&self, folge: &[usize], von: usize) -> Option<(Vec<Vec<i16>>, Vec<Vec<i16>>)> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        {
            let _ = (folge, von);
            None
        }
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            let n = folge.len().checked_sub(1)?;
            if n < 2 {
                return None;
            }
            let weg = self.stromweg.get_or_init(|| crate::stromweg::Stromweg::bauen(self)).as_ref()?;
            let mut cache = KVCache::new(self.num_layers, self.num_kv_heads);
            weg.abgriff_beginnen(von);
            let _ = self.vorbereiten_stapel(&folge[..n], 0, &mut cache);
            let ab = weg.abgriff_nehmen()?;
            (ab.mitte.len() == n && ab.eingang.len() == n).then_some((ab.eingang, ab.mitte))
        }
    }

    /// **Ein Token bis vor das Gemisch der letzten Ebene** (Training, Stufe V1):
    /// alle Ebenen davor vollstaendig, die letzte bis `x_mitte`. Fuellt den
    /// Speicher wie die Inferenz.
    pub(crate) fn vierstrom_bis_zum_letzten_gemisch(&self, token: usize, pos: usize, cache: &mut KVCache) -> Vec<i16> {
        self.vierstrom_eingang_und_mitte(token, pos, cache).1
    }

    /// Wie [`Self::vierstrom_bis_zum_letzten_gemisch`], dazu der Eingang der
    /// letzten Ebene (fuer den Mischer im Training, Stufe V1b).
    pub fn vierstrom_eingang_und_mitte(&self, token: usize, pos: usize, cache: &mut KVCache) -> (Vec<i16>, Vec<i16>) {
        self.vierstrom_eingang_ab(token, pos, cache, self.layers.len() - 1)
    }

    /// Wie [`Self::vierstrom_eingang_und_mitte`], der Eingang aber an der
    /// Ebene `von` (Stufe V2). Bei einer Ebene mit N-Gramm ist es der Eingang
    /// vor ihm (anders als der Abgriff auf der Karte); das Training lehnt
    /// solche Ebenen ab.
    pub fn vierstrom_eingang_ab(&self, token: usize, pos: usize, cache: &mut KVCache, von: usize) -> (Vec<i16>, Vec<i16>) {
        let vs = self.vierstrom_teile();
        let h = self.hidden_size;
        let erste = vs.eingang(0);
        let emb = self.embedding_table.row(token);
        let emb_shift = self.embedding_table.shifts[token];
        let mut x: Vec<i16> = (0..vs.stroeme * h)
            .map(|c| clamp_i16(rescale(i32::from(emb[c % h]), emb_shift, erste[c])))
            .collect();
        let letzte = self.layers.len() - 1;
        let mut eingang = Vec::new();
        for (i, layer) in self.layers.iter().enumerate().take(letzte) {
            if i == von {
                eingang = x.clone();
            }
            x = self.vierstrom_ebene(layer, &vs.ebenen[i], x, token, pos, cache, vs.eingang(i + 1), None);
        }
        if von >= letzte {
            eingang = x.clone();
        }
        let mitte = self.vierstrom_bis_mitte(&self.layers[letzte], &vs.ebenen[letzte], x, token, pos, cache);
        (eingang, mitte)
    }

    /// **Eine Ebene dieser Bauart fuer ein Token.** Ausgang auf `ziel`.
    #[allow(clippy::too_many_arguments)]
    fn vierstrom_ebene(
        &self,
        layer: &TransformerLayer,
        ve: &Vierstromebene,
        x: Vec<i16>,
        token: usize,
        pos: usize,
        cache: &mut KVCache,
        ziel: &[u8],
        mut auf: Option<&mut crate::mitschnitt::Ebenenmitschnitt>,
    ) -> Vec<i16> {
        let i = layer.layer_idx;
        let x_mitte = self.vierstrom_bis_mitte(layer, ve, x, token, pos, cache);

        let (ein2, t2) = self.torblock(&ve.vor_gemisch, &x_mitte);
        spur(pos, i, "ein_gemisch", &ein2, &[ve.vor_gemisch.aus_frac]);
        // ⚑ **Der Mitschnitt des Gemischs**, im Format des Trainings: der
        //   Eingang des Gemischs steht dort, wo bei einem Residualstrom die
        //   Norm vor dem MLP steht (`norm_mitte`). `expertenmitschnitt` und
        //   damit der Bau in vier Bit lesen genau das.
        if let Some(a) = auf.as_mut() {
            a.norm_mitte = ein2.clone();
        }
        let f = match &layer.ffn {
            Feedforward::Moe(moe) => {
                let mut spur_moe = auf.as_ref().map(|_| crate::mitschnitt::Moespur::default());
                let f = self.moe_vorwaerts(moe, &ein2, &layer.scales, &self.config, &ve.gemisch_aus_fracs, None, layer.layer_idx, spur_moe.as_mut());
                if let (Some(a), Some(sp)) = (auf.as_mut(), spur_moe) {
                    a.mlp = crate::mitschnitt::Mlpteil::Expertengemisch {
                        experten: sp.experten,
                        gewichte: sp.gewichte,
                        ausgaben: sp.ausgaben,
                        teile: sp.teile,
                        logits: sp.logits,
                    };
                }
                f
            }
            Feedforward::Dense(mlp) => self.mlp_vorwaerts(mlp, &ein2, &layer.scales, &self.config, &ve.gemisch_aus_fracs, None),
        };
        spur(pos, i, "gemisch", &f, &ve.gemisch_aus_fracs);
        let aus = self.einspeisen(&x_mitte, &ve.vor_gemisch.ein_fracs, &t2.expect("vor dem Gemisch gibt es Faktoren"), &f, &ve.gemisch_aus_fracs, ziel);
        spur(pos, i, "aus", &aus, ziel);
        aus
    }

    /// **Ein Token durch alle Ebenen und den Schlussblock**: der gemischte
    /// Eingang des Kopfes, auf `final_norm_frac`.
    pub(super) fn vierstrom_durch(&self, token: usize, pos: usize, cache: &mut KVCache) -> Vec<i16> {
        if let Some((ein, _)) = self.vierstrom_auf_karten(token, pos, cache, false) {
            return ein;
        }
        self.vierstrom_durch_mit(token, pos, cache, None)
    }

    /// **Zuerst der Stromweg** (12.104 R7): der ganze Token auf den Karten,
    /// mit `kopf` samt dem Kopf im Strom der Karte (dann kommen die Logits
    /// mit). Geht er nicht, verteilt der Ressourcenverteiler die Matrizen
    /// (Matrixweg); laesst er einen Token aus (ab der Laenge der
    /// Blockauswahl), kommt `None`, und der Token rechnet auf der CPU.
    #[allow(clippy::type_complexity)]
    fn vierstrom_auf_karten(&self, token: usize, pos: usize, cache: &mut KVCache, kopf: bool) -> Option<(Vec<i16>, Option<Vec<i32>>)> {
        #[cfg(not(any(feature = "cuda", feature = "rocm")))]
        let _ = (token, pos, &cache, kopf);
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            match self.stromweg.get_or_init(|| crate::stromweg::Stromweg::bauen(self)) {
                Some(weg) => {
                    if let Some(r) = weg.token(self, token, pos, cache, if kopf { self.wegkopf() } else { None }) {
                        return Some(r);
                    }
                    if std::env::var_os("MYL_STROMWEG_GRUND").is_some() {
                        eprintln!("[stromweg] Position {pos} rechnet auf der CPU (Speicher bei {})", cache.positionen_der_ebene(self.layers.iter().find(|l| !l.ist_rekurrent()).map_or(0, |l| l.layer_idx)));
                    }
                }
                None => {
                    self.kartenweg.get_or_init(|| {
                        crate::verteilung::verteilen(self);
                        None
                    });
                }
            }
        }
        None
    }

    /// **Die Logits eines Tokens samt Mitschnitt** des Gemischs je Ebene
    /// (`norm_mitte` und `mlp`), fuer `expertenmitschnitt` und den Bau in vier
    /// Bit. ⚑ Derselbe Weg wie [`IntegerModel::forward_token`], nur mit
    /// aufzeichnendem Gemisch.
    pub fn vierstrom_mit_mitschnitt(&self, token: usize, pos: usize, cache: &mut KVCache, auf: &mut crate::mitschnitt::Zwischenwerte) -> Vec<i32> {
        let ein = self.vierstrom_durch_mit(token, pos, cache, Some(auf));
        self.logits_aus_normiertem(&ein, self.config.logit_frac_bits)
    }

    fn vierstrom_durch_mit(&self, token: usize, pos: usize, cache: &mut KVCache, mut auf: Option<&mut crate::mitschnitt::Zwischenwerte>) -> Vec<i16> {
        let vs = self.vierstrom_teile();
        let h = self.hidden_size;
        let erste = vs.eingang(0);
        let emb = self.embedding_table.row(token);
        let emb_shift = self.embedding_table.shifts[token];
        let mut x: Vec<i16> = (0..vs.stroeme * h)
            .map(|c| clamp_i16(rescale(i32::from(emb[c % h]), emb_shift, erste[c])))
            .collect();
        for (i, layer) in self.layers.iter().enumerate() {
            let mut ebene_auf = auf.is_some().then(crate::mitschnitt::Ebenenmitschnitt::default);
            x = self.vierstrom_ebene(layer, &vs.ebenen[i], x, token, pos, cache, vs.eingang(i + 1), ebene_auf.as_mut());
            if let (Some(z), Some(e)) = (auf.as_deref_mut(), ebene_auf) {
                z.anhaengen(e);
            }
        }
        self.torblock(&vs.schluss, &x).0
    }

    /// **Die Logits eines Tokens** bei dieser Bauart.
    pub(super) fn vierstrom_token(&self, token: usize, pos: usize, cache: &mut KVCache) -> Vec<i32> {
        let ein = match self.vierstrom_auf_karten(token, pos, cache, true) {
            // Der Kopf rechnete schon im Strom der Karte.
            Some((_, Some(logits))) => return logits,
            Some((ein, None)) => ein,
            None => self.vierstrom_durch_mit(token, pos, cache, None),
        };
        self.logits_aus_normiertem(&ein, self.config.logit_frac_bits)
    }
}

/// **Die Spur zur Fehlersuche** (`MYL_VIERSTROM_SPUR`): eine JSON-Zeile je
/// Stufe mit den rohen Werten und ihren Skalen (eine je Kanal, oder eine fuer
/// alle). ⚑ Ohne die Variable kostet sie einen Blick in die Umgebung.
fn spur(pos: usize, ebene: usize, teil: &str, werte: &[i16], fracs: &[u8]) {
    if std::env::var_os("MYL_VIERSTROM_SPUR").is_some() {
        eprintln!("{{\"pos\":{pos},\"ebene\":{ebene},\"teil\":\"{teil}\",\"x\":{werte:?},\"fracs\":{fracs:?}}}");
    }
}

/// Die Position fuer die Spur: wie viele Token der Zustandsspeicher schon
/// gesehen hat (nur zur Fehlersuche).
fn zustand_laenge(cache: &mut KVCache) -> usize {
    cache.zustand_mut().map(|z| z.laenge()).unwrap_or(0)
}

#[cfg(test)]
mod rueckweg_proben {
    use super::*;

    /// Das Zufallsmodell der Bauart (`tests/test_flashnext_mini.py` mit
    /// `MYL_FLASHNEXT_BEHALTEN=<ordner>`), angegeben mit `MYL_VIERSTROM_MINI`.
    fn mini() -> Option<IntegerModel> {
        let p = std::env::var_os("MYL_VIERSTROM_MINI")?;
        Some(crate::loader::load_model(std::path::Path::new(&p)).expect("das Zufallsmodell laedt"))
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

    /// Steigung und Korrelation von gemessener gegen vorhergesagte
    /// Richtungsableitung ueber viele Richtungen.
    fn regression(m: &IntegerModel, tb: &Torblock, x: &[i16], w: &[i64], v: &[i64], stoerung: i64, richtungen: u64) -> (f64, f64) {
        let vs = m.vierstrom_teile();
        let n = vs.stroeme * m.hidden_size;
        let g_frac = 16u8;
        let t_frac = m.sigmoid_aus_frac - 1;
        let (_, _, spur) = m.torblock_mit_spur(tb, x);
        let verlust = |x: &[i16]| -> f64 {
            let (e, t) = m.torblock(tb, x);
            let a: f64 = e.iter().zip(w).map(|(&e, &w)| f64::from(e) / f64::from(1u32 << tb.aus_frac) * w as f64).sum();
            let b: f64 = t.map_or(0.0, |t| t.iter().zip(v).map(|(&t, &v)| t as f64 / f64::from(1u32 << t_frac) * v as f64).sum());
            (a + b) / f64::from(1u32 << g_frac)
        };
        let d_ein: Vec<Grad> = w.iter().map(|&v| v as Grad).collect();
        let dt: Vec<Grad> = v.iter().map(|&v| v as Grad).collect();
        let dx = m.torblock_rueckwaerts(tb, &spur, &d_ein, tb.einspeisung.as_ref().map(|_| dt.as_slice()), g_frac);
        let (mut mp, mut pp, mut mm) = (0.0f64, 0.0f64, 0.0f64);
        for r in 0..richtungen {
            let delta: Vec<i64> = zufall(n, 1000 + r, stoerung);
            let schritt = |vz: i64| -> Vec<i16> { x.iter().zip(&delta).map(|(&a, &d)| (i64::from(a) + vz * d) as i16).collect() };
            let g = (verlust(&schritt(1)) - verlust(&schritt(-1))) / 2.0;
            let p: f64 = dx.iter().zip(&delta).zip(&tb.ein_fracs).map(|((&g, &d), &f)| f64::from(g) / f64::from(1u32 << g_frac) * d as f64 / f64::from(1u32 << f)).sum();
            mp += g * p;
            pp += p * p;
            mm += g * g;
        }
        (mp / pp, mp / (pp.sqrt() * mm.sqrt()))
    }

    /// ⛔️ **Der Kopf rueckwaerts trifft die Richtungsableitung** des Verlusts
    /// `-ln p(ziel)` (aus den ganzzahligen Logits reell gerechnet) ueber den
    /// Zustand vor dem Schlussblock.
    #[test]
    fn der_kopf_rueckwaerts_trifft_die_richtungsableitung() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let vs = m.vierstrom_teile();
        let n = vs.stroeme * m.hidden_size;
        let (logit_frac, prob_frac, g_frac) = (16u8, 24u8, 16u8);
        for ziel in [3usize, 77, 200] {
            let x: Vec<i16> = zufall(n, 41 + ziel as u64, 3000).iter().map(|&v| v as i16).collect();
            let verlust = |x: &[i16]| -> f64 {
                let ein = m.torblock(&vs.schluss, x).0;
                let l: Vec<f64> = m.logits_aus_normiertem(&ein, logit_frac).iter().map(|&v| f64::from(v) / f64::from(1u32 << logit_frac)).collect();
                let mx = l.iter().cloned().fold(f64::MIN, f64::max);
                let z: f64 = l.iter().map(|v| (v - mx).exp()).sum();
                -(l[ziel] - mx - z.ln())
            };
            let (_, dx) = m.vierstrom_kopf_gradient(&x, ziel, logit_frac, prob_frac, g_frac);
            let (mut mp, mut pp, mut mm) = (0.0f64, 0.0f64, 0.0f64);
            for r in 0..200u64 {
                // 📌 Mit 32 Einheiten lagen die Logitaenderungen bei einem
                //   unwahrscheinlichen Ziel (p = 0,00004) in der Groesse ihrer
                //   Rundung (Korrelation 0,75); ab 128 traf es (0,97 bis 0,999).
                let delta: Vec<i64> = zufall(n, 5000 + r, 128);
                let schritt = |vz: i64| -> Vec<i16> { x.iter().zip(&delta).map(|(&a, &d)| (i64::from(a) + vz * d) as i16).collect() };
                let g = (verlust(&schritt(1)) - verlust(&schritt(-1))) / 2.0;
                let p: f64 = dx.iter().zip(&delta).zip(&vs.schluss.ein_fracs).map(|((&g, &d), &f)| f64::from(g) / f64::from(1u32 << g_frac) * d as f64 / f64::from(1u32 << f)).sum();
                mp += g * p;
                pp += p * p;
                mm += g * g;
            }
            let (steigung, korr) = (mp / pp, mp / (pp.sqrt() * mm.sqrt()));
            eprintln!("Kopf, Ziel {ziel}: Steigung {steigung:.3}, Korrelation {korr:.3}");
            assert!((steigung - 1.0).abs() < 0.15 && korr > 0.9, "Kopf, Ziel {ziel}: Steigung {steigung}, Korrelation {korr}");
        }
    }

    /// ⛔️ **Der Niedrigrangzweig fuer sich** (`u = auf · silu(ab · xn / S)`):
    /// Im Verbund traegt er so wenig zum Gradienten bei, dass dort selbst ein
    /// Faktor vier nicht auffiel (Gegenprobe 2026-12-18); hier wird er allein
    /// gegen die Richtungsableitung ueber `xn` gemessen.
    #[test]
    fn der_niedrigrangzweig_trifft_die_richtungsableitung() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let vs = m.vierstrom_teile();
        let n = vs.stroeme * m.hidden_size;
        let ls = vs.log2_stroeme();
        let g_frac = 16u8;
        // ⚑ Dazu eine Variante mit doppeltem `ab` (Zeilenshifts - 1): Im
        //   Zufallsmodell liegen die SiLU-Argumente nahe null, wo silu' kaum von
        //   ihnen abhaengt, und eine falsche Eingangsskala fiele nicht auf
        //   (Gegenprobe 2026-12-18). Mit groesseren Argumenten zaehlt sie.
        let gross = |tb: &Torblock| -> Torblock {
            let mut ab = tb.ab.clone();
            ab.shifts = ab.shifts.iter().map(|&s| s.saturating_sub(1)).collect();
            Torblock {
                norm: tb.norm.clone(),
                ab,
                auf: tb.auf.clone(),
                einspeisung: tb.einspeisung.clone(),
                ein_fracs: tb.ein_fracs.clone(),
                norm_frac: tb.norm_frac,
                ab_frac: tb.ab_frac,
                auf_ein_frac: tb.auf_ein_frac,
                auf_frac: tb.auf_frac,
                einspeisung_frac: tb.einspeisung_frac,
                aus_frac: tb.aus_frac,
            }
        };
        let vergroessert = gross(&vs.ebenen[0].vor_mischer);
        for (nr, tb) in [&vs.ebenen[0].vor_mischer, &vs.schluss, &vergroessert].into_iter().enumerate() {
            let x: Vec<i16> = zufall(n, 5 + nr as u64, 3000).iter().map(|&v| v as i16).collect();
            let (_, _, spur) = m.torblock_mit_spur(tb, &x);
            let u_von = |xn: &[i16]| -> Vec<i16> {
                let d = projektion_fuer_alle(&[xn], &tb.ab, tb.norm_frac, tb.ab_frac).pop().expect("eine Eingabe");
                let s_val: Vec<i16> = d
                    .iter()
                    .map(|&v| clamp_i16_from_i64(silu_zerlegt(i64::from(v), tb.ab_frac + ls, &m.sigmoid_lut, m.sigmoid_versatz, m.sigmoid_ein_frac, m.sigmoid_aus_frac, tb.auf_ein_frac)))
                    .collect();
                projektion_fuer_alle(&[&s_val], &tb.auf, tb.auf_ein_frac, tb.auf_frac).pop().expect("eine Eingabe")
            };
            assert_eq!(u_von(&spur.xn), spur.u, "Block {nr}: der Nachbau des Zweigs rechnet anders");
            // ⛔️ Klemmt ein Wert, ist die Vorwaertsfunktion dort flach, und die
            //   Differenz misst die Saettigung statt der Ableitung (2026-12-18:
            //   mit achtfachem `ab` klemmten 7 von 16 Werten von `d`).
            let klemmt = |v: &[i16]| v.iter().filter(|&&x| x == i16::MAX || x == i16::MIN).count();
            assert_eq!(klemmt(&spur.d) + klemmt(&spur.u), 0, "Block {nr}: Werte klemmen, die Probe waere nicht aussagekraeftig");
            let c: Vec<i64> = zufall(n, 17 + nr as u64, 1 << 14);
            let verlust = |xn: &[i16]| -> f64 {
                u_von(xn).iter().zip(&c).map(|(&u, &c)| f64::from(u) / f64::from(1u32 << tb.auf_frac) * c as f64).sum::<f64>() / f64::from(1u32 << g_frac)
            };
            let du: Vec<Grad> = c.iter().map(|&v| v as Grad).collect();
            let dxn = m.niedrigrang_rueckwaerts(tb, &spur, &du, g_frac);
            let (mut mp, mut pp, mut mm) = (0.0f64, 0.0f64, 0.0f64);
            for r in 0..200u64 {
                let delta: Vec<i64> = zufall(n, 3000 + r, 16);
                let schritt = |vz: i64| -> Vec<i16> { spur.xn.iter().zip(&delta).map(|(&a, &d)| (i64::from(a) + vz * d) as i16).collect() };
                let g = (verlust(&schritt(1)) - verlust(&schritt(-1))) / 2.0;
                let p: f64 = dxn.iter().zip(&delta).map(|(&g, &d)| f64::from(g) / f64::from(1u32 << g_frac) * d as f64 / f64::from(1u32 << tb.norm_frac)).sum();
                mp += g * p;
                pp += p * p;
                mm += g * g;
            }
            let (steigung, korr) = (mp / pp, mp / (pp.sqrt() * mm.sqrt()));
            eprintln!("Block {nr}, Niedrigrang: Steigung {steigung:.3}, Korrelation {korr:.3}");
            assert!((steigung - 1.0).abs() < 0.1 && korr > 0.9, "Block {nr}, Niedrigrang: Steigung {steigung}, Korrelation {korr}");
        }
    }

    /// ⛔️ **Der Torblock als Stapel rechnet Zahl fuer Zahl wie je Zeile**
    /// (Ausgang, Faktoren und jede Groesse der Spur), an allen drei Arten von
    /// Torbloecken.
    #[test]
    fn der_torblock_als_stapel_gleicht_dem_je_zeile() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let vs = m.vierstrom_teile();
        let n = vs.stroeme * m.hidden_size;
        for (nr, tb) in [&vs.ebenen[0].vor_mischer, &vs.ebenen[1].vor_gemisch, &vs.schluss].into_iter().enumerate() {
            let xs: Vec<Vec<i16>> = (0..5).map(|k| zufall(n, 40 + 7 * nr as u64 + k, 3000).iter().map(|&v| v as i16).collect()).collect();
            let stapel = m.torblock_mit_spur_stapel(tb, &xs.iter().map(Vec::as_slice).collect::<Vec<_>>());
            assert_eq!(stapel.len(), xs.len());
            for (k, (x, (ein, t, sp))) in xs.iter().zip(stapel).enumerate() {
                let (ein1, t1, sp1) = m.torblock_mit_spur(tb, x);
                assert_eq!(ein, ein1, "Block {nr}, Zeile {k}: Ausgang");
                assert_eq!(t, t1, "Block {nr}, Zeile {k}: Faktoren");
                assert_eq!((sp.x, sp.xn, sp.d, sp.u, sp.t), (sp1.x, sp1.xn, sp1.d, sp1.u, sp1.t), "Block {nr}, Zeile {k}: Spur");
                assert_eq!(format!("{:?}", sp.normspuren), format!("{:?}", sp1.normspuren), "Block {nr}, Zeile {k}: Normspur");
            }
        }
    }

    /// ⛔️ **Die Spur rechnet wie der Vorwaertsweg, und der Rueckweg trifft
    /// die Richtungsableitung** des ganzzahligen Torblocks: Verlust
    /// `L = sum w * ein + sum v * t` (reell), mittig gemessen.
    ///
    /// 📌 **Ueber viele Richtungen, nicht ueber einzelne** (2026-12-18): Das
    /// Zufallsmodell traegt den Zustand auf 19 Bit, die Ausgaenge auf 14;
    /// eine einzelne Richtung streute zwischen 0,57 und 1,5 ohne Trend, und
    /// die Faktoren aenderten sich unter kleinen Stoerungen gar nicht. Die
    /// Steigung der Regression ueber 300 Richtungen mittelt das Rauschen der
    /// Rundung heraus; ein falscher Rueckweg verschiebt sie.
    #[test]
    fn der_torblock_rueckwaerts_trifft_die_richtungsableitung() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let vs = m.vierstrom_teile();
        let h = m.hidden_size;
        let n = vs.stroeme * h;
        for (nr, tb) in [&vs.ebenen[0].vor_mischer, &vs.ebenen[1].vor_gemisch, &vs.schluss].into_iter().enumerate() {
            let x: Vec<i16> = zufall(n, 3 + nr as u64, 3000).iter().map(|&v| v as i16).collect();
            let (ein, t) = m.torblock(tb, &x);
            let (ein2, t2, _) = m.torblock_mit_spur(tb, &x);
            assert_eq!(ein, ein2, "Block {nr}: die Spur rechnet anders als der Vorwaertsweg");
            assert_eq!(t, t2, "Block {nr}: Faktoren verschieden");
            let w: Vec<i64> = zufall(h, 11 + nr as u64, 1 << 14);
            let null_v = vec![0i64; vs.stroeme];
            let (steigung, korr) = regression(&m, tb, &x, &w, &null_v, 32, 300);
            eprintln!("Block {nr}, Pfad ein: Steigung {steigung:.3}, Korrelation {korr:.3}");
            assert!((steigung - 1.0).abs() < 0.1 && korr > 0.9, "Block {nr}, Pfad ein: Steigung {steigung}, Korrelation {korr}");
            if tb.einspeisung.is_some() {
                let null_w = vec![0i64; h];
                let v: Vec<i64> = zufall(vs.stroeme, 13 + nr as u64, 1 << 14);
                let (steigung, korr) = regression(&m, tb, &x, &null_w, &v, 96, 300);
                eprintln!("Block {nr}, Pfad Faktoren: Steigung {steigung:.3}, Korrelation {korr:.3}");
                assert!((steigung - 1.0).abs() < 0.2 && korr > 0.5, "Block {nr}, Pfad Faktoren: Steigung {steigung}, Korrelation {korr}");
            }
        }
    }
}
