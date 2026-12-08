//! **Der Knoten eines Pods bei getrennter Kenntnis** (2026-12-05, Konzept
//! getrennte Kenntnis, Stufe G5).
//!
//! # ⚑ Was der Knoten prüft, bevor der Shard etwas sieht
//!
//! Ein Gateway reicht einen anonymen Auftrag herein: den Umschlag des
//! Nutzers, die offenen Prompt-Token, seine unterschriebene Freigabe und das
//! Glied für die Anzahlung. Der Knoten prüft gegen die Kette:
//!
//! - das Gateway ist angemeldet, die Freigabe trägt beide Unterschriften,
//! - sie gilt für die laufende oder die vorige Epoche und diese Nummer,
//! - das Glied liegt auf ihrer Kette und deckt die Anzahlung.
//!
//! ⚑ **Deckung** (Konzept 8.5): Über alle offenen Anfragen eines Gateways
//! nimmt der Knoten höchstens so viele freigegebene Credits an, wie dessen
//! Einsatz deckt ([`myl_ledger::getrennt::deckung`]). Ein Gateway, das ohne
//! Zahlung freigibt, kostet diesen Pod damit höchstens so viel Arbeit, wie
//! die Gegenrechnung ihm nehmen kann.
//!
//! Für jedes weitere Stück muss das neue Glied alles davor decken
//! ([`myl_types::freigabe::bis_vor_stueck`]); die Token je Stück kennt der
//! Knoten aus den Stücken, die er geliefert hat.
//!
//! # ⚑ Belegen
//!
//! Ist eine Anfrage fertig oder liegt sie [`STILL_HOECHSTENS`] still, reicht
//! der Knoten die Freigabe mit dem höchsten Glied ein
//! (`Anweisung::FreigabeBelegen`): Damit steht auf der Kette, dass seine
//! Arbeit bestellt und bezahlt war, und die Gegenrechnung hat ihre Seite.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use myl_types::freigabe::{Anonymauftrag, Freigabe, Weiterauftrag};
use myl_types::hash::Hash;
use myl_types::ids::Address;

/// So lange darf eine Anfrage stillliegen, bevor belegt und vergessen wird.
pub const STILL_HOECHSTENS: Duration = Duration::from_secs(600);

/// So viele anonyme Anfragen hält ein Knoten zugleich.
pub const ANFRAGEN_HOECHSTENS: usize = 1_024;

/// Der Stand einer anonymen Anfrage.
#[derive(Debug, Clone)]
pub struct Anonymstand {
    pub freigabe: Freigabe,
    pub prompt_token: u64,
    pub index: u64,
    pub glied: Hash,
    /// Token je geliefertem Stück.
    pub token_je_stueck: Vec<u32>,
    pub fertig: bool,
    pub zuletzt: Instant,
}

/// Warum ein Auftrag abgewiesen wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Abweisung {
    GatewayUnbekannt,
    FreigabeFalsch,
    Epoche,
    Nummer,
    Glied,
    Unbezahlt,
    Unbekannt,
    Voll,
    /// Der Einsatz des Gateways deckt die offenen Freigaben nicht.
    Ungedeckt,
    /// ⛔️ Die Freigabe nennt nicht den Pod, der diese Sitzung rechnet
    /// (Fund 746). Angehängt.
    FremderPod,
}

/// Was bei einem Gateway offen freigegeben ist, ohne eine Anfrage.
fn offen(m: &BTreeMap<(Address, u64), Anonymstand>, gateway: &Address, ausser: u64) -> u64 {
    m.range((*gateway, 0)..=(*gateway, u64::MAX)).filter(|((_, n), _)| *n != ausser).fold(0u64, |s, (_, st)| s.saturating_add(st.index))
}

/// Die anonymen Anfragen eines Knotens, geteilt mit den Aufgaben, die auf
/// den Shard warten.
#[derive(Debug, Clone, Default)]
pub struct Anonymdienst {
    staende: Arc<Mutex<BTreeMap<(Address, u64), Anonymstand>>>,
}

