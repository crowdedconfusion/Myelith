//! RMSNorm – Integer-Implementierung (theta_v 0.5.0)
//!
//! Eingang: int16-Residualstrom; Ausgang: int16-Aktivierung auf einer
//! kalibrierten Per-Layer-Skala. Reine Ganzzahlarithmetik ohne Division im
//! Hot-Path (spec: shift_semantics = arithmetic_right_shift).
// Die Kernel-Signaturen tragen den vollstaendigen Fixed-Point-Vertrag:
// Eingangs- und Ausgangs-frac_bits, Per-Channel-Shifts, LUT-Parameter.
// In eine Parameter-Struct gefasst waere die Entsprechung zu den
// Referenzformeln (Whitepaper Anhang B) beim Nachrechnen nicht mehr
// ablesbar — und genau dieses Nachrechnen ist die Pruefmethode des
// Projekts. Bewusste Abweichung von clippy::too_many_arguments.
#![allow(clippy::too_many_arguments)]

use crate::fixed_point::{clamp_i16, clamp_i16_from_i64, rshift_round_i128, rshift_round_i64};

/// Reziproken-Konstante 2^20 / n (gerundet) — einmalige Initialisierung,
/// NICHT Teil des tokenweisen Hot-Path. Damit wird der Mittelwert im
/// Inferenzpfad selbst divisionsfrei: mean ≈ (sum * inv_n_q20) >> 20.
#[inline]
pub fn inv_n_q20(n: usize) -> i64 {
    assert!(n > 0, "inv_n_q20: n muss > 0 sein");
    ((1i64 << 20) + (n as i64) / 2) / (n as i64)
}

/// RMSNorm über den int16-Residualstrom mit LUT-gestütztem rsqrt.
/// Ausgang: int16-Aktivierung auf der kalibrierten Per-Layer-Skala
/// `out_frac_bits` (Numerik-Realitätsabgleich v0.12.20: Aktivierungen sind
/// int16, da reale RMSNorm-Ausgaben den int8-Bereich sprengen).
///
/// **Fund 20 (2026-08-18): `x_shifts` — Per-Channel-Eingangsskalen.** Ab
/// Qwen2.5-7B tragen wenige feste Kanäle des Residualstroms an Position 0
/// "Massive Activations" (Sun et al. 2024): absmax ~9600 gegenüber ~10 im
/// Rest — mit EINER Skala fürs ganze Segment (wie bis v0.12.43) zwingt der
/// Ausreißer alle 3584 Kanäle auf Schrittweite 0,5, das eigentliche Signal
/// wird zu Brei. Seit theta_v 0.11.0 trägt der Residualstrom deshalb, wie
/// die Gewichte seit v0.12.25, eine Skala JE KANAL.
///
/// Mathematik (alle Größen ganzzahlig, deterministisch):
/// - Sei `ref = min(x_shifts)` (i. d. R. der Ausreißer-Kanal). Für die
///   Varianzsumme werden alle `x_i²` auf diese gemeinsame Skala
///   ausgerichtet: `sq_i = x_i² >> 2·(x_shifts[i] − ref)`. Kanäle mit
///   höherem Shift (feinere Auflösung, kleinerer Realwert) tragen dabei
///   weniger zur Summe bei — korrekt, denn ihr Quadrat ist bei genügend
///   kleinerem Realwert tatsächlich vernachlässigbar gegenüber dem
///   Ausreißer.
/// - `M = mean(sq_i)` via `(sum * inv_n_q20) >> 20`, referenziert auf `ref`
///   (bei uniformen Shifts identisch zur alten Definition — dann ist
///   `ref` der gemeinsame Shift und alle `x_shifts[i] − ref = 0`, also
///   `sq_i = x_i²` wie zuvor).
/// - Dynamischer gerader Index-Shift `q` wie zuvor (spec:
///   rsqrt.index_normalization = "dynamic_even_shift"), angewandt auf das
///   `ref`-referenzierte `M`.
/// - `lut[idx]` liefert wie zuvor `round(rsqrt(...) * 2^lut_output_frac)`.
/// - **Ausgabe pro Kanal:** `total_frac_i = norm_frac + gamma_shifts[i] +
///   (x_shifts[i] − ref)`. Der letzte Term kompensiert, dass `x[i]` hier
///   in VOLLER Auflösung (nicht auf `ref` heruntergerundet) multipliziert
///   wird — bei uniformen Shifts ist er 0 und die Formel ist bitgleich zur
///   Vorversion (siehe `test_rmsnorm_per_channel_uniform_shifts_matches_legacy`).
/// - eps (HF: 1e-6) rundet bei realistischen Residualskalen auf 0; der Fall
///   M = 0 liefert explizit Nullen (identisch zu HF: 0/sqrt(eps) = 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rmsnormspur {
    /// Noch nichts gerechnet.
    #[default]
    Leer,
    /// Der Eingang war überall null. **Es gibt kein `r`**, und das ist
    /// eine eigene Aussage: Ein `r` von null sähe aus wie ein
    /// nachgeschlagener Wert, ist aber keiner. Der Rückwärtspass gibt
    /// hier null zurück, weil die Ausgabe von keinem Eingang abhängt.
    Null,
    /// Der Kehrwert der Wurzel, **wie der Vorwärtspass ihn
    /// nachgeschlagen hat**.
    ///
    /// ⚑ **Drei Zahlen und nicht eine.** `r` allein sagt nichts: Seine
    /// Skala entsteht aus der Ausgangsskala der Tabelle, der halben
    /// Eingangsverschiebung und dem halben dynamischen Index, und die
    /// Ausrichtung der Quadratsumme (`ref_shift`) geht ebenfalls ein.
    /// Wer hier eine Zahl zusammenfasst, legt eine Lesart fest, die der
    /// Rückwärtspass nicht mehr nachprüfen kann.
    Wert {
        /// Der Tabellenwert selbst.
        r: i32,
        /// Seine Bruchstellen, bezogen auf die **Darstellung** der
        /// Quadratsumme: `lut_output_frac + lut_input_shift/2 + q/2`.
        norm_frac: u8,
        /// Die Ausrichtung, gegen die die Quadratsumme gebildet wurde:
        /// das **Maximum** der Eingangsverschiebungen (Fund 24).
        ref_shift: u8,
    },
}

/// RMSNorm über int16-Aktivierungen.
pub fn rmsnorm_i16(
    x: &[i16],
    x_shifts: &[u8],
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    inv_n_q20: i64,
    out_frac_bits: u8,
) -> Vec<i16> {
    rmsnorm_i16_mit_eps(
        x,
        x_shifts,
        gamma,
        gamma_shifts,
        rsqrt_lut,
        lut_input_shift,
        lut_output_frac,
        inv_n_q20,
        out_frac_bits,
        0,
    )
}

