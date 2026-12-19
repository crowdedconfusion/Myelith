//! **Eine nachgebildete Karte auf der Ebene des Treibers**: Speicher
//! belegen, hoch- und herunterladen, Kerne starten, alles im
//! Hauptspeicher, die Kerne auf der CPU nachgerechnet.
//!
//! # ⚑ Wozu
//!
//! Vorbereitet fuer eine Mietmaschine mit sechs Karten (2026-10-14). Der
//! Weg vom Buendel bis zum Kernstart (`auf_karte`: Puffer, Versaetze,
//! Teilgewichte, Reihenfolge der Argumente, Herunterladen) laeuft sonst nur
//! auf einer echten Karte. Mit `MYL_GPU_NACHBAU=6` laeuft er hier mit sechs
//! Karten, samt Selbstpruefung je Karte, und ein ganzes Modell laesst sich
//! damit gegen die CPU vergleichen (`SYSTEM/install/karten-pruefen.sh
//! --nachbau 6`).
//!
//! # ⛔️ Was sie strenger macht als eine echte Karte
//!
//! **Jeder Zugriff wird gegen den belegten Speicher geprueft.** Eine echte
//! Karte schreibt bei einem falschen Versatz still in fremden Speicher oder
//! liest Unsinn; hier ist das ein Fehler mit Adresse und Laenge.
//!
//! # ⛔️ Was sie nie ist
//!
//! **Kein Rechenweg.** Sie rechnet auf der CPU. Sie zaehlt deshalb weder
//! fuer `verfuegbar_fuer` noch fuer `rechenpfad`, und ein Konformitaetslauf
//! besteht mit ihr nicht (Fund 33: die CPU unter dem Namen einer Karte).

use super::treiber::{Kern, Zeiger};
use crate::fixed_point::{clamp_i16_from_i64, rshift_round_i64};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Belegte Bloecke: Anfang, Laenge in Byte, Laenge in Worten.
static BLOECKE: Mutex<BTreeMap<u64, (usize, usize)>> = Mutex::new(BTreeMap::new());

/// Belegt einen Block. ⚑ **In Worten zu acht Byte**, damit jede Adresse
/// darin fuer `i16` ausgerichtet ist wie auf einer Karte.
pub(super) fn belegen(bytes: usize) -> Result<Zeiger, String> {
    let worte = bytes.div_ceil(8).max(1);
    let block: Box<[u64]> = vec![0u64; worte].into_boxed_slice();
    let p = Box::into_raw(block) as *mut u64 as u64;
    BLOECKE
        .lock()
        .map_err(|_| "Speicherbuch vergiftet")?
        .insert(p, (bytes, worte));
    Ok(p)
}

pub(super) fn freigeben(p: Zeiger) {
    let Ok(mut b) = BLOECKE.lock() else { return };
    if let Some((_, worte)) = b.remove(&p) {
        // SAFETY: `p` kam aus `belegen` mit genau dieser Wortzahl und ist
        // eben aus dem Buch genommen, wird also nicht mehr benutzt.
        unsafe {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                p as *mut u64,
                worte,
            )))
        };
    }
}

/// ⛔️ **Liegt `n` Byte ab `p` ganz in einem belegten Block?**
fn bereich(p: Zeiger, n: usize, wozu: &str) -> Result<(), String> {
    let b = BLOECKE.lock().map_err(|_| "Speicherbuch vergiftet")?;
    match b.range(..=p).next_back() {
        Some((&anfang, &(laenge, _))) if p + n as u64 <= anfang + laenge as u64 => Ok(()),
        _ => Err(format!(
            "{wozu}: {n} Byte ab {p:#x} liegen ausserhalb des belegten Speichers"
        )),
    }
}

pub(super) fn hoch(ziel: Zeiger, daten: &[u8]) -> Result<(), String> {
    bereich(ziel, daten.len(), "hochladen")?;
    // SAFETY: eben geprueft, dass der Bereich in einem belegten Block liegt.
    unsafe { std::ptr::copy_nonoverlapping(daten.as_ptr(), ziel as *mut u8, daten.len()) };
    Ok(())
}

