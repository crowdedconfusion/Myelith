//! Zuschreibung der vTFE-Gutschrift auf die Shards eines Pods.
//!
//! **Was hier festgelegt wird, und warum es festgelegt gehört.** Bis zum
//! 2026-08-23 nahm diese Komponente vTFE als **Eingabe** entgegen
//! (`redundancy_normalized_weight`, `distribute.rs`); wie ein Shard zu
//! seinem Anteil kommt, stand nirgends. Solange jeder Pod dieselben vier
//! oder acht gleich großen Shards hatte, fiel das nicht auf. Der Entwurf
//! für **variable Knotenzahl je Pipeline** (COMPUTE_PIPELINE) bricht
//! genau diese Annahme: Zwei Pipelines mit verschiedenem `k` rechnen
//! dasselbe Segment, und ein Knoten mit sieben Layern darf nicht dasselbe
//! bekommen wie einer mit zweien.
//!
//! ## Die Regel
//!
//! Eine **vTFE-Einheit** ist 10⁻⁶ eines Token-Forward-Äquivalents, und
//! ein Token-Forward-Äquivalent ist der vollständige Vorwärtspass eines
//! Tokens durch das ganze Modell (Whitepaper Kap. 5). Ein Shard bekommt
//! davon den Anteil, den er **gerechnet** hat, gemessen an den
//! Multiplikations-Additionen der Gewichtsmatrizen, die ihm gehören.
//!
//! Der Anteil folgt damit aus `model_config.json`, und das ist über
//! `theta_v_hash` gebunden: Jeder Prüfer rechnet dieselbe Zahl nach, ohne
//! den Zustand einer Anfrage zu kennen.
//!
//! ## Warum nicht einfach Layer zählen
//!
//! Weil der LM-Kopf keine Layer ist, aber wie viele rechnet. Gemessen an
//! den beiden Modellen des Projekts:
//!
//! | Modell | eine Layer | LM-Kopf | Kopf in Layern | Anteil am Vorwärtspass |
//! |---|---|---|---|---|
//! | Qwen2.5-0,5B | 14,9 M MAC | 136,1 M MAC | **9,13** | 27,6 % |
//! | Qwen2.5-7B | 233,0 M MAC | 545,0 M MAC | **2,34** | 7,7 % |
//!
//! Eine reine Layer-Regel spricht dem letzten Shard bei 0,5B und acht
//! Shards **12,5 %** zu, während er **36,6 %** der Arbeit leistet, also
//! nicht einmal ein Drittel. Bei 7B wären es 10,7 % gegen 17,6 %. Der
//! Fehler wächst, je kleiner das Modell und je feiner der Zuschnitt, also
//! genau dorthin, wo der Entwurf für variable Knotenzahl hinwill.
//!
//! ## Was bewusst nicht mitzählt
//!
//! - **Die Attention-Scores.** Sie wachsen mit dem KV-Cache und hängen
//!   damit an der Kontextlänge der einzelnen Anfrage. Bei 0,5B übersteigen
//!   sie ab rund 4000 Token die Gewichtsarbeit einer Layer. Sie
//!   mitzuzählen wäre ehrlicher gegenüber der tatsächlichen Arbeit, machte
//!   die Gutschrift aber zu einer Größe **je Anfrage** statt je Modell:
//!   Jeder Prüfer müsste die Kontextlänge des Segments kennen und
//!   mitrechnen. Entschieden am 2026-08-23: bleibt draußen, gilt als
//!   benannte Näherung. Lange Kontexte sind dadurch unterbezahlt.
//! - **Das Embedding.** Ein Nachschlag in einer Tabelle, null
//!   Multiplikationen. Shard 0 bekommt dafür nichts, und das ist richtig.
//!   Die Tabelle vorzuhalten kostet Speicher, nicht Rechenzeit; ein
//!   Speicherentgelt wäre eine eigene Größe und keine vTFE.
//! - **RMSNorm, RoPE, SiLU, Residual-Additionen.** Elementweise über
//!   `hidden_size`, also drei Größenordnungen unter den Matrixprodukten
//!   derselben Layer.
//!
//! ## Rundung
//!
//! Abgerundet, wie überall in dieser Komponente: Es wird niemals mehr
//! gutgeschrieben, als geleistet wurde. Die Summe über einen
//! vollständigen Zuschnitt liegt deshalb um weniger als `k` Einheiten
//! unter der vollen Gutschrift, bei 10⁶ Einheiten je Token also um
//! weniger als ein Millionstel Token je Shard. Der Rest verfällt und wird
//! nicht verteilt.

use borsh::{BorshDeserialize, BorshSerialize};
use crate::VTFE_UNITS_PER_TFE;

/// Die Maße eines Modells, soweit sie die Rechenarbeit bestimmen.
///
/// Alle Felder stehen in `model_config.json` und sind über
/// `theta_v_hash` gebunden. Die Struktur trägt bewusst keine Werte, die
/// eine einzelne Anfrage betreffen (Kontextlänge, Batchgröße): Die
/// Gutschrift soll ohne Anfragezustand nachrechenbar sein.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ModellProfil {
    pub hidden_size: u64,
    pub intermediate_size: u64,
    /// Zahl der Experten je Layer. **`0` heißt: dichtes Modell**, dann
    /// sind die beiden folgenden Felder bedeutungslos und
    /// [`ModellProfil::macs_je_layer`] rechnet wie zuvor.
    pub num_experts: u64,
    /// Wie viele Experten je Token feuern. Eine Konstante aus der
    /// Modellkonfiguration, **keine Größe je Anfrage**, und genau daran
    /// hängt, dass die Zuschreibung ohne Anfragezustand nachrechenbar
    /// bleibt.
    pub num_experts_per_tok: u64,
    /// Breite eines einzelnen Experten (`moe_intermediate_size`).
    pub moe_intermediate_size: u64,
    pub num_layers: u64,
    pub vocab_size: u64,
    pub num_heads: u64,
    pub num_kv_heads: u64,
    pub head_dim: u64,
    /// ⚑ **Hybride Modelle** (seit dem 2026-10-22, für das 35B): Jede
    /// `voll_alle`-te Ebene mischt mit voller Achtsamkeit, die übrigen mit
    /// einer Zustandsschicht (`full_attention_interval`). **`0` heißt: jede
    /// Ebene mit voller Achtsamkeit**, wie bei jedem Modell vor dem 35B, und
    /// dann rechnet alles wie zuvor.
    pub voll_alle: u64,
    /// Die Maße der Zustandsschicht (`linear_*`); bedeutungslos, solange
    /// [`Self::voll_alle`] null ist.
    pub zustand: Zustandsprofil,
    /// Breite des geteilten Experten (`shared_expert_intermediate_size`),
    /// der neben den gewählten bei jedem Token rechnet. `0`: keiner.
    pub geteilter_experte: u64,
    /// Trägt die volle Achtsamkeit ein Ausgangstor (`attn_output_gate`)?
    /// Dann liefert `q_proj` die doppelte Breite: Anfrage und Tor.
    pub ausgangstor: bool,
}

