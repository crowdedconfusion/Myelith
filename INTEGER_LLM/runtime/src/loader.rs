//! Modell-Lader mit theta_v-Validierung

use std::path::Path;
use std::collections::HashMap;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use crate::model::{
    DenseMlp, Feedforward, IntegerModel, LayerScales, ModelConfig, MoeLayer, QTensor, QkNorm,
    TransformerLayer,
};

/// Zur Kompilierzeit eingebettete Ausfuehrungsspezifikation (Kap. 6.5 des
/// Whitepapers: Teil von theta_v, damit konsensrelevant). Bewusst per
/// `include_str!` statt zur Laufzeit von der Platte gelesen: Die Spezifikation,
/// gegen die validiert wird, muss die sein, die tatsaechlich in diesem Binary
/// kompiliert ist - nicht eine Datei, die seit dem letzten Build editiert
/// worden sein koennte.
const SPEC_JSON: &str = include_str!("../../theta_v/spec.json");

/// SHA-256 der eingebetteten spec.json, zu Diagnose-/Audit-Zwecken.
pub fn spec_hash() -> String {
    sha256_hex(SPEC_JSON.as_bytes())
}

/// theta_v-Version aus der eingebetteten spec.json.
fn spec_version() -> Result<String, String> {
    let parsed: serde_json::Value = serde_json::from_str(SPEC_JSON)
        .map_err(|e| format!("Eingebettetes theta_v/spec.json ist ungueltig: {}", e))?;
    parsed["theta_v"]["version"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "theta_v/spec.json: Feld theta_v.version fehlt".to_string())
}

#[derive(Debug, Clone)]
pub struct ThetaV {
    pub version: String,
    pub weights_hash: String,
    pub scales_hash: String,
    pub luts_hash: String,
}

impl ThetaV {
    pub fn load_from_dir<P: AsRef<Path>>(dir: P) -> Result<Self, String> {
        let manifest_path = dir.as_ref().join("theta_v.json");
        let content = std::fs::read_to_string(&manifest_path)
            .map_err(|e| format!("Fehler beim Lesen: {}", e))?;
        let manifest: serde_json::Value = serde_json::from_str(&content)
            .map_err(|e| format!("Invalid JSON: {}", e))?;

        Ok(ThetaV {
            version: manifest["version"].as_str().unwrap_or("unknown").to_string(),
            weights_hash: manifest["weights_hash"].as_str().unwrap_or("").to_string(),
            scales_hash: manifest["scales_hash"].as_str().unwrap_or("").to_string(),
            luts_hash: manifest["luts_hash"].as_str().unwrap_or("").to_string(),
        })
    }

    /// Prueft, dass das Artefakt gegen dieselbe theta_v-Version kalibriert
    /// wurde, die in diesem Binary als Ausfuehrungsspezifikation eingebettet
    /// ist. Ein Versions-Mismatch bedeutet: Gewichte/Skalen/LUTs koennten
    /// unter anderen Annahmen (Bitbreiten, LUT-Bereiche, Rundungsregeln)
    /// erzeugt worden sein als das, was dieser Runtime-Build tatsaechlich
    /// ausfuehrt - stillschweigendes Laden waere hier gefaehrlicher als ein
    /// fehlgeschlagenes Laden.
    pub fn verify_version_against_spec(&self) -> Result<(), String> {
        let expected = spec_version()?;
        if self.version != expected {
            return Err(format!(
                "theta_v-Version des Artefakts ({}) stimmt nicht mit der in diesem Binary \
                 eingebetteten Ausfuehrungsspezifikation ({}) ueberein",
                self.version, expected
            ));
        }
        Ok(())
    }

    /// Prueft die im Artefakt deklarierten Hashes gegen tatsaechlich
    /// berechnete Hashes der geladenen Manifest-Dateien.
    pub fn verify(&self, weights_hash: &str, scales_hash: &str, luts_hash: &str) -> Result<(), String> {
        if self.weights_hash != weights_hash {
            return Err("weights hash mismatch".to_string());
        }
        if self.scales_hash != scales_hash {
            return Err("scales hash mismatch".to_string());
        }
        if self.luts_hash != luts_hash {
            return Err("luts hash mismatch".to_string());
        }
        Ok(())
    }
}

/// Ein Eintrag in `weights_manifest.json` (Format: calibrate/src/export_weights.py).
#[derive(Debug, Clone, Deserialize)]
pub struct WeightManifestEntry {
    pub original_name: String,
    pub file: String,
    pub shape: Vec<usize>,
    pub scale: f64,
    pub shift: i64,
    pub dtype: String,
    pub hash: String,
    /// Nur für Per-Channel-Tensoren (spec-Ausnahme 0.6.0, LM-Head):
    /// Name der Datei mit einem int8-Shift je Zeile. scale/shift des
    /// Eintrags sind dann Sentinels (-1).
    #[serde(default)]
    pub shifts_file: Option<String>,
    /// SHA-256 der Shifts-Datei (nur Per-Channel-Tensoren).
    #[serde(default)]
    pub shifts_hash: Option<String>,
    /// Nur fuer ternaer gepackte Tensoren ([`TERNAER_DTYPE`]): die Datei
    /// mit einem `i16`-Betrag je Gruppe von 128, little-endian. `file`
    /// traegt dann die Muster.
    #[serde(default)]
    pub betraege_file: Option<String>,
    /// SHA-256 der Betragsdatei.
    #[serde(default)]
    pub betraege_hash: Option<String>,
    /// Nur fuer Vierbittensoren ([`VIERBIT_DTYPE`]): die Datei mit Schritt
    /// und Versatz je Gruppe von 128, zwei Byte. `file` traegt dann die
    /// Codes.
    #[serde(default)]
    pub gitter_file: Option<String>,
    /// SHA-256 der Gitterdatei.
    #[serde(default)]
    pub gitter_hash: Option<String>,
    /// Nur fuer gedrehte Tensoren: die Datei mit den Vorzeichen der
    /// Eingangsdrehung (int8, +1 oder -1 je Eingang). Die Skala der
    /// gedrehten Eingabe steht in `scales.json` unter `<name>.drehung`.
    #[serde(default)]
    pub drehung_file: Option<String>,
    /// SHA-256 der Vorzeichendatei.
    #[serde(default)]
    pub drehung_hash: Option<String>,
}

/// Der `dtype` eines ternaer gepackten Tensors: zwei Bit je Gewicht und
/// ein `i16`-Betrag je Gruppe von 128 (Format in
/// `integer_llm_kernels::ternaer`).
///
/// ⚑ **Eine Speicherform, keine neue Rechnung.** Jede Zeile ergibt
/// dieselbe ganze Zahl wie das int8- oder int16-Gewicht, aus dem sie
/// gepackt ist; θ_v beschreibt die Rechnung, und die bleibt. Was sich
/// aendert, ist das Artefakt und damit sein `weights_hash`.
pub const TERNAER_DTYPE: &str = "ternaer_g128";

/// Der `dtype` eines Vierbittensors: ein Code von 0 bis 15 je Gewicht,
/// dazu ganzer Schritt und Versatz je Gruppe von 128 (Format in
/// `integer_llm_kernels::vierbit`).
///
/// ⚑ **Wie [`TERNAER_DTYPE`] eine Speicherform, keine neue Rechnung.** Jede
/// Zeile ergibt dieselbe ganze Zahl wie das int8-Gewicht, aus dem sie
/// gepackt ist; θ_v bleibt, das Artefakt und sein `weights_hash` aendern
/// sich.
pub const VIERBIT_DTYPE: &str = "vierbit_g128";

/// **Welche Tensoren vier Bit sein duerfen**: dieselben wie ternaer, ohne
/// den Kopf. Dessen Weg liest int16 oder ternaer (`Kopfdaten`), und einen
/// Vierbitkopf gibt es nicht.
pub fn vierbit_zulaessig(name: &str) -> bool {
    name != "lm_head" && name != "lm_head_weight" && ternaer_zulaessig(name)
}

/// **Welche Tensoren ternaer sein duerfen**: die, deren Rechenwege
/// [`crate::model::QTensor::matrix`] lesen.
///
/// ⛔️ **Eine Liste und keine Endung.** `_gate_proj_weight` traefe auch
/// die Experten eines Gemischs und dessen geteilten Experten, und deren
/// Wege lesen int8. Ein ternaerer Tensor auf einem solchen Weg waere eine
/// Panik beim ersten Token; hier ist er ein Ladefehler mit Namen.
const TERNAER_ZULAESSIG: &[&str] = &[
    "self_attn_q_proj_weight",
    "self_attn_k_proj_weight",
    "self_attn_v_proj_weight",
    "self_attn_o_proj_weight",
    "mlp_gate_proj_weight",
    "mlp_up_proj_weight",
    "mlp_down_proj_weight",
    // Die gedrehten Projektionen der linearen Aufmerksamkeit (Bonsai 2,
    // 2026-09-28). `in_proj_a` und `in_proj_b` gehoeren nicht dazu: sie sind
    // hochaufgeloest und ungedreht.
    "linear_attn_in_proj_qkv_weight",
    "linear_attn_in_proj_z_weight",
    "linear_attn_out_proj_weight",
];

/// **Die gerouteten Experten eines Gemischs** (seit 2026-10-05): je
/// Experte gate, up und down, nach dem Teil `mlp_experts_<nummer>_`. Ihr Weg
/// (`Expertenteil`, der Buendel- und der Stapelweg) liest
/// [`crate::model::QTensor::matrix`]. ⛔️ **Der geteilte Experte gehoert nicht
/// dazu** (`mlp_shared_expert_…`): Er feuert bei jedem Token und bleibt
/// hochaufgeloest.
const TERNAER_ZULAESSIG_EXPERTE: &[&str] = &["gate_proj_weight", "up_proj_weight", "down_proj_weight"];

pub fn ternaer_zulaessig(name: &str) -> bool {
    if name == "lm_head" || name == "lm_head_weight" {
        return true;
    }
    let Some(rest) = name.strip_prefix("model_layers_") else {
        return false;
    };
    let ziffern = rest.chars().take_while(char::is_ascii_digit).count();
    let Some(teil) = (ziffern > 0).then(|| rest[ziffern..].strip_prefix('_')).flatten() else {
        return false;
    };
    if TERNAER_ZULAESSIG.contains(&teil) {
        return true;
    }
    let Some(experte) = teil.strip_prefix("mlp_experts_") else {
        return false;
    };
    let nummer = experte.chars().take_while(char::is_ascii_digit).count();
    nummer > 0
        && experte[nummer..]
            .strip_prefix('_')
            .is_some_and(|m| TERNAER_ZULAESSIG_EXPERTE.contains(&m))
}

/// Ein geladener INT8-Tensor mit seinen Manifest-Metadaten.
#[derive(Debug)]
pub struct LoadedWeight {
    pub tensor: QTensor,
    pub original_name: String,
    pub scale: f64,
}

/// INT16-LM-Head mit Per-Channel-Skalen (benannte spec-Ausnahme 0.6.0:
/// Eskalation nach dem Entscheidungspunkt 12.21). Ein Shift je Zeile
/// (= Vokabular-Eintrag); die Logits werden zeilenweise auf die gemeinsame
/// Logit-Skala reskaliert (i64-Akkumulation, siehe model.rs).
#[derive(Debug)]
pub struct LmHead {
    pub data: Kopfdaten,   // flat, row-major [vocab, hidden]
    pub shape: Vec<usize>,
    pub shifts: Vec<u8>,   // ein Zweierpotenz-Shift je Zeile
    /// Die Drehung der Eingabe, wie bei [`crate::model::QTensor::drehung`].
    pub drehung: Option<std::sync::Arc<crate::model::Drehung>>,
    /// Der Kopf auf den Karten ([`LmHead::auf_karte`]), samt Anfang und
    /// Laenge des Abbilds, aus dem er geladen wurde.
    karte: std::sync::OnceLock<Option<(usize, usize, integer_llm_kernels::ressourcen::beschleunigt::Kopfkarte)>>,
    /// Nach einem Fehler der Karte rechnet dieser Kopf auf der CPU weiter.
    karte_aus: std::sync::atomic::AtomicBool,
}

impl LmHead {
    /// **Der Kopf auf den Karten, falls er dort gelten darf** (12.99i,
    /// Stufe 1, 2026-12-13).
    ///
    /// ⛔️ **Nur ein unveraenderter Kopf.** Angelegt wird er aus dem lesend
    /// geoeffneten Abbild der Artefaktdatei und gilt nur, solange `data`
    /// genau dieses Abbild ist. Jeder Schreibzugriff (das Training setzt
    /// Kopfzeilen) laeuft ueber `DerefMut` von [`Kopfdaten`] und macht aus
    /// dem Abbild eine eigene Kopie; ab da passt der Vergleich nicht mehr,
    /// und der Kopf rechnet auf der CPU. Eine veraltete Kopie auf der Karte
    /// rechnet so nie: Ein ehrlicher Miner bekaeme sonst andere Logits als
    /// sein Zwilling.
    pub fn auf_karte(&self) -> Option<&integer_llm_kernels::ressourcen::beschleunigt::Kopfkarte> {
        use std::sync::atomic::Ordering;
        let Kopfdaten::Abbild(abbild) = &self.data else {
            return None;
        };
        if self.karte_aus.load(Ordering::Relaxed) || self.shape.len() != 2 {
            return None;
        }
        let (anfang, laenge, karte) = self
            .karte
            .get_or_init(|| {
                let (zeilen, spalten) = (self.shape[0], self.shape[1]);
                match integer_llm_kernels::ressourcen::beschleunigt::Kopfkarte::anlegen(&self.data, &self.shifts, zeilen, spalten) {
                    None => None,
                    Some(Ok(k)) => {
                        crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Kopf { zeilen, spalten, karten: k.karten() });
                        Some((abbild.as_ptr() as usize, abbild.len(), k))
                    }
                    Some(Err(e)) => {
                        crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Grafikkarte: der Kopf bleibt auf der CPU: {e}")));
                        None
                    }
                }
            })
            .as_ref()?;
        (*anfang == abbild.as_ptr() as usize && *laenge == abbild.len()).then_some(karte)
    }

    /// Schaltet die Karte fuer diesen Kopf ab, nach einem Fehler.
    pub fn karte_abschalten(&self, grund: &str) {
        if !self.karte_aus.swap(true, std::sync::atomic::Ordering::Relaxed) {
            crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Grafikkarte: der Kopf rechnet ab jetzt auf der CPU: {grund}")));
        }
    }
}

/// Die Werte des int16-Kopfs: ein Abbild der Artefaktdatei, oder eine
/// eigene Kopie, sobald jemand hineinschreibt.
///
/// # 📌 Fund 370 (2026-09-14): der Kopf lag als Kopie im Heap
///
/// Fund 62 hat die int8-Gewichte auf Abbilder umgestellt, **der int16-Kopf
/// blieb ein `Vec<i16>`**: beim 30B 622 MB, beim 4B 778 MB anonymer
/// Speicher. Gemessen während einer Vorbereitung des 30B auf 24 GiB: 625 MB
/// Heap, **davon 607 MB ausgelagert**. Unter Druck wird eine anonyme Seite
/// ausgelagert und je Decode-Schritt zurückgeholt, eine dateigestützte
/// dagegen verworfen und neu gelesen; und jedes Megabyte davon fehlte dem
/// Dateicache, in dem die Experten des Gemischs liegen.
///
/// ⚑ **Schreiben bleibt möglich**: Das Trainingswerkzeug setzt einzelne
/// Kopfzeilen. Der erste schreibende Zugriff legt die Kopie an, gelesen wird
/// bis dahin aus dem Abbild. Welche Zahlen darin stehen, ändert das nicht.
pub enum Kopfdaten {
    /// Eigene Kopie, im Heap.
    Speicher(Vec<i16>),
    /// Abbild der Artefaktdatei, little-endian und auf zwei Bytes
    /// ausgerichtet (geprüft in [`Kopfdaten::aus_abbild`]).
    Abbild(memmap2::Mmap),
    /// Ternaer gepackt ([`TERNAER_DTYPE`]); gelesen wird er nur ueber
    /// [`crate::model::Ternaerdaten::matrix`], ein `&[i16]` gibt es nicht.
    Ternaer(Box<crate::model::Ternaerdaten>),
}

impl Kopfdaten {
    /// Nimmt das Abbild, wenn es sich als `i16` lesen lässt, sonst eine
    /// Kopie. Die Länge ist vorher geprüft und gerade.
    pub fn aus_abbild(abbild: memmap2::Mmap) -> Self {
        let passt = cfg!(target_endian = "little")
            && abbild.len().is_multiple_of(2)
            && (abbild.as_ptr() as usize).is_multiple_of(std::mem::align_of::<i16>());
        if passt {
            Kopfdaten::Abbild(abbild)
        } else {
            Kopfdaten::Speicher(kopf_aus_bytes(&abbild))
        }
    }
}

fn kopf_aus_bytes(bytes: &[u8]) -> Vec<i16> {
    // `as_chunks::<2>()` wäre der Vorschlag, ist aber erst seit Rust 1.88
    // stabil; siehe die gleiche Stelle bei den Biases.
    #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
    let werte = bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    werte
}

impl From<Vec<i16>> for Kopfdaten {
    fn from(v: Vec<i16>) -> Self {
        Kopfdaten::Speicher(v)
    }
}

impl std::ops::Deref for Kopfdaten {
    type Target = [i16];

    fn deref(&self) -> &[i16] {
        match self {
            Kopfdaten::Speicher(v) => v,
            // SICHERHEIT: `aus_abbild` hat little-endian, gerade Länge und
            // die Ausrichtung auf `i16` geprüft; jedes Bitmuster ist ein
            // gültiges `i16`. Das Abbild ist nur lesend geöffnet und lebt
            // so lange wie die Referenz, beide hängen an `self`.
            Kopfdaten::Abbild(abbild) => unsafe {
                std::slice::from_raw_parts(abbild.as_ptr() as *const i16, abbild.len() / 2)
            },
            Kopfdaten::Ternaer(t) => panic!(
                "ein ternaerer Kopf ({} x {}) wurde als int16 gelesen; dieser Weg muesste \
                 `Ternaerdaten::matrix` nehmen",
                t.zeilen, t.spalten
            ),
        }
    }
}

impl Kopfdaten {
    /// Wie [`crate::model::Gewichtsdaten::vorbereiten`].
    pub fn vorbereiten(&self) {
        match self {
            Kopfdaten::Abbild(a) => crate::model::abbild_vorbereiten(a),
            Kopfdaten::Ternaer(t) => {
                t.muster.vorbereiten();
                t.betraege.vorbereiten();
            }
            Kopfdaten::Speicher(_) => {}
        }
    }
}

impl std::ops::DerefMut for Kopfdaten {
    fn deref_mut(&mut self) -> &mut [i16] {
        if let Kopfdaten::Abbild(abbild) = self {
            *self = Kopfdaten::Speicher(kopf_aus_bytes(abbild));
        }
        match self {
            Kopfdaten::Speicher(v) => v,
            Kopfdaten::Abbild(_) => unreachable!("eben in eine Kopie verwandelt"),
            // ⚑ Schreiben heisst Training, und ternaere Gewichte lassen sich
            //   nicht in kleinen Schritten nachfuehren.
            Kopfdaten::Ternaer(_) => panic!("in einen ternaeren Kopf wird nicht geschrieben"),
        }
    }
}

impl std::fmt::Debug for Kopfdaten {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Kopfdaten::Speicher(v) => write!(f, "Kopfdaten::Speicher({} Werte)", v.len()),
            Kopfdaten::Abbild(a) => write!(f, "Kopfdaten::Abbild({} Werte)", a.len() / 2),
            Kopfdaten::Ternaer(t) => write!(f, "Kopfdaten::Ternaer({} x {})", t.zeilen, t.spalten),
        }
    }
}

/// Attention-Bias in int16 mit einer Zweierpotenz-Skala je Element
/// (theta_v 0.13.0, Fund 23).
///
/// Bis 0.12.0 lagen Biases in int8 und saettigten dort STILL bei Betraegen
/// ueber 127: `quantize_symmetric_int8_per_channel` haette dafuer einen
/// negativen Shift gebraucht, den die Implementierung auf 0 klemmte, und
/// schnitt den Wert danach kommentarlos auf 127 ab. Qwen2.5-7B traf das in
/// `k_proj.bias` der Ebenen 0 und 27 (Spitzenwerte 414 und 171, also 69 %
/// bzw. 26 % Verlust) — und weil Ebene 0 betroffen war, verfaelschte der
/// Fehler die Attention ab dem ersten Layer und propagierte durch alle 28.
///
/// Betroffen waren ausschliesslich Biases (16 von 129 024 Elementen), keine
/// einzige Gewichtszeile (0 von 1 694 720). Biases sind 1D und winzig,
/// int16 kostet daher kaum Artefaktgroesse.
#[derive(Debug, Clone)]
pub struct BiasTensor {
    pub data: Vec<i16>,
    pub shifts: Vec<u8>,   // ein Shift je Element
}

/// Alle Gewichte eines Artefakt-Verzeichnisses, indexiert ueber den
/// Manifest-Key (Tensorname mit Unterstrichen statt Punkten).
#[derive(Debug)]
pub struct LoadedWeights {
    pub weights: HashMap<String, LoadedWeight>,
    /// INT16/Per-Channel-LM-Head (spec-Ausnahme 0.6.0). `None` bei Artefakten
    /// ohne eigenen LM-Head (ältere Artefakte mit Weight-Tying).
    pub lm_head: Option<LmHead>,
    /// INT16-Attention-Biases je Manifest-Key (theta_v 0.13.0, Fund 23).
    /// Leer bei aelteren Artefakten, deren Biases noch int8 waren.
    pub biases: HashMap<String, BiasTensor>,
}

impl LoadedWeights {
    /// Sucht einen Tensor ueber seinen HF-Originalnamen (Punkte werden zu
    /// Unterstrichen normalisiert, wie im Manifest-Key aus
    /// calibrate/src/export_weights.py).
    pub fn get(&self, original_name: &str) -> Option<&QTensor> {
        let key = original_name.replace('.', "_");
        self.weights.get(&key).map(|w| &w.tensor)
    }
}

/// Ein Eintrag in `luts.json` (Format: calibrate/src/export.py, `export_theta_v`).
#[derive(Debug, Clone, Deserialize)]
pub struct LutManifestEntry {
    pub file: String,
    pub hash: String,
    pub length: usize,
    pub dtype: String,
}

/// Alle Lookup-Tabellen eines Artefakt-Verzeichnisses, indexiert ueber den
/// Manifest-Key (`rsqrt`, `silu`, `exp`, `sin`, `cos`).
#[derive(Debug)]
pub struct LoadedLuts {
    pub tables: HashMap<String, Vec<i16>>,
    /// ⚑ **Tabellen in `int32`**, seit θ_v 0.21.0 genau eine:
    /// `softplus_rest`. Sie liefert keine Aktivierung, sondern einen
    /// Zerfallsexponenten, und der braucht 30 Bruchbits.
    pub tables32: HashMap<String, Vec<i32>>,
}

impl LoadedLuts {
    pub fn get(&self, name: &str) -> Option<&Vec<i16>> {
        self.tables.get(name)
    }

    /// Eine Tabelle in `int32`.
    pub fn get32(&self, name: &str) -> Option<&Vec<i32>> {
        self.tables32.get(name)
    }

    /// **In welcher Breite liegt diese Tabelle?**
    ///
    /// ⚑ **Damit „fehlt" nicht „in der anderen Breite" heisst.** Wer
    /// `get` auf `softplus_rest` ruft, bekaeme sonst ein `None` und
    /// suchte nach einer fehlenden Datei, die sehr wohl da ist.
    pub fn breite(&self, name: &str) -> Option<&'static str> {
        if self.tables.contains_key(name) {
            Some("int16")
        } else if self.tables32.contains_key(name) {
            Some("int32")
        } else {
            None
        }
    }
}

/// Ein Eintrag in `scales.json` (Format: calibrate/src/scales.py, `compute_scales_from_stats`).
#[derive(Debug, Clone, Deserialize)]
pub struct ScaleEntry {
    pub shift: i64,
    pub scale: f64,
    pub absmax_observed: f64,
    /// Per-Kanal-Shifts (Fund 20, theta_v 0.11.0). Nur fuer die drei
    /// Residualstrom-Segmente (`*.input_layernorm.input`,
    /// `*.post_attention_layernorm.input`, `model.norm.input`) gesetzt -
    /// alle anderen Skalen bleiben Skalar. `#[serde(default)]`, damit
    /// Artefakte vor v0.12.44 (kein Feld) weiterhin laden: `shift` allein
    /// wird dann als uniformer Wert fuer alle Kanaele interpretiert
    /// (bitgleich, siehe `rmsnorm.rs::test_rmsnorm_per_channel_uniform_shifts_matches_legacy`).
    #[serde(default)]
    pub shifts: Option<Vec<i64>>,
}

/// Alle Aktivierungsskalen eines Artefakt-Verzeichnisses, indexiert ueber den
/// Layer-/Modul-Namen (z. B. "model.layers.0.self_attn.q_proj").
#[derive(Debug)]
pub struct LoadedScales {
    pub scales: HashMap<String, ScaleEntry>,
}

impl LoadedScales {
    /// Rechts-Shift fuer die Reskalierung des benannten Layers/Moduls.
    pub fn shift(&self, name: &str) -> Option<u8> {
        self.scales.get(name).map(|e| e.shift as u8)
    }

    /// Per-Kanal-Shifts fuer ein Residualstrom-Segment (Fund 20). Liefert
    /// `entry.shifts`, falls kalibriert; sonst den Skalar-`shift` uniform
    /// auf `n` Kanaele verbreitert (bitgleiches Fallback-Verhalten fuer
    /// Artefakte vor v0.12.44).
    pub fn shifts_per_channel(&self, name: &str, n: usize) -> Option<Result<Vec<u8>, String>> {
        let entry = self.scales.get(name)?;
        if let Some(shifts) = &entry.shifts {
            if shifts.len() != n {
                return Some(Err(format!(
                    "{}: {} Per-Kanal-Shifts, erwartet {}", name, shifts.len(), n
                )));
            }
            let mut out = Vec::with_capacity(n);
            for &s in shifts {
                if !(0..=255).contains(&s) {
                    return Some(Err(format!("{}: Shift {} liegt ausserhalb von 0..=255", name, s)));
                }
                out.push(s as u8);
            }
            Some(Ok(out))
        } else {
            Some(Ok(vec![entry.shift as u8; n]))
        }
    }
}

/// Modell-Dimensionen aus `model_config.json` (ein Eintrag je Artefakt,
/// Spiegel der `model`-Sektion aus `theta_v/spec.json` bzw. der Eintraege in
/// `calibrate/src/model_configs.py`). Ersetzt die zuvor in `load_model()`
/// hartkodierten Rust-Literale, damit ein Wechsel auf eine groessere
/// Qwen2.5-Variante ein Config-Wechsel bleibt statt einer Codeaenderung.
// ⚑ **`Default` ist fuer die Proben da und nicht fuer den Betrieb.**
// Die Pflichtfelder tragen kein `serde(default)`, ein echtes Artefakt
// ohne sie faellt also weiter beim Einlesen. Was `Default` loest, ist
// eine Frage der Erweiterbarkeit: **Ohne es muesste jedes neue Feld
// jede Teststelle anfassen**, und wer zwanzig Teststellen anfassen
// muss, laesst das Feld weg.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ModelDims {
    pub family: String,
    pub variant: String,
    pub num_layers: usize,
    pub hidden_size: usize,
    pub intermediate_size: usize,
    pub num_heads: usize,
    /// Anzahl Key/Value-Heads (Grouped-Query-Attention). Bei Modellen ohne
    /// GQA identisch zu `num_heads`. Qwen2.5-0.5B: 2 (gegenueber 14 Query-Heads,
    /// siehe `MODELS/llm/Qwen2.5-0.5B/config.json`, Feld `num_key_value_heads`).
    pub num_kv_heads: usize,
    pub head_dim: usize,
    pub vocab_size: usize,
    pub max_context: usize,
    /// Ob LM-Head und Embedding-Tabelle dasselbe Gewicht teilen (HF-Feld
    /// `tie_word_embeddings`). Bei Qwen2.5-0.5B `true` - der Export enthaelt
    /// dann kein eigenes `lm_head.weight`.
    /// Das Epsilon der RMSNorm (HF-Feld `rms_norm_eps`, meist `1e-6`).
    ///
    /// ⚑ **Je Modell und nicht in theta_v**, nach der Trennlinie: Was
    /// sich zwischen Modellen unterscheiden darf, steht in
    /// `model_config.json`.
    ///
    /// ⚠️ **Vorgabe null, nicht 1e-6.** Ein Artefakt ohne das Feld
    /// soll weiterrechnen wie bisher und nicht stillschweigend eine
    /// andere Funktion bekommen; fehlt es, bleibt es beim Verhalten bis
    /// zum 2026-09-22 (Fund 419).
    #[serde(default)]
    pub rms_norm_eps: f64,
    pub tie_word_embeddings: bool,
    /// Ob die Attention-Projektionen q/k/v Biases besitzen (HF-Feld
    /// `attention_bias` im Modell-Config; Qwen2.5-0.5B: `true`). Bei `true`
    /// muessen im Artefakt die Tensoren `*.self_attn.{q,k,v}_proj.bias`
    /// vorliegen - fehlen sie, scheitert das Laden laut statt still
    /// (ausserplanmaessiger Patch v0.12.19, Beschluss mit dem Projektinhaber:
    /// explizit per model_config wie `num_kv_heads`/`tie_word_embeddings`).
    pub attention_bias: bool,
    /// Ob Q und K je Kopf RMS-normiert werden, **vor** RoPE (HF-Feld
    /// `q_norm`/`k_norm` je Layer; Qwen3: ja, Qwen2.5: nein).
    ///
    /// **`serde(default)` und damit `false`, wenn das Feld fehlt.** Alle
    /// Artefakte, die vor dem 2026-08-25 gebaut wurden, sind Qwen2.5 und
    /// haben kein QK-Norm; sie tragen das Feld nicht und sollen weiter
    /// laden. Ein neues Pflichtfeld haette sie ungueltig gemacht und einen
    /// 7B-Neubau von zwanzig Minuten erzwungen, ohne dass sich an ihnen
    /// etwas aendert.
    ///
    /// Fuer **neue** Artefakte ist das Feld dagegen Pflicht: Die
    /// Kalibrierung fuehrt es in `_REQUIRED_EXPORT_FIELDS` und verweigert
    /// den Export ohne. Die Nachsicht gilt also dem Bestand, nicht dem
    /// Neubau.
    #[serde(default)]
    pub qk_norm: bool,
    /// Zahl der Experten je MoE-Layer. **`0` heißt: dieses Modell hat
    /// kein MoE**, und dann sind die drei folgenden Felder bedeutungslos.
    #[serde(default)]
    pub num_experts: usize,
    /// Wie viele Experten je Token feuern (`num_experts_per_tok`).
    #[serde(default)]
    pub num_experts_per_tok: usize,
    /// Breite eines einzelnen Experten. Deutlich kleiner als
    /// `intermediate_size`: bei Qwen3-30B-A3B 768 gegen 6144.
    #[serde(default)]
    pub moe_intermediate_size: usize,
    /// Ob die Gewichte der gewählten Experten auf eins normiert werden.
    #[serde(default)]
    pub norm_topk_prob: bool,
    /// Layer, die trotz MoE-Modell **dicht** bleiben. Bei
    /// Qwen3-30B-A3B leer, aber das Feld existiert, und ein Modell mit
    /// gemischten Layern darf daran nicht scheitern.
    #[serde(default)]
    pub mlp_only_layers: Vec<usize>,

    // ================================================================
    // Hybride Bauarten mit rekurrenten Ebenen (ab 2026-09-21)
    // ================================================================
    //
    // ⚑ **Warum diese Felder hier stehen, bevor ein Modell sie braucht.**
    // Die naechste Modellgeneration rechnet nicht mehr alle Ebenen
    // gleich: Drei Viertel sind rekurrente Zustandsschichten, ein
    // Viertel Softmax-Aufmerksamkeit. Das Schema konnte das **gar nicht
    // ausdruecken**, und ein Schema, das eine Bauart nicht ausdruecken
    // kann, laesst sie nicht scheitern, sondern **falsch laufen**: Der
    // Lader haette 40 gleiche Ebenen gesehen.
    //
    // ⚑ **Alle tragen `serde(default)`, und ein fehlendes Feld heisst
    // „wie bisher".** Damit laden die vorhandenen Artefakte unveraendert
    // weiter, ohne Neubau.
    //
    // ⛔️⛔️ **Und hier stand zuerst, ein alter Lader ignoriere die neuen
    // Felder einfach, weil kein `deny_unknown_fields` gesetzt ist, und
    // das sei die Vertraeglichkeitsregel. Das war falsch und gefaehrlich
    // formuliert** (berichtigt am 2026-09-21, nach dem Blick in den
    // Konfigurationssatz der naechsten Generation).
    //
    // **Der Unterschied ist die Sorte Feld:**
    //
    // - Ein Feld, das nur **beschreibt**, darf ignoriert werden.
    // - Ein Feld, das die **Rechnung aendert**, darf es niemals. Wer es
    //   ignoriert, rechnet ein anderes Modell als das Artefakt meint,
    //   **ohne eine Meldung**, und im Konsens ist genau das der teuerste
    //   Fehler: zwei ehrliche Knoten mit verschiedenen Zahlen.
    //
    // ⛔️ **Und die naechste Generation besteht aus solchen Feldern.** Der
    // Konfigurationssatz der Qwen4-Vorschau bringt vier Untersysteme, die
    // dieses Schema **nicht** ausdruecken kann: einen vierfach geteilten
    // Residualstrom (`hc_count`), eine Blockauswahl in der
    // Aufmerksamkeit (`indexer_*`), eine N-Gramm-Einbettung mit 20
    // Millionen Eintraegen und Einbettungen je Ebene (`ple_*`). **Ein
    // Lader, der davon nichts weiss und die Felder ueberliest, laedt ein
    // Artefakt, das er nicht rechnen kann, und merkt es nicht.**
    //
    // ⚑ **Deshalb ist das zeichengenaue θ_v-Tor heute die einzige
    // Sicherung, die das verhindert**, und es ist zu grob: Es entwertet
    // auch Artefakte, die von einer Erweiterung nichts benutzen. Die
    // feinere Loesung ist eine **Merkmalsliste im Artefakt**, die der
    // Lader gegen seine eigenen Faehigkeiten haelt. Das ist eine
    // Entscheidung ueber das Vertrauensmodell und keine Bauarbeit; sie
    // steht als eigener Punkt an.
    /// **Die Art jeder Ebene**, falls sie sich unterscheiden.
    ///
    /// Leer heisst: alle Ebenen sind gleich gebaut, also
    /// Softmax-Aufmerksamkeit wie bisher. Sonst ein Eintrag je Ebene,
    /// `"full_attention"` oder `"linear_attention"`.
    ///
    /// ⚠️ **Die Laenge muss `num_layers` sein, wenn die Liste nicht leer
    /// ist.** Eine kuerzere Liste waere die schlimmere Form des Fehlers:
    /// Sie sieht aus wie eine Angabe und deckt nur den Anfang.
    #[serde(default)]
    pub layer_types: Vec<String>,
    /// Zahl der Schluesselkoepfe einer rekurrenten Ebene. `0` heisst:
    /// dieses Modell hat keine.
    #[serde(default)]
    pub linear_num_key_heads: usize,
    /// Zahl der Wertkoepfe einer rekurrenten Ebene.
    #[serde(default)]
    pub linear_num_value_heads: usize,
    /// Breite eines Schluesselkopfes der rekurrenten Ebene.
    #[serde(default)]
    pub linear_key_head_dim: usize,
    /// Breite eines Wertkopfes der rekurrenten Ebene. Zusammen mit
    /// [`Self::linear_key_head_dim`] die Form der Zustandsmatrix je Kopf.
    #[serde(default)]
    pub linear_value_head_dim: usize,
    /// Breite der kausalen Faltung vor der Rekurrenz. `0` heisst keine.
    #[serde(default)]
    pub linear_conv_kernel_dim: usize,
    /// **Welche Art Tor am Aufmerksamkeitsausgang sitzt**, leer heisst
    /// keines.
    ///
    /// ⛔️ **Ein Name und kein Wahrheitswert, und das ist eine Lehre aus
    /// einer halben Stunde.** Der erste Entwurf hatte hier
    /// `attn_output_gate: bool`, nach dem Feld derselben Bedeutung in der
    /// 3.6-Konfiguration. Die naechste Generation nennt an derselben
    /// Stelle `output_gate_type: "sigmoid"`, also **einen Namen**, weil es
    /// mehr als eine Art Tor geben kann. 📌 **Ein Wahrheitswert kann nur
    /// zaehlen bis eins**, und wer eine Aufzaehlung als `bool` abbildet,
    /// baut die zweite Variante nicht ein, sondern um.
    #[serde(default)]
    pub output_gate_type: String,
    /// Zahl der Ebenen des Kopfes fuer Mehrfachvorhersage. `0` heisst
    /// keiner.
    ///
    /// ⚠️ **Nur die Zahl, und das ist bewusst zu wenig.** Die naechste
    /// Generation fuehrt den Kopf als **eigenen Block** mit eigener
    /// Ebenenliste und eigenem `rope_theta`, also als kleines Modell im
    /// Modell. Wer ihn wirklich rechnen will, braucht dafuer einen
    /// eigenen Abschnitt; diese Zahl sagt nur, **dass** es einen gibt.
    /// ⚑ **Und sie steht hier, damit ein Artefakt mit MTP nicht
    /// stillschweigend als eines ohne gilt.**
    #[serde(default)]
    pub mtp_num_hidden_layers: usize,
    /// Breite eines **geteilten** Experten, der bei jedem Token feuert.
    /// `0` heisst: es gibt keinen.
    #[serde(default)]
    pub shared_expert_intermediate_size: usize,
    /// Ob die Expertengewichte als **zwei gepackte Tensoren** je Ebene
    /// liegen statt als drei je Experte.
    ///
    /// ⚑ **Eine Aussage ueber das Artefaktlayout und nicht ueber die
    /// Rechnung.** Die Zahlen sind dieselben; nur wo sie stehen, ist
    /// anders, und der Lader muss es wissen, bevor er sucht.
    #[serde(default)]
    pub experts_packed: bool,
    /// **Wieviele Stellen eines Kopfes gedreht werden.**
    ///
    /// `0` heisst: alle, also `head_dim` wie bisher.
    ///
    /// ⛔️ **Bewusst eine Anzahl und kein Faktor.** Die fremde
    /// Konfiguration nennt hier ein Verhaeltnis (`partial_rotary_factor`,
    /// etwa 0,25), und das ist eine **Gleitkommazahl**. Dieses Schema
    /// traegt keine; gebraucht wird ohnehin die Anzahl
    /// (`head_dim · Faktor`, bei 256 und 0,25 also 64), und die ist
    /// ganzzahlig. 📌 **Wer ein Verhaeltnis speichert, das er nie
    /// braucht, holt sich eine Gleitkommazahl in den Vertrag und eine
    /// Multiplikation in den Rechenpfad.** Der Export rechnet sie einmal
    /// aus.
    #[serde(default)]
    pub rotary_dim: usize,

    /// **Was dieses Artefakt zum Rechnen braucht**, als Liste von Namen.
    ///
    /// # ⛔️ Warum es diese Liste gibt und die Felder nicht genuegen
    ///
    /// Ein Lader, der ein Feld nicht kennt, **ueberliest** es. Fuer eine
    /// Beschreibung ist das richtig; fuer ein Feld, das die Rechnung
    /// aendert, ist es der teuerste Fehler, den dieses Projekt kennt:
    /// **zwei ehrliche Knoten mit verschiedenen Zahlen, ohne Meldung.**
    ///
    /// ⚑ **Diese Liste dreht die Beweislast um.** Das Artefakt sagt, was
    /// es braucht; der Lader haelt es gegen [`GEKONNTE_MERKMALE`] und
    /// **weigert sich**, wenn etwas fehlt. Damit ist ein unbekanntes
    /// Merkmal ein Abbruch mit Namen statt einer stillen Abweichung.
    ///
    /// ⚠️ **Leer heisst „von vor dieser Regel" und wird zugelassen.** Die
    /// vier Artefakte vom 2026-09-21 und aelter tragen sie nicht; sie
    /// abzulehnen waere eine Entwertung ohne Anlass.
    ///
    /// ⛔️ **Die Liste wird abgeleitet und nicht getippt.** Der Export
    /// rechnet sie aus der Konfiguration aus. Waere sie von Hand
    /// gepflegt, waere das erste vergessene Merkmal genau der Fall, gegen
    /// den sie gebaut ist.
    #[serde(default)]
    pub merkmale: Vec<String>,

    // ================================================================
    // Die Bauart mit vier Stroemen (Qwen3.8-Flash-Next, ab 2026-10-19)
    // ================================================================
    //
    // ⚑ Alle mit `serde(default)`: null bzw. leer heisst „hat das nicht",
    // und jedes aeltere Artefakt laedt unveraendert. Ein Artefakt, das sie
    // braucht, sagt es ueber die Merkmale `vierstrom`, `ngramm_einbettung`,
    // `blockauswahl` und `zustandstor_sigmoid`.
    /// Zahl der Stroeme (`hc_count`); null heisst ein Residualstrom wie bisher.
    #[serde(default)]
    pub hc_count: usize,
    /// Rang der Mischprojektion eines Torblocks (`hc_lowrank`).
    #[serde(default)]
    pub hc_lowrank: usize,
    /// Die Ebenen mit N-Gramm-Einbettung, **ab null gezaehlt** (die Quelle
    /// zaehlt ab eins).
    #[serde(default)]
    pub ple_ebenen: Vec<usize>,
    #[serde(default)]
    pub ple_embed_dim: usize,
    #[serde(default)]
    pub ple_conv_kernel_size: usize,
    #[serde(default)]
    pub ngram_size: usize,
    #[serde(default)]
    pub heads_per_ngram: usize,
    #[serde(default)]
    pub ngram_vocab_size_base: u64,
    #[serde(default)]
    pub make_ngram_vocab_size_divisible_by: u64,
    #[serde(default)]
    pub ngram_seed: u64,
    #[serde(default)]
    pub eos_token_id: u64,
    /// Die Puffer der Quelle je Einbettungsebene, zur Gegenprobe gegen die
    /// eigene Rechnung (`Ngrammmasse::bemessen`).
    #[serde(default)]
    pub ple_puffer: Vec<PlePuffer>,
    #[serde(default)]
    pub indexer_n_heads: usize,
    #[serde(default)]
    pub indexer_kv_heads: usize,
    #[serde(default)]
    pub indexer_head_dim: usize,
    #[serde(default)]
    pub indexer_budget: usize,
    #[serde(default)]
    pub indexer_compress_ratio: usize,
    /// Die Aktivierung des Tors der Norm im Gated DeltaNet; leer heisst
    /// `silu` wie beim 35B.
    #[serde(default)]
    pub zustandstor: String,

    /// **Wofuer das Artefakt zugelassen ist**: leer oder `netz` heisst wie
    /// bisher, `lokal` heisst **privat, nur auf dieser Maschine**.
    ///
    /// ⚑ **Eine Zusage, die mit dem Artefakt reist** (seit 2026-10-19). Ein
    /// Modell, dessen Lizenz Inferenz fuer Dritte nicht erlaubt (Flash-Next,
    /// `qwen-community-1.0`), oder eines, das ein Nutzer selbst gebaut hat
    /// (`modell_bauen.sh`), traegt `lokal`. Der Netzbetrieb laedt es nicht
    /// ([`load_model_fuer_netz`]), und der Klient bietet es nicht im Netz an.
    ///
    /// ⛔️ **Seit dem 2026-10-21 nicht mehr die Zusage, sondern ein Hinweis**
    /// (Fund 585): Diese Datei deckte kein Hash, also liess sich `lokal` von
    /// Hand zu `netz` machen. Im Netz rechnet nur, was mit seinem Abdruck auf
    /// der Netzliste steht ([`crate::netzfreigabe`]); `lokal` wird zusaetzlich
    /// abgelehnt.
    ///
    /// ⚠️ **Kein Merkmal**, mit Absicht: Es aendert keine Zahl der Rechnung,
    /// und ein Merkmal machte das Artefakt auch fuer jeden aelteren Klienten
    /// unladbar, der es lokal rechnen darf.
    #[serde(default)]
    pub betrieb: String,
}

