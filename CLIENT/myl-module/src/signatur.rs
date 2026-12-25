//! **Signierte Module**: Schluessel, Signieren, Pruefen, Vertrauensliste
//! und Rollback-Sperre.
//!
//! Signiert wird die Beschreibung (`modul.json`) **als Bytes**, nicht neu
//! serialisiert, und sie enthaelt die SHA-256 jeder Datei des Moduls.
//! Signiert wird ueber [`DOMAENE`] und diese Bytes; die Domaene verhindert,
//! dass eine Signatur fuer etwas anderes als eine Modulbeschreibung gilt.
//!
//! # ⚑ Zwei Signaturen, beide Pflicht (v2, seit 2026-12-04)
//!
//! ML-DSA-87 (FIPS 204, Gitter) **und** SLH-DSA-SHAKE-256s (FIPS 205, allein
//! Hashfunktionen), im Kontext [`KONTEXT`]; der Baustein ist derselbe wie
//! bei der Freigabe eines Stands (`myl_freigabe::Doppelschluessel`). Bis
//! hierher war es Ed25519. Anlass: Die Warnung von NSA, CISA und ONCD vom
//! 2026-12-02 vor Entdeckungen gegen eingesetzte Kryptografie nennt EdDSA
//! ausdruecklich. Eine Faelschung muss jetzt Gitter und Hash zugleich
//! brechen. Ed25519 bleibt nicht als drittes Bein: Es kostete einen dritten
//! Schluessel je Autor und schuetzte nur, solange es nicht gebrochen ist,
//! und genau das steht in Frage.
//!
//! ⚠️ Ein Modul mit einer Signatur v1 (Ed25519) startet nicht mehr; es muss
//! neu signiert werden, und seine Vertrauenszeile bekommt den neuen
//! Schluessel.
//!
//! # ⚑ Was die Pruefung abwehrt
//!
//! - **Veraenderte Dateien**: jede Datei gegen ihre Pruefsumme.
//! - **Dazugelegte Dateien und symbolische Verweise**: Eine Datei, die
//!   nicht in der Beschreibung steht, laesst das Modul nicht laden; ein
//!   Verweis koennte aus dem Ordner hinauszeigen und wird nie gefolgt.
//! - **Fehlende Dateien und gemischte Fassungen**: Die Liste muss genau
//!   aufgehen.
//! - **Rollback**: Eine kleinere Version als die zuletzt gestartete wird
//!   abgelehnt ([`Versionsstand`]).
//! - **Ein Tausch zwischen Pruefen und Ausfuehren**: Das Programm wird
//!   einmal gelesen, an diesen Bytes geprueft, und genau diese Bytes gibt
//!   [`Geprueft::programm`] zurueck; der Wirt fuehrt sie aus einer eigenen
//!   Kopie aus.
//! - **Ein gestohlener Schluessel**: Widerruf in der Vertrauensliste.
//!
//! ⚠️ **Was sie nicht abwehrt**: ein Angreifer, der die Vertrauensliste
//! oder die Konsole selbst aendern kann. Wer das kann, hat die Rechte des
//! Nutzers schon.

use crate::beschreibung::{version_vergleichen, Beschreibung, Laufzeit};
use myl_freigabe::{Doppelschluessel, Geheimnis, ML_DSA_SIG_LEN, SLH_DSA_SIG_LEN};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Vorangestellt vor jeder signierten Beschreibung.
pub const DOMAENE: &[u8] = b"myelith-modul-v2\0";

/// Kontext nach FIPS 204 und 205: trennt Modulsignaturen von Freigaben.
pub const KONTEXT: &[u8] = b"myelith-modul";

/// Das Verfahren in der Signaturdatei.
pub const VERFAHREN: &str = "ml-dsa-87+slh-dsa-shake-256s";

/// So gross darf eine Beschreibung hoechstens sein.
pub const BESCHREIBUNG_HOECHSTENS: u64 = 1 << 20;

/// So viele Dateien und so viele Bytes darf ein Modul ausserhalb seiner
/// veraenderlichen Ordner hoechstens haben.
pub const DATEIEN_HOECHSTENS: usize = 20_000;
pub const BYTES_HOECHSTENS: u64 = 2 << 30;

/// Dateien, die das Betriebssystem von selbst anlegt und die nie gelesen
/// werden; sie zaehlen nicht als dazugelegt.
const SYSTEMDATEIEN: [&str; 1] = [".DS_Store"];

/// **Die Signaturdatei** (`modul.sig`), v2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signaturdatei {
    /// Immer [`VERFAHREN`].
    pub verfahren: String,
    /// Der oeffentliche Doppelschluessel, Hex (ML-DSA-87, dann SLH-DSA).
    pub schluessel: String,
    /// Die ML-DSA-87-Signatur, Hex.
    pub ml_dsa: String,
    /// Die SLH-DSA-SHAKE-256s-Signatur, Hex.
    pub slh_dsa: String,
}

