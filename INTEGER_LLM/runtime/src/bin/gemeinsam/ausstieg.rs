//! Was alle Trainingswerkzeuge mit Ausstieg teilen (`vierstrom_training`,
//! `ebenen_training`): Folgen lesen, die Antwort finden, Verlust, Treffer und
//! Kern messen, Lernfolgen mischen, Messgruppen bilden, den besten Stand
//! waehlen.
//!
//! ⚑ **Warum unter `bin/` und nicht in der Bibliothek** (2026-12-24): Die
//! Messung rechnet den Verlust in `f64` (Anzeige und Auswahl des Stands, nie
//! ein Gewicht). In der Bibliothek wiese das Gleitkomma-Audit sie zurueck,
//! `bin/` ist dort bewusst draussen, und hier stand sie schon. Eingebunden
//! wird die Datei je Werkzeug mit `#[path = "gemeinsam/ausstieg.rs"] mod
//! ausstieg;`; ein Ordner ohne `main.rs` ist fuer Cargo kein eigenes
//! Werkzeug.
#![allow(dead_code)]

use std::path::Path;

pub const LOGIT_FRAC: u32 = 16;
pub const HOECHSTENS: usize = 2048;

/// Eine Folge je Zeile: Token-IDs durch Leerzeichen, oder Text (wie
/// `buchkorpus.py` ihn schreibt), dann mit dem Tokenizer des Artefakts
/// zerlegt. Erkannt wird wie in `trainingsguete` an den ersten Zeilen.
///
/// ⛔️ **Mit dem Wortschatz des Artefakts und keinem anderen**: Ein fremder
/// ergaebe Nummern, die das Modell nie gesehen hat.
pub fn folgen_lesen(werkzeug: &str, pfad: &str, artefakt: &Path) -> Vec<Vec<usize>> {
    let text = std::fs::read_to_string(pfad).unwrap_or_else(|e| panic!("{pfad}: {e}"));
    let zeilen: Vec<&str> = text.lines().filter(|z| !z.trim().is_empty()).collect();
    let token_ids = zeilen.iter().take(4).all(|z| z.split_whitespace().all(|t| t.parse::<usize>().is_ok()));
    let wortschatz = (!token_ids).then(|| {
        integer_llm_runtime::tokenizer::Tokenizer::from_file(artefakt.join("tokenizer.json").to_str().expect("Pfad")).expect("Wortschatz des Artefakts")
    });
    let mut gekuerzt = 0usize;
    let folgen: Vec<Vec<usize>> = zeilen
        .iter()
        .map(|z| {
            let mut f: Vec<usize> = match &wortschatz {
                None => z
                    .split_whitespace()
                    .map(|t| t.parse().unwrap_or_else(|_| panic!("{pfad}: `{t}` ist keine Token-ID")))
                    .collect(),
                Some(w) => w.encode(z),
            };
            if f.len() > HOECHSTENS {
                gekuerzt += 1;
                f.truncate(HOECHSTENS);
            }
            f
        })
        .filter(|f| f.len() >= 2)
        .collect();
    let token: usize = folgen.iter().map(Vec::len).sum();
    eprintln!(
        "[{werkzeug}] {pfad}: {} Folgen, {token} Token, {}{}",
        folgen.len(),
        if token_ids { "Token-IDs" } else { "Text, mit dem Wortschatz des Artefakts zerlegt" },
        if gekuerzt > 0 { format!(", {gekuerzt} auf {HOECHSTENS} Token gekuerzt") } else { String::new() }
    );
    folgen
}

/// Die erste Position, deren Token zum Verlust zaehlt: hinter dem letzten
/// Vorkommen von `marke`; ohne Vorkommen `None`.
pub fn antwort_ab(folge: &[usize], marke: &[usize]) -> Option<usize> {
    if marke.is_empty() || folge.len() < marke.len() {
        return None;
    }
    (0..=folge.len() - marke.len()).rev().find(|&i| folge[i..i + marke.len()] == *marke).map(|i| i + marke.len())
}

/// Tokenbereiche `[a, b)` des Kerns in einer Folge (je Vorkommen einer).
pub type Spannen = Vec<(usize, usize)>;

/// Ergebnis einer Messung (Summen, nur Anzeige und Auswahl, nicht im
/// Rechenweg).
#[derive(Clone, Copy, Default)]
pub struct Messwerte {
    /// Verlustsumme und Zahl der gezaehlten Token.
    pub summe: f64,
    pub anzahl: usize,
    /// Folgen, deren gezaehlte Token alle Rang 1 haben (gierig richtig).
    pub treffer: usize,
    /// Folgen mit Kern, deren Kerntoken alle Rang 1 haben.
    pub kerntreffer: usize,
    /// Verlustsumme, Zahl und Rang-1-Zahl der Kerntoken.
    pub kern_summe: f64,
    pub kern_anzahl: usize,
    pub kern_rang1: usize,
}

