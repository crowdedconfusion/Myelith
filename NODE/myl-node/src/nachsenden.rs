//! ⚑ **Lücken heilen** (2026-12-08): Ein Knoten sendet Transaktionen, die er
//! selbst für eine Wallet angenommen und verbreitet hat, noch einmal, solange
//! sie in seinem Mempool warten.
//!
//! 📌 **Anlass, gemessen in den Podläufen `lang-d5` bis `lang-d5e`:** Unter
//! Stau verwirft Gossip Nachrichten (Warteschlange je Gegenstelle, Frist von
//! einer Sekunde für weitergereichte). Fällt dabei die Transaktion mit Nummer
//! `n` eines Absenders bei einem Erzeuger aus, wartet jede spätere desselben
//! Absenders dort, bis sie nach 256 Höhen verfällt: Ein Block nimmt je
//! Absender nur eine lückenlose Folge. Nur der annehmende Knoten weiss
//! sicher, dass die Transaktion existiert; er ist es, der sie nachreicht.
//!
//! Das erneute Senden ist kein Duplikat für Gossip: Die Kennung einer
//! Nachricht folgt aus Absender und Folgenummer (`ValidationMode::Strict`).
//! Ein Empfänger, der sie schon hat, prüft die Unterschrift nicht noch
//! einmal (gemerkte Kennungen der Kette) und nimmt dieselbe Nummer mit
//! derselben Kennung ohne Wirkung auf.
//!
//! ⛔️ **Begrenzt in jeder Richtung:** höchstens [`NACHSENDEN_HOECHSTENS`]
//! Einträge (die ältesten fallen), höchstens [`NACHSENDEN_VERSUCHE`] erneute
//! Sendungen je Transaktion, frühestens nach [`NACHSENDEN_NACH`] und
//! höchstens [`NACHSENDEN_JE_RUNDE`] je Runde. Was nicht mehr wartet (in
//! einem Block, verdrängt, verfallen), fällt bei der nächsten Runde weg.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use myl_types::hash::Hash;
use myl_types::ids::Address;

/// So viele angenommene Transaktionen merkt sich ein Knoten höchstens.
pub const NACHSENDEN_HOECHSTENS: usize = 4_096;
/// So oft sendet er eine höchstens erneut.
pub const NACHSENDEN_VERSUCHE: u8 = 3;
/// So lange nach dem letzten Senden frühestens: rund zehn Slots zu 6 s, und
/// länger als ein Block im Normalfall braucht, um sie aufzunehmen.
pub const NACHSENDEN_NACH: Duration = Duration::from_secs(60);
/// So viele je Runde höchstens.
pub const NACHSENDEN_JE_RUNDE: usize = 64;

/// Ein angenommener Eintrag.
struct Gemerkt {
    kennung: Hash,
    absender: Address,
    nonce: u64,
    daten: Vec<u8>,
    zuletzt: Instant,
    versuche: u8,
}

/// Die Liste der angenommenen, mit ihren Sendezeiten.
#[derive(Default)]
pub struct Nachsenden {
    liste: VecDeque<Gemerkt>,
}

impl Nachsenden {
    /// Merkt sich eine eben verbreitete Transaktion samt ihren Bytes.
    pub fn merken(&mut self, kennung: Hash, absender: Address, nonce: u64, daten: Vec<u8>, jetzt: Instant) {
        if self.liste.len() >= NACHSENDEN_HOECHSTENS {
            self.liste.pop_front();
        }
        self.liste.push_back(Gemerkt { kennung, absender, nonce, daten, zuletzt: jetzt, versuche: 0 });
    }

    /// Wie viele gemerkt sind.
    pub fn len(&self) -> usize {
        self.liste.len()
    }

    /// Ob keine gemerkt ist.
    pub fn is_empty(&self) -> bool {
        self.liste.is_empty()
    }

    /// Eine Runde: Was nicht mehr wartet oder ausgeschöpft ist, fällt weg;
    /// von den übrigen gehen die fälligen zurück, höchstens
    /// [`NACHSENDEN_JE_RUNDE`], die ältesten zuerst.
    ///
    /// `wartet(absender, nonce, kennung)` sagt, ob sie noch im Mempool steht;
    /// `None` heisst „unbekannt“ (ohne Mempool), und dann zählen nur die
    /// Versuche.
    pub fn runde(&mut self, jetzt: Instant, wartet: impl Fn(&Address, u64, &Hash) -> Option<bool>) -> Vec<Vec<u8>> {
        let mut aus = Vec::new();
        self.liste.retain_mut(|g| {
            if wartet(&g.absender, g.nonce, &g.kennung) == Some(false) {
                return false;
            }
            let faellig = jetzt.saturating_duration_since(g.zuletzt) >= NACHSENDEN_NACH;
            if faellig && g.versuche >= NACHSENDEN_VERSUCHE {
                return false;
            }
            if faellig && aus.len() < NACHSENDEN_JE_RUNDE {
                aus.push(g.daten.clone());
                g.zuletzt = jetzt;
                g.versuche += 1;
            }
            true
        });
        aus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(i: u8) -> Hash {
        Hash::sha256(&[i])
    }

    /// ⚑ Erst nach der Frist, dann höchstens dreimal; was nicht mehr wartet,
    /// fällt sofort.
    #[test]
    fn nachsenden_wartet_die_frist_ab_und_hoert_auf() {
        let t0 = Instant::now();
        let a = Address::new([1; 32]);
        let mut n = Nachsenden::default();
        n.merken(h(1), a, 0, vec![1], t0);
        n.merken(h(2), a, 1, vec![2], t0);
        assert!(n.runde(t0 + Duration::from_secs(59), |_, _, _| Some(true)).is_empty(), "vor der Frist nichts");
        let mut gesendet = 0;
        for i in 1..=5u64 {
            gesendet += n.runde(t0 + NACHSENDEN_NACH * i as u32, |_, nonce, _| Some(nonce == 1)).len();
        }
        assert_eq!(gesendet, usize::from(NACHSENDEN_VERSUCHE), "nur die wartende, dreimal");
        assert!(n.is_empty(), "danach vergessen");
    }

    /// ⚑ Begrenzt: die ältesten fallen, und je Runde höchstens
    /// [`NACHSENDEN_JE_RUNDE`].
    #[test]
    fn nachsenden_bleibt_begrenzt() {
        let t0 = Instant::now();
        let mut n = Nachsenden::default();
        for i in 0..(NACHSENDEN_HOECHSTENS + 10) as u64 {
            n.merken(h((i % 251) as u8), Address::new([2; 32]), i, vec![], t0);
        }
        assert_eq!(n.len(), NACHSENDEN_HOECHSTENS);
        assert_eq!(n.runde(t0 + NACHSENDEN_NACH, |_, _, _| None).len(), NACHSENDEN_JE_RUNDE);
    }
}
