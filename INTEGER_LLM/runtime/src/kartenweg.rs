//! **Der Kartenweg: ein Token ganz auf den Karten** (12.99i, Stufe 2b,
//! 2026-12-13).
//!
//! Der Kartenweg reiht alle Kerne aller Ebenen eines Tokens ein und gleicht
//! mit der CPU **einmal** ab: der verborgene Zustand nach der letzten Ebene,
//! die neuen Schluessel und Werte der achtsamen Ebenen und die gewaehlten
//! Experten. Schlussnorm und Kopf rechnen danach wie bisher.
//!
//! ⚑ **Auf einer oder zwei Karten** (2026-12-13, die zweite ueber NVLink):
//! Zu zweit haelt jede Karte die Haelfte der Koepfe jeder Ebene (Zustand,
//! Faltungsfenster, KV-Speicher und die Zeilen ihrer Projektionen) und
//! rechnet die Haelfte der gewaehlten Experten. Die Ausgangsprojektionen
//! (out_proj, o_proj, down des geteilten Experten) rechnet jede Karte ueber
//! ihre Haelfte der Eingangsspalten als **rohe Summe in int64**, und das
//! Gemisch ihrer Experten ebenso; beide Karten schreiben ihre Teilsummen in
//! den Speicher beider, warten aufeinander (Ereignisse in den Stroemen, ohne
//! den Wirt) und rechnen danach Residual und Norm gleich. Ganze Zahlen
//! addieren sich exakt, also ist das Ergebnis Bit fuer Bit das der CPU.
//!
//! ⚑ **Dieselben Zahlen.** Jeder Kern bildet genau eine Funktion der CPU nach
//! und ist an ihr gemessen (`kerne.cu`, `kartenweg_proben.rs`); die Reihenfolge
//! der Schritte ist die von `forward_layer`. Was der Weg nicht kennt (Biase,
//! ein Sigmoid-Tor im Zustand, Drehungen, Abstaende ausserhalb int8, ein
//! Modell mit vier Stroemen, Masse, die sich nicht teilen lassen), laesst ihn
//! aus: Dann rechnet der Token wie bisher. Abschalten mit `MYL_KARTENWEG=0`,
//! eine Karte erzwingen mit `MYL_KARTENWEG_KARTEN=1`.
//!
//! ⛔️ **Wer gilt:** Der Zustand der rekurrenten Ebenen und ihr Faltungsfenster
//! liegen auf den Karten und gelten dort (`Zustandsspeicher::wegzustand_teile`).
//! Der KV-Speicher bleibt auf der CPU die Wahrheit; die Karten halten einen
//! Spiegel ([`KvSpiegel`]), der jede Aenderung ausser dem Anhaengen verwirft.
//!
//! ⛔️ **Die Matrizen gehoeren dem Weg.** Er schneidet sie aus den Gewichten im
//! Arbeitsspeicher zu und legt sie selbst auf die Karten. Waehrend er lebt,
//! legt `QTensor::auf_karte` nichts mehr an ([`KARTENWEG_AKTIV`]), sonst laege
//! das Modell doppelt auf der Karte.

use integer_llm_kernels::ressourcen::beschleunigt::{Dauermatrix, Gewichte, Wegauftrag, Wegkarte, Wegkern, Wegpuffer};

use crate::kv_cache::KVCache;
use crate::model::{Feedforward, IntegerModel, Mischer, QTensor};

pub(crate) const AUSRICHTUNG: usize = 256;
pub(crate) const FAEDEN: u32 = 256;

/// **Ein Kartenweg besitzt die Matrizen**: Solange das gilt, legt
/// `QTensor::auf_karte` keine eigenen an.
pub static KARTENWEG_AKTIV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn ausgerichtet(n: usize) -> usize {
    n.div_ceil(AUSRICHTUNG) * AUSRICHTUNG
}

pub(crate) fn gruppen(n: usize) -> (u32, u32) {
    (n.div_ceil(FAEDEN as usize) as u32, 1)
}

/// **Eine Ablage**: Abschnitte hintereinander, je ausgerichtet; Adressen sind
/// `basis + Versatz`. Gebaut wird zweimal, erst mit Basis null fuer die
/// Groesse, dann mit der Adresse des Puffers.
pub(crate) struct Ablage {
    pub(crate) roh: Vec<u8>,
    basis: u64,
}

impl Ablage {
    pub(crate) fn neu(basis: u64) -> Self {
        Ablage { roh: Vec::new(), basis }
    }
    pub(crate) fn platz(&mut self, n: usize) -> u64 {
        let anfang = self.roh.len();
        self.roh.resize(anfang + ausgerichtet(n.max(1)), 0);
        self.basis + anfang as u64
    }
    pub(crate) fn bytes(&mut self, b: &[u8]) -> u64 {
        let a = self.platz(b.len());
        let v = (a - self.basis) as usize;
        self.roh[v..v + b.len()].copy_from_slice(b);
        a
    }
    pub(crate) fn i16s(&mut self, v: &[i16]) -> u64 {
        self.bytes(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
    }
    pub(crate) fn i32s(&mut self, v: &[i32]) -> u64 {
        self.bytes(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
    }
    pub(crate) fn i8s(&mut self, v: &[i8]) -> u64 {
        self.bytes(&v.iter().map(|&x| x as u8).collect::<Vec<u8>>())
    }
    pub(crate) fn auftraege(&mut self, v: &[Wegauftrag]) -> u64 {
        let mut b = vec![0u8; v.len() * Wegauftrag::BYTES];
        for (a, ziel) in v.iter().zip(b.as_chunks_mut::<{ Wegauftrag::BYTES }>().0) {
            a.schreiben(ziel);
        }
        self.bytes(&b)
    }
}

/// Ein zugeschnittenes Stueck einer Matrix im Arbeitsspeicher.
pub(crate) enum Stueck {
    Int8(Vec<i8>),
    Vierbit(Vec<u8>, Vec<u8>),
    Ternaer(Vec<u8>, Vec<i16>),
}

impl Stueck {
    fn gewichte(&self) -> Gewichte<'_> {
        match self {
            Stueck::Int8(w) => Gewichte::Int8(w),
            Stueck::Vierbit(c, g) => Gewichte::Vierbit { codes: c, gitter: g },
            Stueck::Ternaer(m, b) => Gewichte::Ternaer { muster: m, betraege: b },
        }
    }
}

/// **Die Zeilenbereiche `bereiche` einer Matrix**, hintereinander.
pub(crate) fn zeilen_von(t: &QTensor, bereiche: &[(usize, usize)]) -> Option<Stueck> {
    use integer_llm_kernels::linear::Gewichtsmatrix;
    if t.drehung.is_some() {
        return None;
    }
    let spalten = t.cols();
    Some(match t.matrix() {
        Gewichtsmatrix::Int8(w) => Stueck::Int8(bereiche_von(w, spalten, bereiche)),
        Gewichtsmatrix::Vierbit(v) => {
            let (cz, gz) = (spalten / 2, v.gitter().len() / v.zeilen());
            Stueck::Vierbit(bereiche_von(v.codes(), cz, bereiche), bereiche_von(v.gitter(), gz, bereiche))
        }
        Gewichtsmatrix::Ternaer(m) => {
            let (mz, bz) = (spalten / 4, m.betraege().len() / m.zeilen());
            Stueck::Ternaer(bereiche_von(m.muster(), mz, bereiche), bereiche_von(m.betraege(), bz, bereiche))
        }
    })
}

/// Die Zeilenbereiche einer Folge mit `je` Werten je Zeile, hintereinander.
///
/// 📌 **Blockweise, nicht Wert fuer Wert** (2026-12-14): Vorher stand hier
/// `flat_map(|..| w[..].to_vec()).collect()`. Das kopiert jeden Bereich
/// zweimal und sammelt Byte fuer Byte, ohne die Laenge zu kennen; beim 35B
/// (20 GB Gewichte) kostete das den groessten Teil des Aufbaus.
fn bereiche_von<T: Copy>(w: &[T], je: usize, bereiche: &[(usize, usize)]) -> Vec<T> {
    let mut aus = Vec::with_capacity(bereiche.iter().map(|&(_, n)| n * je).sum());
    for &(a, n) in bereiche {
        aus.extend_from_slice(&w[a * je..(a + n) * je]);
    }
    aus
}

/// **Die Spalten `[s0, s0 + n)` aller Zeilen** (nur int8).
pub(crate) fn spalten_von(t: &QTensor, s0: usize, n: usize) -> Option<Stueck> {
    use integer_llm_kernels::linear::Gewichtsmatrix;
    if t.drehung.is_some() {
        return None;
    }
    let spalten = t.cols();
    match t.matrix() {
        Gewichtsmatrix::Int8(w) => {
            let mut aus = Vec::with_capacity(w.len() / spalten.max(1) * n);
            for z in w.chunks_exact(spalten) {
                aus.extend_from_slice(&z[s0..s0 + n]);
            }
            Some(Stueck::Int8(aus))
        }
        _ => None,
    }
}

/// Die Abstaende von Zeilen je `w_shift + act - aus`, in int8.
pub(crate) fn abstaende(shifts: &[u8], act: u8, aus: &dyn Fn(usize) -> u8) -> Option<Vec<i8>> {
    shifts
        .iter()
        .enumerate()
        .map(|(z, &w)| i8::try_from(i16::from(w) + i16::from(act) - i16::from(aus(z))).ok())
        .collect()
}

/// **Eine Auftragstabelle des Sammelkerns**: Adresse auf der Karte, Zahl der
/// Auftraege und Fadengruppen, dazu die Eintraege selbst (der gebuendelte
/// Vorlauf baut aus ihnen seine Stapeltabellen).
#[derive(Clone)]
pub(crate) struct Tafel {
    pub(crate) adresse: u64,
    pub(crate) anzahl: usize,
    pub(crate) bloecke: usize,
    pub(crate) eintraege: Vec<Wegauftrag>,
}

/// **Spaltenteilung im Sammelkern?** (Merkbit 0x1000, 2026-12-17): fuer
/// wenige lange int8-Zeilen (ab 2048 Spalten, hoechstens 1024 Zeilen, kein
/// Paar) rechnen alle Warps einer Fadengruppe an einer Zeile (`sammel_gruppe`
/// in `kerne.cu`): der Router und das Ab der Torbloecke liefen sonst mit 65
/// Fadengruppen. Dieselben Zahlen. `MYL_SAMMEL_SPALTEN=0` schaltet ab.
/// ⚑ Nur im Stromweg ([`tabelle_geteilt`]): Gemessen an einem 35B mit vier
/// Stroemen eine Karte 97,2 auf 100,3 Token/s, am Netzmodell im Kartenweg
/// 142,0 auf 141,1 (abwechselnd je zweimal, Abdruecke gleich).
fn spalten_teilen(v: &Wegauftrag) -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| !std::env::var("MYL_SAMMEL_SPALTEN").is_ok_and(|w| w.trim() == "0")) && v.art & 0xcff == 0 && v.spalten >= 2048 && v.zeilen <= 1024
}

/// Wie [`tabelle`], mit Spaltenteilung, wo sie traegt ([`spalten_teilen`]).
pub(crate) fn tabelle_geteilt(eintraege: Vec<(Wegauftrag, u64, u64)>, a: &mut Ablage) -> Tafel {
    let eintraege = eintraege
        .into_iter()
        .map(|(mut v, x, aus)| {
            if spalten_teilen(&v) {
                v.art |= 0x1000;
            }
            (v, x, aus)
        })
        .collect();
    tabelle(eintraege, a)
}

/// Legt eine Tabelle an: x und aus je Eintrag, block0 fortlaufend.
pub(crate) fn tabelle(eintraege: Vec<(Wegauftrag, u64, u64)>, a: &mut Ablage) -> Tafel {
    let mut block0 = 0usize;
    let liste: Vec<Wegauftrag> = eintraege
        .into_iter()
        .map(|(mut v, x, aus)| {
            v.x = x;
            v.aus = aus;
            v.block0 = block0 as i32;
            block0 += Wegkarte::bloecke(v.zeilen as usize, v.art, v.spalten as usize);
            v
        })
        .collect();
    Tafel { adresse: a.auftraege(&liste), anzahl: liste.len(), bloecke: block0, eintraege: liste }
}

/// Die Zwischenwerte einer Karte, gemeinsam fuer alle Ebenen (sie laufen
/// nacheinander). `ts_*`: je Karte `hs` Teilsummen in int64, Platz `c` von
/// Karte `c` beschrieben.
#[derive(Clone, Copy, Default)]
struct Arbeit {
    h: u64,
    n1: u64,
    r: u64,
    n2: u64,
    qkv: u64,
    z: u64,
    b: u64,
    a: u64,
    qn: u64,
    kn: u64,
    vw: u64,
    beta: u64,
    gz: u64,
    fr: u64,
    akk: u64,
    getort: u64,
    qr: u64,
    kr: u64,
    vr: u64,
    ao: u64,
    au: u64,
    ag: u64,
    rl: u64,
    tr: u64,
    gew: u64,
    gg: u64,
    gu: u64,
    hh: u64,
    d: u64,
    /// gate, up und SiLU des geteilten Experten (im Nebenstrom).
    gg_s: u64,
    gu_s: u64,
    hh_s: u64,
    eins: u64,
    null: u64,
    zaehler: u64,
    quad: u64,
    ts_o: u64,
    ts_s: u64,
    ts_q: u64,
    /// Allein (eine Karte): Ausgangsprojektion und geteilter Experte in int16.
    mo: u64,
    sh: u64,
}

impl Arbeit {
    /// Derselbe Arbeitsbereich, um `d` Bytes verschoben (ein Token des
    /// gebuendelten Vorlaufs hat eine eigene Kopie im selben Aufbau).
    fn verschoben(&self, d: u64) -> Arbeit {
        Arbeit {
            h: self.h.wrapping_add(d),
            n1: self.n1.wrapping_add(d),
            r: self.r.wrapping_add(d),
            n2: self.n2.wrapping_add(d),
            qkv: self.qkv.wrapping_add(d),
            z: self.z.wrapping_add(d),
            b: self.b.wrapping_add(d),
            a: self.a.wrapping_add(d),
            qn: self.qn.wrapping_add(d),
            kn: self.kn.wrapping_add(d),
            vw: self.vw.wrapping_add(d),
            beta: self.beta.wrapping_add(d),
            gz: self.gz.wrapping_add(d),
            fr: self.fr.wrapping_add(d),
            akk: self.akk.wrapping_add(d),
            getort: self.getort.wrapping_add(d),
            qr: self.qr.wrapping_add(d),
            kr: self.kr.wrapping_add(d),
            vr: self.vr.wrapping_add(d),
            ao: self.ao.wrapping_add(d),
            au: self.au.wrapping_add(d),
            ag: self.ag.wrapping_add(d),
            rl: self.rl.wrapping_add(d),
            tr: self.tr.wrapping_add(d),
            gew: self.gew.wrapping_add(d),
            gg: self.gg.wrapping_add(d),
            gu: self.gu.wrapping_add(d),
            hh: self.hh.wrapping_add(d),
            d: self.d.wrapping_add(d),
            gg_s: self.gg_s.wrapping_add(d),
            gu_s: self.gu_s.wrapping_add(d),
            hh_s: self.hh_s.wrapping_add(d),
            eins: self.eins.wrapping_add(d),
            null: self.null.wrapping_add(d),
            zaehler: self.zaehler.wrapping_add(d),
            quad: self.quad.wrapping_add(d),
            ts_o: self.ts_o.wrapping_add(d),
            ts_s: self.ts_s.wrapping_add(d),
            ts_q: self.ts_q.wrapping_add(d),
            mo: self.mo.wrapping_add(d),
            sh: self.sh.wrapping_add(d),
        }
    }
}


struct Zustandsplan {
    proj: Tafel,
    /// Die z-Projektion, im Nebenstrom.
    zproj: Tafel,
    conv_w: u64,
    conv_s: u64,
    conv_af: u64,
    q_xs: u64,
    k_xs: u64,
    v_fin: u64,
    dt: u64,
    dt_s: u64,
    exp_a: u64,
    exp_s: u64,
    ng: u64,
    ngs: u64,
    silu_sk: u64,
    aus: Tafel,
    vor_zahlen: u64,
    /// Die Koepfe dieser Karte: Schluessel- und Wertkoepfe.
    sk: usize,
    wk: usize,
}

struct Achtsamkeitsplan {
    platz: usize,
    qkv: Tafel,
    qg: u64,
    qgs: u64,
    kg: u64,
    kgs: u64,
    o: Tafel,
    q_frac: u8,
    k_frac: u8,
    q_out: u8,
    k_out: u8,
    v_frac: u8,
    attn_out_frac: u8,
    koepfe: usize,
    kv: usize,
}

enum Mischplan {
    Zustand(Zustandsplan),
    Achtsamkeit(Achtsamkeitsplan),
}

struct Gemischplan {
    rt: Tafel,
    vorlagen: u64,
    r1: Tafel,
    r2: Tafel,
    /// Der geteilte Experte (Nebenstrom): gate/up, down und seine SiLU.
    r1_g: Tafel,
    r2_g: Tafel,
    silu_sk_g: u64,
    silu_n_g: usize,
    silu_sk: u64,
    experten: usize,
    k: usize,
    /// Die SiLU dieser Karte: Werte und Abschnitt.
    silu_n: usize,
    abschnitt: usize,
    router_frac: u8,
    tor_frac: u8,
    normieren: bool,
    platz: usize,
    /// Die Abstaende des geteilten Experten (down) je Kanal.
    geteilt_abst: u64,
    /// Fuer den gebuendelten Vorlauf: die Vorlagen je Experte (gate, up,
    /// down), ob gate und up ein Paar sind, die Werte der SiLU des Paars und
    /// die Breite der Experten.
    vorlagen_cpu: Vec<Wegauftrag>,
    paar: bool,
    silu_werte: u64,
    zw: usize,
    /// Ein dichtes MLP statt eines Gemischs: nur `r1_g`, `r2_g` und ihre SiLU.
    dicht: bool,
}

struct Ebenenplan {
    n1_gamma: u64,
    n1_gs: u64,
    n1_xs: u64,
    misch: Mischplan,
    /// Die Abstaende der Ausgangsprojektion je Kanal (fuer die Teilsummen).
    o_abst: u64,
    res_in: u64,
    acc_m: u64,
    res_mid: u64,
    n2_gamma: u64,
    n2_gs: u64,
    acc_mlp: u64,
    res_out: u64,
    moe: Gemischplan,
    norm_attn_frac: u8,
    norm_mlp_frac: u8,
    bezug_mitte: i32,
    bezug_aus: i32,
}

/// Die groesste Skala, wenn `30 + 2 (groesste - kleinste) + log2(n) <= 63`
/// (dann ist die Quadratsumme exakt in 64 Bit), sonst -1.
fn bezug_fuer(fracs: &[u8]) -> i32 {
    let (Some(&gross), Some(&klein)) = (fracs.iter().max(), fracs.iter().min()) else {
        return -1;
    };
    let log_n = usize::BITS - fracs.len().max(1).next_power_of_two().leading_zeros() - 1;
    if 30 + 2 * u32::from(gross - klein) + log_n <= 63 {
        i32::from(gross)
    } else {
        -1
    }
}

/// Die Tafeln auf einer Karte.
#[derive(Default)]
struct Tafeln {
    rsqrt: u64,
    sigmoid: u64,
    silu: u64,
    exp: u64,
    cos: u64,
    sin: u64,
    softplus: u64,
    zerfall: u64,
    /// Gamma der Schlussnorm und seine Shifts.
    schluss_g: u64,
    schluss_gs: u64,
}

/// **Eine Karte des Wegs**: ihre Matrizen, Puffer und Plaene.
struct Teil {
    karte: Wegkarte,
    _matrizen: Vec<Dauermatrix>,
    _statisch: Vec<Wegpuffer>,
    arbeit_puffer: Wegpuffer,
    arbeit: Arbeit,
    /// Der Anfangsinhalt des Arbeitsbereichs (Einsen, Nullen); der
    /// gebuendelte Vorlauf legt ihn je Token einmal an.
    arbeit_roh: Vec<u8>,
    tafeln: Tafeln,
    ebenen: Vec<Ebenenplan>,
    /// Ereignis fuer die andere Karte (im Hauptstrom gesetzt).
    ereignis: usize,
    /// Haupt- und Nebenstrom, und die Ereignisse zwischen ihnen: Norm 1
    /// fertig, z fertig, Norm 2 fertig, geteilter Experte fertig.
    haupt: usize,
    neben: usize,
    e_n1: usize,
    e_z: usize,
    e_n2: usize,
    e_g: usize,
    /// Alles Hochgeladene ist auf der Karte (im alten Standardstrom gesetzt).
    e_hoch: usize,
    /// Die Ebenen sind durch (im Hauptstrom vor dem Kopf gesetzt).
    e_ebenen: usize,
    /// Die Werte je Abschnitt der geteilten Aufmerksamkeit, mitwachsend.
    achtung_teile: std::sync::Mutex<Option<Wegpuffer>>,
}

