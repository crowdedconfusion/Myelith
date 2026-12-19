//! Integer-LLM Kernels
//!
//! Strenge Fixed-Point-Operationen fuer bit-exakte LLM-Inferenz.
//! Kein Float im Hot-Path.

pub mod attention;
pub mod backward;
pub mod dot;
pub mod drehung;
pub mod fadenpool;
pub mod faltung;
pub mod fixed_point;
pub mod integer_math;
pub mod iris;
pub mod konformitaet;
pub mod linear;
pub mod mlp;
pub mod moe;
pub mod optimierer;
pub mod prng;
pub mod rechenpfad;
pub mod ressourcen;
pub mod rmsnorm;
pub mod rope;
pub mod sampling;
pub mod softmax;
pub mod ternaer;
pub mod trainingsschritt;
pub mod vierbit;
pub mod vierstrom;
pub mod vierstrom_rueckweg;
pub mod zustandsrueckweg;
pub mod zustandsschicht;
