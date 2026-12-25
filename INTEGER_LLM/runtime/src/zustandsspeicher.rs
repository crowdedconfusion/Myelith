//! **Der Speicher der rekurrenten Ebenen**: Zustand und Faltungsfenster.
//!
//! # ⚑ Der Unterschied zum KV-Speicher, und er ist der Sinn der Sache
//!
//! Der KV-Speicher **waechst mit der Folge**: je Position ein Schluessel
//! und ein Wert, je Ebene und Kopf. Dieser Speicher hier **waechst
//! nicht**. Der Zustand einer rekurrenten Ebene ist eine Matrix fester
//! Groesse, `schluessel_dim` mal `wert_dim`, ganz gleich ob zehn oder
//! zweihunderttausend Token gelaufen sind.
//!
//! ⚑ **Das ist der Grund, warum diese Bauart lange Folgen traegt.** Beim
//! grossen Modell sind 30 von 40 Ebenen rekurrent; nur die uebrigen zehn
//! legen ueberhaupt etwas ab, das mit der Laenge waechst.
//!
//! # ⚑ Warum nur die rekurrenten Ebenen belegt werden
//!
//! Ein Zustand je Kopf sind `128 * 128 * 8` Bytes, also 128 KiB; bei 32
//! Koepfen 4 MiB je Ebene. **Fuer alle 40 Ebenen zu belegen kostete 40
//! MiB fuer nichts.** Belegt werden deshalb nur die rekurrenten, und ein
//! Platztisch bildet den absoluten Ebenenindex darauf ab.
//!
//! ⚠️ **Der Zugriff auf eine achtsame Ebene bricht ab** und liefert
//! keinen Ersatzzustand. Wer hier landet, hat die Ebenenart nicht
//! geprueft, und ein leerer Zustand waere eine falsche Zahl ohne Meldung.

use integer_llm_kernels::faltung::{Faltungsfenster, KERN};
use integer_llm_kernels::zustandsschicht::Zustand;

/// ⚑ **Klonbar fuer den Merkpunkt** (siehe `KVCache::merken`): Ein
/// rekurrenter Zustand laesst sich nicht zurueckrechnen, aber aufheben.
///
/// # ⛔️ Der Zustand auf der Karte (12.99i, Stufe 2b, 2026-12-13)
///
/// Im Decode darf der Zustand einer Ebene auf einer Karte liegen
/// ([`Zustandsspeicher::karten_schritt`]). **Dann gilt die Karte**, und die
/// Kopie hier ist veraltet. Jeder Zugriff der CPU (`zustand_mut`,
/// `zustaende_mut`, der Klon) holt den Stand vorher herunter; `zustand_mut`
/// und `zustaende_mut` verwerfen die Kopie auf der Karte dabei, `leeren`
/// ebenso. So rechnet nie eine veraltete Kopie, weder hier noch dort.
pub struct Zustandsspeicher {
    /// Je Ebene der Platz im Feld, oder `usize::MAX` fuer „achtsam".
    plaetze: Vec<usize>,
    koepfe: usize,
    /// `zustaende[platz * koepfe + kopf]`.
    zustaende: Vec<Zustand>,
    /// Ein Fenster je rekurrenter Ebene; die Faltung laeuft ueber alle
    /// Kanaele auf einmal und nicht je Kopf.
    fenster: Vec<Faltungsfenster>,
    laenge: usize,
    /// **Der Zustand der N-Gramm-Einbettung** (Bauart mit vier Stroemen), je
    /// Ebene, die eine hat: die Vorgaenger des naechsten Tokens und das
    /// Fenster ihrer Faltung. ⚑ Er gehoert hierher, weil er sich wie ein
    /// rekurrenter Zustand nur aufheben, nicht zurueckrechnen laesst.
    ngramm: Vec<(usize, crate::model::vierstrom::Ngrammzustand)>,
    /// Je rekurrenter Ebene der Zustand auf Karten, falls er dort liegt: je
    /// Teil der erste Kopf und die Karte mit den folgenden Koepfen (eine
    /// Karte alle, oder beim Kartenweg zu zweit je Karte die Haelfte).
    karten: Vec<Vec<(usize, integer_llm_kernels::ressourcen::beschleunigt::Zustandskarte)>>,
    /// Eine Karte nahm den Zustand nicht an; dann nicht bei jedem Token neu
    /// versuchen.
    karte_aus: bool,
}

