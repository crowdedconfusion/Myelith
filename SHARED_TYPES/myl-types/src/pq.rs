//! Der Schalter für den Wechsel des Signaturverfahrens.
//!
//! ## Warum es diese Datei gibt, bevor es ein zweites Verfahren gibt
//!
//! Shors Algorithmus bricht BLS12-381, und ein aggregierbares
//! Post-Quantum-Signaturverfahren ist nicht standardisiert. Der Wechsel
//! steht deshalb nicht an. **Die Vorbereitung dafür schon**, und zwar
//! aus einem Grund, der nichts mit Quantenrechnern zu tun hat:
//!
//! ⚑ **Ein Schalter funktioniert nur, wenn alle Validatoren ihren neuen
//! Schlüssel vorher veröffentlicht haben.** Solange der Validator-Satz
//! kein Feld dafür hat, kann niemand anfangen. Das Feld vor dem
//! Genesis-Block einzuziehen ist eine Zeile; danach ist es eine
//! Kettenmigration. Dieselbe Klasse wie Fund 77: eine Lücke im
//! Konsensformat, deren Behebung mit jedem Betriebstag teurer wird,
//! ohne dass jemand etwas falsch macht.
//!
//! ## Was hier steht und was nicht
//!
//! **Hier steht das Format und der Schalter.** Nicht hier steht die
//! Prüfung einer Post-Quantum-Signatur: Welches Verfahren es einmal
//! wird, ist offen, und ein Verfahren einzubauen, das später gegen ein
//! anderes getauscht wird, wäre Arbeit gegen die eigene Annahme. Die
//! Prüfung schlägt deshalb **fehl**, statt zu behaupten, sie gälte.
//!
//! ## ⚑ Drei Stufen, nicht zwei
//!
//! Der naheliegende Entwurf hat einen Schalter mit zwei Stellungen, und
//! er ist falsch. Ein Sprung von „nur klassisch" auf „nur
//! quantensicher" macht **jeden Validator ungültig**, der seinen
//! zweiten Schlüssel noch nicht veröffentlicht hat, und hält damit die
//! Kette an. Es braucht ein Fenster, in dem beide gelten:
//!
//! ```text
//! NurKlassisch  →  Beide  →  NurQuantensicher
//! ```
//!
//! **Und die Folge ist einbahnig.** Ein Rückschritt von `Beide` auf
//! `NurKlassisch` wäre harmlos; einer von `NurQuantensicher` zurück
//! öffnet das gebrochene Verfahren wieder, und genau dann, wenn jemand
//! es gebrochen hat. Die Governance-Invariante lässt deshalb nur
//! Schritte nach vorn und nur einen auf einmal.
//!
//! ⚑ **`Beide` heißt: beide Signaturen sind Pflicht** (UND, seit
//! 2026-12-04). Bis dahin hieß es „jede der beiden gilt“ (ODER), und
//! dieser Kommentar nannte es selbst die verwundbarste Stellung: Wer BLS
//! gebrochen hat, hätte darin gefälscht. Anlass der Änderung war die
//! Warnung von NSA, CISA und ONCD vom 2026-12-02, deren Inventar
//! pairing-basierte Kryptografie ausdrücklich nennt; mit einem Bruch in
//! Monaten statt Jahren ist ein ODER-Fenster offen. Unter UND ist `Beide`
//! die **stärkste** Stellung (eine Fälschung muss Pairing und Gitter
//! zugleich brechen), und `NurQuantensicher` spart nur noch die
//! BLS-Signatur ein.
//!
//! Die Folge für die Bedingung: Schon der Schritt nach `Beide` verlangt,
//! dass **alle** Validatoren einen quantensicheren Schlüssel
//! veröffentlicht haben, denn wer keinen hat, kann ab dann nicht mehr
//! gültig stimmen. Die Bedingung prüft der Konsens, nicht die Registry,
//! denn nur er kennt den Validator-Satz.

use borsh::{BorshDeserialize, BorshSerialize};

/// Welches Signaturverfahren eine Nachricht trägt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, BorshSerialize, BorshDeserialize)]
pub enum Signaturverfahren {
    /// BLS12-381 mit Proof-of-Possession. Das heutige Verfahren, und das
    /// einzige aggregierbare.
    Bls12_381,
    /// ML-DSA-87 (FIPS 204, Kategorie 5). **Format vorgesehen, Prüfung im
    /// Konsens nicht gebaut** (offene Entscheidung über die Kosten, siehe
    /// [`Signaturverfahren::signatur_len`]). Bis 2026-12-04 stand hier
    /// ML-DSA-65; die höchste Stufe, weil CNSA 2.0 sie verlangt und die
    /// Gitterverfahren gerade gezielt angegriffen werden (Stellungnahme des
    /// CIRG vom 2026-11-30: „choose the highest security level each
    /// application can support“). Dieselbe Stufe trägt die Freigabe eines
    /// Stands (`myl-freigabe`).
    MlDsa87,
}

impl Signaturverfahren {
    /// Länge eines öffentlichen Schlüssels in Byte.
    pub fn pubkey_len(&self) -> usize {
        match self {
            Self::Bls12_381 => 48,
            Self::MlDsa87 => 2592,
        }
    }

    /// Länge einer Signatur in Byte.
    ///
    /// ⚑ **Der Grund, warum der Wechsel nicht ansteht, steht in dieser
    /// Zahl.** Ein Polka-Zertifikat aggregiert heute beliebig viele
    /// Signaturen auf 96 Byte. ML-DSA aggregiert nicht: Bei 21
    /// Validatoren sind es 21 · 4 627 Byte, also 97 167 Byte, in jedem
    /// Rundenwechsel.
    pub fn signatur_len(&self) -> usize {
        match self {
            Self::Bls12_381 => 96,
            Self::MlDsa87 => 4627,
        }
    }

    /// Hält es einem Quantenrechner stand?
    pub fn ist_quantensicher(&self) -> bool {
        matches!(self, Self::MlDsa87)
    }

    /// Lassen sich viele Signaturen zu einer zusammenfassen?
    ///
    /// **Genau eine Antwort ist heute `true`, und das ist der Blocker.**
    pub fn aggregierbar(&self) -> bool {
        matches!(self, Self::Bls12_381)
    }
}

/// Ein öffentlicher Schlüssel mit seinem Verfahren.
///
/// Variabler Länge, weil die Verfahren verschieden lange Schlüssel
/// haben. Die Länge wird beim Anlegen gegen das Verfahren geprüft:
/// Ein Schlüssel falscher Länge ist kein Schlüssel, und er soll hier
/// auffallen und nicht erst bei der Prüfung.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct PqPublicKey {
    verfahren: Signaturverfahren,
    bytes: Vec<u8>,
}

/// Warum ein Schlüssel oder eine Signatur nicht angenommen wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PqFehler {
    /// Die Bytelänge passt nicht zum Verfahren.
    LaengePasstNicht {
        verfahren: Signaturverfahren,
        erwartet: usize,
        bekommen: usize,
    },
    /// Das Verfahren ist in der geltenden Stufe nicht zugelassen.
    VerfahrenNichtZugelassen {
        verfahren: Signaturverfahren,
        stufe: Signaturstufe,
    },
    /// Für dieses Verfahren gibt es noch keine Prüfung.
    PruefungNichtGebaut { verfahren: Signaturverfahren },
}

impl std::fmt::Display for PqFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LaengePasstNicht {
                verfahren,
                erwartet,
                bekommen,
            } => write!(
                f,
                "{:?} erwartet {} Byte, bekommen {}",
                verfahren, erwartet, bekommen
            ),
            Self::VerfahrenNichtZugelassen { verfahren, stufe } => write!(
                f,
                "{:?} ist in Stufe {:?} nicht zugelassen",
                verfahren, stufe
            ),
            Self::PruefungNichtGebaut { verfahren } => write!(
                f,
                "für {:?} gibt es noch keine Prüfung; das Format steht, das Verfahren nicht",
                verfahren
            ),
        }
    }
}