impl std::ops::AddAssign for Messwerte {
    fn add_assign(&mut self, o: Self) {
        self.summe += o.summe;
        self.anzahl += o.anzahl;
        self.treffer += o.treffer;
        self.kerntreffer += o.kerntreffer;
        self.kern_summe += o.kern_summe;
        self.kern_anzahl += o.kern_anzahl;
        self.kern_rang1 += o.kern_rang1;
    }
}

/// Verlust ueber die Positionen, deren Zieltoken ab `ab[f]` liegt
/// (`ab` leer: alle), die gierig richtigen Folgen, und fuer den Kern
/// (`spannen[f]`, leer: keiner) Verlust und Rang 1 seiner Token. Ein Kerntoken
/// zaehlt nur, wenn es in den gezaehlten Positionen liegt. Eine Folge ist ein
/// Kerntreffer, wenn sie Kerntoken hat und alle Rang 1 haben.
pub fn verlust_ab(logits: &[Vec<Vec<i32>>], folgen: &[Vec<usize>], ab: &[usize], spannen: &[Spannen]) -> Messwerte {
    let mut m = Messwerte::default();
    let skala = f64::from(1u32 << LOGIT_FRAC);
    for (f, (lf, folge)) in logits.iter().zip(folgen).enumerate() {
        let a = ab.get(f).copied().unwrap_or(0);
        let mut alle_richtig = true;
        // Je Zieltoken `j` (vorhergesagt an `j - 1`): Rang 1 und Verlust.
        let mut je_token: Vec<Option<(bool, f64)>> = vec![None; folge.len()];
        for (pos, l) in lf.iter().enumerate() {
            if pos + 1 < a {
                continue;
            }
            let ziel = folge[pos + 1];
            // Rang 1: kein anderes Logit groesser, bei Gleichstand das erste.
            let erstes_max = l.iter().enumerate().fold(0usize, |b, (i, &v)| if v > l[b] { i } else { b });
            alle_richtig &= erstes_max == ziel;
            let w: Vec<f64> = l.iter().map(|&v| f64::from(v) / skala).collect();
            let mx = w.iter().cloned().fold(f64::MIN, f64::max);
            let z: f64 = w.iter().map(|v| (v - mx).exp()).sum();
            let nll = -(w[ziel] - mx - z.ln());
            je_token[pos + 1] = Some((erstes_max == ziel, nll));
            m.summe += nll;
            m.anzahl += 1;
        }
        m.treffer += usize::from(alle_richtig);
        let mut kern_da = false;
        let mut kern_alle = true;
        for &(von, bis) in spannen.get(f).map_or(&[][..], Vec::as_slice) {
            for t in je_token.iter().take(bis.min(folge.len())).skip(von).flatten() {
                kern_da = true;
                kern_alle &= t.0;
                m.kern_rang1 += usize::from(t.0);
                m.kern_summe += t.1;
                m.kern_anzahl += 1;
            }
        }
        m.kerntreffer += usize::from(kern_da && kern_alle);
    }
    m
}

/// Die Spannen einer Kernfolge in einer Folge, ab `ab` (alte Form `--kern`):
/// je Vorkommen ab ihrem zweiten Token.
pub fn spannen_der_folge(folge: &[usize], ab: usize, kern: &[usize]) -> Spannen {
    if kern.len() < 2 || folge.len() < kern.len() {
        return Vec::new();
    }
    (ab..=folge.len() - kern.len()).filter(|&i| folge[i..i + kern.len()] == *kern).map(|i| (i + 1, i + kern.len())).collect()
}

/// Eine Zeile der Kerndatei: Bereiche `a-b` durch Leerzeichen getrennt; ein
/// Anfangsbereich traegt `:a` (`a-b:a`, siehe `--kerngewicht-anfang`) und
/// zaehlt hier wie jeder andere.
pub fn spannen_lesen(zeile: &str) -> Spannen {
    let (kern, anfang) = spannen_lesen_getrennt(zeile);
    let mut alle = [kern, anfang].concat();
    alle.sort_unstable();
    alle
}

/// Eine Zeile der Kerndatei getrennt in Kernbereiche und Anfangsbereiche
/// (`a-b:a`).
pub fn spannen_lesen_getrennt(zeile: &str) -> (Spannen, Spannen) {
    let (mut kern, mut anfang) = (Vec::new(), Vec::new());
    for b in zeile.split_whitespace() {
        let (bereich, ist_anfang) = match b.strip_suffix(":a") {
            Some(r) => (r, true),
            None => (b, false),
        };
        let (a, e) = bereich.split_once('-').unwrap_or_else(|| panic!("--kerndatei: Bereich {b:?}, erwartet a-b oder a-b:a"));
        let s = (a.parse().expect("--kerndatei: Zahl"), e.parse().expect("--kerndatei: Zahl"));
        if ist_anfang { anfang.push(s) } else { kern.push(s) }
    }
    (kern, anfang)
}