impl Anonymdienst {
    /// ⚑ **Prüft einen neuen Auftrag** gegen den Zustand der Kette und merkt
    /// ihn sich. `gateway_schluessel`: die Schlüssel des Gateways aus der
    /// Kette, falls angemeldet; `deckung`: wie viele Credits sein Einsatz
    /// deckt; `kanonisch`: der Pod, der diese Sitzung in der Epoche der
    /// Freigabe rechnet, aus der Kette (Fund 746).
    pub fn annehmen(
        &self,
        a: &Anonymauftrag,
        gateway_schluessel: Option<&myl_types::pq::Doppelschluessel>,
        deckung: u64,
        epoche: u64,
        kanonisch: Option<myl_types::ids::PodId>,
    ) -> Result<(), Abweisung> {
        let z = &a.freigabe.zusage;
        let schluessel = gateway_schluessel.ok_or(Abweisung::GatewayUnbekannt)?;
        // ⛔️ **Erst, was nichts kostet** (Durchsicht vom 2026-12-07). 📌 Hier
        //    standen zuerst die beiden Unterschriften (eine Paarung, eine
        //    ML-DSA-Prüfung) und die Kette von Glied null bis `index` (bis
        //    65 536 Schritte SHA3), und erst danach Epoche, Nummer, Pod,
        //    Anzahlung und Deckung. Jede Anfrage mit falscher Epoche oder zu
        //    grossem Index kostete so die volle Prüfung, in der Schleife, die
        //    die Kette führt.
        if z.epoche.0 > epoche || z.epoche.0.saturating_add(1) < epoche {
            return Err(Abweisung::Epoche);
        }
        if z.anfrage != a.auftrag.sitzung {
            return Err(Abweisung::Nummer);
        }
        // ⛔️ Fund 746: Was hier gerechnet wird, muss dem Pod der Freigabe
        //    gutgeschrieben werden können; die Kette belegt nur diesen.
        if kanonisch != Some(z.pod) {
            return Err(Abweisung::FremderPod);
        }
        let anzahlung = myl_types::freigabe::anzahlung(a.prompt_token);
        if a.index < anzahlung {
            return Err(Abweisung::Unbezahlt);
        }
        // ⚑ Der erste Index ist die Anzahlung und ein Stück Überhang; mehr
        //   gibt kein ehrliches Gateway frei, und die Kette bis dorthin wird
        //   von Glied null an geprüft.
        if a.index > anzahlung.saturating_add(myl_types::kanal::ABRECHNUNG_SCHRITTE_HOECHSTENS) {
            return Err(Abweisung::Glied);
        }
        {
            let s = self.staende.lock().map_err(|_| Abweisung::Voll)?;
            if s.len() >= ANFRAGEN_HOECHSTENS || s.contains_key(&(z.gateway, z.anfrage)) {
                return Err(if s.len() >= ANFRAGEN_HOECHSTENS { Abweisung::Voll } else { Abweisung::Nummer });
            }
            if offen(&s, &z.gateway, z.anfrage).saturating_add(a.index) > deckung {
                return Err(Abweisung::Ungedeckt);
            }
        }
        if !a.freigabe.pruefen(schluessel) {
            return Err(Abweisung::FreigabeFalsch);
        }
        if !a.freigabe.glied_gilt(a.index, &a.glied) {
            return Err(Abweisung::Glied);
        }
        // Noch einmal unter der Sperre: Zwischen der Vorprüfung und hier kann
        // eine andere Aufgabe eingetragen haben.
        let mut s = self.staende.lock().map_err(|_| Abweisung::Voll)?;
        if s.len() >= ANFRAGEN_HOECHSTENS {
            return Err(Abweisung::Voll);
        }
        if s.contains_key(&(z.gateway, z.anfrage)) {
            return Err(Abweisung::Nummer);
        }
        if offen(&s, &z.gateway, z.anfrage).saturating_add(a.index) > deckung {
            return Err(Abweisung::Ungedeckt);
        }
        s.insert(
            (z.gateway, z.anfrage),
            Anonymstand {
                freigabe: a.freigabe.clone(),
                prompt_token: a.prompt_token,
                index: a.index,
                glied: a.glied,
                token_je_stueck: Vec::new(),
                fertig: false,
                zuletzt: Instant::now(),
            },
        );
        Ok(())
    }