impl ModelDims {
    /// Ist das Artefakt nur fuer den lokalen Betrieb zugelassen?
    pub fn nur_lokal(&self) -> bool {
        self.betrieb == "lokal"
    }

    /// **Darf der Netzbetrieb dieses Artefakt laden?** Sonst ein Fehler mit
    /// Grund.
    pub fn fuer_netz_zugelassen(&self) -> Result<(), String> {
        if self.nur_lokal() {
            return Err(format!(
                "{}-{} ist ein privates lokales Modell (betrieb = \"lokal\") und fuer den \
                 Netzbetrieb nicht zugelassen; die Lizenz der Gewichte oder die Herkunft \
                 erlaubt keine Inferenz fuer Dritte",
                self.family, self.variant
            ));
        }
        if !self.betrieb.is_empty() && self.betrieb != "netz" {
            return Err(format!("unbekannter Betrieb \"{}\" in model_config.json", self.betrieb));
        }
        Ok(())
    }
}

/// Die drei I64-Puffer einer N-Gramm-Einbettung, wie sie im Checkpoint stehen.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct PlePuffer {
    pub multiplikatoren: Vec<u64>,
    pub groessen: Vec<u64>,
    pub versaetze: Vec<u64>,
}

/// **Was dieser Bau rechnen kann.**
///
/// ⚑ **Eine Liste im Binary und nicht in einer Datei.** Was ein Bau
/// kann, haengt an seinem Quelltext; eine Datei daneben koennte davon
/// abweichen, und dann glaubt der Lader der Datei.
///
/// ⚠️ **Wer ein Merkmal hier eintraegt, sagt zu, dass dieser Bau es
/// rechnet.** Ein Eintrag ohne Umsetzung ist schlimmer als ein
/// fehlender: Er macht aus einem lauten Abbruch eine stille Abweichung.
pub const GEKONNTE_MERKMALE: &[&str] = &[
    // Die dichte Bauart, seit es dieses Projekt gibt.
    "dicht",
    // ⚑ **Seit dem 2026-09-28**: Eingaenge gedrehter Projektionen werden
    // vor der Matrix mit der Hadamard-Drehung ihrer Gewichte gedreht
    // (`QTensor::drehung`). Geprueft gegen die ausmultiplizierte Matrix
    // (`integer_llm_kernels::drehung`).
    "gedreht",
    // Gebundene Einbettung: kein eigenes `lm_head.weight`.
    "gebundene_einbettung",
    // Q und K je Kopf RMS-normiert, vor RoPE.
    "qk_norm",
    // Mixture-of-Experts mit einem Tensorsatz je Experte.
    "moe",
    // Bias an den Aufmerksamkeitsprojektionen.
    "attention_bias",
    // ⚑ **Seit dem 2026-09-21**, mit der hybriden Bauart des
    // Qwen3.6-35B-A3B. Jedes dieser vier ist umgesetzt und geprueft;
    // was dabei geprueft wurde, steht jeweils daneben.
    //
    // Eine rekurrente Zustandsschicht (Gated DeltaNet): Faltung,
    // L2-Normierung, Rekurrenz, Ausgangstor. Gemessen gegen die
    // Fremdimplementierung (Faltung 0,97-faches des Bodens aus der
    // int8-Quantisierung, Rekurrenz 0,55 Stellen von 2^-8, saettigend
    // ueber die Laenge).
    "zustandsschicht",
    // Das Tor am Ausgang der Zustandsschicht: `silu(z)` mal der
    // torgesteuerten Norm. Beides vorhandene Kerne.
    "ausgangstor",
    // Ein geteilter Experte neben dem Gemisch, der bei jedem Token
    // feuert: `aus = experten + sigmoid(tor(x)) * geteilt(x)`.
    "geteilter_experte",
    // Nur die vorderen `rotary_dim` Stellen eines Kopfvektors werden
    // gedreht, der Rest geht unveraendert durch. ⚠️ Die Frequenzen
    // haengen an der Drehbreite, nicht an der Kopfbreite.
    "teildrehung",
    // ⚑ **Seit dem 2026-10-19**, mit der Bauart mit vier Stroemen
    // (Qwen3.8-Flash-Next). Geprueft am Zufallsmodell gegen die Vorlage
    // (`tests/test_flashnext_mini.py`) und, je Baustein, in
    // `integer_llm_kernels::vierstrom`.
    //
    // Vier Stroeme mit Torbloecken statt eines Residualstroms und ohne
    // Normen vor Mischer, Gemisch und Kopf.
    "vierstrom",
    // N-Gramm-Kennungen, Tabelle, Tor je Strom und Faltung mit Abstand.
    // Kennungen gegen die Puffer des echten Checkpoints geprueft.
    "ngramm_einbettung",
    // Die Aufmerksamkeit sieht ab einer Laenge nur die besten Bloecke.
    "blockauswahl",
    // `sigmoid(z)` statt `silu(z)` im Tor der Zustandsnorm.
    "zustandstor_sigmoid",
    // ⛔️ **Seit dem 2026-10-21 (Fund 571):** Der Ausgang der Aufmerksamkeit
    // (der Eingang von `o_proj`) rechnet auf der Skala von `v`. Geprueft am
    // Zufallsmodell der dichten Hybridform gegen die Vorlage
    // (`tests/test_qwen3_5_mini.py`): Abstand 1,2 % an Position 0 statt 26 %.
    "ausgang_auf_v",
];

/// **Die Formen einer rekurrenten Zustandsschicht pruefen.**
///
/// ⚑ **Das Gegenstueck zu [`pruefe_projektionsformen`].** Jede Ebenenart
/// bringt ihre eigenen Tensoren mit, und jede braucht eine Pruefung: Eine
/// falsche Form faellt sonst erst als schlechte Zahl auf, und dann sucht
/// sie niemand im Lader.
fn pruefe_zustandsformen(
    p: &str,
    dims: &ModelDims,
    weights: &LoadedWeights,
) -> Result<(), String> {
    let hidden = dims.hidden_size;
    let k_breite = dims.linear_key_head_dim * dims.linear_num_key_heads;
    let v_breite = dims.linear_value_head_dim * dims.linear_num_value_heads;
    let kanaele = 2 * k_breite + v_breite;

    let pruefe = |name: &str, soll: &[usize]| -> Result<(), String> {
        let tn = format!("{p}.linear_attn.{name}");
        let tensor = require_tensor(weights, &tn)?;
        if tensor.shape != soll {
            return Err(format!(
                "{tn}: Form {:?} passt nicht zu {:?} aus model_config.json \
                 (hidden {hidden}, Schluesselkoepfe {} a {}, Wertkoepfe {} a {})",
                tensor.shape,
                soll,
                dims.linear_num_key_heads,
                dims.linear_key_head_dim,
                dims.linear_num_value_heads,
                dims.linear_value_head_dim
            ));
        }
        Ok(())
    };

    // ⚑ **Eine Projektion fuer q, k und v zusammen**, deshalb die Summe
    //   aus zweimal der Schluesselbreite und einmal der Wertbreite.
    pruefe("in_proj_qkv.weight", &[kanaele, hidden])?;
    pruefe("in_proj_z.weight", &[v_breite, hidden])?;
    // ⚠️ `a` und `b` liefern EINEN Wert je Wertkopf, keine Breite.
    pruefe("in_proj_a.weight", &[dims.linear_num_value_heads, hidden])?;
    pruefe("in_proj_b.weight", &[dims.linear_num_value_heads, hidden])?;
    // Tiefenweise Faltung: je Kanal ein Kern, kein Mischen.
    pruefe("conv1d.weight", &[kanaele, dims.linear_conv_kernel_dim])?;
    pruefe("norm.weight", &[dims.linear_value_head_dim])?;
    pruefe("out_proj.weight", &[hidden, v_breite])?;
    Ok(())
}

/// **Die neun Tensoren einer rekurrenten Zustandsschicht laden.**
///
/// ⚑ **Die Namen stehen hier einmal und heissen wie im Artefakt.** Wer
/// im Artefakt nachsieht, findet sie ohne Uebersetzen wieder.
///
/// ⚠️ **`exp_A` und `dt_bias` sind keine GEMM-Gewichte**, sondern je ein
/// Wert pro Wertkopf; sie kommen deshalb als Bias-Tensor mit
/// Per-Element-Skala und nicht als Matrix mit Zeilenskalen.
/// **Die feinste Skala, bei der `schranke` noch in i16 passt.**
///
/// ⚑ Dieselbe Frage wie `choose_pow2_shift` auf der Exportseite, nur
/// gegen eine Schranke statt gegen einen gemessenen Groesstwert. Eine
/// Schranke von null heisst: Der Kanal traegt nichts, und dann ist die
/// feinste Skala die richtige.
fn feinste_skala(schranke: f64) -> u8 {
    // ⚑ **Ausdruecklich auf beide Faelle geprueft.** Hier stand
    //   `!(schranke > 0.0)`, was NaN mitnimmt, aber beim Lesen wie eine
    //   verneinte Ordnung aussieht. Gemeint sind zwei Dinge: keine Zahl,
    //   oder nichts Positives.
    if !schranke.is_finite() || schranke <= 0.0 {
        return 15;
    }
    for f in (0..=15u8).rev() {
        if schranke * (1u64 << f) as f64 <= i16::MAX as f64 {
            return f;
        }
    }
    0
}

fn lade_zustandsschicht(
    weights: &LoadedWeights,
    scales: &LoadedScales,
    p: &str,
) -> Result<crate::model::Zustandsschicht, String> {
    let hole = |n: &str| -> Result<QTensor, String> {
        Ok(require_tensor(weights, &format!("{p}.linear_attn.{n}"))?.clone())
    };
    // ⚠️ **Der Manifest-Schluessel traegt Unterstriche statt Punkte**,
    // wie bei den Achtsamkeits-Biases auch.
    let hole_wert = |n: &str| -> Result<BiasTensor, String> {
        let key = format!("{p}.linear_attn.{n}").replace('.', "_");
        weights.biases.get(&key).cloned().ok_or_else(|| {
            format!(
                "Fehlender Rekurrenzparameter '{key}' im Artefakt. \
                 `exp_A` und `dt_bias` sind keine GEMM-Gewichte, sondern \
                 je ein Wert pro Wertkopf, und liegen deshalb als \
                 int16-Vorspann mit Per-Element-Skala."
            )
        })
    };
    // ⚑ **Die Schranke je Kanal am Faltungsausgang** (Fund 421), aus
    //   dem Artefakt gerechnet und ohne neue Kalibrierung. Die Faltung
    //   ist tiefenweise, also gilt je Kanal
    //   `|aus[c]| <= Summe_j |w[c][j]| * |ein|`, und `silu` vergroessert
    //   den Betrag nicht.
    let conv1d = hole("conv1d.weight")?;
    let kanaele = conv1d.shifts.len();
    let ein_max = scales
        .scales
        .get(&format!("{p}.linear_attn.in_proj_qkv"))
        .map(|e| e.absmax_observed)
        .ok_or_else(|| {
            format!("Fehlende kalibrierte Aktivierungsskala: {p}.linear_attn.in_proj_qkv")
        })?;
    let kern = if conv1d.data.liegt_vor() { conv1d.data.len() / kanaele.max(1) } else { 0 };
    // ⚑ Ein Platzhalter der Teilablage (Fund 589) hat keine Gewichte, aus
    //   denen sich die Schranke ableiten liesse; seine Ebene rechnet nie.
    let konv_fracs: Vec<u8> = (0..kanaele)
        .filter(|_| conv1d.data.liegt_vor())
        .map(|c| {
            let summe: i64 = conv1d.data[c * kern..(c + 1) * kern]
                .iter()
                .map(|&w| i64::from(w).abs())
                .sum();
            let schranke = summe as f64 / (1u64 << conv1d.shifts[c]) as f64 * ein_max;
            feinste_skala(schranke)
        })
        .collect();

    Ok(crate::model::Zustandsschicht {
        in_proj_qkv: hole("in_proj_qkv.weight")?,
        in_proj_z: hole("in_proj_z.weight")?,
        in_proj_b: hole("in_proj_b.weight")?,
        in_proj_a: hole("in_proj_a.weight")?,
        conv1d,
        exp_a: hole_wert("exp_A")?,
        dt_bias: hole_wert("dt_bias")?,
        norm_gamma: hole("norm.weight")?,
        out_proj: hole("out_proj.weight")?,
        skalen: crate::model::Zustandsskalen {
            qkv_frac: require_scale(scales, &format!("{p}.linear_attn.in_proj_qkv"))?,
            // ⛔️ **Hier stand bis zum 2026-09-22 `{p}.linear_attn`**, und
            // das ist die Skala des EBENENAUSGANGS (nach `out_proj`),
            // nicht die der Faltung. Der Unterschied betrug beim grossen
            // Modell sieben Bit, und `v` ging damit um den Faktor 128
            // falsch in die Rekurrenz.
            //
            // 📌 **Zwei Skalen, deren Schluessel sich um ein Wort
            // unterscheiden, sind der leichteste Griff daneben.**
            // ⚑ **Seit Fund 421 abgeleitet statt gefordert.** Die
            //   Laufzeit rechnet die Schranke je Kanal selbst aus den
            //   Faltungsgewichten; die kalibrierte Sammelskala ist nur
            //   noch eine Meldung. ⚠️ **Und sie fehlt im Skalenpaket**,
            //   weil `faltungsskala_ergaenzen` nur im Kalibrierungspfad
            //   laeuft. 📌 Eine Angabe, die es nur auf einem von zwei
            //   Wegen gibt, ist keine Grundlage.
            konv_frac: konv_fracs.iter().copied().min().unwrap_or(0),
            konv_fracs,
            z_frac: require_scale(scales, &format!("{p}.linear_attn.in_proj_z"))?,
            a_frac: require_scale(scales, &format!("{p}.linear_attn.in_proj_a"))?,
            b_frac: require_scale(scales, &format!("{p}.linear_attn.in_proj_b"))?,
            norm_aus_frac: require_scale(scales, &format!("{p}.linear_attn.norm"))?,
        },
    })
}

impl ModelDims {
    /// **Traegt der Mischer ein Tor am Ausgang?**
    ///
    /// ⚑ **Gilt in dieser Bauart fuer BEIDE Mischer.** Beim
    /// `Qwen3.6-35B-A3B` liefert `q_proj` die doppelte Kopfbreite
    /// (Abfrage und Tor), und die Zustandsschicht hat ihr `in_proj_z`.
    /// Ein Modell, das nur eines von beiden torsteuert, gibt es heute
    /// nicht; taucht eines auf, wird aus diesem einen Feld ein zweites.
    pub fn hat_ausgangstor(&self) -> bool {
        !self.output_gate_type.is_empty()
    }

    /// **Mischt diese Ebene rekurrent?**
    ///
    /// ⚑ **Ein leeres `layer_types` heisst „alle achtsam"**, und das
    /// deckt jedes Modell ab, das dieses Projekt bisher laedt. Erst ein
    /// Modell mit gemischten Ebenen fuellt das Feld.
    ///
    /// ⚠️ **Ein unbekannter Eintrag ist rekurrent NICHT.** Er wird als
    /// Achtsamkeit behandelt, und dann fehlt beim Laden ein Tensor mit
    /// klarer Meldung. **Das ist besser als still eine Zustandsschicht
    /// anzunehmen**, die es nicht gibt; ausserdem faengt das
    /// Merkmalstor unbekannte Bauarten schon vorher ab.
    pub fn ist_rekurrente_ebene(&self, idx: usize) -> bool {
        self.layer_types
            .get(idx)
            .is_some_and(|a| a == "linear_attention")
    }

    /// **Prueft, ob dieser Bau alles kann, was das Artefakt braucht.**
    ///
    /// ⛔️ **Ein unbekanntes Merkmal ist ein Abbruch und keine Warnung.**
    /// Der Sinn dieser Liste ist, dass ein Artefakt, das mehr braucht als
    /// dieser Bau kann, **nicht gerechnet** wird. Eine Warnung waere eine
    /// Meldung, die jemand uebersieht, und danach steht eine falsche Zahl
    /// im Konsens.
    pub fn pruefe_merkmale(&self) -> Result<(), String> {
        let fehlend: Vec<&str> = self
            .merkmale
            .iter()
            .map(|m| m.as_str())
            .filter(|m| !GEKONNTE_MERKMALE.contains(m))
            .collect();
        if fehlend.is_empty() {
            return Ok(());
        }
        Err(format!(
 "dieses Artefakt braucht Merkmale, die dieser Bau nicht rechnet: {}. Gekonnt sind: {}. Ein Artefakt mit unbekanntem Merkmal wird nicht geladen, weil ein uebersehenes Merkmal eine falsche Zahl ergibt und keine Fehlermeldung.",
            fehlend.join(", "),
            GEKONNTE_MERKMALE.join(", ")
        ))
    }
}

/// Laedt und validiert die Modell-Dimensionen aus `model_config.json`.
pub fn load_model_dims(artifact_dir: &Path) -> Result<ModelDims, String> {
    let path = artifact_dir.join("model_config.json");
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Fehler beim Lesen von model_config.json: {}", e))?;
    let dims: ModelDims = serde_json::from_str(&content)
        .map_err(|e| format!("Ungueltiges model_config.json: {}", e))?;

    if dims.num_layers == 0
        || dims.hidden_size == 0
        || dims.num_heads == 0
        || dims.num_kv_heads == 0
        || dims.head_dim == 0
        || dims.vocab_size == 0
    {
        return Err("model_config.json: alle Modell-Dimensionen muessen > 0 sein".to_string());
    }
    // ⚑ **Fund 59 (2026-08-25): `hidden_size == num_heads * head_dim` gilt
    // nicht allgemein.** Hier stand genau diese Gleichung als harte
    // Ablehnung. Bei Qwen2.5-0,5B (896 = 14·64) und Qwen2.5-7B
    // (3584 = 28·128) trifft sie zu, und mit zwei Modellen sah sie wie
    // eine Modelleigenschaft aus. **Qwen3-4B hat `hidden_size` 2560 und
    // `num_heads · head_dim` = 32·128 = 4096** (gegen die echte
    // `config.json` geprueft, nicht aus einer Modellkarte).
    //
    // Die Architektur entkoppelt beides: Q/K/V projizieren nach
    // `n·head_dim`, `o_proj` bildet von dort auf `hidden_size` zurueck.
    // Eine Beziehung zwischen den beiden Zahlen verlangt niemand.
    //
    // **Ersetzt statt geloescht.** Die Gleichung schuetzte tatsaechlich
    // etwas, naemlich eine vertippte Konfiguration; ohne Ersatz waere die
    // Behebung eine Regression. An ihre Stelle treten die Formpruefungen
    // der Projektionsmatrizen je Layer
    // ([`pruefe_projektionsformen`]) — dieselbe Schutzwirkung, aber
    // gegen die Groessen, auf die es wirklich ankommt.
    if !dims.head_dim.is_multiple_of(2) {
        return Err(format!(
            "model_config.json: head_dim ({}) muss gerade sein (RoPE paart je zwei Elemente ueber den Half-Split)",
            dims.head_dim
        ));
    }
    if !dims.num_heads.is_multiple_of(dims.num_kv_heads) {
        return Err(format!(
            "model_config.json: num_heads ({}) ist kein Vielfaches von num_kv_heads ({}) (GQA-Gruppierung nicht moeglich)",
            dims.num_heads, dims.num_kv_heads
        ));
    }

    Ok(dims)
}

/// Was beim Laden eines Manifesteintrags herauskommt.
///
/// ⚑ **Ein Aufzaehlungstyp, damit der Eintrag fuer sich steht.** Bis zum
/// 2026-09-11 schrieb die Schleife unmittelbar in drei Sammlungen; damit
/// war jeder Eintrag an die Schleife gebunden und keiner an einen
/// anderen Faden zu geben.
enum Geladen {
    Gewicht(String, LoadedWeight),
    Kopf(LmHead),
    Vorspann(String, BiasTensor),
}

/// Laedt **einen** Eintrag des Gewichtsmanifests und prueft ihn.
///
/// Der ganze Rumpf stand bis zum 2026-09-11 in der Schleife von
/// [`load_weights`]; herausgezogen ist er unveraendert, nur die drei
/// Einfuegungen sind zu drei Rueckgaben geworden.
fn eintrag_laden(
    artifact_dir: &Path,
    name: String,
    entry: WeightManifestEntry,
    pruefen: bool,
) -> Result<Geladen, String> {
    if entry.dtype == TERNAER_DTYPE {
        return ternaer_laden(artifact_dir, name, entry, pruefen);
    }
    if entry.dtype == VIERBIT_DTYPE {
        return vierbit_laden(artifact_dir, name, entry, pruefen);
    }
    // INT16-Tensoren: der LM-Head (spec-Ausnahme 0.6.0) und seit
    // theta_v 0.13.0 die Attention-Biases (Fund 23, siehe BiasTensor).
    if entry.dtype == "int16" {
        // ⚑ **Gemeint ist eine ART, nicht ein Name**: Werte mit einer
        // Skala JE ELEMENT statt einer Matrix mit Zeilenskalen. Bis zum
        // 2026-09-21 hiess die Regel „endet auf `_bias`", und das traf
        // die Sache nur, solange alle solchen Werte so hiessen.
        //
        // ⛔️ **Der erste, der anders heisst, ist `exp_A`** der
        // rekurrenten Zustandsschicht: ein Wert je Wertkopf, zur
        // Exportzeit aus `A_log` gerechnet. Er ist genauso ein
        // Per-Element-Wert wie ein Bias und wurde trotzdem abgewiesen.
        //
        // 📌 **Eine Regel, die eine Art ueber einen Namen erkennt, haelt
        // genau so lange, wie sich alle an die Namenskonvention halten.**
        // Die Liste steht deshalb hier, mit dem Grund je Eintrag, statt
        // als Zeichenkettenvergleich im Rumpf.
        const PRO_ELEMENT: &[&str] = &[
            // Q/K/V-Biases der Aufmerksamkeit (Fund 23).
            "_bias",
            // `exp(A_log)` der Zustandsschicht, ein Wert je Wertkopf.
            "_exp_A",
        ];
        let ist_pro_element = PRO_ELEMENT.iter().any(|s| name.ends_with(s));
        if name != "lm_head" && !ist_pro_element {
            return Err(format!(
                "{}: int16 ist nur fuer den LM-Head und fuer Werte mit einer \
                 Skala je Element zulaessig (heute {})",
                name,
                PRO_ELEMENT.join(", ")
            ));
        }
        let ist_bias = ist_pro_element;
        let shifts_file = entry.shifts_file.as_ref().ok_or_else(|| {
            format!("{}: int16-Eintrag ohne shifts_file", name)
        })?;
        if !ist_bias && entry.shape.len() != 2 {
            return Err(format!("{}: LM-Head erwartet shape [vocab, hidden]", name));
        }
        if ist_bias && entry.shape.len() != 1 {
            return Err(format!("{}: Bias erwartet eindimensionale shape", name));
        }

        // ⚑ **Der Kopf als Abbild, die Biases im Heap** (Fund 370). Ein
        // Bias hat ein paar Tausend Werte; der Kopf beim 30B 311 Millionen.
        let pfad = artifact_dir.join(&entry.file);
        let (gelesen, abbild) = if ist_bias {
            let b = std::fs::read(&pfad)
                .map_err(|e| format!("Fehler beim Lesen von {}: {}", entry.file, e))?;
            (Some(b), None)
        } else {
            let datei = std::fs::File::open(&pfad)
                .map_err(|e| format!("Fehler beim Oeffnen von {}: {}", entry.file, e))?;
            // SICHERHEIT: wie bei den int8-Gewichten weiter unten, lesend
            // geöffnet und unmittelbar danach über SHA-256 geprüft.
            let a = unsafe { memmap2::Mmap::map(&datei) }
                .map_err(|e| format!("Fehler beim Abbilden von {}: {}", entry.file, e))?;
            crate::model::abbild_vorbereiten(&a);
            (None, Some(a))
        };
        let bytes: &[u8] = match (&gelesen, &abbild) {
            (Some(b), _) => b,
            (None, Some(a)) => a,
            (None, None) => unreachable!("einer von beiden ist gesetzt"),
        };
        let expected_len: usize = entry.shape.iter().product::<usize>() * 2;
        if bytes.len() != expected_len {
            return Err(format!(
                "{}: {} Bytes in '{}', aber shape {:?} erwartet {} Bytes (int16)",
                name, bytes.len(), entry.file, entry.shape, expected_len
            ));
        }
        if pruefen {
            let digest = sha256_hex(bytes);
            if digest != entry.hash {
                return Err(format!(
                    "{}: SHA-256 {} stimmt nicht mit Manifest-Hash {} ueberein",
                    name, digest, entry.hash
                ));
            }
        }

        let shift_bytes = std::fs::read(artifact_dir.join(shifts_file))
            .map_err(|e| format!("Fehler beim Lesen von {}: {}", shifts_file, e))?;
        if shift_bytes.len() != entry.shape[0] {
            return Err(format!(
                "{}: {} Shifts in '{}', aber {} Zeilen erwartet",
                name, shift_bytes.len(), shifts_file, entry.shape[0]
            ));
        }
        if let Some(expected_shifts_hash) = &entry.shifts_hash {
            let shifts_digest = sha256_hex(&shift_bytes);
            if shifts_digest != *expected_shifts_hash {
                return Err(format!(
                    "{}: SHA-256 der Shifts-Datei {} stimmt nicht mit Manifest-Hash {} ueberein",
                    name, shifts_digest, expected_shifts_hash
                ));
            }
        }

        // little-endian i16, ein Wert je zwei Bytes. Die Laengenpruefung
        // stand hier bisher nicht: `chunks_exact` verwarf ein einzelnes
        // Restbyte stillschweigend und lud ein um ein halbes Element
        // gekuerztes Gewicht. Eine beschaedigte Datei muss auffallen.
        if !bytes.len().is_multiple_of(2) {
            return Err(format!(
                "{}: Datei hat ungerade Byteanzahl ({}), kann keine \
                 i16-Folge sein",
                name,
                bytes.len()
            ));
        }
        // `unknown_lints` muss mit erlaubt sein: Den Lint-Namen gibt es
        // erst ab clippy 1.98, ein `allow` darauf ist auf aelteren
        // Werkzeugketten selbst eine Warnung.
        //
        // `as_chunks::<2>()` waere der Vorschlag, ist aber erst seit Rust
        // 1.88 stabil. Die Schwester-Crates erklaeren MSRV 1.85; dieses
        // hier hat keine Angabe, und ein stillschweigend hoeherer Bedarf
        // waere schlimmer als eine ausdrueckliche Ausnahme.
        #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
        return Ok(match abbild {
            None => {
                let data: Vec<i16> = bytes
                    .chunks_exact(2)
                    .map(|c| i16::from_le_bytes([c[0], c[1]]))
                    .collect();
                Geladen::Vorspann(name, BiasTensor { data, shifts: shift_bytes })
            }
            Some(a) => Geladen::Kopf(LmHead {
                data: Kopfdaten::aus_abbild(a),
                shape: entry.shape,
                shifts: shift_bytes,
                drehung: None,
                karte: Default::default(),
                karte_aus: Default::default(),
            }),
        });
    }

    if entry.dtype != "int8" {
        return Err(format!(
            "{}: nicht unterstuetzter dtype '{}' (erwartet 'int8')",
            name, entry.dtype
        ));
    }
    if entry.shape.is_empty() {
        return Err(format!("{}: leere shape im Manifest", name));
    }

    // ⚑ **Fund 62 (2026-08-25): Abbild statt Heap-Kopie.**
    //
    // Hier stand `std::fs::read`, also eine Kopie jeder Gewichtsdatei
    // in den Heap. Für 0,74 GB und 8,1 GB trägt das. Das Artefakt von
    // Qwen3-30B-A3B ist **29 GiB** gegen 24 GiB Arbeitsspeicher, und
    // der Versuch zeigte das schlechteste denkbare Verhalten: Während
    // der Prozess las, schrieb das System seinen Heap in die
    // Auslagerung. RSS fiel von 8,9 auf 1,9 GiB, der Swap wuchs von
    // 2,9 auf 4,1 GB. Von der Platte lesen und sofort wieder auf die
    // Platte schreiben.
    //
    // Als Abbild sind dieselben Bytes **saubere, dateigestützte
    // Seiten**: Das System verwirft sie unter Druck und liest sie bei
    // Bedarf neu, statt sie auszulagern. Für ein Mixture-of-Experts-Modell ist
    // das mehr als eine Notlösung, denn bei Top-8 von 128 rührt ein
    // Token nur ein Sechzehntel der Expertengewichte an.
    //
    // Gemessen: 18 873 Abbildungen in einem Prozess sind auf dieser
    // Maschine unproblematisch (Deskriptorgrenze 1 048 576).
    let pfad = artifact_dir.join(&entry.file);
    let datei = std::fs::File::open(&pfad)
        .map_err(|e| format!("Fehler beim Oeffnen von {}: {}", entry.file, e))?;
    // SICHERHEIT: `Mmap::map` ist unsicher, weil ein Fremdprozess die
    // Datei unter dem Abbild ändern könnte. Hier liegt sie im
    // Artefaktverzeichnis, wird ausschließlich lesend geöffnet, und
    // ihr Inhalt ist unmittelbar danach über SHA-256 gegen das
    // Manifest geprüft. Eine Änderung nach dieser Prüfung wäre
    // dieselbe Klasse von Angriff wie eine Änderung an einer
    // eingelesenen Datei zwischen Lesen und Verwenden.
    let abbild = unsafe { memmap2::Mmap::map(&datei) }
        .map_err(|e| format!("Fehler beim Abbilden von {}: {}", entry.file, e))?;

    let expected_len: usize = entry.shape.iter().product();
    if abbild.len() != expected_len {
        return Err(format!(
            "{}: {} Bytes in '{}', aber shape {:?} erwartet {} Bytes",
            name, abbild.len(), entry.file, entry.shape, expected_len
        ));
    }

    // **Die Prüfsumme liest jedes Byte, und das ist in Ordnung.**
    // Sie bindet das Artefakt an θ_v; ohne sie fiele der Anker weg.
    // Anders als eine Heap-Kopie bleibt danach nichts belegt: Die
    // berührten Seiten sind sauber und werden bei Bedarf verworfen.
    // ⚑ **Fund 331 auch hier, und hier wiegt er am schwersten.**
    // Die Pruefsumme liest jedes Byte, und ohne Ankuendigung holt
    // das Abbild sie Seite fuer Seite: 0,44 GB/s statt 3,41. Fuer
    // 29 GB sind das 66 statt 9 Sekunden, **nur fuer das Warten auf
    // einzelne Seitenfehler**. Ein Rat vor dem ersten Byte kostet
    // einen Systemaufruf.
    // ⚑ **Der Rat gilt auch ohne Pruefung.** Die Seiten werden ohnehin
    //   gebraucht, nur eben erst beim Rechnen; ein Systemaufruf spart
    //   dort dieselben Seitenfehler.
    crate::model::abbild_vorbereiten(&abbild);
    if pruefen {
        let digest = sha256_hex(&abbild);
        if digest != entry.hash {
            return Err(format!(
                "{}: SHA-256 {} stimmt nicht mit Manifest-Hash {} ueberein",
                name, digest, entry.hash
            ));
        }
    }

    // Per-Channel-Shifts (theta_v 0.7.0): eine shifts_file mit einem
    // Shift je Zeile. Aeltere Artefakte/Synthetik-Fixtures ohne
    // shifts_file tragen einen uniformen entry.shift, der je Zeile
    // repliziert wird.
    let shifts: Vec<u8> = if let Some(shifts_file) = &entry.shifts_file {
        let shift_bytes = std::fs::read(artifact_dir.join(shifts_file))
            .map_err(|e| format!("Fehler beim Lesen von {}: {}", shifts_file, e))?;
        if shift_bytes.len() != entry.shape[0] {
            return Err(format!(
                "{}: {} Shifts in '{}', aber {} Zeilen erwartet",
                name, shift_bytes.len(), shifts_file, entry.shape[0]
            ));
        }
        if let Some(expected_shifts_hash) = &entry.shifts_hash {
            let shifts_digest = sha256_hex(&shift_bytes);
            if shifts_digest != *expected_shifts_hash {
                return Err(format!(
                    "{}: SHA-256 der Shifts-Datei {} stimmt nicht mit Manifest-Hash {} ueberein",
                    name, shifts_digest, expected_shifts_hash
                ));
            }
        }
        shift_bytes
    } else {
        if entry.shift < 0 || entry.shift > u8::MAX as i64 {
            return Err(format!(
                "{}: shift {} liegt ausserhalb von 0..=255 (und keine shifts_file vorhanden)",
                name, entry.shift
            ));
        }
        vec![entry.shift as u8; entry.shape[0]]
    };

    let tensor = QTensor {
        data: std::sync::Arc::new(crate::model::Gewichtsdaten::Abbild(abbild)),
        shape: entry.shape,
        shifts,
        drehung: None,
        karte: Default::default(),
    };
    Ok(Geladen::Gewicht(name, LoadedWeight {
        tensor,
        original_name: entry.original_name,
        scale: entry.scale,
    }))
}

