//! **Speicherprobe** (2026-12-09): wie viel eine Kette je Block auf der Platte
//! braucht, ungekürzt und gekürzt, gemessen an echten Blöcken.
//!
//! Ohne Netz und ohne Inferenz: eine Probekette im Prozess, zwölf Miner mit
//! Einsatz, der Erzeuger ist einer von ihnen. Ab Epoche 3 trägt der Satz aus
//! dem Zustand die Erzeugung, und der Erzeugerschlüssel fällt aus den Blöcken
//! wie im Hauptnetz. Gemessen werden drei Abschnitte (leere Blöcke, eine
//! Überweisung je Block, zehn je Block), jeder in der Kettendatei, dann wird
//! die Datei mit der echten Funktion gekürzt und noch einmal gemessen.
//!
//! Was nicht hier steht: die Prüfpunktzertifikate (sie brauchen Stimmen eines
//! Netzes). Ihr Anteil wird aus dem Format gerechnet und getrennt genannt.
//!
//! ```text
//! cargo run --release --example speicherprobe -- <ordner> [bloecke-je-abschnitt]
//! ```

use std::path::PathBuf;

use myl_consensus::block::{Anweisung, Transaktion, BLOECKE_JE_EPOCHE};
use myl_node::kette::{probeanmeldung, probeeinsatz, probekonto, probeschluessel, probezusage, Kette, PROBEKONTEN};
use myl_node::schluessel::Konsensschluessel;
use myl_node::speicher::Kettenspeicher;
use myl_types::ids::{Address, EpochId};