/// Eine Reihenfolge der Zahlen `0..n` fuer die Runde `runde` (Fisher-Yates
/// mit dem Wuerfel des Optimierers; fest, also wiederholbar).
pub fn reihenfolge(n: usize, runde: u64) -> Vec<usize> {
    let mut r: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = (integer_llm_kernels::optimierer::wuerfel(0x6d69_7363, runde, i as u64) % (i as u64 + 1)) as usize;
        r.swap(i, j);
    }
    r
}

/// ⚑ **Die Haltemenge in Gruppen gemessen** (2026-12-19): Eine Messung rechnet
/// alle uebergebenen Folgen als eine Gruppe mit vollen Spuren; mit 583
/// Haltefolgen belegte das am 35B mit vier Stroemen ueber 92 GB. Die Logits
/// einer Folge haengen nicht an ihrer Gruppe, also sind es dieselben Zahlen.
/// `MYL_MESSGRUPPE` setzt die Groesse (Vorgabe 64).
pub fn messgruppe() -> usize {
    std::env::var("MYL_MESSGRUPPE").ok().and_then(|s| s.parse().ok()).filter(|&n: &usize| n > 0).unwrap_or(64)
}

/// Hoechstens so viele Token je Messgruppe (`MYL_MESSTOKEN`, 0 oder ohne:
/// keine Grenze). Eine Folge laenger als die Grenze bildet eine Gruppe fuer
/// sich.
pub fn messtoken() -> usize {
    std::env::var("MYL_MESSTOKEN").ok().and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// ⚑ **Die Grenzen der Messgruppen** (2026-12-22): der Reihe nach, bis
/// `zeilen` Folgen oder (mit `token` > 0) die naechste Folge die Tokengrenze
/// ueberschreiten wuerde. Kurze Folgen (Zielmass, Wache) passen so in eine
/// Gruppe, lange bleiben klein; die Logits einer Folge haengen nicht an ihrer
/// Gruppe, also dieselben Zahlen bei weniger Aufrufen.
pub fn gruppengrenzen(laengen: &[usize], zeilen: usize, token: usize) -> Vec<(usize, usize)> {
    let mut aus = Vec::new();
    let mut anfang = 0;
    while anfang < laengen.len() {
        let (mut ende, mut summe) = (anfang, 0usize);
        while ende < laengen.len() && ende - anfang < zeilen.max(1) && (ende == anfang || token == 0 || summe + laengen[ende] <= token) {
            summe += laengen[ende];
            ende += 1;
        }
        aus.push((anfang, ende));
        anfang = ende;
    }
    aus
}

/// Die Kernspalten der Zeile `ZIELMASS`: Kerntreffer, mittlerer Verlust der
/// Kerntoken, Kerntoken auf Rang 1 von allen.
pub fn kernspalten(mit_kern: bool, m: &Messwerte) -> String {
    if mit_kern {
        format!("kern\t{}\tkernverlust\t{:.4}\tkernrang1\t{}/{}", m.kerntreffer, m.kern_summe / m.kern_anzahl.max(1) as f64, m.kern_rang1, m.kern_anzahl)
    } else {
        "kern\t-".into()
    }
}

/// ⚑ **Der beste Stand nach dem Zielmass** (wie `vierstrom_training` seit
/// 2026-12-21): mehr Treffer, dann mehr Kerntreffer, bei Gleichstand ein um
/// mindestens `mindestens` Promille kleineres Mass; mit `nach_kern` zaehlen
/// nur die Treffer, und das Mass ist der glatte Kernverlust. Ein Stand zaehlt
/// nur, wenn die Wache (Perplexitaet auf allgemeinem Text) hoechstens
/// `wache_grenze` Promille ueber der vor dem Training liegt und, mit einer
/// Erhaltung, auch diese haelt ([`Erhaltung::haelt`]). Messungen ohne
/// Bestwert zaehlen erst nach dem Warmlauf zur Geduld.
pub struct Bestwahl {
    pub nach_kern: bool,
    pub mindestens: i64,
    pub wache_grenze: i64,
    pub warmlauf: u64,
    pub bester_verlust: f64,
    pub beste_treffer: (usize, usize),
    pub wache_vorher: Option<f64>,
    /// Promille, um die die Erhaltung nachgeben darf (Vorgabe 50).
    pub erhaltung_grenze: i64,
    pub erhaltung_vorher: Option<Erhaltung>,
    pub bester_schritt: Option<u64>,
    pub ohne_besserung: u64,
}

/// ⚑ **Die Erhaltung: allgemeine Fragen mit den Antworten des Modells vor dem
/// Training** (2026-12-24). Gemessen wird nur die Antwort: ihre Perplexitaet
/// und wie viele ihrer Token Rang 1 haben (gierig dieselbe Antwort).
///
/// 📌 **Warum neben der Wache:** Am kleinsten Modell (17 Ebenen, nur MLP)
/// stieg die Wache (Perplexitaet auf allgemeinem Text) nur um 1,7 %, waehrend
/// die Antwort auf die Frage nach der Hauptstadt Frankreichs zu Unsinn wurde.
/// Ein Text sagt, ob die Sprache haelt; ob das Wissen haelt, sagt erst eine
/// Antwort, und zwar die eigene von vorher.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Erhaltung {
    /// Perplexitaet der Antworttoken.
    pub perplexitaet: f64,
    /// Antworttoken auf Rang 1 und alle Antworttoken.
    pub rang1: usize,
    pub anzahl: usize,
}

