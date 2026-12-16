//! Der Client: was ein Mensch bedient (CLIENT Phase 0).
//!
//! # ⚑ Was hier zusammenkommt, und warum es hier zusammenkommt
//!
//! Drei Teile lagen fertig und unverbunden: das quantisierte Modell,
//! der Ganzzahlpfad, der es rechnet, und das Harness, das einen Plan
//! abarbeitet. **Es fehlte die Verbindung und die Hand daran.**
//!
//! ⚑ **Und die Verbindung gehoert hierher und nicht ins Harness.**
//! `myl-local-agent` traegt eine Vollmacht und hat deshalb bewusst fast
//! keine Abhaengigkeiten, nicht einmal einen HTTP-Klienten. Das
//! Laufwerk dort einzuhaengen kehrte diese Entscheidung um. Das Merkmal
//! `Modellweg` laesst die Umsetzung draussen; **diese Kiste ist das
//! Draussen**.

/// Wie viel Maschine der Rechenpfad nehmen darf.
///
/// # ⚑ Warum das hier durchgereicht wird
///
/// Dieselbe Ueberlegung, aus der `integer-llm-runtime` die Naht zur
/// Kernkiste anbietet: **Ein Aufrufer soll die Kiste darunter nicht
/// kennen muessen.** Die Oberflaeche ruft `myl-client`, und wenn sie
/// dafuer `integer-llm-runtime` in ihr eigenes Manifest schreiben
/// muesste, waere die Naht keine.
pub mod kapazitaet {
    /// Setzt die Obergrenze der Kerne fuer diesen Prozess; `0` gibt die
    /// Maschine wieder frei.
    pub fn kerne_setzen(n: usize) {
        integer_llm_runtime::kapazitaet::kerne_setzen(n)
    }

    /// Wie viele Kerne der Rechenpfad gerade hoechstens nimmt.
    pub fn kerne() -> usize {
        integer_llm_runtime::kapazitaet::kerne()
    }
}

/// Welche Rechenwege hier wirklich rechnen, und wie sich einer
/// abschaltet.
///
/// # ⚑ Weitergereicht, aus demselben Grund wie [`kapazitaet`]
///
/// Die Freigabemaske zeigt je gefundenem Rechenwerk einen Regler und
/// muss dafuer wissen, ob ueber dieses Geraet ueberhaupt gerechnet
/// wird. **Gefragt wird dort, wo der Code ausgewaehlt wird**, und nicht
/// hier noch einmal: Eine zweite Fassung derselben Bedingung lief in
/// den Kernkisten schon einmal auseinander und meldete einen
/// Rechenpfad, den es nicht gab.
pub mod rechenwege {
    /// Rechenwege mit eigenem Rechenpfad auf dieser Maschine.
    pub fn vorhanden() -> Vec<&'static str> {
        integer_llm_runtime::rechenwege::vorhanden()
    }

    /// Nimmt einen Rechenweg aus dem Pfad oder holt ihn zurueck.
    ///
    /// Gibt zurueck, ob dieser Rechenweg ueberhaupt einen Schalter hat.
    pub fn setzen(backend: &str, an: bool) -> bool {
        integer_llm_runtime::rechenwege::setzen(backend, an)
    }

    /// Schaltet eine einzelne Karte (CUDA, ROCm) ueber ihre PCI-Adresse.
    ///
    /// Gibt zurueck, ob eine bereite Karte diese Adresse traegt.
    pub fn karte_setzen(pci: &str, an: bool) -> bool {
        integer_llm_runtime::rechenwege::karte_setzen(pci, an)
    }
}

pub mod aktualisierung;
pub mod anhang;
/// Ein Modell holen und sein Artefakt bauen, fuer Konsole und Fenster.
pub mod bezug;
/// Ein eigenes Modell mit dem Bauskript bauen (`/build artifact` der Konsole).
pub mod eigenbau;
pub mod einstellungen;

// ⚑ **Der oertliche Agent liegt seit dem 2026-09-30 in
//   `AGENT_LAYER/local-agent`** (`myl_local_agent`). Konsole, Fenster und
//   `myl` beziehen ihn von dort und nicht ueber diese Kiste: Wer liest, woher
//   ein Aufruf kommt, soll sehen, dass er oertlich wirkt. Die Richtung ist
//   Absicht: Der Client haengt am Agenten, nie umgekehrt.
pub mod hardware;
pub mod kennzeichnung;
pub mod markdown;
/// Fremder Text ohne Steuerzeichen, fuer Konsole und `myl`.
pub mod terminal;
/// Der Agent über die Tür eines Knotens, mit der Vorlage des Klienten.
pub mod tuerweg;
pub mod mining;
pub mod module;
pub mod oertlich;
pub mod kartentext;
pub mod reservierung;
pub mod schutzfilter;
/// Wiederherstellungswoerter nach BIP-39 (seit 2026-10-26).
pub mod bip39;
/// Testwallets: Konten, deren Schluessel der Client haelt (seit 2026-10-26).
pub mod kalt;
pub mod keystore;
pub mod wallet;
/// Bezahlen aus dem Wallet: Credits, Sitzungen, Vollmachten (seit 2026-10-26).
pub mod bezahlen;
pub mod getrennt;
/// Vorhaben: ein Ziel ueber viele Runden (der Loop).
pub mod warnung;

/// ⚑ **Weitergereicht, damit die Oberflaeche nicht an `myl-local-agent`
/// haengen muss.** Sie braucht die Form nur, um `ruesten` zu rufen; eine
/// eigene Abhaengigkeit dafuer waere eine Kante im Graphen fuer eine
/// Aufzaehlung mit zwei Werten.
pub use myl_local_agent::werkzeug::Ansageform;

/// ⚑ **Ebenfalls weitergereicht, aus demselben Grund.** Wer ein Modell
/// direkt fragen will, braucht die Nachrichtenform und das Merkmal, das
/// `chat` traegt. Die Oberflaeche haengt dafuer nicht an
/// `myl-local-agent`: Jene Kiste traegt eine Vollmacht und haelt ihre
/// Angriffsflaeche klein, und je weniger Stellen sie einbinden, desto
/// weniger Stellen koennen sie falsch benutzen.
pub use myl_local_agent::{Modellweg, Nachricht, Tuerfehler};
/// Warum ein Lauf endete; die Konsole nennt bei vollem Kontext den Ausweg.
pub use myl_local_agent::schleife::Ende;

/// ⚑ **Ebenfalls weitergereicht.** Wer einem Lauf zusehen will, braucht
/// die Form der Meldung; eine eigene Abhaengigkeit auf die
/// Vollmachtskiste dafuer waere eine Kante im Graphen fuer eine
/// Aufzaehlung mit vier Werten.
pub use myl_local_agent::schleife::Meldung;

/// ⚑ **Weitergereicht, damit die Oberflaechen keine eigene Fassung
/// aufnehmen.** Wer eine Nachfrage baut, braucht den Typ der
/// Werkzeugargumente; zwei Kisten mit zwei Fassungen von `serde_json`
/// waeren zwei `Value`, die einander nicht kennen.
pub mod modelle;

pub use serde_json;

pub use einstellungen::Einstellungen;
pub use oertlich::Oertlichesmodell;