impl std::error::Error for PqFehler {}

impl PqPublicKey {
    /// Aus Verfahren und Bytes, mit Längenprüfung.
    pub fn neu(verfahren: Signaturverfahren, bytes: Vec<u8>) -> Result<Self, PqFehler> {
        let erwartet = verfahren.pubkey_len();
        if bytes.len() != erwartet {
            return Err(PqFehler::LaengePasstNicht {
                verfahren,
                erwartet,
                bekommen: bytes.len(),
            });
        }
        Ok(Self { verfahren, bytes })
    }

    /// Das Verfahren.
    pub fn verfahren(&self) -> Signaturverfahren {
        self.verfahren
    }

    /// Die rohen Bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Eine Signatur mit ihrem Verfahren.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct PqSignature {
    verfahren: Signaturverfahren,
    bytes: Vec<u8>,
}

impl PqSignature {
    /// Aus Verfahren und Bytes, mit Längenprüfung.
    pub fn neu(verfahren: Signaturverfahren, bytes: Vec<u8>) -> Result<Self, PqFehler> {
        let erwartet = verfahren.signatur_len();
        if bytes.len() != erwartet {
            return Err(PqFehler::LaengePasstNicht {
                verfahren,
                erwartet,
                bekommen: bytes.len(),
            });
        }
        Ok(Self { verfahren, bytes })
    }

    /// Das Verfahren.
    pub fn verfahren(&self) -> Signaturverfahren {
        self.verfahren
    }

    /// Die rohen Bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Welche Verfahren gerade gelten.
///
/// Die Reihenfolge der Varianten **ist** die zulässige Reihenfolge des
/// Übergangs; `as u64` gibt den Wert, der in der Governance-Registry
/// steht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, BorshSerialize, BorshDeserialize)]
pub enum Signaturstufe {
    /// Nur BLS12-381. Der heutige Zustand.
    NurKlassisch,
    /// Beide sind Pflicht (UND): jede Stimme trägt BLS **und** das
    /// quantensichere Verfahren, und nur wenn beide gelten, zählt sie.
    /// Erst zulässig, wenn **alle** Validatoren einen quantensicheren
    /// Schlüssel veröffentlicht haben.
    Beide,
    /// Nur das quantensichere Verfahren; BLS wird nicht mehr verlangt.
    NurQuantensicher,
}

impl Signaturstufe {
    /// Aus der Zahl in der Registry.
    pub fn aus_zahl(n: u64) -> Option<Self> {
        match n {
            0 => Some(Self::NurKlassisch),
            1 => Some(Self::Beide),
            2 => Some(Self::NurQuantensicher),
            _ => None,
        }
    }

    /// Die Zahl für die Registry.
    pub fn zahl(&self) -> u64 {
        match self {
            Self::NurKlassisch => 0,
            Self::Beide => 1,
            Self::NurQuantensicher => 2,
        }
    }

    /// ⚑ **Welche Verfahren eine Stimme tragen muss, alle zugleich.**
    ///
    /// Eine Prüfung einer Stimme prüft **jedes** genannte Verfahren und
    /// lässt sie nur zu, wenn jedes gilt. Ein Verfahren, das nicht genannt
    /// ist, macht nichts gültig, auch wenn seine Signatur dabei liegt.
    pub fn verlangt(&self) -> &'static [Signaturverfahren] {
        match self {
            Self::NurKlassisch => &[Signaturverfahren::Bls12_381],
            Self::Beide => &[Signaturverfahren::Bls12_381, Signaturverfahren::MlDsa87],
            Self::NurQuantensicher => &[Signaturverfahren::MlDsa87],
        }
    }

    /// ⚑ **Die Kernregel des Schalters: ein Schritt nach vorn, sonst
    /// nichts.**
    ///
    /// - **Kein Sprung.** `NurKlassisch` direkt auf `NurQuantensicher`
    ///   macht jeden Validator ungültig, der noch keinen zweiten
    ///   Schlüssel hat, und hält die Kette an.
    /// - **Kein Rückschritt.** Von `NurQuantensicher` zurück öffnet das
    ///   gebrochene Verfahren wieder, und zwar genau dann, wenn jemand
    ///   es gebrochen hat. Der Rückweg wäre der Angriff.
    /// - **Kein Stillstand als Änderung.** Gleich auf gleich ist keine
    ///   Änderung und wird als solche zurückgewiesen, damit ein
    ///   wirkungsloser Vorschlag nicht als Übergang durchgeht.
    pub fn uebergang_erlaubt(von: Self, nach: Self) -> bool {
        nach.zahl() == von.zahl() + 1
    }
}

// ---------------------------------------------------------------------------
// ML-DSA-87: Schluessel, Signatur, Pruefung (2026-12-04)
// ---------------------------------------------------------------------------

/// ⚑ **Die Kontexte nach FIPS 204, je Botschaftsart einer.** Jede Botschaft
/// traegt ohnehin ihr eigenes Trennzeichen; der Kontext ist die zweite,
/// unabhaengige Trennung, die das Verfahren selbst erzwingt. Eine Signatur
/// aus einem Kontext gilt in keinem anderen.
pub mod kontext {
    /// Stimme fuer einen Pruefpunkt (E8a, C1).
    pub const PRUEFPUNKT: &[u8] = b"myelith-pruefpunkt";
    /// Unterschrift des Blockerzeugers (E8a, C2).
    pub const ERZEUGER: &[u8] = b"myelith-erzeuger";
    /// Transaktion eines Kontos (E8c, C3).
    pub const TRANSAKTION: &[u8] = b"myelith-transaktion";
    /// Epochenankuendigung der Sitzungsschicht.
    pub const ANKUENDIGUNG: &[u8] = b"myelith-ankuendigung";
    /// Festlegung und Aufdeckung der hybriden Saat (E8b).
    pub const SAAT: &[u8] = b"myelith-saat";
    /// Zusage einer Freigabekette durch ein Gateway (getrennte Kenntnis, G3).
    pub const FREIGABE: &[u8] = b"myelith-freigabe";
    /// Eröffnung eines Kanals zu einem Gateway (getrennte Kenntnis, G4).
    pub const KANAL: &[u8] = b"myelith-kanal";
    /// ⚑ Die Kapsel eines Sitzungskanals samt Abschrift (2026-12-07, S1):
    /// unterschrieben mit dem Prüfschlüssel der Epoche, den die Ankündigung
    /// verbürgt.
    pub const KAPSEL: &[u8] = b"myelith-kapsel";
}

/// Laenge eines oeffentlichen ML-DSA-87-Schluessels (FIPS 204).
pub const ML_DSA_87_PK_LEN: usize = 2592;
/// Laenge einer ML-DSA-87-Signatur (FIPS 204).
pub const ML_DSA_87_SIG_LEN: usize = 4627;
/// Laenge der Saat, aus der der Schluessel entsteht (FIPS 204, `xi`).
pub const ML_DSA_SAAT_LEN: usize = 32;

type MlVk = ml_dsa::VerifyingKey<ml_dsa::MlDsa87>;
type MlSig = ml_dsa::Signature<ml_dsa::MlDsa87>;

fn rohe_bytes_schreiben<W: borsh::io::Write>(b: &[u8], w: &mut W) -> borsh::io::Result<()> {
    w.write_all(b)
}

fn rohe_bytes_lesen<R: borsh::io::Read, const N: usize>(r: &mut R) -> borsh::io::Result<Box<[u8; N]>> {
    let mut b = Box::new([0u8; N]);
    r.read_exact(&mut b[..])?;
    Ok(b)
}