impl Erhaltung {
    /// Aus den Messwerten einer Messung, deren Kernspannen die gemessenen
    /// Antworten sind (die sichtbare Antwort oder die ganze ab der Marke).
    pub fn aus(m: &Messwerte) -> Self {
        Self { perplexitaet: (m.kern_summe / m.kern_anzahl.max(1) as f64).exp(), rang1: m.kern_rang1, anzahl: m.kern_anzahl }
    }

    /// Haelt gegen `vorher`, wenn die Perplexitaet hoechstens `grenze`
    /// Promille steigt **und** hoechstens `grenze` Promille der Rang-1-Token
    /// von vorher verloren gehen (in ganzen Zahlen: `rang1 * 1000 >=
    /// vorher * (1000 - grenze)`).
    pub fn haelt(&self, vorher: &Erhaltung, grenze: i64) -> bool {
        self.perplexitaet * 1000.0 <= vorher.perplexitaet * (1000 + grenze) as f64
            && (self.rang1 as i64) * 1000 >= (vorher.rang1 as i64) * (1000 - grenze)
    }

    /// Die Spalten der Zeile `ZIELMASS`, mit `!`, wenn sie nicht haelt.
    pub fn spalten(&self, gut: bool) -> String {
        format!("erhaltung\t{:.4}{}\terhaltungrang1\t{}/{}", self.perplexitaet, if gut { "" } else { "!" }, self.rang1, self.anzahl)
    }
}

/// Das Urteil ueber eine Messung nach einem Schritt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Urteil {
    /// Ein neuer bester Stand.
    pub neu: bool,
    /// Die Wache haelt (ohne Wache: ja).
    pub wache_gut: bool,
    /// Die Erhaltung haelt (ohne Erhaltung: ja).
    pub erhaltung_gut: bool,
}

impl Bestwahl {
    pub fn neu(nach_kern: bool, mindestens: i64, wache_grenze: i64, warmlauf: u64) -> Self {
        Self {
            nach_kern,
            mindestens,
            wache_grenze,
            warmlauf,
            bester_verlust: f64::MAX,
            beste_treffer: (0, 0),
            wache_vorher: None,
            erhaltung_grenze: 50,
            erhaltung_vorher: None,
            bester_schritt: None,
            ohne_besserung: 0,
        }
    }

    /// Mass und Rang einer Messung (`verlust`: mittlerer Antwortverlust).
    pub fn mass_und_rang(&self, verlust: f64, m: &Messwerte) -> (f64, (usize, usize)) {
        if self.nach_kern {
            (m.kern_summe / m.kern_anzahl.max(1) as f64, (m.treffer, 0))
        } else {
            (verlust, (m.treffer, m.kerntreffer))
        }
    }

    /// Die Messung vor dem ersten Schritt: der Bezug fuer Stand, Wache und
    /// Erhaltung.
    pub fn vorher(&mut self, verlust: f64, m: &Messwerte, wache: Option<f64>, erhaltung: Option<Erhaltung>) {
        let (mass, rang) = self.mass_und_rang(verlust, m);
        (self.bester_verlust, self.beste_treffer, self.wache_vorher, self.erhaltung_vorher) = (mass, rang, wache, erhaltung);
    }

