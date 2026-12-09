//! ⚑ **Eine Antwort in Stücken** (CONSENSUS 9.1, Festlegung des
//! Projektinhabers vom 2026-12-08): die Belegfolge und das Zertifikat eines
//! grossen Stimmsatzes.
//!
//! Seit dem 2026-12-04 trägt ein Satz je Mitglied auch den ML-DSA-87-
//! Schlüssel (2 592 Byte) und ein Zertifikat je Unterzeichner eine
//! ML-DSA-Unterschrift (4 627 Byte). Ein erster ganzer Satz passt damit nur
//! bis rund 1 500 Mitglieder in eine Antwort von 4 MiB, ein Zertifikat bis
//! rund 900 Unterzeichner. Darüber kam niemand mehr über Belege oder Anker
//! ins Netz.
//!
//! Wie beim Schiedsbeleg: Die Gegenstelle kodiert die ganze Antwort einmal,
//! hält sie [`HALTEN`] lang und gibt sie nach Byte-Stelle in Stücken
//! heraus, mit Gesamtlänge und Abdruck. Der Fragende setzt zusammen, prüft
//! den Abdruck und behandelt das Ganze wie eine gewöhnliche Antwort; die
//! Prüfung des Inhalts (Bindung, Unterschriften) ändert sich nicht.
//!
//! ⛔️ **Gedeckelt:** höchstens [`GESAMT_HOECHSTENS`] Byte, je Gegenstelle
//! eine Sammlung, nur die drei Fragen aus [`Teilfrage`] (keine Schachtelung),
//! und das Zusammengesetzte muss die Antwort auf genau diese Frage sein.

use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::hash::Hash;

/// ⛔️ So gross darf eine Antwort in Stücken höchstens sein: so viel, wie
/// eine Belegfolge entfaltet sein darf.
pub const GESAMT_HOECHSTENS: u32 = 64 << 20;

/// So viel trägt ein Stück: eine Antwort mit Platz für den Rahmen.
pub const STUECK_BYTES: usize = myl_types::protocol::MAX_ANFRAGE_BYTES - (64 << 10);

/// ⚑ So lange hält die Gegenstelle eine kodierte Antwort fest. Ändert sie
/// sich danach, beginnt der Fragende neu (der Abdruck passt nicht mehr).
pub const HALTEN: std::time::Duration = std::time::Duration::from_secs(120);

/// So lange wartet eine angefangene Sammlung auf ihr nächstes Stück.
pub const SAMMELN_HOECHSTENS: std::time::Duration = std::time::Duration::from_secs(120);

/// Was in Stücken kommen darf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, BorshSerialize, BorshDeserialize)]
pub enum Teilfrage {
    /// Die gefaltete Belegfolge ab Epoche `ab`.
    WechselbelegeKompakt { ab: u64 },
    /// Der leichte Anker.
    LeichterAnker,
    /// Der volle Anker.
    VollerAnker,
}

/// Der Abdruck einer ganzen Antwort.
pub fn abdruck(bytes: &[u8]) -> Hash {
    Hash::sha256(bytes)
}

/// Das Stück ab `von`, oder `None`, wenn `von` hinter dem Ende liegt.
pub fn stueck(bytes: &[u8], von: u32) -> Option<Vec<u8>> {
    let von = usize::try_from(von).ok()?;
    if von >= bytes.len() && !(von == 0 && bytes.is_empty()) {
        return None;
    }
    Some(bytes[von..bytes.len().min(von.saturating_add(STUECK_BYTES))].to_vec())
}

/// Was nach einem Stück folgt.
#[derive(Debug, PartialEq, Eq)]
pub enum Fortschritt {
    /// Das nächste Stück ab dieser Stelle.
    Weiter(u32),
    /// Alles da, Abdruck geprüft.
    Fertig(Vec<u8>),
    /// Passt nicht (Stelle, Länge, Abdruck oder Deckel); die Sammlung ist weg.
    Verworfen,
}

/// Eine angefangene Antwort von einer Gegenstelle `P`.
#[derive(Debug)]
pub struct Sammlung<P> {
    pub von: P,
    pub frage: Teilfrage,
    gesamt: u32,
    abdruck: Hash,
    daten: Vec<u8>,
    pub seit: std::time::Instant,
}

impl<P: PartialEq + Copy> Sammlung<P> {
    /// Beginnt mit dem ersten Stück (Stelle null); `None`, wenn es nicht
    /// das erste ist oder die Gesamtlänge über dem Deckel liegt.
    pub fn beginnen(von: P, frage: Teilfrage, gesamt: u32, abdruck: Hash, stelle: u32, jetzt: std::time::Instant) -> Option<Self> {
        (stelle == 0 && gesamt <= GESAMT_HOECHSTENS).then(|| Self { von, frage, gesamt, abdruck, daten: Vec::new(), seit: jetzt })
    }