/// **RMSNorm mit dem Epsilon der Vorlage**, `x / sqrt(mean(x^2) + eps)`.
///
/// # ⛔️ Fund 419: ein Epsilon, das nur an einer Stelle traegt
///
/// Der Kopf dieser Datei hielt seit langem fest: „eps (HF: 1e-6) rundet
/// bei realistischen Residualskalen auf 0". **Das stimmt, und genau
/// darin lag die Falle.** Fuer den Residualstrom ist `mean(x^2)` von der
/// Groessenordnung eins, und ein Epsilon von 1e-6 aendert nichts. Die
/// torgesteuerte Norm des rekurrenten Zweigs normiert dagegen **je
/// Wertkopf**, und dort ist ein Kopf, der nichts zu sagen hat, wirklich
/// fast null: Gemessen am Qwen3.6-35B-A3B, Ebene 0, hatte der leiseste
/// Kopf einen Effektivwert von **1,9e-6**, also `mean(x^2) = 3,6e-12`
/// gegen ein Epsilon von 1e-6. **Das Epsilon ist dort nicht
/// vernachlaessigbar, es ist der ganze Nenner.**
///
/// Ohne es wurde dieser Kopf auf den Effektivwert eins hochgezogen, das
/// **Fuenfhundertfache**; er saettigte die Ausgabe und legte sich als
/// Rauschen ueber den Residualstrom. Der Fehler der Stufe lag bei 0,84.
///
/// 📌 **Eine Annahme ueber Groessenordnungen gilt fuer den Zweig, fuer
/// den sie geprueft wurde.** Sie stand richtig und begruendet im Code;
/// wer den Kern in einem neuen Zweig benutzt, muss sie erneut pruefen.
/// Hier hat ein zweiter Aufrufer eine Voraussetzung des ersten geerbt,
/// ohne dass jemand sie nachgerechnet hat.
///
/// `eps_q40` ist `round(eps * 2^40)`; fuer `1e-6` sind das `1099512`.
/// ⚑ **Q40 und nicht Q20**, denn in Q20 waere `1e-6` genau ein Zaehler
/// und damit auf fuenf Prozent genau.
#[allow(clippy::too_many_arguments)]
pub fn rmsnorm_i16_mit_eps(
    x: &[i16],
    x_shifts: &[u8],
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    inv_n_q20: i64,
    out_frac_bits: u8,
    eps_q40: i64,
) -> Vec<i16> {
    rmsnorm_kern(
        x,
        x_shifts,
        gamma,
        gamma_shifts,
        rsqrt_lut,
        lut_input_shift,
        lut_output_frac,
        inv_n_q20,
        out_frac_bits,
        eps_q40,
        None,
    )
}

/// Dasselbe, aber der Kehrwert der Wurzel fällt mit ab (TRAINING V).
///
/// # ⚑ Warum der Rückwärtspass ihn braucht und nicht nachrechnen darf
///
/// `rmsnorm_backward` rechnet mit `r`, und **ein zweiter
/// Tabellennachschlag könnte einen anderen Index treffen**: Der Index
/// entsteht aus einer dynamischen Verschiebung `q`, die von der
/// Quadratsumme abhängt. Wer ihn nachrechnet, leitet unter Umständen
/// eine andere Funktion ab als die, die gelaufen ist.
///
/// ⚑ **Zweiter Eingang und kein zusätzliches Argument**, aus demselben
/// Grund wie bei `attention_int_mit_spur`: Der Kern steht im
/// `Backend`-Merkmal in vier Umsetzungen.
#[allow(clippy::too_many_arguments)]
pub fn rmsnorm_i16_mit_spur(
    x: &[i16],
    x_shifts: &[u8],
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    inv_n_q20: i64,
    out_frac_bits: u8,
    spur: Option<&mut Rmsnormspur>,
) -> Vec<i16> {
    rmsnorm_kern(
        x,
        x_shifts,
        gamma,
        gamma_shifts,
        rsqrt_lut,
        lut_input_shift,
        lut_output_frac,
        inv_n_q20,
        out_frac_bits,
        0,
        spur,
    )
}

/// **Mit Epsilon und Spur**: [`rmsnorm_i16_mit_eps`], und der Kehrwert der
/// Wurzel faellt mit ab, wie bei [`rmsnorm_i16_mit_spur`]. Fuer die
/// torgesteuerte Norm der Zustandsschicht im Training.
///
/// ⚑ **Der Rueckwaertspass braucht das Epsilon nicht eigens**: Mit
/// `r = 1/sqrt(mean(x^2) + eps)` ist `dr/dx_j = -r^3 * x_j / n`, dieselbe
/// Form wie ohne, und `r` kommt aus der Spur.
#[allow(clippy::too_many_arguments)]
pub fn rmsnorm_i16_mit_eps_und_spur(
    x: &[i16],
    x_shifts: &[u8],
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    inv_n_q20: i64,
    out_frac_bits: u8,
    eps_q40: i64,
    spur: Option<&mut Rmsnormspur>,
) -> Vec<i16> {
    rmsnorm_kern(
        x,
        x_shifts,
        gamma,
        gamma_shifts,
        rsqrt_lut,
        lut_input_shift,
        lut_output_frac,
        inv_n_q20,
        out_frac_bits,
        eps_q40,
        spur,
    )
}

/// `sum_i x_i^2 << (2 * (ref_shift - x_shifts[i]))`, exakt.
///
/// ⚑ **Je Ausrichtung eine Summe in i64, zusammengefuehrt in i128**:
/// dieselbe ganze Zahl, nur geklammert `sum_a (sum_{align_i = a} x_i^2) << a`.
/// Ein Quadrat liegt unter 2^30, ein Eimer traegt also 2^33 Summanden.
/// 📌 Bis zum 2026-09-28 lief jedes Element in i128; im Decode des gepackten
/// 8B trug die Norm mit der QK-Norm rund 12 % der Zeit.
fn quadratsumme(x: &[i16], x_shifts: &[u8], ref_shift: u8) -> i128 {
    // ⚑ **Eine Skala fuer alle: eine einzige Summe**, ohne Eimer. So ruft
    //   jede Norm je Kopf (QK-Norm, Einheitslaenge, torgesteuerte Norm).
    let kleinster = x_shifts.iter().copied().min().unwrap_or(ref_shift);
    if kleinster == ref_shift {
        let summe: i64 = x.iter().map(|&v| i64::from(v) * i64::from(v)).sum();
        return i128::from(summe);
    }
    // ⚑ **Vier Eimersaetze im Wechsel** (2026-09-30). Mit einem Satz haengt
    //   jedes Element am vorigen, sobald beide in denselben Eimer fallen:
    //   Das Addieren geht ueber den Speicher, und der Residualstrom hat nur
    //   eine Handvoll verschiedener Skalen. Vier Saetze sind vier
    //   unabhaengige Ketten; am Ende dieselbe ganze Zahl, nur anders
    //   geklammert.
    let weite = usize::from(ref_shift - kleinster) + 1;
    let mut eimer = [[0i64; 256]; 4];
    let mut viertel = x.as_chunks::<4>().0.iter().zip(x_shifts.as_chunks::<4>().0);
    for (v, s) in &mut viertel {
        for k in 0..4 {
            let w = i64::from(v[k]);
            eimer[k][usize::from(ref_shift - s[k])] += w * w;
        }
    }
    let rest = x.len() - x.len() % 4;
    for (&v, &s) in x[rest..].iter().zip(&x_shifts[rest..]) {
        let w = i64::from(v);
        eimer[0][usize::from(ref_shift - s)] += w * w;
    }
    let mut acc: i128 = 0;
    for abstand in 0..weite {
        // Ein Eimer traegt hoechstens `n` Quadrate unter 2^30; vier davon
        // zusammen bleiben weit in i64, zusammengefuehrt wird in i128.
        let summe: i128 = eimer.iter().map(|e| i128::from(e[abstand])).sum();
        if summe != 0 {
            acc += summe << (2 * abstand as u32);
        }
    }
    acc
}