    /// Eine Messung nach Schritt `schritt` (gezaehlt ab 1).
    pub fn nach_schritt(&mut self, schritt: u64, verlust: f64, m: &Messwerte, wache: Option<f64>, erhaltung: Option<&Erhaltung>) -> Urteil {
        let wache_gut = match (wache, self.wache_vorher) {
            (Some(x), Some(v0)) => x * 1000.0 <= v0 * (1000 + self.wache_grenze) as f64,
            _ => true,
        };
        let erhaltung_gut = match (erhaltung, &self.erhaltung_vorher) {
            (Some(e), Some(e0)) => e.haelt(e0, self.erhaltung_grenze),
            _ => true,
        };
        let (mass, rang) = self.mass_und_rang(verlust, m);
        let besser = rang > self.beste_treffer || (rang == self.beste_treffer && mass * 1000.0 < self.bester_verlust * (1000 - self.mindestens) as f64);
        let neu = besser && wache_gut && erhaltung_gut;
        if neu {
            (self.bester_verlust, self.beste_treffer, self.bester_schritt) = (mass, rang, Some(schritt));
            self.ohne_besserung = 0;
        } else if schritt > self.warmlauf {
            self.ohne_besserung += 1;
        }
        Urteil { neu, wache_gut, erhaltung_gut }
    }

    /// Ob die Geduld erschoepft ist (`geduld` 0: nie).
    pub fn erschoepft(&self, geduld: u64) -> bool {
        geduld > 0 && self.ohne_besserung >= geduld
    }
}

/// ⚑ **Der Fuehler** (R10 d, Plan des Projektinhabers vom 2026-12-19, gebaut
/// 2026-12-25): Nach jedem Durchgang liest das Werkzeug den anonymen Speicher
/// seiner cgroup (`memory.stat`, Zeile `anon`) und haelt an, sobald er
/// `prozent` Prozent des Budgets erreicht (`memory.high`, sonst
/// `memory.max`). Danach laeuft alles wie nach dem letzten Schritt: Haltemenge,
/// Abdruck, Stand. So endet ein Lauf, der am Deckel haengen oder getoetet
/// wuerde, als Generation, die der naechste fortsetzt.
///
/// 📌 **Nicht `memory.current`**: Es zaehlt den Seitencache des abgebildeten
/// Artefakts mit und steht unter `memory.high` immer nahe der Grenze; der
/// Kernel gibt ihn bei Bedarf frei, den anonymen Speicher nicht.
pub struct Fuehler {
    stat: std::path::PathBuf,
    budget: u64,
    grenze: u64,
}

impl Fuehler {
    /// Der Fuehler der eigenen cgroup (Version 2); `None` ohne Grenze oder
    /// ohne cgroup (etwa auf dem Mac).
    pub fn neu(prozent: u64) -> Option<Fuehler> {
        let zeilen = std::fs::read_to_string("/proc/self/cgroup").ok()?;
        let pfad = zeilen.lines().find_map(|z| z.strip_prefix("0::"))?;
        Self::aus_ordner(&Path::new("/sys/fs/cgroup").join(pfad.trim_start_matches('/')), prozent)
    }

    /// Wie [`Self::neu`], fuer einen gegebenen Ordner der cgroup.
    pub fn aus_ordner(ordner: &Path, prozent: u64) -> Option<Fuehler> {
        let zahl = |datei: &str| -> Option<u64> { std::fs::read_to_string(ordner.join(datei)).ok()?.trim().parse().ok() };
        let budget = zahl("memory.high").or_else(|| zahl("memory.max"))?;
        let f = Fuehler { stat: ordner.join("memory.stat"), budget, grenze: budget / 100 * prozent.min(100) };
        f.anon().map(|_| f)
    }

    /// Der anonyme Speicher der cgroup jetzt, in Byte.
    pub fn anon(&self) -> Option<u64> {
        let stat = std::fs::read_to_string(&self.stat).ok()?;
        stat.lines().find_map(|z| z.strip_prefix("anon ")).and_then(|w| w.trim().parse().ok())
    }

    /// Das Budget in Byte (`memory.high` oder `memory.max`).
    pub fn budget(&self) -> u64 {
        self.budget
    }

    /// `Some(anon)`, wenn der anonyme Speicher die Grenze erreicht hat.
    pub fn ueber(&self) -> Option<u64> {
        self.anon().filter(|&a| a >= self.grenze)
    }
}

#[cfg(test)]
mod proben {
    use super::*;

