//! **Die quantensichere Haelfte der Freigabe eines Stands.**
//!
//! Ein Klient spielt einen neuen Stand nur ein, wenn dessen Spitze die
//! Ed25519-Signatur eines Freigabeschluessels traegt (`git verify-commit`,
//! `SYSTEM/install/freigabe.sh`). Diese Kiste legt zwei weitere Signaturen
//! daneben, und **alle drei sind Pflicht**:
//!
//! | Bein | Verfahren | ruht auf |
//! |---|---|---|
//! | 1 | Ed25519 (ssh, ueber den Commit) | elliptischer Kurve |
//! | 2 | ML-DSA-87 (FIPS 204) | Modulgittern |
//! | 3 | SLH-DSA-SHAKE-256s (FIPS 205) | allein Hashfunktionen |
//!
//! # ⚑ Warum drei, und warum UND
//!
//! Am 2026-12-02 warnten NSA, CISA und ONCD vor Entdeckungen gegen heute
//! eingesetzte Kryptografie; im Inventar der Warnung stehen EdDSA und
//! Kurven unter P-384. Gitterverfahren werden zugleich gezielt angegriffen.
//! Eine Freigabe, die nur gilt, wenn **jede** Signatur gilt, faellt erst,
//! wenn **jede** Grundlage faellt: Kurve, Gitter und Hash. Ein gebrochenes
//! Bein schwaecht nichts; deshalb gibt es keinen Schalter, der ein Bein
//! abschaltet. Er waere nur ein Weg zurueck auf weniger.
//!
//! # ⚑ Warum eine eigene Baumsumme
//!
//! git benennt Objekte mit SHA-1 (`git rev-parse --show-object-format`). Wer
//! nur den Commit-Hash signiert, vertraut darauf, dass niemand zwei Inhalte
//! mit demselben Namen baut. Signiert wird deshalb zusaetzlich eine Summe
//! ueber den **Inhalt** jeder Datei des Stands, mit SHA-512 und SHA3-512
//! nebeneinander: Eine Kollision muesste beide zugleich treffen. Die Summe
//! wird beim Pruefen aus den Objekten neu gerechnet, nie aus der Signatur
//! uebernommen.
//!
//! # Wo die Signaturen liegen
//!
//! In einem annotierten Tag `freigabe/<commit>` je Freigabe. Er reist mit
//! `git fetch`; wer den Zugang zu GitHub hat, kann ihn loeschen, aber nicht
//! faelschen, und ein fehlender Tag weist ab.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use sha2::Digest as _;
use zeroize::{Zeroize, Zeroizing};

/// Domaene der signierten Botschaft. Sie verhindert, dass eine Signatur
/// fuer etwas anderes als eine Freigabe gilt (etwa ein Modul).
pub const DOMAENE: &[u8] = b"myelith-freigabe-v1\0";
/// Kontext nach FIPS 204 und 205, fuer beide Verfahren derselbe.
pub const KONTEXT: &[u8] = b"myelith-freigabe";
/// Erste Zeile jedes Signaturblocks.
pub const KOPF: &str = "myelith-freigabe-v1";
/// Name des Verfahrens in Liste und Block.
pub const ML_DSA: &str = "ml-dsa-87";
/// Name des Verfahrens in Liste und Block.
pub const SLH_DSA: &str = "slh-dsa-shake-256s";
/// Vorsilbe der Tags, die die Signaturen tragen.
pub const TAG_VORSILBE: &str = "refs/tags/freigabe/";
/// Laenge der Baumsumme: SHA-512 und SHA3-512 hintereinander.
pub const SUMME_LEN: usize = 128;
/// Die Liste der Schluessel im Stand, neben der Ed25519-Liste.
pub const LISTE_IM_STAND: &str = "SYSTEM/install/freigabeschluessel-pq";

/// ⚑ **Deckel vor der Arbeit** (eine Liste und ein Block kommen von aussen,
/// der Block sogar vom neuen, noch nicht vertrauten Stand).
pub const TEXT_HOECHSTENS: usize = 1 << 20;
/// Mehr Schluesselsaetze als Haupt und Ersatz braucht niemand; der Deckel
/// begrenzt die Pruefarbeit eines boesartigen Blocks.
pub const SAETZE_HOECHSTENS: usize = 8;

/// Laenge eines oeffentlichen ML-DSA-87-Schluessels in Byte (FIPS 204).
pub const ML_DSA_PK_LEN: usize = 2592;
/// Laenge einer ML-DSA-87-Signatur in Byte (FIPS 204).
pub const ML_DSA_SIG_LEN: usize = 4627;
/// Laenge eines oeffentlichen SLH-DSA-SHAKE-256s-Schluessels (FIPS 205).
pub const SLH_DSA_PK_LEN: usize = 64;
/// Laenge einer SLH-DSA-SHAKE-256s-Signatur in Byte (FIPS 205).
pub const SLH_DSA_SIG_LEN: usize = 29_792;

type MlVk = ml_dsa::VerifyingKey<ml_dsa::MlDsa87>;
type MlSig = ml_dsa::Signature<ml_dsa::MlDsa87>;
type SlhVk = slh_dsa::VerifyingKey<slh_dsa::Shake256s>;
type SlhSig = slh_dsa::Signature<slh_dsa::Shake256s>;

// ── Hex ──────────────────────────────────────────────────────────────

/// Kleinbuchstaben-Hex.
pub fn hex(bytes: &[u8]) -> String {
    const Z: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(Z[(b >> 4) as usize] as char);
        s.push(Z[(b & 15) as usize] as char);
    }
    s
}

/// Nur Kleinbuchstaben: Eine Schreibweise je Wert, damit nichts zweimal
/// gleich aussehen und verschieden gelesen werden kann.
pub fn aus_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("Hex mit ungerader Laenge".into());
    }
    let ziffer = |c: u8| match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        _ => Err(format!("kein Hex-Zeichen: {:?}", c as char)),
    };
    s.as_bytes().chunks(2).map(|p| Ok(ziffer(p[0])? << 4 | ziffer(p[1])?)).collect()
}

