//! Das Rechenwerk, das wirklich rechnet (GATEWAY Stufe 4).
//!
//! # ⚑ Was hier zusammenkommt
//!
//! `entsiegelung` prüft Form, Siegel und Bindung und reicht dann einen
//! Klartext weiter. **Bis heute ging der an ein Merkmal, das in Tests
//! zählte statt zu rechnen.** Hier steht die Umsetzung, die die
//! Shard-Pipeline benutzt: Wortschatz, vier Shards, Koordinator.
//!
//! # ⚑ Der Pipeline-Stand wird übergeben und nicht ausgerechnet
//!
//! Welche Artefakte gelten, steht in `scale_packs/REGISTER.json`, und
//! dort ist es **gemessen** (`artefakt_digest_sha256`). Ihn hier ein
//! zweites Mal aus den Dateien zu bilden hiesse, eine zweite Wahrheit
//! über die Modellfassung zu führen; **wer sie beide hat, hat sie
//! irgendwann verschieden.** Der Betreiber gibt ihn mit.
//!
//! # Eine Anfrage nach der anderen
//!
//! Der Koordinator hält den KV-Cache und die Segmentspur; zwei Aufträge
//! gleichzeitig stritten um beide. Die lokale Tür bedient ohnehin
//! sequentiell, also ist die Sperre hier keine Einschränkung, sondern
//! die Aussage darüber, was ein Shard ist: **ein Rechenwerk und keine
//! Warteschlange.**

use std::path::Path;
use std::sync::Arc;

// ⚑ **Der Netzbetrieb laedt ueber `load_model_fuer_netz`** (2026-10-19): Ein
//   privates lokales Modell (`betrieb = "lokal"`) wird abgelehnt, bevor ein
//   Gewicht gelesen wird.
use integer_llm_runtime::loader::load_model_fuer_netz;
use integer_llm_runtime::tokenizer::Tokenizer;
use myl_types::bls::BlsSecretKey;
use myl_types::hash::Hash;
use myl_types::ids::{EpochId, PodId, SegmentId};
use myl_types::inferenzauftrag::{Inferenzantwort, Inferenzauftrag};

use crate::coordinator::Coordinator;
use crate::entsiegelung::Klartextwerk;
use crate::shard::ShardNode;

/// Wie viele Shards die Probepipeline hat.
///
/// ⚑ **Fest, und das ist die Entscheidung vom 2026-09-03:** erst der Weg
/// mit festem `k`, dann die variable Knotenzahl. Ein Weg, der läuft,
/// lässt sich variabel machen; ein variabler Weg, den es nicht gibt,
/// lässt sich nicht prüfen.
pub const SHARDS: usize = 4;

/// ⚑ **Die Zahl muss mit der Gewichtsableitung übereinstimmen**, und
/// seit dem 2026-09-03 hält das der Übersetzer und nicht ein Kommentar.
///
/// `myl_tokenomics::vtfe::arbeitsverteilung_probe` rechnet genau so
/// viele Gewichte, wie hier Shards laufen. **Liefen sie auseinander,
/// wäre die Folge kein Fehler, sondern Stille:**
/// `zuschreiben_aus_abrechnung` wiese jede Position ausserhalb der
/// Gewichtsliste mit `PositionUnbekannt` ab, und der Pod bekäme für
/// seine Arbeit nichts. Genau dieser Ausgang war Fund 161.
const _: () = assert!(
    SHARDS as u64 == myl_tokenomics::vtfe::PROBE_SHARDS,
    "Shardzahl der Pipeline und der Gewichtsableitung sind auseinandergelaufen"
);

/// Der gleiche Schnitt von `ebenen` Ebenen auf [`SHARDS`] Shards, Rest
/// nach hinten: `[von, bis)` je Shard.
pub fn gleiche_grenzen(ebenen: usize) -> Vec<(usize, usize)> {
    (0..SHARDS).map(|s| (ebenen * s / SHARDS, ebenen * (s + 1) / SHARDS)).collect()
}

/// **Prüft Grenzen aus der Kette** (Stufe 4, 2026-10-22): [`SHARDS`]
/// Bereiche, lückenlos von 0 bis `ebenen`, keiner leer.
///
/// ⚑ **Abgelehnt statt angepasst.** Grenzen, die nicht passen, kommen von
/// einer anderen Zuteilung oder einem anderen Modell; ein Pod, der sie
/// zurechtrückte, rechnete einen Schnitt, den die Kette nicht kennt, und
/// bekäme seine Arbeit nach einem anderen gutgeschrieben.
pub fn grenzen_pruefen(grenzen: &[(usize, usize)], ebenen: usize) -> Result<Vec<(usize, usize)>, String> {
    if grenzen.len() != SHARDS {
        return Err(format!("{} Bereiche, der Pod hat {SHARDS} Shards", grenzen.len()));
    }
    let mut bis_dahin = 0;
    for &(von, bis) in grenzen {
        if von != bis_dahin || bis <= von {
            return Err(format!("Bereich {von} bis {bis} schliesst nicht an {bis_dahin} an oder ist leer"));
        }
        bis_dahin = bis;
    }
    if bis_dahin != ebenen {
        return Err(format!("die Bereiche enden bei {bis_dahin}, das Modell hat {ebenen} Ebenen"));
    }
    Ok(grenzen.to_vec())
}