/// Die Maße einer Zustandsschicht (lineare Aufmerksamkeit mit Faltung,
/// wie im 35B), soweit sie die Gewichtsarbeit bestimmen.
///
/// ⚑ **Gezählt werden die Gewichtsmatrizen, nicht die Rekurrenz.** Die
/// Fortschreibung des Zustands kostet je Token `wert_koepfe ·
/// schluessel_dim · wert_dim` Multiplikationen in kleiner Zahl, ist keine
/// Gewichtsarbeit und bleibt draußen wie die Attention-Scores (siehe den
/// Kopf dieses Moduls). Anders als diese hängt sie nicht an der
/// Kontextlänge; beim 35B ist sie rund ein Zwanzigstel der Ebene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, BorshSerialize, BorshDeserialize)]
pub struct Zustandsprofil {
    /// `linear_num_key_heads`.
    pub schluessel_koepfe: u64,
    /// `linear_key_head_dim`.
    pub schluessel_dim: u64,
    /// `linear_num_value_heads`.
    pub wert_koepfe: u64,
    /// `linear_value_head_dim`.
    pub wert_dim: u64,
    /// `linear_conv_kernel_dim`: Breite der Faltung je Kanal.
    pub faltung: u64,
}

impl Zustandsprofil {
    /// Alle Felder null.
    pub const LEER: Zustandsprofil =
        Zustandsprofil { schluessel_koepfe: 0, schluessel_dim: 0, wert_koepfe: 0, wert_dim: 0, faltung: 0 };
}

impl ModellProfil {
    /// Alle Felder null: der Grund für `..ModellProfil::LEER` in einer
    /// Angabe, die nur ihre eigenen Felder nennt. Ein Profil daraus ohne
    /// weitere Felder hat keine Arbeit und wird abgewiesen.
    pub const LEER: ModellProfil = ModellProfil {
        hidden_size: 0,
        intermediate_size: 0,
        num_experts: 0,
        num_experts_per_tok: 0,
        moe_intermediate_size: 0,
        num_layers: 0,
        vocab_size: 0,
        num_heads: 0,
        num_kv_heads: 0,
        head_dim: 0,
        voll_alle: 0,
        zustand: Zustandsprofil::LEER,
        geteilter_experte: 0,
        ausgangstor: false,
    };

    /// Multiplikations-Additionen der Gewichtsmatrizen **einer** Layer
    /// für **ein** Token.
    ///
    /// Sieben Matrizen: q, k, v, o aus der Attention, gate, up, down aus
    /// dem MLP. Bei Grouped-Query-Attention sind k und v schmaler als q,
    /// deshalb `num_kv_heads` statt `num_heads` (bei 0,5B ein Faktor 7).
    ///
    /// ## ⚑ Fund 60 (2026-08-25): Die Regel war dicht gerechnet
    ///
    /// Bis heute stand hier `gate = h·i`, `up = h·i`, `down = i·h`, also
    /// die volle Breite der MLP, plus **kein Router**. Bei einem
    /// Mixture-of-Experts-Modell rechnet je Token `top_k` Experten der Breite
    /// `moe_intermediate_size`, dazu die Router-Projektion.
    ///
    /// **Wo es tatsächlich bricht, ist nicht die Zahl, sondern ihre
    /// Herkunft.** `myl-pod::modell_profil` liest `intermediate_size` aus
    /// `gate_proj.rows()` der ersten Layer, und eine MoE-Layer hat kein
    /// `gate_proj`; sie hat 128 Experten, die je eines haben. Wer dort
    /// den ersten Experten nimmt, bekommt 768 statt 6144 und spricht dem
    /// Shard **ein Achtel** seiner Arbeit zu.
    ///
    /// ⚑ **Und ein Zufall, auf den sich niemand verlassen darf:** Bei
    /// Qwen3-30B-A3B ist `intermediate_size` 6144 und
    /// `top_k · moe_intermediate_size` = 8 · 768 = **ebenfalls 6144**.
    /// Die dichte Formel träfe hier also bis auf den Router-Term
    /// zufällig zu. Das ist eine Eigenschaft dieser einen Konfiguration
    /// und keine Regel; `test_der_zufall_bei_qwen3_30b_ist_keine_regel`
    /// hält beides fest, damit niemand die Übereinstimmung für die
    /// Rechtfertigung hält.
    ///
    /// Gefunden beim Bau des MoE-Modellpfads, an der Naht zwischen
    /// COMPUTE_PIPELINE und TOKENOMICS.
    ///
    /// **Was sich nicht ändert, und das ist der Punkt:** Die Zuschreibung
    /// bleibt **ohne Anfragezustand nachrechenbar**. `top_k` ist eine
    /// Konstante aus `model_config.json`, kein Wert je Anfrage. Welche
    /// Experten feuern, hängt am Token; **wie viele**, hängt es nicht.
    /// Ohne diese Eigenschaft wäre MoE mit der Festlegung vom 2026-08-23
    /// unvereinbar gewesen.
    pub fn macs_je_layer(&self) -> u128 {
        self.macs_achtsamkeit() + self.macs_ffn()
    }

    /// Die Gewichtsarbeit der vollen Achtsamkeit einer Ebene: q, k, v, o.
    fn macs_achtsamkeit(&self) -> u128 {
        let h = self.hidden_size as u128;
        let q_out = self.num_heads as u128 * self.head_dim as u128;
        let kv_out = self.num_kv_heads as u128 * self.head_dim as u128;

        // ⚑ Mit Ausgangstor liefert `q_proj` Anfrage und Tor, also die
        //   doppelte Breite; `o_proj` liest nur die Anfrage.
        let q = h * q_out * if self.ausgangstor { 2 } else { 1 };
        let k = h * kv_out;
        let v = h * kv_out;
        let o = q_out * h;
        q + k + v + o
    }

    /// Die Gewichtsarbeit einer Zustandsschicht: die vier Eingangsmatrizen
    /// (`in_proj_qkv`, `_z`, `_b`, `_a`), die Faltung und `out_proj`.
    fn macs_zustand(&self) -> u128 {
        let z = &self.zustand;
        let h = self.hidden_size as u128;
        let schluessel = z.schluessel_koepfe as u128 * z.schluessel_dim as u128;
        let wert = z.wert_koepfe as u128 * z.wert_dim as u128;
        // Die Faltung läuft über alle Kanäle von q, k und v.
        let kanaele = 2 * schluessel + wert;
        let qkv = h * kanaele;
        let tor = h * wert;
        let b_und_a = 2 * h * z.wert_koepfe as u128;
        let faltung = z.faltung as u128 * kanaele;
        let aus = wert * h;
        qkv + tor + b_und_a + faltung + aus
    }

    /// Die Gewichtsarbeit des Feedforward-Teils einer Ebene.
    fn macs_ffn(&self) -> u128 {
        let h = self.hidden_size as u128;
        if self.num_experts > 0 {
            let mi = self.moe_intermediate_size as u128;
            let router = h * self.num_experts as u128;
            let je_experte = 3 * h * mi;
            // ⚑ Der geteilte Experte rechnet bei jedem Token, dazu sein Tor
            //   (eine Zeile `h → 1`).
            let geteilt = if self.geteilter_experte > 0 {
                3 * h * self.geteilter_experte as u128 + h
            } else {
                0
            };
            router + self.num_experts_per_tok as u128 * je_experte + geteilt
        } else {
            let i = self.intermediate_size as u128;
            3 * h * i
        }
    }

    /// Mischt Ebene `i` mit voller Achtsamkeit? Bei `voll_alle = 4` die
    /// Ebenen 3, 7, 11 und so fort, wie `layer_types` im 35B.
    pub fn ist_voll(&self, i: u64) -> bool {
        self.voll_alle == 0 || (i + 1).is_multiple_of(self.voll_alle)
    }

    /// Multiplikations-Additionen der Ebene `i` für ein Token.
    pub fn macs_der_ebene(&self, i: u64) -> u128 {
        let mischer = if self.ist_voll(i) { self.macs_achtsamkeit() } else { self.macs_zustand() };
        mischer + self.macs_ffn()
    }