fn ist_commit_hex(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

// ── Baumsumme ────────────────────────────────────────────────────────

/// Der volle Name eines Commits (40 oder 64 Hex-Zeichen).
pub fn commit_aufloesen(repo: &Path, bezug: &str) -> Result<String, String> {
    let o = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "--verify", "--quiet", &format!("{bezug}^{{commit}}")])
        .output()
        .map_err(|e| format!("git nicht startbar: {e}"))?;
    let h = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if !o.status.success() || !ist_commit_hex(&h) {
        return Err(format!("kein Commit: {bezug}"));
    }
    Ok(h)
}

struct Eintrag {
    pfad: Vec<u8>,
    modus: Vec<u8>,
    objekt: String,
}

/// ⚑ **Die Summe ueber den Inhalt eines Stands**, unabhaengig von SHA-1.
///
/// In die Summe gehen, je Datei in der Reihenfolge des Baumformats: Laenge und
/// Bytes des Pfads, der Modus (ausfuehrbar oder nicht, Verweis), Laenge und
/// Bytes des Inhalts. Laengen stehen vor allem Variablen, damit keine zwei
/// Staende dieselbe Bytefolge ergeben. Ein Untermodul (Typ `commit`) wird
/// abgewiesen: Sein Inhalt laege nicht im Stand und waere ungedeckt.
pub fn baumsumme(repo: &Path, commit: &str) -> Result<[u8; SUMME_LEN], String> {
    if !ist_commit_hex(commit) {
        return Err(format!("kein voller Commit-Name: {commit}"));
    }
    let o = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["ls-tree", "-r", "-z", "--full-tree", commit])
        .output()
        .map_err(|e| format!("git nicht startbar: {e}"))?;
    if !o.status.success() {
        return Err(format!("git ls-tree {commit}: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    let mut eintraege = Vec::new();
    for satz in o.stdout.split(|&b| b == 0).filter(|s| !s.is_empty()) {
        let tab = satz.iter().position(|&b| b == b'\t').ok_or("ls-tree ohne Tabulator")?;
        let kopf = std::str::from_utf8(&satz[..tab]).map_err(|_| "ls-tree: Kopf kein UTF-8")?;
        let mut teile = kopf.split(' ');
        let (modus, art, objekt) = match (teile.next(), teile.next(), teile.next(), teile.next()) {
            (Some(m), Some(a), Some(h), None) => (m, a, h),
            _ => return Err(format!("ls-tree: unlesbarer Kopf {kopf:?}")),
        };
        if art != "blob" {
            return Err(format!(
                "{} ist ein {art}; die Baumsumme deckt nur Dateien (ein Untermodul laege ausserhalb des Stands)",
                String::from_utf8_lossy(&satz[tab + 1..])
            ));
        }
        if !ist_commit_hex(objekt) {
            return Err(format!("ls-tree: unlesbarer Objektname {objekt:?}"));
        }
        eintraege.push(Eintrag { pfad: satz[tab + 1..].to_vec(), modus: modus.as_bytes().to_vec(), objekt: objekt.to_string() });
    }
    // Keine eigene Sortierung: `ls-tree -r` gibt die Pfade in der Ordnung
    // des Baumformats aus, und die ist die Byte-Ordnung der vollen Pfade.
    // Beide Seiten lesen sie aus demselben Format (Gegenprobe vom
    // 2026-12-04: ein zusaetzliches Sortieren aenderte fuer keinen Stand
    // das Ergebnis).

    let mut kind = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("git cat-file nicht startbar: {e}"))?;
    // Schreiben in einem eigenen Faden: Sonst warten beide Seiten auf die
    // jeweils andere, sobald die Roehre voll ist.
    let namen: Vec<String> = eintraege.iter().map(|e| e.objekt.clone()).collect();
    let mut ein = kind.stdin.take().ok_or("cat-file ohne Eingabe")?;
    let schreiber = std::thread::spawn(move || -> std::io::Result<()> {
        for n in namen {
            ein.write_all(n.as_bytes())?;
            ein.write_all(b"\n")?;
        }
        Ok(())
    });
    let mut aus = BufReader::with_capacity(1 << 16, kind.stdout.take().ok_or("cat-file ohne Ausgabe")?);

    let mut h1 = sha2::Sha512::new();
    let mut h2 = sha3::Sha3_512::new();
    let mut beide = |b: &[u8]| {
        h1.update(b);
        h2.update(b);
    };
    beide(b"myelith-baumsumme-v1\0");
    beide(&(eintraege.len() as u64).to_le_bytes());
    let mut zeile = String::new();
    let mut puffer = vec![0u8; 1 << 16];
    for e in &eintraege {
        zeile.clear();
        aus.read_line(&mut zeile).map_err(|e| format!("cat-file: {e}"))?;
        let mut k = zeile.trim_end().split(' ');
        let groesse: u64 = match (k.next(), k.next(), k.next()) {
            (Some(n), Some("blob"), Some(g)) if n == e.objekt => g.parse().map_err(|_| "cat-file: Groesse")?,
            _ => return Err(format!("cat-file: unerwartet {:?} fuer {}", zeile.trim_end(), e.objekt)),
        };
        beide(&(e.pfad.len() as u64).to_le_bytes());
        beide(&e.pfad);
        beide(&(e.modus.len() as u64).to_le_bytes());
        beide(&e.modus);
        beide(&groesse.to_le_bytes());
        let mut rest = groesse;
        while rest > 0 {
            let n = rest.min(puffer.len() as u64) as usize;
            aus.read_exact(&mut puffer[..n]).map_err(|e| format!("cat-file: {e}"))?;
            beide(&puffer[..n]);
            rest -= n as u64;
        }
        let mut nl = [0u8; 1];
        aus.read_exact(&mut nl).map_err(|e| format!("cat-file: {e}"))?;
        if nl[0] != b'\n' {
            return Err("cat-file: Objekt ohne Abschluss".into());
        }
    }
    schreiber.join().map_err(|_| "cat-file: Schreiber abgestuerzt")?.map_err(|e| format!("cat-file: {e}"))?;
    drop(aus);
    let st = kind.wait().map_err(|e| format!("cat-file: {e}"))?;
    if !st.success() {
        return Err("git cat-file scheiterte".into());
    }
    let mut summe = [0u8; SUMME_LEN];
    summe[..64].copy_from_slice(&h1.finalize());
    summe[64..].copy_from_slice(&h2.finalize());
    Ok(summe)
}

/// Die Botschaft, die beide Verfahren signieren.
pub fn botschaft(commit: &str, summe: &[u8; SUMME_LEN]) -> Vec<u8> {
    let mut m = Vec::with_capacity(DOMAENE.len() + 1 + commit.len() + SUMME_LEN);
    m.extend_from_slice(DOMAENE);
    m.push(commit.len() as u8);
    m.extend_from_slice(commit.as_bytes());
    m.extend_from_slice(summe);
    m
}

// ── Schluesselliste ──────────────────────────────────────────────────

/// Ein Schluesselsatz: ein Name, beide oeffentlichen Schluessel.
#[derive(Clone)]
pub struct Satz {
    /// Name, etwa `myelith-freigabe` oder `myelith-freigabe-ersatz`.
    pub name: String,
    schluessel: Doppelschluessel,
}

fn name_gilt(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
}

fn ml_vk_aus(b: &[u8]) -> Result<MlVk, String> {
    if b.len() != ML_DSA_PK_LEN {
        return Err(format!("{ML_DSA}: Schluessel mit {} statt {ML_DSA_PK_LEN} Byte", b.len()));
    }
    let enc = ml_dsa::EncodedVerifyingKey::<ml_dsa::MlDsa87>::try_from(b).map_err(|_| format!("{ML_DSA}: Schluessel unlesbar"))?;
    Ok(MlVk::decode(&enc))
}

fn slh_vk_aus(b: &[u8]) -> Result<SlhVk, String> {
    if b.len() != SLH_DSA_PK_LEN {
        return Err(format!("{SLH_DSA}: Schluessel mit {} statt {SLH_DSA_PK_LEN} Byte", b.len()));
    }
    SlhVk::try_from(b).map_err(|_| format!("{SLH_DSA}: Schluessel unlesbar"))
}

/// ⚑ **Streng gelesen, und jeder Fehler weist ab.** Eine Liste, die der
/// Pruefer nicht ganz versteht, ist keine Liste, nach der er zustimmen darf.
/// Jeder Name braucht genau einen Schluessel je Verfahren.
///
/// Zeilen: `<name> ml-dsa-87 <hex>` und `<name> slh-dsa-shake-256s <hex>`;
/// leere Zeilen und `#` am Anfang werden uebergangen. Eine leere Liste ist
/// ein leeres Ergebnis, kein Fehler: Was sie bedeutet, entscheidet der
/// Aufrufer (vor dem ersten Schluessel wird nicht geprueft, und das steht
/// laut da).
pub fn liste_lesen(text: &str) -> Result<Vec<Satz>, String> {
    if text.len() > TEXT_HOECHSTENS {
        return Err("Schluesselliste zu gross".into());
    }
    let mut ml: Vec<(String, MlVk)> = Vec::new();
    let mut slh: Vec<(String, SlhVk)> = Vec::new();
    for (nr, z) in text.lines().enumerate() {
        let z = z.trim_end_matches('\r');
        if z.trim().is_empty() || z.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = z.split(' ').collect();
        let [name, verfahren, wert] = f[..] else {
            return Err(format!("Zeile {}: erwartet `<name> <verfahren> <hex>`", nr + 1));
        };
        if !name_gilt(name) {
            return Err(format!("Zeile {}: unzulaessiger Name {name:?}", nr + 1));
        }
        let bytes = aus_hex(wert).map_err(|e| format!("Zeile {}: {e}", nr + 1))?;
        match verfahren {
            ML_DSA => {
                if ml.iter().any(|(n, _)| n == name) {
                    return Err(format!("Zeile {}: {name} hat schon einen {ML_DSA}-Schluessel", nr + 1));
                }
                ml.push((name.to_string(), ml_vk_aus(&bytes).map_err(|e| format!("Zeile {}: {e}", nr + 1))?));
            }
            SLH_DSA => {
                if slh.iter().any(|(n, _)| n == name) {
                    return Err(format!("Zeile {}: {name} hat schon einen {SLH_DSA}-Schluessel", nr + 1));
                }
                slh.push((name.to_string(), slh_vk_aus(&bytes).map_err(|e| format!("Zeile {}: {e}", nr + 1))?));
            }
            _ => return Err(format!("Zeile {}: unbekanntes Verfahren {verfahren:?}", nr + 1)),
        }
    }
    let mut saetze = Vec::new();
    for (name, m) in ml {
        let pos = slh.iter().position(|(n, _)| *n == name).ok_or_else(|| format!("{name}: {SLH_DSA}-Schluessel fehlt"))?;
        let (_, s) = slh.swap_remove(pos);
        saetze.push(Satz { name, schluessel: Doppelschluessel { ml: m, slh: s } });
    }
    if let Some((name, _)) = slh.first() {
        return Err(format!("{name}: {ML_DSA}-Schluessel fehlt"));
    }
    if saetze.len() > SAETZE_HOECHSTENS {
        return Err(format!("mehr als {SAETZE_HOECHSTENS} Schluesselsaetze"));
    }
    Ok(saetze)
}

// ── Signaturblock ────────────────────────────────────────────────────

/// Die Signaturen eines Satzes, roh.
pub struct Signaturen {
    /// Name des Satzes.
    pub name: String,
    /// ML-DSA-87, kodiert.
    pub ml: Vec<u8>,
    /// SLH-DSA-SHAKE-256s, kodiert.
    pub slh: Vec<u8>,
}

/// Der Block, wie er als Nachricht im Tag steht.
pub fn block_schreiben(commit: &str, summe: &[u8; SUMME_LEN], sigs: &[Signaturen]) -> String {
    let mut b = format!("{KOPF}\ncommit {commit}\nbaumsumme {}\n", hex(summe));
    for s in sigs {
        b.push_str(&format!("signatur {} {ML_DSA} {}\n", s.name, hex(&s.ml)));
        b.push_str(&format!("signatur {} {SLH_DSA} {}\n", s.name, hex(&s.slh)));
    }
    b
}

struct Block {
    commit: String,
    summe: Vec<u8>,
    ml: Vec<(String, Vec<u8>)>,
    slh: Vec<(String, Vec<u8>)>,
}

fn block_lesen(text: &str) -> Result<Block, String> {
    if text.len() > TEXT_HOECHSTENS {
        return Err("Signaturblock zu gross".into());
    }
    let mut z = text.lines();
    if z.next() != Some(KOPF) {
        return Err(format!("Signaturblock beginnt nicht mit {KOPF}"));
    }
    let commit = z.next().and_then(|l| l.strip_prefix("commit ")).filter(|c| ist_commit_hex(c)).ok_or("Signaturblock: Zeile `commit` fehlt")?;
    let summe = z.next().and_then(|l| l.strip_prefix("baumsumme ")).ok_or("Signaturblock: Zeile `baumsumme` fehlt")?;
    let summe = aus_hex(summe)?;
    let mut ml = Vec::new();
    let mut slh = Vec::new();
    for l in z {
        if l.is_empty() {
            continue;
        }
        let f: Vec<&str> = l.split(' ').collect();
        let ["signatur", name, verfahren, wert] = f[..] else {
            return Err(format!("Signaturblock: unlesbare Zeile {:.60}", l));
        };
        if !name_gilt(name) {
            return Err(format!("Signaturblock: unzulaessiger Name {name:?}"));
        }
        let ziel = match verfahren {
            ML_DSA => &mut ml,
            SLH_DSA => &mut slh,
            _ => return Err(format!("Signaturblock: unbekanntes Verfahren {verfahren:?}")),
        };
        if ziel.iter().any(|(n, _): &(String, Vec<u8>)| n == name) {
            return Err(format!("Signaturblock: {name} {verfahren} doppelt"));
        }
        ziel.push((name.to_string(), aus_hex(wert)?));
        if ml.len() + slh.len() > 2 * SAETZE_HOECHSTENS {
            return Err("Signaturblock: zu viele Signaturen".into());
        }
    }
    Ok(Block { commit: commit.to_string(), summe, ml, slh })
}

fn ml_gilt(vk: &MlVk, kontext: &[u8], bot: &[u8], sig: &[u8]) -> bool {
    if sig.len() != ML_DSA_SIG_LEN {
        return false;
    }
    let Ok(enc) = ml_dsa::EncodedSignature::<ml_dsa::MlDsa87>::try_from(sig) else { return false };
    let Some(sig) = MlSig::decode(&enc) else { return false };
    vk.verify_with_context(bot, kontext, &sig)
}

fn slh_gilt(vk: &SlhVk, kontext: &[u8], bot: &[u8], sig: &[u8]) -> bool {
    if sig.len() != SLH_DSA_SIG_LEN {
        return false;
    }
    let Ok(sig) = SlhSig::try_from(sig) else { return false };
    vk.try_verify_with_context(bot, kontext, &sig).is_ok()
}

/// Laenge eines [`Doppelschluessel`]s in Byte: ML-DSA-87, dann SLH-DSA.
pub const DOPPEL_PK_LEN: usize = ML_DSA_PK_LEN + SLH_DSA_PK_LEN;

/// ⚑ **Ein oeffentlicher Doppelschluessel**: ML-DSA-87 und
/// SLH-DSA-SHAKE-256s, und eine Signatur gilt nur, wenn **beide** gelten.
/// Gemeinsamer Baustein der Freigabe und der signierten Module (eine Stelle,
/// nicht zwei). Der Kontext nach FIPS 204/205 trennt die Zwecke: Eine
/// Signatur fuer ein Modul gilt nie als Freigabe und umgekehrt.
#[derive(Clone)]
pub struct Doppelschluessel {
    ml: MlVk,
    slh: SlhVk,
}

impl Doppelschluessel {
    /// Aus [`DOPPEL_PK_LEN`] Byte.
    pub fn aus_bytes(b: &[u8]) -> Result<Self, String> {
        if b.len() != DOPPEL_PK_LEN {
            return Err(format!("Doppelschluessel mit {} statt {DOPPEL_PK_LEN} Byte", b.len()));
        }
        Ok(Doppelschluessel { ml: ml_vk_aus(&b[..ML_DSA_PK_LEN])?, slh: slh_vk_aus(&b[ML_DSA_PK_LEN..])? })
    }

    /// Die Bytes: ML-DSA-87, dann SLH-DSA.
    pub fn bytes(&self) -> Vec<u8> {
        let mut v = self.ml.encode().to_vec();
        v.extend_from_slice(&self.slh.to_bytes());
        v
    }

    /// Gilt nur, wenn beide Signaturen ueber `bot` im `kontext` gelten.
    pub fn gilt(&self, kontext: &[u8], bot: &[u8], ml_sig: &[u8], slh_sig: &[u8]) -> bool {
        // Beide werden geprueft, auch wenn die erste schon scheitert: Die
        // Zeit verraet dann nicht, welches Bein fehlte.
        let m = ml_gilt(&self.ml, kontext, bot, ml_sig);
        let s = slh_gilt(&self.slh, kontext, bot, slh_sig);
        m & s
    }
}

/// ⚑ **Die Pruefung.** Gilt, wenn fuer **einen** Satz der Liste **beide**
/// Signaturen ueber Commit und Baumsumme gelten. Gibt den Namen des Satzes
/// zurueck.
///
/// Die Baumsumme rechnet der Aufrufer selbst aus dem Stand; die Zahl im
/// Block wird nur verglichen, damit eine Abweichung als solche gemeldet
/// wird und nicht als ungueltige Signatur.
pub fn pruefen(liste: &[Satz], block: &str, commit: &str, summe: &[u8; SUMME_LEN]) -> Result<String, String> {
    if liste.is_empty() {
        return Err("die Schluesselliste ist leer".into());
    }
    let b = block_lesen(block)?;
    if b.commit != commit {
        return Err(format!("der Signaturblock gilt fuer {}, nicht fuer {commit}", b.commit));
    }
    if b.summe != summe {
        return Err("die Baumsumme im Block stimmt nicht mit dem Inhalt des Stands ueberein".into());
    }
    let bot = botschaft(commit, summe);
    let mut gruende = Vec::new();
    for satz in liste {
        let ml = b.ml.iter().find(|(n, _)| *n == satz.name);
        let slh = b.slh.iter().find(|(n, _)| *n == satz.name);
        match (ml, slh) {
            (Some((_, m)), Some((_, s))) => {
                let m_ok = ml_gilt(&satz.schluessel.ml, KONTEXT, &bot, m);
                let s_ok = slh_gilt(&satz.schluessel.slh, KONTEXT, &bot, s);
                if m_ok && s_ok {
                    return Ok(satz.name.clone());
                }
                gruende.push(format!(
                    "{}: {ML_DSA} {}, {SLH_DSA} {}",
                    satz.name,
                    if m_ok { "gilt" } else { "UNGUELTIG" },
                    if s_ok { "gilt" } else { "UNGUELTIG" }
                ));
            }
            _ => gruende.push(format!("{}: nicht beide Signaturen im Block", satz.name)),
        }
    }
    Err(format!("keine gueltige Freigabe ({})", gruende.join("; ")))
}

// ── Tag ──────────────────────────────────────────────────────────────

/// Der Name des Tags zu einem Commit.
pub fn tag_name(commit: &str) -> String {
    format!("{TAG_VORSILBE}{commit}")
}

/// Liest den Signaturblock aus dem Tag eines Commits.
pub fn block_aus_tag(repo: &Path, commit: &str) -> Result<String, String> {
    // Deckel vor dem Lesen: Der Tag kommt vom neuen, noch nicht vertrauten
    // Stand.
    let g = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["cat-file", "-s", &tag_name(commit)])
        .output()
        .map_err(|e| format!("git nicht startbar: {e}"))?;
    if !g.status.success() {
        return Err(format!("kein Freigabe-Tag {} (fehlt er auf dem Server, ist der Stand nicht freigegeben)", tag_name(commit)));
    }
    let groesse: u64 = String::from_utf8_lossy(&g.stdout).trim().parse().map_err(|_| "Freigabe-Tag: Groesse unlesbar")?;
    if groesse > TEXT_HOECHSTENS as u64 {
        return Err("Freigabe-Tag zu gross".into());
    }
    let o = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["cat-file", "tag", &tag_name(commit)])
        .output()
        .map_err(|e| format!("git nicht startbar: {e}"))?;
    if !o.status.success() {
        return Err(format!("kein Freigabe-Tag {} (fehlt er auf dem Server, ist der Stand nicht freigegeben)", tag_name(commit)));
    }
    if o.stdout.len() > TEXT_HOECHSTENS {
        return Err("Freigabe-Tag zu gross".into());
    }
    let text = String::from_utf8(o.stdout).map_err(|_| "Freigabe-Tag ist kein UTF-8")?;
    // Der Kopf des Tags (worauf er zeigt) zaehlt nicht: Die Signaturen
    // binden Commit und Inhalt selbst, und beide prueft `pruefen`.
    let (_, nachricht) = text.split_once("\n\n").ok_or("Freigabe-Tag ohne Nachricht")?;
    Ok(nachricht.to_string())
}

