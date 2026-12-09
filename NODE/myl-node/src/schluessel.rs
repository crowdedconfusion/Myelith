//! Der Konsensschlüssel eines Knotens, getrennt vom Netzschlüssel.
//!
//! # Zwei Schlüssel, und warum nicht einer
//!
//! Ein Knoten führt zwei Geheimnisse: die **Netzidentität**
//! (`myl_net::NodeIdentity`, ed25519, bestimmt die PeerId) und den
//! **Konsensschlüssel** (BLS12-381, bestimmt die Stimme). Beide aus
//! einer gemeinsamen Saat abzuleiten wäre ein Geheimnis weniger zu
//! verwalten, war aber am 2026-08-25 ausdrücklich nicht die
//! Entscheidung: **Ein Leck kompromittierte dann beide Ebenen
//! gleichzeitig**, und die Trennung von „wer ist das im Netz" und „wessen
//! Stimme ist das im Konsens" wäre aufgegeben.
//!
//! Die Trennung hat einen zweiten Nutzen: Die Netzidentität darf
//! wechseln, ohne dass die Stimme wechselt. Ein Knoten, der umzieht,
//! bleibt derselbe Validator.
//!
//! # ⚑ Die Herkunft ist die Trennlinie, nicht der Code
//!
//! [`crate::validatorsatz`] hält denselben Gedanken für die
//! Probeschlüssel fest: Dieselbe Prüffunktion arbeitet gegen echte und
//! gegen abgeleitete Schlüssel, der Unterschied liegt allein in der
//! **Herkunft**. Deshalb trägt [`Konsensschluessel`] seine Herkunft mit
//! sich und der Knoten schreibt sie in jede Startzeile des
//! Betriebsprotokolls.
//!
//! **Das ist die Antwort auf einen benannten Einwand.** Ein Schalter,
//! den man später einbaut, ist ein Schalter, den jemand vergisst. Hier
//! gibt es keinen Vorgabewert: [`Konsensschluessel::aus_datei`] und
//! [`Konsensschluessel::probe`] sind zwei verschiedene Aufrufe, und wer
//! den zweiten nimmt, bekommt [`Herkunft::Probelauf`] und damit eine
//! Protokollzeile, die es nennt.
//!
//! # Was in der Datei steht
//!
//! Das **Schlüsselmaterial** (IKM, 32 Bytes hex), nicht der Skalar.
//! `myl_types::BlsSecretKey` gibt seine Bytes bewusst nicht heraus und
//! entsteht nur über `key_gen(ikm)`; das ist deterministisch, also ist
//! die Saat der Schlüssel.
//!
//! ⚑ **Seit 2026-12-04 zwei Schlüssel aus demselben Material** (E8a): BLS wie
//! bisher, dazu ML-DSA-87 aus `SHA3-256(Trennzeichen ‖ Material)`
//! (`myl_types::pq::Schluesselbund::aus_ausgangsmaterial`). Das Format der
//! Datei bleibt; jede bestehende Datei trägt ihren ML-DSA-Schlüssel schon.
//! Aus dem BLS-Skalar folgt die ML-DSA-Saat nicht: Wer BLS bricht, hat den
//! Skalar, nicht das Material.
//!
//! Die Datei wird mit Rechten `0600` geschrieben, und
//! [`Konsensschluessel::aus_datei`] **weigert sich**, eine Datei zu
//! lesen, die für Gruppe oder Welt zugänglich ist. Ein geheimer
//! Schlüssel, den das halbe System lesen kann, ist kein Geheimnis, und
//! ein stiller Start mit einem solchen Schlüssel wäre die Art Fehler,
//! die erst im Nachhinein auffällt.

use std::fs;
use std::path::{Path, PathBuf};

use myl_types::bls::{BlsProofOfPossession, BlsPublicKey, BlsSecretKey, BlsSignature};
use myl_types::pq::{Doppelschluessel, Kennschluessel, MlDsaGeheimnis, MlDsaSchluessel, Schluesselbund};
use myl_types::hash::Hash;
use myl_types::ids::MinerId;

/// Länge des Schlüsselmaterials in Bytes.
///
/// 32, weil `draft-irtf-cfrg-bls-signature` §2.3 für `KeyGen`
/// mindestens 32 Bytes IKM verlangt.
pub const IKM_BYTES: usize = 32;

/// Kopfzeile der Schlüsseldatei. Steht im Klartext, damit jemand, der
/// die Datei findet, sofort weiß, was er gefunden hat.
pub const DATEIKOPF: &str = "# Myelith-Konsensschluessel (BLS12-381). GEHEIM. Nicht weitergeben.";

/// Woher der Schlüssel stammt.
///
/// Wird in jede Startzeile des Betriebsprotokolls geschrieben. Siehe
/// Modulkopf: Die Herkunft ist die Trennlinie, nicht der Prüfcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Herkunft {
    /// Aus einer Schlüsseldatei. Der einzige Fall, der für ein echtes
    /// Netz taugt.
    Datei,
    /// Frisch erzeugt und geschrieben, weil die Datei noch nicht
    /// existierte.
    NeuErzeugt,
    /// Aus einem Teilnehmernamen abgeleitet.
    ///
    /// **Wer den Namen kennt, kennt den Schlüssel.** Für einen Probelauf
    /// gewollt, für ein echtes Netz unbrauchbar.
    Probelauf,
}

impl Herkunft {
    pub fn als_text(&self) -> &'static str {
        match self {
            Self::Datei => "datei",
            Self::NeuErzeugt => "neu-erzeugt",
            Self::Probelauf => "probelauf",
        }
    }

    /// Taugt diese Herkunft für ein Netz, in dem jemand angreift?
    pub fn ist_geheim(&self) -> bool {
        matches!(self, Self::Datei | Self::NeuErzeugt)
    }
}