/// Was ein Token abholt: je Karte ihr Ausgabebereich, dazu die Logits,
/// falls der Kopf im Strom rechnete.
type Abgeholt = (Vec<Vec<i16>>, Option<Vec<i32>>);

/// Der Kopf auf den Karten und der Zusatz seiner Umskalierung.
pub type Wegkopf<'a> = (&'a integer_llm_kernels::ressourcen::beschleunigt::Kopfkarte, i32);

/// Je Karte der Anteil einer rekurrenten Ebene: erster Kopf, Koepfe und die
/// Kanalbereiche des Fensters.
type Zustandsanteil = (usize, usize, Vec<(usize, usize)>);

/// **Der Kartenweg eines Modells**: was einmal hinaufgeht und je Token gleich
/// bleibt.
pub struct Kartenweg {
    teile: Vec<Teil>,
    /// Je rekurrenter Ebene (Index) je Karte ihr Anteil.
    zustandsteile: Vec<(usize, Vec<Zustandsanteil>)>,
    /// Ausgabebereich je Karte: verborgener Zustand, dann je achtsamer Ebene
    /// k und v ihrer KV-Koepfe, dann je Ebene die gewaehlten Experten.
    aus_bytes: usize,
    kv_versatz: usize,
    exp_versatz: usize,
    achtsame: usize,
    kv_je_teil: usize,
    kopf_dim: usize,
    hs: usize,
    /// Die Puffer des gebuendelten Vorlaufs, beim ersten Gebrauch angelegt.
    stapel: std::sync::Mutex<Option<Vec<Stapelpuffer>>>,
    /// Die Ebenen eines Tokens als aufgenommener Ablauf (eine Karte).
    graph: std::sync::Mutex<Option<Graphweg>>,
    /// **Wie viele Positionen der Spiegel hoechstens fasst** (2026-12-16),
    /// gerechnet nach dem Aufbau aus dem freien Speicher jeder Karte, ohne den
    /// Anteil des Kopfes und eine Reserve; so weit waechst er, und der Client
    /// nimmt es als Grenze des Kontexts.
    kap_hoechstens: usize,
}

/// Was neben Spiegel und Kopf auf jeder Karte frei bleibt: Puffer des
/// gebuendelten Vorlaufs (rund 300 MB), Ablaeufe, Treiber.
const RESERVE_NEBEN_SPIEGEL: u64 = 768 << 20;

impl std::fmt::Debug for Kartenweg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Kartenweg({} Karten)", self.teile.len())
    }
}

impl Drop for Kartenweg {
    fn drop(&mut self) {
        for t in &self.teile {
            // Erst warten, dann sind die Ereignisse in keinem Strom mehr.
            let _ = t.karte.warten();
            for e in [t.ereignis, t.e_n1, t.e_z, t.e_n2, t.e_g, t.e_hoch, t.e_ebenen] {
                t.karte.ereignis_freigeben(e);
            }
        }
        KARTENWEG_AKTIV.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// **Der Spiegel des KV-Speichers auf den Karten**: je Karte und achtsamer
/// Ebene k und v ihrer KV-Koepfe (`[kopf][kap][d]`), dazu die Ablage der
/// Aufmerksamkeit. Er gehoert zu einem `KVCache` und gilt fuer dessen erste
/// `gespiegelt` Positionen.
pub struct KvSpiegel {
    teile: Vec<KvTeil>,
    kap: usize,
    pub(crate) gespiegelt: usize,
}

struct KvTeil {
    karte: Wegkarte,
    k: Vec<Wegpuffer>,
    v: Vec<Wegpuffer>,
    ablage: Wegpuffer,
}

impl std::fmt::Debug for KvSpiegel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KvSpiegel({} von {}, {} Karten)", self.gespiegelt, self.kap, self.teile.len())
    }
}