/// Das Rechenwerk über einer geladenen Shard-Pipeline.
pub struct Pipelinewerk {
    /// ⚑ **Ohne Sperre** (2026-11-15): [`Coordinator::rechne`] nimmt
    /// `&self`, Sitzungen rechnen nebeneinander und werden je Shard
    /// gestapelt. 📌 Bis dahin ein `Mutex` um die ganze Anfrage, also eine
    /// nach der anderen und je Augenblick ein Shard von vier.
    koordinator: Coordinator,
    wortschatz: Tokenizer,
    pipeline: Hash,
    /// Wie viele Token höchstens, unabhängig vom Auftrag.
    ///
    /// ⚑ **Der Betreiber deckelt, nicht nur das Protokoll.** Wer eine
    /// schwache Maschine fährt, will nicht, dass ein Auftrag über
    /// `MAX_NEUE_TOKEN` sie minutenlang belegt.
    eigener_deckel: u32,
}

impl Pipelinewerk {
    /// Lädt Modell und Wortschatz und baut die Pipeline auf, im gleichen
    /// Schnitt.
    ///
    /// `pipeline` ist der gemessene Artefakt-Digest aus dem Register.
    pub fn laden(
        artefakte: &Path,
        pod: PodId,
        epoche: EpochId,
        pipeline: Hash,
        eigener_deckel: u32,
    ) -> Result<Self, String> {
        Self::laden_mit_grenzen(artefakte, pod, epoche, pipeline, eigener_deckel, None)
    }

    /// ⚑ **Wie [`Pipelinewerk::laden`], mit den Grenzen der Kette** (Stufe 4,
    /// 2026-10-22): je Shard `[von, bis)`, wie die Kette sie aus den Zusagen
    /// der Mitglieder schneidet. `None`: der gleiche Schnitt.
    pub fn laden_mit_grenzen(
        artefakte: &Path,
        pod: PodId,
        epoche: EpochId,
        pipeline: Hash,
        eigener_deckel: u32,
        grenzen: Option<&[(usize, usize)]>,
    ) -> Result<Self, String> {
        let modell = load_model_fuer_netz(artefakte).map_err(|e| format!("Modell laden: {e}"))?;
        let wortschatz = Tokenizer::from_file(
            artefakte
                .join("tokenizer.json")
                .to_str()
                .ok_or_else(|| "Artefaktpfad ist kein gueltiges UTF-8".to_string())?,
        )
        .map_err(|e| format!("Wortschatz laden: {e}"))?;

        let layer = modell.num_layers;
        let modell = Arc::new(modell);
        let bereiche = match grenzen {
            None => gleiche_grenzen(layer),
            Some(g) => grenzen_pruefen(g, layer)?,
        };
        let mut shards = Vec::with_capacity(SHARDS);
        for (s, &(von, bis)) in bereiche.iter().enumerate() {
            // ⚑ **Ein Schlüssel je Shard, abgeleitet und nicht zufällig.**
            // Ein Probelauf soll bei gleichem Aufbau dieselben
            // Unterschriften liefern, sonst ist „bitgleich" nicht
            // prüfbar. Für einen echten Pod kommt der Schlüssel aus der
            // Identität des Miners und nicht von hier.
            let ikm = [(s as u8 + 1).wrapping_mul(17); 32];
            let sk = BlsSecretKey::key_gen(&ikm).map_err(|e| format!("BLS: {e:?}"))?;
            shards.push(Arc::new(ShardNode::new(
                s,
                von,
                bis,
                s == 0,
                s == SHARDS - 1,
                Arc::clone(&modell),
                sk,
                u64::from(eigener_deckel),
            )));
        }
        Ok(Self {
            koordinator: Coordinator::new(pod, epoche, shards),
            wortschatz,
            pipeline,
            eigener_deckel,
        })
    }

    /// Wie viele Shards die Pipeline hat.
    /// **Der Inhalt des Bündels**, das dieser Pod gerade einreichen würde,
    /// ohne Unterschriften (`Coordinator::build_poi_bundle`): zur Einsicht und
    /// zum Vergleich zweier Zwillinge (Stufe 1).
    pub fn buendelinhalt(&self) -> Result<myl_types::PoIBundle, String> {
        self.koordinator.build_poi_bundle()
    }