/// Legt den Tag an (annotiert, unsigniert, Nachricht wortgetreu).
pub fn tag_anlegen(repo: &Path, commit: &str, block: &str) -> Result<(), String> {
    let mut k = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["tag", "--no-sign", "-a", "--cleanup=verbatim", "-F", "-"])
        .arg(&tag_name(commit)["refs/tags/".len()..])
        .arg(commit)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git nicht startbar: {e}"))?;
    k.stdin.take().ok_or("git tag ohne Eingabe")?.write_all(block.as_bytes()).map_err(|e| format!("git tag: {e}"))?;
    let o = k.wait_with_output().map_err(|e| format!("git tag: {e}"))?;
    if !o.status.success() {
        return Err(format!("git tag: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(())
}

/// Der ganze Weg der Pruefung eines Stands im Repositorium `repo`.
pub fn stand_pruefen(repo: &Path, liste_text: &str, bezug: &str) -> Result<String, String> {
    let liste = liste_lesen(liste_text)?;
    if liste.is_empty() {
        return Err("die Schluesselliste ist leer".into());
    }
    let commit = commit_aufloesen(repo, bezug)?;
    let block = block_aus_tag(repo, &commit)?;
    let summe = baumsumme(repo, &commit)?;
    pruefen(&liste, &block, &commit, &summe)
}

/// Wie [`stand_pruefen`], mit einem Block, der nicht aus dem Tag kommt
/// (fuer die Simulation, die viele Bloecke gegen denselben Stand faehrt).
pub fn stand_pruefen_mit_block(repo: &Path, liste_text: &str, bezug: &str, block: &str) -> Result<String, String> {
    let liste = liste_lesen(liste_text)?;
    if liste.is_empty() {
        return Err("die Schluesselliste ist leer".into());
    }
    let commit = commit_aufloesen(repo, bezug)?;
    let summe = baumsumme(repo, &commit)?;
    pruefen(&liste, block, &commit, &summe)
}

// ── Geheimnis ────────────────────────────────────────────────────────

/// Die Saaten eines Schluesselsatzes. Aus ihnen folgen beide
/// Schluesselpaare nach FIPS 204 und 205; mehr wird nicht gespeichert.
pub struct Geheimnis {
    /// Name des Satzes.
    pub name: String,
    saat: Zeroizing<[u8; 128]>,
}

/// Argon2id: 256 MiB, drei Durchlaeufe, ein Faden. Einmal je Freigabe
/// rund eine Sekunde; einem Rater kostet jeder Versuch dasselbe.
pub const ARGON_KIB: u32 = 256 * 1024;
/// Durchlaeufe von Argon2id.
pub const ARGON_T: u32 = 3;
/// Faeden von Argon2id.
pub const ARGON_P: u32 = 1;
const MAGIE: &[u8; 8] = b"MYLFGEH1";
/// Kuerzeste Passphrase fuer einen neuen Schluessel.
pub const PASSPHRASE_MINDESTENS: usize = 12;

fn zufall<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| format!("kein Zufall vom System: {e}"))?;
    Ok(b)
}