impl Kartenweg {
    /// **Baut den Weg**, oder `None`, wenn das Modell etwas traegt, das er
    /// nicht kennt (dann rechnet die CPU wie bisher).
    pub fn bauen(m: &IntegerModel) -> Option<Kartenweg> {
        if std::env::var("MYL_KARTENWEG").is_ok_and(|v| v.trim() == "0")
            || m.vierstrom.is_some()
            || m.zustandstor_sigmoid
            || !m.achtsamkeit_mit_tor && std::env::var("MYL_KARTENWEG_OHNE_TOR").is_ok_and(|v| v.trim() == "0")
            || std::env::var("MYL_KARTENWEG_DICHT").is_ok_and(|v| v.trim() == "0") && m.layers.iter().any(|l| matches!(l.ffn, Feedforward::Dense(_)))
            // Ein Gemisch ohne geteilten Experten kennt der Weg nicht.
            || m.layers.iter().any(|l| matches!(&l.ffn, Feedforward::Moe(moe) if moe.geteilter_experte.is_none()))
        {
            return None;
        }
        let alle = Wegkarte::alle();
        let mut zahl = if std::env::var("MYL_KARTENWEG_KARTEN").is_ok_and(|v| v.trim() == "1") { 1 } else { alle.len().min(2) };
        // ⚑ **Eine Karte nur auf Wunsch** (2026-12-16, `MYL_KARTENWEG_EINE=1`,
        //   wenn alles darauf passt). Mittags war eine Karte die Vorgabe (der
        //   gebuendelte Vorlauf lief nur dort); seit er auch auf zwei Karten
        //   laeuft, sind zwei schneller, gemessen bei 25 k Positionen: 35B
        //   Vorlauf 1001 statt 986, Erzeugung 166 statt 129; 4B 407/150 statt
        //   320/115; 8B 182/105 statt 127/73 (je zwei Karten gegen eine).
        if zahl == 2 && std::env::var("MYL_KARTENWEG_EINE").is_ok_and(|v| v.trim() == "1") && Self::passt_auf_eine(m, &alle[0], alle.len()) {
            zahl = 1;
        }
        if zahl == 2 && (alle[0].fremdzugriff(&alle[1]).is_err() || alle[1].fremdzugriff(&alle[0]).is_err()) {
            crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung("⚠️ Kartenweg: die Karten sehen einander nicht, eine Karte".to_string()));
            zahl = 1;
        }
        if zahl == 0 {
            return None;
        }
        KARTENWEG_AKTIV.store(true, std::sync::atomic::Ordering::Relaxed);
        match Self::bauen_auf(m, &alle[..zahl]) {
            Ok(w) => Some(w),
            Err(grund) => {
                KARTENWEG_AKTIV.store(false, std::sync::atomic::Ordering::Relaxed);
                crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Kartenweg aus: {grund}")));
                None
            }
        }
    }

    /// Ob Gewichte, Kopfanteil, Spiegel des eingeplanten Kontexts und die
    /// Reserven auf die Karte passen.
    fn passt_auf_eine(m: &IntegerModel, karte: &Wegkarte, karten: usize) -> bool {
        let gewichte: u64 = m.matrizen_bedarf().iter().map(|(_, b)| b.bytes).sum();
        let achtsame = m.layers.iter().filter(|l| !l.ist_rekurrent()).count();
        let je_position = (achtsame * 2 * m.num_kv_heads * m.head_dim * 2 + m.num_heads * 4) as u64;
        let grenze = m.cos_lut.len() / (m.drehbreite / 2).max(1);
        let kontext = crate::verteilung::kontext_vorgesehen().unwrap_or(32 * 1024).min(grenze).next_multiple_of(4096) as u64;
        let kopf = m.kopf_bytes_auf_karte().div_ceil(karten.max(1) as u64);
        // Zuschlag fuer Abstaende, Tabellen und Zustaende: ein Zwanzigstel.
        let bedarf = gewichte + gewichte / 20 + kopf + je_position * kontext + RESERVE_NEBEN_SPIEGEL + (512 << 20);
        bedarf <= karte.steckbrief().speicher_frei as u64
    }

    fn bauen_auf(m: &IntegerModel, karten: &[Wegkarte]) -> Result<Kartenweg, String> {
        let p = karten.len();
        let hs = m.hidden_size;
        let masse = m.zustandsmasse.as_ref();
        let (koepfe, kv_koepfe, d) = (m.num_heads, m.num_kv_heads, m.head_dim);
        if koepfe % p != 0 || kv_koepfe % p != 0 {
            return Err("die Koepfe teilen sich nicht auf die Karten".into());
        }
        if let Some(ms) = masse {
            if ms.schluessel_koepfe % p != 0 || ms.wert_koepfe % p != 0 {
                return Err("die Zustandskoepfe teilen sich nicht auf die Karten".into());
            }
        }
        let achtsame = m.layers.iter().filter(|l| !l.ist_rekurrent()).count();
        let (gemisch_k, zw, zs) = m
            .layers
            .iter()
            .map(|l| match &l.ffn {
                Feedforward::Moe(moe) => (
                    moe.top_k,
                    moe.experts.first().map_or(0, |e| e.gate_proj.shifts.len()),
                    moe.geteilter_experte.as_ref().map_or(0, |g| g.mlp.gate_proj.shifts.len()),
                ),
                // ⚑ Ein dichtes MLP rechnet wie ein geteilter Experte ohne Tor.
                Feedforward::Dense(mlp) => (0, 0, mlp.gate_proj.shifts.len()),
            })
            .fold((0, 0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1), a.2.max(b.2)));
        if gemisch_k % p != 0 || zs % p != 0 {
            return Err("die Experten teilen sich nicht auf die Karten".into());
        }
        let (wk, wd, sd, kanaele) = masse.map_or((0, 0, 0, 0), |ms| (ms.wert_koepfe, ms.wert_dim, ms.schluessel_dim, ms.kanaele));
        let kv_je_teil = kv_koepfe / p;
        let kv_versatz = ausgerichtet(hs * 2);
        let exp_versatz = kv_versatz + achtsame * ausgerichtet(2 * kv_je_teil * d * 2);
        let aus_bytes = exp_versatz + m.layers.len() * ausgerichtet(4 * gemisch_k.max(1));

        // --- Je Karte: Tafeln und Zwischenwerte ---
        let breit = |n: usize| n.max(1) * 2;
        let arbeit_bauen = |a: &mut Ablage| -> Arbeit {
            let h = a.platz(aus_bytes);
            Arbeit {
                h,
                n1: a.platz(breit(hs)),
                r: a.platz(breit(hs)),
                n2: a.platz(breit(hs)),
                qkv: a.platz(breit(kanaele)),
                z: a.platz(breit(wk * wd)),
                b: a.platz(breit(wk)),
                a: a.platz(breit(wk)),
                qn: a.platz(breit(kanaele.max(koepfe * d))),
                kn: a.platz(breit(kanaele.max(kv_koepfe * d))),
                vw: a.platz(breit(wk * wd)),
                beta: a.platz(breit(wk)),
                gz: a.platz(8 * wk.max(1)),
                fr: a.platz(4 * wk.max(1)),
                akk: a.platz(16 * (wk * wd).max(1)),
                getort: a.platz(breit(wk * wd)),
                qr: a.platz(breit(2 * koepfe * d)),
                kr: a.platz(breit(kv_koepfe * d)),
                vr: a.platz(breit(kv_koepfe * d)),
                ao: a.platz(breit(koepfe * d)),
                au: a.platz(breit(koepfe * d)),
                ag: a.platz(breit(koepfe * d)),
                rl: a.platz(breit(1024)),
                tr: a.platz(8),
                gew: a.platz(4 * gemisch_k.max(1)),
                gg: a.platz(breit(gemisch_k * zw + zs)),
                gu: a.platz(breit(gemisch_k * zw + zs)),
                hh: a.platz(breit(gemisch_k * zw + zs)),
                d: a.platz(breit(gemisch_k * hs)),
                gg_s: a.platz(breit(zs)),
                gu_s: a.platz(breit(zs)),
                hh_s: a.platz(breit(zs)),
                eins: a.i8s(&vec![1i8; sd.max(d).max(1)]),
                null: a.platz(sd.max(d).max(64)),
                zaehler: a.platz(8),
                quad: a.platz(8),
                ts_o: a.platz(8 * p * hs),
                ts_s: a.platz(8 * p * hs),
                ts_q: a.platz(8 * p * hs),
                mo: a.platz(breit(hs)),
                sh: a.platz(breit(hs)),
            }
        };
        let tafeln_bauen = |a: &mut Ablage| -> Tafeln {
            let mut t = Tafeln {
                rsqrt: a.i16s(&m.rsqrt_lut),
                sigmoid: a.i16s(&m.sigmoid_lut),
                silu: a.i16s(&m.silu_lut),
                exp: a.i16s(&m.exp_lut),
                cos: a.i16s(&m.cos_lut),
                sin: a.i16s(&m.sin_lut),
                schluss_g: a.i8s(&m.final_norm_gamma.data),
                schluss_gs: a.bytes(&m.final_norm_gamma.shifts),
                ..Tafeln::default()
            };
            if let Some(ms) = masse {
                t.softplus = a.i32s(&ms.softplus_rest);
                t.zerfall = a.i32s(&ms.zerfall_exp);
            }
            t
        };
        let mut teile: Vec<Teil> = Vec::with_capacity(p);
        for &karte in karten {
            let mut probe = Ablage::neu(0);
            tafeln_bauen(&mut probe);
            let tafel_puffer = karte.puffer(probe.roh.len())?;
            let mut a = Ablage::neu(tafel_puffer.adresse(0));
            let tafeln = tafeln_bauen(&mut a);
            tafel_puffer.hoch(0, &a.roh)?;
            let mut probe = Ablage::neu(0);
            arbeit_bauen(&mut probe);
            let arbeit_puffer = karte.puffer(probe.roh.len())?;
            let mut a = Ablage::neu(arbeit_puffer.adresse(0));
            let arbeit = arbeit_bauen(&mut a);
            arbeit_puffer.hoch(0, &a.roh)?;
            let arbeit_roh = a.roh;
            teile.push(Teil {
                karte,
                _matrizen: Vec::new(),
                _statisch: vec![tafel_puffer],
                arbeit_puffer,
                arbeit,
                arbeit_roh,
                tafeln,
                ebenen: Vec::new(),
                ereignis: karte.ereignis_anlegen()?,
                haupt: karte.strom(0)?,
                neben: karte.strom(1)?,
                e_n1: karte.ereignis_anlegen()?,
                e_z: karte.ereignis_anlegen()?,
                e_n2: karte.ereignis_anlegen()?,
                e_g: karte.ereignis_anlegen()?,
                e_hoch: karte.ereignis_anlegen()?,
                e_ebenen: karte.ereignis_anlegen()?,
                achtung_teile: std::sync::Mutex::new(None),
            });
        }

        // --- Je Ebene und Karte ---
        let mut zustandsteile = Vec::new();
        let (mut platz_a, mut platz_g) = (0usize, 0usize);
        let fremde: Vec<Arbeit> = teile.iter().map(|t| t.arbeit).collect();
        for (i, l) in m.layers.iter().enumerate() {
            let out_frac: &[u8] = if i + 1 < m.layers.len() { &m.layers[i + 1].scales.residual_in_frac } else { &m.final_residual_frac };
            for (c, teil) in teile.iter_mut().enumerate() {
                let peer = fremde[(c + 1) % p];
                let lage = Lage { karte: teil.karte, silu_lut: teil.tafeln.silu, w: teil.arbeit, peer, c, p, platz_a, platz_g };
                let mut probe = Ablage::neu(0);
                let mut leer = Vec::new();
                Self::ebene(m, &lage, l, out_frac, &mut probe, &mut leer, false).ok_or_else(|| format!("Ebene {i} passt nicht zum Kartenweg"))?;
                let puffer = teil.karte.puffer(probe.roh.len())?;
                let mut a = Ablage::neu(puffer.adresse(0));
                let mut matrizen: Vec<Dauermatrix> = Vec::new();
                let plan = Self::ebene(m, &lage, l, out_frac, &mut a, &mut matrizen, true)
                    .ok_or_else(|| format!("Ebene {i}: Matrizen passen nicht auf die Karte"))?;
                puffer.hoch(0, &a.roh)?;
                teil._statisch.push(puffer);
                teil._matrizen.extend(matrizen);
                teil.ebenen.push(plan);
            }
            if let (Mischer::Zustand(_), Some(ms)) = (&l.mischer, masse) {
                let (sk_c, wk_c) = (ms.schluessel_koepfe / p, ms.wert_koepfe / p);
                let kb = ms.schluessel_koepfe * sd;
                let je: Vec<Zustandsanteil> = (0..p)
                    .map(|c| {
                        (
                            c * wk_c,
                            wk_c,
                            vec![(c * sk_c * sd, sk_c * sd), (kb + c * sk_c * sd, sk_c * sd), (2 * kb + c * wk_c * wd, wk_c * wd)],
                        )
                    })
                    .collect();
                zustandsteile.push((l.layer_idx, je));
            }
            if !l.ist_rekurrent() {
                platz_a += 1;
            }
            platz_g += 1;
        }
        // ⚑ **Wie weit der Spiegel wachsen kann**: je Position je Karte k und v
        //   aller achtsamen Ebenen dieser Karte und die Ablage der Punkte.
        let je_position = (achtsame * 2 * kv_je_teil * d * 2 + koepfe * 4) as u64;
        let kopf_anteil = m.kopf_bytes_auf_karte().div_ceil(Wegkarte::alle().len().max(1) as u64);
        let grenze = m.cos_lut.len() / (m.drehbreite / 2).max(1);
        let kap_hoechstens = teile
            .iter()
            .map(|t| (t.karte.steckbrief().speicher_frei as u64).saturating_sub(kopf_anteil + RESERVE_NEBEN_SPIEGEL) / je_position.max(1))
            .min()
            .map_or(0, |n| (n as usize / 4096 * 4096).min(grenze));
        Ok(Kartenweg {
            teile,
            zustandsteile,
            aus_bytes,
            kv_versatz,
            exp_versatz,
            achtsame,
            kv_je_teil,
            kopf_dim: d,
            hs,
            stapel: std::sync::Mutex::new(None),
            graph: std::sync::Mutex::new(None),
            kap_hoechstens,
        })
    }

    /// Eine Matrix (oder ein Stueck) auf die Karte, als Vorlage eines
    /// Auftrags mit ihren Abstaenden in der Ablage. Beim ersten Durchgang
    /// (`echt` falsch) nur die Ablage, ohne Karte.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn auftrag(
        a: &mut Ablage,
        karte: Wegkarte,
        matrizen: &mut Vec<Dauermatrix>,
        echt: bool,
        stueck: Stueck,
        art: i32,
        zeilen: usize,
        spalten: usize,
        abst: Option<Vec<i8>>,
    ) -> Option<Wegauftrag> {
        let mut v = if echt {
            let dm = Dauermatrix::anlegen_auf(stueck.gewichte(), zeilen, spalten, &karte)
                .map_err(|e| crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Kartenweg: {e}"))))
                .ok()?;
            let v = dm.wegauftrag();
            matrizen.push(dm);
            v
        } else {
            Wegauftrag { w: 0, hilf: 0, x: 0, abstaende: 0, aus: 0, zeilen: zeilen as i32, spalten: spalten as i32, art, block0: 0 }
        };
        v.abstaende = match abst {
            Some(ab) => a.i8s(&ab),
            None => 0,
        };
        Some(v)
    }

    /// Die Art einer Matrix im Sammelkern (0 int8, 1 ternaer, 2 vier Bit).
    pub(crate) fn art(t: &QTensor) -> i32 {
        use integer_llm_kernels::linear::Gewichtsmatrix;
        match t.matrix() {
            Gewichtsmatrix::Int8(_) => 0,
            Gewichtsmatrix::Ternaer(_) => 1,
            Gewichtsmatrix::Vierbit(_) => 2,
        }
    }

    /// Ein Auftrag ueber Zeilenbereiche einer Matrix.
    #[allow(clippy::too_many_arguments)]
    fn zeilenauftrag(
        a: &mut Ablage,
        lage: &Lage,
        matrizen: &mut Vec<Dauermatrix>,
        echt: bool,
        t: &QTensor,
        bereiche: &[(usize, usize)],
        act: u8,
        aus: &dyn Fn(usize) -> u8,
    ) -> Option<Wegauftrag> {
        let shifts: Vec<u8> = bereiche.iter().flat_map(|&(s, n)| t.shifts[s..s + n].to_vec()).collect();
        let stueck = if echt { zeilen_von(t, bereiche)? } else { Stueck::Int8(Vec::new()) };
        let ab = abstaende(&shifts, act, aus)?;
        Self::auftrag(a, lage.karte, matrizen, echt, stueck, Self::art(t), shifts.len(), t.cols(), Some(ab))
    }

    /// Der Plan eines dichten MLP auf dieser Karte (siehe `ebene`).
    #[allow(clippy::too_many_arguments)]
    fn dicht_plan(
        a: &mut Ablage,
        lage: &Lage,
        matrizen: &mut Vec<Dauermatrix>,
        echt: bool,
        mlp: &crate::model::DenseMlp,
        sc: &crate::model::LayerScales,
        acc_mlp: &[u8],
        (ziel, ziel2): (u64, u64),
    ) -> Option<Gemischplan> {
        if mlp.ist_gedreht() {
            return None;
        }
        let (w, c, p) = (lage.w, lage.c, lage.p);
        let zs = mlp.gate_proj.shifts.len();
        if !zs.is_multiple_of(p) || mlp.up_proj.shifts.len() != zs || mlp.down_proj.cols() != zs {
            return None;
        }
        let zs_c = zs / p;
        let act = sc.norm_mlp_frac;
        let bereich = [(c * zs_c, zs_c)];
        let r1_g = tabelle(
            vec![
                (Self::zeilenauftrag(a, lage, matrizen, echt, &mlp.gate_proj, &bereich, act, &|_| sc.gate_frac)?, w.n2, w.gg_s),
                (Self::zeilenauftrag(a, lage, matrizen, echt, &mlp.up_proj, &bereich, act, &|_| sc.up_frac)?, w.n2, w.gu_s),
            ],
            a,
        );
        let v = Self::teilauftrag(a, lage, matrizen, echt, &mlp.down_proj, c * zs_c, zs_c, ziel2, &|z| acc_mlp[z], sc.down_in_frac)?;
        let r2_g = tabelle(vec![(v, w.hh_s, if p == 1 { w.sh } else { ziel })], a);
        let geteilt_abst = a.i8s(&abstaende(&mlp.down_proj.shifts, sc.down_in_frac, &|z| acc_mlp[z])?);
        Some(Gemischplan {
            rt: tabelle(Vec::new(), a),
            vorlagen: 0,
            r1: tabelle(Vec::new(), a),
            r2: tabelle(Vec::new(), a),
            r1_g,
            r2_g,
            silu_sk_g: a.i32s(&[i32::from(sc.gate_frac), i32::from(sc.up_frac), i32::from(sc.down_in_frac)]),
            silu_n_g: zs_c,
            silu_sk: 0,
            experten: 0,
            k: 0,
            silu_n: 0,
            abschnitt: 0,
            router_frac: 0,
            tor_frac: 0,
            normieren: false,
            platz: lage.platz_g,
            geteilt_abst,
            vorlagen_cpu: Vec::new(),
            paar: false,
            silu_werte: 0,
            zw: 0,
            dicht: true,
        })
    }

    /// Ein Auftrag ueber Eingangsspalten einer Matrix als Teilsumme: nach
    /// `ziel` hier und `ziel2` bei der anderen Karte.
    #[allow(clippy::too_many_arguments)]
    fn teilauftrag(
        a: &mut Ablage,
        lage: &Lage,
        matrizen: &mut Vec<Dauermatrix>,
        echt: bool,
        t: &QTensor,
        s0: usize,
        n: usize,
        ziel2: u64,
        abst: &dyn Fn(usize) -> u8,
        act: u8,
    ) -> Option<Wegauftrag> {
        // ⚑ Allein (2026-12-13): ohne Teilsummen, gleich int16 wie jede
        //   Projektion; Residual und Norm lesen dann die Form 0 oder 1.
        if lage.p == 1 {
            return Self::zeilenauftrag(a, lage, matrizen, echt, t, &[(0, t.shifts.len())], act, abst);
        }
        if Self::art(t) != 0 {
            return None;
        }
        let stueck = if echt { spalten_von(t, s0, n)? } else { Stueck::Int8(Vec::new()) };
        let mut v = Self::auftrag(a, lage.karte, matrizen, echt, stueck, 0, t.shifts.len(), n, None)?;
        v.art |= 0x100;
        v.abstaende = ziel2;
        Some(v)
    }

    /// Die statischen Daten einer Ebene fuer eine Karte in die Ablage;
    /// `None`, wenn die Ebene nicht passt.
    fn ebene(
        m: &IntegerModel,
        lage: &Lage,
        l: &crate::model::TransformerLayer,
        out_frac: &[u8],
        a: &mut Ablage,
        matrizen: &mut Vec<Dauermatrix>,
        echt: bool,
    ) -> Option<Ebenenplan> {
        let (w, peer, c, p) = (&lage.w, &lage.peer, lage.c, lage.p);
        let sc = &l.scales;
        let hs = m.hidden_size;
        let cfg = &m.config;
        let xs32 = |v: &[u8]| -> Vec<i32> { v.iter().map(|&x| i32::from(x)).collect() };
        let acc_m = crate::model::akkumulationsskala_mischer(sc);
        let acc_mlp: Vec<u8> = sc.residual_mid_frac.iter().zip(out_frac).map(|(&x, &y)| x.min(y)).collect();
        // Die Teilsumme dieser Karte an Platz c, hier und bei der anderen.
        let teilziel = |eigen: u64, fremd: u64| (eigen + (c * hs * 8) as u64, fremd + (c * hs * 8) as u64);
        let n1_gamma = a.i8s(&l.input_layernorm_gamma.data);
        let n1_gs = a.bytes(&l.input_layernorm_gamma.shifts);
        let n1_xs = a.i32s(&xs32(&sc.residual_in_frac));
        let (misch, o_abst) = match &l.mischer {
            Mischer::Zustand(zs) => {
                let ms = m.zustandsmasse.as_ref()?;
                let sk = &zs.skalen;
                let act = sc.norm_attn_frac;
                let (sd, wd) = (ms.schluessel_dim, ms.wert_dim);
                let (sk_c, wk_c) = (ms.schluessel_koepfe / p, ms.wert_koepfe / p);
                let kb = ms.schluessel_koepfe * sd;
                let kanalbereiche = [(c * sk_c * sd, sk_c * sd), (kb + c * sk_c * sd, sk_c * sd), (2 * kb + c * wk_c * wd, wk_c * wd)];
                let kopfbereich = [(c * wk_c, wk_c)];
                let proj = tabelle(
                    vec![
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &zs.in_proj_qkv, &kanalbereiche, act, &|_| sk.qkv_frac)?, w.n1, w.qkv),
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &zs.in_proj_b, &kopfbereich, act, &|_| sk.b_frac)?, w.n1, w.b),
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &zs.in_proj_a, &kopfbereich, act, &|_| sk.a_frac)?, w.n1, w.a),
                    ],
                    a,
                );
                let zproj = tabelle(
                    vec![(Self::zeilenauftrag(a, lage, matrizen, echt, &zs.in_proj_z, &[(c * wk_c * wd, wk_c * wd)], act, &|_| sk.z_frac)?, w.n1, w.z)],
                    a,
                );
                if zs.conv1d.shifts.len() != ms.kanaele || sk.konv_fracs.len() != ms.kanaele {
                    return None;
                }
                let aus_bereichen = |v: &[u8]| -> Vec<u8> { kanalbereiche.iter().flat_map(|&(s, n)| v[s..s + n].to_vec()).collect() };
                let conv_w: Vec<i8> = kanalbereiche.iter().flat_map(|&(s, n)| zs.conv1d.data[s * 4..(s + n) * 4].to_vec()).collect();
                let konv_fracs = aus_bereichen(&sk.konv_fracs);
                let kb_c = sk_c * sd;
                let conv_w = a.i8s(&conv_w);
                let conv_s = a.bytes(&aus_bereichen(&zs.conv1d.shifts));
                let conv_af = a.bytes(&konv_fracs);
                let q_xs = a.i32s(&xs32(&konv_fracs[..kb_c]));
                let k_xs = a.i32s(&xs32(&konv_fracs[kb_c..2 * kb_c]));
                let v_fin = a.bytes(&konv_fracs[2 * kb_c..]);
                let h0 = c * wk_c;
                let dt = a.i16s(&zs.dt_bias.data[h0..h0 + wk_c]);
                let dt_s = a.bytes(&zs.dt_bias.shifts[h0..h0 + wk_c]);
                let exp_a = a.i16s(&zs.exp_a.data[h0..h0 + wk_c]);
                let exp_s = a.bytes(&zs.exp_a.shifts[h0..h0 + wk_c]);
                let ng = a.i8s(&zs.norm_gamma.data);
                let ngs = a.bytes(&zs.norm_gamma.shifts);
                let zwischen_frac = crate::model::normskala(wd, &zs.norm_gamma);
                let silu_sk = a.i32s(&[i32::from(sk.z_frac), i32::from(zwischen_frac), i32::from(sk.norm_aus_frac)]);
                // out_proj ueber die eigenen Eingangsspalten, als Teilsumme.
                let o_ab = abstaende(&zs.out_proj.shifts, sk.norm_aus_frac, &|z| acc_m[z])?;
                let (ziel, ziel2) = teilziel(w.ts_o, peer.ts_o);
                let v = Self::teilauftrag(a, lage, matrizen, echt, &zs.out_proj, c * wk_c * wd, wk_c * wd, ziel2, &|z| acc_m[z], sk.norm_aus_frac)?;
                let aus = tabelle(vec![(v, w.getort, if p == 1 { w.mo } else { ziel })], a);
                let vor_zahlen = a.i32s(&[
                    (2 * kb_c + wk_c * wd) as i32,
                    i32::from(sk.qkv_frac),
                    m.sigmoid_lut.len() as i32,
                    i32::from(m.sigmoid_versatz),
                    i32::from(m.sigmoid_ein_frac),
                    i32::from(m.sigmoid_aus_frac),
                    sk_c as i32,
                    sd as i32,
                    wk_c as i32,
                    m.rsqrt_lut.len() as i32,
                    i32::from(cfg.rsqrt_input_shift),
                    i32::from(cfg.rsqrt_output_frac),
                    integer_llm_kernels::zustandsschicht::NORM_FRAC as i32,
                    ms.softplus_rest.len() as i32,
                    i32::from(ms.softplus_ein_frac),
                    i32::from(ms.softplus_aus_frac),
                    ms.zerfall_exp.len() as i32,
                    i32::from(ms.zerfall_raster_frac),
                    i32::from(ms.zerfall_aus_frac),
                    integer_llm_kernels::zustandsschicht::WERT_FRAC as i32,
                    i32::from(sk.b_frac),
                    i32::from(sk.a_frac),
                ]);
                (
                    Mischplan::Zustand(Zustandsplan {
                        proj,
                        zproj,
                        conv_w,
                        conv_s,
                        conv_af,
                        q_xs,
                        k_xs,
                        v_fin,
                        dt,
                        dt_s,
                        exp_a,
                        exp_s,
                        ng,
                        ngs,
                        silu_sk,
                        aus,
                        vor_zahlen,
                        sk: sk_c,
                        wk: wk_c,
                    }),
                    a.i8s(&o_ab),
                )
            }
            Mischer::Achtsamkeit(at) => {
                if at.q_bias.is_some() || at.k_bias.is_some() || at.v_bias.is_some() {
                    return None;
                }
                let qkn = at.qk_norm.as_ref()?;
                let ask = sc.achtsamkeit.as_ref()?;
                let act = sc.norm_attn_frac;
                let d = m.head_dim;
                let (koepfe_c, kv_c) = (m.num_heads / p, m.num_kv_heads / p);
                // ⚑ Mit Ausgangstor traegt q je Kopf Abfrage und Tor (2 d Zeilen),
                //   ohne nur die Abfrage (2026-12-16, die Qwen3-Linie).
                let qz = if m.achtsamkeit_mit_tor { 2 * d } else { d };
                let qkv = tabelle(
                    vec![
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &at.q_proj, &[(c * koepfe_c * qz, koepfe_c * qz)], act, &|_| ask.q_frac)?, w.n1, w.qr),
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &at.k_proj, &[(c * kv_c * d, kv_c * d)], act, &|_| ask.k_frac)?, w.n1, w.kr),
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &at.v_proj, &[(c * kv_c * d, kv_c * d)], act, &|_| ask.v_frac)?, w.n1, w.vr),
                    ],
                    a,
                );
                let o_ab = abstaende(&at.o_proj.shifts, ask.attn_out_frac, &|z| acc_m[z])?;
                let (ziel, ziel2) = teilziel(w.ts_o, peer.ts_o);
                let v = Self::teilauftrag(a, lage, matrizen, echt, &at.o_proj, c * koepfe_c * d, koepfe_c * d, ziel2, &|z| acc_m[z], ask.attn_out_frac)?;
                // o_proj liest den Ausgang des Tors, ohne Tor die (umskalierte)
                // Ausgabe der Aufmerksamkeit.
                let o_ein = if m.achtsamkeit_mit_tor {
                    w.ag
                } else if ask.attn_out_frac != ask.v_frac {
                    w.au
                } else {
                    w.ao
                };
                let o = tabelle(vec![(v, o_ein, if p == 1 { w.mo } else { ziel })], a);
                (
                    Mischplan::Achtsamkeit(Achtsamkeitsplan {
                        platz: lage.platz_a,
                        qkv,
                        qg: a.i8s(&qkn.q_gamma.data),
                        qgs: a.bytes(&qkn.q_gamma.shifts),
                        kg: a.i8s(&qkn.k_gamma.data),
                        kgs: a.bytes(&qkn.k_gamma.shifts),
                        o,
                        q_frac: ask.q_frac,
                        k_frac: ask.k_frac,
                        q_out: qkn.q_out_frac,
                        k_out: qkn.k_out_frac,
                        v_frac: ask.v_frac,
                        attn_out_frac: ask.attn_out_frac,
                        koepfe: koepfe_c,
                        kv: kv_c,
                    }),
                    a.i8s(&o_ab),
                )
            }
        };
        let res_in = a.bytes(&sc.residual_in_frac);
        let acc_m_a = a.bytes(&acc_m);
        let res_mid = a.bytes(&sc.residual_mid_frac);
        let n2_gamma = a.i8s(&l.post_attention_layernorm_gamma.data);
        let n2_gs = a.bytes(&l.post_attention_layernorm_gamma.shifts);
        let acc_mlp_a = a.bytes(&acc_mlp);
        let res_out = a.bytes(out_frac);
        // ⚑ **Ein dichtes MLP** (2026-12-16): gate und up ueber die Zeilen
        //   dieser Karte, das SiLU-Produkt, down ueber dieselben Spalten als
        //   Teilsumme, wie der geteilte Experte eines Gemischs, nur mit den
        //   Skalen der Ebene und ohne Tor; der Abschluss summiert die
        //   Teilsummen beider Karten mit einer Rundung (wie nach der
        //   Aufmerksamkeit). Dieselbe Rechnung wie `mlp_vorwaerts`.
        if let Feedforward::Dense(mlp) = &l.ffn {
            let moe_plan = Self::dicht_plan(a, lage, matrizen, echt, mlp, sc, &acc_mlp, teilziel(w.ts_q, peer.ts_q))?;
            return Some(Ebenenplan {
                n1_gamma,
                n1_gs,
                n1_xs,
                misch,
                o_abst,
                res_in,
                acc_m: acc_m_a,
                res_mid,
                n2_gamma,
                n2_gs,
                acc_mlp: acc_mlp_a,
                res_out,
                moe: moe_plan,
                norm_attn_frac: sc.norm_attn_frac,
                norm_mlp_frac: sc.norm_mlp_frac,
                bezug_mitte: bezug_fuer(&sc.residual_mid_frac),
                bezug_aus: bezug_fuer(out_frac),
            });
        }
        let Feedforward::Moe(moe) = &l.ffn else {
            return None;
        };
        let ge = moe.geteilter_experte.as_ref()?;
        let act = sc.norm_mlp_frac;
        let zw = moe.experts.first()?.gate_proj.shifts.len();
        let zs = ge.mlp.gate_proj.shifts.len();
        let k = moe.top_k;
        if moe.experts.len() > 1024 || k > 64 || k % p != 0 || zs % p != 0 {
            return None;
        }
        let (k_c, zs_c) = (k / p, zs / p);
        if moe.experts.iter().any(|e| e.gate_proj.shifts.len() != zw || e.up_proj.shifts.len() != zw || e.down_proj.shifts.len() != hs) {
            return None;
        }
        let ganz = |t: &QTensor| [(0usize, t.shifts.len())];
        let rt = tabelle(
            vec![
                (Self::zeilenauftrag(a, lage, matrizen, echt, &moe.router, &ganz(&moe.router), act, &|_| moe.router_frac)?, w.n2, w.rl),
                (Self::zeilenauftrag(a, lage, matrizen, echt, &ge.tor, &ganz(&ge.tor), act, &|_| ge.tor_frac)?, w.n2, w.tr),
            ],
            a,
        );
        // ⚑ Paar aus gate und up (2026-12-14): Die Gruppen des gate rechnen
        //   beide Zeilen und gleich das SiLU-Produkt (`sammel_gruppe`); der
        //   eigene Start der SiLU entfaellt. Nur vier Bit mit vorbereiteten
        //   Eingaben (Gruppen ganz, hoechstens 256 Woerter).
        let paar = moe.experts.iter().all(|e| Self::art(&e.gate_proj) == 2 && Self::art(&e.up_proj) == 2)
            && hs.is_multiple_of(integer_llm_kernels::vierbit::GRUPPE)
            && hs / 8 <= 256;
        let mut vorlagen = Vec::with_capacity(3 * moe.experts.len());
        for e in &moe.experts {
            let mut g = Self::zeilenauftrag(a, lage, matrizen, echt, &e.gate_proj, &ganz(&e.gate_proj), act, &|_| sc.gate_frac)?;
            let mut u = Self::zeilenauftrag(a, lage, matrizen, echt, &e.up_proj, &ganz(&e.up_proj), act, &|_| sc.up_frac)?;
            if paar {
                g.art |= 0x400;
                u.art |= 0x800;
            }
            vorlagen.push(g);
            vorlagen.push(u);
            vorlagen.push(Self::zeilenauftrag(a, lage, matrizen, echt, &e.down_proj, &ganz(&e.down_proj), sc.down_in_frac, &|z| acc_mlp[z])?);
        }
        let vorlagen_a = a.auftraege(&vorlagen);
        let (z2, h2) = (zw as u64 * 2, hs as u64 * 2);
        // Die Werte der SiLU fuer ein Paar: Adresse der Tafel, dann
        // lut_laenge, silu_ein, versatz, silu_aus, gate_frac, up_frac, down_in.
        let mut silu_werte = lage.silu_lut.to_le_bytes().to_vec();
        for v in [
            m.silu_lut.len() as i32,
            i32::from(cfg.silu_in_frac),
            i32::from(cfg.silu_lut_offset),
            i32::from(cfg.silu_out_frac),
            i32::from(sc.gate_frac),
            i32::from(sc.up_frac),
            i32::from(sc.down_in_frac),
        ] {
            silu_werte.extend(v.to_le_bytes());
        }
        let silu_werte = a.bytes(&silu_werte);
        let mut r1 = Vec::new();
        for j in 0..k_c as u64 {
            if paar {
                // gate schreibt gleich das SiLU-Produkt dorthin, wo r2 liest.
                r1.push((vorlagen[0], w.n2, w.hh + j * z2));
                r1.push((vorlagen[1], w.n2, silu_werte));
            } else {
                r1.push((vorlagen[0], w.n2, w.gg + j * z2));
                r1.push((vorlagen[1], w.n2, w.gu + j * z2));
            }
        }
        let r1 = tabelle(r1, a);
        let mut r2 = Vec::new();
        for j in 0..k_c as u64 {
            r2.push((vorlagen[2], w.hh + j * z2, w.d + j * h2));
        }
        let r2 = tabelle(r2, a);
        // ⚑ Der geteilte Experte haengt nicht von der Wahl ab und rechnet im
        //   Nebenstrom, waehrend der Hauptstrom Router und Experten rechnet.
        let geteilt_bereich = [(c * zs_c, zs_c)];
        let r1_g = tabelle(
            vec![
                (Self::zeilenauftrag(a, lage, matrizen, echt, &ge.mlp.gate_proj, &geteilt_bereich, act, &|_| ge.gate_frac)?, w.n2, w.gg_s),
                (Self::zeilenauftrag(a, lage, matrizen, echt, &ge.mlp.up_proj, &geteilt_bereich, act, &|_| ge.up_frac)?, w.n2, w.gu_s),
            ],
            a,
        );
        // down des geteilten Experten ueber die eigenen Spalten, als Teilsumme.
        let (ziel, ziel2) = teilziel(w.ts_q, peer.ts_q);
        let v = Self::teilauftrag(a, lage, matrizen, echt, &ge.mlp.down_proj, c * zs_c, zs_c, ziel2, &|z| acc_mlp[z], ge.down_in_frac)?;
        let r2_g = tabelle(vec![(v, w.hh_s, if p == 1 { w.sh } else { ziel })], a);
        let geteilt_abst = a.i8s(&abstaende(&ge.mlp.down_proj.shifts, ge.down_in_frac, &|z| acc_mlp[z])?);
        // SiLU je Platz in einem Abschnitt; die des geteilten Experten eigen.
        let abschnitt = zw;
        let mut sk = Vec::new();
        for _ in 0..k_c {
            sk.extend([i32::from(sc.gate_frac), i32::from(sc.up_frac), i32::from(sc.down_in_frac)]);
        }
        let silu_sk_g = a.i32s(&[i32::from(ge.gate_frac), i32::from(ge.up_frac), i32::from(ge.down_in_frac)]);
        let moe_plan = Gemischplan {
            rt,
            vorlagen: vorlagen_a,
            r1,
            r2,
            r1_g,
            r2_g,
            silu_sk_g,
            silu_n_g: zs_c,
            silu_sk: a.i32s(&sk),
            experten: moe.experts.len(),
            k,
            silu_n: if paar { 0 } else { k_c * zw },
            abschnitt,
            router_frac: moe.router_frac,
            tor_frac: ge.tor_frac,
            normieren: moe.norm_topk_prob,
            platz: lage.platz_g,
            geteilt_abst,
            vorlagen_cpu: vorlagen,
            paar,
            silu_werte,
            zw,
            dicht: false,
        };
        Some(Ebenenplan {
            n1_gamma,
            n1_gs,
            n1_xs,
            misch,
            o_abst,
            res_in,
            acc_m: acc_m_a,
            res_mid,
            n2_gamma,
            n2_gs,
            acc_mlp: acc_mlp_a,
            res_out,
            moe: moe_plan,
            norm_attn_frac: sc.norm_attn_frac,
            norm_mlp_frac: sc.norm_mlp_frac,
            bezug_mitte: bezug_fuer(&sc.residual_mid_frac),
            bezug_aus: bezug_fuer(out_frac),
        })
    }

    /// **Ein Token durch alle Ebenen**: `hidden` ist die Einbettung; Rueckgabe
    /// der verborgene Zustand nach der letzten Ebene. `None` ohne jede
    /// Aenderung, wenn der Token den Weg nicht gehen kann (dann rechnet die
    /// CPU).
    ///
    /// ⛔️ Scheitert eine Karte mitten im Token, ist der Stand der Zustaende
    /// verloren, und das Programm bricht ab.
    ///
    /// ⚑ Mit `kopf` (2026-12-13) rechnet die letzte Ebene die Schlussnorm
    /// gleich mit, und der Kopf startet im selben Strom aus ihr; dann kommen
    /// die Logits mit zurueck, ohne einen zweiten Abgleich mit dem Wirt.
    pub fn token(
        &self,
        m: &IntegerModel,
        hidden: &[i16],
        pos: usize,
        cache: &mut KVCache,
        kopf: Option<Wegkopf<'_>>,
    ) -> Option<(Vec<i16>, Option<Vec<i32>>)> {
        let erste_achtsame = m.layers.iter().find(|l| !l.ist_rekurrent())?.layer_idx;
        let n_cpu = cache.positionen_der_ebene(erste_achtsame);
        if pos != n_cpu || pos + 1 >= m.cos_lut.len() / (m.drehbreite / 2).max(1) {
            return None;
        }
        if let Err(e) = self.spiegel_bereit(m, cache, pos + 1, pos) {
            static GEMELDET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !GEMELDET.swap(true, std::sync::atomic::Ordering::Relaxed) {
                crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Kartenweg: der KV-Spiegel fuer {} Positionen passt nicht auf die Karte ({e}); dieser Speicher rechnet auf der CPU", pos + 1)));
            }
            return None;
        }
        let wege = self.wege(m, cache)?;
        let (aus, logits) = self.einreihen(m, hidden, pos, cache, &wege, kopf).unwrap_or_else(|e| panic!("Kartenweg, Position {pos}: {e}"));
        self.nachziehen(m, cache, &aus, pos);
        Some((aus[0][..self.hs].to_vec(), logits))
    }

    /// Wie viele Positionen der Spiegel auf den Karten hoechstens fasst.
    pub fn kontext_auf_karten(&self) -> usize {
        self.kap_hoechstens
    }

    /// Die Zustaende auf den Karten, je rekurrenter Ebene und Karte ihre
    /// Adressen (Zustand, Fenster).
    fn wege(&self, m: &IntegerModel, cache: &mut KVCache) -> Option<Vec<Vec<(u64, u64)>>> {
        let mut wege: Vec<Vec<(u64, u64)>> = Vec::new();
        if let Some(ms) = m.zustandsmasse.as_ref() {
            let rekurrent: Vec<bool> = m.layers.iter().map(|l| l.ist_rekurrent()).collect();
            let speicher = cache.zustand_bereit(&rekurrent, ms.wert_koepfe, ms.schluessel_dim, ms.wert_dim, ms.kanaele);
            for (ebene, je) in &self.zustandsteile {
                let teile: Vec<_> = je.iter().zip(&self.teile).map(|((k0, n, b), t)| (t.karte, *k0, *n, b.clone())).collect();
                wege.push(speicher.wegzustand_teile(*ebene, &teile)?);
            }
        }
        Some(wege)
    }

    /// Den Spiegel und die Statistik nach dem Token an `pos` nachziehen: K
    /// und V in den Speicher der CPU, die gewaehlten Experten in die Zaehlung.
    fn nachziehen(&self, m: &IntegerModel, cache: &mut KVCache, aus: &[Vec<i16>], pos: usize) {
        let d = self.kopf_dim;
        let mut platz = 0usize;
        for l in &m.layers {
            if !l.ist_rekurrent() {
                let basis = (self.kv_versatz + platz * ausgerichtet(2 * self.kv_je_teil * d * 2)) / 2;
                for (c, teil) in aus.iter().enumerate() {
                    for h in 0..self.kv_je_teil {
                        let k = &teil[basis + h * d..basis + (h + 1) * d];
                        let v = &teil[basis + (self.kv_je_teil + h) * d..basis + (self.kv_je_teil + h + 1) * d];
                        cache.write(l.layer_idx, c * self.kv_je_teil + h, pos, k, v);
                    }
                }
                platz += 1;
            }
        }
        if let Some(s) = cache.spiegel.as_mut() {
            s.gespiegelt = pos + 1;
        }
        for (platz, l) in m.layers.iter().enumerate() {
            if let Feedforward::Moe(moe) = &l.ffn {
                let basis = (self.exp_versatz + platz * ausgerichtet(4 * moe.top_k.max(1))) / 2;
                let experten: Vec<u16> = (0..moe.top_k).map(|j| aus[0][basis + 2 * j] as u16).collect();
                moe.wahl.zaehlen(&experten);
            }
        }
    }

    /// Bringt den Spiegel des Caches auf die `n_cpu` Positionen der CPU, mit
    /// Platz fuer mindestens `noetig` Positionen.
    fn spiegel_bereit(&self, m: &IntegerModel, cache: &mut KVCache, noetig: usize, n_cpu: usize) -> Result<(), String> {
        let d = self.kopf_dim;
        let passt = cache.spiegel.as_ref().is_some_and(|s| {
            s.kap >= noetig && s.teile.len() == self.teile.len() && s.teile.iter().zip(&self.teile).all(|(a, b)| a.karte.gleich(&b.karte))
        });
        if !passt {
            // ⚑ Erst den alten Spiegel freigeben, dann den neuen belegen, und
            //   in Schritten von einem Viertel statt auf die naechste
            //   Zweierpotenz (2026-12-14): Bei 65 536 Positionen verdoppelte
            //   er sich sonst auf 2,6 GB neben den alten 1,3 GB; das Belegen
            //   scheiterte, und ab da rechnete jeder Token auf der CPU
            //   (1,4 statt 30 Token/s), ohne ein Wort.
            cache.spiegel = None;
            let grenze = m.cos_lut.len() / (m.drehbreite / 2).max(1);
            let gewuenscht = (noetig + noetig / 4).max(1024).next_multiple_of(4096).min(grenze.max(noetig));
            // ⛔️ Nie ueber das, was die Karten fassen, solange der Bedarf darin
            //   liegt (sonst rechnete ab dort jeder Token auf der CPU).
            let kap = if noetig <= self.kap_hoechstens { gewuenscht.min(self.kap_hoechstens) } else { gewuenscht }.max(noetig);
            let bytes = self.kv_je_teil * kap * d * 2;
            let mut teile = Vec::with_capacity(self.teile.len());
            for t in &self.teile {
                let mut k = Vec::with_capacity(self.achtsame);
                let mut v = Vec::with_capacity(self.achtsame);
                for _ in 0..self.achtsame {
                    k.push(t.karte.puffer(bytes)?);
                    v.push(t.karte.puffer(bytes)?);
                }
                let ablage = t.karte.puffer(m.num_heads * kap * 4)?;
                teile.push(KvTeil { karte: t.karte, k, v, ablage });
            }
            cache.spiegel = Some(KvSpiegel { teile, kap, gespiegelt: 0 });
        }
        let s = cache.spiegel.as_ref().expect("eben angelegt");
        if s.gespiegelt < n_cpu {
            let von = s.gespiegelt;
            for (platz, l) in m.layers.iter().filter(|l| !l.ist_rekurrent()).enumerate() {
                for (c, teil) in s.teile.iter().enumerate() {
                    for h in 0..self.kv_je_teil {
                        let (ks, vs) = cache.lesen(l.layer_idx, c * self.kv_je_teil + h, n_cpu - 1);
                        let kk: Vec<u8> = ks[von * d..n_cpu * d].iter().flat_map(|x| x.to_le_bytes()).collect();
                        let vv: Vec<u8> = vs[von * d..n_cpu * d].iter().flat_map(|x| x.to_le_bytes()).collect();
                        let versatz = (h * s.kap + von) * d * 2;
                        teil.k[platz].hoch(versatz, &kk)?;
                        teil.v[platz].hoch(versatz, &vv)?;
                    }
                }
            }
            cache.spiegel.as_mut().expect("da").gespiegelt = n_cpu;
        }
        Ok(())
    }

    /// Reiht alle Kerne des Tokens auf allen Karten ein; Rueckgabe je Karte
    /// ihr Ausgabebereich.
    fn einreihen(
        &self,
        m: &IntegerModel,
        hidden: &[i16],
        pos: usize,
        cache: &KVCache,
        wege: &[Vec<(u64, u64)>],
        kopf: Option<Wegkopf<'_>>,
    ) -> Result<Abgeholt, String> {
        let spiegel = cache.spiegel.as_ref().ok_or("kein Spiegel")?;
        let hoch: Vec<u8> = hidden.iter().flat_map(|x| x.to_le_bytes()).collect();
        for t in &self.teile {
            t.arbeit_puffer.hoch((t.arbeit.h - t.arbeit_puffer.adresse(0)) as usize, &hoch)?;
            // ⛔️ **Erst auf das Hochgeladene warten** (2026-12-13, ein Wettlauf):
            //   Verborgener Zustand, KV-Spiegel und Faltungsfenster gehen im
            //   alten Standardstrom hinauf; aus gewoehnlichem Arbeitsspeicher
            //   kehrt die Kopie zurueck, bevor sie auf der Karte ist. Die
            //   Stroeme des Wegs sind nicht blockierend und warten nicht
            //   darauf; ein Kern las so gelegentlich alte Werte (einmal ein
            //   anderer Abdruck unter dem Profiler). Der Nebenstrom wartet
            //   ohnehin auf den Hauptstrom.
            t.karte.ereignis_setzen(t.e_hoch, 0)?;
            t.karte.warte_auf(t.e_hoch, t.haupt)?;
        }
        let im_graph = self.teile.len() == 1 && self.ebenen_im_graph(m, pos, spiegel, wege)?;
        let mut wege_iter = wege.iter();
        for (nr, l) in m.layers.iter().enumerate() {
            if im_graph {
                break;
            }
            let zustand = if l.ist_rekurrent() { Some(wege_iter.next().ok_or("Zustand fehlt")?) } else { None };
            for (c, t) in self.teile.iter().enumerate() {
                t.mischer(&mut |s| t.ausfuehren(s), &t.arbeit, m, nr, pos, zustand.map(|z| z[c]), &spiegel.teile[c], spiegel.kap, self)?;
            }
            self.abgleich()?;
            for (c, t) in self.teile.iter().enumerate() {
                t.gemisch(&mut |s| t.ausfuehren(s), &t.arbeit, m, nr, c, self)?;
            }
            self.abgleich()?;
            for t in &self.teile {
                t.abschluss(&mut |s| t.ausfuehren(s), &t.arbeit, m, nr, self.teile.len())?;
            }
        }
        // ⚑ **Abholen, waehrend der Kopf rechnet** (2026-12-14): Der alte
        //   Standardstrom wartet nur auf die Ebenen; der verborgene Zustand
        //   kommt herunter, solange der Kopf (rund 1 ms) noch laeuft. Vorher
        //   wartete alles auf die ganze Karte, auch auf den Kopf.
        for t in &self.teile {
            t.karte.ereignis_setzen(t.e_ebenen, t.haupt)?;
        }
        // Der Kopf aus der Schlussnorm jeder Karte (beide rechnen dieselbe).
        let mit_kopf = match kopf {
            Some((k, zusatz)) => {
                let x: Vec<_> = self.teile.iter().map(|t| (t.karte, t.arbeit.n1, t.haupt)).collect();
                k.weg_starten(&x, zusatz).is_ok().then_some(k)
            }
            None => None,
        };
        let mut alle = Vec::with_capacity(self.teile.len());
        for t in &self.teile {
            // Die Stroeme warten nicht auf den Standardstrom des Kopierens;
            // er wartet auf die Ebenen (der Nebenstrom ist im Hauptstrom
            // eingeholt, bevor die Schlussnorm rechnet).
            if mit_kopf.is_some() {
                t.karte.warte_auf(t.e_ebenen, 0)?;
            } else {
                t.karte.warten()?;
            }
        }
        for t in &self.teile {
            let mut roh = vec![0u8; self.aus_bytes];
            t.arbeit_puffer.runter((t.arbeit.h - t.arbeit_puffer.adresse(0)) as usize, &mut roh)?;
            alle.push(roh.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect());
        }
        let logits = match mit_kopf {
            Some(k) => Some(k.weg_abholen()?),
            None => None,
        };
        Ok((alle, logits))
    }

    /// **Der gebuendelte Vorlauf**: die Token `hidden` (eingebettet) ab
    /// Position `pos0` durch alle Ebenen, ohne Kopf; zurueck kommt je Token
    /// der Zustand vor der Schlussnorm, wie bei [`Kartenweg::token`].
    /// `None`, wenn der Weg das nicht nimmt (dann rechnet der Aufrufer Token
    /// fuer Token); vorerst nur auf einer Karte.
    ///
    /// # ⚑ Dieselben Schritte, anders geordnet
    ///
    /// Je Ebene erzeugt jedes Token genau die Schritte, die es beim
    /// Dekodieren einreihen wuerde (`Teil::mischer`, `gemisch`, `abschluss`),
    /// mit einem eigenen Arbeitsbereich. Gerechnet wird dann Schritt fuer
    /// Schritt ueber alle Token: ein Kern fuer jedes Token nacheinander, eine
    /// Tabelle des Sammelkerns einmal fuer alle (`myl_mv_stapel`, jede Zeile
    /// einmal gelesen), die Experten nach dem Router je Experte gesammelt.
    /// Das ist erlaubt, weil ein Kern nur an seinem eigenen Token haengt oder,
    /// wo nicht, an den frueheren Token in derselben Art Kern: der
    /// Zustandsschritt und die Faltung an ihrem Zustand, die Aufmerksamkeit an
    /// K und V der Positionen davor, die ihre Vorbereitung vorher geschrieben
    /// hat. Jede Zahl bleibt dieselbe.
    pub fn vorlauf(&self, m: &IntegerModel, hidden: &[Vec<i16>], pos0: usize, cache: &mut KVCache) -> Option<Vec<Vec<i16>>> {
        // ⚑ **Auch auf zwei Karten** (2026-12-16): je Karte ein Stapelbereich,
        //   die Teilsummen wie beim Dekodieren an beide Karten (das zweite Ziel
        //   rueckt im Stapelkern mit), ein Abgleich nach Mischer und Gemisch
        //   jeder Ebene. Vorher rechnete der Vorlauf auf zwei Karten Token fuer
        //   Token (35B bei 257 k Positionen: 108 Token/s, 40 Minuten).
        //   `MYL_KARTENWEG_STAPEL_ZWEI=0` nimmt ihn dort wieder aus.
        if hidden.is_empty()
            || std::env::var("MYL_KARTENWEG_STAPEL").is_ok_and(|v| v.trim() == "0")
            || (self.teile.len() > 1 && std::env::var("MYL_KARTENWEG_STAPEL_ZWEI").is_ok_and(|v| v.trim() == "0"))
        {
            return None;
        }
        // ⚑ Der gebuendelte Vorlauf nimmt die Schritte eines Tokens auf und
        //   rechnet sie fuer alle; ein dichtes MLP (zwei Tabellen und das
        //   SiLU-Produkt) und eine Aufmerksamkeit ohne Tor gehen ihn ebenso.
        //   `MYL_KARTENWEG_STAPEL_DICHT=0` schliesst beide aus.
        if std::env::var("MYL_KARTENWEG_STAPEL_DICHT").is_ok_and(|v| v.trim() == "0")
            && (!m.achtsamkeit_mit_tor || m.layers.iter().any(|l| matches!(l.ffn, Feedforward::Dense(_))))
        {
            return None;
        }
        let erste_achtsame = m.layers.iter().find(|l| !l.ist_rekurrent())?.layer_idx;
        if cache.positionen_der_ebene(erste_achtsame) != pos0 || pos0 + hidden.len() >= m.cos_lut.len() / (m.drehbreite / 2).max(1) {
            return None;
        }
        let mut puffer = self.stapel.lock().unwrap_or_else(|e| e.into_inner());
        if puffer.is_none() {
            match (0..self.teile.len()).map(|c| self.stapel_anlegen(m, c)).collect::<Result<Vec<_>, _>>() {
                Ok(p) => *puffer = Some(p),
                Err(e) => {
                    crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Kartenweg: kein gebuendelter Vorlauf: {e}")));
                    return None;
                }
            }
        }
        let p = puffer.as_deref()?;
        if p.windows(2).any(|w| w[0].schritt != w[1].schritt) {
            return None;
        }
        let mut aus = Vec::with_capacity(hidden.len());
        for (i, stueck) in hidden.chunks(STAPEL).enumerate() {
            let a = pos0 + i * STAPEL;
            aus.extend(self.vorlauf_stueck(m, p, stueck, a, cache).unwrap_or_else(|e| panic!("Kartenweg, Vorlauf ab Position {a}: {e}")));
        }
        Some(aus)
    }

    fn stapel_anlegen(&self, m: &IntegerModel, c: usize) -> Result<Stapelpuffer, String> {
        let t = &self.teile[c];
        let schritt = ausgerichtet(t.arbeit_roh.len());
        let arbeit = t.karte.puffer(STAPEL * schritt)?;
        let mut roh = vec![0u8; STAPEL * schritt];
        for ziel in roh.chunks_exact_mut(schritt) {
            ziel[..t.arbeit_roh.len()].copy_from_slice(&t.arbeit_roh);
        }
        arbeit.hoch(0, &roh)?;
        // Zwischen zwei Abgleichen hoechstens: die Experten einer Ebene
        // (zwei Runden) und die festen Tabellen der naechsten.
        let (mut e, mut k) = (1usize, 1usize);
        for l in &m.layers {
            if let Feedforward::Moe(moe) = &l.ffn {
                e = e.max(moe.experts.len());
                k = k.max(moe.top_k);
            }
        }
        // Dazu die Tabellen der Kerne in z: hoechstens 16 Starts je Ebene,
        // je Token eine Zeile von hoechstens 64 Werten.
        let fest = 16 * Self::stapel_bytes(4, 4 * STAPEL) + 16 * ausgerichtet(STAPEL * 64 * 8) + 16 * ausgerichtet(STAPEL * 8 * 8);
        let listen = t.karte.puffer(fest + Self::stapel_bytes(2 * e, STAPEL * k) + Self::stapel_bytes(e, STAPEL * k))?;
        let sammel = t.karte.puffer((STAPEL * self.aus_bytes).max(STAPEL * 4 * k))?;
        // Passen die Koepfe zu den Kacheln (`achtung_kachel_z`), braucht es den
        // Puffer der Abschnittswerte nicht; sein Platz geht an die Ablage
        // (mehr Token je Gruppe bei langem Kontext).
        let koepfe = m.num_heads / self.teile.len();
        let kacheln = koepfe_passen(koepfe, m.num_heads / m.num_kv_heads.max(1));
        let ablage = t.karte.puffer(if kacheln { ABLAGE_BYTES + ACHTUNG_TEILE_BYTES } else { ABLAGE_BYTES })?;
        let achtung_teile = t.karte.puffer(if kacheln { 256 } else { ACHTUNG_TEILE_BYTES })?;
        let kachel_hilfe = t.karte.puffer(STAPEL * KACHEL_HILFE)?;
        let x_zerlegt = t.karte.puffer(X_ZERLEGT_BYTES)?;
        let mut anfang = vec![0u8; STAPEL * KACHEL_HILFE];
        for teil in anfang.as_chunks_mut::<KACHEL_HILFE>().0 {
            for h in 0..KACHEL_KOEPFE {
                teil[4 * h..4 * h + 4].copy_from_slice(&i32::MIN.to_le_bytes());
            }
        }
        kachel_hilfe.hoch(0, &anfang)?;
        let wirt = std::sync::Mutex::new(t.karte.wirtspuffer(listen.bytes()));
        Ok(Stapelpuffer { arbeit, schritt, listen, sammel, ablage, achtung_teile, kachel_hilfe, x_zerlegt, wirt })
    }

    /// Bytes eines Stapelstarts: Tabelle, Listen, Eingaben, Ziele.
    fn stapel_bytes(anzahl: usize, token: usize) -> usize {
        ausgerichtet(anzahl * Wegauftrag::BYTES) + ausgerichtet(anzahl * 8) + 2 * ausgerichtet(token * 8)
    }

    /// Ein Stueck des Vorlaufs, hoechstens [`STAPEL`] Token, auf allen Karten.
    fn vorlauf_stueck(&self, m: &IntegerModel, ps: &[Stapelpuffer], hidden: &[Vec<i16>], pos0: usize, cache: &mut KVCache) -> Result<Vec<Vec<i16>>, String> {
        let n = hidden.len();
        let k = self.teile.len();
        self.spiegel_bereit(m, cache, pos0 + n, pos0)?;
        let wege = self.wege(m, cache).ok_or("der Zustand liegt nicht auf der Karte")?;
        // Je Karte: ihr Arbeitsbereich beim Dekodieren und je Token der Abstand
        // zu seinem Bereich im Stapel.
        let bereiche: Vec<std::ops::Range<u64>> = self.teile.iter().map(|t| {
            let b = t.arbeit_puffer.adresse(0);
            b..b + t.arbeit_roh.len() as u64
        }).collect();
        let deltas: Vec<Vec<u64>> = (0..k).map(|c| (0..n).map(|i| ps[c].arbeit.adresse(i * ps[c].schritt).wrapping_sub(bereiche[c].start)).collect()).collect();
        let ws: Vec<Vec<Arbeit>> = (0..k).map(|c| deltas[c].iter().map(|d| self.teile[c].arbeit.verschoben(*d)).collect()).collect();
        // Eine Adresse eines Tokens: im Bereich einer Karte um deren Abstand
        // verschoben (auch die der anderen Karte, wohin die Teilsummen gehen).
        let schieben = |a: u64, i: usize| match bereiche.iter().position(|b| b.contains(&a)) {
            Some(d) => a.wrapping_add(deltas[d][i]),
            None => a,
        };
        for (c, t) in self.teile.iter().enumerate() {
            let basis0 = bereiche[c].start;
            for (i, h) in hidden.iter().enumerate() {
                let b: Vec<u8> = h.iter().flat_map(|x| x.to_le_bytes()).collect();
                ps[c].arbeit.hoch(i * ps[c].schritt + (t.arbeit.h - basis0) as usize, &b)?;
            }
            // Erst auf das Hochgeladene warten (wie in `einreihen`).
            t.karte.ereignis_setzen(t.e_hoch, 0)?;
            t.karte.warte_auf(t.e_hoch, t.haupt)?;
        }
        let mut bump = vec![0usize; k];
        {
            let spiegel = cache.spiegel.as_ref().ok_or("kein Spiegel")?;
            let mut wege_iter = wege.iter();
            for (nr, l) in m.layers.iter().enumerate() {
                // ⚑ Ohne Experten gibt es keinen Abgleich in der Ebene, der die
                //   Tabellen freigibt (2026-12-16, dichte Modelle): einer je
                //   Ebene, dann beginnen sie von vorn.
                if !matches!(l.ffn, Feedforward::Moe(_)) && bump.iter().any(|b| *b > 0) {
                    for t in &self.teile {
                        t.karte.warten()?;
                    }
                    bump.iter_mut().for_each(|b| *b = 0);
                }
                let zustand = if l.ist_rekurrent() { Some(wege_iter.next().ok_or("Zustand fehlt")?) } else { None };
                // Mischer, Gemisch, Abschluss: je Karte alle Token Schritt fuer
                // Schritt, dazwischen der Abgleich wie beim Dekodieren.
                for phase in 0..3 {
                    for (c, t) in self.teile.iter().enumerate() {
                        let mut alle: Vec<Vec<Eigen>> = Vec::with_capacity(n);
                        for (i, w) in ws[c].iter().enumerate() {
                            let mut v: Vec<Eigen> = Vec::new();
                            let erster = i == 0;
                            let mut senke = |s: Schritt<'_>| {
                                let mut e = Eigen::von(s, erster);
                                if let Eigen::Kern { adressen, .. } = &mut e {
                                    adressen.iter_mut().for_each(|a| *a = schieben(*a, i));
                                }
                                v.push(e);
                                Ok(())
                            };
                            match phase {
                                0 => t.mischer(&mut senke, w, m, nr, pos0 + i, zustand.map(|z| z[c]), &spiegel.teile[c], spiegel.kap, self)?,
                                1 => t.gemisch(&mut senke, w, m, nr, c, self)?,
                                _ => t.abschluss(&mut senke, w, m, nr, k)?,
                            }
                            alle.push(v);
                        }
                        self.schritte_ausfuehren(m, t, &ps[c], &mut bump[c], &alle, &ws[c], &deltas, c, nr, spiegel.kap, &bereiche)?;
                    }
                    if phase < 2 {
                        self.abgleich()?;
                    }
                }
            }
        }
        // Die Ausgabebereiche aller Token je Karte eingesammelt herunter.
        let werte = self.aus_bytes / 2;
        let mut je_karte = Vec::with_capacity(k);
        for (c, t) in self.teile.iter().enumerate() {
            self.einsammeln(t, &ps[c], ws[c][0].h, werte, n)?;
            let mut roh = vec![0u8; n * self.aus_bytes];
            ps[c].sammel.runter(0, &mut roh)?;
            je_karte.push(roh);
        }
        let mut zustaende = Vec::with_capacity(n);
        for i in 0..n {
            let aus: Vec<Vec<i16>> = je_karte
                .iter()
                .map(|roh| roh[i * self.aus_bytes..(i + 1) * self.aus_bytes].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect())
                .collect();
            zustaende.push(aus[0][..self.hs].to_vec());
            self.nachziehen(m, cache, &aus, pos0 + i);
        }
        Ok(zustaende)
    }

    /// Fuehrt die gesammelten Schritte aller Token einer Phase auf Karte `c`
    /// aus: je Schritt ein Start fuer alle (Kerne in z, Tabellen im Stapel,
    /// die Experten je Experte gesammelt), sonst je Token nacheinander.
    #[allow(clippy::too_many_arguments)]
    fn schritte_ausfuehren(
        &self,
        m: &IntegerModel,
        t: &Teil,
        p: &Stapelpuffer,
        bump: &mut usize,
        alle: &[Vec<Eigen>],
        ws: &[Arbeit],
        deltas: &[Vec<u64>],
        c: usize,
        nr: usize,
        kap: usize,
        bereiche: &[std::ops::Range<u64>],
    ) -> Result<(), String> {
        let g = &t.ebenen[nr].moe;
        let mut runde2: Vec<Stapelauftrag> = Vec::new();
        for j in 0..alle[0].len() {
            match &alle[0][j] {
                Eigen::Kern { kern, .. } if Wegkarte::hat_folge(*kern) => {
                    self.kern_in_z(t, p, bump, alle, j, 0)?;
                }
                Eigen::Kern { kern, .. } if Wegkarte::hat_z(*kern) => {
                    self.kern_in_z(t, p, bump, alle, j, m.num_heads * kap * 4)?;
                }
                Eigen::Kern { .. } => {
                    for schritte in alle {
                        let Some(Eigen::Kern { kern, adressen, zahlen, gitter, gruppe }) = schritte.get(j) else {
                            return Err("die Token erzeugen verschiedene Schritte".into());
                        };
                        // SAFETY: wie in `Teil::ausfuehren`; die Adressen
                        // eines Tokens zeigen in seinen Arbeitsbereich
                        // (`Stapelpuffer::arbeit`, auf dieser oder der anderen
                        // Karte), der so gross ist wie der des Dekodierens und
                        // denselben Aufbau hat.
                        unsafe { t.karte.starten_in(t.haupt, *kern, adressen, zahlen, *gitter, *gruppe)? };
                    }
                }
                Eigen::Sammel(Some(tafel)) => {
                    let mut auftraege = Vec::with_capacity(tafel.eintraege.len());
                    for e in &tafel.eintraege {
                        let mut e = *e;
                        // Auch Eingaben auf der anderen Karte (um deren Abstand).
                        let schieben = |a: u64, i: usize| match bereiche.iter().position(|b| b.contains(&a)) {
                            Some(d) => a.wrapping_add(deltas[d][i]),
                            None => a,
                        };
                        if e.art & 0x100 != 0 {
                            // Das zweite Ziel liegt auf der anderen Karte: der
                            // feste Unterschied der Stapelbereiche hierher, den
                            // Abstand je Token rechnet der Stapelkern dazu.
                            let d = bereiche.iter().position(|b| b.contains(&e.abstaende)).ok_or("Teilsummen ohne Ziel auf einer Karte")?;
                            e.abstaende = e.abstaende.wrapping_add(deltas[d][0]).wrapping_sub(deltas[c][0]);
                        }
                        let liste = if e.art & 0x800 != 0 { Vec::new() } else { (0..deltas[c].len()).map(|i| (schieben(e.x, i), schieben(e.aus, i))).collect() };
                        auftraege.push((e, liste));
                    }
                    self.stapel_starten(t, p, bump, &auftraege)?;
                }
                Eigen::Sammel(None) => return Err("eine Tabelle fehlt beim ersten Token".into()),
                Eigen::Experten { runde: 1 } => {
                    let (r1, r2) = self.experten_gruppen(m, t, p, ws, g, nr, c)?;
                    *bump = 0;
                    self.stapel_starten(t, p, bump, &r1)?;
                    runde2 = r2;
                }
                Eigen::Experten { .. } => self.stapel_starten(t, p, bump, &runde2)?,
                Eigen::Leer => {}
            }
        }
        Ok(())
    }

    /// **Ein Kern fuer alle Token in einem Start** (`<kern>_z`): je Token
    /// seine Argumente als Zeile einer Tabelle, Zahlen auf 64 Bit erweitert.
    /// Die Aufmerksamkeit bekommt je Token eine eigene Ablage
    /// (`Stapelpuffer::ablage`, `je_ablage` Bytes); beim Dekodieren teilen
    /// sich die Token eine, weil sie nacheinander rechnen. Passen nicht alle
    /// Ablagen hinein, in mehreren Starts.
    ///
    /// Hat der Kern einen fuer eine Folge (`<kern>_folge`, die Zustandsschicht),
    /// rechnet dieser die Token der Reihe nach in einem Start.
    fn kern_in_z(&self, t: &Teil, p: &Stapelpuffer, bump: &mut usize, alle: &[Vec<Eigen>], j: usize, je_ablage: usize) -> Result<(), String> {
        let Some(Eigen::Kern { kern, adressen, zahlen, gitter, gruppe }) = alle[0].get(j) else {
            return Err("kein Kern".into());
        };
        let zeile = adressen.len() + zahlen.len();
        let achtung = *kern == Wegkern::Aufmerksamkeit;
        if achtung
            && std::env::var("MYL_ACHTUNG_GETEILT").map_or(true, |v| v.trim() != "0")
            && zahlen.get(1).is_some_and(|g| (1..=8).contains(g))
            && zahlen.get(2).is_some_and(|d| (4..=256).contains(d) && d % 4 == 0)
            && alle.iter().any(|s| matches!(s.get(j), Some(Eigen::Kern { zahlen: z, .. }) if z.get(3).is_some_and(|n| *n as usize >= ACHTUNG_GETEILT_AB)))
        {
            if zahlen.get(1).is_some_and(|g| koepfe_passen(gitter.0 as usize, *g as usize)) {
                return self.achtung_kachel_z(t, p, bump, alle, j, je_ablage);
            }
            return self.achtung_geteilt_z(t, p, bump, alle, j, je_ablage);
        }
        let folge = Wegkarte::hat_folge(*kern);
        let je_start = if achtung { (p.ablage.bytes() / je_ablage.max(1)).max(1) } else { alle.len() };
        if achtung && je_ablage > p.ablage.bytes() {
            return Err("die Ablage der Aufmerksamkeit passt nicht".into());
        }
        for stueck in alle.chunks(je_start) {
            let mut roh = vec![0u8; stueck.len() * zeile * 8];
            for (i, schritte) in stueck.iter().enumerate() {
                let Some(Eigen::Kern { kern: k2, adressen: a, zahlen: z, gitter: g, gruppe: r }) = schritte.get(j) else {
                    return Err("die Token erzeugen verschiedene Schritte".into());
                };
                if k2 != kern || a.len() != adressen.len() || z.len() != zahlen.len() || g != gitter || r != gruppe {
                    return Err(format!("{kern:?}: die Token starten verschieden"));
                }
                let o = i * zeile * 8;
                for (n, w) in a.iter().enumerate() {
                    // Die Ablage der Aufmerksamkeit (das fuenfte Argument) je Token.
                    let w = if achtung && n == 4 { p.ablage.adresse(i * je_ablage) } else { *w };
                    roh[o + 8 * n..o + 8 * n + 8].copy_from_slice(&w.to_le_bytes());
                }
                for (n, v) in z.iter().enumerate() {
                    let q = o + 8 * (a.len() + n);
                    roh[q..q + 8].copy_from_slice(&i64::from(*v).to_le_bytes());
                }
            }
            if *bump + roh.len() > p.listen.bytes() {
                return Err(format!("die Tabelle in z passt nicht ({} + {} Byte)", *bump, roh.len()));
            }
            self.listen_hoch(t, p, *bump, &roh)?;
            // SAFETY: Jede Zeile ist der Einzelstart eines Tokens (siehe den
            // Zweig ohne Huelle in `vorlauf_stueck`), die Ablage der
            // Aufmerksamkeit ein eigener Bereich je Token; die Tabelle liegt
            // eben hochgeladen in `Stapelpuffer::listen`.
            unsafe {
                if folge {
                    t.karte.starten_folge_in(t.haupt, *kern, (p.listen.adresse(*bump), zeile), *gitter, stueck.len(), *gruppe)?
                } else {
                    t.karte.starten_z_in(t.haupt, *kern, (p.listen.adresse(*bump), zeile), *gitter, stueck.len(), *gruppe)?
                }
            };
            *bump += ausgerichtet(roh.len());
        }
        Ok(())
    }

    /// **Legt `roh` ab `bump` in `Stapelpuffer::listen`**, geordnet vor den
    /// folgenden Kernen des Hauptstroms: ueber den festgehaltenen Spiegel im
    /// Strom (der Wirt haelt nicht an), sonst synchron mit einem Ereignis, auf
    /// das der Hauptstrom wartet.
    ///
    /// ⚠️ Ein Bereich hinter `bump` wird erst nach einem Abgleich mit der
    /// Karte wieder beschrieben (`bump` faellt nur dort auf null), also liest
    /// keine Kopie im Strom mehr aus ihm.
    fn listen_hoch(&self, t: &Teil, p: &Stapelpuffer, bump: usize, roh: &[u8]) -> Result<(), String> {
        listen_hoch_ort(&Stapelort { karte: t.karte, strom: t.haupt, e_hoch: Some(t.e_hoch), listen: &p.listen, x_zerlegt: &p.x_zerlegt, wirt: &p.wirt }, bump, roh)
    }

    /// **Die Aufmerksamkeit aller Token in Kacheln** (`myl_kachel_*` in
    /// `kerne.cu`): je Token eine Zeile (q, Ablage, Hilfe, Ziel, n); eine
    /// Fadengruppe laedt einen Abschnitt der Schluessel und Werte einmal und
    /// rechnet ihn fuer vier Token und alle Abfragekoepfe ihres KV-Kopfs.
    /// Groesstes, Summe und Wahrscheinlichkeit mal Wert ueber ganzzahlige
    /// Atomics in die Hilfe des Tokens, also keine Puffer, die mit den
    /// Abschnitten wachsen. Die Token in Gruppen, deren Ablagen passen.
    fn achtung_kachel_z(&self, t: &Teil, p: &Stapelpuffer, bump: &mut usize, alle: &[Vec<Eigen>], j: usize, je_ablage: usize) -> Result<(), String> {
        // Hinter der Ablage die zerlegten Wahrscheinlichkeiten (`ka_wb` in
        // `kerne.cu`, je Wert zwei Byte).
        let je_ablage = je_ablage / 4 * 6;
        let mut zeilen: Vec<(Vec<u64>, Vec<i32>, u32)> = Vec::with_capacity(alle.len());
        for s in alle {
            let Some(Eigen::Kern { adressen, zahlen, gitter, .. }) = s.get(j) else {
                return Err("die Token erzeugen verschiedene Schritte".into());
            };
            zeilen.push((adressen.clone(), zahlen.clone(), gitter.0));
        }
        let koepfe = zeilen[0].2 as usize;
        let &[q_zeile, gruppe, d, _, kap, mult, punkt_schieb, laenge, lut_schieb, frac] = zeilen[0].1.as_slice() else {
            return Err("Aufmerksamkeit: Zahlen passen nicht".into());
        };
        let kv = koepfe / gruppe.max(1) as usize;
        let (k, v, lut) = (zeilen[0].0[1], zeilen[0].0[2], zeilen[0].0[3]);
        if je_ablage > p.ablage.bytes() {
            return Err("die Ablage eines Tokens passt nicht".into());
        }
        let je_start = (p.ablage.bytes() / je_ablage.max(1)).clamp(1, zeilen.len());
        for (s, stueck) in zeilen.chunks(je_start).enumerate() {
            let token = stueck.len();
            let mut roh = Vec::with_capacity(token * KACHEL_ZEILE * 8);
            let mut nmax = 0usize;
            for (i, (a, z, _)) in stueck.iter().enumerate() {
                let n = z[3] as usize;
                nmax = nmax.max(n);
                let hilfe = p.kachel_hilfe.adresse(((s * je_start + i) % STAPEL) * KACHEL_HILFE);
                for w in [a[0], p.ablage.adresse(i * je_ablage), hilfe, a[5], n as u64] {
                    roh.extend(w.to_le_bytes());
                }
            }
            if *bump + roh.len() > p.listen.bytes() {
                return Err("die Zeilen der Aufmerksamkeit passen nicht".into());
            }
            self.listen_hoch(t, p, *bump, &roh)?;
            let z = p.listen.adresse(*bump);
            *bump += ausgerichtet(roh.len());
            let ganz = |v: usize| u32::try_from(v).map_err(|_| "Gitter zu gross".to_string());
            let tt = token as i32;
            // SAFETY: Die Zeilen liegen eben hochgeladen; q, Ziel und n wie beim
            // Einzelstart je Token, Ablage und Hilfe eigene Bereiche der Puffer
            // des Vorlaufs (die Hilfe im Anfangszustand, den `myl_kachel_summe`
            // wiederherstellt); Schluessel, Werte und Tafel der Ebene.
            unsafe {
                // Die Punkte auf den Tensor Cores (`myl_tc_punkte`, 16 Token je
                // Kachel), wo `d` durch 32 teilbar ist; sonst mit `dp4a`.
                if d % 32 == 0 && tensorkerne() {
                    t.karte.starten_3d_in(t.haupt, Wegkern::TcQ, &[z], &[d, q_zeile], (ganz(koepfe)?, 1, ganz(token)?), ((d as u32 / 4).next_power_of_two(), 1))?;
                    t.karte.starten_3d_in(t.haupt, Wegkern::TcPunkte, &[z, k], &[tt, gruppe, d, kap, q_zeile, mult, punkt_schieb], (ganz(kv)?, ganz(nmax.div_ceil(TC_PUNKTE_POS))?, ganz(token.div_ceil(16))?), (256, 1))?;
                } else {
                    t.karte.starten_3d_in(t.haupt, Wegkern::KachelPunkte, &[z, k], &[tt, gruppe, d, kap, q_zeile, mult, punkt_schieb], (ganz(kv)?, ganz(nmax.div_ceil(32))?, ganz(token.div_ceil(4))?), (256, 1))?;
                }
                // Mit den Tensor Cores schreibt der Exponentenkern nur die
                // Summe; die Normierung bildet die Exponenten neu.
                let tc_pv = frac <= 14 && d % 64 == 0 && tensorkerne();
                t.karte.starten_3d_in(t.haupt, Wegkern::KachelExp, &[z, lut], &[kap, laenge, lut_schieb, i32::from(!tc_pv)], (ganz(koepfe)?, ganz(nmax.div_ceil(1024))?, ganz(token)?), (256, 1))?;
                if tc_pv {
                    // Auf den Tensor Cores: erst die Wahrscheinlichkeiten
                    // (`myl_kachel_norm`), dann P mal V (`myl_tc_pv`, 16 Token
                    // mal 64 Dimensionen je Kachel).
                    t.karte.starten_3d_in(t.haupt, Wegkern::KachelNorm, &[z, lut], &[kap, frac, laenge, lut_schieb], (ganz(koepfe)?, ganz(nmax.div_ceil(1024))?, ganz(token)?), (256, 1))?;
                    t.karte.starten_3d_in(t.haupt, Wegkern::TcPv, &[z, v], &[tt, gruppe, d, kap], (ganz(kv)?, ganz(nmax.div_ceil(TC_PV))?, ganz(token.div_ceil(16) * (d as usize / 64))?), (256, 1))?;
                } else {
                    // Mit hoechstens 14 Bit je Wahrscheinlichkeit ueber `dp4a`
                    // (`myl_kachel_pv4`, 512 Faeden), sonst wie bisher.
                    let (kern_pv, faeden_pv) = if frac <= 14 { (Wegkern::KachelPv4, 512) } else { (Wegkern::KachelPv, 256) };
                    t.karte.starten_3d_in(t.haupt, kern_pv, &[z, v], &[tt, gruppe, d, kap, frac], (ganz(kv)?, ganz(nmax.div_ceil(256))?, ganz(token.div_ceil(4))?), (faeden_pv, 1))?;
                }
                t.karte.starten_3d_in(t.haupt, Wegkern::KachelSumme, &[z], &[d, frac], (ganz(koepfe)?, 1, ganz(token)?), (256, 1))?;
            }
        }
        Ok(())
    }

    /// **Die Aufmerksamkeit aller Token geteilt** (`myl_achtung_*_z`): wie
    /// [`Teil::achtung_geteilt`] beim Dekodieren, je Token eine Zeile, die
    /// Token in Gruppen, deren Ablagen und Abschnittswerte in die Puffer
    /// passen. Abschnitte zu [`ACHTUNG_ABSCHNITT`] Positionen; im Gitter so
    /// viele, wie das laengste Token der Gruppe braucht.
    fn achtung_geteilt_z(&self, t: &Teil, p: &Stapelpuffer, bump: &mut usize, alle: &[Vec<Eigen>], j: usize, je_ablage: usize) -> Result<(), String> {
        let c = ACHTUNG_ABSCHNITT;
        let mut zeilen: Vec<(Vec<u64>, Vec<i32>, u32)> = Vec::with_capacity(alle.len());
        for s in alle {
            let Some(Eigen::Kern { adressen, zahlen, gitter, .. }) = s.get(j) else {
                return Err("die Token erzeugen verschiedene Schritte".into());
            };
            zeilen.push((adressen.clone(), zahlen.clone(), gitter.0));
        }
        let (koepfe, d, gruppe) = (zeilen[0].2 as usize, zeilen[0].1[2] as usize, zeilen[0].1[1] as usize);
        let kv = koepfe / gruppe.max(1);
        let je_teile = |n: usize| koepfe * n.div_ceil(c) * (8 + 8 * d);
        let mut anfang = 0usize;
        while anfang < zeilen.len() {
            // So viele Token, wie in Ablage und Abschnittspuffer passen.
            let (mut ende, mut teile_bytes) = (anfang, 0usize);
            while ende < zeilen.len() {
                let neu = je_teile(zeilen[ende].1[3] as usize);
                if ende > anfang && ((ende - anfang + 1) * je_ablage > p.ablage.bytes() || teile_bytes + neu > p.achtung_teile.bytes()) {
                    break;
                }
                teile_bytes += neu;
                ende += 1;
            }
            if je_ablage > p.ablage.bytes() || je_teile(zeilen[anfang].1[3] as usize) > p.achtung_teile.bytes() {
                return Err("die Aufmerksamkeit eines Tokens passt nicht in die Puffer".into());
            }
            let gruppe_t = &zeilen[anfang..ende];
            let mut tafeln: [Vec<u64>; 4] = Default::default();
            let mut versatz = 0usize;
            let mut am_meisten = 1usize;
            for (i, (a, z, _)) in gruppe_t.iter().enumerate() {
                let &[q_zeile, gr, d32, n, kap, mult, punkt_schieb, laenge, lut_schieb, frac] = z.as_slice() else {
                    return Err("Aufmerksamkeit: Zahlen passen nicht".into());
                };
                let abschnitte = (n as usize).div_ceil(c);
                am_meisten = am_meisten.max(abschnitte);
                let ablage = p.ablage.adresse(i * je_ablage);
                let teile = p.achtung_teile.adresse(versatz);
                versatz += je_teile(n as usize);
                let (c32, ab32) = (c as i32, abschnitte as i32);
                let w = |v: i32| i64::from(v) as u64;
                tafeln[0].extend([a[0], a[1], ablage, teile].into_iter().chain([q_zeile, gr, d32, n, kap, mult, punkt_schieb, c32, ab32].map(w)));
                tafeln[1].extend([ablage, teile, a[3]].into_iter().chain([n, kap, laenge, lut_schieb, c32, ab32].map(w)));
                tafeln[2].extend([a[2], ablage, teile].into_iter().chain([gr, d32, n, kap, frac, c32, ab32].map(w)));
                tafeln[3].extend([teile, a[5]].into_iter().chain([d32, ab32, frac].map(w)));
            }
            let token = ende - anfang;
            let starts = [
                (Wegkern::AchtungPunkte, (kv as u32, am_meisten as u32)),
                (Wegkern::AchtungExp, (koepfe as u32, am_meisten as u32)),
                (Wegkern::AchtungPv, (kv as u32, am_meisten as u32)),
                (Wegkern::AchtungSumme, (koepfe as u32, 1)),
            ];
            for (tafel, (kern, gitter)) in tafeln.iter().zip(starts) {
                let roh: Vec<u8> = tafel.iter().flat_map(|x| x.to_le_bytes()).collect();
                if *bump + roh.len() > p.listen.bytes() {
                    return Err("die Tabellen der Aufmerksamkeit passen nicht".into());
                }
                self.listen_hoch(t, p, *bump, &roh)?;
                // SAFETY: je Zeile die Argumente eines Starts wie beim
                // Dekodieren (`Teil::achtung_geteilt`), Ablage und
                // Abschnittswerte je Token in eigenen Bereichen der Puffer des
                // Vorlaufs; die Tafel liegt eben hochgeladen.
                unsafe { t.karte.starten_z_in(t.haupt, kern, (p.listen.adresse(*bump), roh.len() / 8 / token), gitter, token, (256, 1))? };
                *bump += ausgerichtet(roh.len());
            }
            anfang = ende;
        }
        Ok(())
    }

    /// Kopiert je Token `werte` int16 ab `quelle` (im Bereich des ersten
    /// Tokens) nach `Stapelpuffer::sammel`, hintereinander, und wartet.
    fn einsammeln(&self, t: &Teil, p: &Stapelpuffer, quelle: u64, werte: usize, n: usize) -> Result<(), String> {
        let ganz = |v: usize| i32::try_from(v).map_err(|_| format!("{v} passt nicht in int32"));
        // SAFETY: Quelle und Ziel liegen in Puffern des Vorlaufs auf dieser
        // Karte; je Token `werte` Werte im Abstand eines Arbeitsbereichs, das
        // Ziel fasst `n * werte` (`stapel_anlegen`).
        unsafe {
            t.karte.starten_in(
                t.haupt,
                Wegkern::Kopieren,
                &[quelle, p.sammel.adresse(0)],
                &[ganz(n)?, ganz(werte)?, ganz(p.schritt / 2)?, ganz(werte)?],
                gruppen(n * werte),
                (FAEDEN, 1),
            )?;
        }
        t.karte.warten()
    }

    /// **Die Experten einer Ebene je Experte gesammelt**: wartet auf die
    /// Router aller Token, holt ihre Wahl und baut die beiden Runden wie die
    /// Tabellen, die der Router beim Dekodieren beschreibt (Platz `j` eines
    /// Tokens: gate und up nach `hh` bzw. `gg`, `gu` ab `j * zw`, down nach
    /// `d` ab `j * hs`).
    #[allow(clippy::too_many_arguments)]
    fn experten_gruppen(&self, m: &IntegerModel, t: &Teil, p: &Stapelpuffer, ws: &[Arbeit], g: &Gemischplan, nr: usize, c: usize) -> Result<(Vec<Stapelauftrag>, Vec<Stapelauftrag>), String> {
        let n = ws.len();
        let k = g.k;
        let versatz = (self.exp_versatz + g.platz * ausgerichtet(4 * k.max(1))) as u64;
        self.einsammeln(t, p, ws[0].h + versatz, 2 * k, n)?;
        let mut roh = vec![0u8; n * 4 * k];
        p.sammel.runter(0, &mut roh)?;
        let wahl: Vec<i32> = roh.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
        let mut je: Vec<Vec<(usize, u64)>> = vec![Vec::new(); g.experten];
        // ⚑ Auf mehreren Karten nimmt jede die Plaetze `j % teile == c`, dicht
        //   auf `j / teile` gelegt, wie der Router sie beim Dekodieren verteilt.
        let teile = self.teile.len();
        for (i, w) in wahl.chunks_exact(k).enumerate() {
            for (j, e) in w.iter().enumerate() {
                if j % teile != c {
                    continue;
                }
                let e = usize::try_from(*e).ok().filter(|e| *e < g.experten).ok_or_else(|| format!("Ebene {nr}: Experte {e} gibt es nicht"))?;
                je[e].push((i, (j / teile) as u64));
            }
        }
        let (z2, h2) = (g.zw as u64 * 2, m.hidden_size as u64 * 2);
        let mut r1 = Vec::new();
        let mut r2 = Vec::new();
        for (e, glieder) in je.iter().enumerate() {
            if glieder.is_empty() {
                continue;
            }
            let (gate, mut up, down) = (g.vorlagen_cpu[3 * e], g.vorlagen_cpu[3 * e + 1], g.vorlagen_cpu[3 * e + 2]);
            if g.paar {
                up.aus = g.silu_werte;
                r1.push((gate, glieder.iter().map(|&(i, j)| (ws[i].n2, ws[i].hh + j * z2)).collect()));
                r1.push((up, Vec::new()));
            } else {
                r1.push((gate, glieder.iter().map(|&(i, j)| (ws[i].n2, ws[i].gg + j * z2)).collect()));
                r1.push((up, glieder.iter().map(|&(i, j)| (ws[i].n2, ws[i].gu + j * z2)).collect()));
            }
            r2.push((down, glieder.iter().map(|&(i, j)| (ws[i].hh + j * z2, ws[i].d + j * h2)).collect()));
        }
        Ok((r1, r2))
    }

    /// Wie [`stapel_starten_ort`], auf der Karte und im Stapelbereich dieses Teils.
    fn stapel_starten(&self, t: &Teil, p: &Stapelpuffer, bump: &mut usize, auftraege: &[Stapelauftrag]) -> Result<(), String> {
        stapel_starten_ort(&Stapelort { karte: t.karte, strom: t.haupt, e_hoch: Some(t.e_hoch), listen: &p.listen, x_zerlegt: &p.x_zerlegt, wirt: &p.wirt }, bump, auftraege)
    }

    /// **Die Ebenen eines Tokens als aufgenommener Ablauf** (CUDA Graph, eine
    /// Karte): beim ersten Token aufgenommen, danach je Token abgespielt; die
    /// rund 600 Starts kosten so weder den Wirt noch die Pausen der Karte
    /// zwischen ihnen. `false`, wenn es keinen gibt (dann reiht der Aufrufer
    /// ein wie bisher; abschalten mit `MYL_KARTENWEG_GRAPH=0`).
    ///
    /// ⚑ **Dieselben Starts.** Nur zwei Kerne haengen an der Position, die
    /// Vorbereitung der Aufmerksamkeit (`pos`) und die Aufmerksamkeit (`n =
    /// pos + 1`). Sie starten zwischen den Abschnitten des Ablaufs wie bisher,
    /// mit der Position dieses Tokens; alles Uebrige liegt fest, solange die
    /// Adressen von Zustand und KV-Spiegel gleich bleiben
    /// (`Graphweg::schluessel`), sonst wird neu aufgenommen.
    ///
    /// 📌 Erst liefen die beiden ueber ihre Huellen in z mit einer Tafel im
    /// Ablauf: die Aufmerksamkeit kostete so 1,78 statt 1,24 ms je Token bei
    /// 1700 Token Kontext (Nsight Systems), also verworfen.
    fn ebenen_im_graph(&self, m: &IntegerModel, pos: usize, spiegel: &KvSpiegel, wege: &[Vec<(u64, u64)>]) -> Result<bool, String> {
        if std::env::var("MYL_KARTENWEG_GRAPH").is_ok_and(|v| v.trim() == "0") {
            return Ok(false);
        }
        let t = &self.teile[0];
        let kv = &spiegel.teile[0];
        let schluessel: Vec<u64> = wege
            .iter()
            .flatten()
            .flat_map(|(a, b)| [*a, *b])
            .chain(kv.k.iter().chain(&kv.v).map(|p| p.adresse(0)))
            .chain([kv.ablage.adresse(0), spiegel.kap as u64])
            .collect();
        let mut g = self.graph.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|gw| gw.schluessel != schluessel) {
            *g = None;
        }
        if g.is_none() {
            match self.graph_aufnehmen(m, pos, spiegel, wege, schluessel)? {
                Some(gw) => *g = Some(gw),
                None => return Ok(false),
            }
        }
        for teil in &g.as_ref().ok_or("kein Ablauf")?.teile {
            match teil {
                Graphteil::Ablauf(a) => a.starten(t.haupt)?,
                Graphteil::Kern { neben, kern, adressen, zahlen, pos_stelle, plus, gitter, gruppe } => {
                    let mut z = zahlen.clone();
                    z[*pos_stelle] = i32::try_from(pos + plus).map_err(|_| "Position zu gross".to_string())?;
                    t.ausfuehren(Schritt::Kern { neben: *neben, kern: *kern, adressen, zahlen: &z, gitter: *gitter, gruppe: *gruppe })?;
                }
            }
        }
        Ok(true)
    }

    fn graph_aufnehmen(
        &self,
        m: &IntegerModel,
        pos: usize,
        spiegel: &KvSpiegel,
        wege: &[Vec<(u64, u64)>],
        schluessel: Vec<u64>,
    ) -> Result<Option<Graphweg>, String> {
        let t = &self.teile[0];
        if !t.karte.aufnahme_beginnen(t.haupt)? {
            return Ok(None);
        }
        let mut teile: Vec<Graphteil> = Vec::new();
        let ergebnis = (|| -> Result<(), String> {
            let mut senke = |s: Schritt<'_>| match s {
                Schritt::Kern { neben, kern, adressen, zahlen, gitter, gruppe }
                    if kern == Wegkern::AchtungVorbereiten || kern == Wegkern::Aufmerksamkeit =>
                {
                    let (pos_stelle, plus) = if kern == Wegkern::AchtungVorbereiten { (9, 0) } else { (3, 1) };
                    if zahlen.get(pos_stelle).and_then(|z| usize::try_from(*z).ok()) != Some(pos + plus) {
                        return Err(format!("{kern:?}: die Position steht nicht, wo sie erwartet wird"));
                    }
                    // Den Abschnitt bis hier schliessen, den Kern vormerken,
                    // den naechsten Abschnitt beginnen.
                    teile.push(Graphteil::Ablauf(t.karte.aufnahme_beenden(t.haupt)?));
                    teile.push(Graphteil::Kern { neben, kern, adressen: adressen.to_vec(), zahlen: zahlen.to_vec(), pos_stelle, plus, gitter, gruppe });
                    if !t.karte.aufnahme_beginnen(t.haupt)? {
                        return Err("die Aufnahme laesst sich nicht fortsetzen".into());
                    }
                    Ok(())
                }
                anders => t.ausfuehren(anders),
            };
            let mut wege_iter = wege.iter();
            for (nr, l) in m.layers.iter().enumerate() {
                let zustand = if l.ist_rekurrent() { Some(wege_iter.next().ok_or("Zustand fehlt")?[0]) } else { None };
                t.mischer(&mut senke, &t.arbeit, m, nr, pos, zustand, &spiegel.teile[0], spiegel.kap, self)?;
                t.gemisch(&mut senke, &t.arbeit, m, nr, 0, self)?;
                t.abschluss(&mut senke, &t.arbeit, m, nr, 1)?;
            }
            Ok(())
        })();
        // Die Aufnahme endet in jedem Fall.
        let letzter = t.karte.aufnahme_beenden(t.haupt);
        ergebnis?;
        teile.push(Graphteil::Ablauf(letzter?));
        Ok(Some(Graphweg { schluessel, teile }))
    }

    /// Jede Karte setzt ihr Ereignis, jede wartet auf die der anderen.
    fn abgleich(&self) -> Result<(), String> {
        if self.teile.len() < 2 {
            return Ok(());
        }
        for t in &self.teile {
            t.karte.ereignis_setzen(t.ereignis, t.haupt)?;
        }
        for (c, t) in self.teile.iter().enumerate() {
            for (d, u) in self.teile.iter().enumerate() {
                if c != d {
                    t.karte.warte_auf(u.ereignis, t.haupt)?;
                }
            }
        }
        Ok(())
    }
}