    /// ⚑ **Prüft ein Weiter**: Glied auf der Kette, nicht zurück, und es
    /// deckt alles vor dem verlangten Stück, das geliefert sein muss.
    pub fn weiter(&self, w: &Weiterauftrag, deckung: u64) -> Result<(), Abweisung> {
        let mut s = self.staende.lock().map_err(|_| Abweisung::Unbekannt)?;
        if offen(&s, &w.gateway, w.anfrage).saturating_add(w.index) > deckung {
            return Err(Abweisung::Ungedeckt);
        }
        let st = s.get_mut(&(w.gateway, w.anfrage)).ok_or(Abweisung::Unbekannt)?;
        if st.fertig || (st.token_je_stueck.len() as u32) < w.nummer {
            return Err(Abweisung::Nummer);
        }
        // ⛔️ **Vom zuletzt bekannten Glied aus, nicht von null** (Durchsicht
        //    vom 2026-12-07). 📌 Jede Zahlung prüfte die Kette von Glied null
        //    bis `index`: bei einer langen Antwort quadratisch, und eine
        //    Zahlung mit falschem Glied am Ende der Kette kostete 65 536
        //    Schritte. Jetzt wie die Abrechnung im Ledger: vom bekannten
        //    Glied, höchstens `ABRECHNUNG_SCHRITTE_HOECHSTENS` weit; dieselbe
        //    Zahlung noch einmal gilt, wenn sie dasselbe Glied trägt.
        let glied_traegt = if w.index == st.index {
            w.glied == st.glied
        } else {
            w.index > st.index
                && myl_types::hashkette::pruefen(
                    (st.index, &st.glied),
                    (w.index, &w.glied),
                    st.freigabe.zusage.laenge,
                    myl_types::kanal::ABRECHNUNG_SCHRITTE_HOECHSTENS,
                )
                .is_ok()
        };
        if !glied_traegt {
            return Err(Abweisung::Glied);
        }
        if w.index < myl_types::freigabe::bis_vor_stueck(st.prompt_token, &st.token_je_stueck, w.nummer) {
            return Err(Abweisung::Unbezahlt);
        }
        st.index = w.index;
        st.glied = w.glied;
        st.zuletzt = Instant::now();
        Ok(())
    }

    /// Ein Stück ging hinaus: seine Token merken.
    pub fn geliefert(&self, gateway: &Address, anfrage: u64, s: &myl_types::freigabe::Stueckmeldung) {
        if let Ok(mut m) = self.staende.lock() {
            if let Some(st) = m.get_mut(&(*gateway, anfrage)) {
                if st.token_je_stueck.len() as u32 == s.nummer {
                    st.token_je_stueck.push(s.token);
                }
                st.fertig |= s.letztes;
                st.zuletzt = Instant::now();
            }
        }
    }

    /// Der Shard lehnte ab: nichts zu belegen.
    pub fn verwerfen(&self, gateway: &Address, anfrage: u64) {
        if let Ok(mut m) = self.staende.lock() {
            m.remove(&(*gateway, anfrage));
        }
    }