    #[test]
    fn fuehler_liest_grenze_und_anon() {
        let ordner = std::env::temp_dir().join(format!("fuehler-probe-{}", std::process::id()));
        std::fs::create_dir_all(&ordner).expect("Ordner");
        let schreibe = |datei: &str, inhalt: &str| std::fs::write(ordner.join(datei), inhalt).expect("schreiben");
        schreibe("memory.high", "1000\n");
        schreibe("memory.max", "max\n");
        schreibe("memory.stat", "anon 849\nfile 100000\n");
        let f = Fuehler::aus_ordner(&ordner, 85).expect("Fuehler");
        assert_eq!(f.budget(), 1000);
        assert_eq!(f.anon(), Some(849));
        assert_eq!(f.ueber(), None, "849 liegt unter 85 % von 1000, der Seitencache zaehlt nicht");
        schreibe("memory.stat", "anon 850\nfile 0\n");
        assert_eq!(f.ueber(), Some(850));
        // Ohne memory.high gilt memory.max; ohne beide gibt es keinen Fuehler.
        schreibe("memory.high", "max\n");
        schreibe("memory.max", "2000\n");
        let g = Fuehler::aus_ordner(&ordner, 85).expect("Fuehler aus memory.max");
        assert_eq!((g.budget(), g.ueber()), (2000, None));
        schreibe("memory.max", "max\n");
        assert!(Fuehler::aus_ordner(&ordner, 85).is_none());
        let _ = std::fs::remove_dir_all(&ordner);
    }

    #[test]
    fn die_antwort_beginnt_hinter_der_letzten_marke() {
        let marke = [7, 8, 9];
        assert_eq!(antwort_ab(&[1, 7, 8, 9, 2, 7, 8, 9, 3, 4], &marke), Some(8));
        assert_eq!(antwort_ab(&[1, 2, 3], &marke), None);
        assert_eq!(antwort_ab(&[7, 8], &marke), None);
        assert_eq!(antwort_ab(&[7, 8, 9], &marke), Some(3));
    }

    #[test]
    fn die_reihenfolge_ist_eine_feste_vertauschung_je_runde() {
        let a = reihenfolge(50, 0);
        let mut s = a.clone();
        s.sort_unstable();
        assert_eq!(s, (0..50).collect::<Vec<_>>(), "keine Vertauschung");
        assert_eq!(a, reihenfolge(50, 0), "nicht wiederholbar");
        assert_ne!(a, reihenfolge(50, 1), "jede Runde dieselbe");
        assert_ne!(a, (0..50).collect::<Vec<_>>(), "nicht gemischt");
    }

    #[test]
    fn verlust_und_treffer_nur_ab_der_antwort() {
        // Folge 0 1 2 3, Logits je Position: Rang 1 bei 1, 0 (falsch), 3.
        let eins = 1 << LOGIT_FRAC;
        let l = |gross: usize| -> Vec<i32> { (0..4).map(|i| if i == gross { 4 * eins } else { 0 }).collect() };
        let logits = vec![vec![l(1), l(0), l(3)]];
        let folgen = vec![vec![0usize, 1, 2, 3]];
        // Ab Position 3 zaehlt nur das letzte Token: richtig.
        let m = verlust_ab(&logits, &folgen, &[3], &[]);
        assert_eq!((m.anzahl, m.treffer), (1, 1));
        // Ab Position 2 zaehlt auch das falsche: kein Treffer.
        let m = verlust_ab(&logits, &folgen, &[2], &[]);
        assert_eq!((m.anzahl, m.treffer), (2, 0));
        // Ohne Maske alle drei.
        let alle = verlust_ab(&logits, &folgen, &[], &[]);
        let ab = verlust_ab(&logits, &folgen, &[3], &[]);
        assert_eq!(alle.anzahl, 3);
        assert!(alle.summe > ab.summe);
    }

    #[test]
    fn messgruppen_nach_zeilen_und_token() {
        // Nur Zeilen: wie bisher in Schritten zu 2.
        assert_eq!(gruppengrenzen(&[5, 5, 5, 5, 5], 2, 0), vec![(0, 2), (2, 4), (4, 5)]);
        // Tokengrenze 10: 5+5, dann 20 allein (laenger als die Grenze), dann 3+3.
        assert_eq!(gruppengrenzen(&[5, 5, 20, 3, 3], 64, 10), vec![(0, 2), (2, 3), (3, 5)]);
        // Beide Grenzen: die engere gilt.
        assert_eq!(gruppengrenzen(&[1, 1, 1, 1], 3, 100), vec![(0, 3), (3, 4)]);
        // Jede Folge genau einmal, in der Reihe.
        let g = gruppengrenzen(&[7, 2, 9, 1, 4, 4, 8], 3, 12);
        assert_eq!(g.first().unwrap().0, 0);
        assert_eq!(g.last().unwrap().1, 7);
        assert!(g.windows(2).all(|w| w[0].1 == w[1].0));
        assert!(gruppengrenzen(&[], 8, 8).is_empty());
    }