/// Wo eine Ebene gebaut wird: Karte, ihre Zwischenwerte, die der anderen,
/// Nummer und Zahl der Karten, Plaetze im Ausgabebereich.
struct Lage {
    karte: Wegkarte,
    /// Adresse der SiLU-Tafel auf dieser Karte.
    silu_lut: u64,
    w: Arbeit,
    peer: Arbeit,
    c: usize,
    p: usize,
    platz_a: usize,
    platz_g: usize,
}

/// **Ein aufgenommener Ablauf der Ebenen** (`Kartenweg::ebenen_im_graph`):
/// Abschnitte und dazwischen die Kerne, die an der Position haengen.
struct Graphweg {
    /// Adressen von Zustand und KV-Spiegel, fuer die er aufgenommen ist.
    schluessel: Vec<u64>,
    teile: Vec<Graphteil>,
}

enum Graphteil {
    Ablauf(integer_llm_kernels::ressourcen::beschleunigt::Weggraph),
    /// Ein Start; `zahlen[pos_stelle]` ist je Token `pos + plus`.
    Kern {
        neben: bool,
        kern: Wegkern,
        adressen: Vec<u64>,
        zahlen: Vec<i32>,
        pos_stelle: usize,
        plus: usize,
        gitter: (u32, u32),
        gruppe: (u32, u32),
    },
}