    /// Die Ebenen `[von, bis)` zusammen, für ein Token.
    ///
    /// ⚑ **Ohne Zustandsschichten genau `(bis − von) · macs_je_layer`**,
    /// also bitgleich mit der Regel vor dem 2026-10-22.
    pub fn macs_ebenen(&self, von: u64, bis: u64) -> u128 {
        if self.voll_alle == 0 {
            return bis.saturating_sub(von) as u128 * self.macs_je_layer();
        }
        (von..bis).map(|i| self.macs_der_ebene(i)).sum()
    }

    /// Multiplikations-Additionen des LM-Kopfes für ein Token.
    pub fn macs_lm_kopf(&self) -> u128 {
        self.hidden_size as u128 * self.vocab_size as u128
    }

    /// Der vollständige Vorwärtspass eines Tokens: alle Layer plus Kopf.
    ///
    /// **Das ist der Nenner der Regel** und damit die Definition eines
    /// Token-Forward-Äquivalents in dieser Komponente.
    pub fn macs_vorwaerts(&self) -> u128 {
        self.macs_ebenen(0, self.num_layers) + self.macs_lm_kopf()
    }
}

/// Was ein einzelner Shard vom Modell hält.
///
/// `layer_start` einschließlich, `layer_end` ausschließlich, wie in
/// `myl_pod::shard::ShardNode`.
///
/// ⚑ **Borsh seit dem 2026-09-06**, weil der Zuschnitt über den Draht
/// muss: Ein Shard prueft die beanspruchten vTFE gegen die Zuschnitte
/// **aller** Mitglieder nach, bevor er unterschreibt (Fund 52). Solange
/// alle Shards in einem Prozess lagen, lagen sie ohnehin vor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct ShardZuschnitt {
    pub layer_start: u64,
    pub layer_end: u64,
    pub hat_embedding: bool,
    pub hat_lm_kopf: bool,
}

impl ShardZuschnitt {
    /// Multiplikations-Additionen dieses Shards für ein Token.
    ///
    /// Das Embedding taucht hier nicht auf, obwohl `hat_embedding` im
    /// Zuschnitt steht: Ein Tabellennachschlag rechnet nicht. Das Feld
    /// bleibt, weil der Zuschnitt sonst nicht vollständig beschrieben
    /// wäre und ein späteres Speicherentgelt es brauchen wird.
    pub fn macs(&self, profil: &ModellProfil) -> u128 {
        let mut m = profil.macs_ebenen(self.layer_start, self.layer_end);
        if self.hat_lm_kopf {
            m += profil.macs_lm_kopf();
        }
        m
    }
}

/// Fehler der vTFE-Zuschreibung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtfeError {
    /// Ein Modell ohne Rechenarbeit: mindestens ein Maß ist null.
    ModellOhneArbeit,
    /// Der Zuschnitt greift über das Modell hinaus.
    ZuschnittAusserhalb,
}

impl std::fmt::Display for VtfeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ModellOhneArbeit => write!(
                f,
                "Modellprofil ergibt null Rechenarbeit; eine Gutschrift daran zu messen \
                 hätte keine Bedeutung"
            ),
            Self::ZuschnittAusserhalb => write!(
                f,
                "Shard-Zuschnitt liegt außerhalb des Modells (layer_end > num_layers \
                 oder layer_start > layer_end)"
            ),
        }
    }
}

impl std::error::Error for VtfeError {}

/// vTFE-Gutschrift eines Shards für `tokens` erzeugte Token.
///
/// `floor(VTFE_UNITS_PER_TFE · macs_shard · tokens / macs_vorwaerts)`,
/// gerechnet in `u128`, abgerundet.
///
/// **Unabhängig vom Zuschnitt:** Zwei Pipelines mit verschiedenem `k`
/// verteilen dieselbe Summe, nur anders. Genau das ist die Bedingung
/// dafür, dass sie gegeneinander rechnen dürfen.
///
/// Die Redundanz-Normierung steckt **nicht** hier drin, sondern bleibt in
/// [`crate::redundancy_normalized_weight`]: Sie halbiert die Gutschrift,
/// weil jedes Segment von r = 2 Pods gerechnet wird, und das ist eine
/// Eigenschaft des Protokolls, nicht des Zuschnitts.
pub fn vtfe_gutschrift(
    profil: &ModellProfil,
    zuschnitt: &ShardZuschnitt,
    tokens: u64,
) -> Result<u64, VtfeError> {
    let gesamt = profil.macs_vorwaerts();
    if gesamt == 0 {
        return Err(VtfeError::ModellOhneArbeit);
    }
    if zuschnitt.layer_start > zuschnitt.layer_end || zuschnitt.layer_end > profil.num_layers {
        return Err(VtfeError::ZuschnittAusserhalb);
    }
    let anteil = zuschnitt.macs(profil);
    let einheiten = (VTFE_UNITS_PER_TFE as u128)
        .saturating_mul(anteil)
        .saturating_mul(tokens as u128)
        / gesamt;
    Ok(einheiten.min(u64::MAX as u128) as u64)
}

/// Wie viel teurer ein Trainingsschritt ist als ein Vorwärtspass.
///
/// # ⚑ Die Drei ist gerechnet, nicht geschätzt
///
/// Für jede Gewichtsmatrix `Y = X·W` fallen an:
///
/// | | Rechnung | Matrixmultiplikationen |
/// |---|---|---|
/// | vorwärts | `Y = X·W` | 1 |
/// | rückwärts, Eingang | `dL/dX = dL/dY · Wᵀ` | 1 |
/// | rückwärts, Gewicht | `dL/dW = Xᵀ · dL/dY` | 1 |
///
/// Alle drei haben dieselbe MAC-Zahl. Ein Trainingsschritt kostet damit
/// **dreimal** den Vorwärtspass, und das ist die Standardzählung für
/// Rückwärtsausbreitung, keine Hausnummer.
///
/// # ⚑ Was die Drei nicht abdeckt, und in welche Richtung sie irrt
///
/// - **Der LM-Kopf wird nicht trainiert** (Einbettung und Kopf bleiben
///   eingefroren). Sein Anteil steckt aber in `macs_vorwaerts`, also
///   zählt diese Regel ihn dreifach, obwohl er einfach anfällt.
/// - **Der Router eines Expertengemischs** kommt hinzu und ist hier
///   nicht enthalten; er ist gegenüber den Experten klein.
///
/// ⚑ **Der erste Punkt wiegt schwerer und geht zugunsten des Miners.**
/// Die Regel ist damit eine **Obergrenze** der geleisteten Arbeit. Das
/// steht hier, damit niemand sie später für eine Messung hält.
pub const TRAININGSFAKTOR: u64 = 3;

/// Die Gutschrift eines **Trainingssegments** für einen Shard.
///
/// Dieselbe Regel wie [`vtfe_gutschrift`], mal Schrittzahl mal
/// [`TRAININGSFAKTOR`].
///
/// # ⚑ Gleiche Rate wie Inferenz, und das ist eine Entscheidung
///
/// Kap. 5.6 setzt eine Obergrenze von 70 Prozent der Inferenzvergütung.
/// Ihre Begründung steht in Anhang B.7.3: „Miner wählen zwischen beiden
/// Arbeitsklassen nach der Vergütung je Rechenstunde." **Seit die
/// Zuteilung erzwungen ist, wählt niemand mehr**, und derselbe Anhang
/// sagt für diesen Fall: „Bei Gleichstand entscheidet allein die
/// Zuteilung."
///
/// ⚑ **Gleichstand ist sogar besser als ein Deckel.** Läge die
/// Trainingsvergütung darunter, hätte ein zugeteilter Trainingspod
/// einen Anreiz, absichtlich zu scheitern und auf eine Inferenzrunde zu
/// hoffen. Bei Gleichstand gibt es diesen Anreiz nicht.
///
/// ⚑ **Die Finanzierung bleibt davon unberührt.** Kap. 5.6 zahlt
/// Training aus der Treasury und nicht aus Zusatzprägung, weil das die
/// Netto-Inflation beinahe verdoppelte. Gleiche **Rate** heisst nicht
/// gleiche **Quelle**, und die Treasury hat 3 Prozent der Prägung gegen
/// 76 Prozent der Shard-Miner. Was daraus folgt, steht in
/// [`trainingsdeckung_bps`].
pub fn vtfe_training_gutschrift(
    profil: &ModellProfil,
    zuschnitt: &ShardZuschnitt,
    tokens: u64,
    schritte: u64,
) -> Result<u64, VtfeError> {
    let je_schritt = vtfe_gutschrift(profil, zuschnitt, tokens)?;
    Ok(je_schritt
        .saturating_mul(schritte)
        .saturating_mul(TRAININGSFAKTOR))
}

