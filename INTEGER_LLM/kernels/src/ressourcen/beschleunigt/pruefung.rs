//! **Die Faelle, an denen eine Karte beweist, dass sie rechnet wie die
//! CPU.** Dieselben Faelle prueft der Nachbau (`nachbau.rs`); so sieht die
//! Pruefung ohne Karte genau das, was die Karte spaeter bestehen muss.
//!
//! Geprueft wird, was eine unauffaellige Messung nicht trifft:
//!
//! - **Die groessten Betraege**: Gewichte −128 und 127, Eingaben −32 768
//!   und 32 767, 9 728 Spalten. Die Summen erreichen 4·10¹⁰ und liegen weit
//!   ueber `2³¹`; ein Kern, der in int32 summierte, fiele hier.
//! - **Kachelraender** in Zeilen, Eingaben und Spalten: nichts davon ein
//!   Vielfaches von 64 oder 16.
//! - **Alle drei Faelle der Umskalierung**: Rechtsshift, kein Shift,
//!   Linksshift.
//! - **Ternaer**: Code 3 (+2), der groesste Betrag, mehrere Gruppen.
//! - **Vier Bit**: Code 15, Schritt 255 und Versatz −128 (Werte weit
//!   ausserhalb von int8, im Format erlaubt), Schritt 0, mehrere Gruppen.
//! - **Mehrere Auftraege zugleich und geteilte Matrizen**: Ein falscher
//!   Versatz oder eine falsche Zeilengrenze faellt nur dort auf.

use crate::linear::Gewichtsmatrix;

/// Die Gewichte eines Falls.
pub(super) enum Daten {
    Int8(Vec<i8>),
    Ternaer { muster: Vec<u8>, betraege: Vec<i16> },
    Vierbit { codes: Vec<u8>, gitter: Vec<u8> },
}

/// Ein Pruefauftrag.
pub(super) struct Fall {
    pub name: String,
    pub zeilen: usize,
    pub spalten: usize,
    pub daten: Daten,
    pub eingaben: Vec<Vec<i16>>,
    pub w_shifts: Vec<u8>,
    pub ziele: Vec<u8>,
    pub act: u8,
}

impl Fall {
    pub fn gewichte(&self) -> super::Gewichte<'_> {
        match &self.daten {
            Daten::Int8(w) => super::Gewichte::Int8(w),
            Daten::Ternaer { muster, betraege } => super::Gewichte::Ternaer { muster, betraege },
            Daten::Vierbit { codes, gitter } => super::Gewichte::Vierbit { codes, gitter },
        }
    }

    pub fn abstaende(&self) -> Vec<i8> {
        crate::ressourcen::metal::abstaende_fuer(&self.w_shifts, self.act, &|z| self.ziele[z])
    }

    /// **Was die CPU rechnet**, ueber denselben Weg wie ohne Karte.
    pub fn erwartet(&self) -> Result<Vec<Vec<i16>>, String> {
        let xs: Vec<&[i16]> = self.eingaben.iter().map(|e| e.as_slice()).collect();
        let w: Gewichtsmatrix<'_> = match &self.daten {
            Daten::Int8(w) => Gewichtsmatrix::Int8(w),
            Daten::Ternaer { muster, betraege } => {
                crate::ternaer::Ternaermatrix::neu(muster, betraege, self.zeilen, self.spalten)?
                    .into()
            }
            Daten::Vierbit { codes, gitter } => {
                crate::vierbit::Vierbitmatrix::neu(codes, gitter, self.zeilen, self.spalten)?.into()
            }
        };
        Ok(crate::linear::linear_matrix_pc_stapel_cpu(
            &xs,
            w,
            self.spalten,
            &self.w_shifts,
            self.act,
            &self.ziele,
        ))
    }
}

/// Ein einfacher, fester Zufall: dieselben Faelle in jedem Prozess.
struct Zufall(u64);