/// Ab so vielen Positionen rechnet die Aufmerksamkeit beim Dekodieren geteilt.
const ACHTUNG_GETEILT_AB: usize = 512;
/// Hoechstens so viele Positionen je Abschnitt der geteilten Aufmerksamkeit
/// (`ACHTUNG_C` in `kerne.cu`).
const ACHTUNG_ABSCHNITT: usize = 256;

/// Token je Durchgang des gebuendelten Vorlaufs.
const STAPEL: usize = 512;
/// Bytes fuer die Ablagen der Aufmerksamkeit im Vorlauf (je Token Koepfe mal
/// Platz mal vier).
const ABLAGE_BYTES: usize = 64 << 20;
/// Die Aufmerksamkeit in Kacheln: Werte je Zeile, hoechstens so viele Koepfe,
/// Bytes der Hilfe je Token (`KA_*` in `kerne.cu`).
const KACHEL_ZEILE: usize = 5;
const KACHEL_KOEPFE: usize = 32;
const KACHEL_HILFE: usize = 8 * KACHEL_KOEPFE + KACHEL_KOEPFE * 256 * 8 + KACHEL_KOEPFE * 128 * 4 + 8 * KACHEL_KOEPFE;

/// Positionen je Fadengruppe der Punkte auf den Tensor Cores (`TC_C *
/// TC_PT` in `kerne.cu`).
const TC_PUNKTE_POS: usize = 128;