/// Oeffnet eine Artefaktdatei als Abbild und prueft ihre Pruefsumme,
/// wie es der int8-Weg in [`eintrag_laden`] tut (Begruendung dort).
fn abbild_geprueft(artifact_dir: &Path, name: &str, datei: &str, hash: &str, pruefen: bool) -> Result<memmap2::Mmap, String> {
    let f = std::fs::File::open(artifact_dir.join(datei))
        .map_err(|e| format!("{name}: Fehler beim Oeffnen von {datei}: {e}"))?;
    // SICHERHEIT: wie bei den int8-Gewichten, lesend geoeffnet und
    // unmittelbar danach ueber SHA-256 geprueft.
    let abbild = unsafe { memmap2::Mmap::map(&f) }
        .map_err(|e| format!("{name}: Fehler beim Abbilden von {datei}: {e}"))?;
    crate::model::abbild_vorbereiten(&abbild);
    if pruefen {
        let digest = sha256_hex(&abbild);
        if digest != hash {
            return Err(format!("{name}: SHA-256 {digest} von {datei} stimmt nicht mit Manifest-Hash {hash} ueberein"));
        }
    }
    Ok(abbild)
}

/// Die Vorzeichen einer Eingangsdrehung, falls der Eintrag eine traegt.
///
/// ⚑ **Eine Datei je Breite, von allen Tensoren dieser Breite geteilt**:
/// Gleiche Datei heisst gleicher `Arc`, und daran erkennt das Modell, dass
/// q, k und v dieselbe gedrehte Eingabe nehmen koennen. Der Zwischenspeicher
/// haengt an der Pruefsumme, nicht am Namen.
fn vorzeichen_laden(
    artifact_dir: &Path,
    name: &str,
    entry: &WeightManifestEntry,
    spalten: usize,
) -> Result<Option<std::sync::Arc<Vec<i8>>>, String> {
    use std::sync::{Arc, Mutex, OnceLock};
    static GELESEN: OnceLock<Mutex<std::collections::HashMap<String, Arc<Vec<i8>>>>> = OnceLock::new();
    let Some(datei) = entry.drehung_file.as_deref() else {
        return Ok(None);
    };
    let hash = entry
        .drehung_hash
        .as_deref()
        .ok_or_else(|| format!("{name}: drehung_file ohne drehung_hash"))?;
    let schluessel = format!("{}:{hash}", artifact_dir.display());
    let tabelle = GELESEN.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Some(v) = tabelle.lock().unwrap_or_else(|e| e.into_inner()).get(&schluessel) {
        if v.len() != spalten {
            return Err(format!("{name}: {} Vorzeichen fuer {spalten} Eingaenge", v.len()));
        }
        return Ok(Some(v.clone()));
    }
    let bytes = std::fs::read(artifact_dir.join(datei)).map_err(|e| format!("{name}: {datei}: {e}"))?;
    if sha256_hex(&bytes) != hash {
        return Err(format!("{name}: SHA-256 von {datei} stimmt nicht mit dem Manifest ueberein"));
    }
    let v: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
    if v.len() != spalten || v.iter().any(|&s| s != 1 && s != -1) {
        return Err(format!("{name}: {datei} traegt nicht {spalten} Vorzeichen +1/-1"));
    }
    if !spalten.is_multiple_of(integer_llm_kernels::drehung::BLOCK) {
        return Err(format!("{name}: {spalten} Eingaenge sind kein Vielfaches der Drehblockgroesse"));
    }
    // ⛔️ **Der erste Eintrag gewinnt, atomar** (Fund 501, 2026-09-29). Hier
    //    stand `insert`, nach dem Nachsehen und dem Lesen: Laden zwei Faeden
    //    gleichzeitig dieselben Vorzeichen (gate und up einer Ebene, der
    //    Lader arbeitet parallel), verpassen beide den Eintrag, und jeder
    //    bekam sein eigenes `Arc`. `Drehung::gleich` verglich Zeiger, und
    //    das 27B brach in einem von sieben Agentenlaeufen mit „gate und up
    //    muessen dieselbe Eingangsdrehung tragen" ab.
    let v = tabelle
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(schluessel)
        .or_insert_with(|| Arc::new(v))
        .clone();
    Ok(Some(v))
}

/// Laedt einen ternaer gepackten Tensor ([`TERNAER_DTYPE`]).
///
/// ⚑ **Die Shifts sind Pflicht**, einer je Zeile wie beim int8-Gewicht,
/// aus dem der Tensor gepackt ist; ohne sie waere es nicht mehr dieselbe
/// Zahl.
fn ternaer_laden(artifact_dir: &Path, name: String, entry: WeightManifestEntry, pruefen: bool) -> Result<Geladen, String> {
    if !ternaer_zulaessig(&name) {
        return Err(format!(
            "{name}: ternaer ist nur fuer den Kopf, die Projektionen dichter Ebenen ({}) und \
             die gerouteten Experten ({}) zulaessig; der Rechenweg dieses Tensors liest int8",
            TERNAER_ZULAESSIG.join(", "),
            TERNAER_ZULAESSIG_EXPERTE.join(", ")
        ));
    }
    if entry.shape.len() != 2 {
        return Err(format!("{name}: ternaer erwartet eine Matrix, shape {:?}", entry.shape));
    }
    let (zeilen, spalten) = (entry.shape[0], entry.shape[1]);
    let betraege_file = entry
        .betraege_file
        .as_deref()
        .ok_or_else(|| format!("{name}: ternaerer Eintrag ohne betraege_file"))?;
    let betraege_hash = entry
        .betraege_hash
        .as_deref()
        .ok_or_else(|| format!("{name}: ternaerer Eintrag ohne betraege_hash"))?;
    let shifts_file = entry
        .shifts_file
        .as_deref()
        .ok_or_else(|| format!("{name}: ternaerer Eintrag ohne shifts_file"))?;

    let muster = abbild_geprueft(artifact_dir, &name, &entry.file, &entry.hash, pruefen)?;
    let betraege = abbild_geprueft(artifact_dir, &name, betraege_file, betraege_hash, pruefen)?;
    if betraege.len() % 2 != 0 {
        return Err(format!("{name}: {betraege_file} hat eine ungerade Byteanzahl ({})", betraege.len()));
    }
    let shifts = std::fs::read(artifact_dir.join(shifts_file))
        .map_err(|e| format!("{name}: Fehler beim Lesen von {shifts_file}: {e}"))?;
    if shifts.len() != zeilen {
        return Err(format!("{name}: {} Shifts in '{shifts_file}', aber {zeilen} Zeilen erwartet", shifts.len()));
    }
    if let Some(soll) = &entry.shifts_hash {
        let ist = sha256_hex(&shifts);
        if ist != *soll {
            return Err(format!("{name}: SHA-256 der Shifts-Datei {ist} stimmt nicht mit Manifest-Hash {soll} ueberein"));
        }
    }
    let daten = crate::model::Ternaerdaten::neu(
        crate::model::Gewichtsdaten::Abbild(muster),
        Kopfdaten::aus_abbild(betraege),
        zeilen,
        spalten,
    )
    .map_err(|e| format!("{name}: {e}"))?;
    // Die Skala der gedrehten Eingabe steht in `scales.json` und wird beim
    // Modellbau eingetragen (`drehungen_skalieren`); bis dahin 0.
    let drehung = vorzeichen_laden(artifact_dir, &name, &entry, spalten)?
        .map(|v| std::sync::Arc::new(crate::model::Drehung { vorzeichen: v, frac: 0 }));

    if name == "lm_head" {
        return Ok(Geladen::Kopf(LmHead {
            data: Kopfdaten::Ternaer(Box::new(daten)),
            shape: entry.shape,
            shifts,
            drehung,
            karte: Default::default(),
            karte_aus: Default::default(),
        }));
    }
    Ok(Geladen::Gewicht(name, LoadedWeight {
        tensor: QTensor {
            data: std::sync::Arc::new(crate::model::Gewichtsdaten::Ternaer(Box::new(daten))),
            shape: entry.shape,
            shifts,
            drehung,
            karte: Default::default(),
        },
        original_name: entry.original_name,
        scale: entry.scale,
    }))
}

/// Laedt einen Vierbittensor ([`VIERBIT_DTYPE`]).
///
/// ⚑ **Die Shifts sind Pflicht**, einer je Zeile wie beim int8-Gewicht, aus
/// dem der Tensor gepackt ist; ohne sie waere es nicht mehr dieselbe Zahl.
fn vierbit_laden(artifact_dir: &Path, name: String, entry: WeightManifestEntry, pruefen: bool) -> Result<Geladen, String> {
    if !vierbit_zulaessig(&name) {
        return Err(format!(
            "{name}: vier Bit ist nur fuer die Projektionen dichter Ebenen ({}) und die gerouteten \
             Experten ({}) zulaessig; der Rechenweg dieses Tensors liest int8",
            TERNAER_ZULAESSIG.join(", "),
            TERNAER_ZULAESSIG_EXPERTE.join(", ")
        ));
    }
    if entry.shape.len() != 2 {
        return Err(format!("{name}: vier Bit erwartet eine Matrix, shape {:?}", entry.shape));
    }
    let (zeilen, spalten) = (entry.shape[0], entry.shape[1]);
    let gitter_file = entry
        .gitter_file
        .as_deref()
        .ok_or_else(|| format!("{name}: Vierbiteintrag ohne gitter_file"))?;
    let gitter_hash = entry
        .gitter_hash
        .as_deref()
        .ok_or_else(|| format!("{name}: Vierbiteintrag ohne gitter_hash"))?;
    let shifts_file = entry
        .shifts_file
        .as_deref()
        .ok_or_else(|| format!("{name}: Vierbiteintrag ohne shifts_file"))?;

    let codes = abbild_geprueft(artifact_dir, &name, &entry.file, &entry.hash, pruefen)?;
    let gitter = abbild_geprueft(artifact_dir, &name, gitter_file, gitter_hash, pruefen)?;
    let shifts = std::fs::read(artifact_dir.join(shifts_file))
        .map_err(|e| format!("{name}: Fehler beim Lesen von {shifts_file}: {e}"))?;
    if shifts.len() != zeilen {
        return Err(format!("{name}: {} Shifts in '{shifts_file}', aber {zeilen} Zeilen erwartet", shifts.len()));
    }
    if let Some(soll) = &entry.shifts_hash {
        let ist = sha256_hex(&shifts);
        if ist != *soll {
            return Err(format!("{name}: SHA-256 der Shifts-Datei {ist} stimmt nicht mit Manifest-Hash {soll} ueberein"));
        }
    }
    let daten = crate::model::Vierbitdaten::neu(
        crate::model::Gewichtsdaten::Abbild(codes),
        crate::model::Gewichtsdaten::Abbild(gitter),
        zeilen,
        spalten,
    )
    .map_err(|e| format!("{name}: {e}"))?;
    let drehung = vorzeichen_laden(artifact_dir, &name, &entry, spalten)?
        .map(|v| std::sync::Arc::new(crate::model::Drehung { vorzeichen: v, frac: 0 }));
    Ok(Geladen::Gewicht(name, LoadedWeight {
        tensor: QTensor {
            data: std::sync::Arc::new(crate::model::Gewichtsdaten::Vierbit(Box::new(daten))),
            shape: entry.shape,
            shifts,
            drehung,
            karte: Default::default(),
        },
        original_name: entry.original_name,
        scale: entry.scale,
    }))
}

/// **Alle Eintraege pruefen, auf so vielen Faeden wie Kerne da sind.**
///
/// ## 📌 Fund 333 (2026-09-11): zwei Minuten Ladezeit waren eine Pruefsumme
///
/// Die Pruefsumme liest jedes Byte, und das ist richtig: Sie bindet das
/// Artefakt an θ_v. Sie lief nur **auf einem Kern**. Gemessen an
/// Qwen3-30B-A3B (29 GB, 37 747 Dateien): rund **180 MB/s**, also die
/// Geschwindigkeit der reinen Rust-Fassung von SHA-256, und daraus
/// folgen die zwei Minuten vor dem ersten Token.
///
/// ⚑ **Der Engpass war nie die Platte.** Mit dem Rat aus Fund 331
/// liefert sie 3,4 GB/s; die Pruefsumme holte davon ein Zwanzigstel ab.
///
/// ⚑ **Und es ist kein neues Bauteil noetig.** Eine Beschleunigung ueber
/// `sha2/asm` haette eine weitere Kiste in die Lieferkette geholt, und
/// ueber die entscheidet der Projektinhaber, nicht eine Ladezeit. Ein
/// Dutzend Faeden ueber dieselbe reine Fassung bringt denselben Faktor,
/// ohne dass jemand einem Fremden mehr glauben muss.
///
/// ⚑ **Die Reihenfolge des Ergebnisses haengt nicht an den Faeden.** Die
/// Eintraege werden in Manifestreihenfolge abgearbeitet und in
/// Manifestreihenfolge zusammengefuehrt; der **erste** Fehler ist der
/// mit dem kleinsten Index, nicht der, den ein Faden zuerst sah. Das ist
/// strenger als vorher: Bis heute entschied die Reihenfolge einer
/// `HashMap`, welcher von mehreren Fehlern gemeldet wurde.
fn alle_eintraege_laden(
    artifact_dir: &Path,
    liste: Vec<(String, WeightManifestEntry)>,
    pruefen: bool,
) -> Result<Vec<Geladen>, String> {
    let faeden = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    if faeden < 2 || liste.len() < 2 {
        return liste
            .into_iter()
            .map(|(n, e)| eintrag_laden(artifact_dir, n, e, pruefen))
            .collect();
    }

    let anzahl = liste.len();
    let je = anzahl.div_ceil(faeden);
    let mut teile: Vec<Vec<(String, WeightManifestEntry)>> = Vec::with_capacity(faeden);
    let mut rest = liste;
    while !rest.is_empty() {
        let schnitt = je.min(rest.len());
        let hinten = rest.split_off(schnitt);
        teile.push(rest);
        rest = hinten;
    }

    // ⚠️ **Ein Bereich und kein stehender Pool.** Dieser Weg laeuft
    // einmal je Prozess; der Pool aus `kernels` ist fuer 1 152 Runden
    // je Token gebaut und braucht hier nicht bemueht zu werden.
    let ergebnisse: Vec<Result<Vec<Geladen>, String>> = std::thread::scope(|bereich| {
        let griffe: Vec<_> = teile
            .into_iter()
            .map(|teil| {
                bereich.spawn(move || {
                    teil.into_iter()
                        .map(|(n, e)| eintrag_laden(artifact_dir, n, e, pruefen))
                        .collect::<Result<Vec<_>, String>>()
                })
            })
            .collect();
        griffe.into_iter().map(|g| g.join().unwrap_or_else(|_| Err("Ladefaden abgestuerzt".into()))).collect()
    });

    let mut alle = Vec::with_capacity(anzahl);
    for teil in ergebnisse {
        alle.extend(teil?);
    }
    Ok(alle)
}

/// Laedt alle INT8-Gewichte aus `weights_manifest.json` und den darin
/// referenzierten `.bin`-Dateien (raw int8, row-major, little-endian).
///
/// Validiert pro Tensor dtype, Form, Dateigroesse und den SHA-256-Hash gegen
/// das Manifest. Fehlerhafte Artefakte werden komplett abgelehnt.
pub fn load_weights(artifact_dir: &Path) -> Result<LoadedWeights, String> {
    load_weights_bereich(artifact_dir, None)
}

/// **Welche Ebenen ein Rechner haelt** (Teilablage, Stufe 4 des
/// Dispatchers, P10, 2026-10-22): `[von, bis)` von `ebenen`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ladebereich {
    pub von: usize,
    pub bis: usize,
    pub ebenen: usize,
}

impl Ladebereich {
    /// Braucht dieser Bereich den Tensor mit diesem Manifest-Schluessel?
    /// Die Ebenen im Bereich; die Einbettung am ersten Bereich; Kopf und
    /// Schlussnorm am letzten.
    fn braucht(&self, schluessel: &str) -> bool {
        let ebene = schluessel
            .strip_prefix("model_layers_")
            .and_then(|r| r.split('_').next())
            .and_then(|z| z.parse::<usize>().ok());
        match ebene {
            Some(i) => self.von <= i && i < self.bis,
            None if schluessel.starts_with("model_embed_tokens") => self.von == 0,
            None => self.bis == self.ebenen,
        }
    }
}

/// Ein Platzhalter fuer einen Tensor ausserhalb des Bereichs, dessen Datei
/// fehlt: Form und Name wie im Manifest, Daten [`crate::model::Gewichtsdaten::Fehlt`].
fn platzhalter(name: String, entry: WeightManifestEntry) -> Geladen {
    let zeilen = entry.shape.first().copied().unwrap_or(0);
    if entry.dtype == "int16" && name != "lm_head" {
        let n: usize = entry.shape.iter().product();
        return Geladen::Vorspann(name, BiasTensor { data: vec![0; n], shifts: vec![0; n] });
    }
    if name == "lm_head" && entry.dtype == "int16" {
        return Geladen::Kopf(LmHead {
            data: Kopfdaten::Speicher(Vec::new()),
            shape: entry.shape,
            shifts: vec![0; zeilen],
            drehung: None,
            karte: Default::default(),
            karte_aus: Default::default(),
        });
    }
    let tensor = QTensor {
        data: std::sync::Arc::new(crate::model::Gewichtsdaten::Fehlt),
        shape: entry.shape,
        shifts: vec![0; zeilen],
        drehung: None,
        karte: Default::default(),
    };
    Geladen::Gewicht(name, LoadedWeight { tensor, original_name: entry.original_name, scale: entry.scale })
}

/// **Wie [`load_weights`], fuer einen Bereich** (Teilablage, P10): Ein
/// Tensor ausserhalb des Bereichs, dessen Datei nicht hier liegt, bekommt
/// einen Platzhalter; einer im Bereich muss da sein, sonst ist das
/// Artefakt fuer diesen Bereich unvollstaendig. Ohne Bereich wie bisher.
///
/// 📌 **Fund 589 (2026-10-22, gefunden im Netzlauf): Die Teilablage startete
/// keinen Shard.** Die Kette teilte einem Knoten, der nur einen Bereich
/// haelt, nur Ebenen darin zu, aber der Lader verlangte jede Datei des
/// Manifests, und der Shard brach beim Laden ab.
pub fn load_weights_bereich(artifact_dir: &Path, bereich: Option<Ladebereich>) -> Result<LoadedWeights, String> {
    let manifest_path = artifact_dir.join("weights_manifest.json");
    let content = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Fehler beim Lesen von weights_manifest.json: {}", e))?;
    let entries: HashMap<String, WeightManifestEntry> = serde_json::from_str(&content)
        .map_err(|e| format!("Ungueltiges weights_manifest.json: {}", e))?;

    // ⚑ **In Manifestreihenfolge, nicht in Streuordnung.** Eine
    // `HashMap` gibt ihre Eintraege in einer Reihenfolge heraus, die
    // vom Streuwert abhaengt; eine sortierte Liste macht aus dem
    // Laden eine Funktion, deren Fehlermeldung nicht vom Zufall
    // abhaengt.
    let mut liste: Vec<(String, WeightManifestEntry)> = entries.into_iter().collect();
    liste.sort_by(|a, b| a.0.cmp(&b.0));
    let (liste, fehlend): (Vec<_>, Vec<_>) = liste.into_iter().partition(|(name, entry)| match bereich {
        Some(b) => b.braucht(name) || artifact_dir.join(&entry.file).exists(),
        None => true,
    });

    // ⚑ **Die Pruefsumme kostet beim 35B 17,2 s von 23,8 s Wanduhr**, und
    //   sie prueft jedes Mal dasselbe. Liegt eine gueltige Marke, entfaellt
    //   sie; siehe `pruefstand` fuer das, was die Marke faengt und was
    //   nicht. ⚠️ Faellt die Marke, wird voll geprueft und neu gesetzt.
    let manifest_hash = sha256_hex(content.as_bytes());
    let pruefen = !crate::pruefstand::marke_gilt(artifact_dir, &manifest_hash);

    let mut weights = HashMap::with_capacity(liste.len());
    let mut lm_head: Option<LmHead> = None;
    let mut biases: HashMap<String, BiasTensor> = HashMap::new();
    let platzhalter = fehlend.into_iter().map(|(n, e)| platzhalter(n, e));
    for geladen in alle_eintraege_laden(artifact_dir, liste, pruefen)?.into_iter().chain(platzhalter) {
        match geladen {
            Geladen::Gewicht(name, w) => {
                weights.insert(name, w);
            }
            Geladen::Kopf(k) => lm_head = Some(k),
            Geladen::Vorspann(name, b) => {
                biases.insert(name, b);
            }
        }
    }

    // ⛔️ **Erst hier, und nur wenn wirklich geprueft wurde.** Eine Marke
    //    vor dem Ende saehe eine abgebrochene Ladung als bestanden an.
    if pruefen {
        crate::pruefstand::marke_setzen(artifact_dir, &manifest_hash);
    }

    Ok(LoadedWeights { weights, lm_head, biases })
}

/// Laedt alle Lookup-Tabellen aus `luts.json` und den darin referenzierten
/// `.lut.bin`-Dateien (raw int16, little-endian, Format `struct.pack("<Nh", ...)`
/// aus `calibrate/src/export.py`).
///
/// Validiert pro Tabelle dtype, Laenge und den SHA-256-Hash gegen das
/// Manifest. Fehlerhafte Artefakte werden komplett abgelehnt, analog zu
/// `load_weights`.
pub fn load_luts(artifact_dir: &Path) -> Result<LoadedLuts, String> {
    let manifest_path = artifact_dir.join("luts.json");
    let content = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Fehler beim Lesen von luts.json: {}", e))?;
    let entries: HashMap<String, LutManifestEntry> = serde_json::from_str(&content)
        .map_err(|e| format!("Ungueltiges luts.json: {}", e))?;

    let mut tables = HashMap::with_capacity(entries.len());
    let mut tables32: HashMap<String, Vec<i32>> = HashMap::new();
    for (name, entry) in entries {
        // ⚑ **Seit θ_v 0.21.0 gibt es zwei Breiten.** Welche eine
        // Tabelle hat, steht in der Spezifikation und von dort im
        // Manifest; hier wird sie gelesen und nicht angenommen.
        let breite_bytes = match entry.dtype.as_str() {
            "int16" => 2usize,
            "int32" => 4usize,
            other => {
                return Err(format!(
                    "{}: nicht unterstuetzter dtype '{}' (erwartet 'int16' \
                     oder 'int32')",
                    name, other
                ))
            }
        };

        let bytes = std::fs::read(artifact_dir.join(&entry.file))
            .map_err(|e| format!("Fehler beim Lesen von {}: {}", entry.file, e))?;

        let expected_bytes = entry.length * breite_bytes;
        if bytes.len() != expected_bytes {
            return Err(format!(
                "{}: {} Bytes in '{}', aber length {} erwartet {} Bytes",
                name, bytes.len(), entry.file, entry.length, expected_bytes
            ));
        }

        // ⚑ **Die Tabellen werden IMMER geprueft**, auch mit gueltiger
        //   Marke: Sie sind wenige Megabyte und sie SIND der
        //   Zahlenvertrag. Eine verschobene Zeile in `silu` aendert
        //   jede Antwort, und das faengt keine Dateilage.
        let digest = sha256_hex(&bytes);
        if digest != entry.hash {
            return Err(format!(
                "{}: SHA-256 {} stimmt nicht mit Manifest-Hash {} ueberein",
                name, digest, entry.hash
            ));
        }

        if bytes.len() % breite_bytes != 0 {
            return Err(format!(
                "{}: LUT-Datei hat {} Bytes, kein Vielfaches von {} und damit \
                 keine {}-Folge",
                name,
                bytes.len(),
                breite_bytes,
                entry.dtype
            ));
        }
        #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
        if breite_bytes == 2 {
            let values: Vec<i16> = bytes
                .chunks_exact(2)
                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                .collect();
            tables.insert(name, values);
        } else {
            let values: Vec<i32> = bytes
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            tables32.insert(name, values);
        }
    }

    Ok(LoadedLuts { tables, tables32 })
}

/// Laedt alle Aktivierungsskalen aus `scales.json` (Format: calibrate/src/scales.py).
///
/// Jeder Eintrag traegt einen Zweierpotenz-Shift sowie den daraus abgeleiteten
/// Faktor `scale = 2^shift`. Die Skalenwahl selbst ist Aufgabe der Kalibrierung
/// (`calibrate/`); der Loader validiert nur Wertebereich und die Konsistenz
/// zwischen `shift` und `scale` und lehnt widerspruechliche Artefakte ab.
pub fn load_scales(artifact_dir: &Path) -> Result<LoadedScales, String> {
    let path = artifact_dir.join("scales.json");
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Fehler beim Lesen von scales.json: {}", e))?;
    let entries: HashMap<String, ScaleEntry> = serde_json::from_str(&content)
        .map_err(|e| format!("Ungueltiges scales.json: {}", e))?;

    for (name, entry) in &entries {
        if entry.shift < 0 || entry.shift > u8::MAX as i64 {
            return Err(format!(
                "{}: shift {} liegt ausserhalb von 0..=255",
                name, entry.shift
            ));
        }

        // shift ist frac_bits (Laufzeit-Konvention: real ≈ quantized >> shift,
        // siehe calibrate/src/scales.py); scale ist die zugehoerige
        // Dequantisierungs-Konstante 2^-shift, nicht 2^shift.
        let expected_scale = 2f64.powi(-(entry.shift as i32));
        if (entry.scale - expected_scale).abs() > expected_scale * 1e-9 {
            return Err(format!(
                "{}: scale {} ist keine Zweierpotenz zu shift {} (erwartet {})",
                name, entry.scale, entry.shift, expected_scale
            ));
        }
    }

    Ok(LoadedScales { scales: entries })
}

/// SHA-256-Hash eines Byte-Slices als kleingeschriebener Hex-String.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// Laedt ein komplettes Modell aus dem Artefakt-Verzeichnis: theta_v-Manifest,
/// Modell-Dimensionen, Gewichte, Aktivierungsskalen und Lookup-Tabellen.
/// Prüft die Formen der vier Attention-Projektionen gegen die
/// Modell-Dimensionen.
///
/// **Warum das eine eigene Prüfung ist (Fund 59, 2026-08-25):** Bis heute
/// stand in `load_model_dims` die Bedingung
/// `hidden_size == num_heads * head_dim`. Sie galt für die beiden bis
/// dahin gebauten Modelle und ist trotzdem falsch: Die Architektur
/// entkoppelt beide Größen, Qwen3-4B hat 2560 gegen 32·128 = 4096.
///
/// Die Gleichung schützte aber etwas Echtes, nämlich vertippte
/// Konfigurationen. Diese Funktion übernimmt diesen Schutz und macht ihn
/// schärfer: Sie prüft nicht eine Beziehung zwischen zwei Zahlen,
/// sondern die vier Formen, mit denen der Forward-Pass rechnet.
///
/// ```text
///     q_proj : [num_heads    · head_dim, hidden_size]
///     k_proj : [num_kv_heads · head_dim, hidden_size]
///     v_proj : [num_kv_heads · head_dim, hidden_size]
///     o_proj : [hidden_size,             num_heads · head_dim]
/// ```
fn pruefe_projektionsformen(
    p: &str,
    dims: &ModelDims,
    q: &QTensor,
    k: &QTensor,
    v: &QTensor,
    o: &QTensor,
) -> Result<(), String> {
    let kopfbreite = dims.num_heads * dims.head_dim;
    // ⛔️ **`q_proj` liefert die DOPPELTE Kopfbreite, wenn die
    // Achtsamkeit ein Ausgangstor hat** (Qwen3.6): Abfrage und Tor in
    // einer Matrix, hintereinander je Kopf.
    //
    // 📌 **Gefunden am 2026-09-21, und zwar von dieser Pruefung selbst**
    // („shape [8192, 2048], erwartet [4096, 2048]"). Beim Abhaken der
    // Tensorliste war sie nicht aufgefallen: 120 `self_attn`-Dateien,
    // zehn Ebenen mal sechs mal zwei, alles stimmig. **Eine
    // vollstaendige Liste ist nicht dasselbe wie eine richtige**, denn
    // die Formen hatte niemand gegen die Konfiguration gehalten.
    let q_len = kopfbreite * if dims.hat_ausgangstor() { 2 } else { 1 };
    let kv_len = dims.num_kv_heads * dims.head_dim;

    let pruefe = |name: &str, t: &QTensor, zeilen: usize, spalten: usize| -> Result<(), String> {
        if t.shape.len() != 2 {
            return Err(format!(
                "{}.self_attn.{}.weight: shape {:?} ist nicht zweidimensional",
                p, name, t.shape
            ));
        }
        if t.shape[0] != zeilen || t.shape[1] != spalten {
            return Err(format!(
                "{}.self_attn.{}.weight: shape {:?}, erwartet [{}, {}] \
                 (num_heads {}, num_kv_heads {}, head_dim {}, hidden_size {})",
                p, name, t.shape, zeilen, spalten,
                dims.num_heads, dims.num_kv_heads, dims.head_dim, dims.hidden_size
            ));
        }
        Ok(())
    };

    pruefe("q_proj", q, q_len, dims.hidden_size)?;
    pruefe("k_proj", k, kv_len, dims.hidden_size)?;
    pruefe("v_proj", v, kv_len, dims.hidden_size)?;
    pruefe("o_proj", o, dims.hidden_size, kopfbreite)?;
    Ok(())
}

/// Namensschema der MoE-Tensoren im Artefakt.
///
/// ✅ **Gegen die echte `model.safetensors.index.json` von
/// `Qwen/Qwen3-30B-A3B` geprueft** (Revision `ad44e777`, lokal unter
/// `MODELS/llm/Qwen3-30B-A3B/`, 2026-08-25). Die Datei fuehrt je Layer
/// `mlp.gate.weight` und 384 Experten-Tensoren, also 128 Experten mal
/// gate/up/down, nummeriert von 0 bis 127.
///
/// Die Konstanten stehen hier zusammen, damit eine Berichtigung eine
/// Zeile ist und nicht eine Suche. `model_configs.py` folgt derselben
/// Regel: Was nicht gegen die echte Datei geprueft ist, wird nicht
/// exportiert.
///
/// **Nebenbefund aus derselben Datei:** Das Modell hat **18 867
/// Tensoren**. Der Export schreibt je Tensor eine Datei plus eine
/// Shift-Datei, das Artefaktverzeichnis traegt also rund **37 700
/// Dateien** statt der 593 bei 0,5B. Fuer die stroemende Ladung ist das
/// die guenstige Form (nur lesen, was feuert); fuer Werkzeuge, die das
/// Verzeichnis auflisten, ist es eine Groessenordnung mehr.
const ROUTER_SUFFIX: &str = "mlp.gate.weight";
/// Wie [`ROUTER_SUFFIX`], aber ohne `.weight`, denn Aktivierungsskalen
/// tragen den Modulnamen und nicht den Tensornamen.
const ROUTER_SUFFIX_OHNE_WEIGHT: &str = "mlp.gate";

/// Praefix eines Experten-Tensors, also alles vor der Expertennummer.
fn p_experte(layer_praefix: &str) -> String {
    format!("{}.mlp.experts.", layer_praefix)
}

/// **Laedt ein Artefakt fuer den Netzbetrieb**: wie [`load_model`], aber ein
/// privates lokales Modell (`betrieb = "lokal"`) wird abgelehnt, **bevor**
/// ein Gewicht gelesen wird.
///
/// ⚑ Jeder Weg, auf dem ein Knoten fuer andere rechnet (`myl-pod`, seine Werke,
/// `myl-shard`), laedt hierueber. Lokale Wege (Klient, Konsole, Werkzeuge)
/// nehmen weiter [`load_model`].
pub fn load_model_fuer_netz(artifact_dir: &Path) -> Result<IntegerModel, String> {
    load_model_fuer_netz_mit(artifact_dir, &crate::netzfreigabe::netzliste())
}

/// **Wie [`load_model_fuer_netz`], gegen eine gegebene Netzliste.**
///
/// ⛔️ **Seit dem 2026-10-21 entscheidet die Netzliste** (Fund 585): Geladen
/// wird nur, was mit seinem Abdruck auf ihr steht. `betrieb` wird weiter
/// geprueft, aber es ist nicht mehr die Zusage; die Konfiguration, in der es
/// steht, deckte kein Hash. Siehe [`crate::netzfreigabe`].
pub fn load_model_fuer_netz_mit(
    artifact_dir: &Path,
    liste: &[crate::netzfreigabe::Netzfreigabe],
) -> Result<IntegerModel, String> {
    load_model_dims(artifact_dir)?.fuer_netz_zugelassen()?;
    crate::netzfreigabe::pruefen(artifact_dir, liste)?;
    load_model(artifact_dir)
}