    #[test]
    fn der_kern_zaehlt_ab_seinem_zweiten_token() {
        // Folge 0 1 2 3 1 2, Kern [1 2]; Rang 1 je Position: 0 (falsch fuer 1),
        // 2, 0 (falsch fuer 3), 0 (falsch fuer 1), 2.
        let eins = 1 << LOGIT_FRAC;
        let l = |gross: usize| -> Vec<i32> { (0..4).map(|i| if i == gross { 4 * eins } else { 0 }).collect() };
        let folgen = vec![vec![0usize, 1, 2, 3, 1, 2]];
        let logits = vec![vec![l(0), l(2), l(0), l(0), l(2)]];
        let kt = |lg: &Vec<Vec<Vec<i32>>>, ab: usize, kern: &[usize]| {
            let sp = vec![spannen_der_folge(&folgen[0], ab, kern)];
            verlust_ab(lg, &folgen, &[ab], &sp).kerntreffer
        };
        // Beide Vorkommen: das zweite Token (2) hat jeweils Rang 1.
        assert_eq!(kt(&logits, 1, &[1, 2]), 1);
        // Ein Vorkommen falsch: kein Kerntreffer.
        let logits_falsch = vec![vec![l(0), l(2), l(0), l(0), l(3)]];
        assert_eq!(kt(&logits_falsch, 1, &[1, 2]), 0);
        // Erst ab der Antwort (Position 4): nur das zweite Vorkommen zaehlt.
        let logits_vorne_falsch = vec![vec![l(0), l(3), l(0), l(0), l(2)]];
        assert_eq!(kt(&logits_vorne_falsch, 4, &[1, 2]), 1);
        // Kein Kern in der Antwort: kein Treffer, ganz ohne Kern auch nicht.
        assert_eq!(kt(&logits, 1, &[3, 3]), 0);
        assert_eq!(verlust_ab(&logits, &folgen, &[1], &[]).kerntreffer, 0);
    }

    #[test]
    fn kernspannen_aus_der_kerndatei_ab_dem_ersten_token() {
        // Folge 0 1 2 3 1 2; Rang 1 je Position: 1 (richtig fuer 1), 2, 0, 0, 2.
        let eins = 1 << LOGIT_FRAC;
        let l = |gross: usize| -> Vec<i32> { (0..4).map(|i| if i == gross { 4 * eins } else { 0 }).collect() };
        let folgen = vec![vec![0usize, 1, 2, 3, 1, 2]];
        let logits = vec![vec![l(1), l(2), l(0), l(0), l(2)]];
        assert_eq!(spannen_lesen("1-3 4-6"), vec![(1, 3), (4, 6)]);
        assert!(spannen_lesen("").is_empty());
        // Anfangsbereiche: getrennt lesbar, im Zielmass wie jeder Kern.
        assert_eq!(spannen_lesen("4-6 1-2:a"), vec![(1, 2), (4, 6)]);
        assert_eq!(spannen_lesen_getrennt("4-6 1-2:a"), (vec![(4, 6)], vec![(1, 2)]));
        // Erstes Vorkommen ganz richtig (Token 1 und 2), zweites nicht (Token 1 an Position 3 falsch).
        let m = verlust_ab(&logits, &folgen, &[1], &[spannen_lesen("1-3 4-6")]);
        assert_eq!((m.kerntreffer, m.kern_rang1, m.kern_anzahl), (0, 3, 4));
        // Nur das erste Vorkommen: Treffer.
        let m1 = verlust_ab(&logits, &folgen, &[1], &[spannen_lesen("1-3")]);
        assert_eq!((m1.kerntreffer, m1.kern_rang1, m1.kern_anzahl), (1, 2, 2));
        assert!(m1.kern_summe < m.kern_summe, "das falsche Token kostet Verlust");
        // Ein Kerntoken vor der Antwort zaehlt nicht.
        let m2 = verlust_ab(&logits, &folgen, &[3], &[spannen_lesen("1-3")]);
        assert_eq!((m2.kerntreffer, m2.kern_anzahl), (0, 0));
    }