/// `prod` um `shift` nach rechts (gerundet) oder um `-shift` nach links,
/// exakt wie in i128.
///
/// ⚑ **In i64, wo es reicht**: `prod` liegt unter 2^37 (Begruendung im
/// Kern), also bleiben ein Rechtsshift bis 62 und ein Linksshift bis 25
/// (2^62) in i64, und `rshift_round_i64` rundet nach derselben Regel wie
/// die i128-Fassung. Alles andere laeuft wie bisher in i128.
fn produkt_skalieren(prod: i64, shift: i32) -> i128 {
    if (0..=62).contains(&shift) {
        i128::from(rshift_round_i64(prod, shift as u8))
    } else if (-25..0).contains(&shift) {
        i128::from(prod << (-shift) as u32)
    } else if shift >= 0 {
        rshift_round_i128(i128::from(prod), shift as u32)
    } else {
        i128::from(prod) << (-shift) as u32
    }
}

/// Der gemeinsame Kern. `eps_q40 = 0` ist das Verhalten bis zum
/// 2026-09-22 und bleibt es fuer jeden Aufrufer ausser der
/// torgesteuerten Norm.
#[allow(clippy::too_many_arguments)]
fn rmsnorm_kern(
    x: &[i16],
    x_shifts: &[u8],
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    inv_n_q20: i64,
    out_frac_bits: u8,
    eps_q40: i64,
    spur: Option<&mut Rmsnormspur>,
) -> Vec<i16> {
    let n = x.len();
    assert_eq!(
        n,
        gamma.len(),
        "rmsnorm_i16: x und gamma muessen gleich lang sein"
    );
    assert_eq!(
        n,
        gamma_shifts.len(),
        "rmsnorm_i16: ein Gamma-Shift je Element (theta_v 0.7.0)"
    );
    assert_eq!(
        n,
        x_shifts.len(),
        "rmsnorm_i16: ein Eingangs-Shift je Kanal (Fund 20, theta_v 0.11.0)"
    );
    assert!(
        lut_input_shift.is_multiple_of(2),
        "rmsnorm_i16: lut_input_shift muss gerade sein (Halb-Bit-Faktor)"
    );

    // **Fund 24 (2026-08-19): Ausrichtung nach OBEN statt nach unten.**
    //
    // Die Quadratsumme muss alle Kanaele auf eine gemeinsame Skala
    // bringen. Bis theta_v 0.13.0 geschah das gegen den KLEINSTEN Shift,
    // also per Rechtsshift: `sq >> 2*(x_shifts[i] - min)`. Bei breiter
    // Shift-Spanne loescht das die feinskalierten Kanaele vollstaendig
    // aus — bei Qwen2.5-7B (Spanne 2..10, also align bis 16) trug ein
    // normaler Kanal statt 160 000 nur noch 2 zur Summe bei. Die Varianz
    // stammte dann praktisch nur noch aus den groben Ausreisser-Kanaelen,
    // und die Normalisierung war entsprechend falsch. Bei 0,5B (Spanne
    // 7..12) blieb der Effekt mild — deshalb fiel er dort nicht auf und
    // Fund 20 sah wie eine Verbesserung aus (15,59 -> 15,29), waehrend er
    // 7B von 16,26 auf 40,48 verschlechterte.
    //
    // Richtig ist die Ausrichtung gegen den GROESSTEN Shift per
    // Linksshift: dabei geht kein Bit verloren. Der Akkumulator ist
    // i128, damit die Verschiebung nicht ueberlaeuft (sq <= 2^30,
    // Linksshift bis 2*Spanne, Summe ueber n Kanaele).
    let ref_shift = *x_shifts
        .iter()
        .max()
        .expect("rmsnorm_i16: x_shifts darf nicht leer sein");

    // ⚑ **Je Ausrichtung eine Summe in i64, zusammengefuehrt in i128.**
    //   Dieselbe ganze Zahl wie `sum (x_i^2 << align_i)`, nur geklammert
    //   `sum_a (sum_{align_i = a} x_i^2) << a`. Ein Quadrat liegt unter
    //   2^30, also traegt ein Eimer 2^33 Summanden, weit mehr als jede
    //   Breite. 📌 Gemessen am 2026-09-28 im Decode des gepackten 8B: die
    //   Norm je Element in i128 trug mit der QK-Norm rund 12 % der Zeit.
    let acc = quadratsumme(x, x_shifts, ref_shift);
    if acc == 0 {
        if let Some(sp) = spur {
            *sp = Rmsnormspur::Null;
        }
        return vec![0i16; n];
    }

    // Mittelwert ohne Division: Multiplikation mit Reziproken-Konstante.
    // M traegt jetzt die Skala 2^(2*ref_shift) statt 2^(2*min).
    //
    // M bleibt i128: Bei breiter Shift-Spanne (bis MAX_FRAC_BITS = 20,
    // also Linksshift bis 40) erreicht `acc` Groessenordnungen jenseits
    // von i64. Ein Rueckcast auf i64 wuerde dort WRAPPEN und ueber
    // `as usize` einen absurden LUT-Index erzeugen — genau das faengt
    // `test_rmsnorm_extremer_shift_bereich_laeuft_nicht_ueber` ab.
    let mut m: i128 = (acc * inv_n_q20 as i128) >> 20;

    // ⚑ **Das Epsilon auf dieselbe Skala wie `m`** (Fund 419). `m`
    //   traegt `mean(x^2)` in `2^(2*ref_shift)`; `eps_q40` traegt `eps`
    //   in `2^40`. Der Fall `acc == 0` ist schon oben beantwortet, und
    //   zwar gleich: `0 / sqrt(eps) = 0`.
    if eps_q40 != 0 {
        m += (i128::from(eps_q40) << (2 * u32::from(ref_shift))) >> 40;
    }
    let m = m;

    // Dynamischer gerader Index-Shift in den LUT-Bereich.
    let max_idx = (rsqrt_lut.len() - 1) as i128;
    let mut q: u32 = 0;
    while (m >> q) > max_idx {
        q += 2;
    }
    let idx = rshift_round_i128(m, q).min(max_idx).max(0) as usize;

    let lut_val = rsqrt_lut[idx] as i64;
    let norm_frac = lut_output_frac as u32 + lut_input_shift as u32 / 2 + q / 2;
    if let Some(sp) = spur {
        *sp = Rmsnormspur::Wert {
            r: lut_val as i32,
            norm_frac: u8::try_from(norm_frac).expect("rmsnorm: norm_frac passt in u8"),
            ref_shift,
        };
    }

    // ⚑ **Der gemeinsame Teil der Verschiebung einmal**, je Element nur
    //   noch seine beiden Skalen. `x_shifts[i] - ref_shift` ist seit Fund 24
    //   <= 0 (ref ist das MAXIMUM), deshalb vorzeichenbehaftet.
    let basis = norm_frac as i32 - ref_shift as i32 - out_frac_bits as i32;
    x.iter()
        .zip(gamma)
        .zip(gamma_shifts.iter().zip(x_shifts))
        .map(|((&xi, &gi), (&gs, &xs))| {
            let shift = basis + i32::from(gs) + i32::from(xs);
            ausgabe_skalieren(i64::from(xi) * lut_val * i64::from(gi), shift)
        })
        .collect()
}

