//! **Der Kanal eines Nutzers zu einem Gateway** (2026-12-05, Konzept
//! getrennte Kenntnis, Stufe G4).
//!
//! # ⚑ Gesperrt, nicht gezahlt
//!
//! Der Nutzer sperrt Credits unter seinem Sitzungskontrakt für ein Gateway
//! und nennt die Wurzel einer Hashkette ([`crate::hashkette`]). Bei der
//! Eröffnung bekommt niemand etwas. Verbraucht wird nur, was das Gateway
//! mit offengelegten Gliedern belegt; jedes Glied ist ein Credit, und die
//! Glieder legt nur der Nutzer offen, Stück für Stück nach Erhalt.
//!
//! # ⚑ Schliessen mit Frist
//!
//! Der Nutzer kann jederzeit schliessen; dann hat das Gateway
//! [`SCHLIESSFRIST_EPOCHEN`] Epochen, sein höchstes Glied einzureichen.
//! Danach geht der Rest an den Nutzer zurück. Das Gateway kann nie mehr
//! einreichen, als offengelegt wurde; der Nutzer nichts zurückholen, was er
//! offengelegt hat.

use borsh::{BorshDeserialize, BorshSerialize};

use crate::hash::Hash;
use crate::ids::{Address, EpochId};

/// ⚑ **Frist beim Schliessen** (Festlegung 2026-12-05, Konzept 8.5).
pub const SCHLIESSFRIST_EPOCHEN: u64 = 2;

/// ⚑ **Höchstens so viele Glieder je Abrechnung** prüft die Kette; wer mehr
/// hat, rechnet öfter ab. Bindet die Prüfkosten je Transaktion.
pub const ABRECHNUNG_SCHRITTE_HOECHSTENS: u64 = 4096;

/// Der Zustand eines Kanals.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Kanal {
    /// Das Gateway, das abrechnen darf.
    pub gateway: Address,
    /// Gesperrte Credits, die noch nicht verbraucht sind.
    pub gesperrt: u64,
    /// Wann die gesperrten Credits verfallen (der früheste Verfall dessen,
    /// was gesperrt wurde); zurückgegeben wird mit diesem Verfall.
    pub verfall: EpochId,
    /// Die Wurzel der Hashkette des Nutzers und ihre Länge.
    pub wurzel: Hash,
    pub laenge: u64,
    /// Bis zu welchem Glied abgerechnet ist, und dieses Glied.
    pub abgerechnet: u64,
    pub glied: Hash,
    /// Bis zu welcher Epoche der Kanal läuft.
    pub laeuft_bis: u64,
    /// Ab welcher Epoche er aufgelöst werden darf, sobald geschlossen.
    pub aufloesbar_ab: Option<u64>,
}

impl Kanal {
    /// Ob er in Epoche `jetzt` aufgelöst werden darf: geschlossen und die
    /// Frist um, oder die Laufzeit samt Frist um.
    pub fn aufloesbar(&self, jetzt: u64) -> bool {
        self.aufloesbar_ab.is_some_and(|ab| jetzt >= ab)
            || jetzt >= self.laeuft_bis.saturating_add(SCHLIESSFRIST_EPOCHEN)
    }
}

/// ⚑ **Was ein Konto als Gateway trägt** (Stufe G4): beide öffentlichen
/// Schlüssel ganz, damit die Kette seine Freigaben prüfen kann, und seit
/// wann. Die Haftung ist der gewöhnliche Einsatz des Kontos.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Gatewayangaben {
    pub schluessel: crate::pq::Doppelschluessel,
    pub seit: EpochId,
    /// ⚑ Wo Nutzer es im Netz erreichen (der öffentliche Schlüssel der
    /// Netzidentität, wie bei Minern). Abwägung Gatewayort.
    pub netzadresse: crate::latency_attest::PeerIdBytes,
}

/// Was ein Kanal beim Eröffnen nennt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Kanaleroeffnung {
    pub sitzung: crate::ids::SitzungId,
    pub gateway: Address,
    /// Der Beweis, dass das Gateway auf der Empfängerliste des Kontrakts
    /// steht.
    pub empfaenger_beweis: crate::merkle::MerkleProof,
    pub betrag: u64,
    pub wurzel: Hash,
    pub laenge: u64,
    /// Bis zu welcher Epoche; höchstens bis zum Ende des Kontrakts.
    pub laeuft_bis: u64,
}
