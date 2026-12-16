//! **Was ueber die Karten gesagt wird, in Saetzen fuer Menschen.**
//!
//! ⚑ **Auftrag des Projektinhabers (2026-12-16):** Statt der rohen Zeilen der
//! Laufzeit („Stromweg: 48 Ebenen auf 2 Karten, 16029 von 24576 Experten
//! …“, „Grafikkarte: der Kopf (248320 x 2560) …“) steht der Fortgang in der
//! Statuszeile (der Datenstrom wird ermittelt, dann die Gewichte zugeteilt)
//! und das Ergebnis in einer gesetzten Zeile. Konsole und `myl` zeigen
//! dieselben Saetze.

pub use integer_llm_runtime::kartenmeldung::{ziel_setzen, Kartenmeldung, Kartenziel};

/// Eine Meldung, aufbereitet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kartentext {
    /// Was gerade geschieht, fuer die Statuszeile.
    Taetigkeit(String),
    /// Ein Ergebnis, fuer die Zeitleiste.
    Zeile(String),
    /// Ein Hinweis, dass etwas anders rechnet als geplant.
    Warnung(String),
    /// Nichts zu sagen.
    Nichts,
}

/// Bereitet eine Meldung der Laufzeit auf.
pub fn text(m: &Kartenmeldung) -> Kartentext {
    let sek = |ms: u64| format!("{},{} s", ms / 1000, (ms % 1000) / 100);
    match m {
        Kartenmeldung::Suche => Kartentext::Taetigkeit("ermittle den optimalen Datenstrom".into()),
        Kartenmeldung::Zuteilung { karten } => {
            Kartentext::Taetigkeit(format!("teile die Gewichte {} zu", if *karten == 1 { "der Karte".to_string() } else { format!("{karten} Karten") }))
        }
        Kartenmeldung::Datenstrom { ebenen, karten, experten_auf, experten_alle, millis, .. } => {
            let anteil = (experten_auf * 100).checked_div(*experten_alle).unwrap_or(100);
            let rest = if experten_auf < experten_alle { ", die übrigen rechnet die CPU" } else { "" };
            Kartentext::Zeile(format!(
                "Datenstrom steht: {ebenen} Ebenen auf {karten} {}, {anteil} % der Experten dort{rest} ({})",
                if *karten == 1 { "Karte" } else { "Karten" },
                sek(*millis)
            ))
        }
        Kartenmeldung::Verteilt { karten, promille, millis, .. } => Kartentext::Zeile(format!(
            "Verteilung steht: {} % der Arbeit je Token auf {karten} {} ({})",
            promille / 10,
            if *karten == 1 { "Karte" } else { "Karten" },
            sek(*millis)
        )),
        // ⚑ Der Kopf gehoert zur Zuteilung; eine eigene Zeile waere Laerm.
        Kartenmeldung::Kopf { .. } => Kartentext::Nichts,
        Kartenmeldung::Warnung(t) => Kartentext::Warnung(t.trim_start_matches("⚠️").trim().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn die_saetze() {
        let d = Kartenmeldung::Datenstrom { ebenen: 48, karten: 2, experten_auf: 16029, experten_alle: 24576, frei: vec![], millis: 10_437 };
        assert_eq!(
            text(&d),
            Kartentext::Zeile("Datenstrom steht: 48 Ebenen auf 2 Karten, 65 % der Experten dort, die übrigen rechnet die CPU (10,4 s)".into())
        );
        assert_eq!(text(&Kartenmeldung::Suche), Kartentext::Taetigkeit("ermittle den optimalen Datenstrom".into()));
        assert_eq!(text(&Kartenmeldung::Zuteilung { karten: 2 }), Kartentext::Taetigkeit("teile die Gewichte 2 Karten zu".into()));
        assert_eq!(text(&Kartenmeldung::Kopf { zeilen: 1, spalten: 1, karten: 2 }), Kartentext::Nichts);
    }
}