pub(super) fn runter(ziel: &mut [u8], quelle: Zeiger) -> Result<(), String> {
    bereich(quelle, ziel.len(), "herunterladen")?;
    // SAFETY: wie `hoch`.
    unsafe { std::ptr::copy_nonoverlapping(quelle as *const u8, ziel.as_mut_ptr(), ziel.len()) };
    Ok(())
}

/// Ein Ausschnitt, nachdem der Bereich geprueft ist.
///
/// # Safety
///
/// `p` zeigt auf `n` Werte vom Typ `T` in einem belegten Block, ausgerichtet.
unsafe fn ausschnitt<'a, T>(p: Zeiger, n: usize) -> &'a [T] {
    std::slice::from_raw_parts(p as *const T, n)
}

/// Eine Zeile mal eine Eingabe, exakt.
type Zeilenrechnung<'a> = dyn Fn(usize, &[i16]) -> i64 + Sync + 'a;

/// Umskalieren und klemmen, wie `rescale_i64` mit einem Abstand.
fn ausgabe(summe: i64, abstand: i8) -> i16 {
    let y = if abstand >= 0 {
        rshift_round_i64(summe, abstand as u8)
    } else {
        summe << (-abstand)
    };
    clamp_i16_from_i64(y)
}

/// **Startet einen Kern**: prueft jeden Bereich, den der echte Kern lesen
/// oder schreiben wuerde, und rechnet dann dasselbe auf der CPU, verteilt
/// auf einige Faeden.
pub(super) fn starten(
    kern: Kern,
    zeiger: &[Zeiger],
    zeilen: usize,
    spalten: usize,
    stapel: usize,
) -> Result<(), String> {
    if kern.vektor() && stapel != 1 {
        return Err(format!(
            "ein Vektorkern rechnet genau eine Eingabe, nicht {stapel}"
        ));
    }
    // Ein Vektorkern rechnet dieselbe Zeilenformel wie sein Kachelkern.
    let kern = kern.grund();
    if zeilen == 0 || stapel == 0 {
        return Ok(());
    }
    let (w, m, x, a, o) = match (kern, zeiger) {
        (Kern::W8a16, &[w, x, a, o]) => {
            bereich(w, zeilen * spalten, "Gewichte")?;
            (w, 0, x, a, o)
        }
        (Kern::Ternaer, &[m, be, x, a, o]) => {
            if !spalten.is_multiple_of(crate::ternaer::GRUPPE) {
                return Err(format!("{spalten} Spalten sind kein Vielfaches der Gruppe"));
            }
            bereich(m, zeilen * spalten / 4, "Muster")?;
            bereich(
                be,
                zeilen * (spalten / crate::ternaer::GRUPPE) * 2,
                "Betraege",
            )?;
            (m, be, x, a, o)
        }
        (Kern::Vierbit, &[c, g, x, a, o]) => {
            if !spalten.is_multiple_of(crate::vierbit::GRUPPE) {
                return Err(format!("{spalten} Spalten sind kein Vielfaches der Gruppe"));
            }
            bereich(c, zeilen * spalten / 2, "Codes")?;
            bereich(
                g,
                zeilen * (spalten / crate::vierbit::GRUPPE) * crate::vierbit::GITTER_JE_GRUPPE,
                "Gitter",
            )?;
            (c, g, x, a, o)
        }
        _ => return Err(format!("{} Argumente passen nicht zum Kern", zeiger.len())),
    };
    bereich(x, stapel * spalten * 2, "Eingaben")?;
    bereich(a, zeilen, "Abstaende")?;
    bereich(o, stapel * zeilen * 2, "Ausgaben")?;
    if [x, o].iter().any(|p| p % 2 != 0) || (kern_ist_ternaer(kern) && m % 2 != 0) {
        return Err("eine int16-Adresse ist ungerade".into());
    }
    // SAFETY: Jeder Bereich ist oben gegen den belegten Speicher geprueft,
    // die int16-Adressen auf Ausrichtung; die Ausgabe ueberschneidet sich mit
    // keinem Eingang (eigene Abschnitte in `auf_karte`).
    let (xs, abst, aus) = unsafe {
        (
            ausschnitt::<i16>(x, stapel * spalten),
            ausschnitt::<i8>(a, zeilen),
            std::slice::from_raw_parts_mut(o as *mut i16, stapel * zeilen),
        )
    };
    let zeile: Box<Zeilenrechnung<'_>> = match kern {
        Kern::W8a16 => {
            // SAFETY: wie oben.
            let gewichte = unsafe { ausschnitt::<i8>(w, zeilen * spalten) };
            Box::new(move |z, x| {
                crate::dot::dot_i8_i16(&gewichte[z * spalten..(z + 1) * spalten], x)
            })
        }
        Kern::Ternaer => {
            // SAFETY: wie oben.
            let (muster, betraege) = unsafe {
                (
                    ausschnitt::<u8>(w, zeilen * spalten / 4),
                    ausschnitt::<i16>(m, zeilen * (spalten / crate::ternaer::GRUPPE)),
                )
            };
            let t = crate::ternaer::Ternaermatrix::neu(muster, betraege, zeilen, spalten)?;
            Box::new(move |z, x| t.zeile_mal(z, x))
        }
        Kern::Vierbit => {
            // SAFETY: wie oben; Codes und Gitter sind Bytes, ohne Ausrichtung.
            let gruppen = spalten / crate::vierbit::GRUPPE;
            let (codes, gitter) = unsafe {
                (
                    ausschnitt::<u8>(w, zeilen * spalten / 2),
                    ausschnitt::<u8>(m, zeilen * gruppen * crate::vierbit::GITTER_JE_GRUPPE),
                )
            };
            let v = crate::vierbit::Vierbitmatrix::neu(codes, gitter, zeilen, spalten)?;
            Box::new(move |z, x| v.zeile_mal(z, x))
        }
        Kern::Mv8 | Kern::Mv3 | Kern::Mv4 => return Err("ein Vektorkern ohne Grundkern".into()),
    };
    let faeden = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 4);
    let je = stapel.div_ceil(faeden);
    std::thread::scope(|s| {
        for (k, stueck) in aus.chunks_mut(je * zeilen).enumerate() {
            let zeile = &zeile;
            s.spawn(move || {
                for (i, ziel) in stueck.chunks_mut(zeilen).enumerate() {
                    let b = k * je + i;
                    let x = &xs[b * spalten..(b + 1) * spalten];
                    for (z, wert) in ziel.iter_mut().enumerate() {
                        *wert = ausgabe(zeile(z, x), abst[z]);
                    }
                }
            });
        }
    });
    Ok(())
}