    /// ⚑ **Ein Stück anfügen**: nur von derselben Gegenstelle, zur selben
    /// Frage, mit derselben Gesamtlänge und demselben Abdruck, genau an der
    /// Stelle, an der die Sammlung steht, nicht leer (ausser bei einer leeren
    /// Antwort) und nicht über die Gesamtlänge.
    pub fn anfuegen(&mut self, von: P, frage: Teilfrage, gesamt: u32, abdruck: Hash, stelle: u32, daten: &[u8]) -> Fortschritt {
        let passt = von == self.von
            && frage == self.frage
            && gesamt == self.gesamt
            && abdruck == self.abdruck
            && usize::try_from(stelle).ok() == Some(self.daten.len())
            && (!daten.is_empty() || gesamt == 0)
            && self.daten.len().saturating_add(daten.len()) <= self.gesamt as usize;
        if !passt {
            return Fortschritt::Verworfen;
        }
        self.daten.extend_from_slice(daten);
        if self.daten.len() < self.gesamt as usize {
            return Fortschritt::Weiter(self.daten.len() as u32);
        }
        if crate::teilweise::abdruck(&self.daten) != self.abdruck {
            return Fortschritt::Verworfen;
        }
        Fortschritt::Fertig(std::mem::take(&mut self.daten))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zerlegen_und_zusammensetzen(bytes: &[u8]) -> Fortschritt {
        let gesamt = bytes.len() as u32;
        let a = abdruck(bytes);
        let jetzt = std::time::Instant::now();
        let f = Teilfrage::WechselbelegeKompakt { ab: 3 };
        let mut s = Sammlung::beginnen(1u8, f, gesamt, a, 0, jetzt).expect("beginnen");
        let mut stelle = 0u32;
        loop {
            let st = stueck(bytes, stelle).expect("Stueck");
            match s.anfuegen(1, f, gesamt, a, stelle, &st) {
                Fortschritt::Weiter(n) => stelle = n,
                ende => return ende,
            }
        }
    }

    /// ⚑ **Zerlegt und wieder zusammengesetzt ist es dasselbe**, über mehrere
    /// Stücke, genau an der Grenze eines Stücks und leer.
    #[test]
    fn zerlegt_und_zusammengesetzt_ist_es_dasselbe() {
        for n in [0usize, 1, STUECK_BYTES, STUECK_BYTES + 1, 3 * STUECK_BYTES - 7] {
            let bytes: Vec<u8> = (0..n).map(|i| (i % 251) as u8).collect();
            assert_eq!(zerlegen_und_zusammensetzen(&bytes), Fortschritt::Fertig(bytes.clone()), "{n} Byte");
        }
    }

    /// ⛔️ **Was nicht passt, verwirft die Sammlung**: fremde Gegenstelle,
    /// andere Frage, andere Länge, anderer Abdruck, falsche Stelle, zu viel,
    /// falscher Inhalt; und über dem Deckel beginnt keine.
    #[test]
    fn was_nicht_passt_verwirft() {
        let bytes = vec![7u8; STUECK_BYTES + 10];
        let (g, a) = (bytes.len() as u32, abdruck(&bytes));
        let f = Teilfrage::LeichterAnker;
        let jetzt = std::time::Instant::now();
        let neu = || Sammlung::beginnen(1u8, f, g, a, 0, jetzt).expect("beginnen");
        let erstes = stueck(&bytes, 0).expect("Stueck");
        assert_eq!(neu().anfuegen(2, f, g, a, 0, &erstes), Fortschritt::Verworfen, "fremd");
        assert_eq!(neu().anfuegen(1, Teilfrage::VollerAnker, g, a, 0, &erstes), Fortschritt::Verworfen, "Frage");
        assert_eq!(neu().anfuegen(1, f, g + 1, a, 0, &erstes), Fortschritt::Verworfen, "Laenge");
        assert_eq!(neu().anfuegen(1, f, g, Hash::sha256(b"x"), 0, &erstes), Fortschritt::Verworfen, "Abdruck");
        assert_eq!(neu().anfuegen(1, f, g, a, 5, &erstes), Fortschritt::Verworfen, "Stelle");
        assert_eq!(neu().anfuegen(1, f, g, a, 0, &[]), Fortschritt::Verworfen, "leer");
        let mut s = neu();
        assert_eq!(s.anfuegen(1, f, g, a, 0, &erstes), Fortschritt::Weiter(STUECK_BYTES as u32));
        assert_eq!(s.anfuegen(1, f, g, a, STUECK_BYTES as u32, &[7u8; 11]), Fortschritt::Verworfen, "zu viel");
        let mut s = neu();
        s.anfuegen(1, f, g, a, 0, &erstes);
        assert_eq!(s.anfuegen(1, f, g, a, STUECK_BYTES as u32, &[8u8; 10]), Fortschritt::Verworfen, "Inhalt");
        assert!(Sammlung::beginnen(1u8, f, GESAMT_HOECHSTENS + 1, a, 0, jetzt).is_none(), "Deckel");
        assert!(Sammlung::beginnen(1u8, f, g, a, 1, jetzt).is_none(), "nicht das erste");
        assert!(stueck(&bytes, g).is_none(), "hinter dem Ende");
    }

    /// ⚑ **Die Belegfolge eines Satzes von 2 000 Mitgliedern** (über der
    /// Grenze einer Antwort) kommt in Stücken an und entfaltet sich wie vorher.
    #[test]
    fn ein_satz_von_zweitausend_kommt_in_stuecken_an() {
        let folge = crate::belegfolge::probe_folge_gross(2_000);
        let bytes = borsh::to_vec(&folge).expect("kodieren");
        assert!(bytes.len() > myl_types::protocol::MAX_ANFRAGE_BYTES, "groesser als eine Antwort: {}", bytes.len());
        let Fortschritt::Fertig(zurueck) = zerlegen_und_zusammensetzen(&bytes) else { panic!("fertig") };
        let wieder: crate::belegfolge::Belegfolge = borsh::from_slice(&zurueck).expect("lesen");
        assert_eq!(crate::belegfolge::entfalten(&wieder), crate::belegfolge::entfalten(&folge));
        assert!(crate::belegfolge::entfalten(&wieder).is_ok());
    }
}
