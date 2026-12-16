//! **Was die Laufzeit ueber die Karten zu sagen hat, an einer Stelle.**
//!
//! # ⚑ Warum (Auftrag des Projektinhabers, 2026-12-16)
//!
//! Stromweg, Verteiler und Kopf schrieben ihre Ergebnisse mit `eprintln!`
//! mitten in den ersten Auftrag hinein. In der Konsole stand dann eine rohe
//! Zeile („Stromweg: 48 Ebenen auf 2 Karten, …“) zwischen Zeitleiste und
//! Antwort, im Rohmodus dazu verschoben. Jetzt geht jede Meldung an ein Ziel,
//! das der Client setzt ([`ziel_setzen`]); er zeigt den Fortgang in seiner
//! Statuszeile und das Ergebnis gesetzt in der Zeitleiste.
//!
//! ⚑ **Ohne Ziel wie bisher**: Mess- und Pruefwerkzeuge (`bench_probe`,
//! `karten_messung`) schreiben wortgleich dieselben Zeilen; die Zwischenstufen
//! ([`Kartenmeldung::Suche`], [`Kartenmeldung::Zuteilung`]) schweigen dort.

use std::sync::{Arc, RwLock};

/// Eine Meldung ueber die Karten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kartenmeldung {
    /// Der beste Weg auf die Karten wird gesucht (Plan der Ebenen und
    /// Experten, oder der Matrizen).
    Suche,
    /// Der Plan steht; die Gewichte gehen jetzt auf die Karten.
    Zuteilung {
        /// Wie viele Karten.
        karten: usize,
    },
    /// Der Stromweg steht: Ebenen und Experten auf den Karten.
    Datenstrom {
        ebenen: usize,
        karten: usize,
        experten_auf: usize,
        experten_alle: usize,
        /// Freier Speicher je Karte danach, in Bytes.
        frei: Vec<u64>,
        millis: u64,
    },
    /// Der Verteiler hat Matrizen dauerhaft auf die Karten gelegt.
    Verteilt {
        gelegt: usize,
        alle: usize,
        karten: usize,
        /// Belegt je Karte, in Bytes.
        belegt: Vec<u64>,
        /// Anteil der Arbeit je Token auf den Karten, in Promille.
        promille: u64,
        profil: bool,
        millis: u64,
    },
    /// Der Kopf liegt auf den Karten.
    Kopf { zeilen: usize, spalten: usize, karten: usize },
    /// Etwas geht nicht wie geplant und rechnet anders (der Text sagt was).
    Warnung(String),
}

impl std::fmt::Display for Kartenmeldung {
    /// ⚑ **Wortgleich mit den Zeilen vor dem 2026-12-16**, fuer Werkzeuge
    /// ohne Ziel.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let gib = |b: u64| crate::verteilung::dezimal(b, 1 << 30, 1);
        let sek = |ms: u64| crate::verteilung::dezimal(ms, 1000, 1);
        match self {
            Self::Suche => f.write_str("Karten: der Weg wird gesucht"),
            Self::Zuteilung { karten } => write!(f, "Karten: die Gewichte gehen auf {karten} Karten"),
            Self::Datenstrom { ebenen, karten, experten_auf, experten_alle, frei, millis } => write!(
                f,
                "Stromweg: {ebenen} Ebenen auf {karten} Karten, {experten_auf} von {experten_alle} Experten auf den Karten ({}), in {} s",
                frei.iter().map(|&b| format!("{} GiB frei", gib(b))).collect::<Vec<_>>().join(", "),
                sek(*millis)
            ),
            Self::Verteilt { gelegt, alle, karten, belegt, promille, profil, millis } => write!(
                f,
                "Verteiler: {gelegt} von {alle} Matrizen auf {karten} Karten ({}), {promille} Promille der Arbeit je Token auf den Karten{}, in {} s",
                belegt.iter().map(|&b| format!("{} GiB", gib(b))).collect::<Vec<_>>().join(", "),
                if *profil { " (nach Expertenprofil)" } else { "" },
                sek(*millis)
            ),
            Self::Kopf { zeilen, spalten, karten } => {
                write!(f, "Grafikkarte: der Kopf ({zeilen} x {spalten}) liegt auf {karten} Karten")
            }
            Self::Warnung(t) => f.write_str(t),
        }
    }
}

/// Wer die Meldungen bekommt.
pub type Kartenziel = Arc<dyn Fn(&Kartenmeldung) + Send + Sync>;

static ZIEL: RwLock<Option<Kartenziel>> = RwLock::new(None);

/// **Setzt das Ziel der Meldungen**, prozessweit; `None` heisst wieder wie
/// bisher auf den Fehlerkanal.
pub fn ziel_setzen(ziel: Option<Kartenziel>) {
    *ZIEL.write().unwrap_or_else(|e| e.into_inner()) = ziel;
}

/// Meldet; ohne Ziel die Ergebnisse und Warnungen auf den Fehlerkanal.
pub(crate) fn melden(m: Kartenmeldung) {
    let ziel = ZIEL.read().unwrap_or_else(|e| e.into_inner()).clone();
    match ziel {
        Some(z) => z(&m),
        None => {
            if !matches!(m, Kartenmeldung::Suche | Kartenmeldung::Zuteilung { .. }) {
                eprintln!("{m}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⚑ **Ohne Ziel wortgleich wie vorher**: Werkzeuge und Notizen lesen
    /// diese Zeilen.
    #[test]
    fn die_zeilen_sind_die_alten() {
        let d = Kartenmeldung::Datenstrom { ebenen: 48, karten: 2, experten_auf: 16029, experten_alle: 24576, frei: vec![966_367_641, 966_367_641], millis: 10_400 };
        assert_eq!(d.to_string(), "Stromweg: 48 Ebenen auf 2 Karten, 16029 von 24576 Experten auf den Karten (0.9 GiB frei, 0.9 GiB frei), in 10.4 s");
        let k = Kartenmeldung::Kopf { zeilen: 248_320, spalten: 2560, karten: 2 };
        assert_eq!(k.to_string(), "Grafikkarte: der Kopf (248320 x 2560) liegt auf 2 Karten");
    }
}