/// **Die Kerne der Stufe 2b auf der CPU**, mit den Kernen der CPU selbst;
/// jeder Zugriff gegen den belegten Speicher geprueft.
pub(super) fn allgemein_starten(
    kern: super::treiber::Allgemein,
    zeiger: &[Zeiger],
    zahlen: &[i32],
    gitter: (u32, u32),
    gruppe: (u32, u32),
) -> Result<(), String> {
    match kern {
        super::treiber::Allgemein::Zustandsschritt => {
            let (&[werte, q, k, v, g, beta, aus, fracs], &[sd, wd, faecher, ..]) = (zeiger, zahlen)
            else {
                return Err("Zustandsschritt: Argumente passen nicht".into());
            };
            let (koepfe, sd, wd, faecher) = (
                gitter.0 as usize,
                sd as usize,
                wd as usize,
                faecher as usize,
            );
            if gruppe.0 as usize != wd || faecher == 0 || koepfe % faecher != 0 {
                return Err("Zustandsschritt: Masse passen nicht".into());
            }
            let n = koepfe / faecher * sd;
            bereich(werte, koepfe * sd * wd * 8, "Zustand")?;
            bereich(q, n * 2, "q")?;
            bereich(k, n * 2, "k")?;
            bereich(v, koepfe * wd * 2, "v")?;
            bereich(g, koepfe * 8, "g")?;
            bereich(beta, koepfe * 2, "beta")?;
            bereich(aus, koepfe * wd * 2, "Ausgaben")?;
            bereich(fracs, koepfe * 4, "Skalen")?;
            if [werte, g].iter().any(|p| p % 8 != 0)
                || [q, k, v, beta, aus].iter().any(|p| p % 2 != 0)
                || fracs % 4 != 0
            {
                return Err("Zustandsschritt: eine Adresse ist nicht ausgerichtet".into());
            }
            // SAFETY: Jeder Bereich ist oben gegen den belegten Speicher und
            // auf Ausrichtung geprueft; Ausgaben und Zustand ueberschneiden
            // sich mit keinem Eingang (eigene Belegungen bzw. Abschnitte).
            let (wz, qs, ks, vs, gs, bs, a, f) = unsafe {
                (
                    std::slice::from_raw_parts_mut(werte as *mut i64, koepfe * sd * wd),
                    ausschnitt::<i16>(q, n),
                    ausschnitt::<i16>(k, n),
                    ausschnitt::<i16>(v, koepfe * wd),
                    ausschnitt::<i64>(g, koepfe),
                    ausschnitt::<i16>(beta, koepfe),
                    std::slice::from_raw_parts_mut(aus as *mut i16, koepfe * wd),
                    std::slice::from_raw_parts_mut(fracs as *mut i32, koepfe),
                )
            };
            let mut zustaende: Vec<crate::zustandsschicht::Zustand> = wz
                .chunks_exact(sd * wd)
                .map(|stueck| {
                    let mut z = crate::zustandsschicht::Zustand::leer(sd, wd);
                    z.werte_mut().copy_from_slice(stueck);
                    z
                })
                .collect();
            let (mut ausgaben, mut skalen) = crate::zustandsschicht::schritte_fenster(
                &mut zustaende,
                1,
                |h, _| {
                    let s = h / faecher;
                    (
                        &qs[s * sd..(s + 1) * sd],
                        &ks[s * sd..(s + 1) * sd],
                        &vs[h * wd..(h + 1) * wd],
                        gs[h],
                        bs[h],
                    )
                },
                1,
            );
            for (ziel, z) in wz.chunks_exact_mut(sd * wd).zip(&zustaende) {
                ziel.copy_from_slice(z.werte());
            }
            a.copy_from_slice(&ausgaben.pop().ok_or("kein Token")?);
            for (ziel, s) in f.iter_mut().zip(skalen.pop().ok_or("kein Token")?) {
                *ziel = i32::from(s);
            }
            Ok(())
        }
        andere => Err(format!(
            "{andere:?} hat keine Nachbildung auf der CPU (Proben: echte Karten, C++-Nachbau)"
        )),
    }
}

