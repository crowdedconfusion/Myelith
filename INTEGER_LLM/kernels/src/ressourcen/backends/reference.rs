//! Referenz-Backend – Pure Rust, portabel, langsam, aber normativ.
//!
//! Dies ist die "Single Source of Truth" fuer alle numerischen Ergebnisse.
//! Jedes andere Backend muss gegen dieses hier validiert werden.
// Die Kernel-Signaturen tragen den vollstaendigen Fixed-Point-Vertrag:
// Eingangs- und Ausgangs-frac_bits, Per-Channel-Shifts, LUT-Parameter.
// In eine Parameter-Struct gefasst waere die Entsprechung zu den
// Referenzformeln (Whitepaper Anhang B) beim Nachrechnen nicht mehr
// ablesbar — und genau dieses Nachrechnen ist die Pruefmethode des
// Projekts. Bewusste Abweichung von clippy::too_many_arguments.
#![allow(clippy::too_many_arguments)]
// Die Gewichtsmatrizen heißen wie im Whitepaper (Anhang B): `W`, `W_gate`,
// `W_up`, `W_down`. Klein geschrieben wären sie von den Einzelgewichten
// `w` im selben Rumpf nicht mehr zu unterscheiden — die Entsprechung zur
// Referenzformel ist beim Nachrechnen mehr wert als die Namenskonvention.
#![allow(non_snake_case)]

use crate::attention::attention_int;
use crate::fixed_point::{clamp_i16_from_i64, rescale_i64};
use crate::mlp::mlp_int;
use crate::ressourcen::backend::Backend;
use crate::rmsnorm::rmsnorm_i16;
use crate::rope::apply_rope_i16;
use crate::softmax::softmax_int;

pub struct ReferenceBackend;

impl Default for ReferenceBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl ReferenceBackend {
    pub fn new() -> Self {
        ReferenceBackend
    }
}

impl Backend for ReferenceBackend {
    fn name(&self) -> &'static str {
        "reference"
    }

    fn hardware_family(&self) -> &'static str {
        "cpu-generic"
    }

    fn feature_tag(&self) -> &'static str {
        "reference"
    }

    fn linear_w8a16(
        &self,
        x: &[i16],
        W: &[i8],
        out: &mut [i16],
        in_features: usize,
        out_features: usize,
        w_shifts: &[u8],
        act_frac: u8,
        out_frac: u8,
    ) {
        // W ist als flat [out_features * in_features] gespeichert;
        // jede Ausgabe-Zeile hat ihren eigenen Zweierpotenz-Shift.
        for row in 0..out_features {
            let mut acc: i64 = 0;
            for col in 0..in_features {
                acc += (W[row * in_features + col] as i64) * (x[col] as i64);
            }
            out[row] = clamp_i16_from_i64(rescale_i64(acc, act_frac + w_shifts[row], out_frac));
        }
    }

    fn rmsnorm(
        &self,
        x: &[i16],
        x_shifts: &[u8],
        gamma: &[i8],
        gamma_shifts: &[u8],
        rsqrt_lut: &[i16],
        lut_input_shift: u8,
        lut_output_frac: u8,
        inv_n_q20: i64,
        out: &mut [i16],
        out_frac: u8,
    ) {
        let result = rmsnorm_i16(
            x,
            x_shifts,
            gamma,
            gamma_shifts,
            rsqrt_lut,
            lut_input_shift,
            lut_output_frac,
            inv_n_q20,
            out_frac,
        );
        out.copy_from_slice(&result);
    }

    fn softmax(
        &self,
        logits: &[i32],
        out: &mut [i32],
        exp_lut: &[i16],
        lut_shift: u8,
        frac_bits: u8,
    ) {
        let result = softmax_int(logits, exp_lut, lut_shift, frac_bits);
        out.copy_from_slice(&result);
    }

    fn attention(
        &self,
        q: &[Vec<i16>],
        k: &[Vec<i16>],
        v: &[Vec<i16>],
        out: &mut [Vec<i16>],
        mask: &[Vec<bool>],
        score_mult: i64,
        score_shift: u8,
        exp_lut: &[i16],
        lut_shift: u8,
        prob_frac: u8,
    ) {
        let result = attention_int(
            q,
            k,
            v,
            mask,
            score_mult,
            score_shift,
            exp_lut,
            lut_shift,
            prob_frac,
        );
        for (i, row) in result.iter().enumerate() {
            out[i].copy_from_slice(row);
        }
    }

    fn rope(
        &self,
        q: &mut [Vec<i16>],
        k: &mut [Vec<i16>],
        cos_lut: &[i16],
        sin_lut: &[i16],
        positions: &[usize],
        frac_bits: u8,
    ) {
        let (q_out, k_out) = apply_rope_i16(q, k, cos_lut, sin_lut, positions, frac_bits);
        for (i, row) in q_out.iter().enumerate() {
            q[i].copy_from_slice(row);
        }
        for (i, row) in k_out.iter().enumerate() {
            k[i].copy_from_slice(row);
        }
    }

    fn mlp(
        &self,
        x: &[i16],
        W_gate: &[i8],
        W_up: &[i8],
        W_down: &[i8],
        out: &mut [i16],
        gate_w_shifts: &[u8],
        up_w_shifts: &[u8],
        down_w_shifts: &[u8],
        silu_lut: &[i16],
        in_frac: u8,
        gate_out_frac: u8,
        up_out_frac: u8,
        down_in_frac: u8,
        silu_in_frac: u8,
        silu_lut_offset: i16,
        silu_out_frac: u8,
        out_frac: &[u8],
    ) {
        let hidden_size = x.len();
        let intermediate_size = W_gate.len() / hidden_size;
        assert_eq!(W_up.len(), intermediate_size * hidden_size);
        assert_eq!(W_down.len(), hidden_size * intermediate_size);

        let result = mlp_int(
            x,
            W_gate,
            W_up,
            W_down,
            hidden_size,
            intermediate_size,
            gate_w_shifts,
            up_w_shifts,
            down_w_shifts,
            silu_lut,
            in_frac,
            gate_out_frac,
            up_out_frac,
            down_in_frac,
            silu_in_frac,
            silu_lut_offset,
            silu_out_frac,
            out_frac,
        );
        out.copy_from_slice(&result);
    }
}
