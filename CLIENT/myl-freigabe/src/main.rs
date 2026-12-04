//! `myl-freigabe`: Schluessel anlegen, einen Stand freigeben, einen Stand
//! pruefen. Die Pruefung ruft `SYSTEM/install/freigabe.sh` (und das
//! Gegenstueck fuer Windows) **aus dem bisherigen Stand** auf; das Signieren
//! macht der Mensch, der freigibt, in seinem Terminal.

use std::path::Path;
use std::process::ExitCode;

use myl_freigabe as f;
use zeroize::Zeroizing;

const HILFE: &str = "\
myl-freigabe: die quantensichere Haelfte der Freigabe (ML-DSA-87 und SLH-DSA-SHAKE-256s)

  myl-freigabe schluessel <name> <geheimdatei>   neuen Satz anlegen, Listenzeilen ausgeben
  myl-freigabe oeffentlich <geheimdatei>         Listenzeilen eines Satzes ausgeben
  myl-freigabe signieren <geheimdatei> [commit]  Tag freigabe/<commit> anlegen (Standard HEAD)
  myl-freigabe pruefen <liste> <commit>          Freigabe eines Stands pruefen (0: gilt)
  myl-freigabe summe [commit]                    Baumsumme eines Stands ausgeben

Gearbeitet wird im git-Klon des Arbeitsverzeichnisses.";

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    let hier = Path::new(".");
    let r = match a[..] {
        ["schluessel", name, datei] => schluessel(name, Path::new(datei)),
        ["oeffentlich", datei] => oeffentlich(Path::new(datei)),
        ["signieren", datei] => signieren(hier, Path::new(datei), "HEAD"),
        ["signieren", datei, bezug] => signieren(hier, Path::new(datei), bezug),
        ["pruefen", liste, bezug] => pruefen(hier, Path::new(liste), bezug),
        ["summe"] => summe(hier, "HEAD"),
        ["summe", bezug] => summe(hier, bezug),
        ["--hilfe"] | ["-h"] | ["--help"] => {
            println!("{HILFE}");
            Ok(())
        }
        _ => Err(format!("unbekannter Aufruf\n\n{HILFE}")),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("myl-freigabe: {e}");
            ExitCode::FAILURE
        }
    }
}

fn schluessel(name: &str, datei: &Path) -> Result<(), String> {
    if datei.exists() {
        return Err(format!("{} gibt es schon; nichts ueberschrieben", datei.display()));
    }
    let p1 = passphrase(&format!("Neue Passphrase fuer {name} (mindestens {} Zeichen): ", f::PASSPHRASE_MINDESTENS))?;
    if p1.chars().count() < f::PASSPHRASE_MINDESTENS {
        return Err("Passphrase zu kurz".into());
    }
    let p2 = passphrase("Noch einmal: ")?;
    if *p1 != *p2 {
        return Err("die beiden Eingaben unterscheiden sich".into());
    }
    let g = f::Geheimnis::erzeugen(name)?;
    let inhalt = g.verschluesseln(p1.as_bytes())?;
    schreiben_neu(datei, &inhalt)?;
    // Gegenprobe: Was geschrieben ist, laesst sich mit derselben
    // Passphrase wieder oeffnen und ergibt dieselben Schluessel.
    let zurueck = f::Geheimnis::entschluesseln(&std::fs::read(datei).map_err(|e| e.to_string())?, p1.as_bytes())?;
    if zurueck.listenzeilen() != g.listenzeilen() {
        return Err("Gegenprobe der Geheimnisdatei scheiterte".into());
    }
    eprintln!("Geheimnis geschrieben: {}", datei.display());
    eprintln!("Diese Zeilen gehoeren nach {}:", f::LISTE_IM_STAND);
    print!("{}", g.listenzeilen());
    Ok(())
}

fn oeffentlich(datei: &Path) -> Result<(), String> {
    let g = oeffnen(datei)?;
    print!("{}", g.listenzeilen());
    Ok(())
}