/// **Ein Ausgabewert der Norm**: `prod` um `shift` verschoben, gerundet
/// zur naechsten geraden Zahl und auf i16 geklemmt.
///
/// `prod = x * lut * gamma` erreicht 2^37 (32767 * 32767 * 127). Ein
/// Linksshift ist keine Division, sondern eine exakte Multiplikation mit
/// 2^k; die Festlegung auf den arithmetischen Rechtsshift betrifft nur die
/// Division. Einzig sein Ueberlauf muss abgesichert sein, deshalb laeuft er
/// ausserhalb der Grenzen von [`produkt_skalieren`] in i128 (spec:
/// overflow.behavior = "explicit_clamp_only", wrap = false).
///
/// ⚑ **Der uebliche Fall ohne Verzweigung** (2026-09-30): ein Rechtsshift
/// von 1 bis 62 in i64, die Rundung als Summe zweier Vergleiche. Dieselbe
/// Regel wie `rshift_round_i64`, nur ohne Sprung je Element; bei 5 120
/// Kanaelen und zwei Normen je Ebene war die Norm im Decode des 27B rund
/// ein Zehntel der Zeit. Alles andere geht den Weg ueber
/// [`produkt_skalieren`] wie bisher. Beide Wege sind gegen die i128-Rechnung
/// geprueft (`der_ausgabewert_ist_der_alte`).
#[inline(always)]
fn ausgabe_skalieren(prod: i64, shift: i32) -> i16 {
    if (1..=62).contains(&shift) {
        let s = shift as u32;
        let quotient = prod >> s;
        let rest = prod & ((1i64 << s) - 1);
        let halb = 1i64 << (s - 1);
        let auf = (rest > halb) | ((rest == halb) & (quotient & 1 != 0));
        return clamp_i16_from_i64(quotient + i64::from(auf));
    }
    let skaliert = produkt_skalieren(prod, shift);
    clamp_i16(skaliert.clamp(i32::MIN as i128, i32::MAX as i128) as i32)
}

/// QK-Norm: RMSNorm je Attention-Kopf, wie Qwen3 sie vor RoPE anwendet.
///
/// **Es ist keine neue Rechnung.** QK-Norm ist RMSNorm über `head_dim`
/// statt über `hidden_size`, mit einem Gamma der Länge `head_dim`, das
/// sich **alle Köpfe teilen**. [`rmsnorm_i16`] ist bereits allgemein
/// genug; diese Funktion legt nur fest, worüber normiert wird. Das ist
/// die ganze Zutat, die Qwen3 gegenüber Qwen2.5 im Attention-Zweig
/// braucht, und sie war der einzige Struktur-Blocker des Modellwechsels.
///
/// ⚑ **Kopfweise, nicht über den flachen Vektor.** Der Unterschied ist
/// nicht kosmetisch: Über `num_heads · head_dim` normiert, ginge die
/// Varianz **aller** Köpfe in **jeden** Kopf ein. Ein Kopf mit großen
/// Werten drückte alle anderen herunter, und zwar abhängig davon, was
/// die anderen Köpfe gerade enthalten. Das Ergebnis für Kopf 0 hinge
/// dann an Kopf 7. Der Test
/// `ein_kopf_aendert_die_anderen_nicht` hält genau das fest.
///
/// **Zur Eingangsskala.** `q_flat` und `k_flat` tragen eine Skala je
/// Layer (`q_frac`/`k_frac`), keine je Kanal. Das ist der Unterschied
/// zum Residualstrom, der seit Fund 20 eine Skala je Kanal braucht, und
/// er ist hier richtig: Die „Massive Activations" sind eine Eigenschaft
/// des Residualstroms, nicht der projizierten Q/K.
///
/// **Offen und hier vermerkt statt verschwiegen:** QK-Norm existiert in
/// Qwen3 gerade deshalb, weil die Attention-Logits ohne sie davonlaufen.
/// Ob die projizierten Q/K bei diesem Modell weiterhin mit **einer**
/// Skala je Layer auskommen, ist eine Messfrage und beim ersten
/// Qwen3-Artefakt zu prüfen. Fällt die Antwort negativ aus, nimmt diese
/// Funktion `x_shifts` je Kanal entgegen, ohne dass sich sonst etwas
/// ändert: [`rmsnorm_i16`] kann es bereits.
#[allow(clippy::too_many_arguments)]
/// Wie [`qk_norm_heads`], gibt aber je Kopf die Spur heraus.
///
/// # 📌 Warum es das bis zum 2026-09-08 nicht gab
///
/// Die QK-Normierung (Qwen3) stand **nur im Vorwaertspfad**. Der
/// Trainingspfad rechnete die Aufmerksamkeit ohne sie, und nichts
/// pruefte das: Ein Lauf auf einem Qwen3-Artefakt lief durch und
/// trainierte gegen eine andere Aufmerksamkeit als die Inferenz.
///
/// ⚑ **Ein stiller Unterschied im Vorwaertspfad ist die schlimmste
/// Sorte**, weil das Ergebnis plausibel aussieht. Seither lehnt
/// `Shardgewichte::aus_modell` solche Modelle ab, und diese Funktion
/// ist der Weg, die Ablehnung wieder aufzuheben.
///
/// **Die Spur je Kopf braucht der Rueckwaertspass**, genau wie bei den
/// Ebenennormierungen: `r` ist nachgeschlagen und nicht nachrechenbar,
/// ohne den Vorwaertspass zu wiederholen.
pub fn qk_norm_heads_mit_spur(
    heads: &mut [Vec<i16>],
    x_frac: u8,
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    out_frac_bits: u8,
) -> Vec<Rmsnormspur> {
    let head_dim = gamma.len();
    let inv_n = inv_n_q20(head_dim);
    let x_shifts = vec![x_frac; head_dim];
    let mut spuren = Vec::with_capacity(heads.len());
    for kopf in heads.iter_mut() {
        debug_assert_eq!(
            kopf.len(),
            head_dim,
            "qk_norm_heads: jeder Kopf traegt head_dim"
        );
        let mut spur = Rmsnormspur::Leer;
        *kopf = rmsnorm_i16_mit_spur(
            kopf,
            &x_shifts,
            gamma,
            gamma_shifts,
            rsqrt_lut,
            lut_input_shift,
            lut_output_frac,
            inv_n,
            out_frac_bits,
            Some(&mut spur),
        );
        spuren.push(spur);
    }
    spuren
}