/// Blöcke je Tag bei 6 s.
const BLOECKE_JE_TAG: u64 = 14_400;
/// Sekunden je Jahr.
const SEKUNDEN_JE_JAHR: u64 = 365 * 86_400;

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let ordner = PathBuf::from(args.next().ok_or("Aufruf: speicherprobe <ordner> [bloecke-je-abschnitt]")?);
    let je_abschnitt: u64 = args.next().map_or(Ok(300), |s| s.parse()).map_err(|_| "Blöcke als Zahl")?;
    std::fs::create_dir_all(&ordner).map_err(|e| e.to_string())?;
    let datei = ordner.join("kette.dat");
    let _ = std::fs::remove_file(&datei);

    let mut k = Kette::probestand();
    k.erzeugerschluessel_setzen(Konsensschluessel::des_probekontos(0));
    let (speicher, _) = Kettenspeicher::oeffnen(&datei, Kette::startwert()).map_err(|e| format!("{e:?}"))?;
    k.speicher_setzen(speicher);
    for w in 0..PROBEKONTEN {
        k.aufnehmen(probeanmeldung(w));
        k.aufnehmen(probezusage(w, EpochId(1), 1));
        k.aufnehmen(probeeinsatz(w, 2));
    }
    // Bis der Satz aus dem Zustand gilt (Vorlauf zwei Epochen nach dem
    // ersten Wechsel mit Einsatz).
    while k.zustand().epoch.0 < 3 {
        k.baue_block();
    }
    let ohne_schluessel = k.baue_block().unterschrift.as_ref().is_some_and(|u| u.pq_schluessel.is_none());
    println!(
        "[speicherprobe] Höhe {}, Epoche {}, Erzeugerschlüssel im Block: {}",
        k.hoehe(),
        k.zustand().epoch.0,
        if ohne_schluessel { "nein" } else { "ja" }
    );

    let mut empfaenger = 0u32;
    let mut abschnitte = Vec::new();
    for je_block in [0u32, 1, 10] {
        let ab = k.hoehe() + 1;
        let mut voll = 0u64;
        let mut gekuerzt = 0u64;
        let mut txs = 0u64;
        for _ in 0..je_block_anzahl(je_abschnitt) {
            for i in 0..je_block {
                let q = (i % u32::from(PROBEKONTEN)) as u8;
                let quelle = probekonto(q);
                let nonce = k.zustand().account(&quelle).nonce + u64::from(i / u32::from(PROBEKONTEN));
                empfaenger += 1;
                let mut nach = [7u8; 32];
                nach[..4].copy_from_slice(&empfaenger.to_le_bytes());
                // Die Konten tragen ihre Schlüssel schon (Anmeldung): kurze Form.
                if let Ok(tx) = Transaktion::signiere_bekannt_mit_grenze(
                    &Kette::startwert(),
                    &probeschluessel(q),
                    nonce,
                    u64::MAX,
                    Anweisung::Ueberweisung { nach: Address::new(nach), betrag: 1_000 },
                ) {
                    k.aufnehmen(tx);
                }
            }
            let b = k.baue_block();
            txs += b.txs.len() as u64;
            voll += borsh::to_vec(&b).map_err(|e| e.to_string())?.len() as u64;
            gekuerzt += borsh::to_vec(&b.gekuerzt()).map_err(|e| e.to_string())?.len() as u64;
        }
        abschnitte.push((je_block, ab, k.hoehe(), voll, gekuerzt, txs));
    }
    drop(k);

    // Die Datei: Länge je Abschnitt aus den Rahmen, dann gekürzt mit der
    // echten Funktion (alles bis zur letzten Höhe, ohne Anker).
    let (mut s, _) = Kettenspeicher::oeffnen(&datei, Kette::startwert()).map_err(|e| format!("{e:?}"))?;
    let vor = s.laenge();
    let bis = abschnitte.last().map_or(0, |a| a.2);
    s.kuerzen_vorbereiten(bis, |_| false).map_err(|e| format!("{e:?}"))?;
    s.verdichten_abschliessen().map_err(|e| format!("{e:?}"))?;
    let nach = s.laenge();
    println!("[speicherprobe] Datei bis Höhe {bis}: {vor} Byte ungekürzt, {nach} Byte gekürzt");
    println!("| Tx je Block | Blöcke | Tx | je Block ungekürzt | je Block gekürzt | je Tx ungekürzt | je Tx gekürzt |");
    println!("|---|---|---|---|---|---|---|");
    let leer = abschnitte[0];
    let leer_voll = leer.3 / (leer.2 - leer.1 + 1);
    let leer_kurz = leer.4 / (leer.2 - leer.1 + 1);
    for (je, ab, bis, voll, kurz, txs) in &abschnitte {
        let n = bis - ab + 1;
        let (tx_voll, tx_kurz) = if *txs > 0 {
            ((voll / n).saturating_sub(leer_voll) * n / txs, (kurz / n).saturating_sub(leer_kurz) * n / txs)
        } else {
            (0, 0)
        };
        println!("| {je} | {n} | {txs} | {} | {} | {tx_voll} | {tx_kurz} |", voll / n, kurz / n);
    }
    // Hochrechnung je Last (Transaktionen je Sekunde im Mittel).
    let schwer = abschnitte[2];
    let n = schwer.2 - schwer.1 + 1;
    let tx_voll = (schwer.3 / n).saturating_sub(leer_voll) * n / schwer.5.max(1);
    let tx_kurz = (schwer.4 / n).saturating_sub(leer_kurz) * n / schwer.5.max(1);
    println!("| Last (Tx/s) | je Jahr ungekürzt | je Jahr gekürzt (Archivform) |");
    println!("|---|---|---|");
    for (zehntel, text) in [(0u64, "0"), (1, "0,1"), (10, "1"), (100, "10")] {
        let tx_jahr = SEKUNDEN_JE_JAHR * zehntel / 10;
        let voll_jahr = leer_voll * BLOECKE_JE_TAG * 365 + tx_voll * tx_jahr;
        let kurz_jahr = leer_kurz * BLOECKE_JE_TAG * 365 + tx_kurz * tx_jahr;
        println!("| {text} | {} | {} |", gb(voll_jahr), gb(kurz_jahr));
    }
    let _ = BLOECKE_JE_EPOCHE;
    Ok(())
}

fn je_block_anzahl(n: u64) -> u64 {
    n.max(1)
}

fn gb(bytes: u64) -> String {
    let zehntel = bytes / 100_000_000;
    format!("{},{} GB", zehntel / 10, zehntel % 10)
}
