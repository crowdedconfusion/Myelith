//! **Der Stromweg: ein Token der Bauart mit vier Stroemen auf den Karten**
//! (12.104 R7, 2026-12-15).
//!
//! Der Kartenweg (`kartenweg.rs`) kennt nur einen Residualstrom und teilt
//! jede Ebene nach Koepfen auf die Karten, mit allen Experten auf jeder
//! Karte. Bei einem grossen Gemisch mit vier Stroemen passt das nicht: Die
//! Experten in vier Bit sind groesser als die Karten zusammen.
//!
//! ⚑ **Ebenen statt Koepfe.** Jede Ebene liegt ganz auf einer Karte (vorne die
//! eine, hinten die andere Haelfte); der Zustand des Tokens (`S * H` Werte)
//! wechselt einmal je Token die Karte. Jede Karte haelt alles ausser den
//! Experten ihrer Ebenen und so viele Experten, wie Platz ist, die haeufigen
//! zuerst (nach dem Expertenprofil, [`IntegerModel::gebrauch`]).
//!
//! ⚑ **Experten hybrid, ein Abgleich je Ebene.** Der Router waehlt auf der
//! Karte; je Ebene kommen die Wahl und der Eingang des Gemischs herunter. Die
//! Karte rechnet sofort ihre Experten (ein Experte ohne Platz hat eine leere
//! Vorlage, der Sammelkern rechnet dort nichts), die CPU die uebrigen mit
//! derselben Funktion wie ohne Karte; deren Ausgaben gehen an ihre Plaetze
//! hinauf, und `myl_mischen` mischt alle.
//!
//! ⚑ **Dieselben Zahlen.** Jeder Kern bildet eine Funktion der CPU nach und
//! ist an ihr gemessen (`kartenweg_proben.rs`); die Reihenfolge der Schritte
//! ist die von `vierstrom_ebene`. Was der Weg nicht kennt, laesst den Token
//! auf der CPU: die N-Gramm-Einbettung rechnet die CPU mitten im Token (ihr
//! Zustand gehoert dem Speicher der CPU). Abschalten mit `MYL_STROMWEG=0`.
//!
//! ⚑ **Die Blockauswahl rechnet auf der Karte** (2026-12-15): Bis dahin
//! rechnete ab ihrer Grenze (`bloecke * verdichtung`, etwa 2048) jeder Token den
//! alten Weg auf der CPU, zwei bis drei Token je Sekunde, und die Ansage des
//! Agenten liegt schon darueber. Jetzt bilden `myl_index_*` die Abfrage des
//! Index und den Schluessel eines eben vollen Blocks, werten alle vollen
//! Bloecke, waehlen die besten (bei Gleichstand der fruehere) und legen die
//! gewaehlten Positionen zusammen; `myl_aufmerksamkeit_wahl` liest dann nur
//! sie. Die Position lesen diese Kerne aus dem Speicher der Karte (`w.pos`),
//! also bleiben sie in den aufgenommenen Ablaeufen. Unter der Grenze kehren
//! sie sofort zurueck.
//!
//! ⛔️ **Wer gilt:** Zustand und Faltungsfenster der rekurrenten Ebenen liegen
//! auf den Karten und gelten dort (`Zustandsspeicher::wegzustand_teile`). Der
//! KV-Speicher und der Index der Blockauswahl bleiben auf der CPU die
//! Wahrheit; nach jedem Token kommen die neuen Schluessel und Werte herunter.

use integer_llm_kernels::ressourcen::karten::{Dauermatrix, Wegauftrag, Wegkarte, Wegkern, Wegpuffer};

use crate::kartenweg::{abstaende, ausgerichtet, gruppen, tabelle, zeilen_von, Ablage, Kartenweg, Stueck, Tafel, FAEDEN};
use crate::kv_cache::KVCache;
use crate::model::vierstrom::{Torblock, Vierstrom, Vierstromebene};
use crate::model::{Feedforward, IntegerModel, Mischer, QTensor, TransformerLayer};

/// **Der Stromweg besitzt Matrizen**: Solange er lebt, legt `QTensor::auf_karte`
/// keine neuen an (vorhandene bleiben, etwa die der N-Gramm-Einbettung).
pub static STROMWEG_AKTIV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// ⚑ **Platz je Karte, der nicht dem Weg gehoert**, wird je Karte gerechnet
// (`Stromweg::spiegel_bytes`, Kopf, `RESERVE_TREIBER`). 📌 Bis zum
// 2026-12-16 eine feste Reserve von 1 GiB; sie reichte fuer den Kopf und
// einen Spiegel bis 16 384 Positionen.

/// **Was je Karte neben Kopf und Spiegel frei bleibt**: Puffer des Treibers,
/// Ablaeufe, Arbeitspuffer.
const RESERVE_TREIBER: u64 = 384 << 20;

/// Wie viele Positionen der Spiegel ohne Vorgabe des Clients vorsieht.
const KONTEXT_VORGABE: usize = 32 * 1024;

/// **Der Tausch im Betrieb**: hoechstens so viele Tausche je Token (ueber alle
/// Ebenen), Zaehler mit Abklingen `c - c >> 4` und Stufe `2^8`, Hysterese 20 %.
/// Nachgespielt an 300 Token (Rust, Erklaerung mit Code): Fehlquote 14,4 % ohne,
/// 8,2 % mit zwei, 6,2 % mit vier, 4,5 % mit acht, 3,3 % mit sechzehn Tauschen
/// je Token. Gemessen ueber 256 Token: 16 und 32 gleich schnell.
const TAUSCH_JE_TOKEN: usize = 16;
/// Mit einer Karte (der Tausch haelt den Token auf).
const TAUSCH_ALLEIN: usize = 4;
const TAUSCH_ABKLINGEN: u32 = 4;
const TAUSCH_STUFE: u32 = 8;
const TAUSCH_HYSTERESE: u64 = 200;

/// Faeden je Fadengruppe der Norm je Strom: Es gibt nur vier Fadengruppen
/// (eine je Strom); mit 256 waren es 11 us je Norm (Nsight), mit 1024 greift
/// der schnelle Weg `rmsnorm_schnell` (bis acht Werte je Faden).
///
/// 📌 Mit 1024 wichen lange Folgen zuerst ab; schuld war nicht die Norm
/// (Probe `rmsnorm_breit_proben` gruen), sondern das Rennen beim Hinauf (siehe
/// `Steil::legen`), das eine schnellere Ebene sichtbar machte.
const NORM_FAEDEN: u32 = 1024;

/// Arbeit je Faden (Multiplikationen) fuer die Experten der CPU.
const ARBEIT_JE_FADEN: usize = 250_000;

/// Die Zwischenwerte einer Karte (alle Ebenen nacheinander).
#[derive(Clone, Copy, Default)]
struct Sarbeit {
    /// Zustand des Tokens vor der Ebene (`S * H`), nach dem Mischer.
    x: u64,
    x2: u64,
    xn: u64,
    d: u64,
    sv: u64,
    u: u64,
    troh: u64,
    /// Eingang des Mischers (`H`).
    ein: u64,
    /// Abholbereich je Ebene: Eingang des Gemischs (`H`), dann die Wahl und
    /// ihre Gewichte (je `k` int32).
    wahl: u64,
    n2: u64,
    experten: u64,
    gew: u64,
    // Mischer (wie der Kartenweg).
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
    mo: u64,
    // Gemisch.
    rl: u64,
    tr: u64,
    gg: u64,
    gu: u64,
    hh: u64,
    dd: u64,
    gg_s: u64,
    gu_s: u64,
    hh_s: u64,
    sh: u64,
    f: u64,
    eins: u64,
    null: u64,
    /// Die Position dieses Tokens (int32), je Token hochgeladen: Die Kerne der
    /// Blockauswahl lesen sie hier, damit sie im Ablauf bleiben.
    pos: u64,
    /// Die rohe Abfrage des Index (`koepfe * kopf_dim`), normiert und gedreht.
    iq: u64,
    iqn: u64,
}

/// Die Tafeln auf einer Karte.
#[derive(Default)]
struct Stafeln {
    rsqrt: u64,
    sigmoid: u64,
    silu: u64,
    exp: u64,
    cos: u64,
    sin: u64,
    softplus: u64,
    zerfall: u64,
}

/// Ein Torblock auf der Karte.
struct Torplan {
    gamma: u64,
    gs: u64,
    xs: u64,
    /// `ab` und (vor Mischer und Gemisch) die Einspeisung, beide aus `xn`.
    ab_einsp: Tafel,
    auf: Tafel,
    rang: usize,
    norm_frac: u8,
    ab_frac: u8,
    auf_ein_frac: u8,
    auf_frac: u8,
    einsp_frac: u8,
    aus_frac: u8,
}

struct Zplan {
    proj: Tafel,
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
    sk: usize,
    wk: usize,
    bereiche: Vec<(usize, usize)>,
}

struct Aplan {
    /// Die wievielte achtsame Ebene dieser Karte (KV-Spiegel, Abholbereich).
    platz: usize,
    qkv: Tafel,
    qg: u64,
    qgs: u64,
    kg: u64,
    kgs: u64,
    o: Tafel,
    /// Der rohe Schluessel des Index der Blockauswahl (ins Abholbereich) und
    /// die rohe Abfrage (nach `w.iq`), falls es sie gibt.
    index: Option<Tafel>,
    /// Die Blockauswahl auf der Karte.
    auswahl: Option<Iplan>,
    q_frac: u8,
    k_frac: u8,
    q_out: u8,
    k_out: u8,
    v_frac: u8,
    attn_out_frac: u8,
}

/// **Die Blockauswahl einer achtsamen Ebene auf der Karte.**
struct Iplan {
    qg: u64,
    qgs: u64,
    kg: u64,
    kgs: u64,
    koepfe: usize,
    kd: usize,
    /// Token je Block.
    r: usize,
    /// Wie viele Bloecke eine Abfrage sieht.
    k: usize,
    q_frac: u8,
    k_frac: u8,
    q_out: u8,
    k_out: u8,
}

/// Wo der Spiegel einer achtsamen Ebene liegt.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Kvort {
    k: u64,
    v: u64,
    ablage: u64,
    kap: usize,
    ix: Option<Ixort>,
}

/// Wo der Spiegel der Blockauswahl einer achtsamen Ebene liegt.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Ixort {
    ring: u64,
    bloecke: u64,
    wertung: u64,
    wahl: u64,
    kc: u64,
    vc: u64,
    kap2: usize,
}

enum Mplan {
    Zustand(Zplan),
    Achtsamkeit(Aplan),
}

struct Gplan {
    rt: Tafel,
    vorlagen: u64,
    r1: Tafel,
    r2: Tafel,
    r1_g: Tafel,
    r2_g: Tafel,
    silu_sk_g: u64,
    zs: usize,
    silu_sk: u64,
    experten: usize,
    k: usize,
    silu_n: usize,
    zw: usize,
    router_frac: u8,
    tor_frac: u8,
    normieren: bool,
    /// Je Experte seine drei Vorlagen (mit Abstaenden und Merkbits), ohne
    /// Gewichte und ohne Zeilen.
    muster_je: Vec<[Wegauftrag; 3]>,
    /// Wo die Tabelle der Vorlagen liegt: Puffer (in `Steil::_statisch`) und
    /// Versatz darin. Beim Bauen gesetzt.
    vorlagen_puffer: usize,
    vorlagen_versatz: usize,
    /// Welche Experten liegen, ihre Plaetze und die Zaehler (Tausch im
    /// Betrieb).
    tausch: std::sync::Mutex<Tauschstand>,
}

/// **Der Stand des Tauschs einer Ebene.**
struct Tauschstand {
    da: Vec<bool>,
    /// Je Experte sein Platz, falls er liegt.
    platz: Vec<Option<usize>>,
    /// Die Plaetze: drei Matrizen (gate, up, down).
    plaetze: Vec<[Dauermatrix; 3]>,
    zaehler: crate::verteilung::Abklingzaehler,
}

struct Splan {
    /// Index der Ebene im Modell.
    ebene: usize,
    ngramm: bool,
    vor_m: Torplan,
    misch: Mplan,
    x_fracs: u64,
    mischer_aus: u64,
    mitte_fracs: u64,
    vor_g: Torplan,
    gemisch_aus: u64,
    ziel: u64,
    moe: Gplan,
}

/// **Eine Karte des Stromwegs**: ihre Ebenen, Matrizen, Puffer und Plaene.
struct Steil {
    karte: Wegkarte,
    _matrizen: Vec<Dauermatrix>,
    _statisch: Vec<Wegpuffer>,
    arbeit_puffer: Wegpuffer,
    w: Sarbeit,
    tafeln: Stafeln,
    ebenen: Vec<Splan>,
    /// Der Schlusstorblock, auf der letzten Karte.
    schluss: Option<Torplan>,
    strom: usize,
    /// Abholbereich je achtsamer Ebene: k und v der KV-Koepfe, dann der rohe
    /// Indexschluessel.
    aus_puffer: Wegpuffer,
    achtsame: usize,
    /// Das Ereignis nach dem Router (gesetzt nach Abschnitt A), auf das der
    /// Wirt wartet; `None` ohne Ereignisse (dann die ganze Karte).
    e_wahl: Option<usize>,
    /// Waehrend einer Aufnahme: die Teile von Abschnitt A bisher.
    aufnahme: std::sync::Mutex<Option<Vec<Gteil>>>,
    /// Im gebuendelten Vorlauf: die Schritte sammeln statt starten.
    sammler: std::sync::Mutex<Option<Vec<Srec>>>,
    /// Die aufgenommenen Abschnitte je Ebene, mit den Adressen, fuer die sie
    /// gelten.
    graph: std::sync::Mutex<Option<(Vec<u64>, Vec<Ebenengraph>)>>,
}

/// **Der Spiegel des KV-Speichers fuer den Stromweg**: je Karte und achtsamer
/// Ebene dieser Karte k und v (`[kopf][kap][d]`), dazu die Ablage der
/// Aufmerksamkeit. Er gehoert zu einem `KVCache` und gilt fuer dessen erste
/// `gespiegelt` Positionen.
pub struct Stromspiegel {
    teile: Vec<(Wegkarte, Vec<Wegpuffer>, Vec<Wegpuffer>, Wegpuffer)>,
    /// Je Karte der Spiegel der Blockauswahl, falls das Modell sie hat.
    index: Vec<Option<Indexspiegel>>,
    kap: usize,
    pub(crate) gespiegelt: usize,
    /// Wie viele Blockschluessel auf den Karten stehen.
    bloecke_gespiegelt: usize,
    /// Ob der Ring der rohen Indexschluessel zum Stand passt; nach dem
    /// Kuerzen nicht (spaetere Positionen koennen seine Plaetze belegt haben).
    ring_gueltig: bool,
}

impl Stromspiegel {
    /// **Gilt danach nur noch fuer die ersten `laenge` Positionen**: Werte,
    /// Blockschluessel und Ring dahinter werden neu geschrieben, die davor
    /// sind dieselben Token und bleiben.
    pub(crate) fn kuerzen(&mut self, laenge: usize) {
        self.gespiegelt = self.gespiegelt.min(laenge);
        self.ring_gueltig = false;
        // Die Blockschluessel klemmt `spiegel_bereit` auf den Stand der CPU.
    }
}

/// **Der Spiegel der Blockauswahl einer Karte**: je achtsamer Ebene die
/// Blockschluessel (`[kap / r][kd]`) und der Ring der letzten `r` rohen
/// Schluessel, dazu fuer alle Ebenen nacheinander die Wertungen, die Wahl
/// und die zusammengelegten k und v (`[kvn][kap2][d]`).
struct Indexspiegel {
    bloecke: Vec<Wegpuffer>,
    ring: Vec<Wegpuffer>,
    wertung: Wegpuffer,
    wahl: Wegpuffer,
    kc: Wegpuffer,
    vc: Wegpuffer,
    kap2: usize,
}

impl std::fmt::Debug for Stromspiegel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stromspiegel({} von {}, {} Karten)", self.gespiegelt, self.kap, self.teile.len())
    }
}

/// **Der Stromweg eines Modells.**
pub struct Stromweg {
    teile: Vec<Steil>,
    hs: usize,
    stroeme: usize,
    kvn: usize,
    d: usize,
    /// Je Ebene: Karte und Platz in deren Liste.
    ort: Vec<(usize, usize)>,
    /// Die geplanten Tausche je Karte (Ebene in der Karte, heiss, kalt).
    geplant: std::sync::Mutex<Vec<Vec<(usize, usize, usize)>>>,
    /// **Wie viele Positionen der Spiegel hoechstens fasst**, gerechnet nach
    /// dem Aufbau aus dem freien Speicher (ohne Kopf und Reserve); so weit
    /// waechst er, solange der Bedarf darin liegt, und der Client nimmt es als
    /// Grenze des Kontexts.
    kap_hoechstens: usize,
}

impl std::fmt::Debug for Stromweg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stromweg({} Karten)", self.teile.len())
    }
}

impl Drop for Stromweg {
    fn drop(&mut self) {
        for t in &self.teile {
            // Erst warten, dann ist das Ereignis in keinem Strom mehr.
            let _ = t.karte.warten();
            if let Some(e) = t.e_wahl {
                t.karte.ereignis_freigeben(e);
            }
        }
        STROMWEG_AKTIV.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Ein Auftrag ueber Zeilenbereiche einer Matrix auf die Karte `karte`.
#[allow(clippy::too_many_arguments)]
fn zeilenauftrag(
    a: &mut Ablage,
    karte: Wegkarte,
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
    Kartenweg::auftrag(a, karte, matrizen, echt, stueck, Kartenweg::art(t), shifts.len(), t.cols(), Some(ab))
}

fn ganz(t: &QTensor) -> [(usize, usize); 1] {
    [(0usize, t.shifts.len())]
}

fn bytes_von(t: &QTensor) -> u64 {
    t.data.bytes() as u64
}

impl Stromweg {
    /// **Baut den Weg**, oder `None` (dann rechnet die Bauart wie bisher ueber
    /// den Matrixweg und den Verteiler).
    pub fn bauen(m: &IntegerModel) -> Option<Stromweg> {
        if std::env::var("MYL_STROMWEG").is_ok_and(|v| v.trim() == "0") || crate::kartenweg::KARTENWEG_AKTIV.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let vs = m.vierstrom.as_deref()?;
        let karten = Wegkarte::alle();
        if karten.is_empty() || !m.achtsamkeit_mit_tor {
            return None;
        }
        match Self::bauen_auf(m, vs, &karten[..karten.len().min(2)]) {
            Ok(w) => Some(w),
            Err(grund) => {
                crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!("⚠️ Stromweg aus: {grund}")));
                STROMWEG_AKTIV.store(false, std::sync::atomic::Ordering::Relaxed);
                None
            }
        }
    }

    fn bauen_auf(m: &IntegerModel, vs: &Vierstrom, karten: &[Wegkarte]) -> Result<Stromweg, String> {
        let beginn = std::time::Instant::now();
        crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Suche);
        let hs = m.hidden_size;
        let s_n = vs.stroeme;
        let breite = s_n * hs;
        let n_eb = m.layers.len();
        let p = karten.len();
        let (kvn, d) = (m.num_kv_heads, m.head_dim);
        // Die N-Gramm-Einbettung rechnet die CPU; ihre zwei Projektionen
        // liegen dauerhaft auf der ersten Karte, bevor der Weg alles andere
        // sperrt.
        for e in &vs.ebenen {
            if let Some(ne) = &e.ngramm {
                ne.schluessel.ort_festlegen(Some(&karten[0]));
                ne.wert.ort_festlegen(Some(&karten[0]));
            }
        }

