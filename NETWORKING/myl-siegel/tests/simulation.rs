//! ⚑ **Simulation: ML-KEM-1024 ohne Formbarkeit.** Jedes einzelne Byte
//! eines gueltigen Chiffrats, gekippt, ergibt beim Entkapseln einen anderen
//! Schluessel (implizite Ablehnung nach FIPS 203), und kein gekippter Fall
//! ergibt denselben. Wer ein Chiffrat veraendert, bekommt also nie den
//! Schluessel des Senders und auch keinen, den er vorhersagen koennte: Er
//! haengt am geheimen `z` des Empfaengers.
//!
//! Umfang: `MYL_SIMULATION=voll` kippt jedes Byte mit drei Masken und
//! zieht 64 Schluesselpaare; ohne die Variable eine Stichprobe.

use ml_kem::array::Array;
use ml_kem::kem::{Decapsulate, KeyExport};
use ml_kem::{DecapsulationKey1024, EncapsulationKey1024};

fn voll() -> bool {
    std::env::var("MYL_SIMULATION").as_deref() == Ok("voll")
}

/// Gesaeter Zufall fuer die Auswahl, nicht fuer Schluessel.
struct Zufall(u64);
impl Zufall {
    fn zahl(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        std::array::from_fn(|_| self.zahl() as u8)
    }
}

#[test]
fn kein_byte_eines_chiffrats_ist_formbar() {
    let mut z = Zufall(0x5349_4547_454c_0001);
    let paare = if voll() { 64 } else { 3 };
    let mut gekippt = 0usize;
    for _ in 0..paare {
        let dk = DecapsulationKey1024::from_seed(Array(z.bytes::<64>()));
        let ek = EncapsulationKey1024::new(&dk.encapsulation_key().to_bytes()).expect("ek");
        let (c, k) = ek.encapsulate_deterministic(&Array(z.bytes::<32>()));
        assert_eq!(dk.decapsulate(&c), k, "Ausgangspunkt: derselbe Schluessel");
        assert_eq!(c.len(), myl_siegel::KAPSEL_LEN);
        // Ohne Doppelte: Dieselbe Stelle zweimal gekippt waere dasselbe
        // Chiffrat, und der zweite Schluessel derselbe wie der erste.
        let stellen: std::collections::BTreeSet<usize> = if voll() { (0..c.len()).collect() } else { (0..64).map(|_| (z.zahl() % c.len() as u64) as usize).chain([0, c.len() - 1]).collect() };
        let mut gesehen = std::collections::BTreeSet::new();
        for i in stellen {
            for maske in if voll() { &[0x01u8, 0x80, 0xff][..] } else { &[0x01u8][..] } {
                let mut c2 = c;
                c2[i] ^= maske;
                let k2 = dk.decapsulate(&c2);
                assert_ne!(k2, k, "Byte {i}, Maske {maske:#x}: derselbe Schluessel trotz Aenderung");
                assert!(gesehen.insert(k2.to_vec()), "Byte {i}: zwei Aenderungen ergeben denselben Schluessel");
                gekippt += 1;
            }
        }
    }
    eprintln!("[simulation] ML-KEM-1024: {paare} Paare, {gekippt} gekippte Chiffrate, jedes ein anderer Schluessel (voll: {})", voll());
}