fn schluessel_aus(pass: &[u8], salz: &[u8], m: u32, t: u32, p: u32) -> Result<Zeroizing<[u8; 32]>, String> {
    let par = argon2::Params::new(m, t, p, Some(32)).map_err(|e| format!("Argon2: {e}"))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, par);
    let mut k = Zeroizing::new([0u8; 32]);
    a.hash_password_into(pass, salz, &mut *k).map_err(|e| format!("Argon2: {e}"))?;
    Ok(k)
}

impl Geheimnis {
    /// Neu, aus dem Zufall des Systems.
    pub fn erzeugen(name: &str) -> Result<Self, String> {
        if !name_gilt(name) {
            return Err(format!("unzulaessiger Name {name:?}"));
        }
        Ok(Geheimnis { name: name.to_string(), saat: Zeroizing::new(zufall::<128>()?) })
    }

    /// Aus festen Saaten; nur fuer Proben.
    #[doc(hidden)]
    pub fn aus_saat(name: &str, saat: [u8; 128]) -> Self {
        Geheimnis { name: name.to_string(), saat: Zeroizing::new(saat) }
    }

    /// Die Saat als Hex (256 Zeichen), fuer eine Schluesseldatei auf einem
    /// verschluesselten Laufwerk (signierte Module).
    pub fn saat_hex(&self) -> Zeroizing<String> {
        Zeroizing::new(hex(&self.saat[..]))
    }