/// Was beim Umgang mit der Schlüsseldatei schiefgehen kann.
#[derive(Debug)]
pub enum SchluesselFehler {
    /// Die Datei ließ sich nicht lesen oder schreiben.
    Datei { pfad: PathBuf, grund: String },
    /// Der Inhalt ist kein Hexwort der erwarteten Länge.
    KeinSchluessel { pfad: PathBuf },
    /// Die Datei ist für Gruppe oder Welt zugänglich.
    ZuOffen { pfad: PathBuf, modus: u32 },
    /// Die BLS-Bibliothek lehnte das Material ab.
    Bls(&'static str),
    /// Es stand keine Entropie zur Verfügung.
    KeineEntropie(String),
}

impl std::fmt::Display for SchluesselFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Datei { pfad, grund } => {
                write!(f, "Schlüsseldatei {}: {grund}", pfad.display())
            }
            Self::KeinSchluessel { pfad } => write!(
                f,
                "Schlüsseldatei {} enthält kein Hexwort aus {} Zeichen",
                pfad.display(),
                IKM_BYTES * 2
            ),
            Self::ZuOffen { pfad, modus } => write!(
                f,
                "Schlüsseldatei {} hat Rechte {modus:o} und ist damit für Gruppe \
                 oder Welt lesbar. Ein geheimer Schlüssel, den andere lesen können, \
                 ist kein Geheimnis. Behebung: chmod 600 {}",
                pfad.display(),
                pfad.display()
            ),
            Self::Bls(w) => write!(f, "BLS lehnte das Schlüsselmaterial ab: {w}"),
            Self::KeineEntropie(e) => write!(f, "Keine Entropie für einen neuen Schlüssel: {e}"),
        }
    }
}

impl std::error::Error for SchluesselFehler {}

/// Der Konsensschlüssel eines Knotens.
///
/// Gibt den geheimen Teil nicht heraus. Wer signieren will, ruft
/// [`Konsensschluessel::signiere`].
#[derive(Clone)]
pub struct Konsensschluessel {
    geheim: Schluesselbund,
    oeffentlich: BlsPublicKey,
    herkunft: Herkunft,
}

impl std::fmt::Debug for Konsensschluessel {
    /// Zeigt **nie** den geheimen Teil.
    ///
    /// Ein abgeleitetes `Debug` schriebe ihn in jede Fehlermeldung und
    /// jede Protokollzeile, die eine Struktur mit diesem Feld ausgibt.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Konsensschluessel")
            .field("kennung", &self.kennung())
            .field("herkunft", &self.herkunft)
            .finish_non_exhaustive()
    }
}

/// Die Botschaft hinter [`Konsensschluessel::saatgeheimnis`]; ein eigenes
/// Praefix, das keine andere signierte Botschaft traegt.
const SAATGEHEIMNIS_BOTSCHAFT: &[u8] = b"myl-saatgeheimnis-v2: nie veroeffentlichen";

impl Konsensschluessel {
    fn aus_ikm(ikm: &[u8], herkunft: Herkunft) -> Result<Self, SchluesselFehler> {
        let geheim = Schluesselbund::aus_ausgangsmaterial(ikm).map_err(|_| SchluesselFehler::Bls("key_gen"))?;
        let oeffentlich = geheim
            .bls
            .public_key()
            .map_err(|_| SchluesselFehler::Bls("public_key"))?;
        Ok(Self {
            geheim,
            oeffentlich,
            herkunft,
        })
    }

    /// **Liest einen Schlüssel als Hex aus einer Röhre**: die 32 Bytes des
    /// BLS-Skalars eines entsperrten Keystores, dahinter die 32 Bytes der
    /// ML-DSA-Saat, eine Zeile (128 Hexzeichen).
    ///
    /// ⚑ **Seit 2026-12-04 beide, und nur der Skalar reicht nicht:** Aus dem
    /// Skalar darf die ML-DSA-Saat nicht folgen (wer BLS bricht, hätte sonst
    /// beide), also muss sie mitkommen.
    pub fn aus_eingabe(ein: &mut impl std::io::BufRead) -> Result<Self, SchluesselFehler> {
        let kein = || SchluesselFehler::KeinSchluessel { pfad: "-".into() };
        let mut zeile = zeroize::Zeroizing::new(String::new());
        ein.read_line(&mut zeile).map_err(|_| kein())?;
        let wort = zeile.trim();
        if wort.len() != 128 {
            return Err(kein());
        }
        let b: zeroize::Zeroizing<Vec<u8>> =
            zeroize::Zeroizing::new((0..wort.len() / 2).map_while(|i| u8::from_str_radix(wort.get(i * 2..i * 2 + 2)?, 16).ok()).collect());
        let (Ok(skalar), Ok(saat)) = (<[u8; 32]>::try_from(&b[..32.min(b.len())]), <[u8; 32]>::try_from(&b[32.min(b.len())..])) else {
            return Err(kein());
        };
        let bls = BlsSecretKey::aus_geheimen_bytes(skalar).map_err(|_| SchluesselFehler::Bls("aus_geheimen_bytes"))?;
        let oeffentlich = bls.public_key().map_err(|_| SchluesselFehler::Bls("public_key"))?;
        let geheim = Schluesselbund::neu(bls, MlDsaGeheimnis::aus_saat(&saat));
        Ok(Self { geheim, oeffentlich, herkunft: Herkunft::Datei })
    }