impl Clone for Zustandsspeicher {
    /// ⛔️ **Mit dem Stand der Karte**, wo der Zustand dort liegt; der Klon
    /// selbst haelt nichts auf einer Karte.
    fn clone(&self) -> Self {
        // ⚑ Was auf einer Karte liegt, ist hier veraltet und wird gleich
        //   ueberschrieben: dort ein leerer Zustand statt einer Kopie
        //   (2026-12-25).
        let auf_karte = self.auf_karte();
        let mut zustaende: Vec<Zustand> = self
            .zustaende
            .iter()
            .zip(&auf_karte)
            .map(|(z, &dort)| if dort { Zustand::leer(z.schluessel_dim, z.wert_dim) } else { z.clone() })
            .collect();
        let mut fenster = self.fenster.clone();
        for (p, teile) in self.karten.iter().enumerate() {
            for (kopf0, k) in teile {
                let von = p * self.koepfe + kopf0;
                k.herunter(&mut zustaende[von..von + k.koepfe()])
                    .and_then(|_| k.fenster_lesen(&mut fenster[p]))
                    .unwrap_or_else(|e| panic!("Der Zustand der Karte laesst sich nicht lesen: {e}"));
            }
        }
        Self {
            plaetze: self.plaetze.clone(),
            koepfe: self.koepfe,
            zustaende,
            fenster,
            laenge: self.laenge,
            ngramm: self.ngramm.clone(),
            karten: (0..self.karten.len()).map(|_| Vec::new()).collect(),
            karte_aus: self.karte_aus,
        }
    }

    /// ⚑ **Zurueck auf einen Merkpunkt, in die vorhandenen Puffer**
    /// (2026-12-25, `KVCache::zurueck_auf`): Liegt eine Ebene hier auf einer
    /// Karte, geht der Stand der Quelle in deren Puffer
    /// (`Zustandskarte::ueberschreiben`), die Adressen bleiben und mit ihnen
    /// die aufgenommenen Ablaeufe des Stromwegs. Vorher galt `*self =
    /// quelle.clone()`: alles kopiert, die Karten freigegeben und beim
    /// naechsten Schritt neu belegt und hochgeladen. Passt etwas nicht
    /// (andere Form, eine Karte scheitert), wie vorher.
    fn clone_from(&mut self, quelle: &Self) {
        let passt = self.plaetze == quelle.plaetze
            && self.koepfe == quelle.koepfe
            && self.zustaende.len() == quelle.zustaende.len()
            && self.fenster.len() == quelle.fenster.len()
            && quelle.karten.iter().all(Vec::is_empty)
            && self
                .zustaende
                .iter()
                .zip(&quelle.zustaende)
                .all(|(a, b)| a.schluessel_dim == b.schluessel_dim && a.wert_dim == b.wert_dim);
        if !passt {
            *self = quelle.clone();
            return;
        }
        for p in 0..self.fenster.len() {
            let mut dort = vec![false; self.koepfe];
            let mut gut = true;
            for (kopf0, k) in &self.karten[p] {
                let von = p * self.koepfe + kopf0;
                if k.ueberschreiben(&quelle.zustaende[von..von + k.koepfe()], &quelle.fenster[p]).is_err() {
                    gut = false;
                    break;
                }
                dort[*kopf0..kopf0 + k.koepfe()].iter_mut().for_each(|a| *a = true);
            }
            if !gut {
                // Die Karte gibt ihren Stand nicht ab, er wird ersetzt.
                self.karten[p].clear();
                dort.iter_mut().for_each(|a| *a = false);
            }
            for (kopf, &auf) in dort.iter().enumerate() {
                if !auf {
                    let i = p * self.koepfe + kopf;
                    self.zustaende[i] = quelle.zustaende[i].clone();
                }
            }
            self.fenster[p] = quelle.fenster[p].clone();
        }
        self.laenge = quelle.laenge;
        self.ngramm = quelle.ngramm.clone();
    }
}

impl Zustandsspeicher {
    /// Je Kopf: liegt er auf einer Karte (dann ist die Kopie hier veraltet)?
    fn auf_karte(&self) -> Vec<bool> {
        let mut dort = vec![false; self.zustaende.len()];
        for (p, teile) in self.karten.iter().enumerate() {
            for (kopf0, k) in teile {
                let von = p * self.koepfe + kopf0;
                dort[von..von + k.koepfe()].iter_mut().for_each(|a| *a = true);
            }
        }
        dort
    }