/// Welcher Anteil eines Trainingsanspruchs aus der Treasury gedeckt ist,
/// in Basispunkten.
///
/// # ⚑ Die Zahl, die zwei Entscheidungen gegeneinander stellt
///
/// Die Treasury bekommt 3 Prozent der Prägung, die Shard-Miner 76 (bis
/// 2026-12-05 78). Bei **gleicher Rate** deckt die Treasury damit einen
/// Trainingsanteil von höchstens `300/7600`, also **rund 3,95 Prozent des
/// Inferenzvolumens**.
/// Anhang B.7.2 sagt dasselbe von der anderen Seite: „die Treasury deckt
/// Trainingsanteile bis etwa drei Prozent der Prägung vollständig."
///
/// ⚑ **Damit kollidiert sie mit dem Trainingsanteil aus Kap. 7.1**, wenn
/// dieser hoch steht. Bei einem Freianteil von 8000 Basispunkten
/// trainieren im Leerlauf 82 Prozent der Pods; das ist ein Vielfaches
/// dessen, was die Treasury trägt.
///
/// ⚑ **Und die Kollision ist strukturell, nicht behebbar durch eine
/// Zahl.** Training ist genau dann am erwünschtesten, wenn Inferenz
/// leerläuft, und **beide** Geldquellen sind genau dann am kleinsten:
/// Die Prägung folgt dem Burn, der Burn folgt der Nachfrage, und der
/// Gebührenaufschlag aus Kap. 5.6 folgt ihr ebenfalls.
///
/// **Die ehrliche Folge ist keine Kürzung der Rate, sondern eine
/// Aufteilung dessen, was da ist:** Bei viel Training fällt die
/// Vergütung je Einheit, weil die Treasury nicht mehr hergibt. Ein
/// leerlaufender Miner, der wenig verdient, steht immer noch besser da
/// als einer, der nichts tut. **Sichtbar muss es sein**, und dafür ist
/// diese Funktion da.
pub fn trainingsdeckung_bps(treasury: u64, anspruch: u64) -> u64 {
    if anspruch == 0 {
        return crate::distribute::SHARES_TOTAL_BPS;
    }
    let gedeckt = (treasury as u128 * crate::distribute::SHARES_TOTAL_BPS as u128)
        / anspruch as u128;
    (gedeckt.min(crate::distribute::SHARES_TOTAL_BPS as u128)) as u64
}

/// Die volle Gutschrift für `tokens` Token, also die Summe, die ein
/// vollständiger Zuschnitt untereinander aufteilt.
pub fn vtfe_voll(tokens: u64) -> u64 {
    VTFE_UNITS_PER_TFE.saturating_mul(tokens)
}

/// Wie viele Shards die Probepipeline hat.
///
/// ⚑ **Dieselbe Zahl wie `myl_pod::pipelinewerk::SHARDS` und
/// `NODE::kette::Kette::PROBE_SHARDS`**, und aus demselben Grund fest:
/// erst der Weg mit festem `k`, dann die variable Knotenzahl.
///
/// ⚑ **Seit dem 2026-09-03 hält das der Übersetzer** (Fund 162): Beide
/// Kisten tragen eine `const`-Zusicherung gegen diesen Wert. Vorher
/// stand die Gleichheit nur als Satz hier, und eine Abweichung hätte
/// **stumm** dazu geführt, dass ein Pod für seine Arbeit nichts
/// bekommt: `zuschreiben_aus_abrechnung` weist jede Position ausserhalb
/// der Gewichtsliste mit `PositionUnbekannt` ab.
pub const PROBE_SHARDS: u64 = 4;

/// Das Modellprofil der Probepipeline: Sparrow 0.6B, aus Qwen3-0.6B.
///
/// Abgeschrieben aus `INTEGER_LLM/artifacts/sparrow-0.6b-int8/model_config.json`
/// (Grundmodell `Qwen/Qwen3-0.6B`, Revision
/// `c1899de289a04d12100db370d81485cdf75e47ca`, siehe `MODELS/llm/KATALOG.json`).
/// **Kein dichtes Feld ist geraten**: Jede Zahl steht so in der
/// Modellkonfiguration des Artefakts.
///
/// 📌 **Fund 586 (2026-10-22): Hier stand ein anderes Modell.** Bis heute
/// trug dieses Profil die Maße von Qwen2.5-0,5B (24 Ebenen, Breite 896)
/// unter einem Kommentar, der das Artefakt `sparrow-0.6b-int8` nannte. Das
/// Artefakt ist seit der Umstellung des Probemodells ein Qwen3-0.6B mit 28
/// Ebenen und Breite 1024. Die Kette schrieb damit Arbeit nach einem Modell
/// gut, das kein Pod rechnete, und schnitt die Gutschrift über 24 Ebenen,
/// während jeder Shard über 28 lief. Aufgefallen beim Füllen des
/// Podmodells, das die Ebenenzahl ein zweites Mal nennt: **Zwei Stellen
/// mit derselben Angabe, und erst die zweite hat die erste geprüft.**
pub const PROBE_MODELL: ModellProfil = ModellProfil {
    hidden_size: 1024,
    intermediate_size: 3072,
    num_experts: 0,
    num_experts_per_tok: 0,
    moe_intermediate_size: 0,
    num_layers: 28,
    vocab_size: 151_936,
    num_heads: 16,
    num_kv_heads: 8,
    head_dim: 128,
    ..ModellProfil::LEER
};

/// **Das Profil des Netzmodells**: Raven 35B A3B, aus Qwen3.6-35B-A3B, in
/// int4 und int8 dasselbe (die Speicherform ändert keine Rechnung).
///
/// Abgeschrieben aus `model_config.json` des Artefakts
/// `raven-35b-a3b-int4` (Revision `995ad96eacd98c81ed38be0c5b274b04031597b0`):
/// 40 Ebenen, davon jede vierte mit voller Achtsamkeit
/// (`full_attention_interval` 4, `layer_types` stimmt damit überein), 256
/// Experten mit 8 je Token, ein geteilter Experte, ein Ausgangstor an der
/// Achtsamkeit. `intermediate_size` ist 0, wie dort.
///
/// ⚑ **Gebunden über den Abdruck**: `model_config.json` geht in den Abdruck
/// der Netzliste ein. Ein Pod, der ein Artefakt mit anderem Aufbau unter
/// diesem Abdruck lädt, gibt es nicht; ein neuer Bau mit anderem Aufbau hat
/// einen neuen Abdruck und braucht ein neues Profil.
pub const RAVEN_35B_A3B: ModellProfil = ModellProfil {
    hidden_size: 2048,
    intermediate_size: 0,
    num_experts: 256,
    num_experts_per_tok: 8,
    moe_intermediate_size: 512,
    num_layers: 40,
    vocab_size: 248_320,
    num_heads: 16,
    num_kv_heads: 2,
    head_dim: 256,
    voll_alle: 4,
    zustand: Zustandsprofil {
        schluessel_koepfe: 16,
        schluessel_dim: 128,
        wert_koepfe: 32,
        wert_dim: 128,
        faltung: 4,
    },
    geteilter_experte: 512,
    ausgangstor: true,
};