    /// Aus der Saat als Hex; genau 256 Zeichen, nur Kleinbuchstaben.
    pub fn aus_saat_hex(name: &str, s: &str) -> Result<Self, String> {
        let v = Zeroizing::new(aus_hex(s.trim()).map_err(|_| "Schluesseldatei: kein Hex".to_string())?);
        if v.len() != 128 {
            return Err(format!("Schluesseldatei: {} statt 128 Byte", v.len()));
        }
        let mut saat = Zeroizing::new([0u8; 128]);
        saat.copy_from_slice(&v);
        Ok(Geheimnis { name: name.to_string(), saat })
    }

    /// Der oeffentliche Doppelschluessel.
    pub fn oeffentlich(&self) -> Doppelschluessel {
        let slh = self.slh();
        let slh_vk: &SlhVk = slh.as_ref();
        Doppelschluessel { ml: self.ml().expanded_key().verifying_key(), slh: slh_vk.clone() }
    }

    fn ml(&self) -> ml_dsa::SigningKey<ml_dsa::MlDsa87> {
        let mut s = ml_dsa::B32::default();
        s.copy_from_slice(&self.saat[..32]);
        let k = ml_dsa::SigningKey::<ml_dsa::MlDsa87>::from_seed(&s);
        s.zeroize();
        k
    }