pub fn load_model(artifact_dir: &Path) -> Result<IntegerModel, String> {
    load_model_bereich(artifact_dir, None)
}

/// **Wie [`load_model_fuer_netz`], fuer einen Ebenenbereich** (Teilablage,
/// P10): siehe [`load_weights_bereich`]. `von`/`bis` werden gegen die
/// Ebenenzahl des Modells gehalten.
pub fn load_model_fuer_netz_bereich(artifact_dir: &Path, von: usize, bis: usize) -> Result<IntegerModel, String> {
    let dims = load_model_dims(artifact_dir)?;
    dims.fuer_netz_zugelassen()?;
    crate::netzfreigabe::pruefen(artifact_dir, &crate::netzfreigabe::netzliste())?;
    if von >= bis || bis > dims.num_layers {
        return Err(format!("Bereich {von} bis {bis} passt nicht zu {} Ebenen", dims.num_layers));
    }
    load_model_bereich(artifact_dir, Some(Ladebereich { von, bis, ebenen: dims.num_layers }))
}

/// Laedt ein Modell, wahlweise nur fuer einen Bereich (siehe
/// [`load_weights_bereich`]).
pub fn load_model_bereich(artifact_dir: &Path, bereich: Option<Ladebereich>) -> Result<IntegerModel, String> {
    let theta_v = ThetaV::load_from_dir(artifact_dir)?;
    theta_v.verify_version_against_spec()?;

    let dims = load_model_dims(artifact_dir)?;
    // ⛔️ **Vor dem Laden der Gewichte und nicht danach.** Ein Artefakt,
    // das dieser Bau nicht rechnen kann, soll nicht erst 9 GB einlesen.
    dims.pruefe_merkmale()?;
    let weights = load_weights_bereich(artifact_dir, bereich)?;
    let scales = load_scales(artifact_dir)?;
    let luts = load_luts(artifact_dir)?;

    let weights_manifest_hash = sha256_hex(
        &std::fs::read(artifact_dir.join("weights_manifest.json"))
            .map_err(|e| format!("Fehler beim Lesen von weights_manifest.json: {}", e))?,
    );
    let scales_file_hash = sha256_hex(
        &std::fs::read(artifact_dir.join("scales.json"))
            .map_err(|e| format!("Fehler beim Lesen von scales.json: {}", e))?,
    );
    let luts_file_hash = sha256_hex(
        &std::fs::read(artifact_dir.join("luts.json"))
            .map_err(|e| format!("Fehler beim Lesen von luts.json: {}", e))?,
    );
    theta_v.verify(&weights_manifest_hash, &scales_file_hash, &luts_file_hash)?;

    build_model(theta_v, dims, weights, scales, luts)
}

/// Sucht einen Pflicht-Tensor ueber seinen HF-Originalnamen; fehlt er, wird
/// das Artefakt als unvollstaendig abgelehnt statt eine Luecke stillschweigend
/// mit Platzhalterdaten zu fuellen.
/// **Traegt die Skala jeder gedrehten Eingabe ein**, aus `scales.json`
/// unter `<name ohne .weight>.drehung` (beim Kopf `lm_head.drehung`).
///
/// ⚑ **Vor dem Bau der Ebenen**, denn die ziehen Kopien der Tensoren; und
/// **ohne Skala kein Laden**: Eine gedrehte Eingabe auf der falschen Skala
/// saettigte still oder verloere ihre Aufloesung.
fn drehungen_skalieren(weights: &mut LoadedWeights, scales: &LoadedScales) -> Result<(), String> {
    for lw in weights.weights.values_mut() {
        if let Some(d) = &lw.tensor.drehung {
            let stamm = lw.original_name.strip_suffix(".weight").unwrap_or(&lw.original_name);
            let frac = require_scale(scales, &format!("{stamm}.drehung"))?;
            lw.tensor.drehung = Some(std::sync::Arc::new(crate::model::Drehung { vorzeichen: d.vorzeichen.clone(), frac }));
        }
    }
    if let Some(kopf) = &mut weights.lm_head {
        if let Some(d) = &kopf.drehung {
            let frac = require_scale(scales, "lm_head.drehung")?;
            kopf.drehung = Some(std::sync::Arc::new(crate::model::Drehung { vorzeichen: d.vorzeichen.clone(), frac }));
        }
    }
    Ok(())
}

fn require_tensor<'a>(weights: &'a LoadedWeights, name: &str) -> Result<&'a QTensor, String> {
    weights
        .get(name)
        .ok_or_else(|| format!("Fehlendes Gewicht im Artefakt: {}", name))
}

/// Eine Tabelle in `int32`.
///
/// ⚑ **Eigene Funktion statt eines Merkmals an `require_lut`**, weil
/// die Breite keine Kleinigkeit ist: Wer `softplus_rest` als int16
/// laese, bekaeme doppelt so viele halbe Werte, und das saehe wie eine
/// Tabelle aus.
fn require_lut32(luts: &LoadedLuts, name: &str) -> Result<Vec<i32>, String> {
    if let Some(t) = luts.get32(name) {
        return Ok(t.clone());
    }
    Err(match luts.breite(name) {
        Some(b) => format!(
            "Tabelle '{name}' liegt als {b} vor, gebraucht wird int32. \
             Das Artefakt passt nicht zu dieser theta_v-Fassung."
        ),
        None => format!("Fehlende Tabelle im Artefakt: {name}"),
    })
}

fn require_lut(luts: &LoadedLuts, name: &str) -> Result<Vec<i16>, String> {
    luts.get(name)
        .cloned()
        .ok_or_else(|| format!("Fehlende Lookup-Tabelle im Artefakt: {}", name))
}

/// Liest die Modellbau-Konstanten aus der eingebetteten theta_v/spec.json
/// (Single Source of Truth des numerischen Vertrags, theta_v 0.5.0).
/// Die Bruchbits der Zustandsschicht-Tabellen, aus der eingebetteten
/// Spezifikation.
///
/// ⚑ **Eine eigene Funktion neben [`spec_model_params`]**, damit jede
/// Angabe an genau einem Ort gelesen wird: Die Masse kommen aus
/// `model_config.json`, die Tabellen aus dem Artefakt, die Bruchbits
/// von hier.
pub struct Zustandsparameter {
    pub sigmoid_versatz: i16,
    pub sigmoid_ein_frac: u8,
    pub sigmoid_aus_frac: u8,
    pub softplus_ein_frac: u8,
    pub softplus_aus_frac: u8,
    pub zerfall_raster_frac: u8,
    pub zerfall_aus_frac: u8,
}

fn spec_zustandsparameter() -> Result<Zustandsparameter, String> {
    let parsed: serde_json::Value = serde_json::from_str(SPEC_JSON)
        .map_err(|e| format!("Eingebettetes theta_v/spec.json ist ungueltig: {e}"))?;
    let num = |path: &str, node: &serde_json::Value| -> Result<u8, String> {
        node.as_u64()
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| format!("theta_v/spec.json: {} fehlt oder ist kein u8", path))
    };
    let nl = &parsed["theta_v"]["nonlinear"];
    let sig_min = nl["sigmoid"]["input_range"][0].as_i64().ok_or_else(|| {
        "theta_v/spec.json: nonlinear.sigmoid.input_range[0] fehlt".to_string()
    })?;
    Ok(Zustandsparameter {
        sigmoid_versatz: (-sig_min) as i16,
        sigmoid_ein_frac: num("nonlinear.sigmoid.input_frac_bits",
                              &nl["sigmoid"]["input_frac_bits"])?,
        sigmoid_aus_frac: num("nonlinear.sigmoid.output_frac_bits",
                              &nl["sigmoid"]["output_frac_bits"])?,
        softplus_ein_frac: num("nonlinear.softplus_rest.input_frac_bits",
                               &nl["softplus_rest"]["input_frac_bits"])?,
        softplus_aus_frac: num("nonlinear.softplus_rest.output_frac_bits",
                               &nl["softplus_rest"]["output_frac_bits"])?,
        zerfall_raster_frac: num("nonlinear.zerfall_exp.input_frac_bits",
                                 &nl["zerfall_exp"]["input_frac_bits"])?,
        zerfall_aus_frac: num("nonlinear.zerfall_exp.output_frac_bits",
                              &nl["zerfall_exp"]["output_frac_bits"])?,
    })
}

pub(crate) fn spec_model_params() -> Result<ModelConfig, String> {
    let parsed: serde_json::Value = serde_json::from_str(SPEC_JSON)
        .map_err(|e| format!("Eingebettetes theta_v/spec.json ist ungueltig: {}", e))?;
    let tv = &parsed["theta_v"];
    let num = |path: &str, node: &serde_json::Value| -> Result<u8, String> {
        node.as_u64()
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| format!("theta_v/spec.json: {} fehlt oder ist kein u8", path))
    };
    let formats = &tv["numeric"]["formats"];
    let nonlinear = &tv["nonlinear"];
    let silu_range_min = nonlinear["silu"]["input_range"][0]
        .as_i64()
        .ok_or_else(|| "theta_v/spec.json: nonlinear.silu.input_range[0] fehlt".to_string())?;

    Ok(ModelConfig {
        kv_cache_frac_bits: num("numeric.formats.kv_cache.frac_bits", &formats["kv_cache"]["frac_bits"])?,
        score_frac_bits: num("nonlinear.softmax.exp_lut_frac_bits", &nonlinear["softmax"]["exp_lut_frac_bits"])?,
        exp_input_frac: num("nonlinear.softmax.exp_input_frac_bits", &nonlinear["softmax"]["exp_input_frac_bits"])?,
        prob_frac_bits: num("nonlinear.softmax.prob_frac_bits", &nonlinear["softmax"]["prob_frac_bits"])?,
        rope_frac_bits: num("nonlinear.rope.frac_bits", &nonlinear["rope"]["frac_bits"])?,
        silu_in_frac: num("nonlinear.silu.input_frac_bits", &nonlinear["silu"]["input_frac_bits"])?,
        silu_lut_offset: (-silu_range_min) as i16,
        silu_out_frac: num("nonlinear.silu.output_frac_bits", &nonlinear["silu"]["output_frac_bits"])?,
        rsqrt_input_shift: num("nonlinear.rsqrt.input_shift", &nonlinear["rsqrt"]["input_shift"])?,
        rsqrt_output_frac: num("nonlinear.rsqrt.output_frac_bits", &nonlinear["rsqrt"]["output_frac_bits"])?,
        logit_frac_bits: 6, // nur fuer Sampling/Argmax (skaleninvariant)
    })
}

/// Fordert eine kalibrierte Per-Layer-Aktivierungsskala an; fehlt sie,
/// scheitert der Modellbau laut (v0.12.20: der Forward-Pass verbraucht
/// saemtliche Skalen, ein unvollstaendiges scales.json ist kein gueltiges
/// Artefakt).
fn require_scale(scales: &LoadedScales, name: &str) -> Result<u8, String> {
    scales.shift(name).ok_or_else(|| {
        format!("Fehlende kalibrierte Aktivierungsskala in scales.json: {}", name)
    })
}

/// Wie `require_scale`, aber fuer ein Residualstrom-Segment mit
/// Per-Kanal-Shifts (Fund 20). `n` ist `hidden_size`.
fn require_scale_pc(scales: &LoadedScales, name: &str, n: usize) -> Result<Vec<u8>, String> {
    let shifts = scales.shifts_per_channel(name, n).ok_or_else(|| {
        format!("Fehlende kalibrierte Aktivierungsskala in scales.json: {}", name)
    })??;
    // ⚑ **Ein Versuchsschalter, kein Verhalten.** Er nimmt jedem Kanal
    //   so viele Bit Aufloesung, wie hier stehen, und verschafft ihm
    //   damit Luft nach oben. Gedacht ist er fuer die Frage, ob eine
    //   Saettigung im Residualstrom den Unterschied macht; ohne ihn
    //   aendert sich nichts.
    if let Some(n_bits) = std::env::var("MYL_RESIDUALLUFT").ok().and_then(|v| v.parse::<u8>().ok())
    {
        return Ok(shifts.iter().map(|&s| s.saturating_sub(n_bits)).collect());
    }
    Ok(shifts)
}

// ============================================================================
// Die Bauart mit vier Stroemen (Qwen3.8-Flash-Next, seit 2026-10-19)
// ============================================================================

/// **Ein Torblock** unter `stamm` (`…attn_hyper_connection`,
/// `…mlp_hyper_connection` oder `model.hyper_connection_mixer`).
fn lade_torblock(
    weights: &LoadedWeights,
    scales: &LoadedScales,
    stamm: &str,
    breite: usize,
    rang: usize,
    stroeme: usize,
    mit_einspeisung: bool,
) -> Result<crate::model::vierstrom::Torblock, String> {
    let hole = |n: &str, form: &[usize]| -> Result<QTensor, String> {
        let name = format!("{stamm}.{n}.weight");
        let t = require_tensor(weights, &name)?.clone();
        if t.shape != form {
            return Err(format!("{name}: Form {:?} statt {:?}", t.shape, form));
        }
        Ok(t)
    };
    Ok(crate::model::vierstrom::Torblock {
        norm: hole("hc_norm", &[breite])?,
        ab: hole("input_mix_weight_down", &[rang, breite])?,
        auf: hole("input_mix_weight_up", &[breite, rang])?,
        einspeisung: if mit_einspeisung { Some(hole("block_inject_weight", &[stroeme, breite])?) } else { None },
        ein_fracs: require_scale_pc(scales, &format!("{stamm}.input"), breite)?,
        norm_frac: require_scale(scales, &format!("{stamm}.hc_norm"))?,
        ab_frac: require_scale(scales, &format!("{stamm}.input_mix_weight_down"))?,
        auf_ein_frac: require_scale(scales, &format!("{stamm}.input_mix_weight_up.input"))?,
        auf_frac: require_scale(scales, &format!("{stamm}.input_mix_weight_up"))?,
        einspeisung_frac: if mit_einspeisung { require_scale(scales, &format!("{stamm}.block_inject_weight"))? } else { 0 },
        aus_frac: require_scale(scales, stamm)?,
    })
}

/// **Die N-Gramm-Einbettung** der Ebene `p`, die `index`-te des Modells.
fn lade_ngramm(
    dims: &ModelDims,
    weights: &LoadedWeights,
    scales: &LoadedScales,
    p: &str,
    index: usize,
) -> Result<crate::model::vierstrom::Ngrammeinbettung, String> {
    use integer_llm_kernels::vierstrom::{kehrwert_vierte_wurzel_q16, Ngrammmasse};
    let h = dims.hidden_size;
    let breite = dims.hc_count * h;
    let masse = Ngrammmasse::bemessen(
        dims.vocab_size as u64,
        dims.ngram_size,
        dims.heads_per_ngram,
        dims.ngram_vocab_size_base,
        dims.ngram_seed,
        index as u64,
        dims.make_ngram_vocab_size_divisible_by,
    );
    // ⛔️ **Gegenprobe gegen die Puffer der Quelle.** Eine abweichende Saat
    //   oder Primzahlzaehlung traefe sonst still andere Zeilen.
    if let Some(puffer) = dims.ple_puffer.get(index) {
        if puffer.multiplikatoren != masse.multiplikatoren || puffer.groessen != masse.groessen || puffer.versaetze != masse.versaetze {
            return Err(format!(
                "{p}.ple: die gerechneten N-Gramm-Masse weichen von den Puffern der Quelle ab \
                 (gerechnet {:?}/{:?}, Quelle {:?}/{:?})",
                masse.multiplikatoren, masse.groessen, puffer.multiplikatoren, puffer.groessen
            ));
        }
    } else {
        return Err(format!("{p}.ple: model_config.json traegt keine Puffer fuer Einbettung {index}"));
    }
    let koepfe = masse.koepfe();
    let e_breite = dims.ple_embed_dim;
    if koepfe == 0 || !e_breite.is_multiple_of(koepfe) {
        return Err(format!("{p}.ple: Breite {e_breite} laesst sich nicht auf {koepfe} Koepfe teilen"));
    }
    let tabelle = require_tensor(weights, &format!("{p}.ple.ple_embedding.ngram_embedding.weight"))?.clone();
    if tabelle.shape != [masse.zeilen as usize, e_breite / koepfe] {
        return Err(format!("{p}.ple: Tabelle {:?} statt [{}, {}]", tabelle.shape, masse.zeilen, e_breite / koepfe));
    }
    let hole = |n: &str, form: &[usize]| -> Result<QTensor, String> {
        let name = format!("{p}.ple.{n}.weight");
        let t = require_tensor(weights, &name)?.clone();
        if t.shape != form {
            return Err(format!("{name}: Form {:?} statt {:?}", t.shape, form));
        }
        Ok(t)
    };
    let skala = |n: &str| require_scale(scales, &format!("{p}.ple.{n}"));
    Ok(crate::model::vierstrom::Ngrammeinbettung {
        kopfbreite: e_breite / koepfe,
        masse,
        eos: dims.eos_token_id,
        tabelle,
        schluessel: hole("key_proj", &[breite, e_breite])?,
        wert: hole("value_proj", &[h, e_breite])?,
        norm_schluessel: hole("norm_key", &[breite])?,
        norm_abfrage: hole("norm_query", &[breite])?,
        norm_faltung: hole("norm_conv", &[breite])?,
        faltung: hole("conv1d", &[breite, dims.ple_conv_kernel_size])?,
        kern: dims.ple_conv_kernel_size,
        // Die Vorlage faltet mit dem Abstand `ngram_size`.
        abstand: dims.ngram_size,
        c_q16: kehrwert_vierte_wurzel_q16(h as u64),
        ein_fracs: require_scale_pc(scales, &format!("{p}.ple.input"), breite)?,
        e_frac: skala("ple_embedding")?,
        schluessel_frac: skala("key_proj")?,
        schluessel_norm_frac: skala("norm_key")?,
        wert_frac: skala("value_proj")?,
        abfrage_norm_frac: skala("norm_query")?,
        faltung_norm_frac: skala("norm_conv")?,
        faltung_frac: skala("conv1d")?,
    })
}

/// **Die Blockauswahl** einer Aufmerksamkeitsebene.
fn lade_blockauswahl(
    dims: &ModelDims,
    weights: &LoadedWeights,
    scales: &LoadedScales,
    p: &str,
) -> Result<crate::model::vierstrom::Blockauswahl, String> {
    let (n, d) = (dims.indexer_n_heads, dims.indexer_head_dim);
    if dims.indexer_kv_heads != 1 || dims.indexer_compress_ratio == 0 || !dims.indexer_budget.is_multiple_of(dims.indexer_compress_ratio) {
        return Err(format!(
            "{p}: Blockauswahl mit {} Schluesselkoepfen, Budget {} und Verdichtung {} wird nicht gerechnet",
            dims.indexer_kv_heads, dims.indexer_budget, dims.indexer_compress_ratio
        ));
    }
    let stamm = format!("{p}.self_attn.indexer");
    let qk = require_tensor(weights, &format!("{stamm}.index_qk_proj.weight"))?.clone();
    if qk.shape != [(n + 1) * d, dims.hidden_size] {
        return Err(format!("{stamm}.index_qk_proj: Form {:?} statt [{}, {}]", qk.shape, (n + 1) * d, dims.hidden_size));
    }
    Ok(crate::model::vierstrom::Blockauswahl {
        qk,
        q_norm: require_tensor(weights, &format!("{stamm}.q_layernorm.weight"))?.clone(),
        k_norm: require_tensor(weights, &format!("{stamm}.k_layernorm.weight"))?.clone(),
        koepfe: n,
        kopf_dim: d,
        bloecke: dims.indexer_budget / dims.indexer_compress_ratio,
        verdichtung: dims.indexer_compress_ratio,
        q_frac: require_scale(scales, &format!("{stamm}.index_qk_proj.q"))?,
        k_frac: require_scale(scales, &format!("{stamm}.index_qk_proj.k"))?,
        q_norm_frac: require_scale(scales, &format!("{stamm}.q_layernorm"))?,
        k_norm_frac: require_scale(scales, &format!("{stamm}.k_layernorm"))?,
    })
}