    pub fn shardzahl(&self) -> u32 {
        SHARDS as u32
    }

    /// Wie viele Sitzungen die Shards gerade halten.
    ///
    /// ⚑ **Damit eine Zusicherung auf die Verdrahtung zeigen kann**
    /// (Fund 164). Der erste Entwurf der Räumung hatte einen Test, der
    /// `sitzung_abschliessen` selbst rief; die Gegenprobe, den Aufruf in
    /// `rechne` zu streichen, blieb deshalb **grün**. Eine Zusicherung
    /// über einen Aufruf muss über den Weg gehen, der ihn tut.
    pub fn gehaltene_sitzungen(&self) -> usize {
        self.koordinator.gehaltene_sitzungen()
    }
}

impl Klartextwerk for Pipelinewerk {
    fn rechne(&self, auftrag: &Inferenzauftrag, prompt: &[u8]) -> Inferenzantwort {
        let sitzung = auftrag.sitzung;
        let Ok(text) = core::str::from_utf8(prompt) else {
            // ⚑ **Ein Prompt ist Text.** Bytes, die keiner sind, kommen
            // nicht aus einem Wortschatz zurück; sie hier zu erraten
            // hiesse, etwas anderes zu rechnen als das Gefragte.
            return Inferenzantwort::Abgelehnt { sitzung };
        };
        let eingabe: Vec<u32> = self
            .wortschatz
            .encode(text)
            .iter()
            .map(|t| *t as u32)
            .collect();
        if eingabe.is_empty() {
            return Inferenzantwort::Abgelehnt { sitzung };
        }
        // ⚑ **Der Hoechstbetrag des Auftrags** (Fund 711), wie im
        // [`crate::podwerk::Podwerk`]: Kostet schon der Prompt mehr, wird
        // nicht gerechnet; sonst wird die Ausgabe so gekuerzt, dass die
        // Abrechnung ihn nicht uebersteigt.
        let Some(im_rahmen) = auftrag.neue_token_im_rahmen(eingabe.len() as u64) else {
            return Inferenzantwort::Ungedeckt { sitzung, prompt_token: eingabe.len() as u64 };
        };
        // ⚑ **Der Deckel des Betreibers schlägt den des Auftrags**, und
        // beide sind Obergrenzen: Wer weniger bekommt, als er verlangt
        // hat, bekommt trotzdem eine Antwort.
        let deckel = u64::from(im_rahmen.min(self.eigener_deckel));

        let koordinator = &self.koordinator;
        let lauf = koordinator.rechne(sitzung, &eingabe, deckel);
        let token = lauf.token;
        // ⚑ **Das Segment ist der Faden zur bezeugten Arbeit.** Es
        // entsteht beim Rechnen; ohne es hätte der Nutzer Token und
        // keine Möglichkeit, sie einer Abrechnung zuzuordnen.
        let segment = lauf.letztes_segment.unwrap_or(SegmentId::new([0u8; 32]));
        // ⚑ **Und jetzt ist die Sitzung vorbei** (Fund 164, 2026-09-04).
        //
        // Hier stand nichts, und deshalb behielt jeder Shard den
        // KV-Cache und den Dekodier-Digest **jeder je gerechneten
        // Anfrage**, für immer. Das Gateway vergibt je Anfrage eine neue
        // Sitzungsnummer und `run_prompt` füllt immer ab Position 0 vor;
        // kein Aufrufer hat je eine Sitzung fortgesetzt, der Cache war
        // also geschrieben und nie wieder gelesen.
        //
        // ⚑ **Nach dem Lesen des Segments und nicht davor**: Der Digest
        // gehört zur Sitzung, und wer vorher räumte, nähme ihn weg.
        // Sonst gilt die schlichte Regel: Was zu einer Anfrage gehört,
        // wird frei, sobald sie fertig ist.
        koordinator.sitzung_abschliessen(sitzung);

        let ausgabe: Vec<usize> = token.iter().map(|t| *t as usize).collect();
        let token_zahl = token.len() as u64;
        Inferenzantwort::Ergebnis {
            sitzung,
            token,
            segment,
            prompt_token: eingabe.len() as u64,
            text: self.wortschatz.decode(&ausgabe),
            // Ohne Pod keine Epoche eines Koordinators; die Tür bucht dann
            // auf die Epoche, in der die Anfrage begann.
            epoche: 0,
            durchlaeufe: myl_types::inferenzauftrag::preis(eingabe.len() as u64, token_zahl),
        }
    }

    fn pipeline(&self) -> Hash {
        self.pipeline
    }

    fn shards(&self) -> u32 {
        SHARDS as u32
    }
}