    fn slh(&self) -> slh_dsa::SigningKey<slh_dsa::Shake256s> {
        slh_dsa::SigningKey::<slh_dsa::Shake256s>::slh_keygen_internal(&self.saat[32..64], &self.saat[64..96], &self.saat[96..128])
    }

    /// Die beiden Zeilen fuer die Schluesselliste.
    pub fn listenzeilen(&self) -> String {
        let ml = self.ml().expanded_key().verifying_key().encode();
        let slh = self.slh();
        let slh_vk: &SlhVk = slh.as_ref();
        format!("{} {ML_DSA} {}\n{} {SLH_DSA} {}\n", self.name, hex(&ml), self.name, hex(&slh_vk.to_bytes()))
    }

    /// Beide Signaturen ueber die Botschaft. ML-DSA deterministisch (FIPS 204
    /// laesst es zu, und es braucht keinen Zufall), SLH-DSA mit frischem
    /// Zufall (die abgesicherte Variante nach FIPS 205).
    pub fn signieren(&self, bot: &[u8]) -> Result<Signaturen, String> {
        self.signieren_im(KONTEXT, bot)
    }

    /// Wie [`Geheimnis::signieren`], in einem anderen Kontext (etwa dem der
    /// Module).
    pub fn signieren_im(&self, kontext: &[u8], bot: &[u8]) -> Result<Signaturen, String> {
        let ml = self.ml().expanded_key().sign_deterministic(bot, kontext).map_err(|_| "ML-DSA: Signieren scheiterte")?;
        let r = zufall::<32>()?;
        let slh = self.slh().try_sign_with_context(bot, kontext, Some(&r)).map_err(|_| "SLH-DSA: Signieren scheiterte")?;
        Ok(Signaturen { name: self.name.clone(), ml: ml.encode().to_vec(), slh: slh.to_bytes().to_vec() })
    }

    /// Verschluesselt mit der Passphrase (Argon2id, ChaCha20-Poly1305; der
    /// Kopf mit Name und Parametern ist mitbeglaubigt).
    pub fn verschluesseln(&self, pass: &[u8]) -> Result<Vec<u8>, String> {
        use chacha20poly1305::aead::{Aead, KeyInit, Payload};
        let salz = zufall::<32>()?;
        let nonce = zufall::<12>()?;
        let mut kopf = Vec::new();
        kopf.extend_from_slice(MAGIE);
        for v in [ARGON_KIB, ARGON_T, ARGON_P] {
            kopf.extend_from_slice(&v.to_le_bytes());
        }
        kopf.extend_from_slice(&salz);
        kopf.extend_from_slice(&nonce);
        kopf.push(self.name.len() as u8);
        kopf.extend_from_slice(self.name.as_bytes());
        let k = schluessel_aus(pass, &salz, ARGON_KIB, ARGON_T, ARGON_P)?;
        let c = chacha20poly1305::ChaCha20Poly1305::new((&*k).into());
        let ct = c.encrypt((&nonce).into(), Payload { msg: &self.saat[..], aad: &kopf }).map_err(|_| "Verschluesseln scheiterte")?;
        kopf.extend_from_slice(&ct);
        Ok(kopf)
    }

