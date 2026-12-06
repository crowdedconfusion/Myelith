//! **Die Vermittlung eines Gateways bei getrennter Kenntnis** (2026-12-05,
//! Konzept getrennte Kenntnis, Stufe G8).
//!
//! # ⚑ Was das Gateway weiss und tut
//!
//! Es kennt den Nutzer (Konto, Kanal) und sieht nur Geheimtext. Es
//!
//! - nimmt die **Anzahlung** an: Glieder der Hashkette des Nutzers, geprüft
//!   gegen dessen Kanal, und nicht über das hinaus, was gesperrt ist;
//! - eröffnet je Anfrage eine eigene **Freigabekette**, unterschreibt ihre
//!   Wurzel für den Pod und legt so viele Glieder offen, wie der Nutzer
//!   bezahlt hat;
//! - reicht ein Stück erst weiter, wenn das vorige bezahlt ist, und
//!   **fordert nach**, was das gelieferte Stück kostet;
//! - **rechnet ab**: je Kanal das höchste Glied des Nutzers.
//!
//! # ⚑ Was es nicht kann
//!
//! Mehr bestätigen, als bezahlt ist, kostet sein Einsatz (Gegenrechnung auf
//! der Kette); mehr abrechnen, als der Nutzer offengelegt hat, geht nicht.
//! Die Vermittlung achtet deshalb selbst darauf, dass jede Freigabe von einer
//! Zahlung gedeckt ist: Freigegeben wird genau, was bezahlt ist.

use std::collections::BTreeMap;

use myl_types::freigabe::{anzahlung, stueckpreis, Freigabe, Freigabezusage, Stueckmeldung, Weiterauftrag};
use myl_types::hash::Hash;
use myl_types::hashkette::{pruefen, Hashkette, LAENGE_HOECHSTENS};
use myl_types::ids::{Address, EpochId, PodId, SitzungId};

/// So viel darf eine Zahlung über das Verlangte hinausgehen: ein Stück.
pub const UEBERHANG: u64 = myl_types::freigabe::STUECK_TOKEN as u64;

/// Was das Gateway von einem Kanal weiss: aus der Kette und aus den Gliedern,
/// die der Nutzer schon offengelegt hat.
#[derive(Debug, Clone)]
struct Kanalstand {
    laenge: u64,
    /// Das höchste offengelegte Glied.
    bekannt: (u64, Hash),
    /// Bis wohin abgerechnet ist.
    abgerechnet: u64,
    /// Bis wohin der Nutzer zahlen kann: abgerechnet plus gesperrt.
    obergrenze: u64,
}

#[derive(Debug)]
struct Anfragestand {
    kanal: SitzungId,
    kette: Hashkette,
    prompt_token: u64,
    /// Credits, die der Nutzer für diese Anfrage bezahlt hat; zugleich, was
    /// freigegeben ist.
    bezahlt: u64,
    token_je_stueck: Vec<u32>,
    fertig: bool,
}

/// Warum die Vermittlung etwas abweist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vermittlungsfehler {
    KanalUnbekannt,
    GliedFalsch,
    ZuWenig { verlangt: u64, gezahlt: u64 },
    /// ⚑ Mehr als verlangt und ein Stück: abgewiesen, **bevor** gehasht
    /// wird. Ein Glied weit vorn kostete sonst bis zu 2^16 Hashes umsonst
    /// (Abwägung Gatewayort, Abschnitt 4).
    Ueberzahlt { verlangt: u64, gezahlt: u64 },
    UeberDieSperre,
    AnfrageUnbekannt,
    NummerDoppelt,
    StueckAusserReihe,
    Unterschrift,
}

/// ⚑ **Die Vermittlung**: Kanäle der Nutzer und laufende Anfragen.
pub struct Vermittlung {
    gateway: Address,
    bund: myl_types::pq::Schluesselbund,
    kanaele: BTreeMap<SitzungId, Kanalstand>,
    anfragen: BTreeMap<u64, Anfragestand>,
}

