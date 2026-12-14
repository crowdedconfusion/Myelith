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

use integer_llm_kernels::ressourcen::karten::{Dauermatrix, Gewichte, Wegauftrag, Wegkarte, Wegkern, Wegpuffer};

use crate::kv_cache::KVCache;
use crate::model::{Feedforward, IntegerModel, Mischer, QTensor};

const AUSRICHTUNG: usize = 256;
const FAEDEN: u32 = 256;

/// **Ein Kartenweg besitzt die Matrizen**: Solange das gilt, legt
/// `QTensor::auf_karte` keine eigenen an.
pub static KARTENWEG_AKTIV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ausgerichtet(n: usize) -> usize {
    n.div_ceil(AUSRICHTUNG) * AUSRICHTUNG
}

fn gruppen(n: usize) -> (u32, u32) {
    (n.div_ceil(FAEDEN as usize) as u32, 1)
}

/// **Eine Ablage**: Abschnitte hintereinander, je ausgerichtet; Adressen sind
/// `basis + Versatz`. Gebaut wird zweimal, erst mit Basis null fuer die
/// Groesse, dann mit der Adresse des Puffers.
struct Ablage {
    roh: Vec<u8>,
    basis: u64,
}

impl Ablage {
    fn neu(basis: u64) -> Self {
        Ablage { roh: Vec::new(), basis }
    }
    fn platz(&mut self, n: usize) -> u64 {
        let anfang = self.roh.len();
        self.roh.resize(anfang + ausgerichtet(n.max(1)), 0);
        self.basis + anfang as u64
    }
    fn bytes(&mut self, b: &[u8]) -> u64 {
        let a = self.platz(b.len());
        let v = (a - self.basis) as usize;
        self.roh[v..v + b.len()].copy_from_slice(b);
        a
    }
    fn i16s(&mut self, v: &[i16]) -> u64 {
        self.bytes(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
    }
    fn i32s(&mut self, v: &[i32]) -> u64 {
        self.bytes(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
    }
    fn i8s(&mut self, v: &[i8]) -> u64 {
        self.bytes(&v.iter().map(|&x| x as u8).collect::<Vec<u8>>())
    }
    fn auftraege(&mut self, v: &[Wegauftrag]) -> u64 {
        let mut b = vec![0u8; v.len() * Wegauftrag::BYTES];
        for (a, ziel) in v.iter().zip(b.as_chunks_mut::<{ Wegauftrag::BYTES }>().0) {
            a.schreiben(ziel);
        }
        self.bytes(&b)
    }
}

/// Ein zugeschnittenes Stueck einer Matrix im Arbeitsspeicher.
enum Stueck {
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
fn zeilen_von(t: &QTensor, bereiche: &[(usize, usize)]) -> Option<Stueck> {
    use integer_llm_kernels::linear::Gewichtsmatrix;
    if t.drehung.is_some() {
        return None;
    }
    let spalten = t.cols();
    Some(match t.matrix() {
        Gewichtsmatrix::Int8(w) => Stueck::Int8(bereiche.iter().flat_map(|&(a, n)| w[a * spalten..(a + n) * spalten].to_vec()).collect()),
        Gewichtsmatrix::Vierbit(v) => {
            let (cz, gz) = (spalten / 2, v.gitter().len() / v.zeilen());
            Stueck::Vierbit(
                bereiche.iter().flat_map(|&(a, n)| v.codes()[a * cz..(a + n) * cz].to_vec()).collect(),
                bereiche.iter().flat_map(|&(a, n)| v.gitter()[a * gz..(a + n) * gz].to_vec()).collect(),
            )
        }
        Gewichtsmatrix::Ternaer(m) => {
            let (mz, bz) = (spalten / 4, m.betraege().len() / m.zeilen());
            Stueck::Ternaer(
                bereiche.iter().flat_map(|&(a, n)| m.muster()[a * mz..(a + n) * mz].to_vec()).collect(),
                bereiche.iter().flat_map(|&(a, n)| m.betraege()[a * bz..(a + n) * bz].to_vec()).collect(),
            )
        }
    })
}

/// **Die Spalten `[s0, s0 + n)` aller Zeilen** (nur int8).
fn spalten_von(t: &QTensor, s0: usize, n: usize) -> Option<Stueck> {
    use integer_llm_kernels::linear::Gewichtsmatrix;
    if t.drehung.is_some() {
        return None;
    }
    let spalten = t.cols();
    match t.matrix() {
        Gewichtsmatrix::Int8(w) => Some(Stueck::Int8(w.chunks_exact(spalten).flat_map(|z| z[s0..s0 + n].to_vec()).collect())),
        _ => None,
    }
}

/// Die Abstaende von Zeilen je `w_shift + act - aus`, in int8.
fn abstaende(shifts: &[u8], act: u8, aus: &dyn Fn(usize) -> u8) -> Option<Vec<i8>> {
    shifts
        .iter()
        .enumerate()
        .map(|(z, &w)| i8::try_from(i16::from(w) + i16::from(act) - i16::from(aus(z))).ok())
        .collect()
}

/// Legt eine Tabelle an: x und aus je Eintrag, block0 fortlaufend.
fn tabelle(eintraege: Vec<(Wegauftrag, u64, u64)>, a: &mut Ablage) -> (u64, usize, usize) {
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
    let n = liste.len();
    (a.auftraege(&liste), n, block0)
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

struct Zustandsplan {
    proj: (u64, usize, usize),
    /// Die z-Projektion, im Nebenstrom.
    zproj: (u64, usize, usize),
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
    aus: (u64, usize, usize),
    vor_zahlen: u64,
    /// Die Koepfe dieser Karte: Schluessel- und Wertkoepfe.
    sk: usize,
    wk: usize,
}

struct Achtsamkeitsplan {
    platz: usize,
    qkv: (u64, usize, usize),
    qg: u64,
    qgs: u64,
    kg: u64,
    kgs: u64,
    o: (u64, usize, usize),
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
    rt: (u64, usize, usize),
    vorlagen: u64,
    r1: (u64, usize, usize),
    r2: (u64, usize, usize),
    /// Der geteilte Experte (Nebenstrom): gate/up, down und seine SiLU.
    r1_g: (u64, usize, usize),
    r2_g: (u64, usize, usize),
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
}

/// Was ein Token abholt: je Karte ihr Ausgabebereich, dazu die Logits,
/// falls der Kopf im Strom rechnete.
type Abgeholt = (Vec<Vec<i16>>, Option<Vec<i32>>);

/// Der Kopf auf den Karten und der Zusatz seiner Umskalierung.
pub type Wegkopf<'a> = (&'a integer_llm_kernels::ressourcen::karten::Kopfkarte, i32);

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
}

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
            || !m.achtsamkeit_mit_tor
            || !m.layers.iter().all(|l| matches!(l.ffn, Feedforward::Moe(_)))
        {
            return None;
        }
        let alle = Wegkarte::alle();
        let mut zahl = if std::env::var("MYL_KARTENWEG_KARTEN").is_ok_and(|v| v.trim() == "1") { 1 } else { alle.len().min(2) };
        if zahl == 2 && (alle[0].fremdzugriff(&alle[1]).is_err() || alle[1].fremdzugriff(&alle[0]).is_err()) {
            eprintln!("⚠️ Kartenweg: die Karten sehen einander nicht, eine Karte");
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
                eprintln!("⚠️ Kartenweg aus: {grund}");
                None
            }
        }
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
            .filter_map(|l| match &l.ffn {
                Feedforward::Moe(moe) => Some((
                    moe.top_k,
                    moe.experts.first().map_or(0, |e| e.gate_proj.shifts.len()),
                    moe.geteilter_experte.as_ref().map_or(0, |g| g.mlp.gate_proj.shifts.len()),
                )),
                Feedforward::Dense(_) => None,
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
            teile.push(Teil {
                karte,
                _matrizen: Vec::new(),
                _statisch: vec![tafel_puffer],
                arbeit_puffer,
                arbeit,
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
        Ok(Kartenweg { teile, zustandsteile, aus_bytes, kv_versatz, exp_versatz, achtsame, kv_je_teil, kopf_dim: d, hs })
    }

    /// Eine Matrix (oder ein Stueck) auf die Karte, als Vorlage eines
    /// Auftrags mit ihren Abstaenden in der Ablage. Beim ersten Durchgang
    /// (`echt` falsch) nur die Ablage, ohne Karte.
    #[allow(clippy::too_many_arguments)]
    fn auftrag(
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
                .map_err(|e| eprintln!("⚠️ Kartenweg: {e}"))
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
    fn art(t: &QTensor) -> i32 {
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
                let qkv = tabelle(
                    vec![
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &at.q_proj, &[(c * koepfe_c * 2 * d, koepfe_c * 2 * d)], act, &|_| ask.q_frac)?, w.n1, w.qr),
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &at.k_proj, &[(c * kv_c * d, kv_c * d)], act, &|_| ask.k_frac)?, w.n1, w.kr),
                        (Self::zeilenauftrag(a, lage, matrizen, echt, &at.v_proj, &[(c * kv_c * d, kv_c * d)], act, &|_| ask.v_frac)?, w.n1, w.vr),
                    ],
                    a,
                );
                let o_ab = abstaende(&at.o_proj.shifts, ask.attn_out_frac, &|z| acc_m[z])?;
                let (ziel, ziel2) = teilziel(w.ts_o, peer.ts_o);
                let v = Self::teilauftrag(a, lage, matrizen, echt, &at.o_proj, c * koepfe_c * d, koepfe_c * d, ziel2, &|z| acc_m[z], ask.attn_out_frac)?;
                let o = tabelle(vec![(v, w.ag, if p == 1 { w.mo } else { ziel })], a);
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
        self.spiegel_bereit(m, cache, pos + 1).ok()?;
        // Die Zustaende auf den Karten, je Karte ihre Koepfe.
        let mut wege: Vec<Vec<(u64, u64)>> = Vec::new();
        if let Some(ms) = m.zustandsmasse.as_ref() {
            let rekurrent: Vec<bool> = m.layers.iter().map(|l| l.ist_rekurrent()).collect();
            let speicher = cache.zustand_bereit(&rekurrent, ms.wert_koepfe, ms.schluessel_dim, ms.wert_dim, ms.kanaele);
            for (ebene, je) in &self.zustandsteile {
                let teile: Vec<_> = je.iter().zip(&self.teile).map(|((k0, n, b), t)| (t.karte, *k0, *n, b.clone())).collect();
                wege.push(speicher.wegzustand_teile(*ebene, &teile)?);
            }
        }
        let (aus, logits) = self.einreihen(m, hidden, pos, cache, &wege, kopf).unwrap_or_else(|e| panic!("Kartenweg, Position {pos}: {e}"));
        // Den Spiegel und die Statistik nachziehen.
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
        Some((aus[0][..self.hs].to_vec(), logits))
    }