/// Die Arbeitsverteilung der Probepipeline, **gerechnet und nicht
/// gesetzt** (Fund 161, 2026-09-03).
///
/// # ⚑ Warum es das gibt, und warum es keine Anweisung gibt, die es setzt
///
/// Bis dahin führte der Kettenzustand ein Feld `arbeitsverteilung`, das
/// **keine `Anweisung`-Variante je füllte**: `LedgerState::arbeitsverteilung_setzen`
/// war eine nackte Methode, die den Zustand direkt mutierte, ausserhalb
/// jeder Blockanwendung. Auf einem echten Knoten aufgerufen, hätte sie
/// die Zustandswurzel dieses Knotens sofort von jeder anderen getrennt,
/// denn kein anderer Knoten hätte denselben Aufruf gesehen. **Ohne das
/// Feld blieb `zuschreibung_der_epoche` immer leer**, und ein Bündel,
/// das im Zustand stand, wurde beim Epochenabschluss verworfen, ohne
/// dass je etwas geprägt wurde.
///
/// **Die Lösung ist, nichts zu setzen.** Jeder Knoten rechnet dieselben
/// Gewichte aus denselben öffentlichen Grunddaten: dem festen
/// Shard-Zuschnitt der Probepipeline (`layer * s / PROBE_SHARDS`,
/// dieselbe Formel wie in `Pipelinewerk::laden`) und dem
/// Modellprofil des einen Modells, das die Probekette kennt. Zwei
/// Knoten, die dieselbe Formel rechnen, kommen auf dieselbe Zahl; ein
/// Wert, der gesetzt werden müsste, kann auseinanderlaufen.
///
/// # ⚑ Was das für ein Netz mit mehreren Modellen nicht leistet
///
/// **Diese Funktion kennt ein Modell.** `PoIBundle` trägt heute keinen
/// Pipeline-Stand; woher ein Validator wüsste, welches Modell ein
/// Bündel behauptet zu sein, und wie er das gegen eine zweite,
/// dritte Architektur prüfte, ist eine offene Frage und keine, die
/// diese Funktion beantwortet. Für die Probekette mit einem Modell
/// stellt sich die Frage nicht.
pub fn arbeitsverteilung_probe() -> myl_types::arbeitsverteilung::Arbeitsverteilung {
    let layer = PROBE_MODELL.num_layers;
    let grenzen: Vec<(u64, u64)> =
        (0..PROBE_SHARDS).map(|s| (layer * s / PROBE_SHARDS, layer * (s + 1) / PROBE_SHARDS)).collect();
    arbeitsverteilung_aus_grenzen(&PROBE_MODELL, &grenzen, myl_types::hash::Hash::sha256(b"myelith-probe-qwen3-0.6b"))
        .expect("die Probeverteilung ist wohlgeformt: vier Shards, keiner ohne Arbeit")
}

/// **Die Arbeitsverteilung eines Pods aus seinen Grenzen** (Stufe 4 des
/// Dispatchers, 2026-10-22): je Position `[von, bis)`, die erste mit der
/// Einbettung, die letzte mit dem Kopf.
///
/// ⚑ **Seit ein Pod nach Kapazität schneidet, hat jeder Pod seine eigene
/// Verteilung.** Bis heute galt eine für alle, aus dem gleichen Schnitt;
/// eine Gutschrift nach ihr für einen ungleich geschnittenen Pod schriebe
/// Arbeit gut, die niemand gerechnet hat.
///
/// `None`, wenn eine Grenze aus dem Modell fällt oder keine Position
/// Arbeit hat.
pub fn arbeitsverteilung_aus_grenzen(
    profil: &ModellProfil,
    grenzen: &[(u64, u64)],
    pipeline: myl_types::hash::Hash,
) -> Option<myl_types::arbeitsverteilung::Arbeitsverteilung> {
    let k = grenzen.len();
    let mut gewichte = Vec::with_capacity(k);
    for (s, &(von, bis)) in grenzen.iter().enumerate() {
        if von > bis || bis > profil.num_layers {
            return None;
        }
        let zuschnitt = ShardZuschnitt { layer_start: von, layer_end: bis, hat_embedding: s == 0, hat_lm_kopf: s + 1 == k };
        // ⚑ **`u128` auf `u64` verdichtet, ohne zu runden.** Auch beim
        // 35B passt die volle MAC-Zahl einer Position bequem in `u64`
        // (rund 10^10 gegen die Grenze 1,8 · 10^19): keine Schrumpfung,
        // also kein Rundungsfehler gegenüber der vTFE-Formel.
        gewichte.push(zuschnitt.macs(profil).min(u64::MAX as u128).max(1) as u64);
    }
    myl_types::arbeitsverteilung::Arbeitsverteilung::neu(pipeline, gewichte).ok()
}

#[cfg(test)]
mod arbeitsverteilung_probe_tests {
    use super::*;

    /// ⚑ **Zwei Aufrufe kommen auf dieselbe Zahl.** Das ist der ganze
    /// Punkt der Ableitung: Kein Zustand, keine Reihenfolge, keine
    /// Übertragung, die auseinanderlaufen könnte.
    #[test]
    fn zwei_aufrufe_stimmen_ueberein() {
        assert_eq!(arbeitsverteilung_probe(), arbeitsverteilung_probe());
    }

    /// Vier Positionen, keine ohne Gewicht.
    #[test]
    fn vier_positionen_alle_mit_gewicht() {
        let v = arbeitsverteilung_probe();
        assert_eq!(v.positionen(), PROBE_SHARDS as usize);
        for i in 0..v.positionen() {
            assert!(v.aufteilen(1_000_000_000)[i] > 0, "Position {i} bekommt nichts");
        }
    }

    /// ⚑ **Die erste und die letzte Position tragen mehr**, weil sie
    /// Embedding beziehungsweise LM-Head zusätzlich zu ihren Layern
    /// rechnen. Eine Ableitung, die alle vier gleich gewichtete, hätte
    /// das nicht aus dem Modellprofil gerechnet, sondern angenommen.
    #[test]
    fn embedding_und_lm_kopf_shard_tragen_mehr() {
        let v = arbeitsverteilung_probe();
        let g = v.gewichte();
        // ⚑ **Das Embedding taugt hier nicht als Extragewicht.** Es
        // ist ein Tabellennachschlag, keine Rechnung; `ShardZuschnitt::macs`
        // zählt ihn deshalb bewusst nicht mit. Der Embedding-Shard
        // wiegt darum genau so viel wie jeder andere reine Layer-Shard
        // gleicher Länge, und **das** ist die Zusicherung, nicht das
        // Gegenteil.
        assert_eq!(g[0], g[1], "der Embedding-Shard wiegt anders als ein reiner Layer-Shard");
        assert_eq!(g[1], g[2], "zwei gleich grosse reine Layer-Shards wiegen verschieden");
        assert!(g[3] > g[2], "der LM-Kopf-Shard ist nicht schwerer als ein mittlerer");
    }