impl Zufall {
    fn naechste(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// **Alle Faelle**, in fester Reihenfolge.
pub(super) fn faelle() -> Vec<Fall> {
    let mut z = Zufall(0x9e37_79b9_7f4a_7c15);
    let mut f = Vec::new();
    // Abstaende 20, 14, 0, -1 der Reihe nach.
    let shifts_int8 = |zeilen: usize| -> (Vec<u8>, Vec<u8>) {
        (
            (0..zeilen).map(|r| [9u8, 3, 0, 0][r % 4]).collect(),
            (0..zeilen).map(|r| [0u8, 0, 11, 12][r % 4]).collect(),
        )
    };
    for (name, zeilen, spalten, stapel) in [
        ("Extremwerte", 67usize, 9_728usize, 17usize),
        ("Zufall", 130, 1_003, 33),
        ("klein", 3, 5, 2),
        ("eine Zelle", 1, 1, 1),
    ] {
        let extrem = name == "Extremwerte";
        let w: Vec<i8> = (0..zeilen * spalten)
            .map(|i| {
                if extrem {
                    if (i / spalten) % 2 == 0 {
                        -128
                    } else {
                        127
                    }
                } else {
                    z.naechste() as i8
                }
            })
            .collect();
        let eingaben: Vec<Vec<i16>> = (0..stapel)
            .map(|b| {
                (0..spalten)
                    .map(|_| {
                        if extrem {
                            if b % 2 == 0 {
                                i16::MIN
                            } else {
                                i16::MAX
                            }
                        } else {
                            z.naechste() as i16
                        }
                    })
                    .collect()
            })
            .collect();
        let (w_shifts, ziele) = shifts_int8(zeilen);
        f.push(Fall {
            name: name.into(),
            zeilen,
            spalten,
            daten: Daten::Int8(w),
            eingaben,
            w_shifts,
            ziele,
            act: 11,
        });
    }
    for (nummer, (zeilen, spalten, stapel)) in
        [(67usize, 1_280usize, 17usize), (130, 384, 33), (3, 128, 2)]
            .into_iter()
            .enumerate()
    {
        let gruppen = spalten / crate::ternaer::GRUPPE;
        let muster: Vec<u8> = (0..zeilen * spalten / 4)
            .map(|i| {
                let r = z.naechste();
                (0..4).fold(0u8, |b, s| {
                    let code = if nummer == 0 && i % 97 == 0 {
                        3
                    } else {
                        ((r >> (8 * s)) % 3) as u8
                    };
                    b | (code << (2 * s))
                })
            })
            .collect();
        let betraege: Vec<i16> = (0..zeilen * gruppen)
            .map(|i| {
                if nummer == 0 && i % 5 == 0 {
                    i16::MAX
                } else {
                    (z.naechste() % 16_384) as i16
                }
            })
            .collect();
        let eingaben: Vec<Vec<i16>> = (0..stapel)
            .map(|b| {
                (0..spalten)
                    .map(|i| match (nummer, (b + i) % 7) {
                        (0, 0) => i16::MIN,
                        (0, 1) => i16::MAX,
                        _ => z.naechste() as i16,
                    })
                    .collect()
            })
            .collect();
        let w_shifts: Vec<u8> = (0..zeilen).map(|r| [20u8, 14, 9, 9][r % 4]).collect();
        let ziele: Vec<u8> = (0..zeilen).map(|r| [0u8, 3, 20, 21][r % 4]).collect();
        f.push(Fall {
            name: format!("ternaer {zeilen} x {spalten}"),
            zeilen,
            spalten,
            daten: Daten::Ternaer { muster, betraege },
            eingaben,
            w_shifts,
            ziele,
            act: 11,
        });
    }
    for (nummer, (zeilen, spalten, stapel)) in
        [(67usize, 1_280usize, 17usize), (130, 384, 33), (3, 128, 2)]
            .into_iter()
            .enumerate()
    {
        let gruppen = spalten / crate::vierbit::GRUPPE;
        let codes: Vec<u8> = (0..zeilen * spalten / 2)
            .map(|i| {
                if nummer == 0 && i % 89 == 0 {
                    0xFF
                } else {
                    z.naechste() as u8
                }
            })
            .collect();
        // Im ersten Fall jede siebte Gruppe mit Schritt 255 und Versatz
        // -128, jede elfte mit Schritt 0.
        let gitter: Vec<u8> = (0..zeilen * gruppen)
            .flat_map(|g| match (nummer, g % 7, g % 11) {
                (0, 0, _) => [255u8, 0x80],
                (0, _, 0) => [0u8, z.naechste() as u8],
                _ => {
                    let r = z.naechste();
                    [r as u8, (r >> 8) as u8]
                }
            })
            .collect();
        let eingaben: Vec<Vec<i16>> = (0..stapel)
            .map(|b| {
                (0..spalten)
                    .map(|i| match (nummer, (b + i) % 7) {
                        (0, 0) => i16::MIN,
                        (0, 1) => i16::MAX,
                        _ => z.naechste() as i16,
                    })
                    .collect()
            })
            .collect();
        let w_shifts: Vec<u8> = (0..zeilen).map(|r| [20u8, 14, 9, 9][r % 4]).collect();
        let ziele: Vec<u8> = (0..zeilen).map(|r| [0u8, 3, 20, 21][r % 4]).collect();
        f.push(Fall {
            name: format!("vierbit {zeilen} x {spalten}"),
            zeilen,
            spalten,
            daten: Daten::Vierbit { codes, gitter },
            eingaben,
            w_shifts,
            ziele,
            act: 11,
        });
    }
    f
}

/// Die erste Abweichung, fuer die Meldung.
pub(super) fn abweichung(name: &str, karte: &[Vec<i16>], cpu: &[Vec<i16>]) -> Option<String> {
    if karte.len() != cpu.len() {
        return Some(format!(
            "{name}: {} statt {} Eingaben",
            karte.len(),
            cpu.len()
        ));
    }
    karte.iter().zip(cpu).enumerate().find_map(|(b, (k, c))| {
        if k.len() != c.len() {
            return Some(format!(
                "{name}: Eingabe {b} hat {} statt {} Zeilen",
                k.len(),
                c.len()
            ));
        }
        k.iter().zip(c).position(|(k, c)| k != c).map(|z| {
            format!(
                "{name}: zuerst Eingabe {b}, Zeile {z}: Karte {} gegen CPU {}",
                k[z], c[z]
            )
        })
    })
}

/// **Die Selbstpruefung einer Karte.** `Ok` heisst: Sie rechnet in allen
/// Faellen Bit fuer Bit wie die CPU.
pub(super) fn selbstpruefung(k: &super::treiber::Karte) -> Result<(), String> {
    use super::verteiler::Teil;
    let faelle = faelle();
    let scheiben: Vec<Vec<&[i16]>> = faelle
        .iter()
        .map(|f| f.eingaben.iter().map(|e| e.as_slice()).collect())
        .collect();
    let jobs: Vec<super::Job<'_>> = faelle
        .iter()
        .zip(&scheiben)
        .map(|(f, xs)| super::Job {
            xs,
            w: f.gewichte(),
            spalten: f.spalten,
            abstaende: f.abstaende(),
        })
        .collect();
    let erwartet: Vec<Vec<Vec<i16>>> = faelle
        .iter()
        .map(Fall::erwartet)
        .collect::<Result<_, _>>()?;
    if !erwartet[0]
        .iter()
        .flatten()
        .any(|&v| v != 0 && v != i16::MAX && v != i16::MIN)
        && !erwartet[1]
            .iter()
            .flatten()
            .any(|&v| v != 0 && v != i16::MAX && v != i16::MIN)
    {
        return Err("die Pruefung rechnet nur Nullen oder Saettigung".into());
    }

    // 1. Jeder Fall fuer sich.
    for (i, f) in faelle.iter().enumerate() {
        let teil = [Teil {
            auftrag: i,
            von: 0,
            bis: f.zeilen,
        }];
        let mut aus = super::auf_karte(k, &teil, &jobs)?;
        let karte = entflechten(aus.pop().unwrap_or_default(), f.zeilen);
        if let Some(a) = abweichung(&f.name, &karte, &erwartet[i]) {
            return Err(a);
        }
    }

    // 2. Alle zugleich, die groesseren geteilt: jeder Fall mit mehr als
    //    einer Kachel in zwei Teilen mit einer Grenze, die keine Kachel
    //    trifft. Damit laufen Versaetze, Teilgewichte und das Zusammensetzen.
    let mut teile = Vec::new();
    for (i, f) in faelle.iter().enumerate() {
        if f.zeilen > 64 {
            let mitte = f.zeilen / 2 + 3;
            teile.push(Teil {
                auftrag: i,
                von: 0,
                bis: mitte,
            });
            teile.push(Teil {
                auftrag: i,
                von: mitte,
                bis: f.zeilen,
            });
        } else {
            teile.push(Teil {
                auftrag: i,
                von: 0,
                bis: f.zeilen,
            });
        }
    }
    let aus = super::auf_karte(k, &teile, &jobs)?;
    let mut zusammen: Vec<Vec<Vec<i16>>> = faelle
        .iter()
        .map(|f| vec![vec![0i16; f.zeilen]; f.eingaben.len()])
        .collect();
    for (t, werte) in teile.iter().zip(aus) {
        let n = t.bis - t.von;
        for (b, zeile) in zusammen[t.auftrag].iter_mut().enumerate() {
            zeile[t.von..t.bis].copy_from_slice(&werte[b * n..(b + 1) * n]);
        }
    }
    for (i, f) in faelle.iter().enumerate() {
        if let Some(a) = abweichung(
            &format!("{} im Buendel", f.name),
            &zusammen[i],
            &erwartet[i],
        ) {
            return Err(a);
        }
    }
    vektoren_pruefen(k, &faelle, &erwartet)?;
    sammel_pruefen(k, &faelle, &erwartet)?;
    zustand_pruefen(k)?;
    // Die Kerne des Kartenwegs haben keine Nachbildung auf der CPU; ihre
    // Proben laufen auf echten Karten und im C++-Nachbau.
    if !k.nachgebildet() {
        super::kartenweg_proben::kernproben_pruefen(k)?;
    }
    kopf_pruefen(k)
}

/// **Die Vektorkerne** (`myl_mv8`, `myl_mv3`, `myl_mv4`): jeder Fall, jede
/// Eingabe einzeln, gegen dieselbe Erwartung der CPU wie die Kachelkerne.
fn vektoren_pruefen(
    k: &super::treiber::Karte,
    faelle: &[Fall],
    erwartet: &[Vec<Vec<i16>>],
) -> Result<(), String> {
    use super::treiber::Kern;
    for (f, cpu) in faelle.iter().zip(erwartet) {
        let mut belegt = Vec::new();
        let ergebnis = (|| -> Result<(), String> {
            let _tor = super::weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            k.aktivieren()?;
            let mut neu = |daten: &[u8]| -> Result<super::treiber::Zeiger, String> {
                let z = k.belegen(daten.len().max(1))?;
                belegt.push(z);
                k.hoch(z, daten)?;
                Ok(z)
            };
            let (kern, gewichte) = match &f.daten {
                Daten::Int8(w) => (Kern::Mv8, vec![neu(super::bytes_i8(w))?]),
                Daten::Ternaer { muster, betraege } => (
                    Kern::Mv3,
                    vec![neu(muster)?, neu(super::bytes_i16(betraege))?],
                ),
                Daten::Vierbit { codes, gitter } => (Kern::Mv4, vec![neu(codes)?, neu(gitter)?]),
            };
            let pa = neu(super::bytes_i8(&f.abstaende()))?;
            let po = neu(&vec![0u8; f.zeilen * 2])?;
            for (b, x) in f.eingaben.iter().enumerate() {
                let px = neu(super::bytes_i16(x))?;
                let mut zeiger = gewichte.clone();
                zeiger.extend([px, pa, po]);
                k.starten(kern, &zeiger, f.zeilen, f.spalten, 1)?;
                k.warten()?;
                let mut karte = vec![0i16; f.zeilen];
                k.runter(super::bytes_i16_mut(&mut karte), po)?;
                if let Some(a) = abweichung(
                    &format!("{} als Vektor, Eingabe {b}", f.name),
                    &[karte],
                    &cpu[b..b + 1],
                ) {
                    return Err(a);
                }
            }
            Ok(())
        })();
        for z in belegt {
            k.freigeben(z);
        }
        ergebnis?;
    }
    Ok(())
}

/// **Der Sammelkern** (`myl_mv_sammel`): alle Faelle in einem Start, je
/// Fall seine letzte Eingabe, dazu jeder zweimal hintereinander (dieselbe
/// Matrix in zwei Auftraegen). Gegen dieselbe Erwartung der CPU.
fn sammel_pruefen(
    k: &super::treiber::Karte,
    faelle: &[Fall],
    erwartet: &[Vec<Vec<i16>>],
) -> Result<(), String> {
    let mut belegt = Vec::new();
    let ergebnis = (|| -> Result<(), String> {
        let _tor = super::weg::tor(k.nummer);
        let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
        k.aktivieren()?;
        let mut neu = |daten: &[u8]| -> Result<super::treiber::Zeiger, String> {
            let z = k.belegen(daten.len().max(1))?;
            belegt.push(z);
            k.hoch(z, daten)?;
            Ok(z)
        };
        let mut tabelle: Vec<super::Sammelauftrag> = Vec::new();
        let mut ziele: Vec<(super::treiber::Zeiger, usize, Vec<i16>, String)> = Vec::new();
        let mut block0 = 0i32;
        for runde in 0..2 {
            for (f, cpu) in faelle.iter().zip(erwartet) {
                let b = f.eingaben.len() - 1;
                let (art, w, hilf) = match &f.daten {
                    Daten::Int8(w) => (0, neu(super::bytes_i8(w))?, 0),
                    Daten::Ternaer { muster, betraege } => {
                        (1, neu(muster)?, neu(super::bytes_i16(betraege))?)
                    }
                    Daten::Vierbit { codes, gitter } => (2, neu(codes)?, neu(gitter)?),
                };
                let x = neu(super::bytes_i16(&f.eingaben[b]))?;
                let abstaende = neu(super::bytes_i8(&f.abstaende()))?;
                let aus = neu(&vec![0u8; f.zeilen * 2])?;
                tabelle.push(super::Sammelauftrag {
                    w,
                    hilf,
                    x,
                    abstaende,
                    aus,
                    zeilen: f.zeilen as i32,
                    spalten: f.spalten as i32,
                    art,
                    block0,
                });
                block0 += f
                    .zeilen
                    .div_ceil(super::treiber::sammel_zeilen(art, f.spalten))
                    as i32;
                ziele.push((
                    aus,
                    f.zeilen,
                    cpu[b].clone(),
                    format!("{} im Sammelkern, Runde {runde}", f.name),
                ));
            }
        }
        let mut roh = vec![0u8; tabelle.len() * super::Sammelauftrag::BYTES];
        for (a, ziel) in tabelle
            .iter()
            .zip(roh.as_chunks_mut::<{ super::Sammelauftrag::BYTES }>().0)
        {
            a.schreiben(ziel);
        }
        let pt = neu(&roh)?;
        k.starten_sammel(pt, tabelle.len(), block0 as usize)?;
        k.warten()?;
        for (aus, zeilen, cpu, name) in ziele {
            let mut karte = vec![0i16; zeilen];
            k.runter(super::bytes_i16_mut(&mut karte), aus)?;
            if let Some(a) = abweichung(&name, &[karte], &[cpu]) {
                return Err(a);
            }
        }
        Ok(())
    })();
    for z in belegt {
        k.freigeben(z);
    }
    ergebnis
}

/// **Ein Fall des Zustandsschritts** (`myl_zustand_schritt`): ein
/// Anfangszustand und mehrere Token hintereinander.
pub(super) struct Zustandsfall {
    pub koepfe: usize,
    pub sd: usize,
    pub wd: usize,
    pub faecher: usize,
    pub anfang: Vec<crate::zustandsschicht::Zustand>,
    /// Je Token `(q, k, v, g, beta)`: `q` und `k` je Schluesselkopf
    /// hintereinander, `v` je Wertkopf, `g` und `beta` je Wertkopf.
    pub schritte: Vec<Zustandseingabe>,
}

/// Die Eingaben eines Tokens: `(q, k, v, g, beta)`.
pub(super) type Zustandseingabe = (Vec<i16>, Vec<i16>, Vec<i16>, Vec<i64>, Vec<i16>);

/// Je Token Ausgaben und Skalen, dazu der Zustand am Ende.
pub(super) type Zustandserwartung = (
    Vec<(Vec<i16>, Vec<u8>)>,
    Vec<crate::zustandsschicht::Zustand>,
);

impl Zustandsfall {
    /// **Die Erwartung der CPU**: je Token Ausgaben und Skalen aus
    /// `zustandsschicht::schritte_fenster`, dazu der Zustand am Ende.
    pub fn erwartet(&self) -> Zustandserwartung {
        let mut z = self.anfang.clone();
        let mut je_token = Vec::new();
        for (q, k, v, g, beta) in &self.schritte {
            let (sd, wd, f) = (self.sd, self.wd, self.faecher);
            let (mut aus, mut fracs) = crate::zustandsschicht::schritte_fenster(
                &mut z,
                1,
                |h, _| {
                    let s = h / f;
                    (
                        &q[s * sd..(s + 1) * sd],
                        &k[s * sd..(s + 1) * sd],
                        &v[h * wd..(h + 1) * wd],
                        g[h],
                        beta[h],
                    )
                },
                1,
            );
            je_token.push((
                aus.pop().expect("ein Token"),
                fracs.pop().expect("ein Token"),
            ));
        }
        (je_token, z)
    }
}

/// **Der Fall des Zustandsschritts**: vier Wertkoepfe auf zwei
/// Schluesselkoepfen, 40 Zeilen, 96 Spalten (kein Vielfaches von 32), drei
/// Token. Zerfall exakt eins, knapp darunter, ueber eins (der breite Weg der
/// CPU) und null; Schluessel mit Nullen und Extremwerten; Werte bis 2^44, bei
/// denen die Umwandlungen nach int32 abschneiden. Ein Umlauf in int64 bleibt
/// ungeprueft: `cargo test` uebersetzt ohne Optimierung, und dort bricht die
/// CPU bei einem Ueberlauf ab, statt umzulaufen.
pub(super) fn zustandsfall() -> Zustandsfall {
    let mut z = Zufall(0x5851_f42d_4c95_7f2d);
    let (koepfe, sd, wd, faecher) = (4usize, 40usize, 96usize, 2usize);
    let mut anfang = Vec::new();
    for _ in 0..koepfe {
        let mut st = crate::zustandsschicht::Zustand::leer(sd, wd);
        for a in 0..sd {
            for b in 0..wd {
                st.set(a, b, (z.naechste() % (1 << 45)) as i64 - (1i64 << 44));
            }
        }
        anfang.push(st);
    }
    let extrem = |z: &mut Zufall, i: usize| -> i16 {
        match i % 11 {
            0 => 0,
            1 => i16::MAX,
            2 => i16::MIN,
            _ => z.naechste() as i16,
        }
    };
    let mut schritte = Vec::new();
    for t in 0..3usize {
        let n = koepfe / faecher * sd;
        let q: Vec<i16> = (0..n).map(|i| extrem(&mut z, i + 3 * t)).collect();
        let k: Vec<i16> = (0..n).map(|i| extrem(&mut z, i + 5 * t + 1)).collect();
        let v: Vec<i16> = (0..koepfe * wd).map(|_| z.naechste() as i16).collect();
        let g: Vec<i64> = (0..koepfe)
            .map(|h| match (h + t) % 4 {
                _ if h == 1 => 1i64 << 28,
                0 => (1i64 << 28) - 777,
                2 => 3i64 << 27,
                3 => 0,
                _ => (1i64 << 28) - 1,
            })
            .collect();
        let beta: Vec<i16> = (0..koepfe).map(|h| extrem(&mut z, h + t)).collect();
        schritte.push((q, k, v, g, beta));
    }
    Zustandsfall {
        koepfe,
        sd,
        wd,
        faecher,
        anfang,
        schritte,
    }
}

/// **Der Zustandsschritt auf der Karte `k`**, gegen die CPU: Ausgaben und
/// Skalen je Token und der Zustand am Ende.
fn zustand_pruefen(k: &super::treiber::Karte) -> Result<(), String> {
    let f = zustandsfall();
    let (erwartet, ende) = f.erwartet();
    let mut roh: Vec<u8> = Vec::new();
    for st in &f.anfang {
        for w in st.werte() {
            roh.extend_from_slice(&w.to_le_bytes());
        }
    }
    let werte = {
        let _tor = super::weg::tor(k.nummer);
        let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
        k.aktivieren()?;
        let p = k.belegen(roh.len())?;
        if let Err(e) = k.hoch(p, &roh) {
            k.freigeben(p);
            return Err(e);
        }
        p
    };
    let ergebnis = (|| -> Result<(), String> {
        for (t, ((q, kk, v, g, beta), (aus, fracs))) in f.schritte.iter().zip(&erwartet).enumerate()
        {
            let (karte, kfracs) = super::zustand_schritt_auf(
                k,
                werte,
                (f.koepfe, f.sd, f.wd),
                q,
                kk,
                v,
                g,
                beta,
                f.faecher,
            )?;
            if kfracs != *fracs {
                return Err(format!(
                    "Zustandsschritt, Token {t}: Skalen {kfracs:?} gegen CPU {fracs:?}"
                ));
            }
            if let Some(a) = abweichung(
                &format!("Zustandsschritt, Token {t}"),
                &[karte],
                std::slice::from_ref(aus),
            ) {
                return Err(a);
            }
        }
        let mut zurueck: Vec<crate::zustandsschicht::Zustand> = f.anfang.clone();
        let n = f.sd * f.wd * 8;
        let mut roh = vec![0u8; f.koepfe * n];
        {
            let _tor = super::weg::tor(k.nummer);
            let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
            k.aktivieren()?;
            k.runter(&mut roh, werte)?;
        }
        for (st, stueck) in zurueck.iter_mut().zip(roh.chunks_exact(n)) {
            for (w, b) in st.werte_mut().iter_mut().zip(stueck.as_chunks::<8>().0) {
                *w = i64::from_le_bytes(*b);
            }
        }
        for (h, (a, b)) in zurueck.iter().zip(&ende).enumerate() {
            if let Some(i) = a.werte().iter().zip(b.werte()).position(|(x, y)| x != y) {
                return Err(format!(
                    "Zustandsschritt: Kopf {h}, Wert {i} am Ende: Karte {} gegen CPU {}",
                    a.werte()[i],
                    b.werte()[i]
                ));
            }
        }
        Ok(())
    })();
    {
        let _tor = super::weg::tor(k.nummer);
        let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if k.aktivieren().is_ok() {
            k.freigeben(werte);
        }
    }
    ergebnis
}

/// **Die Faelle des Kopfs**: Gewichte, Eingabe, Abstaende und Zusaetze mit
/// Extremwerten, Zeilen ueber mehrere Fadengruppen mit Rest (301 = 37 * 8 +
/// 5), Spalten, die kein Vielfaches der 32 Bahnen sind (203), Rechts- und
/// Linksschieben und Kappen auf int32 in beide Richtungen. Zwei Masse
/// ([`KOPFMASSE`]): 203 Spalten fuer den Weg Wert fuer Wert, 256 fuer den Weg
/// mit vier Werten je Zugriff.
pub(super) const KOPFMASSE: [(usize, usize); 2] = [(301, 203), (77, 256)];

pub(super) fn kopffall(
    zeilen: usize,
    spalten: usize,
) -> (Vec<i16>, Vec<i16>, Vec<u8>, usize, usize) {
    let mut zustand: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut zahl = || {
        zustand ^= zustand << 13;
        zustand ^= zustand >> 7;
        zustand ^= zustand << 17;
        zustand
    };
    let mut w: Vec<i16> = (0..zeilen * spalten).map(|_| zahl() as i16).collect();
    // Zeile 0 ganz aus Extremwerten, Zeile 1 die Gegenrichtung.
    for k in 0..spalten {
        w[k] = i16::MIN;
        w[spalten + k] = i16::MAX;
    }
    let mut x: Vec<i16> = (0..spalten).map(|_| zahl() as i16).collect();
    x[0] = i16::MIN;
    x[1] = i16::MAX;
    let abstaende: Vec<u8> = (0..zeilen).map(|z| (z % 41) as u8).collect();
    (w, x, abstaende, zeilen, spalten)
}

/// **Der Kopf auf dieser Karte**, mit dauerhaft belegten Puffern wie im
/// Betrieb, gegen [`super::nachbaukarte::kopf_zeile`].
fn kopf_pruefen(k: &super::treiber::Karte) -> Result<(), String> {
    for (z, s) in KOPFMASSE {
        kopf_pruefen_mit(k, z, s)?;
    }
    Ok(())
}

fn kopf_pruefen_mit(
    k: &super::treiber::Karte,
    zeilen: usize,
    spalten: usize,
) -> Result<(), String> {
    let (w, x, abstaende, zeilen, spalten) = kopffall(zeilen, spalten);
    let mut belegt = Vec::new();
    let ergebnis = (|| -> Result<(), String> {
        let _tor = super::weg::tor(k.nummer);
        let _sperre = k.sperre.lock().unwrap_or_else(|e| e.into_inner());
        k.aktivieren()?;
        let mut neu = |bytes: usize| -> Result<super::treiber::Zeiger, String> {
            let z = k.belegen(bytes)?;
            belegt.push(z);
            Ok(z)
        };
        let (pw, px, pa, po) = (
            neu(w.len() * 2)?,
            neu(x.len() * 2)?,
            neu(zeilen)?,
            neu(zeilen * 4)?,
        );
        k.hoch(pw, super::bytes_i16(&w))?;
        k.hoch(px, super::bytes_i16(&x))?;
        k.hoch(pa, &abstaende)?;
        for zusatz in [-12i32, 0, 9] {
            k.starten_kopf([pw, px, pa, po], zeilen, spalten, zusatz)?;
            k.warten()?;
            let mut karte = vec![0i32; zeilen];
            // SAFETY: `i32` hat keine ungueltigen Bitmuster.
            let bytes = unsafe {
                std::slice::from_raw_parts_mut(karte.as_mut_ptr() as *mut u8, zeilen * 4)
            };
            k.runter(bytes, po)?;
            for z in 0..zeilen {
                let cpu = super::nachbaukarte::kopf_zeile(
                    &w[z * spalten..(z + 1) * spalten],
                    &x,
                    abstaende[z],
                    zusatz,
                );
                if karte[z] != cpu {
                    return Err(format!(
                        "Kopf, Zusatz {zusatz}: zuerst Zeile {z}: Karte {} gegen CPU {cpu}",
                        karte[z]
                    ));
                }
            }
        }
        Ok(())
    })();
    for z in belegt {
        k.freigeben(z);
    }
    ergebnis
}

/// Macht aus `stapel * zeilen` Werten eine Zeile je Eingabe.
fn entflechten(flach: Vec<i16>, zeilen: usize) -> Vec<Vec<i16>> {
    if zeilen == 0 {
        return Vec::new();
    }
    flach.chunks_exact(zeilen).map(<[i16]>::to_vec).collect()
}