    /// Entschluesselt; eine falsche Passphrase und eine veraenderte Datei
    /// sind dasselbe: Die Beglaubigung scheitert.
    pub fn entschluesseln(datei: &[u8], pass: &[u8]) -> Result<Self, String> {
        use chacha20poly1305::aead::{Aead, KeyInit, Payload};
        let fehlt = || "Geheimnisdatei unlesbar".to_string();
        if datei.len() > 4096 || datei.get(..8) != Some(MAGIE) {
            return Err(fehlt());
        }
        let zahl = |i: usize| u32::from_le_bytes(datei[i..i + 4].try_into().unwrap());
        if datei.len() < 8 + 12 + 32 + 12 + 1 {
            return Err(fehlt());
        }
        let (m, t, p) = (zahl(8), zahl(12), zahl(16));
        // Deckel: Eine untergeschobene Datei soll weder Speicher noch Zeit
        // ohne Grenze verlangen.
        if !(64 * 1024..=2 * 1024 * 1024).contains(&m) || !(1..=10).contains(&t) || !(1..=8).contains(&p) {
            return Err("Geheimnisdatei mit unzulaessigen Argon2-Parametern".into());
        }
        let salz = &datei[20..52];
        let nonce = &datei[52..64];
        let nlen = datei[64] as usize;
        let kopf_len = 65 + nlen;
        if datei.len() != kopf_len + 128 + 16 {
            return Err(fehlt());
        }
        let name = std::str::from_utf8(&datei[65..kopf_len]).map_err(|_| fehlt())?;
        if !name_gilt(name) {
            return Err(fehlt());
        }
        let k = schluessel_aus(pass, salz, m, t, p)?;
        let c = chacha20poly1305::ChaCha20Poly1305::new((&*k).into());
        let klar = Zeroizing::new(
            c.decrypt(nonce.into(), Payload { msg: &datei[kopf_len..], aad: &datei[..kopf_len] })
                .map_err(|_| "falsche Passphrase oder veraenderte Geheimnisdatei")?,
        );
        let mut saat = Zeroizing::new([0u8; 128]);
        saat.copy_from_slice(&klar);
        Ok(Geheimnis { name: name.to_string(), saat })
    }
}

impl std::fmt::Debug for Satz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Satz({})", self.name)
    }
}