    /// ⚑ **Der Klon in einen vorhandenen Speicher** (2026-12-25, Merkpunkte):
    /// dieselben Zahlen wie [`Clone::clone`], aber in die Puffer von `ziel`
    /// (etwa ein verworfener Merkpunkt derselben Form), ohne neue
    /// Speicherseiten; beim Stromweg kommen rund 127 MB je Merkpunkt von den
    /// Karten. `false`: die Form passt nicht oder eine Karte gab nichts her;
    /// dann ist `ziel` unbrauchbar und der Aufrufer klont neu.
    pub fn kopie_in(&self, ziel: &mut Self) -> bool {
        let passt = ziel.plaetze == self.plaetze
            && ziel.koepfe == self.koepfe
            && ziel.zustaende.len() == self.zustaende.len()
            && ziel.fenster.len() == self.fenster.len()
            && ziel.karten.iter().all(Vec::is_empty)
            && ziel
                .zustaende
                .iter()
                .zip(&self.zustaende)
                .all(|(a, b)| a.schluessel_dim == b.schluessel_dim && a.wert_dim == b.wert_dim);
        if !passt {
            return false;
        }
        for ((z, q), dort) in ziel.zustaende.iter_mut().zip(&self.zustaende).zip(self.auf_karte()) {
            if !dort {
                *z = q.clone();
            }
        }
        ziel.fenster = self.fenster.clone();
        for (p, teile) in self.karten.iter().enumerate() {
            for (kopf0, k) in teile {
                let von = p * self.koepfe + kopf0;
                if k.herunter(&mut ziel.zustaende[von..von + k.koepfe()]).and_then(|_| k.fenster_lesen(&mut ziel.fenster[p])).is_err() {
                    return false;
                }
            }
        }
        ziel.laenge = self.laenge;
        ziel.ngramm = self.ngramm.clone();
        ziel.karte_aus = self.karte_aus;
        true
    }

    /// **Legt den Speicher an**, nach der Ebenenliste.
    ///
    /// `rekurrent[i]` sagt, ob Ebene `i` rekurrent mischt.
    pub fn neu(
        rekurrent: &[bool],
        koepfe: usize,
        schluessel_dim: usize,
        wert_dim: usize,
        kanaele: usize,
    ) -> Self {
        assert!(koepfe > 0, "ohne Koepfe gibt es nichts abzulegen");
        let mut plaetze = vec![usize::MAX; rekurrent.len()];
        let mut zustaende = Vec::new();
        let mut fenster = Vec::new();
        for (i, &ist) in rekurrent.iter().enumerate() {
            if !ist {
                continue;
            }
            plaetze[i] = fenster.len();
            for _ in 0..koepfe {
                zustaende.push(Zustand::leer(schluessel_dim, wert_dim));
            }
            fenster.push(Faltungsfenster::leer(kanaele, KERN));
        }
        let karten = (0..fenster.len()).map(|_| Vec::new()).collect();
        Self { plaetze, koepfe, zustaende, fenster, laenge: 0, ngramm: Vec::new(), karten, karte_aus: false }
    }

    /// **Der N-Gramm-Zustand einer Ebene**, beim ersten Mal mit `anlegen`.
    pub fn ngramm_bereit(
        &mut self,
        ebene: usize,
        anlegen: impl FnOnce() -> crate::model::vierstrom::Ngrammzustand,
    ) -> &mut crate::model::vierstrom::Ngrammzustand {
        let i = match self.ngramm.iter().position(|(e, _)| *e == ebene) {
            Some(i) => i,
            None => {
                self.ngramm.push((ebene, anlegen()));
                self.ngramm.len() - 1
            }
        };
        &mut self.ngramm[i].1
    }

    fn platz(&self, ebene: usize) -> usize {
        let p = *self.plaetze.get(ebene).unwrap_or(&usize::MAX);
        assert_ne!(
            p,
            usize::MAX,
            "Ebene {ebene} mischt nicht rekurrent und hat keinen Zustand; \
             der Aufrufer prueft die Ebenenart nicht"
        );
        p
    }

    /// Der Zustand einer Ebene und eines Kopfes, zum Fortschreiben.
    pub fn zustand_mut(&mut self, ebene: usize, kopf: usize) -> &mut Zustand {
        let p = self.platz(ebene);
        self.von_der_karte(p);
        assert!(kopf < self.koepfe, "Kopf {kopf} von {}", self.koepfe);
        &mut self.zustaende[p * self.koepfe + kopf]
    }