/// ⚑ **So viele dekodierte Schluessel von Transaktionen haelt der Prozess**
/// (2026-12-08). Ein dekodierter Schluessel haelt die Matrix `A_hat` (8 mal
/// 7 Polynome) und die NTT von `2^d * t1`, rund 66 KB; 512 sind rund 34 MB.
///
/// 📌 Gemessen (`examples/mldsa_dekodiert.rs`, ML-DSA-87, ruhende
/// Maschine): je Pruefung 145 817 ns mit Dekodieren, 72 676 ns mit
/// gehaltenem Schluessel. Das Dekodieren (SHAKE128 fuer `A_hat`, NTT,
/// SHAKE256 fuer `tr`) ist die Haelfte jeder Pruefung.
///
/// ⛔️ **Gedeckelt, nicht am Schluessel.** Ein dekodierter Schluessel im
/// `Arc` von [`MlDsaSchluessel`] hielte jede gepruefte Transaktion im Mempool
/// 66 KB lang fest, bei 16 384 Plaetzen bis zu 1 GB. Der Zwischenspeicher
/// hier verdraengt den aeltesten Eintrag; haeufige Absender treffen ihn,
/// einmalige fallen wieder heraus.
pub const DEKODIERTE_SCHLUESSEL_HOECHSTENS: usize = 512;

/// ⚑ **Und so viele aller anderen Unterschriften** (Erzeuger, Stimmen,
/// Pruefpunkte, Ankuendigungen): Schluessel, die bleiben. 1 024 sind rund
/// 67 MB und decken einen Stimmsatz von 1 000 Mitgliedern.
///
/// ⛔️ **Ein eigener Teil, nach dem Kontext getrennt.** In einem gemeinsamen
/// Speicher verdraengten unter Last viele verschiedene Absender genau die
/// Schluessel des Stimmsatzes, die bei jedem Block gebraucht werden; die
/// Ersparnis fiele dort weg, wo sie zaehlt. Transaktionen
/// ([`kontext::TRANSAKTION`]) verdraengen hier nichts.
pub const BLEIBENDE_SCHLUESSEL_HOECHSTENS: usize = 1_024;

type RohSchluessel = std::sync::Arc<[u8; ML_DSA_87_PK_LEN]>;

/// Ein Teil des Zwischenspeichers, nach den vollen Bytes (verglichen wird
/// der ganze Schluessel, nie ein Abdruck: Eine Kollision waere eine Pruefung
/// mit dem falschen Schluessel). Der aelteste Eintrag faellt zuerst.
#[derive(Default)]
struct Teil {
    karte: std::collections::HashMap<RohSchluessel, std::sync::Arc<MlVk>>,
    folge: std::collections::VecDeque<RohSchluessel>,
}

impl Teil {
    fn hinein(&mut self, roh: &RohSchluessel, vk: &std::sync::Arc<MlVk>, deckel: usize) {
        if self.karte.contains_key(roh) {
            return;
        }
        while self.folge.len() >= deckel {
            match self.folge.pop_front() {
                Some(alt) => {
                    self.karte.remove(&alt);
                }
                None => break,
            }
        }
        self.karte.insert(roh.clone(), vk.clone());
        self.folge.push_back(roh.clone());
    }
}

/// Der Zwischenspeicher: Transaktionen und alles andere getrennt.
#[derive(Default)]
struct Dekodiert {
    transaktionen: Teil,
    bleibend: Teil,
}

fn dekodiert_speicher() -> &'static std::sync::Mutex<Dekodiert> {
    static SPEICHER: std::sync::OnceLock<std::sync::Mutex<Dekodiert>> = std::sync::OnceLock::new();
    SPEICHER.get_or_init(Default::default)
}

/// Der dekodierte Schluessel zu `roh`, aus dem Zwischenspeicher oder neu,
/// abgelegt in dem Teil, den `kontext` waehlt. Dekodiert wird ausserhalb
/// der Sperre; zwei Faeden, die denselben neuen Schluessel zugleich
/// brauchen, dekodieren ihn beide, und einer gewinnt.
fn dekodiert(roh: &RohSchluessel, kontext: &[u8]) -> Option<std::sync::Arc<MlVk>> {
    if let Ok(s) = dekodiert_speicher().lock() {
        if let Some(vk) = s.bleibend.karte.get(roh).or_else(|| s.transaktionen.karte.get(roh)) {
            return Some(vk.clone());
        }
    }
    let enc = ml_dsa::EncodedVerifyingKey::<ml_dsa::MlDsa87>::try_from(&roh[..]).ok()?;
    let vk = std::sync::Arc::new(MlVk::decode(&enc));
    if let Ok(mut s) = dekodiert_speicher().lock() {
        if kontext == kontext::TRANSAKTION {
            s.transaktionen.hinein(roh, &vk, DEKODIERTE_SCHLUESSEL_HOECHSTENS);
        } else {
            s.bleibend.hinein(roh, &vk, BLEIBENDE_SCHLUESSEL_HOECHSTENS);
        }
    }
    Some(vk)
}

/// Wie viele dekodierte Schluessel gerade gehalten werden, Transaktionen und
/// bleibende (fuer Proben).
pub fn dekodierte_schluessel() -> (usize, usize) {
    dekodiert_speicher().lock().map_or((0, 0), |s| (s.transaktionen.karte.len(), s.bleibend.karte.len()))
}

/// ⚑ **Ein oeffentlicher ML-DSA-87-Schluessel, feste Laenge.** Kodiert ohne
/// Laengenvorsatz (die Laenge ist Teil des Typs), also genau 2 592 Byte.
///
/// ⚑ **Geteilt (`Arc`), nicht kopiert:** Ein Stimmsatz fuehrt je Mitglied
/// den ganzen Schluessel, und Saetze werden geklont (Zustand, Belege, ein
/// Verweis beim Entfalten). Mit `Arc` kostet ein Klon einen Zeiger statt
/// 2 592 Byte; ein Verweis vervielfacht so keinen Speicher.
#[derive(Clone, PartialEq, Eq)]
pub struct MlDsaSchluessel(std::sync::Arc<[u8; ML_DSA_87_PK_LEN]>);

/// ⚑ **Eine ML-DSA-87-Signatur, feste Laenge**, 4 627 Byte ohne Vorsatz.
#[derive(Clone, PartialEq, Eq)]
pub struct MlDsaSignatur(Box<[u8; ML_DSA_87_SIG_LEN]>);

impl BorshSerialize for MlDsaSchluessel {
    fn serialize<W: borsh::io::Write>(&self, w: &mut W) -> borsh::io::Result<()> {
        rohe_bytes_schreiben(&self.0[..], w)
    }
}
impl BorshDeserialize for MlDsaSchluessel {
    fn deserialize_reader<R: borsh::io::Read>(r: &mut R) -> borsh::io::Result<Self> {
        Ok(Self(std::sync::Arc::from(rohe_bytes_lesen::<R, ML_DSA_87_PK_LEN>(r)?)))
    }
}
impl BorshSerialize for MlDsaSignatur {
    fn serialize<W: borsh::io::Write>(&self, w: &mut W) -> borsh::io::Result<()> {
        rohe_bytes_schreiben(&self.0[..], w)
    }
}
impl BorshDeserialize for MlDsaSignatur {
    fn deserialize_reader<R: borsh::io::Read>(r: &mut R) -> borsh::io::Result<Self> {
        Ok(Self(rohe_bytes_lesen::<R, ML_DSA_87_SIG_LEN>(r)?))
    }
}

