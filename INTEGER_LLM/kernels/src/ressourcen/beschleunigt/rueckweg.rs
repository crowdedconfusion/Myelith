//! **Der Rueckweg einer Matrix auf der Karte** (Training, 2026-12-18).
//!
//! Fuer einen Stapel von Positionen, die dieselbe Matrix lesen (etwa alle
//! Positionen, die einen Experten waehlen), rechnet die Karte die beiden
//! Haelften von `backward::linear_backward_summierend`:
//!
//! - `dL/dx` je Position wie `gx_spalten`: exakte Summe
//!   `sum_i (g_i * w_ij) << (ref - shift_i)` in 128 Bit, `rshift_round` um
//!   `ref`, gekappt auf int64, `rescale_i64(g_frac -> gx_frac)`, gekappt auf
//!   int32 (Kern `myl_rueck_gx`);
//! - mit `ueberschreiben` (die Summe des Aufrufers ist neu, also null)
//!   kommt `dL/dW` direkt in sie, sonst wird addiert;
//! - `dL/dW` als Summe des Stapels `sum_b g_bi * x_bj` in int64 (Kern
//!   `myl_rueck_gw`), die der Aufrufer zu seiner Summe addiert; mit
//!   `begrenzt` jedes Produkt erst auf int32 gekappt wie
//!   `linear_backward_begrenzt` (der Weg der Experten).
//!
//! ⛔️ Dieselben ganzen Zahlen wie die CPU; die Probe
//! `rueckweg_der_karte_gleich_der_cpu` haelt das fest. Gewichte als int8 (auch
//! Vierbit: `a * code + b` liegt nach Bau in int8).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Zeitspur des Rueckwegs auf der Karte, in Mikrosekunden: Hinauf, Kerne,
/// Herunter, Aufaddieren auf der CPU; dazu die Zahl der Aufrufe. Nur zum
/// Messen, keine Zahl haengt daran.
static ZEIT: [AtomicU64; 5] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

/// Liest die Zeitspur (Hinauf, Kerne, Herunter, Aufaddieren in µs; Aufrufe)
/// und setzt sie zurueck.
pub fn zeit_nehmen() -> [u64; 5] {
    std::array::from_fn(|i| ZEIT[i].swap(0, Ordering::Relaxed))
}

/// **Wie viele Karten fuer den Rueckweg bereitstehen** (0 ohne Karte oder im
/// Nachbau). Jede erkannte und freigegebene Karte zaehlt; wer eine Karte
/// steckt, bekommt sie beim naechsten Start mit (`CUDA_VISIBLE_DEVICES` bzw.
/// die Kartenauswahl der Einstellungen begrenzen).
pub fn bereite_karten() -> usize {
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        0
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        super::verbund()
            .karten
            .iter()
            .filter(|k| k.darf_rechnen() && !k.nachgebildet())
            .count()
    }
}

/// Ob die Rueckwege der Kerne (Aufmerksamkeit, Zustand) ihre Projektionen auf
/// der Karte rechnen ([`projektion_stapel`]); gesetzt vom Training.
static AN: AtomicBool = AtomicBool::new(false);

/// Schaltet die gebuendelten Projektionen der Rueckwege auf der Karte ein oder
/// aus. Keine Zahl haengt daran: Ohne Karte rechnet die CPU dasselbe.
/// Rechnet der Rueckweg des Trainings auf der Karte ([`setzen`])?
pub fn an() -> bool {
    AN.load(Ordering::Relaxed)
}

pub fn setzen(an: bool) {
    AN.store(an, Ordering::Relaxed);
}

/// **Eine Projektion rueckwaerts fuer viele Positionen**: je Position `dL/dx`
/// und `dL/dW` in `summe` addiert, genau wie
/// `backward::linear_backward_summierend` je Position. Mit [`setzen`]`(true)`
/// und bereiter Karte gebuendelt auf der Karte, sonst je Position auf der CPU;
/// dieselben Zahlen.
#[allow(clippy::too_many_arguments)]
pub fn projektion_stapel(
    gs: &[&[i32]],
    xs: &[&[i16]],
    w: &[i8],
    in_features: usize,
    shifts: &[u8],
    g_frac: u8,
    gx_frac: u8,
    summe: &mut [i64],
) -> Vec<Vec<i32>> {
    projektion_stapel_auf(0, gs, xs, w, in_features, shifts, g_frac, gx_frac, summe)
}

/// Wie [`projektion_stapel`], auf der Karte `karte` unter den bereiten
/// (umlaufend): Unabhaengige Projektionen koennen so gleichzeitig auf
/// verschiedenen Karten rechnen.
#[allow(clippy::too_many_arguments)]
pub fn projektion_stapel_auf(
    karte: usize,
    gs: &[&[i32]],
    xs: &[&[i16]],
    w: &[i8],
    in_features: usize,
    shifts: &[u8],
    g_frac: u8,
    gx_frac: u8,
    summe: &mut [i64],
) -> Vec<Vec<i32>> {
    let zeilen = shifts.len();
    if AN.load(Ordering::Relaxed) && !gs.is_empty() && gs.len() == xs.len() {
        // Verteilt aneinandergehaengt und addiert (2026-12-24; vorher je in
        // einem Faden, rund 100 ms je Projektion am kleinen Hybriden).
        let passt = gs.iter().all(|z| z.len() == zeilen) && xs.iter().all(|z| z.len() == in_features);
        let g: Vec<i32> = if passt { crate::trainingsschritt::flach_verteilt(gs, zeilen) } else { Vec::new() };
        let x: Vec<i16> = if passt { crate::trainingsschritt::flach_verteilt(xs, in_features) } else { Vec::new() };
        if passt && g.len() == gs.len() * zeilen && x.len() == xs.len() * in_features {
            // Erst in eine eigene Summe: Eine Karte, die mitten im Auftrag
            // ausfaellt, darf die gemeinsame nicht halb fuellen.
            let mut eigene = vec![0i64; summe.len()];
            if let Ok(gx) = matrix_rueckwaerts(
                karte,
                w,
                shifts,
                zeilen,
                in_features,
                &g,
                &x,
                g_frac,
                gx_frac,
                false,
                true,
                &mut eigene,
            ) {
                if !summe.is_empty() {
                    crate::trainingsschritt::addieren_verteilt(summe, &eigene);
                }
                return gx.chunks_exact(in_features).map(<[i32]>::to_vec).collect();
            }
        }
    }
    gs.iter()
        .zip(xs)
        .map(|(g, x)| {
            crate::backward::linear_backward_summierend(
                g,
                x,
                w,
                in_features,
                shifts,
                g_frac,
                gx_frac,
                summe,
            )
        })
        .collect()
}

/// Rechnet `dL/dx` (je Stapeleintrag `spalten` Werte, flach) und addiert
/// `dL/dW` zu `summe` (`zeilen x spalten`). `g` ist flach `stapel x zeilen`,
/// `x` flach `stapel x spalten`. `karte` waehlt unter den bereiten Karten
/// (umlaufend). `Err`, wenn keine Karte da ist; dann rechnet der Aufrufer auf
/// der CPU. Eine **leere** `summe`: nur `dL/dx`, ohne den Kern fuer `dL/dW`
/// und ohne dessen Herunterladen (fester Mischer, 2026-12-21).
#[allow(clippy::too_many_arguments)]
pub fn matrix_rueckwaerts(
    karte: usize,
    w: &[i8],
    shifts: &[u8],
    zeilen: usize,
    spalten: usize,
    g: &[i32],
    x: &[i16],
    g_frac: u8,
    gx_frac: u8,
    begrenzt: bool,
    ueberschreiben: bool,
    summe: &mut [i64],
) -> Result<Vec<i32>, String> {
    if zeilen == 0
        || spalten == 0
        || w.len() != zeilen * spalten
        || shifts.len() != zeilen
        || (!summe.is_empty() && summe.len() != zeilen * spalten)
    {
        return Err("matrix_rueckwaerts: Masse passen nicht".into());
    }
    if !g.len().is_multiple_of(zeilen)
        || !x.len().is_multiple_of(spalten)
        || g.len() / zeilen != x.len() / spalten
    {
        return Err("matrix_rueckwaerts: Stapel passt nicht".into());
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = (karte, g_frac, gx_frac, begrenzt, ueberschreiben);
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        let karten: Vec<&'static super::treiber::Karte> = super::verbund()
            .karten
            .iter()
            .filter(|k| k.darf_rechnen())
            .collect();
        if karten.is_empty() {
            return Err("keine Karte bereit".into());
        }
        let k = karten[karte % karten.len()];
        if k.nachgebildet() {
            return Err("die nachgebildete Karte kennt den Rueckweg nicht".into());
        }
        auf_karte(
            k,
            w,
            shifts,
            zeilen,
            spalten,
            g,
            x,
            g_frac,
            gx_frac,
            begrenzt,
            ueberschreiben,
            summe,
        )
    }
}

/// **Ein Auftrag fuer [`matrizen_rueckwaerts`]**, wie die Argumente von
/// [`matrix_rueckwaerts`]; `summe` leer heisst ohne `dL/dW` (2026-12-24).
pub struct Rueckauftrag<'a> {
    pub w: &'a [i8],
    pub shifts: &'a [u8],
    pub zeilen: usize,
    pub spalten: usize,
    pub g: &'a [i32],
    pub x: &'a [i16],
    pub g_frac: u8,
    pub gx_frac: u8,
    pub begrenzt: bool,
    pub ueberschreiben: bool,
    pub summe: &'a mut [i64],
    /// ⚑ **Unveraenderlich, solange dieser Halter lebt** (2026-12-24): dann
    /// darf die Karte `w` dauerhaft behalten ([`Kartenhalde`]); der Eintrag
    /// haelt einen Klon, also wird der Speicher nicht neu vergeben, solange
    /// die Kopie auf der Karte steht. `None`: jedes Mal hochladen.
    pub bleibend: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
}

/// **Unveraenderliche Gewichte dauerhaft auf einer Karte** (2026-12-24): je
/// Matrix (Adresse und Laenge der Scheibe auf dem Wirt) ein eigener Platz,
/// dazu ein Halter, der die Scheibe am Leben haelt. Fuer die festen Experten
/// eines Gemischs im Training: Sie aendern sich nie, und hochgeladen wurden
/// sie bisher in jedem Schritt je Ebene (am 35B mit vier Stroemen rund 285 MB
/// je Karte und Ebene). Die Grenze ist ein Teil des freien Speichers bei der
/// ersten Belegung (`MYL_KARTENHALDE_MB` legt sie fest); ist sie erreicht,
/// wird hochgeladen wie bisher. Kein Eintrag wird je gelesen, bevor er
/// geschrieben ist, und keiner aendert sich, also dieselben Zahlen.
#[cfg(any(feature = "cuda", feature = "rocm"))]
struct Kartenhalde {
    plaetze: std::collections::HashMap<(usize, usize), (u64, std::sync::Arc<dyn std::any::Any + Send + Sync>)>,
    belegt: usize,
    grenze: usize,
}

/// Je Karte (Adresse ihres Eintrags im Verbund) ihre Halde, mit eigener
/// Sperre: Die Faeden zweier Karten laden gleichzeitig hoch.
#[cfg(any(feature = "cuda", feature = "rocm"))]
type Haldenverzeichnis = std::collections::HashMap<usize, std::sync::Arc<std::sync::Mutex<Kartenhalde>>>;

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn kartenhalden() -> &'static std::sync::Mutex<Haldenverzeichnis> {
    static H: std::sync::OnceLock<std::sync::Mutex<Haldenverzeichnis>> = std::sync::OnceLock::new();
    H.get_or_init(Default::default)
}

