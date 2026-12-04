//! **`SYSTEM/install/freigabe.ps1`, die quantensichere Haelfte unter
//! Windows**, gegen echte Repositorien. Gefahren mit `powershell` unter
//! Windows, sonst mit `pwsh`, wenn es da ist; fehlt beides, sagt die Probe
//! es und laesst aus.
//!
//! Die Ed25519-Liste bleibt hier leer (das Bein meldet sich laut als
//! ungeprueft): Es ist unveraendert aus dem bisherigen Skript uebernommen und
//! wird unter macOS und Linux mit `freigabe.sh` ganz gefahren. Geprueft wird
//! hier, was neu ist.

mod gemeinsam;

use std::path::Path;
use std::process::Command;

use gemeinsam::*;

fn shell() -> Option<&'static str> {
    let kandidaten: &[&str] = if cfg!(windows) { &["powershell", "pwsh"] } else { &["pwsh"] };
    kandidaten.iter().copied().find(|s| Command::new(s).args(["-NoProfile", "-Command", "exit 0"]).output().map(|o| o.status.success()).unwrap_or(false))
}

fn holen_und_pruefen(sh: &str, basis: &Path, klon: &Path, pruefer: &Path) -> (bool, String) {
    git(basis, klon, &["fetch", "-q", "origin"]);
    let skript = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../SYSTEM/install/freigabe.ps1");
    let o = Command::new(sh)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
        // Wie das Installationsskript: `Stop` als Vorgabe.
        .arg(format!("$ErrorActionPreference='Stop'; . '{}'; Assert-Freigabe 'FETCH_HEAD'", skript.display()))
        .current_dir(klon)
        .env("GIT_CONFIG_GLOBAL", ohne_einrichtung(basis))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("MYL_FREIGABE_PRUEFER", pruefer)
        .output()
        .expect("powershell");
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if o.status.success() {
        git(basis, klon, &["merge", "--ff-only", "-q", "FETCH_HEAD"]);
    }
    (o.status.success(), text)
}

#[test]
fn powershell_verlangt_die_quantensichere_freigabe() {
    let Some(sh) = shell() else {
        eprintln!("⚠️ weder powershell noch pwsh, Probe ausgelassen");
        return;
    };
    if !werkzeug_da("git") {
        eprintln!("⚠️ git fehlt, Probe ausgelassen");
        return;
    }
    let pruefer = Path::new(env!("CARGO_BIN_EXE_myl-freigabe"));
    let basis = ordner("ps1");
    let haupt = satz("haupt", 1);
    let pq = format!("# PQ\n{}", haupt.listenzeilen());
    let ed = "# Ed25519, hier leer\n";

    let werk = anlegen(&basis);
    veroeffentlichen(&basis, &werk, ed, "# leer\n", None, "erster Stand");
    git(&basis, &basis, &["clone", "-q", "origin.git", "klon"]);
    let klon = basis.join("klon");
    // Ohne Tags beim gewoehnlichen Abruf: So haengt jede Pruefung am
    // ausdruecklichen Abruf des Freigabe-Tags und nicht daran, dass git
    // Tags von selbst mitnimmt (Gegenprobe vom 2026-12-04).
    git(&basis, &klon, &["config", "remote.origin.tagOpt", "--no-tags"]);

    // Uebergang: leere PQ-Liste im bisherigen Stand, laut ungeprueft.
    veroeffentlichen(&basis, &werk, ed, &pq, None, "Satz eingetragen");
    let (ok, text) = holen_und_pruefen(sh, &basis, &klon, pruefer);
    assert!(ok && text.contains("kein quantensicherer"), "Uebergang ({text})");

    // Freigegeben, Tag erst nach dem Abruf: herein.
    veroeffentlichen(&basis, &werk, ed, &pq, None, "freigegeben");
    git(&basis, &klon, &["fetch", "-q", "origin"]);
    freigeben(&basis, &werk, &haupt);
    let (ok, text) = holen_und_pruefen(sh, &basis, &klon, pruefer);
    assert!(ok && text.contains("Quantensichere Freigabe: haupt"), "freigegeben ({text})");

    // Ohne Tag: draussen.
    veroeffentlichen(&basis, &werk, ed, &pq, None, "ohne Tag");
    let (ok, text) = holen_und_pruefen(sh, &basis, &klon, pruefer);
    assert!(!ok && text.contains("kein Freigabe-Tag"), "ohne Tag ({text})");

    // Fremder Satz: draussen.
    veroeffentlichen(&basis, &werk, ed, &pq, None, "fremd");
    freigeben(&basis, &werk, &satz("haupt", 2));
    let (ok, text) = holen_und_pruefen(sh, &basis, &klon, pruefer);
    assert!(!ok && text.contains("UNGUELTIG"), "fremder Satz ({text})");

    // Pruefer fehlt: draussen; Gegenprobe mit Pruefer: herein.
    veroeffentlichen(&basis, &werk, ed, &pq, None, "ohne Pruefer");
    freigeben(&basis, &werk, &haupt);
    let (ok, _) = holen_und_pruefen(sh, &basis, &klon, &basis.join("gibt-es-nicht.exe"));
    assert!(!ok, "ohne Pruefer darf nichts herein");
    let (ok, text) = holen_und_pruefen(sh, &basis, &klon, pruefer);
    assert!(ok, "Gegenprobe mit Pruefer ({text})");

    let _ = std::fs::remove_dir_all(&basis);
}