/// **Der Sammelkern auf der CPU**: liest die Tabelle aus dem belegten
/// Speicher (jeder Zugriff geprueft) und rechnet jeden Auftrag mit dem
/// Vektorkern seiner Art, also mit derselben Zeilenformel.
pub(super) fn sammel_starten(tabelle: Zeiger, anzahl: usize) -> Result<(), String> {
    let n = anzahl * super::Sammelauftrag::BYTES;
    bereich(tabelle, n, "Auftraege")?;
    // SAFETY: gegen den belegten Speicher geprueft; Bytes ohne Ausrichtung.
    let roh = unsafe { ausschnitt::<u8>(tabelle, n) };
    let mut naechster = 0i32;
    for stueck in roh.as_chunks::<{ super::Sammelauftrag::BYTES }>().0 {
        let a = super::Sammelauftrag::lesen(stueck);
        if a.block0 != naechster {
            return Err(format!(
                "Auftrag beginnt bei Gruppe {}, erwartet {naechster}",
                a.block0
            ));
        }
        naechster += (a.zeilen as usize)
            .div_ceil(super::treiber::sammel_zeilen(a.art, a.spalten as usize))
            as i32;
        let (kern, zeiger) = match a.art {
            0 => (Kern::Mv8, vec![a.w, a.x, a.abstaende, a.aus]),
            1 => (Kern::Mv3, vec![a.w, a.hilf, a.x, a.abstaende, a.aus]),
            2 => (Kern::Mv4, vec![a.w, a.hilf, a.x, a.abstaende, a.aus]),
            art => return Err(format!("unbekannte Art {art}")),
        };
        starten(kern, &zeiger, a.zeilen as usize, a.spalten as usize, 1)?;
    }
    Ok(())
}