/// Die Grenze der Kartenhalde: `MYL_KARTENHALDE_MB`, sonst die Haelfte des
/// freien Speichers ueber 4 GB Reserve, hoechstens 8 GB.
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn haldengrenze(frei: usize) -> usize {
    if let Some(mb) = std::env::var("MYL_KARTENHALDE_MB").ok().and_then(|v| v.parse::<usize>().ok()) {
        return mb << 20;
    }
    (frei.saturating_sub(4 << 30) / 2).min(8 << 30)
}

/// **Viele Matrizen rueckwaerts in einem Gang** (2026-12-24): dieselben Zahlen
/// wie [`matrix_rueckwaerts`] je Auftrag, aber unter einer Sperre, mit einem
/// Start fuer alle `dL/dx` und einem fuer alle `dL/dW` (Kerne
/// `myl_rueck_gx_k_viele`, `myl_rueck_gw_k_viele`, je Auftrag eine Ebene des
/// Gitters) und einmal Warten. Fuer die Experten eines Gemischs (hunderte
/// kleine Matrizen je Ebene; vorher je eine mit Sperre, Starts und Warten).
/// Auftraege, deren Summen die Schranke fuer 64 Bit nicht einhalten, rechnet
/// der Weg einzeln wie [`matrix_rueckwaerts`]. Gibt je Auftrag `dL/dx`.
pub fn matrizen_rueckwaerts(karte: usize, auftraege: &mut [Rueckauftrag<'_>]) -> Result<Vec<Vec<i32>>, String> {
    for a in auftraege.iter() {
        if a.zeilen == 0 || a.spalten == 0 || a.shifts.len() != a.zeilen || a.w.len() != a.zeilen * a.spalten || a.g.len() % a.zeilen != 0 {
            return Err("matrizen_rueckwaerts: Masse passen nicht".into());
        }
        let stapel = a.g.len() / a.zeilen;
        if a.x.len() != stapel * a.spalten || (!a.summe.is_empty() && a.summe.len() != a.zeilen * a.spalten) {
            return Err("matrizen_rueckwaerts: Laengen passen nicht".into());
        }
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = karte;
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        let karten: Vec<&'static super::treiber::Karte> = super::verbund().karten.iter().filter(|k| k.darf_rechnen()).collect();
        if karten.is_empty() {
            return Err("keine Karte bereit".into());
        }
        let k = karten[karte % karten.len()];
        if k.nachgebildet() {
            return Err("die nachgebildete Karte kennt den Rueckweg nicht".into());
        }
        viele_auf_karte(k, auftraege)
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn viele_auf_karte(k: &super::treiber::Karte, auftraege: &mut [Rueckauftrag<'_>]) -> Result<Vec<Vec<i32>>, String> {
    use super::treiber::Allgemein;
    let n = auftraege.len();
    let mut ergebnis: Vec<Vec<i32>> = vec![Vec::new(); n];
    // Je Auftrag: Stapel, Bezugsshift, Schranken (wie `auf_karte`).
    struct Plan {
        stapel: usize,
        ref_shift: u8,
        kappen: Vec<u8>,
        gebuendelt: bool,
    }
    let alt = kacheln_aus();
    let plaene: Vec<Plan> = auftraege
        .iter()
        .map(|a| {
            let stapel = a.g.len() / a.zeilen;
            let ref_shift = *a.shifts.iter().max().expect("zeilen > 0");
            let (gross, x_gross) = groesste_betraege(a.g, a.zeilen, a.x);
            let ausrichtung = a.shifts.iter().map(|s| ref_shift - s).max().unwrap_or(0);
            let schranke: u128 = gross.iter().zip(a.shifts).map(|(m, s)| (u128::from(*m) * 128) << (ref_shift - s)).sum();
            let kappen = gross.chunks(KACHEL).map(|c| u8::from(a.begrenzt && c.iter().any(|m| m * x_gross > i32::MAX as u64))).collect();
            let gebuendelt = !alt && stapel > 0 && ausrichtung <= 24 && schranke <= i64::MAX as u128;
            Plan { stapel, ref_shift, kappen, gebuendelt }
        })
        .collect();
    // Einzeln, was nicht gebuendelt rechnen darf (wie `matrix_rueckwaerts`).
    for (i, (a, pl)) in auftraege.iter_mut().zip(&plaene).enumerate() {
        if !pl.gebuendelt {
            ergebnis[i] = if pl.stapel == 0 {
                Vec::new()
            } else {
                auf_karte(k, a.w, a.shifts, a.zeilen, a.spalten, a.g, a.x, a.g_frac, a.gx_frac, a.begrenzt, a.ueberschreiben, a.summe)?
            };
        }
    }
    let welche: Vec<usize> = (0..n).filter(|&i| plaene[i].gebuendelt).collect();
    if welche.is_empty() {
        return Ok(ergebnis);
    }
    const ZEILE_GX: usize = 10;
    const ZEILE_GW: usize = 7;
    let au = super::ausgerichtet;
    // ⚑ **Die Uebertragungen gebuendelt** (2026-12-24): Die kleinen Felder
    //   (Shifts, g, x, Kappen) aller Auftraege liegen in einem Hostpuffer und
    //   gehen in einer Uebertragung hinauf; jede verschiedene Gewichtsmatrix
    //   und jedes verschiedene `x` einmal (Gate und Up eines Experten lesen
    //   dasselbe `x`). Alle `dL/dx` liegen hintereinander und kommen in einem
    //   Stueck herunter, danach die Summen. Vorher je Auftrag fuenf
    //   Uebertragungen hinauf und eine bis zwei hinunter.
    let mut puffer: Vec<u8> = Vec::new();
    let lege = |daten: &[u8], puffer: &mut Vec<u8>| -> usize {
        let o = puffer.len();
        puffer.extend_from_slice(daten);
        puffer.resize(o + au(daten.len()), 0);
        o
    };
    let bytes = |p: *const u8, n: usize| -> &[u8] {
        // SAFETY: ganze Zahlen als Bytes gelesen, gleiche Laenge.
        unsafe { std::slice::from_raw_parts(p, n) }
    };
    // Gewichte: je verschiedener Matrix ein Platz (nach Adresse und Laenge).
    let mut gewichte: Vec<(usize, usize)> = Vec::new();
    let mut gewicht_platz: Vec<usize> = Vec::with_capacity(welche.len());
    let mut l_gew = 0usize;
    let mut gew_lage: Vec<usize> = Vec::new();
    for &i in &welche {
        let w = auftraege[i].w;
        let schluessel = (w.as_ptr() as usize, w.len());
        let nr = match gewichte.iter().position(|g| *g == schluessel) {
            Some(nr) => nr,
            None => {
                gewichte.push(schluessel);
                gew_lage.push(l_gew);
                l_gew += au(w.len());
                gewichte.len() - 1
            }
        };
        gewicht_platz.push(nr);
    }
    // Kleine Felder in den Puffer; `x` je verschiedener Scheibe einmal.
    let mut x_lagen: Vec<((usize, usize), usize)> = Vec::new();
    let mut lagen: Vec<[usize; 4]> = Vec::with_capacity(welche.len()); // shifts, g, x, kappen (im Puffer)
    for &i in &welche {
        let (a, pl) = (&auftraege[i], &plaene[i]);
        let ls = lege(a.shifts, &mut puffer);
        let lg = lege(bytes(a.g.as_ptr() as *const u8, a.g.len() * 4), &mut puffer);
        let xs = (a.x.as_ptr() as usize, a.x.len());
        let lx = match x_lagen.iter().find(|(s, _)| *s == xs) {
            Some((_, o)) => *o,
            None => {
                let o = lege(bytes(a.x.as_ptr() as *const u8, a.x.len() * 2), &mut puffer);
                x_lagen.push((xs, o));
                o
            }
        };
        let lk = lege(&pl.kappen, &mut puffer);
        lagen.push([ls, lg, lx, lk]);
    }
    // Ausgaben: erst alle dL/dx, dann die Summen.
    let mut raus = 0usize;
    let mut gx_lage: Vec<usize> = Vec::with_capacity(welche.len());
    for &i in &welche {
        gx_lage.push(raus);
        raus += au(plaene[i].stapel * auftraege[i].spalten * 4);
    }
    let gx_ende = raus;
    let mut gw_lage: Vec<usize> = vec![0; welche.len()];
    for (j, &i) in welche.iter().enumerate() {
        if !auftraege[i].summe.is_empty() {
            gw_lage[j] = raus;
            raus += au(auftraege[i].zeilen * auftraege[i].spalten * 8);
        }
    }
    let mit_gw: Vec<usize> = (0..welche.len()).filter(|&j| !auftraege[welche[j]].summe.is_empty()).collect();
    // Die Kartenhalde dieser Karte (beim ersten Mal mit ihrer Grenze); dauerhaft
    // gehaltene Gewichte brauchen keinen Platz in den Eingaben.
    let schluessel_karte = k as *const super::treiber::Karte as usize;
    let mit_halde = auftraege.iter().any(|a| a.bleibend.is_some());
    let halde_dieser: Option<std::sync::Arc<std::sync::Mutex<Kartenhalde>>> = if mit_halde {
        let da = kartenhalden().lock().unwrap_or_else(|e| e.into_inner()).get(&schluessel_karte).cloned();
        Some(match da {
            Some(h) => h,
            None => {
                let frei = k.speicher_jetzt().0;
                let neu = std::sync::Arc::new(std::sync::Mutex::new(Kartenhalde { plaetze: Default::default(), belegt: 0, grenze: haldengrenze(frei) }));
                kartenhalden().lock().unwrap_or_else(|e| e.into_inner()).entry(schluessel_karte).or_insert(neu).clone()
            }
        })
    } else {
        None
    };
    let mut halde_gesperrt = halde_dieser.as_ref().map(|h| h.lock().unwrap_or_else(|e| e.into_inner()));
    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let vr = &mut *vorrat;
    let uhr = std::time::Instant::now();
    // Je verschiedener Matrix: ein Platz in der Halde (schon da oder neu) oder
    // einer in den Eingaben.
    let mut gew_zeiger: Vec<Option<u64>> = vec![None; gewichte.len()];
    if let Some(halde) = halde_gesperrt.as_deref_mut() {
        for (nr, schluessel) in gewichte.iter().enumerate() {
            let Some(halter) = welche.iter().map(|&i| &auftraege[i]).find(|a| (a.w.as_ptr() as usize, a.w.len()) == *schluessel).and_then(|a| a.bleibend.clone()) else {
                continue;
            };
            if let Some((z, _)) = halde.plaetze.get(schluessel) {
                gew_zeiger[nr] = Some(*z);
            } else if halde.belegt + schluessel.1 <= halde.grenze {
                let z = k.belegen(schluessel.1)?;
                // SAFETY: die Scheibe eines Auftrags, noch geliehen; der Halter
                // haelt sie danach am Leben.
                let w = unsafe { std::slice::from_raw_parts(schluessel.0 as *const u8, schluessel.1) };
                k.hoch(z, w)?;
                halde.plaetze.insert(*schluessel, (z, halter));
                halde.belegt += schluessel.1;
                gew_zeiger[nr] = Some(z);
            }
        }
    }
    drop(halde_gesperrt);
    let l_puffer = au(l_gew);
    let l_tafel_gx = l_puffer + au(puffer.len());
    let l_tafel_gw = l_tafel_gx + au(welche.len() * ZEILE_GX * 8);
    let rein = l_tafel_gw + au(mit_gw.len().max(1) * ZEILE_GW * 8);
    let pe = k.mindestens(&mut vr.eingaben, rein)?;
    let pa = k.mindestens(&mut vr.ausgaben, raus.max(8))?;
    for (nr, ((adresse, laenge), o)) in gewichte.iter().zip(&gew_lage).enumerate() {
        if gew_zeiger[nr].is_some() {
            continue;
        }
        // SAFETY: die Scheibe eines Auftrags, noch geliehen (`auftraege`).
        let w = unsafe { std::slice::from_raw_parts(*adresse as *const u8, *laenge) };
        k.hoch(pe + *o as u64, w)?;
    }
    k.hoch(pe + l_puffer as u64, &puffer)?;
    let mut tafel_gx = vec![0u64; welche.len() * ZEILE_GX];
    let mut tafel_gw = vec![0u64; mit_gw.len().max(1) * ZEILE_GW];
    let (mut breite_gx, mut hoehe_gx, mut breite_gw, mut hoehe_gw) = (1usize, 1usize, 1usize, 1usize);
    let mut gw_nr = 0usize;
    for (j, &i) in welche.iter().enumerate() {
        let (a, pl, l) = (&auftraege[i], &plaene[i], &lagen[j]);
        let pb = |o: usize| pe + (l_puffer + o) as u64;
        let pw = gew_zeiger[gewicht_platz[j]].unwrap_or(pe + gew_lage[gewicht_platz[j]] as u64);
        tafel_gx[j * ZEILE_GX..(j + 1) * ZEILE_GX].copy_from_slice(&[
            pw,
            pb(l[0]),
            pb(l[1]),
            pa + gx_lage[j] as u64,
            a.zeilen as u64,
            a.spalten as u64,
            pl.stapel as u64,
            u64::from(pl.ref_shift),
            u64::from(a.g_frac),
            u64::from(a.gx_frac),
        ]);
        breite_gx = breite_gx.max(a.spalten.div_ceil(KACHEL));
        hoehe_gx = hoehe_gx.max(pl.stapel.div_ceil(KACHEL));
        if !a.summe.is_empty() {
            tafel_gw[gw_nr * ZEILE_GW..(gw_nr + 1) * ZEILE_GW].copy_from_slice(&[
                pb(l[1]),
                pb(l[2]),
                pb(l[3]),
                pa + gw_lage[j] as u64,
                a.zeilen as u64,
                a.spalten as u64,
                pl.stapel as u64,
            ]);
            gw_nr += 1;
            breite_gw = breite_gw.max(a.spalten.div_ceil(KACHEL));
            hoehe_gw = hoehe_gw.max(a.zeilen.div_ceil(KACHEL));
        }
    }
    k.hoch(pe + l_tafel_gx as u64, bytes(tafel_gx.as_ptr() as *const u8, tafel_gx.len() * 8))?;
    k.hoch(pe + l_tafel_gw as u64, bytes(tafel_gw.as_ptr() as *const u8, tafel_gw.len() * 8))?;
    k.warten()?;
    ZEIT[0].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    let zahl32 = |n: usize| u32::try_from(n).map_err(|e| e.to_string());
    let seite = KACHEL_SEITE as u32;
    k.starten_allgemein_z_in(
        0,
        Allgemein::RueckGxKViele,
        &[pe + l_tafel_gx as u64],
        &[ZEILE_GX as i32],
        (zahl32(breite_gx)?, zahl32(hoehe_gx)?, zahl32(welche.len())?),
        (seite, seite),
    )?;
    if !mit_gw.is_empty() {
        k.starten_allgemein_z_in(
            0,
            Allgemein::RueckGwKViele,
            &[pe + l_tafel_gw as u64],
            &[ZEILE_GW as i32],
            (zahl32(breite_gw)?, zahl32(hoehe_gw)?, zahl32(mit_gw.len())?),
            (seite, seite),
        )?;
    }
    // 📌 Die Zielseiten hier vorab anzulegen wie in `auf_karte` brachte nichts
    //    (die Summen der Experten kommen aus `nullfeld_gross`); verworfen.
    let mut alle_gx = vec![0u8; gx_ende];
    k.warten()?;
    ZEIT[1].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    // Alle dL/dx in einem Stueck.
    k.runter(&mut alle_gx, pa)?;
    for (j, &i) in welche.iter().enumerate() {
        let n_gx = plaene[i].stapel * auftraege[i].spalten;
        let o = gx_lage[j];
        ergebnis[i] = alle_gx[o..o + n_gx * 4].as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
    }
    drop(alle_gx);
    // 📌 Alle Summen in einem Stueck ueber den festgehaltenen Puffer zu holen
    //    und danach verteilt zu uebernehmen war langsamer (2026-12-24, am 35B
    //    mit vier Stroemen herunter 200-260 -> 250-320 ms je Ebene); verworfen.
    for &j in &mit_gw {
        let i = welche[j];
        let a = &mut auftraege[i];
        if a.ueberschreiben {
            // SAFETY: als Bytes beschrieben, gleiche Laenge.
            k.runter(unsafe { std::slice::from_raw_parts_mut(a.summe.as_mut_ptr() as *mut u8, a.summe.len() * 8) }, pa + gw_lage[j] as u64)?;
        } else {
            let mut gw = vec![0i64; a.summe.len()];
            // SAFETY: als Bytes beschrieben, gleiche Laenge.
            k.runter(unsafe { std::slice::from_raw_parts_mut(gw.as_mut_ptr() as *mut u8, gw.len() * 8) }, pa + gw_lage[j] as u64)?;
            crate::trainingsschritt::addieren_verteilt(a.summe, &gw);
        }
    }
    ZEIT[2].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    ZEIT[4].fetch_add(welche.len() as u64, Ordering::Relaxed);
    Ok(ergebnis)
}

/// Kachelmass der gekachelten Rueckwegkerne (`RK_KACHEL`, `RK_SEITE` in
/// `kerne.cu`).
#[cfg(any(feature = "cuda", feature = "rocm"))]
const KACHEL: usize = 64;
#[cfg(any(feature = "cuda", feature = "rocm"))]
const KACHEL_SEITE: usize = 16;

/// `MYL_RUECK_ALT` gesetzt: die alten Kerne (nur zum Vergleichen).
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn kacheln_aus() -> bool {
    static AUS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AUS.get_or_init(|| std::env::var_os("MYL_RUECK_ALT").is_some())
}

/// Je Zeile `i` der groesste Betrag von `g` (Stapel x `zeilen`) ueber alle
/// Positionen, dazu der groesste Betrag von `x`; verteilt auf die Kerne der
/// CPU (2026-12-24).
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn groesste_betraege(g: &[i32], zeilen: usize, x: &[i16]) -> (Vec<u64>, u64) {
    let stapel = g.len() / zeilen.max(1);
    // 📌 Kleine Auftraege in einem Faden (2026-12-24): Die Experten eines
    //    Gemischs rufen das hier hunderte Male je Ebene mit wenigen Token;
    //    Faeden je Aufruf zu starten kostete mehr als die Rechnung (der
    //    Rueckweg der Experten am 35B wurde 1,1 -> 3,9 s langsamer).
    if g.len() + x.len() < (1 << 20) {
        let mut gross = vec![0u64; zeilen];
        for zeile in g.chunks_exact(zeilen.max(1)) {
            for (m, v) in gross.iter_mut().zip(zeile) {
                *m = (*m).max(u64::from(v.unsigned_abs()));
            }
        }
        return (gross, x.iter().map(|v| u64::from(v.unsigned_abs())).max().unwrap_or(0));
    }
    let faeden = crate::linear::kerngrenze().clamp(1, 32);
    let je = zeilen.div_ceil(faeden).max(1);
    let mut gross = vec![0u64; zeilen];
    let je_x = x.len().div_ceil(faeden).max(1);
    let x_gross = std::thread::scope(|bereich| {
        for (t, stueck) in gross.chunks_mut(je).enumerate() {
            bereich.spawn(move || {
                let a = t * je;
                for b in 0..stapel {
                    let zeile = &g[b * zeilen + a..b * zeilen + a + stueck.len()];
                    for (m, v) in stueck.iter_mut().zip(zeile) {
                        *m = (*m).max(u64::from(v.unsigned_abs()));
                    }
                }
            });
        }
        let griffe: Vec<_> = x
            .chunks(je_x)
            .map(|c| bereich.spawn(move || c.iter().map(|v| u64::from(v.unsigned_abs())).max().unwrap_or(0)))
            .collect();
        griffe.into_iter().map(|h| h.join().unwrap_or(u64::MAX)).max().unwrap_or(0)
    });
    (gross, x_gross)
}

/// Schreibt Nullen in `feld`, verteilt auf die Kerne der CPU: legt die Seiten
/// frisch belegten Speichers an (2026-12-24).
#[cfg(any(feature = "cuda", feature = "rocm"))]
fn seiten_anlegen<T: Copy + Default + Send>(feld: &mut [T]) {
    let faeden = crate::linear::kerngrenze().clamp(1, 32);
    if feld.len() < (1 << 20) || faeden < 2 {
        feld.fill(T::default());
        return;
    }
    let je = feld.len().div_ceil(faeden);
    std::thread::scope(|bereich| {
        for stueck in feld.chunks_mut(je) {
            bereich.spawn(move || stueck.fill(T::default()));
        }
    });
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
#[allow(clippy::too_many_arguments)]
fn auf_karte(
    k: &super::treiber::Karte,
    w: &[i8],
    shifts: &[u8],
    zeilen: usize,
    spalten: usize,
    g: &[i32],
    x: &[i16],
    g_frac: u8,
    gx_frac: u8,
    begrenzt: bool,
    ueberschreiben: bool,
    summe: &mut [i64],
) -> Result<Vec<i32>, String> {
    use super::treiber::Allgemein;
    let stapel = g.len() / zeilen;
    if stapel == 0 {
        return Ok(Vec::new());
    }
    let zahl = |n: usize| i32::try_from(n).map_err(|e| e.to_string());
    let ref_shift = *shifts.iter().max().expect("zeilen > 0");
    // ⚑ **Die behaltenen Puffer der Karte** (`Vorrat`) statt eigener
    //   Belegungen: Ein Schritt ruft das hier rund tausendmal, und Belegen auf
    //   der Karte kostet je Aufruf Verwaltung. Gehalten unter der Sperre der
    //   Karte; jeder Aufruf laedt alles neu hoch.
    // ⚑ **Die Schranken der gekachelten Kerne** (2026-12-24), vor dem
    //   Hochladen auf der CPU: `dL/dx` summiert in 64 Bit, wenn keine Summe
    //   int64 verlassen kann; `dL/dW` kappt nur in den Zeilenkacheln, in denen
    //   ein Produkt die Grenze von int32 erreichen kann. Sonst die alten Kerne.
    let (gross, x_gross) = groesste_betraege(g, zeilen, x);
    let ausrichtung = shifts.iter().map(|s| ref_shift - s).max().unwrap_or(0);
    let schranke: u128 = gross.iter().zip(shifts).map(|(m, s)| (u128::from(*m) * 128) << (ref_shift - s)).sum();
    let alt = kacheln_aus();
    let gx_in_64 = !alt && ausrichtung <= 24 && schranke <= i64::MAX as u128;
    let kappen: Vec<u8> = gross
        .chunks(KACHEL)
        .map(|c| u8::from(begrenzt && c.iter().any(|m| m * x_gross > i32::MAX as u64)))
        .collect();
    let a = super::ausgerichtet;
    let (lw, ls) = (0usize, a(w.len()));
    let lg = ls + a(shifts.len());
    let lx = lg + a(g.len() * 4);
    let lk = lx + a(x.len() * 2);
    let rein = lk + a(kappen.len());
    let mit_gw = !summe.is_empty();
    let (lgx, lgw) = (0usize, a(stapel * spalten * 4));
    let raus = lgw + if mit_gw { a(zeilen * spalten * 8) } else { 0 };
    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let vr = &mut *vorrat;
    let uhr = std::time::Instant::now();
    let pe = k.mindestens(&mut vr.eingaben, rein)?;
    let pa = k.mindestens(&mut vr.ausgaben, raus)?;
    let (pw, ps, pg, px, pk) = (
        pe + lw as u64,
        pe + ls as u64,
        pe + lg as u64,
        pe + lx as u64,
        pe + lk as u64,
    );
    let (pgx, pgw) = (pa + lgx as u64, pa + lgw as u64);
    // SAFETY: i8, i32 und i16 als Bytes gelesen, gleiche Laenge.
    let bytes_w = unsafe { std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len()) };
    let bytes_g = unsafe { std::slice::from_raw_parts(g.as_ptr() as *const u8, g.len() * 4) };
    let bytes_x = unsafe { std::slice::from_raw_parts(x.as_ptr() as *const u8, x.len() * 2) };
    k.hoch(pw, bytes_w)?;
    k.hoch(ps, shifts)?;
    k.hoch(pg, bytes_g)?;
    k.hoch(px, bytes_x)?;
    k.hoch(pk, &kappen)?;
    k.warten()?;
    ZEIT[0].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    const FAEDEN: u32 = 256;
    let breite = u32::try_from(spalten.div_ceil(FAEDEN as usize)).map_err(|e| e.to_string())?;
    let (zs, ss, st) = (zahl(zeilen)?, zahl(spalten)?, zahl(stapel)?);
    let kacheln = |n: usize| u32::try_from(n.div_ceil(KACHEL)).map_err(|e| e.to_string());
    let seite = KACHEL_SEITE as u32;
    if gx_in_64 {
        k.starten_allgemein(
            Allgemein::RueckGxK,
            &[pw, ps, pg, pgx],
            &[zs, ss, st, i32::from(ref_shift), i32::from(g_frac), i32::from(gx_frac)],
            (kacheln(spalten)?, kacheln(stapel)?),
            (seite, seite),
        )?;
    } else {
    k.starten_allgemein(
        Allgemein::RueckGx,
        &[pw, ps, pg, pgx],
        &[
            zs,
            ss,
            st,
            i32::from(ref_shift),
            i32::from(g_frac),
            i32::from(gx_frac),
        ],
        (breite, u32::try_from(stapel).map_err(|e| e.to_string())?),
        (FAEDEN, 1),
    )?;
    }
    if mit_gw && !alt {
        k.starten_allgemein(
            Allgemein::RueckGwK,
            &[pg, px, pk, pgw],
            &[zs, ss, st],
            (kacheln(spalten)?, kacheln(zeilen)?),
            (seite, seite),
        )?;
    } else if mit_gw {
        k.starten_allgemein(
            Allgemein::RueckGw,
            &[pg, px, pgw],
            &[zs, ss, st, i32::from(begrenzt)],
            (breite, u32::try_from(zeilen).map_err(|e| e.to_string())?),
            (FAEDEN, 1),
        )?;
    }
    // ⚑ **Die Zielseiten anlegen, waehrend die Kerne rechnen** (2026-12-24):
    //   Frisch belegter Speicher bekommt seine Seiten erst beim ersten
    //   Schreiben, und beim Herunterladen legte der Treiber sie einzeln an
    //   (2 GB/s statt 11). Hier schreiben alle Kerne der CPU Nullen hinein,
    //   gleichzeitig mit der Karte; das Herunterladen ueberschreibt sie.
    //   📌 `vec![0; n]` beruehrt keine Seite (der Speicher kommt genullt vom
    //   System); `resize` dagegen schriebe sie hier in einem Faden an.
    let mut gx = vec![0i32; stapel * spalten];
    let null = ueberschreiben;
    let mut gw = if null || !mit_gw { Vec::new() } else { vec![0i64; zeilen * spalten] };
    seiten_anlegen(&mut gx);
    if mit_gw {
        if null {
            seiten_anlegen(summe);
        } else {
            seiten_anlegen(&mut gw);
        }
    }
    k.warten()?;
    ZEIT[1].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    // SAFETY: als Bytes beschrieben, gleiche Laenge.
    k.runter(
        unsafe { std::slice::from_raw_parts_mut(gx.as_mut_ptr() as *mut u8, gx.len() * 4) },
        pgx,
    )?;
    if !mit_gw {
        ZEIT[2].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
        ZEIT[4].fetch_add(1, Ordering::Relaxed);
        return Ok(gx);
    }
    // ⚑ Sagt der Aufrufer, seine Summe sei neu (null; die Summen eines
    //   Experten zu Beginn einer Gruppe), kommt `dL/dW` direkt hinein: kein
    //   Zwischenfeld und keine Addition (gemessen: das Aufaddieren kostete mehr
    //   als die Kerne). 📌 Nicht durch Nachsehen: Das Lesen frisch belegter
    //   Seiten band sie an die Nullseite, und das Schreiben danach kopierte jede
    //   (herunter 10 → 30 s). Sonst wie bisher addiert.
    let ziel: &mut [i64] = if null { summe } else { &mut gw };
    // 📌 Ueber den festgehaltenen Zwischenpuffer (`runter_ueber_puffer`) mit
    //    anschliessender Kopie war es langsamer (12 → 16 s je Schritt); der
    //    Treiber verschraenkt beim direkten Weg Uebertragung und Kopie selbst.
    // SAFETY: als Bytes beschrieben, gleiche Laenge.
    k.runter(
        unsafe { std::slice::from_raw_parts_mut(ziel.as_mut_ptr() as *mut u8, ziel.len() * 8) },
        pgw,
    )?;
    ZEIT[2].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    if !null {
        for (s, d) in summe.iter_mut().zip(&gw) {
            *s += *d;
        }
    }
    ZEIT[3].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    ZEIT[4].fetch_add(1, Ordering::Relaxed);
    Ok(gx)
}

/// **Der Rueckweg der Rekurrenz fuer viele Zustandskoepfe auf der Karte**
/// (2026-12-19): je Paar aus Folge und Wertkopf ein Block, dieselben Zahlen
/// wie [`crate::zustandsrueckweg::kopf_rueckwaerts`] (Probe
/// `zustandsrueckweg_der_karte_gleich_der_cpu`). `Err`, wenn keine Karte
/// rechnen darf oder die Masse nicht passen; dann rechnet der Aufrufer auf
/// der CPU. Die Karte haelt jeden `ABSTAND`-ten Zustand (das Neurechnen ist
/// dieselbe Rechnung, der Abstand aendert keine Zahl).
pub fn zustand_koepfe_rueckwaerts(
    karte: usize,
    folgen: &[&crate::zustandsrueckweg::Kopffolge],
    d_aus: &[&[Vec<i32>]],
) -> Result<Vec<crate::zustandsrueckweg::Kopfgradienten>, String> {
    if folgen.is_empty() {
        return Ok(Vec::new());
    }
    if folgen.len() != d_aus.len() {
        return Err("zustand_koepfe_rueckwaerts: je Folge ein Gradient".into());
    }
    let (sd, wd) = (folgen[0].schluessel_dim, folgen[0].wert_dim);
    if sd == 0 || wd == 0 || sd > 256 || wd > 256 {
        return Err("zustand_koepfe_rueckwaerts: Kopf breiter als 256".into());
    }
    for (f, d) in folgen.iter().zip(d_aus) {
        let n = f.len();
        if f.schluessel_dim != sd
            || f.wert_dim != wd
            || f.q.len() != n
            || f.k.len() != n
            || f.v.len() != n
            || f.beta.len() != n
            || d.len() != n
            || f.q.iter().chain(&f.k).any(|x| x.len() != sd)
            || f.v.iter().any(|x| x.len() != wd)
            || d.iter().any(|x| x.len() != wd)
        {
            return Err("zustand_koepfe_rueckwaerts: Masse passen nicht".into());
        }
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = karte;
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        let karten: Vec<&'static super::treiber::Karte> =
            super::verbund().karten.iter().filter(|k| k.darf_rechnen()).collect();
        if karten.is_empty() {
            return Err("keine Karte bereit".into());
        }
        if karten.iter().any(|k| k.nachgebildet()) {
            return Err("die nachgebildete Karte kennt den Rueckweg nicht".into());
        }
        // ⚑ **Die Paare auf alle bereiten Karten verteilt** (2026-12-21): Jedes
        //   Paar aus Folge und Kopf ist ein eigener Block ohne Abhaengigkeit,
        //   also dieselben Zahlen; auf einer Karte lag die Rekurrenz bei 3,6 s
        //   je Ebene und Schritt (35B, 16 Folgen), die zweite stand still.
        let n_k = karten.len().min(folgen.len());
        if n_k <= 1 {
            return zustand_auf_karte(karten[karte % karten.len()], folgen, d_aus, sd, wd);
        }
        let je = folgen.len().div_ceil(n_k);
        let teile: Vec<Result<Vec<crate::zustandsrueckweg::Kopfgradienten>, String>> = std::thread::scope(|bereich| {
            let griffe: Vec<_> = (0..n_k)
                .map(|i| {
                    let (von, bis) = (i * je, ((i + 1) * je).min(folgen.len()));
                    let k = karten[(karte + i) % karten.len()];
                    bereich.spawn(move || zustand_auf_karte(k, &folgen[von..bis], &d_aus[von..bis], sd, wd))
                })
                .collect();
            griffe.into_iter().map(|g| g.join().unwrap_or_else(|p| std::panic::resume_unwind(p))).collect()
        });
        let mut alle = Vec::with_capacity(folgen.len());
        for t in teile {
            alle.extend(t?);
        }
        Ok(alle)
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn zustand_auf_karte(
    k: &super::treiber::Karte,
    folgen: &[&crate::zustandsrueckweg::Kopffolge],
    d_aus: &[&[Vec<i32>]],
    sd: usize,
    wd: usize,
) -> Result<Vec<crate::zustandsrueckweg::Kopfgradienten>, String> {
    use super::treiber::Allgemein;
    const ABSTAND: usize = 16;
    let paare = folgen.len();
    let mut anfang = Vec::with_capacity(paare + 1);
    anfang.push(0i32);
    let mut n_max = 0usize;
    for f in folgen {
        n_max = n_max.max(f.len());
        let naechster = anfang[anfang.len() - 1] as usize + f.len();
        anfang.push(i32::try_from(naechster).map_err(|e| e.to_string())?);
    }
    let token = *anfang.last().expect("ein Eintrag") as usize;
    if token == 0 {
        return Ok(folgen.iter().map(|_| leer_gradienten()).collect());
    }
    let flach16 = |teil: &dyn Fn(&crate::zustandsrueckweg::Kopffolge) -> &Vec<Vec<i16>>| -> Vec<i16> {
        folgen.iter().flat_map(|f| teil(f).iter().flatten().copied()).collect()
    };
    let q = flach16(&|f| &f.q);
    let kk = flach16(&|f| &f.k);
    let v = flach16(&|f| &f.v);
    let g: Vec<i64> = folgen.iter().flat_map(|f| f.g.iter().copied()).collect();
    let beta: Vec<i16> = folgen.iter().flat_map(|f| f.beta.iter().copied()).collect();
    let d: Vec<i32> = d_aus.iter().flat_map(|d| d.iter().flatten().copied()).collect();
    let gehalten = n_max.div_ceil(ABSTAND);
    let s = sd * wd;
    let arbeit_je = s * (2 + gehalten + 3 * ABSTAND) + 2 * ABSTAND * wd;
    let a = super::ausgerichtet;
    let als_bytes = |p: *const u8, n: usize| unsafe { std::slice::from_raw_parts(p, n) };
    // Eingaben
    let lq = 0usize;
    let lk = lq + a(q.len() * 2);
    let lv = lk + a(kk.len() * 2);
    let ld = lv + a(v.len() * 2);
    let lg = ld + a(d.len() * 4);
    let lb = lg + a(g.len() * 8);
    let la = lb + a(beta.len() * 2);
    let rein = la + a(anfang.len() * 4);
    // Ausgaben und Arbeit
    let (odq, odk) = (0usize, a(token * sd * 4));
    let odv = odk + a(token * sd * 4);
    let odg = odv + a(token * wd * 4);
    let odb = odg + a(token * 4);
    let oar = odb + a(token * 4);
    let raus = oar + a(paare * arbeit_je * 8);
    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let vr = &mut *vorrat;
    let pe = k.mindestens(&mut vr.eingaben, rein)?;
    let pa = k.mindestens(&mut vr.ausgaben, raus)?;
    k.hoch(pe + lq as u64, als_bytes(q.as_ptr() as *const u8, q.len() * 2))?;
    k.hoch(pe + lk as u64, als_bytes(kk.as_ptr() as *const u8, kk.len() * 2))?;
    k.hoch(pe + lv as u64, als_bytes(v.as_ptr() as *const u8, v.len() * 2))?;
    k.hoch(pe + ld as u64, als_bytes(d.as_ptr() as *const u8, d.len() * 4))?;
    k.hoch(pe + lg as u64, als_bytes(g.as_ptr() as *const u8, g.len() * 8))?;
    k.hoch(pe + lb as u64, als_bytes(beta.as_ptr() as *const u8, beta.len() * 2))?;
    k.hoch(pe + la as u64, als_bytes(anfang.as_ptr() as *const u8, anfang.len() * 4))?;
    let zahl = |n: usize| i32::try_from(n).map_err(|e| e.to_string());
    // ⚑ Immer 1024 Faeden (`ZR_FAEDEN` in `kerne.cu`, 2026-12-24): die
    //   Zeilenphasen rechnen je Warp, die Spaltenphasen mit den Zeilen auf
    //   Gruppen geteilt (`sd`, `wd` bis 256, oben geprueft).
    let faeden = 1024u32;
    k.starten_allgemein(
        Allgemein::ZustandRueck,
        &[
            pe + lq as u64,
            pe + lk as u64,
            pe + lv as u64,
            pe + ld as u64,
            pe + lg as u64,
            pe + lb as u64,
            pa + odq as u64,
            pa + odk as u64,
            pa + odv as u64,
            pa + odg as u64,
            pa + odb as u64,
            pe + la as u64,
            pa + oar as u64,
        ],
        &[
            zahl(sd)?,
            zahl(wd)?,
            zahl(ABSTAND)?,
            zahl(gehalten)?,
            zahl(arbeit_je & 0x7fff_ffff)?,
            zahl(arbeit_je >> 31)?,
        ],
        (u32::try_from(paare).map_err(|e| e.to_string())?, 1),
        (faeden, 1),
    )?;
    k.warten()?;
    let runter32 = |ort: usize, n: usize| -> Result<Vec<i32>, String> {
        let mut aus = vec![0i32; n];
        // SAFETY: als Bytes beschrieben, gleiche Laenge.
        k.runter(unsafe { std::slice::from_raw_parts_mut(aus.as_mut_ptr() as *mut u8, n * 4) }, pa + ort as u64)?;
        Ok(aus)
    };
    let (dq, dk, dv, dg, db) = (
        runter32(odq, token * sd)?,
        runter32(odk, token * sd)?,
        runter32(odv, token * wd)?,
        runter32(odg, token)?,
        runter32(odb, token)?,
    );
    drop(vorrat);
    Ok(folgen
        .iter()
        .enumerate()
        .map(|(p, f)| {
            let t0 = anfang[p] as usize;
            let n = f.len();
            crate::zustandsrueckweg::Kopfgradienten {
                q: (0..n).map(|t| dq[(t0 + t) * sd..(t0 + t + 1) * sd].to_vec()).collect(),
                k: (0..n).map(|t| dk[(t0 + t) * sd..(t0 + t + 1) * sd].to_vec()).collect(),
                v: (0..n).map(|t| dv[(t0 + t) * wd..(t0 + t + 1) * wd].to_vec()).collect(),
                g: dg[t0..t0 + n].to_vec(),
                beta: db[t0..t0 + n].to_vec(),
            }
        })
        .collect())
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn leer_gradienten() -> crate::zustandsrueckweg::Kopfgradienten {
    crate::zustandsrueckweg::Kopfgradienten { q: Vec::new(), k: Vec::new(), v: Vec::new(), g: Vec::new(), beta: Vec::new() }
}

/// **Was der Kern der Aufmerksamkeit rueckwaerts fuer eine Folge braucht**
/// (2026-12-24, [`achtung_rueckwaerts`]). `g` und `q` je Position, Kopf und
/// Dimension; `k` und `v` je Position, KV-Kopf und Dimension; `p` je Kopf
/// dreieckig (Kopf `h` ab `h * t_len (t_len + 1) / 2`, Abfrage `t` ab
/// `t (t + 1) / 2`, dann `j = 0..=t`).
pub struct Achtungsrueckweg<'a> {
    pub t_len: usize,
    pub koepfe: usize,
    pub kv_koepfe: usize,
    pub hd: usize,
    pub g: &'a [i32],
    pub q: &'a [i16],
    pub k: &'a [i16],
    pub v: &'a [i16],
    pub p: &'a [i32],
    pub p_frac: u8,
    pub v_frac: u8,
    pub gq_shift: u8,
    pub gk_shift: u8,
    pub score_mult: i64,
}

/// `gq`, `gk` und `gv` des Rueckwegs der Aufmerksamkeit.
pub type Achtungsgradienten = (Vec<i32>, Vec<i64>, Vec<i64>);

/// **Der Kern der Aufmerksamkeit rueckwaerts auf der Karte** (2026-12-24):
/// fuer jede Abfrage jedes Kopfes dieselbe Rechnung wie
/// `backward::attention_backward_dazu`, ueber alle Abfragen summiert. Gibt
/// `gq` je Position, Kopf und Dimension und die Summen `gk`, `gv` je
/// Position, KV-Kopf und Dimension. `Err`, wenn keine Karte rechnet oder die
/// Masse nicht passen (dann rechnet der Aufrufer auf der CPU).
pub fn achtung_rueckwaerts(karte: usize, a: &Achtungsrueckweg<'_>) -> Result<Achtungsgradienten, String> {
    let (n_q, n_kv) = (a.t_len * a.koepfe * a.hd, a.t_len * a.kv_koepfe * a.hd);
    let n_p = a.koepfe * a.t_len * (a.t_len + 1) / 2;
    if a.t_len == 0 || a.hd == 0 || a.hd > 256 || a.kv_koepfe == 0 || !a.koepfe.is_multiple_of(a.kv_koepfe) {
        return Err("achtung_rueckwaerts: Masse passen nicht".into());
    }
    if a.g.len() != n_q || a.q.len() != n_q || a.k.len() != n_kv || a.v.len() != n_kv || a.p.len() != n_p {
        return Err("achtung_rueckwaerts: Laengen passen nicht".into());
    }
    // Dreiecke ueber 1 GB je Feld (sehr lange Folgen) rechnet die CPU.
    if n_p > (1 << 28) || i32::try_from(a.score_mult).is_err() {
        return Err("achtung_rueckwaerts: zu gross fuer die Karte".into());
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = karte;
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        let karten: Vec<&'static super::treiber::Karte> = super::verbund().karten.iter().filter(|k| k.darf_rechnen()).collect();
        if karten.is_empty() {
            return Err("keine Karte bereit".into());
        }
        let k = karten[karte % karten.len()];
        if k.nachgebildet() {
            return Err("die nachgebildete Karte kennt den Rueckweg nicht".into());
        }
        achtung_auf_karte(k, a, n_q, n_kv, n_p)
    }
}

#[cfg(any(feature = "cuda", feature = "rocm"))]
fn achtung_auf_karte(
    k: &super::treiber::Karte,
    a: &Achtungsrueckweg<'_>,
    n_q: usize,
    n_kv: usize,
    n_p: usize,
) -> Result<Achtungsgradienten, String> {
    use super::treiber::Allgemein;
    let zahl = |n: usize| i32::try_from(n).map_err(|e| e.to_string());
    let au = super::ausgerichtet;
    let (lg, lq) = (0usize, au(n_q * 4));
    let lk = lq + au(n_q * 2);
    let lv = lk + au(n_kv * 2);
    let lp = lv + au(n_kv * 2);
    let rein = lp + au(n_p * 4);
    let (lgq, lgk) = (0usize, au(n_q * 4));
    let lgv = lgk + au(n_kv * 8);
    let raus = lgv + au(n_kv * 8);
    let als_bytes = |p: *const u8, n: usize| -> &[u8] {
        // SAFETY: ganze Zahlen als Bytes gelesen, gleiche Laenge.
        unsafe { std::slice::from_raw_parts(p, n) }
    };
    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let vr = &mut *vorrat;
    let pe = k.mindestens(&mut vr.eingaben, rein)?;
    let pa = k.mindestens(&mut vr.ausgaben, raus)?;
    let pgs = k.mindestens(&mut vr.betraege, n_p * 4)?;
    let (pg, pq, pk, pv, pp) = (pe + lg as u64, pe + lq as u64, pe + lk as u64, pe + lv as u64, pe + lp as u64);
    let (pgq, pgk, pgv) = (pa + lgq as u64, pa + lgk as u64, pa + lgv as u64);
    k.hoch(pg, als_bytes(a.g.as_ptr() as *const u8, n_q * 4))?;
    k.hoch(pq, als_bytes(a.q.as_ptr() as *const u8, n_q * 2))?;
    k.hoch(pk, als_bytes(a.k.as_ptr() as *const u8, n_kv * 2))?;
    k.hoch(pv, als_bytes(a.v.as_ptr() as *const u8, n_kv * 2))?;
    k.hoch(pp, als_bytes(a.p.as_ptr() as *const u8, n_p * 4))?;
    let (t, h, kv, hd) = (zahl(a.t_len)?, zahl(a.koepfe)?, zahl(a.kv_koepfe)?, zahl(a.hd)?);
    let (pf, vf, qs, ks, sm) = (i32::from(a.p_frac), i32::from(a.v_frac), i32::from(a.gq_shift), i32::from(a.gk_shift), a.score_mult as i32);
    let breit = |n: usize| u32::try_from(n).map_err(|e| e.to_string());
    k.starten_allgemein(Allgemein::AchtungRueckA, &[pg, pk, pv, pp, pgs, pgq], &[t, h, kv, hd, pf, vf, qs, sm], (breit(a.t_len)?, breit(a.koepfe)?), (256, 1))?;
    k.starten_allgemein(Allgemein::AchtungRueckB, &[pg, pq, pp, pgs, pgk, pgv], &[t, h, kv, hd, pf, ks, sm], (breit(a.t_len)?, breit(a.kv_koepfe)?), (breit(a.hd)?, 1))?;
    let mut gq = vec![0i32; n_q];
    let mut gk = vec![0i64; n_kv];
    let mut gv = vec![0i64; n_kv];
    seiten_anlegen(&mut gq);
    seiten_anlegen(&mut gk);
    seiten_anlegen(&mut gv);
    k.warten()?;
    // SAFETY: als Bytes beschrieben, gleiche Laenge.
    k.runter(unsafe { std::slice::from_raw_parts_mut(gq.as_mut_ptr() as *mut u8, n_q * 4) }, pgq)?;
    k.runter(unsafe { std::slice::from_raw_parts_mut(gk.as_mut_ptr() as *mut u8, n_kv * 8) }, pgk)?;
    k.runter(unsafe { std::slice::from_raw_parts_mut(gv.as_mut_ptr() as *mut u8, n_kv * 8) }, pgv)?;
    Ok((gq, gk, gv))
}

/// **Der Kern der Aufmerksamkeit vorwaerts mit Spur auf der Karte**
/// (2026-12-24): fuer jede Abfrage `t` jedes Kopfes dieselbe Rechnung wie
/// `attention::attention_int_mit_spur` ueber die Schluessel `0..=t`. `q` je
/// Position, Kopf und Dimension, `k` und `v` je Position, KV-Kopf und
/// Dimension. Gibt die Ausgabe je Position, Kopf und Dimension und die
/// Wahrscheinlichkeiten dreieckig je Kopf (wie [`Achtungsrueckweg::p`]).
#[allow(clippy::too_many_arguments)]
pub fn achtung_vorwaerts(
    karte: usize,
    t_len: usize,
    koepfe: usize,
    kv_koepfe: usize,
    hd: usize,
    q: &[i16],
    k: &[i16],
    v: &[i16],
    score_mult: i64,
    score_shift: u8,
    exp_lut: &[i16],
    lut_shift: u8,
    p_frac: u8,
) -> Result<(Vec<i16>, Vec<i32>), String> {
    let (n_q, n_kv) = (t_len * koepfe * hd, t_len * kv_koepfe * hd);
    let n_p = koepfe * t_len * (t_len + 1) / 2;
    if t_len == 0 || hd == 0 || hd > 256 || kv_koepfe == 0 || !koepfe.is_multiple_of(kv_koepfe) || exp_lut.is_empty() {
        return Err("achtung_vorwaerts: Masse passen nicht".into());
    }
    if q.len() != n_q || k.len() != n_kv || v.len() != n_kv {
        return Err("achtung_vorwaerts: Laengen passen nicht".into());
    }
    if n_p > (1 << 28) || i32::try_from(score_mult).is_err() || p_frac > 30 {
        return Err("achtung_vorwaerts: zu gross fuer die Karte".into());
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = (karte, score_shift, lut_shift);
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        use super::treiber::Allgemein;
        let karten: Vec<&'static super::treiber::Karte> = super::verbund().karten.iter().filter(|k| k.darf_rechnen()).collect();
        if karten.is_empty() {
            return Err("keine Karte bereit".into());
        }
        let kk = karten[karte % karten.len()];
        if kk.nachgebildet() {
            return Err("die nachgebildete Karte kennt diesen Kern nicht".into());
        }
        let zahl = |n: usize| i32::try_from(n).map_err(|e| e.to_string());
        let au = super::ausgerichtet;
        let (lq, lk) = (0usize, au(n_q * 2));
        let lv = lk + au(n_kv * 2);
        let ll = lv + au(n_kv * 2);
        let rein = ll + au(exp_lut.len() * 2);
        let (lp, la) = (0usize, au(n_p * 4));
        let raus = la + au(n_q * 2);
        let bytes16 = |x: &[i16]| -> &[u8] {
            // SAFETY: i16 als Bytes gelesen, gleiche Laenge.
            unsafe { std::slice::from_raw_parts(x.as_ptr() as *const u8, x.len() * 2) }
        };
        let mut vorrat = kk.sperre.lock().unwrap_or_else(|e| e.into_inner());
        kk.aktivieren()?;
        let vr = &mut *vorrat;
        let pe = kk.mindestens(&mut vr.eingaben, rein)?;
        let pa = kk.mindestens(&mut vr.ausgaben, raus)?;
        let (pq, pk, pv, pl) = (pe + lq as u64, pe + lk as u64, pe + lv as u64, pe + ll as u64);
        let (pp, paus) = (pa + lp as u64, pa + la as u64);
        kk.hoch(pq, bytes16(q))?;
        kk.hoch(pk, bytes16(k))?;
        kk.hoch(pv, bytes16(v))?;
        kk.hoch(pl, bytes16(exp_lut))?;
        let breit = |n: usize| u32::try_from(n).map_err(|e| e.to_string());
        kk.starten_allgemein(
            Allgemein::AchtungVor,
            &[pq, pk, pv, pl, pp, paus],
            &[zahl(t_len)?, zahl(koepfe)?, zahl(kv_koepfe)?, zahl(hd)?, score_mult as i32, i32::from(score_shift), zahl(exp_lut.len())?, i32::from(lut_shift), i32::from(p_frac)],
            (breit(t_len)?, breit(koepfe)?),
            (256, 1),
        )?;
        let mut aus = vec![0i16; n_q];
        let mut p = vec![0i32; n_p];
        seiten_anlegen(&mut aus);
        seiten_anlegen(&mut p);
        kk.warten()?;
        // SAFETY: als Bytes beschrieben, gleiche Laenge.
        kk.runter(unsafe { std::slice::from_raw_parts_mut(aus.as_mut_ptr() as *mut u8, n_q * 2) }, paus)?;
        kk.runter(unsafe { std::slice::from_raw_parts_mut(p.as_mut_ptr() as *mut u8, n_p * 4) }, pp)?;
        Ok((aus, p))
    }
}

/// Je Token die rohe Ausgabe und die Skalen je Kopf (`zustand_vorwaerts`).
pub type Zustandsfolge = (Vec<Vec<i16>>, Vec<Vec<u8>>);

/// **Die Rekurrenz einer Zustandsschicht vorwaerts fuer eine Folge auf der
/// Karte** (Training, 2026-12-24): derselbe Kern wie der gebuendelte Vorlauf
/// der Inferenz (`myl_zustand_spalten_folge`, der Zustand in Registern), ab
/// leerem Zustand; die rohen Summen je Spalte (128 Bit) kommen herunter, und
/// die Ausgangsskala je Token und Kopf rechnet dieselbe Funktion wie
/// `zustandsschicht::schritte_fenster` (`ausgabe_skalieren`). Je Token: `q`
/// und `k` (Schluesselkoepfe mal `sd`), `v` (Wertkoepfe mal `wd`), Zerfall
/// und Beta je Wertkopf. Gibt je Token die rohe Ausgabe und die Skalen je
/// Kopf, wie `schritte_fenster`. `Err` ohne Karte oder bei Massen, die der
/// Kern nicht traegt (`sd` ueber 128, `wd` kein Vielfaches von 8).
#[allow(clippy::too_many_arguments)]
pub fn zustand_vorwaerts(
    karte: usize,
    token: usize,
    koepfe: usize,
    schluessel_koepfe: usize,
    sd: usize,
    wd: usize,
    q: &[i16],
    k: &[i16],
    v: &[i16],
    g: &[i64],
    beta: &[i16],
) -> Result<Zustandsfolge, String> {
    if token == 0 || sd == 0 || sd > 128 || wd == 0 || !wd.is_multiple_of(8) || schluessel_koepfe == 0 || !koepfe.is_multiple_of(schluessel_koepfe) {
        return Err("zustand_vorwaerts: Masse passen nicht".into());
    }
    let (n_qk, n_v, n_h) = (token * schluessel_koepfe * sd, token * koepfe * wd, token * koepfe);
    if q.len() != n_qk || k.len() != n_qk || v.len() != n_v || g.len() != n_h || beta.len() != n_h {
        return Err("zustand_vorwaerts: Laengen passen nicht".into());
    }
    #[cfg(not(any(feature = "cuda", feature = "rocm")))]
    {
        let _ = karte;
        Err("ohne Karte uebersetzt".into())
    }
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    {
        use super::treiber::Allgemein;
        use crate::zustandsschicht as zk;
        let karten: Vec<&'static super::treiber::Karte> = super::verbund().karten.iter().filter(|k| k.darf_rechnen()).collect();
        if karten.is_empty() {
            return Err("keine Karte bereit".into());
        }
        let kk = karten[karte % karten.len()];
        if kk.nachgebildet() {
            return Err("die nachgebildete Karte kennt diesen Weg nicht".into());
        }
        const ZEILE: usize = 16;
        let au = super::ausgerichtet;
        let (lq, lk) = (0usize, au(n_qk * 2));
        let lv = lk + au(n_qk * 2);
        let lg = lv + au(n_v * 2);
        let lb = lg + au(n_h * 8);
        let lt = lb + au(n_h * 2);
        let ls = lt + au(token * ZEILE * 8);
        let rein = ls + au(koepfe * sd * wd * 8);
        let raus = token * koepfe * wd * 16;
        let bytes = |p: *const u8, n: usize| -> &[u8] {
            // SAFETY: ganze Zahlen als Bytes gelesen, gleiche Laenge.
            unsafe { std::slice::from_raw_parts(p, n) }
        };
        let mut vorrat = kk.sperre.lock().unwrap_or_else(|e| e.into_inner());
        kk.aktivieren()?;
        let vr = &mut *vorrat;
        let pe = kk.mindestens(&mut vr.eingaben, rein)?;
        let pa = kk.mindestens(&mut vr.ausgaben, raus)?;
        let (pq, pk, pv, pg, pb, pt, ps) = (pe + lq as u64, pe + lk as u64, pe + lv as u64, pe + lg as u64, pe + lb as u64, pe + lt as u64, pe + ls as u64);
        let (sq, sv, sh) = ((schluessel_koepfe * sd * 2) as u64, (koepfe * wd * 2) as u64, koepfe as u64);
        let mut tafel = vec![0u64; token * ZEILE];
        for (t, z) in tafel.as_chunks_mut::<ZEILE>().0.iter_mut().enumerate() {
            let t64 = t as u64;
            z[0] = ps;
            z[1] = pq + t64 * sq;
            z[2] = pk + t64 * sq;
            z[3] = pv + t64 * sv;
            z[4] = pg + t64 * sh * 8;
            z[5] = pb + t64 * sh * 2;
            z[6] = pa + t64 * (koepfe * wd * 16) as u64;
            z[7] = sd as u64;
            z[8] = wd as u64;
            z[9] = (koepfe / schluessel_koepfe) as u64;
            z[10] = u64::from(zk::ZERFALL_FRAC);
            z[11] = u64::from(zk::ZUSTAND_FRAC + zk::NORM_FRAC - zk::INTERN_FRAC);
            z[12] = u64::from(zk::INTERN_FRAC - zk::WERT_FRAC);
            z[13] = u64::from(zk::WERT_FRAC);
            z[14] = u64::from(zk::ZUSTAND_FRAC - zk::NORM_FRAC - zk::INTERN_FRAC);
        }
        kk.hoch(pq, bytes(q.as_ptr() as *const u8, n_qk * 2))?;
        kk.hoch(pk, bytes(k.as_ptr() as *const u8, n_qk * 2))?;
        kk.hoch(pv, bytes(v.as_ptr() as *const u8, n_v * 2))?;
        kk.hoch(pg, bytes(g.as_ptr() as *const u8, n_h * 8))?;
        kk.hoch(pb, bytes(beta.as_ptr() as *const u8, n_h * 2))?;
        kk.hoch(pt, bytes(tafel.as_ptr() as *const u8, tafel.len() * 8))?;
        kk.hoch(ps, &vec![0u8; koepfe * sd * wd * 8])?;
        let breit = |n: usize| u32::try_from(n).map_err(|e| e.to_string());
        kk.starten_allgemein(
            Allgemein::ZustandSpaltenFolge,
            &[pt],
            &[ZEILE as i32, i32::try_from(token).map_err(|e| e.to_string())?],
            (breit(koepfe)?, breit(wd / 8)?),
            (32, 4),
        )?;
        let mut roh = vec![0u64; token * koepfe * wd * 2];
        seiten_anlegen(&mut roh);
        kk.warten()?;
        // SAFETY: als Bytes beschrieben, gleiche Laenge.
        kk.runter(unsafe { std::slice::from_raw_parts_mut(roh.as_mut_ptr() as *mut u8, roh.len() * 8) }, pa)?;
        drop(vorrat);
        // Die Ausgangsskala je Token und Kopf, wie `schritte_fenster`.
        let faeden = crate::fadenpool::faeden();
        let je_token: Vec<(Vec<i16>, Vec<u8>)> = crate::fadenpool::verteilen(token, faeden, |t| {
            let mut aus = vec![0i16; koepfe * wd];
            let mut fracs = vec![0u8; koepfe];
            let mut akkus = vec![0i128; wd];
            for h in 0..koepfe {
                for (b, a) in akkus.iter_mut().enumerate() {
                    let i = ((t * koepfe + h) * wd + b) * 2;
                    *a = ((u128::from(roh[i + 1]) << 64) | u128::from(roh[i])) as i128;
                }
                fracs[h] = zk::ausgabe_skalieren(&akkus, &mut aus[h * wd..(h + 1) * wd]);
            }
            (aus, fracs)
        });
        Ok(je_token.into_iter().unzip())
    }
}

#[cfg(all(test, any(feature = "cuda", feature = "rocm")))]
mod proben {
    /// ⛔️ **Der Rueckweg der Rekurrenz auf der Karte ist der der CPU**, Zahl
    /// fuer Zahl gegen `kopf_rueckwaerts`: Koepfe 16 x 16 und 128 x 128,
    /// Folgen von 1 bis ueber mehrere gehaltene Abschnitte, Zerfaelle auch
    /// ueber 1 (der breite Zweig des Verblassens). Ohne Karte uebersprungen.
    #[test]
    fn zustandsrueckweg_der_karte_gleich_der_cpu() {
        use crate::zustandsrueckweg::{kopf_rueckwaerts, Kopffolge};
        let mut zustand = 0x2545_f491_4f6c_dd1du64;
        let mut zahl = |von: i64, bis: i64| -> i64 {
            zustand ^= zustand << 13;
            zustand ^= zustand >> 7;
            zustand ^= zustand << 17;
            von + (zustand % (bis - von + 1) as u64) as i64
        };
        for (sd, wd, laengen) in [(16usize, 16usize, vec![1usize, 7, 16, 17, 40]), (128, 128, vec![33, 5])] {
            let mut folgen = Vec::new();
            let mut grads = Vec::new();
            for &n in &laengen {
                let mut vektor = |b: usize, sp: i64| -> Vec<i16> { (0..b).map(|_| zahl(-sp, sp) as i16).collect() };
                let q: Vec<Vec<i16>> = (0..n).map(|_| vektor(sd, 1400)).collect();
                let k: Vec<Vec<i16>> = (0..n).map(|_| vektor(sd, 1400)).collect();
                let v: Vec<Vec<i16>> = (0..n).map(|_| vektor(wd, 200)).collect();
                let g: Vec<i64> = (0..n)
                    .map(|t| if t % 9 == 4 { (1 << 28) + zahl(1, 1 << 20) } else { zahl((1 << 28) * 6 / 10, (1 << 28) * 99 / 100) })
                    .collect();
                let beta: Vec<i16> = (0..n).map(|_| zahl(64, 230) as i16).collect();
                folgen.push(Kopffolge { schluessel_dim: sd, wert_dim: wd, q, k, v, g, beta });
                grads.push((0..n).map(|_| (0..wd).map(|_| zahl(-(1 << 20), 1 << 20) as i32).collect::<Vec<i32>>()).collect::<Vec<_>>());
            }
            let refs: Vec<&Kopffolge> = folgen.iter().collect();
            let d: Vec<&[Vec<i32>]> = grads.iter().map(|g| g.as_slice()).collect();
            let karte = match super::zustand_koepfe_rueckwaerts(0, &refs, &d) {
                Ok(k) => k,
                Err(m) => {
                    eprintln!("keine Karte ({m}): Probe uebersprungen");
                    return;
                }
            };
            for (i, (f, g)) in folgen.iter().zip(&grads).enumerate() {
                let cpu = kopf_rueckwaerts(f, g, 16);
                assert_eq!(cpu, kopf_rueckwaerts(f, g, 5), "der Abstand aendert keine Zahl");
                assert_eq!(karte[i].v, cpu.v, "{sd}x{wd}, Folge {i}: dv");
                assert_eq!(karte[i].beta, cpu.beta, "{sd}x{wd}, Folge {i}: dbeta");
                assert_eq!(karte[i].q, cpu.q, "{sd}x{wd}, Folge {i}: dq");
                assert_eq!(karte[i].k, cpu.k, "{sd}x{wd}, Folge {i}: dk");
                assert_eq!(karte[i].g, cpu.g, "{sd}x{wd}, Folge {i}: dg");
            }
        }
    }

    /// ⛔️ **Die Rekurrenz vorwaerts auf der Karte ist die der CPU** (2026-12-24),
    /// Zahl fuer Zahl gegen `zustandsschicht::schritte_fenster` ab leerem
    /// Zustand: rohe Ausgabe und Skala je Token und Kopf; Koepfe 128 x 128 mit
    /// Auffaecherung, schmale Koepfe 40 x 96, Zerfaelle an und ueber 1. Ohne
    /// Karte uebersprungen.
    #[test]
    fn zustand_vorwaerts_gleich_der_cpu() {
        use crate::zustandsschicht::{schritte_fenster, Zustand};
        let mut zustand = 0x2545_f491_4f6c_dd1du64;
        let mut zahl = move |von: i64, bis: i64| -> i64 {
            zustand ^= zustand << 13;
            zustand ^= zustand >> 7;
            zustand ^= zustand << 17;
            von + (zustand % (bis - von + 1) as u64) as i64
        };
        for (token, koepfe, sk, sd, wd) in [(37usize, 4usize, 2usize, 128usize, 128usize), (9, 3, 3, 40, 96), (200, 2, 1, 128, 64)] {
            let q: Vec<i16> = (0..token * sk * sd).map(|_| zahl(-1400, 1400) as i16).collect();
            let k: Vec<i16> = (0..token * sk * sd).map(|_| zahl(-1400, 1400) as i16).collect();
            let v: Vec<i16> = (0..token * koepfe * wd).map(|_| zahl(-30000, 30000) as i16).collect();
            let g: Vec<i64> = (0..token * koepfe).map(|i| if i % 9 == 4 { (1 << 28) + zahl(1, 1 << 20) } else { zahl((1 << 28) * 6 / 10, (1 << 28) * 99 / 100) }).collect();
            let beta: Vec<i16> = (0..token * koepfe).map(|_| zahl(64, 230) as i16).collect();
            let (aus, fracs) = match super::zustand_vorwaerts(0, token, koepfe, sk, sd, wd, &q, &k, &v, &g, &beta) {
                Ok(e) => e,
                Err(f) => {
                    eprintln!("keine Karte ({f}): Probe uebersprungen");
                    return;
                }
            };
            let faecher = koepfe / sk;
            let mut zustaende: Vec<Zustand> = (0..koepfe).map(|_| Zustand::leer(sd, wd)).collect();
            let (aus_cpu, fracs_cpu) = schritte_fenster(
                &mut zustaende,
                token,
                |h, t| {
                    let s = h / faecher;
                    (
                        &q[(t * sk + s) * sd..(t * sk + s + 1) * sd],
                        &k[(t * sk + s) * sd..(t * sk + s + 1) * sd],
                        &v[(t * koepfe + h) * wd..(t * koepfe + h + 1) * wd],
                        g[t * koepfe + h],
                        beta[t * koepfe + h],
                    )
                },
                4,
            );
            assert_eq!(fracs, fracs_cpu, "Skalen ({token}x{koepfe}, {sd}x{wd})");
            assert_eq!(aus, aus_cpu, "Ausgabe ({token}x{koepfe}, {sd}x{wd})");
        }
    }

    /// ⛔️ **Der Kern der Aufmerksamkeit vorwaerts auf der Karte ist die CPU**
    /// (2026-12-24), Zahl fuer Zahl gegen `attention_int_mit_spur` je Abfrage
    /// und Kopf: Ausgabe und Wahrscheinlichkeiten, Folgen ueber 256 Positionen,
    /// eine Tafel, die fuer grosse Abstaende null gibt. Ohne Karte
    /// uebersprungen.
    #[test]
    fn achtung_vorwaerts_gleich_der_cpu() {
        let mut zustand = 0x9e37_79b9_7f4a_7c15u64;
        let mut zahl = move |gross: i64| -> i64 {
            zustand ^= zustand << 13;
            zustand ^= zustand >> 7;
            zustand ^= zustand << 17;
            (zustand % (2 * gross as u64 + 1)) as i64 - gross
        };
        let lut: Vec<i16> = (0..300).map(|i| (16384i64 * 255 / (255 + i * i / 7)) as i16).collect();
        for (t_len, kh, kvh, hd, gross) in [(7usize, 4usize, 2usize, 32usize, 300i64), (290, 2, 1, 64, 2000), (33, 3, 3, 128, 32767)] {
            let q: Vec<i16> = (0..t_len * kh * hd).map(|_| zahl(gross) as i16).collect();
            let k: Vec<i16> = (0..t_len * kvh * hd).map(|_| zahl(gross) as i16).collect();
            let v: Vec<i16> = (0..t_len * kvh * hd).map(|_| zahl(32767) as i16).collect();
            let (sm, ss, ls, pf) = (11585i64, 22u8, 2u8, 14u8);
            let (aus, p) = match super::achtung_vorwaerts(0, t_len, kh, kvh, hd, &q, &k, &v, sm, ss, &lut, ls, pf) {
                Ok(e) => e,
                Err(f) => {
                    eprintln!("keine Karte ({f}): Probe uebersprungen");
                    return;
                }
            };
            let gruppe = kh / kvh;
            let dreieck = t_len * (t_len + 1) / 2;
            for h in 0..kh {
                let kv = h / gruppe;
                let ks: Vec<&[i16]> = (0..t_len).map(|j| &k[(j * kvh + kv) * hd..(j * kvh + kv + 1) * hd]).collect();
                let vs: Vec<&[i16]> = (0..t_len).map(|j| &v[(j * kvh + kv) * hd..(j * kvh + kv + 1) * hd]).collect();
                for t in 0..t_len {
                    let z = t * kh + h;
                    let mut spur: Vec<Vec<i32>> = Vec::new();
                    let cpu = crate::attention::attention_int_mit_spur(
                        std::slice::from_ref(&&q[z * hd..(z + 1) * hd]), &ks[..=t], &vs[..=t], &[vec![true; t + 1]], sm, ss, &lut, ls, pf, Some(&mut spur),
                    );
                    assert_eq!(&aus[z * hd..(z + 1) * hd], &cpu[0][..], "Ausgabe, t {t}, Kopf {h} ({t_len}x{kh}/{kvh}x{hd})");
                    let o = h * dreieck + t * (t + 1) / 2;
                    assert_eq!(&p[o..o + t + 1], &spur[0][..], "Wahrscheinlichkeiten, t {t}, Kopf {h}");
                }
            }
        }
    }

    /// ⛔️ **Der Kern der Aufmerksamkeit rueckwaerts auf der Karte ist die CPU**
    /// (2026-12-24), Zahl fuer Zahl gegen `attention_backward_dazu` je Abfrage
    /// und Kopf: Gruppen aus mehreren Koepfen, Folgen ueber 256 Positionen
    /// (mehrere Runden je Faden), Gradienten gross genug zum Kappen. Ohne
    /// Karte uebersprungen.
    #[test]
    fn achtung_rueckwaerts_gleich_der_cpu() {
        use crate::backward::{attention_backward_dazu, Aufmerksamkeitsskalen};
        let mut zustand = 0x2545_f491_4f6c_dd1du64;
        let mut zahl = move |gross: i64| -> i64 {
            zustand ^= zustand << 13;
            zustand ^= zustand >> 7;
            zustand ^= zustand << 17;
            (zustand % (2 * gross as u64 + 1)) as i64 - gross
        };
        for (t_len, kh, kvh, hd, g_gross) in [(5usize, 4usize, 2usize, 16usize, 1i64 << 20), (300, 2, 1, 64, i64::from(i32::MAX) / 2), (40, 3, 3, 128, 1 << 26)] {
            let s = Aufmerksamkeitsskalen { score_mult: 11585, score_mult_frac: 15, q_frac: 9, k_frac: 10, v_frac: 8, prob_frac: 14 };
            let g: Vec<i32> = (0..t_len * kh * hd).map(|_| zahl(g_gross) as i32).collect();
            let q: Vec<i16> = (0..t_len * kh * hd).map(|_| zahl(32767) as i16).collect();
            let k: Vec<i16> = (0..t_len * kvh * hd).map(|_| zahl(32767) as i16).collect();
            let v: Vec<i16> = (0..t_len * kvh * hd).map(|_| zahl(32767) as i16).collect();
            let mut p: Vec<i32> = Vec::new();
            for _h in 0..kh {
                for t in 0..t_len {
                    p.extend((0..=t).map(|_| zahl(1 << 14).abs() as i32));
                }
            }
            let a = super::Achtungsrueckweg {
                t_len, koepfe: kh, kv_koepfe: kvh, hd, g: &g, q: &q, k: &k, v: &v, p: &p,
                p_frac: s.prob_frac, v_frac: s.v_frac, gq_shift: s.k_frac + s.score_mult_frac, gk_shift: s.q_frac + s.score_mult_frac, score_mult: s.score_mult,
            };
            let (gq, gk, gv) = match super::achtung_rueckwaerts(0, &a) {
                Ok(e) => e,
                Err(f) => {
                    eprintln!("keine Karte ({f}): Probe uebersprungen");
                    return;
                }
            };
            let gruppe = kh / kvh;
            let dreieck = t_len * (t_len + 1) / 2;
            let mut gk_cpu = vec![vec![vec![0i64; hd]; t_len]; kvh];
            let mut gv_cpu = vec![vec![vec![0i64; hd]; t_len]; kvh];
            for h in 0..kh {
                let kv = h / gruppe;
                let ks: Vec<Vec<i16>> = (0..t_len).map(|j| k[(j * kvh + kv) * hd..(j * kvh + kv + 1) * hd].to_vec()).collect();
                let vs: Vec<Vec<i16>> = (0..t_len).map(|j| v[(j * kvh + kv) * hd..(j * kvh + kv + 1) * hd].to_vec()).collect();
                for t in 0..t_len {
                    let z = t * kh + h;
                    let pt = &p[h * dreieck + t * (t + 1) / 2..h * dreieck + t * (t + 1) / 2 + t + 1];
                    let mut gq_cpu = vec![0i64; hd];
                    attention_backward_dazu(&g[z * hd..(z + 1) * hd], &q[z * hd..(z + 1) * hd], &ks[..=t], &vs[..=t], pt, &vec![true; t + 1], s, &mut gq_cpu, &mut gk_cpu[kv][..=t], &mut gv_cpu[kv][..=t]);
                    let karte: Vec<i64> = gq[z * hd..(z + 1) * hd].iter().map(|x| i64::from(*x)).collect();
                    assert_eq!(karte, gq_cpu, "gq, t {t}, Kopf {h} ({t_len}x{kh}/{kvh}x{hd})");
                }
            }
            for kv in 0..kvh {
                for j in 0..t_len {
                    assert_eq!(&gk[(j * kvh + kv) * hd..(j * kvh + kv + 1) * hd], &gk_cpu[kv][j][..], "gk, j {j}, KV {kv} ({t_len}x{kh}/{kvh}x{hd})");
                    assert_eq!(&gv[(j * kvh + kv) * hd..(j * kvh + kv + 1) * hd], &gv_cpu[kv][j][..], "gv, j {j}, KV {kv} ({t_len}x{kh}/{kvh}x{hd})");
                }
            }
        }
    }

    /// ⛔️ **Die gekachelten Kerne sind die CPU** (2026-12-24), Zahl fuer Zahl:
    /// `dL/dx` gegen `linear_backward_eingang` je Position, `dL/dW` (je Produkt
    /// gekappt, ueberschreibend) gegen `gewichtsgradient_begrenzt_summierend`.
    /// Masse, die nicht in Kacheln zu 64 aufgehen; ein Fall, in dem Produkte
    /// kappen (`kappen` in einigen Zeilenkacheln); einer, dessen Ausrichtung
    /// ueber 24 liegt (der alte Kern in 128 Bit); einer mit grossen Summen.
    /// Ohne Karte uebersprungen.
    #[test]
    fn gekachelt_gleich_der_cpu() {
        let mut zustand = 0x5851_f42d_4c95_7f2du64;
        let mut zufall = move || {
            zustand ^= zustand << 13;
            zustand ^= zustand >> 7;
            zustand ^= zustand << 17;
            zustand
        };
        // (zeilen, spalten, stapel, Shiftspanne, |g| hoechstens, |x| hoechstens)
        for (fall, (zeilen, spalten, stapel, spanne, g_gross, x_gross)) in [
            (130usize, 70usize, 37usize, 6u64, 1i64 << 20, 1i64 << 12),
            (65, 129, 3, 4, i64::from(i32::MAX), 32767),
            (64, 64, 64, 30, 1 << 24, 1 << 14),
            (200, 96, 300, 7, 1 << 30, 32767),
        ]
        .into_iter()
        .enumerate()
        {
            let w: Vec<i8> = (0..zeilen * spalten).map(|_| zufall() as i8).collect();
            let shifts: Vec<u8> = (0..zeilen).map(|_| 2 + (zufall() % (spanne + 1)) as u8).collect();
            let zahl = |z: u64, gross: i64| -> i64 { (z % (2 * gross as u64 + 1)) as i64 - gross };
            let g: Vec<i32> = (0..stapel * zeilen)
                .map(|i| if i % 13 == 5 { 0 } else { zahl(zufall(), g_gross) as i32 })
                .collect();
            let x: Vec<i16> = (0..stapel * spalten).map(|_| zahl(zufall(), x_gross) as i16).collect();
            let mut summe_karte = vec![0i64; zeilen * spalten];
            let gx = match super::matrix_rueckwaerts(0, &w, &shifts, zeilen, spalten, &g, &x, 20, 18, true, true, &mut summe_karte) {
                Ok(v) => v,
                Err(f) => {
                    eprintln!("keine Karte ({f}): Probe uebersprungen");
                    return;
                }
            };
            for b in 0..stapel {
                let soll = crate::backward::linear_backward_eingang(&g[b * zeilen..(b + 1) * zeilen], &w, spalten, &shifts, 20, 18);
                assert_eq!(&gx[b * spalten..(b + 1) * spalten], &soll[..], "Fall {fall}: dL/dx, Position {b}");
            }
            let gs: Vec<&[i32]> = g.chunks(zeilen).collect();
            let xs: Vec<&[i16]> = x.chunks(spalten).collect();
            let mut summe_cpu = vec![0i64; zeilen * spalten];
            crate::backward::gewichtsgradient_begrenzt_summierend(&mut summe_cpu, &gs, &xs, spalten);
            assert_eq!(summe_karte, summe_cpu, "Fall {fall}: dL/dW");
            // Ein zweiter Aufruf addiert auf die vorhandene Summe.
            let mut doppelt = summe_karte.clone();
            super::matrix_rueckwaerts(0, &w, &shifts, zeilen, spalten, &g, &x, 20, 18, true, false, &mut doppelt).expect("Karte");
            assert!(doppelt.iter().zip(&summe_cpu).all(|(d, s)| *d == 2 * s), "Fall {fall}: addierend");
        }
    }

    /// ⛔️ **Der Rueckweg der Karte ist der der CPU**, Zahl fuer Zahl: `dL/dx`
    /// gegen `linear_backward_summierend` je Position und `dL/dW` gegen deren
    /// Summe, mit gemischten Zeilenshifts, Nullen im Gradienten und einem
    /// Umskalieren nach oben wie nach unten. Ohne Karte uebersprungen.
    #[test]
    fn rueckweg_der_karte_gleich_der_cpu() {
        let (zeilen, spalten, stapel) = (96usize, 300usize, 7usize);
        let mut zustand = 0x9e37_79b9_7f4a_7c15u64;
        let mut zufall = || {
            zustand = zustand
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            zustand >> 33
        };
        let w: Vec<i8> = (0..zeilen * spalten)
            .map(|_| (zufall() % 255) as i8)
            .collect();
        let shifts: Vec<u8> = (0..zeilen).map(|_| 4 + (zufall() % 9) as u8).collect();
        let g: Vec<i32> = (0..stapel * zeilen)
            .map(|i| {
                if i % 11 == 3 {
                    0
                } else {
                    (zufall() % (1 << 28)) as i32 - (1 << 27)
                }
            })
            .collect();
        let x: Vec<i16> = (0..stapel * spalten).map(|_| zufall() as i16).collect();
        for (g_frac, gx_frac) in [(24u8, 24u8), (24, 14), (18, 24)] {
            let mut summe_karte = vec![5i64; zeilen * spalten];
            let gx = match super::matrix_rueckwaerts(
                0,
                &w,
                &shifts,
                zeilen,
                spalten,
                &g,
                &x,
                g_frac,
                gx_frac,
                false,
                false,
                &mut summe_karte,
            ) {
                Ok(v) => v,
                Err(f) => {
                    eprintln!(
                        "keine Karte ({f}; {:?}): Probe uebersprungen",
                        super::super::nicht_verfuegbar_weil()
                    );
                    return;
                }
            };
            let mut summe_cpu = vec![5i64; zeilen * spalten];
            for b in 0..stapel {
                let soll = crate::backward::linear_backward_summierend(
                    &g[b * zeilen..(b + 1) * zeilen],
                    &x[b * spalten..(b + 1) * spalten],
                    &w,
                    spalten,
                    &shifts,
                    g_frac,
                    gx_frac,
                    &mut summe_cpu,
                );
                assert_eq!(
                    &gx[b * spalten..(b + 1) * spalten],
                    &soll[..],
                    "dL/dx, Position {b}, {g_frac} -> {gx_frac}"
                );
            }
            assert_eq!(summe_karte, summe_cpu, "dL/dW, {g_frac} -> {gx_frac}");
            // Begrenzt je Produkt, wie der Weg der Experten.
            let mut summe_karte = vec![0i64; zeilen * spalten];
            let gx = super::matrix_rueckwaerts(
                0,
                &w,
                &shifts,
                zeilen,
                spalten,
                &g,
                &x,
                g_frac,
                gx_frac,
                true,
                true,
                &mut summe_karte,
            )
            .expect("Karte");
            let mut summe_cpu = vec![0i64; zeilen * spalten];
            for b in 0..stapel {
                let (soll, gw) = crate::backward::linear_backward_begrenzt(
                    &g[b * zeilen..(b + 1) * zeilen],
                    &x[b * spalten..(b + 1) * spalten],
                    &w,
                    spalten,
                    &shifts,
                    g_frac,
                    gx_frac,
                );
                assert_eq!(
                    &gx[b * spalten..(b + 1) * spalten],
                    &soll[..],
                    "begrenzt dL/dx, Position {b}"
                );
                for (s, d) in summe_cpu.iter_mut().zip(&gw) {
                    *s = s.saturating_add(i64::from(*d));
                }
            }
            assert_eq!(
                summe_karte, summe_cpu,
                "begrenzt dL/dW, {g_frac} -> {gx_frac}"
            );
        }
    }
}
