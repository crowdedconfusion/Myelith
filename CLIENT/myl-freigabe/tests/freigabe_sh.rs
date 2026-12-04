//! **`SYSTEM/install/freigabe.sh` mit allen drei Beinen**, gegen echte
//! Repositorien, so gefahren, wie die Installationsskripte die Funktion
//! einbinden. Der Pruefer ist das gerade gebaute Programm dieser Kiste
//! (`MYL_FREIGABE_PRUEFER`).
//!
//! ⚠️ Braucht `git`, `ssh-keygen` und `sh`; fehlt eines, sagt die Probe es
//! und laesst aus. Unter Windows prueft dasselbe `tests/freigabe_ps1.rs`.

#![cfg(unix)]

mod gemeinsam;

use std::path::Path;
use std::process::Command;

use gemeinsam::*;

fn wurzel() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("Wurzel")
}

fn holen_und_pruefen(basis: &Path, klon: &Path) -> (bool, String) {
    git(basis, klon, &["fetch", "-q", "origin"]);
    let skript = wurzel().join("SYSTEM/install/freigabe.sh");
    let o = Command::new("sh")
        .arg("-c")
        .arg(format!(". '{}'; freigabe_pruefen FETCH_HEAD", skript.display()))
        .current_dir(klon)
        .env("GIT_CONFIG_GLOBAL", ohne_einrichtung(basis))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("MYL_FREIGABE_PRUEFER", env!("CARGO_BIN_EXE_myl-freigabe"))
        .output()
        .expect("sh");
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    if o.status.success() {
        git(basis, klon, &["merge", "--ff-only", "-q", "FETCH_HEAD"]);
    }
    (o.status.success(), text)
}

fn ed_zeile(name: &str, pub_datei: &Path) -> String {
    let k = std::fs::read_to_string(pub_datei).unwrap();
    let mut t = k.split_whitespace();
    format!("{name} namespaces=\"git\" {} {}\n", t.next().unwrap(), t.next().unwrap())
}

#[test]
fn ein_stand_kommt_nur_mit_allen_drei_signaturen_herein() {
    for w in ["git", "ssh-keygen"] {
        if !werkzeug_da(w) {
            eprintln!("⚠️ {w} fehlt, Probe ausgelassen");
            return;
        }
    }
    let basis = ordner("sh");
    let o = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", "a", "-f"]).arg(basis.join("a")).output().unwrap();
    assert!(o.status.success());
    let ed_key = basis.join("a");
    let ed = format!("# Ed25519\n{}", ed_zeile("freigabe-a", &basis.join("a.pub")));
    let haupt = satz("haupt", 1);
    let fremd = satz("haupt", 2);
    let pq = format!("# PQ\n{}", haupt.listenzeilen());
    let leer = "# PQ, noch leer\n";

    let werk = anlegen(&basis);
    veroeffentlichen(&basis, &werk, &ed, leer, Some(&ed_key), "erster Stand");
    git(&basis, &basis, &["clone", "-q", "origin.git", "klon"]);
    let klon = basis.join("klon");
    // Ohne Tags beim gewoehnlichen Abruf: So haengt jede Pruefung am
    // ausdruecklichen Abruf des Freigabe-Tags und nicht daran, dass git
    // Tags von selbst mitnimmt (Gegenprobe vom 2026-12-04).
    git(&basis, &klon, &["config", "remote.origin.tagOpt", "--no-tags"]);

    // 1. Uebergang: Die PQ-Liste des bisherigen Stands ist leer. Der Stand,
    //    der den Satz eintraegt, kommt mit Ed25519 allein herein, laut.
    veroeffentlichen(&basis, &werk, &ed, &pq, Some(&ed_key), "PQ-Satz eingetragen");
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(ok && text.contains("kein quantensicherer"), "Uebergang ({text})");

    // 2. Ab jetzt ist die PQ-Liste Pflicht. Alle drei: herein. Der Tag kommt
    //    erst nach dem Abruf des Commits auf den Server; die Pruefung holt
    //    ihn selbst.
    veroeffentlichen(&basis, &werk, &ed, &pq, Some(&ed_key), "alle drei");
    git(&basis, &klon, &["fetch", "-q", "origin"]);
    freigeben(&basis, &werk, &haupt);
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(ok && text.contains("Quantensichere Freigabe: haupt"), "alle drei ({text})");

    // 3. Ed25519 da, kein Tag: draussen.
    veroeffentlichen(&basis, &werk, &ed, &pq, Some(&ed_key), "ohne Tag");
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(!ok && text.contains("kein Freigabe-Tag"), "ohne Tag ({text})");

    // 4. Tag von einem Satz, der nicht in der Liste steht (gleicher Name):
    //    draussen.
    veroeffentlichen(&basis, &werk, &ed, &pq, Some(&ed_key), "fremder Satz");
    freigeben(&basis, &werk, &fremd);
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(!ok && text.contains("UNGUELTIG"), "fremder Satz ({text})");

    // 5. PQ gueltig, aber ohne Ed25519: draussen. Kein Bein ersetzt ein
    //    anderes.
    veroeffentlichen(&basis, &werk, &ed, &pq, None, "ohne Ed25519");
    freigeben(&basis, &werk, &haupt);
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(!ok && text.contains("keine gueltige Signatur eines Freigabeschluessels"), "ohne Ed25519 ({text})");

    // 6. Der neue Stand traegt seinen eigenen Satz ein und gibt sich damit
    //    frei: draussen, denn es gilt die Liste des bisherigen Stands.
    let pq_fremd = format!("# PQ\n{}", satz("fremd", 4).listenzeilen());
    veroeffentlichen(&basis, &werk, &ed, &pq_fremd, Some(&ed_key), "fremder Satz traegt sich ein");
    freigeben(&basis, &werk, &satz("fremd", 4));
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(!ok && text.contains("nicht beide Signaturen"), "Selbstbeglaubigung ({text})");

    // 7. Der Pruefer laesst sich nicht bauen (der Klon hat die Kiste nicht):
    //    draussen, nicht durchgewunken.
    veroeffentlichen(&basis, &werk, &ed, &pq, Some(&ed_key), "ohne Pruefer");
    freigeben(&basis, &werk, &haupt);
    git(&basis, &klon, &["fetch", "-q", "origin"]);
    let skript = wurzel().join("SYSTEM/install/freigabe.sh");
    let o = Command::new("sh")
        .arg("-c")
        .arg(format!(". '{}'; freigabe_pruefen FETCH_HEAD", skript.display()))
        .current_dir(&klon)
        .env("GIT_CONFIG_GLOBAL", ohne_einrichtung(&basis))
        .env_remove("MYL_FREIGABE_PRUEFER")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(!o.status.success() && text.contains("liess sich nicht bauen"), "ohne Pruefer darf nichts herein ({text})");

    // Gegenprobe zu 7: Mit dem Pruefer kommt derselbe Stand herein. Der Fall
    // prueft also wirklich den Pruefer und nicht etwas anderes.
    let (ok, text) = holen_und_pruefen(&basis, &klon);
    assert!(ok, "Gegenprobe mit Pruefer ({text})");

    let _ = std::fs::remove_dir_all(&basis);
}