    /// **Alle Koepfe einer Ebene am Stueck**, zum verteilten Fortschreiben.
    ///
    /// Sie liegen hintereinander (`zustaende[platz * koepfe + kopf]`), also
    /// ist das ein Ausschnitt und keine Sammlung.
    pub fn zustaende_mut(&mut self, ebene: usize) -> &mut [Zustand] {
        let p = self.platz(ebene);
        self.von_der_karte(p);
        &mut self.zustaende[p * self.koepfe..(p + 1) * self.koepfe]
    }

    /// Dasselbe, nur lesend.
    ///
    /// ⛔️ Nicht, solange der Zustand der Ebene auf einer Karte liegt: Die
    /// Kopie hier waere veraltet. Vorher `zustaende_mut` (holt ihn zurueck).
    pub fn zustand(&self, ebene: usize, kopf: usize) -> &Zustand {
        let p = self.platz(ebene);
        assert!(self.karten[p].is_empty(), "Ebene {ebene}: der Zustand liegt auf einer Karte");
        assert!(kopf < self.koepfe, "Kopf {kopf} von {}", self.koepfe);
        &self.zustaende[p * self.koepfe + kopf]
    }

    /// Das Faltungsfenster einer Ebene, zum Fortschreiben.
    pub fn fenster_mut(&mut self, ebene: usize) -> &mut Faltungsfenster {
        let p = self.platz(ebene);
        // Liegt das Fenster auf Karten, gilt es dort: zurueckholen.
        for (_, k) in self.karten[p].iter_mut() {
            k.fenster_herunter(&mut self.fenster[p])
                .unwrap_or_else(|e| panic!("Ebene {ebene}: das Fenster der Karte laesst sich nicht zurueckholen: {e}"));
        }
        &mut self.fenster[p]
    }

    /// **Wie viele Token durchgelaufen sind.**
    ///
    /// ⚠️ **Nicht die Groesse des Speichers**, denn die aendert sich
    /// nicht. Sie steht hier, weil ein Aufrufer wissen muss, ob der
    /// Zustand zum Kontext passt, den er meint.
    pub fn laenge(&self) -> usize {
        self.laenge
    }

    /// Ein Token ist durch.
    pub fn vorruecken(&mut self) {
        self.laenge += 1;
    }

    /// **Alles auf null, wie am Anfang einer Folge.**
    ///
    /// ⚑ **Ohne neu zu belegen.** Eine neue Folge soll keinen
    /// Speicherbedarf erzeugen, den die vorige schon hatte.
    pub fn leeren(&mut self) {
        for z in self.zustaende.iter_mut() {
            z.leeren();
        }
        for f in self.fenster.iter_mut() {
            f.leeren();
        }
        // ⚑ Wie am Anfang einer Folge: Der Zustand wird beim naechsten Token
        //   neu angelegt (Kontext ganz EOS, Fenster null).
        self.ngramm.clear();
        // Die Kopien auf den Karten sind ab hier veraltet.
        self.karten.iter_mut().for_each(Vec::clear);
        self.laenge = 0;
    }

    /// Wie viele Bytes belegt sind.
    pub fn belegte_bytes(&self) -> usize {
        let z: usize = self
            .zustaende
            .iter()
            .map(|z| z.schluessel_dim * z.wert_dim * std::mem::size_of::<i64>())
            .sum();
        let f: usize = self
            .fenster
            .iter()
            .map(|f| f.kanaele * (KERN - 1) * std::mem::size_of::<i16>())
            .sum();
        z + f
    }

    /// **Holt den Zustand eines Platzes von der Karte zurueck** und verwirft
    /// die Kopie dort.
    ///
    /// ⛔️ Scheitert das, ist der Stand verloren (die Kopie hier ist veraltet),
    /// und das Programm bricht ab statt mit einer falschen Zahl weiterzurechnen.
    fn von_der_karte(&mut self, p: usize) {
        for (kopf0, mut k) in std::mem::take(&mut self.karten[p]) {
            let von = p * self.koepfe + kopf0;
            k.fenster_herunter(&mut self.fenster[p])
                .and_then(|_| k.herunter(&mut self.zustaende[von..von + k.koepfe()]))
                .unwrap_or_else(|e| panic!("Der Zustand der Karte laesst sich nicht zurueckholen: {e}"));
        }
    }

