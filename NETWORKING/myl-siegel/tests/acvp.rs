//! ⚑ **ML-KEM-1024 gegen die offiziellen Vektoren von NIST** (ACVP,
//! FIPS 203): Schluessel aus der Saat `d || z` (so leitet `kem_paar` ab),
//! Kapseln, Entkapseln samt impliziter Ablehnung eines veraenderten
//! Chiffrats, und die Pruefungen beider Schluessel. Auszug und Herkunft in
//! `tests/acvp/`.
//!
//! Warum: Die Vertraulichkeit der Sitzungen haengt seit dem Wechsel auf
//! Verfahren 2 allein an ML-KEM, falls X25519 faellt. Die Kiste ist vor 1.0
//! und nicht auditiert; diese Probe bindet genau die gesperrte Fassung an
//! die Norm.

// Die Vektoren nennen den Entkapselungsschluessel in der ausgedehnten Form
// der Norm; die Kiste fuehrt sie als veraltet (sie selbst rechnet aus der
// Saat), sie ist aber genau das, was FIPS 203 prueft.
#![allow(deprecated)]

use ml_kem::array::Array;
use ml_kem::kem::{Decapsulate, KeyExport};
use ml_kem::{DecapsulationKey1024, EncapsulationKey1024, ExpandedKeyEncoding};
use serde_json::Value;

fn lade() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/acvp/ml-kem-1024.json");
    serde_json::from_slice(&std::fs::read(p).expect("Vektordatei")).expect("JSON")
}

fn b(v: &Value, k: &str) -> Vec<u8> {
    let s = v[k].as_str().unwrap_or_else(|| panic!("Feld {k} fehlt"));
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn faelle<'a>(d: &'a Value, k: &str) -> &'a Vec<Value> {
    let f = d[k].as_array().unwrap_or_else(|| panic!("{k} fehlt"));
    assert!(!f.is_empty(), "{k}: keine Faelle");
    f
}

fn sha256(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn dk(t: &Value) -> Result<DecapsulationKey1024, ()> {
    let roh = b(t, "dk");
    let feld = Array::try_from(roh.as_slice()).map_err(|_| ())?;
    DecapsulationKey1024::from_expanded_bytes(&feld).map_err(|_| ())
}

fn ek(t: &Value) -> Result<EncapsulationKey1024, ()> {
    let roh = b(t, "ek");
    let feld = Array::try_from(roh.as_slice()).map_err(|_| ())?;
    EncapsulationKey1024::new(&feld).map_err(|_| ())
}

#[test]
fn schluessel_aus_der_saat_d_z() {
    let d = lade();
    for t in faelle(&d, "schluessel") {
        let mut saat = [0u8; 64];
        saat[..32].copy_from_slice(&b(t, "d"));
        saat[32..].copy_from_slice(&b(t, "z"));
        let k = DecapsulationKey1024::from_seed(Array(saat));
        assert_eq!(k.encapsulation_key().to_bytes().to_vec(), b(t, "ek"), "tcId {}: ek", t["tcId"]);
        assert_eq!(sha256(&k.to_expanded_bytes()), t["dk_sha256"].as_str().unwrap(), "tcId {}: dk", t["tcId"]);
    }
}

#[test]
fn kapseln() {
    let d = lade();
    for t in faelle(&d, "kapseln") {
        let m = Array::try_from(b(t, "m").as_slice()).unwrap();
        let (c, k) = ek(t).expect("ek").encapsulate_deterministic(&m);
        assert_eq!(c.to_vec(), b(t, "c"), "tcId {}: c", t["tcId"]);
        assert_eq!(k.to_vec(), b(t, "k"), "tcId {}: k", t["tcId"]);
    }
}

/// Auch die ungueltigen Chiffrate: ML-KEM lehnt implizit ab und liefert
/// einen festgelegten Pseudo-Schluessel; die Vektoren nennen ihn.
#[test]
fn entkapseln_auch_implizit_abgelehnt() {
    let d = lade();
    let (mut gut, mut schlecht) = (0, 0);
    for t in faelle(&d, "entkapseln") {
        let c = Array::try_from(b(t, "c").as_slice()).unwrap();
        let k = dk(t).expect("dk").decapsulate(&c);
        assert_eq!(k.to_vec(), b(t, "k"), "tcId {} ({})", t["tcId"], t["reason"]);
        if t["testPassed"].as_bool().unwrap() { gut += 1 } else { schlecht += 1 }
    }
    assert!(gut >= 1 && schlecht >= 1, "beide Richtungen: {gut}, {schlecht}");
}

#[test]
fn schluessel_werden_geprueft() {
    let d = lade();
    for t in faelle(&d, "pruefung_dk") {
        assert_eq!(dk(t).is_ok(), t["testPassed"].as_bool().unwrap(), "pruefung_dk tcId {} ({})", t["tcId"], t["reason"]);
    }
    let mut abgewiesen = 0;
    for t in faelle(&d, "pruefung_ek") {
        let soll = t["testPassed"].as_bool().unwrap();
        assert_eq!(ek(t).is_ok(), soll, "pruefung_ek tcId {} ({})", t["tcId"], t["reason"]);
        abgewiesen += usize::from(!soll);
    }
    assert!(abgewiesen >= 1);
}

/// Und durch die Schnittstelle der Kiste: Ein Kapselpunkt aus einem
/// NIST-Schluessel ist genau so lang wie [`myl_siegel::KAPSELPUNKT_LEN`],
/// ein Chiffrat genau [`myl_siegel::KAPSEL_LEN`].
#[test]
fn die_laengen_der_kiste_sind_die_der_norm() {
    let d = lade();
    let t = &faelle(&d, "kapseln")[0];
    assert_eq!(b(t, "ek").len(), myl_siegel::KAPSELPUNKT_LEN);
    assert_eq!(b(t, "c").len(), myl_siegel::KAPSEL_LEN);
    // Verfahren 2 hiess ML-KEM-1024; 4 heisst dasselbe mit ML-DSA-87 an
    // jeder Kapsel (2026-12-07, S1).
    assert_eq!(myl_siegel::VERFAHREN, 4, "Verfahren 4 heisst ML-KEM-1024 mit unterschriebener Kapsel");
}