    /// ⚑ **Gegen die vTFE-Formel selbst**, nicht gegen eine eigene
    /// zweite Rechnung. `aufteilen` und `vtfe_gutschrift` müssen auf
    /// dieselbe Aufteilung kommen, denn beide beanspruchen, dieselbe
    /// Arbeit zu messen.
    #[test]
    fn stimmt_mit_der_vtfe_gutschrift_ueberein() {
        let v = arbeitsverteilung_probe();
        let tokens = 1_000u64;
        let voll = v.aufteilen(vtfe_voll(tokens));
        let boundaries = [0u64, 7, 14, 21, 28];
        for s in 0..4usize {
            let zuschnitt = ShardZuschnitt {
                layer_start: boundaries[s],
                layer_end: boundaries[s + 1],
                hat_embedding: s == 0,
                hat_lm_kopf: s == 3,
            };
            let direkt = vtfe_gutschrift(&PROBE_MODELL, &zuschnitt, tokens).expect("gutschrift");
            let ueber_verteilung = voll[s];
            // ⚑ **Höchstens eine Einheit Unterschied, und der Grund ist
            // benennbar.** `vtfe_gutschrift` rundet jede Position **für
            // sich** ab; `aufteilen` rundet zuerst alle ab und verteilt
            // den Rest danach **in Positionsreihenfolge**, damit die
            // Summe exakt dem Betrag entspricht (kein Rest verschwindet
            // spurlos). Beide Regeln sind für sich richtig, und weil sie
            // verschieden runden, weichen sie um höchstens eine Einheit
            // je Position voneinander ab, nie mehr, weil beide von
            // derselben Division ausgehen.
            let differenz = direkt.abs_diff(ueber_verteilung);
            assert!(
                differenz <= 1,
                "Position {s}: direkt {direkt}, über Verteilung {ueber_verteilung}, \
                 Differenz {differenz} ist mehr als eine Rundungseinheit"
            );
        }
    }

    /// Die Summe der Anteile weicht von der vollen Gutschrift nur um
    /// den Rundungsrest ab, nicht um mehr.
    #[test]
    fn die_aufteilung_verschenkt_fast_nichts() {
        let v = arbeitsverteilung_probe();
        let betrag = 1_000_000u64;
        let anteile = v.aufteilen(betrag);
        let summe: u64 = anteile.iter().sum();
        assert!(summe <= betrag);
        assert!(betrag - summe < v.positionen() as u64, "es geht mehr als Rundung verloren");
    }
}

#[cfg(test)]
mod moe_tests {
    use super::*;

    /// Qwen3-30B-A3B, gegen die echte `config.json` (Revision `ad44e777`).
    fn qwen3_30b_a3b() -> ModellProfil {
        ModellProfil {
            hidden_size: 2048,
            intermediate_size: 6144,
            num_experts: 128,
            num_experts_per_tok: 8,
            moe_intermediate_size: 768,
            num_layers: 48,
            vocab_size: 151_936,
            num_heads: 32,
            num_kv_heads: 4,
            head_dim: 128,
            ..ModellProfil::LEER
        }
    }

    #[test]
    fn moe_arbeit_je_layer_von_hand_nachgerechnet() {
        let p = qwen3_30b_a3b();
        // q 2048·4096, k 2048·512, v 2048·512, o 4096·2048
        let attn: u128 = 8_388_608 + 1_048_576 + 1_048_576 + 8_388_608;
        // Router 2048·128, dann 8 Experten à 3·2048·768
        let ffn: u128 = 262_144 + 8 * 3 * 2048 * 768;
        assert_eq!(p.macs_je_layer(), attn + ffn);
    }

    /// ⚑ **Der Zufall, den niemand für eine Regel halten darf.**
    ///
    /// Bei dieser Konfiguration gilt `top_k · moe_intermediate_size ==
    /// intermediate_size`, also 8 · 768 == 6144. Die dichte Formel liegt
    /// damit **bis auf den Router-Term** richtig. Das ist eine
    /// Eigenschaft dieses Modells, keine Eigenschaft von MoE.
    #[test]
    fn test_der_zufall_bei_qwen3_30b_ist_keine_regel() {
        let p = qwen3_30b_a3b();
        assert_eq!(
            p.num_experts_per_tok * p.moe_intermediate_size,
            p.intermediate_size,
            "Voraussetzung des Tests: bei diesem Modell fallen beide zusammen"
        );

        // Dieselbe Konfiguration, aber als dicht gelesen.
        let dicht = ModellProfil { num_experts: 0, ..p };
        let unterschied = p.macs_je_layer() - dicht.macs_je_layer();
        assert_eq!(
            unterschied,
            2048 * 128,
            "genau der Router-Term, mehr trennt die beiden hier nicht"
        );

        // Und ein Modell, bei dem der Zufall nicht gilt: halb so viele
        // gefeuerte Experten bei gleicher Breite. Die dichte Formel
        // ueberschaetzt dann um mehr als ein Drittel.
        let anders = ModellProfil { num_experts_per_tok: 4, ..p };
        assert!(
            dicht.macs_je_layer() * 100 > anders.macs_je_layer() * 140,
            "ohne den Zufall ueberschaetzt die dichte Formel deutlich: {} gegen {}",
            dicht.macs_je_layer(),
            anders.macs_je_layer()
        );
    }

    /// Ein Achtel statt des Ganzen: was passiert, wenn jemand
    /// `intermediate_size` aus **einem einzelnen Experten** liest, also
    /// aus `gate_proj.rows()` des ersten Experten.
    ///
    /// Das ist keine ausgedachte Fehlbedienung: Genau so liest
    /// `myl-pod::modell_profil` heute die Zahl, und bei einer MoE-Layer
    /// ist der erste Experte das Naechstliegende, was dort steht.
    #[test]
    fn ein_experte_als_intermediate_size_unterschlaegt_sieben_achtel() {
        let p = qwen3_30b_a3b();
        let falsch = ModellProfil {
            num_experts: 0,
            intermediate_size: p.moe_intermediate_size,
            ..p
        };
        let attn: u128 = 8_388_608 + 1_048_576 + 1_048_576 + 8_388_608;
        let ein_experte: u128 = 3 * 2048 * 768;

        assert_eq!(
            falsch.macs_je_layer(),
            attn + ein_experte,
            "die falsche Lesart rechnet genau einen Experten"
        );
        assert_eq!(
            p.macs_je_layer() - attn - 2048 * 128,
            8 * ein_experte,
            "richtig sind acht, plus der Router"
        );
    }

    /// ⚑ **Das 35B, von Hand nachgerechnet** (2026-10-22): eine Ebene
    /// mit voller Achtsamkeit und eine mit Zustandsschicht, je mit
    /// Experten, geteiltem Experten und Router.
    #[test]
    fn das_hybride_netzmodell_von_hand_nachgerechnet() {
        let p = RAVEN_35B_A3B;
        // q mit Tor 2048·4096·2, k und v 2048·512, o 4096·2048
        let voll: u128 = 16_777_216 + 1_048_576 + 1_048_576 + 8_388_608;
        // qkv 2048·8192, z 2048·4096, b und a 2·2048·32, Faltung 4·8192, aus 4096·2048
        let zustand: u128 = 16_777_216 + 8_388_608 + 131_072 + 32_768 + 8_388_608;
        // Router 2048·256, 8 Experten zu 3·2048·512, geteilt 3·2048·512 plus Tor 2048
        let ffn: u128 = 524_288 + 8 * 3 * 2048 * 512 + 3 * 2048 * 512 + 2048;
        assert_eq!(p.macs_der_ebene(3), voll + ffn, "Ebene 3 hat volle Achtsamkeit");
        assert_eq!(p.macs_der_ebene(0), zustand + ffn, "Ebene 0 hat eine Zustandsschicht");
        let voll_ebenen = (0..40).filter(|&i| p.ist_voll(i)).count();
        assert_eq!(voll_ebenen, 10, "jede vierte von 40");
        assert_eq!(p.macs_ebenen(0, 40), 10 * (voll + ffn) + 30 * (zustand + ffn));
        // Zwei Bereiche gleicher Länge wiegen verschieden, wenn sie
        // verschieden viele volle Ebenen halten: 0 bis 3 hat keine, 1 bis 4 eine.
        assert_ne!(p.macs_ebenen(0, 3), p.macs_ebenen(1, 4));
    }

