//! Gemeinsame Werkzeuge der Proben: echte Repositorien, ein Herausgeber,
//! ein `origin`, ein Klon.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use myl_freigabe as f;

/// Eine leere Datei als globale git-Einrichtung: nichts aus der Einrichtung
/// des Rechners (etwa eine Signatur je Commit mit Passphrase).
pub fn ohne_einrichtung(basis: &Path) -> PathBuf {
    let p = basis.join("gitconfig-leer");
    if !p.exists() {
        std::fs::write(&p, "").unwrap();
    }
    p
}

pub fn git(basis: &Path, ort: &Path, args: &[&str]) -> Output {
    let o = Command::new("git")
        .args(args)
        .current_dir(ort)
        .env("GIT_CONFIG_GLOBAL", ohne_einrichtung(basis))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    o
}

/// Ein frischer Ordner unter dem Temp-Ordner des Laufs.
pub fn ordner(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("myl-freigabe-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn werkzeug_da(w: &str) -> bool {
    Command::new(w).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
        || Command::new(w).arg("-?").output().is_ok()
}

/// `origin.git` (nackt), `werk` mit Identitaet und `origin`.
pub fn anlegen(basis: &Path) -> PathBuf {
    git(basis, basis, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(basis, basis, &["init", "-q", "-b", "main", "werk"]);
    let werk = basis.join("werk");
    git(basis, &werk, &["config", "user.name", "Probe"]);
    git(basis, &werk, &["config", "user.email", "probe@beispiel.invalid"]);
    git(basis, &werk, &["remote", "add", "origin", basis.join("origin.git").to_str().unwrap()]);
    werk
}

/// Schreibt die beiden Listen und einen Stand, committet (wahlweise mit
/// Ed25519 signiert) und schiebt nach `origin`.
pub fn veroeffentlichen(basis: &Path, werk: &Path, ed: &str, pq: &str, signiert_mit: Option<&Path>, nachricht: &str) -> String {
    let d = werk.join("SYSTEM/install");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("freigabeschluessel"), ed).unwrap();
    std::fs::write(d.join("freigabeschluessel-pq"), pq).unwrap();
    std::fs::write(werk.join("stand.txt"), nachricht).unwrap();
    git(basis, werk, &["add", "-A"]);
    match signiert_mit {
        Some(k) => {
            let k = k.to_str().unwrap();
            git(basis, werk, &["-c", "gpg.format=ssh", "-c", &format!("user.signingkey={k}"), "commit", "-q", "-S", "-m", nachricht]);
        }
        None => {
            git(basis, werk, &["commit", "-q", "-m", nachricht]);
        }
    }
    git(basis, werk, &["push", "-q", "origin", "HEAD:main"]);
    f::commit_aufloesen(werk, "HEAD").unwrap()
}

/// Gibt `HEAD` im Werk mit einem Satz frei und schiebt den Tag.
pub fn freigeben(basis: &Path, werk: &Path, g: &f::Geheimnis) {
    let c = f::commit_aufloesen(werk, "HEAD").unwrap();
    let s = f::baumsumme(werk, &c).unwrap();
    let sig = g.signieren(&f::botschaft(&c, &s)).unwrap();
    f::tag_anlegen(werk, &c, &f::block_schreiben(&c, &s, &[sig])).unwrap();
    git(basis, werk, &["push", "-q", "origin", &f::tag_name(&c)]);
}

pub fn satz(name: &str, b: u8) -> f::Geheimnis {
    f::Geheimnis::aus_saat(name, [b; 128])
}