    /// Liest den Schlüssel aus einer Datei, oder legt sie an.
    ///
    /// Prüft die Dateirechte, siehe Modulkopf.
    pub fn aus_datei(pfad: &Path) -> Result<Self, SchluesselFehler> {
        if !pfad.exists() {
            return Self::neu_erzeugen(pfad);
        }
        pruefe_rechte(pfad)?;
        // ⚑ Genullt nach Gebrauch (Durchsicht vom 2026-12-07): Der Inhalt ist
        //   das ganze Geheimnis in Hex.
        let inhalt = zeroize::Zeroizing::new(fs::read_to_string(pfad).map_err(|e| SchluesselFehler::Datei {
            pfad: pfad.to_path_buf(),
            grund: e.to_string(),
        })?);
        let wort = inhalt
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
            .find(|l| !l.is_empty())
            .unwrap_or("");
        let ikm = zeroize::Zeroizing::new(hex_ikm(wort).ok_or_else(|| SchluesselFehler::KeinSchluessel {
            pfad: pfad.to_path_buf(),
        })?);
        Self::aus_ikm(&ikm, Herkunft::Datei)
    }

    /// Erzeugt einen neuen Schlüssel und schreibt ihn mit Rechten `0600`.
    pub fn neu_erzeugen(pfad: &Path) -> Result<Self, SchluesselFehler> {
        let mut ikm = zeroize::Zeroizing::new([0u8; IKM_BYTES]);
        getrandom::fill(ikm.as_mut())
            .map_err(|e| SchluesselFehler::KeineEntropie(e.to_string()))?;

        if let Some(ordner) = pfad.parent() {
            if !ordner.as_os_str().is_empty() {
                fs::create_dir_all(ordner).map_err(|e| SchluesselFehler::Datei {
                    pfad: ordner.to_path_buf(),
                    grund: e.to_string(),
                })?;
            }
        }
        let mut text = zeroize::Zeroizing::new(String::from(DATEIKOPF));
        text.push('\n');
        for b in ikm.iter() {
            text.push_str(&format!("{b:02x}"));
        }
        text.push('\n');
        // 📌 Fund 607 (2026-10-23): Hier stand `fs::write` und danach
        //    `setze_enge_rechte`; dazwischen lag der Validatorschluessel mit
        //    den Vorgaberechten (meist 0644) da. Jetzt `0600` ab dem Anlegen.
        myl_types::geheimdatei::schreiben(pfad, text.as_bytes()).map_err(|e| SchluesselFehler::Datei {
            pfad: pfad.to_path_buf(),
            grund: e.to_string(),
        })?;
        Self::aus_ikm(ikm.as_ref(), Herkunft::NeuErzeugt)
    }

    /// Der Schlüssel eines Probekontos als Konsensschlüssel, für Proben, in
    /// denen ein Miner zugleich Erzeuger ist (2026-12-09): derselbe wie
    /// [`crate::kette::probeschluessel`]. Nur für die Probekette; jeder kennt
    /// ihn.
    pub fn des_probekontos(nummer: u8) -> Self {
        let saat = Hash::sha256(format!("myelith-probekonto-{}", nummer % crate::kette::PROBEKONTEN).as_bytes());
        Self::aus_ikm(saat.as_bytes(), Herkunft::Probelauf).expect("32 Byte Startwert sind für key_gen immer gültig")
    }

    /// Ein Schlüssel für den Probelauf, aus einem Teilnehmernamen.
    ///
    /// **Wer den Namen kennt, kennt den Schlüssel.** Ein eigener Aufruf
    /// und keine Voreinstellung, damit niemand versehentlich damit ins
    /// Netz geht; die Herkunft steht danach in jeder Startzeile.
    pub fn probe(name: &str) -> Result<Self, SchluesselFehler> {
        let saat = Hash::sha256(
            format!("{}{name}", crate::validatorsatz::PROBE_SCHLUESSEL_PRAEFIX).as_bytes(),
        );
        Self::aus_ikm(saat.as_bytes(), Herkunft::Probelauf)
    }

    /// Der öffentliche Schlüssel.
    pub fn oeffentlich(&self) -> BlsPublicKey {
        self.oeffentlich
    }

    /// Der öffentliche ML-DSA-87-Schlüssel.
    pub fn pq_oeffentlich(&self) -> &MlDsaSchluessel {
        self.geheim.pq.oeffentlich()
    }

    /// Der Kennschlüssel: BLS und Fingerabdruck des ML-DSA-Schlüssels.
    pub fn kennschluessel(&self) -> Kennschluessel {
        Kennschluessel::neu(self.oeffentlich, self.pq_oeffentlich())
    }

    /// Beide öffentlichen Schlüssel, ganz.
    pub fn doppelschluessel(&self) -> Doppelschluessel {
        Doppelschluessel { bls: self.oeffentlich, pq: self.pq_oeffentlich().clone() }
    }

    /// Die Kennung: aus beiden Schlüsseln (`myl_types::pq::Kennschluessel`).
    pub fn kennung(&self) -> MinerId {
        MinerId::aus_schluessel(&self.kennschluessel())
    }

    /// Woher dieser Schlüssel stammt.
    pub fn herkunft(&self) -> Herkunft {
        self.herkunft
    }

    /// Der Besitznachweis für die Genesis-Datei (Fund 27).
    pub fn besitznachweis(&self) -> Result<BlsProofOfPossession, SchluesselFehler> {
        self.geheim
            .bls
            .prove_possession()
            .map_err(|_| SchluesselFehler::Bls("prove_possession"))
    }