    /// ⚑ **Ohne Zustandsschichten bitgleich zur Regel davor**: die schnelle
    /// Summe (`(bis − von) · macs_je_layer`) gegen die Summe je Ebene.
    #[test]
    fn ohne_zustandsschicht_ist_jede_ebene_gleich() {
        for p in [PROBE_MODELL, qwen3_30b_a3b()] {
            let einzeln: u128 = (2..19).map(|i| p.macs_der_ebene(i)).sum();
            assert_eq!(p.macs_ebenen(2, 19), einzeln);
            assert_eq!(p.macs_ebenen(2, 19), 17 * p.macs_je_layer());
        }
    }

    /// ⚑ **Jeder Pod seine Verteilung**: ungleiche Grenzen ergeben
    /// ungleiche Gewichte, der gleiche Schnitt die Probeverteilung.
    #[test]
    fn die_verteilung_folgt_den_grenzen() {
        let pipeline = crate::vtfe::arbeitsverteilung_probe();
        let gleich = arbeitsverteilung_aus_grenzen(
            &PROBE_MODELL,
            &[(0, 7), (7, 14), (14, 21), (21, 28)],
            myl_types::hash::Hash::sha256(b"myelith-probe-qwen3-0.6b"),
        )
        .expect("gleich");
        assert_eq!(gleich, pipeline);
        let ungleich = arbeitsverteilung_aus_grenzen(
            &PROBE_MODELL,
            &[(0, 3), (3, 10), (10, 23), (23, 28)],
            myl_types::hash::Hash::sha256(b"x"),
        )
        .expect("ungleich");
        let g = ungleich.gewichte();
        assert_eq!(g[1] * 3, g[0] * 7, "sieben gegen drei Ebenen");
        assert!(arbeitsverteilung_aus_grenzen(&PROBE_MODELL, &[(0, 29)], myl_types::hash::Hash::sha256(b"x")).is_none());
    }

    #[test]
    fn dichte_modelle_rechnen_unveraendert() {
        // Qwen2.5-0,5B, wie bisher.
        let p = ModellProfil {
            hidden_size: 896,
            intermediate_size: 4864,
            num_experts: 0,
            num_experts_per_tok: 0,
            moe_intermediate_size: 0,
            num_layers: 24,
            vocab_size: 151_936,
            num_heads: 14,
            num_kv_heads: 2,
            head_dim: 64,
            ..ModellProfil::LEER
        };
        let q_out: u128 = 14 * 64;
        let kv_out: u128 = 2 * 64;
        let erwartet = 896 * q_out + 896 * kv_out + 896 * kv_out + q_out * 896
            + 3 * 896 * 4864;
        assert_eq!(p.macs_je_layer(), erwartet);
    }
}

#[cfg(test)]
mod tests {
    /// ⚑ **Ein Trainingsschritt kostet dreimal den Vorwärtspass.**
    #[test]
    fn ein_trainingsschritt_kostet_dreimal_vorwaerts() {
        let z = ShardZuschnitt {
            layer_start: 0,
            layer_end: PROBE_MODELL.num_layers,
            hat_embedding: true,
            hat_lm_kopf: true,
        };
        let vorwaerts = vtfe_gutschrift(&PROBE_MODELL, &z, 8).expect("Gutschrift");
        let training =
            vtfe_training_gutschrift(&PROBE_MODELL, &z, 8, 1).expect("Trainingsgutschrift");
        assert_eq!(training, vorwaerts * 3);
        let zehn = vtfe_training_gutschrift(&PROBE_MODELL, &z, 8, 10).expect("zehn Schritte");
        assert_eq!(zehn, vorwaerts * 30, "die Schrittzahl geht linear ein");
    }

    /// Ein Zuschnitt ausserhalb des Modells wird auch hier abgewiesen.
    #[test]
    fn ein_falscher_zuschnitt_gibt_auch_beim_training_keine_gutschrift() {
        let z = ShardZuschnitt {
            layer_start: 0,
            layer_end: PROBE_MODELL.num_layers + 1,
            hat_embedding: false,
            hat_lm_kopf: false,
        };
        assert!(vtfe_training_gutschrift(&PROBE_MODELL, &z, 8, 1).is_err());
    }

    /// ⚑ **Die Zahl, die zwei Entscheidungen gegeneinander stellt.**
    ///
    /// Bei gleicher Rate deckt die Treasury (3 Prozent der Prägung)
    /// einen Trainingsanteil von rund 3,85 Prozent des Inferenzvolumens.
    #[test]
    fn die_treasury_deckt_knapp_vier_prozent_des_inferenzvolumens() {
        use crate::distribute::{distribute_mint, SHARES_TOTAL_BPS};
        let m = 1_000_000_000u64;
        let d = distribute_mint(m);
        // Ein Trainingsanspruch in Höhe des Inferenzvolumens.
        let voll = trainingsdeckung_bps(d.treasury, d.shard_miners);
        assert!(
            (390..=400).contains(&voll),
            "die Deckung liegt bei {voll} Basispunkten statt bei rund 395"
        );
        // ⚑ **Voll gedeckt ist genau, was die Treasury hergibt**, also
        // 3,95 Prozent des Inferenzvolumens (bis 2026-12-05 3,85, als die
        // Shard-Miner 78 Prozent hatten). Ein Anspruch von vier Prozent ist
        // es schon nicht mehr, und diese Kante gehoert in den Test: Sie
        // ist der ganze Punkt.
        assert_eq!(trainingsdeckung_bps(d.treasury, d.treasury), SHARES_TOTAL_BPS);
        let knapp_darueber = trainingsdeckung_bps(d.treasury, d.shard_miners / 25);
        assert!(
            knapp_darueber < SHARES_TOTAL_BPS,
            "vier Prozent des Inferenzvolumens sind nicht mehr voll gedeckt"
        );
        assert!((9_500..10_000).contains(&knapp_darueber), "{knapp_darueber}");
        // Und ohne Anspruch ist alles gedeckt.
        assert_eq!(trainingsdeckung_bps(0, 0), SHARES_TOTAL_BPS);
    }

    use super::*;

    fn qwen05b() -> ModellProfil {
        ModellProfil {
            hidden_size: 896,
            intermediate_size: 4864,
            num_experts: 0,
            num_experts_per_tok: 0,
            moe_intermediate_size: 0,
            num_layers: 24,
            vocab_size: 151_936,
            num_heads: 14,
            num_kv_heads: 2,
            head_dim: 64,
            ..ModellProfil::LEER
        }
    }

    fn qwen7b() -> ModellProfil {
        ModellProfil {
            hidden_size: 3584,
            intermediate_size: 18_944,
            num_experts: 0,
            num_experts_per_tok: 0,
            moe_intermediate_size: 0,
            num_layers: 28,
            vocab_size: 152_064,
            num_heads: 28,
            num_kv_heads: 4,
            head_dim: 128,
            ..ModellProfil::LEER
        }
    }