    /// **Zustand und Faltungsfenster einer Ebene auf Karten, fuer den
    /// Kartenweg** (12.99i, Stufe 2b): je Teil `(Karte, erster Kopf, Koepfe,
    /// Kanalbereiche des Fensters)`. Liegt die Ebene schon genau so, bleibt
    /// sie; sonst kommt sie erst zurueck und geht dann so hinauf. Ab da
    /// gelten Zustand und Fenster dort. Rueckgabe je Teil die Adressen von
    /// Zustand und Fenster; `None`: keine Karte (dann rechnet die CPU).
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    #[allow(clippy::type_complexity)]
    pub fn wegzustand_teile(
        &mut self,
        ebene: usize,
        teile: &[(integer_llm_kernels::ressourcen::beschleunigt::Wegkarte, usize, usize, Vec<(usize, usize)>)],
    ) -> Option<Vec<(u64, u64)>> {
        use integer_llm_kernels::ressourcen::beschleunigt::Zustandskarte;
        let p = self.platz(ebene);
        let passt = self.karten[p].len() == teile.len()
            && self.karten[p].iter().zip(teile).all(|((kopf0, k), (karte, t0, n, _))| {
                *kopf0 == *t0 && k.koepfe() == *n && k.wegkarte().gleich(karte) && k.hat_fenster()
            });
        if !passt {
            self.von_der_karte(p);
            if self.karte_aus {
                return None;
            }
            for (karte, kopf0, n, bereiche) in teile {
                let von = p * self.koepfe + kopf0;
                match Zustandskarte::anlegen_auf(&self.zustaende[von..von + n], karte)? {
                    Ok(mut k) => {
                        if let Err(e) = k.fenster_hinauf_bereiche(&self.fenster[p], bereiche) {
                            eprintln!("⚠️ Grafikkarte: das Faltungsfenster bleibt auf der CPU: {e}");
                            self.karten[p].push((*kopf0, k));
                            self.von_der_karte(p);
                            return None;
                        }
                        self.karten[p].push((*kopf0, k));
                    }
                    Err(e) => {
                        eprintln!("⚠️ Grafikkarte: der Zustand bleibt auf der CPU: {e}");
                        self.von_der_karte(p);
                        self.karte_aus = true;
                        return None;
                    }
                }
            }
        }
        Some(
            self.karten[p]
                .iter()
                .map(|(_, k)| {
                    let (z, f) = k.wegadressen();
                    (z, f.expect("eben hinaufgelegt"))
                })
                .collect(),
        )
    }

    /// **Ein Zustandsschritt fuer ein Token auf einer Karte** (12.99i, Stufe
    /// 2b, 2026-12-13): Beim ersten Mal geht der Zustand der Ebene hinauf und
    /// bleibt dort. Eingaben und Rueckgabe wie
    /// [`integer_llm_kernels::ressourcen::beschleunigt::Zustandskarte::schritt`].
    /// `None`: keine Karte (dann rechnet die CPU, der Zustand bleibt hier).
    ///
    /// ⛔️ Scheitert ein Schritt auf der Karte, ist der Stand verloren (dort
    /// vielleicht halb geschrieben, hier veraltet); das Programm bricht ab.
    #[allow(clippy::too_many_arguments)]
    pub fn karten_schritt(
        &mut self,
        ebene: usize,
        q: &[i16],
        k: &[i16],
        v: &[i16],
        g: &[i64],
        beta: &[i16],
        faecher: usize,
    ) -> Option<(Vec<i16>, Vec<u8>)> {
        use integer_llm_kernels::ressourcen::beschleunigt::Zustandskarte;
        let p = self.platz(ebene);
        // Nur mit einer Karte fuer alle Koepfe und ohne Fenster dort (die
        // Faltung rechnet auf diesem Weg die CPU); sonst erst zurueck.
        let ganz = self.karten[p].len() == 1
            && self.karten[p][0].0 == 0
            && self.karten[p][0].1.koepfe() == self.koepfe
            && !self.karten[p][0].1.hat_fenster();
        if !ganz {
            self.von_der_karte(p);
            if self.karte_aus {
                return None;
            }
            match Zustandskarte::anlegen(&self.zustaende[p * self.koepfe..(p + 1) * self.koepfe])? {
                Ok(k) => self.karten[p].push((0, k)),
                Err(e) => {
                    eprintln!("⚠️ Grafikkarte: der Zustand bleibt auf der CPU: {e}");
                    self.karte_aus = true;
                    return None;
                }
            }
        }
        let karte = &self.karten[p][0].1;
        Some(
            karte
                .schritt(q, k, v, g, beta, faecher)
                .unwrap_or_else(|e| panic!("Ebene {ebene}: der Zustandsschritt auf der Karte scheiterte: {e}")),
        )
    }