/// **Ein vertrauter Schluessel.**
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vertrauter {
    /// Wer es ist, zur Anzeige.
    pub name: String,
    /// Der oeffentliche Doppelschluessel, Hex.
    pub oeffentlich: String,
    /// ⛔️ Ob Module dieses Schluessels **nativ** laufen duerfen, also ohne
    /// Abschottung.
    #[serde(default)]
    pub nativ: bool,
    /// Widerrufen: Kein Modul dieses Schluessels startet mehr.
    #[serde(default)]
    pub widerrufen: bool,
}

/// **Die Vertrauensliste** (`vertrauen.json` im Ordner der Einstellungen).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vertrauensliste {
    #[serde(default)]
    pub schluessel: Vec<Vertrauter>,
    /// ⚑ **Unsignierte Module starten, solange das an ist** (Vorgabe seit
    /// 2026-12-22, Entscheidung des Projektinhabers): Module sind nicht
    /// versioniert und werden von ihren Nutzern selbst gebaut; eine Pflicht zur
    /// Signatur hinderte sie nur. Signiert sein muessen erst verteilte Module,
    /// etwa aus einem kuenftigen Modulstore; dann steht hier `false`. Eine
    /// Signatur, die da ist, gilt weiter: Passt sie nicht, startet das Modul
    /// nicht (sie zu entfernen ist eine bewusste Handlung).
    #[serde(default = "ja")]
    pub unsignierte_erlauben: bool,
}

fn ja() -> bool {
    true
}

impl Default for Vertrauensliste {
    fn default() -> Self {
        Self { schluessel: Vec::new(), unsignierte_erlauben: true }
    }
}

impl Vertrauensliste {
    /// Liest sie; fehlt die Datei, ist sie leer (dann starten nur unsignierte
    /// Module, siehe [`Self::unsignierte_erlauben`]).
    pub fn lesen(pfad: &Path) -> Result<Self, String> {
        match std::fs::read(pfad) {
            Ok(b) => serde_json::from_slice(&b).map_err(|f| format!("{}: {f}", pfad.display())),
            Err(f) if f.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(f) => Err(format!("{}: {f}", pfad.display())),
        }
    }

    pub fn schreiben(&self, pfad: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|f| f.to_string())?;
        schreiben_atomar(pfad, text.as_bytes(), false)
    }
}

/// **Die hoechste je gestartete Version je Modul** (`versionen.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Versionsstand {
    #[serde(default)]
    pub module: BTreeMap<String, String>,
}

impl Versionsstand {
    pub fn lesen(pfad: &Path) -> Self {
        std::fs::read(pfad).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Merkt sich die Version, wenn sie hoeher ist als die gemerkte.
    pub fn merken(&mut self, name: &str, version: &str) -> bool {
        let hoeher = self.module.get(name).is_none_or(|alt| version_vergleichen(version, alt) == Some(std::cmp::Ordering::Greater));
        if hoeher {
            self.module.insert(name.to_string(), version.to_string());
        }
        hoeher
    }

    pub fn schreiben(&self, pfad: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|f| f.to_string())?;
        schreiben_atomar(pfad, text.as_bytes(), false)
    }
}

/// **Ein geprueftes Modul**: was die Konsole danach braucht.
#[derive(Debug, Clone)]
pub struct Geprueft {
    pub ordner: PathBuf,
    pub beschreibung: Beschreibung,
    /// Der Name des Schluessels aus der Vertrauensliste; bei einem
    /// unsignierten Modul [`UNSIGNIERT`].
    pub signiert_von: String,
    /// Ob eine Signatur gilt (sonst lief es als unsigniertes Modul durch).
    pub signiert: bool,
    /// Das Programm, genau die gepruefen Bytes.
    pub programm: Vec<u8>,
    /// SHA-256 des Programms, Hex (fuer den Zwischenspeicher des Wirts).
    pub programm_hash: String,
}

/// So heisst der Unterzeichner eines unsignierten Moduls.
pub const UNSIGNIERT: &str = "unsigniert";

fn geheimnis(geheim_hex: &str) -> Result<Geheimnis, String> {
    Geheimnis::aus_saat_hex("modul", geheim_hex).map_err(|f| format!("geheimer Schluessel: {f}"))
}

fn doppelschluessel(hex_text: &str) -> Result<Doppelschluessel, String> {
    let b = hex::decode(hex_text.trim()).map_err(|_| "kein Hex".to_string())?;
    Doppelschluessel::aus_bytes(&b)
}

/// **Erzeugt ein Schluesselpaar**: (geheim, oeffentlich), beide als Hex.
/// Geheim ist die Saat beider Verfahren (128 Byte), oeffentlich der
/// Doppelschluessel (2 656 Byte).
pub fn schluessel_erzeugen() -> Result<(String, String), String> {
    let g = Geheimnis::erzeugen("modul")?;
    Ok((g.saat_hex().to_string(), hex::encode(g.oeffentlich().bytes())))
}