/// Positionen je Fadengruppe von P mal V auf den Tensor Cores (`TC_PV` in
/// `kerne.cu`).
const TC_PV: usize = 4096;

/// Rechnen die Tensor Cores mit (Matrizen und Aufmerksamkeit im Vorlauf)?
/// Abschalten mit `MYL_TENSORKERNE=0`; ohne die Befehle rechnet der Ersatz in
/// `myl_mma_s8` dieselben Zahlen.
fn tensorkerne() -> bool {
    std::env::var("MYL_TENSORKERNE").map_or(true, |v| v.trim() != "0")
}

/// int8 auf den Tensor Cores in Kacheln (`Wegkern::TcMm8K`)? Vorgabe ja,
/// `MYL_TC8_KACHEL=0` nimmt `myl_tc_mm8`.
fn tc8_kacheln() -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| std::env::var("MYL_TC8_KACHEL").map_or(true, |v| v.trim() != "0"))
}

/// Vier Bit auf den Tensor Cores in Kacheln (`Wegkern::TcMm4K`, das Paar
/// `Wegkern::TcMm4pK`)? Vorgabe ja, `MYL_TC4_KACHEL=0` nimmt `myl_tc_mm4`
/// und `myl_tc_mm4p`.
fn tc4_kacheln() -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| std::env::var("MYL_TC4_KACHEL").map_or(true, |v| v.trim() != "0"))
}

/// Passen Koepfe und Gruppe zu den Kacheln?
fn koepfe_passen(koepfe: usize, gruppe: usize) -> bool {
    koepfe <= KACHEL_KOEPFE && (1..=8).contains(&gruppe) && koepfe.is_multiple_of(gruppe)
}

/// Bytes fuer die zerlegten Eingaben der Tensor Cores (je Start; die
/// Experten eines Stuecks: hoechstens 512 Token mal 8 Plaetze mal 512
/// Spalten mal 2 Byte).
const X_ZERLEGT_BYTES: usize = 16 << 20;

/// Bytes fuer die Abschnittswerte der geteilten Aufmerksamkeit im Vorlauf.
const ACHTUNG_TEILE_BYTES: usize = 128 << 20;
/// Token je Fadengruppe im Sammelkern im Stapel.
const JE_GRUPPE: usize = 8;