    /// Signiert eine kanonische Botschaft aus `myl_consensus::signing`.
    /// Unterschreibt eine Kettentransaktion (Fund 170).
    ///
    /// # ⚑ Warum das hier steht und nicht der Schlüssel herausgereicht wird
    ///
    /// Derselbe Grund wie bei [`Self::epochenankuendigung`]: Der geheime
    /// Teil verlässt diesen Typ nicht. Ein `geheim()`-Zugriff daneben
    /// wäre die Abkürzung, die irgendwann jemand nimmt.
    ///
    /// # ⚑ Zwei Rollen, zwei Dateien
    ///
    /// Dieser Typ ist „ein BLS-Schlüssel aus einer Datei", und ein
    /// Betreiber führt davon **zwei**: den **Konsensschlüssel**, mit dem
    /// er stimmt und sich beim Shard ausweist, und den
    /// **Kontoschlüssel**, mit dem er über Guthaben verfügt. **Der
    /// arbeitende und der haltende Schlüssel gehören getrennt**, und
    /// Myelith tut das für Miner bereits
    /// (`auszahlungskonto_eintragen`). **Sie gehören nicht in dieselbe
    /// Datei**, denn wer den einen stiehlt, soll nicht den anderen
    /// haben.
    pub fn transaktion(
        &self,
        netz: &myl_types::hash::Hash,
        nonce: u64,
        anweisung: myl_consensus::block::Anweisung,
    ) -> Result<myl_consensus::block::Transaktion, SchluesselFehler> {
        myl_consensus::block::Transaktion::signiere(netz, &self.geheim, nonce, anweisung)
            .map_err(|_| SchluesselFehler::Bls("transaktion"))
    }

    /// ⚑ **Unterschreibt eine Kapazitätszusage** (Stufe 4, 2026-10-22), in
    /// der Rolle `Store`, wie die Zusage es verlangt. Der geheime Teil
    /// verlässt diese Struktur dafür nicht.
    pub fn zusage_unterschreiben(
        &self,
        zusage: &mut myl_types::zusage::Kapazitaetszusage,
    ) -> Result<(), SchluesselFehler> {
        zusage.signiere(&self.geheim.bls).map_err(|_| SchluesselFehler::Bls("zusage"))
    }

    /// ⚑ **Ein Fristzeugnis über eine eigene Messung** (6.8, 2026-10-22).
    pub fn fristzeugnis(
        &self,
        epoche: myl_types::ids::EpochId,
        pod: u32,
        gemeldeter: &MinerId,
        gemessen_us: u64,
    ) -> Result<myl_types::fristmeldung::Fristzeugnis, SchluesselFehler> {
        myl_types::fristmeldung::Fristzeugnis::neu(&self.geheim.bls, self.kennung(), epoche, pod, gemeldeter, gemessen_us)
            .map_err(|_| SchluesselFehler::Bls("fristzeugnis"))
    }

    /// ⚑ **Das Geheimnis fuer die Saat** (2026-11-03): nach jedem Neustart
    /// dasselbe, und bilden kann es nur, wer den Schluessel haelt. Daraus
    /// leitet `crate::saatdienst` Polynom und Entschluesselungsschluessel ab.
    ///
    /// ⚑ **Seit 2026-12-04 aus der ML-DSA-Saat, nicht mehr aus einer
    /// BLS-Signatur** (`v2`): Eine BLS-Signatur ueber eine feste Botschaft
    /// kann nach einem Bruch von BLS jeder berechnen, der den oeffentlichen
    /// Schluessel kennt; das Geheimnis waere dann keines. Jetzt
    /// `SHA3-256(Botschaft ‖ ML-DSA-Saat)`, ein Hash eines Geheimnisses, das
    /// diesen Typ nicht verlaesst.
    pub fn saatgeheimnis(&self) -> Result<[u8; 32], SchluesselFehler> {
        use sha3::Digest;
        let mut h = sha3::Sha3_256::new();
        h.update(SAATGEHEIMNIS_BOTSCHAFT);
        h.update(self.geheim.pq.saat());
        Ok(h.finalize().into())
    }

    /// Die Konto-Adresse zu diesem Schlüssel.
    /// ⚑ Der geheime Bund für ein Gateway, das Freigaben unterschreibt
    /// (getrennte Kenntnis); verlässt den Knoten nie.
    pub(crate) fn bund(&self) -> Schluesselbund {
        self.geheim.clone()
    }

    pub fn adresse(&self) -> myl_types::ids::Address {
        myl_types::ids::Address::aus_schluessel(&self.kennschluessel())
    }

    /// Der Endpunkt dieses Knotens: der Hash des öffentlichen Teils.
    ///
    /// ⚑ **Dieselbe Zahl, die ein Shard als `--knoten` erwartet.** Sie
    /// steht hier und wird nicht an zwei Stellen gebildet.
    pub fn endpunkt(&self) -> myl_siegel::Endpunkt {
        myl_siegel::endpunkt_aus_schluessel(&self.kennschluessel())
    }

    /// Baut die unterschriebene Epochenankündigung für diesen Knoten
    /// (Fund 165).
    ///
    /// ⚑ **Der geheime Teil verlässt diesen Typ nicht.** Ein
    /// `geheim()`-Zugriff daneben wäre die Abkürzung, die irgendwann
    /// jemand nimmt, und sie sähe an der Aufrufstelle harmlos aus;
    /// dieselbe Überlegung, die `Debug` hier von Hand schreiben lässt.
    ///
    /// ⚑ **Und dieser Schlüssel und kein anderer.**
    /// `kette::schluessel_fuer(name)` ist `probeschluessel(sha256(name)[0])`,
    /// also einer von acht öffentlich ableitbaren; eine damit
    /// unterschriebene Ankündigung fälschte jeder, der den Knotennamen
    /// kennt, und die ganze Schicht wäre Theater.
    /// ⚑ **Die Punkte des eigenen Shards, unterschrieben** (getrennte
    /// Kenntnis): Ein Nutzer versiegelt dafür, ohne den Shard zu erreichen.
    pub fn shardankuendigung(
        &self,
        epoche: myl_types::ids::EpochId,
        punkte: &myl_siegel::Gegenpunkte,
    ) -> Result<Vec<u8>, SchluesselFehler> {
        let a = myl_siegel::Epochenankuendigung::fuer_punkte(&self.geheim, epoche, punkte)
            .map_err(|_| SchluesselFehler::Bls("ankuendigen"))?;
        borsh::to_vec(&a).map_err(|_| SchluesselFehler::Bls("kodieren"))
    }