/// Nur der Name; die Saat erscheint in keiner Ausgabe.
impl std::fmt::Debug for Geheimnis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Geheimnis({})", self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn satz(name: &str, b: u8) -> Geheimnis {
        Geheimnis::aus_saat(name, [b; 128])
    }

    const C: &str = "0123456789abcdef0123456789abcdef01234567";

    fn summe() -> [u8; SUMME_LEN] {
        [7u8; SUMME_LEN]
    }

    /// Einmal signiert, in allen Proben benutzt: SLH-DSA-256s braucht je
    /// Signatur Sekunden.
    fn signiert() -> &'static (String, Signaturen) {
        static S: OnceLock<(String, Signaturen)> = OnceLock::new();
        S.get_or_init(|| {
            let g = satz("haupt", 1);
            let sig = g.signieren(&botschaft(C, &summe())).unwrap();
            (g.listenzeilen(), sig)
        })
    }

    fn liste() -> Vec<Satz> {
        liste_lesen(&signiert().0).unwrap()
    }

    fn block_mit(ml: Option<&[u8]>, slh: Option<&[u8]>) -> String {
        let s = &signiert().1;
        let mut b = format!("{KOPF}\ncommit {C}\nbaumsumme {}\n", hex(&summe()));
        if let Some(m) = ml {
            b.push_str(&format!("signatur {} {ML_DSA} {}\n", s.name, hex(m)));
        }
        if let Some(x) = slh {
            b.push_str(&format!("signatur {} {SLH_DSA} {}\n", s.name, hex(x)));
        }
        b
    }

    #[test]
    fn beide_gueltig_gilt() {
        let s = &signiert().1;
        assert_eq!(pruefen(&liste(), &block_mit(Some(&s.ml), Some(&s.slh)), C, &summe()), Ok("haupt".into()));
    }

    #[test]
    fn nur_ml_dsa_gilt_nicht() {
        let s = &signiert().1;
        assert!(pruefen(&liste(), &block_mit(Some(&s.ml), None), C, &summe()).is_err());
    }

    #[test]
    fn nur_slh_dsa_gilt_nicht() {
        let s = &signiert().1;
        assert!(pruefen(&liste(), &block_mit(None, Some(&s.slh)), C, &summe()).is_err());
    }

    #[test]
    fn ein_gekipptes_bit_je_verfahren_weist_ab() {
        let s = &signiert().1;
        let mut m = s.ml.clone();
        m[100] ^= 1;
        let e = pruefen(&liste(), &block_mit(Some(&m), Some(&s.slh)), C, &summe()).unwrap_err();
        assert!(e.contains("ml-dsa-87 UNGUELTIG") && e.contains("slh-dsa-shake-256s gilt"), "{e}");
        let mut x = s.slh.clone();
        x[100] ^= 1;
        let e = pruefen(&liste(), &block_mit(Some(&s.ml), Some(&x)), C, &summe()).unwrap_err();
        assert!(e.contains("ml-dsa-87 gilt") && e.contains("slh-dsa-shake-256s UNGUELTIG"), "{e}");
    }

    #[test]
    fn anderer_commit_oder_andere_summe_weist_ab() {
        let s = &signiert().1;
        let b = block_mit(Some(&s.ml), Some(&s.slh));
        let anderer = "1123456789abcdef0123456789abcdef01234567";
        assert!(pruefen(&liste(), &b, anderer, &summe()).unwrap_err().contains("gilt fuer"));
        let mut andere = summe();
        andere[0] ^= 1;
        assert!(pruefen(&liste(), &b, C, &andere).unwrap_err().contains("Baumsumme"));
        // Und mit passend umgeschriebenem Block faellt es an den Signaturen.
        let b2 = b.replace(&hex(&summe()), &hex(&andere));
        assert!(pruefen(&liste(), &b2, C, &andere).unwrap_err().contains("UNGUELTIG"));
    }

    #[test]
    fn fremder_satz_gilt_nicht() {
        let fremd = satz("haupt", 2);
        let l = liste_lesen(&fremd.listenzeilen()).unwrap();
        let s = &signiert().1;
        assert!(pruefen(&l, &block_mit(Some(&s.ml), Some(&s.slh)), C, &summe()).is_err());
    }

    #[test]
    fn ersatz_gilt_neben_haupt() {
        let ersatz = satz("ersatz", 3);
        let text = format!("# Haupt\n{}\n{}", signiert().0, ersatz.listenzeilen());
        let l = liste_lesen(&text).unwrap();
        assert_eq!(l.len(), 2);
        let s = &signiert().1;
        assert_eq!(pruefen(&l, &block_mit(Some(&s.ml), Some(&s.slh)), C, &summe()), Ok("haupt".into()));
    }

    #[test]
    fn domaene_und_kontext_binden() {
        // Eine Signatur ueber dieselben Bytes ohne Domaene gilt nicht.
        let g = satz("haupt", 1);
        let mut roh = C.as_bytes().to_vec();
        roh.extend_from_slice(&summe());
        let s = g.signieren(&roh).unwrap();
        assert!(pruefen(&liste(), &block_mit(Some(&s.ml), Some(&s.slh)), C, &summe()).is_err());
    }

    #[test]
    fn liste_streng() {
        let z = &signiert().0;
        let erste = z.lines().next().unwrap();
        assert!(liste_lesen(erste).unwrap_err().contains("slh-dsa-shake-256s-Schluessel fehlt"));
        let zweite = z.lines().nth(1).unwrap();
        assert!(liste_lesen(zweite).unwrap_err().contains("ml-dsa-87-Schluessel fehlt"));
        assert!(liste_lesen(&format!("{z}{erste}\n")).unwrap_err().contains("schon"));
        assert!(liste_lesen("a ml-dsa-87 00\n").is_err());
        assert!(liste_lesen("a ed25519 00\n").unwrap_err().contains("unbekannt"));
        assert!(liste_lesen("a b\n").is_err());
        assert!(liste_lesen(&z.to_uppercase()).is_err());
        assert!(liste_lesen("# nur Kommentar\n\n").unwrap().is_empty());
    }

    #[test]
    fn block_streng() {
        let s = &signiert().1;
        let b = block_mit(Some(&s.ml), Some(&s.slh));
        assert!(pruefen(&liste(), &format!("x{b}"), C, &summe()).is_err());
        assert!(pruefen(&liste(), &format!("{b}muell\n"), C, &summe()).is_err());
        let doppelt = format!("{b}signatur haupt {ML_DSA} {}\n", hex(&s.ml));
        assert!(pruefen(&liste(), &doppelt, C, &summe()).unwrap_err().contains("doppelt"));
        assert!(pruefen(&[], &b, C, &summe()).unwrap_err().contains("leer"));
    }

    #[test]
    fn geheimnis_rundweg() {
        let g = satz("haupt", 9);
        let datei = g.verschluesseln(b"eine lange passphrase").unwrap();
        let zur = Geheimnis::entschluesseln(&datei, b"eine lange passphrase").unwrap();
        assert_eq!(zur.listenzeilen(), g.listenzeilen());
        assert!(Geheimnis::entschluesseln(&datei, b"falsche passphrase").is_err());
        let mut kaputt = datei.clone();
        let n = kaputt.len();
        kaputt[n - 1] ^= 1;
        assert!(Geheimnis::entschluesseln(&kaputt, b"eine lange passphrase").is_err());
        // Der Kopf ist mitbeglaubigt: ein anderer Name faellt auf.
        let mut name = datei.clone();
        name[65] ^= 1;
        assert!(Geheimnis::entschluesseln(&name, b"eine lange passphrase").is_err());
        // Deckel auf den Parametern.
        let mut gross = datei;
        gross[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Geheimnis::entschluesseln(&gross, b"eine lange passphrase").unwrap_err().contains("Parameter"));
    }

    #[test]
    fn doppelschluessel_trennt_die_kontexte_und_verlangt_beide() {
        // 0xab: Die Saat als Hex hat Buchstaben, sonst prueft die
        // Grossschreibung unten nichts.
        let g = satz("modul", 0xab);
        let k = g.oeffentlich();
        assert_eq!(Doppelschluessel::aus_bytes(&k.bytes()).unwrap().bytes(), k.bytes());
        let s = g.signieren_im(b"myelith-modul", b"bot").unwrap();
        assert!(k.gilt(b"myelith-modul", b"bot", &s.ml, &s.slh));
        assert!(!k.gilt(KONTEXT, b"bot", &s.ml, &s.slh), "ein anderer Kontext gilt nicht");
        assert!(!k.gilt(b"myelith-modul", b"bot2", &s.ml, &s.slh));
        assert!(!k.gilt(b"myelith-modul", b"bot", &s.ml, &[]), "ohne SLH-DSA");
        assert!(!k.gilt(b"myelith-modul", b"bot", &[], &s.slh), "ohne ML-DSA");
        assert!(Doppelschluessel::aus_bytes(&k.bytes()[1..]).is_err());
        let h = g.saat_hex();
        assert_eq!(Geheimnis::aus_saat_hex("modul", &h).unwrap().oeffentlich().bytes(), k.bytes());
        assert!(Geheimnis::aus_saat_hex("modul", &h[2..]).is_err());
        assert!(Geheimnis::aus_saat_hex("modul", &h.to_uppercase()).is_err());
    }

    #[test]
    fn hex_rundweg_und_nur_klein() {
        assert_eq!(aus_hex(&hex(&[0, 255, 16])).unwrap(), vec![0, 255, 16]);
        assert!(aus_hex("AB").is_err());
        assert!(aus_hex("abc").is_err());
    }

    #[test]
    fn laengen_wie_fips() {
        let s = &signiert().1;
        assert_eq!(s.ml.len(), ML_DSA_SIG_LEN);
        assert_eq!(s.slh.len(), SLH_DSA_SIG_LEN);
    }
}