/// Ein Auftrag des Stapels und seine Token (Eingabe, Ziel).
pub(crate) type Stapelauftrag = (Wegauftrag, Vec<(u64, u64)>);

/// **Die Puffer des gebuendelten Vorlaufs** auf der Karte.
struct Stapelpuffer {
    /// Je Token ein Arbeitsbereich im Aufbau von `Teil::arbeit`, im Abstand
    /// `schritt`.
    arbeit: Wegpuffer,
    schritt: usize,
    /// Tabellen und Listen der Stapelstarts zwischen zwei Abgleichen.
    listen: Wegpuffer,
    /// Eingesammelte Werte aller Token (Wahl der Experten, Ausgaben).
    sammel: Wegpuffer,
    /// Je Token eine Ablage der Aufmerksamkeit (`Kartenweg::kern_in_z`).
    ablage: Wegpuffer,
    /// Je Token die Abschnittswerte der geteilten Aufmerksamkeit.
    achtung_teile: Wegpuffer,
    /// Die Eingaben der Tensor Cores, zerlegt (`myl_tc_x`).
    x_zerlegt: Wegpuffer,
    /// Je Token die Hilfe der Aufmerksamkeit in Kacheln (Anfangszustand:
    /// Groesstes ganz unten, Summen null).
    kachel_hilfe: Wegpuffer,
    /// Festgehaltener Spiegel von `listen` fuer das Hinauf im Strom (nicht
    /// bei jedem Treiber).
    wirt: std::sync::Mutex<Option<integer_llm_kernels::ressourcen::beschleunigt::Wirtspuffer>>,
}

/// Ein Schritt, im Vorlauf aufbewahrt; die Tabellen nur beim ersten Token.
enum Eigen {
    Kern { kern: Wegkern, adressen: Vec<u64>, zahlen: Vec<i32>, gitter: (u32, u32), gruppe: (u32, u32) },
    Sammel(Option<Tafel>),
    Experten { runde: u8 },
    /// Ereignisse: Im Vorlauf laeuft alles in einem Strom, in der Reihenfolge
    /// des Einreihens.
    Leer,
}

impl Eigen {
    fn von(s: Schritt<'_>, erster: bool) -> Eigen {
        match s {
            Schritt::Kern { kern, adressen, zahlen, gitter, gruppe, .. } => {
                Eigen::Kern { kern, adressen: adressen.to_vec(), zahlen: zahlen.to_vec(), gitter, gruppe }
            }
            Schritt::Sammel { tafel, .. } => Eigen::Sammel(erster.then(|| tafel.clone())),
            Schritt::Experten { runde, .. } => Eigen::Experten { runde },
            Schritt::Setzen { .. } | Schritt::Warten { .. } => Eigen::Leer,
        }
    }
}

/// **Ein Schritt eines Tokens**: was `Teil::mischer`, `gemisch` und
/// `abschluss` einreihen, in der Reihenfolge des Dekodierens. Beim Dekodieren
/// fuehrt die Senke jeden Schritt sofort aus (`Teil::ausfuehren`); der
/// gebuendelte Vorlauf sammelt die Schritte aller Token einer Ebene und
/// rechnet jede Tabelle einmal fuer alle (`Kartenweg::vorlauf`).
enum Schritt<'a> {
    Kern { neben: bool, kern: Wegkern, adressen: &'a [u64], zahlen: &'a [i32], gitter: (u32, u32), gruppe: (u32, u32) },
    Sammel { neben: bool, tafel: &'a Tafel },
    /// Die Experten nach dem Router (Runde 1 gate und up, 2 down); die
    /// Tabelle hat der Router dieses Tokens beschrieben.
    Experten { runde: u8, tafel: &'a Tafel },
    Setzen { e: usize, neben: bool },
    Warten { e: usize, neben: bool },
}

/// Wohin ein Token seine Schritte gibt.
type Senke<'s> = dyn FnMut(Schritt<'_>) -> Result<(), String> + 's;

impl Teil {
    /// **Fuehrt einen Schritt aus**, so wie ihn ein Token beim Dekodieren
    /// braucht: Kerne und Tabellen im Haupt- oder Nebenstrom, Ereignisse
    /// zwischen ihnen.
    fn ausfuehren(&self, s: Schritt<'_>) -> Result<(), String> {
        let strom = |neben: bool| if neben { self.neben } else { self.haupt };
        match s {
            // SAFETY: Jede Adresse stammt aus einem Puffer dieses Wegs, eines
            // Zustands oder eines Spiegels auf dieser Karte oder (nur die
            // Teilsummen) der anderen, die alle leben, bis der Token
            // abgeglichen ist; die Groessen sind beim Bauen aus denselben
            // Massen berechnet, mit denen hier gestartet wird. Der
            // Fremdzugriff ist erlaubt (`Kartenweg::bauen`).
            Schritt::Kern { neben, kern: Wegkern::Aufmerksamkeit, adressen, zahlen, gitter, .. }
                if zahlen.get(3).is_some_and(|n| *n as usize >= ACHTUNG_GETEILT_AB)
                    // Grenzen der Kerne: hoechstens 8 Abfragekoepfe je KV-Kopf, 256 Werte je Kopf (durch vier teilbar).
                    && zahlen.get(1).is_some_and(|g| (1..=8).contains(g))
                    && zahlen.get(2).is_some_and(|d| (4..=256).contains(d) && d % 4 == 0)
                    && std::env::var("MYL_ACHTUNG_GETEILT").map_or(true, |v| v.trim() != "0") =>
            {
                self.achtung_geteilt(strom(neben), adressen, zahlen, gitter.0)
            }
            Schritt::Kern { neben, kern, adressen, zahlen, gitter, gruppe } => unsafe {
                self.karte.starten_in(strom(neben), kern, adressen, zahlen, gitter, gruppe)
            },
            // SAFETY: wie oben; die Tabelle und ihre Adressen sind beim Bauen
            // gelegt (der Router schreibt nur Vorlagen derselben Ebene hinein).
            Schritt::Sammel { neben, tafel } => unsafe { self.karte.sammel_in(strom(neben), tafel.adresse, tafel.anzahl, tafel.bloecke) },
            // SAFETY: wie bei `Sammel`.
            Schritt::Experten { tafel, .. } => unsafe { self.karte.sammel_in(self.haupt, tafel.adresse, tafel.anzahl, tafel.bloecke) },
            Schritt::Setzen { e, neben } => self.karte.ereignis_setzen(e, strom(neben)),
            Schritt::Warten { e, neben } => self.karte.warte_auf(e, strom(neben)),
        }
    }

    /// **Die Aufmerksamkeit ueber die Positionen geteilt** (beim Dekodieren
    /// ab [`ACHTUNG_GETEILT_AB`] Positionen): statt einer Fadengruppe je Kopf
    /// Koepfe mal Abschnitte zu [`ACHTUNG_ABSCHNITT`] Positionen, in vier
    /// Starts (`myl_achtung_*` in `kerne.cu`), dieselben Zahlen. Bei 1700
    /// Positionen lief der eine Start mit 16 Fadengruppen auf 84
    /// Multiprozessoren. Abschalten mit `MYL_ACHTUNG_GETEILT=0`.
    fn achtung_geteilt(&self, strom: usize, a: &[u64], z: &[i32], koepfe: u32) -> Result<(), String> {
        let [q, k, v, lut, ablage, aus] = a else {
            return Err("Aufmerksamkeit: Adressen passen nicht".into());
        };
        let &[q_zeile, gruppe, d, n, kap, mult, punkt_schieb, laenge, lut_schieb, frac] = z else {
            return Err("Aufmerksamkeit: Zahlen passen nicht".into());
        };
        // Abschnitte so, dass rund 160 Fadengruppen je KV-Kopf-Gitter laufen
        // (zwei je Multiprozessor), zwischen 32 und `ACHTUNG_ABSCHNITT`
        // Positionen.
        let kv = koepfe as i32 / gruppe.max(1);
        let c = ((n * kv + 159) / 160).clamp(32, ACHTUNG_ABSCHNITT as i32);
        let abschnitte = (n + c - 1) / c;
        let bytes = koepfe as usize * abschnitte as usize * (8 + 8 * d as usize);
        let mut teile = self.achtung_teile.lock().unwrap_or_else(|e| e.into_inner());
        if teile.as_ref().is_none_or(|p| p.bytes() < bytes) {
            // Der Token davor ist abgeholt, niemand liest den alten Puffer mehr.
            *teile = None;
            *teile = Some(self.karte.puffer(bytes.next_power_of_two())?);
        }
        let tp = teile.as_ref().ok_or("kein Puffer")?.adresse(0);
        let gitter = (koepfe, abschnitte as u32);
        // SAFETY: die Adressen des Einzelstarts (wie in `ausfuehren`), dazu
        // `tp` mit Platz fuer alle Abschnitte (eben geprueft).
        unsafe {
            let je_kv = (kv as u32, abschnitte as u32);
            // Acht Faeden je Position, 32 Positionen je Durchgang; eine
            // Zweierpotenz (`groesstes32` faltet als Baum; mit 224 Faeden war
            // das Groesste falsch, gesehen bei 16 384 Positionen).
            let faeden = 256u32;
            self.karte.starten_in(strom, Wegkern::AchtungPunkte, &[*q, *k, *ablage, tp], &[q_zeile, gruppe, d, n, kap, mult, punkt_schieb, c, abschnitte], je_kv, (faeden, 1))?;
            self.karte.starten_in(strom, Wegkern::AchtungExp, &[*ablage, tp, *lut], &[n, kap, laenge, lut_schieb, c, abschnitte], gitter, (256, 1))?;
            self.karte.starten_in(strom, Wegkern::AchtungPv, &[*v, *ablage, tp], &[gruppe, d, n, kap, frac, c, abschnitte], je_kv, (256, 1))?;
            self.karte.starten_in(strom, Wegkern::AchtungSumme, &[tp, *aus], &[d, abschnitte, frac], (koepfe, 1), (256, 1))
        }
    }

    /// Reiht einen Kern ein.
    fn k(&self, s: &mut Senke<'_>, kern: Wegkern, adressen: &[u64], zahlen: &[i32], gitter: (u32, u32), gruppe: (u32, u32)) -> Result<(), String> {
        s(Schritt::Kern { neben: false, kern, adressen, zahlen, gitter, gruppe })
    }

    fn sammel(&self, s: &mut Senke<'_>, tafel: &Tafel) -> Result<(), String> {
        s(Schritt::Sammel { neben: false, tafel })
    }

    /// Wie `k`, im Nebenstrom.
    fn k_neben(&self, s: &mut Senke<'_>, kern: Wegkern, adressen: &[u64], zahlen: &[i32], gitter: (u32, u32), gruppe: (u32, u32)) -> Result<(), String> {
        s(Schritt::Kern { neben: true, kern, adressen, zahlen, gitter, gruppe })
    }

    fn sammel_neben(&self, s: &mut Senke<'_>, tafel: &Tafel) -> Result<(), String> {
        s(Schritt::Sammel { neben: true, tafel })
    }

    /// Der Nebenstrom wartet auf `e` aus dem Hauptstrom (oder umgekehrt).
    fn haupt_an_neben(&self, s: &mut Senke<'_>, e: usize) -> Result<(), String> {
        s(Schritt::Setzen { e, neben: false })?;
        s(Schritt::Warten { e, neben: true })
    }

    fn neben_an_haupt(&self, s: &mut Senke<'_>, e: usize) -> Result<(), String> {
        s(Schritt::Setzen { e, neben: true })?;
        s(Schritt::Warten { e, neben: false })
    }

    #[allow(clippy::too_many_arguments)]
    fn rmsnorm(
        &self,
        s: &mut Senke<'_>,
        m: &IntegerModel,
        (x, xs, gamma, gs, aus): (u64, u64, u64, u64, u64),
        zeilen: usize,
        n: usize,
        (x_zeile, xs_zeile, xs_elem, aus_zeile): (usize, usize, usize, usize),
        inv_n: i64,
        eps: i64,
        aus_frac: u8,
    ) -> Result<(), String> {
        let ganz = |v: i64| i32::try_from(v).map_err(|_| format!("{v} passt nicht in int32"));
        self.k(
            s,
            Wegkern::Rmsnorm,
            &[x, xs, gamma, gs, self.tafeln.rsqrt, aus],
            &[
                n as i32,
                x_zeile as i32,
                xs_zeile as i32,
                xs_elem as i32,
                0,
                aus_zeile as i32,
                m.rsqrt_lut.len() as i32,
                i32::from(m.config.rsqrt_input_shift),
                i32::from(m.config.rsqrt_output_frac),
                ganz(inv_n)?,
                ganz(eps)?,
                i32::from(aus_frac),
            ],
            (zeilen as u32, 1),
            (FAEDEN, 1),
        )
    }

    /// Residual und Norm (`myl_residual_norm`): `misch` 2 die Teilsummen
    /// einer Ausgangsprojektion (`b`), 3 die des Gemischs (`b`) und des
    /// geteilten Experten (`geteilt`).
    #[allow(clippy::too_many_arguments)]
    fn residual_norm(
        &self,
        s: &mut Senke<'_>,
        w: &Arbeit,
        m: &IntegerModel,
        (a, fa, facc, b, fo, r_aus): (u64, u64, u64, u64, u64, u64),
        misch: i32,
        (geteilt, tor, k, tor_frac, teil_abst): (u64, u64, usize, u8, u64),
        norm: Option<(u64, u64, u64, u8)>,
        bezug: i32,
        teile: usize,
    ) -> Result<(), String> {
        let cfg = &m.config;
        let (gamma, gs, n_aus, aus_frac) = norm.unwrap_or((w.null, w.null, w.null, 0));
        self.k(
            s,
            Wegkern::ResidualNorm,
            &[
                a,
                fa,
                facc,
                b,
                w.gew,
                geteilt,
                tor,
                self.tafeln.sigmoid,
                fo,
                r_aus,
                gamma,
                gs,
                self.tafeln.rsqrt,
                n_aus,
                w.zaehler,
                w.quad,
                teil_abst,
            ],
            &[
                m.hidden_size as i32,
                misch,
                k as i32,
                i32::from(cfg.prob_frac_bits),
                i32::from(tor_frac),
                m.sigmoid_lut.len() as i32,
                i32::from(m.sigmoid_versatz),
                i32::from(m.sigmoid_ein_frac),
                i32::from(m.sigmoid_aus_frac),
                i32::from(norm.is_some()),
                m.rsqrt_lut.len() as i32,
                i32::from(cfg.rsqrt_input_shift),
                i32::from(cfg.rsqrt_output_frac),
                i32::try_from(m.inv_n_q20).map_err(|e| e.to_string())?,
                i32::from(aus_frac),
                bezug,
                teile as i32,
            ],
            gruppen(m.hidden_size),
            (FAEDEN, 1),
        )
    }

    /// Der Mischer der Ebene `nr` bis zur Teilsumme der Ausgangsprojektion.
    #[allow(clippy::too_many_arguments)]
    fn mischer(
        &self,
        s: &mut Senke<'_>,
        w: &Arbeit,
        m: &IntegerModel,
        nr: usize,
        pos: usize,
        zustand: Option<(u64, u64)>,
        kv: &KvTeil,
        kap: usize,
        weg: &Kartenweg,
    ) -> Result<(), String> {
        let plan = &self.ebenen[nr];
        let hs = m.hidden_size;
        let cfg = &m.config;
        let sig = (m.sigmoid_lut.len() as i32, i32::from(m.sigmoid_versatz), i32::from(m.sigmoid_ein_frac), i32::from(m.sigmoid_aus_frac));
        // Norm vor dem Mischer; ab der zweiten Ebene rechnet sie der Abschluss
        // der vorigen mit.
        if nr == 0 {
            self.rmsnorm(s, m, (w.h, plan.n1_xs, plan.n1_gamma, plan.n1_gs, w.n1), 1, hs, (hs, hs, 1, hs), m.inv_n_q20, 0, plan.norm_attn_frac)?;
        }
        match &plan.misch {
            Mischplan::Zustand(z) => {
                let ms = m.zustandsmasse.as_ref().ok_or("ohne Zustandsmasse")?;
                let (zust, fenster) = zustand.ok_or("Zustand fehlt")?;
                let (sd, wd) = (ms.schluessel_dim, ms.wert_dim);
                let (sk, wk) = (z.sk, z.wk);
                if !(sd <= 128 && wd % 32 == 0 && wd <= 1024) {
                    return Err("Zustandsmasse ausserhalb der Spaltenbloecke".into());
                }
                // ⚑ z im Nebenstrom, waehrend Vorbereitung und Schritt laufen.
                self.haupt_an_neben(s, self.e_n1)?;
                self.sammel_neben(s, &z.zproj)?;
                s(Schritt::Setzen { e: self.e_z, neben: true })?;
                self.sammel(s, &z.proj)?;
                self.k(
                    s,
                    Wegkern::ZustandVorbereiten,
                    &[
                        z.conv_w,
                        z.conv_s,
                        z.conv_af,
                        self.tafeln.sigmoid,
                        fenster,
                        w.qkv,
                        z.q_xs,
                        z.k_xs,
                        w.eins,
                        w.null,
                        self.tafeln.rsqrt,
                        w.qn,
                        w.kn,
                        z.v_fin,
                        w.vw,
                        w.b,
                        w.a,
                        self.tafeln.softplus,
                        self.tafeln.zerfall,
                        z.dt,
                        z.dt_s,
                        z.exp_a,
                        z.exp_s,
                        w.beta,
                        w.gz,
                        z.vor_zahlen,
                    ],
                    &[],
                    ((2 * sk + (wk * wd).div_ceil(FAEDEN as usize) + 1) as u32, 1),
                    (FAEDEN, 1),
                )?;
                use integer_llm_kernels::zustandsschicht as zk;
                self.k(
                    s,
                    Wegkern::ZustandSpalten,
                    &[zust, w.qn, w.kn, w.vw, w.gz, w.beta, w.akk],
                    &[
                        sd as i32,
                        wd as i32,
                        ms.auffaecherung() as i32,
                        zk::ZERFALL_FRAC as i32,
                        (zk::ZUSTAND_FRAC + zk::NORM_FRAC - zk::INTERN_FRAC) as i32,
                        (zk::INTERN_FRAC - zk::WERT_FRAC) as i32,
                        zk::WERT_FRAC as i32,
                        (zk::ZUSTAND_FRAC - zk::NORM_FRAC - zk::INTERN_FRAC) as i32,
                    ],
                    (wk as u32, (wd / 32) as u32),
                    (32, 16),
                )?;
                s(Schritt::Warten { e: self.e_z, neben: false })?;
                self.k(
                    s,
                    Wegkern::ZustandAus,
                    &[w.akk, w.z, z.ng, z.ngs, self.tafeln.rsqrt, self.tafeln.silu, z.silu_sk, w.getort, w.fr],
                    &[
                        wd as i32,
                        (zk::ZUSTAND_FRAC + zk::NORM_FRAC) as i32,
                        m.rsqrt_lut.len() as i32,
                        i32::from(cfg.rsqrt_input_shift),
                        i32::from(cfg.rsqrt_output_frac),
                        integer_llm_kernels::rmsnorm::inv_n_q20(wd) as i32,
                        i32::try_from(m.norm_eps_q40).map_err(|e| e.to_string())?,
                        m.silu_lut.len() as i32,
                        i32::from(cfg.silu_in_frac),
                        i32::from(cfg.silu_lut_offset),
                        i32::from(cfg.silu_out_frac),
                    ],
                    (wk as u32, 1),
                    (wd.next_power_of_two().max(32) as u32, 1),
                )?;
                self.sammel(s, &z.aus)?;
            }
            Mischplan::Achtsamkeit(at) => {
                let d = m.head_dim;
                let (koepfe, kvn) = (at.koepfe, at.kv);
                self.sammel(s, &at.qkv)?;
                let inv = integer_llm_kernels::rmsnorm::inv_n_q20(d);
                let kv_aus = w.h + (weg.kv_versatz + at.platz * ausgerichtet(2 * weg.kv_je_teil * d * 2)) as u64;
                self.k(
                    s,
                    Wegkern::AchtungVorbereiten,
                    &[
                        w.qr,
                        w.kr,
                        w.vr,
                        at.qg,
                        at.qgs,
                        at.kg,
                        at.kgs,
                        self.tafeln.rsqrt,
                        self.tafeln.cos,
                        self.tafeln.sin,
                        w.qn,
                        kv.k[at.platz].adresse(0),
                        kv.v[at.platz].adresse(0),
                        kv_aus,
                    ],
                    &[
                        koepfe as i32,
                        kvn as i32,
                        d as i32,
                        (if m.achtsamkeit_mit_tor { 2 * d } else { d }) as i32,
                        i32::from(at.q_frac),
                        i32::from(at.k_frac),
                        i32::from(at.q_out),
                        i32::from(at.k_out),
                        (m.drehbreite / 2) as i32,
                        pos as i32,
                        i32::from(cfg.rope_frac_bits),
                        kap as i32,
                        m.rsqrt_lut.len() as i32,
                        i32::from(cfg.rsqrt_input_shift),
                        i32::from(cfg.rsqrt_output_frac),
                        inv as i32,
                    ],
                    ((koepfe + kvn) as u32, 1),
                    (FAEDEN, 1),
                )?;
                let punkt_schieb = (u16::from(at.q_out) + u16::from(at.k_out) + 15).saturating_sub(u16::from(cfg.score_frac_bits)) as i32;
                let lut_schieb = cfg.score_frac_bits.saturating_sub(cfg.exp_input_frac);
                self.k(
                    s,
                    Wegkern::Aufmerksamkeit,
                    &[w.qn, kv.k[at.platz].adresse(0), kv.v[at.platz].adresse(0), self.tafeln.exp, kv.ablage.adresse(0), w.ao],
                    &[
                        d as i32,
                        (koepfe / kvn) as i32,
                        d as i32,
                        (pos + 1) as i32,
                        kap as i32,
                        integer_llm_kernels::fixed_point::inv_sqrt_q15(d) as i32,
                        punkt_schieb,
                        m.exp_lut.len() as i32,
                        i32::from(lut_schieb),
                        i32::from(cfg.prob_frac_bits),
                    ],
                    (koepfe as u32, 1),
                    // Die Summe ueber die Positionen in Teilen (`myl_aufmerksamkeit`).
                    (1024, 1),
                )?;
                let mut au = w.ao;
                if at.attn_out_frac != at.v_frac {
                    self.k(
                        s,
                        Wegkern::Umskalieren,
                        &[w.ao, w.null, w.au],
                        &[(koepfe * d) as i32, 0, i32::from(at.v_frac), i32::from(at.attn_out_frac), 0],
                        gruppen(koepfe * d),
                        (FAEDEN, 1),
                    )?;
                    au = w.au;
                }
                if m.achtsamkeit_mit_tor {
                    self.k(
                        s,
                        Wegkern::Tor,
                        &[au, w.qr + (d * 2) as u64, self.tafeln.sigmoid, w.ag],
                        &[(koepfe * d) as i32, d as i32, (2 * d) as i32, sig.0, i32::from(at.q_frac), sig.1, sig.2, sig.3],
                        gruppen(koepfe * d),
                        (FAEDEN, 1),
                    )?;
                }
                self.sammel(s, &at.o)?;
            }
        }
        Ok(())
    }