/// Der oeffentliche Schluessel zu einem geheimen (beide Hex).
pub fn oeffentlich_zu(geheim: &str) -> Result<String, String> {
    Ok(hex::encode(geheimnis(geheim)?.oeffentlich().bytes()))
}

/// **Schreibt eine Datei in einem Zug**: erst daneben, dann umbenannt;
/// `geheim` heisst nur fuer den Besitzer lesbar (Unix).
pub fn schreiben_atomar(pfad: &Path, inhalt: &[u8], geheim: bool) -> Result<(), String> {
    if let Some(o) = pfad.parent() {
        std::fs::create_dir_all(o).map_err(|f| format!("{}: {f}", o.display()))?;
    }
    let tmp = pfad.with_extension("unfertig");
    // 📌 Fund 607 (2026-10-23): Hier stand `fs::write` und danach `chmod
    //    0600`; dazwischen lag das Geheimnis mit den Vorgaberechten da. Jetzt
    //    frisch angelegt und mit `0600` ab dem ersten Byte. Das Gegenstueck
    //    fuer die Kisten des Netzes ist `myl_types::geheimdatei`.
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(f) if f.kind() == std::io::ErrorKind::NotFound => {}
        Err(f) => return Err(format!("{}: {f}", tmp.display())),
    }
    let mut opt = std::fs::OpenOptions::new();
    opt.write(true).create_new(true);
    #[cfg(unix)]
    if geheim {
        use std::os::unix::fs::OpenOptionsExt;
        opt.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = geheim;
    {
        use std::io::Write;
        let mut datei = opt.open(&tmp).map_err(|f| format!("{}: {f}", tmp.display()))?;
        datei.write_all(inhalt).and_then(|()| datei.sync_all()).map_err(|f| format!("{}: {f}", tmp.display()))?;
    }
    std::fs::rename(&tmp, pfad).map_err(|f| format!("{}: {f}", pfad.display()))
}