        // --- Welche Ebene auf welcher Karte, welche Experten mit Platz ---
        // ⚑ **Die erste Ebene der zweiten Karte**: Bei zwei Karten und einer
        //   N-Gramm-Einbettung eine Ebene vor der Mitte, denn die erste Karte
        //   rechnet diese Ebene mitten im Token ueber die CPU. Gemessen
        //   (2026-12-16, Fliessband, 3139 Token): Mitte 12,3 gegen 10,9 ms je
        //   Token, eine davor 11,3 gegen 11,6 ms, rund 4 % schneller; zwei
        //   davor kippt es. `MYL_STROMWEG_TEILUNG` setzt sie.
        let mitte = n_eb.div_ceil(p);
        let vorgabe = if p == 2 && vs.ebenen.iter().take(mitte).any(|e| e.ngramm.is_some()) { mitte - 1 } else { mitte };
        let erste_hinten = std::env::var("MYL_STROMWEG_TEILUNG")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .filter(|&t| t > 0 && t < n_eb)
            .unwrap_or(vorgabe);
        let karte_von = |i: usize| if p == 1 { 0 } else { usize::from(i >= erste_hinten) };
        let mut pflicht = vec![0u64; p];
        let mut experten_bytes = 0u64;
        for (i, l) in m.layers.iter().enumerate() {
            let c = karte_von(i);
            let mut ts: Vec<&QTensor> = Vec::new();
            match &l.mischer {
                Mischer::Achtsamkeit(a) => ts.extend([&a.q_proj, &a.k_proj, &a.v_proj, &a.o_proj]),
                Mischer::Zustand(z) => ts.extend([&z.in_proj_qkv, &z.in_proj_z, &z.in_proj_b, &z.in_proj_a, &z.out_proj]),
            }
            let ve = &vs.ebenen[i];
            for tb in [&ve.vor_mischer, &ve.vor_gemisch] {
                ts.extend([&tb.ab, &tb.auf]);
                ts.extend(tb.einspeisung.iter());
            }
            if let Some(ba) = &ve.blockauswahl {
                ts.push(&ba.qk);
            }
            match &l.ffn {
                Feedforward::Moe(moe) => {
                    ts.push(&moe.router);
                    if let Some(g) = &moe.geteilter_experte {
                        ts.extend([&g.mlp.gate_proj, &g.mlp.up_proj, &g.mlp.down_proj, &g.tor]);
                    }
                    if let Some(e) = moe.experts.first() {
                        experten_bytes = bytes_von(&e.gate_proj) + bytes_von(&e.up_proj) + bytes_von(&e.down_proj);
                    }
                }
                Feedforward::Dense(_) => return Err("eine dichte Ebene kennt der Stromweg nicht".into()),
            }
            pflicht[c] += ts.iter().map(|t| bytes_von(t)).sum::<u64>();
        }
        let schluss = &vs.schluss;
        pflicht[p - 1] += bytes_von(&schluss.ab) + bytes_von(&schluss.auf);
        // ⛔️ **Platz fuer Kopf und Spiegel des ganzen Kontexts, vorab**
        //   (2026-12-16). Vorher hielt eine feste Reserve von 1 GiB je Karte
        //   den Kopf (0,64 GiB) und den Spiegel; ab 16 384 Positionen passte
        //   der Spiegel nicht mehr („out of memory“), und jeder weitere Token
        //   rechnete auf der CPU, drei bis vier je Sekunde. Jetzt ist der
        //   Spiegel fuer den Arbeitskontext eingeplant, und die Experten
        //   bekommen, was danach bleibt.
        let kap_vorgesehen = Self::kap_fuer(m, crate::verteilung::kontext_vorgesehen().unwrap_or(KONTEXT_VORGABE));
        let mut reserve = vec![0u64; p];
        for (c, r) in reserve.iter_mut().enumerate() {
            let achtsame_c = m.layers.iter().enumerate().filter(|(i, l)| karte_von(*i) == c && !l.ist_rekurrent()).count();
            *r = m.kopf_bytes_auf_karte().div_ceil(p as u64) + Self::spiegel_bytes(m, vs, achtsame_c, kap_vorgesehen) + RESERVE_TREIBER;
        }
        // ⚑ Experten nach Gebrauch je Token (Profil, sonst alle gleich),
        //   ueber alle Ebenen einer Karte verglichen, bis das Budget voll ist.
        let mut da: Vec<Vec<bool>> = m
            .layers
            .iter()
            .map(|l| match &l.ffn {
                Feedforward::Moe(moe) => vec![false; moe.experts.len()],
                Feedforward::Dense(_) => Vec::new(),
            })
            .collect();
        // Das Profil des Clients, sonst eins aus `MYL_EXPERTENPROFIL` (fuer
        // Messungen ohne Client).
        if let Some(z) = crate::verteilung::profil_aus_umgebung() {
            m.gebrauch_vorgeben(z);
        }
        let gebrauch = m.gebrauch.get();
        for (c, karte) in karten.iter().enumerate() {
            let frei = karte.steckbrief().speicher_frei as u64;
            let mut budget = crate::verteilung::budget(frei, reserve[c]).saturating_sub(pflicht[c]);
            // (Ebene, Experte, Zaehlung, Summe der Ebene)
            let mut liste: Vec<(usize, usize, u64, u64)> = Vec::new();
            for (i, l) in m.layers.iter().enumerate().filter(|(i, _)| karte_von(*i) == c) {
                if let Feedforward::Moe(moe) = &l.ffn {
                    let z = gebrauch.and_then(|g| g.get(l.layer_idx)).filter(|z| z.len() == moe.experts.len());
                    let summe: u64 = z.map_or(0, |z| z.iter().map(|&x| u64::from(x)).sum()) + moe.experts.len() as u64;
                    for e in 0..moe.experts.len() {
                        liste.push((i, e, z.map_or(0, |z| u64::from(z[e])) + 1, summe));
                    }
                }
            }
            // Absteigend nach (c + 1) / (S + n), ueber Kreuz; bei Gleichstand
            // in der Reihenfolge des Modells.
            liste.sort_by(|a, b| (u128::from(b.2) * u128::from(a.3)).cmp(&(u128::from(a.2) * u128::from(b.3))));
            for (i, e, _, _) in liste {
                if experten_bytes > budget {
                    break;
                }
                budget -= experten_bytes;
                da[i][e] = true;
            }
        }

        crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Zuteilung { karten: p });
        // --- Je Karte: Tafeln, Arbeit, Ebenen ---
        let k_max = m.layers.iter().filter_map(|l| if let Feedforward::Moe(moe) = &l.ffn { Some(moe.top_k) } else { None }).max().unwrap_or(1);
        let ms = m.zustandsmasse.as_ref().ok_or("ohne Zustandsmasse")?;
        let (wk, wd, sd, kanaele) = (ms.wert_koepfe, ms.wert_dim, ms.schluessel_dim, ms.kanaele);
        let koepfe = m.num_heads;
        let rang = vs.ebenen.iter().map(|e| e.vor_mischer.ab.shifts.len().max(e.vor_gemisch.ab.shifts.len())).max().unwrap_or(1).max(schluss.ab.shifts.len());
        let (zw, zs) = m
            .layers
            .iter()
            .filter_map(|l| match &l.ffn {
                Feedforward::Moe(moe) => Some((
                    moe.experts.first().map_or(0, |e| e.gate_proj.shifts.len()),
                    moe.geteilter_experte.as_ref().map_or(0, |g| g.mlp.gate_proj.shifts.len()),
                )),
                Feedforward::Dense(_) => None,
            })
            .fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        let breit = |n: usize| n.max(1) * 2;
        let index_q = vs.ebenen.iter().filter_map(|e| e.blockauswahl.as_ref()).map(|ba| ba.koepfe * ba.kopf_dim).max().unwrap_or(1);
        let arbeit_bauen = |a: &mut Ablage| -> Sarbeit {
            let wahl = a.platz(ausgerichtet(hs * 2) + 8 * k_max);
            Sarbeit {
                x: a.platz(breit(breite)),
                x2: a.platz(breit(breite)),
                xn: a.platz(breit(breite)),
                d: a.platz(breit(rang)),
                sv: a.platz(breit(rang)),
                u: a.platz(breit(breite)),
                troh: a.platz(breit(s_n)),
                ein: a.platz(breit(hs)),
                wahl,
                n2: wahl,
                experten: wahl + ausgerichtet(hs * 2) as u64,
                gew: wahl + ausgerichtet(hs * 2) as u64 + 4 * k_max as u64,
                qkv: a.platz(breit(kanaele)),
                z: a.platz(breit(wk * wd)),
                b: a.platz(breit(wk)),
                a: a.platz(breit(wk)),
                qn: a.platz(breit(kanaele.max(koepfe * d))),
                kn: a.platz(breit(kanaele.max(kvn * d))),
                vw: a.platz(breit(wk * wd)),
                beta: a.platz(breit(wk)),
                gz: a.platz(8 * wk.max(1)),
                fr: a.platz(4 * wk.max(1)),
                akk: a.platz(16 * (wk * wd).max(1)),
                getort: a.platz(breit(wk * wd)),
                qr: a.platz(breit(2 * koepfe * d)),
                kr: a.platz(breit(kvn * d)),
                vr: a.platz(breit(kvn * d)),
                ao: a.platz(breit(koepfe * d)),
                au: a.platz(breit(koepfe * d)),
                ag: a.platz(breit(koepfe * d)),
                mo: a.platz(breit(hs)),
                rl: a.platz(breit(1024)),
                tr: a.platz(8),
                gg: a.platz(breit(k_max * zw)),
                gu: a.platz(breit(k_max * zw)),
                hh: a.platz(breit(k_max * zw)),
                dd: a.platz(breit(k_max * hs)),
                gg_s: a.platz(breit(zs)),
                gu_s: a.platz(breit(zs)),
                hh_s: a.platz(breit(zs)),
                sh: a.platz(breit(hs)),
                f: a.platz(breit(hs)),
                eins: a.i8s(&vec![1i8; sd.max(d).max(1)]),
                null: a.platz(sd.max(d).max(64)),
                pos: a.platz(16),
                iq: a.platz(breit(index_q)),
                iqn: a.platz(breit(index_q)),
            }
        };
        let tafeln_bauen = |a: &mut Ablage| -> Stafeln {
            Stafeln {
                rsqrt: a.i16s(&m.rsqrt_lut),
                sigmoid: a.i16s(&m.sigmoid_lut),
                silu: a.i16s(&m.silu_lut),
                exp: a.i16s(&m.exp_lut),
                cos: a.i16s(&m.cos_lut),
                sin: a.i16s(&m.sin_lut),
                softplus: a.i32s(&ms.softplus_rest),
                zerfall: a.i32s(&ms.zerfall_exp),
            }
        };
        STROMWEG_AKTIV.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut teile: Vec<Steil> = Vec::with_capacity(p);
        let mut ort = vec![(0usize, 0usize); n_eb];
        for (c, &karte) in karten.iter().enumerate() {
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
            let w = arbeit_bauen(&mut a);
            arbeit_puffer.hoch(0, &a.roh)?;
            let achtsame = m.layers.iter().enumerate().filter(|(i, l)| karte_von(*i) == c && !l.ist_rekurrent()).count();
            let aus_puffer = karte.puffer(achtsame.max(1) * Self::aus_je_achtsamer(kvn, d))?;
            let mut teil = Steil {
                karte,
                _matrizen: Vec::new(),
                _statisch: vec![tafel_puffer],
                arbeit_puffer,
                w,
                tafeln,
                ebenen: Vec::new(),
                schluss: None,
                strom: karte.strom(0)?,
                aus_puffer,
                achtsame,
                e_wahl: karte.ereignis_anlegen().ok(),
                aufnahme: std::sync::Mutex::new(None),
                sammler: std::sync::Mutex::new(None),
                graph: std::sync::Mutex::new(None),
            };
            let mut platz_a = 0usize;
            for (i, l) in m.layers.iter().enumerate().filter(|(i, _)| karte_von(*i) == c) {
                let ziel = vs.eingang(i + 1);
                let mut probe = Ablage::neu(0);
                let mut leer = Vec::new();
                let adressen = (teil.tafeln.silu, teil.aus_puffer.adresse(0));
                Self::ebene(m, karte, &teil.w, l, &vs.ebenen[i], ziel, platz_a, &da[i], adressen, &mut probe, &mut leer, false)
                    .ok_or_else(|| format!("Ebene {i} passt nicht zum Stromweg"))?;
                let puffer = karte.puffer(probe.roh.len())?;
                let mut a = Ablage::neu(puffer.adresse(0));
                let mut matrizen = Vec::new();
                let mut plan = Self::ebene(m, karte, &teil.w, l, &vs.ebenen[i], ziel, platz_a, &da[i], adressen, &mut a, &mut matrizen, true)
                    .ok_or_else(|| format!("Ebene {i}: Matrizen passen nicht auf die Karte"))?;
                puffer.hoch(0, &a.roh)?;
                plan.moe.vorlagen_puffer = teil._statisch.len();
                plan.moe.vorlagen_versatz = (plan.moe.vorlagen - puffer.adresse(0)) as usize;
                teil._statisch.push(puffer);
                teil._matrizen.extend(matrizen);
                ort[i] = (c, teil.ebenen.len());
                teil.ebenen.push(plan);
                if !l.ist_rekurrent() {
                    platz_a += 1;
                }
            }
            if c == p - 1 {
                let mut probe = Ablage::neu(0);
                let mut leer = Vec::new();
                Self::torplan(karte, &teil.w, schluss, &mut probe, &mut leer, false).ok_or("Schlusstorblock passt nicht")?;
                let puffer = karte.puffer(probe.roh.len())?;
                let mut a = Ablage::neu(puffer.adresse(0));
                let mut matrizen = Vec::new();
                let plan = Self::torplan(karte, &teil.w, schluss, &mut a, &mut matrizen, true).ok_or("Schlusstorblock passt nicht auf die Karte")?;
                puffer.hoch(0, &a.roh)?;
                teil._statisch.push(puffer);
                teil._matrizen.extend(matrizen);
                teil.schluss = Some(plan);
            }
            teile.push(teil);
        }
        if let Ok(pfad) = std::env::var("MYL_STROMWEG_WAHLSPUR") {
            let zeilen: Vec<String> = da.iter().map(|d| d.iter().map(|&b| if b { '1' } else { '0' }).collect()).collect();
            let _ = std::fs::write(format!("{pfad}.da"), zeilen.join("\n"));
        }
        let liegen: usize = da.iter().flatten().filter(|&&x| x).count();
        let alle: usize = da.iter().map(Vec::len).sum();
        crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Datenstrom {
            ebenen: n_eb,
            karten: p,
            experten_auf: liegen,
            experten_alle: alle,
            frei: karten.iter().map(|k| k.steckbrief().speicher_frei as u64).collect(),
            millis: beginn.elapsed().as_millis() as u64,
        });
        // ⚑ Wie weit der Spiegel wachsen kann, je Karte aus dem freien Speicher.
        let grenze = m.cos_lut.len() / (m.drehbreite / 2).max(1);
        let kap_hoechstens = karten
            .iter()
            .enumerate()
            .map(|(c, k)| {
                let achtsame_c = m.layers.iter().enumerate().filter(|(i, l)| karte_von(*i) == c && !l.ist_rekurrent()).count();
                let je_position = Self::spiegel_bytes(m, vs, achtsame_c, 4096).div_ceil(4096).max(1);
                (k.steckbrief().speicher_frei as u64).saturating_sub(m.kopf_bytes_auf_karte().div_ceil(p as u64) + RESERVE_TREIBER) / je_position
            })
            .min()
            .map_or(0, |n| (n as usize / 4096 * 4096).min(grenze))
            .max(kap_vorgesehen.min(grenze));
        Ok(Stromweg { teile, hs, stroeme: s_n, kvn, d, ort, geplant: std::sync::Mutex::new(Vec::new()), kap_hoechstens })
    }

    /// Die Plaetze des Spiegels fuer `positionen`: auf 4096 aufgerundet,
    /// hoechstens die Grenze der Drehtafel.
    fn kap_fuer(m: &IntegerModel, positionen: usize) -> usize {
        let grenze = m.cos_lut.len() / (m.drehbreite / 2).max(1);
        positionen.max(1024).next_multiple_of(4096).min(grenze.max(1))
    }

    /// **Was der Spiegel einer Karte mit `achtsame` Ebenen bei `kap` Plaetzen
    /// belegt**: k und v, die Ablage, der Index der Blockauswahl.
    fn spiegel_bytes(m: &IntegerModel, vs: &Vierstrom, achtsame: usize, kap: usize) -> u64 {
        let (kvn, d) = (m.num_kv_heads, m.head_dim);
        let mut b = achtsame * 2 * kvn * kap * d * 2 + m.num_heads * kap * 4;
        if let Some(ba) = vs.ebenen.iter().find_map(|e| e.blockauswahl.as_ref()) {
            let (r, kd, k) = (ba.verdichtung, ba.kopf_dim, ba.bloecke);
            b += achtsame * ((kap / r) * kd * 2 + r * kd * 2) + (kap / r) * 8 + (k + 1) * r * 4 + 2 * kvn * (k + 1) * r * d * 2;
        }
        b as u64
    }

    fn aus_je_achtsamer(kvn: usize, d: usize) -> usize {
        ausgerichtet(2 * kvn * d * 2) + ausgerichtet(d * 2)
    }

    /// Ein Torblock in die Ablage.
    fn torplan(karte: Wegkarte, w: &Sarbeit, tb: &Torblock, a: &mut Ablage, matrizen: &mut Vec<Dauermatrix>, echt: bool) -> Option<Torplan> {
        let gamma = a.i8s(&tb.norm.data);
        let gs = a.bytes(&tb.norm.shifts);
        let xs = a.i32s(&tb.ein_fracs.iter().map(|&x| i32::from(x)).collect::<Vec<i32>>());
        let mut e = vec![(zeilenauftrag(a, karte, matrizen, echt, &tb.ab, &ganz(&tb.ab), tb.norm_frac, &|_| tb.ab_frac)?, w.xn, w.d)];
        if let Some(einsp) = &tb.einspeisung {
            e.push((zeilenauftrag(a, karte, matrizen, echt, einsp, &ganz(einsp), tb.norm_frac, &|_| tb.einspeisung_frac)?, w.xn, w.troh));
        }
        let ab_einsp = tabelle(e, a);
        let auf = tabelle(vec![(zeilenauftrag(a, karte, matrizen, echt, &tb.auf, &ganz(&tb.auf), tb.auf_ein_frac, &|_| tb.auf_frac)?, w.sv, w.u)], a);
        Some(Torplan {
            gamma,
            gs,
            xs,
            ab_einsp,
            auf,
            rang: tb.ab.shifts.len(),
            norm_frac: tb.norm_frac,
            ab_frac: tb.ab_frac,
            auf_ein_frac: tb.auf_ein_frac,
            auf_frac: tb.auf_frac,
            einsp_frac: tb.einspeisung_frac,
            aus_frac: tb.aus_frac,
        })
    }

    /// Die statischen Daten einer Ebene in die Ablage; `None`, wenn sie nicht
    /// passt.
    #[allow(clippy::too_many_arguments)]
    fn ebene(
        m: &IntegerModel,
        karte: Wegkarte,
        w: &Sarbeit,
        l: &TransformerLayer,
        ve: &Vierstromebene,
        ziel: &[u8],
        platz_a: usize,
        da: &[bool],
        (silu_lut, aus_basis): (u64, u64),
        a: &mut Ablage,
        matrizen: &mut Vec<Dauermatrix>,
        echt: bool,
    ) -> Option<Splan> {
        let sc = &l.scales;
        let cfg = &m.config;
        let hs = m.hidden_size;
        if ve.vor_mischer.aus_frac != sc.norm_attn_frac || ve.vor_gemisch.aus_frac != sc.norm_mlp_frac {
            return None;
        }
        let xs32 = |v: &[u8]| -> Vec<i32> { v.iter().map(|&x| i32::from(x)).collect() };
        let vor_m = Self::torplan(karte, w, &ve.vor_mischer, a, matrizen, echt)?;
        let maus = &ve.mischer_aus_fracs;
        let misch = match &l.mischer {
            Mischer::Zustand(zs) => {
                let ms = m.zustandsmasse.as_ref()?;
                let sk = &zs.skalen;
                let act = sc.norm_attn_frac;
                let (sd, wd) = (ms.schluessel_dim, ms.wert_dim);
                let (skn, wkn) = (ms.schluessel_koepfe, ms.wert_koepfe);
                let kb = skn * sd;
                let bereiche = vec![(0, kb), (kb, kb), (2 * kb, wkn * wd)];
                let proj = tabelle(
                    vec![
                        (zeilenauftrag(a, karte, matrizen, echt, &zs.in_proj_qkv, &bereiche, act, &|_| sk.qkv_frac)?, w.ein, w.qkv),
                        (zeilenauftrag(a, karte, matrizen, echt, &zs.in_proj_b, &[(0, wkn)], act, &|_| sk.b_frac)?, w.ein, w.b),
                        (zeilenauftrag(a, karte, matrizen, echt, &zs.in_proj_a, &[(0, wkn)], act, &|_| sk.a_frac)?, w.ein, w.a),
                    ],
                    a,
                );
                let zproj = tabelle(vec![(zeilenauftrag(a, karte, matrizen, echt, &zs.in_proj_z, &[(0, wkn * wd)], act, &|_| sk.z_frac)?, w.ein, w.z)], a);
                if zs.conv1d.shifts.len() != ms.kanaele || sk.konv_fracs.len() != ms.kanaele {
                    return None;
                }
                let conv_w = a.i8s(&zs.conv1d.data);
                let conv_s = a.bytes(&zs.conv1d.shifts);
                let conv_af = a.bytes(&sk.konv_fracs);
                let q_xs = a.i32s(&xs32(&sk.konv_fracs[..kb]));
                let k_xs = a.i32s(&xs32(&sk.konv_fracs[kb..2 * kb]));
                let v_fin = a.bytes(&sk.konv_fracs[2 * kb..]);
                let dt = a.i16s(&zs.dt_bias.data);
                let dt_s = a.bytes(&zs.dt_bias.shifts);
                let exp_a = a.i16s(&zs.exp_a.data);
                let exp_s = a.bytes(&zs.exp_a.shifts);
                let ng = a.i8s(&zs.norm_gamma.data);
                let ngs = a.bytes(&zs.norm_gamma.shifts);
                let zwischen_frac = crate::model::normskala(wd, &zs.norm_gamma);
                let silu_sk = a.i32s(&[i32::from(sk.z_frac), i32::from(zwischen_frac), i32::from(sk.norm_aus_frac)]);
                let aus = tabelle(vec![(zeilenauftrag(a, karte, matrizen, echt, &zs.out_proj, &ganz(&zs.out_proj), sk.norm_aus_frac, &|z| maus[z])?, w.getort, w.mo)], a);
                let vor_zahlen = a.i32s(&[
                    (2 * kb + wkn * wd) as i32,
                    i32::from(sk.qkv_frac),
                    m.sigmoid_lut.len() as i32,
                    i32::from(m.sigmoid_versatz),
                    i32::from(m.sigmoid_ein_frac),
                    i32::from(m.sigmoid_aus_frac),
                    skn as i32,
                    sd as i32,
                    wkn as i32,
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
                Mplan::Zustand(Zplan {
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
                    sk: skn,
                    wk: wkn,
                    bereiche,
                })
            }
            Mischer::Achtsamkeit(at) => {
                if at.q_bias.is_some() || at.k_bias.is_some() || at.v_bias.is_some() {
                    return None;
                }
                let qkn = at.qk_norm.as_ref()?;
                let ask = sc.achtsamkeit.as_ref()?;
                let act = sc.norm_attn_frac;
                let qkv = tabelle(
                    vec![
                        (zeilenauftrag(a, karte, matrizen, echt, &at.q_proj, &ganz(&at.q_proj), act, &|_| ask.q_frac)?, w.ein, w.qr),
                        (zeilenauftrag(a, karte, matrizen, echt, &at.k_proj, &ganz(&at.k_proj), act, &|_| ask.k_frac)?, w.ein, w.kr),
                        (zeilenauftrag(a, karte, matrizen, echt, &at.v_proj, &ganz(&at.v_proj), act, &|_| ask.v_frac)?, w.ein, w.vr),
                    ],
                    a,
                );
                let o = tabelle(vec![(zeilenauftrag(a, karte, matrizen, echt, &at.o_proj, &ganz(&at.o_proj), ask.attn_out_frac, &|z| maus[z])?, w.ag, w.mo)], a);
                // Der rohe Indexschluessel: die letzten `kopf_dim` Zeilen von qk;
                // davor die Abfragekoepfe (fuer die Auswahl auf der Karte).
                let index = match &ve.blockauswahl {
                    Some(ba) => {
                        let nq = ba.koepfe * ba.kopf_dim;
                        let v = zeilenauftrag(a, karte, matrizen, echt, &ba.qk, &[(nq, ba.kopf_dim)], act, &|_| ba.k_frac)?;
                        let q = zeilenauftrag(a, karte, matrizen, echt, &ba.qk, &[(0, nq)], act, &|_| ba.q_frac)?;
                        // Ins Abholbereich dieser Ebene, hinter k und v.
                        let ziel = aus_basis + (platz_a * Self::aus_je_achtsamer(m.num_kv_heads, m.head_dim) + ausgerichtet(2 * m.num_kv_heads * m.head_dim * 2)) as u64;
                        Some(tabelle(vec![(v, w.ein, ziel), (q, w.ein, w.iq)], a))
                    }
                    None => None,
                };
                let auswahl = ve.blockauswahl.as_ref().map(|ba| Iplan {
                    qg: a.i8s(&ba.q_norm.data),
                    qgs: a.bytes(&ba.q_norm.shifts),
                    kg: a.i8s(&ba.k_norm.data),
                    kgs: a.bytes(&ba.k_norm.shifts),
                    koepfe: ba.koepfe,
                    kd: ba.kopf_dim,
                    r: ba.verdichtung,
                    k: ba.bloecke,
                    q_frac: ba.q_frac,
                    k_frac: ba.k_frac,
                    q_out: ba.q_norm_frac,
                    k_out: ba.k_norm_frac,
                });
                Mplan::Achtsamkeit(Aplan {
                    platz: platz_a,
                    qkv,
                    qg: a.i8s(&qkn.q_gamma.data),
                    qgs: a.bytes(&qkn.q_gamma.shifts),
                    kg: a.i8s(&qkn.k_gamma.data),
                    kgs: a.bytes(&qkn.k_gamma.shifts),
                    o,
                    index,
                    auswahl,
                    q_frac: ask.q_frac,
                    k_frac: ask.k_frac,
                    q_out: qkn.q_out_frac,
                    k_out: qkn.k_out_frac,
                    v_frac: ask.v_frac,
                    attn_out_frac: ask.attn_out_frac,
                })
            }
        };
        let x_fracs = a.bytes(&ve.vor_mischer.ein_fracs);
        let mischer_aus = a.bytes(maus);
        let mitte_fracs = a.bytes(&ve.vor_gemisch.ein_fracs);
        let vor_g = Self::torplan(karte, w, &ve.vor_gemisch, a, matrizen, echt)?;
        let gemisch_aus = a.bytes(&ve.gemisch_aus_fracs);
        let ziel_a = a.bytes(ziel);

        // --- Das Gemisch ---
        let Feedforward::Moe(moe) = &l.ffn else {
            return None;
        };
        let acc = &ve.gemisch_aus_fracs;
        let ge = moe.geteilter_experte.as_ref()?;
        let act = sc.norm_mlp_frac;
        let zw = moe.experts.first()?.gate_proj.shifts.len();
        let zs = ge.mlp.gate_proj.shifts.len();
        let k = moe.top_k;
        if moe.experts.len() > 1024 || k > 64 {
            return None;
        }
        if moe.experts.iter().any(|e| e.gate_proj.shifts.len() != zw || e.up_proj.shifts.len() != zw || e.down_proj.shifts.len() != hs) {
            return None;
        }
        let rt = tabelle(
            vec![
                (zeilenauftrag(a, karte, matrizen, echt, &moe.router, &ganz(&moe.router), act, &|_| moe.router_frac)?, w.n2, w.rl),
                (zeilenauftrag(a, karte, matrizen, echt, &ge.tor, &ganz(&ge.tor), act, &|_| ge.tor_frac)?, w.n2, w.tr),
            ],
            a,
        );
        let paar = moe.experts.iter().all(|e| Kartenweg::art(&e.gate_proj) == 2 && Kartenweg::art(&e.up_proj) == 2)
            && hs.is_multiple_of(integer_llm_kernels::vierbit::GRUPPE)
            && hs / 8 <= 256;
        // ⚑ Ein Experte ohne Platz: dieselbe Vorlage ohne Gewichte und mit
        //   null Zeilen; der Sammelkern rechnet dort nichts.
        let leer = |mut v: Wegauftrag| {
            v.w = 0;
            v.hilf = 0;
            v.zeilen = 0;
            v
        };
        let mut vorlagen = Vec::with_capacity(3 * moe.experts.len());
        let mut muster: Option<[Wegauftrag; 3]> = None;
        let mut muster_je = Vec::with_capacity(moe.experts.len());
        let mut platz = vec![None; moe.experts.len()];
        let mut plaetze: Vec<[Dauermatrix; 3]> = Vec::new();
        for (e, ex) in moe.experts.iter().enumerate() {
            let hier = echt && da.get(e).copied().unwrap_or(false);
            let mut eigene: Vec<Dauermatrix> = Vec::new();
            let mut g = zeilenauftrag(a, karte, &mut eigene, hier, &ex.gate_proj, &ganz(&ex.gate_proj), act, &|_| sc.gate_frac)?;
            let mut u = zeilenauftrag(a, karte, &mut eigene, hier, &ex.up_proj, &ganz(&ex.up_proj), act, &|_| sc.up_frac)?;
            let dn = zeilenauftrag(a, karte, &mut eigene, hier, &ex.down_proj, &ganz(&ex.down_proj), sc.down_in_frac, &|z| acc[z])?;
            if paar {
                g.art |= 0x400;
                u.art |= 0x800;
            }
            let (zg, zu, zd) = (ex.gate_proj.shifts.len() as i32, ex.up_proj.shifts.len() as i32, hs as i32);
            let mut m3 = [leer(g), leer(u), leer(dn)];
            m3[0].zeilen = zg;
            m3[1].zeilen = zu;
            m3[2].zeilen = zd;
            muster_je.push(m3);
            if muster.is_none() {
                muster = Some(m3);
            }
            if let Ok(drei) = <[Dauermatrix; 3]>::try_from(eigene) {
                platz[e] = Some(plaetze.len());
                plaetze.push(drei);
            }
            if hier || !echt {
                vorlagen.extend([g, u, dn]);
            } else {
                vorlagen.extend([leer(g), leer(u), leer(dn)]);
            }
        }
        let muster = muster?;
        let vorlagen_a = a.auftraege(&vorlagen);
        let (z2, h2) = (zw as u64 * 2, hs as u64 * 2);
        let mut silu_werte = 0u64;
        if paar {
            let mut sw = Vec::new();
            // Die Adresse der SiLU-Tafel steht vorn (siehe Kartenweg).
            sw.extend(silu_lut.to_le_bytes());
            for v in [
                m.silu_lut.len() as i32,
                i32::from(cfg.silu_in_frac),
                i32::from(cfg.silu_lut_offset),
                i32::from(cfg.silu_out_frac),
                i32::from(sc.gate_frac),
                i32::from(sc.up_frac),
                i32::from(sc.down_in_frac),
            ] {
                sw.extend(v.to_le_bytes());
            }
            silu_werte = a.bytes(&sw);
        }
        let mut r1 = Vec::new();
        for j in 0..k as u64 {
            if paar {
                r1.push((muster[0], w.n2, w.hh + j * z2));
                r1.push((muster[1], w.n2, silu_werte));
            } else {
                r1.push((muster[0], w.n2, w.gg + j * z2));
                r1.push((muster[1], w.n2, w.gu + j * z2));
            }
        }
        let r1 = tabelle(r1, a);
        let r2 = tabelle((0..k as u64).map(|j| (muster[2], w.hh + j * z2, w.dd + j * h2)).collect(), a);
        let r1_g = tabelle(
            vec![
                (zeilenauftrag(a, karte, matrizen, echt, &ge.mlp.gate_proj, &ganz(&ge.mlp.gate_proj), act, &|_| ge.gate_frac)?, w.n2, w.gg_s),
                (zeilenauftrag(a, karte, matrizen, echt, &ge.mlp.up_proj, &ganz(&ge.mlp.up_proj), act, &|_| ge.up_frac)?, w.n2, w.gu_s),
            ],
            a,
        );
        let r2_g = tabelle(vec![(zeilenauftrag(a, karte, matrizen, echt, &ge.mlp.down_proj, &ganz(&ge.mlp.down_proj), ge.down_in_frac, &|z| acc[z])?, w.hh_s, w.sh)], a);
        let mut sk = Vec::new();
        for _ in 0..k {
            sk.extend([i32::from(sc.gate_frac), i32::from(sc.up_frac), i32::from(sc.down_in_frac)]);
        }
        let silu_sk_g = a.i32s(&[i32::from(ge.gate_frac), i32::from(ge.up_frac), i32::from(ge.down_in_frac)]);
        let moe_plan = Gplan {
            rt,
            vorlagen: vorlagen_a,
            r1,
            r2,
            r1_g,
            r2_g,
            silu_sk_g,
            zs,
            silu_sk: a.i32s(&sk),
            experten: moe.experts.len(),
            k,
            silu_n: if paar { 0 } else { k * zw },
            zw,
            router_frac: moe.router_frac,
            tor_frac: ge.tor_frac,
            normieren: moe.norm_topk_prob,
            muster_je,
            vorlagen_puffer: 0,
            vorlagen_versatz: 0,
            tausch: std::sync::Mutex::new(Tauschstand {
                da: (0..moe.experts.len()).map(|e| echt && da.get(e).copied().unwrap_or(false)).collect(),
                platz,
                plaetze,
                zaehler: crate::verteilung::Abklingzaehler::neu(moe.experts.len(), TAUSCH_ABKLINGEN, TAUSCH_STUFE),
            }),
        };
        Some(Splan {
            ebene: l.layer_idx,
            ngramm: ve.ngramm.is_some(),
            vor_m,
            misch,
            x_fracs,
            mischer_aus,
            mitte_fracs,
            vor_g,
            gemisch_aus,
            ziel: ziel_a,
            moe: moe_plan,
        })
    }
}

/// **Zeiten je Abschnitt** (`MYL_STROMWEG_ZEIT=1`): Warten auf die Wahl,
/// Experten der CPU, Hinauf; dazu gewaehlte und fehlende Experten. Nur zum
/// Messen, keine Zahl haengt daran.
static ZEIT_WAHL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ZEIT_CPU: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ZEIT_HOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static GEWAEHLT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static GEFEHLT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ZEIT_TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ZEIT_TAUSCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ZEIT_TAUSCH_NEBEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Aufrufe und Zeit der CPU-Experten nach Zahl der fehlenden Experten.
#[allow(clippy::declare_interior_mutable_const)]
const NULLPAAR: (std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64) = (std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0));
static JE_ANZAHL: [(std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64); 8] = [NULLPAAR; 8];

fn zeit_an() -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| std::env::var("MYL_STROMWEG_ZEIT").is_ok_and(|v| v.trim() == "1"))
}

fn buchen(z: &std::sync::atomic::AtomicU64, seit: std::time::Instant) {
    z.fetch_add(seit.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
}

/// Gibt die Zeiten aus (alle 32 Token).
fn zeiten_melden() {
    use std::sync::atomic::Ordering::Relaxed;
    let n = TOKEN.fetch_add(1, Relaxed) + 1;
    if !n.is_multiple_of(32) {
        return;
    }
    if kernzeit_an() {
        kernzeiten_melden(32);
    }
    for (n, (k, ns)) in JE_ANZAHL.iter().enumerate() {
        let (k, ns) = (k.swap(0, Relaxed), ns.swap(0, Relaxed));
        if k > 0 {
            eprintln!("  CPU-Experten: {n} fehlend, {k} Aufrufe, je {} us", crate::verteilung::dezimal(ns, 1000 * k, 0));
        }
    }
    let ms = |z: &std::sync::atomic::AtomicU64| crate::verteilung::dezimal(z.swap(0, Relaxed), 32_000_000, 2);
    let (g, f) = (GEWAEHLT.swap(0, Relaxed), GEFEHLT.swap(0, Relaxed));
    eprintln!(
        "Stromweg-Zeit je Token: ganz {} ms, Warten auf die Wahl {} ms, Experten der CPU {} ms, Hinauf {} ms, Tausch {} ms (nebenher {} ms); {} von {} gewaehlten Experten fehlten ({} %)",
        ms(&ZEIT_TOKEN),
        ms(&ZEIT_WAHL),
        ms(&ZEIT_CPU),
        ms(&ZEIT_HOCH),
        ms(&ZEIT_TAUSCH),
        ms(&ZEIT_TAUSCH_NEBEN),
        f,
        g,
        crate::verteilung::dezimal(f * 100, g.max(1), 1)
    );
}

/// **Zeit je Kern** (`MYL_STROMWEG_KERNZEIT=1`): vor und nach jedem Start
/// gewartet, die Zeit je Art aufsummiert und beim Ende des Prozesses (je 32
/// Token) gemeldet. Verlangsamt alles; nur zum Messen.
fn kernzeit_an() -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| std::env::var("MYL_STROMWEG_KERNZEIT").is_ok_and(|v| v.trim() == "1"))
}

static KERNZEITEN: std::sync::Mutex<Vec<(String, u64, u64)>> = std::sync::Mutex::new(Vec::new());

fn kernzeit_buchen(name: &str, seit: std::time::Instant) {
    let ns = seit.elapsed().as_nanos() as u64;
    let mut z = KERNZEITEN.lock().unwrap_or_else(|e| e.into_inner());
    match z.iter_mut().find(|e| e.0 == name) {
        Some(e) => {
            e.1 += ns;
            e.2 += 1;
        }
        None => z.push((name.to_string(), ns, 1)),
    }
}

fn kernzeiten_melden(token: u64) {
    let mut z = std::mem::take(&mut *KERNZEITEN.lock().unwrap_or_else(|e| e.into_inner()));
    z.sort_by_key(|e| std::cmp::Reverse(e.1));
    let ganz: u64 = z.iter().map(|e| e.1).sum();
    eprintln!("Stromweg-Kerne je Token ({} ms):", crate::verteilung::dezimal(ganz, 1_000_000 * token, 2));
    for (n, ns, k) in z.iter().take(25) {
        eprintln!("  {:>8} ms  {:>5} Starts  {n}", crate::verteilung::dezimal(*ns, 1_000_000 * token, 3), k / token);
    }
}

/// **Die Pruefung je Stufe** (`MYL_STROMWEG_PRUEFEN=1`): nach jeder Stufe
/// herunter und dieselbe Stufe auf der CPU aus denselben Eingaben; jede
/// Abweichung steht im Protokoll. Nur zur Fehlersuche (langsam).
fn pruefen_an() -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| std::env::var("MYL_STROMWEG_PRUEFEN").is_ok_and(|v| v.trim() == "1"))
}

fn vergleich(stufe: &str, ebene: usize, karte: &[i16], cpu: &[i16]) {
    let falsch: Vec<usize> = (0..karte.len().max(cpu.len())).filter(|&j| karte.get(j) != cpu.get(j)).collect();
    if let Some(&j) = falsch.first() {
        eprintln!(
            "Stromweg-Pruefung: {stufe}, Ebene {ebene}: {} von {} Werten weichen ab, zuerst {j} (Karte {:?}, CPU {:?})",
            falsch.len(),
            cpu.len(),
            karte.get(j),
            cpu.get(j)
        );
    }
}