/// **Eine Zeile des Kopfs auf der CPU**, wie `myl_kopf`: exakte Summe,
/// umskalieren um `abstand + zusatz`, kappen auf int32. Dieselbe Rechnung wie
/// `logits_stapel_aus_normierten` im Laufzeitkern; die Selbstpruefung und der
/// Nachbau messen die Karte daran.
pub(super) fn kopf_zeile(zeile: &[i16], x: &[i16], abstand: u8, zusatz: i32) -> i32 {
    let summe: i64 = zeile
        .iter()
        .zip(x)
        .map(|(&w, &v)| w as i64 * v as i64)
        .sum();
    let s = abstand as i32 + zusatz;
    let y = if s >= 0 {
        rshift_round_i64(summe, s as u8)
    } else {
        summe << (-s)
    };
    y.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// **Startet den Kopf** auf der nachgebildeten Karte: prueft jeden Bereich,
/// den `myl_kopf` liest oder schreibt, und rechnet ihn auf der CPU.
pub(super) fn kopf_starten(
    zeiger: [Zeiger; 4],
    zeilen: usize,
    spalten: usize,
    zusatz: i32,
) -> Result<(), String> {
    let [w, x, a, o] = zeiger;
    bereich(w, zeilen * spalten * 2, "Kopf")?;
    bereich(x, spalten * 2, "Eingabe des Kopfs")?;
    bereich(a, zeilen, "Abstaende des Kopfs")?;
    bereich(o, zeilen * 4, "Logits")?;
    if [w, x].iter().any(|p| p % 2 != 0) || o % 4 != 0 {
        return Err("eine Adresse des Kopfs ist nicht ausgerichtet".into());
    }
    // SAFETY: Jeder Bereich ist oben gegen den belegten Speicher geprueft und
    // ausgerichtet; die Ausgabe ueberschneidet sich mit keinem Eingang.
    let (gewichte, eingabe, abst, aus) = unsafe {
        (
            ausschnitt::<i16>(w, zeilen * spalten),
            ausschnitt::<i16>(x, spalten),
            ausschnitt::<u8>(a, zeilen),
            std::slice::from_raw_parts_mut(o as *mut i32, zeilen),
        )
    };
    for (z, ziel) in aus.iter_mut().enumerate() {
        *ziel = kopf_zeile(
            &gewichte[z * spalten..(z + 1) * spalten],
            eingabe,
            abst[z],
            zusatz,
        );
    }
    Ok(())
}

fn kern_ist_ternaer(k: Kern) -> bool {
    matches!(k, Kern::Ternaer)
}

#[cfg(test)]
mod proben {
    use super::*;

    /// ⛔️ **Ein Zugriff ueber den Block hinaus ist ein Fehler**, auch um ein
    /// Byte, und ein Zugriff genau bis zum Ende ist keiner.
    #[test]
    fn der_speicher_wird_bewacht() {
        let p = belegen(100).expect("belegen");
        assert!(hoch(p, &[1u8; 100]).is_ok());
        assert!(hoch(p + 1, &[1u8; 100]).is_err());
        let mut z = [0u8; 4];
        assert!(runter(&mut z, p + 96).is_ok());
        assert_eq!(z, [1, 1, 1, 1]);
        assert!(runter(&mut z, p + 97).is_err());
        freigeben(p);
        assert!(
            hoch(p, &[1u8; 1]).is_err(),
            "nach dem Freigeben ist der Block weg"
        );
    }

    /// ⚑ **Sechs nachgebildete Karten bestehen die Selbstpruefung**, jede
    /// fuer sich, ueber den ganzen Weg von `auf_karte`.
    #[test]
    fn sechs_nachgebildete_karten_bestehen_die_selbstpruefung() {
        let karten = super::super::treiber::nachbaukarten(6, super::super::Hersteller::Nvidia);
        assert_eq!(karten.len(), 6);
        for k in &karten {
            assert!(k.nachgebildet());
            super::super::pruefung::selbstpruefung(k).unwrap_or_else(|g| panic!("{}: {g}", k.name));
        }
    }
}