    /// ⚑ **„Kein Einstieg in Epoche e“, unterschrieben** (GATEWAY G.1):
    /// für einen Knoten ohne Ankündigung, mit Epoche und Höhe in der
    /// Unterschrift.
    pub fn einstiegsabsage(&self, epoche: myl_types::ids::EpochId, hoehe: u64) -> Result<Vec<u8>, SchluesselFehler> {
        let a = myl_siegel::absage::Einstiegsabsage::neu(&self.geheim, epoche, hoehe).map_err(|_| SchluesselFehler::Bls("absagen"))?;
        borsh::to_vec(&a).map_err(|_| SchluesselFehler::Bls("kodieren"))
    }

    pub fn epochenankuendigung(
        &self,
        epochenschluessel: &myl_siegel::Epochenschluessel,
    ) -> Result<Vec<u8>, SchluesselFehler> {
        let a = myl_siegel::Epochenankuendigung::neu(&self.geheim, epochenschluessel)
            .map_err(|_| SchluesselFehler::Bls("ankuendigen"))?;
        borsh::to_vec(&a).map_err(|_| SchluesselFehler::Bls("kodieren"))
    }

    pub fn signiere(&self, botschaft: &[u8]) -> Result<BlsSignature, SchluesselFehler> {
        self.geheim
            .bls
            .sign(botschaft)
            .map_err(|_| SchluesselFehler::Bls("sign"))
    }

    /// ⚑ **Die Unterschrift des Erzeugers unter `nachricht`, mit beiden
    /// Schlüsseln** (E8a C2); mit `schluessel_mit` führt sie den ganzen ML-DSA-Schlüssel mit (ein Netz, das seinen Erzeuger lernt,
    /// 2026-12-04, 9.2).
    pub fn erzeugerunterschrift_mit(
        &self,
        nachricht: &[u8],
        schluessel_mit: bool,
    ) -> Result<myl_consensus::block::Erzeugerunterschrift, SchluesselFehler> {
        myl_consensus::block::Erzeugerunterschrift::neu_mit(&self.geheim, nachricht, schluessel_mit).map_err(|_| SchluesselFehler::Bls("erzeuger"))
    }

    /// ⚑ **Eine Prüfpunktstimme mit beiden Schlüsseln** (E8a C1).
    pub fn pruefpunktstimme(
        &self,
        hoehe: u64,
        block_hash: Hash,
        bindung: Hash,
        quelle: myl_consensus::pruefpunkt::Quelle,
    ) -> Result<myl_consensus::pruefpunkt::Pruefpunktstimme, SchluesselFehler> {
        myl_consensus::pruefpunkt::Pruefpunktstimme::unterschreiben(hoehe, block_hash, bindung, quelle, self.kennung(), &self.geheim)
            .map_err(|_| SchluesselFehler::Bls("pruefpunkt"))
    }

    /// Die Zeile, die dieser Schlüssel in einer Genesis-Datei ergäbe.
    ///
    /// Damit jemand, der ein Probenetz aufsetzt, die Datei aus den
    /// laufenden Knoten zusammensetzen kann, statt Hexketten von Hand
    /// abzuschreiben.
    pub fn genesiszeile(&self, stake: u64) -> Result<String, SchluesselFehler> {
        let pop = self.besitznachweis()?;
        let hex = |b: &[u8]| -> String {
            let mut s = String::with_capacity(b.len() * 2);
            for x in b {
                s.push_str(&format!("{x:02x}"));
            }
            s
        };
        Ok(format!(
            "validator {} {} {} {}",
            hex(&self.oeffentlich.0),
            hex(&pop.0),
            stake,
            hex(self.pq_oeffentlich().bytes())
        ))
    }
}