    /// ⚑ **Was zu belegen ist**: fertige und still liegende Anfragen mit
    /// ihrer Freigabe und dem höchsten Glied; sie fallen dabei weg.
    pub fn zu_belegen(&self) -> Vec<(Freigabe, u64, Hash)> {
        let Ok(mut m) = self.staende.lock() else {
            return Vec::new();
        };
        let faellig: Vec<(Address, u64)> =
            m.iter().filter(|(_, st)| st.fertig || st.zuletzt.elapsed() > STILL_HOECHSTENS).map(|(k, _)| *k).collect();
        faellig
            .into_iter()
            .filter_map(|k| m.remove(&k))
            .filter(|st| !st.token_je_stueck.is_empty())
            .map(|st| (st.freigabe, st.index, st.glied))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_types::freigabe::{Freigabezusage, Stueckmeldung};
    use myl_types::hashkette::Hashkette;
    use myl_types::ids::{EpochId, PodId};
    use myl_types::inferenzauftrag::Inferenzauftrag;
    use myl_types::sitzung::Anfragebindung;

    fn auftrag(bund: &myl_types::pq::Schluesselbund, kette: &Hashkette, nummer: u64, index: u64) -> Anonymauftrag {
        let gateway = Address::aus_schluessel(&bund.kennschluessel().expect("Schlüssel"));
        let zusage = Freigabezusage { gateway, pod: PodId::new([1; 32]), epoche: EpochId(5), anfrage: nummer, wurzel: kette.wurzel(), laenge: kette.laenge() };
        Anonymauftrag {
            auftrag: Inferenzauftrag {
                sitzung: nummer,
                bindung: Anfragebindung::gesalzen(nummer, &[0; 32], b"x", EpochId(5)),
                prompt_versiegelt: vec![1],
                max_token: 64,
                pipeline: Hash::sha256(b"p"),
                hoechstens: u64::MAX,
            },
            prompt_token: 10,
            freigabe: Freigabe::unterschreiben(zusage, bund).expect("unterschreiben"),
            index,
            glied: kette.glied(index).expect("Glied"),
        }
    }

    impl Anonymdienst {
        fn weiter_frei(&self, w: &Weiterauftrag) -> Result<(), Abweisung> {
            self.weiter(w, u64::MAX)
        }
    }

    fn stueck(nummer: u32, token: u32, letztes: bool) -> Stueckmeldung {
        Stueckmeldung { anfrage: 7, nummer, token, letztes, umschlag: Vec::new() }
    }

    /// ⚑ **Nur bezahlt, nur der Reihe nach, und am Ende belegt.**
    #[test]
    fn nur_bezahlt_der_reihe_nach_und_am_ende_belegt() {
        let bund = myl_types::pq::Schluesselbund::probe(3);
        let schluessel = bund.doppelschluessel().expect("Schlüssel");
        let kette = Hashkette::neu([9; 32], 1_000).expect("Kette");
        let d = Anonymdienst::default();
        // Anzahlung 10 (Prompt), 9 sind zu wenig.
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 9), Some(&schluessel), u64::MAX, 5, Some(PodId::new([1; 32]))), Err(Abweisung::Unbezahlt));
        // ⛔️ Fund 746: ein anderer Pod rechnet diese Sitzung, oder die Kette kennt keinen.
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 10), Some(&schluessel), u64::MAX, 5, Some(PodId::new([2; 32]))), Err(Abweisung::FremderPod));
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 10), Some(&schluessel), u64::MAX, 5, None), Err(Abweisung::FremderPod));
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 10), None, u64::MAX, 5, Some(PodId::new([1; 32]))), Err(Abweisung::GatewayUnbekannt));
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 10), Some(&schluessel), u64::MAX, 7, Some(PodId::new([1; 32]))), Err(Abweisung::Epoche));
        let fremd = myl_types::pq::Schluesselbund::probe(4).doppelschluessel().expect("Schlüssel");
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 10), Some(&fremd), u64::MAX, 5, Some(PodId::new([1; 32]))), Err(Abweisung::FreigabeFalsch));
        // ⛔️ Konzept 8.5: Eine zweite Anfrage desselben Gateways mit 10
        //    offenen Credits passt nicht mehr unter eine Deckung von 15.
        d.annehmen(&auftrag(&bund, &kette, 8, 10), Some(&schluessel), 15, 6, Some(PodId::new([1; 32]))).expect("angenommen");
        assert_eq!(d.annehmen(&auftrag(&bund, &kette, 7, 10), Some(&schluessel), 15, 6, Some(PodId::new([1; 32]))), Err(Abweisung::Ungedeckt));
        d.verwerfen(&Address::aus_schluessel(&bund.kennschluessel().expect("Schlüssel")), 8);
        d.annehmen(&auftrag(&bund, &kette, 7, 10), Some(&schluessel), 100, 6, Some(PodId::new([1; 32]))).expect("angenommen");
        let gateway = Address::aus_schluessel(&bund.kennschluessel().expect("Schlüssel"));
        d.geliefert(&gateway, 7, &stueck(0, 16, false));
        // Stück 1 kostet vorher 10 + 15.
        let weiter = |nummer: u32, index: u64| Weiterauftrag { gateway, anfrage: 7, nummer, index, glied: kette.glied(index).expect("Glied") };
        assert_eq!(d.weiter(&weiter(1, 25), 24), Err(Abweisung::Ungedeckt));
        assert_eq!(d.weiter_frei(&weiter(1, 24)), Err(Abweisung::Unbezahlt));
        assert_eq!(d.weiter_frei(&weiter(2, 40)), Err(Abweisung::Nummer), "Stück 1 noch nicht geliefert");
        d.weiter_frei(&weiter(1, 25)).expect("bezahlt");
        assert_eq!(d.weiter_frei(&weiter(1, 20)), Err(Abweisung::Glied), "zurück");
        d.geliefert(&gateway, 7, &stueck(1, 16, false));
        d.weiter_frei(&weiter(2, 41)).expect("bezahlt");
        d.geliefert(&gateway, 7, &stueck(2, 3, true));
        let belege = d.zu_belegen();
        assert_eq!(belege.len(), 1);
        assert_eq!(belege[0].1, 41);
        assert!(d.zu_belegen().is_empty(), "zweimal belegt");
    }
}