    /// Wie viele Ebenen rekurrent mischen.
    pub fn rekurrente_ebenen(&self) -> usize {
        self.fenster.len()
    }
}

#[cfg(test)]
mod proben {
    use super::*;

    fn muster() -> Vec<bool> {
        // Drei rekurrente, eine achtsame, wie beim grossen Modell.
        (0..8).map(|i| (i + 1) % 4 != 0).collect()
    }

    /// **Nur die rekurrenten Ebenen belegen Speicher.**
    #[test]
    fn achtsame_ebenen_belegen_nichts() {
        let s = Zustandsspeicher::neu(&muster(), 2, 4, 4, 16);
        assert_eq!(s.rekurrente_ebenen(), 6, "von acht Ebenen sind sechs rekurrent");
        // 6 Ebenen * 2 Koepfe * 4*4 * 8 Byte + 6 * 16 * 3 * 2 Byte
        assert_eq!(s.belegte_bytes(), 6 * 2 * 16 * 8 + 6 * 16 * 3 * 2);
    }

    /// ⛔️ **Der Zugriff auf eine achtsame Ebene bricht ab.**
    ///
    /// 📌 Ein leerer Ersatzzustand waere eine falsche Zahl ohne Meldung,
    /// und die faellt erst viel spaeter als schlechte Ausgabe auf.
    #[test]
    #[should_panic(expected = "mischt nicht rekurrent")]
    fn eine_achtsame_ebene_hat_keinen_zustand() {
        let mut s = Zustandsspeicher::neu(&muster(), 2, 4, 4, 16);
        let _ = s.zustand_mut(3, 0); // Ebene 3 ist achtsam
    }

    /// **Der Speicher waechst nicht mit der Folge.**
    ///
    /// ⚑ **Das ist die Zusage, um die es bei dieser Bauart geht**, und
    /// sie steht hier als Probe und nicht nur als Satz im Kopf.
    #[test]
    fn der_speicher_waechst_nicht_mit_der_folge() {
        let mut s = Zustandsspeicher::neu(&muster(), 2, 4, 4, 16);
        let anfang = s.belegte_bytes();
        for _ in 0..1000 {
            s.zustand_mut(0, 0).set(0, 0, 42);
            s.vorruecken();
        }
        assert_eq!(s.laenge(), 1000);
        assert_eq!(s.belegte_bytes(), anfang, "der Speicher ist gewachsen");
    }

    /// **Leeren setzt zurueck, ohne neu zu belegen.**
    #[test]
    fn leeren_setzt_zurueck() {
        let mut s = Zustandsspeicher::neu(&muster(), 2, 4, 4, 16);
        s.zustand_mut(0, 0).set(1, 1, 7);
        s.fenster_mut(0).set(0, 0, 9);
        s.vorruecken();
        let bytes = s.belegte_bytes();
        s.leeren();
        assert_eq!(s.laenge(), 0);
        assert_eq!(s.zustand(0, 0).get(1, 1), 0);
        assert_eq!(s.belegte_bytes(), bytes, "Leeren hat neu belegt");
    }

    /// ⚠️ **Zwei Koepfe teilen sich keinen Zustand.**
    #[test]
    fn koepfe_bleiben_getrennt() {
        let mut s = Zustandsspeicher::neu(&muster(), 2, 4, 4, 16);
        s.zustand_mut(0, 0).set(2, 3, 11);
        assert_eq!(s.zustand(0, 1).get(2, 3), 0, "der zweite Kopf sieht den ersten");
    }

    /// ⚠️ **Zwei Ebenen teilen sich keinen Zustand.**
    #[test]
    fn ebenen_bleiben_getrennt() {
        let mut s = Zustandsspeicher::neu(&muster(), 2, 4, 4, 16);
        s.zustand_mut(0, 0).set(2, 3, 11);
        assert_eq!(s.zustand(1, 0).get(2, 3), 0, "die zweite Ebene sieht die erste");
    }
}