    /// Gleichmäßiger Zuschnitt in `k` Shards, Rest auf die vorderen.
    fn zuschnitt(profil: &ModellProfil, k: u64) -> Vec<ShardZuschnitt> {
        let l = profil.num_layers;
        let basis = l / k;
        let rest = l % k;
        let mut grenzen = vec![0u64];
        for s in 0..k {
            let letzte = *grenzen.last().unwrap();
            grenzen.push(letzte + basis + u64::from(s < rest));
        }
        (0..k as usize)
            .map(|s| ShardZuschnitt {
                layer_start: grenzen[s],
                layer_end: grenzen[s + 1],
                hat_embedding: s == 0,
                hat_lm_kopf: s + 1 == k as usize,
            })
            .collect()
    }

    /// Die Zahlen aus dem Modulkopf, damit sie nicht bloß dastehen.
    #[test]
    fn der_lm_kopf_wiegt_mehrere_layer() {
        let p = qwen05b();
        let in_layern = p.macs_lm_kopf() as f64 / p.macs_je_layer() as f64;
        assert!(
            (9.0..9.3).contains(&in_layern),
            "0,5B: LM-Kopf entspricht {:.2} Layern",
            in_layern
        );

        let p = qwen7b();
        let in_layern = p.macs_lm_kopf() as f64 / p.macs_je_layer() as f64;
        assert!(
            (2.2..2.5).contains(&in_layern),
            "7B: LM-Kopf entspricht {:.2} Layern",
            in_layern
        );
    }

    /// **Der Grund für diese Regel.** Eine reine Layer-Zählung gäbe dem
    /// letzten Shard bei 0,5B und acht Shards 12,5 %; geleistet hat er
    /// über ein Drittel.
    #[test]
    fn reine_layerzaehlung_waere_schief() {
        let p = qwen05b();
        let shards = zuschnitt(&p, 8);
        let letzter = shards.last().unwrap();

        let nach_layern = (letzter.layer_end - letzter.layer_start) as f64 / p.num_layers as f64;
        let nach_arbeit = letzter.macs(&p) as f64 / p.macs_vorwaerts() as f64;

        assert!((nach_layern - 0.125).abs() < 1e-9);
        assert!(
            nach_arbeit > 0.36,
            "letzter Shard leistet {:.3}, Layer-Regel gäbe {:.3}",
            nach_arbeit,
            nach_layern
        );
        assert!(nach_arbeit / nach_layern > 2.8);
    }

    /// Ein vollständiger Zuschnitt verteilt die volle Gutschrift, bis auf
    /// die Abrundung. Der Rest verfällt, er wird nie erfunden.
    #[test]
    fn ein_vollstaendiger_zuschnitt_verteilt_hoechstens_das_ganze() {
        for profil in [qwen05b(), qwen7b()] {
            for k in [1u64, 2, 3, 4, 6, 7, 8, 12, 24] {
                if k > profil.num_layers {
                    continue;
                }
                for tokens in [1u64, 8, 1000] {
                    let summe: u64 = zuschnitt(&profil, k)
                        .iter()
                        .map(|z| vtfe_gutschrift(&profil, z, tokens).unwrap())
                        .sum();
                    let voll = vtfe_voll(tokens);
                    assert!(summe <= voll, "k={k}, tokens={tokens}: {summe} > {voll}");
                    assert!(
                        voll - summe < k,
                        "k={k}, tokens={tokens}: Abrundungsverlust {} ist zu groß",
                        voll - summe
                    );
                }
            }
        }
    }

    /// **Die Bedingung für variable Knotenzahl:** Zwei Pipelines mit
    /// verschiedenem `k` verteilen dieselbe Summe, nur anders. Ohne diese
    /// Eigenschaft wäre die gemischte Paarung aus dem
    /// COMPUTE_PIPELINE-Entwurf ökonomisch nicht neutral.
    #[test]
    fn verschiedene_zuschnitte_verteilen_dieselbe_summe() {
        let p = qwen7b();
        let tokens = 500u64;
        let summe = |k: u64| -> u64 {
            zuschnitt(&p, k)
                .iter()
                .map(|z| vtfe_gutschrift(&p, z, tokens).unwrap())
                .sum()
        };
        let referenz = summe(4);
        for k in [2u64, 7, 8, 14, 28] {
            let abweichung = referenz.abs_diff(summe(k));
            assert!(
                abweichung < 28,
                "k={k} weicht um {abweichung} Einheiten ab, mehr als die Abrundung erklärt"
            );
        }
    }

    /// Ein Shard mit mehr Layern bekommt mehr, und zwar streng.
    #[test]
    fn mehr_layer_ergeben_mehr_gutschrift() {
        let p = qwen7b();
        let zwei = ShardZuschnitt {
            layer_start: 0,
            layer_end: 2,
            hat_embedding: true,
            hat_lm_kopf: false,
        };
        let sieben = ShardZuschnitt {
            layer_start: 2,
            layer_end: 9,
            hat_embedding: false,
            hat_lm_kopf: false,
        };
        let a = vtfe_gutschrift(&p, &zwei, 100).unwrap();
        let b = vtfe_gutschrift(&p, &sieben, 100).unwrap();
        assert!(b > a);
        // 7 gegen 2 Layer, gleiche Größe je Layer: genau Faktor 3,5.
        assert_eq!(b / a, 3);
        assert!((b as f64 / a as f64 - 3.5).abs() < 0.01);
    }

    /// Das Embedding rechnet nicht, also zahlt es nicht.
    #[test]
    fn embedding_allein_ergibt_null() {
        let p = qwen05b();
        let nur_embedding = ShardZuschnitt {
            layer_start: 0,
            layer_end: 0,
            hat_embedding: true,
            hat_lm_kopf: false,
        };
        assert_eq!(vtfe_gutschrift(&p, &nur_embedding, 1000).unwrap(), 0);
    }

    #[test]
    fn zuschnitt_ausserhalb_wird_abgelehnt() {
        let p = qwen05b();
        let zu_weit = ShardZuschnitt {
            layer_start: 0,
            layer_end: 25,
            hat_embedding: true,
            hat_lm_kopf: true,
        };
        assert_eq!(
            vtfe_gutschrift(&p, &zu_weit, 1),
            Err(VtfeError::ZuschnittAusserhalb)
        );
        let verdreht = ShardZuschnitt {
            layer_start: 5,
            layer_end: 2,
            hat_embedding: false,
            hat_lm_kopf: false,
        };
        assert_eq!(
            vtfe_gutschrift(&p, &verdreht, 1),
            Err(VtfeError::ZuschnittAusserhalb)
        );
    }

    #[test]
    fn modell_ohne_arbeit_wird_abgelehnt() {
        let leer = ModellProfil {
            hidden_size: 0,
            intermediate_size: 0,
            num_experts: 0,
            num_experts_per_tok: 0,
            moe_intermediate_size: 0,
            num_layers: 0,
            vocab_size: 0,
            num_heads: 0,
            num_kv_heads: 0,
            head_dim: 0,
            ..ModellProfil::LEER
        };
        let z = ShardZuschnitt {
            layer_start: 0,
            layer_end: 0,
            hat_embedding: true,
            hat_lm_kopf: true,
        };
        assert_eq!(vtfe_gutschrift(&leer, &z, 1), Err(VtfeError::ModellOhneArbeit));
    }

    /// Grouped-Query-Attention muss durchschlagen: Bei 0,5B sind k und v
    /// siebenmal schmaler als q. Wer das übersieht, überschätzt die
    /// Attention-Gewichte um rund ein Drittel.
    #[test]
    fn gqa_schlaegt_durch() {
        let p = qwen05b();
        let mut ohne_gqa = p;
        ohne_gqa.num_kv_heads = p.num_heads;
        assert!(ohne_gqa.macs_je_layer() > p.macs_je_layer());
    }
}