pub fn qk_norm_heads(
    heads: &mut [Vec<i16>],
    x_frac: u8,
    gamma: &[i8],
    gamma_shifts: &[u8],
    rsqrt_lut: &[i16],
    lut_input_shift: u8,
    lut_output_frac: u8,
    out_frac_bits: u8,
) {
    let head_dim = gamma.len();
    // Hängt nur an head_dim, also einmal statt je Kopf.
    let inv_n = inv_n_q20(head_dim);
    let x_shifts = vec![x_frac; head_dim];
    for kopf in heads.iter_mut() {
        debug_assert_eq!(
            kopf.len(),
            head_dim,
            "qk_norm_heads: jeder Kopf traegt head_dim Elemente"
        );
        *kopf = rmsnorm_i16(
            kopf,
            &x_shifts,
            gamma,
            gamma_shifts,
            rsqrt_lut,
            lut_input_shift,
            lut_output_frac,
            inv_n,
            out_frac_bits,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Baut eine rsqrt-LUT im spec-Format (input_shift 8, output frac 8):
    /// lut[x] = round(2^12 / sqrt(x)), Sentinel lut[0] = 2^8.
    fn spec_lut(len: usize) -> Vec<i16> {
        let mut lut = Vec::with_capacity(len);
        for x in 0..len {
            if x == 0 {
                lut.push(256);
            } else {
                let val = 4096.0 / (x as f64).sqrt();
                lut.push(val.round() as i16);
            }
        }
        lut
    }

    // -----------------------------------------------------------------
    // QK-Norm (Qwen3)
    // -----------------------------------------------------------------

    fn qk_gamma(head_dim: usize) -> (Vec<i8>, Vec<u8>) {
        // gamma = 1.0 in der Skala 2^6.
        (vec![64i8; head_dim], vec![6u8; head_dim])
    }

    /// ⚑ **Der Test, gegen den `qk_norm_heads` geschrieben ist.** Wer
    /// über den flachen Vektor normiert statt kopfweise, besteht jeden
    /// anderen Test dieser Datei und faellt hier durch: Kopf 0 aendert
    /// sich dann, obwohl nur Kopf 1 angefasst wurde.
    #[test]
    fn ein_kopf_aendert_die_anderen_nicht() {
        let lut = spec_lut(1024);
        let (gamma, gshift) = qk_gamma(4);

        // Kopf 1 unterscheidet sich in der **Richtung**, nicht nur im
        // Betrag: RMSNorm ist skaleninvariant, zwei konstante Vektoren
        // verschiedener Groesse kaemen identisch heraus und der zweite
        // Vergleich unten pruefte nichts.
        let mut a = vec![vec![10i16, 20, 30, 40], vec![5i16, 5, 5, 5]];
        let mut b = vec![vec![10i16, 20, 30, 40], vec![3000i16, 100, 7, -50]];

        qk_norm_heads(&mut a, 6, &gamma, &gshift, &lut, 8, 8, 6);
        qk_norm_heads(&mut b, 6, &gamma, &gshift, &lut, 8, 8, 6);

        assert_eq!(
            a[0], b[0],
            "Kopf 0 darf nicht davon abhaengen, was in Kopf 1 steht"
        );
        assert_ne!(
            a[1], b[1],
            "Kopf 1 selbst muss sich sehr wohl unterscheiden"
        );
    }

    /// Gegenprobe zur Gegenprobe: Ueber den flachen Vektor normiert,
    /// waere Kopf 0 tatsaechlich betroffen. Ohne diesen Nachweis
    /// koennte der Test darueber eine Eigenschaft pruefen, die ohnehin
    /// gilt.
    #[test]
    fn ueber_den_flachen_vektor_waere_kopf_null_betroffen() {
        let lut = spec_lut(1024);
        let flach_a = [10i16, 20, 30, 40, 5, 5, 5, 5];
        let flach_b = [10i16, 20, 30, 40, 3000, 3000, 3000, 3000];
        let shifts = vec![6u8; 8];
        let gamma = vec![64i8; 8];
        let gshift = vec![6u8; 8];

        let out_a = rmsnorm_i16(
            &flach_a,
            &shifts,
            &gamma,
            &gshift,
            &lut,
            8,
            8,
            inv_n_q20(8),
            6,
        );
        let out_b = rmsnorm_i16(
            &flach_b,
            &shifts,
            &gamma,
            &gshift,
            &lut,
            8,
            8,
            inv_n_q20(8),
            6,
        );

        assert_ne!(
            out_a[..4],
            out_b[..4],
            "genau dieser Unterschied ist der Fehler, den qk_norm_heads vermeidet"
        );
    }

    #[test]
    fn qk_norm_normiert_jeden_kopf_auf_dieselbe_groesse() {
        let lut = spec_lut(1024);
        let (gamma, gshift) = qk_gamma(4);
        // Zwei Koepfe, gleiche Richtung, um den Faktor 100 verschieden.
        let mut heads = vec![vec![1i16, 1, 1, 1], vec![100i16, 100, 100, 100]];
        qk_norm_heads(&mut heads, 6, &gamma, &gshift, &lut, 8, 8, 6);
        assert_eq!(
            heads[0], heads[1],
            "RMSNorm ist skaleninvariant: beide Koepfe muessen gleich herauskommen"
        );
    }

    /// ⚑ **Die Allaussage mit Generator** (2026-11-15): Jeder Kopf, dessen
    /// mittleres Quadrat mindestens 256 ist, kommt mit dem Effektivwert 64
    /// heraus (γ = 1, Ausgabe in 2^6), innerhalb [63, 65].
    ///
    /// Hergeleitet: Ideal ist `y = 64·x/√m`. Mit `m ≥ 256` liegt der Index
    /// nach dem Schieben in [256, 1023]; sein Runden kostet hoechstens 0,1 %,
    /// das der Tabelle (Werte ab 128) hoechstens 0,4 %, das der Ausgabe
    /// ±0,5 je Element; zusammen [63,1; 64,9]. ⚠️ Darunter ist die Tabelle
    /// grob, und die Aussage gilt nicht; die Probe waehlt deshalb nur Koepfe
    /// darueber und sagt es.
    #[test]
    fn qk_norm_bringt_jeden_kopf_ueber_der_tabellengrenze_auf_dieselbe_groesse() {
        let lut = spec_lut(1024);
        let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut zufall = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut geprueft = 0;
        for &dim in &[4usize, 8, 64, 128] {
            let (gamma, gshift) = qk_gamma(dim);
            for _ in 0..2_000 {
                // Betrag von 2^4 bis 2^14, je Kopf einer, je Element streuend.
                let stufe = 4 + (zufall() % 11) as u32;
                let kopf: Vec<i16> = (0..dim)
                    .map(|_| {
                        let v = (zufall() % (1u64 << stufe)) as i64 - (1i64 << (stufe - 1));
                        v as i16
                    })
                    .collect();
                let quadrate: i64 = kopf.iter().map(|&v| i64::from(v) * i64::from(v)).sum();
                if quadrate < 256 * dim as i64 {
                    continue;
                }
                let mut heads = vec![kopf.clone()];
                qk_norm_heads(&mut heads, 6, &gamma, &gshift, &lut, 8, 8, 6);
                let aus: i64 = heads[0].iter().map(|&v| i64::from(v) * i64::from(v)).sum();
                // Effektivwert in [63, 65], ohne Wurzel: n·63² ≤ Σy² ≤ n·65².
                let n = dim as i64;
                assert!(
                    (n * 63 * 63..=n * 65 * 65).contains(&aus),
                    "Kopf {kopf:?}: Σy² = {aus}, erwartet zwischen {} und {}",
                    n * 63 * 63,
                    n * 65 * 65
                );
                geprueft += 1;
            }
        }
        assert!(
            geprueft > 4_000,
            "der Generator waehlte nur {geprueft} Koepfe"
        );
    }

    #[test]
    fn qk_norm_laesst_den_nullkopf_null() {
        let lut = spec_lut(1024);
        let (gamma, gshift) = qk_gamma(4);
        let mut heads = vec![vec![0i16; 4]];
        qk_norm_heads(&mut heads, 6, &gamma, &gshift, &lut, 8, 8, 6);
        assert_eq!(heads[0], vec![0i16; 4]);
    }

    #[test]
    fn qk_norm_ist_wiederholbar() {
        let lut = spec_lut(1024);
        let (gamma, gshift) = qk_gamma(8);
        let vorlage: Vec<Vec<i16>> = (0..3)
            .map(|h| (0..8).map(|i| ((h * 8 + i) as i16) * 37 - 100).collect())
            .collect();
        let mut a = vorlage.clone();
        let mut b = vorlage;
        qk_norm_heads(&mut a, 5, &gamma, &gshift, &lut, 8, 8, 6);
        qk_norm_heads(&mut b, 5, &gamma, &gshift, &lut, 8, 8, 6);
        assert_eq!(a, b);
    }

    #[test]
    fn test_inv_n_q20() {
        // (2^20 + 448) / 896 = 1170 (Integerdivision, gerundete Reziproke).
        assert_eq!(inv_n_q20(896), 1170);
        assert_eq!(inv_n_q20(1), 1 << 20);
    }

    #[test]
    fn test_rmsnorm_zero_input() {
        let lut = spec_lut(1024);
        let out = rmsnorm_i16(
            &[0, 0, 0],
            &[0, 0, 0],
            &[64, 64, 64],
            &[6, 6, 6],
            &lut,
            8,
            8,
            inv_n_q20(3),
            6,
        );
        assert_eq!(out, vec![0, 0, 0]);
    }

    #[test]
    fn test_rmsnorm_constant_input_normalizes_to_one() {
        // Alle x gleich -> mean(x^2) = x^2 -> normalisierter Wert ±1.
        // gamma = 1.0 (shift 6 -> 64), out_frac 6 -> erwartet ±64.
        let lut = spec_lut(32768);
        let out = rmsnorm_i16(
            &[16, 16],
            &[0, 0],
            &[64, 64],
            &[6, 6],
            &lut,
            8,
            8,
            inv_n_q20(2),
            6,
        );
        assert_eq!(out, vec![64, 64]);
        let out_neg = rmsnorm_i16(
            &[-16, -16],
            &[0, 0],
            &[64, 64],
            &[6, 6],
            &lut,
            8,
            8,
            inv_n_q20(2),
            6,
        );
        assert_eq!(out_neg, vec![-64, -64]);
    }

    #[test]
    fn test_rmsnorm_large_input_uses_dynamic_q() {
        // x = 12000 -> M = 1.44e8 > 32767 -> q > 0 noetig. Ergebnis muss
        // trotzdem ±1 * gamma sein (Normalisierung), innerhalb LUT-Rundung.
        let lut = spec_lut(32768);
        let out = rmsnorm_i16(
            &[12000, 12000],
            &[0, 0],
            &[32, 32],
            &[5, 5],
            &lut,
            8,
            8,
            inv_n_q20(2),
            3,
        );
        // ±1.0 bei frac 3 = ±8; LUT-/Indexrundung erlaubt ±1 Abweichung.
        assert!((out[0] - 8).abs() <= 1, "out[0] = {}", out[0]);
        assert!((out[1] - 8).abs() <= 1, "out[1] = {}", out[1]);
    }

    #[test]
    fn test_rmsnorm_two_values_hand_computed() {
        // x = [16, 0] -> M = (256 + 0)/2 = 128 -> sqrt(M) = 11.3137
        // normalisiert: [16/11.3137, 0] = [1.4142, 0]; gamma 1.0 (shift 5: 32)
        // out_frac 6: [round(1.4142*64), 0] = [90 oder 91, 0]
        let lut = spec_lut(32768);
        let out = rmsnorm_i16(
            &[16, 0],
            &[0, 0],
            &[32, 32],
            &[5, 5],
            &lut,
            8,
            8,
            inv_n_q20(2),
            6,
        );
        assert!(out[0] == 90 || out[0] == 91, "out[0] = {}", out[0]);
        assert_eq!(out[1], 0);
    }

    #[test]
    fn test_rmsnorm_gamma_scaling() {
        // gamma 2.0 (shift 5 -> 64) verdoppelt das Ergebnis gegenueber 1.0.
        // (i16-Ausgang: 2.0 bei frac 6 = 128, kein i8-Clamping mehr.)
        let lut = spec_lut(32768);
        let one = rmsnorm_i16(
            &[16, 16],
            &[0, 0],
            &[32, 32],
            &[5, 5],
            &lut,
            8,
            8,
            inv_n_q20(2),
            6,
        );
        let two = rmsnorm_i16(
            &[16, 16],
            &[0, 0],
            &[64, 64],
            &[5, 5],
            &lut,
            8,
            8,
            inv_n_q20(2),
            6,
        );
        assert_eq!(one, vec![64, 64]);
        assert_eq!(two, vec![128, 128]);
    }

    #[test]
    fn test_rmsnorm_gamma_per_element_shifts() {
        // Unterschiedliche Gamma-Shifts je Element (theta_v 0.7.0):
        // gamma[0] = 32 mit Shift 5 (= 1.0), gamma[1] = 32 mit Shift 4 (= 2.0)
        // -> Element 1 wird verdoppelt.
        let lut = spec_lut(32768);
        let out = rmsnorm_i16(
            &[16, 16],
            &[0, 0],
            &[32, 32],
            &[5, 4],
            &lut,
            8,
            8,
            inv_n_q20(2),
            6,
        );
        assert_eq!(out[0], 64); // 1.0 * 1.0
        assert_eq!(out[1], 128); // 1.0 * 2.0
    }

    #[test]
    fn test_rmsnorm_per_channel_uniform_shifts_matches_legacy() {
        // Fund 20: jeder beliebige UNIFORME x_shifts-Wert (nicht nur 0) muss
        // dasselbe Ergebnis liefern wie die alte Skalar-Formel - das ist die
        // Eigenschaft, auf der die Gueltigkeit aller vor v0.12.44
        // kalibrierten (und weiterhin per-tensor behandelten) Artefakte
        // beruht.
        let lut = spec_lut(32768);
        let referenz = rmsnorm_i16(
            &[3000, -500, 7, 12000],
            &[0, 0, 0, 0],
            &[32, 40, 20, 8],
            &[5, 5, 5, 5],
            &lut,
            8,
            8,
            inv_n_q20(4),
            6,
        );
        for s in [1u8, 5, 9, 14] {
            let out = rmsnorm_i16(
                &[3000, -500, 7, 12000],
                &[s, s, s, s],
                &[32, 40, 20, 8],
                &[5, 5, 5, 5],
                &lut,
                8,
                8,
                inv_n_q20(4),
                6,
            );
            assert_eq!(out, referenz, "uniform shift {} weicht ab", s);
        }
    }

    #[test]
    fn test_rmsnorm_massive_activation_outlier_normalizes_correctly() {
        // Der reale Fall, der Fund 20 ausgeloest hat: ein Kanal (Position 0
        // im echten Residualstrom) mit absmax ~9600 (shift 1), drei Kanaele
        // mit absmax ~1 (shift 12, volle Aufloesung). Reale Werte:
        // Kanal 0 = 9600*2^-1 = 4800.0, Kanal 1..3 = 0.25 / -0.5 / 0.75.
        //
        // n=4: mean(x^2) ~ 4800^2/4 (die drei winzigen Kanaele sind
        // vernachlaessigbar), sqrt(mean) ~ 2400 = Kanal0/2 -> Kanal 0
        // normalisiert auf ungefaehr ±2.0 (nicht ±1.0 - das Teilen durch n
        // ist keine Ausreisser-Eigenschaft, nur Arithmetik).
        let x = vec![9600i16, 1024, -2048, 3072];
        let x_shifts = vec![1u8, 12, 12, 12];
        let lut = spec_lut(32768);
        let out = rmsnorm_i16(
            &x,
            &x_shifts,
            &[64, 64, 64, 64],
            &[6, 6, 6, 6],
            &lut,
            8,
            8,
            inv_n_q20(4),
            8,
        );

        let real0 = out[0] as f64 / 256.0; // out_frac_bits = 8
        assert!((real0.abs() - 2.0).abs() < 0.1, "Kanal 0 real={}", real0);
    }

    #[test]
    fn test_rmsnorm_per_channel_shift_representation_invariance() {
        // Die eigentliche Korrektheitsprobe fuer Fund 20: dieselben REALEN
        // Werte, aber auf zwei verschiedene Arten kodiert (unterschiedliche
        // Shift-Wahl je Kanal), muessen dasselbe Ergebnis liefern. Ein Fehler
        // in der Ausrichtung der Quadratsummen auf eine gemeinsame
        // Referenzskala (ref_shift-Logik) wuerde hier sichtbar - anders als
        // beim reinen "kollabiert auf 0"-Test, der nur mathematisch triviale
        // Grosse/Klein-Verhaeltnisse zeigt, prueft dieser Test die Kernidee
        // der Implementierung.
        //
        // Kodierung A: Kanal 0 real=4800 bei shift=1 (raw=9600), Kanaele
        // 1..3 real=0.25/-0.5/0.75 bei shift=12 (raw=1024/-2048/3072).
        // Kodierung B: DIESELBEN Realwerte, aber shift=2 fuer Kanal 0
        // (raw=19200) und shift=10 fuer die uebrigen (raw=256/-512/768).
        let lut = spec_lut(32768);
        let gamma = [64i8, 64, 64, 64];
        let gamma_shifts = [6u8, 6, 6, 6];

        let out_a = rmsnorm_i16(
            &[9600, 1024, -2048, 3072],
            &[1, 12, 12, 12],
            &gamma,
            &gamma_shifts,
            &lut,
            8,
            8,
            inv_n_q20(4),
            8,
        );
        let out_b = rmsnorm_i16(
            &[19200, 256, -512, 768],
            &[2, 10, 10, 10],
            &gamma,
            &gamma_shifts,
            &lut,
            8,
            8,
            inv_n_q20(4),
            8,
        );

        assert_eq!(out_a, out_b,
            "gleiche Realwerte, verschiedene Shift-Kodierung -> muss gleiches Ergebnis liefern: {:?} vs {:?}",
            out_a, out_b);
    }

    #[test]
    fn test_rmsnorm_breite_shift_spanne_verliert_keine_kanaele() {
        // **Fund 24.** Die Varianzsumme muss alle Kanaele auf eine
        // gemeinsame Skala bringen. Wird dafuer nach UNTEN ausgerichtet
        // (Rechtsshift gegen min(shifts)), verschwinden feinskalierte
        // Kanaele bei breiter Spanne vollstaendig aus der Summe: bei
        // Qwen2.5-7B (Spanne 2..10) trug ein normaler Kanal statt 160 000
        // nur noch 2 bei, und die Normalisierung stuetzte sich fast
        // ausschliesslich auf die groben Ausreisser-Kanaele.
        //
        // Der Test haelt die Eigenschaft fest, die das ausschliesst: zwei
        // Kanaele mit GLEICHEM Realwert, aber unterschiedlicher
        // Shift-Kodierung, muessen denselben normalisierten Ausgang
        // liefern — unabhaengig davon, wie breit die Spanne im Vektor ist.
        let lut = spec_lut(32768);
        let gamma = [64i8; 4];
        let gamma_shifts = [6u8; 4];

        // Kanal 1 und 3 tragen beide den Realwert 1.0, aber mit Shift 10
        // bzw. Shift 2 kodiert. Kanal 0 ist der Ausreisser (Realwert 2400).
        let x = vec![9600i16, 1024, 4800, 4];
        let x_shifts = vec![2u8, 10, 1, 2];
        let out = rmsnorm_i16(
            &x,
            &x_shifts,
            &gamma,
            &gamma_shifts,
            &lut,
            8,
            8,
            inv_n_q20(4),
            8,
        );

        // Realwerte: 2400, 1.0, 2400, 1.0 -> Kanal 1 und 3 muessen gleich
        // normalisieren, ebenso Kanal 0 und 2.
        assert_eq!(
            out[1], out[3],
            "gleicher Realwert, andere Shift-Kodierung -> muss gleich sein: {:?}",
            out
        );
        assert_eq!(
            out[0], out[2],
            "gleicher Realwert, andere Shift-Kodierung -> muss gleich sein: {:?}",
            out
        );
        // Hinweis: dass die feinen Kanaele hier auf 0 runden, ist KORREKT
        // und kein Fehler — ihr Realwert (1,0) ist gegenueber dem RMS
        // (~1697) tatsaechlich vernachlaessigbar. Geprueft wird deshalb
        // die Invarianz, nicht die Nicht-Null-Eigenschaft.
    }

    #[test]
    fn test_rmsnorm_extremer_shift_bereich_laeuft_nicht_ueber() {
        // Der numerische Vertrag verlangt "explicit_clamp_only", wrap =
        // false (theta_v: numeric.overflow). Seit Fund 24 ist der
        // Gesamt-Shift regelmaessig NEGATIV, also ein Linksshift — der in
        // i64 ab Verschiebung 26 gewrappt haette. Dieser Test faehrt die
        // Spanne bis an MAX_FRAC_BITS und prueft, dass das Ergebnis
        // gesaettigt statt gewrappt wird (ein Wrap zeigte sich als
        // Vorzeichenwechsel).
        let lut = spec_lut(32768);
        let x = vec![32767i16, 32767, 1, 1];
        let x_shifts = vec![0u8, 20, 0, 20];
        let gamma = [127i8; 4];
        let gamma_shifts = [20u8; 4];
        let out = rmsnorm_i16(
            &x,
            &x_shifts,
            &gamma,
            &gamma_shifts,
            &lut,
            8,
            8,
            inv_n_q20(4),
            0,
        );
        // Positive Eingaenge mit positivem Gamma duerfen nie negativ
        // herauskommen — ein Vorzeichenwechsel waere die Signatur eines
        // Wraps. Der Wertebereich selbst ist durch den i16-Rueckgabetyp
        // bereits garantiert; geprueft wird also das Vorzeichen.
        assert!(
            out.iter().all(|v| *v >= 0),
            "Vorzeichenwechsel deutet auf Wrap: {:?}",
            out
        );
    }
}

#[cfg(test)]
mod exaktheit_der_schnellen_wege {
    use super::*;

    /// **Die Eimer ergeben dieselbe Summe wie jedes Element in i128**, bei
    /// verschiedenen Ausrichtungen und Extremwerten.
    #[test]
    fn die_quadratsumme_ist_die_alte() {
        let mut z = 0x1234_5678_9ABC_DEF1_u64;
        for n in [1usize, 7, 128, 4096, 5120] {
            let x: Vec<i16> = (0..n)
                .map(|i| {
                    z ^= z << 13;
                    z ^= z >> 7;
                    z ^= z << 17;
                    if i % 97 == 0 {
                        i16::MIN
                    } else {
                        z as u16 as i16
                    }
                })
                .collect();
            let x_shifts: Vec<u8> = (0..n).map(|i| 3 + (i * 7 % 13) as u8).collect();
            let ref_shift = *x_shifts.iter().max().unwrap();
            let mut alt: i128 = 0;
            for i in 0..n {
                let align = 2 * (ref_shift - x_shifts[i]) as u32;
                alt += ((x[i] as i128) * (x[i] as i128)) << align;
            }
            assert_eq!(quadratsumme(&x, &x_shifts, ref_shift), alt, "n = {n}");
        }
    }

    /// **Der Ausgabewert ist der alte**: Verschiebung in i128, Klemme auf
    /// i32, dann auf i16, ueber alle Shifts von -40 bis 70, die Raender
    /// des Produkts und die Haelften, an denen die Rundung entscheidet.
    #[test]
    fn der_ausgabewert_ist_der_alte() {
        let grenze = 32768i64 * 32767 * 128;
        let mut werte = vec![
            0i64,
            1,
            -1,
            2,
            -2,
            3,
            -3,
            12345,
            -12345,
            grenze,
            -grenze,
            grenze - 1,
            1 << 36,
            -(1 << 36) - 7,
        ];
        // Genau die Haelfte, knapp darunter und darueber, bei geradem und
        // ungeradem Quotienten, positiv und negativ.
        for s in [1u32, 2, 7, 20, 36] {
            for q in [
                0i64, 1, 2, 3, -1, -2, -3, 32766, 32767, 32768, -32768, -32769,
            ] {
                for d in [-1i64, 0, 1] {
                    let w = (q << s) + (1i64 << (s - 1)) + d;
                    // ⚠️ Nur innerhalb der Vorbedingung: Das Produkt der
                    //   Norm bleibt unter 2^37, und darauf verlaesst sich
                    //   der Linksshift in i64.
                    if w.abs() <= grenze {
                        werte.push(w);
                    }
                }
            }
        }
        for &prod in &werte {
            for shift in -40..=70 {
                let alt: i128 = if shift >= 0 {
                    rshift_round_i128(i128::from(prod), shift as u32)
                } else {
                    i128::from(prod) << (-shift) as u32
                };
                let soll = clamp_i16(alt.clamp(i32::MIN as i128, i32::MAX as i128) as i32);
                assert_eq!(
                    ausgabe_skalieren(prod, shift),
                    soll,
                    "prod {prod}, shift {shift}"
                );
            }
        }
    }

    /// **Die Quadratsumme mit einer einzigen Skala und mit wenigen** geht
    /// eigene Wege (eine Summe, vier Eimersaetze); beide sind die alte.
    #[test]
    fn die_quadratsumme_ist_die_alte_auf_jedem_weg() {
        let mut z = 0x0F0F_1234_5678_9ABC_u64;
        for n in [1usize, 2, 3, 4, 5, 127, 128, 5120, 5123] {
            for spanne in [0u8, 1, 3, 17] {
                let x: Vec<i16> = (0..n)
                    .map(|i| {
                        z ^= z << 13;
                        z ^= z >> 7;
                        z ^= z << 17;
                        if i % 89 == 0 {
                            i16::MIN
                        } else {
                            z as u16 as i16
                        }
                    })
                    .collect();
                let x_shifts: Vec<u8> = (0..n)
                    .map(|i| {
                        5 + if spanne == 0 {
                            0
                        } else {
                            (i * 11 % (spanne as usize + 1)) as u8
                        }
                    })
                    .collect();
                let ref_shift = *x_shifts.iter().max().unwrap();
                let mut alt: i128 = 0;
                for i in 0..n {
                    let align = 2 * (ref_shift - x_shifts[i]) as u32;
                    alt += ((x[i] as i128) * (x[i] as i128)) << align;
                }
                assert_eq!(
                    quadratsumme(&x, &x_shifts, ref_shift),
                    alt,
                    "n = {n}, Spanne {spanne}"
                );
            }
        }
    }

    /// **Jeder Zweig der Skalierung ist die alte i128-Rechnung**, ueber
    /// alle Shifts von -40 bis 70 und die Raender des Produkts.
    #[test]
    fn die_skalierung_ist_die_alte() {
        let grenze = 32768i64 * 32767 * 128;
        let werte = [
            0i64,
            1,
            -1,
            2,
            -2,
            3,
            12345,
            -12345,
            grenze,
            -grenze,
            grenze - 1,
            1 << 36,
            -(1 << 36) - 7,
        ];
        for &prod in &werte {
            for shift in -40..=70 {
                let alt: i128 = if shift >= 0 {
                    rshift_round_i128(i128::from(prod), shift as u32)
                } else {
                    i128::from(prod) << (-shift) as u32
                };
                assert_eq!(
                    produkt_skalieren(prod, shift),
                    alt,
                    "prod {prod}, shift {shift}"
                );
            }
        }
    }
}
