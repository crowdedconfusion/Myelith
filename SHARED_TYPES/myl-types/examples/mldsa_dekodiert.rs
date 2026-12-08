//! **Was das Dekodieren des ML-DSA-Schlüssels je Prüfung kostet**
//! (Durchsicht der Sicherheit, P1, 2026-12-08).
//!
//! `VerifyingKey::decode` rechnet die Matrix `A` aus `rho` (SHAKE128), die
//! NTT von `2^d · t1` und `tr` (SHAKE256 über 2 592 Byte). Bis 0.88.0 tat
//! `MlDsaSchluessel::gilt` das bei jeder Prüfung; seitdem hält es dekodierte
//! Schlüssel in einem begrenzten Zwischenspeicher. Gemessen werden `gilt`
//! (mit Zwischenspeicher), die Prüfung mit einem selbst gehaltenen Schlüssel
//! und das Dekodieren allein; die Ersparnis gegenüber der alten Form ist
//! ungefähr das Dekodieren.
//!
//! ```text
//! cargo run --release --example mldsa_dekodiert -- [anzahl, Vorgabe 2000]
//! ```
//!
//! ⚠️ Nur auf ruhender Maschine messen; beide Seiten im selben Lauf.

use std::time::Instant;

use myl_types::pq::{MlDsaGeheimnis, MlDsaSchluessel};

type Vk = ml_dsa::VerifyingKey<ml_dsa::MlDsa87>;
type Sig = ml_dsa::Signature<ml_dsa::MlDsa87>;

const KONTEXT: &[u8] = b"myl-messung";

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(2000).max(10);
    let geheim = MlDsaGeheimnis::aus_saat(&[7; 32]);
    let schluessel: MlDsaSchluessel = geheim.oeffentlich().clone();
    let botschaft = vec![0x5a_u8; 7_000];
    let signatur = geheim.signiere_deterministisch(KONTEXT, &botschaft);

    // Die Bausteine des Kerns, einmal.
    let enc_vk = ml_dsa::EncodedVerifyingKey::<ml_dsa::MlDsa87>::try_from(&schluessel.bytes()[..]).expect("Schlüssel");
    let enc_sig = ml_dsa::EncodedSignature::<ml_dsa::MlDsa87>::try_from(&signatur.bytes()[..]).expect("Unterschrift");
    let vk = Vk::decode(&enc_vk);
    let sig = Sig::decode(&enc_sig).expect("Unterschrift");

    // Aufwärmen.
    for _ in 0..20 {
        assert!(schluessel.gilt(KONTEXT, &botschaft, &signatur));
        assert!(vk.verify_with_context(&botschaft, KONTEXT, &sig));
    }

    let mut mit_gilt = Vec::with_capacity(5);
    let mut dekodiert = Vec::with_capacity(5);
    let mut nur_dekodieren = Vec::with_capacity(5);
    // Abwechselnd in fünf Runden, damit eine Störung beide Seiten trifft.
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..n {
            assert!(schluessel.gilt(KONTEXT, &botschaft, &signatur));
        }
        mit_gilt.push(t.elapsed().as_nanos() / n as u128);

        let t = Instant::now();
        for _ in 0..n {
            let s = Sig::decode(&enc_sig).expect("Unterschrift");
            assert!(vk.verify_with_context(&botschaft, KONTEXT, &s));
        }
        dekodiert.push(t.elapsed().as_nanos() / n as u128);

        let t = Instant::now();
        for _ in 0..n {
            std::hint::black_box(Vk::decode(std::hint::black_box(&enc_vk)));
        }
        nur_dekodieren.push(t.elapsed().as_nanos() / n as u128);
    }
    let mitte = |v: &mut Vec<u128>| {
        v.sort_unstable();
        v[v.len() / 2]
    };
    let (a, b, c) = (mitte(&mut mit_gilt), mitte(&mut dekodiert), mitte(&mut nur_dekodieren));
    println!(
        "mldsa87 n={n} je Pruefung: gilt (Zwischenspeicher) {a} ns, Schluessel selbst gehalten {b} ns, Dekodieren allein {c} ns, Ersparnis gegen jedes Mal dekodieren {} Promille",
        c * 1000 / (a + c).max(1)
    );
}