impl Vermittlung {
    /// Für das Gateway mit diesem Schlüsselbund.
    pub fn neu(bund: myl_types::pq::Schluesselbund) -> Option<Self> {
        let gateway = Address::aus_schluessel(&bund.kennschluessel().ok()?);
        Some(Self { gateway, bund, kanaele: BTreeMap::new(), anfragen: BTreeMap::new() })
    }

    /// Die Adresse des Gateways.
    pub fn gateway(&self) -> Address {
        self.gateway
    }

    /// ⚑ **Der Stand eines Kanals aus der Kette**: Wurzel, Länge, bis wohin
    /// abgerechnet (mit Glied), wie viel gesperrt. Ein bekanntes Glied des
    /// Nutzers über dem abgerechneten bleibt.
    pub fn kanal_aus_der_kette(&mut self, sitzung: SitzungId, k: &myl_types::kanal::Kanal) {
        if k.gateway != self.gateway {
            return;
        }
        let obergrenze = k.abgerechnet.saturating_add(k.gesperrt);
        let e = self.kanaele.entry(sitzung).or_insert(Kanalstand {
            laenge: k.laenge,
            bekannt: (k.abgerechnet, k.glied),
            abgerechnet: k.abgerechnet,
            obergrenze,
        });
        if e.bekannt.0 < k.abgerechnet {
            e.bekannt = (k.abgerechnet, k.glied);
        }
        e.abgerechnet = k.abgerechnet;
        e.obergrenze = obergrenze;
    }

    /// Nimmt ein Glied des Nutzers an und gibt zurück, wie viele Credits es
    /// über das zuletzt bekannte hinaus zahlt.
    fn zahlung(&mut self, kanal: &SitzungId, index: u64, glied: &Hash) -> Result<u64, Vermittlungsfehler> {
        let k = self.kanaele.get_mut(kanal).ok_or(Vermittlungsfehler::KanalUnbekannt)?;
        if index > k.obergrenze {
            return Err(Vermittlungsfehler::UeberDieSperre);
        }
        pruefen((k.bekannt.0, &k.bekannt.1), (index, glied), k.laenge, LAENGE_HOECHSTENS)
            .map_err(|_| Vermittlungsfehler::GliedFalsch)?;
        let neu = index - k.bekannt.0;
        k.bekannt = (index, *glied);
        Ok(neu)
    }

    /// ⚑ **Beginnt eine Anfrage**: Die Nummer kommt vom Nutzer (sie ist in
    /// seinem Umschlag versiegelt), die Anzahlung muss den Prompt decken.
    /// `start` ist der geheime Startwert der Freigabekette, frisch gezogen.
    /// Gibt Freigabe, Index und Glied für den Pod.
    #[allow(clippy::too_many_arguments)]
    pub fn beginnen(
        &mut self,
        nummer: u64,
        kanal: SitzungId,
        prompt_token: u64,
        pod: PodId,
        epoche: EpochId,
        start: [u8; 32],
        index: u64,
        glied: &Hash,
    ) -> Result<(Freigabe, u64, Hash), Vermittlungsfehler> {
        if self.anfragen.contains_key(&nummer) {
            return Err(Vermittlungsfehler::NummerDoppelt);
        }
        let verlangt = anzahlung(prompt_token);
        // Erst prüfen, ohne den Stand zu ändern.
        let k = self.kanaele.get(&kanal).ok_or(Vermittlungsfehler::KanalUnbekannt)?;
        let gezahlt = index.saturating_sub(k.bekannt.0);
        if gezahlt < verlangt {
            return Err(Vermittlungsfehler::ZuWenig { verlangt, gezahlt });
        }
        if gezahlt > verlangt.saturating_add(UEBERHANG) {
            return Err(Vermittlungsfehler::Ueberzahlt { verlangt, gezahlt });
        }
        let laenge = k.obergrenze.saturating_sub(k.bekannt.0).clamp(1, LAENGE_HOECHSTENS);
        let gezahlt = self.zahlung(&kanal, index, glied)?;
        let kette = Hashkette::neu(start, laenge.max(gezahlt)).ok_or(Vermittlungsfehler::UeberDieSperre)?;
        let zusage = Freigabezusage { gateway: self.gateway, pod, epoche, anfrage: nummer, wurzel: kette.wurzel(), laenge: kette.laenge() };
        let freigabe = Freigabe::unterschreiben(zusage, &self.bund).ok_or(Vermittlungsfehler::Unterschrift)?;
        let g = kette.glied(gezahlt).ok_or(Vermittlungsfehler::UeberDieSperre)?;
        self.anfragen.insert(
            nummer,
            Anfragestand { kanal, kette, prompt_token, bezahlt: gezahlt, token_je_stueck: Vec::new(), fertig: false },
        );
        Ok((freigabe, gezahlt, g))
    }

