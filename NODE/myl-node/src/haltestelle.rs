//! ⚑ **Die Haltestelle einer langen Antwort** (2026-12-06, Fund 734 und 735).
//!
//! Eine Anfrage im Netz endet nach 30 Sekunden. Ein Stück einer anonymen
//! Antwort braucht im Pod oft länger. Bis zum 2026-12-06 antwortete der
//! Knoten des Pods erst mit dem fertigen Stück, über eine Marke, die das Netz
//! längst verworfen hatte; im Nachtlauf kam so keine von 140 Fragen an.
//!
//! Hier liegt, was zwischen Frage und Stück gilt:
//!
//! - Wer fragt, bekommt das Stück, sobald es da ist, sonst nach
//!   [`myl_types::freigabe::HALTEN_HOECHSTENS`] die Antwort `Laeuft` (das
//!   besorgt der Knoten; hier steht nur, wem sie gilt).
//! - Ein fertiges Stück bleibt liegen, bis derselbe Platz neu geöffnet wird
//!   (der nächste Auftrag) oder [`LIEGEN_HOECHSTENS`] vergeht. Ging die
//!   Antwort unterwegs verloren, holt der Fragende es noch einmal.
//! - Eine neue Frage auf einen wartenden Platz ersetzt die alte Marke: Deren
//!   Fragender hat im Netz längst aufgegeben.
//!
//! Der Schlüssel enthält die Gegenstelle, damit nur abholen kann, wer den
//! Auftrag gab.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// So lange liegt ein Platz ohne Bewegung, bevor er geht (wie die
/// Stillfrist der anonymen Anfragen).
pub const LIEGEN_HOECHSTENS: Duration = Duration::from_secs(600);

/// So viele Plätze hält eine Haltestelle; darüber geht der älteste.
pub const PLAETZE_HOECHSTENS: usize = 1_024;

#[derive(Debug)]
struct Platz<T> {
    fertig: Option<T>,
    wartend: Option<u64>,
    seit: Instant,
}

/// Was eine Frage nach dem Stück ergibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abholung<T> {
    /// Es liegt da.
    Sofort(T),
    /// Es wird noch gerechnet; die Marke wartet.
    Warten,
    /// Kein solcher Platz (nie geöffnet, vergessen oder fremd).
    Unbekannt,
}

/// ⚑ **Die Plätze eines Knotens**, je Gegenstelle und Anfrage.
#[derive(Debug)]
pub struct Haltestelle<K: Ord + Clone, T: Clone> {
    plaetze: BTreeMap<K, Platz<T>>,
}

impl<K: Ord + Clone, T: Clone> Default for Haltestelle<K, T> {
    fn default() -> Self {
        Self { plaetze: BTreeMap::new() }
    }
}

impl<K: Ord + Clone, T: Clone> Haltestelle<K, T> {
    /// Ein neuer Auftrag: Der Platz beginnt leer, die Marke wartet. Ein
    /// liegendes Stück desselben Platzes ist damit abgeholt.
    pub fn oeffnen(&mut self, k: K, marke: u64) {
        self.aufraeumen();
        self.plaetze.insert(k, Platz { fertig: None, wartend: Some(marke), seit: Instant::now() });
    }

    /// Das Ergebnis ist da: Es bleibt liegen, und wartet eine Marke, geht
    /// es an sie.
    pub fn fertig(&mut self, k: &K, t: T) -> Option<(u64, T)> {
        let p = self.plaetze.get_mut(k)?;
        p.fertig = Some(t.clone());
        p.seit = Instant::now();
        p.wartend.take().map(|m| (m, t))
    }

    /// ⚑ **Abholen**: liegt etwas, sofort; sonst wartet diese Marke (eine
    /// ältere ist damit aufgegeben).
    pub fn abholen(&mut self, k: &K, marke: u64) -> Abholung<T> {
        self.aufraeumen();
        let Some(p) = self.plaetze.get_mut(k) else {
            return Abholung::Unbekannt;
        };
        if let Some(t) = &p.fertig {
            return Abholung::Sofort(t.clone());
        }
        p.wartend = Some(marke);
        Abholung::Warten
    }

    /// Die Haltezeit dieser Marke ist um: `true`, wenn sie noch wartet (dann
    /// ist sie hiermit genommen, und der Knoten antwortet `Laeuft`).
    pub fn halten_vorbei(&mut self, k: &K, marke: u64) -> bool {
        match self.plaetze.get_mut(k) {
            Some(p) if p.wartend == Some(marke) => {
                p.wartend = None;
                true
            }
            _ => false,
        }
    }