/// **Alle Dateien eines Modulordners** ausser Beschreibung, Signatur,
/// Systemdateien und den veraenderlichen Ordnern, mit ihren Bytes gelesen.
/// Ein symbolischer Verweis ist ein Fehler.
fn dateien_lesen(ordner: &Path, veraenderlich: &dyn Fn(&str) -> bool, mut je: impl FnMut(&str, &[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut offen = vec![(ordner.to_path_buf(), String::new())];
    let (mut anzahl, mut bytes) = (0usize, 0u64);
    while let Some((o, rel)) = offen.pop() {
        let mut eintraege: Vec<std::fs::DirEntry> = std::fs::read_dir(&o).map_err(|f| format!("{}: {f}", o.display()))?.filter_map(Result::ok).collect();
        eintraege.sort_by_key(|e| e.file_name());
        for e in eintraege {
            let name = e.file_name().to_string_lossy().to_string();
            let p = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if rel.is_empty() && (name == crate::BESCHREIBUNG || name == crate::SIGNATUR) {
                continue;
            }
            if SYSTEMDATEIEN.contains(&name.as_str()) || veraenderlich(&p) {
                continue;
            }
            let art = std::fs::symlink_metadata(e.path()).map_err(|f| format!("{p}: {f}"))?;
            if art.file_type().is_symlink() {
                return Err(format!("{p} ist ein symbolischer Verweis; im Modul nicht erlaubt"));
            }
            if art.is_dir() {
                offen.push((e.path(), p));
                continue;
            }
            anzahl += 1;
            bytes += art.len();
            if anzahl > DATEIEN_HOECHSTENS || bytes > BYTES_HOECHSTENS {
                return Err(format!("zu viele Dateien oder Bytes (hoechstens {DATEIEN_HOECHSTENS} und {BYTES_HOECHSTENS})"));
            }
            let inhalt = std::fs::read(e.path()).map_err(|f| format!("{p}: {f}"))?;
            je(&p, &inhalt)?;
        }
    }
    Ok(())
}

fn sha256_hex(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

/// **Signiert einen Modulordner**: traegt die Pruefsummen aller Dateien in
/// die Beschreibung ein, schreibt sie und die Signatur. Die Beschreibung
/// muss vorher stimmen (ausser `dateien`, das hier entsteht).
pub fn signieren(ordner: &Path, geheim_hex: &str) -> Result<Beschreibung, String> {
    let (b, text) = mit_dateien(ordner)?;
    let g = geheimnis(geheim_hex)?;
    let mut nachricht = DOMAENE.to_vec();
    nachricht.extend_from_slice(&text);
    let s = g.signieren_im(KONTEXT, &nachricht)?;
    let sig = Signaturdatei {
        verfahren: VERFAHREN.to_string(),
        schluessel: hex::encode(g.oeffentlich().bytes()),
        ml_dsa: hex::encode(&s.ml),
        slh_dsa: hex::encode(&s.slh),
    };
    schreiben_atomar(&ordner.join(crate::BESCHREIBUNG), &text, false)?;
    schreiben_atomar(&ordner.join(crate::SIGNATUR), serde_json::to_string_pretty(&sig).map_err(|f| f.to_string())?.as_bytes(), false)?;
    Ok(b)
}

/// **Beschreibt einen Modulordner ohne Schluessel**: traegt die Pruefsummen
/// aller Dateien ein (so faellt auch bei einem unsignierten Modul auf, wenn
/// eine Datei fehlt, dazukommt oder sich aendert) und entfernt eine alte
/// Signatur, die nicht mehr passen kann.
pub fn beschreiben(ordner: &Path) -> Result<Beschreibung, String> {
    let (b, text) = mit_dateien(ordner)?;
    schreiben_atomar(&ordner.join(crate::BESCHREIBUNG), &text, false)?;
    match std::fs::remove_file(ordner.join(crate::SIGNATUR)) {
        Ok(()) => {}
        Err(f) if f.kind() == std::io::ErrorKind::NotFound => {}
        Err(f) => return Err(format!("{}: {f}", crate::SIGNATUR)),
    }
    Ok(b)
}

/// Die Beschreibung mit den Pruefsummen aller Dateien, gelesen wie beim
/// Pruefen, und ihr Text.
fn mit_dateien(ordner: &Path) -> Result<(Beschreibung, Vec<u8>), String> {
    let roh = std::fs::read(ordner.join(crate::BESCHREIBUNG)).map_err(|f| format!("{}: {f}", crate::BESCHREIBUNG))?;
    let mut b: Beschreibung = serde_json::from_slice(&roh).map_err(|f| format!("{}: {f}", crate::BESCHREIBUNG))?;
    let mut dateien = BTreeMap::new();
    let v = b.clone();
    dateien_lesen(ordner, &|p| v.ist_veraenderlich(p), |p, inhalt| {
        dateien.insert(p.to_string(), sha256_hex(inhalt));
        Ok(())
    })?;
    b.dateien = dateien;
    if let Some(p) = b.programm_hier().filter(|p| !b.dateien.contains_key(*p)) {
        return Err(format!("Das Programm {p} fehlt im Ordner"));
    }
    let text = serde_json::to_vec_pretty(&b).map_err(|f| f.to_string())?;
    // Gelesen wird wie beim Pruefen, damit nichts entsteht, was nicht laedt.
    let b = Beschreibung::lesen(&text)?;
    Ok((b, text))
}

/// **Prueft einen Modulordner** gegen die Vertrauensliste und den
/// Versionsstand. Erst wenn alles stimmt, gibt es ein [`Geprueft`].
pub fn pruefen(ordner: &Path, vertrauen: &Vertrauensliste, versionen: &Versionsstand) -> Result<Geprueft, String> {
    let lies = |name: &str| -> Result<Vec<u8>, String> {
        let p = ordner.join(name);
        let m = std::fs::symlink_metadata(&p).map_err(|f| format!("{name}: {f}"))?;
        if m.file_type().is_symlink() || m.len() > BESCHREIBUNG_HOECHSTENS {
            return Err(format!("{name}: kein gewoehnliche Datei oder zu gross"));
        }
        std::fs::read(&p).map_err(|f| format!("{name}: {f}"))
    };
    let roh = lies(crate::BESCHREIBUNG)?;
    let ohne = std::fs::symlink_metadata(ordner.join(crate::SIGNATUR)).is_err_and(|f| f.kind() == std::io::ErrorKind::NotFound);
    if ohne && vertrauen.unsignierte_erlauben {
        return rest_pruefen(ordner, &roh, versionen, true, UNSIGNIERT, false);
    }
    let sig_roh = lies(crate::SIGNATUR).map_err(|f| {
        if ohne {
            "ohne Signatur startet kein Modul (unsignierte sind in der Vertrauensliste aus: unsignierte_erlauben)".to_string()
        } else {
            format!("ohne Signatur startet kein Modul ({f})")
        }
    })?;
    let sig: Signaturdatei = serde_json::from_slice(&sig_roh).map_err(|f| {
        // Das alte Format (v1, Ed25519) beim Namen nennen: Es ist kein
        // kaputtes Modul, sondern eines, das neu signiert werden muss.
        let alt = serde_json::from_slice::<serde_json::Value>(&sig_roh).ok().is_some_and(|v| v.get("signatur").is_some() && v.get("ml_dsa").is_none());
        if alt {
            format!("{}: Signatur im alten Format (Ed25519); das Modul muss mit einem quantensicheren Schluessel neu signiert werden", crate::SIGNATUR)
        } else {
            format!("{}: {f}", crate::SIGNATUR)
        }
    })?;
    if sig.verfahren != VERFAHREN {
        return Err(format!("{}: unbekanntes Verfahren {:?}", crate::SIGNATUR, crate::filter::eine_zeile(&sig.verfahren)));
    }
    // Zuerst der Schluessel: ein unbekannter oder widerrufener wird gar nicht erst geprueft.
    let wer = vertrauen
        .schluessel
        .iter()
        .find(|v| v.oeffentlich.trim().eq_ignore_ascii_case(sig.schluessel.trim()))
        .ok_or_else(|| "signiert mit einem Schluessel, der nicht in der Vertrauensliste steht".to_string())?;
    if wer.widerrufen {
        return Err(format!("der Schluessel von {} ist widerrufen", crate::filter::eine_zeile(&wer.name)));
    }
    let schluessel = doppelschluessel(&wer.oeffentlich).map_err(|f| format!("Vertrauensliste ({}): {f}", crate::filter::eine_zeile(&wer.name)))?;
    let ml = hex::decode(sig.ml_dsa.trim()).ok().filter(|v| v.len() == ML_DSA_SIG_LEN).ok_or("Signatur: ML-DSA-87 nicht 4 627 Bytes Hex")?;
    let slh = hex::decode(sig.slh_dsa.trim()).ok().filter(|v| v.len() == SLH_DSA_SIG_LEN).ok_or("Signatur: SLH-DSA nicht 29 792 Bytes Hex")?;
    let mut nachricht = DOMAENE.to_vec();
    nachricht.extend_from_slice(&roh);
    if !schluessel.gilt(KONTEXT, &nachricht, &ml, &slh) {
        return Err(format!(
            "die Signatur passt nicht zur Beschreibung (neu signieren, oder ohne Schluessel `myl-module beschreiben`, dann laeuft es als unsigniert, wenn die Vertrauensliste das erlaubt; {})",
            crate::SIGNATUR
        ));
    }
    // Ab hier ist die Beschreibung echt.
    rest_pruefen(ordner, &roh, versionen, wer.nativ, &wer.name, true)
}

/// **Der Rest der Pruefung**, signiert oder nicht: Protokoll, Erlaubnis fuer
/// native Module, Rueckfall auf eine aeltere Version, jede Datei gegen ihre
/// Pruefsumme. Ein unsigniertes Modul ohne Pruefsummen (von Hand, noch nicht
/// beschrieben) braucht nur sein Programm.
fn rest_pruefen(ordner: &Path, roh: &[u8], versionen: &Versionsstand, nativ_erlaubt: bool, wer: &str, signiert: bool) -> Result<Geprueft, String> {
    let b = Beschreibung::lesen(roh)?;
    if b.protokoll != crate::PROTOKOLL {
        return Err(format!("{} spricht Protokoll {}, die Konsole {}", b.name, b.protokoll, crate::PROTOKOLL));
    }
    if matches!(b.laufzeit, Laufzeit::Nativ { .. }) && !nativ_erlaubt {
        return Err(format!("{} ist nativ (ohne Abschottung), und der Schluessel von {} ist dafuer nicht freigegeben", b.name, crate::filter::eine_zeile(wer)));
    }
    if let Some(alt) = versionen.module.get(&b.name) {
        if version_vergleichen(&b.version, alt) == Some(std::cmp::Ordering::Less) {
            return Err(format!("{} {} ist aelter als die schon gestartete {alt}; abgelehnt", b.name, b.version));
        }
    }
    let programm_pfad = b.programm_hier().map(str::to_string).ok_or_else(|| format!("{} hat kein Programm fuer {}", b.name, crate::beschreibung::zielsystem()))?;
    if !signiert && b.dateien.is_empty() {
        let p = ordner.join(&programm_pfad);
        let m = std::fs::symlink_metadata(&p).map_err(|f| format!("Das Programm {programm_pfad} fehlt ({f})"))?;
        if m.file_type().is_symlink() {
            return Err(format!("{programm_pfad}: ein Verweis, kein Programm"));
        }
        let programm = std::fs::read(&p).map_err(|f| format!("{programm_pfad}: {f}"))?;
        let programm_hash = sha256_hex(&programm);
        return Ok(Geprueft { ordner: ordner.to_path_buf(), beschreibung: b, signiert_von: wer.to_string(), signiert, programm, programm_hash });
    }
    let mut gesehen = BTreeSet::new();
    let mut programm = None;
    let bb = b.clone();
    dateien_lesen(ordner, &|p| bb.ist_veraenderlich(p), |p, inhalt| {
        let soll = b.dateien.get(p).ok_or_else(|| format!("{p} steht nicht in der Beschreibung (dazugelegt?)"))?;
        if sha256_hex(inhalt) != *soll {
            return Err(format!("{p} ist veraendert"));
        }
        if p == programm_pfad {
            programm = Some(inhalt.to_vec());
        }
        gesehen.insert(p.to_string());
        Ok(())
    })?;
    if let Some(p) = b.dateien.keys().find(|p| !gesehen.contains(*p)) {
        return Err(format!("{p} fehlt"));
    }
    let programm = programm.ok_or_else(|| format!("Das Programm {programm_pfad} fehlt"))?;
    let programm_hash = sha256_hex(&programm);
    Ok(Geprueft { ordner: ordner.to_path_buf(), beschreibung: b, signiert_von: wer.to_string(), signiert, programm, programm_hash })
}

/// Der oeffentliche Schluessel einer Signatur, als Hex (ohne Pruefung).
pub fn schluessel_der_signatur(ordner: &Path) -> Option<String> {
    let s: Signaturdatei = serde_json::from_slice(&std::fs::read(ordner.join(crate::SIGNATUR)).ok()?).ok()?;
    Some(s.schluessel)
}

/// Prueft eine Signatur ohne Ordner (fuer Proben): beide Beine, Hex.
pub fn signatur_gilt(oeffentlich_hex: &str, bytes: &[u8], ml_hex: &str, slh_hex: &str) -> bool {
    let (Ok(k), Ok(ml), Ok(slh)) = (doppelschluessel(oeffentlich_hex), hex::decode(ml_hex), hex::decode(slh_hex)) else { return false };
    let mut n = DOMAENE.to_vec();
    n.extend_from_slice(bytes);
    k.gilt(KONTEXT, &n, &ml, &slh)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe {
        ordner: PathBuf,
        geheim: String,
        vertrauen: Vertrauensliste,
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.ordner);
        }
    }

    fn probe(name: &str) -> Probe {
        let ordner = std::env::temp_dir().join(format!("myl-module-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ordner);
        std::fs::create_dir_all(ordner.join("bin")).unwrap();
        std::fs::create_dir_all(ordner.join("daten")).unwrap();
        let ziel = crate::beschreibung::zielsystem();
        let b = crate::beschreibung::tests::beispiel().replace("aarch64-macos", &ziel);
        std::fs::write(ordner.join(crate::BESCHREIBUNG), b).unwrap();
        std::fs::write(ordner.join("bin/beispiel"), b"#!/bin/sh\necho hallo\n").unwrap();
        std::fs::write(ordner.join("anleitung.md"), b"Kern").unwrap();
        std::fs::write(ordner.join("daten/stand.json"), b"{}").unwrap();
        let (geheim, oeffentlich) = schluessel_erzeugen().unwrap();
        signieren(&ordner, &geheim).unwrap();
        let vertrauen = Vertrauensliste { schluessel: vec![Vertrauter { name: "Probe".into(), oeffentlich, nativ: true, widerrufen: false }], unsignierte_erlauben: false };
        Probe { ordner, geheim, vertrauen }
    }

    fn pruefe(p: &Probe) -> Result<Geprueft, String> {
        pruefen(&p.ordner, &p.vertrauen, &Versionsstand::default())
    }

    #[test]
    fn signiert_und_geprueft() {
        let p = probe("gut");
        let g = pruefe(&p).unwrap();
        assert_eq!(g.programm, b"#!/bin/sh\necho hallo\n", "genau die gepruefen Bytes");
        assert_eq!(g.signiert_von, "Probe");
        assert!(g.beschreibung.dateien.contains_key("anleitung.md") && !g.beschreibung.dateien.contains_key("daten/stand.json"));
        // Veraenderliches darf sich aendern.
        std::fs::write(p.ordner.join("daten/stand.json"), b"{\"neu\":1}").unwrap();
        std::fs::write(p.ordner.join(".DS_Store"), b"x").unwrap();
        assert!(pruefe(&p).is_ok());
    }

    #[test]
    fn jede_aenderung_faellt_auf() {
        let p = probe("aenderung");
        std::fs::write(p.ordner.join("anleitung.md"), b"Kern, veraendert").unwrap();
        assert!(pruefe(&p).unwrap_err().contains("veraendert"));
        // Jedes Byte jeder signierten Datei, je einmal gekippt: Jede
        // Aenderung faellt auf, und das Zurueckkippen heilt sie. `daten/` ist
        // mit Absicht nicht signiert (siehe die Probe darueber).
        std::fs::write(p.ordner.join("anleitung.md"), b"Kern").unwrap();
        assert!(pruefe(&p).is_ok(), "der Ausgangsstand gilt");
        for datei in ["anleitung.md", "bin/beispiel", crate::BESCHREIBUNG] {
            let pfad = p.ordner.join(datei);
            let echt = std::fs::read(&pfad).unwrap();
            for i in 0..echt.len() {
                let mut b = echt.clone();
                b[i] ^= 0x01;
                std::fs::write(&pfad, &b).unwrap();
                assert!(pruefe(&p).is_err(), "{datei}, Byte {i}: unbemerkt");
            }
            std::fs::write(&pfad, &echt).unwrap();
        }
        assert!(pruefe(&p).is_ok(), "zurueck auf dem Ausgangsstand");
    }

    #[test]
    fn dazugelegt_fehlend_verwiesen() {
        let p = probe("dazu");
        std::fs::write(p.ordner.join("bin/zusatz"), b"x").unwrap();
        assert!(pruefe(&p).unwrap_err().contains("steht nicht"), "dazugelegt");
        std::fs::remove_file(p.ordner.join("bin/zusatz")).unwrap();
        std::fs::remove_file(p.ordner.join("anleitung.md")).unwrap();
        assert!(pruefe(&p).unwrap_err().contains("fehlt"), "fehlend");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", p.ordner.join("anleitung.md")).unwrap();
            assert!(pruefe(&p).unwrap_err().contains("Verweis"), "Verweis");
        }
    }

    #[test]
    fn beschreibung_veraendert_oder_ohne_signatur() {
        let p = probe("sig");
        let b = std::fs::read_to_string(p.ordner.join(crate::BESCHREIBUNG)).unwrap();
        std::fs::write(p.ordner.join(crate::BESCHREIBUNG), b.replace("\"modell\": true", "\"modell\": true, \"agent\": true").replace("\"agent\": false", "\"agent\": true")).unwrap();
        assert!(pruefe(&p).unwrap_err().contains("passt nicht"), "Befugnis nachtraeglich erweitert");
        std::fs::write(p.ordner.join(crate::BESCHREIBUNG), &b).unwrap();
        assert!(pruefe(&p).is_ok());
        std::fs::remove_file(p.ordner.join(crate::SIGNATUR)).unwrap();
        assert!(pruefe(&p).unwrap_err().contains("ohne Signatur"));
    }

    #[test]
    fn schluessel_unbekannt_widerrufen_nicht_nativ() {
        let p = probe("schluessel");
        let fremd = Vertrauensliste { schluessel: vec![Vertrauter { name: "Fremd".into(), oeffentlich: schluessel_erzeugen().unwrap().1, nativ: true, widerrufen: false }], unsignierte_erlauben: false };
        assert!(pruefen(&p.ordner, &fremd, &Versionsstand::default()).unwrap_err().contains("nicht in der Vertrauensliste"));
        let mut v = p.vertrauen.clone();
        v.schluessel[0].widerrufen = true;
        assert!(pruefen(&p.ordner, &v, &Versionsstand::default()).unwrap_err().contains("widerrufen"));
        v.schluessel[0].widerrufen = false;
        v.schluessel[0].nativ = false;
        assert!(pruefen(&p.ordner, &v, &Versionsstand::default()).unwrap_err().contains("nativ"));
    }

    #[test]
    fn unsigniert_startet_solange_erlaubt() {
        let p = probe("unsigniert");
        std::fs::remove_file(p.ordner.join(crate::SIGNATUR)).unwrap();
        assert!(pruefe(&p).unwrap_err().contains("unsignierte_erlauben"), "strenge Liste: nur signiert");
        let offen = Vertrauensliste { unsignierte_erlauben: true, ..p.vertrauen.clone() };
        let g = pruefen(&p.ordner, &offen, &Versionsstand::default()).unwrap();
        assert!(!g.signiert && g.signiert_von == UNSIGNIERT);
        assert_eq!(g.programm, b"#!/bin/sh\necho hallo\n");
        // Die Pruefsummen gelten weiter: veraendert, dazugelegt, fehlend.
        std::fs::write(p.ordner.join("anleitung.md"), b"anders").unwrap();
        assert!(pruefen(&p.ordner, &offen, &Versionsstand::default()).unwrap_err().contains("veraendert"));
        std::fs::write(p.ordner.join("anleitung.md"), b"Kern").unwrap();
        std::fs::write(p.ordner.join("bin/zusatz"), b"x").unwrap();
        assert!(pruefen(&p.ordner, &offen, &Versionsstand::default()).unwrap_err().contains("steht nicht"));
        // Eine Signatur, die da ist und nicht passt, laesst es nicht als unsigniert durch.
        std::fs::remove_file(p.ordner.join("bin/zusatz")).unwrap();
        signieren(&p.ordner, &p.geheim).unwrap();
        std::fs::write(p.ordner.join("anleitung.md"), b"anders").unwrap();
        assert!(pruefen(&p.ordner, &offen, &Versionsstand::default()).is_err());
        // Eine fehlende Liste erlaubt unsignierte (Vorgabe).
        assert!(Vertrauensliste::lesen(&p.ordner.join("gibt-es-nicht.json")).unwrap().unsignierte_erlauben);
        let alt: Vertrauensliste = serde_json::from_str(r#"{"schluessel": []}"#).unwrap();
        assert!(alt.unsignierte_erlauben, "eine alte Liste ohne das Feld erlaubt sie");
    }

    #[test]
    fn beschreiben_ohne_schluessel() {
        let p = probe("beschreiben");
        // Von Hand: Beschreibung ohne Pruefsummen, keine Signatur.
        let b = std::fs::read_to_string(p.ordner.join(crate::BESCHREIBUNG)).unwrap();
        let mut j: serde_json::Value = serde_json::from_str(&b).unwrap();
        j["dateien"] = serde_json::json!({});
        std::fs::write(p.ordner.join(crate::BESCHREIBUNG), serde_json::to_vec_pretty(&j).unwrap()).unwrap();
        std::fs::remove_file(p.ordner.join(crate::SIGNATUR)).unwrap();
        let offen = Vertrauensliste::default();
        let g = pruefen(&p.ordner, &offen, &Versionsstand::default()).unwrap();
        assert!(g.beschreibung.dateien.is_empty() && g.programm == b"#!/bin/sh\necho hallo\n", "nur das Programm");
        // Beschrieben: Pruefsummen da, eine alte Signatur waere weg.
        signieren(&p.ordner, &p.geheim).unwrap();
        let b = beschreiben(&p.ordner).unwrap();
        assert!(b.dateien.contains_key("anleitung.md") && !p.ordner.join(crate::SIGNATUR).exists());
        assert!(pruefen(&p.ordner, &offen, &Versionsstand::default()).is_ok());
        std::fs::write(p.ordner.join("bin/zusatz"), b"x").unwrap();
        assert!(pruefen(&p.ordner, &offen, &Versionsstand::default()).unwrap_err().contains("steht nicht"));
    }

    #[test]
    fn rollback_abgelehnt() {
        let p = probe("rollback");
        let mut st = Versionsstand::default();
        assert!(st.merken("beispiel", "0.2.0"));
        assert!(!st.merken("beispiel", "0.1.9"), "kleiner wird nicht gemerkt");
        assert!(pruefen(&p.ordner, &p.vertrauen, &st).unwrap_err().contains("aelter"));
        st.module.insert("beispiel".into(), "0.1.0".into());
        assert!(pruefen(&p.ordner, &p.vertrauen, &st).is_ok(), "dieselbe Version startet wieder");
    }

    #[test]
    fn signatur_gilt_nur_mit_domaene_und_kontext() {
        let p = probe("domaene");
        let g = geheimnis(&p.geheim).unwrap();
        let pk = hex::encode(g.oeffentlich().bytes());
        let roh = std::fs::read(p.ordner.join(crate::BESCHREIBUNG)).unwrap();
        let mut mit = DOMAENE.to_vec();
        mit.extend_from_slice(&roh);
        let echt = g.signieren_im(KONTEXT, &mit).unwrap();
        assert!(signatur_gilt(&pk, &roh, &hex::encode(&echt.ml), &hex::encode(&echt.slh)), "Gegenprobe: so gilt sie");
        let ohne = g.signieren_im(KONTEXT, &roh).unwrap();
        assert!(!signatur_gilt(&pk, &roh, &hex::encode(&ohne.ml), &hex::encode(&ohne.slh)), "ohne Domaene gilt nicht");
        // Derselbe Schluessel als Freigabe (anderer Kontext): gilt nicht als Modul.
        let freigabe = g.signieren(&mit).unwrap();
        assert!(!signatur_gilt(&pk, &roh, &hex::encode(&freigabe.ml), &hex::encode(&freigabe.slh)), "Kontext der Freigabe");
    }

    /// ⚑ **Jedes Bein ist Pflicht**: Eine Signaturdatei, in der eines durch
    /// das eines anderen Schluessels ersetzt ist, startet nicht.
    #[test]
    fn beide_beine_sind_pflicht() {
        let p = probe("beine");
        let fremd = probe("beine-fremd");
        let lies = |o: &Path| serde_json::from_slice::<Signaturdatei>(&std::fs::read(o.join(crate::SIGNATUR)).unwrap()).unwrap();
        let echt = lies(&p.ordner);
        let anders = lies(&fremd.ordner);
        for (ml, slh, was) in [(&anders.ml_dsa, &echt.slh_dsa, "ML-DSA fremd"), (&echt.ml_dsa, &anders.slh_dsa, "SLH-DSA fremd")] {
            let s = Signaturdatei { ml_dsa: ml.clone(), slh_dsa: slh.clone(), ..echt.clone() };
            std::fs::write(p.ordner.join(crate::SIGNATUR), serde_json::to_vec(&s).unwrap()).unwrap();
            assert!(pruefe(&p).unwrap_err().contains("passt nicht"), "{was}");
        }
        std::fs::write(p.ordner.join(crate::SIGNATUR), serde_json::to_vec(&echt).unwrap()).unwrap();
        assert!(pruefe(&p).is_ok(), "Gegenprobe: echt");
    }

    /// Das alte Format (Ed25519) wird beim Namen genannt und startet nicht.
    #[test]
    fn das_alte_format_startet_nicht() {
        let p = probe("alt");
        let alt = serde_json::json!({"schluessel": "00".repeat(32), "signatur": "00".repeat(64)});
        std::fs::write(p.ordner.join(crate::SIGNATUR), serde_json::to_vec(&alt).unwrap()).unwrap();
        assert!(pruefe(&p).unwrap_err().contains("alten Format"));
        let mut s: Signaturdatei = serde_json::from_slice(&std::fs::read(probe("alt2").ordner.join(crate::SIGNATUR)).unwrap()).unwrap();
        s.verfahren = "ed25519".into();
        std::fs::write(p.ordner.join(crate::SIGNATUR), serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(pruefe(&p).unwrap_err().contains("unbekanntes Verfahren"));
    }
}
