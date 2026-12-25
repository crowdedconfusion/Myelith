//! Training über einen **Ebenenbereich**, also das, was ein Shard tut
//! (Whitepaper Kap. 7.2).
//!
//! # ⚑ Die Beobachtung, aus der alles folgt
//!
//! Ein Trainingspod ist **dieselbe Pipeline wie ein Inferenzpod,
//! zweimal**: einmal vorwärts, einmal rückwärts. Shard *j* hält die
//! Ebenen `[von, bis)`, rechnet vorwärts und behält seinen Mitschnitt;
//! danach bekommt er `dL/dZ` am Ausgang seines Bereichs und gibt
//! `dL/dX` an dessen Eingang zurück, also genau das, was Shard *j−1* am
//! eigenen Ausgang braucht.
//!
//! # ⚑ Drei Dinge, an denen das steht oder fällt
//!
//! **Erstens: die globale Ebenennummer.** Das stochastische Runden
//! entscheidet über jedes einzelne Gewicht, und der Würfel ist eine
//! reine Funktion aus `(ebene, schritt, index)`. Ein Shard, der seine
//! Ebenen bei null durchnummerierte, würfelte anders. **Niemand sähe es
//! dem Ergebnis an:** Es wäre ein plausibles Delta, nur ein anderes, und
//! die Redundanzprüfung zweier verschieden zugeschnittener Pods
//! schlüge fehl, ohne dass einer von beiden falsch gerechnet hätte.
//!
//! `optimierer::shardtransparenz` hält die Eigenschaft fest; hier wird
//! sie **benutzt**, indem [`Shardvorgaben::von`] die globale Nummer ist.
//!
//! **Zweitens: die Skala des Gradienten.** Ein Gradientenfeld trägt
//! `dL/dZ` nach dem **realen Wert** von Z, auf einer Skala, die der
//! Aufrufer wählt. Zwischen zwei Shards muss diese Skala mitlaufen,
//! sonst weiss der Empfänger nicht, was er bekommen hat. **Ein Gradient
//! ohne Skala ist eine Zahl ohne Einheit**, und das ist genau die
//! Fehlerklasse von Fund 179: Dort rechnete ein Zweig mit der falschen
//! Skala und war exakt achtfach daneben, während der Abstandstest grün
//! blieb.
//!
//! Hier ist sie [`Shardergebnis::eingang_frac`], und sie ist keine
//! Wahl: Es ist die Skala des Residualstroms am Eingang des Bereichs.
//!
//! **Drittens: der Mitschnitt überlebt die Lücke.** Bei der Inferenz ist
//! ein Shard je Token zustandslos. Beim Training hält er zwischen
//! Vorwärts- und Rückwärtslauf Zustand, und zwar **je Ebene eine
//! Ebenenspur**. Ein Shard, der mitten im Segment stirbt, nimmt ihn mit;
//! die Reserve kann nicht einspringen, weil sie ihn nicht hat, und das
//! Segment muss von vorn gerechnet werden.
//!
//! ⚑ **Daraus folgt eine Obergrenze für die Segmentlänge**, und sie ist
//! keine Bequemlichkeit, sondern der Erwartungswert verlorener Arbeit
//! geteilt durch die Ausfallrate.
//!
//! # ⚑ Gemischebenen, und was an ihnen anders ist
//!
//! Eine Ebene mit Expertengemisch läuft durch dieselben Stationen:
//! Normierung, Aufmerksamkeit, Residual, Normierung, Block, Residual.
//! **Nur der Block ist ein anderer**, und daraus folgen zwei Dinge, die
//! eine dichte Ebene nicht hat.
//!
//! **Erstens: die Experten kommen erst, wenn sie gewählt sind.** Das
//! magpie-30b-a3b-int8 hat 128 Experten je Ebene zu je 4,7 Millionen
//! Gewichten. Alle als Master zu halten wären **2,4 GB je Ebene**, und
//! ein Shard hält ein Dutzend. Bei Top-8 über eine kurze Folge sind es
//! gemessen **25 von 128**.
//!
//! **Zweitens: der Versatz im Würfelraum hängt an der Expertennummer**,
//! nicht an der Auswahlreihenfolge. Sonst würfelte derselbe Experte
//! verschieden, je nachdem, an welcher Position er zuerst drankam, und
//! zwei Shards mit anderer Positionsverteilung liefen auseinander. Die
//! Aufteilung steht in [`Gemischversatz`].
//!
//! ⚑ **Gemessen am 2026-09-06 auf dem echten 30B:** Vier Gemischebenen
//! in zwei Shards zerlegt ergeben dasselbe wie dieselben vier am Stück,
//! Matrix für Matrix, 575 967 566 von 586 153 984 Gewichten bewegt.

use integer_llm_kernels::optimierer::{
    ausserhalb_der_form, delta, sammle, sammle_roh, schritt, schritt_aus_summe,
    schritt_normiert_je_zeile, schritt_normiert_je_zeile_bezug,
    trainingsabdruck, Master, Schrittkennung, MASTER_FRAC,
};
use integer_llm_kernels::backward::silu_grad_aus_lut;
use integer_llm_kernels::trainingsschritt::{
    gewicht_aus_master, gewicht_aus_master_als, gradienten_der_ebene_aus_gradient, vierbit_aus_master,
    Ebenenspur, Gewichtsform,
    Ebenentabellen,
};

use crate::model::{Feedforward, IntegerModel};
use crate::trainingsschleife::{
    breiten_der_ebene, gewichte_der_ebene, master_aus_gewicht, master_der_ebene,
    vorgaben_der_ebene, vorspannungen_der_ebene,
};

/// Was ein Shard über seinen Auftrag wissen muss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shardvorgaben {
    /// Die **globale** Nummer der ersten Ebene dieses Shards.
    ///
    /// ⚑ Siehe den Modulkopf: Daran hängt die Bitgleichheit zum
    /// Einzelknoten.
    pub von: usize,
    /// Hinter der letzten Ebene dieses Shards, global.
    pub bis: usize,
    /// Der wievielte Trainingsschritt des Segments.
    pub schritt: u64,
    /// Zähler der Lernrate. **Vom Protokoll gesetzt**, nicht vom Shard.
    pub lr_zaehler: i64,
    /// Nenner der Lernrate.
    pub lr_nenner: i64,
}

/// Die Gewichte eines Shards, über die Schritte hinweg.
///
/// # ⚑ Warum sie nicht im Mitschnitt stehen
///
/// Der Mitschnitt gehört zu **einem** Vorwärtslauf und wird danach
/// weggeworfen. Die Gewichte gehören zum **Segment** und müssen jeden
/// Schritt überleben: Ein Shard, der sie im Mitschnitt hielte, finge
/// bei jedem Schritt wieder beim Artefakt an, und dreissig Schritte
/// wären dreissig Mal derselbe erste Schritt.
///
/// ⚑ **Der erste Entwurf hatte genau diesen Fehler** (2026-09-05):
/// `rueckwaerts` änderte eine Kopie und warf sie weg. Ein Test über
/// einen einzigen Schritt hätte ihn nicht gefunden.
pub struct Shardgewichte {
    /// Je Ebene des Bereichs: ihr Stand.
    pub master: Vec<Ebenenstand>,
    /// Wie aus dem Master das Gewicht der Rechnung wird.
    ///
    /// ⚑ **Aus dem Modell abgeleitet**: Traegt der Bereich ternaere Ebenen,
    /// trainiert er ternaer (Straight-Through auf den Master), sonst int8.
    /// Das Artefakt legt es fest, und alle Knoten sehen dasselbe Artefakt;
    /// deshalb steht die Form nicht in [`Shardvorgaben`] und nicht auf dem
    /// Draht. [`Shardgewichte::form_setzen`] ist fuer die lokale Umwandlung
    /// eines int8-Modells in ein ternaeres.
    form: Formregel,
    /// Der Stand **vor** dem ersten Schritt, für das Δ-Commitment.
    anfang: Vec<Ebenenstand>,
    von: usize,
    bis: usize,
    /// ⚑ **Nur diese Experten bekommen Master** (Expertentraining,
    /// 2026-12-21), je Ebene des Bereichs; `None` = alle. Die uebrigen
    /// rechnen vorwaerts und rueckwaerts aus dem Original (dieselben Zahlen
    /// wie ein unveraenderter Master), sammeln keine Summen und belegen
    /// keinen Speicher fuer Master. So passen mittlere Ebenen in den Speicher.
    nur_experten: Vec<Option<std::collections::BTreeSet<u16>>>,
    /// ⚑ **Die umgerechneten Gewichte der festen Experten** (2026-12-22), je
    /// Ebene des Bereichs: Experten ausserhalb von `nur_experten` aendern
    /// sich nie, ihre Umrechnung aus dem Original wird deshalb einmal je Lauf
    /// gemacht statt in jedem Aufruf (vorher rund 13 s je Vorwaertslauf und
    /// je Messgruppe am 35B). Dieselbe Umrechnung, also dieselben Zahlen.
    feste_halden: Vec<Expertenhalde>,
    /// ⚑ **Matrizen ohne Master** (R10 a, 2026-12-25), je Ebene des Bereichs
    /// und je Stelle in der kanonischen Reihenfolge von
    /// [`Ebenenstand::matrizen`]; leer heisst: jede Matrix hat ihren Master.
    /// Siehe [`Shardgewichte::nur_matrizen_setzen`].
    feste: Vec<Vec<Option<Festmatrix>>>,
    /// ⚑ **Der Anfangsstand aus dem Original** (R10 a, Stufe 2, 2026-12-25),
    /// je Ebene und Stelle wie `feste`: Steht hier ein Tensor, ist die Kopie
    /// in `anfang` leer und der Anfang `master_aus_gewicht(tensor)`, bei
    /// Bedarf Matrix fuer Matrix gebildet. Siehe
    /// [`Shardgewichte::anfang_aus_modell`].
    anfang_quellen: Vec<Vec<Option<crate::model::QTensor>>>,
}

/// **Wie aus einem Master das Gewicht der Rechnung wird**, je Matrix.
///
/// # ⚑ Warum je Matrix und nicht je Bereich (2026-10-05)
///
/// Ein ternaeres Gemisch traegt nur seine gerouteten Experten ternaer;
/// Router, geteilter Experte und Mischer bleiben int8 (gemessen in L13 und
/// in der Literatur zu quantisierten Gemischen: Achtsamkeit und geteilte
/// Experten sind die empfindlichen Teile). Eine Form fuer den ganzen Bereich
/// haette den Mischer beim Laden ternaer gerundet und damit ein anderes
/// Modell trainiert, als die Inferenz rechnet. Und ein Artefakt, das
/// empfindliche Ebenen in int8 laesst, waere als Bereich gar nicht
/// trainierbar gewesen („ganz ternaer oder gar nicht“).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formregel {
    /// Alle Matrizen, die ternaer sein koennen, in dieser Form: `Int8` fuer
    /// ein int8-Modell, `Ternaer` fuer die Umwandlung eines int8-Modells
    /// (`form_setzen`, die Wahl aus L13).
    Einheitlich(Gewichtsform),
    /// **Ein ternaeres Artefakt:** jede Matrix in der Form, die das Artefakt
    /// ihr gibt. Damit sind Training, Inferenz und der Stand im Artefakt
    /// dieselbe Form.
    WieArtefakt,
}

impl Formregel {
    /// Die Form fuer die Matrix, deren Tensor im Artefakt `t` ist.
    pub fn fuer(self, t: &crate::model::QTensor) -> Gewichtsform {
        match self {
            // ⚑ Vierbit nur, wo das Artefakt Vierbit traegt (Experten);
            //   Router, geteilter Experte und die uebrigen Matrizen haben kein
            //   Gitter und bleiben int8.
            Formregel::Einheitlich(Gewichtsform::Vierbit) if t.ist_vierbit() => Gewichtsform::Vierbit,
            Formregel::Einheitlich(Gewichtsform::Vierbit) => Gewichtsform::Int8,
            Formregel::Einheitlich(f) => f,
            Formregel::WieArtefakt if t.ist_ternaer() => Gewichtsform::Ternaer,
            Formregel::WieArtefakt => Gewichtsform::Int8,
        }
    }

    /// Die Form fuer eine dichte Ebene als Ganzes: Ihre sieben Matrizen
    /// tragen in jedem bekannten ternaeren Artefakt dieselbe Form.
    pub fn fuer_ebene(self, ebene: &crate::model::TransformerLayer) -> Gewichtsform {
        match self {
            // ⚠️ Eine dichte Ebene rechnet ihre sieben Matrizen ohne die
            //   Tensoren der Quelle, also ohne Gitter: Sie trainiert int8, und
            //   der Stand schreibt sie int8 (die Werte bleiben beim Start
            //   gleich, das Artefakt wird groesser).
            Formregel::Einheitlich(Gewichtsform::Vierbit) => Gewichtsform::Int8,
            Formregel::Einheitlich(f) => f,
            Formregel::WieArtefakt if ebene.ist_ternaer() => Gewichtsform::Ternaer,
            Formregel::WieArtefakt => Gewichtsform::Int8,
        }
    }
}

/// **Die Formen der sechs Matrizen einer Zustandsschicht**, in der
/// Reihenfolge von [`Mischerstand::Zustand`]: `in_proj_qkv`, `in_proj_z`,
/// `in_proj_b`, `in_proj_a`, `out_proj`, Faltung.
///
/// ⚑ **Eine Stelle fuer Training und Schreiben.** Der Vorwaertspass und
/// der Weg vom Stand ins Artefakt muessen dieselbe Form waehlen; stuende die
/// Wahl zweimal da, schriebe das Artefakt irgendwann eine andere Form, als
/// trainiert wurde.
///
/// `in_proj_b`, `in_proj_a` (eine Zeile je Wertkopf) und die Faltung bleiben
/// int8, wie beim gepackten 27B. `out_proj` ist ternaer nur, wenn das
/// Artefakt es ternaer traegt (L13: ungedreht entgleist es ternaer).
/// **Das Gewicht einer Matrix aus ihren Mastern, in der Form `f`, mit dem
/// Tensor der Quelle zur Hand.** Fuer [`Gewichtsform::Vierbit`] liefert er
/// Gitter und Zeilenshifts ([`vierbit_aus_master`]); die anderen Formen
/// brauchen ihn nicht.
///
/// ⛔️ Vierbit fuer einen Tensor ohne Gitter ist ein Fehler der Formwahl
/// ([`Formregel::fuer`] gibt es nur fuer Vierbittensoren) und bricht ab.
pub fn gewicht_wie_quelle(quelle: &crate::model::QTensor, mm: &[Master], breite: usize, f: Gewichtsform) -> (Vec<i8>, Vec<u8>) {
    match (f, &*quelle.data) {
        (Gewichtsform::Vierbit, crate::model::Gewichtsdaten::Vierbit(vd)) => {
            let m = vd.matrix();
            vierbit_aus_master(mm, breite, MASTER_FRAC, &quelle.shifts, m.gitter())
        }
        (Gewichtsform::Vierbit, _) => panic!("gewicht_wie_quelle: Vierbitform fuer einen Tensor ohne Gitter"),
        _ => gewicht_aus_master_als(mm, breite, MASTER_FRAC, f),
    }
}

pub fn zustandsformen(zs: &crate::model::Zustandsschicht, form: Formregel) -> [Gewichtsform; 6] {
    let int8 = Gewichtsform::Int8;
    let aus = if zs.out_proj.ist_ternaer() { form.fuer(&zs.out_proj) } else { int8 };
    [form.fuer(&zs.in_proj_qkv), form.fuer(&zs.in_proj_z), int8, int8, aus, int8]
}

/// Q, K, V oder O einer Achtsamkeitsebene, als Tensor des Artefakts.
fn achtsamkeitstensor(ebene: &crate::model::TransformerLayer, n: usize) -> &crate::model::QTensor {
    match &ebene.mischer {
        crate::model::Mischer::Achtsamkeit(a) => [&a.q_proj, &a.k_proj, &a.v_proj, &a.o_proj][n],
        crate::model::Mischer::Zustand(_) => panic!("Ebene {}: keine Achtsamkeit", ebene.layer_idx),
    }
}

/// Eine Ebene mit ihren Matrizen vorher und jetzt.
///
/// `(globale Ebenennummer, Anfangsstand je Matrix, jetziger Stand je
/// Matrix)`, beide in kanonischer Reihenfolge und **gleich lang**.
/// Siehe [`Shardgewichte::paare_mit_anfang`].
pub type Matrixpaare<'a> = (usize, Vec<Vec<Master>>, Vec<&'a [Master]>);

/// Der Gewichtsstand **einer** Ebene, dicht oder als Expertengemisch.
///
/// # ⚑ Warum ein Gemisch nicht einfach sieben Matrizen sind
///
/// Eine dichte Ebene hat vier Aufmerksamkeitsmatrizen und drei für den
/// MLP-Block: sieben, immer dieselben. Ein Gemisch hat vier, dazu den
/// Router und **je gewähltem Experten drei weitere**. Welche Experten
/// gewählt werden, entscheidet der Router, also die Gewichte, also der
/// laufende Schritt.
///
/// ⚑ **Die Experten kommen deshalb erst dazu, wenn sie gewählt sind.**
/// Das magpie-30b-a3b-int8 hat 128 Experten je Ebene zu je 4,7 Millionen
/// Gewichten; sie alle als Master zu halten wären **2,4 GB je Ebene**,
/// und der Shard hält zwölf Ebenen. Bei Top-8 über eine kurze Folge sind
/// es höchstens ein paar Dutzend.
/// Ein Experte, aus seinen Mastern quantisiert: Gate, Up und Down, je
/// mit ihren Zeilenskalen.
///
/// ⚑ **Ein Name statt eines Sechsertupels.** Ausgeschrieben war der Typ
/// nicht zu lesen und nicht zu aendern, ohne an drei Stellen zu zaehlen,
/// an welcher Stelle welche Matrix steht.
type QuantisierterExperte = (Vec<i8>, Vec<u8>, Vec<i8>, Vec<u8>, Vec<i8>, Vec<u8>);

/// **Die umgerechneten Gewichte der gewaehlten Experten**, je Nummer.
///
/// ⚑ **Ein Zwischenspeicher, kein zweiter Stand** (2026-12-18): Der
/// Gemischblock rechnete fuer jede Position jeden gewaehlten Experten aus
/// seinen Mastern neu um (in vier Bit je Gewicht die Suche der Stufe), am
/// 35B mit vier Stroemen rund 1,5 Milliarden Operationen je Position. Solange sich die
/// Master nicht aendern, ist das Ergebnis dasselbe; der Aufrufer legt die
/// Halde deshalb genau dort an, wo sie sich nicht aendern, und wirft sie vor
/// der naechsten Fortschreibung weg.
pub(crate) type Expertenhalde = std::collections::BTreeMap<u16, std::sync::Arc<QuantisierterExperte>>;

/// **Fuellt die Halde fuer viele Experten auf mehreren Faeden** (2026-12-18):
/// je Experte dieselbe Umrechnung wie [`experte_aus_halde`]; die Experten
/// sind voneinander unabhaengig, also dieselben Zahlen. Am 35B mit vier
/// Stroemen war die Umrechnung auf einem Faden der groesste Rest des
/// gebuendelten Vorwaertswegs.
fn halde_fuellen(
    halde: &mut Expertenhalde,
    nummern: &[u16],
    experten: &std::collections::BTreeMap<u16, [Vec<Master>; 3]>,
    moe: &crate::model::MoeLayer,
    hs: usize,
    is: usize,
    form: Formregel,
) {
    let fehlend: Vec<u16> = nummern.iter().copied().filter(|nr| !halde.contains_key(nr)).collect();
    if fehlend.is_empty() {
        return;
    }
    let faeden = integer_llm_kernels::linear::kerngrenze();
    let fertig = integer_llm_kernels::fadenpool::verteilen(fehlend.len(), faeden, |i| {
        let nr = fehlend[i];
        let ex = &moe.experts[nr as usize];
        let ersatz;
        let mm = match experten.get(&nr) {
            Some(mm) => mm,
            None => {
                ersatz = original_master(ex);
                &ersatz
            }
        };
        let (gw, gs) = gewicht_wie_quelle(&ex.gate_proj, &mm[0], hs, form.fuer(&ex.gate_proj));
        let (uw, us) = gewicht_wie_quelle(&ex.up_proj, &mm[1], hs, form.fuer(&ex.up_proj));
        let (dw, ds) = gewicht_wie_quelle(&ex.down_proj, &mm[2], is, form.fuer(&ex.down_proj));
        (gw, gs, uw, us, dw, ds)
    });
    for (nr, q) in fehlend.into_iter().zip(fertig) {
        halde.insert(nr, std::sync::Arc::new(q));
    }
}

/// Der Experte `nr` aus der Halde, beim ersten Gebrauch aus seinen Mastern
/// umgerechnet.
fn experte_aus_halde<'h>(
    halde: &'h mut Expertenhalde,
    nr: u16,
    mm: Option<&[Vec<Master>; 3]>,
    moe: &crate::model::MoeLayer,
    hs: usize,
    is: usize,
    form: Formregel,
) -> &'h QuantisierterExperte {
    let eintrag: &'h std::sync::Arc<QuantisierterExperte> = halde.entry(nr).or_insert_with(|| {
        let ex = &moe.experts[nr as usize];
        let ersatz;
        let mm = match mm {
            Some(mm) => mm,
            None => {
                ersatz = original_master(ex);
                &ersatz
            }
        };
        let (gw, gs) = gewicht_wie_quelle(&ex.gate_proj, &mm[0], hs, form.fuer(&ex.gate_proj));
        let (uw, us) = gewicht_wie_quelle(&ex.up_proj, &mm[1], hs, form.fuer(&ex.up_proj));
        let (dw, ds) = gewicht_wie_quelle(&ex.down_proj, &mm[2], is, form.fuer(&ex.down_proj));
        std::sync::Arc::new((gw, gs, uw, us, dw, ds))
    });
    eintrag
}

/// Der Master eines Experten, wie er aus dem Original entstuende; fuer
/// Experten ohne eigenen Master (siehe `Shardgewichte::nur_experten`).
fn original_master(ex: &crate::model::DenseMlp) -> [Vec<Master>; 3] {
    [master_aus_gewicht(&ex.gate_proj), master_aus_gewicht(&ex.up_proj), master_aus_gewicht(&ex.down_proj)]
}

/// ⚑ **Eine Matrix ohne Master** (R10 a, 2026-12-25): eine Matrix einer
/// dichten Ebene, die die Auswahl nicht lernen laesst. Sie rechnet aus dem
/// Original wie die Experten ausserhalb von `nur_experten`: Ihr Master waere
/// `master_aus_gewicht(quelle)` und bliebe es. Statt ihn und seinen
/// Anfangsstand zu halten (zusammen 8 Byte je Gewicht), haelt sie den Tensor
/// des Artefakts (die Daten teilt er mit dem Modell) und das daraus
/// umgerechnete Gewicht der Rechnung (1 Byte je Gewicht), einmal je Lauf
/// gerechnet. Abdruck und Stand bilden den Master bei Bedarf neu: dieselben
/// Zahlen.
#[derive(Clone)]
struct Festmatrix {
    quelle: crate::model::QTensor,
    laenge: usize,
    gewicht: std::sync::Arc<(Vec<i8>, Vec<u8>)>,
}

impl Festmatrix {
    /// Der Master, wie ihn die Matrix ohne diesen Weg truege.
    fn master(&self) -> Vec<Master> {
        master_aus_gewicht(&self.quelle)
    }
}

/// **Die Matrizen einer dichten Ebene in kanonischer Reihenfolge** (R10 a):
/// je Stelle Kennung, Tensor des Artefakts, Form der Zustandsschicht (sonst
/// `None`: die dichte Umrechnung) und Zeilenbreite, wie im Rechenweg;
/// `None` fuer eine Gemischebene.
#[allow(clippy::type_complexity)]
fn dichte_stellen<'m>(
    m: &IntegerModel,
    ebene: &'m crate::model::TransformerLayer,
    form: Formregel,
) -> Option<Vec<(Matrixkennung, &'m crate::model::QTensor, Option<Gewichtsform>, usize)>> {
    let Feedforward::Dense(mlp) = &ebene.ffn else {
        return None;
    };
    let breiten = breiten_der_ebene(m, mlp.gate_proj.shape[0]);
    let mlp_t = [&mlp.gate_proj, &mlp.up_proj, &mlp.down_proj];
    Some(match &ebene.mischer {
        crate::model::Mischer::Achtsamkeit(_) => (0..7)
            .map(|n| {
                let t = if n < 4 { achtsamkeitstensor(ebene, n) } else { mlp_t[n - 4] };
                (Matrixkennung::Dicht(n as u8), t, None, breiten[n])
            })
            .collect(),
        crate::model::Mischer::Zustand(zs) => {
            let fz = zustandsformen(zs, form);
            let zt = [&zs.in_proj_qkv, &zs.in_proj_z, &zs.in_proj_b, &zs.in_proj_a, &zs.out_proj, &zs.conv1d];
            (0..6)
                .map(|n| (Matrixkennung::Zustand(n as u8), zt[n], Some(fz[n]), zt[n].cols()))
                .chain((0..3).map(|n| (Matrixkennung::Dicht(4 + n as u8), mlp_t[n], None, breiten[4 + n])))
                .collect()
        }
    })
}

/// Die festen Matrizen der Ebene `i` (lokal), leer wenn es keine gibt.
fn feste_von(feste: &[Vec<Option<Festmatrix>>], i: usize) -> &[Option<Festmatrix>] {
    feste.get(i).map_or(&[], Vec::as_slice)
}

/// Die feste Matrix an der Stelle `n`, falls es eine gibt.
fn fest_an(feste: &[Option<Festmatrix>], n: usize) -> Option<&Festmatrix> {
    feste.get(n).and_then(Option::as_ref)
}

/// Das Gewicht der Rechnung fuer eine Matrix: die einmal gerechnete
/// Umrechnung des Originals, wenn sie fest ist, sonst `umrechnen(master)`.
fn gewicht_oder_fest<'a>(
    fest: Option<&'a Festmatrix>,
    mm: &[Master],
    umrechnen: impl FnOnce(&[Master]) -> (Vec<i8>, Vec<u8>),
) -> std::borrow::Cow<'a, (Vec<i8>, Vec<u8>)> {
    match fest {
        Some(f) if mm.is_empty() => std::borrow::Cow::Borrowed(&*f.gewicht),
        _ => {
            assert!(!mm.is_empty(), "eine Matrix ohne Master und ohne Original");
            std::borrow::Cow::Owned(umrechnen(mm))
        }
    }
}

/// Die Laenge einer Matrix fuer den Versatz der Schrittkennung: auch ohne
/// Master die volle, sonst rueckten die Wuerfel aller folgenden Matrizen.
fn laenge_oder_fest(fest: Option<&Festmatrix>, mm: &[Master]) -> u64 {
    match fest {
        Some(f) if mm.is_empty() => f.laenge as u64,
        _ => mm.len() as u64,
    }
}

pub enum Ebenenstand {
    /// Q, K, V, O, Gate, Up, Down.
    Dicht(Box<[Vec<Master>; 7]>),
    /// Mischer, Router, und die bisher gewählten Experten.
    Gemisch {
        /// Die Achtsamkeit (Q, K, V, O) oder die rekurrente Zustandsschicht.
        mischer: Mischerstand,
        /// Die Routerprojektion.
        router: Vec<Master>,
        /// **Der geteilte Experte** (Qwen3.6), falls die Ebene einen hat:
        /// Gate, Up, Down und die eine Zeile seines Tors. Er feuert bei
        /// jedem Token und ist deshalb von Anfang an da (Fund 516).
        geteilt: Option<Box<[Vec<Master>; 4]>>,
        /// Je **Expertennummer** seine drei Matrizen.
        ///
        /// ⚑ **`BTreeMap` und nicht `HashMap`.** Die Karte wird geordnet
        /// durchlaufen, wenn der Abdruck entsteht; eine Hashtabelle gäbe
        /// dabei eine Reihenfolge, die an Adressen hängt.
        experten: std::collections::BTreeMap<u16, [Vec<Master>; 3]>,
    },
    /// ⚑ **Eine Zustandsschicht mit dichtem Block** (2026-12-24, die kleinen
    /// Hybriden wie `parrot-2b`): der Mischer wie in einer Gemischebene
    /// (immer [`Mischerstand::Zustand`]), der Block wie in einer dichten.
    /// Gate, Up und Down tragen die Kennungen `Dicht(4)` bis `Dicht(6)` wie
    /// im dichten Block, damit `NurMlp` und `NurAbwaerts` dieselben Matrizen
    /// meinen.
    ZustandDicht {
        /// Die Zustandsschicht.
        mischer: Mischerstand,
        /// Gate, Up, Down.
        mlp: Box<[Vec<Master>; 3]>,
    },
}

/// **Die Matrizen des Mischers einer Gemischebene.**
///
/// ⚑ **Der Mischer und der Block sind zwei Achsen**: Das 35B hat zehn
/// Achtsamkeitsebenen und dreissig Zustandsebenen, alle mit Gemisch. Der
/// Block bleibt derselbe, nur der Mischer davor ist ein anderer.
#[derive(Clone)]
pub enum Mischerstand {
    /// Q, K, V, O.
    Achtsamkeit(Box<[Vec<Master>; 4]>),
    /// `in_proj_qkv`, `in_proj_z`, `in_proj_b`, `in_proj_a`, `out_proj` und
    /// die Faltung, in dieser Reihenfolge (sie ist Teil des Abdrucks).
    ///
    /// ⚑ **Nicht trainiert werden** das Gamma der torgesteuerten Norm,
    /// `dt_bias` und `exp_A`: je Wertkopf eine Zahl oder je Kanal ein
    /// Gamma, wie das Gamma der QK-Normierung, das aus demselben Grund
    /// stehen bleibt (`qk_norm_heads_backward`). Ihre Gradienten rechnet
    /// der Rueckweg; sie mitzunehmen hiesse neue Master und neue
    /// Wuerfelbereiche, also eine Aenderung des Trainingsvertrags.
    Zustand(Box<[Vec<Master>; 6]>),
}

impl Mischerstand {
    /// Die Matrizen in kanonischer Reihenfolge.
    pub fn matrizen(&self) -> &[Vec<Master>] {
        match self {
            Self::Achtsamkeit(a) => &a[..],
            Self::Zustand(z) => &z[..],
        }
    }

    /// Dieselben, veraenderlich.
    pub fn matrizen_mut(&mut self) -> &mut [Vec<Master>] {
        match self {
            Self::Achtsamkeit(a) => &mut a[..],
            Self::Zustand(z) => &mut z[..],
        }
    }

    /// Die Kennung der `n`-ten Matrix.
    pub fn kennung(&self, n: usize) -> Matrixkennung {
        match self {
            Self::Achtsamkeit(_) => Matrixkennung::Aufmerksamkeit(n as u8),
            Self::Zustand(_) => Matrixkennung::Zustand(n as u8),
        }
    }
}

/// Welche Matrix einer Ebene gemeint ist.
///
/// # ⚑ Warum nicht der Index aus `matrizen()`
///
/// Die kanonische Reihenfolge ist eine **Momentaufnahme**: Bei einer
/// Gemischebene wächst die Expertenkarte, während gerechnet wird, und
/// Index 5 meint nach dem dritten Durchgang etwas anderes als nach dem
/// ersten. Eine Sammlung, die darüber Buch führt, addierte den
/// Gradienten eines Experten auf einen anderen.
///
/// **Diese Kennung hängt dagegen an der Sache**, nicht an der
/// Reihenfolge: Die Expertennummer steht drin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Matrixkennung {
    /// Q, K, V, O, Gate, Up, Down einer dichten Ebene.
    Dicht(u8),
    /// Q, K, V, O einer Gemischebene.
    Aufmerksamkeit(u8),
    /// Die Routerprojektion.
    Router,
    /// Expertennummer und eine seiner drei Matrizen.
    Experte(u16, u8),
    /// Der geteilte Experte: 0 Gate, 1 Up, 2 Down, 3 sein Tor.
    ///
    /// ⚑ **Hinten angehaengt**, damit die Ordnung der uebrigen Kennungen
    /// bleibt, wie sie war.
    Geteilt(u8),
    /// Die Matrizen einer Zustandsschicht, in der Reihenfolge von
    /// [`Mischerstand::Zustand`]. Ebenfalls hinten angehaengt.
    Zustand(u8),
}

/// Die aufgelaufene Bewegung eines Segments, in feinen Einheiten.
///
/// # ⚑ Wozu, und was ohne sie geschieht
///
/// Ein Trainingssegment schrieb bis zum 2026-09-06 nach **jeder** Folge
/// fort. Bei kleiner Lernrate liegt die Bewegung einer Folge unter einer
/// Master-Stufe; das stochastische Runden entscheidet dann je Gewicht
/// mit einem Münzwurf. Über wenige Ebenen ist das folgenlos, über
/// vierundzwanzig entscheidet es das Ergebnis: **gemessen ein Faktor
/// 1 644 bei sonst gleichem Lauf**, allein aus einem anderen
/// Würfelversatz (Fund 189).
///
/// ⚑ **Und die Redundanz kann es nicht sehen**, weil beide Pods eines
/// Paars denselben Würfel werfen. Ein schlechter Wurf ist ein Ergebnis,
/// über das sich zwei ehrliche Pods einig sind.
///
/// Die Sammlung summiert die feinen Einheiten aller Folgen und rundet
/// **einmal**. Erwartungswert gleich, Streuung durch die Zahl der
/// Folgen geteilt.
#[derive(Debug, Clone, Default)]
pub struct Sammlung {
    /// Je Matrixkennung ihre Zeilenbreite (`in_features`), falls
    /// bekannt.
    ///
    /// # ⚑ Warum sie nicht aus der Summe folgt
    ///
    /// Eine flache Matrix sagt ihre Laenge, nicht ihre Form. Wer die
    /// Zeilenbreite raet, raet bei quadratischen Matrizen richtig und
    /// bei `[4864, 896]` falsch, und der Fehler faellt nirgends auf:
    /// Die Rechnung geht durch und normiert auf eine erfundene Zeile.
    ///
    /// 📌 **Leer heisst: wie bisher, je Matrix.** Das ist die
    /// Vorgabe, damit ein Aufrufer, der nichts sagt, das bisherige
    /// Verhalten bekommt und keine stille Aenderung.
    zeilenbreiten: std::collections::BTreeMap<Matrixkennung, usize>,
    /// Welche Matrizen ueberhaupt bewegt werden (Parameterisolierung).
    auswahl: Auswahl,
    /// Je Ebene im Shard und Matrix: Würfelversatz und Summe.
    summen: std::collections::BTreeMap<(usize, Matrixkennung), (u64, Vec<i64>)>,
    /// Wie viele Folgen eingegangen sind.
    laeufe: u32,
    /// Ob die Bewegung je Matrix normiert wird, bevor die Rate greift.
    ///
    /// ⚑ **Der Unterschied ist, was eine Lernrate bedeutet.** Ohne
    /// Normierung hängt sie an der Gradientenskala des Modells und
    /// bedeutet auf jedem etwas anderes (Fund 194); mit ihr sagt
    /// `lr_nenner` den Kehrwert des Anteils, um den sich das grösste
    /// Gewicht einer Matrix (je Zeile: einer Zeile) je Aktualisierung
    /// **bezogen auf sich selbst** bewegt (`schritt_normiert`). 📌 Hier
    /// stand bis 2026-12-18 „in wie vielen Aktualisierungen eine
    /// Rasterstufe“; bei int8 und Hoechstwert 127 ist `1/32` aber rund vier
    /// Stufen.
    normiert: bool,
    /// ⚑ **Ein eigener Nenner fuer die Mischer** (Aufmerksamkeit, Zustand),
    /// falls gesetzt (2026-12-18). Der normierte Schritt bewegt das groesste
    /// Gewicht einer Zeile um `1/Nenner` **seines eigenen Betrags**; bei einer
    /// int8-Zeile mit Hoechstwert 127 sind das bei 32 rund vier Rasterstufen.
    /// Fuer die Experten in vier Bit (Hoechstwert 15) ist das eine halbe Stufe,
    /// fuer `o_proj` der letzten Ebene des Modells mit vier Stroemen war es zu
    /// viel: ein Schritt, Haltemenge +529 %, waehrend q, k und v allein sie
    /// senkten.
    nenner_mischer: Option<i64>,
    /// ⚑ **Nur ausgewaehlte Experten** (Expertentraining, ESFT, 2026-12-20):
    /// je Ebene im Shard die Nummern der Experten, die lernen duerfen. Ist es
    /// gesetzt, bewegt ein Schritt **nur** diese Experten; Router, geteilter
    /// Experte, Mischer und alle uebrigen Experten bleiben, wie sie sind.
    experten_filter: Option<std::collections::BTreeMap<usize, std::collections::BTreeSet<u16>>>,
    /// ⚑ **Gemeinsamer Bezug** (Expertentraining, 2026-12-21): normiert
    /// alle lernenden Matrizen gegen **ein** Betragsmaximum des Gradienten
    /// statt je Matrix; siehe `schritt_normiert_je_zeile_bezug`.
    gemeinsamer_bezug: bool,
    /// ⚑ **Verlust nur auf der Antwort** (Expertentraining, 2026-12-21):
    /// je Folge des Aufrufs die erste Position, deren Token zum Verlust
    /// zaehlt. Davor bekommt der Kopf keinen Gradienten (Systemauftrag und
    /// Frage tragen dann nichts bei). 📌 **Leer heisst: alle Positionen**
    /// wie bisher. Nur Stufe V2 (`vierstrom_ebenen_lernen`) liest es.
    verlust_ab: Vec<usize>,
    /// ⚑ **Gewicht der Entscheidungstoken** (Expertentraining, Pilot 9,
    /// 2026-12-22): je Folge des Aufrufs die Tokenbereiche `[a, b)` des Kerns
    /// (aus dem Lernziel der Mappe) und ein ganzzahliges Gewicht. Sagt eine
    /// Position ein Kerntoken voraus, geht ihr Gradient am Kopf mal Gewicht
    /// in den Rueckweg (wie ein Verlustgewicht; der Rueckweg ist linear in
    /// ihm). 📌 Gemessen an Pilot 8: Die Entscheidungstoken sind rund 5 %
    /// der Antworttoken und gingen im mittleren Verlust unter. Gewicht 1 oder
    /// leer heisst: wie bisher. Nur Stufe V2 liest es.
    kern_spannen: Vec<Vec<(usize, usize)>>,
    kern_gewicht: i32,
    /// ⚑ **Ein zweites Gewicht fuer die Anfangsbereiche** (2026-12-23): Die
    /// Haltung einer Antwort (Ja oder Nein am Anfang) brauchte ein anderes
    /// Gewicht als die Namen. Mit einem Gewicht fuer alle lernte entweder
    /// der Anfang zu langsam (8: Rang 1 kaum bewegt) oder die Namen
    /// verrutschten (Anfang allein mit 32). Je Folge die Bereiche, die mit
    /// `kern_gewicht_anfang` zaehlen; leer heisst: wie bisher.
    kern_anfang: Vec<Vec<(usize, usize)>>,
    kern_gewicht_anfang: i32,
}

impl Sammlung {
    /// Je Folge des naechsten Aufrufs die Kernbereiche und ihr Gewicht (siehe
    /// Feld); Gewicht 1 oder leer heisst ungewichtet.
    pub fn kern_setzen(&mut self, spannen: Vec<Vec<(usize, usize)>>, gewicht: i32) {
        self.kern_spannen = spannen;
        self.kern_gewicht = gewicht;
    }

    /// Je Folge die Anfangsbereiche und ihr eigenes Gewicht (siehe Feld).
    pub fn kern_anfang_setzen(&mut self, spannen: Vec<Vec<(usize, usize)>>, gewicht: i32) {
        self.kern_anfang = spannen;
        self.kern_gewicht_anfang = gewicht;
    }

    /// Das Gewicht der Position, die in Folge `f` das Token `ziel` voraussagt:
    /// das Anfangsgewicht in einem Anfangsbereich, sonst das Kerngewicht in
    /// einem Kernbereich, sonst 1.
    pub fn kerngewicht(&self, f: usize, ziel: usize) -> i32 {
        let in_bereich = |b: &Vec<Vec<(usize, usize)>>| b.get(f).is_some_and(|sp| sp.iter().any(|&(a, e)| a <= ziel && ziel < e));
        if self.kern_gewicht_anfang > 1 && in_bereich(&self.kern_anfang) {
            return self.kern_gewicht_anfang;
        }
        if self.kern_gewicht > 1 && in_bereich(&self.kern_spannen) { self.kern_gewicht } else { 1 }
    }

    /// Je Folge des naechsten Aufrufs die erste Position, deren Token zum
    /// Verlust zaehlt (siehe Feld); leer heisst alle.
    pub fn verlust_ab_setzen(&mut self, ab: Vec<usize>) {
        self.verlust_ab = ab;
    }

    /// Die erste zaehlende Position der Folge `f` (0 = alle).
    pub fn verlust_ab(&self, f: usize) -> usize {
        self.verlust_ab.get(f).copied().unwrap_or(0)
    }

    /// Ein Bezug fuer alle lernenden Matrizen (siehe Feld).
    pub fn gemeinsamer_bezug_setzen(&mut self, an: bool) {
        self.gemeinsamer_bezug = an;
    }

    /// Beschraenkt die Schritte auf diese Experten (je Ebene im Shard).
    pub fn experten_filter_setzen(&mut self, filter: std::collections::BTreeMap<usize, std::collections::BTreeSet<u16>>) {
        self.experten_filter = Some(filter);
    }

    /// Ob eine Matrix der Ebene `i` (im Shard) nach dem Expertenfilter lernen darf.
    pub fn experte_erlaubt(&self, i: usize, k: Matrixkennung) -> bool {
        match (&self.experten_filter, k) {
            (None, _) => true,
            (Some(f), Matrixkennung::Experte(e, _)) => f.get(&i).is_some_and(|m| m.contains(&e)),
            (Some(_), _) => false,
        }
    }

    pub fn neu() -> Self {
        Self::default()
    }

    /// ⚑ **Momentum ueber die Summen, als Messwerkzeug (2026-09-08).**
    ///
    /// Faltet einen Puffer ein, der zwischen den Durchgaengen lebt:
    /// `m = m − m/2^schub + g`, danach ist `m` die neue Summe. Alles in
    /// Ganzzahlen, also **exakt und reihenfolgeunabhaengig**; in
    /// Gleitkomma driftete ein Momentum mit der Summierungsreihenfolge
    /// und koennte in einem geshardeten Netz gar nicht in den Konsens.
    ///
    /// ⚑ **Warum es beide Befunde vom 2026-09-08 zugleich adressiert:**
    /// Der Gradient einer **wiederholten** Tatsache zeigt jedes Mal in
    /// dieselbe Richtung und summiert sich auf; der Gradient breiten
    /// Textes zeigt wechselnd und mittelt sich weg. Fund 198 hat beides
    /// gemessen, den zu langsamen Aufbau und die Erosion ab Durchgang
    /// acht.
    ///
    /// 📌 **Kein Konsensweg.** Diese Funktion aendert `schritt_normiert`
    /// nicht und wird ausschliesslich vom Messwerkzeug gerufen. Ob
    /// Momentum in den Trainingsvertrag gehoert, ist eine Entscheidung
    /// und keine Messung.
    pub fn momentum_falten(
        &mut self,
        puffer: &mut std::collections::BTreeMap<(usize, Matrixkennung), Vec<i64>>,
        schub: u32,
    ) {
        for (schluessel, (_, summe)) in self.summen.iter_mut() {
            let m = puffer
                .entry(*schluessel)
                .or_insert_with(|| vec![0i64; summe.len()]);
            if m.len() != summe.len() {
                m.resize(summe.len(), 0);
            }
            let teiler = 1i64 << schub;
            for (mi, gi) in m.iter_mut().zip(summe.iter()) {
                // 📌 **Division und NICHT Rechtsschieben (2026-09-08).**
                // Die erste Fassung nahm `*mi >> schub`. Arithmetisches
                // Rechtsschieben rundet Richtung minus unendlich und ist
                // damit **unsymmetrisch**: `-1 >> 3` ist `-1`, also
                // zerfaellt eine kleine negative Zahl vollstaendig,
                // waehrend `1 >> 3` null ist und eine kleine positive
                // unveraendert bleibt. Ueber Millionen Gewichte war das
                // kein Momentum, sondern ein **Gleichrichter** mit
                // systematischer Drift ins Positive; der Lauf M2 wurde
                // dadurch in allen Zahlen schlechter als der ohne
                // Puffer. Rust trunkiert bei Division Richtung null,
                // also symmetrisch.
                *mi = mi.saturating_sub(*mi / teiler).saturating_add(*gi);
            }
            summe.copy_from_slice(m);
        }
    }

    /// ⚑ **Vorzeichenabstieg, als Messwerkzeug (Eskalationsstufe T2).**
    ///
    /// Ersetzt jede Gradientensumme durch ihr **Vorzeichen**, skaliert
    /// auf einen festen Betrag. Weil [`schritt_normiert`] danach durch
    /// das Betragsmaximum teilt und alle Betraege gleich sind, bewegt
    /// sich **jedes** Gewicht um denselben Schritt, nur in der Richtung
    /// seines Gradienten.
    ///
    /// # ⚑ Warum das gerade hier naheliegt
    ///
    /// Am 2026-09-08 wurde gemessen, dass **Momentum nichts bringt**
    /// (M1 gegen M2: jede Zahl schlechter). Der Grund ist eine
    /// Unvertraeglichkeit zweier Bausteine: Momentum macht die Summe
    /// groesser, und die Normierung teilt durch deren Maximum, rechnet
    /// die Verstaerkung also **von Bauart wegen wieder heraus**.
    ///
    /// ⚑ **Ein Vorzeichen hat diese Unvertraeglichkeit nicht**, weil es
    /// gar keine Skala traegt. Und in Ganzzahlen ist es die billigste
    /// denkbare Operation: ein Vergleich, keine Division.
    ///
    /// 📌 **Kein Konsensweg.** Ob Vorzeichenabstieg in den
    /// Trainingsvertrag gehoert, ist eine Entscheidung und keine
    /// Messung; `schritt_normiert` bleibt unangetastet.
    pub fn vorzeichen_falten(&mut self, betrag: i64) {
        for (_, summe) in self.summen.values_mut() {
            for g in summe.iter_mut() {
                *g = match (*g).cmp(&0) {
                    std::cmp::Ordering::Greater => betrag,
                    std::cmp::Ordering::Less => -betrag,
                    std::cmp::Ordering::Equal => 0,
                };
            }
        }
    }

    /// Eine Sammlung, die vor dem Anwenden **normiert**.
    /// Verwirft alles, was fuer die Ebene `i` des Shards gesammelt wurde
    /// (Proben: nur eine Ebene bewegen).
    #[cfg(test)]
    pub(crate) fn ebene_verwerfen(&mut self, i: usize) {
        self.summen.retain(|(e, _), _| *e != i);
    }

    /// Dreht jede gesammelte Summe um (Gegenprobe: gegen den Gradienten).
    #[cfg(test)]
    pub(crate) fn vorzeichen_umdrehen(&mut self) {
        for (_, summe) in self.summen.values_mut() {
            for x in summe.iter_mut() {
                *x = -*x;
            }
        }
    }

    pub fn normiert() -> Self {
        Self { normiert: true, ..Self::default() }
    }

    /// Setzt den eigenen Nenner der Mischer (siehe das Feld).
    pub fn mischer_nenner_setzen(&mut self, n: i64) {
        assert!(n > 0, "der Nenner der Mischer muss > 0 sein");
        self.nenner_mischer = Some(n);
    }

    /// Der Nenner fuer die Matrix `k`: der eigene der Mischer, sonst `vorgabe`.
    pub fn nenner_fuer(&self, k: Matrixkennung, vorgabe: i64) -> i64 {
        match k {
            Matrixkennung::Aufmerksamkeit(_) | Matrixkennung::Zustand(_) => self.nenner_mischer.unwrap_or(vorgabe),
            _ => vorgabe,
        }
    }

    /// Ob diese Sammlung normiert.
    pub fn ist_normiert(&self) -> bool {
        self.normiert
    }

    /// Setzt die Zeilenbreiten, damit **je Zeile** normiert wird.
    ///
    /// ⚑ **Ohne diesen Aufruf bleibt alles wie bisher.** Das ist die
    /// Vorgabe: Ein Aufrufer, der nichts sagt, bekommt das bisherige
    /// Verhalten und keine stille Aenderung.
    pub fn zeilenbreiten_setzen(
        &mut self,
        breiten: std::collections::BTreeMap<Matrixkennung, usize>,
    ) {
        self.zeilenbreiten = breiten;
    }

    /// Die Zeilenbreite einer Matrix, `0` fuer „unbekannt".
    pub fn zeilenbreite(&self, k: Matrixkennung) -> usize {
        self.zeilenbreiten.get(&k).copied().unwrap_or(0)
    }

    /// Beschraenkt, welche Matrizen bewegt werden.
    pub fn auswahl_setzen(&mut self, a: Auswahl) {
        self.auswahl = a;
    }

    /// Was gerade gilt.
    pub fn auswahl(&self) -> Auswahl {
        self.auswahl
    }

    /// Die Zahl der eingegangenen Folgen.
    pub fn laeufe(&self) -> u32 {
        self.laeufe
    }

    /// Wie viele Matrizen bisher berührt wurden.
    ///
    /// ⚑ Bei einer Gemischebene wächst diese Zahl mit den **gewählten**
    /// Experten und nicht mit allen vorhandenen.
    pub fn matrizen(&self) -> usize {
        self.summen.len()
    }

    /// Sagt an, dass eine weitere Folge eingegangen ist.
    pub fn folge_fertig(&mut self) {
        self.laeufe += 1;
    }

    /// Wie `addiere`, der Gradient aber als int64 (die Summe ueber eine ganze
    /// Gruppe von Folgen, ungekappt). Normiert: roh abgezogen wie
    /// `sammle_roh`; sonst je Eintrag auf int32 gekappt und wie bisher.
    fn addiere_i64(&mut self, i: usize, k: Matrixkennung, versatz: u64, grad: &[i64], nenner: i64) {
        if !self.auswahl.erlaubt(k) {
            return;
        }
        if !self.normiert {
            let g32: Vec<i32> = grad.iter().copied().map(integer_llm_kernels::trainingsschritt::begrenze).collect();
            return self.addiere(i, k, versatz, &g32, nenner);
        }
        let (_, ziel) = self.summen.entry((i, k)).or_insert_with(|| (versatz, vec![0i64; grad.len()]));
        // Elementweise, also in Stuecken auf mehreren Faeden dieselbe Zahl; bei
        // Millionen Werten je Experte war das sonst der groesste Teil der
        // Fortschreibung.
        let faeden = integer_llm_kernels::linear::kerngrenze().max(1);
        if grad.len() < (1 << 18) || faeden < 2 {
            for (z, g) in ziel.iter_mut().zip(grad) {
                *z = z.saturating_sub(*g);
            }
            return;
        }
        let je = grad.len().div_ceil(faeden);
        std::thread::scope(|bereich| {
            for (zs, gs) in ziel.chunks_mut(je).zip(grad.chunks(je)) {
                bereich.spawn(move || {
                    for (z, g) in zs.iter_mut().zip(gs) {
                        *z = z.saturating_sub(*g);
                    }
                });
            }
        });
    }

    /// Wie `addiere_i64`, nimmt das Feld aber ueber: Ist der Eintrag neu (wie
    /// je Schritt bei jeder Matrix), wird es an Ort und Stelle zu `0 - g`
    /// (saettigend, dieselbe Zahl wie `sammle_roh` auf Nullen) und eingesetzt,
    /// ohne neues Feld und ohne zweiten Durchlauf.
    fn addiere_i64_eigen(&mut self, i: usize, k: Matrixkennung, versatz: u64, mut grad: Vec<i64>, nenner: i64) {
        if !self.auswahl.erlaubt(k) {
            return;
        }
        if !self.normiert || self.summen.contains_key(&(i, k)) {
            return self.addiere_i64(i, k, versatz, &grad, nenner);
        }
        // Verteilt negiert (2026-12-24; in einem Faden rund 30 ms je Block).
        let faeden = integer_llm_kernels::linear::kerngrenze().max(1);
        let je = grad.len().div_ceil(faeden).max(1 << 16);
        std::thread::scope(|bereich| {
            for stueck in grad.chunks_mut(je) {
                bereich.spawn(move || {
                    for g in stueck.iter_mut() {
                        *g = 0i64.saturating_sub(*g);
                    }
                });
            }
        });
        self.summen.insert((i, k), (versatz, grad));
    }

    fn addiere(&mut self, i: usize, k: Matrixkennung, versatz: u64, grad: &[i32], nenner: i64) {
        // ⚑ **Nicht gewaehlt, nicht gesammelt** (2026-12-25): Angewandt wird
        //   eine solche Summe nie (`anwenden_mit` ueberspringt sie, und der
        //   gemeinsame Bezug zaehlt sie nicht); gesammelt kostete sie 8 Byte
        //   je Gewicht. Dieselben Zahlen.
        if !self.auswahl.erlaubt(k) {
            return;
        }
        let normiert = self.normiert;
        let (_, ziel) = self
            .summen
            .entry((i, k))
            .or_insert_with(|| (versatz, vec![0i64; grad.len()]));
        // ⚑ **Beim Normieren wird der rohe Gradient gesammelt.** Wer
        // die Rate vorher anwendete, teilte durch eine Zahl und
        // normierte danach wieder weg, was er geteilt hat.
        if normiert {
            sammle_roh(ziel, grad);
        } else {
            sammle(ziel, grad, 1, nenner);
        }
    }
}

/// Wie ein Rückwärtslauf die Gewichte fortschreibt.
pub enum Fortschreibung<'a> {
    /// Nach jeder Folge, wie bisher.
    Sofort,
    /// Erst sammeln; angewandt wird später mit [`sammlung_anwenden`].
    Sammeln(&'a mut Sammlung),
    /// Nur messen: die Logits ohne Rueckweg (Haltemenge). Nur die Stufen V1a
    /// und V1b kennen das; die anderen Wege rechnen den Rueckweg und
    /// verwerfen ihn.
    Messen,
}

impl Fortschreibung<'_> {
    /// ⛔️ **Eine Matrix ohne Master bekommt nichts** (R10 a,
    /// [`Shardgewichte::nur_matrizen_setzen`]): Ein Sofortschritt oder eine
    /// Sammlung, deren Auswahl sie lernen liesse, liefe sonst still an ihr
    /// vorbei.
    fn pruefe_master(&self, k: Matrixkennung, mm: &[Master], laenge: usize) {
        if !mm.is_empty() || laenge == 0 {
            return;
        }
        let lernt = match self {
            Self::Sofort => true,
            Self::Sammeln(s) => s.auswahl.erlaubt(k),
            Self::Messen => false,
        };
        assert!(!lernt, "{k:?}: eine Matrix ohne Master soll lernen (eine andere Auswahl als bei nur_matrizen_setzen?)");
    }

    /// Wie `tue` mit einem int64-Gradienten: Beim Sammeln ungekappt, sonst
    /// auf int32 gekappt (wie bisher je Folge).
    /// Wie `tue_i64`, das Feld aber uebernommen (siehe `addiere_i64_eigen`).
    fn tue_i64_eigen(&mut self, i: usize, k: Matrixkennung, mm: &mut [Master], gg: Vec<i64>, kn: Schrittkennung, nenner: i64) {
        self.pruefe_master(k, mm, gg.len());
        match self {
            Self::Sammeln(s) => s.addiere_i64_eigen(i, k, kn.index_versatz, gg, nenner),
            _ => self.tue_i64(i, k, mm, &gg, kn, nenner),
        }
    }

    fn tue_i64(&mut self, i: usize, k: Matrixkennung, mm: &mut [Master], gg: &[i64], kn: Schrittkennung, nenner: i64) {
        self.pruefe_master(k, mm, gg.len());
        match self {
            Self::Sammeln(s) => s.addiere_i64(i, k, kn.index_versatz, gg, nenner),
            Self::Messen => {}
            Self::Sofort => {
                let g32: Vec<i32> = gg.iter().copied().map(integer_llm_kernels::trainingsschritt::begrenze).collect();
                self.tue(i, k, mm, &g32, kn, nenner);
            }
        }
    }

    fn tue(
        &mut self,
        i: usize,
        k: Matrixkennung,
        mm: &mut [Master],
        gg: &[i32],
        kn: Schrittkennung,
        nenner: i64,
    ) {
        self.pruefe_master(k, mm, gg.len());
        match self {
            Self::Sofort => schritt(mm, gg, kn, 1, nenner),
            Self::Sammeln(s) => s.addiere(i, k, kn.index_versatz, gg, nenner),
            Self::Messen => {}
        }
    }
}

impl Clone for Ebenenstand {
    fn clone(&self) -> Self {
        match self {
            Self::Dicht(m) => Self::Dicht(m.clone()),
            Self::Gemisch { mischer, router, geteilt, experten } => Self::Gemisch {
                mischer: mischer.clone(),
                router: router.clone(),
                geteilt: geteilt.clone(),
                experten: experten.clone(),
            },
            Self::ZustandDicht { mischer, mlp } => Self::ZustandDicht { mischer: mischer.clone(), mlp: mlp.clone() },
        }
    }
}

impl Ebenenstand {
    /// Die Matrix zu einer Kennung, zum Schreiben.
    ///
    /// ⚑ **`None` heisst „gibt es hier nicht" und nicht „Fehler".** Ein
    /// Experte, der in einem Durchgang gewählt wurde und in einem
    /// anderen nicht, fehlt zu Recht; wer hier abbräche, machte aus
    /// einer gewöhnlichen Lage einen Ausfall.
    pub fn matrix_mut(&mut self, k: Matrixkennung) -> Option<&mut Vec<Master>> {
        match (self, k) {
            (Self::Dicht(m), Matrixkennung::Dicht(n)) => m.get_mut(n as usize),
            (Self::Gemisch { mischer: Mischerstand::Achtsamkeit(a), .. }, Matrixkennung::Aufmerksamkeit(n)) => {
                a.get_mut(n as usize)
            }
            (Self::Gemisch { mischer: Mischerstand::Zustand(z), .. }, Matrixkennung::Zustand(n)) => {
                z.get_mut(n as usize)
            }
            (Self::Gemisch { router, .. }, Matrixkennung::Router) => Some(router),
            (Self::Gemisch { geteilt: Some(g), .. }, Matrixkennung::Geteilt(n)) => g.get_mut(n as usize),
            (Self::Gemisch { experten, .. }, Matrixkennung::Experte(nr, n)) => {
                experten.get_mut(&nr).and_then(|drei| drei.get_mut(n as usize))
            }
            (Self::ZustandDicht { mischer: Mischerstand::Zustand(z), .. }, Matrixkennung::Zustand(n)) => z.get_mut(n as usize),
            (Self::ZustandDicht { mlp, .. }, Matrixkennung::Dicht(n @ 4..=6)) => mlp.get_mut(n as usize - 4),
            _ => None,
        }
    }

    /// Alle Matrizen dieser Ebene in **kanonischer** Reihenfolge.
    ///
    /// ⚑ **Die Reihenfolge ist Teil des Abdrucks**, also eine
    /// Konsensgrösse: erst die Aufmerksamkeit, dann der dichte Block
    /// oder Router und Experten nach ihrer **Nummer**. Wer sie nach
    /// Auswahlreihenfolge nähme, bekäme für dieselbe Arbeit
    /// verschiedene Abdrücke, je nachdem, welcher Experte zuerst
    /// drankam.
    pub fn matrizen(&self) -> Vec<&[Master]> {
        match self {
            Self::Dicht(m) => m.iter().map(|v| v.as_slice()).collect(),
            Self::Gemisch { mischer, router, geteilt, experten } => {
                let mut aus: Vec<&[Master]> =
                    mischer.matrizen().iter().map(|v| v.as_slice()).collect();
                aus.push(router.as_slice());
                // ⚑ Der geteilte Experte hinter dem Router und vor den
                //   gewaehlten: Er ist fest da, die gewaehlten wachsen.
                if let Some(g) = geteilt {
                    aus.extend(g.iter().map(|v| v.as_slice()));
                }
                for drei in experten.values() {
                    aus.extend(drei.iter().map(|v| v.as_slice()));
                }
                aus
            }
            // Erst der Mischer, dann der Block, wie bei jeder Ebene.
            Self::ZustandDicht { mischer, mlp } => {
                mischer.matrizen().iter().chain(mlp.iter()).map(|v| v.as_slice()).collect()
            }
        }
    }

    /// Dieselben Matrizen, veraenderlich, in **derselben** kanonischen
    /// Reihenfolge wie [`Self::matrizen`].
    ///
    /// ⚑ Nur fuer Messwerkzeuge gedacht, die den Stand absichtlich
    /// stoeren. Der Trainingsweg fasst Matrizen ueber
    /// [`Self::matrix_mut`] an, weil er weiss, welche er meint.
    pub fn matrizen_veraenderlich(&mut self) -> Vec<&mut Vec<Master>> {
        match self {
            Self::Dicht(m) => m.iter_mut().collect(),
            Self::Gemisch { mischer, router, geteilt, experten } => {
                let mut aus: Vec<&mut Vec<Master>> = mischer.matrizen_mut().iter_mut().collect();
                aus.push(router);
                if let Some(g) = geteilt {
                    aus.extend(g.iter_mut());
                }
                for drei in experten.values_mut() {
                    aus.extend(drei.iter_mut());
                }
                aus
            }
            Self::ZustandDicht { mischer, mlp } => mischer.matrizen_mut().iter_mut().chain(mlp.iter_mut()).collect(),
        }
    }

    /// Wie viele Experten dieser Ebene **beruehrt** wurden.
    ///
    /// ⚑ **Beim Gemisch ist das die Zahl, die zaehlt.** Ein Experte,
    /// den der Router nie waehlt, bekommt nie einen Gradienten und
    /// bleibt untrainiert. Eine Meldung ueber bewegte Gewichte ohne
    /// diese Zahl laedt zu genau dem falschen Schluss ein: Bei 128
    /// Experten je Ebene koennen Hunderte Millionen Gewichte bewegt
    /// aussehen und trotzdem nur ein Bruchteil der Ebene erreicht sein.
    ///
    /// Die Karte traegt genau die gewaehlten Experten, weil sie beim
    /// Routing angelegt wird (`experten.entry(*i).or_insert_with`).
    ///
    /// ⚠️ **Die Gesamtzahl steht hier nicht**, und das ist Absicht: Sie
    /// ist eine Eigenschaft des **Modells**, nicht des Gewichtsstands.
    /// Wer sie braucht, holt sie dort; ein zweiter Ort fuer dieselbe
    /// Zahl liefe irgendwann auseinander.
    ///
    /// `None` bei einer dichten Ebene: Dort gibt es nichts zu zaehlen,
    /// und eine Null saehe aus wie „kein Experte beruehrt".
    pub fn beruehrte_experten(&self) -> Option<usize> {
        match self {
            Self::Dicht { .. } | Self::ZustandDicht { .. } => None,
            Self::Gemisch { experten, .. } => Some(experten.len()),
        }
    }

    /// Ist diese Ebene ein Expertengemisch?
    pub fn ist_gemisch(&self) -> bool {
        matches!(self, Self::Gemisch { .. })
    }

    /// Die Nummern der Experten, die diese Ebene gerade traegt, aufsteigend
    /// und damit in der Reihenfolge von [`Self::matrizen`]. Leer bei einer
    /// dichten Ebene.
    pub fn expertennummern(&self) -> Vec<u16> {
        match self {
            Self::Dicht(_) | Self::ZustandDicht { .. } => Vec::new(),
            Self::Gemisch { experten, .. } => experten.keys().copied().collect(),
        }
    }

    /// **Stellt genau diese Experten bereit**: Wer fehlt, bekommt leere
    /// Matrizen, wer nicht genannt ist, geht.
    ///
    /// ⚑ Nur fuer das Einlesen eines Standes, der die Werte gleich danach
    /// liefert. Ein leerer Experte, der so stehen bliebe, rechnete mit
    /// Laenge null, und das faellt erst im naechsten Schritt auf.
    pub fn experten_setzen(&mut self, nummern: &[u16]) -> Result<(), String> {
        match self {
            Self::Dicht(_) | Self::ZustandDicht { .. } if nummern.is_empty() => Ok(()),
            Self::Dicht(_) | Self::ZustandDicht { .. } => Err("eine dichte Ebene hat keine Experten, der Stand nennt welche".into()),
            Self::Gemisch { experten, .. } => {
                experten.retain(|nr, _| nummern.contains(nr));
                for nr in nummern {
                    experten.entry(*nr).or_insert_with(|| [Vec::new(), Vec::new(), Vec::new()]);
                }
                Ok(())
            }
        }
    }
}

impl Shardgewichte {
    /// Beschraenkt die Master auf diese Experten, je Ebene des Bereichs
    /// (lokal ab `von`); eine Ebene ohne Eintrag bekommt keinen Experten-Master.
    pub fn nur_experten_setzen(&mut self, filter: &std::collections::BTreeMap<usize, std::collections::BTreeSet<u16>>) {
        self.nur_experten = (0..self.master.len()).map(|i| Some(filter.get(&i).cloned().unwrap_or_default())).collect();
        self.feste_halden.clear();
    }

    /// Die erlaubten Experten der Ebene `i` (lokal), `None` = alle.
    pub(crate) fn nur(&self, i: usize) -> Option<std::collections::BTreeSet<u16>> {
        self.nur_experten.get(i).cloned().flatten()
    }

    /// ⚑ **Master nur fuer die gewaehlten Matrizen** (R10 a, Stufe 1,
    /// 2026-12-25): Jede Matrix einer dichten Ebene (mit Achtsamkeit oder
    /// mit Zustandsschicht), die `auswahl` nicht lernen laesst, gibt Master
    /// und Anfangsstand ab und rechnet aus dem Original ([`Festmatrix`]).
    /// Gibt die Zahl der Matrizen und ihrer Gewichte zurueck.
    ///
    /// ⚑ **Nur, was noch das Original ist.** Eine Matrix, deren Master oder
    /// Anfang nicht `master_aus_gewicht(original)` ist (etwa nach
    /// [`stand_lesen`] aus einem Lauf, der sie bewegt hat), behaelt beides.
    /// Gemischebenen bleiben, wie sie sind (dort gibt es `nur_experten`).
    ///
    /// ⚠️ Danach weisen [`stand_lesen`] und [`Self::form_setzen`] ab; eine
    /// Fortschreibung, die eine feste Matrix bewegen wollte (Sofortschritt
    /// oder eine Sammlung mit anderer Auswahl), bricht ab, statt sie still
    /// auszulassen.
    pub fn nur_matrizen_setzen(&mut self, m: &IntegerModel, auswahl: Auswahl) -> (usize, usize) {
        let mut zahl = (0usize, 0usize);
        if matches!(auswahl, Auswahl::Alles) {
            return zahl;
        }
        let form = self.form;
        self.feste = (0..self.master.len()).map(|_| Vec::new()).collect();
        for i in 0..self.master.len() {
            let ebene = &m.layers[self.von + i];
            let Some(stellen) = dichte_stellen(m, ebene, form) else {
                continue;
            };
            let f = form.fuer_ebene(ebene);
            let mut feste: Vec<Option<Festmatrix>> = vec![None; stellen.len()];
            for (n, (k, t, fz, breite)) in stellen.into_iter().enumerate() {
                if auswahl.erlaubt(k) {
                    continue;
                }
                let mo = master_aus_gewicht(t);
                let wie_original = |s: &Ebenenstand| s.matrizen().get(n).is_some_and(|x| *x == mo.as_slice());
                if !wie_original(&self.master[i]) || !wie_original(&self.anfang[i]) {
                    continue;
                }
                let gewicht = match fz {
                    Some(fz) => gewicht_wie_quelle(t, &mo, breite, fz),
                    None => gewicht_aus_master_als(&mo, breite, MASTER_FRAC, f),
                };
                zahl.0 += 1;
                zahl.1 += mo.len();
                feste[n] = Some(Festmatrix { quelle: t.clone(), laenge: mo.len(), gewicht: std::sync::Arc::new(gewicht) });
                for stand in [&mut self.master[i], &mut self.anfang[i]] {
                    if let Some(v) = stand.matrizen_veraenderlich().into_iter().nth(n) {
                        *v = Vec::new();
                    }
                }
            }
            self.feste[i] = feste;
        }
        zahl
    }

    /// ⚑ **Der Anfangsstand aus dem Modell statt als Kopie** (R10 a, Stufe 2,
    /// 2026-12-25): Jede Matrix einer dichten Ebene, deren Anfang
    /// `master_aus_gewicht(original)` ist (also immer, solange der Bereich
    /// aus dem Modell kam; `stand_lesen` setzt nur die Master), gibt die
    /// Kopie ab (4 Byte je Gewicht der lernenden Matrizen); Δ, Abdruck des
    /// Δ, bewegte Gewichte, `paare_mit_anfang` und [`zum_anfang_ziehen`]
    /// bilden ihn Matrix fuer Matrix neu, dieselben Zahlen. Gibt die Zahl
    /// der Matrizen und ihrer Gewichte zurueck.
    ///
    /// ⚠️ [`Self::anfangsstand`] zeigt diese Matrizen danach leer.
    pub fn anfang_aus_modell(&mut self, m: &IntegerModel) -> (usize, usize) {
        let mut zahl = (0usize, 0usize);
        let form = self.form;
        self.anfang_quellen = (0..self.master.len()).map(|_| Vec::new()).collect();
        for i in 0..self.master.len() {
            let ebene = &m.layers[self.von + i];
            let Some(stellen) = dichte_stellen(m, ebene, form) else {
                continue;
            };
            let mut quellen: Vec<Option<crate::model::QTensor>> = vec![None; stellen.len()];
            for (n, (_, t, _, _)) in stellen.into_iter().enumerate() {
                let Some(kopie) = self.anfang[i].matrizen().get(n).copied() else {
                    continue;
                };
                if kopie.is_empty() || kopie != master_aus_gewicht(t).as_slice() {
                    continue;
                }
                zahl.0 += 1;
                zahl.1 += kopie.len();
                quellen[n] = Some(t.clone());
                if let Some(v) = self.anfang[i].matrizen_veraenderlich().into_iter().nth(n) {
                    *v = Vec::new();
                }
            }
            self.anfang_quellen[i] = quellen;
        }
        zahl
    }

    /// Der Tensor, aus dem der Anfang der Matrix `n` der Ebene `i` neu
    /// gebildet wird (Stufe 2), falls es einen gibt.
    fn anfang_quelle(&self, i: usize, n: usize) -> Option<&crate::model::QTensor> {
        self.anfang_quellen.get(i).and_then(|q| q.get(n)).and_then(Option::as_ref)
    }

    /// Der Anfang der Matrix `n` der Ebene `i`: die Kopie `kopie`, oder aus
    /// dem Original neu gebildet, wenn die Kopie abgegeben ist.
    fn anfang_der_matrix<'s>(&'s self, i: usize, n: usize, kopie: &'s [Master]) -> std::borrow::Cow<'s, [Master]> {
        match self.anfang_quelle(i, n) {
            Some(t) if kopie.is_empty() => std::borrow::Cow::Owned(master_aus_gewicht(t)),
            _ => std::borrow::Cow::Borrowed(kopie),
        }
    }

    /// Ob eine Matrix des Bereichs ohne Master rechnet.
    pub fn hat_feste(&self) -> bool {
        self.feste.iter().flatten().any(Option::is_some)
    }

    /// Die Form, mit der dieser Bereich trainiert.
    pub fn form(&self) -> Gewichtsform {
        match self.form {
            Formregel::Einheitlich(f) => f,
            Formregel::WieArtefakt => Gewichtsform::Ternaer,
        }
    }

    /// Die Regel, nach der jede Matrix ihre Form bekommt.
    pub fn formregel(&self) -> Formregel {
        self.form
    }

    /// **Setzt die Form fuer eine lokale Umwandlung**: ein int8-Modell,
    /// dessen Master aus den int8-Gewichten starten, ternaer nachtrainieren.
    ///
    /// ⛔️ **Nicht umgekehrt:** Ein ternaerer Bereich laesst sich nicht als
    /// int8 trainieren (seine Master tragen nur -a, 0 und +a); das wird
    /// abgewiesen.
    pub fn form_setzen(&mut self, form: Gewichtsform) -> Result<(), Shardfehler> {
        // Die festen Matrizen tragen ihre Umrechnung in der alten Form.
        assert!(!self.hat_feste(), "form_setzen nach nur_matrizen_setzen");
        match (self.form, form) {
            (Formregel::WieArtefakt | Formregel::Einheitlich(Gewichtsform::Ternaer), Gewichtsform::Int8) => {
                Err(Shardfehler::TernaerNichtTrainierbar { ebene: self.von })
            }
            // Ein ternaeres Artefakt bleibt bei seiner Form je Matrix.
            (Formregel::WieArtefakt, Gewichtsform::Ternaer) => Ok(()),
            _ => {
                self.form = Formregel::Einheitlich(form);
                Ok(())
            }
        }
    }

    /// Liest die Gewichte des Bereichs aus dem Modell.
    pub fn aus_modell(m: &IntegerModel, von: usize, bis: usize) -> Result<Self, Shardfehler> {
        if von >= bis || bis > m.num_layers {
            return Err(Shardfehler::BereichUngueltig { von, bis, ebenen: m.num_layers });
        }
        let bereich: Vec<&crate::model::TransformerLayer> = m.layers.iter().take(bis).skip(von).collect();
        // ⚑ **Zustandsebenen traegt der Gemischweg seit dem 2026-10-02**
        //   (T5): vorwaerts ueber denselben Rumpf wie die Inferenz, rueckwaerts
        //   ueber `zustandstraining`. **Mit dichtem Block seit dem 2026-12-24**
        //   ([`Ebenenstand::ZustandDicht`]): Hier stand die Abweisung mit dem
        //   Vermerk, solche Modelle gebe es nicht; die kleinen Hybriden
        //   (`parrot-2b` und ein 27B derselben Bauart) sind solche.
        // ⚑ **Fund 508 geschlossen (2026-10-02):** Tor am Ausgang der
        //   Achtsamkeit und Teildrehung rechnet der Trainingspfad selbst,
        //   vorwaerts Wert fuer Wert wie die Inferenz (das Tor ueber dieselbe
        //   Kernfunktion) und rueckwaerts. Hier wurden beide bis dahin
        //   abgewiesen. `VorwaertspfadNichtGetragen` bleibt fuer das
        //   naechste Bauteil, das die Inferenz kennt und das Training nicht.
        //
        // ⚑ **Fund 516 geschlossen (2026-10-02): der geteilte Experte** rechnet
        //   im Gemischweg mit, vorwaerts Wert fuer Wert wie die Inferenz und
        //   rueckwaerts; bis dahin fehlte er dort und wurde abgewiesen.
        //
        // ⛔️ **Fund 517 (2026-10-02): ternaere Betraege ueber 127.** Der
        //   Trainingspfad leitet ein ternaeres Gewicht als int8 mit Zeilenshift
        //   ab, der Betrag einer Gruppe ist dort hoechstens 127. Ein Import
        //   mit exakt uebernommenen Skalen (das 27B: Betraege bis 6 692, in
        //   jeder Gruppe ueber 127) liegt auf einem feineren Raster; das
        //   Training rundete ihn still auf ein groeberes und rechnete ein
        //   anderes Modell als die Inferenz (Ebene 3: 98 % der Werte
        //   verschieden). Gefunden mit `vorwaertsvergleich`, abgegrenzt am
        //   8B (Betraege bis 127, auch mit angehaengter Drehung Wert fuer Wert
        //   gleich).
        for e in &bereich {
            if ebene_zu_fein_fuer_das_training(e) {
                return Err(Shardfehler::VorwaertspfadNichtGetragen {
                    ebene: e.layer_idx,
                    was: "ternaeren Gruppenbetraegen ueber 127, also einem feineren Raster als dem des Trainings",
                });
            }
        }
        // ⚑ **Traegt das Artefakt ternaere Matrizen, folgt jede Matrix ihm**
        //   ([`Formregel::WieArtefakt`], 2026-10-05).
        //
        // 📌 Hier stand bis dahin „ganz ternaer oder gar nicht“ und eine
        //   Abweisung jedes ternaeren Gemischs. Beides stammte aus der Zeit
        //   vor L13, als ein Gemisch ternaer nicht trainierbar war und kein
        //   Artefakt Ebenen beider Arten trug. Ein ternaeres Gemisch, dessen
        //   empfindliche Ebenen int8 bleiben, waere sonst nie trainierbar.
        // ⚑ **Traegt es Vierbitgewichte (und keine ternaeren), trainieren sie
        //   in ihrer Form** (2026-12-18, [`Formregel::fuer`]): Vier Bit ist
        //   die Zielform der Gemischexperten, und ein Training in int8 mit
        //   Packen danach rundete ein zweites Mal. `form_setzen(Int8)` holt
        //   den alten Weg zurueck.
        let form = if bereich.iter().any(|e| e.ist_ternaer()) {
            Formregel::WieArtefakt
        } else if bereich.iter().any(|e| e.ist_vierbit()) {
            Formregel::Einheitlich(Gewichtsform::Vierbit)
        } else {
            Formregel::Einheitlich(Gewichtsform::Int8)
        };
        let mut master = Vec::with_capacity(bis - von);
        for ebene in m.layers.iter().take(bis).skip(von) {
            master.push(match &ebene.ffn {
                Feedforward::Dense(mlp) => match &ebene.mischer {
                    crate::model::Mischer::Zustand(zs) => Ebenenstand::ZustandDicht {
                        mischer: Mischerstand::Zustand(Box::new([
                            master_aus_gewicht(&zs.in_proj_qkv),
                            master_aus_gewicht(&zs.in_proj_z),
                            master_aus_gewicht(&zs.in_proj_b),
                            master_aus_gewicht(&zs.in_proj_a),
                            master_aus_gewicht(&zs.out_proj),
                            master_aus_gewicht(&zs.conv1d),
                        ])),
                        mlp: Box::new([
                            master_aus_gewicht(&mlp.gate_proj),
                            master_aus_gewicht(&mlp.up_proj),
                            master_aus_gewicht(&mlp.down_proj),
                        ]),
                    },
                    crate::model::Mischer::Achtsamkeit(_) => Ebenenstand::Dicht(Box::new(
                        master_der_ebene(ebene).expect("dichte Ebene hat sieben Matrizen"),
                    )),
                },
                // ⚑ **Die Experten bleiben leer**, siehe [`Ebenenstand`]:
                // Sie kommen dazu, wenn der Router sie wählt.
                Feedforward::Moe(moe) => Ebenenstand::Gemisch {
                    mischer: match &ebene.mischer {
                        crate::model::Mischer::Achtsamkeit(a) => Mischerstand::Achtsamkeit(Box::new([
                            master_aus_gewicht(&a.q_proj),
                            master_aus_gewicht(&a.k_proj),
                            master_aus_gewicht(&a.v_proj),
                            master_aus_gewicht(&a.o_proj),
                        ])),
                        crate::model::Mischer::Zustand(zs) => Mischerstand::Zustand(Box::new([
                            master_aus_gewicht(&zs.in_proj_qkv),
                            master_aus_gewicht(&zs.in_proj_z),
                            master_aus_gewicht(&zs.in_proj_b),
                            master_aus_gewicht(&zs.in_proj_a),
                            master_aus_gewicht(&zs.out_proj),
                            master_aus_gewicht(&zs.conv1d),
                        ])),
                    },
                    router: master_aus_gewicht(&moe.router),
                    geteilt: moe.geteilter_experte.as_ref().map(|ge| {
                        Box::new([
                            master_aus_gewicht(&ge.mlp.gate_proj),
                            master_aus_gewicht(&ge.mlp.up_proj),
                            master_aus_gewicht(&ge.mlp.down_proj),
                            master_aus_gewicht(&ge.tor),
                        ])
                    }),
                    experten: std::collections::BTreeMap::new(),
                },
            });
        }
        // 📌 **Hier stand am 2026-09-08 eine Schranke gegen Modelle mit
        // QK-Normierung**, und sie war richtig: Der Trainingspfad
        // rechnete die Aufmerksamkeit ohne sie, waehrend die Inferenz
        // sie anwandte, und **nichts pruefte das**. Ein Lauf auf einem
        // Qwen3-Artefakt waere durchgelaufen und haette gegen ein
        // Modell trainiert, das es nicht gibt.
        //
        // ⚑ **Sie ist am selben Tag aufgehoben worden**, weil der
        // Vorwaerts- und der Rueckwaertspfad sie jetzt tragen:
        // `qk_norm_heads_mit_spur` und `qk_norm_heads_backward`, der
        // zweite gegen die numerische Ableitung des echten Kernels
        // geprueft. Die Schranke bleibt als Fehlerart bestehen, denn
        // sie ist der Ort, an dem die naechste solche Luecke gemeldet
        // wird.
        Ok(Self { anfang: master.clone(), master, von, bis, form, nur_experten: Vec::new(), feste_halden: Vec::new(), feste: Vec::new(), anfang_quellen: Vec::new() })
    }

    /// Eine Kopie des Standes, für Messungen, die nichts verändern
    /// dürfen.
    ///
    /// ⚑ **Ein Abdruck darf den Stand nicht bewegen.** Wer ihn auf dem
    /// laufenden Stand bildet und dabei einen Schritt rechnet, misst
    /// etwas anderes, als er meldet.
    pub fn clone_stand(&self) -> Self {
        Self {
            master: self.master.clone(),
            anfang: self.anfang.clone(),
            von: self.von,
            bis: self.bis,
            form: self.form,
            nur_experten: self.nur_experten.clone(),
            feste_halden: self.feste_halden.clone(),
            feste: self.feste.clone(),
            anfang_quellen: self.anfang_quellen.clone(),
        }
    }

    /// Wie viele Ebenen der Bereich hält.
    pub fn ebenen(&self) -> usize {
        self.bis - self.von
    }

    /// Die erste Ebene des Bereichs, global.
    pub fn von(&self) -> usize {
        self.von
    }

    /// Der Stand **vor** dem ersten Schritt.
    ///
    /// ⚑ **Lesbar und nicht schreibbar.** Wer ihn setzen könnte, könnte
    /// sein eigenes Δ-Commitment bestimmen, ohne etwas gerechnet zu
    /// haben.
    ///
    /// ⚠️ Nach [`Self::anfang_aus_modell`] stehen die Matrizen, deren Anfang
    /// aus dem Original kommt, hier leer; die Methoden dieses Typs (Δ,
    /// bewegte Gewichte, Paare) bilden sie neu.
    pub fn anfangsstand(&self) -> &[Ebenenstand] {
        &self.anfang
    }

    /// Das Δ dieses Shards, Matrix für Matrix, in kanonischer
    /// Reihenfolge.
    ///
    /// # ⚑ Warum das hier steht und nicht beim Aufrufer
    ///
    /// Pod und Prüfer bilden denselben Abdruck; täte es jeder für sich,
    /// wäre eine Abweichung nicht von einem Rechenfehler zu
    /// unterscheiden. Bei einem Gemisch kommt hinzu, dass **beide
    /// Seiten dieselben Experten in derselben Ordnung** durchlaufen
    /// müssen, und die Ordnung ist die der Expertennummern.
    ///
    /// ⚑ **Ein Experte, den nur eine Seite gewählt hat, fällt auf.** Er
    /// steht dann in der einen Liste und in der anderen nicht, und die
    /// Abdrücke gehen auseinander. Das ist richtig so: Verschiedene
    /// Experten heisst verschiedene Arbeit.
    /// Der Abdruck von [`Self::deltas`] und die Zahl der bewegten Gewichte,
    /// Matrix fuer Matrix gerechnet (2026-12-24): dieselben Werte wie
    /// `trainingsabdruck(&deltas())`, ohne alle Deltas zugleich anzulegen.
    pub fn delta_abdruck(&self) -> (String, usize) {
        let mut r = integer_llm_kernels::optimierer::Abdruckrechner::neu();
        let mut bewegte = 0usize;
        let leer: Vec<Master> = Vec::new();
        for (e, (a, b)) in self.anfang.iter().zip(self.master.iter()).enumerate() {
            let av = a.matrizen();
            let feste = feste_von(&self.feste, e);
            for (i, y) in b.matrizen().into_iter().enumerate() {
                // Eine feste Matrix (R10 a) hat sich nicht bewegt: ihr Δ
                // sind Nullen in voller Laenge.
                if let Some(f) = fest_an(feste, i).filter(|_| y.is_empty()) {
                    r.matrix(&vec![0; f.laenge]);
                    continue;
                }
                // Stufe 2: der Anfang aus dem Original, wenn die Kopie fehlt.
                let x = self.anfang_der_matrix(e, i, av.get(i).copied().unwrap_or(&leer));
                let d = if x.len() == y.len() { delta(&x, y) } else { y.to_vec() };
                bewegte += d.iter().filter(|v| **v != 0).count();
                r.matrix(&d);
            }
        }
        (r.fertig(), bewegte)
    }

    /// Wie viele Master sich bewegt haben, gezaehlt wie in
    /// [`Self::delta_abdruck`], ohne Abdruck und verteilt auf die Kerne der
    /// CPU (2026-12-24).
    pub fn bewegte_gewichte(&self) -> usize {
        let leer: Vec<Master> = Vec::new();
        const STUECK: usize = 1 << 20;
        let zaehle_alle = |stuecke: &[(&[Master], &[Master])]| -> usize {
            let faeden = integer_llm_kernels::linear::kerngrenze().clamp(1, stuecke.len().max(1));
            let zaehle = |(x, y): &(&[Master], &[Master])| -> usize {
                if x.is_empty() {
                    y.iter().filter(|v| **v != 0).count()
                } else {
                    x.iter().zip(y.iter()).filter(|(a, b)| a != b).count()
                }
            };
            std::thread::scope(|bereich| {
                let griffe: Vec<_> = (0..faeden)
                    .map(|t| {
                        let zaehle = &zaehle;
                        bereich.spawn(move || stuecke.iter().skip(t).step_by(faeden).map(zaehle).sum::<usize>())
                    })
                    .collect();
                griffe.into_iter().map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).sum()
            })
        };
        let mut stuecke: Vec<(&[Master], &[Master])> = Vec::new();
        let mut aus_original = 0usize;
        for (e, (a, b)) in self.anfang.iter().zip(self.master.iter()).enumerate() {
            let av = a.matrizen();
            for (i, y) in b.matrizen().into_iter().enumerate() {
                let x: &[Master] = av.get(i).copied().unwrap_or(&leer);
                let y: &[Master] = y;
                // Stufe 2: Fehlt die Kopie, wird der Anfang Matrix fuer
                // Matrix aus dem Original gebildet und gleich gezaehlt, nie
                // alle zugleich.
                if let Some(t) = self.anfang_quelle(e, i).filter(|_| x.is_empty()) {
                    let x = master_aus_gewicht(t);
                    let eigene: Vec<(&[Master], &[Master])> = x.chunks(STUECK).zip(y.chunks(STUECK)).collect();
                    aus_original += zaehle_alle(&eigene);
                    continue;
                }
                if x.len() == y.len() {
                    stuecke.extend(x.chunks(STUECK).zip(y.chunks(STUECK)));
                } else {
                    stuecke.extend(y.chunks(STUECK).map(|c| (&[][..], c)));
                }
            }
        }
        aus_original + zaehle_alle(&stuecke)
    }

    /// Der Abdruck ueber alle Master in kanonischer Reihenfolge, derselbe
    /// Wert wie `Sammelergebnis::abdruck` nach dem Anwenden (2026-12-24).
    pub fn abdruck(&self) -> String {
        let mut r = integer_llm_kernels::optimierer::Abdruckrechner::neu();
        for (i, e) in self.master.iter().enumerate() {
            let feste = feste_von(&self.feste, i);
            for (n, mm) in e.matrizen().into_iter().enumerate() {
                // Eine feste Matrix (R10 a) traegt ihren Stand aus dem
                // Original bei, derselbe Wert wie ihr unbewegter Master.
                match fest_an(feste, n) {
                    Some(f) if mm.is_empty() => r.matrix(&f.master()),
                    _ => r.matrix(mm),
                }
            }
        }
        r.fertig()
    }

    pub fn deltas(&self) -> Vec<Vec<Master>> {
        self.anfang
            .iter()
            .zip(self.master.iter())
            .enumerate()
            .flat_map(|(e, (a, b))| {
                let (av, bv) = (a.matrizen(), b.matrizen());
                let feste = feste_von(&self.feste, e);
                // ⚑ Ein neu hinzugekommener Experte hat im Anfangsstand
                // kein Gegenstück. Sein Δ ist dann sein voller Stand
                // gegen null, und genau das drückt `delta` gegen eine
                // Nullmatrix aus.
                let leer: Vec<Master> = Vec::new();
                bv.into_iter()
                    .enumerate()
                    .map(|(i, y)| {
                        // Eine feste Matrix (R10 a): Nullen in voller Laenge.
                        if let Some(f) = fest_an(feste, i).filter(|_| y.is_empty()) {
                            return vec![0; f.laenge];
                        }
                        let x = self.anfang_der_matrix(e, i, av.get(i).copied().unwrap_or(&leer));
                        if x.len() == y.len() {
                            delta(&x, y)
                        } else {
                            y.to_vec()
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Anfang und Jetzt, Matrix für Matrix, **vollständig auch für die
    /// Experten**, die erst im Lauf hinzukamen.
    ///
    /// # 📌 Fund 346 (2026-09-12): `zip` bricht an der kürzeren Seite ab
    ///
    /// Der Anfangsstand einer Gemischebene trägt **keine** Experten: Ein
    /// Experte bekommt seinen Master erst, wenn der Router ihn wählt,
    /// und das geschieht nach der Aufnahme des Anfangs. Wer
    /// `anfang.matrizen().zip(jetzt.matrizen())` bildet, bekommt
    /// deshalb genau so viele Paare, wie der Anfang Matrizen hat, also
    /// **Aufmerksamkeit und Router**, und keinen einzigen Experten.
    /// `zip` sagt dazu nichts.
    ///
    /// ⛔️ **Drei Meldungen von `trainingsguete` waren dadurch blind für
    /// den Teil des Modells, den ein Gemisch überhaupt trainiert:** die
    /// Ausreisserzeile, die Zahl der geänderten int8-Gewichte und die
    /// der verschobenen Zeilenskalen. Ein Lauf auf `magpie-30b-a3b-int8`
    /// meldete „0,32 Prozent der Gewichte geändert"; der Nenner
    /// 19 136 512 ist auf das Gewicht genau Aufmerksamkeit plus Router
    /// einer Ebene (18 874 368 + 262 144), während im selben Lauf 261
    /// Millionen Gewichte bewegt wurden, also rund fünfundfünfzig
    /// Expertenäquivalente.
    ///
    /// **Am schwersten wiegt die Ausreisserzeile.** Sie ist die
    /// Schranke, die einen entgleisten Lauf sichtbar macht (Faktor
    /// 359,34 statt 1,00 bei einer falschen Schrittweite). Auf einem
    /// Gemisch sah sie den Experten gar nicht zu.
    ///
    /// ⚑ **Das Δ-Commitment ist davon nicht betroffen.** [`Self::deltas`]
    /// läuft über die **Master**-Seite und setzt für einen fehlenden
    /// Anfang eine Nullmatrix ein; der Abdruck deckt die Experten also
    /// ab. Betroffen war die Anzeige, nicht der Konsens.
    ///
    /// # Was diese Methode tut
    ///
    /// Sie läuft über die Master-Seite, also in kanonischer Reihenfolge
    /// über alles, was der Lauf hält, und stellt jeder Matrix ihren
    /// Anfangsstand gegenüber. Für einen Experten, der im Anfang fehlt,
    /// wird dieser **aus dem Modell neu gebildet**, mit demselben
    /// Konstruktor, den auch das Routing benutzt. Damit ist der
    /// Vergleich der, den man meint: gegen den Stand vor dem ersten
    /// Schritt.
    ///
    /// ⚠️ Eine feste Matrix (R10 a, [`Self::nur_matrizen_setzen`]) steht hier
    /// mit zwei leeren Seiten: Sie hat sich nicht bewegt, zaehlt aber auch
    /// nicht in einen Nenner.
    pub fn paare_mit_anfang<'a>(&'a self, m: &IntegerModel) -> Vec<Matrixpaare<'a>> {
        let mut aus = Vec::with_capacity(self.master.len());
        for (i, jetzt) in self.master.iter().enumerate() {
            let ebene = self.von + i;
            let vorher: Vec<Vec<Master>> = match (self.anfang.get(i), jetzt) {
                // Dichte Ebene: die Listen sind gleich lang.
                (Some(a), Ebenenstand::Dicht(_) | Ebenenstand::ZustandDicht { .. }) => {
                    a.matrizen().into_iter().enumerate().map(|(n, s)| self.anfang_der_matrix(i, n, s).into_owned()).collect()
                }
                (Some(Ebenenstand::Gemisch { mischer, router, geteilt, .. }),
                 Ebenenstand::Gemisch { experten, .. }) => {
                    let mut v: Vec<Vec<Master>> = mischer.matrizen().to_vec();
                    v.push(router.clone());
                    if let Some(g) = geteilt {
                        v.extend(g.iter().cloned());
                    }
                    // ⚑ **Dieselbe kanonische Reihenfolge wie
                    // `matrizen()`**: Experten nach ihrer Nummer. Eine
                    // andere Ordnung verglände Matrizen über Kreuz, und
                    // das faellt an den Laengen nicht auf.
                    let moe = match m.layers.get(ebene).map(|l| &l.ffn) {
                        Some(Feedforward::Moe(g)) => Some(g),
                        _ => None,
                    };
                    for nr in experten.keys() {
                        match moe.and_then(|g| g.experts.get(*nr as usize)) {
                            Some(ex) => {
                                v.push(master_aus_gewicht(&ex.gate_proj));
                                v.push(master_aus_gewicht(&ex.up_proj));
                                v.push(master_aus_gewicht(&ex.down_proj));
                            }
                            // Kann nicht vorkommen, solange Stand und
                            // Modell zusammengehoeren; dann lieber eine
                            // leere Matrix als ein falsches Paar.
                            None => {
                                v.push(Vec::new());
                                v.push(Vec::new());
                                v.push(Vec::new());
                            }
                        }
                    }
                    v
                }
                _ => Vec::new(),
            };
            aus.push((ebene, vorher, jetzt.matrizen()));
        }
        aus
    }

    /// Wie viele Gewichte der Shard insgesamt fortschreibt.
    pub fn gewichte_gesamt(&self) -> usize {
        // Die festen Matrizen (R10 a) zaehlen mit, wie vorher ihre Master.
        self.master
            .iter()
            .enumerate()
            .flat_map(|(i, e)| {
                let feste = feste_von(&self.feste, i);
                e.matrizen().into_iter().enumerate().map(move |(n, m)| laenge_oder_fest(fest_an(feste, n), m) as usize)
            })
            .sum()
    }
}

/// Der Mitschnitt eines Shards zwischen Vorwärts- und Rückwärtslauf.
///
/// ⚑ **Das ist der Zustand, den die Inferenz nicht hat.** Er gehört
/// nicht in eine Nachricht und nicht in den Konsens: Er ist zu gross und
/// vollständig aus Eingabe und Gewichten wiederherstellbar. Wer ihn
/// verliert, rechnet das Segment neu.
pub struct Shardmitschnitt {
    /// Je Ebene des Bereichs: der Residualstrom **vor** ihr.
    pub eingaenge: Vec<Vec<Vec<i16>>>,
    /// Je Ebene des Bereichs: ihre Spur.
    pub spuren: Vec<Ebenenmitschnitt>,
    /// Der Ausgang des Bereichs, also der Eingang des nächsten Shards.
    pub ausgang: Vec<Vec<i16>>,
}

/// Die Spur **einer** Ebene, dicht oder als Expertengemisch.
pub enum Ebenenmitschnitt {
    /// Die Spur einer dichten Ebene, wie der Kernel sie liefert.
    Dicht(Box<Ebenenspur>),
    /// Die Spur einer Gemischebene.
    Gemisch(Box<Gemischebenenspur>),
}

/// Was eine Gemischebene vorwärts hinterlässt.
///
/// ⚑ **Dieselben Felder wie [`Ebenenspur`], nur ist der Block ein
/// anderer.** Aufmerksamkeit, beide Normierungen und der Residualstrom
/// verhalten sich in einer Gemischebene genau wie in einer dichten; wer
/// sie hier anders rechnete, bekäme zwei Ebenenarten, die sich nicht
/// nur im Feedforward unterscheiden.
#[derive(Default)]
pub struct Gemischebenenspur {
    /// Die erste Normierung je Position.
    pub norm_ein: Vec<Vec<i16>>,
    /// Ihre Zwischenwerte.
    pub norm_ein_spur: Vec<integer_llm_kernels::rmsnorm::Rmsnormspur>,
    /// Die Spur des Aufmerksamkeitsblocks (leer bei einer Zustandsebene).
    pub aufmerksamkeit: integer_llm_kernels::trainingsschritt::Aufmerksamkeitsspur,
    /// Die Spur der Zustandsschicht, falls die Ebene rekurrent mischt.
    pub zustand: Option<Box<crate::model::Zustandsspur>>,
    /// Der Residualstrom nach der ersten Addition.
    pub residual: Vec<Vec<i16>>,
    /// Die zweite Normierung je Position.
    pub norm_mitte: Vec<Vec<i16>>,
    /// Ihre Zwischenwerte.
    pub norm_mitte_spur: Vec<integer_llm_kernels::rmsnorm::Rmsnormspur>,
    /// Was das Gemisch je Position getan hat.
    pub gemisch: Vec<Gemischteil>,
    /// Bei einer Zustandsschicht mit dichtem Block statt `gemisch`: die
    /// Zwischenwerte des Blocks je Position.
    pub dicht: Vec<integer_llm_kernels::mlp::Mlpspur>,
    /// Der Ausgang der Ebene je Position.
    pub y: Vec<Vec<i16>>,
}

/// Was das Expertengemisch **an einer Position** getan hat.
///
/// ⚑ **Je Position eine eigene Auswahl**, und darin liegt der ganze
/// Unterschied zum dichten Block: Bei 128 Experten und Top-8 wählt jede
/// Position ihre eigenen acht, und der Rückwärtsweg muss wissen,
/// **welche** es waren und **mit welchem Gewicht**. Nur sie haben einen
/// Gradienten.
pub struct Gemischteil {
    /// Die gewählten Experten, in Auswahlreihenfolge.
    pub experten: Vec<u16>,
    /// Die Mischgewichte, in derselben Folge.
    pub gewichte: Vec<i32>,
    /// Die Ausgabe jedes gewählten Experten.
    pub ausgaben: Vec<Vec<i16>>,
    /// Die Zwischenwerte jedes gewählten Experten.
    pub teile: Vec<integer_llm_kernels::mlp::Mlpspur>,
    /// Die Routerlogits über alle Experten.
    pub logits: Vec<i32>,
    /// Was der geteilte Experte an dieser Position getan hat, falls es ihn
    /// gibt.
    pub geteilt: Option<Geteiltteil>,
}

/// Was der **geteilte Experte** an einer Position getan hat.
pub struct Geteiltteil {
    /// Die Zwischenwerte seines MLP.
    pub spur: integer_llm_kernels::mlp::Mlpspur,
    /// Seine Ausgabe vor dem Tor, auf der Akkumulationsskala des Blocks.
    pub ausgabe: Vec<i16>,
    /// Der Faktor `sigmoid(tor)` auf den Bruchstellen der Sigmoid-Tabelle.
    pub faktor: i64,
}

/// Was ein Shard nach dem Rückwärtslauf abliefert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shardergebnis {
    /// `dL/dX` am **Eingang** des Bereichs, je Position.
    ///
    /// Das ist, was Shard *j−1* als `dL/dZ` an seinem Ausgang liest.
    pub eingang: Vec<Vec<i32>>,
    /// Die Skalen, auf denen [`Shardergebnis::eingang`] steht, **je
    /// Kanal**.
    ///
    /// ⚑ **Muss mit über den Draht**, siehe den Modulkopf: Ein Gradient
    /// ohne Skala ist eine Zahl ohne Einheit.
    ///
    /// ⚑ **Und es ist ein Feld, keine Zahl.** Der Residualstrom dieses
    /// Projekts trägt **eine Verschiebung je Kanal**, nicht eine für
    /// alle. Wer hier ein `u8` erwartete, hätte den Gradienten eines
    /// jeden Kanals ausser einem falsch skaliert, und der Fehler wäre
    /// klein genug, um wie Rauschen auszusehen.
    pub eingang_frac: Vec<u8>,
    /// Der Abdruck über die **Änderung** an den Gewichten dieses Shards.
    pub delta_commitment: String,
    /// Der Abdruck über den **Endstand** der Gewichte dieses Shards.
    pub abdruck: String,
    /// Wie viele Gewichte sich bewegt haben.
    pub bewegte_gewichte: usize,
    /// Wie viele Gewichte der Bereich hat.
    pub gewichte_gesamt: usize,
    /// Welche **globale** Ebene die Übertragungsform verlassen hat.
    ///
    /// ⚑ **Eine Panik wäre hier keine Antwort.** Ein Pod, dessen Segment
    /// aus der Form läuft, muss das melden können, damit die Kette es
    /// als gescheitert verbucht statt auf ein Ergebnis zu warten, das
    /// nie kommt: **Ein Absturz ist von einem ausgefallenen Miner nicht
    /// zu unterscheiden.**
    pub aus_der_form: Option<usize>,
}

/// Fehler eines Shardlaufs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shardfehler {
    /// Der Bereich liegt nicht im Modell oder ist leer.
    BereichUngueltig { von: usize, bis: usize, ebenen: usize },
    /// Gewichtsstand und Modell beschreiben verschiedene Ebenenarten.
    ///
    /// ⚑ **Das ist ein Fehler des Aufrufers, kein fehlendes Merkmal.**
    /// Gemischebenen trägt der Shardweg seit dem 2026-09-06. Diese
    /// Meldung kommt, wenn ein Gewichtsstand aus einem anderen Modell
    /// stammt als die Spur, und dann wäre jede Rechnung darauf sinnlos.
    ArtPasstNicht { ebene: usize },
    /// 📌 **Das Modell hat QK-Normierung, der Trainingspfad nicht.**
    ///
    /// Qwen3 normiert Q und K je Kopf, bevor die Aufmerksamkeit
    /// rechnet; `model.rs` tut das im Vorwaertspfad, `vorwaerts_der_ebene`
    /// im Trainingspfad **nicht**.
    ///
    /// ⚑ **Bis zum 2026-09-08 fiel das nicht auf, weil nichts es
    /// pruefte.** Ein Lauf auf einem Qwen3-Artefakt waere
    /// durchgelaufen und haette eine andere Aufmerksamkeit gerechnet
    /// als die Inferenz, also einen Gradienten zu einem Modell, das es
    /// nicht gibt. **Ein stiller Unterschied im Vorwaertspfad ist die
    /// schlimmste Sorte**, weil das Ergebnis plausibel aussieht.
    QkNormNichtGetragen { ebene: usize },
    /// Der eingehende Gradient passt nicht zur Folge.
    GradientPasstNicht { erwartet: usize, bekommen: usize },
    /// ⛔️ **Die Ebene passt nicht zur ternaeren Form**: ein Bereich, der
    /// ternaere und int8-Ebenen mischt, ein ternaerer Bereich mit
    /// Expertengemisch, oder ein ternaerer Bereich, der als int8 trainiert
    /// werden soll. Ein ternaerer Bereich trainiert ternaer: Der Master ist
    /// hochaufgeloest, die Rechnung sieht je Gruppe -a, 0 und +a.
    TernaerNichtTrainierbar { ebene: usize },
    /// ⛔️ **Eine rekurrente Zustandsschicht mit dichtem Block**: Den Weg
    /// gibt es nur mit Expertengemisch (T5, 2026-10-02), weil es nur solche
    /// Modelle gibt. Vorher war jede Zustandsebene abgewiesen, davor eine
    /// Panik beim Einlesen.
    ZustandsschichtNichtGetragen { ebene: usize },
    /// ⛔️ **Die Ebene rechnet vorwaerts etwas, das der Trainingspfad nicht
    /// rechnet** (Fund 508): ein Tor am Ausgang der Achtsamkeit, oder eine
    /// Positionsdrehung ueber nur einen Teil des Kopfes. (Die
    /// Eingangsdrehung vor einer Projektion gehoerte dazu, bis der
    /// Trainingspfad sie am selben Tag bekam.)
    ///
    /// 📌 **Bis zum 2026-09-30 lief ein solcher Bereich durch.** Der
    /// Trainingspfad hat seinen eigenen Vorwaertspass, und der kannte keine
    /// der drei: Gedrehte Gewichte bekamen eine ungedrehte Eingabe, das Tor
    /// fiele weg und seine Zeilen in `q_proj` laegen als Abfragen in den
    /// Koepfen, die Positionstabelle wuerde mit der falschen Breite gelesen.
    /// Jedes davon gibt Zahlen und keinen Fehler, also einen Gradienten zu
    /// einem Modell, das es nicht gibt. Derselbe Fall wie
    /// [`Shardfehler::QkNormNichtGetragen`], eine Bauart spaeter.
    VorwaertspfadNichtGetragen { ebene: usize, was: &'static str },
}

impl std::fmt::Display for Shardfehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BereichUngueltig { von, bis, ebenen } => write!(
                f,
                "Ebenenbereich {von}..{bis} liegt nicht in einem Modell mit {ebenen} Ebenen"
            ),
            Self::QkNormNichtGetragen { ebene } => write!(
                f,
                "Ebene {ebene} hat QK-Normierung (Qwen3), und der Trainingspfad rechnet sie \
                 NICHT. Ein Lauf darauf traeniert gegen eine andere Aufmerksamkeit als die \
                 Inferenz. Bis das gebaut ist, traegt der Trainingspfad nur Modelle ohne \
                 QK-Normierung"
            ),
            Self::ArtPasstNicht { ebene } => write!(
                f,
                "der Gewichtsstand der Ebene {ebene} passt nicht zu ihrer Art im Modell"
            ),
            Self::GradientPasstNicht { erwartet, bekommen } => write!(
                f,
                "der eingehende Gradient hat {bekommen} Positionen, die Folge {erwartet}"
            ),
            Self::TernaerNichtTrainierbar { ebene } => write!(
                f,
                "Ebene {ebene} passt nicht zur ternaeren Form: Ein Bereich ist ganz ternaer \
                 oder gar nicht, ohne Expertengemisch, und ein ternaerer Bereich trainiert ternaer"
            ),
            Self::ZustandsschichtNichtGetragen { ebene } => write!(
                f,
                "Ebene {ebene} ist eine rekurrente Zustandsschicht mit dichtem Block; der \
                 Trainingspfad traegt sie bisher nur mit Expertengemisch"
            ),
            Self::VorwaertspfadNichtGetragen { ebene, was } => write!(
                f,
                "Ebene {ebene} rechnet vorwaerts mit {was}, und der Trainingspfad rechnet das \
                 NICHT. Ein Lauf darauf traeniert gegen ein anderes Modell als die Inferenz"
            ),
        }
    }
}

impl std::error::Error for Shardfehler {}

/// **Liegt eine ternaere Matrix auf einem feineren Raster, als das Training
/// darstellt?** Das Training leitet ein ternaeres Gewicht als int8 mit
/// Zeilenshift ab; ein Gruppenbetrag ueber 127 passt dort nicht (Fund 517).
pub fn ternaer_zu_fein(t: &crate::model::QTensor) -> bool {
    match &*t.data {
        crate::model::Gewichtsdaten::Ternaer(td) => td.matrix().betraege().iter().any(|b| b.unsigned_abs() > 127),
        _ => false,
    }
}

/// Ob irgendeine Matrix einer Ebene zu fein fuer das Training ist.
fn ebene_zu_fein_fuer_das_training(e: &crate::model::TransformerLayer) -> bool {
    let a = match &e.mischer {
        crate::model::Mischer::Achtsamkeit(_) => {
            let a = e.achtsamkeit();
            [&a.q_proj, &a.k_proj, &a.v_proj, &a.o_proj].into_iter().any(ternaer_zu_fein)
        }
        crate::model::Mischer::Zustand(_) => false,
    };
    let f = match &e.ffn {
        Feedforward::Dense(mlp) => [&mlp.gate_proj, &mlp.up_proj, &mlp.down_proj].into_iter().any(ternaer_zu_fein),
        Feedforward::Moe(moe) => moe
            .experts
            .iter()
            .any(|x| [&x.gate_proj, &x.up_proj, &x.down_proj].into_iter().any(ternaer_zu_fein)),
    };
    a || f
}

/// Der Vorwärtslauf eines Shards, **mit Mitschnitt**.
///
/// `hidden` ist der Residualstrom am Eingang des Bereichs, je Position.
/// Bei Shard 0 ist das die Einbettung.
///
/// ⚑ **Die Gewichte kommen aus den Mastern und nicht aus dem Artefakt.**
/// Ein Trainingsschritt schreibt Master fort; würde vorwärts mit den
/// Artefaktgewichten gerechnet und rückwärts gegen die Master, liefen
/// beide nach dem ersten Schritt auseinander.
pub fn vorwaerts(
    m: &IntegerModel,
    g: &mut Shardgewichte,
    v: &Shardvorgaben,
    hidden: &[Vec<i16>],
) -> Result<Shardmitschnitt, Shardfehler> {
    Ok(vorwaerts_gruppe(m, g, v, &[hidden])?.pop().expect("eine Folge"))
}

/// **Der Vorwaertslauf eines Bereichs fuer eine Gruppe von Folgen**
/// (2026-12-24): je Ebene die Gewichte einmal aus den Mastern, dichte Ebenen
/// ueber `trainingsschritt::vorwaerts_der_ebene_gruppe`, Zustandsebenen mit
/// dichtem Block ueber [`zustand_dicht_vorwaerts_gruppe`] (der Block jeweils
/// fuer alle Positionen aller Folgen auf einmal, auf der Karte, wenn das
/// Training sie eingeschaltet hat), Gemischebenen Folge fuer Folge. Je Folge
/// derselbe Mitschnitt wie Folge fuer Folge; [`vorwaerts`] ist die Gruppe aus
/// einer Folge.
pub fn vorwaerts_gruppe(
    m: &IntegerModel,
    g: &mut Shardgewichte,
    v: &Shardvorgaben,
    hidden: &[&[Vec<i16>]],
) -> Result<Vec<Shardmitschnitt>, Shardfehler> {
    use integer_llm_kernels::trainingsschritt::vorwaerts_der_ebene_gruppe;
    let form = g.form;
    if v.von >= v.bis || v.bis > m.num_layers || g.von != v.von || g.bis != v.bis {
        return Err(Shardfehler::BereichUngueltig { von: v.von, bis: v.bis, ebenen: m.num_layers });
    }
    let grad_lut = silu_grad_aus_lut(&m.silu_lut);
    let tab = Ebenentabellen { cos: &m.cos_lut, sin: &m.sin_lut, exp: &m.exp_lut, rsqrt: &m.rsqrt_lut, silu: &m.silu_lut, silu_grad: &grad_lut };
    let mut mitschnitte: Vec<Shardmitschnitt> = hidden
        .iter()
        .map(|_| Shardmitschnitt { eingaenge: Vec::with_capacity(v.bis - v.von), spuren: Vec::with_capacity(v.bis - v.von), ausgang: Vec::new() })
        .collect();
    let mut stroeme: Vec<Vec<Vec<i16>>> = hidden.iter().map(|h| h.to_vec()).collect();

    for (i, e) in (v.von..v.bis).enumerate() {
        let ebene = &m.layers[e];
        let spuren: Vec<Ebenenmitschnitt> = match &ebene.ffn {
            // ⚑ Eine Zustandsschicht mit dichtem Block (2026-12-24).
            Feedforward::Dense(mlp) if matches!(g.master[i], Ebenenstand::ZustandDicht { .. }) => {
                let refs: Vec<&[Vec<i16>]> = stroeme.iter().map(Vec::as_slice).collect();
                zustand_dicht_vorwaerts_gruppe(m, ebene, mlp, &g.master[i], feste_von(&g.feste, i), e, v, &refs, tab, form)?
                    .into_iter()
                    .map(|s| Ebenenmitschnitt::Gemisch(Box::new(s)))
                    .collect()
            }
            Feedforward::Dense(mlp) => {
                let is = mlp.gate_proj.shape[0];
                let breiten = breiten_der_ebene(m, is);
                let Ebenenstand::Dicht(master) = &g.master[i] else {
                    return Err(Shardfehler::ArtPasstNicht { ebene: e });
                };
                let f = form.fuer_ebene(ebene);
                let feste = feste_von(&g.feste, i);
                let umgerechnet: Vec<_> = (0..7)
                    .map(|n| gewicht_oder_fest(fest_an(feste, n), &master[n], |mm| gewicht_aus_master_als(mm, breiten[n], MASTER_FRAC, f)))
                    .collect();
                let gew = gewichte_der_ebene(&umgerechnet, ebene);
                let vg = vorgaben_der_ebene(m, &ebene.scales, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, f);
                let refs: Vec<&[Vec<i16>]> = stroeme.iter().map(Vec::as_slice).collect();
                let uhr_d = std::time::Instant::now();
                let r: Vec<_> = vorwaerts_der_ebene_gruppe(gew, &refs, vorspannungen_der_ebene(ebene), tab, vg)
                    .into_iter()
                    .map(|s| Ebenenmitschnitt::Dicht(Box::new(s)))
                    .collect();
                if std::env::var_os("MYL_V2_ZEIT").is_some() {
                    eprintln!("[V2 Zeit] vorwaerts dichte Ebene {e}: {} ms", uhr_d.elapsed().as_millis());
                }
                r
            }
            Feedforward::Moe(moe) => {
                // ⚑ Nur die Experten der Karte bekommen Master (2026-12-24,
                //   `ebenen_training`); die uebrigen rechnen aus dem Original.
                let nur = g.nur(i);
                let mut aus = Vec::with_capacity(stroeme.len());
                for strom in &stroeme {
                    aus.push(Ebenenmitschnitt::Gemisch(Box::new(gemisch_vorwaerts(m, ebene, moe, &mut g.master[i], e, v, strom, tab, form, nur.as_ref())?)));
                }
                aus
            }
        };
        for ((ms, strom), spur) in mitschnitte.iter_mut().zip(stroeme.iter_mut()).zip(spuren) {
            let y = match &spur {
                Ebenenmitschnitt::Dicht(s) => s.y.clone(),
                Ebenenmitschnitt::Gemisch(s) => s.y.clone(),
            };
            ms.eingaenge.push(std::mem::replace(strom, y));
            ms.spuren.push(spur);
        }
    }
    for (ms, strom) in mitschnitte.iter_mut().zip(stroeme) {
        ms.ausgang = strom;
    }
    Ok(mitschnitte)
}

/// Der Vorwaertslauf einer **Zustandsschicht mit dichtem Block fuer eine
/// Gruppe von Folgen** (2026-12-24, [`Ebenenstand::ZustandDicht`]).
///
/// ⚑ **Dieselben Schritte wie [`gemisch_vorwaerts`] mit Zustandsschicht**
/// (erste Normierung, Mischer ab leerem Zustand ueber denselben Rumpf wie die
/// Inferenz, Residual, zweite Normierung, zweite Residualaddition) je Folge,
/// die Gewichte einmal aus den Mastern, der Block fuer alle Positionen aller
/// Folgen auf einmal ([`integer_llm_kernels::trainingsschritt::mlp_block_stapel`]
/// ohne Drehung, dieselbe Rechnung wie die Inferenz). Die Spur ist je Folge
/// eine [`Gemischebenenspur`] mit `dicht` statt `gemisch`.
///
/// 📌 **Neben `gemisch_vorwaerts` und nicht hineingezogen**: Den gemeinsamen
/// Teil herauszuloesen hiesse, den Gemischweg zu aendern, und den belegt nur
/// ein Lauf an einem Modell mit 30 Milliarden Gewichten. Die Probe
/// `zustand_dicht_wie_die_inferenz` (in `ebenen_training`) haelt diesen Weg
/// Wert fuer Wert gegen die Inferenz.
#[allow(clippy::too_many_arguments)]
fn zustand_dicht_vorwaerts_gruppe(
    m: &IntegerModel,
    ebene: &crate::model::TransformerLayer,
    mlp: &crate::model::DenseMlp,
    stand: &Ebenenstand,
    feste: &[Option<Festmatrix>],
    e: usize,
    v: &Shardvorgaben,
    hidden: &[&[Vec<i16>]],
    tab: Ebenentabellen<'_>,
    form: Formregel,
) -> Result<Vec<Gemischebenenspur>, Shardfehler> {
    use integer_llm_kernels::fixed_point::rescale_i64;
    use integer_llm_kernels::trainingsschritt::mlp_block_mit_spur;

    let Ebenenstand::ZustandDicht { mischer: Mischerstand::Zustand(z), mlp: mm } = stand else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    let crate::model::Mischer::Zustand(zs) = &ebene.mischer else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    let sc = &ebene.scales;
    let cfg = &m.config;
    let hs = m.hidden_size;
    let is = mlp.gate_proj.shape[0];
    let f = form.fuer_ebene(ebene);
    let vg = vorgaben_der_ebene(m, sc, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, f);
    let (a_vorgaben, m_vorgaben) = vg.bloecke();
    let acc_attn = vg.acc_attn();
    let acc_mlp = vg.acc_mlp();
    let aus_frac = vg.aus_frac;
    let zs_master = zustandsschicht_aus_mastern(zs, z, form, feste);
    let zeitspur = std::env::var_os("MYL_V2_ZEIT").is_some();
    let uhr_v = std::time::Instant::now();
    // ⚑ **Die Folgen gleichzeitig** (2026-12-24): Normierung, Zustandsschicht
    //   und zweite Normierung rechnet jede Folge fuer sich (vorher eine nach
    //   der anderen, die Rekurrenz einer Folge nutzte nur so viele Faeden wie
    //   Koepfe). Jede Spur ist dieselbe Rechnung, in der Reihenfolge der Folgen.
    let eine_folge = |folge: &[Vec<i16>]| -> Gemischebenenspur {
        let mut spur = Gemischebenenspur::default();
        // 1. Erste Normierung je Position.
        for h in folge.iter() {
            let mut ns = integer_llm_kernels::rmsnorm::Rmsnormspur::Leer;
            let n = integer_llm_kernels::rmsnorm::rmsnorm_i16_mit_spur(
                h,
                &sc.residual_in_frac,
                &ebene.input_layernorm_gamma.data,
                &ebene.input_layernorm_gamma.shifts,
                tab.rsqrt,
                cfg.rsqrt_input_shift,
                cfg.rsqrt_output_frac,
                m.inv_n_q20,
                a_vorgaben.act_frac,
                Some(&mut ns),
            );
            spur.norm_ein.push(n);
            spur.norm_ein_spur.push(ns);
        }

        // 2. Die Zustandsschicht aus den Mastern, ab leerem Zustand.
        let zeilen: Vec<&[i16]> = spur.norm_ein.iter().map(Vec::as_slice).collect();
        let (mischer_aus, zspur) = m.zustandsschicht_mit_spur(ebene, &zs_master, &zeilen, &acc_attn);
        spur.zustand = Some(Box::new(zspur));

        // 3. Residual und zweite Normierung je Position.
        for (nr, h) in folge.iter().enumerate() {
            let o_aus = &mischer_aus[nr];
            let mut residual = vec![0i16; hs];
            for i in 0..hs {
                let r = rescale_i64(i64::from(h[i]), sc.residual_in_frac[i], acc_attn[i]);
                let summe = r + i64::from(o_aus[i]);
                residual[i] = klemme_i16(rescale_i64(summe, acc_attn[i], sc.residual_mid_frac[i]));
            }
            let mut ns = integer_llm_kernels::rmsnorm::Rmsnormspur::Leer;
            let norm = integer_llm_kernels::rmsnorm::rmsnorm_i16_mit_spur(
                &residual,
                &sc.residual_mid_frac,
                &ebene.post_attention_layernorm_gamma.data,
                &ebene.post_attention_layernorm_gamma.shifts,
                tab.rsqrt,
                cfg.rsqrt_input_shift,
                cfg.rsqrt_output_frac,
                m.inv_n_q20,
                m_vorgaben.act_frac,
                Some(&mut ns),
            );
            spur.residual.push(residual);
            spur.norm_mitte.push(norm);
            spur.norm_mitte_spur.push(ns);
        }
        spur
    };
    let faeden = integer_llm_kernels::linear::kerngrenze().clamp(1, hidden.len().max(1));
    let mut spuren: Vec<Gemischebenenspur> = if faeden < 2 {
        hidden.iter().map(|f| eine_folge(f)).collect()
    } else {
        let je = hidden.len().div_ceil(faeden);
        std::thread::scope(|bereich| {
            let griffe: Vec<_> = hidden
                .chunks(je)
                .map(|teil| {
                    let eine_folge = &eine_folge;
                    bereich.spawn(move || teil.iter().map(|f| eine_folge(f)).collect::<Vec<_>>())
                })
                .collect();
            griffe.into_iter().flat_map(|g| g.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
        })
    };
    let t_folgen = uhr_v.elapsed().as_millis();
    // 4. Der dichte Block fuer alle Positionen aller Folgen: ohne Drehung
    //    gebuendelt (auf der Karte, wenn sich das lohnt; dieselben Zahlen wie
    //    je Position), mit Drehung je Position.
    let breiten = breiten_der_ebene(m, is);
    let uhr_b = std::time::Instant::now();
    // Gate, Up, Down stehen hinter den sechs Matrizen der Zustandsschicht.
    let w: Vec<_> = (0..3)
        .map(|n| gewicht_oder_fest(fest_an(feste, 6 + n), &mm[n], |x| gewicht_aus_master_als(x, breiten[4 + n], MASTER_FRAC, f)))
        .collect();
    let t_umrechnen = uhr_b.elapsed().as_millis();
    let drehung = crate::trainingsschleife::mlpdrehungen(mlp);
    let bloecke: Vec<(Vec<i16>, integer_llm_kernels::mlp::Mlpspur)> = if drehung.ist_leer() {
        let ein: Vec<&[i16]> = spuren.iter().flat_map(|s| s.norm_mitte.iter().map(Vec::as_slice)).collect();
        integer_llm_kernels::trainingsschritt::mlp_block_stapel(&ein, [(&w[0].0, &w[0].1), (&w[1].0, &w[1].1), (&w[2].0, &w[2].1)], m_vorgaben, &acc_mlp, tab.silu)
    } else {
        spuren
            .iter()
            .flat_map(|s| s.norm_mitte.iter())
            .map(|norm| {
                let mut ms = integer_llm_kernels::mlp::Mlpspur::default();
                let b = mlp_block_mit_spur(norm, &w[0].0, &w[0].1, &w[1].0, &w[1].1, &w[2].0, &w[2].1, drehung, tab.silu, m_vorgaben, &acc_mlp, &mut ms);
                (b, ms)
            })
            .collect()
    };

    let t_block = uhr_b.elapsed().as_millis();
    // 5. Zweite Residualaddition, je Folge.
    let mut bloecke = bloecke.into_iter();
    for spur in spuren.iter_mut() {
        for nr in 0..spur.residual.len() {
            let (block, ms) = bloecke.next().expect("ein Block je Position");
            let residual = &spur.residual[nr];
            let mut y = vec![0i16; hs];
            for i in 0..hs {
                let r = rescale_i64(i64::from(residual[i]), sc.residual_mid_frac[i], acc_mlp[i]);
                let summe = r + i64::from(block[i]);
                y[i] = klemme_i16(rescale_i64(summe, acc_mlp[i], aus_frac[i]));
            }
            spur.dicht.push(ms);
            spur.y.push(y);
        }
    }
    if zeitspur {
        eprintln!("[V2 Zeit] vorwaerts Ebene {e}: Folgen {t_folgen} ms, Block und Rest {} ms (umrechnen {t_umrechnen}, Block bis {t_block})", uhr_v.elapsed().as_millis() - t_folgen);
        let zz: Vec<u64> = crate::model::ZUSTAND_TEILZEIT.iter().map(|z| z.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000).collect();
        eprintln!("[V2 Zeit] Zustandsschicht davon (Summe ueber Faeden): Projektionen {} | Faltung {} | Vorbereitung {} | Rekurrenz {} | Ausgangstor {} | Mitschnitt {} | out_proj {} ms", zz[0], zz[1], zz[2], zz[3], zz[4], zz[5], zz[6]);
    }
    Ok(spuren)
}

/// Der Vorwärtslauf **einer** Gemischebene über die ganze Folge.
///
/// # ⚑ Aufbau, und warum er dem der dichten Ebene folgen muss
///
/// Normierung, Aufmerksamkeit, Residualaddition, zweite Normierung,
/// Block, zweite Residualaddition. Nur der Block ist ein anderer. Wer
/// hier abwiche, bekäme zwei Ebenenarten, die sich nicht nur im
/// Feedforward unterscheiden, und ein Modell mit beiden liefe
/// auseinander.
///
/// ⚑ **Die Experten werden hier materialisiert, nicht vorher.** Erst
/// der Router sagt, wer gebraucht wird; wer alle 128 vorhielte, hielte
/// 2,4 GB je Ebene.
#[allow(clippy::too_many_arguments)]
fn gemisch_vorwaerts(
    m: &IntegerModel,
    ebene: &crate::model::TransformerLayer,
    moe: &crate::model::MoeLayer,
    stand: &mut Ebenenstand,
    e: usize,
    v: &Shardvorgaben,
    hidden: &[Vec<i16>],
    tab: Ebenentabellen<'_>,
    form: Formregel,
    nur: Option<&std::collections::BTreeSet<u16>>,
) -> Result<Gemischebenenspur, Shardfehler> {
    use integer_llm_kernels::fixed_point::rescale_i64;
    use integer_llm_kernels::trainingsschritt::vorwaerts_der_aufmerksamkeit;

    let Ebenenstand::Gemisch { mischer, router, geteilt, experten } = stand else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    let sc = &ebene.scales;
    let cfg = &m.config;
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let vg = vorgaben_der_ebene(m, sc, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, Gewichtsform::Int8);
    let (a_vorgaben, m_vorgaben) = vg.bloecke();
    // Der geteilte Experte, aus seinen Mastern, einmal fuer die ganze Folge.
    let geteilt_gew = geteilter_experte_gewichte(moe, geteilt.as_deref(), hs);
    let acc_attn = vg.acc_attn();
    let acc_mlp = vg.acc_mlp();
    let aus_frac = vg.aus_frac;
    let mut spur = Gemischebenenspur::default();

    // 1. Erste Normierung je Position.
    for h in hidden.iter() {
        let mut ns = integer_llm_kernels::rmsnorm::Rmsnormspur::Leer;
        let n = integer_llm_kernels::rmsnorm::rmsnorm_i16_mit_spur(
            h,
            &sc.residual_in_frac,
            &ebene.input_layernorm_gamma.data,
            &ebene.input_layernorm_gamma.shifts,
            tab.rsqrt,
            cfg.rsqrt_input_shift,
            cfg.rsqrt_output_frac,
            m.inv_n_q20,
            a_vorgaben.act_frac,
            Some(&mut ns),
        );
        spur.norm_ein.push(n);
        spur.norm_ein_spur.push(ns);
    }

    // 2. Der Mischer, aus den Mastern: Achtsamkeit oder Zustandsschicht.
    let mischer_aus: Vec<Vec<i16>> = match mischer {
        Mischerstand::Achtsamkeit(aufmerksamkeit) => {
            let a_breiten = [hs, hs, hs, m.num_heads * m.head_dim];
            let a_umgerechnet: Vec<(Vec<i8>, Vec<u8>)> = (0..4)
                .map(|n| {
                    gewicht_wie_quelle(achtsamkeitstensor(ebene, n), &aufmerksamkeit[n], a_breiten[n], form.fuer(achtsamkeitstensor(ebene, n)))
                })
                .collect();
            let a_gew = integer_llm_kernels::trainingsschritt::Aufmerksamkeitsgewichte {
                q: &a_umgerechnet[0].0,
                q_skalen: &a_umgerechnet[0].1,
                k: &a_umgerechnet[1].0,
                k_skalen: &a_umgerechnet[1].1,
                v: &a_umgerechnet[2].0,
                v_skalen: &a_umgerechnet[2].1,
                o: &a_umgerechnet[3].0,
                o_skalen: &a_umgerechnet[3].1,
                drehung: crate::trainingsschleife::achtsamkeitsdrehungen(ebene),
            };
            spur.aufmerksamkeit = vorwaerts_der_aufmerksamkeit(
                a_gew,
                &spur.norm_ein,
                vorspannungen_der_ebene(ebene),
                tab.cos,
                tab.sin,
                tab.exp,
                Some(&acc_attn),
                crate::trainingsschleife::qk_vorgaben_der_ebene(m, e),
                crate::trainingsschleife::tor_vorgaben(m),
                a_vorgaben);
            spur.aufmerksamkeit.y.clone()
        }
        Mischerstand::Zustand(z) => {
            // ⚑ **Derselbe Rumpf wie in der Inferenz**, mit den Gewichten aus
            //   den Mastern und ab leerem Zustand (T5).
            let crate::model::Mischer::Zustand(zs) = &ebene.mischer else {
                return Err(Shardfehler::ArtPasstNicht { ebene: e });
            };
            let zs_master = zustandsschicht_aus_mastern(zs, z, form, &[]);
            let zeilen: Vec<&[i16]> = spur.norm_ein.iter().map(Vec::as_slice).collect();
            let (y, zspur) = m.zustandsschicht_mit_spur(ebene, &zs_master, &zeilen, &acc_attn);
            spur.zustand = Some(Box::new(zspur));
            y
        }
    };

    // 3. Residual, zweite Normierung, Gemisch, zweite Residualaddition.
    let exp_shift = moe.router_frac.saturating_sub(cfg.exp_input_frac);
    // ⚑ **Der Router bleibt int8, auch in einem ternaeren Lauf** (L13): Eine
    //   ternaere Expertenwahl kippt (gemessen mit `routerumwandlung`), und die
    //   Literatur haelt ihn hochaufgeloest (MoTE). Ebenso der geteilte
    //   Experte mit seinem Tor, der hochaufgeloeste Pfad neben den ternaeren
    //   Experten.
    let (rw, rs) = gewicht_aus_master(router, hs, MASTER_FRAC);
    // Die Master stehen ueber den ganzen Vorwaertsweg still.
    let mut halde = Expertenhalde::new();
    for (nr, h) in hidden.iter().enumerate() {
        let o_aus = &mischer_aus[nr];
        let mut residual = vec![0i16; hs];
        for i in 0..hs {
            let r = rescale_i64(i64::from(h[i]), sc.residual_in_frac[i], acc_attn[i]);
            let summe = r + i64::from(o_aus[i]);
            residual[i] = klemme_i16(rescale_i64(summe, acc_attn[i], sc.residual_mid_frac[i]));
        }
        let mut ns = integer_llm_kernels::rmsnorm::Rmsnormspur::Leer;
        let norm = integer_llm_kernels::rmsnorm::rmsnorm_i16_mit_spur(
            &residual,
            &sc.residual_mid_frac,
            &ebene.post_attention_layernorm_gamma.data,
            &ebene.post_attention_layernorm_gamma.shifts,
            tab.rsqrt,
            cfg.rsqrt_input_shift,
            cfg.rsqrt_output_frac,
            m.inv_n_q20,
            m_vorgaben.act_frac,
            Some(&mut ns),
        );
        spur.residual.push(residual);
        spur.norm_mitte.push(norm);
        spur.norm_mitte_spur.push(ns);
    }
    // ⚑ **Der Gemischblock fuer alle Positionen je Experte gebuendelt**, wenn
    //   das Training die Karte eingeschaltet hat (2026-12-24, wie im Weg mit
    //   vier Stroemen; dieselben Zahlen wie je Position, Probe `v2_gleich_v1b`).
    let bloecke: Vec<(Vec<i16>, Gemischteil)> = if KARTE_RUECKWAERTS.load(std::sync::atomic::Ordering::Relaxed) {
        gemischbloecke_vorwaerts_stapel(
            m, moe, &spur.norm_mitte, (&rw, &rs), experten, &mut halde, geteilt_gew.as_ref(), m_vorgaben, &acc_mlp, tab, exp_shift, form, nur,
        )
    } else {
        spur.norm_mitte
            .iter()
            .map(|norm| gemischblock_vorwaerts(m, moe, norm, (&rw, &rs), experten, &mut halde, geteilt_gew.as_ref(), m_vorgaben, &acc_mlp, tab, exp_shift, form, nur))
            .collect()
    };
    for (residual, (block, gemischteil)) in spur.residual.iter().zip(bloecke) {
        let mut y = vec![0i16; hs];
        for i in 0..hs {
            let r = rescale_i64(i64::from(residual[i]), sc.residual_mid_frac[i], acc_mlp[i]);
            let summe = r + i64::from(block[i]);
            // ⚑ **Dieselbe Regel wie bei der dichten Ebene** (Fund
            // 188): der Ausgang liegt auf der Eingangsskala der
            // nächsten Ebene.
            y[i] = klemme_i16(rescale_i64(summe, acc_mlp[i], aus_frac[i]));
        }
        spur.gemisch.push(gemischteil);
        spur.y.push(y);
    }
    Ok(spur)
}

/// Ein quantisiertes Gewicht mit seinen Zeilenskalen.
/// **Der Gemischblock einer Position, vorwaerts**: vom Eingang des Gemischs
/// (`x`, auf `m_vorgaben.act_frac`) ueber Router, gewaehlte Experten (aus
/// ihren Mastern, in der Form des Trainings), Mischung und geteilten Experten
/// mit Tor zur Summe auf `acc_mlp`, dazu die Spur fuer den Rueckweg.
///
/// ⚑ **Herausgeloest aus `gemisch_vorwaerts` (2026-12-18)**, damit die Bauart
/// mit vier Stroemen denselben Block rechnet: Dort steht vor dem Gemisch ein
/// Torblock statt einer Norm, dahinter ein Einspeisen statt der
/// Residualaddition; der Block selbst ist derselbe. Eine Wahrheit statt zwei.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gemischblock_vorwaerts(
    m: &IntegerModel,
    moe: &crate::model::MoeLayer,
    x: &[i16],
    router_gewicht: (&[i8], &[u8]),
    experten: &mut std::collections::BTreeMap<u16, [Vec<Master>; 3]>,
    halde: &mut Expertenhalde,
    geteilt_gew: Option<&(&crate::model::GeteilterExperte, [Quantisiert; 4])>,
    m_vorgaben: integer_llm_kernels::trainingsschritt::Mlpvorgaben,
    acc_mlp: &[u8],
    tab: Ebenentabellen<'_>,
    exp_shift: u8,
    form: Formregel,
    nur: Option<&std::collections::BTreeSet<u16>>,
) -> (Vec<i16>, Gemischteil) {
    use integer_llm_kernels::mlp::{mlp_int_mit_spur, Mlpspur};
    use integer_llm_kernels::moe::{mische_experten, route_top_k};
    let cfg = &m.config;
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let norm = x;
    let (rw, rs) = router_gewicht;
    let logits: Vec<i32> = integer_llm_kernels::linear::linear_w8a16(
        norm, rw, hs, rs, m_vorgaben.act_frac, moe.router_frac,
    )
    .iter()
    .map(|l| i32::from(*l))
    .collect();
    let routing = route_top_k(
        &logits, moe.top_k, tab.exp, exp_shift, cfg.prob_frac_bits, moe.norm_topk_prob,
    );

    // ⚑ **Erst hier kommt ein Experte zu seinem Master.**
    for i in routing.experten.iter().filter(|i| nur.is_none_or(|n| n.contains(i))) {
        experten.entry(*i).or_insert_with(|| {
            let ex = &moe.experts[*i as usize];
            [
                master_aus_gewicht(&ex.gate_proj),
                master_aus_gewicht(&ex.up_proj),
                master_aus_gewicht(&ex.down_proj),
            ]
        });
    }

    let mut teile: Vec<Mlpspur> = Vec::with_capacity(routing.experten.len());
    let mut ausgaben: Vec<Vec<i16>> = Vec::with_capacity(routing.experten.len());
    for i in &routing.experten {
        let (gw, gs, uw, us, dw, ds) = experte_aus_halde(halde, *i, experten.get(i), moe, hs, is, form);
        let mut sp = Mlpspur::default();
        let aus = mlp_int_mit_spur(
            norm, gw, uw, dw, hs, is, gs, us, ds, tab.silu,
            m_vorgaben.act_frac, m_vorgaben.gate_frac, m_vorgaben.up_frac,
            m_vorgaben.down_in_frac, m_vorgaben.silu_in_frac, m_vorgaben.silu_lut_offset,
            m_vorgaben.silu_out_frac, acc_mlp, Some(&mut sp),
        );
        ausgaben.push(aus);
        teile.push(sp);
    }
    let block = mische_experten(&ausgaben, &routing.gewichte, cfg.prob_frac_bits);
    // ⚑ **Der geteilte Experte, Wert fuer Wert wie die Inferenz**
    //   (`geteilten_experten_addieren`): sein MLP auf demselben normierten
    //   Strom, sein Tor als eine Zeile, `gemischt + rshift(geteilt · s)`.
    let (block, geteilt_teil) = match geteilt_gew {
        Some((ge, w)) => {
            let mut sp = Mlpspur::default();
            let aus = mlp_int_mit_spur(
                norm, &w[0].0, &w[1].0, &w[2].0, hs, ge.zwischen, &w[0].1, &w[1].1, &w[2].1, tab.silu,
                m_vorgaben.act_frac, ge.gate_frac, ge.up_frac, ge.down_in_frac,
                m_vorgaben.silu_in_frac, m_vorgaben.silu_lut_offset, m_vorgaben.silu_out_frac,
                acc_mlp, Some(&mut sp),
            );
            let tor_roh = integer_llm_kernels::linear::linear_w8a16(
                norm, &w[3].0, hs, &w[3].1, m_vorgaben.act_frac, ge.tor_frac,
            )[0];
            let s = integer_llm_kernels::integer_math::torfaktor(
                tor_roh, ge.tor_frac, &m.sigmoid_lut, m.sigmoid_versatz, m.sigmoid_ein_frac, m.sigmoid_aus_frac,
            );
            let summe: Vec<i16> = block
                .iter()
                .zip(&aus)
                .map(|(&g, &x)| {
                    let beitrag = integer_llm_kernels::fixed_point::rshift_round_i64(i64::from(x) * s, m.sigmoid_aus_frac);
                    integer_llm_kernels::fixed_point::clamp_i16_from_i64(i64::from(g) + beitrag)
                })
                .collect();
            (summe, Some(Geteiltteil { spur: sp, ausgabe: aus, faktor: s }))
        }
        None => (block, None),
    };
    (
        block,
        Gemischteil { experten: routing.experten, gewichte: routing.gewichte, ausgaben, teile, logits, geteilt: geteilt_teil },
    )
}

/// Teilzeiten des Gemischs vorwaerts in Mikrosekunden (nur Anzeige):
/// Router, Halde, Experten, geteilter Experte.
static GEMISCH_TEILZEIT: [std::sync::atomic::AtomicU64; 4] = [
    std::sync::atomic::AtomicU64::new(0),
    std::sync::atomic::AtomicU64::new(0),
    std::sync::atomic::AtomicU64::new(0),
    std::sync::atomic::AtomicU64::new(0),
];

/// Teilzeiten des Mischers rueckwaerts in Mikrosekunden (nur Anzeige):
/// Einspeisen, Mischer, Torblock.
static RUECK_TEILZEIT: [std::sync::atomic::AtomicU64; 3] =
    [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

/// **Der Gemischblock fuer viele Positionen vorwaerts**, je Experte
/// gebuendelt (2026-12-18): dieselben Zahlen wie [`gemischblock_vorwaerts`]
/// je Position (Probe `v2_gleich_v1b`: V2 rechnet so, V1b je Position). Der
/// Router je Position auf der CPU; je Experte alle Positionen, die ihn
/// waehlen, durch `gate`/`up` und `down` mit `linear_w8a16_stapel_viele` (auf
/// der Karte, wenn sich die Buendelung lohnt, sonst die CPU mit denselben
/// Zahlen); SiLU-Produkt, Mischen und das Tor des geteilten Experten je
/// Position wie bisher.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gemischbloecke_vorwaerts_stapel(
    m: &IntegerModel,
    moe: &crate::model::MoeLayer,
    xs: &[Vec<i16>],
    router_gewicht: (&[i8], &[u8]),
    experten: &mut std::collections::BTreeMap<u16, [Vec<Master>; 3]>,
    halde: &mut Expertenhalde,
    geteilt_gew: Option<&(&crate::model::GeteilterExperte, [Quantisiert; 4])>,
    m_vorgaben: integer_llm_kernels::trainingsschritt::Mlpvorgaben,
    acc_mlp: &[u8],
    tab: Ebenentabellen<'_>,
    exp_shift: u8,
    form: Formregel,
    nur: Option<&std::collections::BTreeSet<u16>>,
) -> Vec<(Vec<i16>, Gemischteil)> {
    use integer_llm_kernels::linear::{linear_w8a16_stapel_viele, Ausgangsskala, Gewichtsmatrix, Stapelauftrag};
    use integer_llm_kernels::mlp::{silu_produkt, Mlpspur};
    use integer_llm_kernels::moe::{mische_experten, route_top_k};
    let cfg = &m.config;
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let (rw, rs) = router_gewicht;
    let n = xs.len();
    let mv = m_vorgaben;
    let mut uhr_g = std::time::Instant::now();
    let gz = |i: usize, u: &mut std::time::Instant| {
        GEMISCH_TEILZEIT[i].fetch_add(u.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
        *u = std::time::Instant::now();
    };
    // Der Router je Position.
    let mut routen: Vec<(Vec<i32>, integer_llm_kernels::moe::Routing)> = xs
        .iter()
        .map(|x| {
            let logits: Vec<i32> = integer_llm_kernels::linear::linear_w8a16(x, rw, hs, rs, mv.act_frac, moe.router_frac).iter().map(|l| i32::from(*l)).collect();
            let routing = route_top_k(&logits, moe.top_k, tab.exp, exp_shift, cfg.prob_frac_bits, moe.norm_topk_prob);
            (logits, routing)
        })
        .collect();
    let mut je_experte: std::collections::BTreeMap<u16, Vec<(usize, usize)>> = std::collections::BTreeMap::new();
    for (p, (_, r)) in routen.iter().enumerate() {
        for (k, e) in r.experten.iter().enumerate() {
            je_experte.entry(*e).or_default().push((p, k));
            if nur.is_some_and(|n| !n.contains(e)) {
                continue;
            }
            experten.entry(*e).or_insert_with(|| {
                let ex = &moe.experts[*e as usize];
                [master_aus_gewicht(&ex.gate_proj), master_aus_gewicht(&ex.up_proj), master_aus_gewicht(&ex.down_proj)]
            });
        }
    }
    // Ein MLP fuer viele Eingaben: gate/up gebuendelt, SiLU je Eingabe, down
    // gebuendelt. Gibt je Eingabe (Ausgabe, Spur).
    let mlp_stapel = |ein: &[&[i16]], g: (&[i8], &[u8]), u: (&[i8], &[u8]), d: (&[i8], &[u8]), zwischen: usize, gate_frac: u8, up_frac: u8, down_in_frac: u8| {
        let gu = linear_w8a16_stapel_viele(&[
            Stapelauftrag { xs: ein, w: Gewichtsmatrix::Int8(g.0), in_features: hs, w_shifts: g.1, act_frac_bits: mv.act_frac, aus: Ausgangsskala::Eine(gate_frac) },
            Stapelauftrag { xs: ein, w: Gewichtsmatrix::Int8(u.0), in_features: hs, w_shifts: u.1, act_frac_bits: mv.act_frac, aus: Ausgangsskala::Eine(up_frac) },
        ]);
        let hs_: Vec<Vec<i16>> = gu[0]
            .iter()
            .zip(&gu[1])
            .map(|(ga, up)| silu_produkt(ga, up, tab.silu, gate_frac, up_frac, down_in_frac, mv.silu_in_frac, mv.silu_lut_offset, mv.silu_out_frac))
            .collect();
        let h_refs: Vec<&[i16]> = hs_.iter().map(Vec::as_slice).collect();
        let aus = linear_w8a16_stapel_viele(&[Stapelauftrag {
            xs: &h_refs,
            w: Gewichtsmatrix::Int8(d.0),
            in_features: zwischen,
            w_shifts: d.1,
            act_frac_bits: down_in_frac,
            aus: Ausgangsskala::JeZeile(acc_mlp),
        }])
        .pop()
        .expect("ein Auftrag");
        let mut gu = gu.into_iter();
        let (gate, up) = (gu.next().expect("gate"), gu.next().expect("up"));
        aus.into_iter()
            .zip(gate)
            .zip(up)
            .zip(hs_)
            .map(|(((a, gate), up), h)| (a, Mlpspur { gate, up, h }))
            .collect::<Vec<_>>()
    };
    gz(0, &mut uhr_g);
    // Je Position und gewaehltem Experten: Ausgabe und Spur, sobald gerechnet.
    type Expertenergebnis = Option<(Vec<i16>, Mlpspur)>;
    let nummern: Vec<u16> = je_experte.keys().copied().collect();
    halde_fuellen(halde, &nummern, experten, moe, hs, is, form);
    gz(1, &mut uhr_g);
    let mut ausgaben: Vec<Vec<Expertenergebnis>> = routen.iter().map(|(_, r)| (0..r.experten.len()).map(|_| None).collect()).collect();
    for (e, liste) in &je_experte {
        let (gw, gs, uw, us, dw, ds) = experte_aus_halde(halde, *e, experten.get(e), moe, hs, is, form);
        let ein: Vec<&[i16]> = liste.iter().map(|&(p, _)| xs[p].as_slice()).collect();
        let erg = mlp_stapel(&ein, (gw, gs), (uw, us), (dw, ds), is, mv.gate_frac, mv.up_frac, mv.down_in_frac);
        for (&(p, k), a) in liste.iter().zip(erg) {
            ausgaben[p][k] = Some(a);
        }
    }
    gz(2, &mut uhr_g);
    // Der geteilte Experte fuer alle Positionen auf einmal.
    let geteilt_alle: Option<Vec<(Vec<i16>, Mlpspur)>> = geteilt_gew.map(|(ge, w)| {
        let ein: Vec<&[i16]> = xs.iter().map(Vec::as_slice).collect();
        mlp_stapel(&ein, (&w[0].0, &w[0].1), (&w[1].0, &w[1].1), (&w[2].0, &w[2].1), ge.zwischen, ge.gate_frac, ge.up_frac, ge.down_in_frac)
    });
    let mut geteilt_iter = geteilt_alle.map(|v| v.into_iter());
    gz(3, &mut uhr_g);
    let mut aus = Vec::with_capacity(n);
    for (p, (logits, routing)) in routen.drain(..).enumerate() {
        let (ausg, teile): (Vec<Vec<i16>>, Vec<Mlpspur>) = ausgaben[p].iter_mut().map(|a| a.take().expect("jeder Experte gerechnet")).unzip();
        let block = mische_experten(&ausg, &routing.gewichte, cfg.prob_frac_bits);
        let (block, geteilt_teil) = match (geteilt_gew, geteilt_iter.as_mut()) {
            (Some((ge, w)), Some(it)) => {
                let (g_aus, sp) = it.next().expect("eine Ausgabe je Position");
                let tor_roh = integer_llm_kernels::linear::linear_w8a16(&xs[p], &w[3].0, hs, &w[3].1, mv.act_frac, ge.tor_frac)[0];
                let s = integer_llm_kernels::integer_math::torfaktor(
                    tor_roh, ge.tor_frac, &m.sigmoid_lut, m.sigmoid_versatz, m.sigmoid_ein_frac, m.sigmoid_aus_frac,
                );
                let summe: Vec<i16> = block
                    .iter()
                    .zip(&g_aus)
                    .map(|(&g, &x)| {
                        let beitrag = integer_llm_kernels::fixed_point::rshift_round_i64(i64::from(x) * s, m.sigmoid_aus_frac);
                        integer_llm_kernels::fixed_point::clamp_i16_from_i64(i64::from(g) + beitrag)
                    })
                    .collect();
                (summe, Some(Geteiltteil { spur: sp, ausgabe: g_aus, faktor: s }))
            }
            _ => (block, None),
        };
        aus.push((
            block,
            Gemischteil { experten: routing.experten, gewichte: routing.gewichte, ausgaben: ausg, teile, logits, geteilt: geteilt_teil },
        ));
    }
    aus
}

/// **Der Gemischblock einer Position, rueckwaerts**: aus dem Gradienten der
/// Blocksumme (`g_block`, auf dem Bus `m_vorgaben.aus_frac`) und der Spur
/// ([`gemischblock_vorwaerts`]) der Gradient nach dem Eingang des Gemischs (auf
/// `m_vorgaben.act_frac`); Router-, Experten- und Gradienten des geteilten
/// Experten werden in die Sammler addiert.
///
/// ⚑ **Herausgeloest aus `gemisch_rueckwaerts` (2026-12-18)**, aus demselben
/// Grund wie [`gemischblock_vorwaerts`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn gemischblock_rueckwaerts(
    m: &IntegerModel,
    moe: &crate::model::MoeLayer,
    experten: &std::collections::BTreeMap<u16, [Vec<Master>; 3]>,
    halde: &mut Expertenhalde,
    form: Formregel,
    g_block: &[i32],
    x: &[i16],
    teil: &Gemischteil,
    router_gewicht: (&[i8], &[u8]),
    geteilt_gew: Option<&(&crate::model::GeteilterExperte, [Quantisiert; 4])>,
    acc_mlp: &[u8],
    m_vorgaben: integer_llm_kernels::trainingsschritt::Mlpvorgaben,
    gv: integer_llm_kernels::trainingsschritt::Gemischvorgaben,
    tab: Ebenentabellen<'_>,
    g_router: &mut [i64],
    g_experten: &mut std::collections::BTreeMap<u16, [Vec<i64>; 3]>,
    g_geteilt: &mut Option<[Vec<i64>; 4]>,
    nur: Option<&std::collections::BTreeSet<u16>>,
) -> Vec<i32> {
    use integer_llm_kernels::trainingsschritt::{begrenze, gradienten_des_gemisches, Expertengewichte};
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let m_bus = m_vorgaben.aus_frac;
    let (rw, rs) = router_gewicht;
    for i in &teil.experten {
        let _ = experte_aus_halde(halde, *i, experten.get(i), moe, hs, is, form);
    }
    let ew: Vec<Expertengewichte<'_>> = teil
        .experten
        .iter()
        .map(|i| &*halde[i])
        .map(|(g, gs, u, us, d, ds)| Expertengewichte {
            gate: g,
            gate_skalen: gs,
            up: u,
            up_skalen: us,
            down: d,
            down_skalen: ds,
        })
        .collect();

    // Zweite Residualaddition: beide Zweige bekommen `g_y`, der
    // Block auf seinem Bus.
    let gr = gradienten_des_gemisches(
        g_block,
        x,
        &teil.experten,
        &teil.gewichte,
        &teil.ausgaben,
        &teil.teile,
        &ew,
        rw,
        rs,
        tab.silu,
        tab.silu_grad,
        m_vorgaben,
        gv,
    );
    for (z, p) in g_router.iter_mut().zip(gr.router.iter()) {
        *z = z.saturating_add(i64::from(*p));
    }
    // ⚑ **Der geteilte Experte rueckwaerts.** `block = gemischt +
    //   geteilt · s`: Der Gemischanteil bekommt `g` unveraendert (oben),
    //   das MLP `g · s`, das Tor `Σ g · geteilt · s · (1 − s)` als eine
    //   Zahl, die durch seine eine Zeile laeuft. Die Eingangsgradienten
    //   addieren sich, alle auf `act_frac`.
    let mut eingang_mlp: Vec<i64> = gr.eingang.iter().map(|x| i64::from(*x)).collect();
    if let (Some((ge, w)), Some(gt), Some(gsum)) = (geteilt_gew, &teil.geteilt, g_geteilt.as_mut()) {
        let (g_mlp, g_tor) = torzweig_rueckwaerts(g_block, &gt.ausgabe, gt.faktor, m.sigmoid_aus_frac, acc_mlp);
        let mv = integer_llm_kernels::trainingsschritt::Mlpvorgaben {
            intermediate_size: ge.zwischen,
            gate_frac: ge.gate_frac,
            up_frac: ge.up_frac,
            down_in_frac: ge.down_in_frac,
            ..m_vorgaben
        };
        let mg = integer_llm_kernels::trainingsschritt::gradienten_des_mlp_aus_gradient(
            &g_mlp, x, &gt.spur,
            &w[0].0, &w[0].1, &w[1].0, &w[1].1, &w[2].0, &w[2].1,
            tab.silu, tab.silu_grad, Default::default(), mv,
        );
        for (ziel, quelle) in gsum.iter_mut().take(3).zip([&mg.gate, &mg.up, &mg.down]) {
            for (z, p) in ziel.iter_mut().zip(quelle.iter()) {
                *z = z.saturating_add(i64::from(*p));
            }
        }
        let gx_tor = integer_llm_kernels::backward::linear_backward_summierend(
            &[g_tor], x, &w[3].0, hs, &w[3].1, m_bus, m_vorgaben.act_frac, &mut gsum[3],
        );
        for ((z, a), b) in eingang_mlp.iter_mut().zip(&mg.eingang).zip(&gx_tor) {
            *z += i64::from(*a) + i64::from(*b);
        }
    }
    let eingang_mlp: Vec<i32> = eingang_mlp.into_iter().map(begrenze).collect();
    for (i, mg) in gr.experten.iter().filter(|(i, _)| nur.is_none_or(|n| n.contains(i))) {
        let ziel = g_experten
            .entry(*i)
            .or_insert_with(|| [vec![0i64; hs * is], vec![0i64; hs * is], vec![0i64; hs * is]]);
        for (z, p) in ziel[0].iter_mut().zip(mg.gate.iter()) {
            *z = z.saturating_add(i64::from(*p));
        }
        for (z, p) in ziel[1].iter_mut().zip(mg.up.iter()) {
            *z = z.saturating_add(i64::from(*p));
        }
        for (z, p) in ziel[2].iter_mut().zip(mg.down.iter()) {
            *z = z.saturating_add(i64::from(*p));
        }
    }
    eingang_mlp
}

/// **Die Zustaende vor dem Gemisch der letzten Ebene**, je Folge und Position
/// (bis zur vorletzten Position, deren Nachfolger das Ziel ist), mit der
/// Inferenz gerechnet. Fuer [`vierstrom_letztes_gemisch_lernen`].
/// **Ein grosses genulltes Feld fuer Gradientensummen**, fuer grosse Seiten
/// angemeldet (2026-12-18). Ein Schritt belegt rund 20 GB solcher Summen frisch;
/// beim ersten Schreiben (die Karte laedt sie herunter) kostete jede 4-KB-Seite
/// einen Seitenfehler. Mit `MADV_HUGEPAGE` (die Maschine stellt grosse Seiten
/// auf Anfrage bereit) sind es 512mal weniger. Aendert keine Zahl: Das Feld ist
/// genullt wie `vec![0; n]`.
fn nullfeld_gross(n: usize) -> Vec<i64> {
    let v = vec![0i64; n];
    #[cfg(target_os = "linux")]
    {
        let bytes = n * std::mem::size_of::<i64>();
        if bytes >= (4 << 20) {
            let anfang = v.as_ptr() as usize;
            let seite = 4096usize;
            let von = anfang.div_ceil(seite) * seite;
            let bis = (anfang + bytes) / seite * seite;
            if bis > von {
                // SAFETY: Der Bereich liegt ganz im eigenen, belegten Feld; ein
                // Hinweis an den Kern, kein Zugriff. Ein Fehler laesst alles beim
                // Alten.
                unsafe {
                    libc::madvise(von as *mut libc::c_void, bis - von, libc::MADV_HUGEPAGE);
                }
            }
        }
    }
    v
}

/// Ein Stueck fuer [`mlp_rueckwaerts_stapel`]: Gradient nach der Ausgabe,
/// Eingang und Spur des MLP an einer Position.
type Mlpstueck<'a> = (&'a [i32], &'a [i16], &'a integer_llm_kernels::mlp::Mlpspur);

/// **Der Rueckweg eines MLP fuer einen Stapel Positionen, die Matrizen auf der
/// Karte** (2026-12-18): dieselben Zahlen wie
/// `trainingsschritt::gradienten_des_mlp_aus_gradient` je Position (ohne
/// Drehung): `down` rueckwaerts (Karte), die SiLU-Ableitung elementweise
/// (CPU), `gate` und `up` rueckwaerts (Karte), `dx = begrenze(gx_gate +
/// gx_up)`. Die Gewichtsgradienten kommen je Produkt begrenzt in
/// `summen[0..3]` (gate, up, down), wie die Aufrufer die je Position
/// begrenzten Gradienten addieren.
#[allow(clippy::too_many_arguments)]
fn mlp_rueckwaerts_stapel(
    karte: usize,
    stuecke: &[Mlpstueck<'_>],
    gew: [(&[i8], &[u8]); 3],
    v: integer_llm_kernels::trainingsschritt::Mlpvorgaben,
    silu_lut: &[i16],
    grad_lut: &[i16],
    summen: &mut [Vec<i64>],
    summen_neu: bool,
) -> Result<Vec<Vec<i32>>, String> {
    use integer_llm_kernels::backward::{silu_backward, silu_grad_frac};
    use integer_llm_kernels::fixed_point::{rescale, rescale_i64};
    use integer_llm_kernels::integer_math::silu_nachschlagen;
    use integer_llm_kernels::ressourcen::beschleunigt::rueckweg::matrix_rueckwaerts;
    use integer_llm_kernels::trainingsschritt::begrenze;
    let (hs, is) = (v.hidden_size, v.intermediate_size);
    let n = stuecke.len();
    let mut g = Vec::with_capacity(n * hs);
    let mut h = Vec::with_capacity(n * is);
    for (gg, _, sp) in stuecke {
        g.extend_from_slice(gg);
        h.extend_from_slice(&sp.h);
    }
    let g_h = matrix_rueckwaerts(karte, gew[2].0, gew[2].1, hs, is, &g, &h, v.aus_frac, v.down_in_frac, true, summen_neu, &mut summen[2])?;
    let mut g_gate_alle = Vec::with_capacity(n * is);
    let mut g_up_alle = Vec::with_capacity(n * is);
    let mut x_alle = Vec::with_capacity(n * hs);
    for (k, (_, x, sp)) in stuecke.iter().enumerate() {
        let mut g_aktiv = Vec::with_capacity(is);
        for ((gh, gate_i), up_i) in g_h[k * is..(k + 1) * is].iter().zip(&sp.gate).zip(&sp.up) {
            let dom = rescale(i32::from(*gate_i), v.gate_frac, v.silu_in_frac);
            let aktiv = silu_nachschlagen(dom, silu_lut, v.silu_lut_offset, v.silu_in_frac, v.silu_out_frac);
            let gh = i64::from(*gh);
            g_aktiv.push(begrenze(rescale_i64(gh * i64::from(*up_i), v.down_in_frac + v.up_frac, v.down_in_frac)));
            g_up_alle.push(begrenze(rescale_i64(gh * aktiv, v.down_in_frac + v.silu_out_frac, v.down_in_frac)));
        }
        g_gate_alle.extend(silu_backward(
            &g_aktiv,
            &sp.gate,
            grad_lut,
            v.gate_frac,
            v.silu_in_frac,
            v.silu_lut_offset,
            silu_grad_frac(v.silu_in_frac, v.silu_out_frac),
            v.down_in_frac,
            v.down_in_frac,
        ));
        x_alle.extend_from_slice(x);
    }
    let gx_gate = matrix_rueckwaerts(karte, gew[0].0, gew[0].1, is, hs, &g_gate_alle, &x_alle, v.down_in_frac, v.act_frac, true, summen_neu, &mut summen[0])?;
    let gx_up = matrix_rueckwaerts(karte, gew[1].0, gew[1].1, is, hs, &g_up_alle, &x_alle, v.down_in_frac, v.act_frac, true, summen_neu, &mut summen[1])?;
    Ok((0..n)
        .map(|k| (0..hs).map(|j| begrenze(i64::from(gx_gate[k * hs + j]) + i64::from(gx_up[k * hs + j]))).collect())
        .collect())
}

/// **Der Rueckweg des Gemischblocks fuer alle Positionen einer Folge**, die
/// Matrizen der Experten und des geteilten Experten je Experte gebuendelt
/// auf der Karte (2026-12-18). Dieselben Zahlen wie
/// [`gemischblock_rueckwaerts`] je Position (Probe: gleicher Abdruck in
/// `vierstrom_training --karte-rueckwaerts`): `moe_backward` je Position,
/// je Experte alle Positionen, die ihn waehlen, durch
/// [`mlp_rueckwaerts_stapel`], dann je Position die Summe der Experten in
/// Auswahlreihenfolge (saettigend in int32) und der Router auf der CPU.
/// `Ok(None)`, wenn die Karte nicht rechnet (geprueft vor jeder Summe); der
/// Aufrufer rechnet dann je Position auf der CPU. `Err` heisst: Die Karte fiel
/// mitten im Rueckweg aus, die Summen sind halb; der Lauf bricht ab.
/// Ein Experte fuer [`mlp_rueckwaerts_stapel_viele`]: seine Stuecke, seine
/// Gewichte (Gate, Up, Down), seine Summen und ob sie neu sind.
type Expertenaufgabe<'a> = (Vec<Mlpstueck<'a>>, [(&'a [i8], &'a [u8]); 3], [Vec<i64>; 3], bool, Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>);

/// **Wie [`mlp_rueckwaerts_stapel`] fuer viele Experten auf einer Karte**,
/// gebuendelt (2026-12-24): Down aller Experten in einem Gang
/// (`rueckweg::matrizen_rueckwaerts`), die Produktregel je Experte auf der CPU,
/// dann Gate und Up aller Experten in einem zweiten Gang. Dieselben Zahlen je
/// Experte; vorher je Experte drei Gaenge mit Sperre, Starts und Warten (am 35B
/// mit vier Stroemen rund 590 je Ebene). Gibt je Experte `dL/dx` je Stueck.
fn mlp_rueckwaerts_stapel_viele(
    karte: usize,
    aufgaben: &mut [Expertenaufgabe<'_>],
    v: integer_llm_kernels::trainingsschritt::Mlpvorgaben,
    silu_lut: &[i16],
    grad_lut: &[i16],
) -> Result<Vec<Vec<Vec<i32>>>, String> {
    use integer_llm_kernels::backward::{silu_backward, silu_grad_frac};
    use integer_llm_kernels::fixed_point::{rescale, rescale_i64};
    use integer_llm_kernels::integer_math::silu_nachschlagen;
    use integer_llm_kernels::ressourcen::beschleunigt::rueckweg::{matrizen_rueckwaerts, Rueckauftrag};
    use integer_llm_kernels::trainingsschritt::begrenze;
    let (hs, is) = (v.hidden_size, v.intermediate_size);
    // 1. Down fuer alle Experten.
    let eingaben: Vec<(Vec<i32>, Vec<i16>)> = aufgaben
        .iter()
        .map(|(stuecke, _, _, _, _)| {
            let mut g = Vec::with_capacity(stuecke.len() * hs);
            let mut h = Vec::with_capacity(stuecke.len() * is);
            for (gg, _, sp) in stuecke {
                g.extend_from_slice(gg);
                h.extend_from_slice(&sp.h);
            }
            (g, h)
        })
        .collect();
    let g_hs = {
        let mut auftraege: Vec<Rueckauftrag<'_>> = aufgaben
            .iter_mut()
            .zip(&eingaben)
            .map(|((_, gew, summen, neu, bleibend), (g, h))| Rueckauftrag {
                bleibend: bleibend.clone(),
                w: gew[2].0,
                shifts: gew[2].1,
                zeilen: hs,
                spalten: is,
                g,
                x: h,
                g_frac: v.aus_frac,
                gx_frac: v.down_in_frac,
                begrenzt: true,
                ueberschreiben: *neu,
                summe: &mut summen[2],
            })
            .collect();
        matrizen_rueckwaerts(karte, &mut auftraege)?
    };
    drop(eingaben);
    // 2. Die Produktregel und Silu je Experte und Stueck.
    let signale: Vec<(Vec<i32>, Vec<i32>, Vec<i16>)> = aufgaben
        .iter()
        .zip(&g_hs)
        .map(|((stuecke, _, _, _, _), g_h)| {
            let n = stuecke.len();
            let mut g_gate_alle = Vec::with_capacity(n * is);
            let mut g_up_alle = Vec::with_capacity(n * is);
            let mut x_alle = Vec::with_capacity(n * hs);
            for (k, (_, x, sp)) in stuecke.iter().enumerate() {
                let mut g_aktiv = Vec::with_capacity(is);
                for ((gh, gate_i), up_i) in g_h[k * is..(k + 1) * is].iter().zip(&sp.gate).zip(&sp.up) {
                    let dom = rescale(i32::from(*gate_i), v.gate_frac, v.silu_in_frac);
                    let aktiv = silu_nachschlagen(dom, silu_lut, v.silu_lut_offset, v.silu_in_frac, v.silu_out_frac);
                    let gh = i64::from(*gh);
                    g_aktiv.push(begrenze(rescale_i64(gh * i64::from(*up_i), v.down_in_frac + v.up_frac, v.down_in_frac)));
                    g_up_alle.push(begrenze(rescale_i64(gh * aktiv, v.down_in_frac + v.silu_out_frac, v.down_in_frac)));
                }
                g_gate_alle.extend(silu_backward(
                    &g_aktiv,
                    &sp.gate,
                    grad_lut,
                    v.gate_frac,
                    v.silu_in_frac,
                    v.silu_lut_offset,
                    silu_grad_frac(v.silu_in_frac, v.silu_out_frac),
                    v.down_in_frac,
                    v.down_in_frac,
                ));
                x_alle.extend_from_slice(x);
            }
            (g_gate_alle, g_up_alle, x_alle)
        })
        .collect();
    drop(g_hs);
    // 3. Gate und Up fuer alle Experten, je Experte zwei Auftraege.
    let gx = {
        let mut auftraege: Vec<Rueckauftrag<'_>> = Vec::with_capacity(2 * aufgaben.len());
        for ((_, gew, summen, neu, bleibend), (g_gate, g_up, x)) in aufgaben.iter_mut().zip(&signale) {
            let [s_gate, s_up, _] = summen;
            auftraege.push(Rueckauftrag {
                bleibend: bleibend.clone(),
                w: gew[0].0,
                shifts: gew[0].1,
                zeilen: is,
                spalten: hs,
                g: g_gate,
                x,
                g_frac: v.down_in_frac,
                gx_frac: v.act_frac,
                begrenzt: true,
                ueberschreiben: *neu,
                summe: s_gate,
            });
            auftraege.push(Rueckauftrag {
                bleibend: bleibend.clone(),
                w: gew[1].0,
                shifts: gew[1].1,
                zeilen: is,
                spalten: hs,
                g: g_up,
                x,
                g_frac: v.down_in_frac,
                gx_frac: v.act_frac,
                begrenzt: true,
                ueberschreiben: *neu,
                summe: s_up,
            });
        }
        matrizen_rueckwaerts(karte, &mut auftraege)?
    };
    Ok(aufgaben
        .iter()
        .enumerate()
        .map(|(e, (stuecke, _, _, _, _))| {
            let (gx_gate, gx_up) = (&gx[2 * e], &gx[2 * e + 1]);
            (0..stuecke.len()).map(|k| (0..hs).map(|j| begrenze(i64::from(gx_gate[k * hs + j]) + i64::from(gx_up[k * hs + j]))).collect()).collect()
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn gemischbloecke_rueckwaerts_stapel(
    m: &IntegerModel,
    moe: &crate::model::MoeLayer,
    experten: &std::collections::BTreeMap<u16, [Vec<Master>; 3]>,
    halde: &mut Expertenhalde,
    form: Formregel,
    g_bloecke: &[Vec<i32>],
    xs: &[Vec<i16>],
    teile: &[Gemischteil],
    router_gewicht: (&[i8], &[u8]),
    geteilt_gew: Option<&(&crate::model::GeteilterExperte, [Quantisiert; 4])>,
    acc_mlp: &[u8],
    m_vorgaben: integer_llm_kernels::trainingsschritt::Mlpvorgaben,
    gv: integer_llm_kernels::trainingsschritt::Gemischvorgaben,
    tab: Ebenentabellen<'_>,
    g_router: &mut [i64],
    g_experten: &mut std::collections::BTreeMap<u16, [Vec<i64>; 3]>,
    g_geteilt: &mut Option<[Vec<i64>; 4]>,
    karte: usize,
    nur: Option<&std::collections::BTreeSet<u16>>,
) -> Result<Option<Vec<Vec<i32>>>, String> {
    use integer_llm_kernels::ressourcen::beschleunigt::rueckweg::matrix_rueckwaerts;
    use integer_llm_kernels::trainingsschritt::begrenze;
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let n = g_bloecke.len();
    // Rechnet die Karte? Eine winzige Probe, bevor irgendeine Summe waechst;
    // ohne Karte `Ok(None)` (dann rechnet der Aufrufer auf der CPU).
    let mut probe = [0i64; 1];
    if matrix_rueckwaerts(karte, &[1], &[0], 1, 1, &[1], &[1], 0, 0, true, false, &mut probe).is_err() {
        return Ok(None);
    }
    let zeitspur = std::env::var_os("MYL_V2_ZEIT").is_some();
    let uhr_g = std::time::Instant::now();
    let gemische: Vec<_> = (0..n)
        .map(|p| {
            integer_llm_kernels::backward::moe_backward(
                &g_bloecke[p],
                &teile[p].experten,
                &teile[p].gewichte,
                &teile[p].ausgaben,
                gv.anzahl_experten,
                gv.gewicht_frac,
                m_vorgaben.aus_frac,
                gv.logit_zusatz_bits,
            )
        })
        .collect();
    let mut je_experte: std::collections::BTreeMap<u16, Vec<(usize, usize)>> = std::collections::BTreeMap::new();
    for (p, t) in teile.iter().enumerate() {
        for (k, e) in t.experten.iter().enumerate() {
            je_experte.entry(*e).or_default().push((p, k));
        }
    }
    let mut eingang_je: Vec<Vec<Vec<i32>>> = teile.iter().map(|t| vec![Vec::new(); t.experten.len()]).collect();
    // ⚑ **Alle bereiten Karten** (2026-12-18): die Experten reihum auf die
    //   Karten, je Karte ein Faden. Die Summen eines Experten gehoeren nur ihm,
    //   zusammengefuehrt wird danach in fester Reihenfolge; dieselben Zahlen bei
    //   einer wie bei acht Karten. Eine weitere Karte rechnet ohne Einstellung
    //   mit (`beschleunigt::rueckweg::bereite_karten`).
    let nummern: Vec<u16> = je_experte.keys().copied().collect();
    let t_moe = uhr_g.elapsed().as_millis();
    halde_fuellen(halde, &nummern, experten, moe, hs, is, form);
    let t_halde = uhr_g.elapsed().as_millis();
    let n_karten = integer_llm_kernels::ressourcen::beschleunigt::rueckweg::bereite_karten().max(1);
    // Je Karte: (Experte, seine Summen, ob sie neu sind).
    type Kartenauftrag = (u16, [Vec<i64>; 3], bool);
    let mut verteilt: Vec<Vec<Kartenauftrag>> = (0..n_karten).map(|_| Vec::new()).collect();
    for (idx, e) in nummern.iter().enumerate() {
        // ⚑ **Ein Experte ausserhalb von `nur` bekommt leere Summen**
        //   (2026-12-22): die Karte rechnet dann nur `dL/dx` (den Weg zum
        //   Eingang, den die lernenden Experten darunter brauchen), ohne den
        //   Kern fuer `dL/dW` und ohne dessen Herunterladen. Frueher wurden
        //   die Summen voll gerechnet und unten verworfen; dieselben Zahlen.
        let lernt = nur.is_none_or(|n| n.contains(e));
        // Neu (null), wenn es den Experten in den Summen noch nicht gab.
        let (summe, neu) = match g_experten.remove(e) {
            _ if !lernt => ([Vec::new(), Vec::new(), Vec::new()], true),
            Some(alt) => (alt, false),
            None => ([nullfeld_gross(hs * is), nullfeld_gross(hs * is), nullfeld_gross(hs * is)], true),
        };
        // ⚑ Je Experte immer dieselbe Karte (nach Nummer, 2026-12-24): Die
        //   Kartenhalde behaelt feste Experten, also soll jeder dort rechnen,
        //   wo er schon liegt.
        let _ = idx;
        verteilt[*e as usize % n_karten].push((*e, summe, neu));
    }
    let halde_ref = &*halde;
    let (gemische_ref, je_experte_ref) = (&gemische, &je_experte);
    // Je Karte: (Experte, seine Summen, je Position der Gradient nach dem Eingang).
    type Kartenteil = Result<Vec<(u16, [Vec<i64>; 3], Vec<Vec<i32>>)>, String>;
    let ergebnisse: Vec<Kartenteil> = std::thread::scope(|bereich| {
        let griffe: Vec<_> = verteilt
            .into_iter()
            .enumerate()
            .map(|(kk, meine)| {
                bereich.spawn(move || -> Kartenteil {
                    // ⚑ Alle Experten dieser Karte gebuendelt (2026-12-24,
                    //   `mlp_rueckwaerts_stapel_viele`), dieselben Zahlen.
                    let nummern: Vec<u16> = meine.iter().map(|(e, _, _)| *e).collect();
                    let mut aufgaben: Vec<Expertenaufgabe<'_>> = meine
                        .into_iter()
                        .map(|(e, summe, neu)| {
                            let (gw, gs, uw, us, dw, ds) = &*halde_ref[&e];
                            let liste = &je_experte_ref[&e];
                            let stuecke: Vec<Mlpstueck<'_>> =
                                liste.iter().map(|&(p, k)| (&gemische_ref[p].je_ausgabe[k][..], &xs[p][..], &teile[p].teile[k])).collect();
                            let gew: [(&[i8], &[u8]); 3] = [(gw, gs), (uw, us), (dw, ds)];
                            // ⚑ Ein fester Experte (ausserhalb des Filters) aendert
                            //   sich nie; sein Eintrag der Halde haelt ihn, und die
                            //   Karte darf ihn behalten (`Kartenhalde`).
                            let bleibend: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>> =
                                if nur.is_some_and(|m| !m.contains(&e)) { Some(halde_ref[&e].clone()) } else { None };
                            (stuecke, gew, summe, neu, bleibend)
                        })
                        .collect();
                    let eingaenge = mlp_rueckwaerts_stapel_viele(karte + kk, &mut aufgaben, m_vorgaben, tab.silu, tab.silu_grad)?;
                    Ok(nummern.into_iter().zip(aufgaben).zip(eingaenge).map(|((e, (_, _, summe, _, _)), ein)| (e, summe, ein)).collect())
                })
            })
            .collect();
        griffe.into_iter().map(|g| g.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
    });
    for teil in ergebnisse {
        for (e, summe, ein) in teil? {
            for (&(p, k), v) in je_experte[&e].iter().zip(ein) {
                eingang_je[p][k] = v;
            }
            if nur.is_none_or(|n| n.contains(&e)) {
                g_experten.insert(e, summe);
            }
        }
    }
    let t_karte = uhr_g.elapsed().as_millis();
    let (rw, rs) = router_gewicht;
    // Der Router fuer alle Positionen als ein Stapel auf der Karte: je Position
    // `linear_backward`, dessen Gewichtsgradient je Wert begrenzt wird
    // (`nach_grad`), also die begrenzte Variante des Kerns; dieselben Zahlen.
    let n_exp = rs.len();
    let g_logits: Vec<i32> = gemische.iter().flat_map(|g| g.logits.iter().copied()).collect();
    let x_alle: Vec<i16> = xs.iter().flat_map(|x| x.iter().copied()).collect();
    let gx_router = matrix_rueckwaerts(
        karte, rw, rs, n_exp, hs, &g_logits, &x_alle, m_vorgaben.aus_frac + gv.logit_zusatz_bits, m_vorgaben.act_frac, true, false, g_router,
    )?;
    let mut aus: Vec<Vec<i64>> = Vec::with_capacity(n);
    for p in 0..n {
        let mut eingang = vec![0i32; hs];
        for v in &eingang_je[p] {
            for (z, t) in eingang.iter_mut().zip(v) {
                *z = z.saturating_add(*t);
            }
        }
        for (z, t) in eingang.iter_mut().zip(&gx_router[p * hs..(p + 1) * hs]) {
            *z = z.saturating_add(*t);
        }
        aus.push(eingang.into_iter().map(i64::from).collect());
    }
    if let (Some((ge, w)), Some(gsum)) = (geteilt_gew, g_geteilt.as_mut()) {
        let mut g_mlps = Vec::with_capacity(n);
        let mut g_tore = Vec::with_capacity(n);
        for p in 0..n {
            let gt = teile[p].geteilt.as_ref().ok_or("geteilter Experte ohne Spur")?;
            let (g_mlp, g_tor) = torzweig_rueckwaerts(&g_bloecke[p], &gt.ausgabe, gt.faktor, m.sigmoid_aus_frac, acc_mlp);
            g_mlps.push(g_mlp);
            g_tore.push(g_tor);
        }
        let mv = integer_llm_kernels::trainingsschritt::Mlpvorgaben {
            intermediate_size: ge.zwischen,
            gate_frac: ge.gate_frac,
            up_frac: ge.up_frac,
            down_in_frac: ge.down_in_frac,
            ..m_vorgaben
        };
        let stuecke: Vec<Mlpstueck<'_>> = (0..n)
            .map(|p| (&g_mlps[p][..], &xs[p][..], &teile[p].geteilt.as_ref().expect("oben geprueft").spur))
            .collect();
        let (drei, tor) = gsum.split_at_mut(3);
        let mg = mlp_rueckwaerts_stapel(
            karte,
            &stuecke,
            [(&w[0].0, &w[0].1), (&w[1].0, &w[1].1), (&w[2].0, &w[2].1)],
            mv,
            tab.silu,
            tab.silu_grad,
            drei,
            false,
        )?;
        for p in 0..n {
            let gx_tor = integer_llm_kernels::backward::linear_backward_summierend(
                &[g_tore[p]],
                &xs[p],
                &w[3].0,
                hs,
                &w[3].1,
                m_vorgaben.aus_frac,
                m_vorgaben.act_frac,
                &mut tor[0],
            );
            for ((z, a), b) in aus[p].iter_mut().zip(&mg[p]).zip(&gx_tor) {
                *z += i64::from(*a) + i64::from(*b);
            }
        }
    }
    if zeitspur {
        eprintln!(
            "[V2 Zeit] Gemischblock rueckwaerts: {n} Positionen, {} Experten (lernend {}), moe_backward bis {t_moe} ms, Halde bis {t_halde} ms, Karten bis {t_karte} ms, Ende {} ms",
            nummern.len(),
            nummern.iter().filter(|e| nur.is_none_or(|m| m.contains(e))).count(),
            uhr_g.elapsed().as_millis()
        );
        let [hoch, kerne, runter, _, auftraege] = integer_llm_kernels::ressourcen::beschleunigt::rueckweg::zeit_nehmen();
        eprintln!("[V2 Zeit]   Karte (Summe ueber Faeden): hinauf {} ms, Kerne {} ms, herunter {} ms, {auftraege} Auftraege", hoch / 1000, kerne / 1000, runter / 1000);
    }
    Ok(Some(aus.into_iter().map(|v| v.into_iter().map(begrenze).collect()).collect()))
}

/// **Teilzeiten des allgemeinen Rueckwegs** in Mikrosekunden (nur Anzeige,
/// `ebenen_training` mit `MYL_EBENEN_ZEIT=1`): dichte Ebene mit Achtsamkeit,
/// Block der Zustandsebene mit dichtem Block, ihre Zustandsschicht samt
/// Normierungen.
static EBENEN_TEILZEIT: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

fn ebenen_teilzeit_dazu(k: usize, seit: std::time::Instant) {
    EBENEN_TEILZEIT[k].fetch_add(seit.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
}

/// Die Teilzeiten des allgemeinen Rueckwegs bisher, in Mikrosekunden.
pub fn ebenen_teilzeiten() -> [u64; 3] {
    std::array::from_fn(|k| EBENEN_TEILZEIT[k].load(std::sync::atomic::Ordering::Relaxed))
}

/// Ob der Rueckweg des Gemischblocks auf der Karte rechnet (Werkzeug
/// `vierstrom_training --karte-rueckwaerts`), und auf welcher.
static KARTE_RUECKWAERTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Schaltet den Rueckweg des Gemischblocks auf der Karte ein oder aus (Stufe
/// V2; ohne Karte rechnet weiter die CPU, dieselben Zahlen).
pub fn karte_rueckwaerts_setzen(an: bool) {
    KARTE_RUECKWAERTS.store(an, std::sync::atomic::Ordering::Relaxed);
    // Dazu die Projektionen in den Rueckwegen der Mischer.
    integer_llm_kernels::ressourcen::beschleunigt::rueckweg::setzen(an);
}

pub fn vierstrom_mitten(m: &IntegerModel, folgen: &[Vec<usize>]) -> Vec<Vec<Vec<i16>>> {
    folgen
        .iter()
        .map(|folge| {
            // ⚑ Auf den Karten, wenn es geht (gebuendelter Vorlauf mit Abgriff,
            //   dieselben Zahlen); sonst Token fuer Token auf der CPU.
            if let Some(mitten) = m.vierstrom_mitten_auf_karten(folge) {
                return mitten;
            }
            let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
            (0..folge.len().saturating_sub(1)).map(|pos| m.vierstrom_bis_zum_letzten_gemisch(folge[pos], pos, &mut cache)).collect()
        })
        .collect()
}

/// Je Folge und Position ein Zustand (eine Zeile `i16` je Position).
pub type Folgenzustaende = Vec<Vec<Vec<i16>>>;

/// **Die Eingaenge der letzten Ebene und die Zustaende vor ihrem Gemisch**, je
/// Folge und Position (Stufe V1b); Karte, wo es geht, sonst CPU.
pub fn vierstrom_abgriffe(m: &IntegerModel, folgen: &[Vec<usize>]) -> (Folgenzustaende, Folgenzustaende) {
    folgen
        .iter()
        .map(|folge| {
            if let Some(ab) = m.vierstrom_abgriff_auf_karten(folge) {
                return ab;
            }
            let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
            (0..folge.len().saturating_sub(1)).map(|pos| m.vierstrom_eingang_und_mitte(folge[pos], pos, &mut cache)).unzip()
        })
        .unzip()
}

/// Wie [`vierstrom_abgriffe`], der Eingang aber an der Ebene `von` (Stufe V2).
pub fn vierstrom_abgriffe_ab(m: &IntegerModel, folgen: &[Vec<usize>], von: usize) -> (Folgenzustaende, Folgenzustaende) {
    folgen
        .iter()
        .map(|folge| {
            if let Some(ab) = m.vierstrom_abgriff_ab(folge, von) {
                return ab;
            }
            let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
            (0..folge.len().saturating_sub(1)).map(|pos| m.vierstrom_eingang_ab(folge[pos], pos, &mut cache, von)).unzip()
        })
        .unzip()
}

/// Was der Vorwaertsweg einer Ebene fuer den Rueckweg festhaelt (Stufe V2).
struct Vierstromspur {
    haelfte: Mischerhaelfte,
    ein2s: Vec<Vec<i16>>,
    t2s: Vec<Vec<i64>>,
    spur2: Vec<crate::model::vierstrom::Torblockspur>,
    bloecke: Vec<Vec<i16>>,
    teile: Vec<Gemischteil>,
}

enum Mischspur {
    Achtsamkeit(std::sync::Arc<Vec<(Vec<i8>, Vec<u8>)>>, Box<integer_llm_kernels::trainingsschritt::Aufmerksamkeitsspur>),
    Zustand(std::sync::Arc<crate::model::Zustandsschicht>, Box<crate::model::Zustandsspur>),
}

fn achtsamkeitsgewichte<'a>(
    a: &'a [(Vec<i8>, Vec<u8>)],
    ebene: &'a crate::model::TransformerLayer,
) -> integer_llm_kernels::trainingsschritt::Aufmerksamkeitsgewichte<'a> {
    integer_llm_kernels::trainingsschritt::Aufmerksamkeitsgewichte {
        q: &a[0].0,
        q_skalen: &a[0].1,
        k: &a[1].0,
        k_skalen: &a[1].1,
        v: &a[2].0,
        v_skalen: &a[2].1,
        o: &a[3].0,
        o_skalen: &a[3].1,
        drehung: crate::trainingsschleife::achtsamkeitsdrehungen(ebene),
    }
}

/// Die Bruchbits der Gradienten im Vierstromweg (nach dem reellen Wert).
///
/// 📌 **24 statt 16** (2026-12-18): Der Gradient nach dem Eingang eines
/// Mischers ist klein; auf 14 Bit (`act_frac`) war er am Zustandsmischer fast
/// ueberall 0 oder 1 (Probe `mischerhaelfte_gegen_differenzen`). Er kommt jetzt
/// direkt auf dieser Skala, und auch der Strom zwischen den Ebenen traegt sie.
/// Ein reeller Gradient bis 128 passt in `i32`.
pub const VIERSTROM_G_FRAC: u8 = 24;

/// Was die Mischerhaelfte einer Ebene (`x → x_mitte`) fuer den Rueckweg
/// festhaelt.
struct Mischerhaelfte {
    t1s: Vec<Vec<i64>>,
    spur1: Vec<crate::model::vierstrom::Torblockspur>,
    eins: Vec<Vec<i16>>,
    y: Vec<Vec<i16>>,
    mischspur: Mischspur,
}

/// **Die Mischerhaelfte einer Ebene vorwaerts**, ueber eine Folge: Torblock vor
/// dem Mischer, Mischer (Aufmerksamkeit oder Zustand, aus den Mastern, Ausgang
/// auf den Skalen des Mischers), Einspeisen. Gibt die Spur und `x_mitte` je
/// Position.
/// Die aus den Mastern umgerechneten Gewichte eines Mischers, einmal je Ebene
/// und Gruppe (📌 je Folge neu umgerechnet war ein guter Teil von „Mischer
/// vorwaerts“).
enum Mischergewichte {
    Achtsamkeit(std::sync::Arc<Vec<(Vec<i8>, Vec<u8>)>>),
    Zustand(std::sync::Arc<crate::model::Zustandsschicht>),
}

fn mischergewichte(m: &IntegerModel, e: usize, mischer: &Mischerstand, form: Formregel) -> Result<Mischergewichte, Shardfehler> {
    let ebene = &m.layers[e];
    let hs = m.hidden_size;
    match (mischer, &ebene.mischer) {
        (Mischerstand::Achtsamkeit(a), crate::model::Mischer::Achtsamkeit(_)) => {
            let a_breiten = [hs, hs, hs, m.num_heads * m.head_dim];
            let umg: Vec<(Vec<i8>, Vec<u8>)> = (0..4)
                .map(|n| gewicht_wie_quelle(achtsamkeitstensor(ebene, n), &a[n], a_breiten[n], form.fuer(achtsamkeitstensor(ebene, n))))
                .collect();
            Ok(Mischergewichte::Achtsamkeit(std::sync::Arc::new(umg)))
        }
        (Mischerstand::Zustand(z), crate::model::Mischer::Zustand(zs)) => {
            Ok(Mischergewichte::Zustand(std::sync::Arc::new(zustandsschicht_aus_mastern(zs, z, form, &[]))))
        }
        _ => Err(Shardfehler::ArtPasstNicht { ebene: e }),
    }
}

fn mischerhaelfte_vorwaerts(
    m: &IntegerModel,
    e: usize,
    x: &[Vec<i16>],
    mischer: &Mischerstand,
    form: Formregel,
    a_vorgaben: integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben,
) -> Result<(Mischerhaelfte, Vec<Vec<i16>>), Shardfehler> {
    let gewichte = mischergewichte(m, e, mischer, form)?;
    mischerhaelfte_vorwaerts_mit(m, e, x, &gewichte, a_vorgaben)
}

/// Wie [`mischerhaelfte_vorwaerts`], mit schon umgerechneten Gewichten; die
/// Torbloecke aller Positionen als ein Stapel.
/// Teilzeiten des Mischers vorwaerts in Mikrosekunden (nur Anzeige unter
/// `MYL_V2_ZEIT`): Torblock, Achtsamkeit, Zustandsschicht.
static MISCHER_TEILZEIT: [std::sync::atomic::AtomicU64; 3] =
    [std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0)];

fn mischerhaelfte_vorwaerts_mit(
    m: &IntegerModel,
    e: usize,
    x: &[Vec<i16>],
    gewichte: &Mischergewichte,
    a_vorgaben: integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben,
) -> Result<(Mischerhaelfte, Vec<Vec<i16>>), Shardfehler> {
    let vs = m.vierstrom.as_deref().ok_or(Shardfehler::ArtPasstNicht { ebene: e })?;
    let (ebene, ve) = (&m.layers[e], &vs.ebenen[e]);
    let t_frac = m.sigmoid_aus_frac - 1;
    let n_pos = x.len();
    let uhr = std::time::Instant::now();
    let (mut eins, mut t1s, mut spur1) = (Vec::with_capacity(n_pos), Vec::with_capacity(n_pos), Vec::with_capacity(n_pos));
    for (ein, t1, sp) in m.torblock_mit_spur_stapel(&ve.vor_mischer, &x.iter().map(Vec::as_slice).collect::<Vec<_>>()) {
        eins.push(ein);
        t1s.push(t1.ok_or(Shardfehler::ArtPasstNicht { ebene: e })?);
        spur1.push(sp);
    }
    MISCHER_TEILZEIT[0].fetch_add(uhr.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    let achtsam = matches!(gewichte, Mischergewichte::Achtsamkeit(_));
    let (y, mischspur) = match (gewichte, &ebene.mischer) {
        (Mischergewichte::Achtsamkeit(umg), crate::model::Mischer::Achtsamkeit(_)) => {
            let umg = std::sync::Arc::clone(umg);
            let a_spur = integer_llm_kernels::trainingsschritt::vorwaerts_der_aufmerksamkeit(
                achtsamkeitsgewichte(&umg, ebene),
                &eins,
                vorspannungen_der_ebene(ebene),
                &m.cos_lut,
                &m.sin_lut,
                &m.exp_lut,
                Some(&ve.mischer_aus_fracs),
                crate::trainingsschleife::qk_vorgaben_der_ebene(m, e),
                crate::trainingsschleife::tor_vorgaben(m),
                a_vorgaben,
            );
            (a_spur.y.clone(), Mischspur::Achtsamkeit(umg, Box::new(a_spur)))
        }
        (Mischergewichte::Zustand(zsm), crate::model::Mischer::Zustand(_)) => {
            let zeilen: Vec<&[i16]> = eins.iter().map(Vec::as_slice).collect();
            let (y, zsp) = m.zustandsschicht_mit_spur(ebene, zsm, &zeilen, &ve.mischer_aus_fracs);
            (y, Mischspur::Zustand(std::sync::Arc::clone(zsm), Box::new(zsp)))
        }
        _ => return Err(Shardfehler::ArtPasstNicht { ebene: e }),
    };
    MISCHER_TEILZEIT[if achtsam { 1 } else { 2 }].fetch_add(uhr.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    let mitten = (0..n_pos)
        .map(|p| {
            integer_llm_kernels::vierstrom::einspeisen(
                &x[p], &ve.vor_mischer.ein_fracs, &t1s[p], t_frac, &y[p], &ve.mischer_aus_fracs, &ve.vor_gemisch.ein_fracs,
            )
        })
        .collect();
    Ok((Mischerhaelfte { t1s, spur1, eins, y, mischspur }, mitten))
}

/// Ergebnis von [`mischerhaelfte_rueckwaerts`]: Gradient nach dem Eingang
/// (falls verlangt), sein Anteil ueber die Identitaet, Mischergradienten.
type Mischerrueckweg = (Option<Vec<Vec<i32>>>, Vec<Vec<i32>>, Vec<Vec<i32>>);

/// **Die Mischerhaelfte einer Folge rueckwaerts** (die Gruppe mit einer Folge,
/// siehe [`mischerhaelften_rueckwaerts`]); die Mischergradienten auf int32
/// gekappt wie zuvor.
fn mischerhaelfte_rueckwaerts(
    m: &IntegerModel,
    e: usize,
    h: Mischerhaelfte,
    dx_mitte: &[Vec<i32>],
    a_vorgaben: integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben,
    mit_eingang: bool,
) -> Mischerrueckweg {
    let (mut dx, mut rest, mg) = mischerhaelften_rueckwaerts(m, e, vec![h], &[dx_mitte.to_vec()], a_vorgaben, mit_eingang, true);
    let mg32 = mg.into_iter().map(|v| v.into_iter().map(integer_llm_kernels::trainingsschritt::begrenze).collect()).collect();
    (dx.pop().expect("eine Folge"), rest.pop().expect("eine Folge"), mg32)
}

/// Ergebnis von [`mischerhaelften_rueckwaerts`]: je Folge der Gradient nach dem
/// Eingang (falls verlangt) und sein Anteil ueber die Identitaet; die
/// Mischergradienten als exakte Summe ueber die Gruppe.
type Mischerrueckwege = (Vec<Option<Vec<Vec<i32>>>>, Vec<Vec<Vec<i32>>>, Vec<Vec<i64>>);

/// **Die Mischerhaelften einer Gruppe von Folgen rueckwaerts**: aus `dx_mitte`
/// je Folge (auf [`VIERSTROM_G_FRAC`]) die Gradienten des Mischers (Summe ueber
/// die Gruppe) und, mit `mit_eingang`, je Folge den nach dem Eingang der Ebene:
///
/// `dx = einspeisen_rueckwaerts(dx_mitte).dx + torblock_rueckwaerts(vor_mischer,
/// dEin = Mischer_rueckwaerts(d_aus) auf G_FRAC, dt = einspeisen_rueckwaerts(...).dt)`.
///
/// Beide Mischerarten rechnen die Gruppe auf einmal
/// (`zustandstraining::rueckwaerts_gruppe`,
/// `trainingsschritt::gradienten_der_aufmerksamkeit_gruppe`: Projektionen ueber
/// alle Folgen als ein Stapel, der Kern je Folge).
fn mischerhaelften_rueckwaerts(
    m: &IntegerModel,
    e: usize,
    haelften: Vec<Mischerhaelfte>,
    dx_mitten: &[Vec<Vec<i32>>],
    a_vorgaben: integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben,
    mit_eingang: bool,
    mit_gewichten: bool,
) -> Mischerrueckwege {
    use integer_llm_kernels::trainingsschritt::begrenze;
    use integer_llm_kernels::vierstrom_rueckweg::einspeisen_rueckwaerts;
    const G_FRAC: u8 = VIERSTROM_G_FRAC;
    let vs = m.vierstrom.as_deref().expect("vorwaerts geprueft");
    let (ebene, ve) = (&m.layers[e], &vs.ebenen[e]);
    let t_frac = m.sigmoid_aus_frac - 1;
    // ⚑ Der Mischer rechnet rueckwaerts auf der Gradientenskala selbst (sein
    // Bus ist frei, die normierten Schritte haengen nicht an ihm). 📌 Auf
    // `aus_frac` (18 Bit) lief der Zustandsmischer bei realistisch kleinen
    // Gradienten innen leer (Probe `mischerhaelfte_gegen_differenzen`).
    let a_bus = G_FRAC;
    let a_rueck = integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben { aus_frac: G_FRAC, ..a_vorgaben };
    let uhr_mischer = std::time::Instant::now();
    // 1. Einspeisen rueckwaerts je Folge und Position.
    let mut teile = Vec::with_capacity(haelften.len());
    let mut mischspuren = Vec::with_capacity(haelften.len());
    for (h, dx_mitte) in haelften.into_iter().zip(dx_mitten) {
        let Mischerhaelfte { t1s, spur1, eins, y, mischspur } = h;
        let n_pos = dx_mitte.len();
        let (mut g_aus, mut rest, mut dt1s) = (Vec::with_capacity(n_pos), Vec::with_capacity(n_pos), Vec::with_capacity(n_pos));
        for p in 0..n_pos {
            let eg1 = einspeisen_rueckwaerts(&dx_mitte[p], &t1s[p], t_frac, &y[p], &ve.mischer_aus_fracs);
            g_aus.push(eg1.d_aus);
            rest.push(eg1.dx);
            dt1s.push(eg1.dt);
        }
        teile.push((spur1, eins, g_aus, rest, dt1s));
        mischspuren.push(mischspur);
    }
    RUECK_TEILZEIT[0].fetch_add(uhr_mischer.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    let uhr_kern = std::time::Instant::now();
    // 2. Der Mischer rueckwaerts: Zustand fuer die Gruppe, Aufmerksamkeit je Folge.
    let ist_zustand = matches!(mischspuren.first(), Some(Mischspur::Zustand(..)));
    let mischer_eingang: Vec<Vec<Vec<i32>>>;
    let mischer_gradienten: Vec<Vec<i64>>;
    if ist_zustand {
        let mut zsm = None;
        let mut zspuren = Vec::with_capacity(mischspuren.len());
        for ms in mischspuren {
            let Mischspur::Zustand(zs, zsp) = ms else { unreachable!("eine Ebene, eine Art") };
            zsm.get_or_insert(zs);
            zspuren.push(zsp);
        }
        let zsm = zsm.expect("mindestens eine Folge");
        let refs: Vec<&crate::model::Zustandsspur> = zspuren.iter().map(|b| &**b).collect();
        let d_aus: Vec<&[Vec<i32>]> = teile.iter().map(|t| t.2.as_slice()).collect();
        let (eingaenge, gr) = crate::zustandstraining::rueckwaerts_gruppe(m, ebene, &zsm, &refs, &d_aus, a_bus, ZUSTAND_ABSTAND, G_FRAC, mit_gewichten);
        mischer_eingang = eingaenge;
        mischer_gradienten = vec![gr.in_proj_qkv, gr.in_proj_z, gr.in_proj_b, gr.in_proj_a, gr.out_proj, gr.faltung];
    } else {
        // Die Aufmerksamkeit fuer die Gruppe: Projektionen ueber alle
        // Positionen aller Folgen als ein Stapel, der Kern je Folge. Die
        // Gewichte sind in allen Spuren dieselben (fortgeschrieben wird erst
        // nach der Gruppe); genommen werden die der ersten.
        let mut gewichte = None;
        let mut a_spuren = Vec::with_capacity(mischspuren.len());
        for ms in mischspuren {
            let Mischspur::Achtsamkeit(umg, a_spur) = ms else { unreachable!("eine Ebene, eine Art") };
            gewichte.get_or_insert(umg);
            a_spuren.push(a_spur);
        }
        let umg = gewichte.expect("mindestens eine Folge");
        let refs: Vec<&integer_llm_kernels::trainingsschritt::Aufmerksamkeitsspur> = a_spuren.iter().map(|b| &**b).collect();
        let g_aus: Vec<&[Vec<i32>]> = teile.iter().map(|t| t.2.as_slice()).collect();
        let eins: Vec<&[Vec<i16>]> = teile.iter().map(|t| t.1.as_slice()).collect();
        let a_grad = integer_llm_kernels::trainingsschritt::gradienten_der_aufmerksamkeit_gruppe(
            &g_aus,
            &eins,
            &refs,
            achtsamkeitsgewichte(&umg, ebene),
            &m.cos_lut,
            &m.sin_lut,
            crate::trainingsschleife::qk_vorgaben_der_ebene(m, e),
            crate::trainingsschleife::tor_vorgaben(m),
            a_rueck,
            G_FRAC,
            mit_gewichten,
        );
        mischer_gradienten = vec![a_grad.q, a_grad.k, a_grad.v, a_grad.o];
        mischer_eingang = a_grad.eingaenge;
    }
    if std::env::var_os("MYL_V2_ZEIT").is_some() {
        eprintln!(
            "[V2 Zeit] Ebene {e}: Mischer rueckwaerts ({}) {} ms fuer {} Folgen",
            if ist_zustand { "Zustand" } else { "Aufmerksamkeit" },
            uhr_mischer.elapsed().as_millis(),
            teile.len()
        );
    }
    RUECK_TEILZEIT[1].fetch_add(uhr_kern.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    let uhr_tor = std::time::Instant::now();
    // 3. Torblock vor dem Mischer je Folge und Position, ueber den Fadenpool
    //    verteilt (je Position unabhaengig; innen rechnet der Pool dann der
    //    Reihe nach, siehe `fadenpool::rechnen`).
    let mut dxs: Vec<Option<Vec<Vec<i32>>>> = Vec::with_capacity(teile.len());
    if mit_eingang {
        let flach: Vec<(usize, usize)> = teile.iter().enumerate().flat_map(|(k, t)| (0..t.3.len()).map(move |p| (k, p))).collect();
        let alle = integer_llm_kernels::fadenpool::verteilen(flach.len(), integer_llm_kernels::fadenpool::faeden(), |i| {
            let (k, p) = flach[i];
            let (spur1, _, _, rest, dt1s) = &teile[k];
            // Der Mischer liefert den Gradienten nach `ein` schon auf G_FRAC.
            let tb = m.torblock_rueckwaerts(&ve.vor_mischer, &spur1[p], &mischer_eingang[k][p], Some(&dt1s[p]), G_FRAC);
            rest[p].iter().zip(&tb).map(|(&a, &b)| begrenze(i64::from(a) + i64::from(b))).collect::<Vec<i32>>()
        });
        let mut alle = alle.into_iter();
        for t in &teile {
            dxs.push(Some(alle.by_ref().take(t.3.len()).collect()));
        }
    } else {
        dxs.resize(teile.len(), None);
    }
    RUECK_TEILZEIT[2].fetch_add(uhr_tor.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    let reste = teile.into_iter().map(|(_, _, _, rest, _)| rest).collect();
    (dxs, reste, mischer_gradienten)
}

/// **Pruefzugang zur Mischerhaelfte einer Ebene** (Werkzeug
/// `vierstrom_rueckprobe`): derselbe Vorwaerts- und Rueckweg, den
/// [`vierstrom_ebenen_lernen`] benutzt, fuer eine Ebene und eine Folge.
pub struct Mischerhaelftenprobe {
    e: usize,
    gew: Shardgewichte,
    a_vorgaben: integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben,
}

impl Mischerhaelftenprobe {
    pub fn neu(m: &IntegerModel, e: usize) -> Result<Self, Shardfehler> {
        let gew = Shardgewichte::aus_modell(m, e, e + 1)?;
        let ebene = &m.layers[e];
        let Feedforward::Moe(moe) = &ebene.ffn else {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        };
        let is = moe.experts[0].gate_proj.shape[0];
        let lr = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let a_vorgaben = vorgaben_der_ebene(m, &ebene.scales, e, is, 0, 1, lr, Gewichtsform::Int8).bloecke().0;
        Ok(Self { e, gew, a_vorgaben })
    }

    /// (Bruchbits des Eingangs, Bruchbits von `x_mitte`), je Kanal.
    pub fn skalen(&self, m: &IntegerModel) -> (Vec<u8>, Vec<u8>) {
        let vs = m.vierstrom.as_deref().expect("vier Stroeme");
        (vs.eingang(self.e).to_vec(), vs.ebenen[self.e].vor_gemisch.ein_fracs.clone())
    }

    fn mischer(&self) -> &Mischerstand {
        match &self.gew.master[0] {
            Ebenenstand::Gemisch { mischer, .. } => mischer,
            _ => unreachable!("neu prueft das Gemisch"),
        }
    }

    /// `x_mitte` je Position.
    pub fn mitten(&self, m: &IntegerModel, eingang: &[Vec<i16>]) -> Result<Vec<Vec<i16>>, Shardfehler> {
        Ok(mischerhaelfte_vorwaerts(m, self.e, eingang, self.mischer(), self.gew.form, self.a_vorgaben)?.1)
    }

    /// Aus `dx_mitte` (auf [`VIERSTROM_G_FRAC`]) der Gradient nach dem
    /// Eingang und sein Anteil ueber die Identitaet des Einspeisens.
    pub fn gradient(&self, m: &IntegerModel, eingang: &[Vec<i16>], dx_mitte: &[Vec<i32>]) -> Result<[Vec<Vec<i32>>; 2], Shardfehler> {
        let (h, _) = mischerhaelfte_vorwaerts(m, self.e, eingang, self.mischer(), self.gew.form, self.a_vorgaben)?;
        let (dx, rest, _) = mischerhaelfte_rueckwaerts(m, self.e, h, dx_mitte, self.a_vorgaben, true);
        Ok([dx.expect("verlangt"), rest])
    }
}

/// **Stufe V2: mehrere Ebenen der Bauart mit vier Stroemen lernen**, die
/// Ebenen `gew.von` bis zur letzten, je Mischer (Aufmerksamkeit oder
/// Zustand) und Gemisch.
///
/// `eingaenge` sind je Folge und Position die Eingaenge der Ebene `gew.von`
/// ([`vierstrom_abgriffe_ab`]). Vorwaerts rechnet die Funktion jede Ebene ueber
/// die Folge selbst, mit Spur: Torblock vor dem Mischer, Mischer
/// (`vorwaerts_der_aufmerksamkeit` bzw. `zustandsschicht_mit_spur`, Ausgang auf
/// den Skalen des Mischers, ab leerem Zustand wie die Inferenz einer Folge),
/// Einspeisen, Torblock vor dem Gemisch, Gemisch, Einspeisen auf den Eingang
/// der naechsten Ebene; dann der Kopf. Rueckwaerts dieselbe Kette Ebene fuer
/// Ebene; der Gradient nach dem Eingang einer Ebene ist
/// `dx = einspeisen_rueckwaerts(...).dx + torblock_rueckwaerts(vor_mischer, dEin, dt)`
/// und geht als Gradient nach dem Ausgang in die Ebene darunter.
///
/// `mit_mischer = false` haelt die Mischer fest (der Gradient laeuft trotzdem
/// durch sie hindurch). ⛔️ Ebenen mit N-Gramm lehnt die Funktion ab (deren
/// Rueckweg fehlt). Mit nur der letzten Ebene und `mit_mischer` rechnet sie
/// dasselbe wie [`vierstrom_letzte_ebene_lernen`] (Probe `v2_gleich_v1b`).
pub fn vierstrom_ebenen_lernen(
    m: &IntegerModel,
    gew: &mut Shardgewichte,
    v: &Shardvorgaben,
    folgen: &[Vec<usize>],
    eingaenge: &[Vec<Vec<i16>>],
    mit_mischer: bool,
    fort: &mut Fortschreibung<'_>,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    vierstrom_ebenen_innen(m, gew, v, folgen, eingaenge, mit_mischer, fort, None)
}

/// Ein Eintrag des Routing-Mitschnitts: (Ebene, Folge im Aufruf, Position,
/// die gewaehlten Experten in Auswahlreihenfolge).
pub type Routingeintrag = (usize, usize, usize, Vec<u16>);

/// ⚑ **Der Routing-Mitschnitt des gebuendelten Vorwaertswegs** (Pilot 9,
/// 2026-12-22): Ist er eingeschaltet ([`routing_mitschnitt_beginnen`]), legt
/// der Vorwaertsweg der Stufe V2 je Ebene, Folge und Position die gewaehlten
/// Experten ab. Fuer die Expertenkarte aus den Entscheidungsstellen; aendert
/// keine Zahl. Der Mitschnitt je Token (`expertenmitschnitt`) rechnet ueber
/// den Decodeweg und ist fuer viele Folgen zu langsam.
static ROUTING: std::sync::Mutex<Option<Vec<Routingeintrag>>> = std::sync::Mutex::new(None);

/// Schaltet den Routing-Mitschnitt ein (leer).
pub fn routing_mitschnitt_beginnen() {
    *ROUTING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
}

/// Gibt den bisherigen Mitschnitt zurueck und schaltet ihn aus.
pub fn routing_mitschnitt_nehmen() -> Vec<Routingeintrag> {
    ROUTING.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default()
}

fn routing_aufzeichnen(e: usize, f: usize, p: usize, experten: &[u16]) {
    if let Some(v) = ROUTING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        v.push((e, f, p, experten.to_vec()));
    }
}

/// Der Rumpf von [`vierstrom_ebenen_lernen`]; mit `eingangsgradient` legt er
/// je Folge den Gradienten nach dem Eingang der Ebene `gew.von` ab (je
/// Position, auf `G_FRAC = 16` nach dem reellen Wert), dazu seinen Anteil
/// ueber die Identitaet des Einspeisens allein (ohne den Weg ueber Torblock
/// und Mischer); die Proben gegen endliche Differenzen brauchen beide.
#[allow(clippy::too_many_arguments)]
fn vierstrom_ebenen_innen(
    m: &IntegerModel,
    gew: &mut Shardgewichte,
    v: &Shardvorgaben,
    folgen: &[Vec<usize>],
    eingaenge: &[Vec<Vec<i16>>],
    mit_mischer: bool,
    fort: &mut Fortschreibung<'_>,
    mut eingangsgradient: Option<&mut Vec<[Vec<Vec<i32>>; 2]>>,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    use integer_llm_kernels::fixed_point::rescale_i64;
    use integer_llm_kernels::trainingsschritt::{begrenze, Gemischvorgaben};
    use integer_llm_kernels::vierstrom_rueckweg::einspeisen_rueckwaerts;
    const G_FRAC: u8 = VIERSTROM_G_FRAC;
    const LOGIT_FRAC: u8 = 16;
    const PROB_FRAC: u8 = 24;
    let nur_messen = matches!(fort, Fortschreibung::Messen);
    let vs = m.vierstrom.as_deref().ok_or(Shardfehler::ArtPasstNicht { ebene: 0 })?;
    let l = m.num_layers;
    let von = gew.von;
    if gew.bis != l || von >= l {
        return Err(Shardfehler::BereichUngueltig { von: gew.von, bis: gew.bis, ebenen: l });
    }
    if eingaenge.len() != folgen.len() {
        return Err(Shardfehler::GradientPasstNicht { erwartet: folgen.len(), bekommen: eingaenge.len() });
    }
    for e in von..l {
        if vs.ebenen[e].ngramm.is_some() || !matches!(m.layers[e].ffn, Feedforward::Moe(_)) {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        }
    }
    let form = gew.form;
    let hs = m.hidden_size;
    let grad_lut = silu_grad_aus_lut(&m.silu_lut);
    let tab = Ebenentabellen { cos: &m.cos_lut, sin: &m.sin_lut, exp: &m.exp_lut, rsqrt: &m.rsqrt_lut, silu: &m.silu_lut, silu_grad: &grad_lut };
    let t_frac = m.sigmoid_aus_frac - 1;
    // Je Ebene: Gemisch, Breiten, Vorgaben (fest ueber den Aufruf).
    let ebenen: Vec<_> = (von..l)
        .map(|e| {
            let ebene = &m.layers[e];
            let Feedforward::Moe(moe) = &ebene.ffn else { unreachable!("oben geprueft") };
            let is = moe.experts[0].gate_proj.shape[0];
            let vg = vorgaben_der_ebene(m, &ebene.scales, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, Gewichtsform::Int8);
            (e, ebene, moe, &vs.ebenen[e], is, vg)
        })
        .collect();
    for (e, _, _, ve, _, vg) in &ebenen {
        if vg.bloecke().0.act_frac != ve.vor_mischer.aus_frac {
            return Err(Shardfehler::ArtPasstNicht { ebene: *e });
        }
    }
    let mut alle_logits = Vec::with_capacity(folgen.len());
    // Zur Fehlersuche: die Groesse der Gradienten je Ebene, an der ersten Folge.
    let spur = std::env::var_os("MYL_V2_SPUR").is_some();
    // Zeitspur (MYL_V2_ZEIT): Mischer vorwaerts, Gemisch vorwaerts (davon der
    // Block), Kopf, Gemisch rueckwaerts (davon der Block), Mischer rueckwaerts,
    // Fortschreibung; in Millisekunden ueber den ganzen Aufruf.
    // ⚑ **Die umgerechneten Experten je Ebene ueber alle Folgen** (2026-12-18):
    //   Beim Sammeln und Messen aendern sich die Master im ganzen Aufruf
    //   nicht; je Folge neu umgerechnet (die Suche der Vierbitstufe) war das
    //   der groesste Posten. Nur bei `Sofort` wird nach jeder Fortschreibung
    //   verworfen.
    let sofort = matches!(fort, Fortschreibung::Sofort);
    // Die festen Experten aus frueheren Aufrufen (nur mit Expertenfilter).
    let mut halden: Vec<Expertenhalde> = (0..ebenen.len()).map(|i| gew.feste_halden.get(i).cloned().unwrap_or_default()).collect();
    let zeitspur = std::env::var_os("MYL_V2_ZEIT").is_some();
    let mut zeit = [0u128; 9];
    let mut uhr = std::time::Instant::now();
    let messe = |stelle: usize, uhr: &mut std::time::Instant, zeit: &mut [u128; 9]| {
        if zeitspur {
            zeit[stelle] += uhr.elapsed().as_micros();
            *uhr = std::time::Instant::now();
        }
    };
    // ⚑ **Ebene fuer Ebene ueber eine Gruppe von Folgen** (2026-12-18): Beim
    //   Sammeln und Messen bilden alle Folgen des Aufrufs eine Gruppe; der
    //   Gemischblock rechnet rueckwaerts fuer alle ihre Positionen auf einmal
    //   (auf der Karte rund 100 Positionen je Experte statt sieben), und
    //   Router, Experten und geteilter Experte gehen einmal je Gruppe ungekappt
    //   in die Sammlung. Bei `Sofort` ist jede Folge eine Gruppe (wie bisher).
    let gruppen: Vec<Vec<usize>> = if sofort { (0..folgen.len()).map(|f| vec![f]).collect() } else { vec![(0..folgen.len()).collect()] };
    for (g_nr, fs) in gruppen.into_iter().enumerate() {
        let n_pos: Vec<usize> = fs.iter().map(|&f| folgen[f].len().saturating_sub(1)).collect();
        for (k, &f) in fs.iter().enumerate() {
            if eingaenge[f].len() < n_pos[k] {
                return Err(Shardfehler::GradientPasstNicht { erwartet: n_pos[k], bekommen: eingaenge[f].len() });
            }
        }
        // --- Vorwaerts, Ebene fuer Ebene, je Folge ueber alle Positionen ---
        let mut xs: Vec<Vec<Vec<i16>>> = fs.iter().zip(&n_pos).map(|(&f, &n)| eingaenge[f][..n].to_vec()).collect();
        let mut spuren: Vec<Vec<Vierstromspur>> = Vec::with_capacity(ebenen.len());
        for (i, (e, _, moe, ve, _, vg)) in ebenen.iter().enumerate() {
            let (a_vorgaben, m_vorgaben) = vg.bloecke();
            let exp_shift = moe.router_frac.saturating_sub(m.config.exp_input_frac);
            let nur = gew.nur(i);
            let Ebenenstand::Gemisch { mischer, router, geteilt, experten } = &mut gew.master[i] else {
                return Err(Shardfehler::ArtPasstNicht { ebene: *e });
            };
            let ziel = vs.eingang(e + 1);
            let (rw, rs) = gewicht_aus_master(router, hs, MASTER_FRAC);
            let geteilt_gew = geteilter_experte_gewichte(moe, geteilt.as_deref(), hs);
            // 1. Je Folge die Mischerhaelfte, je Position der Torblock vor dem
            //    Gemisch.
            let mut haelften = Vec::with_capacity(fs.len());
            let mut mitten_je = Vec::with_capacity(fs.len());
            let (mut ein2_alle, mut t2_je, mut spur2_je) = (Vec::new(), Vec::with_capacity(fs.len()), Vec::with_capacity(fs.len()));
            uhr = std::time::Instant::now();
            let mischer_gew = mischergewichte(m, *e, mischer, form)?;
            messe(8, &mut uhr, &mut zeit);
            for x in xs.iter() {
                uhr = std::time::Instant::now();
                let (haelfte, mitten) = mischerhaelfte_vorwaerts_mit(m, *e, x, &mischer_gew, a_vorgaben)?;
                messe(0, &mut uhr, &mut zeit);
                let (mut t2s, mut spur2) = (Vec::with_capacity(mitten.len()), Vec::with_capacity(mitten.len()));
                for (ein2, t2, sp2) in m.torblock_mit_spur_stapel(&ve.vor_gemisch, &mitten.iter().map(Vec::as_slice).collect::<Vec<_>>()) {
                    ein2_alle.push(ein2);
                    t2s.push(t2.ok_or(Shardfehler::ArtPasstNicht { ebene: *e })?);
                    spur2.push(sp2);
                }
                haelften.push(haelfte);
                mitten_je.push(mitten);
                t2_je.push(t2s);
                spur2_je.push(spur2);
            }
            // 2. Der Gemischblock fuer alle Positionen der Gruppe, je Experte
            //    gebuendelt (Karte, sonst CPU; dieselben Zahlen).
            let vor_block = std::time::Instant::now();
            let mut bloecke_teile = gemischbloecke_vorwaerts_stapel(
                m, moe, &ein2_alle, (&rw, &rs), experten, &mut halden[i], geteilt_gew.as_ref(), m_vorgaben, &ve.gemisch_aus_fracs, tab, exp_shift, form,
                nur.as_ref(),
            )
            .into_iter();
            if zeitspur {
                zeit[6] += vor_block.elapsed().as_micros();
            }
            // 3. Einspeisen je Position.
            let mut ein2_iter = ein2_alle.into_iter();
            let mut je_folge = Vec::with_capacity(fs.len());
            for (k, ((haelfte, mitten), (t2s, spur2))) in haelften.into_iter().zip(mitten_je).zip(t2_je.into_iter().zip(spur2_je)).enumerate() {
                let mut neu = Vec::with_capacity(mitten.len());
                let (mut ein2s, mut bloecke, mut teile) = (Vec::with_capacity(mitten.len()), Vec::with_capacity(mitten.len()), Vec::with_capacity(mitten.len()));
                for (p, (xm, t2)) in mitten.iter().zip(&t2s).enumerate() {
                    let (block, teil) = bloecke_teile.next().expect("ein Block je Position");
                    routing_aufzeichnen(*e, fs[k], p, &teil.experten);
                    neu.push(integer_llm_kernels::vierstrom::einspeisen(xm, &ve.vor_gemisch.ein_fracs, t2, t_frac, &block, &ve.gemisch_aus_fracs, ziel));
                    ein2s.push(ein2_iter.next().expect("ein Eingang je Position"));
                    bloecke.push(block);
                    teile.push(teil);
                }
                xs[k] = neu;
                je_folge.push(Vierstromspur { haelfte, ein2s, t2s, spur2, bloecke, teile });
            }
            messe(1, &mut uhr, &mut zeit);
            spuren.push(je_folge);
        }
        // --- Kopf ---
        // Die Logits der Reihe nach (von der Karte; 📌 gleichzeitige Aufrufe aus
        // mehreren Faeden lieferten falsche Logits, Haltemenge vorher 40,2 statt
        // 25,06), danach Softmax und Rueckweg je Position ueber den Fadenpool.
        let auftraege: Vec<(usize, usize)> = (0..fs.len()).flat_map(|k| (0..n_pos[k]).map(move |p| (k, p))).collect();
        let vorn: Vec<(Vec<i32>, crate::model::vierstrom::Torblockspur)> =
            auftraege.iter().map(|&(k, p)| m.vierstrom_kopf_logits(&xs[k][p], LOGIT_FRAC)).collect();
        // ⚑ Verlust nur auf der Antwort: Position `p` sagt Token `p + 1`
        //   voraus; liegt das vor der ersten zaehlenden Position, ist der
        //   Gradient null (und wird nicht gerechnet).
        let ab_je: Vec<usize> = match &*fort {
            Fortschreibung::Sammeln(sm) => fs.iter().map(|&f| sm.verlust_ab(f)).collect(),
            _ => vec![0; fs.len()],
        };
        // Das Gewicht je Auftrag (Entscheidungstoken, siehe `Sammlung::kern_setzen`).
        let gewicht_je: Vec<i32> = match &*fort {
            Fortschreibung::Sammeln(sm) => auftraege.iter().map(|&(k, p)| sm.kerngewicht(fs[k], p + 1)).collect(),
            _ => vec![1; auftraege.len()],
        };
        let hinten: Vec<Vec<i32>> = if nur_messen && eingangsgradient.is_none() {
            Vec::new()
        } else {
            integer_llm_kernels::fadenpool::verteilen(auftraege.len(), integer_llm_kernels::linear::kerngrenze(), |a| {
                let (k, p) = auftraege[a];
                if p + 1 < ab_je[k] {
                    return vec![0i32; xs[k][p].len()];
                }
                let dx = m.vierstrom_kopf_rueckwaerts(&vorn[a].0, &vorn[a].1, folgen[fs[k]][p + 1], LOGIT_FRAC, PROB_FRAC, G_FRAC);
                match gewicht_je[a] {
                    1 => dx,
                    w => dx.into_iter().map(|v| v.saturating_mul(w)).collect(),
                }
            })
        };
        let mut vorn_iter = vorn.into_iter();
        let mut hinten_iter = hinten.into_iter();
        let mut dxs: Vec<Vec<Vec<i32>>> = Vec::with_capacity(fs.len());
        for &np in &n_pos {
            let mut logits_der_folge = Vec::with_capacity(np);
            let mut dx: Vec<Vec<i32>> = Vec::with_capacity(np);
            for _ in 0..np {
                logits_der_folge.push(vorn_iter.next().expect("Logits je Position").0);
                if let Some(d) = hinten_iter.next() {
                    dx.push(d);
                }
            }
            alle_logits.push(logits_der_folge);
            dxs.push(dx);
        }
        messe(2, &mut uhr, &mut zeit);
        if nur_messen && eingangsgradient.is_none() {
            continue;
        }
        // --- Rueckwaerts, von der letzten Ebene abwaerts ---
        let mut rest_unten: Vec<Vec<Vec<i32>>> = vec![Vec::new(); fs.len()];
        for (i, sp_je) in spuren.into_iter().enumerate().rev() {
            let (e, _, moe, ve, is, vg) = &ebenen[i];
            let (a_vorgaben, m_vorgaben) = vg.bloecke();
            let m_bus = m_vorgaben.aus_frac;
            let n = moe.experts.len();
            let gv = Gemischvorgaben { anzahl_experten: n, gewicht_frac: m.config.prob_frac_bits, logit_zusatz_bits: 6 };
            let nur = gew.nur(i);
            let Ebenenstand::Gemisch { mischer, router, geteilt, experten } = &mut gew.master[i] else {
                return Err(Shardfehler::ArtPasstNicht { ebene: *e });
            };
            let (rw, rs) = gewicht_aus_master(router, hs, MASTER_FRAC);
            let geteilt_gew = geteilter_experte_gewichte(moe, geteilt.as_deref(), hs);
            let mut g_router: Vec<i64> = vec![0; router.len()];
            let mut g_experten: std::collections::BTreeMap<u16, [Vec<i64>; 3]> = std::collections::BTreeMap::new();
            let mut g_geteilt: Option<[Vec<i64>; 4]> = geteilt
                .as_deref()
                .map(|gm| [vec![0i64; gm[0].len()], vec![0i64; gm[1].len()], vec![0i64; gm[2].len()], vec![0i64; gm[3].len()]]);
            let halde = &mut halden[i];
            // 1. Einspeisen rueckwaerts je Position, der Gradient nach dem Block;
            //    Eingaenge und Spuren des Blocks aller Folgen hintereinander.
            let mut haelften = Vec::with_capacity(fs.len());
            let mut spur2_je = Vec::with_capacity(fs.len());
            let mut egs_je = Vec::with_capacity(fs.len());
            let (mut g_bloecke, mut ein2_alle, mut teile_alle) = (Vec::new(), Vec::new(), Vec::new());
            for (k, sp) in sp_je.into_iter().enumerate() {
                let Vierstromspur { haelfte, ein2s, t2s, spur2, bloecke, teile } = sp;
                let egs: Vec<_> = (0..n_pos[k]).map(|p| einspeisen_rueckwaerts(&dxs[k][p], &t2s[p], t_frac, &bloecke[p], &ve.gemisch_aus_fracs)).collect();
                g_bloecke.extend(egs.iter().map(|eg| eg.d_aus.iter().map(|&d| begrenze(rescale_i64(i64::from(d), G_FRAC, m_bus))).collect::<Vec<i32>>()));
                ein2_alle.extend(ein2s);
                teile_alle.extend(teile);
                haelften.push(haelfte);
                spur2_je.push(spur2);
                egs_je.push(egs);
            }
            // 2. Der Gemischblock fuer alle Positionen: auf der Karte gebuendelt,
            //    sonst je Position.
            let vor_block = std::time::Instant::now();
            let auf_karte = if KARTE_RUECKWAERTS.load(std::sync::atomic::Ordering::Relaxed) {
                gemischbloecke_rueckwaerts_stapel(
                    m, moe, experten, halde, form, &g_bloecke, &ein2_alle, &teile_alle, (&rw, &rs), geteilt_gew.as_ref(), &ve.gemisch_aus_fracs,
                    m_vorgaben, gv, tab, &mut g_router, &mut g_experten, &mut g_geteilt, 0, nur.as_ref(),
                )
                .unwrap_or_else(|f| panic!("Ebene {e}: die Karte fiel mitten im Rueckweg aus ({f}); die Summen sind halb, den Lauf neu starten"))
            } else {
                None
            };
            let eingaenge_mlp: Vec<Vec<i32>> = match auf_karte {
                Some(v) => v,
                None => (0..g_bloecke.len())
                    .map(|p| {
                        gemischblock_rueckwaerts(
                            m, moe, experten, halde, form, &g_bloecke[p], &ein2_alle[p], &teile_alle[p], (&rw, &rs), geteilt_gew.as_ref(),
                            &ve.gemisch_aus_fracs, m_vorgaben, gv, tab, &mut g_router, &mut g_experten, &mut g_geteilt, nur.as_ref(),
                        )
                    })
                    .collect(),
            };
            if zeitspur {
                zeit[7] += vor_block.elapsed().as_micros();
            }
            let versatz = Gemischversatz::neu(mischer.matrizen(), router.len(), hs, *is, n, geteilt.as_deref());
            let kn = vg.aufmerksamkeit.kennung;
            // 3. Torblock vor dem Gemisch rueckwaerts je Folge und Position.
            //    Ueber den Fadenpool verteilt (je Position unabhaengig).
            let flach: Vec<(usize, usize)> = egs_je.iter().enumerate().flat_map(|(k, egs)| (0..egs.len()).map(move |p| (k, p))).collect();
            let alle = integer_llm_kernels::fadenpool::verteilen(flach.len(), integer_llm_kernels::fadenpool::faeden(), |i| {
                let (k, p) = flach[i];
                let eg = &egs_je[k][p];
                let d_ein2: Vec<i32> = eingaenge_mlp[i].iter().map(|&d| begrenze(rescale_i64(i64::from(d), m_vorgaben.act_frac, G_FRAC))).collect();
                let dx_tb = m.torblock_rueckwaerts(&ve.vor_gemisch, &spur2_je[k][p], &d_ein2, Some(&eg.dt), G_FRAC);
                eg.dx.iter().zip(&dx_tb).map(|(&a, &b)| begrenze(i64::from(a) + i64::from(b))).collect::<Vec<i32>>()
            });
            let mut alle = alle.into_iter();
            let dx_mitten_je: Vec<Vec<Vec<i32>>> = egs_je.iter().map(|egs| alle.by_ref().take(egs.len()).collect()).collect();
            messe(3, &mut uhr, &mut zeit);
            // 4. Die Mischerhaelften der Gruppe rueckwaerts (Zustand auf einmal).
            let mit_eingang = i > 0 || eingangsgradient.is_some();
            let (dx_ein_je, dx_rest_je, mischer_gradienten) = mischerhaelften_rueckwaerts(m, *e, haelften, &dx_mitten_je, a_vorgaben, mit_eingang, mit_mischer);
            for (k, (dx_ein, dx_rest)) in dx_ein_je.into_iter().zip(dx_rest_je).enumerate() {
                if i == 0 && eingangsgradient.is_some() {
                    rest_unten[k] = dx_rest;
                }
                if spur && g_nr == 0 && k == 0 {
                    let betrag = |v: &[Vec<i32>]| -> (i64, i64) {
                        let alle: Vec<i64> = v.iter().flatten().map(|&x| i64::from(x).abs()).collect();
                        (alle.iter().copied().max().unwrap_or(0), alle.iter().sum::<i64>() / alle.len().max(1) as i64)
                    };
                    let (dm_max, dm_mittel) = betrag(&dx_mitten_je[0]);
                    let (de_max, de_mittel) = dx_ein.as_deref().map_or((0, 0), betrag);
                    eprintln!("[V2] Ebene {e}: dx_mitte hoechstens {dm_max}, im Mittel {dm_mittel}; dx Eingang hoechstens {de_max}, im Mittel {de_mittel} (auf 2^{G_FRAC})");
                }
                if let Some(d) = dx_ein {
                    dxs[k] = d;
                }
            }
            messe(4, &mut uhr, &mut zeit);
            // Die Mischergradienten der Gruppe, ungekappt in die Sammlung.
            if mit_mischer {
                let kennungen: Vec<Matrixkennung> = (0..mischer.matrizen().len()).map(|nr| mischer.kennung(nr)).collect();
                for (nr, (mm, gg)) in mischer.matrizen_mut().iter_mut().zip(mischer_gradienten).enumerate() {
                    fort.tue_i64_eigen(i, kennungen[nr], mm, gg, Schrittkennung { index_versatz: versatz.mischer[nr], ..kn }, v.lr_nenner);
                }
            }
            // 5. Fortschreibung des Gemischs, einmal je Gruppe; die Summen gehen
            //    als Felder in die Sammlung ueber.
            fort.tue_i64_eigen(i, Matrixkennung::Router, router, g_router, Schrittkennung { index_versatz: versatz.router, ..kn }, v.lr_nenner);
            if let (Some(gsum), Some(gm)) = (g_geteilt, geteilt.as_mut()) {
                for (nr, (mm, gg)) in gm.iter_mut().zip(gsum).enumerate() {
                    fort.tue_i64_eigen(i, Matrixkennung::Geteilt(nr as u8), mm, gg, Schrittkennung { index_versatz: versatz.geteilt[nr], ..kn }, v.lr_nenner);
                }
            }
            for (nummer, drei) in g_experten {
                let mm = experten.get_mut(&nummer).expect("gewaehlt, also vorhanden");
                for (nr, teil) in drei.into_iter().enumerate() {
                    fort.tue_i64_eigen(
                        i,
                        Matrixkennung::Experte(nummer, nr as u8),
                        &mut mm[nr],
                        teil,
                        Schrittkennung { index_versatz: versatz.experte(nummer, nr), ..kn },
                        v.lr_nenner,
                    );
                }
            }
            if sofort {
                halden[i].clear();
            }
            messe(5, &mut uhr, &mut zeit);
        }
        if let Some(ab) = eingangsgradient.as_deref_mut() {
            for (dx, rest) in dxs.into_iter().zip(rest_unten) {
                ab.push([dx, rest]);
            }
        }
    }
    // Die festen Experten fuer die naechsten Aufrufe behalten: nur mit
    // Expertenfilter und nur die ausserhalb davon (die lernenden aendern sich).
    if gew.feste_halden.len() < halden.len() {
        gew.feste_halden.resize_with(halden.len(), Expertenhalde::new);
    }
    for (i, halde) in halden.into_iter().enumerate() {
        if let Some(nur) = gew.nur(i) {
            for (nr, q) in halde {
                if !nur.contains(&nr) {
                    gew.feste_halden[i].entry(nr).or_insert(q);
                }
            }
        }
    }
    if zeitspur {
        let ms = |i: usize| zeit[i] / 1000;
        eprintln!(
            "[V2 Zeit] Mischergewichte {} ms | Mischer vorwaerts {} ms | Gemisch vorwaerts {} ms (Block {}) | Kopf {} ms | Gemisch rueckwaerts {} ms (Block {}) | Mischer rueckwaerts {} ms | Fortschreibung {} ms",
            ms(8), ms(0), ms(1), ms(6), ms(2), ms(3), ms(7), ms(4), ms(5)
        );
        let tz: Vec<u64> = MISCHER_TEILZEIT.iter().map(|z| z.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000).collect();
        eprintln!("[V2 Zeit] Mischer vorwaerts davon: Torblock {} ms | Achtsamkeit {} ms | Zustandsschicht {} ms", tz[0], tz[1], tz[2]);
        let zz: Vec<u64> = crate::model::ZUSTAND_TEILZEIT.iter().map(|z| z.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000).collect();
        eprintln!("[V2 Zeit] Zustandsschicht davon: Projektionen {} | Faltung {} | Vorbereitung {} | Rekurrenz {} | Ausgangstor {} | Mitschnitt {} | out_proj {} ms", zz[0], zz[1], zz[2], zz[3], zz[4], zz[5], zz[6]);
        let gt: Vec<u64> = GEMISCH_TEILZEIT.iter().map(|z| z.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000).collect();
        eprintln!("[V2 Zeit] Gemischblock vorwaerts davon: Router {} | Halde {} | Experten {} | geteilt {} ms", gt[0], gt[1], gt[2], gt[3]);
        let rt: Vec<u64> = RUECK_TEILZEIT.iter().map(|z| z.swap(0, std::sync::atomic::Ordering::Relaxed) / 1000).collect();
        eprintln!("[V2 Zeit] Mischer rueckwaerts davon: Einspeisen {} | Mischer {} | Torblock {} ms", rt[0], rt[1], rt[2]);
        let [hoch, kerne, runter, addiert, aufrufe] = integer_llm_kernels::ressourcen::beschleunigt::rueckweg::zeit_nehmen();
        if aufrufe > 0 {
            eprintln!(
                "[V2 Zeit] Karte rueckwaerts: {aufrufe} Aufrufe | hinauf {} ms | Kerne {} ms | herunter {} ms | aufaddiert {} ms",
                hoch / 1000, kerne / 1000, runter / 1000, addiert / 1000
            );
        }
    }
    Ok(alle_logits)
}

/// **Stufe V1a des Trainings der Bauart mit vier Stroemen**: das Gemisch der
/// letzten Ebene (Router, gewaehlte Experten, geteilter Experte) lernt; alles
/// davor rechnet die Inferenz, der Mischer der letzten Ebene und alle
/// Torbloecke bleiben fest.
///
/// Je Folge und Position: bis vor das letzte Gemisch
/// ([`IntegerModel::vierstrom_bis_zum_letzten_gemisch`]), Torblock vor dem
/// Gemisch mit Spur, [`gemischblock_vorwaerts`] aus den Mastern, Einspeisen,
/// Kopf rueckwaerts ([`IntegerModel::vierstrom_kopf_gradient`], Ziel ist das
/// naechste Token), Einspeisen rueckwaerts, [`gemischblock_rueckwaerts`] in
/// die Sammler; nach jeder Folge die Fortschreibung wie im Einstromweg.
///
/// `mitten` sind je Folge die Zustaende vor dem Gemisch der letzten Ebene
/// ([`vierstrom_mitten`]); sie haengen nicht an dem, was hier lernt, und
/// werden deshalb einmal gerechnet und in jedem Durchgang wiederverwendet.
///
/// Zurueck kommen je Folge die Logits jeder Position (vor dem Schritt dieser
/// Folge), damit ein Aufrufer den Verlust messen kann.
///
/// ⛔️ `gew` muss genau die letzte Ebene tragen (`aus_modell(m, L-1, L)`).
///
/// ⚑ **Der Block akkumuliert auf `gemisch_aus_fracs`**, wie `moe_vorwaerts`
/// der Inferenz bei dieser Bauart, nicht auf `acc_mlp` der Ebenenvorgaben: Die
/// gehoert zum Residualstrom der Einstrombauart (am Zufallsmodell 16 bis 18
/// gegen 20 Bit; 2026-12-18 an einer Zusicherung aufgefallen).
pub fn vierstrom_letztes_gemisch_lernen(
    m: &IntegerModel,
    gew: &mut Shardgewichte,
    v: &Shardvorgaben,
    folgen: &[Vec<usize>],
    mitten: &[Vec<Vec<i16>>],
    fort: &mut Fortschreibung<'_>,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    vierstrom_letzte_ebene_innen(m, gew, v, folgen, None, mitten, fort)
}

/// **Stufe V1b**: wie [`vierstrom_letztes_gemisch_lernen`], dazu lernt der
/// Mischer der letzten Ebene (Aufmerksamkeit: q, k, v, o). `eingaenge` sind je
/// Folge und Position die Eingaenge der letzten Ebene (Abgriff bzw. CPU).
///
/// Vorwaerts: Torblock vor dem Mischer mit Spur, Aufmerksamkeit ueber die Folge
/// mit Spur (`vorwaerts_der_aufmerksamkeit`, Ausgang auf `mischer_aus_fracs`),
/// Einspeisen; ⛔️ das Ergebnis muss gleich dem uebergebenen `x_mitte` sein.
/// Rueckwaerts je Position: Eingang des Gemischs → Torblock vor dem Gemisch →
/// Einspeisen nach dem Mischer → `dL/do`; nach der Folge
/// `gradienten_der_aufmerksamkeit_aus_gradient` und die Fortschreibung.
pub fn vierstrom_letzte_ebene_lernen(
    m: &IntegerModel,
    gew: &mut Shardgewichte,
    v: &Shardvorgaben,
    folgen: &[Vec<usize>],
    eingaenge: &[Vec<Vec<i16>>],
    mitten: &[Vec<Vec<i16>>],
    fort: &mut Fortschreibung<'_>,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    vierstrom_letzte_ebene_innen(m, gew, v, folgen, Some(eingaenge), mitten, fort)
}

#[allow(clippy::too_many_arguments)]
fn vierstrom_letzte_ebene_innen(
    m: &IntegerModel,
    gew: &mut Shardgewichte,
    v: &Shardvorgaben,
    folgen: &[Vec<usize>],
    eingaenge: Option<&[Vec<Vec<i16>>]>,
    mitten: &[Vec<Vec<i16>>],
    fort: &mut Fortschreibung<'_>,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    let nur_messen = matches!(fort, Fortschreibung::Messen);
    use integer_llm_kernels::fixed_point::rescale_i64;
    use integer_llm_kernels::trainingsschritt::{begrenze, Gemischvorgaben};
    use integer_llm_kernels::vierstrom_rueckweg::einspeisen_rueckwaerts;
    const G_FRAC: u8 = VIERSTROM_G_FRAC;
    const LOGIT_FRAC: u8 = 16;
    const PROB_FRAC: u8 = 24;
    let vs = m.vierstrom.as_deref().ok_or(Shardfehler::ArtPasstNicht { ebene: 0 })?;
    let e = m.num_layers - 1;
    if gew.von != e || gew.bis != m.num_layers {
        return Err(Shardfehler::BereichUngueltig { von: gew.von, bis: gew.bis, ebenen: m.num_layers });
    }
    let form = gew.form;
    let ebene = &m.layers[e];
    let Feedforward::Moe(moe) = &ebene.ffn else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    let ve = &vs.ebenen[e];
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let n = moe.experts.len();
    let vg = vorgaben_der_ebene(m, &ebene.scales, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, Gewichtsform::Int8);
    let (a_vorgaben, m_vorgaben) = vg.bloecke();
    let acc_mlp = &ve.gemisch_aus_fracs;
    if let Some(eg) = eingaenge {
        // Der Mischer liest `ein` auf der Skala, die die Aufmerksamkeit erwartet.
        if eg.len() != folgen.len() || a_vorgaben.act_frac != ve.vor_mischer.aus_frac || !matches!(ebene.mischer, crate::model::Mischer::Achtsamkeit(_)) {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        }
    }
    let m_bus = m_vorgaben.aus_frac;
    let gv = Gemischvorgaben { anzahl_experten: n, gewicht_frac: m.config.prob_frac_bits, logit_zusatz_bits: 6 };
    let grad_lut = silu_grad_aus_lut(&m.silu_lut);
    let tab = Ebenentabellen { cos: &m.cos_lut, sin: &m.sin_lut, exp: &m.exp_lut, rsqrt: &m.rsqrt_lut, silu: &m.silu_lut, silu_grad: &grad_lut };
    let exp_shift = moe.router_frac.saturating_sub(m.config.exp_input_frac);
    let t_frac = m.sigmoid_aus_frac - 1;
    let mut alle_logits = Vec::with_capacity(folgen.len());
    if mitten.len() != folgen.len() {
        return Err(Shardfehler::GradientPasstNicht { erwartet: folgen.len(), bekommen: mitten.len() });
    }
    for (f_nr, (folge, mitte_der_folge)) in folgen.iter().zip(mitten).enumerate() {
        let Ebenenstand::Gemisch { mischer, router, geteilt, experten } = &mut gew.master[0] else {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        };
        let (rw, rs) = gewicht_aus_master(router, hs, MASTER_FRAC);
        let geteilt_gew = geteilter_experte_gewichte(moe, geteilt.as_deref(), hs);
        let mut g_router: Vec<i64> = vec![0; router.len()];
        let mut g_experten: std::collections::BTreeMap<u16, [Vec<i64>; 3]> = std::collections::BTreeMap::new();
        let mut g_geteilt: Option<[Vec<i64>; 4]> = geteilt
            .as_deref()
            .map(|gm| [vec![0i64; gm[0].len()], vec![0i64; gm[1].len()], vec![0i64; gm[2].len()], vec![0i64; gm[3].len()]]);
        let mut logits_der_folge = Vec::with_capacity(folge.len().saturating_sub(1));
        // Die Master stehen innerhalb einer Folge still (fortgeschrieben wird
        // danach).
        let mut halde = Expertenhalde::new();
        // V1b: der Mischer vorwaerts mit Spur ueber die ganze Folge.
        let n_pos = folge.len().saturating_sub(1);
        let mischerteil = match (eingaenge, &*mischer) {
            (Some(eg), Mischerstand::Achtsamkeit(aufmerksamkeit)) => {
                let eingang = &eg[f_nr];
                let mut eins = Vec::with_capacity(n_pos);
                let mut t1s = Vec::with_capacity(n_pos);
                for x in eingang.iter().take(n_pos) {
                    let (ein, t1, _) = m.torblock_mit_spur(&ve.vor_mischer, x);
                    eins.push(ein);
                    t1s.push(t1.ok_or(Shardfehler::ArtPasstNicht { ebene: e })?);
                }
                let a_breiten = [hs, hs, hs, m.num_heads * m.head_dim];
                let a_umgerechnet: Vec<(Vec<i8>, Vec<u8>)> = (0..4)
                    .map(|n| gewicht_wie_quelle(achtsamkeitstensor(ebene, n), &aufmerksamkeit[n], a_breiten[n], form.fuer(achtsamkeitstensor(ebene, n))))
                    .collect();
                let a_spur = {
                    let a_gew = integer_llm_kernels::trainingsschritt::Aufmerksamkeitsgewichte {
                        q: &a_umgerechnet[0].0,
                        q_skalen: &a_umgerechnet[0].1,
                        k: &a_umgerechnet[1].0,
                        k_skalen: &a_umgerechnet[1].1,
                        v: &a_umgerechnet[2].0,
                        v_skalen: &a_umgerechnet[2].1,
                        o: &a_umgerechnet[3].0,
                        o_skalen: &a_umgerechnet[3].1,
                        drehung: crate::trainingsschleife::achtsamkeitsdrehungen(ebene),
                    };
                    integer_llm_kernels::trainingsschritt::vorwaerts_der_aufmerksamkeit(
                        a_gew,
                        &eins,
                        vorspannungen_der_ebene(ebene),
                        &m.cos_lut,
                        &m.sin_lut,
                        &m.exp_lut,
                        Some(&ve.mischer_aus_fracs),
                        crate::trainingsschleife::qk_vorgaben_der_ebene(m, e),
                        crate::trainingsschleife::tor_vorgaben(m),
                        a_vorgaben,
                    )
                };
                // ⚑ Der Zustand vor dem Gemisch aus dem eigenen Vorwaertsweg:
                // Ab dem zweiten Schritt hat der Mischer gelernt, und der
                // Abgriff (aus den Gewichten vor dem Training) gilt nicht mehr.
                // Vor dem ersten Schritt sind beide gleich (die Probe
                // `die_letzte_ebene_lernt` haelt das fest).
                let eigene: Vec<Vec<i16>> = (0..n_pos)
                    .map(|p| {
                        integer_llm_kernels::vierstrom::einspeisen(
                            &eingang[p], &ve.vor_mischer.ein_fracs, &t1s[p], t_frac, &a_spur.y[p], &ve.mischer_aus_fracs, &ve.vor_gemisch.ein_fracs,
                        )
                    })
                    .collect();
                Some((eins, t1s, a_umgerechnet, a_spur, Vec::<Vec<i32>>::with_capacity(n_pos), eigene))
            }
            _ => None,
        };
        let mut mischerteil = mischerteil;
        let eigene_mitten: Option<Vec<Vec<i16>>> = mischerteil.as_mut().map(|(.., eigene)| std::mem::take(eigene));
        let mitte_der_folge: &[Vec<i16>] = eigene_mitten.as_deref().unwrap_or(mitte_der_folge);
        for pos in 0..folge.len().saturating_sub(1) {
            let x_mitte = &mitte_der_folge[pos];
            let (ein2, t2, spur2) = m.torblock_mit_spur(&ve.vor_gemisch, x_mitte);
            let t2 = t2.ok_or(Shardfehler::ArtPasstNicht { ebene: e })?;
            let (block, teil) =
                gemischblock_vorwaerts(m, moe, &ein2, (&rw, &rs), experten, &mut halde, geteilt_gew.as_ref(), m_vorgaben, acc_mlp, tab, exp_shift, form, None);
            let x_neu = integer_llm_kernels::vierstrom::einspeisen(
                x_mitte, &ve.vor_gemisch.ein_fracs, &t2, t_frac, &block, &ve.gemisch_aus_fracs, &vs.schluss.ein_fracs,
            );
            let (logits, dx) = m.vierstrom_kopf_gradient(&x_neu, folge[pos + 1], LOGIT_FRAC, PROB_FRAC, G_FRAC);
            logits_der_folge.push(logits);
            if nur_messen {
                continue;
            }
            let eg = einspeisen_rueckwaerts(&dx, &t2, t_frac, &block, &ve.gemisch_aus_fracs);
            let g_block: Vec<i32> = eg.d_aus.iter().map(|&d| begrenze(rescale_i64(i64::from(d), G_FRAC, m_bus))).collect();
            let eingang_mlp = gemischblock_rueckwaerts(
                m, moe, experten, &mut halde, form, &g_block, &ein2, &teil, (&rw, &rs), geteilt_gew.as_ref(), acc_mlp, m_vorgaben, gv,
                tab, &mut g_router, &mut g_experten, &mut g_geteilt, None,
            );
            if let Some((_, t1s, _, a_spur, g_attn, _)) = mischerteil.as_mut() {
                // Eingang des Gemischs → Torblock vor dem Gemisch → plus die
                // Identitaet des Einspeisens → Einspeisen nach dem Mischer.
                let d_ein2: Vec<i32> = eingang_mlp.iter().map(|&d| begrenze(rescale_i64(i64::from(d), m_vorgaben.act_frac, G_FRAC))).collect();
                let dx_tb = m.torblock_rueckwaerts(&ve.vor_gemisch, &spur2, &d_ein2, Some(&eg.dt), G_FRAC);
                let dx_mitte: Vec<i32> = eg.dx.iter().zip(&dx_tb).map(|(&a, &b)| begrenze(i64::from(a) + i64::from(b))).collect();
                let eg1 = einspeisen_rueckwaerts(&dx_mitte, &t1s[pos], t_frac, &a_spur.y[pos], &ve.mischer_aus_fracs);
                // Bus des Mischers = G_FRAC, wie in `mischerhaelfte_rueckwaerts`.
                g_attn.push(eg1.d_aus);
            }
        }
        alle_logits.push(logits_der_folge);
        if nur_messen {
            continue;
        }
        // V1b: der Rueckweg der Aufmerksamkeit ueber die Folge.
        let mischer_gradienten: Option<Vec<Vec<i64>>> = match mischerteil {
            Some((eins, _, a_umgerechnet, a_spur, g_attn, _)) => {
                let a_gew = integer_llm_kernels::trainingsschritt::Aufmerksamkeitsgewichte {
                    q: &a_umgerechnet[0].0,
                    q_skalen: &a_umgerechnet[0].1,
                    k: &a_umgerechnet[1].0,
                    k_skalen: &a_umgerechnet[1].1,
                    v: &a_umgerechnet[2].0,
                    v_skalen: &a_umgerechnet[2].1,
                    o: &a_umgerechnet[3].0,
                    o_skalen: &a_umgerechnet[3].1,
                    drehung: crate::trainingsschleife::achtsamkeitsdrehungen(ebene),
                };
                // Ungekappt (die Gruppe mit einer Folge), wie V2 ueber die
                // Gruppe: je Folge exakt addiert dieselbe ganze Zahl.
                let a_grad = integer_llm_kernels::trainingsschritt::gradienten_der_aufmerksamkeit_gruppe(
                    &[g_attn.as_slice()],
                    &[eins.as_slice()],
                    &[&a_spur],
                    a_gew,
                    &m.cos_lut,
                    &m.sin_lut,
                    crate::trainingsschleife::qk_vorgaben_der_ebene(m, e),
                    crate::trainingsschleife::tor_vorgaben(m),
                    integer_llm_kernels::trainingsschritt::Aufmerksamkeitsvorgaben { aus_frac: G_FRAC, ..a_vorgaben },
                    a_vorgaben.act_frac,
                    true,
                );
                Some(vec![a_grad.q, a_grad.k, a_grad.v, a_grad.o])
            }
            None => None,
        };
        // Fortschreibung wie am Ende von `gemisch_rueckwaerts`; der Mischer
        // nur in V1b.
        let versatz = Gemischversatz::neu(mischer.matrizen(), router.len(), hs, is, n, geteilt.as_deref());
        let kn = vg.aufmerksamkeit.kennung;
        if let Some(mg) = &mischer_gradienten {
            let kennungen: Vec<Matrixkennung> = (0..mischer.matrizen().len()).map(|nr| mischer.kennung(nr)).collect();
            for (nr, (mm, gg)) in mischer.matrizen_mut().iter_mut().zip(mg).enumerate() {
                fort.tue_i64(0, kennungen[nr], mm, gg, Schrittkennung { index_versatz: versatz.mischer[nr], ..kn }, v.lr_nenner);
            }
        }
        // Ungekappt in die Sammlung (wie V2 je Gruppe; je Folge exakt addiert
        // dieselbe ganze Zahl).
        fort.tue_i64(0, Matrixkennung::Router, router, &g_router, Schrittkennung { index_versatz: versatz.router, ..kn }, v.lr_nenner);
        if let (Some(gsum), Some(gm)) = (&g_geteilt, geteilt.as_mut()) {
            for (nr, (mm, gg)) in gm.iter_mut().zip(gsum.iter()).enumerate() {
                fort.tue_i64(0, Matrixkennung::Geteilt(nr as u8), mm, gg, Schrittkennung { index_versatz: versatz.geteilt[nr], ..kn }, v.lr_nenner);
            }
        }
        for (nummer, drei) in &g_experten {
            let mm = experten.get_mut(nummer).expect("gewaehlt, also vorhanden");
            for (nr, teil) in drei.iter().enumerate() {
                fort.tue_i64(
                    0,
                    Matrixkennung::Experte(*nummer, nr as u8),
                    &mut mm[nr],
                    teil,
                    Schrittkennung { index_versatz: versatz.experte(*nummer, nr), ..kn },
                    v.lr_nenner,
                );
            }
        }
    }
    Ok(alle_logits)
}

type Quantisiert = (Vec<i8>, Vec<u8>);

/// Der Abstand der gehaltenen Zustaende im Rueckwaertspass der Rekurrenz.
///
/// ⚑ **Aendert keine Zahl**, nur Speicher und Zeit (Probe
/// `der_abstand_aendert_keine_zahl`). Sechzehn halten bei 128 x 128 je Kopf
/// rund 2 MiB je Kopf und Abschnitt und rechnen jeden Zustand einmal neu.
const ZUSTAND_ABSTAND: usize = 16;

/// **Die Zustandsschicht einer Ebene mit den Gewichten aus ihren Mastern.**
///
/// Was nicht trainiert wird (Gamma der Norm, `dt_bias`, `exp_A`, die
/// Skalen), kommt aus dem Modell; die Drehungen ebenso, denn sie sind eine
/// Festlegung des Artefakts und kein Gewicht.
fn zustandsschicht_aus_mastern(
    zs: &crate::model::Zustandsschicht,
    z: &[Vec<Master>; 6],
    form: Formregel,
    feste: &[Option<Festmatrix>],
) -> crate::model::Zustandsschicht {
    // ⚑ **Ternaer nur, was auch ein ternaeres Artefakt ternaer traegt**:
    //   `in_proj_qkv`, `in_proj_z`, `out_proj`. `in_proj_a` und `in_proj_b`
    //   (eine Zeile je Wertkopf, sie bestimmen Zerfall und Schreibstaerke)
    //   und die Faltung bleiben int8, wie beim gepackten 27B.
    //
    // ⚑ **`out_proj` folgt dem Artefakt** (L13, 2026-10-05): ternaer nur,
    //   wenn es dort ternaer steht (ein Import wie das 27B), sonst int8,
    //   auch in einem ternaeren Bereich. Gemessen am 35B, Ebenen 36 bis 39,
    //   je vier Durchgaenge: nur `out_proj` ternaer bewegt laesst die
    //   Haltemenge von 35,0 auf 410 entgleisen; `in_proj_qkv` und
    //   `in_proj_z` ternaer lernen (35,0 auf 27,25, Rauschnullpunkt −0,22 %).
    //   📌 Nicht, weil eine ternaere Ausgangsprojektion nicht ginge: Das
    //   gedrehte 27B traegt sie, nach langem Training in einer gedrehten
    //   Basis. Ungedreht und mit kurzem Straight-Through ab int8 traegt sie
    //   hier nicht. Mit der eigenen Drehung (T4) ist das neu zu messen.
    //   ⚠️ Wer aus einem solchen Stand ein Artefakt schreibt, schreibt
    //   `out_proj` int8.
    // `feste`: die Stellen 0 bis 5 einer Zustandsschicht mit dichtem Block
    // (R10 a), sonst leer.
    let neu = |n: usize, t: &crate::model::QTensor, mm: &[Master], f: Gewichtsform| -> crate::model::QTensor {
        let (w, s) = gewicht_oder_fest(fest_an(feste, n), mm, |mm| gewicht_wie_quelle(t, mm, t.cols(), f)).into_owned();
        crate::model::QTensor {
            data: std::sync::Arc::new(crate::model::Gewichtsdaten::Speicher(w)),
            shape: t.shape.clone(),
            shifts: s,
            drehung: t.drehung.clone(),
            karte: Default::default(),
        }
    };
    let f = zustandsformen(zs, form);
    crate::model::Zustandsschicht {
        in_proj_qkv: neu(0, &zs.in_proj_qkv, &z[0], f[0]),
        in_proj_z: neu(1, &zs.in_proj_z, &z[1], f[1]),
        in_proj_b: neu(2, &zs.in_proj_b, &z[2], f[2]),
        in_proj_a: neu(3, &zs.in_proj_a, &z[3], f[3]),
        out_proj: neu(4, &zs.out_proj, &z[4], f[4]),
        conv1d: neu(5, &zs.conv1d, &z[5], f[5]),
        exp_a: zs.exp_a.clone(),
        dt_bias: zs.dt_bias.clone(),
        norm_gamma: zs.norm_gamma.clone(),
        skalen: zs.skalen.clone(),
    }
}

/// **Die Gewichte des geteilten Experten aus seinen Mastern**: Gate, Up,
/// Down und die Torzeile, mit den Angaben des Modells dazu.
fn geteilter_experte_gewichte<'a>(
    moe: &'a crate::model::MoeLayer,
    geteilt: Option<&[Vec<Master>; 4]>,
    hs: usize,
) -> Option<(&'a crate::model::GeteilterExperte, [Quantisiert; 4])> {
    let ge = moe.geteilter_experte.as_ref()?;
    let gm = geteilt?;
    Some((
        ge,
        [
            gewicht_aus_master(&gm[0], hs, MASTER_FRAC),
            gewicht_aus_master(&gm[1], hs, MASTER_FRAC),
            gewicht_aus_master(&gm[2], ge.zwischen, MASTER_FRAC),
            gewicht_aus_master(&gm[3], hs, MASTER_FRAC),
        ],
    ))
}

/// **Rueckwaerts durch `block = gemischt + rshift(geteilt · s, f)`**, ohne
/// den Gemischanteil (der bekommt `g` unveraendert).
///
/// `g` liegt auf dem Bus des Blocks, `geteilt` je Kanal auf `acc`, `s` auf
/// `f` Bruchstellen. Zurueck kommen der Gradient nach dem MLP des geteilten
/// Experten (`g · s`, auf dem Bus) und der nach seinem rohen Tor
/// (`Σ g · geteilt · s · (1 − s)`, eine Zahl auf dem Bus).
///
/// ⚑ **Die Summe in `i128`**: `g · geteilt` erreicht 2^46, ueber alle
/// Kanaele summiert und mit `s` multipliziert waere `i64` zu klein.
fn torzweig_rueckwaerts(g: &[i32], geteilt: &[i16], s: i64, f: u8, acc: &[u8]) -> (Vec<i32>, i32) {
    use integer_llm_kernels::fixed_point::{rshift_round_i128, rshift_round_i64};
    use integer_llm_kernels::trainingsschritt::begrenze;
    assert_eq!(g.len(), geteilt.len(), "Torzweig: Gradient und Ausgabe verschieden lang");
    assert_eq!(g.len(), acc.len(), "Torzweig: eine Skala je Kanal");
    let g_mlp: Vec<i32> = g.iter().map(|x| begrenze(rshift_round_i64(i64::from(*x) * s, f))).collect();
    let mut summe: i128 = 0;
    for ((x, y), a) in g.iter().zip(geteilt).zip(acc) {
        summe += i128::from(rshift_round_i64(i64::from(*x) * i64::from(*y), *a));
    }
    let t2 = rshift_round_i128(summe * i128::from(s), u32::from(f));
    let t3 = rshift_round_i128(t2 * i128::from((1i64 << f) - s), u32::from(f));
    (g_mlp, t3.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32)
}

/// Klemmt einen `i64` auf `i16`.
///
/// ⚑ **Gesättigt statt umlaufend**, wie überall in diesem Projekt: Ein
/// umgelaufener Residualstrom wechselt das Vorzeichen, und die Ebene
/// rechnet ab da etwas anderes.
fn klemme_i16(v: i64) -> i16 {
    v.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
}

/// Wo die Matrizen einer Gemischebene im Würfelraum liegen.
///
/// # ⚑ Der Versatz ist Protokoll, nicht Buchhaltung
///
/// Der Würfel des stochastischen Rundens ist eine reine Funktion aus
/// `(ebene, schritt, index)`, und `index` zählt **innerhalb der Ebene**.
/// Die Aufteilung dieses Raums entscheidet also mit, welches Gewicht
/// aufgerundet wird. Zwei Rechner, die sie verschieden vornehmen,
/// bekommen verschiedene Δm bei gleicher Rechnung.
///
/// ```text
/// [0, a)                          Q, K, V, O
/// [a, a + hs·n)                   Router
/// [a + hs·n + i·3·hs·is, ...)     Experte i: Gate, Up, Down
/// ```
///
/// ⚑ **Der Versatz eines Experten hängt an seiner NUMMER**, nicht an der
/// Reihenfolge, in der er gewählt wurde. Sonst würfelte derselbe Experte
/// verschieden, je nachdem, an welcher Position er zuerst drankam, und
/// zwei Shards mit anderer Positionsverteilung liefen auseinander.
///
/// ⚑ **Und der Router steht VOR den Experten, nicht dahinter.** Die
/// Zahl der Experten ist fest, die der gewählten nicht; ein Router
/// hinter den gewählten Experten läge bei jedem Schritt woanders.
struct Gemischversatz {
    /// Je Matrix des Mischers (Achtsamkeit oder Zustandsschicht).
    mischer: Vec<u64>,
    router: u64,
    experten_basis: u64,
    je_experte: u64,
    je_matrix: u64,
    /// Gate, Up, Down und Tor des geteilten Experten, hinter allen
    /// Experten; ohne ihn null und ungenutzt.
    geteilt: [u64; 4],
}

impl Gemischversatz {
    /// ⛔️ **Fund 518 (2026-10-02): die Bereiche aus den wirklichen Laengen.**
    ///
    /// Hier stand eine Formel mit `Q = hs × hs` und dem Vermerk „hier zaehlt
    /// nur, dass die Bereiche sich nicht ueberlappen“. Bei den Qwen3-Gemischen
    /// ist `num_heads · head_dim` aber nicht `hidden` (35B: 4 096 gegen
    /// 2 048), und mit dem Tor hat Q noch einmal doppelt so viele Zeilen: Die
    /// Wuerfelbereiche von Q, K, V und O ueberlappten, und das stochastische
    /// Runden war zwischen ihnen korreliert. Jetzt wird fortgezaehlt wie im
    /// dichten Weg. Der Router steht weiter vor den Experten, der geteilte
    /// Experte hinter ihnen: Beide Bereiche haengen nicht daran, welche
    /// Experten gewaehlt werden.
    fn neu(
        mischer: &[Vec<Master>],
        router: usize,
        hs: usize,
        is: usize,
        anzahl_experten: usize,
        geteilt: Option<&[Vec<Master>; 4]>,
    ) -> Self {
        let mut a = Vec::with_capacity(mischer.len());
        let mut p = 0u64;
        for m in mischer {
            a.push(p);
            p += m.len() as u64;
        }
        let router_ab = p;
        p += router as u64;
        let experten_basis = p;
        let je_experte = (hs * is * 3) as u64;
        p += je_experte * anzahl_experten as u64;
        let mut g = [0u64; 4];
        if let Some(gm) = geteilt {
            for (n, m) in gm.iter().enumerate() {
                g[n] = p;
                p += m.len() as u64;
            }
        }
        Self { mischer: a, router: router_ab, experten_basis, je_experte, je_matrix: (hs * is) as u64, geteilt: g }
    }

    fn experte(&self, nummer: u16, matrix: usize) -> u64 {
        self.experten_basis
            + u64::from(nummer) * self.je_experte
            + matrix as u64 * self.je_matrix
    }
}

/// Der Rückwärtslauf eines Shards: Gradienten, Schritt, Weitergabe.
///
/// `g_aus` ist `dL/dZ` am **Ausgang** des Bereichs, je Position; bei
/// Shard *j* ist das, was Shard *j+1* als `eingang` zurückgab.
///
/// ⚑ **Die Ebenen laufen rückwärts**, von `bis−1` bis `von`, und der
/// Gradient wandert dabei durch: Was eine Ebene als `eingang` liefert,
/// ist der Ausgangsgradient der Ebene davor.
pub fn rueckwaerts(
    m: &IntegerModel,
    gew_stand: &mut Shardgewichte,
    v: &Shardvorgaben,
    mitschnitt: &Shardmitschnitt,
    g_aus: &[Vec<i32>],
) -> Result<Shardergebnis, Shardfehler> {
    rueckwaerts_mit(m, gew_stand, v, mitschnitt, g_aus, &mut Fortschreibung::Sofort)
}

/// Was ein angewandter Sammelschritt bewegt hat.
#[derive(Debug, Clone)]
pub struct Sammelergebnis {
    /// Abdruck über die Deltas, in kanonischer Reihenfolge.
    pub delta_commitment: String,
    /// Abdruck über den neuen Gewichtsstand.
    pub abdruck: String,
    /// Wie viele Master sich bewegt haben.
    pub bewegte_gewichte: usize,
    /// Wie viele Master insgesamt gehalten werden.
    pub gewichte_gesamt: usize,
    /// Welche Ebene die Übertragungsform verlassen hat, falls eine.
    pub aus_der_form: Option<usize>,
    /// Über wie viele Folgen gesammelt wurde.
    pub laeufe: u32,
}

/// Wendet eine [`Sammlung`] an: **ein** Wurf je Gewicht.
///
/// ⚑ **Der Schrittzähler ist der des Segments, nicht der der Folge.**
/// Ein Sammelschritt **ist** ein Schritt; nähme er die Nummer der
/// letzten Folge, hinge der Würfel daran, wie viele Folgen eingingen,
/// und zwei Pods mit gleicher Arbeit, aber anderer Aufteilung liefen
/// auseinander.
/// Welche Matrizen ueberhaupt bewegt werden duerfen.
///
/// # ⚑ Parameterisolierung, die dritte Saeule gegen das Vergessen
///
/// Die Literatur kennt drei Mittel gegen katastrophales Vergessen:
/// **Wiederholung** (mehr alter Text im Korpus), **Regularisierung**
/// (siehe [`zum_anfang_ziehen`]) und **Parameterisolierung**. Die
/// bekannteste Form der dritten ist ein Niedrigrangzusatz, der die
/// urspruenglichen Gewichte gar nicht anfasst; die einfachste ist,
/// **weniger anzufassen**.
///
/// ⚑ **Und die Literatur sagt auch, wo Tatsachen liegen:** ROME und
/// MEMIT bearbeiten die MLP-Bloecke, nicht die Aufmerksamkeit. Die
/// Aufmerksamkeit entscheidet, **worauf** eine Position blickt; der
/// MLP-Block ist der Schluessel-Wert-Speicher.
///
/// 📌 **Ungemessen in diesem Projekt.** Fund 205 hat schon einmal eine
/// Erklaerung aus der Literatur genommen und daraus einen Lauf gemacht,
/// der zwischen ihr und der Alternative nicht trennte. Diese Auswahl
/// ist deshalb **gebaut und standardmaessig aus**; wer sie einschaltet,
/// misst sie gegen einen Lauf ohne sie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Auswahl {
    /// Alles, was `matrizen_veraenderlich` hergibt. Die Vorgabe.
    #[default]
    Alles,
    /// Nur die drei MLP-Matrizen (`gate`, `up`, `down`).
    NurMlp,
    /// ⚑ Nur `down_proj`, die Stelle, die MEMIT bearbeitet.
    NurAbwaerts,
    /// ⚑ **Alles ausser dem Router** (Messwerkzeug fuer L13, 2026-10-02):
    /// Ein ternaerer Lauf ueber vier Ebenen des 35B liess die Zahl der
    /// gewaehlten Experten je Durchgang von rund 150 auf 58 je Ebene fallen
    /// und die Haltemenge entgleisen; die Frage ist, ob der Router daran
    /// schuld ist.
    OhneRouter,
    /// Nur der Mischer: Achtsamkeit oder Zustandsschicht (Messwerkzeug fuer
    /// L13, dieselbe Frage von der anderen Seite).
    NurMischer,
    /// Nur die Zustandsschicht, alle sechs Matrizen.
    NurZustand,
    /// ⚑ **Nur eine Matrix der Aufmerksamkeit** (0 q, 1 k, 2 v, 3 o;
    /// Messwerkzeug 2026-12-18): Ein Schritt auf die Aufmerksamkeit der
    /// letzten Ebene liess die Haltemenge am Modell mit vier Stroemen
    /// entgleisen; welche der vier?
    NurAufmerksamkeit(u8),
    /// Nur deren grosse Projektionen (`in_proj_qkv`, `in_proj_z`, `out_proj`),
    /// ohne die Torzeilen `in_proj_b`, `in_proj_a` und ohne die Faltung.
    NurZustandsprojektionen,
    /// ⚑ **Nur `in_proj_qkv` und `in_proj_z`** (Messwerkzeug fuer L13,
    /// 2026-10-05): die beiden Projektionen, deren Gradient durch die
    /// Ableitung einer SiLU-Tabelle laeuft (Faltung mit SiLU, Tor
    /// `silu(z)`). Fund 519 zeigt diese Ableitung als Kamm.
    NurEingangsprojektionen,
    /// ⚑ **Nur `out_proj`**, die Gegenseite: Sein Gradient ist Eingang mal
    /// Ausgangsgradient, ohne SiLU-Ableitung davor. Entgleist er ternaer
    /// genauso, ist Fund 519 nicht die Ursache.
    NurAusgangsprojektion,
}

impl Auswahl {
    /// Ob eine Matrix bewegt werden darf.
    ///
    /// 📌 **Bei einem Expertengemisch greift nur `Alles`.** Die
    /// Zuordnung von Kennung zu Rolle ist dort eine andere, und sie zu
    /// raten hiesse, die falschen Matrizen einzufrieren. Wer ein
    /// Gemisch damit trainieren will, baut die Zuordnung zuerst.
    pub fn erlaubt(&self, k: Matrixkennung) -> bool {
        match (self, k) {
            (Self::Alles, _) => true,
            (Self::OhneRouter, k) => k != Matrixkennung::Router,
            // 📌 **Auch die Achtsamkeit einer dichten Ebene** (2026-12-25):
            //   Sie traegt die Kennungen `Dicht(0)` bis `Dicht(3)`, und hier
            //   standen nur `Aufmerksamkeit` und `Zustand`. `--auswahl mischer`
            //   lernte deshalb in einem rein dichten Modell nichts (sparrow,
            //   acht Ebenen, zwei Durchgaenge: 0 Gewichte bewegt) und in einem
            //   kleinen Hybriden nur die Zustandsschichten.
            (Self::NurMischer, k) => {
                matches!(k, Matrixkennung::Aufmerksamkeit(_) | Matrixkennung::Zustand(_) | Matrixkennung::Dicht(0..=3))
            }
            (Self::NurZustand, k) => matches!(k, Matrixkennung::Zustand(_)),
            // Dasselbe fuer eine Matrix der Achtsamkeit (2026-12-25).
            (Self::NurAufmerksamkeit(n), k) => k == Matrixkennung::Aufmerksamkeit(*n) || (*n < 4 && k == Matrixkennung::Dicht(*n)),
            (Self::NurZustandsprojektionen, k) => matches!(k, Matrixkennung::Zustand(0 | 1 | 4)),
            (Self::NurEingangsprojektionen, k) => matches!(k, Matrixkennung::Zustand(0 | 1)),
            (Self::NurAusgangsprojektion, k) => k == Matrixkennung::Zustand(4),
            // Dicht: 0 bis 3 Aufmerksamkeit (q, k, v, o), 4 gate,
            // 5 up, 6 down. Dieselbe Reihenfolge wie in
            // `breiten_der_ebene`.
            (Self::NurMlp, Matrixkennung::Dicht(n)) => n >= 4,
            (Self::NurAbwaerts, Matrixkennung::Dicht(n)) => n == 6,
            // ⚑ **Und dasselbe fuer ein Expertengemisch** (2026-09-08
            // nachgetragen). Beim Gemisch **sind** die Experten der
            // MLP-Teil; die Aufmerksamkeit ist die Aufmerksamkeit, und
            // der Router gehoert zu ihr und nicht zum Speicher: Er
            // entscheidet, **wer** rechnet, nicht **was** herauskommt.
            //
            // Die drei Matrizen je Experte stehen in derselben
            // Reihenfolge wie im dichten Block: 0 gate, 1 up, 2 down.
            (Self::NurMlp, Matrixkennung::Experte(_, _)) => true,
            (Self::NurAbwaerts, Matrixkennung::Experte(_, n)) => n == 2,
            // ⚑ **Der geteilte Experte gehoert zum MLP-Teil**, seine drei
            //   Matrizen wie die eines gewaehlten; sein Tor (3) entscheidet
            //   wie der Router nur, wie viel er beitraegt, und bleibt stehen.
            (Self::NurMlp, Matrixkennung::Geteilt(n)) => n < 3,
            (Self::NurAbwaerts, Matrixkennung::Geteilt(n)) => n == 2,
            (Self::NurMlp | Self::NurAbwaerts, _) => false,
        }
    }

    /// Der Name fuer die Ausgabe.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Alles => "alles",
            Self::NurMlp => "nur MLP",
            Self::NurAbwaerts => "nur down_proj",
            Self::OhneRouter => "alles ausser dem Router",
            Self::NurMischer => "nur der Mischer",
            Self::NurZustand => "nur die Zustandsschicht",
            Self::NurZustandsprojektionen => "nur die Projektionen der Zustandsschicht",
            Self::NurEingangsprojektionen => "nur in_proj_qkv und in_proj_z",
            Self::NurAusgangsprojektion => "nur out_proj",
            Self::NurAufmerksamkeit(n) => ["nur q_proj", "nur k_proj", "nur v_proj", "nur o_proj"][(*n as usize).min(3)],
        }
    }
}

/// Zieht die Gewichte um einen Bruchteil zum Ausgangsstand zurueck.
///
/// # ⚑ Warum das hier hingehoert, und warum es fast nichts kostet
///
/// **Der bindende Engpass des Trainings ist nicht der Optimierer,
/// sondern das Vergessen.** Sieben Messlaeufe am 2026-09-08 haben
/// sechs Verfahren verglichen; die Zieltatsache stieg in allen, und in
/// allen erodierte das allgemeine Wissen mit. Die Literatur kennt drei
/// Mittel dagegen (Wiederholung, Regularisierung, Parameterisolierung),
/// und keines davon war eingebaut.
///
/// ⚑ **Der Ausgangsstand liegt bereits im Speicher.** `Shardgewichte`
/// haelt ihn fuer das Δ-Commitment; ein Zug zurueck ist damit
/// **eine Subtraktion und eine Schiebeoperation**, kein neuer Zustand.
///
/// ```text
/// master += (anfang − master) >> staerke
/// ```
///
/// **Was das tut, und warum es das Richtige tut:** Ein Gewicht, das der
/// Gradient stetig in dieselbe Richtung schiebt, waechst schneller, als
/// der Zug es zurueckholt; eines, das nur durch Rauschen oder
/// Nebenwirkung verschoben wurde, wandert zurueck. **Der Zug
/// unterscheidet nicht nach Bedeutung, sondern nach Beharrlichkeit**,
/// und genau das ist der Unterschied zwischen einer gelernten Tatsache
/// und einem Kollateralschaden.
///
/// 📌 **Es ist L2-SP und nicht EWC.** EWC gewichtet den Zug mit der
/// Fisher-Information, also damit, wie **wichtig** ein Gewicht fuer das
/// alte Wissen war; das braeuchte einen zweiten Durchgang ueber alte
/// Daten und eine Groesse, die es hier nicht gibt. Der einfache Zug ist
/// die schwaechere Fassung, und er ist die, die ohne neue Messung
/// auskommt.
///
/// `staerke` ist eine Zweierpotenz: 6 zieht ein Vierundsechzigstel des
/// Abstandes zurueck, 10 ein Tausendstel. ⚑ **Null heisst: gar nicht**,
/// damit ein Aufrufer, der nichts sagt, nichts bekommt.
///
/// **Gibt zurueck**, wie viele Gewichte sich dabei bewegt haben.
pub fn zum_anfang_ziehen(g: &mut Shardgewichte, staerke: u32) -> u64 {
    if staerke == 0 {
        return 0;
    }
    let mut bewegt = 0u64;
    for i in 0..g.master.len() {
        // Stufe 2: auch der aus dem Original gebildete Anfang.
        let alt: Vec<Vec<Master>> = g.anfang[i].matrizen().into_iter().enumerate().map(|(n, m)| g.anfang_der_matrix(i, n, m).into_owned()).collect();
        for (mat, a) in g.master[i].matrizen_veraenderlich().iter_mut().zip(alt.iter()) {
            if mat.len() != a.len() {
                continue;
            }
            for (w, u) in mat.iter_mut().zip(a.iter()) {
                // ⚑ **Die Verschiebung geht auf den Abstand, nicht auf
                // das Gewicht.** Wer `master >> staerke` abzoege, zoege
                // alles gegen null statt zum Ausgangsstand, und das
                // waere kein Anker, sondern ein Schrumpfen.
                let d = (*u as i64) - (*w as i64);
                let zug = d >> staerke;
                if zug != 0 {
                    *w = (*w as i64 + zug).clamp(Master::MIN as i64, Master::MAX as i64) as Master;
                    bewegt += 1;
                }
            }
        }
    }
    bewegt
}

/// Schreibt einen Gewichtsstand als Datei.
///
/// # 📌 Warum es das bis zum 2026-09-08 nicht gab
///
/// Das Messwerkzeug mass vorher, trainierte, mass nachher und **warf
/// alles weg**. „Noch ein paar Durchgaenge" hiess damit: von vorn
/// anfangen. Bei einem Lauf von drei Stunden ist das kein Detail.
///
/// ⚑ **Und es ist kein Ersatz fuer ein Artefakt.** Was hier
/// hinausgeht, sind die **Meister** (i32 mit `MASTER_FRAC`
/// Nachkommabits), nicht die Uebertragungsform. Ein Artefakt daraus zu
/// bauen ist ein eigener Schritt; hier geht es allein darum, einen
/// Lauf fortsetzen zu koennen.
///
/// **Das Format ist absichtlich stumpf:** eine Kopfzeile mit `von`,
/// `bis`, je Ebene die Zahl ihrer festen Matrizen und die Nummern ihrer
/// gewaehlten Experten, dann die Werte als `i32` in nativer Bytefolge.
/// 📌 **Damit ist es NICHT zwischen Maschinen uebertragbar**, und das ist
/// hier richtig: Es dient dem Fortsetzen auf derselben Maschine, und ein
/// Format, das mehr verspricht, waere ein Format, das jemand fuer den
/// Konsens haelt.
///
/// 📌 **Fund 520: Bis `MYLSTAND1` fehlten die Expertennummern.** Ein
/// Gemisch traegt nur die Experten, die sein Router gewaehlt hat, und
/// welche das sind, steht erst nach dem Lauf fest. Geschrieben wurden sie
/// in der Reihenfolge ihrer Nummern, aber ohne die Nummern; ein frischer
/// Stand, der noch keinen Experten traegt, lehnte beim Lesen wegen der
/// Matrixzahl ab, und ein Stand von 11,4 GB war nicht wieder ladbar.
/// `MYLSTAND2` nennt sie; `MYLSTAND1` bleibt lesbar, weil eine dichte
/// Ebene darin vollstaendig beschrieben ist.
pub fn stand_schreiben(g: &Shardgewichte, pfad: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::io::BufWriter::new(std::fs::File::create(pfad)?);
    f.write_all(STANDKENNUNG)?;
    f.write_all(&(g.von as u32).to_ne_bytes())?;
    f.write_all(&(g.bis as u32).to_ne_bytes())?;
    for (i, stand) in g.master.iter().enumerate() {
        let matrizen = stand.matrizen();
        let nummern = stand.expertennummern();
        let feste = feste_von(&g.feste, i);
        f.write_all(&((matrizen.len() - 3 * nummern.len()) as u32).to_ne_bytes())?;
        f.write_all(&(nummern.len() as u32).to_ne_bytes())?;
        for nr in &nummern {
            f.write_all(&nr.to_ne_bytes())?;
        }
        for (n, m) in matrizen.into_iter().enumerate() {
            // Eine feste Matrix (R10 a) steht mit ihrem Master aus dem
            // Original in der Datei, wie ohne diesen Weg.
            let aus_original;
            let m: &[Master] = match fest_an(feste, n) {
                Some(fm) if m.is_empty() => {
                    aus_original = fm.master();
                    &aus_original
                }
                _ => m,
            };
            f.write_all(&(m.len() as u64).to_ne_bytes())?;
            for w in m {
                f.write_all(&w.to_ne_bytes())?;
            }
        }
    }
    f.flush()
}

/// Liest einen Gewichtsstand in einen bestehenden ein.
///
/// ⚑ **Die Form muss passen**, sonst wird abgelehnt statt zurechtgebogen:
/// Ein Stand, der zu einem anderen Ebenenbereich oder einem anderen
/// Modell gehoert, ergaebe stillschweigend Unsinn.
pub fn stand_lesen(g: &mut Shardgewichte, pfad: &std::path::Path) -> Result<(), String> {
    if g.hat_feste() {
        return Err("erst den Stand lesen, dann die Matrizen ohne Master setzen (nur_matrizen_setzen)".into());
    }
    let d = std::fs::read(pfad).map_err(|e| format!("{}: {e}", pfad.display()))?;
    let mut i = 0usize;
    let mut nimm = |n: usize| -> Result<&[u8], String> {
        if i + n > d.len() {
            return Err("die Datei endet zu frueh".to_string());
        }
        let s = &d[i..i + n];
        i += n;
        Ok(s)
    };
    let mit_experten = match nimm(9)? {
        k if k == STANDKENNUNG => true,
        b"MYLSTAND1" => false,
        _ => return Err("das ist kein Gewichtsstand (Kennung fehlt)".into()),
    };
    let von = u32::from_ne_bytes(nimm(4)?.try_into().unwrap()) as usize;
    let bis = u32::from_ne_bytes(nimm(4)?.try_into().unwrap()) as usize;
    if von != g.von || bis != g.bis {
        return Err(format!(
            "der Stand gehoert zu den Ebenen {von} bis {bis}, hier laufen {} bis {}",
            g.von, g.bis
        ));
    }
    for (e, stand) in g.master.iter_mut().enumerate() {
        let feste = u32::from_ne_bytes(nimm(4)?.try_into().unwrap()) as usize;
        let mut nummern = Vec::new();
        if mit_experten {
            let n = u32::from_ne_bytes(nimm(4)?.try_into().unwrap()) as usize;
            for _ in 0..n {
                nummern.push(u16::from_ne_bytes(nimm(2)?.try_into().unwrap()));
            }
        }
        // ⚑ **Die Experten des Standes gelten, nicht die, die schon da
        //   waren.** Ihre Werte kommen gleich aus der Datei; was hier
        //   angelegt wird, ist nur der Platz dafuer.
        stand.experten_setzen(&nummern).map_err(|f| format!("Ebene {e}: {f}"))?;
        let mut matrizen = stand.matrizen_veraenderlich();
        let erwartet = matrizen.len() - 3 * nummern.len();
        if feste != erwartet {
            return Err(format!(
                "Ebene {e}: der Stand hat {feste} feste Matrizen, das Modell {erwartet}"
            ));
        }
        for (k, m) in matrizen.iter_mut().enumerate() {
            let laenge = u64::from_ne_bytes(nimm(8)?.try_into().unwrap()) as usize;
            if k >= feste && m.is_empty() {
                // Ein Experte, eben angelegt: Seine Laenge steht in der Datei.
                m.resize(laenge, 0);
            }
            if laenge != m.len() {
                return Err(format!(
                    "Ebene {e}: eine Matrix hat {laenge} Werte, erwartet {}",
                    m.len()
                ));
            }
            for w in m.iter_mut() {
                *w = Master::from_ne_bytes(nimm(4)?.try_into().unwrap());
            }
        }
    }
    if i != d.len() {
        return Err(format!("nach dem Stand stehen noch {} Bytes", d.len() - i));
    }
    Ok(())
}

/// Die Kennung, mit der [`stand_schreiben`] heute schreibt.
pub const STANDKENNUNG: &[u8; 9] = b"MYLSTAND2";

/// Die Zeilenbreiten eines Expertengemisches.
///
/// ⚑ **Damit traegt die Zeilennormierung (Fund 206) auch dort.** Sie
/// war beim Einbau nur fuer dichte Ebenen gebaut, und ein Gemisch fiel
/// still auf die Matrixnormierung zurueck: Es rechnete, es rechnete nur
/// das Alte.
///
/// | Kennung | Breite |
/// |---|---|
/// | `Aufmerksamkeit(0..3)` | `hidden` fuer q, k, v; `num_heads · head_dim` fuer o |
/// | `Router` | `hidden` |
/// | `Experte(_, 0)`, `Experte(_, 1)` | `hidden` fuer gate und up |
/// | `Experte(_, 2)` | ⚑ `moe_intermediate_size` fuer down |
/// | `Geteilt(0, 1, 3)`, `Geteilt(2)` | `hidden`; die Zwischenbreite des geteilten Experten fuer down |
/// | `Zustand(0..3)`, `Zustand(4)`, `Zustand(5)` | `hidden` fuer die vier Eingangsprojektionen; `Wertkoepfe · wert_dim` fuer `out_proj`; die Kernbreite der Faltung |
///
/// `experten` ist die Zahl der Experten; die Karte deckt sie alle ab,
/// denn welche in einem Durchgang gewaehlt werden, steht erst zur
/// Laufzeit fest.
pub fn zeilenbreiten_gemisch(
    m: &crate::model::IntegerModel,
    moe_is: usize,
    experten: usize,
) -> std::collections::BTreeMap<Matrixkennung, usize> {
    let hs = m.hidden_size;
    let mut aus = std::collections::BTreeMap::new();
    let a = [hs, hs, hs, m.num_heads * m.head_dim];
    for (n, b) in a.iter().enumerate() {
        aus.insert(Matrixkennung::Aufmerksamkeit(n as u8), *b);
    }
    aus.insert(Matrixkennung::Router, hs);
    for e in 0..experten as u16 {
        aus.insert(Matrixkennung::Experte(e, 0), hs);
        aus.insert(Matrixkennung::Experte(e, 1), hs);
        aus.insert(Matrixkennung::Experte(e, 2), moe_is);
    }
    // ⚑ **Der geteilte Experte, falls das Modell einen hat** (Fund 516):
    //   gate, up und das Tor lesen `hidden`, down seine eigene
    //   Zwischenbreite. Ohne Eintrag fiele er still auf die Matrixnormierung
    //   zurueck, dieselbe Luecke wie vor Fund 206.
    let zwischen = m.layers.iter().find_map(|l| match &l.ffn {
        Feedforward::Moe(g) => g.geteilter_experte.as_ref().map(|ge| ge.zwischen),
        _ => None,
    });
    if let Some(zw) = zwischen {
        for (n, b) in [(0u8, hs), (1, hs), (2, zw), (3, hs)] {
            aus.insert(Matrixkennung::Geteilt(n), b);
        }
    }
    // ⚑ **Die Zustandsschicht, falls das Modell eine hat** (T5), aus den
    //   Tensoren selbst und nicht aus einer zweiten Tabelle.
    if let Some(zs) = m.layers.iter().find_map(|l| match &l.mischer {
        crate::model::Mischer::Zustand(zs) => Some(zs),
        _ => None,
    }) {
        for (n, t) in [&zs.in_proj_qkv, &zs.in_proj_z, &zs.in_proj_b, &zs.in_proj_a, &zs.out_proj, &zs.conv1d]
            .into_iter()
            .enumerate()
        {
            aus.insert(Matrixkennung::Zustand(n as u8), t.cols());
        }
    }
    aus
}

/// Die Zeilenbreiten der sieben dichten Matrizen einer Ebene.
///
/// ⚑ **Fuer [`Sammlung::zeilenbreiten_setzen`]**, damit je Zeile statt
/// je Matrix normiert wird (Fund 206). Die Breiten kommen aus
/// derselben Quelle, aus der auch die Rueckumrechnung in die
/// Uebertragungsform sie nimmt; eine zweite Tabelle waere die zweite
/// Fassung, die irgendwann abweicht.
///
/// 📌 **Nur fuer dichte Ebenen.** Bei einem Expertengemisch haengt die
/// Breite an der Kennung des Experten, und die Zuordnung gehoert dann
/// dorthin, wo die Experten leben. Solange das nicht gebaut ist, gibt
/// diese Funktion fuer ein Gemisch **nichts** heraus statt etwas
/// Geratenes.
pub fn zeilenbreiten_dicht(
    m: &crate::model::IntegerModel,
    is: usize,
) -> std::collections::BTreeMap<Matrixkennung, usize> {
    let b = breiten_der_ebene(m, is);
    let mut aus: std::collections::BTreeMap<Matrixkennung, usize> = (0..7u8).map(|n| (Matrixkennung::Dicht(n), b[n as usize])).collect();
    // ⚑ **Und die Zustandsschicht, falls das Modell eine hat** (2026-12-24,
    //   die Hybriden mit dichtem Block), aus den Tensoren wie im Gemischweg.
    if let Some(zs) = m.layers.iter().find_map(|l| match &l.mischer {
        crate::model::Mischer::Zustand(zs) => Some(zs),
        _ => None,
    }) {
        for (n, t) in [&zs.in_proj_qkv, &zs.in_proj_z, &zs.in_proj_b, &zs.in_proj_a, &zs.out_proj, &zs.conv1d]
            .into_iter()
            .enumerate()
        {
            aus.insert(Matrixkennung::Zustand(n as u8), t.cols());
        }
    }
    aus
}

pub fn sammlung_anwenden(
    sammlung: &Sammlung,
    gew_stand: &mut Shardgewichte,
    v: &Shardvorgaben,
) -> Sammelergebnis {
    anwenden_mit(sammlung, sammlung.summen.clone(), gew_stand, v, true)
}

/// Wie [`sammlung_anwenden`], die Sammlung aber verbraucht (2026-12-24): ohne
/// die Summen vorher zu kopieren (am kleinen Hybriden rund 7 GB in i64 je
/// Schritt). Dieselben Zahlen.
pub fn sammlung_anwenden_eigen(mut sammlung: Sammlung, gew_stand: &mut Shardgewichte, v: &Shardvorgaben) -> Sammelergebnis {
    let summen = std::mem::take(&mut sammlung.summen);
    anwenden_mit(&sammlung, summen, gew_stand, v, true)
}

/// Wie [`sammlung_anwenden_eigen`], **ohne die beiden Abdruecke**
/// (2026-12-24): `delta_commitment` und `abdruck` bleiben leer, die bewegten
/// Gewichte zaehlt [`Shardgewichte::bewegte_gewichte`]. Fuer ein Training,
/// das den Abdruck nur am Ende braucht ([`Shardgewichte::abdruck`] gibt dort
/// denselben Wert); am kleinen Hybriden kosteten die Abdruecke 3,5 von 5,4 s
/// je Schritt.
pub fn sammlung_anwenden_ohne_abdruck(mut sammlung: Sammlung, gew_stand: &mut Shardgewichte, v: &Shardvorgaben) -> Sammelergebnis {
    let summen = std::mem::take(&mut sammlung.summen);
    anwenden_mit(&sammlung, summen, gew_stand, v, false)
}

/// Ob ein Master die Uebertragungsform verlaesst ([`ausserhalb_der_form`]),
/// verteilt auf die Kerne der CPU (2026-12-24).
fn verlaesst_die_form(mm: &[Master]) -> bool {
    let faeden = integer_llm_kernels::linear::kerngrenze().max(1);
    if mm.len() < (1 << 18) || faeden < 2 {
        return ausserhalb_der_form(mm).is_some();
    }
    let je = mm.len().div_ceil(faeden);
    std::thread::scope(|bereich| {
        let griffe: Vec<_> = mm.chunks(je).map(|c| bereich.spawn(move || ausserhalb_der_form(c).is_some())).collect();
        // Alle Griffe einsammeln (kein Abbruch beim ersten Treffer).
        let mut ausserhalb = false;
        for h in griffe {
            ausserhalb |= h.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
        }
        ausserhalb
    })
}

fn anwenden_mit(
    sammlung: &Sammlung,
    mut summen: std::collections::BTreeMap<(usize, Matrixkennung), (u64, Vec<i64>)>,
    gew_stand: &mut Shardgewichte,
    v: &Shardvorgaben,
    abdruecke: bool,
) -> Sammelergebnis {
    let mut aus_der_form: Option<usize> = None;
    let uhr_an = std::time::Instant::now();
    // ⚑ Gemeinsamer Bezug: das Betragsmaximum ueber alle Matrizen, die
    // diesen Schritt wirklich lernen (Auswahl und Expertenfilter).
    let bezug: Option<u64> = (sammlung.normiert && sammlung.gemeinsamer_bezug).then(|| {
        summen
            .iter()
            .filter(|((i, k), _)| sammlung.auswahl.erlaubt(*k) && sammlung.experte_erlaubt(*i, *k))
            .flat_map(|(_, (_, s))| s.iter().map(|v| v.unsigned_abs()))
            .max()
            .unwrap_or(0)
    });
    let t_bezug = uhr_an.elapsed().as_millis();
    let (mut t_schritt, mut t_form) = (0u128, 0u128);
    for ((i, k), (versatz, summe)) in summen.iter_mut() {
        let ebene_global = v.von + i;
        let Some(mm) = gew_stand.master[*i].matrix_mut(*k) else {
            // Eine Matrix, die es nicht mehr gibt, bekommt nichts.
            // Vorkommen kann das nur bei Experten, und dann ist die
            // Summe für einen Experten gedacht, der aus dem Stand
            // gefallen ist.
            continue;
        };
        if mm.len() != summe.len() {
            continue;
        }
        let kn = Schrittkennung {
            ebene: ebene_global as u32,
            schritt: v.schritt,
            index_versatz: *versatz,
        };
        // ⚑ **Parameterisolierung, vor dem Schritt.** Eine Matrix,
        // die nicht ausgewaehlt ist, bekommt gar nichts. Seit dem
        // 2026-12-25 sammelt der Sammler sie auch nicht mehr
        // (`Sammlung::addiere`); die Pruefung bleibt fuer den
        // Expertenfilter und eine Auswahl, die erst nachher gesetzt wird.
        if !sammlung.auswahl.erlaubt(*k) || !sammlung.experte_erlaubt(*i, *k) {
            continue;
        }
        let uhr_s = std::time::Instant::now();
        if sammlung.normiert {
            // ⚑ **Je Zeile, wenn die Breite bekannt ist** (Fund 206).
            // `schritt_normiert_je_zeile` faellt bei Breite 0 selbst auf
            // die Matrixnormierung zurueck, also steht hier kein zweiter
            // Zweig, der auseinanderlaufen koennte.
            let breite = sammlung.zeilenbreite(*k);
            match bezug {
                Some(g) if breite > 0 && mm.len().is_multiple_of(breite) => {
                    schritt_normiert_je_zeile_bezug(mm, summe, breite, kn, sammlung.nenner_fuer(*k, v.lr_nenner), g);
                }
                _ => {
                    schritt_normiert_je_zeile(mm, summe, breite, kn, sammlung.nenner_fuer(*k, v.lr_nenner));
                }
            }
        } else {
            schritt_aus_summe(mm, summe, kn);
        }
        t_schritt += uhr_s.elapsed().as_millis();
        let uhr_f = std::time::Instant::now();
        if aus_der_form.is_none() && verlaesst_die_form(mm) {
            aus_der_form = Some(ebene_global);
        }
        t_form += uhr_f.elapsed().as_millis();
    }
    let uhr_ab = std::time::Instant::now();

    // ⚑ **Beide Abdruecke zugleich, die Deltas Matrix fuer Matrix**
    //   (2026-12-24): dieselben Werte wie `trainingsabdruck` ueber
    //   `deltas()` und ueber alle Master, ohne alle Deltas zugleich anzulegen.
    let gew_ref = &*gew_stand;
    let ((delta_commitment, bewegte), abdruck) = if abdruecke {
        std::thread::scope(|bereich| {
            let deltas = bereich.spawn(move || gew_ref.delta_abdruck());
            let abdruck = gew_ref.abdruck();
            (deltas.join().unwrap_or_else(|p| std::panic::resume_unwind(p)), abdruck)
        })
    } else {
        ((String::new(), gew_ref.bewegte_gewichte()), String::new())
    };
    if std::env::var_os("MYL_V2_ZEIT").is_some() {
        eprintln!("[V2 Zeit] anwenden: Bezug {t_bezug} ms, Schritte {t_schritt} ms, Formpruefung {t_form} ms, Abdruecke {} ms", uhr_ab.elapsed().as_millis());
    }
    Sammelergebnis {
        delta_commitment,
        abdruck,
        bewegte_gewichte: bewegte,
        gewichte_gesamt: gew_stand.gewichte_gesamt(),
        aus_der_form,
        laeufe: sammlung.laeufe,
    }
}

/// Wie [`rueckwaerts`], aber mit wählbarer Fortschreibung.
///
/// ⚑ **Bei `Sammeln` bleiben die Gewichte stehen.** Das Ergebnis trägt
/// dann einen Abdruck über **unveränderte** Gewichte und null bewegte
/// Gewichte; erst [`sammlung_anwenden`] bewegt etwas. Wer den Abdruck
/// eines Sammellaufs einreichte, reichte den Ausgangsstand ein.
pub fn rueckwaerts_mit(
    m: &IntegerModel,
    gew_stand: &mut Shardgewichte,
    v: &Shardvorgaben,
    mitschnitt: &Shardmitschnitt,
    g_aus: &[Vec<i32>],
    fort: &mut Fortschreibung<'_>,
) -> Result<Shardergebnis, Shardfehler> {
    let form = gew_stand.form;
    if mitschnitt.eingaenge.is_empty() {
        return Err(Shardfehler::BereichUngueltig {
            von: v.von,
            bis: v.bis,
            ebenen: m.num_layers,
        });
    }
    let positionen = mitschnitt.eingaenge[0].len();
    if g_aus.len() != positionen {
        return Err(Shardfehler::GradientPasstNicht {
            erwartet: positionen,
            bekommen: g_aus.len(),
        });
    }
    let grad_lut = silu_grad_aus_lut(&m.silu_lut);
    let mut g = g_aus.to_vec();
    let mut aus_der_form: Option<usize> = None;
    let sammeln = matches!(*fort, Fortschreibung::Sammeln(_));

    for (i, e) in (v.von..v.bis).enumerate().rev() {
        let ebene = &m.layers[e];
        let tab = Ebenentabellen {
            cos: &m.cos_lut,
            sin: &m.sin_lut,
            exp: &m.exp_lut,
            rsqrt: &m.rsqrt_lut,
            silu: &m.silu_lut,
            silu_grad: &grad_lut,
        };
        g = match (&ebene.ffn, &mitschnitt.spuren[i]) {
            (Feedforward::Dense(mlp), Ebenenmitschnitt::Dicht(spur)) => {
                let uhr = std::time::Instant::now();
                let is = mlp.gate_proj.shape[0];
                let breiten = breiten_der_ebene(m, is);
                let Ebenenstand::Dicht(master) = &gew_stand.master[i] else {
                    return Err(Shardfehler::ArtPasstNicht { ebene: e });
                };
                let f = form.fuer_ebene(ebene);
                let feste = feste_von(&gew_stand.feste, i);
                let umgerechnet: Vec<_> = (0..7)
                    .map(|n| gewicht_oder_fest(fest_an(feste, n), &master[n], |mm| gewicht_aus_master_als(mm, breiten[n], MASTER_FRAC, f)))
                    .collect();
                let gew = gewichte_der_ebene(&umgerechnet, ebene);
                let vg = vorgaben_der_ebene(
                    m, &ebene.scales, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, f,
                );
                let gr = gradienten_der_ebene_aus_gradient(
                    gew,
                    spur,
                    &mitschnitt.eingaenge[i],
                    &g,
                    tab,
                    vg,
                );
                let kn = vg.aufmerksamkeit.kennung;
                let gradienten = [
                    &gr.aufmerksamkeit.q,
                    &gr.aufmerksamkeit.k,
                    &gr.aufmerksamkeit.v,
                    &gr.aufmerksamkeit.o,
                    &gr.mlp.gate,
                    &gr.mlp.up,
                    &gr.mlp.down,
                ];
                let Ebenenstand::Dicht(master) = &mut gew_stand.master[i] else {
                    unreachable!("gerade als dicht erkannt")
                };
                let feste = feste_von(&gew_stand.feste, i);
                let mut versatz = 0u64;
                for (n, (mm, gg)) in master.iter_mut().zip(gradienten.iter()).enumerate() {
                    let laenge = laenge_oder_fest(fest_an(feste, n), mm);
                    fort.tue(
                        i,
                        Matrixkennung::Dicht(n as u8),
                        mm,
                        gg,
                        Schrittkennung { index_versatz: versatz, ..kn },
                        v.lr_nenner,
                    );
                    versatz += laenge;
                }
                ebenen_teilzeit_dazu(0, uhr);
                gr.eingang
            }
            (Feedforward::Dense(mlp), Ebenenmitschnitt::Gemisch(spur)) => zustand_dicht_rueckwaerts(
                m,
                ebene,
                mlp,
                &mut gew_stand.master[i],
                feste_von(&gew_stand.feste, i),
                e,
                i,
                v,
                spur,
                &mitschnitt.eingaenge[i],
                &g,
                tab,
                fort,
                form,
            )?,
            (Feedforward::Moe(moe), Ebenenmitschnitt::Gemisch(spur)) => {
                let nur = gew_stand.nur(i);
                gemisch_rueckwaerts(
                    m,
                    ebene,
                    moe,
                    &mut gew_stand.master[i],
                    e,
                    i,
                    v,
                    spur,
                    &mitschnitt.eingaenge[i],
                    &g,
                    tab,
                    fort,
                    form,
                    nur.as_ref(),
                )?
            }
            _ => return Err(Shardfehler::ArtPasstNicht { ebene: e }),
        };
        if !sammeln
            && aus_der_form.is_none()
            && gew_stand.master[i].matrizen().iter().any(|mm| ausserhalb_der_form(mm).is_some())
        {
            aus_der_form = Some(e);
        }
    }

    // ⚑ **Beim Sammeln bleiben die Master stehen** (2026-12-24): kein Delta,
    //   kein Abdruck, keine Formpruefung. Bis dahin bildete jeder Aufruf, also
    //   jede Folge, Deltas und zwei Abdruecke ueber alle Master (am kleinen
    //   Hybriden ueber 15 Ebenen rund 660 MB je Folge, knapp die Haelfte des
    //   Rueckwegs auf der Karte); gelesen hat sie kein Aufrufer, der sammelt.
    //   Abdruck und Bewegung liefert dort `sammlung_anwenden`.
    if sammeln {
        return Ok(Shardergebnis {
            eingang: g,
            eingang_frac: m.layers[v.von].scales.residual_in_frac.clone(),
            delta_commitment: String::new(),
            abdruck: String::new(),
            bewegte_gewichte: 0,
            gewichte_gesamt: gew_stand.gewichte_gesamt(),
            aus_der_form: None,
        });
    }
    let deltas = gew_stand.deltas();
    let delta_scheiben: Vec<&[Master]> = deltas.iter().map(|v| v.as_slice()).collect();
    let bewegte_gewichte = deltas.iter().flat_map(|d| d.iter()).filter(|v| **v != 0).count();

    Ok(Shardergebnis {
        eingang: g,
        eingang_frac: m.layers[v.von].scales.residual_in_frac.clone(),
        delta_commitment: trainingsabdruck(&delta_scheiben),
        // Derselbe Wert wie `trainingsabdruck` ueber alle Master (Probe
        // `stuecke_geben_denselben_abdruck`), mit den festen Matrizen.
        abdruck: gew_stand.abdruck(),
        bewegte_gewichte,
        gewichte_gesamt: gew_stand.gewichte_gesamt(),
        aus_der_form,
    })
}

/// Der Rueckwaertslauf einer **Zustandsschicht mit dichtem Block** fuer eine
/// Folge (2026-12-24, [`Ebenenstand::ZustandDicht`]): die Gruppe aus einer
/// Folge ([`zustand_dicht_rueckwaerts_gruppe`]), eine Rechnung fuer beide.
#[allow(clippy::too_many_arguments)]
fn zustand_dicht_rueckwaerts(
    m: &IntegerModel,
    ebene: &crate::model::TransformerLayer,
    mlp: &crate::model::DenseMlp,
    stand: &mut Ebenenstand,
    feste: &[Option<Festmatrix>],
    e: usize,
    i: usize,
    v: &Shardvorgaben,
    spur: &Gemischebenenspur,
    hidden: &[Vec<i16>],
    g_aus: &[Vec<i32>],
    tab: Ebenentabellen<'_>,
    fort: &mut Fortschreibung<'_>,
    form: Formregel,
) -> Result<Vec<Vec<i32>>, Shardfehler> {
    let mut eingaenge = zustand_dicht_rueckwaerts_gruppe(m, ebene, mlp, stand, feste, e, i, v, &[spur], &[hidden], &[g_aus], tab, fort, form)?;
    Ok(eingaenge.pop().expect("eine Folge"))
}

/// Der Rueckwaertslauf einer **Zustandsschicht mit dichtem Block fuer eine
/// Gruppe von Folgen** (2026-12-24, [`Ebenenstand::ZustandDicht`]).
///
/// ⚑ **Der Rahmen wie in [`gemisch_rueckwaerts`]** (zweite Residualaddition,
/// zweite Normierung, Zustandsschicht ueber `zustandstraining`, erste
/// Normierung, erste Residualaddition), der Block fuer alle Positionen aller
/// Folgen auf einmal ([`mlp_rueckwaerts_gruppe`]: auf den Karten, wenn sie
/// eingeschaltet sind, sonst je Position auf der CPU, dieselben Zahlen), die
/// Zustandsschicht als Gruppe (`zustandstraining::rueckwaerts_gruppe`). `dL/dW`
/// je Matrix als exakte Summe ueber die Gruppe (je Produkt begrenzt), wie die
/// Gruppen im Gemischweg. Fortgeschrieben wird in der kanonischen Reihenfolge
/// des Standes, erst die sechs Matrizen der Zustandsschicht, dann Gate, Up,
/// Down, mit fortlaufendem Indexversatz.
#[allow(clippy::too_many_arguments)]
fn zustand_dicht_rueckwaerts_gruppe(
    m: &IntegerModel,
    ebene: &crate::model::TransformerLayer,
    mlp: &crate::model::DenseMlp,
    stand: &mut Ebenenstand,
    feste: &[Option<Festmatrix>],
    e: usize,
    i: usize,
    v: &Shardvorgaben,
    spuren: &[&Gemischebenenspur],
    hidden: &[&[Vec<i16>]],
    g_aus: &[&[Vec<i32>]],
    tab: Ebenentabellen<'_>,
    fort: &mut Fortschreibung<'_>,
    form: Formregel,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    use integer_llm_kernels::fixed_point::rescale_i64;
    use integer_llm_kernels::trainingsschritt::{begrenze, je_position_verteilt, mlp_rueckwaerts_gruppe, normrueckwaerts, Mlpgewichte};

    let Ebenenstand::ZustandDicht { mischer, mlp: mm } = stand else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    let crate::model::Mischer::Zustand(zs) = &ebene.mischer else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    if spuren.len() != hidden.len() || g_aus.len() != hidden.len() {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    }
    let mut zspuren: Vec<&crate::model::Zustandsspur> = Vec::with_capacity(spuren.len());
    for ((spur, h), g) in spuren.iter().zip(hidden).zip(g_aus) {
        let Some(zspur) = spur.zustand.as_deref() else {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        };
        if spur.dicht.len() != h.len() || g.len() != h.len() {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        }
        zspuren.push(zspur);
    }
    let sc = &ebene.scales;
    let is = mlp.gate_proj.shape[0];
    let f = form.fuer_ebene(ebene);
    let vg = vorgaben_der_ebene(m, sc, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, f);
    let (a_vorgaben, m_vorgaben) = vg.bloecke();
    let aus_frac = vg.aus_frac;
    let a_bus = a_vorgaben.aus_frac;
    let m_bus = m_vorgaben.aus_frac;
    let mid_bus = sc.residual_mid_frac.iter().copied().max().unwrap_or(0);
    let in_bus = sc.residual_in_frac.iter().copied().max().unwrap_or(0);
    let breiten = breiten_der_ebene(m, is);
    // Gate, Up, Down stehen hinter den sechs Matrizen der Zustandsschicht.
    let w: Vec<_> = (0..3)
        .map(|n| gewicht_oder_fest(fest_an(feste, 6 + n), &mm[n], |x| gewicht_aus_master_als(x, breiten[4 + n], MASTER_FRAC, f)))
        .collect();
    let mw = Mlpgewichte {
        gate: &w[0].0,
        gate_skalen: &w[0].1,
        up: &w[1].0,
        up_skalen: &w[1].1,
        down: &w[2].0,
        down_skalen: &w[2].1,
        drehung: crate::trainingsschleife::mlpdrehungen(mlp),
    };

    // ⚑ **Der dichte Block fuer alle Positionen aller Folgen auf einmal.**
    let uhr_block = std::time::Instant::now();
    let g_bloecke: Vec<Vec<i32>> = g_aus
        .iter()
        .flat_map(|ga| ga.iter())
        .map(|g_y| g_y.iter().enumerate().map(|(k, x)| begrenze(rescale_i64(i64::from(*x), aus_frac[k], m_bus))).collect())
        .collect();
    let g_ref: Vec<&[i32]> = g_bloecke.iter().map(Vec::as_slice).collect();
    let x_ref: Vec<&[i16]> = spuren.iter().flat_map(|s| s.norm_mitte.iter().map(Vec::as_slice)).collect();
    let sp_ref: Vec<&integer_llm_kernels::mlp::Mlpspur> = spuren.iter().flat_map(|s| s.dicht.iter()).collect();
    let (eingaenge_mlp, g_mlp) = mlp_rueckwaerts_gruppe(&g_ref, &x_ref, &sp_ref, &mw, tab.silu, tab.silu_grad, m_vorgaben);
    drop(g_bloecke);
    ebenen_teilzeit_dazu(1, uhr_block);

    // Die zweite Normierung, dann beide Zweige der ersten Addition, je Position.
    let uhr_mischer = std::time::Instant::now();
    // ⚑ Je Position unabhaengig, also verteilt auf die Faeden (2026-12-24;
    //   in einem Faden rund 115 ms je Normierung am kleinen Hybriden).
    let laengen: Vec<usize> = hidden.iter().map(|h| h.len()).collect();
    let anfaenge: Vec<usize> = laengen.iter().scan(0usize, |a, n| { let b = *a; *a += n; Some(b) }).collect();
    let g_residual: Vec<Vec<Vec<i32>>> = je_position_verteilt(&laengen, |s, nr| {
        let (spur, g_y, ein) = (spuren[s], &g_aus[s][nr], &eingaenge_mlp[anfaenge[s] + nr]);
        let g_norm = normrueckwaerts(
            ein,
            &spur.residual[nr],
            &sc.residual_mid_frac,
            &ebene.post_attention_layernorm_gamma.data,
            &ebene.post_attention_layernorm_gamma.shifts,
            &spur.norm_mitte_spur[nr],
            m.inv_n_q20,
            m_vorgaben.act_frac,
            mid_bus,
        );
        g_y.iter()
            .zip(g_norm.iter())
            .enumerate()
            .map(|(k, (a, b))| begrenze(rescale_i64(i64::from(*a), aus_frac[k], sc.residual_mid_frac[k]) + rescale_i64(i64::from(*b), mid_bus, sc.residual_mid_frac[k])))
            .collect()
    });
    drop(eingaenge_mlp);

    // Durch die Zustandsschicht, alle Folgen als eine Gruppe, auf demselben Bus
    // wie im Gemischweg.
    let g_attn: Vec<Vec<Vec<i32>>> = je_position_verteilt(&laengen, |s, nr| {
        g_residual[s][nr].iter().enumerate().map(|(k, x)| begrenze(rescale_i64(i64::from(*x), sc.residual_mid_frac[k], a_bus))).collect()
    });
    let (mischer_eingaenge, mischer_gradienten) = {
        let Mischerstand::Zustand(z) = &*mischer else {
            return Err(Shardfehler::ArtPasstNicht { ebene: e });
        };
        let zs_master = zustandsschicht_aus_mastern(zs, z, form, feste);
        let d_aus: Vec<&[Vec<i32>]> = g_attn.iter().map(Vec::as_slice).collect();
        let (eingaenge, gr) =
            crate::zustandstraining::rueckwaerts_gruppe(m, ebene, &zs_master, &zspuren, &d_aus, a_bus, ZUSTAND_ABSTAND, ebene.scales.norm_attn_frac, true);
        (eingaenge, [gr.in_proj_qkv, gr.in_proj_z, gr.in_proj_b, gr.in_proj_a, gr.out_proj, gr.faltung])
    };

    // Durch die erste Normierung und die erste Residualaddition, je Position.
    let eingaenge: Vec<Vec<Vec<i32>>> = je_position_verteilt(&laengen, |s, nr| {
        let (spur, h, m_ein, g_res) = (spuren[s], hidden[s], &mischer_eingaenge[s], &g_residual[s]);
        let g_norm = normrueckwaerts(
            &m_ein[nr],
            &h[nr],
            &sc.residual_in_frac,
            &ebene.input_layernorm_gamma.data,
            &ebene.input_layernorm_gamma.shifts,
            &spur.norm_ein_spur[nr],
            m.inv_n_q20,
            a_vorgaben.act_frac,
            in_bus,
        );
        g_res[nr]
            .iter()
            .zip(g_norm.iter())
            .enumerate()
            .map(|(k, (a, b))| begrenze(rescale_i64(i64::from(*a), sc.residual_mid_frac[k], sc.residual_in_frac[k]) + rescale_i64(i64::from(*b), in_bus, sc.residual_in_frac[k])))
            .collect()
    });
    ebenen_teilzeit_dazu(2, uhr_mischer);
    let uhr_fort = std::time::Instant::now();

    // ⚑ Der Schritt, in kanonischer Reihenfolge mit fortlaufendem Versatz;
    //   exakte Summen ueber die Gruppe (beim Sammeln ungekappt).
    let kn = vg.aufmerksamkeit.kennung;
    let mut versatz = 0u64;
    for (nr, (matrix, gg)) in mischer.matrizen_mut().iter_mut().zip(mischer_gradienten).enumerate() {
        let laenge = laenge_oder_fest(fest_an(feste, nr), matrix);
        fort.tue_i64_eigen(i, Matrixkennung::Zustand(nr as u8), matrix, gg, Schrittkennung { index_versatz: versatz, ..kn }, v.lr_nenner);
        versatz += laenge;
    }
    for (nr, (matrix, gg)) in mm.iter_mut().zip(g_mlp).enumerate() {
        let laenge = laenge_oder_fest(fest_an(feste, 6 + nr), matrix);
        fort.tue_i64_eigen(i, Matrixkennung::Dicht(4 + nr as u8), matrix, gg, Schrittkennung { index_versatz: versatz, ..kn }, v.lr_nenner);
        versatz += laenge;
    }
    if std::env::var_os("MYL_V2_ZEIT").is_some() {
        eprintln!("[V2 Zeit] Ebene {e}: Fortschreiben {} ms", uhr_fort.elapsed().as_millis());
    }
    Ok(eingaenge)
}

/// **Der Rueckwaertslauf eines Bereichs fuer eine Gruppe von Folgen**
/// (2026-12-24, `ebenen_training`): je Ebene alle Folgen auf einmal, dichte
/// Ebenen ueber `trainingsschritt::gradienten_der_ebene_gruppe`, Zustandsebenen
/// mit dichtem Block ueber [`zustand_dicht_rueckwaerts_gruppe`]. Auf den Karten
/// (wenn eingeschaltet) wird so jede Matrix einmal je Gruppe gerechnet statt
/// einmal je Folge. `dL/dW` je Matrix als exakte Summe ueber die Gruppe (beim
/// Sammeln ungekappt, `addiere_i64`), wie die Gruppen im Gemischweg; ohne
/// Saettigung dieselben Zahlen wie Folge fuer Folge. Gemischebenen traegt
/// dieser Weg nicht (`ArtPasstNicht`); dort rechnet `rueckwaerts_mit` je Folge.
/// Gibt je Folge den Gradienten nach dem Eingang des Bereichs.
pub fn rueckwaerts_gruppe(
    m: &IntegerModel,
    gew_stand: &mut Shardgewichte,
    v: &Shardvorgaben,
    mitschnitte: &[&Shardmitschnitt],
    g_aus: &[Vec<Vec<i32>>],
    fort: &mut Fortschreibung<'_>,
) -> Result<Vec<Vec<Vec<i32>>>, Shardfehler> {
    use integer_llm_kernels::trainingsschritt::gradienten_der_ebene_gruppe;
    if v.von >= v.bis || v.bis > m.num_layers || gew_stand.von != v.von || gew_stand.bis != v.bis || mitschnitte.len() != g_aus.len() {
        return Err(Shardfehler::BereichUngueltig { von: v.von, bis: v.bis, ebenen: m.num_layers });
    }
    let form = gew_stand.form;
    let grad_lut = silu_grad_aus_lut(&m.silu_lut);
    let tab = Ebenentabellen { cos: &m.cos_lut, sin: &m.sin_lut, exp: &m.exp_lut, rsqrt: &m.rsqrt_lut, silu: &m.silu_lut, silu_grad: &grad_lut };
    let mut g: Vec<Vec<Vec<i32>>> = g_aus.to_vec();
    for (i, e) in (v.von..v.bis).enumerate().rev() {
        let ebene = &m.layers[e];
        let hidden: Vec<&[Vec<i16>]> = mitschnitte.iter().map(|ms| ms.eingaenge[i].as_slice()).collect();
        let g_ref: Vec<&[Vec<i32>]> = g.iter().map(Vec::as_slice).collect();
        g = match (&ebene.ffn, &gew_stand.master[i]) {
            (Feedforward::Dense(mlp), Ebenenstand::Dicht(master)) => {
                let uhr = std::time::Instant::now();
                let mut spuren: Vec<&integer_llm_kernels::trainingsschritt::Ebenenspur> = Vec::with_capacity(mitschnitte.len());
                for ms in mitschnitte {
                    let Ebenenmitschnitt::Dicht(s) = &ms.spuren[i] else {
                        return Err(Shardfehler::ArtPasstNicht { ebene: e });
                    };
                    spuren.push(s);
                }
                let is = mlp.gate_proj.shape[0];
                let breiten = breiten_der_ebene(m, is);
                let f = form.fuer_ebene(ebene);
                let feste = feste_von(&gew_stand.feste, i);
                let umgerechnet: Vec<_> = (0..7)
                    .map(|n| gewicht_oder_fest(fest_an(feste, n), &master[n], |mm| gewicht_aus_master_als(mm, breiten[n], MASTER_FRAC, f)))
                    .collect();
                let gew = gewichte_der_ebene(&umgerechnet, ebene);
                let vg = vorgaben_der_ebene(m, &ebene.scales, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, f);
                let gr = gradienten_der_ebene_gruppe(gew, &spuren, &hidden, &g_ref, tab, vg);
                let kn = vg.aufmerksamkeit.kennung;
                let Ebenenstand::Dicht(master) = &mut gew_stand.master[i] else {
                    unreachable!("gerade als dicht erkannt")
                };
                // Die Summen werden uebernommen, nicht kopiert (2026-12-24).
                let integer_llm_kernels::trainingsschritt::Ebenengruppengradienten { matrizen, eingaenge } = gr;
                let feste = feste_von(&gew_stand.feste, i);
                let mut versatz = 0u64;
                for (n, (mm, gg)) in master.iter_mut().zip(matrizen).enumerate() {
                    let laenge = laenge_oder_fest(fest_an(feste, n), mm);
                    fort.tue_i64_eigen(i, Matrixkennung::Dicht(n as u8), mm, gg, Schrittkennung { index_versatz: versatz, ..kn }, v.lr_nenner);
                    versatz += laenge;
                }
                ebenen_teilzeit_dazu(0, uhr);
                eingaenge
            }
            (Feedforward::Dense(mlp), Ebenenstand::ZustandDicht { .. }) => {
                let mut spuren: Vec<&Gemischebenenspur> = Vec::with_capacity(mitschnitte.len());
                for ms in mitschnitte {
                    let Ebenenmitschnitt::Gemisch(s) = &ms.spuren[i] else {
                        return Err(Shardfehler::ArtPasstNicht { ebene: e });
                    };
                    spuren.push(s);
                }
                zustand_dicht_rueckwaerts_gruppe(m, ebene, mlp, &mut gew_stand.master[i], feste_von(&gew_stand.feste, i), e, i, v, &spuren, &hidden, &g_ref, tab, fort, form)?
            }
            _ => return Err(Shardfehler::ArtPasstNicht { ebene: e }),
        };
    }
    Ok(g)
}

/// Der Rückwärtslauf **einer** Gemischebene.
///
/// # ⚑ Drei Zweige treffen sich am Eingang des Blocks
///
/// Ein dichter Block hat einen Weg vom Ausgang zum Eingang. Ein Gemisch
/// hat drei: über die **gewählten Experten**, über die **Mischgewichte**
/// zurück in die Routerlogits, und über die **Routerprojektion**.
/// `gradienten_des_gemisches` führt sie zusammen; hier steht der Rahmen
/// darum, also die Normierungen, die Aufmerksamkeit und der
/// Residualstrom.
#[allow(clippy::too_many_arguments)]
fn gemisch_rueckwaerts(
    m: &IntegerModel,
    ebene: &crate::model::TransformerLayer,
    moe: &crate::model::MoeLayer,
    stand: &mut Ebenenstand,
    e: usize,
    i: usize,
    v: &Shardvorgaben,
    spur: &Gemischebenenspur,
    hidden: &[Vec<i16>],
    g_aus: &[Vec<i32>],
    tab: Ebenentabellen<'_>,
    fort: &mut Fortschreibung<'_>,
    form: Formregel,
    nur: Option<&std::collections::BTreeSet<u16>>,
) -> Result<Vec<Vec<i32>>, Shardfehler> {
    use integer_llm_kernels::fixed_point::rescale_i64;
    use integer_llm_kernels::trainingsschritt::{
        begrenze, gradienten_der_aufmerksamkeit_aus_gradient,
        normrueckwaerts, Gemischvorgaben,
    };
    use std::collections::BTreeMap;

    let Ebenenstand::Gemisch { mischer, router, geteilt, experten } = stand else {
        return Err(Shardfehler::ArtPasstNicht { ebene: e });
    };
    let sc = &ebene.scales;
    let cfg = &m.config;
    let hs = m.hidden_size;
    let is = moe.experts[0].gate_proj.shape[0];
    let n = moe.experts.len();
    let geteilt_gew = geteilter_experte_gewichte(moe, geteilt.as_deref(), hs);
    let mut g_geteilt: Option<[Vec<i64>; 4]> = geteilt
        .as_deref()
        .map(|gm| [vec![0i64; gm[0].len()], vec![0i64; gm[1].len()], vec![0i64; gm[2].len()], vec![0i64; gm[3].len()]]);
    let vg = vorgaben_der_ebene(m, sc, e, is, v.schritt, v.lr_zaehler, v.lr_nenner, Gewichtsform::Int8);
    let (a_vorgaben, m_vorgaben) = vg.bloecke();
    let acc_mlp = vg.acc_mlp();
    let aus_frac = vg.aus_frac;
    let a_bus = a_vorgaben.aus_frac;
    let m_bus = m_vorgaben.aus_frac;
    let mid_bus = sc.residual_mid_frac.iter().copied().max().unwrap_or(0);
    let in_bus = sc.residual_in_frac.iter().copied().max().unwrap_or(0);
    let gv = Gemischvorgaben {
        anzahl_experten: n,
        gewicht_frac: cfg.prob_frac_bits,
        // ⚑ **Dieselben sechs Bits wie in der Gemischschleife.** Der
        // Routergradient trägt `p·(1−p)`; auf der Skala des
        // Aktivierungsgradienten rundet er auf null, bevor er wirkt.
        logit_zusatz_bits: 6,
    };
    let (rw, rs) = gewicht_aus_master(router, hs, MASTER_FRAC);

    let mut g_router: Vec<i64> = vec![0; router.len()];
    let mut g_experten: BTreeMap<u16, [Vec<i64>; 3]> = BTreeMap::new();
    let mut g_residual: Vec<Vec<i32>> = Vec::with_capacity(hidden.len());

    // Die Master aendern sich erst in der Fortschreibung am Ende.
    let mut halde = Expertenhalde::new();
    let g_bloecke: Vec<Vec<i32>> = g_aus
        .iter()
        .map(|g_y| g_y.iter().enumerate().map(|(i, x)| begrenze(rescale_i64(i64::from(*x), aus_frac[i], m_bus))).collect())
        .collect();
    // ⚑ **Der Gemischblock fuer alle Positionen auf den Karten gebuendelt**,
    //   wenn das Training sie eingeschaltet hat (2026-12-24, wie im Weg mit
    //   vier Stroemen: die Experten reihum auf alle bereiten Karten; dieselben
    //   Zahlen wie je Position), sonst je Position.
    let auf_karte = if KARTE_RUECKWAERTS.load(std::sync::atomic::Ordering::Relaxed) {
        gemischbloecke_rueckwaerts_stapel(
            m, moe, experten, &mut halde, form, &g_bloecke, &spur.norm_mitte, &spur.gemisch, (&rw, &rs), geteilt_gew.as_ref(), &acc_mlp, m_vorgaben, gv,
            tab, &mut g_router, &mut g_experten, &mut g_geteilt, 0, nur,
        )
        .unwrap_or_else(|f| panic!("Ebene {e}: die Karte fiel mitten im Rueckweg aus ({f}); die Summen sind halb, den Lauf neu starten"))
    } else {
        None
    };
    let eingaenge_mlp: Vec<Vec<i32>> = match auf_karte {
        Some(v) => v,
        None => (0..g_bloecke.len())
            .map(|nr| {
                gemischblock_rueckwaerts(
                    m, moe, experten, &mut halde, form, &g_bloecke[nr], &spur.norm_mitte[nr], &spur.gemisch[nr], (&rw, &rs), geteilt_gew.as_ref(), &acc_mlp,
                    m_vorgaben, gv, tab, &mut g_router, &mut g_experten, &mut g_geteilt, nur,
                )
            })
            .collect(),
    };
    for (nr, g_y) in g_aus.iter().enumerate() {
        let eingang_mlp = &eingaenge_mlp[nr];

        // Durch die zweite Normierung, dann beide Zweige der ersten
        // Addition auf die Kanalskala des Residualstroms.
        let g_norm = normrueckwaerts(
            eingang_mlp,
            &spur.residual[nr],
            &sc.residual_mid_frac,
            &ebene.post_attention_layernorm_gamma.data,
            &ebene.post_attention_layernorm_gamma.shifts,
            &spur.norm_mitte_spur[nr],
            m.inv_n_q20,
            m_vorgaben.act_frac,
            mid_bus,
        );
        let zeile: Vec<i32> = g_y
            .iter()
            .zip(g_norm.iter())
            .enumerate()
            .map(|(i, (a, b))| {
                begrenze(
                    rescale_i64(i64::from(*a), aus_frac[i], sc.residual_mid_frac[i])
                        + rescale_i64(i64::from(*b), mid_bus, sc.residual_mid_frac[i]),
                )
            })
            .collect();
        g_residual.push(zeile);
    }

    // Durch den Mischer: Achtsamkeit oder Zustandsschicht. Beide bekommen
    // den Gradienten auf demselben Bus und geben den nach ihrem normierten
    // Eingang auf `act_frac` zurueck.
    let g_attn: Vec<Vec<i32>> = g_residual
        .iter()
        .map(|z| {
            z.iter()
                .enumerate()
                .map(|(i, x)| begrenze(rescale_i64(i64::from(*x), sc.residual_mid_frac[i], a_bus)))
                .collect()
        })
        .collect();
    let (mischer_eingang, mischer_gradienten): (Vec<Vec<i32>>, Vec<Vec<i32>>) = match &*mischer {
        Mischerstand::Achtsamkeit(aufmerksamkeit) => {
            let a_breiten = [hs, hs, hs, m.num_heads * m.head_dim];
            let a_umgerechnet: Vec<(Vec<i8>, Vec<u8>)> = (0..4)
                .map(|n| {
                    gewicht_wie_quelle(achtsamkeitstensor(ebene, n), &aufmerksamkeit[n], a_breiten[n], form.fuer(achtsamkeitstensor(ebene, n)))
                })
                .collect();
            let a_gew = integer_llm_kernels::trainingsschritt::Aufmerksamkeitsgewichte {
                q: &a_umgerechnet[0].0,
                q_skalen: &a_umgerechnet[0].1,
                k: &a_umgerechnet[1].0,
                k_skalen: &a_umgerechnet[1].1,
                v: &a_umgerechnet[2].0,
                v_skalen: &a_umgerechnet[2].1,
                o: &a_umgerechnet[3].0,
                o_skalen: &a_umgerechnet[3].1,
                drehung: crate::trainingsschleife::achtsamkeitsdrehungen(ebene),
            };
            let a_grad = gradienten_der_aufmerksamkeit_aus_gradient(
                &g_attn,
                &spur.norm_ein,
                &spur.aufmerksamkeit,
                a_gew,
                tab.cos,
                tab.sin,
                crate::trainingsschleife::qk_vorgaben_der_ebene(m, e),
                crate::trainingsschleife::tor_vorgaben(m),
                a_vorgaben);
            (a_grad.eingang, vec![a_grad.q, a_grad.k, a_grad.v, a_grad.o])
        }
        Mischerstand::Zustand(z) => {
            let crate::model::Mischer::Zustand(zs) = &ebene.mischer else {
                return Err(Shardfehler::ArtPasstNicht { ebene: e });
            };
            let Some(zspur) = spur.zustand.as_deref() else {
                return Err(Shardfehler::ArtPasstNicht { ebene: e });
            };
            let zs_master = zustandsschicht_aus_mastern(zs, z, form, &[]);
            let gr = crate::zustandstraining::rueckwaerts(m, ebene, &zs_master, zspur, &g_attn, a_bus, ZUSTAND_ABSTAND);
            let als_grad = |v: Vec<i64>| -> Vec<i32> { v.into_iter().map(begrenze).collect() };
            (
                gr.eingang,
                vec![
                    als_grad(gr.in_proj_qkv),
                    als_grad(gr.in_proj_z),
                    als_grad(gr.in_proj_b),
                    als_grad(gr.in_proj_a),
                    als_grad(gr.out_proj),
                    als_grad(gr.faltung),
                ],
            )
        }
    };

    // Durch die erste Normierung und die erste Residualaddition.
    let mut eingang: Vec<Vec<i32>> = Vec::with_capacity(hidden.len());
    for nr in 0..hidden.len() {
        let g_norm = normrueckwaerts(
            &mischer_eingang[nr],
            &hidden[nr],
            &sc.residual_in_frac,
            &ebene.input_layernorm_gamma.data,
            &ebene.input_layernorm_gamma.shifts,
            &spur.norm_ein_spur[nr],
            m.inv_n_q20,
            a_vorgaben.act_frac,
            in_bus,
        );
        let zeile: Vec<i32> = g_residual[nr]
            .iter()
            .zip(g_norm.iter())
            .enumerate()
            .map(|(i, (a, b))| {
                begrenze(
                    rescale_i64(i64::from(*a), sc.residual_mid_frac[i], sc.residual_in_frac[i])
                        + rescale_i64(i64::from(*b), in_bus, sc.residual_in_frac[i]),
                )
            })
            .collect();
        eingang.push(zeile);
    }

    // ⚑ **Der Schritt, mit dem festgelegten Versatz.**
    let versatz = Gemischversatz::neu(mischer.matrizen(), router.len(), hs, is, n, geteilt.as_deref());
    let kn = vg.aufmerksamkeit.kennung;
    let kennungen: Vec<Matrixkennung> = (0..mischer.matrizen().len()).map(|nr| mischer.kennung(nr)).collect();
    for (nr, (mm, gg)) in mischer.matrizen_mut().iter_mut().zip(&mischer_gradienten).enumerate() {
        fort.tue(
            i,
            kennungen[nr],
            mm,
            gg,
            Schrittkennung { index_versatz: versatz.mischer[nr], ..kn },
            v.lr_nenner,
        );
    }
    let g_router_i32: Vec<i32> = g_router.iter().copied().map(begrenze).collect();
    fort.tue(
        i,
        Matrixkennung::Router,
        router,
        &g_router_i32,
        Schrittkennung { index_versatz: versatz.router, ..kn },
        v.lr_nenner,
    );
    if let (Some(gsum), Some(gm)) = (&g_geteilt, geteilt.as_mut()) {
        for (nr, (mm, gg)) in gm.iter_mut().zip(gsum.iter()).enumerate() {
            let g32: Vec<i32> = gg.iter().copied().map(begrenze).collect();
            fort.tue(
                i,
                Matrixkennung::Geteilt(nr as u8),
                mm,
                &g32,
                Schrittkennung { index_versatz: versatz.geteilt[nr], ..kn },
                v.lr_nenner,
            );
        }
    }
    for (nummer, drei) in &g_experten {
        let mm = experten.get_mut(nummer).expect("gewaehlt, also vorhanden");
        for (nr, teil) in drei.iter().enumerate() {
            let g32: Vec<i32> = teil.iter().copied().map(begrenze).collect();
            fort.tue(
                i,
                Matrixkennung::Experte(*nummer, nr as u8),
                &mut mm[nr],
                &g32,
                Schrittkennung { index_versatz: versatz.experte(*nummer, nr), ..kn },
                v.lr_nenner,
            );
        }
    }

    Ok(eingang)
}


#[cfg(test)]
mod torzweig {
    use super::*;

    /// ⚑ **Der Torzweig gegen die exakte Rechnung**, mit gemeinsamem Nenner
    /// in `i128` statt in Gleitkomma: `g · s / 2^f` je Kanal und
    /// `Σ g · geteilt / 2^acc · s · (2^f − s) / 2^(2f)`. Gerundet wird im
    /// Rechenpfad dreimal, also darf das Ergebnis um wenige Einheiten
    /// abweichen und nicht mehr.
    #[test]
    fn der_torzweig_rechnet_die_ableitung() {
        let f = 14u8;
        let g = [12_345i32, -9_876, 4_321, -32_000, 77, 0];
        let geteilt = [3_000i16, -2_500, 100, 1_234, -32_000, 9_999];
        let acc = [8u8, 9, 10, 8, 11, 7];
        for s in [0i64, 1, 5_000, 8_192, 11_000, 16_384] {
            let (g_mlp, g_tor) = torzweig_rueckwaerts(&g, &geteilt, s, f, &acc);
            for (i, x) in g.iter().enumerate() {
                let exakt = i128::from(*x) * i128::from(s);
                let ist = i128::from(g_mlp[i]) << f;
                assert!((ist - exakt).abs() <= 1i128 << (f - 1), "s {s}, Kanal {i}: {} statt {exakt}/2^f", g_mlp[i]);
            }
            // Gemeinsamer Nenner 2^(12 + 2f), 12 >= jedes acc.
            let mut zaehler: i128 = 0;
            for i in 0..g.len() {
                zaehler += (i128::from(g[i]) * i128::from(geteilt[i])) << (12 - acc[i]);
            }
            let zaehler = zaehler * i128::from(s) * i128::from((1i64 << f) - s);
            let nenner_bits = 12 + 2 * u32::from(f);
            let ist = i128::from(g_tor) << nenner_bits;
            let abw = (ist - zaehler).abs();
            // Drei Rundungen, jede hoechstens eine halbe Einheit ihrer Stufe;
            // die erste je Kanal, also bis zu sechs halbe Einheiten.
            assert!(abw <= 5i128 << nenner_bits, "s {s}: Tor {g_tor}, exakt {zaehler} / 2^{nenner_bits}");
        }
        // Ohne Tor (s = 0) und bei offenem Tor (s = 2^f) ist die Ableitung null.
        assert_eq!(torzweig_rueckwaerts(&g, &geteilt, 0, f, &acc).1, 0);
        assert_eq!(torzweig_rueckwaerts(&g, &geteilt, 1 << f, f, &acc).1, 0);
    }
}

#[cfg(test)]
mod raster {
    use super::*;

    /// Eine ternaere 1x128-Matrix mit dem Betrag `b` in ihrer einen Gruppe.
    fn ternaer(b: i16) -> crate::model::QTensor {
        let muster = vec![0b1010_1010u8 as i8; integer_llm_kernels::ternaer::BYTES_JE_GRUPPE];
        let daten = crate::model::Ternaerdaten::neu(
            crate::model::Gewichtsdaten::Speicher(muster),
            crate::loader::Kopfdaten::Speicher(vec![b]),
            1,
            integer_llm_kernels::ternaer::GRUPPE,
        )
        .expect("Ternaerdaten");
        crate::model::QTensor {
            data: std::sync::Arc::new(crate::model::Gewichtsdaten::Ternaer(Box::new(daten))),
            shape: vec![1, integer_llm_kernels::ternaer::GRUPPE],
            shifts: vec![7],
            drehung: None,
            karte: Default::default(),
        }
    }

    /// ⛔️ **Fund 517:** Ein Betrag bis 127 ist im Raster des Trainings, einer
    /// darueber nicht; int8 ist es ohnehin.
    #[test]
    fn ein_betrag_ueber_127_ist_zu_fein() {
        assert!(!ternaer_zu_fein(&ternaer(127)));
        assert!(!ternaer_zu_fein(&ternaer(-127)));
        assert!(ternaer_zu_fein(&ternaer(128)));
        assert!(ternaer_zu_fein(&ternaer(-6692)));
        let int8 = crate::model::QTensor::aus_speicher(vec![127; 4], vec![2, 2], vec![0, 0]);
        assert!(!ternaer_zu_fein(&int8));
    }
}

#[cfg(test)]
mod zustandsmischer {
    use super::*;

    fn matrix(n: usize) -> Vec<Master> {
        vec![0; n]
    }

    /// ⚑ **Die Wuerfelbereiche eines Zustandsmischers folgen den Laengen**
    /// wie die der Achtsamkeit (Fund 518): sechs Bereiche ohne Ueberlappung,
    /// dahinter Router, Experten und der geteilte Experte.
    #[test]
    fn der_versatz_eines_zustandsmischers_folgt_den_laengen() {
        let mischer = Mischerstand::Zustand(Box::new([
            matrix(12 * 4),
            matrix(6 * 4),
            matrix(2 * 4),
            matrix(2 * 4),
            matrix(4 * 6),
            matrix(12 * 4),
        ]));
        let v = Gemischversatz::neu(mischer.matrizen(), 3 * 4, 4, 5, 2, None);
        assert_eq!(v.mischer, vec![0, 48, 72, 80, 88, 112]);
        assert_eq!(v.router, 160);
        assert_eq!(v.experte(0, 0), 172);
        assert_eq!(v.experte(1, 2), 172 + 60 + 40);
    }

    /// ⚑ **Die Kennungen haengen am Mischer**, und die Auswahl zaehlt die
    /// Zustandsschicht wie die Achtsamkeit nicht zum MLP-Teil.
    #[test]
    fn die_kennungen_des_zustandsmischers() {
        let mischer = Mischerstand::Zustand(Box::new(std::array::from_fn(|_| matrix(4))));
        assert_eq!(mischer.kennung(4), Matrixkennung::Zustand(4));
        let achtsam = Mischerstand::Achtsamkeit(Box::new(std::array::from_fn(|_| matrix(4))));
        assert_eq!(achtsam.kennung(3), Matrixkennung::Aufmerksamkeit(3));
        for n in 0..6 {
            assert!(Auswahl::Alles.erlaubt(Matrixkennung::Zustand(n)));
            assert!(!Auswahl::NurMlp.erlaubt(Matrixkennung::Zustand(n)));
            assert!(!Auswahl::NurAbwaerts.erlaubt(Matrixkennung::Zustand(n)));
        }
        let mut stand = Ebenenstand::Gemisch {
            mischer,
            router: matrix(4),
            geteilt: None,
            experten: std::collections::BTreeMap::new(),
        };
        assert!(stand.matrix_mut(Matrixkennung::Zustand(5)).is_some());
        // Die beiden Haelften der Projektionen ergeben zusammen die drei.
        for n in 0..6 {
            let k = Matrixkennung::Zustand(n);
            assert_eq!(
                Auswahl::NurEingangsprojektionen.erlaubt(k) || Auswahl::NurAusgangsprojektion.erlaubt(k),
                Auswahl::NurZustandsprojektionen.erlaubt(k),
                "Zustand({n})"
            );
            assert!(!(Auswahl::NurEingangsprojektionen.erlaubt(k) && Auswahl::NurAusgangsprojektion.erlaubt(k)));
        }
        assert!(Auswahl::NurAusgangsprojektion.erlaubt(Matrixkennung::Zustand(4)));
        assert!(!Auswahl::NurAusgangsprojektion.erlaubt(Matrixkennung::Router));
        assert!(stand.matrix_mut(Matrixkennung::Aufmerksamkeit(0)).is_none());
        assert_eq!(stand.matrizen().len(), 7, "sechs des Mischers und der Router");
    }

    /// 📌 **`mischer` meint auch die Achtsamkeit einer dichten Ebene**
    /// (2026-12-25): `Dicht(0)` bis `Dicht(3)` sind q, k, v, o, die drei
    /// dahinter der Block; vorher lernte `--auswahl mischer` dort nichts.
    #[test]
    fn mischer_auch_in_der_dichten_ebene() {
        for n in 0..7u8 {
            let k = Matrixkennung::Dicht(n);
            assert_eq!(Auswahl::NurMischer.erlaubt(k), n < 4, "Dicht({n})");
            assert_eq!(Auswahl::NurMlp.erlaubt(k), n >= 4, "Dicht({n})");
            assert!(!(Auswahl::NurMischer.erlaubt(k) && Auswahl::NurMlp.erlaubt(k)));
            for a in 0..4u8 {
                assert_eq!(Auswahl::NurAufmerksamkeit(a).erlaubt(k), a == n, "q, k, v, o: {a} gegen Dicht({n})");
            }
        }
    }
}

#[cfg(test)]
mod standdatei {
    use super::*;

    /// Eine Gemischebene mit Zustandsmischer und den genannten Experten,
    /// jeder mit eigenen Werten, damit eine Verwechslung auffaellt.
    fn gemisch(experten: &[(u16, i32)]) -> Ebenenstand {
        Ebenenstand::Gemisch {
            mischer: Mischerstand::Zustand(Box::new(std::array::from_fn(|k| vec![k as i32 + 1; 4]))),
            router: vec![9; 4],
            geteilt: None,
            experten: experten
                .iter()
                .map(|(nr, w)| (*nr, [vec![*w; 6], vec![*w + 1; 6], vec![*w + 2; 4]]))
                .collect(),
        }
    }

    fn gewichte(master: Vec<Ebenenstand>) -> Shardgewichte {
        let anfang = master.iter().map(|_| gemisch(&[])).collect();
        Shardgewichte { master, form: Formregel::Einheitlich(Gewichtsform::Int8), anfang, von: 5, bis: 6, nur_experten: Vec::new(), feste_halden: Vec::new(), feste: Vec::new(), anfang_quellen: Vec::new() }
    }

    fn werte(g: &Shardgewichte) -> Vec<Vec<Master>> {
        g.master.iter().flat_map(|s| s.matrizen().iter().map(|m| m.to_vec()).collect::<Vec<_>>()).collect()
    }

    fn datei(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("myl-{name}-{}.bin", std::process::id()))
    }

    /// ⚑ **Fund 520: Ein Gemischstand kommt mit seinen Experten zurueck**,
    /// auch in einen Stand, der andere oder gar keine traegt. Der Experte 8
    /// des Ziels ist nicht im Stand und muss gehen; 3 und 17 kommen dazu.
    #[test]
    fn ein_gemischstand_kommt_mit_seinen_experten_zurueck() {
        let a = gewichte(vec![gemisch(&[(3, 30), (17, 170)])]);
        let d = datei("gemischstand");
        stand_schreiben(&a, &d).expect("schreiben");

        let mut b = gewichte(vec![gemisch(&[(8, 80)])]);
        stand_lesen(&mut b, &d).expect("lesen");
        assert_eq!(b.master[0].expertennummern(), vec![3, 17]);
        assert_eq!(werte(&b), werte(&a), "der gelesene Stand ist nicht der geschriebene");

        let mut leer = gewichte(vec![gemisch(&[])]);
        stand_lesen(&mut leer, &d).expect("lesen in einen frischen Stand");
        assert_eq!(werte(&leer), werte(&a), "ein frischer Stand bekommt die Experten nicht");
        let _ = std::fs::remove_file(&d);
    }

    /// 📌 **Ein Stand nach der alten Kennung ohne Nummern wird bei einem
    /// Gemisch abgelehnt**, statt die Experten zu raten.
    #[test]
    fn ein_alter_gemischstand_wird_abgelehnt() {
        let a = gewichte(vec![gemisch(&[(3, 30)])]);
        let d = datei("gemischstand-alt");
        stand_schreiben(&a, &d).expect("schreiben");
        // Von Hand in die alte Form: Kennung 1, Gesamtzahl statt fester Zahl,
        // keine Nummern.
        let neu = std::fs::read(&d).expect("lesen");
        let mut alt = b"MYLSTAND1".to_vec();
        alt.extend_from_slice(&neu[9..17]);
        alt.extend_from_slice(&10u32.to_ne_bytes());
        alt.extend_from_slice(&neu[17 + 4 + 4 + 2..]);
        std::fs::write(&d, alt).expect("schreiben");

        let mut b = gewichte(vec![gemisch(&[])]);
        let f = stand_lesen(&mut b, &d).expect_err("ein alter Gemischstand wurde angenommen");
        assert!(f.contains("feste Matrizen"), "der Grund wird nicht genannt: {f}");
        let _ = std::fs::remove_file(&d);
    }

    /// Eine dichte Ebene, fuer die der Stand Experten nennt, ist ein Stand
    /// fuer ein anderes Modell.
    #[test]
    fn experten_an_einer_dichten_ebene_werden_abgelehnt() {
        let mut dicht = Ebenenstand::Dicht(Box::new(std::array::from_fn(|_| vec![0; 4])));
        assert!(dicht.experten_setzen(&[]).is_ok());
        assert!(dicht.experten_setzen(&[1]).is_err());
    }

    /// Und was nach dem letzten Wert noch steht, ist kein Stand dieses Bereichs.
    #[test]
    fn ueberzaehlige_bytes_werden_abgelehnt() {
        let a = gewichte(vec![gemisch(&[(3, 30)])]);
        let d = datei("gemischstand-lang");
        stand_schreiben(&a, &d).expect("schreiben");
        let mut roh = std::fs::read(&d).expect("lesen");
        roh.extend_from_slice(&[0, 0, 0, 0]);
        std::fs::write(&d, roh).expect("schreiben");
        let mut b = gewichte(vec![gemisch(&[])]);
        assert!(stand_lesen(&mut b, &d).is_err());
        let _ = std::fs::remove_file(&d);
    }
}

#[cfg(test)]
mod formregel {
    use super::*;
    use crate::model::{Gewichtsdaten, QTensor, Ternaerdaten};

    fn int8_tensor() -> QTensor {
        QTensor { data: std::sync::Arc::new(Gewichtsdaten::Speicher(vec![1; 256])), shape: vec![2, 128], shifts: vec![4, 4], drehung: None, karte: Default::default() }
    }

    fn ternaerer_tensor() -> QTensor {
        let gepackt = integer_llm_kernels::ternaer::packen(&[3i8; 256], 128).expect("ternaer");
        let muster = Gewichtsdaten::Speicher(gepackt.muster.iter().map(|&b| b as i8).collect());
        let daten = Ternaerdaten::neu(muster, crate::loader::Kopfdaten::Speicher(gepackt.betraege), 2, 128).expect("Matrix");
        QTensor { data: std::sync::Arc::new(Gewichtsdaten::Ternaer(Box::new(daten))), shape: vec![2, 128], shifts: vec![4, 4], drehung: None, karte: Default::default() }
    }

    /// ⚑ **Ein ternaeres Artefakt bestimmt die Form je Matrix**, eine
    /// Umwandlung macht alles ternaer, was ternaer sein kann, ein int8-Modell
    /// nichts.
    #[test]
    fn die_form_folgt_der_regel() {
        let (i, t) = (int8_tensor(), ternaerer_tensor());
        assert!(t.ist_ternaer() && !i.ist_ternaer());
        assert_eq!(Formregel::WieArtefakt.fuer(&t), Gewichtsform::Ternaer);
        assert_eq!(Formregel::WieArtefakt.fuer(&i), Gewichtsform::Int8, "eine int8-Insel im ternaeren Artefakt");
        assert_eq!(Formregel::Einheitlich(Gewichtsform::Ternaer).fuer(&i), Gewichtsform::Ternaer, "Umwandlung");
        assert_eq!(Formregel::Einheitlich(Gewichtsform::Int8).fuer(&i), Gewichtsform::Int8);
    }
}

#[cfg(test)]
mod vierstrom_v1a_proben {
    use super::*;

    /// Das Zufallsmodell der Bauart mit vier Stroemen (`MYL_VIERSTROM_MINI`,
    /// gebaut mit `tests/test_flashnext_mini.py` und `MYL_FLASHNEXT_BEHALTEN`).
    fn mini() -> Option<IntegerModel> {
        let p = std::env::var_os("MYL_VIERSTROM_MINI")?;
        Some(crate::loader::load_model(std::path::Path::new(&p)).expect("das Zufallsmodell laedt"))
    }

    fn folgen(vokabular: usize) -> Vec<Vec<usize>> {
        let mut s = 0x2545_F491_4F6C_DD1Du64;
        (0..2)
            .map(|_| {
                (0..12)
                    .map(|_| {
                        s ^= s << 13;
                        s ^= s >> 7;
                        s ^= s << 17;
                        2 + (s % (vokabular as u64 - 2)) as usize
                    })
                    .collect()
            })
            .collect()
    }

    fn mittlerer_verlust(logits: &[Vec<Vec<i32>>], folgen: &[Vec<usize>]) -> f64 {
        let (mut summe, mut anzahl) = (0.0f64, 0usize);
        for (lf, folge) in logits.iter().zip(folgen) {
            for (pos, l) in lf.iter().enumerate() {
                let w: Vec<f64> = l.iter().map(|&v| f64::from(v) / 65536.0).collect();
                let mx = w.iter().cloned().fold(f64::MIN, f64::max);
                let z: f64 = w.iter().map(|v| (v - mx).exp()).sum();
                summe += -(w[folge[pos + 1]] - mx - z.ln());
                anzahl += 1;
            }
        }
        summe / anzahl as f64
    }

    /// ⛔️ **V2 mit nur der letzten Ebene ist V1b**: dieselben Logits und
    /// derselbe Abdruck der angewandten Schritte, zwei Schritte lang.
    #[test]
    fn v2_gleich_v1b() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let v = Shardvorgaben { von: l - 1, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        let (eingaenge, mitten) = vierstrom_abgriffe(&m, &fs);
        let mut g1 = Shardgewichte::aus_modell(&m, l - 1, l).expect("Gewichte");
        let mut g2 = Shardgewichte::aus_modell(&m, l - 1, l).expect("Gewichte");
        for schritt in 0..2u64 {
            let vs = Shardvorgaben { schritt, ..v };
            let (mut s1, mut s2) = (Sammlung::normiert(), Sammlung::normiert());
            let a = vierstrom_letzte_ebene_lernen(&m, &mut g1, &vs, &fs, &eingaenge, &mitten, &mut Fortschreibung::Sammeln(&mut s1)).expect("V1b");
            let b = vierstrom_ebenen_lernen(&m, &mut g2, &vs, &fs, &eingaenge, true, &mut Fortschreibung::Sammeln(&mut s2)).expect("V2");
            assert_eq!(a, b, "Schritt {schritt}: Logits verschieden");
            let (r1, r2) = (sammlung_anwenden(&s1, &mut g1, &vs), sammlung_anwenden(&s2, &mut g2, &vs));
            assert_eq!(r1.abdruck, r2.abdruck, "Schritt {schritt}: Abdruck verschieden");
        }
    }

    /// ⛔️ **V2 ueber zwei Ebenen**: vor dem Schritt dieselben Logits wie die
    /// Inferenz (V1a auf den Mitten der Inferenz; die Ebene darunter mischt
    /// rekurrent, also ist das auch der Abgleich des Zustandsweges), danach
    /// sinkt der Verlust in jedem Schritt und tiefer als mit einer Ebene.
    #[test]
    fn v2_zwei_ebenen_lernen() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let (_, mitten) = vierstrom_abgriffe(&m, &fs);
        let mut g0 = Shardgewichte::aus_modell(&m, l - 1, l).expect("Gewichte");
        let v0 = Shardvorgaben { von: l - 1, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        let inferenz = vierstrom_letztes_gemisch_lernen(&m, &mut g0, &v0, &fs, &mitten, &mut Fortschreibung::Messen).expect("V1a");
        let lauf = |von: usize| -> Vec<f64> {
            let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &fs, von);
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("Gewichte");
            let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
            let mut verluste = Vec::new();
            for schritt in 0..5u64 {
                let vs = Shardvorgaben { schritt, ..v };
                let mut sm = Sammlung::normiert();
                let lg = vierstrom_ebenen_lernen(&m, &mut gew, &vs, &fs, &eingaenge, true, &mut Fortschreibung::Sammeln(&mut sm)).expect("V2");
                if schritt == 0 {
                    assert_eq!(lg, inferenz, "ab Ebene {von}: vor dem Schritt nicht die Logits der Inferenz");
                }
                assert!(sammlung_anwenden(&sm, &mut gew, &vs).aus_der_form.is_none());
                verluste.push(mittlerer_verlust(&lg, &fs));
            }
            verluste
        };
        let eine = lauf(l - 1);
        let zwei = lauf(l - 2);
        eprintln!("V2 eine Ebene {eine:?}\nV2 zwei Ebenen {zwei:?}");
        for w in zwei.windows(2) {
            assert!(w[1] < w[0], "zwei Ebenen: der Verlust sinkt nicht in jedem Schritt: {zwei:?}");
        }
        assert!(zwei.last() < eine.last(), "zwei Ebenen lernen nicht mehr als eine: {zwei:?} gegen {eine:?}");
    }

    /// ⚑ **Verlust nur auf der Antwort** (2026-12-21): Mit der ersten
    /// zaehlenden Position hinter dem Folgenende bewegt ein Schritt nichts;
    /// mit Position 0 ist er bitgleich mit dem ohne Maske; dazwischen bewegt
    /// er etwas anderes als ohne Maske.
    #[test]
    fn v2_verlust_nur_auf_der_antwort() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let von = l - 2;
        let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &fs, von);
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        // Verglichen werden die Master vor und nach dem Anwenden
        // (`bewegte_gewichte` zaehlt gegen das Original und ist schon vor
        // jedem Schritt nicht null).
        let flach = |g: &Shardgewichte| -> Vec<Vec<i32>> { g.master.iter().flat_map(|e| e.matrizen().into_iter().map(|x| x.to_vec()).collect::<Vec<_>>()).collect() };
        let schritt = |ab: Option<Vec<usize>>| -> (usize, Vec<Vec<i32>>) {
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("Gewichte");
            let mut sm = Sammlung::normiert();
            if let Some(a) = ab {
                sm.verlust_ab_setzen(a);
            }
            vierstrom_ebenen_lernen(&m, &mut gew, &v, &fs, &eingaenge, true, &mut Fortschreibung::Sammeln(&mut sm)).expect("V2");
            // 📌 Erst nach dem Sammeln: Experten bekommen ihren Master beim
            // ersten Aufruf, davor ist die flache Liste kuerzer.
            let frisch = flach(&gew);
            let erg = sammlung_anwenden(&sm, &mut gew, &v);
            let neu = flach(&gew);
            let _ = erg;
            (neu.iter().flatten().zip(frisch.iter().flatten()).filter(|(a, b)| a != b).count(), neu)
        };
        let (ohne_n, ohne) = schritt(None);
        assert!(ohne_n > 0, "ohne Maske bewegt sich nichts");
        let (null_n, null) = schritt(Some(vec![0; fs.len()]));
        assert_eq!((null_n, &null), (ohne_n, &ohne), "Maske ab 0 ist nicht bitgleich mit ohne Maske");
        let (hinten_n, _) = schritt(Some(fs.iter().map(|f| f.len()).collect()));
        assert_eq!(hinten_n, 0, "Maske hinter dem Ende bewegt trotzdem Gewichte");
        let (mitte_n, mitte) = schritt(Some(fs.iter().map(|f| f.len() / 2).collect()));
        assert!(mitte_n > 0 && mitte != ohne, "Maske in der Mitte wirkt nicht");
    }

    /// **Das Gewicht der Entscheidungstoken wirkt, und Gewicht 1 aendert
    /// nichts.** Gewicht 1 auf einem Bereich ist bitgleich mit ohne; Gewicht 8
    /// auf einem Bereich in der zweiten Haelfte bewegt die Master anders; ein
    /// Bereich hinter dem Ende ist wie ohne.
    #[test]
    fn v2_gewicht_der_entscheidungstoken() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let von = l - 2;
        let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &fs, von);
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        let flach = |g: &Shardgewichte| -> Vec<Vec<i32>> { g.master.iter().flat_map(|e| e.matrizen().into_iter().map(|x| x.to_vec()).collect::<Vec<_>>()).collect() };
        type Kern = Option<(Vec<Vec<(usize, usize)>>, i32)>;
        let schritt = |kern: Kern| -> Vec<Vec<i32>> {
            let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("Gewichte");
            let mut sm = Sammlung::normiert();
            if let Some((sp, w)) = kern {
                sm.kern_setzen(sp, w);
            }
            vierstrom_ebenen_lernen(&m, &mut gew, &v, &fs, &eingaenge, true, &mut Fortschreibung::Sammeln(&mut sm)).expect("V2");
            let _ = sammlung_anwenden(&sm, &mut gew, &v);
            flach(&gew)
        };
        let hinten: Vec<Vec<(usize, usize)>> = fs.iter().map(|f| vec![(f.len() / 2, f.len())]).collect();
        let ohne = schritt(None);
        assert_eq!(schritt(Some((hinten.clone(), 1))), ohne, "Gewicht 1 ist nicht bitgleich mit ohne");
        assert_ne!(schritt(Some((hinten, 8))), ohne, "Gewicht 8 wirkt nicht");
        let jenseits: Vec<Vec<(usize, usize)>> = fs.iter().map(|f| vec![(f.len() + 5, f.len() + 9)]).collect();
        assert_eq!(schritt(Some((jenseits, 8))), ohne, "ein Bereich hinter dem Ende wirkt");
    }

    /// ⛔️ **Der Gradient nach dem Eingang zweier Ebenen gegen endliche
    /// Differenzen.** Der Eingang der Ebene `L-2` an einer Position wird in
    /// zufaelligen Richtungen gestoert; die gemessene Aenderung des Verlusts
    /// (Summe ueber die Positionen) gegen die vorhergesagte
    /// `sum_c dx_c / 2^G * delta_c / 2^frac_c`: Steigung nahe 1, enger
    /// Zusammenhang. 📌 Die Probe ist da, weil „der Verlust sinkt" einen
    /// fehlenden Torblockanteil im Gradienten zwischen den Ebenen nicht
    /// bemerkt hat (Mutation am 2026-12-18).
    #[test]
    fn v2_eingangsgradient_gegen_differenzen() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs: Vec<Vec<usize>> = folgen(m.vocab_size).into_iter().take(1).collect();
        let l = m.num_layers;
        let von = l - 2;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let v = Shardvorgaben { von, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &fs, von);
        let mut gew = Shardgewichte::aus_modell(&m, von, l).expect("Gewichte");
        let mut ab = Vec::new();
        let lg = vierstrom_ebenen_innen(&m, &mut gew, &v, &fs, &eingaenge, true, &mut Fortschreibung::Messen, Some(&mut ab)).expect("V2");
        let n = (fs[0].len() - 1) as f64;
        let basis = mittlerer_verlust(&lg, &fs) * n;
        let fracs = m.vierstrom.as_deref().expect("vier Stroeme").eingang(von).to_vec();
        let p0 = 2usize;
        // 📌 Bei 32 bis 96 Stufen ueberdeckt das Runden der Ganzzahlrechnung
        //    die Aenderung (Zusammenhang 0,34 bis 0,82); ab 256 traegt sie
        //    (0,96), bei 768 0,99.
        const GROESSE: i32 = 768;
        let dx = &ab[0][0][p0];
        let mut zustand = 0x9e37_79b9_7f4a_7c15u64;
        let (mut vorher, mut gemessen) = (Vec::new(), Vec::new());
        for _ in 0..60 {
            let mut gestoert = eingaenge.clone();
            let mut erwartet = 0.0f64;
            for (c, w) in gestoert[0][p0].iter_mut().enumerate() {
                zustand = zustand.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let d: i32 = if zustand >> 63 == 1 { GROESSE } else { -GROESSE };
                *w = (i32::from(*w) + d).clamp(-32768, 32767) as i16;
                erwartet += f64::from(dx[c]) / f64::from(1u32 << VIERSTROM_G_FRAC) * f64::from(d) / f64::from(1u32 << fracs[c]);
            }
            let lg2 = vierstrom_ebenen_lernen(&m, &mut gew, &v, &fs, &gestoert, true, &mut Fortschreibung::Messen).expect("V2");
            vorher.push(erwartet);
            gemessen.push(mittlerer_verlust(&lg2, &fs) * n - basis);
        }
        let k = vorher.len() as f64;
        let (mx, my) = (vorher.iter().sum::<f64>() / k, gemessen.iter().sum::<f64>() / k);
        let sxy: f64 = vorher.iter().zip(&gemessen).map(|(a, b)| (a - mx) * (b - my)).sum();
        let sxx: f64 = vorher.iter().map(|a| (a - mx) * (a - mx)).sum();
        let syy: f64 = gemessen.iter().map(|b| (b - my) * (b - my)).sum();
        let steigung = sxy / sxx;
        let r = sxy / (sxx * syy).sqrt();
        eprintln!("V2 Eingangsgradient: Steigung {steigung:.3}, Zusammenhang {r:.3}");
        assert!((0.85..1.15).contains(&steigung), "Steigung {steigung}");
        assert!(r > 0.97, "Zusammenhang {r}");
    }

    /// ⛔️ **Die Mischerhaelfte gegen endliche Differenzen**, an der
    /// Aufmerksamkeit (`L-1`).
    ///
    /// ⚠️ **Nicht am Zustandsmischer des Zufallsmodells**: Dessen ganzzahliger
    /// Vorwaertsweg springt (leise Wertkoepfe, von der torgesteuerten Norm
    /// aufgeblasen; Stufen der SiLU-Tabelle, siehe `zustandsrueckprobe`), und die
    /// Messung war weder in zufaelligen Richtungen noch gegen den Gradienten
    /// monoton in der Schrittweite (2026-12-18). Die Zustandshaelfte prueft
    /// `vierstrom_rueckprobe` am echten Modell.
    /// Verlust
    /// `L = sum_p sum_c r_pc * x_mitte_pc` mit festem Zufall `r` (reell), also
    /// ohne Gemisch: Dessen Expertenwahl kippt bei jeder Stoerung und macht
    /// den Verlust des ganzen Netzes sprunghaft (gemessen: gleiche Streuung bei
    /// 24 und 768 Stufen). Gestoert wird senkrecht zum Anteil ueber die
    /// Identitaet des Einspeisens; dann misst die Probe allein den Weg ueber
    /// Torblock vor dem Mischer und Mischer. Zentrale Differenzen.
    /// 📌 Ohne die Projektion traegt dieser Weg am Zufallsmodell rund 3 % der
    /// Aenderung, und ein fehlender Anteil, eine fehlende Umrechnung der Skala
    /// oder ein fehlendes `dt` blieben in den Proben des ganzen Netzes still
    /// (Mutationen am 2026-12-18).
    #[test]
    fn mischerhaelfte_gegen_differenzen() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs: Vec<Vec<usize>> = folgen(m.vocab_size).into_iter().take(1).collect();
        let l = m.num_layers;
        let vs = m.vierstrom.as_deref().expect("vier Stroeme");
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let groesse: f64 = 1024.0;
        for e in [l - 1] {
            let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &fs, e);
            let x = &eingaenge[0];
            let gew = Shardgewichte::aus_modell(&m, e, e + 1).expect("Gewichte");
            let Ebenenstand::Gemisch { mischer, .. } = &gew.master[0] else { panic!("Gemisch erwartet") };
            let ebene = &m.layers[e];
            let Feedforward::Moe(moe) = &ebene.ffn else { panic!("Gemisch erwartet") };
            let is = moe.experts[0].gate_proj.shape[0];
            let a_v = vorgaben_der_ebene(&m, &ebene.scales, e, is, 0, 1, nenner, Gewichtsform::Int8).bloecke().0;
            let fm = vs.ebenen[e].vor_gemisch.ein_fracs.clone();
            let fx = vs.eingang(e).to_vec();
            let mut zustand = 0x2545_f491_4f6c_dd1du64 ^ e as u64;
            let mut zufall = || {
                zustand = zustand.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                zustand >> 33
            };
            // r auf G_FRAC: dL/dx_mitte (reell) = r / 2^G, bis +-0,25. 📌 Mit
            // reell +-0,001 ging die Aenderung im Runden des Vorwaertsweges
            // unter (Steigung 0,71, Zusammenhang 0,82).
            let halb = 1i64 << (VIERSTROM_G_FRAC - 2);
            let r: Vec<Vec<i32>> =
                (0..x.len()).map(|_| (0..fm.len()).map(|_| ((zufall() as i64 % (2 * halb)) - halb) as i32).collect()).collect();
            let verlust = |xs: &[Vec<i16>]| -> f64 {
                let (_, mitten) = mischerhaelfte_vorwaerts(&m, e, xs, mischer, gew.form, a_v).expect("vorwaerts");
                mitten
                    .iter()
                    .zip(&r)
                    .map(|(mz, rz)| {
                        mz.iter().zip(rz).zip(&fm).map(|((&w, &g), &f)| f64::from(g) / f64::from(1u32 << VIERSTROM_G_FRAC) * f64::from(w) / f64::from(1u32 << f)).sum::<f64>()
                    })
                    .sum()
            };
            let (h, _) = mischerhaelfte_vorwaerts(&m, e, x, mischer, gew.form, a_v).expect("vorwaerts");
            let (dx, rest, _) = mischerhaelfte_rueckwaerts(&m, e, h, &r, a_v, true);
            let dx = dx.expect("verlangt");
            let p0 = 2usize;
            let w_rest: Vec<f64> = rest[p0].iter().zip(&fx).map(|(&g, &f)| f64::from(g) / f64::from(1u32 << f)).collect();
            let w_misch: Vec<f64> = dx[p0].iter().zip(&rest[p0]).zip(&fx).map(|((&a, &b), &f)| f64::from(a - b) / f64::from(1u32 << f)).collect();
            let ww: f64 = w_rest.iter().map(|v| v * v).sum();
            let (mut vorher, mut gemessen) = (Vec::new(), Vec::new());
            for _ in 0..60 {
                let roh: Vec<f64> = (0..fx.len()).map(|_| if zufall() & 1 == 1 { groesse } else { -groesse }).collect();
                let anteil: f64 = roh.iter().zip(&w_rest).map(|(a, b)| a * b).sum::<f64>() / ww;
                let d: Vec<i32> = roh.iter().zip(&w_rest).map(|(a, b)| (a - anteil * b).round() as i32).collect();
                let seite = |vz: i32| {
                    let mut xs = x.clone();
                    for (w, dc) in xs[p0].iter_mut().zip(&d) {
                        *w = (i32::from(*w) + vz * dc).clamp(-32768, 32767) as i16;
                    }
                    verlust(&xs)
                };
                gemessen.push((seite(1) - seite(-1)) / 2.0);
                vorher.push(d.iter().zip(&w_misch).map(|(&dc, w)| f64::from(dc) * w / f64::from(1u32 << VIERSTROM_G_FRAC)).sum::<f64>());
            }
            let k = vorher.len() as f64;
            let (mx, my) = (vorher.iter().sum::<f64>() / k, gemessen.iter().sum::<f64>() / k);
            let sxy: f64 = vorher.iter().zip(&gemessen).map(|(a, b)| (a - mx) * (b - my)).sum();
            let sxx: f64 = vorher.iter().map(|a| (a - mx) * (a - mx)).sum();
            let syy: f64 = gemessen.iter().map(|b| (b - my) * (b - my)).sum();
            let (steigung, zus) = (sxy / sxx, sxy / (sxx * syy).sqrt());
            eprintln!("Mischerhaelfte Ebene {e}: Steigung {steigung:.3}, Zusammenhang {zus:.3}");
            assert!((0.85..1.15).contains(&steigung), "Ebene {e}: Steigung {steigung}");
            assert!(zus > 0.95, "Ebene {e}: Zusammenhang {zus}");
        }
    }

    /// ⛔️ **Der Gradient kommt richtig durch die obere Ebene**: Nur die
    /// untere Ebene bewegt (die Schritte der oberen verworfen), sinkt der
    /// Verlust; mit umgedrehtem Vorzeichen (Gegenprobe, umgedrehte Summen) steigt er.
    #[test]
    fn v2_nur_die_untere_ebene() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let (eingaenge, _) = vierstrom_abgriffe_ab(&m, &fs, l - 2);
        let lauf = |umgedreht: bool| -> Vec<f64> {
            let mut gew = Shardgewichte::aus_modell(&m, l - 2, l).expect("Gewichte");
            let v = Shardvorgaben { von: l - 2, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
            let mut verluste = Vec::new();
            for schritt in 0..4u64 {
                let vs = Shardvorgaben { schritt, ..v };
                let mut sm = Sammlung::normiert();
                let lg = vierstrom_ebenen_lernen(&m, &mut gew, &vs, &fs, &eingaenge, true, &mut Fortschreibung::Sammeln(&mut sm)).expect("V2");
                sm.ebene_verwerfen(1);
                if umgedreht {
                    sm.vorzeichen_umdrehen();
                }
                sammlung_anwenden(&sm, &mut gew, &vs);
                verluste.push(mittlerer_verlust(&lg, &fs));
            }
            verluste
        };
        let abwaerts = lauf(false);
        let aufwaerts = lauf(true);
        eprintln!("V2 nur unten {abwaerts:?}\nV2 nur unten, Vorzeichen umgedreht {aufwaerts:?}");
        assert!(abwaerts.last() < abwaerts.first(), "nur die untere Ebene: der Verlust sinkt nicht: {abwaerts:?}");
        assert!(aufwaerts.last() > aufwaerts.first(), "Gegenprobe: mit umgedrehtem Vorzeichen sinkt er auch: {aufwaerts:?}");
    }

    /// ⛔️ **Messen gibt dieselben Logits wie Lernen** (V1a und V1b) und laesst
    /// die Master stehen.
    #[test]
    fn messen_gleich_lernen() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let v = Shardvorgaben { von: l - 1, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        let (eingaenge, mitten) = vierstrom_abgriffe(&m, &fs);
        let mut gew = Shardgewichte::aus_modell(&m, l - 1, l).expect("Gewichte");
        let mut sm = Sammlung::normiert();
        let a = vierstrom_letztes_gemisch_lernen(&m, &mut gew, &v, &fs, &mitten, &mut Fortschreibung::Sammeln(&mut sm)).expect("V1a");
        let b = vierstrom_letztes_gemisch_lernen(&m, &mut gew, &v, &fs, &mitten, &mut Fortschreibung::Messen).expect("V1a messen");
        assert_eq!(a, b);
        if matches!(m.layers[l - 1].mischer, crate::model::Mischer::Achtsamkeit(_)) {
            let c = vierstrom_letzte_ebene_lernen(&m, &mut gew, &v, &fs, &eingaenge, &mitten, &mut Fortschreibung::Messen).expect("V1b messen");
            assert_eq!(a, c);
        }
    }

    /// ⛔️ **V1b am Zufallsmodell**: Mischer und Gemisch der letzten Ebene
    /// lernen; vor dem Schritt dieselben Logits wie V1a (die Spur des Mischers
    /// ergibt dasselbe `x_mitte`, sonst Fehler), danach sinkt der Verlust, und
    /// zwar tiefer als mit dem Gemisch allein.
    #[test]
    fn die_letzte_ebene_lernt() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        if !matches!(m.layers[m.num_layers - 1].mischer, crate::model::Mischer::Achtsamkeit(_)) {
            eprintln!("die letzte Ebene des Zufallsmodells ist keine Aufmerksamkeit: Probe uebersprungen");
            return;
        }
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let v = Shardvorgaben { von: l - 1, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        let (eingaenge, mitten) = vierstrom_abgriffe(&m, &fs);
        let lauf = |mit_mischer: bool| -> Vec<f64> {
            let mut gew = Shardgewichte::aus_modell(&m, l - 1, l).expect("Gewichte");
            let mut verluste = Vec::new();
            for schritt in 0..5u64 {
                let vs = Shardvorgaben { schritt, ..v };
                let mut sm = Sammlung::normiert();
                let lg = if mit_mischer {
                    vierstrom_letzte_ebene_lernen(&m, &mut gew, &vs, &fs, &eingaenge, &mitten, &mut Fortschreibung::Sammeln(&mut sm)).expect("V1b")
                } else {
                    vierstrom_letztes_gemisch_lernen(&m, &mut gew, &vs, &fs, &mitten, &mut Fortschreibung::Sammeln(&mut sm)).expect("V1a")
                };
                assert!(sammlung_anwenden(&sm, &mut gew, &vs).aus_der_form.is_none());
                verluste.push(mittlerer_verlust(&lg, &fs));
            }
            verluste
        };
        let nur_gemisch = lauf(false);
        let ganze_ebene = lauf(true);
        eprintln!("V1a {nur_gemisch:?}\nV1b {ganze_ebene:?}");
        assert_eq!(nur_gemisch[0], ganze_ebene[0], "vor dem Schritt verschieden");
        for w in ganze_ebene.windows(2) {
            assert!(w[1] < w[0], "V1b: der Verlust sinkt nicht in jedem Schritt: {ganze_ebene:?}");
        }
        assert!(ganze_ebene.last() < nur_gemisch.last(), "V1b lernt nicht mehr als V1a: {ganze_ebene:?} gegen {nur_gemisch:?}");
    }

    /// ⛔️ **V1a am Zufallsmodell**: Vor dem ersten Schritt rechnet der
    /// Trainingsweg dieselben Logits wie die Inferenz (die Spur stimmt), und
    /// ueber Durchgaenge auf denselben Folgen sinkt der Verlust (der Rueckweg
    /// zeigt in die richtige Richtung).
    #[test]
    fn das_letzte_gemisch_lernt() {
        let Some(m) = mini() else {
            eprintln!("MYL_VIERSTROM_MINI nicht gesetzt: Probe uebersprungen");
            return;
        };
        let fs = folgen(m.vocab_size);
        let l = m.num_layers;
        let mut gew = Shardgewichte::aus_modell(&m, l - 1, l).expect("Gewichte der letzten Ebene");
        // Die Schrittweite von `trainingsguete` ohne Schalter.
        let nenner = crate::trainingsschleife::Trainingsvorgaben::vorgabe().lr_nenner;
        let v = Shardvorgaben { von: l - 1, bis: l, schritt: 0, lr_zaehler: 1, lr_nenner: nenner };
        // 1. Vor dem Schritt: dieselben Logits wie die Inferenz.
        let mut sammlung = Sammlung::neu();
        let mitten = vierstrom_mitten(&m, &fs);
        let vorher = vierstrom_letztes_gemisch_lernen(&m, &mut gew, &v, &fs, &mitten, &mut Fortschreibung::Sammeln(&mut sammlung)).expect("V1a");
        let lf = m.config.logit_frac_bits;
        for (folge, lf_folge) in fs.iter().zip(&vorher) {
            let mut cache = crate::kv_cache::KVCache::new(m.num_layers, m.num_kv_heads);
            for (pos, l_train) in lf_folge.iter().enumerate() {
                let l_inf = m.forward_token(folge[pos], pos, &mut cache);
                let (a, b) = (l_train.iter().enumerate().max_by_key(|x| x.1).map(|x| x.0), l_inf.iter().enumerate().max_by_key(|x| x.1).map(|x| x.0));
                assert_eq!(a, b, "Position {pos}: anderes wahrscheinlichstes Token");
                let abstand = l_train
                    .iter()
                    .zip(&l_inf)
                    .map(|(&t, &i)| (i64::from(t) - (i64::from(i) << (16 - lf))).abs())
                    .max()
                    .unwrap_or(0);
                assert!(abstand <= 1 << (16 - lf), "Position {pos}: Logits weichen um {abstand} ab");
            }
        }
        // 2. Lernen: mehrere Durchgaenge, der Verlust sinkt.
        let mut verluste = vec![mittlerer_verlust(&vorher, &fs)];
        for schritt in 1..=6u64 {
            let vs = Shardvorgaben { schritt, ..v };
            // Wie `trainingsguete --normiert`: sammeln, dann je Matrix auf ihr
            // Betragsmaximum normiert anwenden.
            let mut sm = Sammlung::normiert();
            let lg = vierstrom_letztes_gemisch_lernen(&m, &mut gew, &vs, &fs, &mitten, &mut Fortschreibung::Sammeln(&mut sm)).expect("V1a");
            let erg = sammlung_anwenden(&sm, &mut gew, &vs);
            assert!(erg.aus_der_form.is_none(), "Schritt {schritt}: die Uebertragungsform verlassen");
            verluste.push(mittlerer_verlust(&lg, &fs));
        }
        eprintln!("V1a Verluste: {verluste:?}");
        // ⚑ Der erste Wert ist vor jedem Schritt, der zweite ebenso (die
        //   Sammelrunde oben bewegt nichts); danach muss jeder Durchgang
        //   tiefer liegen. Gemessen 2026-12-18: 11,548 auf 11,406 in fuenf
        //   normierten Schritten.
        for w in verluste[1..].windows(2) {
            assert!(w[1] < w[0], "der Verlust sinkt nicht in jedem Schritt: {verluste:?}");
        }
        assert!(verluste.last().expect("Verluste") < &(verluste[0] * 0.995), "der Verlust sinkt zu wenig: {verluste:?}");
    }
}

#[cfg(test)]
mod expertenfilter_proben {
    use super::*;

    /// ⛔️ **Zwei Gewichte: Anfang und Kern** (2026-12-23). Im Anfangsbereich
    /// gilt das Anfangsgewicht, sonst im Kernbereich das Kerngewicht, sonst 1;
    /// ohne Anfangsgewicht wie bisher.
    #[test]
    fn anfang_und_kern_haben_eigene_gewichte() {
        let mut s = Sammlung::normiert();
        s.kern_setzen(vec![vec![(5, 9)]], 8);
        assert_eq!((s.kerngewicht(0, 4), s.kerngewicht(0, 5), s.kerngewicht(0, 8), s.kerngewicht(0, 9)), (1, 8, 8, 1));
        assert_eq!(s.kerngewicht(1, 5), 1, "eine Folge ohne Bereiche");
        s.kern_anfang_setzen(vec![vec![(2, 3)]], 32);
        assert_eq!((s.kerngewicht(0, 2), s.kerngewicht(0, 3), s.kerngewicht(0, 6)), (32, 1, 8));
        s.kern_anfang_setzen(vec![vec![(2, 3)]], 1);
        assert_eq!(s.kerngewicht(0, 2), 1, "Anfangsgewicht 1 heisst ungewichtet");
    }

    /// ⛔️ **Der Expertenfilter laesst nur die gewaehlten Experten lernen**:
    /// in Ebene 0 die Experten 3 und 7, in Ebene 1 keinen; Router, geteilter
    /// Experte und Mischer nie. Ohne Filter alles.
    #[test]
    fn nur_die_gewaehlten_experten_lernen() {
        let mut s = Sammlung::normiert();
        assert!(s.experte_erlaubt(0, Matrixkennung::Router), "ohne Filter alles");
        let mut f = std::collections::BTreeMap::new();
        f.insert(0usize, [3u16, 7].into_iter().collect());
        s.experten_filter_setzen(f);
        assert!(s.experte_erlaubt(0, Matrixkennung::Experte(3, 0)));
        assert!(s.experte_erlaubt(0, Matrixkennung::Experte(7, 2)));
        assert!(!s.experte_erlaubt(0, Matrixkennung::Experte(4, 0)));
        assert!(!s.experte_erlaubt(1, Matrixkennung::Experte(3, 0)), "andere Ebene");
        for k in [Matrixkennung::Router, Matrixkennung::Geteilt(0), Matrixkennung::Aufmerksamkeit(0), Matrixkennung::Zustand(0)] {
            assert!(!s.experte_erlaubt(0, k), "{k:?} bleibt");
        }
    }
}