    #[test]
    fn bestwahl_wie_im_vierstromwerkzeug() {
        let mw = |treffer, kerntreffer, kern_summe: f64, kern_anzahl| Messwerte { treffer, kerntreffer, kern_summe, kern_anzahl, ..Default::default() };
        let u = |neu, wache_gut| Urteil { neu, wache_gut, erhaltung_gut: true };
        // Nach Antwortverlust: mehr Treffer schlagen jedes Mass.
        let mut b = Bestwahl::neu(false, 10, 50, 2);
        b.vorher(1.0, &mw(0, 0, 0.0, 0), Some(20.0), None);
        assert_eq!(b.nach_schritt(1, 2.0, &mw(1, 0, 0.0, 0), Some(20.0), None), u(true, true));
        // Gleiche Treffer: nur um mindestens 10 Promille kleiner zaehlt.
        assert!(!b.nach_schritt(2, 1.995, &mw(1, 0, 0.0, 0), Some(20.0), None).neu);
        assert_eq!(b.ohne_besserung, 0, "im Warmlauf zaehlt keine Geduld");
        assert!(b.nach_schritt(3, 1.97, &mw(1, 0, 0.0, 0), Some(20.0), None).neu);
        assert_eq!(b.bester_schritt, Some(3));
        // Wache ueber der Grenze (+5 %): kein Bestwert, Geduld zaehlt.
        assert_eq!(b.nach_schritt(4, 1.0, &mw(1, 0, 0.0, 0), Some(21.2), None), u(false, false));
        assert_eq!(b.ohne_besserung, 1);
        assert!(b.erschoepft(1) && !b.erschoepft(2) && !b.erschoepft(0));
        // Nach Kern: das Mass ist der Kernverlust, Kerntreffer zaehlen nicht.
        let mut k = Bestwahl::neu(true, 0, 50, 0);
        k.vorher(9.0, &mw(0, 5, 4.0, 2), None, None);
        assert_eq!(k.bester_verlust, 2.0);
        assert!(k.nach_schritt(1, 9.0, &mw(0, 0, 3.0, 2), None, None).neu, "weniger Kerntreffer, kleinerer Kernverlust");
        assert!(!k.nach_schritt(2, 0.1, &mw(0, 9, 3.2, 2), None, None).neu);
        assert_eq!(k.ohne_besserung, 1);
    }

    /// ⚑ **Die Erhaltung haelt oder nicht, unabhaengig von der Wache**
    /// (2026-12-24): Ein Stand mit besserem Zielmass und guter Wache zaehlt
    /// nicht, wenn die Antworten von vorher verloren gehen (Rang-1-Token oder
    /// Perplexitaet ueber der Grenze); an der Grenze haelt sie noch.
    #[test]
    fn erhaltung_haelt_den_stand_zurueck() {
        let e = |perplexitaet, rang1| Erhaltung { perplexitaet, rang1, anzahl: 1000 };
        let vorher = e(20.0, 800);
        assert!(e(21.0, 760).haelt(&vorher, 50), "genau an beiden Grenzen");
        assert!(!e(21.0, 759).haelt(&vorher, 50), "ein Rang-1-Token zu wenig");
        assert!(!e(21.1, 800).haelt(&vorher, 50), "Perplexitaet ueber der Grenze");
        assert!(e(15.0, 900).haelt(&vorher, 0), "besser haelt auch ohne Spielraum");

        let mw = |kern_summe: f64| Messwerte { kern_summe, kern_anzahl: 2, ..Default::default() };
        let mut b = Bestwahl::neu(true, 0, 50, 0);
        b.vorher(9.0, &mw(4.0), Some(20.0), Some(vorher));
        let u = b.nach_schritt(1, 9.0, &mw(3.0), Some(19.0), Some(&e(20.0, 700)));
        assert_eq!(u, Urteil { neu: false, wache_gut: true, erhaltung_gut: false });
        assert_eq!(b.bester_schritt, None);
        let u = b.nach_schritt(2, 9.0, &mw(3.0), Some(19.0), Some(&e(20.0, 790)));
        assert!(u.neu && u.erhaltung_gut);
        assert_eq!(b.bester_schritt, Some(2));
        // Ohne Erhaltung vorher (oder jetzt) haelt sie immer.
        let mut o = Bestwahl::neu(true, 0, 50, 0);
        o.vorher(9.0, &mw(4.0), None, None);
        assert!(o.nach_schritt(1, 9.0, &mw(3.0), None, Some(&e(9.0, 0))).erhaltung_gut);

        let gemessen = Messwerte { summe: 9.0, anzahl: 9, kern_summe: 2.0, kern_rang1: 3, kern_anzahl: 4, ..Default::default() };
        let a = Erhaltung::aus(&gemessen);
        assert_eq!((a.rang1, a.anzahl), (3, 4));
        assert!((a.perplexitaet - 0.5f64.exp()).abs() < 1e-12);
        assert_eq!(a.spalten(false), format!("erhaltung\t{:.4}!\terhaltungrang1\t3/4", 0.5f64.exp()));
    }

    #[test]
    fn kernspalten_mit_und_ohne_kern() {
        let m = Messwerte { kerntreffer: 3, kern_summe: 1.0, kern_anzahl: 4, kern_rang1: 2, ..Default::default() };
        assert_eq!(kernspalten(true, &m), "kern\t3\tkernverlust\t0.2500\tkernrang1\t2/4");
        assert_eq!(kernspalten(false, &m), "kern\t-");
    }
}