    /// Bringt den Spiegel des Caches auf die Positionen der CPU (`noetig` ist
    /// die Zahl der Positionen nach diesem Token).
    fn spiegel_bereit(&self, m: &IntegerModel, cache: &mut KVCache, noetig: usize) -> Result<(), String> {
        let d = self.kopf_dim;
        let passt = cache.spiegel.as_ref().is_some_and(|s| {
            s.kap >= noetig && s.teile.len() == self.teile.len() && s.teile.iter().zip(&self.teile).all(|(a, b)| a.karte.gleich(&b.karte))
        });
        if !passt {
            let kap = noetig.next_power_of_two().max(1024);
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
        let n_cpu = noetig - 1;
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
        let mut wege_iter = wege.iter();
        for (nr, l) in m.layers.iter().enumerate() {
            let zustand = if l.ist_rekurrent() { Some(wege_iter.next().ok_or("Zustand fehlt")?) } else { None };
            for (c, t) in self.teile.iter().enumerate() {
                t.mischer(m, nr, pos, zustand.map(|z| z[c]), &spiegel.teile[c], spiegel.kap, self)?;
            }
            self.abgleich()?;
            for (c, t) in self.teile.iter().enumerate() {
                t.gemisch(m, nr, c, self)?;
            }
            self.abgleich()?;
            for t in &self.teile {
                t.abschluss(m, nr, self.teile.len())?;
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

impl Teil {
    /// Reiht einen Kern ein.
    fn k(&self, kern: Wegkern, adressen: &[u64], zahlen: &[i32], gitter: (u32, u32), gruppe: (u32, u32)) -> Result<(), String> {
        // SAFETY: Jede Adresse stammt aus einem Puffer dieses Wegs, eines
        // Zustands oder eines Spiegels auf dieser Karte oder (nur die
        // Teilsummen) der anderen, die alle leben, bis der Token abgeglichen
        // ist; die Groessen sind beim Bauen aus denselben Massen berechnet,
        // mit denen hier gestartet wird. Der Fremdzugriff ist erlaubt
        // (`Kartenweg::bauen`).
        unsafe { self.karte.starten_in(self.haupt, kern, adressen, zahlen, gitter, gruppe) }
    }

    fn sammel(&self, t: (u64, usize, usize)) -> Result<(), String> {
        // SAFETY: wie in `k`; die Tabelle und ihre Adressen sind beim Bauen
        // gelegt (der Router schreibt nur Vorlagen derselben Ebene hinein).
        unsafe { self.karte.sammel_in(self.haupt, t.0, t.1, t.2) }
    }

    /// Wie `k`, im Nebenstrom.
    fn k_neben(&self, kern: Wegkern, adressen: &[u64], zahlen: &[i32], gitter: (u32, u32), gruppe: (u32, u32)) -> Result<(), String> {
        // SAFETY: wie in `k`.
        unsafe { self.karte.starten_in(self.neben, kern, adressen, zahlen, gitter, gruppe) }
    }

    fn sammel_neben(&self, t: (u64, usize, usize)) -> Result<(), String> {
        // SAFETY: wie in `sammel`.
        unsafe { self.karte.sammel_in(self.neben, t.0, t.1, t.2) }
    }

    /// Der Nebenstrom wartet auf `e` aus dem Hauptstrom (oder umgekehrt).
    fn haupt_an_neben(&self, e: usize) -> Result<(), String> {
        self.karte.ereignis_setzen(e, self.haupt)?;
        self.karte.warte_auf(e, self.neben)
    }

    fn neben_an_haupt(&self, e: usize) -> Result<(), String> {
        self.karte.ereignis_setzen(e, self.neben)?;
        self.karte.warte_auf(e, self.haupt)
    }

    #[allow(clippy::too_many_arguments)]
    fn rmsnorm(
        &self,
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
        m: &IntegerModel,
        (a, fa, facc, b, fo, r_aus): (u64, u64, u64, u64, u64, u64),
        misch: i32,
        (geteilt, tor, k, tor_frac, teil_abst): (u64, u64, usize, u8, u64),
        norm: Option<(u64, u64, u64, u8)>,
        bezug: i32,
        teile: usize,
    ) -> Result<(), String> {
        let cfg = &m.config;
        let w = &self.arbeit;
        let (gamma, gs, n_aus, aus_frac) = norm.unwrap_or((w.null, w.null, w.null, 0));
        self.k(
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
        m: &IntegerModel,
        nr: usize,
        pos: usize,
        zustand: Option<(u64, u64)>,
        kv: &KvTeil,
        kap: usize,
        weg: &Kartenweg,
    ) -> Result<(), String> {
        let w = &self.arbeit;
        let plan = &self.ebenen[nr];
        let hs = m.hidden_size;
        let cfg = &m.config;
        let sig = (m.sigmoid_lut.len() as i32, i32::from(m.sigmoid_versatz), i32::from(m.sigmoid_ein_frac), i32::from(m.sigmoid_aus_frac));
        // Norm vor dem Mischer; ab der zweiten Ebene rechnet sie der Abschluss
        // der vorigen mit.
        if nr == 0 {
            self.rmsnorm(m, (w.h, plan.n1_xs, plan.n1_gamma, plan.n1_gs, w.n1), 1, hs, (hs, hs, 1, hs), m.inv_n_q20, 0, plan.norm_attn_frac)?;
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
                self.karte.ereignis_setzen(self.e_n1, self.haupt)?;
                self.karte.warte_auf(self.e_n1, self.neben)?;
                self.sammel_neben(z.zproj)?;
                self.karte.ereignis_setzen(self.e_z, self.neben)?;
                self.sammel(z.proj)?;
                self.k(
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
                self.karte.warte_auf(self.e_z, self.haupt)?;
                self.k(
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
                self.sammel(z.aus)?;
            }
            Mischplan::Achtsamkeit(at) => {
                let d = m.head_dim;
                let (koepfe, kvn) = (at.koepfe, at.kv);
                self.sammel(at.qkv)?;
                let inv = integer_llm_kernels::rmsnorm::inv_n_q20(d);
                let kv_aus = w.h + (weg.kv_versatz + at.platz * ausgerichtet(2 * weg.kv_je_teil * d * 2)) as u64;
                self.k(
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
                        (2 * d) as i32,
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
                        Wegkern::Umskalieren,
                        &[w.ao, w.null, w.au],
                        &[(koepfe * d) as i32, 0, i32::from(at.v_frac), i32::from(at.attn_out_frac), 0],
                        gruppen(koepfe * d),
                        (FAEDEN, 1),
                    )?;
                    au = w.au;
                }
                self.k(
                    Wegkern::Tor,
                    &[au, w.qr + (d * 2) as u64, self.tafeln.sigmoid, w.ag],
                    &[(koepfe * d) as i32, d as i32, (2 * d) as i32, sig.0, i32::from(at.q_frac), sig.1, sig.2, sig.3],
                    gruppen(koepfe * d),
                    (FAEDEN, 1),
                )?;
                self.sammel(at.o)?;
            }
        }
        Ok(())
    }

    /// Erste Residualaddition, Norm, das Gemisch bis zu den Teilsummen.
    fn gemisch(&self, m: &IntegerModel, nr: usize, c: usize, weg: &Kartenweg) -> Result<(), String> {
        let w = &self.arbeit;
        let plan = &self.ebenen[nr];
        let cfg = &m.config;
        let teile = weg.teile.len();
        let allein = teile == 1;
        self.residual_norm(
            m,
            (w.h, plan.res_in, plan.acc_m, if allein { w.mo } else { w.ts_o }, plan.res_mid, w.r),
            if allein { 0 } else { 2 },
            (w.null, w.null, 0, 0, plan.o_abst),
            Some((plan.n2_gamma, plan.n2_gs, w.n2, plan.norm_mlp_frac)),
            plan.bezug_mitte,
            teile,
        )?;
        let g = &plan.moe;
        // ⚑ Der geteilte Experte im Nebenstrom (haengt nicht von der Wahl ab).
        self.haupt_an_neben(self.e_n2)?;
        self.sammel_neben(g.r1_g)?;
        self.k_neben(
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
        self.sammel_neben(g.r2_g)?;
        self.sammel(g.rt)?;
        let experten_aus = w.h + (weg.exp_versatz + g.platz * ausgerichtet(4 * g.k.max(1))) as u64;
        self.k(
            Wegkern::Router,
            &[w.rl, self.tafeln.exp, experten_aus, w.gew, g.vorlagen, g.r1.0, g.r2.0],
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
        self.sammel(g.r1)?;
        // Mit einem Paar rechnet r1 die SiLU schon mit (`silu_n` null).
        if g.silu_n > 0 {
            self.k(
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
        self.sammel(g.r2)?;
        // Der Anteil dieser Karte am Gemisch, hier und bei der anderen
        // (allein mischt der Abschluss selbst).
        if !allein {
            let hs = m.hidden_size;
            let peer = &weg.teile[(c + 1) % teile].arbeit;
            self.k(
                Wegkern::MischenTeil,
                &[w.d, w.gew, w.ts_s + (c * hs * 8) as u64, peer.ts_s + (c * hs * 8) as u64],
                &[hs as i32, g.k as i32, c as i32, teile as i32],
                gruppen(hs),
                (FAEDEN, 1),
            )?;
        }
        // Der Hauptstrom wartet auf den geteilten Experten.
        self.neben_an_haupt(self.e_g)?;
        Ok(())
    }

    /// Zweite Residualaddition aus den Teilsummen und die Norm vor dem Mischer
    /// der naechsten Ebene.
    fn abschluss(&self, m: &IntegerModel, nr: usize, teile: usize) -> Result<(), String> {
        let w = &self.arbeit;
        let plan = &self.ebenen[nr];
        let g = &plan.moe;
        // Nach der letzten Ebene die Schlussnorm (fuer den Kopf im Strom).
        let naechste = match self.ebenen.get(nr + 1) {
            Some(p) => (p.n1_gamma, p.n1_gs, w.n1, p.norm_attn_frac),
            None => (self.tafeln.schluss_g, self.tafeln.schluss_gs, w.n1, m.final_norm_frac),
        };
        let allein = teile == 1;
        self.residual_norm(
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