impl std::fmt::Debug for MlDsaSchluessel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let fp = self.fingerabdruck();
        write!(f, "MlDsaSchluessel({:02x}{:02x}{:02x}{:02x}..)", fp[0], fp[1], fp[2], fp[3])
    }
}
impl std::fmt::Debug for MlDsaSignatur {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MlDsaSignatur({:02x}{:02x}..{:02x}{:02x})", self.0[0], self.0[1], self.0[ML_DSA_87_SIG_LEN - 2], self.0[ML_DSA_87_SIG_LEN - 1])
    }
}

impl MlDsaSchluessel {
    /// Aus genau 2 592 Byte.
    pub fn aus_bytes(b: &[u8]) -> Result<Self, PqFehler> {
        let a: [u8; ML_DSA_87_PK_LEN] = b.try_into().map_err(|_| PqFehler::LaengePasstNicht {
            verfahren: Signaturverfahren::MlDsa87,
            erwartet: ML_DSA_87_PK_LEN,
            bekommen: b.len(),
        })?;
        Ok(Self(std::sync::Arc::new(a)))
    }

    /// Die rohen Bytes.
    pub fn bytes(&self) -> &[u8; ML_DSA_87_PK_LEN] {
        &self.0
    }

    /// ⚑ **Der Fingerabdruck: SHA3-256 ueber den Schluessel.** Er geht in die
    /// Kennung ein ([`crate::ids`]), damit die Kennung beide Schluessel
    /// bindet, ohne 2 592 Byte mitzufuehren. SHA3, nicht SHA-256: ein
    /// zweites, unabhaengiges Bauprinzip neben dem SHA-256 der Kennung.
    pub fn fingerabdruck(&self) -> [u8; 32] {
        use sha3::Digest;
        sha3::Sha3_256::digest(&self.0[..]).into()
    }

    /// ⚑ **Gilt `signatur` ueber `botschaft` im `kontext`?** Nach FIPS 204
    /// (`ML-DSA.Verify` mit Kontext). Ein leerer oder zu langer Kontext ist
    /// ein Programmierfehler und gilt nie.
    pub fn gilt(&self, kontext: &[u8], botschaft: &[u8], signatur: &MlDsaSignatur) -> bool {
        if kontext.is_empty() || kontext.len() > 255 {
            return false;
        }
        let Some(vk) = dekodiert(&self.0, kontext) else { return false };
        let Ok(enc) = ml_dsa::EncodedSignature::<ml_dsa::MlDsa87>::try_from(&signatur.0[..]) else { return false };
        let Some(sig) = MlSig::decode(&enc) else { return false };
        vk.verify_with_context(botschaft, kontext, &sig)
    }

    /// ⚠️ **Fuer Proben:** der Schluessel aus der Saat `[b; 32]`.
    pub fn probe(b: u8) -> Self {
        MlDsaGeheimnis::aus_saat(&[b; 32]).oeffentlich().clone()
    }

    /// Als allgemeiner [`PqPublicKey`] (fuer das Feld des Validators).
    pub fn als_pq(&self) -> PqPublicKey {
        PqPublicKey { verfahren: Signaturverfahren::MlDsa87, bytes: self.0.to_vec() }
    }
}

impl MlDsaSignatur {
    /// Aus genau 4 627 Byte.
    pub fn aus_bytes(b: &[u8]) -> Result<Self, PqFehler> {
        let a: [u8; ML_DSA_87_SIG_LEN] = b.try_into().map_err(|_| PqFehler::LaengePasstNicht {
            verfahren: Signaturverfahren::MlDsa87,
            erwartet: ML_DSA_87_SIG_LEN,
            bekommen: b.len(),
        })?;
        Ok(Self(Box::new(a)))
    }

    /// Die rohen Bytes.
    pub fn bytes(&self) -> &[u8; ML_DSA_87_SIG_LEN] {
        &self.0
    }
}

/// ⚑ **Der geheime ML-DSA-87-Schluessel, aus einer Saat von 32 Byte.**
///
/// Die Saat ist das ganze Geheimnis (FIPS 204, `ML-DSA.KeyGen_internal(xi)`);
/// der erweiterte Schluessel wird einmal berechnet und gehalten (rund
/// 0,1 ms), nicht je Signatur.
///
/// ⚑ **Signiert wird abgesichert** (FIPS 204, Vorgabe; seit dem
/// 2026-12-07, vorher deterministisch): 32 Bytes Zufall des Betriebssystems
/// gehen als `rnd` in jede Unterschrift. 📌 Gegen deterministische
/// Gitterunterschriften gibt es Angriffe mit eingebrachten Fehlern, die aus
/// einer fehlerhaften und einer richtigen Unterschrift derselben Botschaft
/// den Schluessel gewinnen (Bruinderink und Pessl, TCHES 2018; Poddebniak
/// u. a., EuroS&P 2018); ein Knoten unterschreibt dauernd und ist Rowhammer
/// und Fehlinjektion ausgesetzt. Mit frischem `rnd` gibt es kein solches
/// Paar. Doppelbelege vergleichen den unterschriebenen Inhalt, nicht die
/// Unterschrift; eine neue Unterschrift derselben Botschaft ist kein
/// Widerspruch.
pub struct MlDsaGeheimnis {
    saat: zeroize::Zeroizing<[u8; ML_DSA_SAAT_LEN]>,
    sk: ml_dsa::SigningKey<ml_dsa::MlDsa87>,
    oeffentlich: MlDsaSchluessel,
}

impl std::fmt::Debug for MlDsaGeheimnis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MlDsaGeheimnis({:?})", self.oeffentlich)
    }
}

impl Clone for MlDsaGeheimnis {
    fn clone(&self) -> Self {
        Self::aus_saat(&self.saat)
    }
}

impl MlDsaGeheimnis {
    /// Aus der Saat.
    pub fn aus_saat(saat: &[u8; ML_DSA_SAAT_LEN]) -> Self {
        let mut s = ml_dsa::B32::default();
        s.copy_from_slice(saat);
        let sk = ml_dsa::SigningKey::<ml_dsa::MlDsa87>::from_seed(&s);
        zeroize::Zeroize::zeroize(&mut s);
        let enc = sk.expanded_key().verifying_key().encode();
        let mut pk = [0u8; ML_DSA_87_PK_LEN];
        pk.copy_from_slice(&enc);
        Self { saat: zeroize::Zeroizing::new(*saat), sk, oeffentlich: MlDsaSchluessel(std::sync::Arc::new(pk)) }
    }

    /// Die Saat, zum Speichern in der Schluesseldatei.
    pub fn saat(&self) -> &[u8; ML_DSA_SAAT_LEN] {
        &self.saat
    }

    /// Der oeffentliche Schluessel.
    pub fn oeffentlich(&self) -> &MlDsaSchluessel {
        &self.oeffentlich
    }

    /// Signiert `botschaft` im `kontext`, abgesichert mit frischem Zufall.
    ///
    /// Scheitern kann es nach FIPS 204 nur an einem Kontext ueber 255 Byte;
    /// die Kontexte sind die Konstanten aus [`kontext`], also nie. Darum
    /// ohne `Result`. ⚠️ Liefert das Betriebssystem keinen Zufall, wird
    /// deterministisch signiert (`rnd` null, ebenfalls FIPS 204): eine
    /// gueltige Unterschrift ohne den Schutz gegen Fehlerangriffe, statt
    /// eines Knotens, der nicht mehr unterschreibt.
    pub fn signiere(&self, kontext: &'static [u8], botschaft: &[u8]) -> MlDsaSignatur {
        let mut rnd = ml_dsa::B32::default();
        if getrandom::getrandom(&mut rnd).is_err() {
            rnd = ml_dsa::B32::default();
        }
        let s = self.signiere_mit(kontext, botschaft, &rnd);
        zeroize::Zeroize::zeroize(&mut rnd);
        s
    }

