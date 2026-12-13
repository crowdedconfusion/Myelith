//! **Die Prüfrate der Unterschriften auf dieser Maschine** (2026-10-28,
//! erweitert 2026-12-13): BLS einzeln, wie ein Knoten bis NODE 0.73.0 je
//! Transaktion prüfte, gegen die Stapelprüfung `bls::verify_batch`, die er
//! seit NODE 0.74.0 beim Anwenden macht; dazu ML-DSA-87, das seit dem
//! 2026-12-04 jede Transaktion zusätzlich trägt.
//!
//! ```text
//! cargo run --release --example pruefrate -- [anzahl, Vorgabe 1000]
//! ```
//!
//! Zwei Zeilen auf stdout, Mikrosekunden je Unterschrift und die Zahl der
//! Fäden:
//!
//! - `bls`: einzeln und im Stapel (samt Dekodieren).
//! - `mldsa87`: ein **neuer** Absender (der Schlüssel wird dekodiert, rund
//!   die Hälfte der Prüfung) und ein **bekannter** (der dekodierte Schlüssel
//!   liegt im Zwischenspeicher von `MlDsaSchluessel::gilt`); dazu die Summe
//!   je Transaktion, BLS im Stapel plus ML-DSA-87 eines neuen Absenders, also
//!   die teure Seite.
//!
//! ML-DSA-87 kennt keine Stapelprüfung; jede Unterschrift wird einzeln
//! geprüft. Wozu: Das Ziel des Grundpreises soll aus der Prüfrate der
//! kleinsten zugelassenen Maschine folgen, nicht aus der schnellsten, und
//! seit beide Verfahren Pflicht sind, aus beiden.

use std::time::Instant;

use myl_types::bls::{verify_batch, BlsPublicKey, BlsSecretKey, BlsSignature};
use myl_types::pq::{kontext, MlDsaGeheimnis, MlDsaSchluessel, MlDsaSignatur};

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1000).max(2);
    let mut pks: Vec<BlsPublicKey> = Vec::with_capacity(n);
    let mut sigs: Vec<BlsSignature> = Vec::with_capacity(n);
    let mut ml_pks: Vec<MlDsaSchluessel> = Vec::with_capacity(n);
    let mut ml_sigs: Vec<MlDsaSignatur> = Vec::with_capacity(n);
    let mut nachrichten: Vec<Vec<u8>> = Vec::with_capacity(n);
    for i in 0..n {
        let mut ikm = [0u8; 32];
        ikm[..8].copy_from_slice(&(i as u64 + 1).to_le_bytes());
        let sk = BlsSecretKey::key_gen(&ikm).expect("KeyGen");
        let m = format!("transaktion-{i}").into_bytes();
        pks.push(sk.public_key().expect("Schlüssel"));
        sigs.push(sk.sign(&m).expect("Unterschrift"));
        // Je Absender ein eigener ML-DSA-Schlüssel. Für die Messung genügt
        // eine verschiedene Saat; wie der Knoten sie ableitet, spielt für
        // die Prüfzeit keine Rolle.
        let mut saat = ikm;
        saat[31] = 0x6d;
        let ml = MlDsaGeheimnis::aus_saat(&saat);
        ml_sigs.push(ml.signiere_deterministisch(kontext::TRANSAKTION, &m));
        ml_pks.push(ml.oeffentlich().clone());
        nachrichten.push(m);
    }
    let msgs: Vec<&[u8]> = nachrichten.iter().map(|m| m.as_slice()).collect();
    let faeden = std::thread::available_parallelism().map(|p| p.get()).unwrap_or(1);

    // --- BLS --- //

    let beginn = Instant::now();
    let einzeln = (0..n).filter(|&i| pks[i].verify(msgs[i], &sigs[i])).count();
    let einzeln_us = beginn.elapsed().as_micros() / n as u128;
    assert_eq!(einzeln, n, "eine Unterschrift trug einzeln nicht");

    let beginn = Instant::now();
    assert!(verify_batch(&pks, &msgs, &sigs), "der Stapel trug nicht");
    let stapel_us = beginn.elapsed().as_micros() / n as u128;

    println!("bls n={n} einzeln {einzeln_us} us je Unterschrift, Stapel {stapel_us} us je Unterschrift (samt Dekodieren), {faeden} Faeden");

    // --- ML-DSA-87 --- //

    // Neue Absender: Jeder Schlüssel ist dem Prozess unbekannt, also wird er
    // bei der ersten Prüfung dekodiert. Messen in Nanosekunden, die Prüfung
    // liegt unter einer Millisekunde.
    let beginn = Instant::now();
    let neu = (0..n).filter(|&i| ml_pks[i].gilt(kontext::TRANSAKTION, msgs[i], &ml_sigs[i])).count();
    let neu_ns = beginn.elapsed().as_nanos() / n as u128;
    assert_eq!(neu, n, "eine ML-DSA-Unterschrift trug nicht");

    // Bekannter Absender: derselbe Schlüssel n-mal, nach dem ersten Mal aus
    // dem Zwischenspeicher.
    assert!(ml_pks[0].gilt(kontext::TRANSAKTION, msgs[0], &ml_sigs[0]));
    let beginn = Instant::now();
    let bekannt = (0..n).filter(|_| ml_pks[0].gilt(kontext::TRANSAKTION, msgs[0], &ml_sigs[0])).count();
    let bekannt_ns = beginn.elapsed().as_nanos() / n as u128;
    assert_eq!(bekannt, n, "die ML-DSA-Unterschrift trug nicht");

    let je_tx_us = stapel_us + neu_ns.div_ceil(1000);
    println!(
        "mldsa87 n={n} neuer Absender {} us, bekannter Absender {} us je Unterschrift; je Transaktion (BLS Stapel und ML-DSA neu) {je_tx_us} us, {faeden} Faeden",
        neu_ns.div_ceil(1000),
        bekannt_ns.div_ceil(1000),
    );
}