    /// Wie viele Plätze bestehen.
    pub fn len(&self) -> usize {
        self.plaetze.len()
    }

    /// Ob keine Plätze bestehen.
    pub fn is_empty(&self) -> bool {
        self.plaetze.is_empty()
    }

    fn aufraeumen(&mut self) {
        self.plaetze.retain(|_, p| p.seit.elapsed() <= LIEGEN_HOECHSTENS);
        while self.plaetze.len() >= PLAETZE_HOECHSTENS {
            let Some(aeltester) = self.plaetze.iter().min_by_key(|(_, p)| p.seit).map(|(k, _)| k.clone()) else {
                break;
            };
            self.plaetze.remove(&aeltester);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type H = Haltestelle<(u8, u64), &'static str>;

    /// Kommt das Stück, während die erste Marke wartet, geht es an sie.
    #[test]
    fn das_stueck_geht_an_die_wartende_marke() {
        let mut h = H::default();
        h.oeffnen((1, 7), 100);
        assert_eq!(h.fertig(&(1, 7), "stueck"), Some((100, "stueck")));
    }

    /// ⚑ Fund 734: Nach der Haltezeit wird die Marke genommen (der Knoten
    /// antwortet `Laeuft`), und das spätere Stück liegt für das Abholen.
    #[test]
    fn nach_der_haltezeit_liegt_das_stueck_zum_abholen() {
        let mut h = H::default();
        h.oeffnen((1, 7), 100);
        assert!(h.halten_vorbei(&(1, 7), 100));
        assert!(!h.halten_vorbei(&(1, 7), 100), "eine Marke wird nur einmal genommen");
        assert_eq!(h.fertig(&(1, 7), "stueck"), None);
        assert_eq!(h.abholen(&(1, 7), 101), Abholung::Sofort("stueck"));
    }

    /// Ging die Antwort unterwegs verloren, gibt das erneute Abholen dasselbe
    /// Stück noch einmal, bis der nächste Auftrag den Platz neu öffnet.
    #[test]
    fn ein_verlorenes_stueck_wird_erneut_abgeholt() {
        let mut h = H::default();
        h.oeffnen((1, 7), 100);
        assert_eq!(h.fertig(&(1, 7), "eins"), Some((100, "eins")));
        assert_eq!(h.abholen(&(1, 7), 101), Abholung::Sofort("eins"));
        assert_eq!(h.abholen(&(1, 7), 102), Abholung::Sofort("eins"));
        h.oeffnen((1, 7), 103);
        assert_eq!(h.abholen(&(1, 7), 104), Abholung::Warten);
    }

    /// Eine neue Frage auf einen wartenden Platz ersetzt die alte Marke; die
    /// Haltezeit der alten nimmt nichts mehr.
    #[test]
    fn eine_neue_frage_ersetzt_die_alte_marke() {
        let mut h = H::default();
        h.oeffnen((1, 7), 100);
        assert!(h.halten_vorbei(&(1, 7), 100));
        assert_eq!(h.abholen(&(1, 7), 101), Abholung::Warten);
        assert_eq!(h.abholen(&(1, 7), 102), Abholung::Warten);
        assert!(!h.halten_vorbei(&(1, 7), 101));
        assert_eq!(h.fertig(&(1, 7), "stueck"), Some((102, "stueck")));
    }

    /// ⛔️ Nur wer den Auftrag gab, holt ab: Eine andere Gegenstelle mit
    /// derselben Anfragenummer findet nichts.
    #[test]
    fn eine_fremde_gegenstelle_holt_nichts() {
        let mut h = H::default();
        h.oeffnen((1, 7), 100);
        h.fertig(&(1, 7), "stueck");
        assert_eq!(h.abholen(&(2, 7), 101), Abholung::Unbekannt);
        assert_eq!(h.fertig(&(2, 7), "fremd"), None, "kein Platz entsteht durch ein Ergebnis");
    }

    /// Die Zahl der Plätze ist gedeckelt; der älteste geht.
    #[test]
    fn die_plaetze_sind_gedeckelt() {
        let mut h: Haltestelle<u64, u8> = Haltestelle::default();
        for i in 0..(PLAETZE_HOECHSTENS as u64 + 5) {
            h.oeffnen(i, i);
        }
        assert!(h.len() <= PLAETZE_HOECHSTENS);
        assert_eq!(h.abholen(&0, 9), Abholung::Unbekannt, "der älteste ist gegangen");
        assert_eq!(h.abholen(&(PLAETZE_HOECHSTENS as u64 + 4), 9), Abholung::Warten);
    }
}