    /// Signiert mit `rnd` null, also deterministisch: zweimal dieselbe
    /// Unterschrift. Nur fuer Proben, die Unterschriften vergleichen; ein
    /// Knoten signiert mit [`Self::signiere`].
    pub fn signiere_deterministisch(&self, kontext: &'static [u8], botschaft: &[u8]) -> MlDsaSignatur {
        self.signiere_mit(kontext, botschaft, &ml_dsa::B32::default())
    }

    /// `ML-DSA.Sign` nach FIPS 204, Algorithmus 2: `M' = 0 ‖ |ctx| ‖ ctx ‖ M`,
    /// dann `ML-DSA.Sign_internal` mit `rnd`.
    fn signiere_mit(&self, kontext: &'static [u8], botschaft: &[u8], rnd: &ml_dsa::B32) -> MlDsaSignatur {
        let laenge = [u8::try_from(kontext.len()).expect("Kontext hat hoechstens 255 Byte")];
        let sig = self.sk.expanded_key().sign_internal(&[&[0u8], &laenge, kontext, botschaft], rnd);
        let enc = sig.encode();
        let mut b = Box::new([0u8; ML_DSA_87_SIG_LEN]);
        b.copy_from_slice(&enc);
        MlDsaSignatur(b)
    }
}

/// Trennzeichen der Kennung (Version 2: aus beiden Schluesseln).
/// ⚑ **Die Domäne des Zeugenhashes** (2026-12-04, H7).
pub const DST_ZEUGE: &[u8] = b"myelith-zeuge-v1\0";

/// ⚑ **Der Zeugenhash** (2026-12-04, H7): SHA3-256 über Domäne und die
/// Teile eines Zeugen (Schlüssel und Unterschriften), je mit Länge. Der
/// Blockhash deckt einen Zeugen nur über diesen Hash (wie die `txid` bei
/// BIP 141 die Zeugen nicht deckt, die `wtxid` sie aber bindet); ein Archiv
/// darf den Zeugen nach der Sperrfrist durch ihn ersetzen.
pub fn zeugenhash(teile: &[&[u8]]) -> [u8; 32] {
    use sha3::Digest;
    let mut h = sha3::Sha3_256::new();
    h.update(DST_ZEUGE);
    for t in teile {
        h.update((t.len() as u64).to_le_bytes());
        h.update(t);
    }
    h.finalize().into()
}

/// ⚑ **Die ML-DSA-Unterschriften eines Zertifikats, voll oder gekürzt**
/// (2026-12-04, H7): der Blockhash deckt die Liste nur über [`zeugenhash`].
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum PqListe {
    /// Je Unterzeichner eine Unterschrift, in dessen Reihenfolge.
    Voll(Vec<MlDsaSignatur>),
    /// Der Hash über die volle Liste.
    Gekuerzt([u8; 32]),
}

impl PqListe {
    /// SHA3-256 über Domäne, Länge und jede Unterschrift; in beiden Formen
    /// derselbe.
    pub fn zeugenhash(&self) -> [u8; 32] {
        match self {
            Self::Voll(liste) => {
                let teile: Vec<&[u8]> = liste.iter().map(|s| &s.bytes()[..]).collect();
                zeugenhash(&teile)
            }
            Self::Gekuerzt(z) => *z,
        }
    }

    /// Die Unterschriften, nur in der vollen Form.
    pub fn voll(&self) -> Option<&[MlDsaSignatur]> {
        match self {
            Self::Voll(l) => Some(l),
            Self::Gekuerzt(_) => None,
        }
    }

    /// Die gekürzte Form.
    pub fn gekuerzt(&self) -> Self {
        Self::Gekuerzt(self.zeugenhash())
    }
}

pub const DST_KENNUNG: &[u8] = b"myelith-kennung-v2\0";

/// ⚑ **Der Kennschluessel: woraus eine Kennung (`Address`, `MinerId`)
/// entsteht** (E8c, 2026-12-04).
///
/// Der BLS-Schluessel und der **Fingerabdruck** des ML-DSA-87-Schluessels
/// ([`MlDsaSchluessel::fingerabdruck`]), zusammen 80 Byte. Die Kennung ist
/// `SHA-256(DST_KENNUNG ‖ BLS ‖ Fingerabdruck)`.
///
/// **Warum beide in die Kennung und nicht der zweite in ein Register:**
/// Eine Kennung, die beide Schluessel bindet, beglaubigt sich selbst. Wer
/// BLS bricht, kann keinen eigenen quantensicheren Schluessel unter eine
/// fremde Kennung schieben, denn der Fingerabdruck stuende anders in der
/// Kennung. Ein nachtraeglich eingetragener Schluessel dagegen ist ein
/// Wettlauf: Wer zuerst eintraegt, besitzt das Konto, und nach einem Bruch
/// ist das der Brecher. Der Fingerabdruck statt des ganzen Schluessels,
/// damit Botschaften, die nur BLS tragen, 32 Byte statt 2 592 mitfuehren.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Kennschluessel {
    /// Der BLS-Schluessel.
    pub bls: crate::bls::BlsPublicKey,
    /// SHA3-256 ueber den ML-DSA-87-Schluessel.
    pub pq: [u8; 32],
}

impl std::hash::Hash for Kennschluessel {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.bls.0.hash(h);
        self.pq.hash(h);
    }
}

impl Kennschluessel {
    /// Aus beiden oeffentlichen Schluesseln.
    pub fn neu(bls: crate::bls::BlsPublicKey, pq: &MlDsaSchluessel) -> Self {
        Self { bls, pq: pq.fingerabdruck() }
    }

    /// ⚑ **Die Kennung, an genau dieser Stelle berechnet.**
    pub fn kennung(&self) -> [u8; 32] {
        let mut b = Vec::with_capacity(DST_KENNUNG.len() + 48 + 32);
        b.extend_from_slice(DST_KENNUNG);
        b.extend_from_slice(&self.bls.0);
        b.extend_from_slice(&self.pq);
        crate::hash::Hash::sha256(&b).0
    }

    /// ⚠️ **Nur fuer Proben:** ein Kennschluessel zu einem BLS-Schluessel,
    /// dessen Fingerabdruck zu keinem ML-DSA-Schluessel gehoert (SHA3-256
    /// ueber `probe ‖ BLS`). Wo eine ML-DSA-Signatur verlangt wird, kann
    /// niemand fuer ihn signieren; er schliesst also, statt zu oeffnen.
    pub fn probe(bls: crate::bls::BlsPublicKey) -> Self {
        use sha3::Digest;
        let mut h = sha3::Sha3_256::new();
        h.update(b"myelith-kennschluessel-probe\0");
        h.update(bls.0);
        Self { bls, pq: h.finalize().into() }
    }

    /// Gehoert `pq` zu diesem Kennschluessel?
    pub fn traegt(&self, pq: &MlDsaSchluessel) -> bool {
        self.pq == pq.fingerabdruck()
    }
}