/// Das Ausgangsmaterial aus Hex: 32 Bytes, wie dieser Knoten sie anlegt,
/// oder 64 Bytes, ein Seed nach BIP-39 aus einem Testwallet des Clients
/// (2026-10-26). Aus beidem leitet [`BlsSecretKey::aus_ausgangsmaterial`] den
/// Schlüssel ab; mit dem Seed ist das das erste Konto nach EIP-2334.
fn hex_ikm(wort: &str) -> Option<Vec<u8>> {
    if wort.len() != IKM_BYTES * 2 && wort.len() != IKM_BYTES * 4 {
        return None;
    }
    let mut roh = vec![0u8; wort.len() / 2];
    for (i, byte) in roh.iter_mut().enumerate() {
        *byte = u8::from_str_radix(wort.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(roh)
}

#[cfg(unix)]
fn pruefe_rechte(pfad: &Path) -> Result<(), SchluesselFehler> {
    use std::os::unix::fs::PermissionsExt;
    let modus = fs::metadata(pfad)
        .map_err(|e| SchluesselFehler::Datei {
            pfad: pfad.to_path_buf(),
            grund: e.to_string(),
        })?
        .permissions()
        .mode()
        & 0o777;
    if modus & 0o077 != 0 {
        return Err(SchluesselFehler::ZuOffen {
            pfad: pfad.to_path_buf(),
            modus,
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn pruefe_rechte(_pfad: &Path) -> Result<(), SchluesselFehler> {
    // Auf Systemen ohne Unix-Rechte gibt es nichts zu prüfen. Das ist
    // keine Entwarnung, sondern eine Auslassung, und sie steht hier,
    // damit sie nicht wie eine Prüfung aussieht.
    Ok(())
}

/// Unterschreibt eine Abrechnung mit dem Kontoschlüssel, oder mit dem
/// abgeleiteten Rückfall (Fund 170).
///
/// # ⚑ Warum das eine eigene Funktion ist
///
/// Sie stand in `Knoten::abrechnungen_verbreiten`, und dort kommt kein
/// Test hin: Ein `Knoten` braucht Netz, Identität und Protokoll. **Die
/// Gegenprobe zu der Wahl wäre damit nicht zu haben gewesen**, und eine
/// Wahl ohne Gegenprobe ist eine Behauptung. Dieselbe Lehre wie bei
/// `tuer::eine_anfrage` und `rechenweg::fuer_betreiber`.
///
/// ⚑ **Der Rückfall ist kein Geheimnis.** `kette::schluessel_fuer` ist
/// `probeschluessel(sha256(name)[0])`, einer von acht, aus dem Namen
/// nachrechenbar. Er steht hier, damit ein Probelauf ohne Schlüsseldatei
/// läuft; der Knoten sagt beim Start, dass er ihn nimmt.
pub fn abrechnung_unterschreiben(
    konto: Option<&Konsensschluessel>,
    name: &str,
    netz: &myl_types::hash::Hash,
    nonce: u64,
    anweisung: myl_consensus::block::Anweisung,
) -> Option<myl_consensus::block::Transaktion> {
    match konto {
        Some(k) => k.transaktion(netz, nonce, anweisung).ok(),
        None => myl_consensus::block::Transaktion::signiere(
            netz,
            &crate::kette::schluessel_fuer(name),
            nonce,
            anweisung,
        )
        .ok(),
    }
}

#[cfg(test)]
mod tests {

    /// ⚑ **Fund 170: ein Schlüssel aus einer Datei ist ein Geheimnis,
    /// ein abgeleiteter ist keins.**
    ///
    /// Die Transaktion trägt danach die Adresse des Dateischlüssels, und
    /// die ist **nicht** das aus dem Namen ableitbare Probekonto. Ohne
    /// diesen Test wäre `--kontoschluessel` eine Fahne, die nichts
    /// bewirkt.
    #[test]
    fn eine_transaktion_traegt_die_adresse_des_dateischluessels() {
        let verz = std::env::temp_dir().join(format!(
            "myl-kontoschluessel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&verz).expect("Verzeichnis");
        let pfad = verz.join("konto.key");
        let k = Konsensschluessel::neu_erzeugen(&pfad).expect("erzeugen");

        let tx = k
            .transaktion(
                &crate::kette::Kette::startwert(),
                7,
                myl_consensus::block::Anweisung::Burn { betrag: 1 },
            )
            .expect("unterschreiben");
        assert_eq!(
            tx.absender_adresse(),
            k.adresse(),
            "die Transaktion gehoert nicht zum Dateischluessel"
        );
        assert!(
            tx.pruefe(&crate::kette::Kette::startwert()).is_ok(),
            "die Unterschrift traegt nicht"
        );

        // ⚑ **Der Kern des Fundes.** `schluessel_fuer` ist
        // `probeschluessel(sha256(name)[0])`, also einer von acht, aus
        // dem Namen nachrechenbar. Ein Dateischluessel darf damit
        // nichts zu tun haben.
        let abgeleitet = crate::kette::konto_fuer("irgendein-knoten");
        assert_ne!(
            k.adresse(),
            abgeleitet,
            "der Dateischluessel landete auf einem ableitbaren Probekonto"
        );
        let _ = std::fs::remove_dir_all(&verz);
    }

    /// ⚑ **Die Wahl des Schlüssels, mit Gegenprobe in beide Richtungen.**
    ///
    /// 📌 Ohne sie wäre `--kontoschluessel` eine Fahne, die den Weg zwar
    /// erreicht, aber nichts daran ändert.
    #[test]
    fn die_abrechnung_nimmt_den_kontoschluessel_wenn_es_einen_gibt() {
        use myl_consensus::block::Anweisung;
        let netz = crate::kette::Kette::startwert();
        let verz = std::env::temp_dir().join(format!(
            "myl-abrechnungsschluessel-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&verz).expect("Verzeichnis");
        let k = Konsensschluessel::neu_erzeugen(&verz.join("konto.key")).expect("erzeugen");

        let mit = abrechnung_unterschreiben(
            Some(&k),
            "ein-knoten",
            &netz,
            1,
            Anweisung::Burn { betrag: 1 },
        )
        .expect("unterschrieben");
        assert_eq!(
            mit.absender_adresse(),
            k.adresse(),
            "die Abrechnung ging nicht vom Kontoschluessel aus"
        );

        let ohne =
            abrechnung_unterschreiben(None, "ein-knoten", &netz, 1, Anweisung::Burn { betrag: 1 })
                .expect("unterschrieben");
        assert_eq!(
            ohne.absender_adresse(),
            crate::kette::konto_fuer("ein-knoten"),
            "ohne Datei muss der abgeleitete Schluessel greifen"
        );
        assert_ne!(
            mit.absender_adresse(),
            ohne.absender_adresse(),
            "beide Wege landeten auf demselben Konto; dann trennt die Fahne nichts"
        );
        let _ = std::fs::remove_dir_all(&verz);
    }

    /// ⚑ **Der abgeleitete Schlüssel folgt allein aus dem Namen, und es
    /// gibt nur acht davon.**
    ///
    /// 📌 Ohne diese Zeilen wäre die Warnung im Knotenstart eine
    /// Behauptung.
    ///
    /// ⚑ **Beim Schreiben dieses Tests aufgefallen und es gehört zu
    /// Fund 170:** `konto_fuer` bildet auf `probekonto(hash[0])` ab,
    /// also auf **acht** Konten. Zwei Knoten mit verschiedenen Namen
    /// teilen sich mit Wahrscheinlichkeit 1/8 ein Konto **und damit
    /// einen Nonce-Raum**; ihre Abrechnungen verdrängen sich dann
    /// gegenseitig. Der erste Entwurf dieses Tests hat genau darüber
    /// gestolpert: „knoten-a" und „knoten-b" landen auf demselben.
    #[test]
    fn der_abgeleitete_schluessel_folgt_allein_aus_dem_namen() {
        assert_eq!(
            crate::kette::konto_fuer("knoten-a"),
            crate::kette::konto_fuer("knoten-a"),
            "die Ableitung ist nicht stabil"
        );
        // Wie viele verschiedene Konten kommen aus vielen Namen heraus?
        let verschiedene: std::collections::BTreeSet<_> = (0..500)
            .map(|n| crate::kette::konto_fuer(&format!("knoten-{n}")))
            .collect();
        // ⚑ **An `PROBEKONTEN` gebunden und nicht als Zahl hingeschrieben.**
        // Die Ableitung rechnet modulo dieser Zahl; sie stand hier als
        // Acht, und als sie am 2026-09-05 auf Zwoelf stieg, fiel dieser
        // Test, obwohl nichts an der Ableitung falsch war.
        assert!(
            verschiedene.len() <= usize::from(crate::kette::PROBEKONTEN),
            "aus fuenfhundert Namen kamen {} Konten bei {} Probekonten; \
             die Ableitung ist breiter als gedacht",
            verschiedene.len(),
            crate::kette::PROBEKONTEN
        );
        assert!(
            verschiedene.len() > 1,
            "alle Namen landen auf einem Konto, dann ist die Ableitung kaputt"
        );
    }
    use super::*;

    /// ⚑ **Aus der Röhre des Klienten**: derselbe Schlüssel wie aus den Bytes,
    /// und alles andere wird abgewiesen.
    #[test]
    fn ein_schluessel_kommt_ueber_die_roehre() {
        let k = BlsSecretKey::key_gen(&[9u8; 32]).unwrap();
        let saat = [5u8; 32];
        let hex: String = k.geheime_bytes().iter().chain(&saat).map(|b| format!("{b:02x}")).collect();
        let g = Konsensschluessel::aus_eingabe(&mut format!("{hex}\n").as_bytes()).unwrap();
        assert_eq!(g.oeffentlich(), k.public_key().unwrap());
        assert_eq!(g.pq_oeffentlich(), MlDsaGeheimnis::aus_saat(&saat).oeffentlich(), "die ML-DSA-Saat kommt mit");
        // ⚑ Nur der Skalar reicht seit 2026-12-04 nicht mehr.
        let nur_skalar: String = k.geheime_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert!(Konsensschluessel::aus_eingabe(&mut format!("{nur_skalar}\n").as_bytes()).is_err());
        for falsch in ["", "zz\n", "00\n", &"f".repeat(64)] {
            assert!(Konsensschluessel::aus_eingabe(&mut falsch.as_bytes()).is_err(), "{falsch}");
        }
    }

    /// ⚑ **Ein Seed aus 64 Bytes** (BIP-39, Testwallet des Clients) gibt
    /// denselben Schlüssel wie das Wallet; 32 Bytes bleiben
    /// wie bisher, jede andere Länge ist keiner.
    #[test]
    fn ein_seed_aus_64_bytes_ist_ein_schluessel() {
        let verz = std::env::temp_dir().join(format!("myl-seedschluessel-{}", std::process::id()));
        std::fs::create_dir_all(&verz).expect("Verzeichnis");
        let seed: Vec<u8> = (0..64u8).collect();
        let text: String = seed.iter().map(|b| format!("{b:02x}")).collect();
        let pfad = verz.join("wallet.key");
        myl_types::geheimdatei::schreiben(&pfad, format!("{DATEIKOPF}\n{text}\n").as_bytes()).expect("schreiben");
        let k = Konsensschluessel::aus_datei(&pfad).expect("lesen");
        let erwartet = Schluesselbund::aus_ausgangsmaterial(&seed).expect("Seed").kennschluessel().expect("pk");
        assert_eq!(k.adresse(), myl_types::ids::Address::aus_schluessel(&erwartet));
        assert!(hex_ikm(&"ab".repeat(48)).is_none(), "48 Bytes wurden angenommen");
        let _ = std::fs::remove_dir_all(&verz);
    }
    use myl_consensus::signing::vote_message;

    fn tempdir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("myl-schluessel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("Testverzeichnis");
        p
    }

    #[test]
    fn ein_neuer_schluessel_wird_geschrieben_und_wiedergelesen() {
        let ordner = tempdir("neu");
        let pfad = ordner.join("konsens.key");
        let a = Konsensschluessel::aus_datei(&pfad).expect("erzeugen");
        assert_eq!(a.herkunft(), Herkunft::NeuErzeugt);
        assert!(pfad.exists());

        let b = Konsensschluessel::aus_datei(&pfad).expect("wiederlesen");
        assert_eq!(b.herkunft(), Herkunft::Datei);
        // **Der Punkt der Datei:** Über einen Neustart bleibt die Stimme
        // dieselbe. Sonst wäre nach jedem Neustart ein anderer Validator
        // da, und die Genesis-Datei zeigte ins Leere.
        assert_eq!(a.kennung(), b.kennung());
        assert_eq!(a.oeffentlich(), b.oeffentlich());
        fs::remove_dir_all(&ordner).ok();
    }

    #[test]
    fn zwei_neue_schluessel_sind_verschieden() {
        let ordner = tempdir("zwei");
        let a = Konsensschluessel::aus_datei(&ordner.join("a.key")).expect("a");
        let b = Konsensschluessel::aus_datei(&ordner.join("b.key")).expect("b");
        assert_ne!(a.kennung(), b.kennung());
        fs::remove_dir_all(&ordner).ok();
    }

    #[cfg(unix)]
    #[test]
    fn eine_neue_datei_bekommt_enge_rechte() {
        use std::os::unix::fs::PermissionsExt;
        let ordner = tempdir("rechte");
        let pfad = ordner.join("konsens.key");
        Konsensschluessel::aus_datei(&pfad).expect("erzeugen");
        let modus = fs::metadata(&pfad).unwrap().permissions().mode() & 0o777;
        assert_eq!(modus, 0o600, "Rechte waren {modus:o}");
        fs::remove_dir_all(&ordner).ok();
    }

    #[cfg(unix)]
    #[test]
    fn eine_zu_offene_datei_wird_nicht_gelesen() {
        // Ein geheimer Schlüssel, den andere lesen können, ist kein
        // Geheimnis. Der Knoten startet dann nicht, statt still
        // weiterzumachen.
        use std::os::unix::fs::PermissionsExt;
        let ordner = tempdir("offen");
        let pfad = ordner.join("konsens.key");
        Konsensschluessel::aus_datei(&pfad).expect("erzeugen");
        fs::set_permissions(&pfad, fs::Permissions::from_mode(0o644)).unwrap();
        match Konsensschluessel::aus_datei(&pfad) {
            Err(SchluesselFehler::ZuOffen { modus, .. }) => assert_eq!(modus, 0o644),
            andere => panic!("erwartet ZuOffen, bekommen {andere:?}"),
        }
        fs::remove_dir_all(&ordner).ok();
    }

    #[test]
    fn eine_unlesbare_datei_faellt_auf() {
        let ordner = tempdir("kaputt");
        let pfad = ordner.join("konsens.key");
        myl_types::geheimdatei::schreiben(&pfad, b"# Kopf\nnicht hex\n").unwrap();
        assert!(matches!(
            Konsensschluessel::aus_datei(&pfad),
            Err(SchluesselFehler::KeinSchluessel { .. })
        ));
        fs::remove_dir_all(&ordner).ok();
    }

    #[test]
    fn der_probeschluessel_haengt_am_namen_und_sagt_es() {
        let a = Konsensschluessel::probe("alpha").expect("alpha");
        let b = Konsensschluessel::probe("alpha").expect("alpha nochmal");
        let c = Konsensschluessel::probe("beta").expect("beta");
        assert_eq!(a.kennung(), b.kennung());
        assert_ne!(a.kennung(), c.kennung());
        assert_eq!(a.herkunft(), Herkunft::Probelauf);
        assert!(
            !a.herkunft().ist_geheim(),
            "der Probeschlüssel darf sich nicht als geheim ausgeben"
        );
    }

    #[test]
    fn der_probeschluessel_deckt_sich_mit_dem_des_validatorsatzes() {
        // Zwei Ableitungen desselben Schlüssels an zwei Stellen wären
        // zwei Wahrheiten. Dieser Test hält sie zusammen: Fällt eine
        // auseinander, prüft der Validatorsatz gegen einen anderen
        // Schlüssel als der, mit dem hier signiert wird.
        let hier = Konsensschluessel::probe("alpha").expect("hier");
        let dort = crate::validatorsatz::probe_schluessel("alpha").expect("dort");
        assert_eq!(hier.kennschluessel(), dort.kennschluessel().unwrap());
        assert_eq!(
            hier.kennung(),
            crate::validatorsatz::probe_kennung("alpha").unwrap()
        );
    }

    #[test]
    fn die_herkunft_unterscheidet_geheim_von_ableitbar() {
        assert!(Herkunft::Datei.ist_geheim());
        assert!(Herkunft::NeuErzeugt.ist_geheim());
        assert!(!Herkunft::Probelauf.ist_geheim());
    }

    #[test]
    fn signieren_und_pruefen_passen_zusammen() {
        let k = Konsensschluessel::probe("alpha").expect("Schlüssel");
        let botschaft = vote_message(7, &Hash::sha256(b"block"));
        let sig = k.signiere(&botschaft).expect("signieren");
        assert!(k.oeffentlich().verify(&botschaft, &sig));
        // Gegenprobe: eine andere Runde prüft nicht.
        assert!(!k
            .oeffentlich()
            .verify(&vote_message(8, &Hash::sha256(b"block")), &sig));
    }

    #[test]
    fn der_besitznachweis_gilt_fuer_den_eigenen_schluessel() {
        let k = Konsensschluessel::probe("alpha").expect("Schlüssel");
        let pop = k.besitznachweis().expect("pop");
        assert!(k.oeffentlich().verify_possession(&pop));
        // Fund 27: der Nachweis eines anderen zählt nicht.
        let fremd = Konsensschluessel::probe("beta").expect("beta");
        assert!(!fremd.oeffentlich().verify_possession(&pop));
    }

    #[test]
    fn die_genesiszeile_laesst_sich_direkt_einlesen() {
        // Damit niemand Hexketten von Hand abschreibt. Vier Knoten,
        // weil die Ein-Drittel-Schranke darunter nicht erfüllbar ist.
        let mut text = String::from("netz aus-schluesseln\n");
        for (name, stake) in [("a", 250u64), ("b", 230), ("c", 200), ("d", 220)] {
            let k = Konsensschluessel::probe(name).expect("Schlüssel");
            text.push_str(&k.genesiszeile(stake).expect("Zeile"));
            text.push('\n');
        }
        let g = crate::stimmsatzdatei::Stimmsatzdatei::aus_text(&text).expect("lesbar");
        assert_eq!(g.validatoren.len(), 4);
        assert_eq!(g.gesamtstake(), 900);
        // Und die Kennungen decken sich mit denen der Schlüssel.
        let kennungen = g.kennungen();
        for name in ["a", "b", "c", "d"] {
            let k = Konsensschluessel::probe(name).expect("Schlüssel");
            assert!(kennungen.contains(&k.kennung()), "{name} fehlt");
        }
    }

    #[test]
    fn debug_zeigt_den_geheimen_teil_nicht() {
        // Ein abgeleitetes Debug schriebe ihn in jede Fehlermeldung.
        let k = Konsensschluessel::probe("alpha").expect("Schlüssel");
        let text = format!("{k:?}");
        assert!(text.contains("Konsensschluessel"));
        assert!(text.contains("herkunft"));
        assert!(
            !text.contains("geheim"),
            "das Debug nannte das geheime Feld: {text}"
        );
    }
}