/// Baut ein vollstaendiges [`IntegerModel`] aus bereits geladenen Artefakten.
///
/// Erwartet HF-Tensornamen, wie sie `calibrate/src/quantize.py` erzeugt (z. B.
/// `model.layers.0.self_attn.q_proj.weight`). Bei `tie_word_embeddings = true`
/// wird kein eigenstaendiges `lm_head.weight` gesucht, sondern die
/// Embedding-Tabelle wiederverwendet - Qwen2.5-0.5B exportiert in diesem Fall
/// kein separates LM-Head-Gewicht (siehe `MODELS/llm/Qwen2.5-0.5B/config.json`).
pub fn build_model(
    theta_v: ThetaV,
    dims: ModelDims,
    mut weights: LoadedWeights,
    scales: LoadedScales,
    luts: LoadedLuts,
) -> Result<IntegerModel, String> {
    let config = spec_model_params()?;
    drehungen_skalieren(&mut weights, &scales)?;

    // INT16-LM-Head (spec-Ausnahme 0.6.0), falls das Artefakt einen trägt.
    let lm_head_int16 = weights.lm_head.take();
    if let Some(lmh) = &lm_head_int16 {
        if lmh.shape.len() != 2 || lmh.shape[0] != dims.vocab_size || lmh.shape[1] != dims.hidden_size {
            return Err(format!(
                "LM-Head-shape {:?} passt nicht zu vocab_size {} / hidden_size {}",
                lmh.shape, dims.vocab_size, dims.hidden_size
            ));
        }
    }

    let embedding_table = require_tensor(&weights, "model.embed_tokens.weight")?.clone();

    let lm_head = if dims.tie_word_embeddings {
        embedding_table.clone()
    } else {
        require_tensor(&weights, "lm_head.weight")?.clone()
    };

    // ⚑ **Vier Stroeme**: Es gibt keine Schlussnorm; an ihrer Stelle steht
    //   ein Torblock, und der Kopf liest dessen gemischten Ausgang. Die drei
    //   Felder des Modells tragen dann dessen Gamma (nie gerechnet; ein
    //   versehentlicher Zugriff bricht an der Laenge ab) und Skalen.
    let vier = dims.hc_count > 0;
    let strombreite = dims.hc_count.max(1) * dims.hidden_size;
    if vier && (dims.hc_count & (dims.hc_count - 1)) != 0 {
        return Err(format!("hc_count {} ist keine Zweierpotenz; die Laufzeit teilt per Shift", dims.hc_count));
    }
    let schluss = if vier {
        Some(lade_torblock(&weights, &scales, "model.hyper_connection_mixer", strombreite, dims.hc_lowrank, dims.hc_count, false)?)
    } else {
        None
    };
    let (final_norm_gamma, final_norm_frac, final_residual_frac) = match &schluss {
        Some(tb) => (tb.norm.clone(), tb.aus_frac, tb.ein_fracs.clone()),
        None => (
            require_tensor(&weights, "model.norm.weight")?.clone(),
            require_scale(&scales, "model.norm")?,
            // Letztes Residualstrom-Segment (spec 0.5.1: Per-Segment-Skalen;
            // seit theta_v 0.11.0 / Fund 20 eine Skala je Kanal statt eine
            // fuer das ganze Segment).
            require_scale_pc(&scales, "model.norm.input", dims.hidden_size)?,
        ),
    };
    let mut vierstrom_ebenen = Vec::new();

    let mut layers = Vec::with_capacity(dims.num_layers);
    for layer_idx in 0..dims.num_layers {
        let p = format!("model.layers.{}", layer_idx);

        // Fund 59: Diese Pruefung traegt, was frueher die Gleichung
        // `hidden_size == num_heads * head_dim` trug. Sie prueft die
        // Formen, die der Forward-Pass tatsaechlich voraussetzt, statt
        // eine Beziehung, die nur zufaellig fuer zwei Modelle galt.
        // ⚑ **Je Ebenenart ihre eigene Formpruefung.**
        //
        // ⛔️ Bis zum 2026-09-21 lief hier `pruefe_projektionsformen`
        // fuer **jede** Ebene, und eine rekurrente hat kein `q_proj`.
        // Sie zu ueberspringen waere der halbe Weg gewesen: Dann haette
        // eine Zustandsebene **gar keine** Formpruefung mehr, und eine
        // falsche Tensorform faellt sonst erst als schlechte Zahl auf.
        if dims.ist_rekurrente_ebene(layer_idx) {
            pruefe_zustandsformen(&p, &dims, &weights)?;
        } else {
            pruefe_projektionsformen(
                &p,
                &dims,
                require_tensor(&weights, &format!("{}.self_attn.q_proj.weight", p))?,
                require_tensor(&weights, &format!("{}.self_attn.k_proj.weight", p))?,
                require_tensor(&weights, &format!("{}.self_attn.v_proj.weight", p))?,
                require_tensor(&weights, &format!("{}.self_attn.o_proj.weight", p))?,
            )?;
        }

        // Attention-Biases: nur bei `attention_bias: true` erwartet, dann
        // aber zwingend (lautes Scheitern statt stiller Abweichung vom
        // Referenzmodell). Bias-Laengen muessen zu den Projektions-Ausgaben
        // passen (q: num_heads*head_dim, k/v: num_kv_heads*head_dim).
        // ⚠️ Ebenso: eine Zustandsebene hat keine Achtsamkeits-Biases.
        let (q_bias, k_bias, v_bias) = if dims.attention_bias
            && !dims.ist_rekurrente_ebene(layer_idx)
        {
            // theta_v 0.13.0 (Fund 23): Biases liegen in int16. Der
            // Manifest-Key traegt Unterstriche statt Punkte.
            let hole_bias = |suffix: &str| -> Result<BiasTensor, String> {
                let key = format!("{}.self_attn.{}.bias", p, suffix).replace('.', "_");
                weights.biases.get(&key).cloned().ok_or_else(|| format!(
                    "Fehlender int16-Bias '{}' im Artefakt. Artefakte vor \
                     theta_v 0.13.0 tragen int8-Biases und muessen neu \
                     kalibriert werden (Fund 23: int8 saettigte still bei \
                     Betraegen ueber 127).", key
                ))
            };
            let qb = hole_bias("q_proj")?;
            let kb = hole_bias("k_proj")?;
            let vb = hole_bias("v_proj")?;
            let q_len = dims.num_heads * dims.head_dim;
            let kv_len = dims.num_kv_heads * dims.head_dim;
            if qb.data.len() != q_len {
                return Err(format!(
                    "Bias-Laenge fuer {}.self_attn.q_proj.bias ({}) passt nicht zu num_heads*head_dim ({})",
                    p, qb.data.len(), q_len
                ));
            }
            if kb.data.len() != kv_len || vb.data.len() != kv_len {
                return Err(format!(
                    "Bias-Laenge fuer {}.self_attn.k/v_proj.bias ({}/{}) passt nicht zu num_kv_heads*head_dim ({})",
                    p, kb.data.len(), vb.data.len(), kv_len
                ));
            }
            (Some(qb), Some(kb), Some(vb))
        } else {
            (None, None, None)
        };

        // QK-Norm (Qwen3): beide Gammas und beide Ausgangsskalen, oder
        // keines von vieren. Der Typ `QkNorm` laesst nichts Halbes zu.
        // ⚠️ **Nur fuer achtsame Ebenen.** Eine Zustandsebene normiert
        // `q` und `k` ebenfalls, aber ohne Gamma und auf Einheitslaenge
        // (L2 statt RMS); sie traegt deshalb kein `q_norm.weight`.
        let qk_norm = if dims.qk_norm && !dims.ist_rekurrente_ebene(layer_idx) {
            let q_gamma =
                require_tensor(&weights, &format!("{}.self_attn.q_norm.weight", p))?.clone();
            let k_gamma =
                require_tensor(&weights, &format!("{}.self_attn.k_norm.weight", p))?.clone();
            // Beide Gammas sind je `head_dim` lang und werden von allen
            // Koepfen geteilt. Eine falsche Laenge hier waere im
            // Forward-Pass eine stille Fehlnormierung, kein Fehler.
            // ⚑ Nach der Form und nicht nach den Daten: Ein Platzhalter der
            //   Teilablage (Fund 589) hat eine Form, aber keine Daten.
            for (bez, g) in [("q_norm", &q_gamma), ("k_norm", &k_gamma)] {
                let elemente: usize = g.shape.iter().product();
                if elemente != dims.head_dim {
                    return Err(format!(
                        "{}.self_attn.{}.weight: {} Elemente, erwartet head_dim ({})",
                        p, bez, elemente, dims.head_dim
                    ));
                }
            }
            Some(QkNorm {
                q_gamma,
                k_gamma,
                q_out_frac: require_scale(&scales, &format!("{}.self_attn.q_norm", p))?,
                k_out_frac: require_scale(&scales, &format!("{}.self_attn.k_norm", p))?,
            })
        } else {
            None
        };

        // Feedforward: dicht oder Mixture-of-Experts-Modell.
        //
        // `num_experts == 0` heisst kein MoE. Eine Layer in
        // `mlp_only_layers` bleibt auch in einem MoE-Modell dicht; bei
        // Qwen3-30B-A3B ist die Liste leer, aber sie existiert.
        let ist_moe = dims.num_experts > 0 && !dims.mlp_only_layers.contains(&layer_idx);
        let ffn = if ist_moe {
            let mut experts = Vec::with_capacity(dims.num_experts);
            for e in 0..dims.num_experts {
                experts.push(DenseMlp {
                    gate_proj: require_tensor(
                        &weights, &format!("{}{}.gate_proj.weight", p_experte(&p), e))?.clone(),
                    up_proj: require_tensor(
                        &weights, &format!("{}{}.up_proj.weight", p_experte(&p), e))?.clone(),
                    down_proj: require_tensor(
                        &weights, &format!("{}{}.down_proj.weight", p_experte(&p), e))?.clone(),
                });
            }
            Feedforward::Moe(MoeLayer {
                wahl: crate::model::Wahlzaehler::neu(dims.num_experts),
                // ⚑ **Der geteilte Experte, falls das Modell einen hat.**
                // Er haengt an `shared_expert_intermediate_size`; null
                // heisst „keiner", und das gilt fuer jedes Gemisch vor
                // dem Qwen3.6-35B-A3B.
                geteilter_experte: if dims.shared_expert_intermediate_size > 0 {
                    Some(crate::model::GeteilterExperte {
                        mlp: DenseMlp {
                            gate_proj: require_tensor(&weights, &format!("{}.mlp.shared_expert.gate_proj.weight", p))?.clone(),
                            up_proj: require_tensor(&weights, &format!("{}.mlp.shared_expert.up_proj.weight", p))?.clone(),
                            down_proj: require_tensor(&weights, &format!("{}.mlp.shared_expert.down_proj.weight", p))?.clone(),
                        },
                        tor: require_tensor(&weights, &format!("{}.mlp.shared_expert_gate.weight", p))?.clone(),
                        tor_frac: require_scale(&scales, &format!("{}.mlp.shared_expert_gate", p))?,
                        zwischen: dims.shared_expert_intermediate_size,
                        gate_frac: require_scale(&scales, &format!("{}.mlp.shared_expert.gate_proj", p))?,
                        up_frac: require_scale(&scales, &format!("{}.mlp.shared_expert.up_proj", p))?,
                        down_in_frac: require_scale(&scales, &format!("{}.mlp.shared_expert.down_proj.input", p))?,
                    })
                } else {
                    None
                },
                router: require_tensor(&weights, &format!("{}.{}", p, ROUTER_SUFFIX))?.clone(),
                router_frac: require_scale(&scales, &format!("{}.{}", p, ROUTER_SUFFIX_OHNE_WEIGHT))?,
                experts,
                top_k: dims.num_experts_per_tok,
                norm_topk_prob: dims.norm_topk_prob,
            })
        } else {
            Feedforward::Dense(DenseMlp {
                gate_proj: require_tensor(&weights, &format!("{}.mlp.gate_proj.weight", p))?.clone(),
                up_proj: require_tensor(&weights, &format!("{}.mlp.up_proj.weight", p))?.clone(),
                down_proj: require_tensor(&weights, &format!("{}.mlp.down_proj.weight", p))?.clone(),
            })
        };

        // Kalibrierte Per-Layer-Aktivierungsskalen (vollstaendig Pflicht,
        // v0.12.20) plus Per-Segment-Skalen des Residualstroms (spec 0.5.1,
        // v0.12.21). Schluessel-Konvention identisch zu
        // calibrate/src/stats.py.
        // ⚑ **Die Achtsamkeitsskalen nur fuer achtsame Ebenen.** Eine
        // rekurrente Ebene hat sie nicht, und `require_scale` wuerde hier
        // mit einer irrefuehrenden Meldung abbrechen („fehlende Skala
        // self_attn.q_proj"), obwohl gar keine fehlen kann.
        let achtsamkeitsskalen = if dims.ist_rekurrente_ebene(layer_idx) {
            None
        } else {
            let v_frac = require_scale(&scales, &format!("{}.self_attn.v_proj", p))?;
            Some(crate::model::Achtsamkeitsskalen {
                q_frac: require_scale(&scales, &format!("{}.self_attn.q_proj", p))?,
                k_frac: require_scale(&scales, &format!("{}.self_attn.k_proj", p))?,
                v_frac,
                // ⛔️ **Fund 571 (2026-10-19): `self_attn` ist der AUSGANG von
                //   `o_proj`**, nicht sein Eingang. Die Vorlage gibt aus dem
                //   Modul den Wert hinter `o_proj` zurueck, und der Haken
                //   misst ihn; in jedem Artefakt ist die Skala `self_attn`
                //   gleich der von `o_proj`. Beim 35B, Ebene 3: Shift 14
                //   (Bereich +-2) gegen `v` bis 4,75.
                //
                //   ⚑ **Bei vier Stroemen bleibt der Ausgang auf der Skala
                //   von `v`.** Er ist ein gewichtetes Mittel ueber `v`, mit
                //   Gewichten, die sich zu eins summieren, also nie groesser
                //   als `max|v|`; das Tor danach verkleinert nur. Die
                //   uebrigen Bauarten behalten ihre Skala, bis ueber ihren
                //   Neubau entschieden ist (die Konformitaetsvektoren haengen
                //   daran).
                //
                //   ⚑ **Seit dem 2026-10-21 auch mit dem Merkmal
                //   `ausgang_auf_v`**, das der Export in neue Artefakte
                //   schreibt (zuerst die dichte Hybridform, Qwen3.8-27B).
                //   Am Zufallsmodell: an Position 0 ist der Ausgang genau
                //   `sigmoid(tor) * v`, und auf der Skala hinter `o_proj`
                //   (dort 0,066 gegen `v` bis 0,77) war er auf +-0,125
                //   beschnitten: 26 % Abstand statt 1,2 %.
                attn_out_frac: if dims.hc_count > 0 || dims.merkmale.iter().any(|m| m == "ausgang_auf_v") {
                    v_frac
                } else {
                    require_scale(&scales, &format!("{}.self_attn", p))?
                },
            })
        };
        // ⚑ **Vier Stroeme**: Statt der beiden Normen stehen zwei Torbloecke
        //   davor; ihre gemischten Ausgaenge sind die Eingaenge von Mischer
        //   und Gemisch, und die Segmente des Zustands sind `S * H` breit.
        let (layer_scales, gamma_ein, gamma_mitte) = if vier {
            let vor_mischer = lade_torblock(&weights, &scales, &format!("{p}.attn_hyper_connection"), strombreite, dims.hc_lowrank, dims.hc_count, true)?;
            let vor_gemisch = lade_torblock(&weights, &scales, &format!("{p}.mlp_hyper_connection"), strombreite, dims.hc_lowrank, dims.hc_count, true)?;
            let mischer_name = if dims.ist_rekurrente_ebene(layer_idx) { "linear_attn" } else { "self_attn" };
            let ngramm = match dims.ple_ebenen.iter().position(|&e| e == layer_idx) {
                Some(i) => Some(lade_ngramm(&dims, &weights, &scales, &p, i)?),
                None => None,
            };
            let blockauswahl = if !dims.ist_rekurrente_ebene(layer_idx) && dims.indexer_n_heads > 0 {
                Some(lade_blockauswahl(&dims, &weights, &scales, &p)?)
            } else {
                None
            };
            let sc = LayerScales {
                norm_attn_frac: vor_mischer.aus_frac,
                achtsamkeit: achtsamkeitsskalen,
                norm_mlp_frac: vor_gemisch.aus_frac,
                gate_frac: require_scale(&scales, &format!("{}.mlp.gate_proj", p))?,
                up_frac: require_scale(&scales, &format!("{}.mlp.up_proj", p))?,
                down_in_frac: require_scale(&scales, &format!("{}.mlp.down_proj.input", p))?,
                residual_in_frac: vor_mischer.ein_fracs.clone(),
                residual_mid_frac: vor_gemisch.ein_fracs.clone(),
            };
            let (g1, g2) = (vor_mischer.norm.clone(), vor_gemisch.norm.clone());
            vierstrom_ebenen.push(crate::model::vierstrom::Vierstromebene {
                ngramm,
                mischer_aus_fracs: require_scale_pc(&scales, &format!("{p}.{mischer_name}.ausgang"), dims.hidden_size)?,
                gemisch_aus_fracs: require_scale_pc(&scales, &format!("{p}.mlp.ausgang"), dims.hidden_size)?,
                vor_mischer,
                blockauswahl,
                vor_gemisch,
            });
            (sc, g1, g2)
        } else {
            let sc = LayerScales {
                norm_attn_frac: require_scale(&scales, &format!("{}.input_layernorm", p))?,
                achtsamkeit: achtsamkeitsskalen,
                norm_mlp_frac: require_scale(&scales, &format!("{}.post_attention_layernorm", p))?,
                gate_frac: require_scale(&scales, &format!("{}.mlp.gate_proj", p))?,
                up_frac: require_scale(&scales, &format!("{}.mlp.up_proj", p))?,
                down_in_frac: require_scale(&scales, &format!("{}.mlp.down_proj.input", p))?,
                residual_in_frac: require_scale_pc(&scales, &format!("{}.input_layernorm.input", p), dims.hidden_size)?,
                residual_mid_frac: require_scale_pc(&scales, &format!("{}.post_attention_layernorm.input", p), dims.hidden_size)?,
            };
            (
                sc,
                require_tensor(&weights, &format!("{}.input_layernorm.weight", p))?.clone(),
                require_tensor(&weights, &format!("{}.post_attention_layernorm.weight", p))?.clone(),
            )
        };

        layers.push(TransformerLayer {
            layer_idx,
            input_layernorm_gamma: gamma_ein,
            post_attention_layernorm_gamma: gamma_mitte,
            // ⚑ **Die Ebenenart entscheidet, welche Tensoren gefordert
            // werden.** `layer_types` steht in der Konfiguration; ist es
            // leer, ist jede Ebene achtsam, und das deckt jedes bisherige
            // Modell ab.
            mischer: if dims.ist_rekurrente_ebene(layer_idx) {
                crate::model::Mischer::Zustand(lade_zustandsschicht(&weights, &scales, &p)?)
            } else {
                crate::model::Mischer::Achtsamkeit(crate::model::Achtsamkeit {
                    q_proj: require_tensor(&weights, &format!("{}.self_attn.q_proj.weight", p))?.clone(),
                    k_proj: require_tensor(&weights, &format!("{}.self_attn.k_proj.weight", p))?.clone(),
                    v_proj: require_tensor(&weights, &format!("{}.self_attn.v_proj.weight", p))?.clone(),
                    o_proj: require_tensor(&weights, &format!("{}.self_attn.o_proj.weight", p))?.clone(),
                    q_bias,
                    k_bias,
                    v_bias,
                    qk_norm,
                })
            },
            ffn,
            scales: layer_scales,
        });
    }

    // ⚑ **Die Masse der Zustandsschichten, einmal je Modell.**
    //
    // ⚠️ **`None`, wenn keine Ebene rekurrent mischt.** Ein Modell ohne
    // solche Ebenen soll die Tabellen nicht mitschleppen, und ein
    // Zugriff darauf soll knallen statt auf Vorgabewerte auszuweichen.
    let zustandsmasse = if (0..dims.num_layers).any(|i| dims.ist_rekurrente_ebene(i)) {
        let zp = spec_zustandsparameter()?;
        Some(crate::model::Zustandsmasse {
            schluessel_koepfe: dims.linear_num_key_heads,
            wert_koepfe: dims.linear_num_value_heads,
            schluessel_dim: dims.linear_key_head_dim,
            wert_dim: dims.linear_value_head_dim,
            kanaele: 2 * dims.linear_key_head_dim * dims.linear_num_key_heads
                + dims.linear_value_head_dim * dims.linear_num_value_heads,
            softplus_rest: require_lut32(&luts, "softplus_rest")?,
            softplus_ein_frac: zp.softplus_ein_frac,
            softplus_aus_frac: zp.softplus_aus_frac,
            zerfall_exp: require_lut32(&luts, "zerfall_exp")?,
            zerfall_raster_frac: zp.zerfall_raster_frac,
            zerfall_aus_frac: zp.zerfall_aus_frac,
        })
    } else {
        None
    };

    // ⚑ **Sigmoid liegt am Modell**, denn jedes Tor braucht sie: `beta`
    // der Zustandsschicht, das Tor am Achtsamkeitsausgang und das des
    // geteilten Experten.
    let zp_tore = spec_zustandsparameter()?;
    let vierstrom = schluss.map(|schluss| {
        Box::new(crate::model::vierstrom::Vierstrom {
            stroeme: dims.hc_count,
            ebenen: vierstrom_ebenen,
            schluss,
            inv_n_strom: integer_llm_kernels::rmsnorm::inv_n_q20(dims.hidden_size),
        })
    });
    let model = IntegerModel {
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        kartenweg: Default::default(),
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        stromweg: Default::default(),
        vierstrom,
        zustandstor_sigmoid: dims.zustandstor == "sigmoid",
        zustandsmasse,
        sigmoid_lut: require_lut(&luts, "sigmoid")?,
        sigmoid_versatz: zp_tore.sigmoid_versatz,
        sigmoid_ein_frac: zp_tore.sigmoid_ein_frac,
        sigmoid_aus_frac: zp_tore.sigmoid_aus_frac,
        achtsamkeit_mit_tor: dims.hat_ausgangstor(),
        theta_v,
        vocab_size: dims.vocab_size,
        hidden_size: dims.hidden_size,
        num_layers: dims.num_layers,
        num_heads: dims.num_heads,
        num_kv_heads: dims.num_kv_heads,
        head_dim: dims.head_dim,
        // ⚑ **Null heisst „ganz drehen".** Jedes Modell vor dem
        // `Qwen3.6-35B-A3B` traegt kein `rotary_dim`, und fuer die gilt
        // unveraendert die volle Drehung.
        drehbreite: if dims.rotary_dim == 0 { dims.head_dim } else { dims.rotary_dim },
        max_context: dims.max_context,
        // ⚑ **Einmal beim Laden in eine Ganzzahl**, damit der
        //   Rechenpfad nie eine Gleitkommazahl sieht (Fund 419).
        norm_eps_q40: (dims.rms_norm_eps * (1u64 << 40) as f64).round() as i64,
        embedding_table,
        lm_head,
        lm_head_int16,
        final_norm_gamma,
        final_norm_frac,
        final_residual_frac,
        layers,
        cos_lut: require_lut(&luts, "cos")?,
        sin_lut: require_lut(&luts, "sin")?,
        exp_lut: require_lut(&luts, "exp")?,
        silu_lut: require_lut(&luts, "silu")?,
        rsqrt_lut: require_lut(&luts, "rsqrt")?,
        // Einmalige Initialisierung (die einzige Division; nicht im
        // tokenweisen Hot-Path, dort wird nur noch multipliziert/geschoben).
        inv_n_q20: integer_llm_kernels::rmsnorm::inv_n_q20(dims.hidden_size),
        activation_scales: scales,
        config,
        vorladen: std::sync::atomic::AtomicUsize::new(0),
        gebrauch: std::sync::OnceLock::new(),
    };

    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Eindeutiges Temp-Verzeichnis pro Test anlegen.
    fn test_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("integer-llm-loader-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("Temp-Verzeichnis anlegen");
        dir
    }

    /// Schreibt ein Minimal-Manifest mit einem Tensor.
    fn write_manifest(dir: &Path, key: &str, entry: serde_json::Value) {
        let manifest = serde_json::json!({ key: entry });
        fs::write(
            dir.join("weights_manifest.json"),
            serde_json::to_string(&manifest).unwrap(),
        )
        .expect("Manifest schreiben");
    }

    fn entry(file: &str, shape: Vec<usize>, shift: i64, hash: &str) -> serde_json::Value {
        serde_json::json!({
            "original_name": file.replace(".bin", "").replace('_', "."),
            "file": file,
            "shape": shape,
            "scale": 1.0,
            "shift": shift,
            "dtype": "int8",
            "hash": hash,
        })
    }

    #[test]
    fn test_sha256_hex_known_vector() {
        // Referenzwert aus FIPS 180-4, identisch zu Python hashlib.sha256(b"abc")
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn test_load_weights_roundtrip() {
        let dir = test_dir("roundtrip");

        // -128, -1, 0, 1, 127 als raw int8
        let raw: Vec<u8> = vec![0x80, 0xFF, 0x00, 0x01, 0x7F, 0x40];
        fs::write(dir.join("t_a.bin"), &raw).expect("Tensor schreiben");

        write_manifest(
            &dir,
            "t_a",
            entry("t_a.bin", vec![2, 3], 2, &sha256_hex(&raw)),
        );

        let loaded = load_weights(&dir).expect("Laden erfolgreich");
        let tensor = &loaded.weights["t_a"].tensor;
        assert_eq!(&tensor.data[..], &[-128i8, -1, 0, 1, 127, 64]);
        assert_eq!(tensor.shape, vec![2, 3]);
        // Ohne shifts_file wird der uniforme Manifest-Shift je Zeile repliziert.
        assert_eq!(tensor.shifts, vec![2, 2]);

        fs::remove_dir_all(&dir).ok();
    }

    /// Schreibt eine ternaere int8-Matrix gepackt ins Verzeichnis und gibt
    /// den Manifesteintrag und die ungepackten Werte zurueck.
    fn ternaerer_eintrag(dir: &Path, stamm: &str, zeilen: usize, spalten: usize) -> (serde_json::Value, Vec<i8>) {
        let mut x = 0x9E37_79B9_u64;
        let mut betrag = 1i8;
        let werte: Vec<i8> = (0..zeilen * spalten)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if i % 128 == 0 {
                    betrag = [5i8, 40, 127][(x % 3) as usize];
                }
                betrag * ((x % 3) as i8 - 1)
            })
            .collect();
        let p = integer_llm_kernels::ternaer::packen(&werte, spalten).expect("ternaer");
        let betraege: Vec<u8> = p.betraege.iter().flat_map(|b| b.to_le_bytes()).collect();
        let shifts: Vec<u8> = (0..zeilen).map(|z| 6 + z as u8).collect();
        fs::write(dir.join(format!("{stamm}.muster.bin")), &p.muster).unwrap();
        fs::write(dir.join(format!("{stamm}.betraege.bin")), &betraege).unwrap();
        fs::write(dir.join(format!("{stamm}_shifts.bin")), &shifts).unwrap();
        let e = serde_json::json!({
            "original_name": format!("{stamm}.weight"),
            "file": format!("{stamm}.muster.bin"),
            "hash": sha256_hex(&p.muster),
            "betraege_file": format!("{stamm}.betraege.bin"),
            "betraege_hash": sha256_hex(&betraege),
            "shifts_file": format!("{stamm}_shifts.bin"),
            "shifts_hash": sha256_hex(&shifts),
            "shape": [zeilen, spalten],
            "scale": -1.0,
            "shift": -1,
            "dtype": TERNAER_DTYPE,
        });
        (e, werte)
    }

    /// **Welche Namen ternaer sein duerfen**, und vor allem welche nicht:
    /// die Experten und der geteilte Experte eines Gemischs enden auf
    /// dieselben Silben wie der dichte MLP.
    #[test]
    fn ternaer_ist_nur_an_der_liste_zulaessig() {
        for ja in [
            "lm_head",
            "lm_head_weight",
            "model_layers_0_self_attn_q_proj_weight",
            "model_layers_35_self_attn_o_proj_weight",
            "model_layers_12_mlp_down_proj_weight",
            // Seit B2 (Bonsai 2): die gedrehten Projektionen der linearen
            // Aufmerksamkeit.
            "model_layers_3_linear_attn_in_proj_qkv_weight",
            "model_layers_3_linear_attn_in_proj_z_weight",
            "model_layers_3_linear_attn_out_proj_weight",
            // Seit 2026-10-05: die gerouteten Experten eines Gemischs.
            "model_layers_3_mlp_experts_5_gate_proj_weight",
            "model_layers_39_mlp_experts_255_up_proj_weight",
            "model_layers_0_mlp_experts_0_down_proj_weight",
        ] {
            assert!(ternaer_zulaessig(ja), "{ja}");
        }
        for nein in [
            "model_embed_tokens_weight",
            // Der geteilte Experte und der Router bleiben hochaufgeloest.
            "model_layers_3_mlp_shared_expert_gate_proj_weight",
            "model_layers_3_mlp_shared_expert_gate_weight",
            "model_layers_3_mlp_gate_weight",
            "model_layers_3_mlp_experts__gate_proj_weight",
            "model_layers_3_mlp_experts_x_gate_proj_weight",
            "model_layers_3_mlp_experts_5_gate_weight",
            "model_layers_3_mlp_experts_5_gate_proj_weight_shifts",
            // Ungedreht und hochaufgeloest, bleiben int8.
            "model_layers_3_linear_attn_in_proj_a_weight",
            "model_layers_3_linear_attn_in_proj_b_weight",
            "model_layers__mlp_up_proj_weight",
            "model_layers_x_mlp_up_proj_weight",
            "model_layers_1_mlp_up_proj_weight_x",
            "model_norm_weight",
        ] {
            assert!(!ternaer_zulaessig(nein), "{nein}");
        }
    }

    /// **Ein ternaerer Tensor laedt und rechnet jede Zeile wie int8**, und
    /// wer ihn als int8 lesen will, bekommt eine Panik statt Bytes.
    #[test]
    fn ein_ternaerer_tensor_laedt_und_rechnet_wie_int8() {
        let dir = test_dir("ternaer-roundtrip");
        let (e, werte) = ternaerer_eintrag(&dir, "model_layers_0_mlp_up_proj", 3, 256);
        write_manifest(&dir, "model_layers_0_mlp_up_proj_weight", e);

        let loaded = load_weights(&dir).expect("Laden erfolgreich");
        let t = &loaded.weights["model_layers_0_mlp_up_proj_weight"].tensor;
        assert!(t.ist_ternaer());
        assert_eq!(t.shape, vec![3, 256]);
        assert_eq!(t.shifts, vec![6, 7, 8]);
        let x: Vec<i16> = (0..256).map(|i| (i * 977 % 65536) as u16 as i16).collect();
        for z in 0..3 {
            let soll = integer_llm_kernels::dot::dot_i8_i16(&werte[z * 256..(z + 1) * 256], &x);
            let m = t.matrix();
            assert_eq!(m.zeile_mal(z, 256, &m.eingabe(&x)), soll, "Zeile {z}");
        }
        let daten = t.data.clone();
        assert!(std::panic::catch_unwind(move || daten[0]).is_err(), "als int8 gelesen, ohne Panik");

        fs::remove_dir_all(&dir).ok();
    }

    /// Schreibt eine Vierbitmatrix gepackt ins Verzeichnis und gibt den
    /// Manifesteintrag und die ungepackten Werte zurueck.
    fn vierbit_eintrag(dir: &Path, stamm: &str, zeilen: usize, spalten: usize) -> (serde_json::Value, Vec<i8>) {
        let mut x = 0x51ED_2701_u64;
        let (mut a, mut b) = (1i32, 0i32);
        let werte: Vec<i8> = (0..zeilen * spalten)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                if i % 128 == 0 {
                    a = [1i32, 7, 16][(x % 3) as usize];
                    b = -127 + ((x >> 8) % (255 - 15 * a) as u64) as i32;
                }
                (a * ((x >> 20) % 16) as i32 + b) as i8
            })
            .collect();
        let p = integer_llm_kernels::vierbit::packen(&werte, spalten).expect("vierbittig");
        let shifts: Vec<u8> = (0..zeilen).map(|z| 6 + z as u8).collect();
        fs::write(dir.join(format!("{stamm}.codes.bin")), &p.codes).unwrap();
        fs::write(dir.join(format!("{stamm}.gitter.bin")), &p.gitter).unwrap();
        fs::write(dir.join(format!("{stamm}_shifts.bin")), &shifts).unwrap();
        let e = serde_json::json!({
            "original_name": format!("{stamm}.weight"),
            "file": format!("{stamm}.codes.bin"),
            "hash": sha256_hex(&p.codes),
            "gitter_file": format!("{stamm}.gitter.bin"),
            "gitter_hash": sha256_hex(&p.gitter),
            "shifts_file": format!("{stamm}_shifts.bin"),
            "shifts_hash": sha256_hex(&shifts),
            "shape": [zeilen, spalten],
            "scale": -1.0,
            "shift": -1,
            "dtype": VIERBIT_DTYPE,
        });
        (e, werte)
    }

    /// **Ein Vierbitexperte laedt und rechnet jede Zeile wie int8**, und
    /// wer ihn als int8 lesen will, bekommt eine Panik statt Bytes.
    #[test]
    fn ein_vierbittensor_laedt_und_rechnet_wie_int8() {
        let dir = test_dir("vierbit-roundtrip");
        let name = "model_layers_2_mlp_experts_17_down_proj";
        let (e, werte) = vierbit_eintrag(&dir, name, 3, 384);
        write_manifest(&dir, &format!("{name}_weight"), e);

        let loaded = load_weights(&dir).expect("Laden erfolgreich");
        let t = &loaded.weights[&format!("{name}_weight")].tensor;
        assert!(t.ist_vierbit() && !t.ist_ternaer());
        assert_eq!(t.shifts, vec![6, 7, 8]);
        let x: Vec<i16> = (0..384).map(|i| (i * 977 % 65536) as u16 as i16).collect();
        for z in 0..3 {
            let soll = integer_llm_kernels::dot::dot_i8_i16(&werte[z * 384..(z + 1) * 384], &x);
            let m = t.matrix();
            assert_eq!(m.zeile_mal(z, 384, &m.eingabe(&x)), soll, "Zeile {z}");
        }
        let daten = t.data.clone();
        assert!(std::panic::catch_unwind(move || daten[0]).is_err(), "als int8 gelesen, ohne Panik");
        fs::remove_dir_all(&dir).ok();
    }

    /// **Vier Bit nur an der Liste**, und nie fuer den Kopf; eine
    /// veraenderte Gitterdatei faellt an ihrer Pruefsumme auf.
    #[test]
    fn vierbit_ist_nur_an_der_liste_zulaessig_und_geprueft() {
        assert!(vierbit_zulaessig("model_layers_39_mlp_experts_255_up_proj_weight"));
        assert!(vierbit_zulaessig("model_layers_0_self_attn_q_proj_weight"));
        assert!(!vierbit_zulaessig("lm_head") && !vierbit_zulaessig("lm_head_weight"));
        assert!(!vierbit_zulaessig("model_layers_3_mlp_shared_expert_gate_proj_weight"));

        let dir = test_dir("vierbit-kopf");
        let (e, _) = vierbit_eintrag(&dir, "lm_head", 2, 128);
        write_manifest(&dir, "lm_head", e);
        let Err(fehler) = load_weights(&dir) else { panic!("ein Vierbitkopf wird abgewiesen") };
        assert!(fehler.to_string().contains("vier Bit ist nur"), "{fehler}");
        fs::remove_dir_all(&dir).ok();

        let dir = test_dir("vierbit-gitter");
        let name = "model_layers_1_mlp_experts_3_gate_proj";
        let (e, _) = vierbit_eintrag(&dir, name, 2, 128);
        write_manifest(&dir, &format!("{name}_weight"), e);
        let pfad = dir.join(format!("{name}.gitter.bin"));
        let mut g = fs::read(&pfad).unwrap();
        g[0] ^= 1;
        fs::write(&pfad, &g).unwrap();
        let Err(fehler) = load_weights(&dir) else { panic!("ein veraendertes Gitter faellt auf") };
        assert!(fehler.to_string().contains("gitter.bin"), "{fehler}");
        fs::remove_dir_all(&dir).ok();
    }

    /// **Der Kopf darf ternaer sein** und landet als Kopf, nicht als Gewicht.
    #[test]
    fn ein_ternaerer_kopf_laedt_als_kopf() {
        let dir = test_dir("ternaer-kopf");
        let (e, _) = ternaerer_eintrag(&dir, "lm_head", 2, 128);
        write_manifest(&dir, "lm_head", e);
        let loaded = load_weights(&dir).expect("Laden erfolgreich");
        let kopf = loaded.lm_head.as_ref().expect("Kopf geladen");
        assert!(matches!(kopf.data, Kopfdaten::Ternaer(_)));
        assert_eq!(kopf.shifts, vec![6, 7]);
        fs::remove_dir_all(&dir).ok();
    }

    /// **An falscher Stelle, ohne Betraege oder mit falscher Pruefsumme:**
    /// jedes Mal ein Ladefehler, der den Grund nennt.
    #[test]
    fn ein_ternaerer_tensor_faellt_laut_aus() {
        let dir = test_dir("ternaer-fehler");
        // ⚑ Der geteilte Experte: Seit 2026-10-05 duerfen die gerouteten
        //   Experten ternaer sein, er nicht.
        let (e, _) = ternaerer_eintrag(&dir, "model_layers_0_mlp_shared_expert_up_proj", 2, 128);
        write_manifest(&dir, "model_layers_0_mlp_shared_expert_up_proj_weight", e.clone());
        let Err(fehler) = load_weights(&dir) else { panic!("an falscher Stelle geladen") };
        assert!(fehler.contains("ternaer ist nur"), "{fehler}");

        let mut ohne = e.clone();
        ohne.as_object_mut().unwrap().remove("betraege_file");
        write_manifest(&dir, "model_layers_0_mlp_up_proj_weight", ohne);
        let Err(fehler) = load_weights(&dir) else { panic!("ohne Betraege geladen") };
        assert!(fehler.contains("betraege_file"), "{fehler}");

        let mut falsch = e;
        falsch["betraege_hash"] = serde_json::json!("0".repeat(64));
        write_manifest(&dir, "model_layers_0_mlp_up_proj_weight", falsch);
        let Err(fehler) = load_weights(&dir) else { panic!("mit falscher Pruefsumme geladen") };
        assert!(fehler.contains("SHA-256"), "{fehler}");

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_weights_per_channel_shifts() {
        // theta_v 0.7.0: shifts_file mit einem Shift je Zeile.
        let dir = test_dir("perchannel-shifts");
        let raw: Vec<u8> = vec![1, 2, 3, 4, 5, 6];
        fs::write(dir.join("t_c.bin"), &raw).expect("Tensor schreiben");
        let shifts_raw: Vec<u8> = vec![7, 9];
        fs::write(dir.join("t_c_shifts.bin"), &shifts_raw).expect("Shifts schreiben");

        let mut e = entry("t_c.bin", vec![2, 3], -1, &sha256_hex(&raw));
        e["scale"] = serde_json::json!(-1.0);
        e["shifts_file"] = serde_json::json!("t_c_shifts.bin");
        e["shifts_hash"] = serde_json::json!(sha256_hex(&shifts_raw));
        write_manifest(&dir, "t_c", e);

        let loaded = load_weights(&dir).expect("Laden erfolgreich");
        assert_eq!(loaded.weights["t_c"].tensor.shifts, vec![7, 9]);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_weights_rejects_bad_hash() {
        let dir = test_dir("badhash");
        let raw: Vec<u8> = vec![1, 2, 3, 4];
        fs::write(dir.join("t_b.bin"), &raw).expect("Tensor schreiben");

        write_manifest(&dir, "t_b", entry("t_b.bin", vec![4], 0, "0".repeat(64).as_str()));

        let err = load_weights(&dir).expect_err("Hash-Mismatch muss fehlschlagen");
        assert!(err.contains("SHA-256"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_weights_rejects_size_mismatch() {
        let dir = test_dir("badsize");
        let raw: Vec<u8> = vec![1, 2, 3]; // 3 Bytes, Manifest behauptet 4
        fs::write(dir.join("t_c.bin"), &raw).expect("Tensor schreiben");

        write_manifest(&dir, "t_c", entry("t_c.bin", vec![2, 2], 0, &sha256_hex(&raw)));

        let err = load_weights(&dir).expect_err("Groessen-Mismatch muss fehlschlagen");
        assert!(err.contains("Bytes"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_weights_missing_manifest() {
        let dir = test_dir("nomanifest");
        let err = load_weights(&dir).expect_err("Ohne Manifest muss Laden fehlschlagen");
        assert!(err.contains("weights_manifest.json"), "Fehlermeldung: {}", err);
        fs::remove_dir_all(&dir).ok();
    }

    /// Schreibt ein Minimal-`luts.json`-Manifest mit einem Eintrag.
    fn write_luts_manifest(dir: &Path, key: &str, entry: serde_json::Value) {
        let manifest = serde_json::json!({ key: entry });
        fs::write(
            dir.join("luts.json"),
            serde_json::to_string(&manifest).unwrap(),
        )
        .expect("LUT-Manifest schreiben");
    }

    fn lut_entry(file: &str, length: usize, hash: &str) -> serde_json::Value {
        serde_json::json!({
            "file": file,
            "hash": hash,
            "length": length,
            "dtype": "int16",
        })
    }

    /// Packt i16-Werte wie `struct.pack(f"<{n}h", ...)` in `calibrate/src/export.py`.
    fn pack_i16_le(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn test_load_luts_roundtrip() {
        let dir = test_dir("luts-roundtrip");

        let values: Vec<i16> = vec![256, -1, 0, 32767, -32768];
        let raw = pack_i16_le(&values);
        fs::write(dir.join("exp.lut.bin"), &raw).expect("LUT schreiben");

        write_luts_manifest(&dir, "exp", lut_entry("exp.lut.bin", values.len(), &sha256_hex(&raw)));

        let loaded = load_luts(&dir).expect("Laden erfolgreich");
        assert_eq!(loaded.get("exp"), Some(&values));

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_luts_multiple_tables() {
        let dir = test_dir("luts-multi");

        let sin: Vec<i16> = vec![0, 181, 256, 181, 0, -181, -256, -181];
        let cos: Vec<i16> = vec![256, 181, 0, -181, -256, -181, 0, 181];
        let sin_raw = pack_i16_le(&sin);
        let cos_raw = pack_i16_le(&cos);
        fs::write(dir.join("sin.lut.bin"), &sin_raw).expect("LUT schreiben");
        fs::write(dir.join("cos.lut.bin"), &cos_raw).expect("LUT schreiben");

        let manifest = serde_json::json!({
            "sin": lut_entry("sin.lut.bin", sin.len(), &sha256_hex(&sin_raw)),
            "cos": lut_entry("cos.lut.bin", cos.len(), &sha256_hex(&cos_raw)),
        });
        fs::write(dir.join("luts.json"), serde_json::to_string(&manifest).unwrap())
            .expect("LUT-Manifest schreiben");

        let loaded = load_luts(&dir).expect("Laden erfolgreich");
        assert_eq!(loaded.get("sin"), Some(&sin));
        assert_eq!(loaded.get("cos"), Some(&cos));
        assert_eq!(loaded.get("exp"), None);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_luts_rejects_bad_hash() {
        let dir = test_dir("luts-badhash");
        let raw = pack_i16_le(&[1, 2, 3, 4]);
        fs::write(dir.join("silu.lut.bin"), &raw).expect("LUT schreiben");

        write_luts_manifest(&dir, "silu", lut_entry("silu.lut.bin", 4, "0".repeat(64).as_str()));

        let err = load_luts(&dir).expect_err("Hash-Mismatch muss fehlschlagen");
        assert!(err.contains("SHA-256"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_luts_rejects_size_mismatch() {
        let dir = test_dir("luts-badsize");
        let raw = pack_i16_le(&[1, 2, 3]); // 3 Werte, Manifest behauptet 4
        fs::write(dir.join("rsqrt.lut.bin"), &raw).expect("LUT schreiben");

        write_luts_manifest(&dir, "rsqrt", lut_entry("rsqrt.lut.bin", 4, &sha256_hex(&raw)));

        let err = load_luts(&dir).expect_err("Groessen-Mismatch muss fehlschlagen");
        assert!(err.contains("Bytes"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_luts_rejects_wrong_dtype() {
        let dir = test_dir("luts-baddtype");
        let raw = pack_i16_le(&[1, 2]);
        fs::write(dir.join("exp.lut.bin"), &raw).expect("LUT schreiben");

        let mut entry = lut_entry("exp.lut.bin", 2, &sha256_hex(&raw));
        entry["dtype"] = serde_json::json!("int8");
        write_luts_manifest(&dir, "exp", entry);

        let err = load_luts(&dir).expect_err("Falscher dtype muss fehlschlagen");
        assert!(err.contains("dtype"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_luts_missing_manifest() {
        let dir = test_dir("luts-nomanifest");
        let err = load_luts(&dir).expect_err("Ohne Manifest muss Laden fehlschlagen");
        assert!(err.contains("luts.json"), "Fehlermeldung: {}", err);
        fs::remove_dir_all(&dir).ok();
    }

    fn write_scales(dir: &Path, content: &serde_json::Value) {
        fs::write(dir.join("scales.json"), serde_json::to_string(content).unwrap())
            .expect("scales.json schreiben");
    }

    fn scale_entry(shift: i64, scale: f64, absmax: f64) -> serde_json::Value {
        serde_json::json!({ "shift": shift, "scale": scale, "absmax_observed": absmax })
    }

    #[test]
    fn test_load_scales_roundtrip() {
        let dir = test_dir("scales-roundtrip");
        // shift=3 (frac_bits) => scale = 2^-3 = 0.125 (Dequantisierungskonstante,
        // nicht 2^shift - siehe Hinweis zu 12.10/Numerik-Fix).
        let manifest = serde_json::json!({
            "model.layers.0.self_attn.q_proj": scale_entry(3, 0.125, 5.2),
        });
        write_scales(&dir, &manifest);

        let loaded = load_scales(&dir).expect("Laden erfolgreich");
        assert_eq!(loaded.shift("model.layers.0.self_attn.q_proj"), Some(3));
        assert_eq!(loaded.scales["model.layers.0.self_attn.q_proj"].absmax_observed, 5.2);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_shifts_per_channel_reads_real_array() {
        // Fund 20: ein Eintrag MIT "shifts"-Array (Residualstrom-Segment,
        // von calibrate/src/scales.py erzeugt) muss genau dieses Array
        // liefern, nicht den Skalar-Fallback.
        let dir = test_dir("scales-per-channel");
        let manifest = serde_json::json!({
            "model.layers.4.input_layernorm.input": {
                "shift": 1, "scale": 0.5, "absmax_observed": 9600.0,
                "shifts": [1, 12, 12, 12]
            },
        });
        write_scales(&dir, &manifest);

        let loaded = load_scales(&dir).expect("Laden erfolgreich");
        let shifts = loaded
            .shifts_per_channel("model.layers.4.input_layernorm.input", 4)
            .expect("Eintrag muss existieren")
            .expect("Laden erfolgreich");
        assert_eq!(shifts, vec![1u8, 12, 12, 12]);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_shifts_per_channel_broadcasts_scalar_for_old_artifacts() {
        // Fund 20: ein Eintrag OHNE "shifts"-Feld (Artefakte vor v0.12.44)
        // muss den Skalar-Shift uniform auf n Kanaele verbreitern - bitgleich
        // zur alten Skalar-Behandlung (bewiesen kernseitig in
        // rmsnorm.rs::test_rmsnorm_per_channel_uniform_shifts_matches_legacy).
        let dir = test_dir("scales-per-channel-fallback");
        let manifest = serde_json::json!({
            "model.norm.input": scale_entry(4, 0.0625, 1712.0),
        });
        write_scales(&dir, &manifest);

        let loaded = load_scales(&dir).expect("Laden erfolgreich");
        let shifts = loaded
            .shifts_per_channel("model.norm.input", 5)
            .expect("Eintrag muss existieren")
            .expect("Laden erfolgreich");
        assert_eq!(shifts, vec![4u8; 5]);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_shifts_per_channel_rejects_length_mismatch() {
        // Ein "shifts"-Array mit falscher Laenge (z. B. gegen die falsche
        // hidden_size kalibriert) muss laut scheitern, nicht still
        // out-of-bounds zugreifen oder abschneiden.
        let dir = test_dir("scales-per-channel-mismatch");
        let manifest = serde_json::json!({
            "model.norm.input": {
                "shift": 1, "scale": 0.5, "absmax_observed": 100.0,
                "shifts": [1, 2, 3]
            },
        });
        write_scales(&dir, &manifest);

        let loaded = load_scales(&dir).expect("Laden erfolgreich");
        let err = loaded
            .shifts_per_channel("model.norm.input", 4)
            .expect("Eintrag muss existieren")
            .expect_err("Laengen-Mismatch muss fehlschlagen");
        assert!(err.contains("3") && err.contains("4"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_scales_multiple_layers() {
        let dir = test_dir("scales-multi");
        let manifest = serde_json::json!({
            "model.layers.0.self_attn.q_proj": scale_entry(0, 1.0, 0.4),
            "model.layers.0.mlp.gate_proj": scale_entry(5, 0.03125, 20.1),
        });
        write_scales(&dir, &manifest);

        let loaded = load_scales(&dir).expect("Laden erfolgreich");
        assert_eq!(loaded.shift("model.layers.0.self_attn.q_proj"), Some(0));
        assert_eq!(loaded.shift("model.layers.0.mlp.gate_proj"), Some(5));
        assert_eq!(loaded.shift("model.layers.99.does_not_exist"), None);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_scales_rejects_non_power_of_two() {
        let dir = test_dir("scales-badscale");
        // shift=3 verlangt scale=2^-3=0.125, hier absichtlich 0.1 (kein Zweierpotenz-Faktor)
        let manifest = serde_json::json!({
            "model.layers.0.self_attn.k_proj": scale_entry(3, 0.1, 5.0),
        });
        write_scales(&dir, &manifest);

        let err = load_scales(&dir).expect_err("Inkonsistente Skala muss fehlschlagen");
        assert!(err.contains("Zweierpotenz"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_scales_rejects_out_of_range_shift() {
        let dir = test_dir("scales-badshift");
        let manifest = serde_json::json!({
            "model.layers.0.self_attn.v_proj": scale_entry(-1, 0.5, 1.0),
        });
        write_scales(&dir, &manifest);

        let err = load_scales(&dir).expect_err("Negativer shift muss fehlschlagen");
        assert!(err.contains("0..=255"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_scales_missing_manifest() {
        let dir = test_dir("scales-nomanifest");
        let err = load_scales(&dir).expect_err("Ohne Manifest muss Laden fehlschlagen");
        assert!(err.contains("scales.json"), "Fehlermeldung: {}", err);
        fs::remove_dir_all(&dir).ok();
    }

    // --- ModelDims (12.10) ---

    fn model_dims_json(num_heads: i64, num_kv_heads: i64, hidden_size: i64, head_dim: i64, tie: bool, attention_bias: bool) -> serde_json::Value {
        serde_json::json!({
            "family": "qwen2.5",
            "variant": "test",
            "num_layers": 1,
            "hidden_size": hidden_size,
            "intermediate_size": 8,
            "num_heads": num_heads,
            "num_kv_heads": num_kv_heads,
            "head_dim": head_dim,
            "vocab_size": 3,
            "max_context": 8,
            "tie_word_embeddings": tie,
            "attention_bias": attention_bias,
        })
    }

    fn write_model_config(dir: &Path, content: &serde_json::Value) {
        fs::write(dir.join("model_config.json"), serde_json::to_string(content).unwrap())
            .expect("model_config.json schreiben");
    }

    #[test]
    fn test_load_model_dims_roundtrip() {
        let dir = test_dir("dims-roundtrip");
        write_model_config(&dir, &model_dims_json(4, 2, 8, 2, true, true));

        let dims = load_model_dims(&dir).expect("Laden erfolgreich");
        assert_eq!(dims.num_heads, 4);
        assert_eq!(dims.num_kv_heads, 2);
        assert_eq!(dims.hidden_size, 8);
        assert!(dims.tie_word_embeddings);
        assert!(dims.attention_bias);

        fs::remove_dir_all(&dir).ok();
    }

    /// ⚑ **Fund 59 (2026-08-25).** Hier stand bis heute das Gegenteil:
    /// Der Test verlangte, dass `hidden_size != num_heads * head_dim`
    /// **abgelehnt** wird. Die Bedingung galt fuer Qwen2.5-0,5B
    /// (896 = 14·64) und Qwen2.5-7B (3584 = 28·128) und sah mit zwei
    /// Modellen wie eine Modelleigenschaft aus.
    ///
    /// **Qwen3-4B hat hidden_size 2560 gegen 32·128 = 4096** (gegen die
    /// echte `config.json` geprueft). Die Architektur entkoppelt beide
    /// Groessen; `o_proj` bildet von `num_heads·head_dim` auf
    /// `hidden_size` zurueck. Der Test hielt damit einen Fehler fest,
    /// nicht eine Eigenschaft, und haette jeden Qwen3-Wechsel als
    /// „Regression" gemeldet.
    #[test]
    fn entkoppeltes_head_dim_wird_angenommen() {
        let dir = test_dir("dims-entkoppelt");
        // Die Verhaeltnisse von Qwen3-4B, verkleinert:
        // hidden_size 10, num_heads 4, head_dim 4 -> 16 != 10.
        write_model_config(&dir, &model_dims_json(4, 2, 10, 4, true, false));

        let dims = load_model_dims(&dir)
            .expect("entkoppeltes head_dim ist zulaessig, siehe Qwen3");
        assert_eq!(dims.hidden_size, 10);
        assert_eq!(dims.num_heads * dims.head_dim, 16);

        fs::remove_dir_all(&dir).ok();
    }

    /// Was an die Stelle der falschen Pruefung getreten ist: RoPE paart
    /// je zwei Elemente ueber den Half-Split, ein ungerades `head_dim`
    /// waere nicht rotierbar.
    #[test]
    fn ungerades_head_dim_wird_abgelehnt() {
        let dir = test_dir("dims-ungerade");
        write_model_config(&dir, &model_dims_json(4, 2, 10, 3, true, false));

        let err = load_model_dims(&dir).expect_err("ungerades head_dim muss fehlschlagen");
        assert!(err.contains("head_dim"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    /// Der eigentliche Ersatz fuer die geloeschte Pruefung: die Formen
    /// der vier Projektionen. **Gegenprobe dazu:** Ohne
    /// `pruefe_projektionsformen` bliebe eine vertippte Konfiguration
    /// unbemerkt, bis der Forward-Pass ueber den Rand liefe.
    #[test]
    fn falsche_projektionsform_wird_erkannt() {
        let dims = ModelDims {
            family: "test".to_string(),
            variant: "entkoppelt".to_string(),
            intermediate_size: 20,
            num_layers: 1,
            hidden_size: 10,
            num_heads: 4,
            num_kv_heads: 2,
            head_dim: 4,
            vocab_size: 8,
            max_context: 16,
            tie_word_embeddings: true,
            attention_bias: false,
            qk_norm: false,
            num_experts: 0,
            num_experts_per_tok: 0,
            moe_intermediate_size: 0,
            norm_topk_prob: false,
            mlp_only_layers: Vec::new(),
            ..Default::default()
        };
        let t = |zeilen: usize, spalten: usize| QTensor {
            data: std::sync::Arc::new(vec![0i8; zeilen * spalten].into()),
            shape: vec![zeilen, spalten],
            shifts: vec![0u8; zeilen],
            drehung: None,
            karte: Default::default(),
        };
        // Richtig: q [16,10], k/v [8,10], o [10,16].
        assert!(pruefe_projektionsformen(
            "model.layers.0", &dims, &t(16, 10), &t(8, 10), &t(8, 10), &t(10, 16)
        ).is_ok());

        // q_proj mit hidden_size statt num_heads*head_dim: genau der
        // Fehler, den die alte Gleichung erzwungen haette.
        let err = pruefe_projektionsformen(
            "model.layers.0", &dims, &t(10, 10), &t(8, 10), &t(8, 10), &t(10, 16)
        ).expect_err("falsche q_proj-Form muss auffallen");
        assert!(err.contains("q_proj"), "Fehlermeldung: {}", err);

        // o_proj in der falschen Richtung.
        let err = pruefe_projektionsformen(
            "model.layers.0", &dims, &t(16, 10), &t(8, 10), &t(8, 10), &t(16, 10)
        ).expect_err("vertauschte o_proj-Form muss auffallen");
        assert!(err.contains("o_proj"), "Fehlermeldung: {}", err);
    }

    #[test]
    fn test_load_model_dims_rejects_non_divisible_gqa() {
        let dir = test_dir("dims-badgqa");
        // num_heads=5 ist kein Vielfaches von num_kv_heads=2
        write_model_config(&dir, &model_dims_json(5, 2, 10, 2, true, true));

        let err = load_model_dims(&dir).expect_err("Nicht-teilbare GQA-Gruppierung muss fehlschlagen");
        assert!(err.contains("Vielfaches"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_dims_rejects_missing_attention_bias_field() {
        // attention_bias ist ein Pflichtfeld (Beschluss v0.12.19): ein
        // model_config.json ohne das Feld muss laut scheitern, damit kein
        // Artefakt still ohne Bias-Information geladen wird.
        let dir = test_dir("dims-nobiasfield");
        let mut config = model_dims_json(4, 2, 8, 2, true, true);
        config.as_object_mut().unwrap().remove("attention_bias");
        write_model_config(&dir, &config);

        let err = load_model_dims(&dir).expect_err("Fehlendes attention_bias-Feld muss fehlschlagen");
        assert!(err.contains("attention_bias"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_dims_missing_manifest() {
        let dir = test_dir("dims-nomanifest");
        let err = load_model_dims(&dir).expect_err("Ohne Manifest muss Laden fehlschlagen");
        assert!(err.contains("model_config.json"), "Fehlermeldung: {}", err);
        fs::remove_dir_all(&dir).ok();
    }

    // --- LoadedWeights::get (12.10) ---

    #[test]
    fn test_loaded_weights_get_normalizes_dots_to_underscores() {
        let dir = test_dir("weights-get");
        let raw: Vec<u8> = vec![0x01, 0x02];
        fs::write(dir.join("model_norm_weight.bin"), &raw).expect("Tensor schreiben");
        write_manifest(&dir, "model_norm_weight", entry("model_norm_weight.bin", vec![2], 0, &sha256_hex(&raw)));

        let loaded = load_weights(&dir).expect("Laden erfolgreich");
        assert!(loaded.get("model.norm.weight").is_some());
        assert!(loaded.get("does.not.exist").is_none());

        fs::remove_dir_all(&dir).ok();
    }

    // --- build_model / load_model End-to-End (12.10) ---

    /// Baut ein minimales, aber vollstaendiges Artefakt-Verzeichnis: 1 Layer,
    /// hidden_size=4, num_heads=2, num_kv_heads=1, head_dim=2, vocab_size=3,
    /// intermediate_size=4 - klein genug fuer einen schnellen Test, aber mit
    /// derselben GQA-Asymmetrie (num_heads != num_kv_heads) wie das echte
    /// Qwen2.5-0.5B-Modell.
    fn write_full_fixture(dir: &Path, tie_word_embeddings: bool, attention_bias: bool) {
        write_full_fixture_mit(dir, tie_word_embeddings, attention_bias, None);
    }

    /// Wie [`write_full_fixture`], aber wahlweise mit Mixture-of-Experts-Modell.
    ///
    /// `moe` ist `(Expertenzahl, top_k, Expertenbreite)`. Damit laesst
    /// sich der MoE-Ladepfad pruefen, ohne ein 57-GiB-Modell zu
    /// beschaffen: Die Formen sind dieselben, nur die Zahlen sind klein.
    fn write_full_fixture_mit(
        dir: &Path,
        tie_word_embeddings: bool,
        attention_bias: bool,
        moe: Option<(usize, usize, usize)>,
    ) {
        write_full_fixture_mit_tor(dir, tie_word_embeddings, attention_bias, moe, false)
    }

    /// Wie oben, aber mit **Ausgangstor der Achtsamkeit und geteiltem
    /// Experten**, wenn `tor_und_geteilt`.
    ///
    /// # ⛔️ Warum es diese Vorlage geben muss (Funde 426 und 427)
    ///
    /// `die_gebuendelten_logits_sind_die_tokenweisen` haelt den
    /// gebuendelten Weg gegen den einzelnen und ist genau die Probe, die
    /// beide Funde gefangen haette. Sie lief nur gegen eine dichte und
    /// eine Gemischvorlage, und **beide Funde sassen in Bauteilen, die
    /// keine der beiden hat**: im Tor am Ausgang der Achtsamkeit und im
    /// geteilten Experten.
    ///
    /// 📌 **Eine Zusicherung reicht nur so weit wie ihre Vorlagen.** Die
    /// Probe war richtig gebaut und hat trotzdem nichts gesehen, weil
    /// ihr Gegenstand nie vorkam. Wer ein Bauteil ergaenzt, ergaenzt
    /// hier eine Vorlage.
    fn write_full_fixture_mit_tor(
        dir: &Path,
        tie_word_embeddings: bool,
        attention_bias: bool,
        moe: Option<(usize, usize, usize)>,
        tor_und_geteilt: bool,
    ) {
        write_full_fixture_ganz(dir, tie_word_embeddings, attention_bias, moe, tor_und_geteilt, (2, 2, 0));
    }

    /// Wie oben, mit eigenen Kopfmassen `(koepfe, kopf_dim, drehbreite)`;
    /// `drehbreite` 0 heisst volle Drehung.
    ///
    /// ⚑ **Fuer die Teildrehung** (T3b): Bei `kopf_dim` 2 gibt es keine.
    /// Die Kosinustabelle passt fuer jede Drehbreite 2, denn sie ist je
    /// Position so breit wie die halbe Drehbreite, also eins.
    fn write_full_fixture_ganz(
        dir: &Path,
        tie_word_embeddings: bool,
        attention_bias: bool,
        moe: Option<(usize, usize, usize)>,
        tor_und_geteilt: bool,
        kopf: (usize, usize, usize),
    ) {
        let hidden = 4usize;
        let (heads, head_dim, drehbreite) = kopf;
        let kv_heads = 1usize;
        let mut merkmale: Vec<&str> =
            if tor_und_geteilt { vec!["ausgangstor", "geteilter_experte"] } else { Vec::new() };
        if drehbreite != 0 {
            merkmale.push("teildrehung");
        }
        let inter = 4usize;
        let vocab = 3usize;

        write_model_config(dir, &serde_json::json!({
            "family": "qwen2.5",
            "variant": "test",
            "num_layers": 1,
            "hidden_size": hidden,
            "intermediate_size": inter,
            "num_heads": heads,
            "num_kv_heads": kv_heads,
            "head_dim": head_dim,
            "vocab_size": vocab,
            "max_context": 2048,
            "tie_word_embeddings": tie_word_embeddings,
            "attention_bias": attention_bias,
            "num_experts": moe.map(|m| m.0).unwrap_or(0),
            "num_experts_per_tok": moe.map(|m| m.1).unwrap_or(0),
            "moe_intermediate_size": moe.map(|m| m.2).unwrap_or(0),
            "norm_topk_prob": moe.is_some(),
            "mlp_only_layers": Vec::<usize>::new(),
            // ⚑ Tor und geteilter Experte, die beiden Bauteile, in denen
            //   die Funde 426 und 427 sassen.
            // ⚑ **Derselbe Name wie im Export** (`model_configs.py`):
            //   ein Name und kein Schalter, weil es spaeter mehr als
            //   eine Torart geben kann.
            "output_gate_type": if tor_und_geteilt { "sigmoid" } else { "" },
            "shared_expert_intermediate_size":
                if tor_und_geteilt { inter } else { 0 },
            "merkmale": merkmale,
            "rotary_dim": drehbreite,
        }));

        // Vollstaendige Per-Layer-Aktivierungsskalen (seit v0.12.20 Pflicht:
        // der Forward-Pass verbraucht alle Eintraege; Schluessel-Konvention
        // identisch zu calibrate/src/stats.py) plus Per-Segment-Skalen des
        // Residualstroms (spec 0.5.1).
        let scales = serde_json::json!({
            "model.layers.0.input_layernorm": scale_entry(4, 0.0625, 10.0),
            "model.layers.0.self_attn.q_proj": scale_entry(5, 0.03125, 20.0),
            "model.layers.0.self_attn.k_proj": scale_entry(5, 0.03125, 20.0),
            "model.layers.0.self_attn.v_proj": scale_entry(5, 0.03125, 20.0),
            "model.layers.0.self_attn": scale_entry(6, 0.015625, 15.0),
            "model.layers.0.post_attention_layernorm": scale_entry(3, 0.125, 40.0),
            "model.layers.0.mlp.gate_proj": scale_entry(4, 0.0625, 30.0),
            "model.layers.0.mlp.up_proj": scale_entry(3, 0.125, 60.0),
            "model.layers.0.mlp.down_proj.input": scale_entry(0, 1.0, 100.0),
            "model.layers.0.input_layernorm.input": scale_entry(12, 0.000244140625, 0.06),
            "model.layers.0.post_attention_layernorm.input": scale_entry(5, 0.03125, 25.0),
            "model.norm": scale_entry(2, 0.25, 120.0),
            "model.norm.input": scale_entry(4, 0.0625, 80.0),
        });
        let mut scales = scales;
        if moe.is_some() {
            // Die Router-Projektion braucht eine eigene Skala; die
            // Experten teilen sich die Layer-Skalen gate/up/down, die
            // oben schon stehen (siehe stats.py::_sammelschluessel).
            scales["model.layers.0.mlp.gate"] = scale_entry(4, 0.0625, 12.0);
        }
        if tor_und_geteilt {
            for (k, s) in [
                ("model.layers.0.mlp.shared_expert.gate_proj", scale_entry(4, 0.0625, 20.0)),
                ("model.layers.0.mlp.shared_expert.up_proj", scale_entry(4, 0.0625, 20.0)),
                ("model.layers.0.mlp.shared_expert.down_proj", scale_entry(4, 0.0625, 20.0)),
                ("model.layers.0.mlp.shared_expert.down_proj.input", scale_entry(0, 1.0, 100.0)),
                ("model.layers.0.mlp.shared_expert_gate", scale_entry(4, 0.0625, 12.0)),
            ] {
                scales[k] = s;
            }
        }
        write_scales(dir, &scales);

        // Gewichte
        let mut manifest = serde_json::Map::new();
        let mut put = |original_name: &str, shape: Vec<usize>| {
            let n: usize = shape.iter().product();
            let data: Vec<u8> = (0..n).map(|i| (i % 7) as u8).collect();
            let safe = original_name.replace('.', "_");
            let file = format!("{}.bin", safe);
            fs::write(dir.join(&file), &data).expect("Gewicht schreiben");
            manifest.insert(safe, serde_json::json!({
                "original_name": original_name,
                "file": file,
                "shape": shape,
                "scale": 1.0,
                "shift": 0,
                "dtype": "int8",
                "hash": sha256_hex(&data),
            }));
        };

        put("model.embed_tokens.weight", vec![vocab, hidden]);
        put("model.norm.weight", vec![hidden]);
        if !tie_word_embeddings {
            put("lm_head.weight", vec![vocab, hidden]);
        }
        put("model.layers.0.input_layernorm.weight", vec![hidden]);
        put("model.layers.0.post_attention_layernorm.weight", vec![hidden]);
        // ⚑ **Mit Tor liefert `q_proj` die doppelte Kopfbreite**, je Kopf
        //   erst Abfrage, dann Tor.
        put(
            "model.layers.0.self_attn.q_proj.weight",
            vec![heads * head_dim * if tor_und_geteilt { 2 } else { 1 }, hidden],
        );
        put("model.layers.0.self_attn.k_proj.weight", vec![kv_heads * head_dim, hidden]);
        put("model.layers.0.self_attn.v_proj.weight", vec![kv_heads * head_dim, hidden]);
        put("model.layers.0.self_attn.o_proj.weight", vec![hidden, heads * head_dim]);
        match moe {
            None => {
                put("model.layers.0.mlp.gate_proj.weight", vec![inter, hidden]);
                put("model.layers.0.mlp.up_proj.weight", vec![inter, hidden]);
                put("model.layers.0.mlp.down_proj.weight", vec![hidden, inter]);
            }
            Some((experten, _top_k, breite)) => {
                // Namen wie in der echten index.json von Qwen3-30B-A3B,
                // dort nachgesehen: mlp.gate.weight als Router, dann
                // mlp.experts.<N>.{gate,up,down}_proj.weight.
                put("model.layers.0.mlp.gate.weight", vec![experten, hidden]);
                for e in 0..experten {
                    put(&format!("model.layers.0.mlp.experts.{e}.gate_proj.weight"),
                        vec![breite, hidden]);
                    put(&format!("model.layers.0.mlp.experts.{e}.up_proj.weight"),
                        vec![breite, hidden]);
                    put(&format!("model.layers.0.mlp.experts.{e}.down_proj.weight"),
                        vec![hidden, breite]);
                }
            }
        }

        if tor_und_geteilt {
            // Namen wie im echten Export: `mlp.shared_expert.*` und das
            // Tor `mlp.shared_expert_gate` mit genau einer Zeile.
            put("model.layers.0.mlp.shared_expert.gate_proj.weight", vec![inter, hidden]);
            put("model.layers.0.mlp.shared_expert.up_proj.weight", vec![inter, hidden]);
            put("model.layers.0.mlp.shared_expert.down_proj.weight", vec![hidden, inter]);
            put("model.layers.0.mlp.shared_expert_gate.weight", vec![1, hidden]);
        }

        if attention_bias {
            // Qwen2.5-Format: Bias je q/k/v_proj, Laenge = Ausgabe-Dimension
            // der Projektion (q: heads*head_dim, k/v: kv_heads*head_dim).
            //
            // Seit theta_v 0.13.0 (Fund 23) liegen Biases in int16 mit einer
            // Shifts-Datei je Element — strukturell identisch zum echten
            // Export, damit das Fixture nicht an einem Format testet, das
            // es in der Produktion nicht gibt (Projektkonvention).
            for (original_name, n) in [
                ("model.layers.0.self_attn.q_proj.bias", heads * head_dim),
                ("model.layers.0.self_attn.k_proj.bias", kv_heads * head_dim),
                ("model.layers.0.self_attn.v_proj.bias", kv_heads * head_dim),
            ] {
                let werte: Vec<i16> = (0..n).map(|i| ((i % 11) as i16) - 5).collect();
                let mut data = Vec::with_capacity(n * 2);
                for w in &werte {
                    data.extend_from_slice(&w.to_le_bytes());
                }
                let shifts: Vec<u8> = (0..n).map(|i| (i % 3) as u8).collect();
                let safe = original_name.replace('.', "_");
                let file = format!("{}.bin", safe);
                let shifts_file = format!("{}_shifts.bin", safe);
                fs::write(dir.join(&file), &data).expect("Bias schreiben");
                fs::write(dir.join(&shifts_file), &shifts).expect("Bias-Shifts schreiben");
                manifest.insert(safe, serde_json::json!({
                    "original_name": original_name,
                    "file": file,
                    "shape": [n],
                    "scale": -1.0,
                    "shift": -1,
                    "dtype": "int16",
                    "hash": sha256_hex(&data),
                    "shifts_file": shifts_file,
                    "shifts_hash": sha256_hex(&shifts),
                }));
            }
        }

        fs::write(dir.join("weights_manifest.json"), serde_json::to_string(&manifest).unwrap())
            .expect("weights_manifest.json schreiben");

        // LUTs
        let mut luts_manifest = serde_json::Map::new();
        let mut put_lut = |name: &str, values: Vec<i16>| {
            let raw = pack_i16_le(&values);
            let file = format!("{}.lut.bin", name);
            fs::write(dir.join(&file), &raw).expect("LUT schreiben");
            luts_manifest.insert(name.to_string(), lut_entry(&file, values.len(), &sha256_hex(&raw)));
        };
        // Ein Viertelkreis je Position, 2 048 Positionen: Die Tabelle
        // wiederholt sich alle vier Zeilen, und die Proben laufen ueber mehr
        // als ein Vorbereitungsfenster, ohne an die Kontextgrenze zu stossen.
        put_lut("cos", [256, 0, -256, 0].repeat(512));
        put_lut("sin", [0, 256, 0, -256].repeat(512));
        put_lut("exp", vec![256, 128, 64]);
        put_lut("silu", vec![-10, 0, 10, 20]);
        put_lut("rsqrt", vec![256, 181, 148]);
        // ⛔️ **Fund 428: seit theta_v 0.21.0 verlangt der Lader die
        //   Sigmoid-Tabelle, und diese Vorlage schrieb sie nicht.**
        //
        // Sechs Ladertests scheiterten daraufhin an „Fehlende
        // Lookup-Tabelle im Artefakt: sigmoid", darunter
        // `die_gebuendelten_logits_sind_die_tokenweisen`. **Genau die
        // haette die Funde 426 und 427 gefangen**, denn sie haelt den
        // gebuendelten Weg gegen den einzelnen.
        //
        // 📌 **Eine rote Probe prueft nichts.** Sie war richtig gebaut
        // und richtig gedacht; sie lief nur nicht mehr, und niemand
        // bemerkte, dass damit die Zusicherung weg war. Eine Zusage, die
        // nicht laeuft, ist keine.
        // ⛔️ **Eine Tabelle in echter Laenge, sonst ist das Tor eine
        //   Eins.**
        //
        // `sigmoid_nachschlagen` gibt **oberhalb** der Tabelle exakt
        // eins zurueck, und der Versatz kommt aus `theta_v`
        // (`input_range[0] = -8192`). Eine Vorlagentabelle mit vier
        // Eintraegen hat damit `oben = -8189`: **jedes** Torargument
        // liegt darueber, jedes Tor ist eins, und ein Tor, das eins ist,
        // ist keines.
        //
        // 📌 **Nachgewiesen und nicht vermutet:** Mit der kurzen Tabelle
        // blieb `die_gebuendelten_logits_sind_die_tokenweisen` gruen,
        // auch wenn man das Tor im gebuendelten Weg wieder entfernte.
        // **Eine Vorlage, deren Werte den geprueften Schritt zur
        // Identitaet machen, prueft ihn nicht**, und das sieht man ihr
        // nicht an: Sie ist gruen.
        {
            let n = 1usize << 14;
            let versatz = 8192.0f64;
            let ein = 512.0f64; // input_frac_bits 9
            let aus = 16384.0f64; // output_frac_bits 14
            let werte: Vec<i16> = (0..n)
                .map(|i| {
                    let x = (i as f64 - versatz) / ein;
                    (aus / (1.0 + (-x).exp())).round() as i16
                })
                .collect();
            put_lut("sigmoid", werte);
        }

        fs::write(dir.join("luts.json"), serde_json::to_string(&luts_manifest).unwrap())
            .expect("luts.json schreiben");

        // theta_v.json zuletzt schreiben: Version und Hashes muessen zu den
        // gerade geschriebenen Manifest-Dateien passen (Punkt 12.13).
        write_theta_v(dir);
    }

    /// **Macht aus der einzigen Ebene einer Vorlage eine Zustandsebene**,
    /// wie 30 der 40 Ebenen des 35B.
    ///
    /// ⚑ **Eine Ergaenzung und keine eigene Vorlage.** Sie setzt auf
    /// [`write_full_fixture_mit_tor`] auf und schreibt nur, was eine
    /// rekurrente Ebene zusaetzlich braucht: die Masse in
    /// `model_config.json`, die sieben Matrizen der Zustandsschicht, die
    /// beiden Werte je Wertkopf (`exp_A`, `dt_bias`) als int16 mit
    /// Skala je Element, fuenf Aktivierungsskalen und die beiden
    /// Tabellen des Zerfalls. Was die Vorlage darueber hinaus schreibt,
    /// etwa die Achtsamkeitsgewichte, liest der Lader fuer diese Ebene
    /// nicht.
    ///
    /// ⚠️ **Die Tabellen in echter Laenge und mit echtem Verlauf**, aus
    /// derselben Lehre wie bei der Sigmoid-Tabelle oben: Eine Tabelle,
    /// die den Zerfall zu eins oder null macht, macht aus der Rekurrenz
    /// eine Konstante, und eine Probe darueber prueft dann nichts.
    fn zustandsebene_einsetzen(dir: &Path) {
        let lies = |name: &str| -> serde_json::Value {
            serde_json::from_slice(&fs::read(dir.join(name)).expect(name)).expect(name)
        };
        let schreib = |name: &str, wert: &serde_json::Value| {
            fs::write(dir.join(name), serde_json::to_string(wert).unwrap()).expect(name);
        };
        let hidden = 4usize;
        let (k_koepfe, v_koepfe, k_dim, v_dim, kern) = (1usize, 2usize, 2usize, 2usize, 4usize);
        let (k_breite, v_breite) = (k_koepfe * k_dim, v_koepfe * v_dim);
        let kanaele = 2 * k_breite + v_breite;

        let mut konf = lies("model_config.json");
        konf["layer_types"] = serde_json::json!(["linear_attention"]);
        konf["linear_num_key_heads"] = serde_json::json!(k_koepfe);
        konf["linear_num_value_heads"] = serde_json::json!(v_koepfe);
        konf["linear_key_head_dim"] = serde_json::json!(k_dim);
        konf["linear_value_head_dim"] = serde_json::json!(v_dim);
        konf["linear_conv_kernel_dim"] = serde_json::json!(kern);
        konf["merkmale"].as_array_mut().expect("merkmale").push(serde_json::json!("zustandsschicht"));
        schreib("model_config.json", &konf);

        let mut manifest = lies("weights_manifest.json");
        let p = "model.layers.0.linear_attn";
        for (name, form) in [
            ("in_proj_qkv.weight", vec![kanaele, hidden]),
            ("in_proj_z.weight", vec![v_breite, hidden]),
            ("in_proj_a.weight", vec![v_koepfe, hidden]),
            ("in_proj_b.weight", vec![v_koepfe, hidden]),
            ("conv1d.weight", vec![kanaele, kern]),
            ("norm.weight", vec![v_dim]),
            ("out_proj.weight", vec![hidden, v_breite]),
        ] {
            let original = format!("{p}.{name}");
            let n: usize = form.iter().product();
            let daten: Vec<u8> = (0..n).map(|i| (i % 5) as u8).collect();
            let sicher = original.replace('.', "_");
            let datei = format!("{sicher}.bin");
            fs::write(dir.join(&datei), &daten).expect("Gewicht schreiben");
            manifest[&sicher] = serde_json::json!({
                "original_name": original, "file": datei, "shape": form,
                "scale": 1.0, "shift": 0, "dtype": "int8", "hash": sha256_hex(&daten),
            });
        }
        // `exp_A` um 1,5 bis 3, `dt_bias` um null, je Element eine Skala.
        for (name, werte, shifts) in [
            ("exp_A", vec![24i16, 48], vec![4u8, 4]),
            ("dt_bias", vec![-8i16, 5], vec![4u8, 3]),
        ] {
            let original = format!("{p}.{name}");
            let sicher = original.replace('.', "_");
            let daten: Vec<u8> = werte.iter().flat_map(|w| w.to_le_bytes()).collect();
            let (datei, schiebedatei) = (format!("{sicher}.bin"), format!("{sicher}_shifts.bin"));
            fs::write(dir.join(&datei), &daten).expect("Wert schreiben");
            fs::write(dir.join(&schiebedatei), &shifts).expect("Skalen schreiben");
            manifest[&sicher] = serde_json::json!({
                "original_name": original, "file": datei, "shape": [werte.len()],
                "scale": -1.0, "shift": -1, "dtype": "int16", "hash": sha256_hex(&daten),
                "shifts_file": schiebedatei, "shifts_hash": sha256_hex(&shifts),
            });
        }
        schreib("weights_manifest.json", &manifest);

        let mut skalen = lies("scales.json");
        for (name, eintrag) in [
            ("in_proj_qkv", scale_entry(4, 0.0625, 12.0)),
            ("in_proj_z", scale_entry(4, 0.0625, 12.0)),
            ("in_proj_a", scale_entry(5, 0.03125, 6.0)),
            ("in_proj_b", scale_entry(5, 0.03125, 6.0)),
            ("norm", scale_entry(5, 0.03125, 8.0)),
        ] {
            skalen[format!("{p}.{name}")] = eintrag;
        }
        schreib("scales.json", &skalen);

        // Die beiden Zerfallstabellen nach ihrer Formel in `theta_v`:
        // log(1 + exp(-x)) ueber |x| in [0, 32) bei 2^-8, Ausgang 2^-30;
        // exp(-d) ueber d in [0, 64) bei 2^-8, Ausgang 2^-28.
        let mut tabellen = lies("luts.json");
        for (name, n, aus, f) in [
            ("softplus_rest", 8192usize, 30u32, (|x: f64| (1.0 + (-x).exp()).ln()) as fn(f64) -> f64),
            ("zerfall_exp", 16384, 28, |d: f64| (-d).exp()),
        ] {
            let werte: Vec<i32> =
                (0..n).map(|i| (f(i as f64 / 256.0) * (1u64 << aus) as f64).round() as i32).collect();
            let roh: Vec<u8> = werte.iter().flat_map(|w| w.to_le_bytes()).collect();
            let datei = format!("{name}.lut.bin");
            fs::write(dir.join(&datei), &roh).expect("Tabelle schreiben");
            let mut eintrag = lut_entry(&datei, n, &sha256_hex(&roh));
            eintrag["dtype"] = serde_json::json!("int32");
            tabellen[name] = eintrag;
        }
        schreib("luts.json", &tabellen);
        write_theta_v(dir);
    }

    // --- Mixture-of-Experts (2026-08-25) ---

    /// Ein MoE-Artefakt laedt, und der Loader baut `Feedforward::Moe`
    /// mit allen Experten und der Router-Skala.
    ///
    /// **Der Test ersetzt keinen Lauf gegen das echte Modell**, aber er
    /// prueft genau die Stellen, an denen ein 57-GiB-Lauf sonst nach
    /// einer halben Stunde scheiterte: Namensschema, Expertenzahl,
    /// Formen, Router-Skala.
    #[test]
    fn ein_moe_artefakt_laedt_mit_allen_experten() {
        let dir = test_dir("moe-laden");
        write_full_fixture_mit(&dir, true, false, Some((6, 2, 3)));

        let model = load_model(&dir).expect("MoE-Artefakt muss laden");
        match &model.layers[0].ffn {
            crate::model::Feedforward::Moe(moe) => {
                assert_eq!(moe.experts.len(), 6, "alle sechs Experten geladen");
                assert_eq!(moe.top_k, 2);
                assert!(moe.norm_topk_prob);
                assert_eq!(moe.router.shape, vec![6, 4], "Router ist [experten, hidden]");
                assert_eq!(moe.experts[0].gate_proj.shape, vec![3, 4]);
                assert_eq!(moe.experts[5].down_proj.shape, vec![4, 3]);
                assert_eq!(moe.router_frac, 4, "die eigene Skala des Routers");
            }
            crate::model::Feedforward::Dense(_) => {
                panic!("bei num_experts > 0 muss der Loader eine MoE-Layer bauen")
            }
        }

        fs::remove_dir_all(&dir).ok();
    }

    /// **Die gebuendelte Vorbereitung rechnet dasselbe wie die
    /// tokenweise, dicht und als Expertengemisch.**
    ///
    /// 📌 **Diese Gegenprobe gab es bis zum 2026-09-11 nicht**, obwohl
    /// die gebuendelte Vorbereitung seit dem 2026-09-11 der Normalweg
    /// ist. **Ein Weg, den nichts gegen den anderen haelt, darf
    /// auseinanderlaufen, ohne dass es jemand merkt.**
    ///
    /// Geprueft wird die Ausgabe **und** der Zwischenzustand: Die
    /// Logits an der letzten Stelle haengen am KV-Speicher aller
    /// vorherigen Positionen, den die Vorbereitung gefuellt hat.
    /// **Die gebuendelten Logits sind Zeichen fuer Zeichen die
    /// tokenweisen.**
    ///
    /// # ⛔️ Warum diese Probe vor jeder Messung kommt
    ///
    /// `logits_stapel` ist fuer die Messwerkzeuge gebaut, und eine
    /// Messung ist nur so viel wert wie die Gleichheit ihres Pfades mit
    /// dem, der zertifiziert ist. **Weicht hier eine einzige Zahl ab,
    /// sind alle Perplexitaeten danach mit den frueheren
    /// unvergleichbar** und niemand saehe es an ihnen: Perplexitaet ist
    /// ein Mittelwert, und ein Mittelwert verzeiht eine kleine
    /// Abweichung an jeder Position.
    ///
    /// ⚑ **Verglichen wird jede Position und nicht nur die letzte.** Das
    /// Fixture hat eine Ebene; dort wirkt die Aufmerksamkeit eines
    /// vorbereiteten Tokens auf nichts anderes, und ein Lesefehler um
    /// eine Position bliebe an der letzten Position unentdeckt.
    /// Dieselbe Lehre wie bei Fund 366.
    ///
    /// ⚑ **Und ueber die Fenstergrenze hinweg.** `logits_stapel`
    /// zerlegt lange Folgen in Fenster; eine Position, die am Anfang
    /// eines zweiten Fensters falsch gezaehlt wuerde, kaeme in einer
    /// kurzen Folge nie vor.
    #[test]
    fn die_gebuendelten_logits_sind_die_tokenweisen() {
        // ⛔️ **Die dritte Vorlage ist die, die gefehlt hat** (Funde 426
        //   und 427): Tor am Ausgang der Achtsamkeit und geteilter
        //   Experte. Ohne sie lief diese Probe gruen, waehrend der
        //   gebuendelte Weg beide Bauteile schlicht nicht kannte.
        //
        // ⛔️ **Und die vierte die Zustandsebene** (2026-09-25). Seit dem
        //   Tag rechnet die Vorbereitung das Expertengemisch hinter einer
        //   Rekurrenz gebuendelt, und bis dahin hielt keine Vorlage eine
        //   rekurrente Ebene gegen den tokenweisen Weg. Die Vorlage ist
        //   die des 35B im Kleinen: Zustandsebene, Gemisch, geteilter
        //   Experte.
        for (name, moe, tor, zustand) in [
            ("logits-dicht", None, false, false),
            ("logits-moe", Some((6usize, 2usize, 3usize)), false, false),
            ("logits-tor-geteilt", Some((6usize, 2usize, 3usize)), true, false),
            ("logits-zustand", Some((6usize, 2usize, 3usize)), true, true),
        ] {
            let dir = test_dir(name);
            write_full_fixture_mit_tor(&dir, true, false, moe, tor);
            if zustand {
                zustandsebene_einsetzen(&dir);
            }
            gewichte_verrauschen(&dir, 0x5eed_0384);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");
            // 📌 Die Vorlage muss auch wirklich rekurrent laden: Faellt
            // `layer_types` weg, wird die Ebene still achtsam, und die
            // Probe waere wieder die dritte.
            assert_eq!(model.layers[0].ist_rekurrent(), zustand, "{name}: falsche Art der Ebene");

            // ⚑ **Laenger als ein Fenster**, damit die Fenstergrenze
            // mitgeprueft wird. Der Wortschatz des Fixtures ist drei
            // Eintraege gross.
            let n = crate::model::VORBEREITUNGSFENSTER + 7;
            let ids: Vec<usize> = (0..n).map(|i| i % 3).collect();

            let mut gebuendelt =
                crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
            let a = model.logits_stapel(&ids, 0, &mut gebuendelt);
            assert_eq!(a.len(), ids.len(), "{name}: nicht je Position ein Satz Logits");

            let mut einzeln =
                crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
            for (pos, id) in ids.iter().enumerate() {
                let b = model.forward_token(*id, pos, &mut einzeln);
                assert_eq!(
                    a[pos], b,
                    "{name}: Logits an Position {pos} weichen ab (Fenster {})",
                    pos / crate::model::VORBEREITUNGSFENSTER
                );
            }
            // Fund 653: Diese vier blieben im Temp liegen; alle anderen
            // Proben hier raeumen ab.
            let _ = fs::remove_dir_all(&dir);
        }
    }

    /// ⛔️ **Fund 508 geschlossen: Der Trainingspfad rechnet Tor und
    /// Teildrehung Wert fuer Wert wie die Inferenz** (T3b). Bis zum
    /// 2026-10-02 wies er beides ab; jetzt muss sein Vorwaertspass den
    /// Strom jedes Tokens so liefern wie `durch_die_ebenen`, dicht und im
    /// Gemisch, je Bauteil allein und beide zusammen.
    #[test]
    fn der_trainingspfad_rechnet_tor_und_teildrehung_wie_die_inferenz() {
        use crate::shardtraining::{vorwaerts, Shardgewichte, Shardvorgaben};
        let gemisch = Some((6usize, 2usize, 3usize));
        struct Fall {
            name: &'static str,
            moe: Option<(usize, usize, usize)>,
            tor: bool,
            kopf: (usize, usize, usize),
        }
        let faelle = [
            Fall { name: "t3b-tor-dicht", moe: None, tor: true, kopf: (2, 2, 0) },
            Fall { name: "t3b-teil-dicht", moe: None, tor: false, kopf: (2, 4, 2) },
            Fall { name: "t3b-beides-dicht", moe: None, tor: true, kopf: (2, 4, 2) },
            Fall { name: "t3b-teil-gemisch", moe: gemisch, tor: false, kopf: (2, 4, 2) },
        ];
        for Fall { name, moe, tor, kopf } in faelle {
            let dir = test_dir(name);
            write_full_fixture_ganz(&dir, true, false, moe, tor, kopf);
            gewichte_verrauschen(&dir, 0x5eed_0508);
            skalen_je_kanal_streuen(&dir);
            let m = load_model(&dir).expect("Artefakt muss laden");
            assert_eq!(m.achtsamkeit_mit_tor, tor, "{name}: Tor");
            assert_eq!(m.drehbreite, if kopf.2 == 0 { kopf.1 } else { kopf.2 }, "{name}: Drehbreite");
            let folge: Vec<usize> = (0..23).map(|i| (i * 7 + i / 3) % 3).collect();
            let strom: Vec<Vec<i16>> = folge.iter().map(|t| m.embed_token(*t)).collect();
            let mut g = Shardgewichte::aus_modell(&m, 0, m.num_layers).expect("trainierbar");
            let vg = Shardvorgaben { von: 0, bis: m.num_layers, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
            let training = vorwaerts(&m, &mut g, &vg, &strom).expect("vorwaerts").ausgang;
            let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
            let inferenz: Vec<Vec<i16>> =
                folge.iter().enumerate().map(|(p, t)| m.durch_die_ebenen(*t, p, &mut cache)).collect();
            assert_eq!(training, inferenz, "{name}: Training und Inferenz rechnen verschieden");
            fs::remove_dir_all(&dir).ok();
        }

        // ⚑ **Das Tor auch im Gemisch.** Die Vorlage koppelt Tor und
        //   geteilten Experten; den traegt der Trainingspfad nicht (Fund 516,
        //   dort abgewiesen). Ohne ihn, auf beiden Seiten, bleibt das Tor.
        let dir = test_dir("t3b-tor-gemisch");
        write_full_fixture_ganz(&dir, true, false, gemisch, true, (2, 4, 2));
        gewichte_verrauschen(&dir, 0x5eed_0508);
        skalen_je_kanal_streuen(&dir);
        let mut m = load_model(&dir).expect("Artefakt muss laden");
        for ebene in m.layers.iter_mut() {
            if let crate::model::Feedforward::Moe(moe) = &mut ebene.ffn {
                moe.geteilter_experte = None;
            }
        }
        let folge: Vec<usize> = (0..23).map(|i| (i * 7 + i / 3) % 3).collect();
        let strom: Vec<Vec<i16>> = folge.iter().map(|t| m.embed_token(*t)).collect();
        let mut g = Shardgewichte::aus_modell(&m, 0, m.num_layers).expect("trainierbar");
        let vg = Shardvorgaben { von: 0, bis: m.num_layers, schritt: 0, lr_zaehler: 1, lr_nenner: 64 };
        let training = vorwaerts(&m, &mut g, &vg, &strom).expect("vorwaerts").ausgang;
        let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
        let inferenz: Vec<Vec<i16>> =
            folge.iter().enumerate().map(|(p, t)| m.durch_die_ebenen(*t, p, &mut cache)).collect();
        assert_eq!(training, inferenz, "Tor und Teildrehung im Gemisch: Training und Inferenz rechnen verschieden");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⛔️ **Fund 516 geschlossen: Der geteilte Experte rechnet im Training
    /// wie in der Inferenz**, vorwaerts Wert fuer Wert, an der Vorlage mit
    /// Gemisch, Tor, Teildrehung und geteiltem Experten (also allem, was eine
    /// Achtsamkeitsebene des 35B traegt). Bis zum 2026-10-02 wich der Strom
    /// hier an jeder Position ab.
    ///
    /// ⚑ **Und rueckwaerts kommt er an**: Nach einem Schritt hat sich jede
    /// seiner vier Matrizen bewegt, und ueber einige Schritte sinkt der
    /// Abstand zu einem Ziel.
    #[test]
    fn der_geteilte_experte_rechnet_im_training_wie_in_der_inferenz() {
        use crate::shardtraining::{rueckwaerts, vorwaerts, Ebenenstand, Shardgewichte, Shardvorgaben};
        let dir = test_dir("t3b-geteilt");
        write_full_fixture_ganz(&dir, true, false, Some((6, 2, 3)), true, (2, 4, 2));
        gewichte_verrauschen(&dir, 0x5eed_0516);
        // ⚑ **Feinere Residualskalen als `skalen_je_kanal_streuen`**: Der
        //   Rueckweg der gerouteten Experten verlangt einen Bus von mindestens
        //   sechs Bruchstellen (Fund 79), die gestreuten liegen bei drei bis
        //   sechs. Je Kanal verschieden bleiben sie trotzdem.
        {
            let pfad = dir.join("scales.json");
            let mut skalen: serde_json::Value = serde_json::from_slice(&fs::read(&pfad).expect("lesen")).expect("parsen");
            for (name, shifts) in [
                ("model.layers.0.input_layernorm.input", [12i64, 10, 13, 11]),
                ("model.layers.0.post_attention_layernorm.input", [9, 8, 10, 9]),
                ("model.norm.input", [8, 10, 9, 8]),
            ] {
                skalen[name]["shifts"] = serde_json::json!(shifts);
            }
            fs::write(&pfad, serde_json::to_string(&skalen).unwrap()).expect("schreiben");
            write_theta_v(&dir);
        }
        let m = load_model(&dir).expect("Artefakt muss laden");
        let crate::model::Feedforward::Moe(moe) = &m.layers[0].ffn else { panic!("die Vorlage hat ein Gemisch") };
        assert!(moe.geteilter_experte.is_some(), "die Vorlage hat einen geteilten Experten");
        let folge: Vec<usize> = (0..23).map(|i| (i * 7 + i / 3) % 3).collect();
        let strom: Vec<Vec<i16>> = folge.iter().map(|t| m.embed_token(*t)).collect();
        let mut g = Shardgewichte::aus_modell(&m, 0, m.num_layers).expect("trainierbar");
        // ⚑ **Nenner 256, gemessen und nicht geraten** (2026-10-02): Bei 16
        //   und 64 springt der Lauf auf dieser kleinen Vorlage ueber das Tal,
        //   **mit und ohne** geteilten Experten gleichermassen; bei 256 und
        //   1 024 sinkt der Abstand in beiden Faellen.
        let vg = |s: u64| Shardvorgaben { von: 0, bis: m.num_layers, schritt: s, lr_zaehler: 1, lr_nenner: 256 };

        // Vorwaerts wie die Inferenz.
        let training = vorwaerts(&m, &mut g, &vg(0), &strom).expect("vorwaerts").ausgang;
        let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
        let inferenz: Vec<Vec<i16>> =
            folge.iter().enumerate().map(|(p, t)| m.durch_die_ebenen(*t, p, &mut cache)).collect();
        assert_eq!(training, inferenz, "Training und Inferenz rechnen verschieden");

        // Rueckwaerts: ein Ziel, ein Abstand, einige Schritte.
        let ziel: Vec<Vec<i16>> = (0..folge.len()).map(|p| (0..m.hidden_size).map(|i| ((p + 2 * i) % 5) as i16 * 40 - 80).collect()).collect();
        let abstand = |y: &[Vec<i16>]| -> i64 {
            y.iter().zip(&ziel).flat_map(|(a, b)| a.iter().zip(b).map(|(x, z)| (i64::from(*x) - i64::from(*z)).pow(2))).sum()
        };
        let geteilt_vorher = match &g.master[0] {
            Ebenenstand::Gemisch { geteilt: Some(gm), .. } => gm.clone(),
            _ => panic!("der Stand traegt den geteilten Experten nicht"),
        };
        let l0 = abstand(&training);
        let mut l = l0;
        for s in 0..6u64 {
            let ms = vorwaerts(&m, &mut g, &vg(s), &strom).expect("vorwaerts");
            l = abstand(&ms.ausgang);
            let g_aus: Vec<Vec<i32>> = ms
                .ausgang
                .iter()
                .zip(&ziel)
                .map(|(a, b)| a.iter().zip(b).map(|(x, z)| 2 * (i32::from(*x) - i32::from(*z))).collect())
                .collect();
            rueckwaerts(&m, &mut g, &vg(s), &ms, &g_aus).expect("rueckwaerts");
            if s == 0 {
                let Ebenenstand::Gemisch { geteilt: Some(gm), .. } = &g.master[0] else { unreachable!() };
                for (n, (vor, nach)) in geteilt_vorher.iter().zip(gm.iter()).enumerate() {
                    assert_ne!(vor, nach, "Matrix {n} des geteilten Experten hat sich nicht bewegt");
                }
            }
        }
        assert!(l < l0, "der Abstand sank nicht: {l0} vorher, {l} nach fuenf Schritten");
        fs::remove_dir_all(&dir).ok();
    }

    /// ⛔️ **Fund 515: Der gruppierte Gemischweg bleibt geprueft.** Seit
    /// kleine Buendel Token fuer Token rechnen, laeuft
    /// `die_gebuendelte_vorbereitung_rechnet_dasselbe` (sieben Token) nicht
    /// mehr durch die Gruppierung. Hier wird sie direkt gegen den Einzelweg
    /// gehalten, fuer jede Buendelgroesse von 1 bis 20, mit und ohne
    /// geteilten Experten.
    #[test]
    fn das_gruppierte_gemisch_ist_das_tokenweise() {
        for (name, tor) in [("gruppiert-moe", false), ("gruppiert-geteilt", true)] {
            let dir = test_dir(name);
            write_full_fixture_mit_tor(&dir, true, false, Some((6usize, 2usize, 3usize)), tor);
            gewichte_verrauschen(&dir, 0x5eed_0515);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");
            let layer = &model.layers[0];
            let crate::model::Feedforward::Moe(moe) = &layer.ffn else {
                panic!("{name}: die Vorlage hat kein Gemisch");
            };
            let sc = &layer.scales;
            let acc = sc.residual_mid_frac.clone();
            let breite = model.hidden_size;
            for n in 1..=20usize {
                let eingaben: Vec<Vec<i16>> = (0..n)
                    .map(|b| (0..breite).map(|i| ((b * 37 + i * 11) % 61) as i16 * 97 - 2900).collect())
                    .collect();
                let normen: Vec<&[i16]> = eingaben.iter().map(Vec::as_slice).collect();
                let _ = moe.wahl.abholen();
                let gruppiert = model.moe_gruppiert(moe, &normen, sc, &model.config, &acc);
                let wahl_gruppiert = moe.wahl.abholen();
                for (b, x) in normen.iter().enumerate() {
                    let einzeln = model.moe_vorwaerts(moe, x, sc, &model.config, &acc, None, 0, None);
                    assert_eq!(gruppiert[b], einzeln, "{name}: {n} Token, Token {b}");
                }
                // ⚑ **Beide Wege zaehlen dieselbe Wahl**, je Token `top_k`.
                let wahl_einzeln = moe.wahl.abholen();
                assert_eq!(wahl_gruppiert, wahl_einzeln, "{name}: {n} Token zaehlen verschieden");
                assert_eq!(wahl_einzeln.iter().sum::<u32>() as usize, n * moe.top_k, "{name}: {n} Token");
            }
            fs::remove_dir_all(&dir).ok();
        }
    }

    /// ⚑ **Rechnen, waehrend geladen wird, rechnet dasselbe**: die Haelfte
    /// der Experten zuerst, die andere danach, gemischt in der Reihenfolge
    /// der Wahl, Bit fuer Bit wie in einem Durchgang; mit und ohne geteilten
    /// Experten. Gegenprobe: vertauschte Haelften werden rot. ⚠️ Die Vorlage
    /// waehlt 2 von 6 Experten, jede Haelfte hat also einen; eine falsche
    /// Reihenfolge **innerhalb** einer Haelfte faellt hier nicht auf.
    #[test]
    fn das_geteilte_gemisch_ist_das_ungeteilte() {
        for (name, tor) in [("geteilt-moe", false), ("geteilt-geteilt", true)] {
            let dir = test_dir(name);
            write_full_fixture_mit_tor(&dir, true, false, Some((6usize, 2usize, 3usize)), tor);
            gewichte_verrauschen(&dir, 0x5eed_1015);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");
            let layer = &model.layers[0];
            let crate::model::Feedforward::Moe(moe) = &layer.ffn else {
                panic!("{name}: die Vorlage hat kein Gemisch");
            };
            let sc = &layer.scales;
            let acc = sc.residual_mid_frac.clone();
            for b in 0..12usize {
                let x: Vec<i16> = (0..model.hidden_size).map(|i| ((b * 41 + i * 13) % 59) as i16 * 101 - 2900).collect();
                let ganz = model.moe_vorwaerts(moe, &x, sc, &model.config, &acc, None, 0, None);
                crate::model::TEILUNG_ERZWINGEN.with(|t| t.set(true));
                let geteilt = model.moe_vorwaerts(moe, &x, sc, &model.config, &acc, None, 0, None);
                crate::model::TEILUNG_ERZWINGEN.with(|t| t.set(false));
                assert_eq!(ganz, geteilt, "{name}: Eingabe {b}");
            }
            fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn die_gebuendelte_vorbereitung_rechnet_dasselbe() {
        for (name, moe) in [("stapel-dicht", None), ("stapel-moe", Some((6usize, 2usize, 3usize)))]
        {
            let dir = test_dir(name);
            write_full_fixture_mit(&dir, true, false, moe);
            gewichte_verrauschen(&dir, 0x5eed_0366);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");

            // Der Wortschatz des Fixtures ist drei Eintraege gross.
            let ids: Vec<usize> = vec![0, 1, 2, 1, 0, 2, 2, 0];
            let letzte = ids.len() - 1;

            let mut gebuendelt = crate::kv_cache::KVCache::new(
                model.num_layers,
                model.num_kv_heads,
            );
            let zustaende = model.vorbereiten_stapel(&ids[..letzte], 0, &mut gebuendelt);
            let a = model.forward_token(ids[letzte], letzte, &mut gebuendelt);

            let mut einzeln = crate::kv_cache::KVCache::new(
                model.num_layers,
                model.num_kv_heads,
            );
            let mut b = Vec::new();
            for (pos, id) in ids.iter().enumerate() {
                if pos < letzte {
                    // 📌 **Der Strom jedes vorbereiteten Tokens**, nicht
                    // nur die Logits danach (nachgetragen mit Fund 366).
                    // Das Fixture hat eine Ebene; dort wirkt die
                    // Aufmerksamkeit eines vorbereiteten Tokens auf nichts
                    // anderes, und eine Aufmerksamkeit, die eine Position
                    // zu weit las, blieb gemessen unentdeckt.
                    let erwartet = model.durch_die_ebenen(*id, pos, &mut einzeln);
                    assert_eq!(zustaende[pos], erwartet, "{name}: Strom von Token {pos} weicht ab");
                } else {
                    b = model.forward_token(*id, pos, &mut einzeln);
                }
            }

            assert_eq!(a, b, "{name}: gebuendelt und tokenweise weichen ab");

            // 📌 **Und der Zwischenspeicher selbst** (nachgetragen mit
            // Fund 366). Ueber die Logits allein blieb dieser Test gruen,
            // als die Aufmerksamkeit jedes Tokens ausser dem ersten eine
            // Position zu weit rechnete: Das Fixture ist dafuer zu klein.
            for ebene in 0..model.num_layers {
                for kopf in 0..model.num_kv_heads {
                    assert_eq!(
                        gebuendelt.read_scheiben(ebene, kopf, ids.len()),
                        einzeln.read_scheiben(ebene, kopf, ids.len()),
                        "{name}: KV-Speicher in Ebene {ebene}, Kopf {kopf}"
                    );
                }
            }

            // ⚠️ **Fuer ein Gemisch vergleicht dieser Test zwei Wege,
            // die derselbe sind**: `ebene_mlp_stapel` gibt dort `None`
            // zurueck und faellt auf den tokenweisen Weg zurueck. Das
            // ist seit Fund 335 eine **gemessene Entscheidung** und
            // kein Versehen; die Begruendung steht dort. Der Test haelt
            // die dichte Buendelung und deckt beim Gemisch ab, dass der
            // Rueckfallweg selbst stimmt.

            fs::remove_dir_all(&dir).ok();
        }
    }

    /// **Ersetzt die int8-Gewichte eines Fixtures durch Zufallszahlen**
    /// und zieht Manifest und θ_v nach.
    ///
    /// 📌 **Warum** (Fund 366): Die Gewichte des Fixtures sind `i % 7`,
    /// und darauf ist die Aufmerksamkeit so gleichfoermig, dass eine, die
    /// eine Position zu weit las, dieselben Zahlen lieferte. Gemessen am
    /// 2026-09-14: Die Pruefung der Vorbereitung blieb gruen, der
    /// Konformitaetslauf am echten Modell nicht. Mit Zufallsgewichten
    /// faellt es auch ohne Artefakt auf, also auch in der CI.
    fn gewichte_verrauschen(dir: &Path, saat: u64) {
        let pfad = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(&fs::read(&pfad).expect("Manifest lesen")).expect("Manifest parsen");
        let mut s = saat | 1;
        for eintrag in manifest.values_mut() {
            if eintrag["dtype"] != "int8" {
                continue;
            }
            let datei = dir.join(eintrag["file"].as_str().expect("Dateiname"));
            let n = fs::read(&datei).expect("Gewicht lesen").len();
            let daten: Vec<u8> = (0..n)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 7;
                    s ^= s << 17;
                    // -127..=127, wie ein symmetrisch quantisiertes Gewicht
                    ((s % 255) as i16 - 127) as i8 as u8
                })
                .collect();
            fs::write(&datei, &daten).expect("Gewicht schreiben");
            eintrag["hash"] = serde_json::json!(sha256_hex(&daten));
            // ⚑ **Shift vier, gemessen und nicht geschaetzt** (Fund 371). Mit
            // Shift null und eins saettigten die Ausgaben der Experten bei
            // ±32 767, mit sieben waren sie null; in beiden Faellen blieb ein
            // Fehler in der Ausgangsskala unsichtbar. Bei vier liegen sie
            // zwischen −221 und 185.
            eintrag["shift"] = serde_json::json!(4);
            eintrag["scale"] = serde_json::json!(1.0 / 16.0);
        }
        fs::write(&pfad, serde_json::to_string(&manifest).unwrap()).expect("Manifest schreiben");
        write_theta_v(dir);
    }

    /// **Gibt den Segmenten des Residualstroms verschiedene Skalen je
    /// Kanal** und zieht θ_v nach.
    ///
    /// 📌 **Warum** (Fund 371): Die Skalen des Fixtures sind je Segment eine
    /// Zahl. Eine gruppierte Gemischebene, die ihre Ausgabe mit der Skala
    /// des ersten Kanals statt der je Kanal rechnete, blieb darauf gemessen
    /// gruen. Echte Artefakte tragen je Kanal verschiedene Skalen (Fund 20).
    fn skalen_je_kanal_streuen(dir: &Path) {
        let pfad = dir.join("scales.json");
        let mut skalen: serde_json::Value =
            serde_json::from_slice(&fs::read(&pfad).expect("scales.json lesen")).expect("scales.json parsen");
        for (name, shifts) in [
            ("model.layers.0.input_layernorm.input", [12i64, 10, 13, 11]),
            ("model.layers.0.post_attention_layernorm.input", [5, 3, 6, 4]),
            ("model.norm.input", [4, 6, 3, 5]),
        ] {
            skalen[name]["shifts"] = serde_json::json!(shifts);
        }
        fs::write(&pfad, serde_json::to_string(&skalen).unwrap()).expect("scales.json schreiben");
        write_theta_v(dir);
    }

    /// **Die Vorbereitung eines ganzen Prompts rechnet dasselbe wie Token
    /// fuer Token, ueber Fenstergrenzen hinweg** (Fund 366).
    ///
    /// ⚑ **Geprueft wird der Weg, den die Erzeugung jetzt nimmt**, und
    /// zwar laenger als zwei Fenster: Genau an der Grenze beginnt ein
    /// neuer Stapel bei einer Position, die nicht null ist. Dazu die
    /// Raender, die die alte Schleife still richtig machte: ein leerer
    /// Prompt gibt lauter Nullen, ein Token geht allein durch den Kopf.
    #[test]
    fn die_vorbereitung_eines_prompts_rechnet_dasselbe_ueber_fenstergrenzen() {
        use crate::model::VORBEREITUNGSFENSTER;
        for (name, moe) in [("prompt-dicht", None), ("prompt-moe", Some((6usize, 2usize, 3usize)))] {
            let dir = test_dir(name);
            write_full_fixture_mit(&dir, true, false, moe);
            gewichte_verrauschen(&dir, 0x5eed_0367);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");

            let laenge = 2 * VORBEREITUNGSFENSTER + 3;
            let ids: Vec<usize> = (0..laenge).map(|i| (i * 7 + i / 5) % 3).collect();

            // Der Strom jedes Tokens ueber alle Fenster, gegen den
            // tokenweisen Weg; Begruendung beim Test oben.
            {
                let mut gebuendelt = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
                let mut einzeln = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
                for (f, fenster) in ids.chunks(VORBEREITUNGSFENSTER).enumerate() {
                    let anfang = f * VORBEREITUNGSFENSTER;
                    let zustaende = model.vorbereiten_stapel(fenster, anfang, &mut gebuendelt);
                    for (i, id) in fenster.iter().enumerate() {
                        let erwartet = model.durch_die_ebenen(*id, anfang + i, &mut einzeln);
                        assert_eq!(zustaende[i], erwartet, "{name}: Strom von Token {} weicht ab", anfang + i);
                    }
                }
            }

            for n in [0usize, 1, 2, VORBEREITUNGSFENSTER, VORBEREITUNGSFENSTER + 1, laenge] {
                let mut gebuendelt = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
                let a = model.prompt_vorbereiten(&ids[..n], &mut gebuendelt);

                let mut einzeln = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
                let mut b = vec![0i32; model.vocab_size];
                for (pos, id) in ids[..n].iter().enumerate() {
                    b = model.forward_token(*id, pos, &mut einzeln);
                }
                assert_eq!(a, b, "{name}: {n} Token, gebuendelt und tokenweise weichen ab");

                // 📌 **Der Zwischenspeicher wird Eintrag fuer Eintrag
                // verglichen, nicht nur ueber die Logits.** Das Fixture ist
                // so klein, dass seine Logits eine um eins verschobene
                // Fensterposition nicht zeigen; gemessen am 2026-09-14 mit
                // genau dieser Verschiebung, der Test blieb gruen. Die
                // Schluessel tragen die Drehung ihrer Position und stehen
                // unter ihrer Position im Speicher, dort faellt es auf.
                for ebene in 0..model.num_layers {
                    for kopf in 0..model.num_kv_heads {
                        assert_eq!(
                            gebuendelt.read_scheiben(ebene, kopf, laenge),
                            einzeln.read_scheiben(ebene, kopf, laenge),
                            "{name}: {n} Token, KV-Speicher in Ebene {ebene}, Kopf {kopf}"
                        );
                    }
                }

                // Der Zwischenspeicher muss danach derselbe sein, sonst
                // stimmt erst der naechste Schritt nicht mehr.
                if n > 0 {
                    let naechster = (n * 5) % 3;
                    assert_eq!(
                        model.forward_token(naechster, n, &mut gebuendelt),
                        model.forward_token(naechster, n, &mut einzeln),
                        "{name}: {n} Token, der Schritt danach weicht ab"
                    );
                }
            }

            fs::remove_dir_all(&dir).ok();
        }
    }

    /// **An der Kontextgrenze haelt die Erzeugung an, und nichts bricht
    /// still um** (Fund 368).
    ///
    /// Die Grenze ist das Kleinere aus `max_context` und den Zeilen der
    /// RoPE-Tabelle. Geprueft wird beides: eine Erzeugung, die ueber die Grenze
    /// wollte, ein Vorwaertspass an der Grenze und ein Prompt darueber.
    #[test]
    fn an_der_kontextgrenze_haelt_die_erzeugung_an() {
        use crate::generate::{dekodieren_fortgesetzt, dekodieren_mit_digest, Erzeugung, Fortsetzung};
        use crate::kv_cache::KVCache;
        let dir = test_dir("kontextgrenze");
        write_full_fixture_mit(&dir, true, false, None);
        let mut konf: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("model_config.json")).expect("lesen")).expect("parsen");
        konf["max_context"] = serde_json::json!(64);
        write_model_config(&dir, &konf);
        let model = load_model(&dir).expect("Artefakt muss laden");
        assert_eq!(model.kontextgrenze(), 64, "max_context ist kleiner als die Tabelle");

        let prompt: Vec<usize> = (0..60).map(|i| i % 3).collect();
        let lauf = Erzeugung { max_new_tokens: 10, seed: 1, greedy: true, halt: &[], denkgrenze: None, abbruch: None, ziehen: None, gesperrt: &[] };
        let mut speicher = Fortsetzung::neu(&model);
        let (aus, w) = dekodieren_fortgesetzt(&model, &prompt, &lauf, &mut speicher, &mut |_| {});
        assert_eq!(aus.len(), 5, "Positionen 60 bis 63 werden gerechnet, das Token fuer 64 nur ausgegeben");
        assert!(w.kontext_voll);
        assert_eq!(speicher.laenge(), 64);
        let (digest_aus, _) = dekodieren_mit_digest(&model, &prompt, 10, 1, true);
        assert_eq!(digest_aus, aus, "der Konformitaetspfad haelt an derselben Stelle");

        let (kurz, w) = dekodieren_fortgesetzt(&model, &prompt[..40], &lauf, &mut Fortsetzung::neu(&model), &mut |_| {});
        assert_eq!((kurz.len(), w.kontext_voll), (10, false));

        let voll: Vec<usize> = (0..64).map(|i| i % 3).collect();
        let mut cache = KVCache::new(model.num_layers, model.num_kv_heads);
        model.prompt_vorbereiten(&voll, &mut cache);
        let hinter = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            model.forward_token(0, 64, &mut cache);
        }));
        assert!(hinter.is_err(), "Position 64 darf nicht auf Position 0 umbrechen");
        let zu_lang: Vec<usize> = (0..65).map(|i| i % 3).collect();
        let zu_lang_ergebnis = std::panic::catch_unwind(|| {
            model.prompt_vorbereiten(&zu_lang, &mut KVCache::new(model.num_layers, model.num_kv_heads));
        });
        assert!(zu_lang_ergebnis.is_err(), "ein Prompt ueber der Grenze ist ein Fehler des Aufrufers");
        fs::remove_dir_all(&dir).ok();
    }

    /// **Eine fortgesetzte Erzeugung rechnet dasselbe wie eine frische**
    /// (Fund 372): verlaengerter Prompt, Prompt mit frueherer Abweichung,
    /// derselbe Prompt noch einmal, dicht und als Gemisch.
    ///
    /// Verglichen werden die erzeugten Token, jeder Eintrag des
    /// KV-Speichers und die Logits eines weiteren Schritts; auf
    /// Zufallsgewichten, weil das Fixture sonst Fehler glaettet (Fund 366).
    #[test]
    fn fortgesetzt_ist_dasselbe_wie_frisch() {
        use crate::generate::{dekodieren_fortgesetzt, Erzeugung, Fortsetzung};
        for (name, moe) in [("fort-dicht", None), ("fort-moe", Some((6usize, 2usize, 3usize)))] {
            let dir = test_dir(name);
            write_full_fixture_mit(&dir, true, false, moe);
            gewichte_verrauschen(&dir, 0x5eed_0372);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");
            let lauf = Erzeugung { max_new_tokens: 5, seed: 7, greedy: true, halt: &[], denkgrenze: None, abbruch: None, ziehen: None, gesperrt: &[] };

            let a: Vec<usize> = (0..40).map(|i| (i * 5 + i / 3) % 3).collect();
            let mut speicher = Fortsetzung::neu(&model);
            let (aus_a, _) = dekodieren_fortgesetzt(&model, &a, &lauf, &mut speicher, &mut |_| {});
            let mut b = a.clone();
            b.extend(&aus_a);
            b.extend([2, 0, 1, 1, 2, 0, 0]);
            let mut c = a[..17].to_vec();
            c.extend([1, 1, 1, 0, 2]);
            let d = c.clone();

            for (fall, prompt, erwartet_wieder) in [("verlaengert", &b, Some(a.len() + aus_a.len())), ("abweichend", &c, Some(17)), ("gleich", &d, Some(d.len() - 1))] {
                let (fort, w) = dekodieren_fortgesetzt(&model, prompt, &lauf, &mut speicher, &mut |_| {});
                let mut frisch = Fortsetzung::neu(&model);
                let (neu, _) = dekodieren_fortgesetzt(&model, prompt, &lauf, &mut frisch, &mut |_| {});
                assert_eq!(fort, neu, "{name}/{fall}: Token");
                if let Some(e) = erwartet_wieder {
                    assert_eq!(w.wiederverwendet, e, "{name}/{fall}: wiederverwendet");
                }
                assert_eq!(speicher.token, frisch.token, "{name}/{fall}: Tokenfolge im Speicher");
                let laenge = speicher.token.len();
                for ebene in 0..model.num_layers {
                    for kopf in 0..model.num_kv_heads {
                        assert_eq!(
                            speicher.cache.read_scheiben(ebene, kopf, laenge),
                            frisch.cache.read_scheiben(ebene, kopf, laenge),
                            "{name}/{fall}: KV-Speicher Ebene {ebene} Kopf {kopf}"
                        );
                    }
                }
                let t = prompt[0];
                assert_eq!(
                    model.forward_token(t, laenge, &mut speicher.cache),
                    model.forward_token(t, laenge, &mut frisch.cache),
                    "{name}/{fall}: Logits des naechsten Schritts"
                );
                // ⚑ **Den Rueckgabewert pruefen, nicht wegwerfen.** Er
                //   sagt, wie weit wirklich gekuerzt wurde, und bei
                //   rekurrenten Ebenen ist das null (der Zustand laesst
                //   sich nicht auf eine Laenge zurueckdrehen). Die
                //   Vorlagen dieser Probe haben keine, also muss er
                //   `laenge` sein; ein `let _` haette genau die Aussage
                //   verschluckt, fuer die `#[must_use]` dort steht.
                assert_eq!(
                    speicher.cache.kuerzen(laenge),
                    laenge,
                    "{name}/{fall}: Kuerzen erreichte eine andere Laenge"
                );
            }
            fs::remove_dir_all(&dir).ok();
        }
    }

    /// ⛔️ **Vermutungen aendern nichts** (`crate::lookahead`): Mit
    /// Vermutungen aus dem Text erzeugt jede Vorlage Token fuer Token
    /// dasselbe wie ohne, in jeder Auswahl (gierig, nach theta_v, nach
    /// Temperatur und Top-k), mit und ohne Haltemarke, ueber mehrere
    /// Aufrufe am selben Speicher; danach stehen dieselben Token, dieselben
    /// KV-Eintraege und derselbe Zustand im Speicher.
    ///
    /// ⚑ **Beide Wege muessen vorkommen**, sonst prueft die Probe nur einen:
    /// Angenommen wird etwas, und abgelehnt wird etwas, auch an der
    /// rekurrenten Vorlage, wo eine Ablehnung den Zustand zuruecksetzt.
    #[test]
    fn vermutungen_aendern_nichts() {
        use crate::generate::{dekodieren_fortgesetzt, Erzeugung, Fortsetzung, Ziehparameter};
        use crate::lookahead::Vorschlagsquelle;
        struct Vorlage {
            name: &'static str,
            moe: Option<(usize, usize, usize)>,
            tor: bool,
            zustand: bool,
        }
        let gemisch = Some((6, 2, 3));
        let vorlagen = [
            Vorlage { name: "verm-dicht", moe: None, tor: false, zustand: false },
            Vorlage { name: "verm-moe", moe: gemisch, tor: false, zustand: false },
            Vorlage { name: "verm-tor", moe: gemisch, tor: true, zustand: false },
            Vorlage { name: "verm-zustand", moe: gemisch, tor: true, zustand: true },
        ];
        let ziehen = Ziehparameter { kehrwert_temperatur_q8: 256, top_k: 3, top_p_q16: 65536 };
        for Vorlage { name, moe, tor, zustand } in vorlagen {
            let dir = test_dir(name);
            write_full_fixture_mit_tor(&dir, true, false, moe, tor);
            if zustand {
                zustandsebene_einsetzen(&dir);
            }
            gewichte_verrauschen(&dir, 0x5eed_0502);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");
            assert_eq!(model.layers[0].ist_rekurrent(), zustand, "{name}: Vorlage");
            let (mut vorgeschlagen, mut angenommen) = (0usize, 0usize);
            for saat in [7u64, 1234, 99_991] {
                for (art, greedy, ziehen) in [("gierig", true, None), ("theta", false, None), ("ziehen", false, Some(ziehen))] {
                    for halt in [&[][..], &[2usize][..]] {
                        for max_new_tokens in [1usize, 6, 24] {
                            let lauf = Erzeugung { max_new_tokens, seed: saat, greedy, halt, denkgrenze: None, abbruch: None, ziehen, gesperrt: &[] };
                            let a: Vec<usize> = (0..19).map(|i| (i * 7 + saat as usize + i / 4) % 3).collect();
                            let mut ohne = Fortsetzung::neu(&model);
                            let mut mit = Fortsetzung::neu(&model);
                            mit.vorschlaege_setzen(Vorschlagsquelle::AusDemText { hoechstens: 4, mindestlauf: 1 });
                            let mut prompt = a.clone();
                            // Zwei Aufrufe am selben Speicher, der zweite mit dem Verlauf des ersten.
                            for runde in 0..2 {
                                let (aus_ohne, _) = dekodieren_fortgesetzt(&model, &prompt, &lauf, &mut ohne, &mut |_| {});
                                let mut gemeldet = Vec::new();
                                let (aus_mit, w) = dekodieren_fortgesetzt(&model, &prompt, &lauf, &mut mit, &mut |t| gemeldet.push(t));
                                let fall = format!("{name}/{art}/saat {saat}/halt {halt:?}/{max_new_tokens}/runde {runde}");
                                assert_eq!(aus_mit, aus_ohne, "{fall}: Token");
                                assert_eq!(gemeldet, aus_mit, "{fall}: gemeldet wie ausgegeben");
                                assert_eq!(mit.token, ohne.token, "{fall}: Token im Speicher");
                                let laenge = mit.token.len();
                                for ebene in 0..model.num_layers {
                                    for kopf in 0..model.num_kv_heads {
                                        assert_eq!(
                                            mit.cache.read_scheiben(ebene, kopf, laenge),
                                            ohne.cache.read_scheiben(ebene, kopf, laenge),
                                            "{fall}: KV Ebene {ebene} Kopf {kopf}"
                                        );
                                    }
                                }
                                vorgeschlagen += w.vorgeschlagen;
                                angenommen += w.angenommen;
                                prompt.extend(&aus_mit);
                                prompt.extend([1, 0, 2, 1]);
                            }
                            // Derselbe Zustand: Der naechste Schritt rechnet dieselben Logits.
                            let laenge = mit.token.len();
                            assert_eq!(
                                model.forward_token(1, laenge, &mut mit.cache),
                                model.forward_token(1, laenge, &mut ohne.cache),
                                "{name}/{art}/{saat}: Zustand nach dem Lauf"
                            );
                        }
                    }
                }
            }
            assert!(angenommen > 0, "{name}: keine Vermutung angenommen, der Weg ist ungeprueft");
            assert!(angenommen < vorgeschlagen, "{name}: keine abgelehnt, der Rueckweg ist ungeprueft");
            fs::remove_dir_all(&dir).ok();
        }
    }

    /// ⛔️ **Fund 501: Gleichzeitig geladene Vorzeichen sind dasselbe
    /// Objekt.** Sechzehn Faeden laden dieselbe Datei; alle bekommen dasselbe
    /// `Arc`. Gegenprobe: Mit `insert` statt `entry` bekamen Faeden, die
    /// gleichzeitig am leeren Eintrag vorbeikamen, eigene Kopien.
    #[test]
    fn gleichzeitig_geladene_vorzeichen_sind_dasselbe_objekt() {
        let dir = test_dir("vorzeichen-wettlauf");
        let bytes: Vec<u8> = (0..2048).map(|i| if i % 5 == 0 { 0xFF } else { 1 }).collect();
        fs::write(dir.join("v.bin"), &bytes).unwrap();
        let eintrag: WeightManifestEntry = serde_json::from_value(serde_json::json!({
            "original_name": "x", "file": "x.bin", "shape": [1, 2048], "scale": 1.0, "shift": 0,
            "dtype": "ternaer_g128", "hash": "0",
            "drehung_file": "v.bin", "drehung_hash": sha256_hex(&bytes),
        }))
        .expect("Eintrag");
        let geladen: Vec<std::sync::Arc<Vec<i8>>> = std::thread::scope(|s| {
            let griffe: Vec<_> = (0..16)
                .map(|_| s.spawn(|| vorzeichen_laden(&dir, "x", &eintrag, 2048).unwrap().unwrap()))
                .collect();
            griffe.into_iter().map(|g| g.join().unwrap()).collect()
        });
        for g in &geladen[1..] {
            assert!(std::sync::Arc::ptr_eq(&geladen[0], g), "zwei Faeden bekamen verschiedene Kopien");
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// ⚑ **Der Merkpunkt bei rekurrenten Ebenen** (2026-09-28): Ein
    /// Verlauf, der hinter der letzten Marke anders weitergeht, verwendet
    /// alles davor wieder, und die Token sind dieselben wie frisch
    /// gerechnet.
    ///
    /// Die Folgen bilden den Agentenbetrieb nach: alter Verlauf, Marke
    /// (hier Token 2) und Kopf der Antwort; im naechsten Prompt steht
    /// hinter der Marke eine anders gerenderte Antwort.
    ///
    /// 📌 **Gegenprobe:** Ohne Marke kuerzt derselbe Speicher auf null,
    /// wie vor dem Merkpunkt, und rechnet trotzdem dieselben Token.
    #[test]
    fn fortgesetzt_mit_zustand_verwendet_bis_zur_marke_wieder() {
        use crate::generate::{dekodieren_fortgesetzt, Erzeugung, Fortsetzung};
        let dir = test_dir("fort-zustand");
        write_full_fixture_mit_tor(&dir, true, false, Some((6usize, 2usize, 3usize)), true);
        zustandsebene_einsetzen(&dir);
        gewichte_verrauschen(&dir, 0x5eed_0499);
        skalen_je_kanal_streuen(&dir);
        let model = load_model(&dir).expect("Artefakt muss laden");
        assert!(model.layers[0].ist_rekurrent(), "die Vorlage muss rekurrent laden");
        let lauf = Erzeugung { max_new_tokens: 5, seed: 7, greedy: true, halt: &[], denkgrenze: None, abbruch: None, ziehen: None, gesperrt: &[] };

        // Verlauf aus 0 und 1, dann Marke und Antwortkopf.
        let verlauf: Vec<usize> = (0..30).map(|i| (i * 5 + i / 3) % 2).collect();
        let mut a = verlauf.clone();
        a.extend([2, 0]);
        let mut b = verlauf.clone();
        b.extend([2, 1, 0, 1, 1, 0, 0, 1, 2, 0]);
        let mut c = verlauf[..10].to_vec();
        c.extend([1, 1, 2, 0]);

        for (marke, erwartet) in [(Some(2usize), [0usize, 30, 0]), (None, [0, 0, 0])] {
            let mut speicher = Fortsetzung::neu(&model);
            speicher.merkmarke_setzen(marke);
            for (fall, prompt, wieder) in [("erster", &a, erwartet[0]), ("nach der Marke anders", &b, erwartet[1]), ("frueh abweichend", &c, erwartet[2])] {
                let (fort, w) = dekodieren_fortgesetzt(&model, prompt, &lauf, &mut speicher, &mut |_| {});
                let mut frisch = Fortsetzung::neu(&model);
                let (neu, _) = dekodieren_fortgesetzt(&model, prompt, &lauf, &mut frisch, &mut |_| {});
                assert_eq!(fort, neu, "{marke:?}/{fall}: Token");
                assert_eq!(w.wiederverwendet, wieder, "{marke:?}/{fall}: wiederverwendet");
                let laenge = speicher.token.len();
                let t = prompt[0];
                assert_eq!(
                    model.forward_token(t, laenge, &mut speicher.cache),
                    model.forward_token(t, laenge, &mut frisch.cache),
                    "{marke:?}/{fall}: Logits des naechsten Schritts, also derselbe Zustand"
                );
                // Den gerade gerechneten Schritt wieder wegnehmen: Der
                // Zustand steht jetzt eine Position weiter, und das geht
                // nur ueber den Merkpunkt oder auf null zurueck.
                speicher.leeren();
                let (_, _) = dekodieren_fortgesetzt(&model, prompt, &lauf, &mut speicher, &mut |_| {});
            }
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// **Merkpunkte vor jeder Marke**: Fragen mit gleichem Anfang (System),
    /// festem Teil und wechselndem Ende, abwechselnd gestellt, verwenden den
    /// laengsten gemeinsamen Anfang wieder und rechnen bitgleich wie frisch.
    ///
    /// ⚑ Mit nur einem Merkpunkt vor der letzten Marke fiel jede solche Frage
    /// auf null zurueck, weil sie vor der letzten Marke abweicht.
    #[test]
    fn mehrere_merkpunkte_tragen_abwechselnde_fragen() {
        use crate::generate::{dekodieren_fortgesetzt, Erzeugung, Fortsetzung};
        let dir = test_dir("fort-merkpunkte");
        write_full_fixture_mit_tor(&dir, true, false, Some((6usize, 2usize, 3usize)), true);
        zustandsebene_einsetzen(&dir);
        gewichte_verrauschen(&dir, 0x5eed_1008);
        skalen_je_kanal_streuen(&dir);
        let model = load_model(&dir).expect("Artefakt muss laden");
        let lauf = Erzeugung { max_new_tokens: 4, seed: 7, greedy: true, halt: &[], denkgrenze: None, abbruch: None, ziehen: None, gesperrt: &[] };
        // Marke 2; System 20 Token, fester Teil je Frageart 8, wechselnder Teil 6.
        let system: Vec<usize> = (0..20).map(|i| (i * 7 + 1) % 2).collect();
        let fest = |art: usize| -> Vec<usize> { (0..8).map(|i| (i + art) % 2).collect() };
        let frage = |art: usize, var: usize| -> Vec<usize> {
            let mut v = system.clone();
            v.push(2);
            v.extend(fest(art));
            v.push(2);
            v.extend((0..6).map(|i| (i * 3 + var) % 2));
            v.extend([2, 0]);
            v
        };
        let marke_system = system.len(); // vor der ersten Marke nach dem System
        let marke_fest = marke_system + 1 + 8; // vor der Marke nach dem festen Teil
        let mut speicher = Fortsetzung::neu(&model);
        speicher.merkmarke_setzen(Some(2));
        // (Frage, erwartet wiederverwendet): erste frisch; andere Art: das System;
        // wieder die erste Art mit neuem Ende: System, denn dazwischen stand die andere;
        // dieselbe Art gleich danach: System und fester Teil.
        for (fall, prompt, wieder) in [
            ("erste", frage(0, 0), 0),
            ("andere Art", frage(1, 1), marke_system),
            ("erste Art, neues Ende", frage(0, 2), marke_system),
            ("gleiche Art, neues Ende", frage(0, 3), marke_fest),
        ] {
            let (fort, w) = dekodieren_fortgesetzt(&model, &prompt, &lauf, &mut speicher, &mut |_| {});
            let mut frisch = Fortsetzung::neu(&model);
            let (neu, _) = dekodieren_fortgesetzt(&model, &prompt, &lauf, &mut frisch, &mut |_| {});
            assert_eq!(fort, neu, "{fall}: Token");
            assert_eq!(w.wiederverwendet, wieder, "{fall}: wiederverwendet");
            let laenge = speicher.token.len();
            assert_eq!(
                model.forward_token(prompt[0], laenge, &mut speicher.cache),
                model.forward_token(prompt[0], laenge, &mut frisch.cache),
                "{fall}: derselbe Zustand"
            );
            // Den Schritt wieder wegnehmen (siehe die Probe mit einem Merkpunkt).
            speicher.leeren();
            speicher.merkmarke_setzen(Some(2));
            let _ = dekodieren_fortgesetzt(&model, &prompt, &lauf, &mut speicher, &mut |_| {});
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// **Eine angehaltene Vorbereitung erzeugt nichts, und die naechste
    /// rechnet dasselbe wie eine frische**, dicht und mit Zustandsebene.
    ///
    /// ⚑ Angehalten wird vor dem ersten Fenster; der Speicher muss danach
    /// genau das sagen, was in ihm steht, sonst setzte der naechste Aufruf
    /// auf einem falschen Anfang auf.
    #[test]
    fn eine_angehaltene_vorbereitung_setzt_bitgleich_fort() {
        use crate::generate::{dekodieren_fortgesetzt, Erzeugung, Fortsetzung};
        use std::sync::atomic::AtomicBool;
        for (name, zustand) in [("halt-dicht", false), ("halt-zustand", true)] {
            let dir = test_dir(name);
            write_full_fixture_mit_tor(&dir, true, false, Some((6usize, 2usize, 3usize)), true);
            if zustand {
                zustandsebene_einsetzen(&dir);
            }
            gewichte_verrauschen(&dir, 0x5eed_0507);
            skalen_je_kanal_streuen(&dir);
            let model = load_model(&dir).expect("Artefakt muss laden");
            let an = AtomicBool::new(true);
            let lauf = Erzeugung { max_new_tokens: 5, seed: 7, greedy: true, halt: &[], denkgrenze: None, abbruch: None, ziehen: None, gesperrt: &[] };
            let angehalten = Erzeugung { abbruch: Some(&an), ..lauf };

            let a: Vec<usize> = (0..20).map(|i| (i * 5 + i / 3) % 2).collect();
            let mut b = a.clone();
            b.extend([2, 1, 0, 1, 1, 0]);

            let mut speicher = Fortsetzung::neu(&model);
            let _ = dekodieren_fortgesetzt(&model, &a, &lauf, &mut speicher, &mut |_| {});
            let (nichts, _) = dekodieren_fortgesetzt(&model, &b, &angehalten, &mut speicher, &mut |_| {});
            assert!(nichts.is_empty(), "{name}: angehalten und trotzdem erzeugt");
            assert!(speicher.token.len() <= b.len() && b.starts_with(&speicher.token), "{name}: der Speicher sagt etwas anderes, als in ihm steht");

            let (weiter, _) = dekodieren_fortgesetzt(&model, &b, &lauf, &mut speicher, &mut |_| {});
            let mut frisch = Fortsetzung::neu(&model);
            let (neu, _) = dekodieren_fortgesetzt(&model, &b, &lauf, &mut frisch, &mut |_| {});
            assert_eq!(weiter, neu, "{name}: nach dem Anhalten andere Token");

            let mut cache = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
            assert_eq!(model.prompt_vorbereiten_unterbrechbar(&b, 0, &mut cache, Some(&an)), Err(0), "{name}: gerechnet trotz Schalter");
            fs::remove_dir_all(&dir).ok();
        }
    }

    /// **Gegenprobe:** Dasselbe Fixture ohne `moe` ergibt eine dichte
    /// Layer. Ohne diesen Vergleich pruefte der Test oben nur, dass
    /// irgendetwas geladen wurde.
    #[test]
    fn ohne_experten_bleibt_die_layer_dicht() {
        let dir = test_dir("moe-dicht");
        write_full_fixture_mit(&dir, true, false, None);

        let model = load_model(&dir).expect("dichtes Artefakt muss laden");
        assert!(
            matches!(&model.layers[0].ffn, crate::model::Feedforward::Dense(_)),
            "bei num_experts = 0 darf keine MoE-Layer entstehen"
        );

        fs::remove_dir_all(&dir).ok();
    }

    /// Ein fehlender Experte faellt beim Laden auf und nicht erst im
    /// Forward-Pass. **Bei 128 Experten je Layer und 48 Layern ist das
    /// der Unterschied zwischen einer Fehlermeldung und einer halben
    /// Stunde Rechenzeit fuer nichts.**
    #[test]
    fn ein_fehlender_experte_faellt_beim_laden_auf() {
        let dir = test_dir("moe-luecke");
        write_full_fixture_mit(&dir, true, false, Some((6, 2, 3)));

        // Den Manifest-Eintrag des letzten Experten entfernen.
        let pfad = dir.join("weights_manifest.json");
        let text = fs::read_to_string(&pfad).expect("Manifest lesen");
        let mut manifest: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&text).expect("Manifest parsen");
        manifest
            .remove("model_layers_0_mlp_experts_5_up_proj_weight")
            .expect("Eintrag muss es geben");
        fs::write(&pfad, serde_json::to_string(&manifest).unwrap()).expect("Manifest schreiben");
        write_theta_v(&dir);

        // `IntegerModel` traegt kein Debug (die Gewichte waeren
        // unlesbar), deshalb von Hand statt ueber expect_err.
        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("fehlender Experte muss auffallen"),
        };
        assert!(
            err.contains("experts.5.up_proj"),
            "die Fehlermeldung muss sagen, welcher Experte fehlt: {err}"
        );

        fs::remove_dir_all(&dir).ok();
    }

    /// Schreibt theta_v.json mit der aktuellen spec-Version und echten
    /// Hashes der bereits vorhandenen weights_manifest.json/scales.json/
    /// luts.json - passend zu `ThetaV::verify()` und
    /// `verify_version_against_spec()`.
    fn write_theta_v(dir: &Path) {
        let weights_hash = sha256_hex(&fs::read(dir.join("weights_manifest.json")).expect("weights_manifest.json lesen"));
        let scales_hash = sha256_hex(&fs::read(dir.join("scales.json")).expect("scales.json lesen"));
        let luts_hash = sha256_hex(&fs::read(dir.join("luts.json")).expect("luts.json lesen"));

        fs::write(
            dir.join("theta_v.json"),
            serde_json::to_string(&serde_json::json!({
                "version": spec_version().expect("spec_version"),
                "weights_hash": weights_hash,
                "scales_hash": scales_hash,
                "luts_hash": luts_hash,
            })).unwrap(),
        ).expect("theta_v.json schreiben");
    }

    #[test]
    fn test_load_model_end_to_end_tied_embeddings() {
        let dir = test_dir("model-e2e-tied");
        write_full_fixture(&dir, true, true);

        let model = load_model(&dir).expect("Modell-Laden erfolgreich");

        assert_eq!(model.num_layers, 1);
        assert_eq!(model.num_heads, 2);
        assert_eq!(model.num_kv_heads, 1);
        assert_eq!(model.head_dim, 2);
        assert_eq!(model.hidden_size, 4);
        assert_eq!(model.vocab_size, 3);
        assert_eq!(model.layers.len(), 1);

        // Weight Tying: lm_head muss exakt der Embedding-Tabelle entsprechen,
        // obwohl kein eigenes lm_head.weight im Artefakt lag.
        assert_eq!(&model.lm_head.data[..], &model.embedding_table.data[..]);
        assert_eq!(model.lm_head.shape, model.embedding_table.shape);

        // GQA-Asymmetrie muss sich in den geladenen Tensorformen widerspiegeln:
        // q_proj hat num_heads*head_dim=4 Zeilen, k_proj/v_proj nur
        // num_kv_heads*head_dim=2.
        assert_eq!(model.layers[0].achtsamkeit().q_proj.shape, vec![4, 4]);
        assert_eq!(model.layers[0].achtsamkeit().k_proj.shape, vec![2, 4]);
        assert_eq!(model.layers[0].achtsamkeit().v_proj.shape, vec![2, 4]);

        // Attention-Biases (Qwen2.5-Format, attention_bias=true): muessen
        // geladen sein und die Laenge der Projektions-Ausgabe tragen
        // (q: heads*head_dim=4, k/v: kv_heads*head_dim=2).
        assert!(model.layers[0].achtsamkeit().q_bias.is_some());
        assert!(model.layers[0].achtsamkeit().k_bias.is_some());
        assert!(model.layers[0].achtsamkeit().v_bias.is_some());
        assert_eq!(model.layers[0].achtsamkeit().q_bias.as_ref().unwrap().data.len(), 4);
        assert_eq!(model.layers[0].achtsamkeit().k_bias.as_ref().unwrap().data.len(), 2);
        assert_eq!(model.layers[0].achtsamkeit().v_bias.as_ref().unwrap().data.len(), 2);

        assert_eq!(model.cos_lut.len(), 2048);
        assert_eq!(model.exp_lut.len(), 3);
        assert_eq!(model.silu_lut.len(), 4);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_end_to_end_untied_embeddings() {
        let dir = test_dir("model-e2e-untied");
        write_full_fixture(&dir, false, true);

        let model = load_model(&dir).expect("Modell-Laden erfolgreich");
        // Ohne Tying muss lm_head aus dem eigenen Gewicht stammen, nicht aus
        // der Embedding-Tabelle (hier bewusst mit anderem Fuellmuster nicht
        // unterscheidbar, da write_full_fixture beide gleich befuellt - der
        // eigentliche Test ist, dass das Laden ohne Fallback funktioniert).
        assert_eq!(model.lm_head.shape, vec![3, 4]);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_forward_token_runs_with_gqa_fixture() {
        // End-to-End-Rauchtest: ein geladenes GQA-Modell (num_heads != num_kv_heads)
        // muss durch einen kompletten Forward-Schritt laufen, ohne zu paniken
        // (Index-/Laengen-Fehler waeren hier der typische Fehlerfall bei falscher
        // Head-Gruppierung).
        let dir = test_dir("model-e2e-forward");
        write_full_fixture(&dir, true, true);
        let model = load_model(&dir).expect("Modell-Laden erfolgreich");

        let mut cache = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
        let logits = model.forward_token(0, 0, &mut cache);
        assert_eq!(logits.len(), model.vocab_size);

        // Per-Layer-Skalen muessen aus scales.json verdrahtet sein (v0.12.20),
        // inklusive der Per-Segment-Residualskalen (spec 0.5.1).
        assert_eq!(model.layers[0].scales.achtsamkeit().q_frac, 5);
        assert_eq!(model.layers[0].scales.down_in_frac, 0);
        // Fund 20: ohne "shifts"-Feld im Fixture-scales.json broadcastet der
        // Loader den Skalar-Shift uniform auf alle Kanaele (hidden_size=4
        // in diesem Fixture) - bitgleiches Fallback-Verhalten.
        assert_eq!(model.layers[0].scales.residual_in_frac, vec![12u8; 4]);
        assert_eq!(model.layers[0].scales.residual_mid_frac, vec![5u8; 4]);
        assert_eq!(model.final_norm_frac, 2);
        assert_eq!(model.final_residual_frac, vec![4u8; 4]);
        // Konfigurationswerte kommen aus der eingebetteten spec.json.
        //
        // Geprueft wird die BEZIEHUNG, nicht der Zahlenwert: Der Offset
        // muss das negative untere Ende des SiLU-Eingangsbereichs sein.
        // Bis 2026-08-20 stand hier `assert_eq!(.., 1024)` — der Wert von
        // theta_v 0.14.0. Beim Sprung auf 0.15.0 (Eingangsraster 1/8 ->
        // 1/64, Bereich [-8192, 8191]) schlug der Test fehl, obwohl der
        // Loader korrekt arbeitete: Er las 8192, wie es sein soll.
        // Ein festverdrahteter theta_v-Wert in einem Test bricht bei
        // jeder Spezifikationsaenderung und sagt dabei nichts darueber,
        // ob der Loader richtig liest.
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../theta_v/spec.json"))
                .expect("eingebettete spec.json");
        let bereich_min = spec["theta_v"]["nonlinear"]["silu"]["input_range"][0]
            .as_i64()
            .expect("silu.input_range[0]");
        assert_eq!(model.config.silu_lut_offset as i64, -bereich_min);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_missing_activation_scale() {
        // Seit v0.12.20 ist jede Per-Layer-Aktivierungsskala Pflicht: fehlt
        // ein Eintrag, muss der Modellbau laut scheitern.
        let dir = test_dir("model-e2e-missingscale");
        write_full_fixture(&dir, true, true);
        let scales_path = dir.join("scales.json");
        let mut scales: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&scales_path).unwrap()
        ).unwrap();
        scales.as_object_mut().unwrap().remove("model.layers.0.mlp.down_proj.input");
        fs::write(&scales_path, serde_json::to_string(&scales).unwrap()).unwrap();
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Fehlende Aktivierungsskala muss Laden verhindern"),
        };
        assert!(err.contains("mlp.down_proj.input"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_missing_weight() {
        let dir = test_dir("model-e2e-missing");
        write_full_fixture(&dir, true, true);
        // Ein Pflichtgewicht aus dem Artefakt entfernen und theta_v.json neu
        // schreiben, damit der Hash-Check aus 12.13 (der jetzt VOR dem
        // Tensor-Lookup laeuft) hier nicht schon vorher zuschlaegt - dieser
        // Test soll gezielt build_model()s require_tensor()-Pfad pruefen,
        // nicht die Manifest-Konsistenzpruefung (dafuer siehe
        // test_load_model_rejects_tampered_theta_v_hash).
        fs::remove_file(dir.join("model_norm_weight.bin")).ok();
        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&manifest_path).unwrap()
        ).unwrap();
        manifest.as_object_mut().unwrap().remove("model_norm_weight");
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Fehlendes Pflichtgewicht muss Laden verhindern"),
        };
        assert!(err.contains("model.norm.weight"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_missing_lm_head_when_not_tied() {
        let dir = test_dir("model-e2e-notied-missing");
        write_full_fixture(&dir, false, true);
        fs::remove_file(dir.join("lm_head_weight.bin")).ok();
        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&manifest_path).unwrap()
        ).unwrap();
        manifest.as_object_mut().unwrap().remove("lm_head_weight");
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Fehlendes lm_head.weight ohne Tying muss fehlschlagen"),
        };
        assert!(err.contains("lm_head.weight"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    // --- theta_v-Hash-Validierung gegen spec.json (12.13) ---

    #[test]
    fn test_spec_hash_is_stable_and_looks_like_sha256() {
        let h1 = spec_hash();
        let h2 = spec_hash();
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
        assert!(h1.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn test_spec_version_matches_embedded_spec_json() {
        // Sanity-Check: die zur Kompilierzeit eingebettete spec.json ist
        // lesbar und liefert eine nichtleere Version.
        let v = spec_version().expect("spec_version");
        assert!(!v.is_empty());
    }

    #[test]
    fn test_theta_v_verify_accepts_matching_hashes() {
        let theta_v = ThetaV {
            version: "x".to_string(),
            weights_hash: "abc".to_string(),
            scales_hash: "def".to_string(),
            luts_hash: "ghi".to_string(),
        };
        assert!(theta_v.verify("abc", "def", "ghi").is_ok());
    }

    #[test]
    fn test_theta_v_verify_rejects_mismatched_hash() {
        let theta_v = ThetaV {
            version: "x".to_string(),
            weights_hash: "abc".to_string(),
            scales_hash: "def".to_string(),
            luts_hash: "ghi".to_string(),
        };
        assert!(theta_v.verify("wrong", "def", "ghi").is_err());
        assert!(theta_v.verify("abc", "wrong", "ghi").is_err());
        assert!(theta_v.verify("abc", "def", "wrong").is_err());
    }

    /// Eine Vorlage mit den Pflichtfeldern, sonst leer.
    fn dims_mit_merkmalen(merkmale: &[&str]) -> ModelDims {
        ModelDims {
            family: "qwen3".into(),
            variant: "probe".into(),
            num_layers: 1,
            hidden_size: 8,
            intermediate_size: 16,
            num_heads: 1,
            num_kv_heads: 1,
            head_dim: 8,
            vocab_size: 16,
            max_context: 8,
            merkmale: merkmale.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    /// ⚠️ **Eine leere Liste wird zugelassen**, denn so sehen alle
    /// Artefakte von vor dieser Regel aus. Sie abzulehnen waere eine
    /// Entwertung ohne Anlass.
    /// ⛔️ **Ein privates lokales Modell ist fuer den Netzbetrieb gesperrt**,
    /// ein Artefakt ohne Angabe oder mit `netz` nicht; ein unbekannter Wert
    /// ist ein Fehler und kein stilles Ja.
    #[test]
    fn ein_privates_modell_ist_fuer_das_netz_gesperrt() {
        let mut d = dims_mit_merkmalen(&[]);
        assert!(d.fuer_netz_zugelassen().is_ok(), "ohne Angabe wie bisher");
        d.betrieb = "netz".into();
        assert!(d.fuer_netz_zugelassen().is_ok());
        d.betrieb = "lokal".into();
        assert!(d.nur_lokal());
        let f = d.fuer_netz_zugelassen().unwrap_err();
        assert!(f.contains("privates lokales Modell"), "{f}");
        d.betrieb = "irgendwo".into();
        assert!(d.fuer_netz_zugelassen().is_err());
    }

    #[test]
    fn ohne_merkmale_laedt_es() {
        assert!(dims_mit_merkmalen(&[]).pruefe_merkmale().is_ok());
    }

    /// Bekannte Merkmale gehen durch.
    #[test]
    fn gekonnte_merkmale_gehen_durch() {
        assert!(dims_mit_merkmalen(&["dicht", "qk_norm"]).pruefe_merkmale().is_ok());
        assert!(dims_mit_merkmalen(&["moe", "qk_norm"]).pruefe_merkmale().is_ok());
        // ⚑ Und jedes einzelne aus der Liste, damit kein Eintrag dort
        //   steht, den die Pruefung selbst nicht akzeptiert.
        for m in GEKONNTE_MERKMALE {
            assert!(
                dims_mit_merkmalen(&[m]).pruefe_merkmale().is_ok(),
                "{m} steht in GEKONNTE_MERKMALE und wird doch abgelehnt"
            );
        }
    }

    /// ⛔️ **Ein unbekanntes Merkmal wird abgelehnt, und die Meldung nennt
    /// es.**
    ///
    /// Das ist der ganze Zweck der Liste: Ein Artefakt, das mehr braucht
    /// als dieser Bau kann, darf **nicht** gerechnet werden. Eine Warnung
    /// waere eine Meldung, die jemand uebersieht, und danach steht eine
    /// falsche Zahl im Konsens.
    #[test]
    fn ein_unbekanntes_merkmal_wird_abgelehnt() {
        // ⚑ **Ein erfundener Name, kein noch nicht gebautes Merkmal.**
        //
        // Hier stand `zustandsschicht`, und die Probe fiel in dem
        // Augenblick um, in dem die Zustandsschicht gebaut wurde: Das
        // Merkmal war dann bekannt, der Lader nahm es an, und die
        // Zusicherung „unbekanntes wird abgelehnt" pruefte nichts mehr.
        //
        // 📌 **Eine Probe, die ein noch fehlendes Merkmal als Beispiel
        // nimmt, veraltet genau dann, wenn niemand hinsieht**, naemlich
        // beim Bau dieses Merkmals. Ein Name, den es nie geben wird,
        // haelt.
        let f = dims_mit_merkmalen(&["dicht", "kein-solches-merkmal"])
            .pruefe_merkmale()
            .expect_err("ein unbekanntes Merkmal muss ablehnen");
        assert!(f.contains("kein-solches-merkmal"), "die Meldung nennt das Merkmal nicht: {f}");
        // ⚑ Und sie nennt, was der Bau kann, damit der Leser weiterkommt.
        assert!(f.contains("dicht"), "die Meldung nennt die gekonnten nicht: {f}");
    }

    /// ⚠️ **Ein einziges unbekanntes unter vielen bekannten reicht.**
    ///
    /// Ohne diese Zeile bestuende die Pruefung auch dann, wenn sie nur
    /// den ersten Eintrag ansieht.
    #[test]
    fn ein_unbekanntes_unter_bekannten_reicht() {
        assert!(
            dims_mit_merkmalen(&["dicht", "qk_norm", "gepackte_experten"])
                .pruefe_merkmale()
                .is_err()
        );
    }

    #[test]
    fn test_theta_v_verify_version_against_spec_accepts_match() {
        let theta_v = ThetaV {
            version: spec_version().unwrap(),
            weights_hash: String::new(),
            scales_hash: String::new(),
            luts_hash: String::new(),
        };
        assert!(theta_v.verify_version_against_spec().is_ok());
    }

    #[test]
    fn test_theta_v_verify_version_against_spec_rejects_mismatch() {
        let theta_v = ThetaV {
            version: "0.0.0-definitely-not-the-real-spec-version".to_string(),
            weights_hash: String::new(),
            scales_hash: String::new(),
            luts_hash: String::new(),
        };
        let err = theta_v.verify_version_against_spec().expect_err("Mismatch muss fehlschlagen");
        assert!(err.contains("theta_v-Version"), "Fehlermeldung: {}", err);
    }

    #[test]
    fn test_load_model_rejects_theta_v_version_mismatch() {
        let dir = test_dir("model-e2e-badversion");
        write_full_fixture(&dir, true, true);

        // theta_v.json mit einer Version ueberschreiben, die nicht zur
        // eingebetteten spec.json passt (Hashes bleiben korrekt - der
        // Versions-Check muss unabhaengig davon greifen und zuerst laufen).
        let theta_v_path = dir.join("theta_v.json");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&theta_v_path).unwrap()).unwrap();
        manifest["version"] = serde_json::json!("0.0.0-stale");
        fs::write(&theta_v_path, serde_json::to_string(&manifest).unwrap()).unwrap();

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Versions-Mismatch muss Laden verhindern"),
        };
        assert!(err.contains("theta_v-Version"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_end_to_end_without_attention_bias() {
        // attention_bias=false: keine Bias-Tensoren im Artefakt, Layer laden
        // mit None-Biases (Modellfamilien ohne Attention-Biases).
        let dir = test_dir("model-e2e-nobias");
        write_full_fixture(&dir, true, false);

        let model = load_model(&dir).expect("Modell-Laden erfolgreich");
        assert!(model.layers[0].achtsamkeit().q_bias.is_none());
        assert!(model.layers[0].achtsamkeit().k_bias.is_none());
        assert!(model.layers[0].achtsamkeit().v_bias.is_none());

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_missing_bias_tensors() {
        // attention_bias=true, aber der q_proj.bias-Tensor fehlt im Artefakt:
        // muss laut scheitern (stilles Weglassen wuerde das Modell vom
        // Referenzmodell abweichen lassen).
        let dir = test_dir("model-e2e-missingbias");
        write_full_fixture(&dir, true, true);
        fs::remove_file(dir.join("model_layers_0_self_attn_q_proj_bias.bin")).ok();
        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&manifest_path).unwrap()
        ).unwrap();
        manifest.as_object_mut().unwrap().remove("model_layers_0_self_attn_q_proj_bias");
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Fehlender Bias-Tensor muss Laden verhindern"),
        };
        // Der Manifest-Key traegt seit theta_v 0.13.0 Unterstriche statt
        // Punkte (int16-Bias-Pfad); die Meldung muss den Tensor trotzdem
        // eindeutig benennen.
        assert!(
            err.contains("q_proj_bias") || err.contains("q_proj.bias"),
            "Fehlermeldung benennt den fehlenden Bias nicht: {}", err
        );

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_bias_shape_mismatch() {
        // Bias-Tensor mit falscher Laenge (3 statt heads*head_dim=4): muss
        // scheitern, sonst wuerde add_bias_i16 mit falscher Laenge arbeiten.
        let dir = test_dir("model-e2e-badbiasshape");
        write_full_fixture(&dir, true, true);

        let bias_file = dir.join("model_layers_0_self_attn_q_proj_bias.bin");
        // int16 seit theta_v 0.13.0: 3 Elemente = 6 Bytes (statt 4 Elemente).
        let bad_data: Vec<u8> = vec![1, 0, 2, 0, 3, 0];
        fs::write(&bias_file, &bad_data).expect("Bias ueberschreiben");
        let bad_shifts: Vec<u8> = vec![0, 0, 0];
        fs::write(dir.join("model_layers_0_self_attn_q_proj_bias_shifts.bin"), &bad_shifts)
            .expect("Bias-Shifts ueberschreiben");
        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&manifest_path).unwrap()
        ).unwrap();
        manifest["model_layers_0_self_attn_q_proj_bias"]["shape"] = serde_json::json!([3]);
        manifest["model_layers_0_self_attn_q_proj_bias"]["hash"] =
            serde_json::json!(sha256_hex(&bad_data));
        manifest["model_layers_0_self_attn_q_proj_bias"]["shifts_hash"] =
            serde_json::json!(sha256_hex(&bad_shifts));
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Falsche Bias-Laenge muss Laden verhindern"),
        };
        assert!(err.contains("Bias-Laenge"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_tampered_manifest_hash() {
        let dir = test_dir("model-e2e-tamperedmanifest");
        write_full_fixture(&dir, true, true);

        // weights_manifest.json nach dem Schreiben von theta_v.json
        // veraendern (z. B. eine Metadaten-Aenderung ohne Datei-Tausch) -
        // der Hash in theta_v.json passt danach nicht mehr, unabhaengig
        // davon, ob einzelne Tensoren noch ladbar waeren.
        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        manifest["model_norm_weight"]["scale"] = serde_json::json!(2.0);
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Manipuliertes Manifest muss Laden verhindern"),
        };
        assert!(err.contains("hash mismatch"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    /// Ergänzt das Fixture um einen INT16-LM-Head mit Per-Channel-Skalen
    /// (spec-Ausnahme 0.6.0): lm_head.bin (int16 LE) + lm_head_shifts.bin
    /// (int8 je Zeile) + Manifest-Eintrag. Mit `valid = false` wird die
    /// shape im Manifest auf [vocab, hidden+1] gesetzt UND die Datenmenge
    /// entsprechend geschrieben, damit die Shape-Validierung (nicht die
    /// Byte-Laengen-Prüfung) greift.
    fn add_int16_lm_head(dir: &Path, vocab: usize, hidden: usize, valid: bool) {
        let shape = if valid { vec![vocab, hidden] } else { vec![vocab, hidden + 1] };
        let n: usize = shape.iter().product();
        let data: Vec<i16> = (0..n).map(|i| ((i % 11) as i16) - 5).collect();
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        fs::write(dir.join("lm_head.bin"), &bytes).expect("lm_head.bin schreiben");

        let shifts: Vec<i8> = (0..vocab).map(|r| 17 + (r % 4) as i8).collect();
        let shifts_bytes: Vec<u8> = shifts.iter().map(|s| *s as u8).collect();
        fs::write(dir.join("lm_head_shifts.bin"), &shifts_bytes)
            .expect("lm_head_shifts.bin schreiben");

        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        let entry = serde_json::json!({
            "original_name": "lm_head.weight",
            "file": "lm_head.bin",
            "shape": shape,
            "scale": -1.0,
            "shift": -1,
            "dtype": "int16",
            "shifts_file": "lm_head_shifts.bin",
            "hash": sha256_hex(&bytes),
            "shifts_hash": sha256_hex(&shifts_bytes),
        });
        manifest.as_object_mut().unwrap().insert("lm_head".to_string(), entry);
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
    }

    #[test]
    fn test_load_model_with_int16_lm_head() {
        // spec-Ausnahme 0.6.0: INT16-LM-Head mit Per-Channel-Skalen wird
        // geladen, validiert und im Modell als Logits-Pfad verdrahtet.
        let dir = test_dir("model-e2e-lmhead-int16");
        write_full_fixture(&dir, true, true);
        add_int16_lm_head(&dir, 3, 4, true);
        write_theta_v(&dir); // theta_v-Hashes über das ergänzte Manifest

        let model = load_model(&dir).expect("Modell-Ladung fehlgeschlagen");
        assert!(model.lm_head_int16.is_some());
        let lmh = model.lm_head_int16.as_ref().unwrap();
        assert_eq!(lmh.shape, vec![3, 4]);
        assert_eq!(lmh.shifts.len(), 3);
        assert_eq!(lmh.shifts[0], 17);
        assert_eq!(lmh.data.len(), 12);
        assert_eq!(lmh.data[0], -5); // (0 % 11) - 5

        // Der Per-Channel-Pfad muss auch im Forward funktionieren.
        let mut cache = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
        let logits_a = model.forward_token(0, 0, &mut cache);
        let mut cache2 = crate::kv_cache::KVCache::new(model.num_layers, model.num_kv_heads);
        let logits_b = model.forward_token(0, 0, &mut cache2);
        assert_eq!(logits_a, logits_b, "Per-Channel-Logits müssen deterministisch sein");
        assert_eq!(logits_a.len(), 3);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_lm_head_shape_mismatch() {
        let dir = test_dir("model-e2e-lmhead-badshape");
        write_full_fixture(&dir, true, true);
        add_int16_lm_head(&dir, 3, 4, false); // shape [3, 5] statt [3, 4]
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("Falsche LM-Head-shape muss Laden verhindern"),
        };
        assert!(err.contains("LM-Head"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_load_model_rejects_int16_without_shifts_file() {
        let dir = test_dir("model-e2e-lmhead-noshifts");
        write_full_fixture(&dir, true, true);
        add_int16_lm_head(&dir, 3, 4, true);

        // shifts_file aus dem Manifest-Eintrag entfernen.
        let manifest_path = dir.join("weights_manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        manifest["lm_head"].as_object_mut().unwrap().remove("shifts_file");
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        write_theta_v(&dir);

        let err = match load_model(&dir) {
            Err(e) => e,
            Ok(_) => panic!("int16-Tensor ohne shifts_file muss Laden verhindern"),
        };
        assert!(err.contains("shifts_file"), "Fehlermeldung: {}", err);

        fs::remove_dir_all(&dir).ok();
    }
}