/// ⚑ **Der Schluesselbund: beide geheimen Schluessel eines Kontos oder
/// Knotens** (2026-12-04). Wer im Namen einer Kennung handelt, braucht
/// beide, denn jede quantensicher gedeckte Botschaft traegt beide
/// Signaturen (UND).
///
/// ⚠️ Die ML-DSA-Saat wird **nie aus dem BLS-Schluessel** abgeleitet: Wer
/// BLS bricht, berechnet den geheimen BLS-Skalar aus dem oeffentlichen
/// Schluessel und haette damit auch eine daraus abgeleitete Saat.
///
/// ⚑ **Wohl aber aus dem Ausgangsmaterial der Schluesseldatei**
/// ([`Self::aus_ausgangsmaterial`], [`ml_dsa_saat_aus_ausgangsmaterial`]):
/// Der BLS-Skalar entsteht daraus ueber HKDF (EIP-2333), die ML-DSA-Saat
/// ueber SHA3-256 mit eigenem Trennzeichen. Aus dem Skalar fuehrt kein Weg
/// zurueck zum Ausgangsmaterial (Urbildresistenz, gegen Grover noch 2^128
/// bei 256 Bit); ein Bruch von BLS laesst die Saat also unberuehrt. Der
/// Gewinn: Jede bestehende Schluesseldatei traegt ihren ML-DSA-Schluessel
/// schon, ohne neues Format.
#[derive(Clone)]
pub struct Schluesselbund {
    /// Der geheime BLS-Schluessel.
    pub bls: crate::bls::BlsSecretKey,
    /// Der geheime ML-DSA-87-Schluessel.
    pub pq: MlDsaGeheimnis,
}

impl std::fmt::Debug for Schluesselbund {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Schluesselbund({:?})", self.pq.oeffentlich())
    }
}

/// Trennzeichen der ML-DSA-Saat aus dem Ausgangsmaterial.
pub const DST_ML_DSA_SAAT: &[u8] = b"myelith-ml-dsa-saat-v1\0";

/// ⚑ **Die ML-DSA-Saat aus dem Ausgangsmaterial einer Schluesseldatei:**
/// `SHA3-256(DST_ML_DSA_SAAT ‖ u8(Laenge) ‖ Material)`.
pub fn ml_dsa_saat_aus_ausgangsmaterial(material: &[u8]) -> [u8; ML_DSA_SAAT_LEN] {
    use sha3::Digest;
    let mut h = sha3::Sha3_256::new();
    h.update(DST_ML_DSA_SAAT);
    h.update([material.len().min(255) as u8]);
    h.update(material);
    h.finalize().into()
}

impl Schluesselbund {
    /// ⚑ **Aus dem Ausgangsmaterial einer Schluesseldatei** (32 oder 64
    /// Byte): BLS wie [`crate::bls::BlsSecretKey::aus_ausgangsmaterial`],
    /// ML-DSA aus [`ml_dsa_saat_aus_ausgangsmaterial`].
    pub fn aus_ausgangsmaterial(material: &[u8]) -> Result<Self, crate::bls::BlsError> {
        let bls = crate::bls::BlsSecretKey::aus_ausgangsmaterial(material)?;
        let mut saat = ml_dsa_saat_aus_ausgangsmaterial(material);
        let pq = MlDsaGeheimnis::aus_saat(&saat);
        zeroize::Zeroize::zeroize(&mut saat);
        Ok(Self { bls, pq })
    }

    /// Aus beiden Schluesseln.
    pub fn neu(bls: crate::bls::BlsSecretKey, pq: MlDsaGeheimnis) -> Self {
        Self { bls, pq }
    }

    /// ⚠️ **Fuer Proben:** BLS aus `key_gen([b; 32])`, ML-DSA aus der Saat
    /// `SHA3-256("probe" ‖ b)`.
    pub fn probe(b: u8) -> Self {
        use sha3::Digest;
        let bls = crate::bls::BlsSecretKey::key_gen(&[b; 32]).expect("key_gen mit 32 Byte gelingt");
        let saat: [u8; 32] = sha3::Sha3_256::digest([b"myelith-probe-ml-dsa\0".as_slice(), &[b]].concat()).into();
        Self { bls, pq: MlDsaGeheimnis::aus_saat(&saat) }
    }

    /// Der Kennschluessel.
    pub fn kennschluessel(&self) -> Result<Kennschluessel, crate::bls::BlsError> {
        Ok(Kennschluessel::neu(self.bls.public_key()?, self.pq.oeffentlich()))
    }

    /// Beide oeffentlichen Schluessel, ganz.
    pub fn doppelschluessel(&self) -> Result<Doppelschluessel, crate::bls::BlsError> {
        Ok(Doppelschluessel { bls: self.bls.public_key()?, pq: self.pq.oeffentlich().clone() })
    }
}

/// ⚑ **Die beiden oeffentlichen Schluessel eines Mitglieds**, ganz
/// (2026-12-04): BLS und ML-DSA-87. Wo geprueft wird, braucht es den ganzen
/// ML-DSA-Schluessel, nicht nur den Fingerabdruck; so fuehrt ihn der
/// Stimmsatz.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Doppelschluessel {
    /// Der BLS-Schluessel.
    pub bls: crate::bls::BlsPublicKey,
    /// Der ML-DSA-87-Schluessel.
    pub pq: MlDsaSchluessel,
}