    /// Erste Residualaddition, Norm, das Gemisch bis zu den Teilsummen.
    fn gemisch(&self, s: &mut Senke<'_>, w: &Arbeit, m: &IntegerModel, nr: usize, c: usize, weg: &Kartenweg) -> Result<(), String> {
        let plan = &self.ebenen[nr];
        let cfg = &m.config;
        let teile = weg.teile.len();
        let allein = teile == 1;
        self.residual_norm(
            s,
            w,
            m,
            (w.h, plan.res_in, plan.acc_m, if allein { w.mo } else { w.ts_o }, plan.res_mid, w.r),
            if allein { 0 } else { 2 },
            (w.null, w.null, 0, 0, plan.o_abst),
            Some((plan.n2_gamma, plan.n2_gs, w.n2, plan.norm_mlp_frac)),
            plan.bezug_mitte,
            teile,
        )?;
        let g = &plan.moe;
        // ⚑ Ein dichtes MLP: gate und up, SiLU, down, alles im Hauptstrom.
        if g.dicht {
            self.sammel(s, &g.r1_g)?;
            self.k(
                s,
                Wegkern::SiluProdukt,
                &[w.gg_s, w.gu_s, g.silu_sk_g, self.tafeln.silu, w.hh_s],
                &[
                    g.silu_n_g as i32,
                    g.silu_n_g as i32,
                    m.silu_lut.len() as i32,
                    i32::from(cfg.silu_in_frac),
                    i32::from(cfg.silu_lut_offset),
                    i32::from(cfg.silu_out_frac),
                ],
                gruppen(g.silu_n_g),
                (FAEDEN, 1),
            )?;
            return self.sammel(s, &g.r2_g);
        }
        // ⚑ Der geteilte Experte im Nebenstrom (haengt nicht von der Wahl ab).
        self.haupt_an_neben(s, self.e_n2)?;
        self.sammel_neben(s, &g.r1_g)?;
        self.k_neben(
            s,
            Wegkern::SiluProdukt,
            &[w.gg_s, w.gu_s, g.silu_sk_g, self.tafeln.silu, w.hh_s],
            &[
                g.silu_n_g as i32,
                g.silu_n_g as i32,
                m.silu_lut.len() as i32,
                i32::from(cfg.silu_in_frac),
                i32::from(cfg.silu_lut_offset),
                i32::from(cfg.silu_out_frac),
            ],
            gruppen(g.silu_n_g),
            (FAEDEN, 1),
        )?;
        self.sammel_neben(s, &g.r2_g)?;
        self.sammel(s, &g.rt)?;
        let experten_aus = w.h + (weg.exp_versatz + g.platz * ausgerichtet(4 * g.k.max(1))) as u64;
        self.k(
            s,
            Wegkern::Router,
            &[w.rl, self.tafeln.exp, experten_aus, w.gew, g.vorlagen, g.r1.adresse, g.r2.adresse],
            &[
                g.experten as i32,
                g.k as i32,
                m.exp_lut.len() as i32,
                i32::from(g.router_frac.saturating_sub(cfg.exp_input_frac)),
                i32::from(cfg.prob_frac_bits),
                i32::from(g.normieren),
                c as i32,
                teile as i32,
            ],
            (1, 1),
            // Der Rang in vier Teilen je Logit (`router_rumpf`).
            (1024, 1),
        )?;
        s(Schritt::Experten { runde: 1, tafel: &g.r1 })?;
        // Mit einem Paar rechnet r1 die SiLU schon mit (`silu_n` null).
        if g.silu_n > 0 {
            self.k(
                s,
                Wegkern::SiluProdukt,
                &[w.gg, w.gu, g.silu_sk, self.tafeln.silu, w.hh],
                &[
                    g.silu_n as i32,
                    g.abschnitt as i32,
                    m.silu_lut.len() as i32,
                    i32::from(cfg.silu_in_frac),
                    i32::from(cfg.silu_lut_offset),
                    i32::from(cfg.silu_out_frac),
                ],
                gruppen(g.silu_n),
                (FAEDEN, 1),
            )?;
        }
        s(Schritt::Experten { runde: 2, tafel: &g.r2 })?;
        // Der Anteil dieser Karte am Gemisch, hier und bei der anderen
        // (allein mischt der Abschluss selbst).
        if !allein {
            let hs = m.hidden_size;
            let peer = &weg.teile[(c + 1) % teile].arbeit;
            self.k(
                s,
                Wegkern::MischenTeil,
                &[w.d, w.gew, w.ts_s + (c * hs * 8) as u64, peer.ts_s + (c * hs * 8) as u64],
                &[hs as i32, g.k as i32, c as i32, teile as i32],
                gruppen(hs),
                (FAEDEN, 1),
            )?;
        }
        // Der Hauptstrom wartet auf den geteilten Experten.
        self.neben_an_haupt(s, self.e_g)?;
        Ok(())
    }

    /// Zweite Residualaddition aus den Teilsummen und die Norm vor dem Mischer
    /// der naechsten Ebene.
    fn abschluss(&self, s: &mut Senke<'_>, w: &Arbeit, m: &IntegerModel, nr: usize, teile: usize) -> Result<(), String> {
        let plan = &self.ebenen[nr];
        let g = &plan.moe;
        // Nach der letzten Ebene die Schlussnorm (fuer den Kopf im Strom).
        let naechste = match self.ebenen.get(nr + 1) {
            Some(p) => (p.n1_gamma, p.n1_gs, w.n1, p.norm_attn_frac),
            None => (self.tafeln.schluss_g, self.tafeln.schluss_gs, w.n1, m.final_norm_frac),
        };
        let allein = teile == 1;
        // ⚑ Ein dichtes MLP: seine Ausgabe (allein) oder die Teilsummen beider
        //   Karten (Form 2, wie nach der Aufmerksamkeit), ohne Gemisch und Tor.
        if g.dicht {
            return self.residual_norm(
                s,
                w,
                m,
                (w.r, plan.res_mid, plan.acc_mlp, if allein { w.sh } else { w.ts_q }, plan.res_out, w.h),
                if allein { 0 } else { 2 },
                (w.null, w.null, 0, 0, g.geteilt_abst),
                Some(naechste),
                plan.bezug_aus,
                teile,
            );
        }
        self.residual_norm(
            s,
            w,
            m,
            (w.r, plan.res_mid, plan.acc_mlp, if allein { w.d } else { w.ts_s }, plan.res_out, w.h),
            if allein { 1 } else { 3 },
            (if allein { w.sh } else { w.ts_q }, w.tr, g.k, g.tor_frac, g.geteilt_abst),
            Some(naechste),
            plan.bezug_aus,
            teile,
        )
    }
}

/// **Wo ein Stapelstart laeuft** (2026-12-16, auch fuer den Stromweg): Karte,
/// Strom, Ereignis fuer das Hinauf ohne festgehaltenen Speicher, Listen,
/// zerlegte Eingaben und der festgehaltene Spiegel der Listen.
pub(crate) struct Stapelort<'a> {
    pub(crate) karte: Wegkarte,
    pub(crate) strom: usize,
    pub(crate) e_hoch: Option<usize>,
    pub(crate) listen: &'a Wegpuffer,
    pub(crate) x_zerlegt: &'a Wegpuffer,
    pub(crate) wirt: &'a std::sync::Mutex<Option<integer_llm_kernels::ressourcen::beschleunigt::Wirtspuffer>>,
}

/// Legt `roh` ab `bump` in die Listen und laesst den Strom darauf warten.
pub(crate) fn listen_hoch_ort(o: &Stapelort<'_>, bump: usize, roh: &[u8]) -> Result<(), String> {
    let mut wirt = o.wirt.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = wirt.as_mut() {
        // SAFETY: Der Bereich ab `bump` ist seit dem letzten Abgleich
        // unbenutzt, und `w` lebt mit dem Weg (dessen Verwerfen zuerst auf die
        // Karte wartet).
        unsafe {
            w.schreiben(bump, roh)?;
            return o.listen.hoch_im_strom(o.strom, bump, w, bump, roh.len());
        }
    }
    o.listen.hoch(bump, roh)?;
    match o.e_hoch {
        Some(e) => {
            o.karte.ereignis_setzen(e, 0)?;
            o.karte.warte_auf(e, o.strom)
        }
        None => o.karte.warten(),
    }
}

/// Legt eine Stapeltabelle hinter `bump` in `Stapelpuffer::listen`, laesst
/// den Hauptstrom auf das Hochgeladene warten und startet den Kern.
pub(crate) fn stapel_starten_ort(o: &Stapelort<'_>, bump: &mut usize, auftraege: &[Stapelauftrag]) -> Result<(), String> {
    let anzahl = auftraege.len();
    let token: usize = auftraege.iter().map(|(_, l)| l.len()).sum();
    let groesser = auftraege.iter().map(|(_, l)| l.len()).max().unwrap_or(0);
    if anzahl == 0 || groesser == 0 {
        return Ok(());
    }
    let bytes = Kartenweg::stapel_bytes(anzahl, token);
    if *bump + bytes > o.listen.bytes() {
        return Err(format!("die Listen des Stapels passen nicht ({} + {bytes} Byte)", *bump));
    }
    let (o_l, o_x) = (ausgerichtet(anzahl * Wegauftrag::BYTES), ausgerichtet(anzahl * Wegauftrag::BYTES) + ausgerichtet(anzahl * 8));
    let o_a = o_x + ausgerichtet(token * 8);
    let mut roh = vec![0u8; bytes];
    // Der Kachelkern, wo die ganze Tabelle passt (`myl_mm_stapel` in
    // `kerne.cu`: int8 mit durch vier teilbaren, hoechstens 16384 Spalten
    // (2026-12-17, vorher 4096: das Ab der Torbloecke mit 4 mal 2048 Spalten
    // lief im allgemeinen Kern, 4,6 ms je 2048 Token),
    // vier Bit mit ganzen Gruppen), sonst der allgemeine.
    // ⚑ Teilsummen (0x100, zwei Karten) nur auf den Tensor Cores
    //   (2026-12-16; vorher alle im allgemeinen Stapelkern: bei 60 k
    //   Positionen 10,9 s je Karte), sonst im allgemeinen.
    let teilsummen = auftraege.iter().any(|(v, _)| v.art & 0x100 != 0);
    // Ueber 4096 Spalten nur, wo die zerlegten Eingaben aller Token in den
    // Puffer passen (sonst der allgemeine, wie vorher).
    let mm = auftraege.iter().all(|(v, l)| match v.art & 0xff {
        // SiLU nach dem Schreiben (0x2000) kennt nur der allgemeine.
        0 => v.art & 0x2600 == 0 && v.spalten % 4 == 0 && (v.spalten <= 4096 || (v.spalten <= 16384 && v.spalten as usize * 2 * l.len() <= o.x_zerlegt.bytes())),
        2 => v.spalten % integer_llm_kernels::vierbit::GRUPPE as i32 == 0,
        _ => false,
    });
    // Je Fall ein eigener Kachelkern (weniger Register); gemischt der
    // allgemeine.
    // ⚑ Auf den Tensor Cores (`myl_tc_mm*`), wo die ganze Tabelle passt:
    //   int8 mit ganzen Schritten zu 32 Spalten, vier Bit (auch als Paar)
    //   mit ganzen Gruppen.
    let tc = mm && tensorkerne();
    let kern = if tc && auftraege.iter().all(|(v, _)| v.art & 0x6ff == 0 && v.spalten % 32 == 0) {
        Wegkern::TcMm8
    } else if tc && auftraege.iter().all(|(v, _)| v.art & 0xeff == 2) {
        Wegkern::TcMm4
    } else if tc && auftraege.iter().all(|(v, _)| v.art & 0xff == 2 && v.art & 0xc00 != 0 && v.art & 0x100 == 0) {
        Wegkern::TcMm4p
    } else if !mm || teilsummen {
        Wegkern::Stapel
    } else if auftraege.iter().all(|(v, _)| v.art & 0x7ff == 0) {
        Wegkern::StapelMm8
    } else if auftraege.iter().all(|(v, _)| v.art & 0xfff == 2) {
        Wegkern::StapelMm4
    } else if auftraege.iter().all(|(v, _)| v.art & 0xff == 2 && v.art & 0xc00 != 0) {
        Wegkern::StapelMm4p
    } else {
        Wegkern::StapelMm
    };
    // ⚑ int8 in Kacheln (`myl_tc_mm8k`, 2026-12-25), dieselben Zahlen;
    //   `MYL_TC8_KACHEL=0` nimmt den bisherigen Kern.
    let kern = match kern {
        Wegkern::TcMm8 if tc8_kacheln() => Wegkern::TcMm8K,
        Wegkern::TcMm4 if tc4_kacheln() => Wegkern::TcMm4K,
        Wegkern::TcMm4p if tc4_kacheln() => Wegkern::TcMm4pK,
        k => k,
    };
    let tc = matches!(kern, Wegkern::TcMm8 | Wegkern::TcMm8K | Wegkern::TcMm4 | Wegkern::TcMm4K | Wegkern::TcMm4p | Wegkern::TcMm4pK);
    // Auf den Tensor Cores zeigen die Eingaben auf ihre zerlegten Woerter
    // (`myl_tc_x`): je Spaltenzahl jede Eingabe einmal zerlegt.
    let mut extra = 0usize;
    let zerlegt: Vec<Stapelauftrag>;
    let auftraege: &[Stapelauftrag] = if tc {
        let mut gruppen: Vec<(i32, Vec<u64>, std::collections::HashMap<u64, usize>)> = Vec::new();
        for (v, liste) in auftraege {
            let gi = match gruppen.iter().position(|(s, _, _)| *s == v.spalten) {
                Some(i) => i,
                None => {
                    gruppen.push((v.spalten, Vec::new(), std::collections::HashMap::new()));
                    gruppen.len() - 1
                }
            };
            let (_, xs, nr) = &mut gruppen[gi];
            for (x, _) in liste {
                nr.entry(*x).or_insert_with(|| {
                    xs.push(*x);
                    xs.len() - 1
                });
            }
        }
        let mut basis = Vec::with_capacity(gruppen.len());
        let mut versatz = 0usize;
        for (spalten, xs, _) in &gruppen {
            let je = *spalten as usize * 2;
            if versatz + xs.len() * je > o.x_zerlegt.bytes() {
                return Err(format!("die zerlegten Eingaben passen nicht ({} Byte)", versatz + xs.len() * je));
            }
            let roh_liste: Vec<u8> = xs.iter().flat_map(|x| x.to_le_bytes()).collect();
            let ort = *bump + bytes + extra;
            if ort + roh_liste.len() > o.listen.bytes() {
                return Err("die Liste der Eingaben passt nicht".into());
            }
            listen_hoch_ort(o, ort, &roh_liste)?;
            extra += ausgerichtet(roh_liste.len());
            // SAFETY: Die Liste liegt eben hochgeladen; jede Eingabe ist
            // eine Zeile von `spalten` int16 eines Arbeitsbereichs, das
            // Ziel fasst alle (eben geprueft).
            unsafe {
                o.karte.starten_in(
                    o.strom,
                    Wegkern::TcX,
                    &[o.listen.adresse(ort), o.x_zerlegt.adresse(versatz)],
                    &[*spalten, i32::from(matches!(kern, Wegkern::TcMm4 | Wegkern::TcMm4K | Wegkern::TcMm4p | Wegkern::TcMm4pK))],
                    ((*spalten as usize / 4).div_ceil(256) as u32, xs.len() as u32),
                    (256, 1),
                )?;
            }
            basis.push(versatz);
            versatz += xs.len() * je;
        }
        zerlegt = auftraege
            .iter()
            .map(|(v, liste)| {
                let gi = gruppen.iter().position(|(s, _, _)| *s == v.spalten).unwrap_or(0);
                let je = v.spalten as u64 * 2;
                let neu = liste.iter().map(|(x, z)| (o.x_zerlegt.adresse(basis[gi]) + gruppen[gi].2[x] as u64 * je, *z)).collect();
                (*v, neu)
            })
            .collect();
        &zerlegt
    } else {
        auftraege
    };
    let je = if kern == Wegkern::TcMm8K {
        Wegkarte::TCK_TOKEN
    } else if kern == Wegkern::TcMm4pK {
        Wegkarte::TC4PK_TOKEN
    } else if tc {
        Wegkarte::TC_TOKEN
    } else if mm {
        Wegkarte::MM_TOKEN
    } else {
        JE_GRUPPE
    };
    let (mut block0, mut anfang) = (0usize, 0usize);
    for (nr, (a, liste)) in auftraege.iter().enumerate() {
        let mut v = *a;
        v.block0 = i32::try_from(block0).map_err(|_| "zu viele Fadengruppen".to_string())?;
        block0 += if let Some(token) = Wegkarte::tc_dicht(kern) {
            Wegkarte::tc_bloecke(v.zeilen as usize, v.art) * liste.len().div_ceil(token)
        } else if tc {
            Wegkarte::tc_bloecke(v.zeilen as usize, v.art)
        } else if mm {
            Wegkarte::mm_bloecke(v.zeilen as usize, v.art)
        } else {
            Wegkarte::bloecke(v.zeilen as usize, v.art, v.spalten as usize)
        };
        v.schreiben(&mut roh[nr * Wegauftrag::BYTES..(nr + 1) * Wegauftrag::BYTES]);
        let a32 = i32::try_from(anfang).map_err(|_| "zu viele Token".to_string())?;
        let n32 = i32::try_from(liste.len()).map_err(|_| "zu viele Token".to_string())?;
        roh[o_l + 8 * nr..o_l + 8 * nr + 4].copy_from_slice(&a32.to_le_bytes());
        roh[o_l + 8 * nr + 4..o_l + 8 * nr + 8].copy_from_slice(&n32.to_le_bytes());
        for (x, z) in liste {
            roh[o_x + 8 * anfang..o_x + 8 * anfang + 8].copy_from_slice(&x.to_le_bytes());
            roh[o_a + 8 * anfang..o_a + 8 * anfang + 8].copy_from_slice(&z.to_le_bytes());
            anfang += 1;
        }
    }
    listen_hoch_ort(o, *bump, &roh)?;
    let a = |v: usize| o.listen.adresse(*bump + v);
    // SAFETY: Tabelle und Listen liegen eben hochgeladen in
    // `Stapelpuffer::listen` (der Hauptstrom wartet darauf); jede Eingabe
    // und jedes Ziel zeigt in den Arbeitsbereich eines Tokens, so wie die
    // Tabelle des Dekodierens in den seinen, und die Gewichte sind die
    // Dauermatrizen dieses Wegs.
    let gruppen_y = if Wegkarte::tc_dicht(kern).is_some() { 1 } else { groesser.div_ceil(je) };
    unsafe { o.karte.stapel_in(o.strom, kern, (a(0), a(o_l), a(o_x), a(o_a)), anzahl, block0, JE_GRUPPE, gruppen_y)? };
    *bump += bytes + extra;
    Ok(())
}