fn signieren(repo: &Path, datei: &Path, bezug: &str) -> Result<(), String> {
    let commit = f::commit_aufloesen(repo, bezug)?;
    // Erst die Liste des Stands: Ein Satz, der dort nicht steht, gibt nichts
    // frei, und das soll hier auffallen und nicht beim Klienten.
    let liste_text = git_show(repo, &commit, f::LISTE_IM_STAND)?;
    let liste = f::liste_lesen(&liste_text)?;
    let g = oeffnen(datei)?;
    if !liste.iter().any(|s| s.name == g.name) {
        return Err(format!("{} steht nicht in {} des Stands {commit}", g.name, f::LISTE_IM_STAND));
    }
    eprintln!("Baumsumme von {commit} ...");
    let summe = f::baumsumme(repo, &commit)?;
    eprintln!("Signieren (SLH-DSA braucht einige Sekunden) ...");
    let sig = g.signieren(&f::botschaft(&commit, &summe))?;
    let block = f::block_schreiben(&commit, &summe, &[sig]);
    // Gegenprobe vor dem Anlegen: genau die Pruefung, die ein Klient faehrt.
    let name = f::pruefen(&liste, &block, &commit, &summe)?;
    f::tag_anlegen(repo, &commit, &block)?;
    let wieder = f::stand_pruefen(repo, &liste_text, &commit)?;
    eprintln!("Freigegeben mit {name}, Gegenprobe ueber den Tag: {wieder}");
    println!("{}", f::tag_name(&commit));
    Ok(())
}

fn pruefen(repo: &Path, liste: &Path, bezug: &str) -> Result<(), String> {
    let text = std::fs::read(liste).map_err(|e| format!("{}: {e}", liste.display()))?;
    if text.len() > f::TEXT_HOECHSTENS {
        return Err("Schluesselliste zu gross".into());
    }
    let text = String::from_utf8(text).map_err(|_| "Schluesselliste ist kein UTF-8")?;
    let name = f::stand_pruefen(repo, &text, bezug)?;
    println!("Freigabe gueltig: {name} ({} und {})", f::ML_DSA, f::SLH_DSA);
    Ok(())
}

fn summe(repo: &Path, bezug: &str) -> Result<(), String> {
    let commit = f::commit_aufloesen(repo, bezug)?;
    println!("{}", f::hex(&f::baumsumme(repo, &commit)?));
    Ok(())
}

fn git_show(repo: &Path, commit: &str, pfad: &str) -> Result<String, String> {
    let o = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["show", &format!("{commit}:{pfad}")])
        .output()
        .map_err(|e| format!("git nicht startbar: {e}"))?;
    if !o.status.success() {
        return Err(format!("{pfad} fehlt im Stand {commit}"));
    }
    String::from_utf8(o.stdout).map_err(|_| format!("{pfad} ist kein UTF-8"))
}

fn oeffnen(datei: &Path) -> Result<f::Geheimnis, String> {
    let inhalt = std::fs::read(datei).map_err(|e| format!("{}: {e}", datei.display()))?;
    let p = passphrase(&format!("Passphrase fuer {}: ", datei.display()))?;
    f::Geheimnis::entschluesseln(&inhalt, p.as_bytes())
}

/// Nur fuer den Eigentuemer lesbar, und nie ueber eine bestehende Datei.
fn schreiben_neu(datei: &Path, inhalt: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut d = o.open(datei).map_err(|e| format!("{}: {e}", datei.display()))?;
    d.write_all(inhalt).and_then(|_| d.sync_all()).map_err(|e| format!("{}: {e}", datei.display()))
}

/// ⚑ **Vom Terminal, ohne Echo, nie aus einer Umgebungsvariablen.** Eine
/// Variable landet in Startdateien und Prozesslisten; die Passphrase soll
/// nur im Kopf des Menschen und im Speicher dieses Prozesses stehen.
#[cfg(unix)]
fn passphrase(frage: &str) -> Result<Zeroizing<String>, String> {
    use std::io::{BufRead, Write};
    let tty = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").map_err(|_| "kein Terminal fuer die Passphrase")?;
    let stty = |arg: &str| {
        std::fs::File::open("/dev/tty").ok().map(|t| std::process::Command::new("stty").arg(arg).stdin(t).status())
    };
    (&tty).write_all(frage.as_bytes()).map_err(|e| e.to_string())?;
    stty("-echo");
    let mut zeile = Zeroizing::new(String::new());
    let r = std::io::BufReader::new(&tty).read_line(&mut zeile);
    stty("echo");
    let _ = (&tty).write_all(b"\n");
    r.map_err(|e| e.to_string())?;
    let ohne: String = zeile.trim_end_matches(['\n', '\r']).to_string();
    Ok(Zeroizing::new(ohne))
}

#[cfg(not(unix))]
fn passphrase(_frage: &str) -> Result<Zeroizing<String>, String> {
    Err("Signieren und Schluessel nur unter macOS und Linux; pruefen geht ueberall".into())
}