impl Doppelschluessel {
    /// Der Kennschluessel dazu.
    pub fn kennschluessel(&self) -> Kennschluessel {
        Kennschluessel::neu(self.bls, &self.pq)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚑ **Der Zwischenspeicher der dekodierten Schluessel aendert kein
    /// Urteil** (2026-12-08): dieselbe Unterschrift gilt mit kaltem und mit
    /// warmem Speicher, die eines anderen Schluessels gilt nie, auch wenn
    /// dessen Eintrag schon liegt; und der Speicher bleibt unter seinem
    /// Deckel, wenn mehr Schluessel kommen, als er haelt.
    #[test]
    fn dekodierte_schluessel_aendern_kein_urteil_und_bleiben_gedeckelt() {
        let a = MlDsaGeheimnis::aus_saat(&[201; 32]);
        let b = MlDsaGeheimnis::aus_saat(&[202; 32]);
        let sig = a.signiere(b"myelith-probe", b"botschaft");
        assert!(a.oeffentlich().gilt(b"myelith-probe", b"botschaft", &sig), "kalt");
        assert!(a.oeffentlich().gilt(b"myelith-probe", b"botschaft", &sig), "warm");
        assert!(!b.oeffentlich().gilt(b"myelith-probe", b"botschaft", &sig), "fremder Schluessel");
        assert!(!b.oeffentlich().gilt(b"myelith-probe", b"botschaft", &sig), "fremder Schluessel, warm");
        assert!(!a.oeffentlich().gilt(b"myelith-probe", b"andere", &sig), "andere Botschaft");
        let tx_sig = a.signiere(kontext::TRANSAKTION, b"botschaft");
        assert!(a.oeffentlich().gilt(kontext::TRANSAKTION, b"botschaft", &tx_sig), "derselbe Schluessel, anderer Kontext");
        assert!(!a.oeffentlich().gilt(kontext::TRANSAKTION, b"botschaft", &sig), "eine Unterschrift gilt nur in ihrem Kontext");
        // Mehr Transaktionsschluessel, als der Teil haelt: Er bleibt unter
        // seinem Deckel, und der bleibende Schluessel `a` faellt nicht.
        for i in 0..(DEKODIERTE_SCHLUESSEL_HOECHSTENS + 8) {
            let mut saat = [0u8; 32];
            saat[..8].copy_from_slice(&(i as u64).to_le_bytes());
            saat[31] = 7;
            let g = MlDsaGeheimnis::aus_saat(&saat);
            let _ = g.oeffentlich().gilt(kontext::TRANSAKTION, b"x", &tx_sig);
        }
        let (tx, bleibend) = dekodierte_schluessel();
        assert!(tx <= DEKODIERTE_SCHLUESSEL_HOECHSTENS, "{tx}");
        assert!(bleibend <= BLEIBENDE_SCHLUESSEL_HOECHSTENS, "{bleibend}");
        let roh = a.oeffentlich().0.clone();
        assert!(dekodiert_speicher().lock().map(|s| s.bleibend.karte.contains_key(&roh)).unwrap_or(false), "a bleibt");
        assert!(a.oeffentlich().gilt(b"myelith-probe", b"botschaft", &sig), "nach dem Verdraengen");
    }

    /// ⚑ **Die Kernregel des Schalters, über alle neun Paare.**
    ///
    /// Nicht drei Beispiele, sondern die volle Tabelle: Genau zwei
    /// Übergänge sind erlaubt, die anderen sieben nicht. Ein Test über
    /// Beispiele ließe offen, ob der Rückweg wirklich zu ist.
    #[test]
    fn nur_ein_schritt_nach_vorn_ist_erlaubt() {
        use Signaturstufe::*;
        let alle = [NurKlassisch, Beide, NurQuantensicher];
        let mut erlaubt = Vec::new();
        for von in alle {
            for nach in alle {
                if Signaturstufe::uebergang_erlaubt(von, nach) {
                    erlaubt.push((von, nach));
                }
            }
        }
        assert_eq!(
            erlaubt,
            vec![(NurKlassisch, Beide), (Beide, NurQuantensicher)],
            "die erlaubten Uebergaenge stimmen nicht"
        );
    }

    /// Der Sprung über das Fenster hinweg ist gesperrt, und das ist der
    /// Fall, der die Kette anhalten würde.
    #[test]
    fn der_sprung_ueber_das_fenster_ist_gesperrt() {
        assert!(!Signaturstufe::uebergang_erlaubt(
            Signaturstufe::NurKlassisch,
            Signaturstufe::NurQuantensicher
        ));
    }

    /// Der Rückweg ist gesperrt, und er wäre der Angriff: Wer das
    /// klassische Verfahren gebrochen hat, will genau ihn.
    #[test]
    fn der_rueckweg_ist_gesperrt() {
        assert!(!Signaturstufe::uebergang_erlaubt(
            Signaturstufe::NurQuantensicher,
            Signaturstufe::Beide
        ));
        assert!(!Signaturstufe::uebergang_erlaubt(
            Signaturstufe::Beide,
            Signaturstufe::NurKlassisch
        ));
    }

    /// Welche Stufe welche Verfahren verlangt, vollständig. ⚑ `Beide`
    /// verlangt beide (UND), nicht eines von beiden.
    #[test]
    fn jede_stufe_verlangt_genau_das_was_sie_soll() {
        use Signaturstufe::*;
        use Signaturverfahren::*;
        assert_eq!(NurKlassisch.verlangt(), &[Bls12_381]);
        assert_eq!(Beide.verlangt(), &[Bls12_381, MlDsa87]);
        assert_eq!(NurQuantensicher.verlangt(), &[MlDsa87]);
    }

    /// Die Längen sind die von FIPS 204 für ML-DSA-87.
    #[test]
    fn ml_dsa_87_laengen_wie_fips_204() {
        assert_eq!(Signaturverfahren::MlDsa87.pubkey_len(), 2592);
        assert_eq!(Signaturverfahren::MlDsa87.signatur_len(), 4627);
        assert!(Signaturverfahren::MlDsa87.ist_quantensicher() && !Signaturverfahren::MlDsa87.aggregierbar());
    }

    /// Die Zahl in der Registry und die Stufe gehören zusammen, in
    /// beide Richtungen. Ohne den Rundgang könnte die Registry eine
    /// Stufe führen, die niemand lesen kann.
    #[test]
    fn zahl_und_stufe_passen_in_beide_richtungen() {
        use Signaturstufe::*;
        for s in [NurKlassisch, Beide, NurQuantensicher] {
            assert_eq!(Signaturstufe::aus_zahl(s.zahl()), Some(s));
        }
        assert_eq!(Signaturstufe::aus_zahl(3), None, "3 ist keine Stufe");
        assert_eq!(Signaturstufe::aus_zahl(u64::MAX), None);
    }

    /// Ein Schlüssel oder eine Signatur falscher Länge wird beim Anlegen
    /// abgewiesen, nicht erst bei der Prüfung.
    #[test]
    fn falsche_laengen_fallen_beim_anlegen_auf() {
        use Signaturverfahren::*;
        assert!(PqPublicKey::neu(Bls12_381, vec![0; 48]).is_ok());
        assert!(PqPublicKey::neu(Bls12_381, vec![0; 47]).is_err());
        assert!(PqPublicKey::neu(MlDsa87, vec![0; 2592]).is_ok());
        assert!(PqPublicKey::neu(MlDsa87, vec![0; 2591]).is_err());
        assert!(PqSignature::neu(Bls12_381, vec![0; 96]).is_ok());
        assert!(PqSignature::neu(MlDsa87, vec![0; 4627]).is_ok());
        assert!(PqSignature::neu(MlDsa87, vec![0; 96]).is_err());
    }

    /// ⚑ Der Grund, warum der Wechsel nicht ansteht, als Zahl.
    ///
    /// Genau ein Verfahren aggregiert. Ohne diesen Test stünde die
    /// Aussage nur im Fließtext, und ein späterer Zusatz eines
    /// aggregierbaren Verfahrens fiele nirgends auf.
    #[test]
    fn genau_ein_verfahren_aggregiert_und_es_ist_das_klassische() {
        use Signaturverfahren::*;
        assert!(Bls12_381.aggregierbar() && !Bls12_381.ist_quantensicher());
        assert!(!MlDsa87.aggregierbar() && MlDsa87.ist_quantensicher());
        // Und die Kosten: 21 Validatoren, einmal aggregiert gegen
        // einzeln.
        let n = 21;
        assert_eq!(Bls12_381.signatur_len(), 96, "ein Aggregat, gleich wie viele");
        assert_eq!(n * MlDsa87.signatur_len(), 97_167, "21 einzelne");
    }

    #[test]
    fn schluessel_und_signatur_ueberleben_borsh() {
        let k = PqPublicKey::neu(Signaturverfahren::MlDsa87, vec![7; 2592]).expect("Schlüssel");
        let roh = borsh::to_vec(&k).expect("serialisieren");
        assert_eq!(borsh::from_slice::<PqPublicKey>(&roh).expect("lesen"), k);

        let s = PqSignature::neu(Signaturverfahren::Bls12_381, vec![3; 96]).expect("Signatur");
        let roh = borsh::to_vec(&s).expect("serialisieren");
        assert_eq!(borsh::from_slice::<PqSignature>(&roh).expect("lesen"), s);
    }

    /// Signieren und Pruefen im selben Kontext gilt; jeder andere Kontext,
    /// jede andere Botschaft, jeder fremde Schluessel nicht.
    #[test]
    fn ml_dsa_gilt_nur_mit_kontext_botschaft_und_schluessel() {
        let g = MlDsaGeheimnis::aus_saat(&[7; 32]);
        let fremd = MlDsaGeheimnis::aus_saat(&[8; 32]);
        let s = g.signiere(kontext::PRUEFPUNKT, b"botschaft");
        assert!(g.oeffentlich().gilt(kontext::PRUEFPUNKT, b"botschaft", &s));
        assert!(!g.oeffentlich().gilt(kontext::ERZEUGER, b"botschaft", &s), "anderer Kontext");
        assert!(!g.oeffentlich().gilt(kontext::PRUEFPUNKT, b"botschafT", &s), "andere Botschaft");
        assert!(!fremd.oeffentlich().gilt(kontext::PRUEFPUNKT, b"botschaft", &s), "fremder Schluessel");
        assert!(!g.oeffentlich().gilt(b"", b"botschaft", &s), "leerer Kontext gilt nie");
        // ⚑ Abgesichert (2026-12-07): zweimal eine andere Signatur, beide
        //   gueltig. Deterministisch zweimal dieselbe, und genau die, die
        //   `sign_deterministic` der Kiste liefert (die Form von `M'` stimmt).
        let t = g.signiere(kontext::PRUEFPUNKT, b"botschaft");
        assert_ne!(s, t, "frischer Zufall je Unterschrift");
        assert!(g.oeffentlich().gilt(kontext::PRUEFPUNKT, b"botschaft", &t));
        let d = g.signiere_deterministisch(kontext::PRUEFPUNKT, b"botschaft");
        assert_eq!(d, g.signiere_deterministisch(kontext::PRUEFPUNKT, b"botschaft"));
        let kiste = g.sk.expanded_key().sign_deterministic(b"botschaft", kontext::PRUEFPUNKT).expect("signieren").encode();
        assert_eq!(&d.bytes()[..], &kiste[..], "dieselbe Form wie FIPS 204, Algorithmus 2");
        assert!(g.oeffentlich().gilt(kontext::PRUEFPUNKT, b"botschaft", &d));
    }

    /// Jedes gekippte Byte der Signatur oder des Schluessels macht sie
    /// ungueltig (Stichprobe ueber die ganze Laenge).
    #[test]
    fn ml_dsa_kein_gekipptes_byte_gilt() {
        let g = MlDsaGeheimnis::aus_saat(&[3; 32]);
        let s = g.signiere(kontext::SAAT, b"x");
        for i in (0..ML_DSA_87_SIG_LEN).step_by(97).chain([ML_DSA_87_SIG_LEN - 1]) {
            let mut b = *s.bytes();
            b[i] ^= 1;
            let s2 = MlDsaSignatur::aus_bytes(&b).expect("Laenge");
            assert!(!g.oeffentlich().gilt(kontext::SAAT, b"x", &s2), "Signaturbyte {i}");
        }
        for i in (0..ML_DSA_87_PK_LEN).step_by(131).chain([ML_DSA_87_PK_LEN - 1]) {
            let mut b = *g.oeffentlich().bytes();
            b[i] ^= 1;
            let k2 = MlDsaSchluessel::aus_bytes(&b).expect("Laenge");
            assert!(!k2.gilt(kontext::SAAT, b"x", &s), "Schluesselbyte {i}");
        }
    }

    /// Borsh ohne Laengenvorsatz, und der Rundgang haelt.
    #[test]
    fn ml_dsa_borsh_feste_laenge() {
        let g = MlDsaGeheimnis::aus_saat(&[1; 32]);
        let s = g.signiere(kontext::ERZEUGER, b"b");
        let rs = borsh::to_vec(&s).expect("kodieren");
        let rk = borsh::to_vec(g.oeffentlich()).expect("kodieren");
        assert_eq!((rs.len(), rk.len()), (ML_DSA_87_SIG_LEN, ML_DSA_87_PK_LEN));
        assert_eq!(borsh::from_slice::<MlDsaSignatur>(&rs).expect("lesen"), s);
        assert_eq!(&borsh::from_slice::<MlDsaSchluessel>(&rk).expect("lesen"), g.oeffentlich());
        assert!(borsh::from_slice::<MlDsaSignatur>(&rs[1..]).is_err(), "zu kurz");
        assert_eq!(g.oeffentlich().als_pq().bytes(), &g.oeffentlich().bytes()[..]);
    }

    /// Aus derselben Saat derselbe Schluessel, aus einer anderen ein
    /// anderer. Die NIST-Vektoren fuer diese Kiste und Fassung laufen in
    /// `myl-freigabe` (tests/acvp.rs).
    #[test]
    fn ml_dsa_aus_saat_ist_bestimmt() {
        let a = MlDsaGeheimnis::aus_saat(&[0x42; 32]);
        let b = MlDsaGeheimnis::aus_saat(&[0x42; 32]);
        assert_eq!(a.oeffentlich(), b.oeffentlich());
        assert_ne!(a.oeffentlich(), MlDsaGeheimnis::aus_saat(&[0x43; 32]).oeffentlich());
        assert_eq!(a.clone().oeffentlich(), a.oeffentlich());
    }

    /// Die Kennung haengt an beiden Schluesseln: Ein anderer ML-DSA-Schluessel
    /// unter demselben BLS-Schluessel ergibt eine andere Kennung.
    #[test]
    fn die_kennung_bindet_beide_schluessel() {
        let bls = crate::bls::BlsSecretKey::key_gen(&[5; 32]).expect("bls").public_key().expect("pk");
        let a = MlDsaGeheimnis::aus_saat(&[1; 32]);
        let b = MlDsaGeheimnis::aus_saat(&[2; 32]);
        let ka = Kennschluessel::neu(bls, a.oeffentlich());
        let kb = Kennschluessel::neu(bls, b.oeffentlich());
        assert_ne!(ka.kennung(), kb.kennung(), "fremder ML-DSA-Schluessel, gleiche Kennung");
        assert!(ka.traegt(a.oeffentlich()) && !ka.traegt(b.oeffentlich()));
        assert_ne!(ka.kennung(), crate::hash::Hash::sha256(&bls.0).0, "noch die alte Ableitung");
        let bls2 = crate::bls::BlsSecretKey::key_gen(&[6; 32]).expect("bls").public_key().expect("pk");
        assert_ne!(ka.kennung(), Kennschluessel::neu(bls2, a.oeffentlich()).kennung());
        assert_eq!(crate::ids::MinerId::aus_schluessel(&ka).as_bytes(), &ka.kennung());
    }

    /// Die ML-DSA-Saat haengt am Ausgangsmaterial, nicht am BLS-Skalar:
    /// Zwei Materialien mit demselben Skalar gibt es nicht zu bauen, aber
    /// jedes Material ergibt seine eigene Saat, und die Ableitung ist fest.
    #[test]
    fn die_ml_dsa_saat_folgt_aus_dem_ausgangsmaterial() {
        let a = Schluesselbund::aus_ausgangsmaterial(&[1; 32]).expect("a");
        let b = Schluesselbund::aus_ausgangsmaterial(&[1; 32]).expect("b");
        assert_eq!(a.kennschluessel().unwrap(), b.kennschluessel().unwrap());
        let c = Schluesselbund::aus_ausgangsmaterial(&[2; 32]).expect("c");
        assert_ne!(a.pq.oeffentlich(), c.pq.oeffentlich());
        assert_ne!(ml_dsa_saat_aus_ausgangsmaterial(&[1; 32]), ml_dsa_saat_aus_ausgangsmaterial(&[1; 64]));
        // Nicht der BLS-Skalar: Die Saat ist eine andere als jede, die aus
        // den Bytes des Skalars entstuende.
        let skalar = a.bls.geheime_bytes();
        assert_ne!(ml_dsa_saat_aus_ausgangsmaterial(&skalar), *a.pq.saat());
    }
    /// ⚑ **H7: Der Zeugenhash bindet jedes Byte und die Grenzen der Teile.**
    #[test]
    fn der_zeugenhash_bindet_jedes_byte_und_die_grenzen() {
        let b = Schluesselbund::probe(3);
        let sig = b.pq.signiere(kontext::TRANSAKTION, b"tx");
        let h = zeugenhash(&[&b.pq.oeffentlich().bytes()[..], &sig.bytes()[..]]);
        let mut bytes = *sig.bytes();
        bytes[100] ^= 1;
        assert_ne!(zeugenhash(&[&b.pq.oeffentlich().bytes()[..], &bytes[..]]), h);
        // ⛔️ Dieselben Bytes anders geteilt geben einen anderen Hash.
        assert_ne!(zeugenhash(&[b"ab", b"c"]), zeugenhash(&[b"a", b"bc"]));
        let liste = PqListe::Voll(vec![sig.clone(), sig]);
        assert_eq!(liste.gekuerzt().zeugenhash(), liste.zeugenhash());
        assert_ne!(PqListe::Voll(vec![]).zeugenhash(), liste.zeugenhash());
    }

}