    /// ⚑ **Ein Stück kam vom Pod.** Gibt zurück, was der Nutzer dafür nach
    /// Erhalt zahlen muss, bevor das nächste weitergeht.
    pub fn stueck(&mut self, s: &Stueckmeldung) -> Result<u64, Vermittlungsfehler> {
        let a = self.anfragen.get_mut(&s.anfrage).ok_or(Vermittlungsfehler::AnfrageUnbekannt)?;
        if a.fertig || a.token_je_stueck.len() as u32 != s.nummer {
            return Err(Vermittlungsfehler::StueckAusserReihe);
        }
        a.token_je_stueck.push(s.token);
        a.fertig = s.letztes;
        Ok(stueckpreis(s.nummer, s.token))
    }

    /// ⚑ **Der Nutzer zahlt das letzte Stück**; gibt den Auftrag für das
    /// nächste an den Pod, oder `None`, wenn die Antwort fertig ist (dann ist
    /// nur bezahlt). Freigegeben wird genau, was bezahlt ist.
    pub fn bezahlen(&mut self, nummer: u64, index: u64, glied: &Hash) -> Result<Option<Weiterauftrag>, Vermittlungsfehler> {
        let a = self.anfragen.get(&nummer).ok_or(Vermittlungsfehler::AnfrageUnbekannt)?;
        let kanal = a.kanal;
        let verlangt = myl_types::freigabe::bis_vor_stueck(a.prompt_token, &a.token_je_stueck, a.token_je_stueck.len() as u32)
            .saturating_sub(a.bezahlt);
        let bekannt = self.kanaele.get(&kanal).map_or(0, |k| k.bekannt.0);
        let gezahlt = index.saturating_sub(bekannt);
        if gezahlt < verlangt {
            return Err(Vermittlungsfehler::ZuWenig { verlangt, gezahlt });
        }
        if gezahlt > verlangt.saturating_add(UEBERHANG) {
            return Err(Vermittlungsfehler::Ueberzahlt { verlangt, gezahlt });
        }
        let gezahlt = self.zahlung(&kanal, index, glied)?;
        let a = self.anfragen.get_mut(&nummer).ok_or(Vermittlungsfehler::AnfrageUnbekannt)?;
        a.bezahlt = a.bezahlt.saturating_add(gezahlt).min(a.kette.laenge());
        if a.fertig {
            return Ok(None);
        }
        let g = a.kette.glied(a.bezahlt).ok_or(Vermittlungsfehler::UeberDieSperre)?;
        Ok(Some(Weiterauftrag { gateway: self.gateway, anfrage: nummer, nummer: a.token_je_stueck.len() as u32, index: a.bezahlt, glied: g }))
    }

    /// Die Kanäle, die das Gateway kennt.
    pub fn kanaele(&self) -> Vec<SitzungId> {
        self.kanaele.keys().copied().collect()
    }

