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
        let g: Vec<i32> = gs.iter().flat_map(|z| z.iter().copied()).collect();
        let x: Vec<i16> = xs.iter().flat_map(|z| z.iter().copied()).collect();
        if g.len() == gs.len() * zeilen && x.len() == xs.len() * in_features {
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
                for (s, e) in summe.iter_mut().zip(&eigene) {
                    *s += *e;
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
/// der CPU.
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
        || summe.len() != zeilen * spalten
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
    let a = super::ausgerichtet;
    let (lw, ls) = (0usize, a(w.len()));
    let lg = ls + a(shifts.len());
    let lx = lg + a(g.len() * 4);
    let rein = lx + a(x.len() * 2);
    let (lgx, lgw) = (0usize, a(stapel * spalten * 4));
    let raus = lgw + a(zeilen * spalten * 8);
    let mut vorrat = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
    k.aktivieren()?;
    let vr = &mut *vorrat;
    let uhr = std::time::Instant::now();
    let pe = k.mindestens(&mut vr.eingaben, rein)?;
    let pa = k.mindestens(&mut vr.ausgaben, raus)?;
    let (pw, ps, pg, px) = (
        pe + lw as u64,
        pe + ls as u64,
        pe + lg as u64,
        pe + lx as u64,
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
    k.warten()?;
    ZEIT[0].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    const FAEDEN: u32 = 256;
    let breite = u32::try_from(spalten.div_ceil(FAEDEN as usize)).map_err(|e| e.to_string())?;
    let (zs, ss, st) = (zahl(zeilen)?, zahl(spalten)?, zahl(stapel)?);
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
    k.starten_allgemein(
        Allgemein::RueckGw,
        &[pg, px, pgw],
        &[zs, ss, st, i32::from(begrenzt)],
        (breite, u32::try_from(zeilen).map_err(|e| e.to_string())?),
        (FAEDEN, 1),
    )?;
    k.warten()?;
    ZEIT[1].fetch_add(uhr.elapsed().as_micros() as u64, Ordering::Relaxed);
    let uhr = std::time::Instant::now();
    let mut gx = vec![0i32; stapel * spalten];
    // SAFETY: als Bytes beschrieben, gleiche Laenge.
    k.runter(
        unsafe { std::slice::from_raw_parts_mut(gx.as_mut_ptr() as *mut u8, gx.len() * 4) },
        pgx,
    )?;
    // ⚑ Sagt der Aufrufer, seine Summe sei neu (null; die Summen eines
    //   Experten zu Beginn einer Gruppe), kommt `dL/dW` direkt hinein: kein
    //   Zwischenfeld und keine Addition (gemessen: das Aufaddieren kostete mehr
    //   als die Kerne). 📌 Nicht durch Nachsehen: Das Lesen frisch belegter
    //   Seiten band sie an die Nullseite, und das Schreiben danach kopierte jede
    //   (herunter 10 → 30 s). Sonst wie bisher addiert.
    let null = ueberschreiben;
    let mut gw = if null {
        Vec::new()
    } else {
        vec![0i64; zeilen * spalten]
    };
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
        let k = karten[karte % karten.len()];
        if k.nachgebildet() {
            return Err("die nachgebildete Karte kennt den Rueckweg nicht".into());
        }
        zustand_auf_karte(k, folgen, d_aus, sd, wd)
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
    let faeden = u32::try_from(sd.max(wd)).map_err(|e| e.to_string())?;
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