/// Bytes einer Folge von i16.
fn b16(v: &[i16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn i16_aus(b: &[u8]) -> Vec<i16> {
    b.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect()
}

impl Steil {
    /// Reiht einen Kern ein.
    fn k(&self, kern: Wegkern, adressen: &[u64], zahlen: &[i32], gitter: (u32, u32), gruppe: (u32, u32)) -> Result<(), String> {
        if let Some(v) = self.sammler.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            v.push(Srec::Kern { kern, adressen: adressen.to_vec(), zahlen: zahlen.to_vec(), gitter, gruppe });
            return Ok(());
        }
        // ⚑ Waehrend einer Aufnahme: Die Kerne, deren Zahlen die Position
        //   tragen, unterbrechen den Ablauf und starten spaeter einzeln.
        if kern == Wegkern::AchtungVorbereiten || kern == Wegkern::Aufmerksamkeit {
            let mut auf = self.aufnahme.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(teile) = auf.as_mut() {
                let (pos_stelle, plus) = if kern == Wegkern::AchtungVorbereiten { (9, 0) } else { (3, 1) };
                teile.push(Gteil::Ablauf(self.karte.aufnahme_beenden(self.strom)?));
                teile.push(Gteil::Kern { kern, adressen: adressen.to_vec(), zahlen: zahlen.to_vec(), pos_stelle, plus, gitter, gruppe });
                if !self.karte.aufnahme_beginnen(self.strom)? {
                    return Err("die Aufnahme laesst sich nicht fortsetzen".into());
                }
                return Ok(());
            }
        }
        // SAFETY: Jede Adresse stammt aus einem Puffer dieses Wegs, eines
        // Zustands oder des Spiegels auf dieser Karte, die leben, bis der
        // Token abgeglichen ist; die Groessen sind beim Bauen aus denselben
        // Massen berechnet, mit denen hier gestartet wird.
        let messen = kernzeit_an();
        if messen {
            self.karte.warten()?;
        }
        let seit = std::time::Instant::now();
        // SAFETY: wie oben.
        let r = unsafe { self.karte.starten_in(self.strom, kern, adressen, zahlen, gitter, gruppe) };
        if messen {
            self.karte.warten()?;
            kernzeit_buchen(&format!("{kern:?}"), seit);
        }
        r
    }

    fn sammel(&self, tafel: &Tafel) -> Result<(), String> {
        if let Some(v) = self.sammler.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            v.push(Srec::Sammel(tafel.clone()));
            return Ok(());
        }
        // SAFETY: wie `k`; die Tabelle und ihre Adressen sind beim Bauen
        // gelegt (der Router schreibt nur Vorlagen derselben Ebene hinein).
        let messen = kernzeit_an();
        if messen {
            self.karte.warten()?;
        }
        let seit = std::time::Instant::now();
        // SAFETY: wie oben.
        let r = unsafe { self.karte.sammel_in(self.strom, tafel.adresse, tafel.anzahl, tafel.bloecke) };
        if messen {
            self.karte.warten()?;
            let zeilen: usize = tafel.eintraege.iter().map(|e| e.zeilen as usize).sum();
            let spalten = tafel.eintraege.first().map_or(0, |e| e.spalten);
            kernzeit_buchen(&format!("Sammel {zeilen}x{spalten}"), seit);
        }
        r
    }

    /// Der Versatz einer Adresse im Arbeitsbereich.
    fn versatz(&self, adresse: u64) -> usize {
        (adresse - self.arbeit_puffer.adresse(0)) as usize
    }

    /// `n` int16 ab `adresse` des Arbeitsbereichs herunter (wartet).
    fn holen(&self, adresse: u64, n: usize) -> Result<Vec<i16>, String> {
        // ⛔️ Erst warten: Der Strom des Wegs ist nicht der, in dem das
        //   Kopieren wartet.
        self.karte.warten()?;
        let mut b = vec![0u8; n * 2];
        self.arbeit_puffer.runter(self.versatz(adresse), &mut b)?;
        Ok(i16_aus(&b))
    }

    /// `v` an `adresse` des Arbeitsbereichs hinauf (wartet).
    ///
    /// ⛔️ **Danach wird gewartet, bis die Kopie auf der Karte ist.**
    /// `cuMemcpyHtoD` aus nicht festgehaltenem Speicher kehrt zurueck, sobald
    /// die Daten im Zwischenpuffer des Treibers liegen; die Kopie selbst laeuft
    /// im alten Standardstrom weiter, und der Strom des Wegs wartet nicht auf
    /// ihn. 📌 Ohne dieses Warten las das Mischen bei schnellen Ebenen die
    /// alten Ausgaben der CPU-Experten: falsche Token, zwei Laeufe
    /// verschieden (gesehen erst ueber 256 Token).
    fn legen(&self, adresse: u64, v: &[i16]) -> Result<(), String> {
        self.legen_ohne_warten(adresse, v)?;
        self.karte.warten()
    }

    /// Wie `legen`, ohne das Warten danach: fuer mehrere Kopien hintereinander,
    /// nach denen der Aufrufer einmal wartet.
    fn legen_ohne_warten(&self, adresse: u64, v: &[i16]) -> Result<(), String> {
        self.karte.warten()?;
        self.arbeit_puffer.hoch(self.versatz(adresse), &b16(v))
    }

    /// **Ein Torblock**: von `x` (Skalen `tb.xs`) nach `aus`, die rohen
    /// Faktoren nach `w.troh`.
    fn torblock(&self, m: &IntegerModel, tb: &Torplan, x: u64, aus: u64, stroeme: usize) -> Result<(), String> {
        let w = &self.w;
        let hs = m.hidden_size;
        let cfg = &m.config;
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let ls = vs.stroeme.trailing_zeros() as i32;
        let sig = (m.sigmoid_lut.len() as i32, i32::from(m.sigmoid_versatz), i32::from(m.sigmoid_ein_frac), i32::from(m.sigmoid_aus_frac));
        let ganzzahl = |v: i64| i32::try_from(v).map_err(|_| format!("{v} passt nicht in int32"));
        self.k(
            Wegkern::Rmsnorm,
            &[x, tb.xs, tb.gamma, tb.gs, self.tafeln.rsqrt, w.xn],
            &[
                hs as i32,
                hs as i32,
                hs as i32,
                1,
                hs as i32,
                hs as i32,
                m.rsqrt_lut.len() as i32,
                i32::from(cfg.rsqrt_input_shift),
                i32::from(cfg.rsqrt_output_frac),
                ganzzahl(vs.inv_n_strom)?,
                ganzzahl(m.norm_eps_q40)?,
                i32::from(tb.norm_frac),
            ],
            (stroeme as u32, 1),
            (NORM_FAEDEN, 1),
        )?;
        self.sammel(&tb.ab_einsp)?;
        self.k(
            Wegkern::StromSilu,
            &[w.d, self.tafeln.sigmoid, w.sv],
            &[tb.rang as i32, i32::from(tb.ab_frac) + ls, sig.0, sig.1, sig.2, sig.3, i32::from(tb.auf_ein_frac)],
            gruppen(tb.rang),
            (FAEDEN, 1),
        )?;
        self.sammel(&tb.auf)?;
        self.k(
            Wegkern::StromTor,
            &[w.u, w.xn, self.tafeln.sigmoid, aus],
            &[hs as i32, stroeme as i32, i32::from(tb.auf_frac), sig.0, sig.1, sig.2, sig.3, sig.3 + i32::from(tb.norm_frac) + ls, i32::from(tb.aus_frac)],
            gruppen(hs),
            (FAEDEN, 1),
        )
    }

    /// `x + t * aus` in alle Stroeme nach `neu`.
    #[allow(clippy::too_many_arguments)]
    fn einspeisen(&self, m: &IntegerModel, tb: &Torplan, (x, x_fracs): (u64, u64), (aus, aus_fracs): (u64, u64), ziel: u64, neu: u64, stroeme: usize) -> Result<(), String> {
        let hs = m.hidden_size;
        let ls = stroeme.trailing_zeros() as i32;
        self.k(
            Wegkern::StromEinspeisen,
            &[x, x_fracs, self.w.troh, aus, aus_fracs, ziel, self.tafeln.sigmoid, neu],
            &[
                hs as i32,
                stroeme as i32,
                i32::from(tb.einsp_frac) + ls,
                m.sigmoid_lut.len() as i32,
                i32::from(m.sigmoid_versatz),
                i32::from(m.sigmoid_ein_frac),
                i32::from(m.sigmoid_aus_frac),
            ],
            gruppen(hs * stroeme),
            (FAEDEN, 1),
        )
    }

    /// Der Mischer einer Ebene, Ausgang nach `w.mo`.
    fn mischer(&self, m: &IntegerModel, plan: &Splan, pos: usize, zustand: Option<(u64, u64)>, kv: Option<Kvort>) -> Result<(), String> {
        let w = &self.w;
        let cfg = &m.config;
        let sig = (m.sigmoid_lut.len() as i32, i32::from(m.sigmoid_versatz), i32::from(m.sigmoid_ein_frac), i32::from(m.sigmoid_aus_frac));
        match &plan.misch {
            Mplan::Zustand(z) => {
                let ms = m.zustandsmasse.as_ref().ok_or("ohne Zustandsmasse")?;
                let (zust, fenster) = zustand.ok_or("Zustand fehlt")?;
                let (sd, wd) = (ms.schluessel_dim, ms.wert_dim);
                let (sk, wk) = (z.sk, z.wk);
                if !(sd <= 128 && wd % 32 == 0 && wd <= 1024) {
                    return Err("Zustandsmasse ausserhalb der Spaltenbloecke".into());
                }
                self.sammel(&z.zproj)?;
                self.sammel(&z.proj)?;
                self.k(
                    Wegkern::ZustandVorbereiten,
                    &[
                        z.conv_w, z.conv_s, z.conv_af, self.tafeln.sigmoid, fenster, w.qkv, z.q_xs, z.k_xs, w.eins, w.null, self.tafeln.rsqrt, w.qn, w.kn,
                        z.v_fin, w.vw, w.b, w.a, self.tafeln.softplus, self.tafeln.zerfall, z.dt, z.dt_s, z.exp_a, z.exp_s, w.beta, w.gz, z.vor_zahlen,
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
                // ⚑ Mit Sigmoid-Tor (`zustandstor_sigmoid`) dieselbe Form, die
                //   Tafel und ihre Skalen die der Sigmoid.
                let (kern, tafel, lut) = if m.zustandstor_sigmoid {
                    (Wegkern::ZustandAusSig, self.tafeln.sigmoid, [sig.0, sig.2, sig.1, sig.3])
                } else {
                    (Wegkern::ZustandAus, self.tafeln.silu, [m.silu_lut.len() as i32, i32::from(cfg.silu_in_frac), i32::from(cfg.silu_lut_offset), i32::from(cfg.silu_out_frac)])
                };
                self.k(
                    kern,
                    &[w.akk, w.z, z.ng, z.ngs, self.tafeln.rsqrt, tafel, z.silu_sk, w.getort, w.fr],
                    &[
                        wd as i32,
                        (zk::ZUSTAND_FRAC + zk::NORM_FRAC) as i32,
                        m.rsqrt_lut.len() as i32,
                        i32::from(cfg.rsqrt_input_shift),
                        i32::from(cfg.rsqrt_output_frac),
                        integer_llm_kernels::rmsnorm::inv_n_q20(wd) as i32,
                        i32::try_from(m.norm_eps_q40).map_err(|e| e.to_string())?,
                        lut[0],
                        lut[1],
                        lut[2],
                        lut[3],
                    ],
                    (wk as u32, 1),
                    (wd.next_power_of_two().max(32) as u32, 1),
                )?;
                self.sammel(&z.aus)?;
            }
            Mplan::Achtsamkeit(at) => {
                let Kvort { k: kp, v: vp, ablage, kap, ix } = kv.ok_or("KV-Spiegel fehlt")?;
                let d = m.head_dim;
                let (koepfe, kvn) = (m.num_heads, m.num_kv_heads);
                if let Some(ix) = &at.index {
                    self.sammel(ix)?;
                }
                self.sammel(&at.qkv)?;
                let inv = integer_llm_kernels::rmsnorm::inv_n_q20(d);
                let kv_aus = self.aus_puffer.adresse(at.platz * Stromweg::aus_je_achtsamer(kvn, d));
                self.k(
                    Wegkern::AchtungVorbereiten,
                    &[w.qr, w.kr, w.vr, at.qg, at.qgs, at.kg, at.kgs, self.tafeln.rsqrt, self.tafeln.cos, self.tafeln.sin, w.qn, kp, vp, kv_aus],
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
                let score_mult = integer_llm_kernels::fixed_point::inv_sqrt_q15(d) as i32;
                match (&at.auswahl, ix) {
                    // ⚑ **Mit Blockauswahl** (2026-12-15): Abfrage und
                    //   Blockschluessel, Wertung, Wahl, Zusammenlegen, dann
                    //   dieselbe Aufmerksamkeit ueber die gewaehlten Positionen.
                    //   Unter der Grenze kehren die Kerne der Auswahl sofort
                    //   zurueck, und die Aufmerksamkeit liest alle.
                    (Some(ip), Some(io)) => {
                        let ganz = |v: i64| i32::try_from(v).map_err(|_| format!("{v} passt nicht in int32"));
                        self.k(
                            Wegkern::IndexVorbereiten,
                            &[w.iq, kv_aus + ausgerichtet(2 * kvn * d * 2) as u64, ip.qg, ip.qgs, ip.kg, ip.kgs, self.tafeln.rsqrt, self.tafeln.cos, self.tafeln.sin, w.iqn, io.ring, io.bloecke, w.pos],
                            &[
                                ip.koepfe as i32,
                                ip.kd as i32,
                                ip.r as i32,
                                i32::from(ip.q_frac),
                                i32::from(ip.k_frac),
                                i32::from(ip.q_out),
                                i32::from(ip.k_out),
                                (m.drehbreite / 2) as i32,
                                i32::from(cfg.rope_frac_bits),
                                m.rsqrt_lut.len() as i32,
                                i32::from(cfg.rsqrt_input_shift),
                                i32::from(cfg.rsqrt_output_frac),
                                integer_llm_kernels::rmsnorm::inv_n_q20(ip.kd) as i32,
                                ganz(m.norm_eps_q40)?,
                            ],
                            ((ip.koepfe + 1) as u32, 1),
                            (FAEDEN, 1),
                        )?;
                        let bloecke_hoechstens = kap / ip.r;
                        self.k(
                            Wegkern::IndexWertung,
                            &[w.iqn, io.bloecke, io.wertung, w.pos],
                            &[ip.koepfe as i32, ip.kd as i32, ip.r as i32, ip.k as i32],
                            (bloecke_hoechstens.div_ceil(FAEDEN as usize / 32).max(1) as u32, 1),
                            (FAEDEN, 1),
                        )?;
                        self.k(Wegkern::IndexWaehlen, &[io.wertung, io.wahl, w.pos], &[ip.r as i32, ip.k as i32], (1, 1), (1024, 1))?;
                        self.k(
                            Wegkern::IndexSammeln,
                            &[io.wahl, kp, vp, io.kc, io.vc, w.pos],
                            &[kvn as i32, d as i32, kap as i32, io.kap2 as i32, ip.r as i32, ip.k as i32],
                            (io.kap2 as u32, 1),
                            (FAEDEN, 1),
                        )?;
                        self.k(
                            Wegkern::AufmerksamkeitWahl,
                            &[w.qn, kp, vp, io.kc, io.vc, self.tafeln.exp, ablage, w.ao, w.pos],
                            &[
                                d as i32,
                                (koepfe / kvn) as i32,
                                d as i32,
                                kap as i32,
                                io.kap2 as i32,
                                score_mult,
                                punkt_schieb,
                                m.exp_lut.len() as i32,
                                i32::from(lut_schieb),
                                i32::from(cfg.prob_frac_bits),
                                ip.r as i32,
                                ip.k as i32,
                            ],
                            (koepfe as u32, 1),
                            (1024, 1),
                        )?;
                    }
                    _ => {
                        self.k(
                            Wegkern::Aufmerksamkeit,
                            &[w.qn, kp, vp, self.tafeln.exp, ablage, w.ao],
                            &[
                                d as i32,
                                (koepfe / kvn) as i32,
                                d as i32,
                                (pos + 1) as i32,
                                kap as i32,
                                score_mult,
                                punkt_schieb,
                                m.exp_lut.len() as i32,
                                i32::from(lut_schieb),
                                i32::from(cfg.prob_frac_bits),
                            ],
                            (koepfe as u32, 1),
                            (1024, 1),
                        )?;
                    }
                }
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
                self.sammel(&at.o)?;
            }
        }
        Ok(())
    }

    /// **Das Gemisch, erster Teil** (Abschnitt A): der geteilte Experte
    /// (haengt nicht von der Wahl ab), Router und Tor, die Wahl. Der Router
    /// schreibt die Auftraege der Experten auf der Karte selbst.
    fn gemisch_a(&self, m: &IntegerModel, plan: &Splan) -> Result<(), String> {
        let w = &self.w;
        let cfg = &m.config;
        let g = &plan.moe;
        self.sammel(&g.rt)?;
        self.k(
            Wegkern::Router,
            &[w.rl, self.tafeln.exp, w.experten, w.gew, g.vorlagen, g.r1.adresse, g.r2.adresse],
            &[
                g.experten as i32,
                g.k as i32,
                m.exp_lut.len() as i32,
                i32::from(g.router_frac.saturating_sub(cfg.exp_input_frac)),
                i32::from(cfg.prob_frac_bits),
                i32::from(g.normieren),
                0,
                1,
            ],
            (1, 1),
            (1024, 1),
        )
    }

    /// **Abschnitt S: der geteilte Experte** (haengt nicht von der Wahl ab;
    /// er rechnet, waehrend der Wirt die Wahl holt).
    fn geteilt(&self, m: &IntegerModel, plan: &Splan) -> Result<(), String> {
        let w = &self.w;
        let g = &plan.moe;
        self.sammel(&g.r1_g)?;
        self.k(Wegkern::SiluProdukt, &[w.gg_s, w.gu_s, g.silu_sk_g, self.tafeln.silu, w.hh_s], &silu_zahlen(m, g.zs, g.zs), gruppen(g.zs), (FAEDEN, 1))?;
        self.sammel(&g.r2_g)
    }

    /// **Der eine Abgleich der Ebene**: Eingang des Gemischs und die Wahl
    /// herunter (wartet auf das Ereignis nach dem Router, sonst auf die ganze
    /// Karte), die Wahl in die Zaehlung.
    fn wahl_holen(&self, m: &IntegerModel, plan: &Splan) -> Result<(Vec<i16>, Vec<u16>), String> {
        let hs = m.hidden_size;
        let g = &plan.moe;
        let mut roh = vec![0u8; ausgerichtet(hs * 2) + 4 * g.k];
        let seit = std::time::Instant::now();
        match self.e_wahl {
            Some(e) => self.karte.ereignis_abwarten(e)?,
            None => self.karte.warten()?,
        }
        self.arbeit_puffer.runter(self.versatz(self.w.wahl), &mut roh)?;
        if zeit_an() {
            buchen(&ZEIT_WAHL, seit);
        }
        let x = i16_aus(&roh[..hs * 2]);
        let basis = ausgerichtet(hs * 2);
        let experten: Vec<u16> = (0..g.k).map(|j| i32::from_le_bytes(roh[basis + 4 * j..basis + 4 * j + 4].try_into().expect("vier Byte")) as u16).collect();
        if let Feedforward::Moe(moe) = &m.layers[plan.ebene].ffn {
            moe.wahl.zaehlen(&experten);
        }
        // Die Wahlspur (`MYL_STROMWEG_WAHLSPUR=<datei>`): je Ebene und Token
        // eine Zeile `ebene e1,e2,...`, dazu beim Bauen `<datei>.da` (die
        // Belegung). Damit laesst sich eine Regel des Tauschs nachspielen,
        // bevor sie gebaut wird. Nur zum Messen.
        if let Ok(pfad) = std::env::var("MYL_STROMWEG_WAHLSPUR") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&pfad) {
                let _ = writeln!(f, "{} {}", plan.ebene, experten.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(","));
            }
        }
        Ok((x, experten))
    }

    /// **Das Gemisch, zweiter Teil** (Abschnitt B): die Experten mit Platz.
    fn gemisch_b(&self, m: &IntegerModel, plan: &Splan) -> Result<(), String> {
        let w = &self.w;
        let g = &plan.moe;
        // Die Tabellen hat eben der Router auf der Karte geschrieben; Adresse,
        // Zahl und Fadengruppen stehen seit dem Bauen.
        self.sammel(&g.r1)?;
        if g.silu_n > 0 {
            self.k(Wegkern::SiluProdukt, &[w.gg, w.gu, g.silu_sk, self.tafeln.silu, w.hh], &silu_zahlen(m, g.silu_n, g.zw), gruppen(g.silu_n), (FAEDEN, 1))?;
        }
        self.sammel(&g.r2)
    }

    /// **Die Experten ohne Platz auf der CPU**, mit derselben Funktion wie
    /// ohne Karte; ihre Ausgaben an ihre Plaetze hinauf (wartet vorher auf
    /// die Experten der Karte).
    fn experten_cpu(&self, m: &IntegerModel, plan: &Splan, x: &[i16], experten: &[u16]) -> Result<(), String> {
        let g = &plan.moe;
        let hs = m.hidden_size;
        let l = &m.layers[plan.ebene];
        let Feedforward::Moe(_) = &l.ffn else {
            return Err("die Ebene hat kein Gemisch".into());
        };
        let fehlen: Vec<(usize, u16)> = {
            let mut st = g.tausch.lock().unwrap_or_else(|e| e.into_inner());
            st.zaehler.schritt(experten);
            experten.iter().enumerate().filter(|(_, &e)| !st.da.get(e as usize).copied().unwrap_or(false)).map(|(j, &e)| (j, e)).collect()
        };
        if zeit_an() {
            GEWAEHLT.fetch_add(experten.len() as u64, std::sync::atomic::Ordering::Relaxed);
            GEFEHLT.fetch_add(fehlen.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        if fehlen.is_empty() {
            return Ok(());
        }
        let seit = std::time::Instant::now();
        let aus = self.cpu_experten(m, plan, x, &fehlen)?;
        if zeit_an() {
            buchen(&ZEIT_CPU, seit);
            let n = fehlen.len().min(JE_ANZAHL.len() - 1);
            JE_ANZAHL[n].0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            JE_ANZAHL[n].1.fetch_add(seit.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        let seit = std::time::Instant::now();
        for ((j, _), a) in fehlen.iter().zip(&aus) {
            self.legen_ohne_warten(self.w.dd + (j * hs * 2) as u64, a)?;
        }
        // Alle Kopien auf der Karte, bevor das Mischen sie liest.
        self.karte.warten()?;
        if zeit_an() {
            buchen(&ZEIT_HOCH, seit);
        }
        Ok(())
    }

    /// Die Experten `fehlen` (Platz, Experte) auf der CPU fuer den Eingang `x`.
    fn cpu_experten(&self, m: &IntegerModel, plan: &Splan, x: &[i16], fehlen: &[(usize, u16)]) -> Result<Vec<Vec<i16>>, String> {
        let cfg = &m.config;
        let hs = m.hidden_size;
        let l = &m.layers[plan.ebene];
        let Feedforward::Moe(moe) = &l.ffn else {
            return Err("die Ebene hat kein Gemisch".into());
        };
        let sc = &l.scales;
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let acc = &vs.ebenen[plan.ebene].gemisch_aus_fracs;
        let skala = integer_llm_kernels::mlp::Expertenskala { gate_out_frac: sc.gate_frac, up_out_frac: sc.up_frac, down_in_frac: sc.down_in_frac };
        let paare: Vec<(integer_llm_kernels::mlp::Expertenteil<'_>, integer_llm_kernels::mlp::Expertenskala)> = fehlen
            .iter()
            .map(|&(_, e)| {
                let ex = &moe.experts[e as usize];
                (
                    integer_llm_kernels::mlp::Expertenteil {
                        gate: ex.gate_proj.matrix(),
                        up: ex.up_proj.matrix(),
                        down: ex.down_proj.matrix(),
                        gate_shifts: &ex.gate_proj.shifts,
                        up_shifts: &ex.up_proj.shifts,
                        down_shifts: &ex.down_proj.shifts,
                        gate_karte: None,
                        up_karte: None,
                        down_karte: None,
                    },
                    skala,
                )
            })
            .collect();
        // ⚑ Feiner verteilt als die Vorgabe: Die CPU gehoert hier dem Weg
        //   (die Karte rechnet derweil), und es zaehlt die Latenz. Ein
        //   fehlender Experte 210 -> 151 us; feiner (100 000) wieder
        //   langsamer. Aendert keine Zahl.
        integer_llm_kernels::linear::arbeit_je_faden_setzen(ARBEIT_JE_FADEN);
        let aus = integer_llm_kernels::mlp::mlp_int_experten_je_skala(
            x,
            &paare,
            hs,
            &m.silu_lut,
            sc.norm_mlp_frac,
            cfg.silu_in_frac,
            cfg.silu_lut_offset,
            cfg.silu_out_frac,
            acc,
            None,
        );
        integer_llm_kernels::linear::arbeit_je_faden_setzen(0);
        Ok(aus)
    }

    /// **Abschnitt C**: alle Experten gemischt nach `w.f`, dann eingespeist
    /// nach `w.x`.
    fn abschnitt_c(&self, m: &IntegerModel, plan: &Splan, stroeme: usize) -> Result<(), String> {
        let w = &self.w;
        let cfg = &m.config;
        let g = &plan.moe;
        self.k(
            Wegkern::Mischen,
            &[w.dd, w.gew, w.sh, w.tr, self.tafeln.sigmoid, w.f],
            &[
                m.hidden_size as i32,
                g.k as i32,
                i32::from(cfg.prob_frac_bits),
                1,
                i32::from(g.tor_frac),
                m.sigmoid_lut.len() as i32,
                i32::from(m.sigmoid_versatz),
                i32::from(m.sigmoid_ein_frac),
                i32::from(m.sigmoid_aus_frac),
            ],
            gruppen(m.hidden_size),
            (FAEDEN, 1),
        )?;
        self.einspeisen(m, &plan.vor_g, (w.x2, plan.mitte_fracs), (w.f, plan.gemisch_aus), plan.ziel, w.x, stroeme)
    }

    /// **Abschnitt A**: Torblock, Mischer, Einspeisen, Torblock vor dem
    /// Gemisch, Router. Mit der Pruefung (`MYL_STROMWEG_PRUEFEN`) jede Stufe
    /// gegen die CPU; zurueck dann, was die Pruefung von C braucht.
    #[allow(clippy::too_many_arguments)]
    fn abschnitt_a(&self, m: &IntegerModel, plan: &Splan, pos: usize, zustand: Option<(u64, u64)>, kv: Option<Kvort>, stroeme: usize, pruefen: bool) -> Result<Pruefdaten, String> {
        let w = &self.w;
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let (i, hs) = (plan.ebene, m.hidden_size);
        let ve = &vs.ebenen[i];
        let mut p = Pruefdaten::default();
        let xa = if pruefen { self.holen(w.x, stroeme * hs)? } else { Vec::new() };
        self.torblock(m, &plan.vor_m, w.x, w.ein, stroeme)?;
        let mut t1 = None;
        if pruefen {
            let (ein_c, tc) = m.torblock(&ve.vor_mischer, &xa);
            vergleich("Torblock vor dem Mischer", i, &self.holen(w.ein, hs)?, &ein_c);
            t1 = tc;
        }
        self.mischer(m, plan, pos, zustand, kv)?;
        self.einspeisen(m, &plan.vor_m, (w.x, plan.x_fracs), (w.mo, plan.mischer_aus), plan.mitte_fracs, w.x2, stroeme)?;
        if pruefen {
            let mo = self.holen(w.mo, hs)?;
            p.x2 = self.holen(w.x2, stroeme * hs)?;
            let c = m.einspeisen(&xa, &ve.vor_mischer.ein_fracs, t1.as_deref().unwrap_or_default(), &mo, &ve.mischer_aus_fracs, &ve.vor_gemisch.ein_fracs);
            vergleich("Einspeisen nach dem Mischer", i, &p.x2, &c);
        }
        self.torblock(m, &plan.vor_g, w.x2, w.n2, stroeme)?;
        if pruefen {
            let (n2_c, tc) = m.torblock(&ve.vor_gemisch, &p.x2);
            p.n2 = self.holen(w.n2, hs)?;
            vergleich("Torblock vor dem Gemisch", i, &p.n2, &n2_c);
            p.t2 = tc.unwrap_or_default();
        }
        self.gemisch_a(m, plan)?;
        Ok(p)
    }

    /// **Die Abschnitte einer Karte als Graphen aufnehmen** (ohne zu rechnen):
    /// je Ebene A (unterbrochen an den Kernen, deren Zahlen die Position
    /// tragen), B und C.
    fn graph_aufnehmen(&self, m: &IntegerModel, pos: usize, zustaende: &[Option<(u64, u64)>], kvs: &[Option<Kvort>], stroeme: usize) -> Result<Option<Vec<Ebenengraph>>, String> {
        let mut ebenen = Vec::with_capacity(self.ebenen.len());
        for (plan, &kv) in self.ebenen.iter().zip(kvs) {
            if !self.karte.aufnahme_beginnen(self.strom)? {
                return Ok(None);
            }
            *self.aufnahme.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
            let r = self.abschnitt_a(m, plan, pos, zustaende[plan.ebene], kv, stroeme, false);
            let letzter = self.karte.aufnahme_beenden(self.strom);
            let mut a = self.aufnahme.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
            r?;
            a.push(Gteil::Ablauf(letzter?));
            let aufnehmen = |f: &dyn Fn() -> Result<(), String>| -> Result<integer_llm_kernels::ressourcen::karten::Weggraph, String> {
                if !self.karte.aufnahme_beginnen(self.strom)? {
                    return Err("die Aufnahme laesst sich nicht fortsetzen".into());
                }
                let r = f();
                let g = self.karte.aufnahme_beenden(self.strom);
                r?;
                g
            };
            let sg = aufnehmen(&|| self.geteilt(m, plan))?;
            let b = aufnehmen(&|| self.gemisch_b(m, plan))?;
            let c = aufnehmen(&|| self.abschnitt_c(m, plan, stroeme))?;
            ebenen.push(Ebenengraph { a, s: sg, b, c });
        }
        Ok(Some(ebenen))
    }
}

/// Was die Pruefung von Abschnitt C braucht.
#[derive(Default)]
struct Pruefdaten {
    x2: Vec<i16>,
    n2: Vec<i16>,
    t2: Vec<i64>,
}

/// Ein Teil eines aufgenommenen Abschnitts: ein Ablauf, oder ein Kern, dessen
/// Zahlen die Position tragen (einzeln gestartet).
enum Gteil {
    Ablauf(integer_llm_kernels::ressourcen::karten::Weggraph),
    Kern { kern: Wegkern, adressen: Vec<u64>, zahlen: Vec<i32>, pos_stelle: usize, plus: usize, gitter: (u32, u32), gruppe: (u32, u32) },
}

/// Die Abschnitte einer Ebene als Graphen.
struct Ebenengraph {
    a: Vec<Gteil>,
    s: integer_llm_kernels::ressourcen::karten::Weggraph,
    b: integer_llm_kernels::ressourcen::karten::Weggraph,
    c: integer_llm_kernels::ressourcen::karten::Weggraph,
}

/// Die Zahlen von `myl_silu_produkt`.
fn silu_zahlen(m: &IntegerModel, n: usize, abschnitt: usize) -> [i32; 6] {
    let cfg = &m.config;
    [n as i32, abschnitt as i32, m.silu_lut.len() as i32, i32::from(cfg.silu_in_frac), i32::from(cfg.silu_lut_offset), i32::from(cfg.silu_out_frac)]
}

fn graph_an() -> bool {
    static AN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AN.get_or_init(|| !std::env::var("MYL_STROMWEG_GRAPH").is_ok_and(|v| v.trim() == "0"))
}

impl Stromweg {
    /// **Ein Token durch alle Ebenen und den Schlussblock**: der gemischte
    /// Eingang des Kopfes, oder `None` ohne jede Aenderung, wenn der Token den
    /// Weg nicht gehen kann (dann rechnet die CPU).
    ///
    /// ⛔️ Scheitert eine Karte mitten im Token, ist der Stand der Zustaende
    /// verloren, und das Programm bricht ab.
    pub fn token(&self, m: &IntegerModel, token: usize, pos: usize, cache: &mut KVCache) -> Option<Vec<i16>> {
        let erste_achtsame = m.layers.iter().find(|l| !l.ist_rekurrent())?.layer_idx;
        if cache.positionen_der_ebene(erste_achtsame) != pos || pos + 1 >= m.cos_lut.len() / (m.drehbreite / 2).max(1) {
            return None;
        }
        if let Err(e) = self.spiegel_bereit(m, cache, pos, pos) {
            static GEMELDET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !GEMELDET.swap(true, std::sync::atomic::Ordering::Relaxed) {
                crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!(
                    "⚠️ Stromweg: der KV-Spiegel fuer {} Positionen passt nicht auf die Karten ({e}); dieser Speicher rechnet auf der CPU",
                    pos + 1
                )));
            }
            return None;
        }
        let zustaende = self.zustaende(m, cache)?;
        let seit = std::time::Instant::now();
        let ein = self.rechnen(m, token, pos, cache, &zustaende).unwrap_or_else(|e| panic!("Stromweg, Position {pos}: {e}"));
        // ⚑ Die Tausche planen; ausgefuehrt werden sie im naechsten Token,
        //   je Karte, waehrend die andere rechnet (eine Karte allein: gleich).
        let seit_t = std::time::Instant::now();
        let geplant = self.tausch_planen();
        if self.teile.len() == 1 {
            self.tausch_ausfuehren(m, 0, &geplant[0]).unwrap_or_else(|e| panic!("Stromweg, Tausch nach Position {pos}: {e}"));
        } else {
            *self.geplant.lock().unwrap_or_else(|e| e.into_inner()) = geplant;
        }
        if zeit_an() {
            buchen(&ZEIT_TAUSCH, seit_t);
        }
        if zeit_an() {
            buchen(&ZEIT_TOKEN, seit);
            zeiten_melden();
        }
        Some(ein)
    }

    /// **Ein Stapel Token im Fliessband ueber zwei Karten** (Vorlauf,
    /// 2026-12-16): Karte 0 rechnet Token `i + 1`, waehrend Karte 1 noch Token
    /// `i` rechnet. Zurueck kommt je Token der Eingang des Kopfes, wie aus
    /// [`Self::token`]; `None` ohne jede Aenderung, wenn der Stapel den Weg
    /// nicht gehen kann (dann Token fuer Token).
    ///
    /// ⚑ **Dieselben Zahlen**: Jede Karte rechnet ihre Ebenen fuer jedes Token
    /// genau wie im Weg Token fuer Token. Was eine Karte fuer das naechste
    /// Token braucht (k, v, Index, Zustand), liegt auf ihr selbst; nur die
    /// Wahrheit der CPU (`aus_eintragen`) traegt der Hauptfaden fuer Karte 1
    /// spaeter nach, in derselben Reihenfolge.
    ///
    /// ⚑ **Keine Tausche im Fliessband**: Ausstehende laufen vorher, solange
    /// beide Karten still sind; die Zaehler laufen weiter.
    ///
    /// ⛔️ Scheitert eine Karte mitten im Stapel, ist der Stand der Zustaende
    /// verloren, und das Programm bricht ab (wie in [`Self::token`]).
    pub fn stapel(&self, m: &IntegerModel, tokens: &[usize], pos0: usize, cache: &mut KVCache) -> Option<Vec<Vec<i16>>> {
        if self.teile.len() != 2 || tokens.len() < 2 || std::env::var("MYL_STROMWEG_FLIESSBAND").is_ok_and(|v| v.trim() == "0") {
            return None;
        }
        let n = tokens.len();
        let erste_achtsame = m.layers.iter().find(|l| !l.ist_rekurrent())?.layer_idx;
        if cache.positionen_der_ebene(erste_achtsame) != pos0 || pos0 + n >= m.cos_lut.len() / (m.drehbreite / 2).max(1) {
            return None;
        }
        // Die N-Gramm-Ebene braucht den Speicher; sie muss auf Karte 0 liegen.
        if self.teile[1].ebenen.iter().any(|p| p.ngramm) {
            return None;
        }
        if let Err(e) = self.spiegel_bereit(m, cache, pos0, pos0 + n - 1) {
            static GEMELDET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !GEMELDET.swap(true, std::sync::atomic::Ordering::Relaxed) {
                crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(format!(
                    "⚠️ Stromweg: der KV-Spiegel fuer {} Positionen passt nicht auf die Karten ({e}); dieser Speicher rechnet auf der CPU",
                    pos0 + n
                )));
            }
            return None;
        }
        let zustaende = self.zustaende(m, cache)?;
        let seit = std::time::Instant::now();
        // ⚑ Gebuendelt ist die Vorgabe (2026-12-16); `MYL_STROMWEG_STAPEL=0`
        //   nimmt das Fliessband Token fuer Token.
        let gebuendelt = if !std::env::var("MYL_STROMWEG_STAPEL").is_ok_and(|v| v.trim() == "0") {
            self.gebuendelt(m, tokens, pos0, cache, &zustaende).unwrap_or_else(|e| panic!("Stromweg gebuendelt ab Position {pos0}: {e}"))
        } else {
            None
        };
        if let Some(eins) = gebuendelt {
            if zeit_an() {
                let z: Vec<String> = GB_ZEIT.iter().map(|a| (a.swap(0, std::sync::atomic::Ordering::Relaxed) / 1_000_000).to_string()).collect();
                eprintln!("Stromweg: {n} Token gebuendelt in {} ms (Schritte {}, Experten {}, davon CPU {}, Warten {}, N-Gramm {}, Wahrheit {} ms)", seit.elapsed().as_millis(), z[0], z[1], z[2], z[3], z[4], z[5]);
            }
            return Some(eins);
        }
        let eins = self.stapel_rechnen(m, tokens, pos0, cache, &zustaende).unwrap_or_else(|e| panic!("Stromweg im Stapel ab Position {pos0}: {e}"));
        if zeit_an() {
            eprintln!("Stromweg: {n} Token im Fliessband in {} ms", seit.elapsed().as_millis());
        }
        Some(eins)
    }

    fn stapel_rechnen(&self, m: &IntegerModel, tokens: &[usize], pos0: usize, cache: &mut KVCache, zustaende: &[Option<(u64, u64)>]) -> Result<Vec<Vec<i16>>, String> {
        let (hs, s_n) = (self.hs, self.stroeme);
        let n = tokens.len();
        // Ausstehende Tausche, solange beide Karten still sind.
        let geplant = std::mem::take(&mut *self.geplant.lock().unwrap_or_else(|e| e.into_inner()));
        for (c, liste) in geplant.iter().enumerate() {
            if !liste.is_empty() {
                self.tausch_ausfuehren(m, c, liste)?;
            }
        }
        let kvs0 = self.kvs_fuer(0, cache)?;
        let kvs1 = self.kvs_fuer(1, cache)?;
        let mut eins: Vec<Option<Vec<i16>>> = vec![None; n];
        std::thread::scope(|sc| -> Result<(), String> {
            let (hin, von_karte0) = std::sync::mpsc::sync_channel::<(usize, Vec<i16>)>(2);
            let (zurueck, von_karte1) = std::sync::mpsc::channel::<(usize, Option<Vec<u8>>, Vec<i16>)>();
            let kvs1 = &kvs1;
            let zweite = sc.spawn(move || -> Result<u128, String> {
                let t = &self.teile[1];
                let schluss = t.schluss.as_ref().ok_or("ohne Schlusstorblock")?;
                let mut beschaeftigt = 0u128;
                for (i, x) in von_karte0 {
                    let seit = std::time::Instant::now();
                    t.legen(t.w.x, &x)?;
                    self.karte_rechnen(m, 1, tokens[i], pos0 + i, zustaende, kvs1, None)?;
                    t.torblock(m, schluss, t.w.x, t.w.ein, s_n)?;
                    let ein = t.holen(t.w.ein, hs)?;
                    let roh = self.aus_holen(1)?;
                    beschaeftigt += seit.elapsed().as_micros();
                    if zurueck.send((i, roh, ein)).is_err() {
                        break;
                    }
                }
                Ok(beschaeftigt)
            });
            let mut eintragen = |cache: &mut KVCache, (i, roh, ein): (usize, Option<Vec<u8>>, Vec<i16>)| -> Result<(), String> {
                if let Some(roh) = roh {
                    self.aus_eintragen(m, 1, &roh, pos0 + i, cache)?;
                }
                eins[i] = Some(ein);
                Ok(())
            };
            let mut zeiten = [0u128; 3];
            let erste = (|| -> Result<(), String> {
                let t = &self.teile[0];
                for (i, &token) in tokens.iter().enumerate() {
                    let seit = std::time::Instant::now();
                    let x = self.einbetten(m, token)?;
                    t.legen(t.w.x, &x)?;
                    self.karte_rechnen(m, 0, token, pos0 + i, zustaende, &kvs0, Some(&mut *cache))?;
                    let x = t.holen(t.w.x, s_n * hs)?;
                    zeiten[0] += seit.elapsed().as_micros();
                    let seit = std::time::Instant::now();
                    if let Some(roh) = self.aus_holen(0)? {
                        self.aus_eintragen(m, 0, &roh, pos0 + i, cache)?;
                    }
                    zeiten[1] += seit.elapsed().as_micros();
                    let seit = std::time::Instant::now();
                    if hin.send((i, x)).is_err() {
                        return Err("die zweite Karte rechnet nicht mehr".into());
                    }
                    zeiten[2] += seit.elapsed().as_micros();
                    while let Ok(b) = von_karte1.try_recv() {
                        eintragen(cache, b)?;
                    }
                }
                Ok(())
            })();
            drop(hin);
            let r2 = zweite.join().map_err(|_| "der Faden der zweiten Karte ist abgestuerzt".to_string())?;
            while let Ok(b) = von_karte1.try_recv() {
                eintragen(cache, b)?;
            }
            if zeit_an() {
                let je = |us: u128| crate::verteilung::dezimal((us / n as u128) as u64, 1000, 2);
                eprintln!(
                    "Stromweg im Fliessband je Token: Karte 0 {} ms, Eintragen 0 {} ms, Warten auf Karte 1 {} ms; Karte 1 {} ms",
                    je(zeiten[0]),
                    je(zeiten[1]),
                    je(zeiten[2]),
                    r2.as_ref().map_or("?".to_string(), |&b| je(b))
                );
            }
            erste.and(r2.map(|_| ()))
        })?;
        self.spiegelstand_setzen(m, cache, pos0 + n);
        let eins: Vec<Vec<i16>> = eins.into_iter().collect::<Option<_>>().ok_or("ein Token fehlt im Stapel")?;
        // ⚑ Die Tausche wieder planen, fuer den naechsten Token.
        *self.geplant.lock().unwrap_or_else(|e| e.into_inner()) = self.tausch_planen();
        Ok(eins)
    }

    /// Wie viele Positionen der Spiegel auf den Karten hoechstens fasst.
    pub fn kontext_auf_karten(&self) -> usize {
        self.kap_hoechstens
    }

    /// Je rekurrenter Ebene die Adressen von Zustand und Fenster auf ihrer
    /// Karte.
    fn zustaende(&self, m: &IntegerModel, cache: &mut KVCache) -> Option<Vec<Option<(u64, u64)>>> {
        let ms = m.zustandsmasse.as_ref()?;
        let rekurrent: Vec<bool> = m.layers.iter().map(|l| l.ist_rekurrent()).collect();
        let speicher = cache.zustand_bereit(&rekurrent, ms.wert_koepfe, ms.schluessel_dim, ms.wert_dim, ms.kanaele);
        let mut aus = vec![None; m.layers.len()];
        for (i, l) in m.layers.iter().enumerate() {
            if !l.ist_rekurrent() {
                continue;
            }
            let (c, nr) = self.ort[i];
            let Mplan::Zustand(z) = &self.teile[c].ebenen[nr].misch else {
                return None;
            };
            let teile = [(self.teile[c].karte, 0usize, z.wk, z.bereiche.clone())];
            aus[i] = Some(speicher.wegzustand_teile(l.layer_idx, &teile)?[0]);
        }
        Some(aus)
    }

    /// Der Zustand eines Tokens nach der Einbettung, wie `vierstrom_durch_mit`.
    fn einbetten(&self, m: &IntegerModel, token: usize) -> Result<Vec<i16>, String> {
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let erste = vs.eingang(0);
        let emb = m.embedding_table.row(token);
        let emb_shift = m.embedding_table.shifts[token];
        Ok((0..self.stroeme * self.hs)
            .map(|c| integer_llm_kernels::fixed_point::clamp_i16(integer_llm_kernels::fixed_point::rescale(i32::from(emb[c % self.hs]), emb_shift, erste[c])))
            .collect())
    }

    /// Die Adressen des Spiegels je Ebene der Karte `c`.
    fn kvs_fuer(&self, c: usize, cache: &KVCache) -> Result<Vec<Option<Kvort>>, String> {
        let t = &self.teile[c];
        let kvs: Vec<Option<Kvort>> = {
            let spiegel = cache.stromspiegel.as_ref().ok_or("ohne Spiegel")?;
            let (_, ks, vs_p, ablage) = &spiegel.teile[c];
            t.ebenen
                .iter()
                .map(|plan| match &plan.misch {
                    Mplan::Achtsamkeit(at) => Some(Kvort {
                        k: ks[at.platz].adresse(0),
                        v: vs_p[at.platz].adresse(0),
                        ablage: ablage.adresse(0),
                        kap: spiegel.kap,
                        ix: match (&spiegel.index[c], &at.auswahl) {
                            (Some(is), Some(_)) => Some(Ixort {
                                ring: is.ring[at.platz].adresse(0),
                                bloecke: is.bloecke[at.platz].adresse(0),
                                wertung: is.wertung.adresse(0),
                                wahl: is.wahl.adresse(0),
                                kc: is.kc.adresse(0),
                                vc: is.vc.adresse(0),
                                kap2: is.kap2,
                            }),
                            _ => None,
                        },
                    }),
                    Mplan::Zustand(_) => None,
                })
                .collect()
        };
        Ok(kvs)
    }

    /// **Die Ebenen der Karte `c` fuer ein Token**; der Zustand liegt schon
    /// in `w.x`. Die N-Gramm-Ebene braucht den Speicher (`ngramm`).
    #[allow(clippy::too_many_arguments)]
    fn karte_rechnen(
        &self,
        m: &IntegerModel,
        c: usize,
        token: usize,
        pos: usize,
        zustaende: &[Option<(u64, u64)>],
        kvs: &[Option<Kvort>],
        mut ngramm: Option<&mut KVCache>,
    ) -> Result<(), String> {
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let (hs, s_n) = (self.hs, self.stroeme);
        let t = &self.teile[c];
        // ⚑ Die Position, aus der die Kerne der Blockauswahl lesen.
        t.karte.warten()?;
        t.arbeit_puffer.hoch(t.versatz(t.w.pos), &(i32::try_from(pos).map_err(|_| "Position zu gross".to_string())?).to_le_bytes())?;
        t.karte.warten()?;
        let pruefen = pruefen_an();
        // ⚑ Die Abschnitte als Graphen (ohne Pruefung), aufgenommen beim
        //   ersten Token und neu, wenn sich eine Adresse aendert (Zustand,
        //   Spiegel).
        let mut graph = t.graph.lock().unwrap_or_else(|e| e.into_inner());
        if !pruefen && graph_an() {
            let schluessel: Vec<u64> = t
                .ebenen
                .iter()
                .zip(kvs)
                .flat_map(|(plan, kv)| {
                    let z = zustaende[plan.ebene].map_or([0, 0], |(a, b)| [a, b]);
                    let k = kv.map_or([0; 11], |o| {
                        let i = o.ix.map_or([0; 7], |x| [x.ring, x.bloecke, x.wertung, x.wahl, x.kc, x.vc, x.kap2 as u64]);
                        [o.k, o.v, o.ablage, o.kap as u64, i[0], i[1], i[2], i[3], i[4], i[5], i[6]]
                    });
                    z.into_iter().chain(k)
                })
                .collect();
            if graph.as_ref().is_some_and(|(s, _)| *s != schluessel) {
                *graph = None;
            }
            if graph.is_none() {
                let seit = std::time::Instant::now();
                match t.graph_aufnehmen(m, pos, zustaende, kvs, s_n)? {
                    Some(g) => {
                        if zeit_an() {
                            eprintln!("Stromweg: Karte {c} als Ablauf aufgenommen ({} Ebenen, {} ms)", g.len(), crate::verteilung::dezimal(seit.elapsed().as_micros() as u64, 1000, 1));
                        }
                        *graph = Some((schluessel, g));
                    }
                    None => {
                        static GEMELDET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                        if !GEMELDET.swap(true, std::sync::atomic::Ordering::Relaxed) {
                            crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Warnung(
                                "⚠️ Stromweg: die Karte nimmt keine Ablaeufe auf; jeder Kern startet einzeln".to_string(),
                            ));
                        }
                    }
                }
            }
        } else {
            *graph = None;
        }
        for (nr, (plan, &kv)) in t.ebenen.iter().zip(kvs).enumerate() {
            let i = plan.ebene;
            if plan.ngramm {
                // Die N-Gramm-Einbettung rechnet die CPU (ihr Zustand
                // gehoert dem Speicher dort).
                let ne = vs.ebenen[i].ngramm.as_ref().ok_or("N-Gramm fehlt")?;
                let xa = t.holen(t.w.x, s_n * hs)?;
                let cache = ngramm.as_deref_mut().ok_or("die N-Gramm-Ebene braucht den Speicher")?;
            let neu = m.ngramm_addieren(ne, i, &xa, token, cache, &vs.ebenen[i].vor_mischer.ein_fracs);
                t.legen(t.w.x, &neu)?;
            }
            let eg = graph.as_ref().map(|(_, g)| &g[nr]);
            let p = match eg {
                Some(eg) => {
                    for teil in &eg.a {
                        match teil {
                            Gteil::Ablauf(g) => g.starten(t.strom)?,
                            Gteil::Kern { kern, adressen, zahlen, pos_stelle, plus, gitter, gruppe } => {
                                let mut z = zahlen.clone();
                                z[*pos_stelle] = i32::try_from(pos + plus).map_err(|_| "Position zu gross".to_string())?;
                                t.k(*kern, adressen, &z, *gitter, *gruppe)?;
                            }
                        }
                    }
                    Pruefdaten::default()
                }
                None => t.abschnitt_a(m, plan, pos, zustaende[i], kv, s_n, pruefen)?,
            };
            // ⚑ Das Ereignis nach dem Router, dann der geteilte
            //   Experte; der Wirt wartet nur bis zum Router.
            if let Some(e) = t.e_wahl {
                t.karte.ereignis_setzen(e, t.strom)?;
            }
            match eg {
                Some(eg) => eg.s.starten(t.strom)?,
                None => t.geteilt(m, plan)?,
            }
            // ⚑ **Die Experten der Karte vor dem Abholen der Wahl** (2026-12-16):
            //   Ihre Tabellen schreibt der Router auf der Karte; sie brauchen den
            //   Wirt nicht. Vorher stand die Karte je Ebene still, bis der Wirt
            //   die Wahl geholt und b gestartet hatte.
            match eg {
                Some(eg) => eg.b.starten(t.strom)?,
                None => t.gemisch_b(m, plan)?,
            }
            let (x_g, experten) = t.wahl_holen(m, plan)?;
            t.experten_cpu(m, plan, &x_g, &experten)?;
            match eg {
                Some(eg) => eg.c.starten(t.strom)?,
                None => t.abschnitt_c(m, plan, s_n)?,
            }
            if pruefen {
                let ve = &vs.ebenen[i];
                let l = &m.layers[i];
                if let Feedforward::Moe(moe) = &l.ffn {
                    let f_c = m.moe_vorwaerts(moe, &p.n2, &l.scales, &m.config, &ve.gemisch_aus_fracs, None, i, None);
                    vergleich("Gemisch", i, &t.holen(t.w.f, hs)?, &f_c);
                }
                let f = t.holen(t.w.f, hs)?;
                let c = m.einspeisen(&p.x2, &ve.vor_gemisch.ein_fracs, &p.t2, &f, &ve.gemisch_aus_fracs, vs.eingang(i + 1));
                vergleich("Einspeisen nach dem Gemisch", i, &t.holen(t.w.x, s_n * hs)?, &c);
            }
        }
        drop(graph);
        Ok(())
    }

    fn rechnen(&self, m: &IntegerModel, token: usize, pos: usize, cache: &mut KVCache, zustaende: &[Option<(u64, u64)>]) -> Result<Vec<i16>, String> {
        let (hs, s_n) = (self.hs, self.stroeme);
        let mut x = self.einbetten(m, token)?;
        for (c, t) in self.teile.iter().enumerate() {
            // ⚑ Die geplanten Tausche der anderen Karte laufen in einem
            //   eigenen Faden, waehrend diese Karte rechnet.
            let andere = (self.teile.len() == 2).then_some(1 - c);
            let liste: Vec<(usize, usize, usize)> = match andere {
                Some(a) => self.geplant.lock().unwrap_or_else(|e| e.into_inner()).get_mut(a).map(std::mem::take).unwrap_or_default(),
                None => Vec::new(),
            };
            std::thread::scope(|sc| -> Result<(), String> {
                let helfer = match andere {
                    Some(a) if !liste.is_empty() => {
                        let liste = &liste;
                        Some(sc.spawn(move || {
                            let seit = std::time::Instant::now();
                            let r = self.tausch_ausfuehren(m, a, liste);
                            if zeit_an() {
                                buchen(&ZEIT_TAUSCH_NEBEN, seit);
                            }
                            r
                        }))
                    }
                    _ => None,
                };
                let r = (|| -> Result<(), String> {
                    if c > 0 {
                        x = self.teile[c - 1].holen(self.teile[c - 1].w.x, s_n * hs)?;
                    }
                    t.legen(t.w.x, &x)?;
                    // Die Adressen des Spiegels je Ebene (der Cache aendert sich in
                    // der N-Gramm-Ebene).
                    let kvs = self.kvs_fuer(c, cache)?;
                    self.karte_rechnen(m, c, token, pos, zustaende, &kvs, Some(&mut *cache))
                })();
                if let Some(h) = helfer {
                    h.join().map_err(|_| "der Tauschfaden ist abgestuerzt".to_string())??;
                }
                r
            })?;
        }
        let letzte = self.teile.last().ok_or("ohne Karte")?;
        let schluss = letzte.schluss.as_ref().ok_or("ohne Schlusstorblock")?;
        letzte.torblock(m, schluss, letzte.w.x, letzte.w.ein, s_n)?;
        let ein = letzte.holen(letzte.w.ein, hs)?;
        self.nachziehen(m, cache, pos)?;
        Ok(ein)
    }

    /// **Tauscht Experten** (nach dem Token, die Karten sind still): je Ebene
    /// der heisseste fehlende gegen den kaeltesten liegenden (Hysterese), ueber
    /// alle Ebenen die mit dem groessten Abstand zuerst, hoechstens
    /// [`TAUSCH_JE_TOKEN`]. Der kalte verliert zuerst seine Vorlage, dann
    /// kommen die Gewichte des heissen in seinen Platz, dann bekommt der heisse
    /// die Vorlage; der Router liest die Tabelle erst beim naechsten Token.
    fn tausch_planen(&self) -> Vec<Vec<(usize, usize, usize)>> {
        // ⚑ Mit zwei Karten tauscht ein eigener Faden, waehrend die andere
        //   rechnet (16 kosten dort nichts); eine Karte allein tauscht im
        //   Token selbst, also weniger.
        let vorgabe = if self.teile.len() >= 2 { TAUSCH_JE_TOKEN } else { TAUSCH_ALLEIN };
        let n = std::env::var("MYL_STROMWEG_TAUSCH").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(vorgabe);
        let mut geplant = vec![Vec::new(); self.teile.len()];
        if n == 0 {
            return geplant;
        }
        // (Abstand, Karte, Ebene in der Karte, heiss, kalt)
        let mut kandidaten: Vec<(u64, usize, usize, usize, usize)> = Vec::new();
        for (c, t) in self.teile.iter().enumerate() {
            for (nr, plan) in t.ebenen.iter().enumerate() {
                let st = plan.moe.tausch.lock().unwrap_or_else(|e| e.into_inner());
                for tw in crate::verteilung::tausche(&st.zaehler.c, &st.da, TAUSCH_HYSTERESE, n) {
                    kandidaten.push((st.zaehler.c[tw.heiss] - st.zaehler.c[tw.kalt], c, nr, tw.heiss, tw.kalt));
                }
            }
        }
        // Deterministisch: groesster Abstand zuerst, dann nach Ort.
        kandidaten.sort_by(|a, b| b.0.cmp(&a.0).then((a.1, a.2, a.3).cmp(&(b.1, b.2, b.3))));
        for &(_, c, nr, heiss, kalt) in kandidaten.iter().take(n) {
            geplant[c].push((nr, heiss, kalt));
        }
        geplant
    }

    /// **Fuehrt die geplanten Tausche einer Karte aus.** ⚠️ Nur, waehrend
    /// diese Karte nicht rechnet (Ende des Tokens, oder die andere Karte ist
    /// an der Reihe): Der kalte verliert zuerst seine Vorlage, dann kommen die
    /// Gewichte des heissen in seinen Platz, dann bekommt er die Vorlage.
    fn tausch_ausfuehren(&self, m: &IntegerModel, c: usize, liste: &[(usize, usize, usize)]) -> Result<(), String> {
        for &(nr, heiss, kalt) in liste {
            let t = &self.teile[c];
            let plan = &t.ebenen[nr];
            let g = &plan.moe;
            let Feedforward::Moe(moe) = &m.layers[plan.ebene].ffn else { continue };
            let mut st = g.tausch.lock().unwrap_or_else(|e| e.into_inner());
            if !st.da[kalt] || st.da[heiss] {
                continue;
            }
            let Some(p) = st.platz[kalt] else { continue };
            let puffer = &t._statisch[g.vorlagen_puffer];
            let schreiben = |e: usize, v: &[Wegauftrag; 3]| -> Result<(), String> {
                let mut b = vec![0u8; 3 * Wegauftrag::BYTES];
                for (a, ziel) in v.iter().zip(b.as_chunks_mut::<{ Wegauftrag::BYTES }>().0) {
                    a.schreiben(ziel);
                }
                puffer.hoch(g.vorlagen_versatz + 3 * e * Wegauftrag::BYTES, &b)
            };
            // 1. Der kalte verliert seine Vorlage.
            let mut leer = g.muster_je[kalt];
            for v in &mut leer {
                v.zeilen = 0;
            }
            schreiben(kalt, &leer)?;
            // 2. Die Gewichte des heissen in den Platz.
            let ex = &moe.experts[heiss];
            for (dm, q) in st.plaetze[p].iter().zip([&ex.gate_proj, &ex.up_proj, &ex.down_proj]) {
                let w = match q.matrix() {
                    integer_llm_kernels::linear::Gewichtsmatrix::Int8(w) => integer_llm_kernels::ressourcen::karten::Gewichte::Int8(w),
                    integer_llm_kernels::linear::Gewichtsmatrix::Vierbit(v) => integer_llm_kernels::ressourcen::karten::Gewichte::Vierbit { codes: v.codes(), gitter: v.gitter() },
                    integer_llm_kernels::linear::Gewichtsmatrix::Ternaer(_) => return Err("ternaere Experten tauscht der Weg nicht".into()),
                };
                dm.ueberschreiben(w, q.shifts.len(), q.cols())?;
            }
            // 3. Der heisse bekommt die Vorlage des Platzes.
            let mut voll = g.muster_je[heiss];
            for (v, dm) in voll.iter_mut().zip(&st.plaetze[p]) {
                let a = dm.wegauftrag();
                v.w = a.w;
                v.hilf = a.hilf;
            }
            schreiben(heiss, &voll)?;
            st.da[kalt] = false;
            st.da[heiss] = true;
            st.platz[kalt] = None;
            st.platz[heiss] = Some(p);
        }
        // Alle Kopien auf der Karte, bevor sie wieder rechnet (siehe `legen`).
        if !liste.is_empty() {
            self.teile[c].karte.warten()?;
        }
        Ok(())
    }

    /// Nach dem Token: K, V und den Indexschluessel jeder achtsamen Ebene in
    /// den Speicher der CPU.
    fn nachziehen(&self, m: &IntegerModel, cache: &mut KVCache, pos: usize) -> Result<(), String> {
        for c in 0..self.teile.len() {
            if let Some(roh) = self.aus_holen(c)? {
                self.aus_eintragen(m, c, &roh, pos, cache)?;
            }
        }
        self.spiegelstand_setzen(m, cache, pos + 1);
        Ok(())
    }

    /// Das Abholbereich der Karte `c` nach einem Token (k, v und der rohe
    /// Indexschluessel je achtsamer Ebene), oder `None` ohne achtsame Ebene.
    fn aus_holen(&self, c: usize) -> Result<Option<Vec<u8>>, String> {
        let t = &self.teile[c];
        if t.achtsame == 0 {
            return Ok(None);
        }
        let mut roh = vec![0u8; t.achtsame * Self::aus_je_achtsamer(self.kvn, self.d)];
        t.karte.warten()?;
        t.aus_puffer.runter(0, &mut roh)?;
        Ok(Some(roh))
    }

    /// Traegt das Abgeholte der Karte `c` fuer Position `pos` in den Speicher
    /// der CPU ein (dort die Wahrheit) und schreibt den Index fort.
    fn aus_eintragen(&self, m: &IntegerModel, c: usize, roh: &[u8], pos: usize, cache: &mut KVCache) -> Result<(), String> {
        let (kvn, d) = (self.kvn, self.d);
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let je = Self::aus_je_achtsamer(kvn, d);
        for plan in &self.teile[c].ebenen {
            let Mplan::Achtsamkeit(at) = &plan.misch else { continue };
            let basis = at.platz * je;
            let werte = i16_aus(&roh[basis..basis + 2 * kvn * d * 2]);
            for h in 0..kvn {
                cache.write(plan.ebene, h, pos, &werte[h * d..(h + 1) * d], &werte[(kvn + h) * d..(kvn + h + 1) * d]);
            }
            if let Some(ba) = &vs.ebenen[plan.ebene].blockauswahl {
                let a = basis + ausgerichtet(2 * kvn * d * 2);
                let k = i16_aus(&roh[a..a + ba.kopf_dim * 2]);
                m.blockindex_fortschreiben(ba, plan.ebene, &k, pos, cache);
            }
        }
        Ok(())
    }

    /// Der Spiegel gilt fuer `laenge` Positionen. Den Blockschluessel eines
    /// eben vollen Blocks hat die Karte selbst gebildet
    /// (`myl_index_vorbereiten`), dieselbe Zahl wie die CPU.
    fn spiegelstand_setzen(&self, m: &IntegerModel, cache: &mut KVCache, laenge: usize) {
        let bloecke = m
            .vierstrom
            .as_deref()
            .and_then(|vs| vs.ebenen.iter().enumerate().find_map(|(i, e)| e.blockauswahl.as_ref().map(|_| cache.index_bloecke(i))));
        if let Some(s) = cache.stromspiegel.as_mut() {
            s.gespiegelt = laenge;
            if let Some(b) = bloecke {
                s.bloecke_gespiegelt = b;
            }
        }
    }

    /// Bringt den Spiegel auf die `pos` Positionen der CPU, mit Platz fuer
    /// mindestens `bis + 1` (`bis >= pos`).
    fn spiegel_bereit(&self, m: &IntegerModel, cache: &mut KVCache, pos: usize, bis: usize) -> Result<(), String> {
        let (kvn, d) = (self.kvn, self.d);
        let noetig = bis.max(pos) + 1;
        let passt = cache.stromspiegel.as_ref().is_some_and(|s| {
            s.kap >= noetig && s.teile.len() == self.teile.len() && s.teile.iter().zip(&self.teile).all(|(a, b)| a.0.gleich(&b.karte))
        });
        if !passt {
            cache.stromspiegel = None;
            // ⚑ **Er waechst nach Bedarf**, der Platz dafuer ist beim Bauen
            //   eingeplant (`kap_hoechstens`). 📌 Gleich in voller Groesse
            //   angelegt passten zwei Speicher nicht mehr nebeneinander (der
            //   zweite Durchlauf von `bench_probe` rechnete auf der CPU).
            // ⛔️ **Nie ueber den eingeplanten Platz, solange der Bedarf darin
            //   liegt**: Nahe am vollen Arbeitskontext wollte der Zuschlag von
            //   einem Viertel ueber den eingeplanten Platz hinaus, und der
            //   Spiegel passte nicht mehr (die CPU rechnete weiter).
            let gewuenscht = Self::kap_fuer(m, noetig + noetig / 4);
            let kap = if noetig <= self.kap_hoechstens { gewuenscht.min(self.kap_hoechstens) } else { gewuenscht }.max(noetig);
            let bytes = kvn * kap * d * 2;
            let mut teile = Vec::with_capacity(self.teile.len());
            for t in &self.teile {
                let mut k = Vec::with_capacity(t.achtsame);
                let mut v = Vec::with_capacity(t.achtsame);
                for _ in 0..t.achtsame {
                    k.push(t.karte.puffer(bytes)?);
                    v.push(t.karte.puffer(bytes)?);
                }
                let ablage = t.karte.puffer(m.num_heads * kap * 4)?;
                teile.push((t.karte, k, v, ablage));
            }
            // Der Spiegel der Blockauswahl: nur fuer die Ebenen, die sie haben.
            let mut index = Vec::with_capacity(self.teile.len());
            for t in &self.teile {
                let masse = t.ebenen.iter().find_map(|pl| match &pl.misch {
                    Mplan::Achtsamkeit(at) => at.auswahl.as_ref().map(|ip| (ip.r, ip.kd, ip.k)),
                    Mplan::Zustand(_) => None,
                });
                index.push(match masse {
                    Some((r, kd, k)) => {
                        let kap2 = (k + 1) * r;
                        let mut bloecke = Vec::with_capacity(t.achtsame);
                        let mut ring = Vec::with_capacity(t.achtsame);
                        for _ in 0..t.achtsame {
                            bloecke.push(t.karte.puffer((kap / r).max(1) * kd * 2)?);
                            ring.push(t.karte.puffer(r * kd * 2)?);
                        }
                        Some(Indexspiegel {
                            bloecke,
                            ring,
                            wertung: t.karte.puffer((kap / r).max(1) * 8)?,
                            wahl: t.karte.puffer(kap2 * 4)?,
                            kc: t.karte.puffer(kvn * kap2 * d * 2)?,
                            vc: t.karte.puffer(kvn * kap2 * d * 2)?,
                            kap2,
                        })
                    }
                    None => None,
                });
            }
            cache.stromspiegel = Some(Stromspiegel { teile, index, kap, gespiegelt: 0, bloecke_gespiegelt: 0, ring_gueltig: false });
        }
        let s = cache.stromspiegel.as_ref().expect("eben angelegt");
        let vorher = s.gespiegelt;
        if s.gespiegelt < pos {
            let von = s.gespiegelt;
            for (c, t) in self.teile.iter().enumerate() {
                for plan in &t.ebenen {
                    let Mplan::Achtsamkeit(at) = &plan.misch else { continue };
                    for h in 0..kvn {
                        let (ks, vs) = cache.lesen(plan.ebene, h, pos - 1);
                        let kk: Vec<u8> = ks[von * d..pos * d].iter().flat_map(|x| x.to_le_bytes()).collect();
                        let vv: Vec<u8> = vs[von * d..pos * d].iter().flat_map(|x| x.to_le_bytes()).collect();
                        let versatz = (h * s.kap + von) * d * 2;
                        s.teile[c].1[at.platz].hoch(versatz, &kk)?;
                        s.teile[c].2[at.platz].hoch(versatz, &vv)?;
                    }
                }
            }
            cache.stromspiegel.as_mut().expect("da").gespiegelt = pos;
        }
        // ⚑ **Der Index nach**: die Blockschluessel, die die CPU seither
        //   gebildet hat, und der Ring mit den rohen Schluesseln des
        //   angebrochenen Blocks (die Karte legt nur ihre eigenen hinein).
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        // Nach dem Kuerzen stehen auf den Karten Blockschluessel, die zur
        // alten Folge gehoeren: Der Stand ist hoechstens der der CPU.
        if let Some(fertig) = vs.ebenen.iter().enumerate().find_map(|(i, e)| e.blockauswahl.as_ref().map(|_| cache.index_bloecke(i))) {
            let s = cache.stromspiegel.as_mut().expect("da");
            s.bloecke_gespiegelt = s.bloecke_gespiegelt.min(fertig);
        }
        let s = cache.stromspiegel.as_ref().expect("da");
        let ring_nachholen = vorher < pos || !s.ring_gueltig;
        let mut neu_bloecke = None;
        for (c, t) in self.teile.iter().enumerate() {
            let Some(is) = &s.index[c] else { continue };
            for plan in &t.ebenen {
                let (Mplan::Achtsamkeit(at), Some(ba)) = (&plan.misch, vs.ebenen[plan.ebene].blockauswahl.as_ref()) else { continue };
                let (r, kd) = (ba.verdichtung, ba.kopf_dim);
                let fertig = cache.index_bloecke(plan.ebene);
                if fertig > s.bloecke_gespiegelt {
                    let b: Vec<u8> = (s.bloecke_gespiegelt..fertig).flat_map(|i| b16(cache.index_block(plan.ebene, i))).collect();
                    is.bloecke[at.platz].hoch(s.bloecke_gespiegelt * kd * 2, &b)?;
                    neu_bloecke = Some(fertig);
                }
                if ring_nachholen {
                    for p in (pos / r) * r..pos {
                        is.ring[at.platz].hoch((p % r) * kd * 2, &b16(cache.index_roh(plan.ebene, p)))?;
                    }
                }
            }
            t.karte.warten()?;
        }
        let s = cache.stromspiegel.as_mut().expect("da");
        if let Some(b) = neu_bloecke {
            s.bloecke_gespiegelt = b;
        }
        s.ring_gueltig = true;
        Ok(())
    }
}

/// Ein Schritt, im gebuendelten Vorlauf aufgenommen (`Steil::sammler`).
enum Srec {
    Kern { kern: Wegkern, adressen: Vec<u64>, zahlen: Vec<i32>, gitter: (u32, u32), gruppe: (u32, u32) },
    Sammel(Tafel),
}

/// Zeiten des gebuendelten Vorlaufs (nur mit `MYL_STROMWEG_ZEIT=1`): Schritte,
/// Experten, CPU-Experten, Warten, N-Gramm, Wahrheit der CPU, in Nanosekunden.
static GB_ZEIT: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

/// Ein Stueck nach einer Karte: je Token der Zustand (oder der Eingang des
/// Kopfes) und der Abholbereich fuer die Wahrheit der CPU.
type Sergebnis = (Vec<Vec<i16>>, Vec<Vec<u8>>);

/// Token je Stueck des gebuendelten Vorlaufs.
const SSTAPEL: usize = 2048;
/// Tabellen und Listen der Stapelstarts einer Ebene.
const SLISTEN_BYTES: usize = 16 << 20;
/// Die zerlegten Eingaben der Tensor Cores.
const SX_ZERLEGT_BYTES: usize = 16 << 20;
/// Was je Karte frei bleiben soll (Treiber, Spiegelwachstum).
const SRESERVE_BYTES: usize = 384 << 20;

/// Je Karte die Bereiche des gebuendelten Vorlaufs.
struct Sstapel {
    /// Je Token ein Arbeitsbereich im Aufbau von `Steil::arbeit_puffer`.
    arbeit: Wegpuffer,
    /// Je Token ein Abholbereich im Aufbau von `Steil::aus_puffer`.
    aus: Wegpuffer,
    listen: Wegpuffer,
    x_zerlegt: Wegpuffer,
    wirt: std::sync::Mutex<Option<integer_llm_kernels::ressourcen::karten::Wirtspuffer>>,
    /// Eingesammelte Werte aller Token (Wahl, Ausgaben), zusammenhaengend.
    sammel: Wegpuffer,
}

/// Wo die Token eines Stuecks liegen: die Bereiche des Dekodierens und je
/// Token der Abstand zu seinen Bereichen im Stapel.
struct Slage {
    arbeit: std::ops::Range<u64>,
    aus: std::ops::Range<u64>,
    da: Vec<u64>,
    du: Vec<u64>,
}

impl Slage {
    /// Eine Adresse des Dekodierens fuer Token `i`.
    fn fuer(&self, a: u64, i: usize) -> u64 {
        if self.arbeit.contains(&a) {
            a.wrapping_add(self.da[i])
        } else if self.aus.contains(&a) {
            a.wrapping_add(self.du[i])
        } else {
            a
        }
    }
}

impl Stromweg {
    /// **Der gebuendelte Vorlauf** (2026-12-16, `MYL_STROMWEG_STAPEL=1`): je
    /// Stueck zu [`SSTAPEL`] Token jede Karte durch ihre Ebenen fuer alle Token
    /// zugleich. Je Ebene werden die Schritte eines Tokens aufgenommen
    /// (`Steil::sammler`) und fuer alle gerechnet: jede Tabelle einmal im
    /// Stapel (die Zeilen einmal gelesen, auf den Tensor Cores), Folgen von
    /// Kernen Token fuer Token (Zustand, Ring und Wahl der Blockauswahl, Router
    /// der Reihe nach), die Experten je Experte ueber alle Token gesammelt, die
    /// fehlenden auf der CPU.
    ///
    /// ⚑ **Dieselben Zahlen**: Jeder Kern rechnet fuer jedes Token mit
    /// denselben Eingaben wie im Weg Token fuer Token; geaendert ist nur, was
    /// zugleich laeuft. Was ein Token vom vorigen braucht (KV, Index,
    /// Zustand), schreibt dieser in einem Kern derselben Folge vorher.
    fn gebuendelt(&self, m: &IntegerModel, tokens: &[usize], pos0: usize, cache: &mut KVCache, zustaende: &[Option<(u64, u64)>]) -> Result<Option<Vec<Vec<i16>>>, String> {
        // ⚑ **Die Stueckgroesse nach dem freien Speicher** (2026-12-16): je
        //   Token ein Arbeits- und ein Abholbereich (rund 0,5 MB), dazu Listen
        //   und Reserve; passen keine 8 Token, rechnet das Fliessband (`None`,
        //   noch nichts veraendert). Ein fester Wert von 512 lief im zweiten
        //   Durchgang aus dem Speicher.
        let gewuenscht = std::env::var("MYL_STROMWEG_STAPEL_N").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| (1..=SSTAPEL).contains(n)).unwrap_or(SSTAPEL);
        let mut je_stueck = gewuenscht.min(tokens.len().max(1));
        for t in &self.teile {
            let je_token = t.arbeit_puffer.bytes() + t.aus_puffer.bytes() + ausgerichtet(self.hs * 2) + 4 * 64 + self.stroeme * self.hs * 2;
            let frei = t.karte.steckbrief().speicher_frei;
            let fest = SLISTEN_BYTES + SX_ZERLEGT_BYTES + SRESERVE_BYTES;
            je_stueck = je_stueck.min(frei.saturating_sub(fest) / je_token);
        }
        if je_stueck < 8.min(tokens.len()) || je_stueck == 0 {
            return Ok(None);
        }
        let mut staple = Vec::with_capacity(self.teile.len());
        for t in &self.teile {
            let p = (|| -> Result<Sstapel, String> {
                Ok(Sstapel {
                    arbeit: t.karte.puffer(je_stueck * t.arbeit_puffer.bytes())?,
                    aus: t.karte.puffer(je_stueck * t.aus_puffer.bytes())?,
                    listen: t.karte.puffer(SLISTEN_BYTES)?,
                    x_zerlegt: t.karte.puffer(SX_ZERLEGT_BYTES)?,
                    wirt: std::sync::Mutex::new(t.karte.wirtspuffer(SLISTEN_BYTES)),
                    sammel: t.karte.puffer(je_stueck * (ausgerichtet(self.hs * 2) + 4 * 64).max(self.stroeme * self.hs * 2))?,
                })
            })();
            match p {
                Ok(p) => staple.push(p),
                Err(_) => return Ok(None),
            }
        }
        // Ausstehende Tausche, solange die Karten still sind.
        let geplant = std::mem::take(&mut *self.geplant.lock().unwrap_or_else(|e| e.into_inner()));
        for (c, liste) in geplant.iter().enumerate() {
            if !liste.is_empty() {
                self.tausch_ausfuehren(m, c, liste)?;
            }
        }
        let kvs: Vec<Vec<Option<Kvort>>> = (0..self.teile.len()).map(|c| self.kvs_fuer(c, cache)).collect::<Result<_, _>>()?;
        let mut eins: Vec<Vec<i16>> = Vec::with_capacity(tokens.len());
        let stuecke: Vec<&[usize]> = tokens.chunks(je_stueck).collect();
        if self.teile.len() == 1 {
            for (s, stueck) in stuecke.iter().enumerate() {
                let p0 = pos0 + s * je_stueck;
                let xs: Vec<Vec<i16>> = stueck.iter().map(|&t| self.einbetten(m, t)).collect::<Result<_, _>>()?;
                let (aus, roh) = self.karte_gebuendelt(m, 0, stueck, p0, zustaende, &kvs[0], Some(&mut *cache), &xs, &staple[0])?;
                for (u, r) in roh.iter().enumerate() {
                    self.aus_eintragen(m, 0, r, p0 + u, cache)?;
                }
                eins.extend(aus);
            }
        } else {
            // ⚑ **Im Fliessband ueber Stuecke** (2026-12-16): Karte 1 rechnet
            //   Stueck k, waehrend Karte 0 Stueck k + 1 rechnet; jede Karte
            //   rechnet ihre Ebenen genau wie allein. Die Wahrheit der CPU
            //   traegt der Hauptfaden ein, je Karte in der Folge der Token.
            type Fertig = (usize, Vec<Vec<i16>>, Vec<Vec<u8>>);
            let mut fertig: Vec<Option<Vec<Vec<i16>>>> = vec![None; stuecke.len()];
            std::thread::scope(|sc| -> Result<(), String> {
                let (hin, von_karte0) = std::sync::mpsc::sync_channel::<(usize, Vec<Vec<i16>>)>(1);
                let (zurueck, von_karte1) = std::sync::mpsc::channel::<Result<Fertig, String>>();
                let (stuecke, staple, kvs) = (&stuecke, &staple, &kvs);
                sc.spawn(move || {
                    for (s, xs) in von_karte0 {
                        let p0 = pos0 + s * je_stueck;
                        let r = self.karte_gebuendelt(m, 1, stuecke[s], p0, zustaende, &kvs[1], None, &xs, &staple[1]).map(|(a, roh)| (s, a, roh));
                        let gescheitert = r.is_err();
                        if zurueck.send(r).is_err() || gescheitert {
                            break;
                        }
                    }
                });
                let mut eintragen = |cache: &mut KVCache, r: Result<Fertig, String>| -> Result<(), String> {
                    let (s, a, roh) = r?;
                    let p0 = pos0 + s * je_stueck;
                    for (u, r) in roh.iter().enumerate() {
                        self.aus_eintragen(m, 1, r, p0 + u, cache)?;
                    }
                    fertig[s] = Some(a);
                    Ok(())
                };
                for (s, stueck) in stuecke.iter().enumerate() {
                    let p0 = pos0 + s * je_stueck;
                    let xs: Vec<Vec<i16>> = stueck.iter().map(|&t| self.einbetten(m, t)).collect::<Result<_, _>>()?;
                    let (aus, roh) = self.karte_gebuendelt(m, 0, stueck, p0, zustaende, &kvs[0], Some(&mut *cache), &xs, &staple[0])?;
                    for (u, r) in roh.iter().enumerate() {
                        self.aus_eintragen(m, 0, r, p0 + u, cache)?;
                    }
                    hin.send((s, aus)).map_err(|_| "die zweite Karte rechnet nicht mehr".to_string())?;
                    while let Ok(r) = von_karte1.try_recv() {
                        eintragen(cache, r)?;
                    }
                }
                drop(hin);
                for r in von_karte1 {
                    eintragen(cache, r)?;
                }
                Ok(())
            })?;
            for f in fertig {
                eins.extend(f.ok_or("ein Stueck fehlt")?);
            }
        }
        self.spiegelstand_setzen(m, cache, pos0 + tokens.len());
        *self.geplant.lock().unwrap_or_else(|e| e.into_inner()) = self.tausch_planen();
        Ok(Some(eins))
    }

    /// Ein Stueck auf Karte `c`: zurueck je Token der Zustand nach ihren
    /// Ebenen (`S * H`), auf der letzten Karte der Eingang des Kopfes.
    #[allow(clippy::too_many_arguments)]
    fn karte_gebuendelt(
        &self,
        m: &IntegerModel,
        c: usize,
        stueck: &[usize],
        p0: usize,
        zustaende: &[Option<(u64, u64)>],
        kvs: &[Option<Kvort>],
        mut cache: Option<&mut KVCache>,
        xs: &[Vec<i16>],
        st: &Sstapel,
    ) -> Result<Sergebnis, String> {
        let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
        let (hs, s_n) = (self.hs, self.stroeme);
        let t = &self.teile[c];
        let nt = stueck.len();
        let groesse = t.arbeit_puffer.bytes();
        let aus_groesse = t.aus_puffer.bytes();
        // Je Token der Arbeitsbereich: das Bild des Dekodierens mit seinem
        // Zustand und seiner Position.
        t.karte.warten()?;
        let mut bild = vec![0u8; groesse];
        t.arbeit_puffer.runter(0, &mut bild)?;
        let mut alles = vec![0u8; nt * groesse];
        for (i, x) in xs.iter().enumerate() {
            let z = &mut alles[i * groesse..(i + 1) * groesse];
            z.copy_from_slice(&bild);
            let px = t.versatz(t.w.x);
            z[px..px + x.len() * 2].copy_from_slice(&b16(x));
            let pp = t.versatz(t.w.pos);
            z[pp..pp + 4].copy_from_slice(&i32::try_from(p0 + i).map_err(|_| "Position zu gross".to_string())?.to_le_bytes());
        }
        st.arbeit.hoch(0, &alles)?;
        // ⛔️ Erst warten, bis alles auf der Karte ist (das Hinauf aus nicht
        //   festgehaltenem Speicher kehrt vorher zurueck; die Kerne laufen in
        //   einem anderen Strom). Ohne das rechneten kleine Stuecke mal so, mal
        //   so (gefunden mit Stuecken zu 2 bis 5 Token).
        t.karte.warten()?;
        let a0 = t.arbeit_puffer.adresse(0);
        let b0 = t.aus_puffer.adresse(0);
        let lage = Slage {
            arbeit: a0..a0 + groesse as u64,
            aus: b0..b0 + aus_groesse as u64,
            da: (0..nt).map(|i| st.arbeit.adresse(i * groesse).wrapping_sub(a0)).collect(),
            du: (0..nt).map(|i| st.aus.adresse(i * aus_groesse).wrapping_sub(b0)).collect(),
        };
        let ort = crate::kartenweg::Stapelort { karte: t.karte, strom: t.strom, e_hoch: None, listen: &st.listen, x_zerlegt: &st.x_zerlegt, wirt: &st.wirt };
        let aufnehmen = |f: &dyn Fn() -> Result<(), String>| -> Result<Vec<Srec>, String> {
            *t.sammler.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
            let r = f();
            let v = t.sammler.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
            r.map(|()| v)
        };
        for (plan, &kv) in t.ebenen.iter().zip(kvs) {
            let i = plan.ebene;
            if plan.ngramm {
                // Die N-Gramm-Einbettung rechnet die CPU, Token fuer Token.
                let ne = vs.ebenen[i].ngramm.as_ref().ok_or("N-Gramm fehlt")?;
                t.karte.warten()?;
                for (u, &token) in stueck.iter().enumerate() {
                    let o = u * groesse + t.versatz(t.w.x);
                    let mut b = vec![0u8; s_n * hs * 2];
                    st.arbeit.runter(o, &mut b)?;
                    let cache = cache.as_deref_mut().ok_or("die N-Gramm-Ebene braucht den Speicher")?;
                    let neu = m.ngramm_addieren(ne, i, &i16_aus(&b), token, cache, &vs.ebenen[i].vor_mischer.ein_fracs);
                    st.arbeit.hoch(o, &b16(&neu))?;
                }
                t.karte.warten()?;
            }
            let mut bump = 0usize;
            let uhr = std::time::Instant::now();
            let a = aufnehmen(&|| {
                t.abschnitt_a(m, plan, p0, zustaende[i], kv, s_n, false)?;
                t.geteilt(m, plan)
            })?;
            self.schritte_gebuendelt(t, &ort, &mut bump, &a, nt, &lage)?;
            let uhr2 = std::time::Instant::now();
            self.experten_gebuendelt(m, t, plan, &ort, &mut bump, st, nt, &lage)?;
            let uhr3 = std::time::Instant::now();
            let cc = aufnehmen(&|| t.abschnitt_c(m, plan, s_n))?;
            self.schritte_gebuendelt(t, &ort, &mut bump, &cc, nt, &lage)?;
            // Die Listen gehoeren danach der naechsten Ebene.
            let uhr4 = std::time::Instant::now();
            t.karte.warten()?;
            if zeit_an() {
                use std::sync::atomic::Ordering::Relaxed;
                GB_ZEIT[0].fetch_add((uhr2 - uhr).as_nanos() as u64 + (uhr4 - uhr3).as_nanos() as u64, Relaxed);
                GB_ZEIT[1].fetch_add((uhr3 - uhr2).as_nanos() as u64, Relaxed);
                GB_ZEIT[3].fetch_add(uhr4.elapsed().as_nanos() as u64, Relaxed);
            }
        }
        // Die Abholbereiche (K, V, Indexschluessel) fuer die Wahrheit der CPU;
        // eintragen tut der Aufrufer, Token fuer Token.
        let uhr = std::time::Instant::now();
        let mut abgeholt = Vec::new();
        if t.achtsame > 0 {
            let je = t.achtsame * Self::aus_je_achtsamer(self.kvn, self.d);
            let mut roh = vec![0u8; nt * aus_groesse];
            t.karte.warten()?;
            st.aus.runter(0, &mut roh)?;
            abgeholt = (0..nt).map(|u| roh[u * aus_groesse..u * aus_groesse + je].to_vec()).collect();
        }
        if zeit_an() {
            GB_ZEIT[5].fetch_add(uhr.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        let (quelle, werte) = if c + 1 < self.teile.len() {
            (t.w.x, s_n * hs)
        } else {
            let schluss = t.schluss.as_ref().ok_or("ohne Schlusstorblock")?;
            let mut bump = 0usize;
            let sb = aufnehmen(&|| t.torblock(m, schluss, t.w.x, t.w.ein, s_n))?;
            self.schritte_gebuendelt(t, &ort, &mut bump, &sb, nt, &lage)?;
            (t.w.ein, hs)
        };
        Ok((self.einsammeln(t, st, quelle, werte, nt)?, abgeholt))
    }

    /// **Holt je Token `werte` int16 ab `quelle` (Arbeitsbereich) herunter**:
    /// ein Kopierkern legt sie auf der Karte zusammen, dann eine Kopie statt
    /// einer je Token (2026-12-16; vorher 42 000 Abholungen der Wahl bei 883
    /// Token).
    fn einsammeln(&self, t: &Steil, st: &Sstapel, quelle: u64, werte: usize, nt: usize) -> Result<Vec<Vec<i16>>, String> {
        let groesse = t.arbeit_puffer.bytes();
        let ganz = |v: usize| i32::try_from(v).map_err(|_| format!("{v} passt nicht in int32"));
        let q = st.arbeit.adresse(0) + t.versatz(quelle) as u64;
        // SAFETY: Quelle je Token im Abstand eines Arbeitsbereichs im Stapel,
        // das Ziel fasst `nt * werte` int16 (`Sstapel::sammel`).
        unsafe {
            t.karte.starten_in(t.strom, Wegkern::Kopieren, &[q, st.sammel.adresse(0)], &[ganz(nt)?, ganz(werte)?, ganz(groesse / 2)?, ganz(werte)?], gruppen(nt * werte), (FAEDEN, 1))?;
        }
        t.karte.warten()?;
        let mut roh = vec![0u8; nt * werte * 2];
        st.sammel.runter(0, &mut roh)?;
        Ok(roh.chunks_exact(werte * 2).map(i16_aus).collect())
    }

    /// Fuehrt aufgenommene Schritte fuer alle Token aus: Folgen von Kernen
    /// Token fuer Token, jede Tabelle einmal im Stapel fuer alle.
    fn schritte_gebuendelt(&self, t: &Steil, ort: &crate::kartenweg::Stapelort<'_>, bump: &mut usize, schritte: &[Srec], nt: usize, lage: &Slage) -> Result<(), String> {
        let folge = |lauf: &[&Srec]| -> Result<(), String> {
            for i in 0..nt {
                for s in lauf {
                    let Srec::Kern { kern, adressen, zahlen, gitter, gruppe } = s else { continue };
                    let a: Vec<u64> = adressen.iter().map(|&x| lage.fuer(x, i)).collect();
                    let mut z = zahlen.clone();
                    // Die beiden Kerne, deren Zahlen die Position tragen (wie
                    // beim Aufnehmen der Ablaeufe).
                    let plus = i32::try_from(i).map_err(|_| "zu viele Token".to_string())?;
                    if *kern == Wegkern::AchtungVorbereiten {
                        z[9] += plus;
                    } else if *kern == Wegkern::Aufmerksamkeit {
                        z[3] += plus;
                    }
                    // SAFETY: Die Adressen sind die des Dekodierens, in die
                    // Bereiche des Tokens im Stapel verschoben (gleicher
                    // Aufbau und gleiche Groesse); alles Uebrige wie dort.
                    unsafe { t.karte.starten_in(t.strom, *kern, &a, &z, *gitter, *gruppe)? };
                }
            }
            Ok(())
        };
        // ⚑ Ein Start fuer alle Token, wo es eine Huelle in z gibt (der Kern
        //   haengt nur an seinem Token) oder einen Kern fuer die Folge (der
        //   Zustand der Reihe nach in einem Start); die volle Aufmerksamkeit
        //   braucht je Token eine Ablage und bleibt einzeln.
        let ein_start = |s: &Srec, bump: &mut usize| -> Result<(), String> {
            let Srec::Kern { kern, adressen, zahlen, gitter, gruppe } = s else { return Ok(()) };
            let zeile = adressen.len() + zahlen.len();
            let mut roh = vec![0u8; nt * zeile * 8];
            for i in 0..nt {
                let o = i * zeile * 8;
                for (n, a) in adressen.iter().enumerate() {
                    roh[o + 8 * n..o + 8 * n + 8].copy_from_slice(&lage.fuer(*a, i).to_le_bytes());
                }
                for (n, v) in zahlen.iter().enumerate() {
                    let mut v = i64::from(*v);
                    if *kern == Wegkern::AchtungVorbereiten && n == 9 {
                        v += i as i64;
                    }
                    let q = o + 8 * (adressen.len() + n);
                    roh[q..q + 8].copy_from_slice(&v.to_le_bytes());
                }
            }
            if *bump + roh.len() > ort.listen.bytes() {
                return Err("die Tafel in z passt nicht".into());
            }
            crate::kartenweg::listen_hoch_ort(ort, *bump, &roh)?;
            // SAFETY: Jede Zeile ist der Einzelstart eines Tokens, die Adressen
            // in seine Bereiche verschoben; die Tafel liegt eben in den Listen.
            unsafe {
                if Wegkarte::hat_folge(*kern) {
                    t.karte.starten_folge_in(t.strom, *kern, (ort.listen.adresse(*bump), zeile), *gitter, nt, *gruppe)?;
                } else {
                    t.karte.starten_z_in(t.strom, *kern, (ort.listen.adresse(*bump), zeile), *gitter, nt, *gruppe)?;
                }
            }
            *bump += ausgerichtet(roh.len());
            Ok(())
        };
        let alle_zugleich = |k: Wegkern| (Wegkarte::hat_z(k) || Wegkarte::hat_folge(k)) && k != Wegkern::Aufmerksamkeit && std::env::var("MYL_STROMWEG_STAPEL_Z").map_or(true, |v| v.trim() != "0");
        let mut lauf: Vec<&Srec> = Vec::new();
        for s in schritte {
            match s {
                Srec::Kern { kern, .. } if alle_zugleich(*kern) => {
                    folge(&lauf)?;
                    lauf.clear();
                    ein_start(s, bump)?;
                }
                Srec::Kern { .. } => lauf.push(s),
                Srec::Sammel(tafel) => {
                    folge(&lauf)?;
                    lauf.clear();
                    let mut auftraege = Vec::with_capacity(tafel.eintraege.len());
                    for e in &tafel.eintraege {
                        if e.art & 0x100 != 0 {
                            return Err("Teilsummen gibt es im Stromweg nicht".into());
                        }
                        let liste = if e.art & 0x800 != 0 { Vec::new() } else { (0..nt).map(|i| (lage.fuer(e.x, i), lage.fuer(e.aus, i))).collect() };
                        auftraege.push((*e, liste));
                    }
                    crate::kartenweg::stapel_starten_ort(ort, bump, &auftraege)?;
                }
            }
        }
        folge(&lauf)
    }

    /// **Die Experten einer Ebene fuer alle Token**: die Wahl aller Token
    /// herunter, je liegendem Experten ein Stapel ueber seine Token (gate und
    /// up, dann down), die fehlenden auf der CPU, ihre Ausgaben an ihre
    /// Plaetze; dazu die Zaehler wie Token fuer Token.
    #[allow(clippy::too_many_arguments)]
    fn experten_gebuendelt(&self, m: &IntegerModel, t: &Steil, plan: &Splan, ort: &crate::kartenweg::Stapelort<'_>, bump: &mut usize, st: &Sstapel, nt: usize, lage: &Slage) -> Result<(), String> {
        let hs = m.hidden_size;
        let g = &plan.moe;
        let k = g.k;
        let Feedforward::Moe(moe) = &m.layers[plan.ebene].ffn else {
            return Err("die Ebene hat kein Gemisch".into());
        };
        let groesse = t.arbeit_puffer.bytes();
        t.karte.warten()?;
        *bump = 0;
        let mut wahl: Vec<Vec<u16>> = Vec::with_capacity(nt);
        let mut xg: Vec<Vec<i16>> = Vec::with_capacity(nt);
        let je_wahl = (ausgerichtet(hs * 2) + 4 * k) / 2;
        for zeile in self.einsammeln(t, st, t.w.wahl, je_wahl, nt)? {
            let roh: Vec<u8> = zeile.iter().flat_map(|v| v.to_le_bytes()).collect();
            let basis = ausgerichtet(hs * 2);
            let experten: Vec<u16> = (0..k).map(|j| i32::from_le_bytes(roh[basis + 4 * j..basis + 4 * j + 4].try_into().expect("vier Byte")) as u16).collect();
            moe.wahl.zaehlen(&experten);
            xg.push(i16_aus(&roh[..hs * 2]));
            wahl.push(experten);
        }
        let paar = g.muster_je.first().is_some_and(|m3| m3[0].art & 0x400 != 0);
        let silu_werte = if paar { g.r1.eintraege.get(1).map(|e| e.aus).ok_or("ohne SiLU-Werte")? } else { 0 };
        let (z2, h2) = (g.zw as u64 * 2, hs as u64 * 2);
        let w = &t.w;
        let mut je: Vec<Vec<(usize, u64)>> = vec![Vec::new(); g.experten];
        let mut fehlen: Vec<Vec<(usize, u16)>> = vec![Vec::new(); nt];
        let mut vorlagen: Vec<Option<[Wegauftrag; 3]>> = vec![None; g.experten];
        {
            let mut stt = g.tausch.lock().unwrap_or_else(|e| e.into_inner());
            for (u, ex) in wahl.iter().enumerate() {
                stt.zaehler.schritt(ex);
                for (j, &e) in ex.iter().enumerate() {
                    let e_us = e as usize;
                    if stt.da.get(e_us).copied().unwrap_or(false) {
                        je[e_us].push((u, j as u64));
                        if vorlagen[e_us].is_none() {
                            let p = stt.platz[e_us].ok_or("ein liegender Experte ohne Platz")?;
                            let mut voll = g.muster_je[e_us];
                            for (v, dm) in voll.iter_mut().zip(&stt.plaetze[p]) {
                                let a = dm.wegauftrag();
                                v.w = a.w;
                                v.hilf = a.hilf;
                            }
                            vorlagen[e_us] = Some(voll);
                        }
                    } else {
                        fehlen[u].push((j, e));
                    }
                }
            }
        }
        let mut r1 = Vec::new();
        let mut r2 = Vec::new();
        for (e, glieder) in je.iter().enumerate() {
            let Some([gate, mut up, down]) = vorlagen[e] else { continue };
            if paar {
                up.aus = silu_werte;
                r1.push((gate, glieder.iter().map(|&(u, j)| (lage.fuer(w.n2, u), lage.fuer(w.hh, u) + j * z2)).collect()));
                r1.push((up, Vec::new()));
            } else {
                r1.push((gate, glieder.iter().map(|&(u, j)| (lage.fuer(w.n2, u), lage.fuer(w.gg, u) + j * z2)).collect()));
                r1.push((up, glieder.iter().map(|&(u, j)| (lage.fuer(w.n2, u), lage.fuer(w.gu, u) + j * z2)).collect()));
            }
            r2.push((down, glieder.iter().map(|&(u, j)| (lage.fuer(w.hh, u) + j * z2, lage.fuer(w.dd, u) + j * h2)).collect()));
        }
        crate::kartenweg::stapel_starten_ort(ort, bump, &r1)?;
        if !paar && g.silu_n > 0 {
            // Ein Start fuer alle Token (`myl_silu_produkt_z`).
            let zahlen = silu_zahlen(m, g.silu_n, g.zw);
            let zeile = 5 + zahlen.len();
            let mut roh = Vec::with_capacity(nt * zeile * 8);
            for u in 0..nt {
                for a in [lage.fuer(w.gg, u), lage.fuer(w.gu, u), g.silu_sk, t.tafeln.silu, lage.fuer(w.hh, u)] {
                    roh.extend(a.to_le_bytes());
                }
                for v in zahlen {
                    roh.extend(i64::from(v).to_le_bytes());
                }
            }
            crate::kartenweg::listen_hoch_ort(ort, *bump, &roh)?;
            // SAFETY: wie `Steil::gemisch_b`, je Zeile die Adressen eines Tokens.
            unsafe { t.karte.starten_z_in(t.strom, Wegkern::SiluProdukt, (ort.listen.adresse(*bump), zeile), gruppen(g.silu_n), nt, (FAEDEN, 1))? };
            *bump += ausgerichtet(roh.len());
        }
        crate::kartenweg::stapel_starten_ort(ort, bump, &r2)?;
        // ⚑ **Die fehlenden auf der CPU je Experte gruppiert** (2026-12-16),
        //   waehrend die Karte rechnet: jede Gewichtszeile einmal fuer alle
        //   Token des Stuecks, die ihn gewaehlt haben (`experten_fuer_gruppen`,
        //   wie der Vorlauf ohne Karte). Vorher je Token einzeln: 15 der 29 s
        //   bei 3138 Token.
        let uhr = std::time::Instant::now();
        let mut je_fehlend: std::collections::BTreeMap<u16, Vec<(usize, usize)>> = std::collections::BTreeMap::new();
        for (u, f) in fehlen.iter().enumerate() {
            for &(j, e) in f {
                je_fehlend.entry(e).or_default().push((u, j));
            }
        }
        if !je_fehlend.is_empty() {
            let vs = m.vierstrom.as_deref().ok_or("ohne vier Stroeme")?;
            let acc = &vs.ebenen[plan.ebene].gemisch_aus_fracs;
            let benutzt: Vec<usize> = je_fehlend.keys().map(|&e| e as usize).collect();
            let eingaben: Vec<Vec<&[i16]>> = je_fehlend.values().map(|l| l.iter().map(|&(u, _)| xg[u].as_slice()).collect()).collect();
            let aus = m.experten_fuer_gruppen(moe, &m.layers[plan.ebene].scales, &m.config, acc, &benutzt, &eingaben, crate::model::vorbereitungsfaeden(eingaben.iter().map(Vec::len).sum()));
            for (liste, je) in je_fehlend.values().zip(&aus) {
                for (&(u, j), a) in liste.iter().zip(je) {
                    st.arbeit.hoch(u * groesse + t.versatz(w.dd) + j * hs * 2, &b16(a))?;
                }
            }
        }
        if zeit_an() {
            GB_ZEIT[2].fetch_add(uhr.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        // Alle Ausgaben auf der Karte, bevor das Mischen sie liest.
        t.karte.warten()
    }
}