    /// Eine fertige oder aufgegebene Anfrage vergessen.
    pub fn beenden(&mut self, nummer: u64) {
        self.anfragen.remove(&nummer);
    }

    /// ⚑ **Was abzurechnen ist**: je Kanal das höchste Glied über dem
    /// abgerechneten (für `Anweisung::KanalAbrechnen`), in Schritten von
    /// höchstens [`myl_types::kanal::ABRECHNUNG_SCHRITTE_HOECHSTENS`] (die
    /// Kette prüft nicht weiter). Das Glied eines Zwischenstands kennt das
    /// Gateway nur, wenn der Nutzer es offengelegt hat; es rechnet deshalb das
    /// höchste bekannte ab, sobald es in einem Schritt erreichbar ist.
    pub fn abzurechnen(&self) -> Vec<(SitzungId, u64, Hash)> {
        self.kanaele
            .iter()
            .filter(|(_, k)| {
                k.bekannt.0 > k.abgerechnet && k.bekannt.0 - k.abgerechnet <= myl_types::kanal::ABRECHNUNG_SCHRITTE_HOECHSTENS
            })
            .map(|(s, k)| (*s, k.bekannt.0, k.bekannt.1))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kanal(gateway: Address, nutzer: &Hashkette, gesperrt: u64) -> myl_types::kanal::Kanal {
        myl_types::kanal::Kanal {
            gateway,
            gesperrt,
            verfall: EpochId(100),
            wurzel: nutzer.wurzel(),
            laenge: nutzer.laenge(),
            abgerechnet: 0,
            glied: nutzer.wurzel(),
            laeuft_bis: 50,
            aufloesbar_ab: None,
        }
    }

    fn stueck(anfrage: u64, nummer: u32, token: u32, letztes: bool) -> Stueckmeldung {
        Stueckmeldung { anfrage, nummer, token, letztes, umschlag: Vec::new() }
    }

    /// ⚑ **Eine ganze Anfrage**: Anzahlung, Stück für Stück bezahlt, jedes
    /// Glied der Freigabe trägt beim Pod, am Ende zahlt der Nutzer genau den
    /// Preis, und abgerechnet wird sein höchstes Glied.
    #[test]
    fn eine_ganze_anfrage_wird_genau_bezahlt() {
        let bund = myl_types::pq::Schluesselbund::probe(5);
        let schluessel = bund.doppelschluessel().expect("Schlüssel");
        let mut v = Vermittlung::neu(bund).expect("Vermittlung");
        let nutzer = Hashkette::neu([1; 32], 2_000).expect("Kette");
        let sitzung = SitzungId::new([7; 32]);
        v.kanal_aus_der_kette(sitzung, &kanal(v.gateway(), &nutzer, 500));
        let glied = |i: u64| nutzer.glied(i).expect("Glied");
        // Prompt 19 Token: Anzahlung 19.
        assert_eq!(
            v.beginnen(42, sitzung, 19, PodId::new([2; 32]), EpochId(3), [9; 32], 18, &glied(18)).err(),
            Some(Vermittlungsfehler::ZuWenig { verlangt: 19, gezahlt: 18 })
        );
        let (f, i, g) = v.beginnen(42, sitzung, 19, PodId::new([2; 32]), EpochId(3), [9; 32], 19, &glied(19)).expect("begonnen");
        assert!(f.pruefen(&schluessel) && f.glied_gilt(i, &g) && i == 19);
        // Stück 0 mit 16 Token kostet 15, Stück 1 mit 16 kostet 16, Stück 2 mit 5 (letztes) kostet 5.
        assert_eq!(v.stueck(&stueck(42, 0, 16, false)), Ok(15));
        assert_eq!(
            v.bezahlen(42, 19 + 15 + 17, &glied(51)).err(),
            Some(Vermittlungsfehler::Ueberzahlt { verlangt: 15, gezahlt: 32 }),
            "zu weit vorn, ohne zu hashen"
        );
        assert_eq!(v.bezahlen(42, 33, &glied(33)).err(), Some(Vermittlungsfehler::ZuWenig { verlangt: 15, gezahlt: 14 }));
        let w = v.bezahlen(42, 34, &glied(34)).expect("bezahlt").expect("weiter");
        assert_eq!((w.nummer, w.index), (1, 34));
        assert!(f.glied_gilt(w.index, &w.glied));
        assert_eq!(v.stueck(&stueck(42, 2, 16, false)), Err(Vermittlungsfehler::StueckAusserReihe));
        assert_eq!(v.stueck(&stueck(42, 1, 16, false)), Ok(16));
        let w = v.bezahlen(42, 50, &glied(50)).expect("bezahlt").expect("weiter");
        assert_eq!((w.nummer, w.index), (2, 50));
        assert_eq!(v.stueck(&stueck(42, 2, 5, true)), Ok(5));
        assert_eq!(v.bezahlen(42, 55, &glied(55)), Ok(None), "fertig: nur bezahlt");
        // Genau der Preis der ganzen Anfrage: 19 + 37 − 1 = 55.
        assert_eq!(myl_types::inferenzauftrag::preis(19, 37), 55);
        assert_eq!(v.abzurechnen(), vec![(sitzung, 55, glied(55))]);
    }

    /// ⛔️ **Fremde Glieder, rückwärts, über die Sperre, doppelte Nummer.**
    #[test]
    fn falsche_zahlungen_werden_abgewiesen() {
        let bund = myl_types::pq::Schluesselbund::probe(5);
        let mut v = Vermittlung::neu(bund).expect("Vermittlung");
        let nutzer = Hashkette::neu([1; 32], 2_000).expect("Kette");
        let fremd = Hashkette::neu([2; 32], 2_000).expect("Kette");
        let sitzung = SitzungId::new([7; 32]);
        v.kanal_aus_der_kette(sitzung, &kanal(v.gateway(), &nutzer, 30));
        let pod = PodId::new([2; 32]);
        assert_eq!(v.beginnen(1, sitzung, 10, pod, EpochId(3), [9; 32], 10, &fremd.glied(10).expect("Glied")).err(), Some(Vermittlungsfehler::GliedFalsch));
        assert_eq!(v.beginnen(1, sitzung, 10, pod, EpochId(3), [9; 32], 31, &nutzer.glied(31).expect("Glied")).err(), Some(Vermittlungsfehler::Ueberzahlt { verlangt: 10, gezahlt: 31 }));
        assert_eq!(v.beginnen(1, sitzung, 20, pod, EpochId(3), [9; 32], 31, &nutzer.glied(31).expect("Glied")).err(), Some(Vermittlungsfehler::UeberDieSperre));
        v.beginnen(1, sitzung, 10, pod, EpochId(3), [9; 32], 10, &nutzer.glied(10).expect("Glied")).expect("begonnen");
        assert_eq!(v.beginnen(1, sitzung, 1, pod, EpochId(3), [8; 32], 11, &nutzer.glied(11).expect("Glied")).err(), Some(Vermittlungsfehler::NummerDoppelt));
        v.stueck(&stueck(1, 0, 16, false)).expect("Stück");
        assert_eq!(v.bezahlen(1, 5, &nutzer.glied(5).expect("Glied")).err(), Some(Vermittlungsfehler::ZuWenig { verlangt: 15, gezahlt: 0 }), "rückwärts zahlt nichts");
        // Ein Kanal zu einem anderen Gateway ändert nichts.
        v.kanal_aus_der_kette(sitzung, &kanal(Address::new([0; 32]), &nutzer, 0));
        v.stueck(&stueck(1, 1, 3, true)).expect("Stück");
        assert!(v.bezahlen(1, 28, &nutzer.glied(28).expect("Glied")).is_ok(), "die Sperre blieb");
    }
}
