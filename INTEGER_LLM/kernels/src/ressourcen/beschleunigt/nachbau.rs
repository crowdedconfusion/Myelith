//! **Die Kerne ohne Karte pruefen**: `kerne.cu` als C++ auf der CPU
//! (`nachbau.hpp`, `nachbau_haupt.cpp`), gegen die CPU-Kerne, mit den
//! Faellen der Selbstpruefung.
//!
//! # ⚑ Warum das zaehlt
//!
//! Auf der Entwicklungsmaschine gibt es keine Karte von NVIDIA oder AMD.
//! Ohne diesen Nachbau waere die erste Pruefung der Kerne die
//! Selbstpruefung auf einer gemieteten Maschine, und jeder Fehler darin
//! kostete Mietzeit. So ist die Logik der Kerne (Indizes, Kacheln,
//! Entpacken, Runden, Klemmen, gemeinsamer Speicher) vorher belegt; offen
//! bleibt nur, was der Uebersetzer der Karte anders macht.
//!
//! # ⚠️ Braucht einen C++-Uebersetzer mit C++20
//!
//! `CXX`, sonst `c++`, `clang++`, `g++`. **Fehlt er, scheitert die
//! Pruefung laut**, statt still zu bestehen: Ein Bau mit `cuda` oder `rocm`
//! hat keinen anderen Beleg fuer seine Kerne.

use super::pruefung::{abweichung, faelle, Daten};
use std::path::{Path, PathBuf};

/// Wo die Quellen liegen, gegen die Kiste aufgeloest.
const ORDNER: &str = "src/ressourcen/beschleunigt";

fn uebersetzer() -> Option<String> {
    let mut kandidaten: Vec<String> = std::env::var("CXX").ok().into_iter().collect();
    kandidaten.extend(["c++", "clang++", "g++"].map(String::from));
    kandidaten.into_iter().find(|c| {
        std::process::Command::new(c)
            .arg("--version")
            .output()
            .map(|a| a.status.success())
            .unwrap_or(false)
    })
}

fn bauen(ziel: &Path) -> Result<(), String> {
    let cxx = uebersetzer().ok_or("kein C++-Uebersetzer gefunden (CXX, c++, clang++, g++)")?;
    let ordner = Path::new(env!("CARGO_MANIFEST_DIR")).join(ORDNER);
    let a = std::process::Command::new(&cxx)
        .args([
            "-std=c++20",
            "-O2",
            "-pthread",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg(ordner.join("nachbau_haupt.cpp"))
        .arg("-o")
        .arg(ziel)
        .output()
        .map_err(|e| format!("{cxx}: {e}"))?;
    if !a.status.success() {
        return Err(format!(
            "{cxx} scheitert:\n{}",
            String::from_utf8_lossy(&a.stderr)
        ));
    }
    Ok(())
}

/// Ein Ordner je Probe: Die Proben laufen nebeneinander, und jede raeumt am
/// Ende ihren Ordner weg (📌 2026-12-13, mit der zweiten Probe gefunden).
fn arbeitsordner(probe: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("myl-nachbau-{}-{probe}", std::process::id()));
    std::fs::create_dir_all(&d).expect("Arbeitsordner");
    d
}

/// ⛔️ **Jeder Fall der Selbstpruefung, Bit fuer Bit wie die CPU.**
#[test]
fn die_kerne_rechnen_wie_die_cpu() {
    let d = arbeitsordner("kerne");
    let programm = d.join("nachbau");
    if let Err(grund) = bauen(&programm) {
        panic!("Der Nachbau der Kerne laesst sich nicht bauen: {grund}");
    }
    let faelle = faelle();
    // Jeder Fall zweimal: mit den Kachelkernen und mit den Vektorkernen.
    let laeufe: Vec<(&super::pruefung::Fall, i32)> = [0i32, 4]
        .iter()
        .flat_map(|&v| faelle.iter().map(move |f| (f, v)))
        .collect();
    let mut eingabe: Vec<u8> = Vec::new();
    for &(f, vektor) in &laeufe {
        let art = vektor
            + match f.daten {
                Daten::Int8(_) => 0i32,
                Daten::Ternaer { .. } => 1,
                Daten::Vierbit { .. } => 2,
            };
        for n in [
            art,
            f.zeilen as i32,
            f.spalten as i32,
            f.eingaben.len() as i32,
        ] {
            eingabe.extend_from_slice(&n.to_le_bytes());
        }
        match &f.daten {
            Daten::Int8(w) => eingabe.extend(w.iter().map(|&v| v as u8)),
            Daten::Ternaer { muster, betraege } => {
                eingabe.extend_from_slice(muster);
                eingabe.extend(betraege.iter().flat_map(|v| v.to_le_bytes()));
            }
            Daten::Vierbit { codes, gitter } => {
                eingabe.extend_from_slice(codes);
                eingabe.extend_from_slice(gitter);
            }
        }
        eingabe.extend(f.eingaben.iter().flatten().flat_map(|v| v.to_le_bytes()));
        eingabe.extend(f.abstaende().iter().map(|&v| v as u8));
    }
    let (ein, aus) = (d.join("faelle.bin"), d.join("ergebnis.bin"));
    std::fs::write(&ein, &eingabe).expect("Eingabe schreiben");
    let lauf = std::process::Command::new(&programm)
        .arg(&ein)
        .arg(&aus)
        .output()
        .expect("Nachbau starten");
    assert!(
        lauf.status.success(),
        "Nachbau scheitert: {}",
        String::from_utf8_lossy(&lauf.stderr)
    );
    let bytes = std::fs::read(&aus).expect("Ergebnis lesen");
    let werte: Vec<i16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let mut stelle = 0;
    for &(f, vektor) in &laeufe {
        let n = f.zeilen * f.eingaben.len();
        let nachbau: Vec<Vec<i16>> = werte[stelle..stelle + n]
            .chunks_exact(f.zeilen)
            .map(<[i16]>::to_vec)
            .collect();
        stelle += n;
        let cpu = f.erwartet().expect("CPU-Erwartung");
        if let Some(a) = abweichung(&format!("{} (art {vektor})", f.name), &nachbau, &cpu) {
            panic!("Nachbau weicht ab: {a}");
        }
    }
    assert_eq!(
        stelle,
        werte.len(),
        "der Nachbau hat mehr ausgegeben als erwartet"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// ⛔️ **Der Sammelkern, Bit fuer Bit wie die CPU**: alle Faelle der
/// Selbstpruefung (je Fall die letzte Eingabe) in einem Start.
#[test]
fn der_sammelkern_rechnet_wie_die_cpu() {
    let d = arbeitsordner("sammel");
    let programm = d.join("nachbau");
    if let Err(grund) = bauen(&programm) {
        panic!("Der Nachbau der Kerne laesst sich nicht bauen: {grund}");
    }
    let faelle = faelle();
    let mut eingabe: Vec<u8> = Vec::new();
    for n in [8i32, faelle.len() as i32, 0, 0] {
        eingabe.extend_from_slice(&n.to_le_bytes());
    }
    for f in &faelle {
        let art = match f.daten {
            Daten::Int8(_) => 0i32,
            Daten::Ternaer { .. } => 1,
            Daten::Vierbit { .. } => 2,
        };
        for n in [art, f.zeilen as i32, f.spalten as i32, 1] {
            eingabe.extend_from_slice(&n.to_le_bytes());
        }
        match &f.daten {
            Daten::Int8(w) => eingabe.extend(w.iter().map(|&v| v as u8)),
            Daten::Ternaer { muster, betraege } => {
                eingabe.extend_from_slice(muster);
                eingabe.extend(betraege.iter().flat_map(|v| v.to_le_bytes()));
            }
            Daten::Vierbit { codes, gitter } => {
                eingabe.extend_from_slice(codes);
                eingabe.extend_from_slice(gitter);
            }
        }
        let letzte = f.eingaben.last().expect("eine Eingabe");
        eingabe.extend(letzte.iter().flat_map(|v| v.to_le_bytes()));
        eingabe.extend(f.abstaende().iter().map(|&v| v as u8));
    }
    let (ein, aus) = (d.join("faelle.bin"), d.join("ergebnis.bin"));
    std::fs::write(&ein, &eingabe).expect("Eingabe schreiben");
    let lauf = std::process::Command::new(&programm)
        .arg(&ein)
        .arg(&aus)
        .output()
        .expect("Nachbau starten");
    assert!(
        lauf.status.success(),
        "Nachbau scheitert: {}",
        String::from_utf8_lossy(&lauf.stderr)
    );
    let bytes = std::fs::read(&aus).expect("Ergebnis lesen");
    let werte: Vec<i16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let mut stelle = 0;
    for f in &faelle {
        let nachbau = werte[stelle..stelle + f.zeilen].to_vec();
        stelle += f.zeilen;
        let cpu = f.erwartet().expect("CPU-Erwartung");
        let letzte = cpu.last().expect("eine Ausgabe").clone();
        if let Some(a) = abweichung(&format!("{} im Sammelkern", f.name), &[nachbau], &[letzte]) {
            panic!("Nachbau weicht ab: {a}");
        }
    }
    assert_eq!(
        stelle,
        werte.len(),
        "der Nachbau hat mehr ausgegeben als erwartet"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// ⛔️ **Der Zustandsschritt, Bit fuer Bit wie die CPU**: derselbe Fall wie
/// die Selbstpruefung ([`super::pruefung::zustandsfall`]).
#[test]
fn der_zustandsschritt_rechnet_wie_die_cpu() {
    use crate::zustandsschicht as zk;
    let d = arbeitsordner("zustand");
    let programm = d.join("nachbau");
    if let Err(grund) = bauen(&programm) {
        panic!("Der Nachbau der Kerne laesst sich nicht bauen: {grund}");
    }
    let f = super::pruefung::zustandsfall();
    let (erwartet, ende) = f.erwartet();
    let mut e: Vec<u8> = Vec::new();
    let zahl = |e: &mut Vec<u8>, n: i32| e.extend_from_slice(&n.to_le_bytes());
    for n in [
        9,
        f.koepfe as i32,
        f.sd as i32,
        f.wd as i32,
        f.faecher as i32,
        f.schritte.len() as i32,
    ] {
        zahl(&mut e, n);
    }
    for n in [
        zk::ZERFALL_FRAC,
        zk::ZUSTAND_FRAC + zk::NORM_FRAC - zk::INTERN_FRAC,
        zk::INTERN_FRAC - zk::WERT_FRAC,
        zk::WERT_FRAC,
        zk::ZUSTAND_FRAC - zk::NORM_FRAC - zk::INTERN_FRAC,
        zk::ZUSTAND_FRAC + zk::NORM_FRAC,
    ] {
        zahl(&mut e, n as i32);
    }
    for st in &f.anfang {
        e.extend(st.werte().iter().flat_map(|w| w.to_le_bytes()));
    }
    for (q, k, v, g, beta) in &f.schritte {
        for teil in [q, k, v] {
            e.extend(teil.iter().flat_map(|w| w.to_le_bytes()));
        }
        e.extend(g.iter().flat_map(|w| w.to_le_bytes()));
        e.extend(beta.iter().flat_map(|w| w.to_le_bytes()));
    }
    let (ein, aus) = (d.join("faelle.bin"), d.join("ergebnis.bin"));
    std::fs::write(&ein, &e).expect("Eingabe schreiben");
    let lauf = std::process::Command::new(&programm)
        .arg(&ein)
        .arg(&aus)
        .output()
        .expect("Nachbau starten");
    assert!(
        lauf.status.success(),
        "Nachbau scheitert: {}",
        String::from_utf8_lossy(&lauf.stderr)
    );
    let bytes = std::fs::read(&aus).expect("Ergebnis lesen");
    let mut stelle = 0usize;
    for (t, (a, fracs)) in erwartet.iter().enumerate() {
        let n = f.koepfe * f.wd;
        let nachbau: Vec<i16> = bytes[stelle..stelle + 2 * n]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        stelle += 2 * n;
        let nfr: Vec<u8> = bytes[stelle..stelle + 4 * f.koepfe]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| i32::from_le_bytes(*b) as u8)
            .collect();
        stelle += 4 * f.koepfe;
        assert_eq!(&nfr, fracs, "Token {t}: Skalen");
        if let Some(x) = abweichung(
            &format!("Zustandsschritt, Token {t}"),
            &[nachbau],
            std::slice::from_ref(a),
        ) {
            panic!("Nachbau weicht ab: {x}");
        }
    }
    let werte: Vec<i64> = bytes[stelle..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| i64::from_le_bytes(*b))
        .collect();
    let cpu: Vec<i64> = ende
        .iter()
        .flat_map(|z| z.werte().iter().copied())
        .collect();
    assert_eq!(werte.len(), cpu.len(), "Laenge des Zustands");
    if let Some(i) = werte.iter().zip(&cpu).position(|(a, b)| a != b) {
        panic!(
            "Zustand am Ende, Wert {i}: Nachbau {} gegen CPU {}",
            werte[i], cpu[i]
        );
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// ⛔️ **Die Kerne des Kartenwegs, Bit fuer Bit wie die CPU**: dieselben
/// Faelle wie die Selbstpruefung ([`super::kartenweg_proben::kernproben`]).
#[test]
fn die_kerne_des_kartenwegs_rechnen_wie_die_cpu() {
    let d = arbeitsordner("kartenweg");
    let programm = d.join("nachbau");
    if let Err(grund) = bauen(&programm) {
        panic!("Der Nachbau der Kerne laesst sich nicht bauen: {grund}");
    }
    let proben = super::kartenweg_proben::kernproben();
    let mut e: Vec<u8> = Vec::new();
    for p in &proben {
        for n in [10, p.schritte.len() as i32, p.puffer.len() as i32, 0] {
            e.extend_from_slice(&n.to_le_bytes());
        }
        for b in &p.puffer {
            e.extend_from_slice(&(b.len() as i64).to_le_bytes());
            e.extend_from_slice(b);
        }
        e.extend_from_slice(&(p.adressen.len() as i32).to_le_bytes());
        for &(puffer, versatz, ziel, dazu) in &p.adressen {
            for n in [puffer as i64, versatz as i64, ziel as i64, dazu as i64] {
                e.extend_from_slice(&n.to_le_bytes());
            }
        }
        for st in &p.schritte {
            let kopf = [
                st.kern.nummer() as i32,
                st.adressen.len() as i32,
                st.zahlen.len() as i32,
                st.gitter.0 as i32,
                st.gitter.1 as i32,
                st.gruppe.0 as i32,
                st.gruppe.1 as i32,
                st.z as i32,
            ];
            for n in kopf
                .iter()
                .chain(
                    st.adressen
                        .iter()
                        .map(|&i| i as i32)
                        .collect::<Vec<_>>()
                        .iter(),
                )
                .chain(&st.zahlen)
            {
                e.extend_from_slice(&n.to_le_bytes());
            }
        }
    }
    let (ein, aus) = (d.join("faelle.bin"), d.join("ergebnis.bin"));
    std::fs::write(&ein, &e).expect("Eingabe schreiben");
    let lauf = std::process::Command::new(&programm)
        .arg(&ein)
        .arg(&aus)
        .output()
        .expect("Nachbau starten");
    assert!(
        lauf.status.success(),
        "Nachbau scheitert: {}",
        String::from_utf8_lossy(&lauf.stderr)
    );
    let bytes = std::fs::read(&aus).expect("Ergebnis lesen");
    let mut stelle = 0usize;
    for p in &proben {
        let mut anfang = Vec::new();
        for b in &p.puffer {
            anfang.push(stelle);
            stelle += b.len();
        }
        for (i, soll) in &p.erwartet {
            let ist = &bytes[anfang[*i]..anfang[*i] + soll.len()];
            if let Some(s) = ist.iter().zip(soll).position(|(a, b)| a != b) {
                panic!("Nachbau weicht ab: {}, Puffer {i}, zuerst Byte {s}", p.name);
            }
        }
    }
    assert_eq!(
        stelle,
        bytes.len(),
        "der Nachbau hat mehr ausgegeben als erwartet"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// ⛔️ **Der Kopf, Bit fuer Bit wie die CPU**: dieselben Faelle wie die
/// Selbstpruefung ([`super::pruefung::kopffall`]), je Zusatz einmal, gegen
/// [`super::nachbaukarte::kopf_zeile`].
#[test]
fn der_kopf_rechnet_wie_die_cpu() {
    let d = arbeitsordner("kopf");
    let programm = d.join("nachbau");
    if let Err(grund) = bauen(&programm) {
        panic!("Der Nachbau der Kerne laesst sich nicht bauen: {grund}");
    }
    for (z, s) in super::pruefung::KOPFMASSE {
        der_kopf_mit(&programm, &d, z, s);
    }
    let _ = std::fs::remove_dir_all(&d);
}

fn der_kopf_mit(programm: &std::path::Path, d: &std::path::Path, zeilen: usize, spalten: usize) {
    let (w, x, abstaende, zeilen, spalten) = super::pruefung::kopffall(zeilen, spalten);
    let zusaetze = [-12i32, 0, 9];
    let mut eingabe: Vec<u8> = Vec::new();
    for &zusatz in &zusaetze {
        for n in [3i32, zeilen as i32, spalten as i32, zusatz] {
            eingabe.extend_from_slice(&n.to_le_bytes());
        }
        eingabe.extend(w.iter().flat_map(|v| v.to_le_bytes()));
        eingabe.extend(x.iter().flat_map(|v| v.to_le_bytes()));
        eingabe.extend_from_slice(&abstaende);
    }
    let (ein, aus) = (d.join("kopf.bin"), d.join("kopf-ergebnis.bin"));
    std::fs::write(&ein, &eingabe).expect("Eingabe schreiben");
    let lauf = std::process::Command::new(programm)
        .arg(&ein)
        .arg(&aus)
        .output()
        .expect("Nachbau starten");
    assert!(
        lauf.status.success(),
        "Nachbau scheitert: {}",
        String::from_utf8_lossy(&lauf.stderr)
    );
    let bytes = std::fs::read(&aus).expect("Ergebnis lesen");
    let werte: Vec<i32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| i32::from_le_bytes(*b))
        .collect();
    assert_eq!(werte.len(), zusaetze.len() * zeilen, "Zahl der Logits");
    let mut gekappt = 0;
    for (i, &zusatz) in zusaetze.iter().enumerate() {
        for z in 0..zeilen {
            let cpu = super::nachbaukarte::kopf_zeile(
                &w[z * spalten..(z + 1) * spalten],
                &x,
                abstaende[z],
                zusatz,
            );
            assert_eq!(
                werte[i * zeilen + z],
                cpu,
                "Kopf, Zusatz {zusatz}, Zeile {z}"
            );
            gekappt += usize::from(cpu == i32::MAX || cpu == i32::MIN);
        }
    }
    // Die Faelle muessen das Kappen beruehren, sonst prueften sie es nicht.
    assert!(
        gekappt > 0 && gekappt < zusaetze.len() * zeilen,
        "{gekappt} gekappte Logits"
    );
}
