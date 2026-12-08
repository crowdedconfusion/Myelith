//! **Getrennte Kenntnis: Gateways, Kanäle, Freigaben, Gegenrechnung**
//! (2026-12-05, Konzept getrennte Kenntnis, Stufen G4 und G6).
//!
//! # ⚑ Was hier steht
//!
//! - **Gateways** melden sich mit beiden Schlüsseln an
//!   ([`gateway_anmelden`]); sie haften mit dem gewöhnlichen Einsatz ihres
//!   Kontos.
//! - **Kanäle** ([`myl_types::kanal::Kanal`]) hängen unter einem
//!   Sitzungskontrakt: Credits gesperrt, nicht gezahlt
//!   ([`kanal_eroeffnen`]); verbraucht wird nur, was das Gateway mit
//!   offengelegten Gliedern der Hashkette des Nutzers belegt
//!   ([`kanal_abrechnen`]); Schliessen mit Frist ([`kanal_schliessen`],
//!   [`kanal_aufloesen`]).
//! - **Freigaben** belegt ein Pod mit der unterschriebenen Zusage des
//!   Gateways und dem höchsten Glied, das er bekam ([`freigabe_belegen`]).
//! - Die **Gegenrechnung** am Epochenwechsel ([`epoche_abschliessen`]):
//!   bestätigt (Pods) gegen verbraucht (Nutzer), je Gateway und Epoche,
//!   eine Epoche nach ihrem Ende. Mehr bestätigt als bezahlt kostet das
//!   Gateway Einsatz; mehr bezahlt als bestätigt geht an die Kanäle zurück.
//! - Der **Anteil der Gateways** an der Prägung ([`topf_vormerken`]) wird
//!   nach der Streitfrist nach dem endgültig bestätigten Verbrauch verteilt;
//!   was ein überführter Pod bestätigt bekam, zählt nicht.
//!
//! # ⚑ Keine Brücke zwischen Nutzer und Pod
//!
//! Abrechnungen nennen Kanal und Gateway, Freigaben Gateway, Pod und eine
//! zufällige Anfragenummer. Kein Eintrag nennt Nutzer und Pod zusammen; die
//! Zuordnung bleibt über Summen je Gateway und Epoche.

use std::collections::BTreeMap;

use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::freigabe::Freigabe;
use myl_types::hash::Hash;
use myl_types::ids::{Address, EpochId, MinerId, PodId, SitzungId};
use myl_types::kanal::{Gatewayangaben, Kanal, Kanaleroeffnung, ABRECHNUNG_SCHRITTE_HOECHSTENS, SCHLIESSFRIST_EPOCHEN};
use myl_types::InferenceCredit;

use crate::state::LedgerState;
use crate::transitions::TransitionError;

/// **Der Stand der getrennten Kenntnis** im Kopf des Zustands. Klein: Er
/// hält nur die laufende und die vorige Epoche, dazu die Töpfe bis zur
/// Streitfrist.
#[derive(Debug, Clone, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Getrenntstand {
    /// Verbrauch je (Gateway, Epoche) und je Kanal.
    pub verbraucht: BTreeMap<(Address, u64), BTreeMap<SitzungId, u64>>,
    /// Bestätigt je (Gateway, Epoche) und je Pod.
    pub bestaetigt: BTreeMap<(Address, u64), BTreeMap<PodId, u64>>,
    /// Höchstes belegtes Glied je (Gateway, Anfrage): Epoche, Stelle und
    /// ⚑ das Glied selbst (seit 2026-12-07), damit die nächste Belegung von
    /// hier aus prüft und nicht von der Wurzel.
    pub belegt: BTreeMap<(Address, u64), (u64, u64, Hash)>,
    /// Endgültig bestätigt je Epoche, Gateway und Pod, bis zur Verteilung.
    pub grundlage: BTreeMap<u64, BTreeMap<Address, BTreeMap<PodId, u64>>>,
    /// Der Anteil der Gateways an der Prägung je Epoche, zurückgehalten.
    pub topf: BTreeMap<u64, u64>,
    /// ⚑ **Die Pods der laufenden und der vorigen Epoche** für die Paarwahl
    /// (Fund 746): Nur für den kanonischen Pod einer Sitzung nimmt die Kette
    /// eine Zahlung an. Angehängt.
    pub paare: BTreeMap<u64, Vec<myl_types::relais::Paarglied>>,
    /// ⚑ **Was Türen je Epoche und Pod bezahlt bekamen** (Fund 745):
    /// verbrannte Credits, je Sitzung dem kanonischen Pod zugeordnet.
    /// Angehängt.
    pub tuer: BTreeMap<u64, BTreeMap<PodId, u64>>,
    /// ⚑ **Gutschriften, die auf ihre Zahlung warten** (Fund 745, Stufe 3):
    /// was die Pods einer Epoche verdient hätten, bis zum Abschluss der
    /// nächsten, wenn feststeht, was für sie bezahlt wurde. Angehängt.
    pub gebunden: Vec<Gebunden>,
    /// ⚑ **Was in den Kanälen je Gateway gesperrt ist** (Entscheidung vom
    /// 2026-12-07, Podlauf `lang-s4g`): geführt bei jeder Änderung eines
    /// Kanals, damit die Prüfung der Deckung nicht über alle Sitzungen geht.
    /// Kein Eintrag mit null. Angehängt.
    pub offen: BTreeMap<Address, u64>,
}

/// ⚑ **Eine zurückgehaltene Gutschrift** eines Pods (Fund 745).
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Gebunden {
    /// Die Epoche der Arbeit.
    pub epoche: u64,
    /// Der Pod, der sie bewies.
    pub pod: PodId,
    /// Erst nach der Streitfrist auszuzahlen (ein Pod allein, Anlaufregel).
    pub nach_streitfrist: bool,
    /// Was seine Miner verdient hätten, in vTFE-Einheiten.
    pub je_miner: Vec<(MinerId, u64)>,
}

/// ⚑ **Hält die Gutschrift eines Pods zurück**, bis ihre Zahlung feststeht
/// (Fund 745): abgerechnet beim Abschluss der nächsten Epoche
/// ([`bindung_abrechnen`]).
pub fn binden(state: &mut LedgerState, epoche: u64, pod: PodId, nach_streitfrist: bool, je_miner: BTreeMap<MinerId, u64>) {
    let je_miner: Vec<(MinerId, u64)> = je_miner.into_iter().filter(|(_, v)| *v > 0).collect();
    if !je_miner.is_empty() {
        state.getrennt.gebunden.push(Gebunden { epoche, pod, nach_streitfrist, je_miner });
    }
}

/// Was [`bindung_abrechnen`] freigibt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bindungsabschluss {
    /// Jetzt gutzuschreiben.
    pub sofort: BTreeMap<MinerId, u64>,
    /// Nach der Streitfrist gutzuschreiben (Anlaufregel).
    pub nach_streitfrist: BTreeMap<MinerId, u64>,
    /// Je Gruppe (ihr kanonischer Pod): beansprucht und bezahlt, in
    /// vTFE-Einheiten.
    pub gruppen: BTreeMap<PodId, (u128, u128)>,
}

/// Die Zwillingsgruppe eines Pods in `epoche`: sein kanonischer Pod, der
/// kleinere Index des Paars; ohne Zwilling er selbst.
fn gruppe(state: &LedgerState, epoche: u64, pod: &PodId) -> PodId {
    let Some(paare) = state.getrennt.paare.get(&epoche) else {
        return *pod;
    };
    let Some(ich) = paare.iter().find(|p| p.kennung == *pod) else {
        return *pod;
    };
    match ich.zwilling.and_then(|z| paare.iter().find(|p| p.pod_index == z)) {
        Some(z) if z.pod_index < ich.pod_index => z.kennung,
        _ => *pod,
    }
}

/// ⚑ **Die Bindung der Gutschrift an die Zahlung** (Fund 745, Stufe 3),
/// beim Abschluss der Epoche nach `epoche`, **nach** deren Gegenrechnung:
///
/// - Bezahlt ist je Pod die endgültig bestätigte Grundlage aller Gateways
///   plus was Türen für ihn zahlten, je Credit `vtfe_je_credit` Einheiten
///   (ein Credit ist ein Vorwärtspass).
/// - Beansprucht ist je Gruppe, was ihre Pods verdient hätten: die
///   zurückgehaltenen Gutschriften und die Vorbehalte der Epoche.
/// - Übersteigt das Beanspruchte das Bezahlte, wird jede Gutschrift der
///   Gruppe im Verhältnis gekürzt, auch die Vorbehalte, bevor eine frei
///   wird. Unbezahlte Arbeit trägt so nichts, bezahlte voll.
///
/// Gekürzt wird nach unten; was wegfällt, wird nicht geprägt.
pub fn bindung_abrechnen(state: &mut LedgerState, epoche: u64, vtfe_je_credit: u64) -> Bindungsabschluss {
    let mut aus = Bindungsabschluss::default();
    let (diese, rest): (Vec<Gebunden>, Vec<Gebunden>) = std::mem::take(&mut state.getrennt.gebunden).into_iter().partition(|g| g.epoche == epoche);
    // Was älter ist, hat seine Abrechnung verpasst und fällt weg; das kann
    // nur nach einem übersprungenen Abschluss geschehen.
    state.getrennt.gebunden = rest.into_iter().filter(|g| g.epoche > epoche).collect();
    aus.gruppen = gruppen_bilanz(state, epoche, vtfe_je_credit, &diese);
    let kuerzen = |gruppe: &PodId, v: u64| -> u64 {
        match aus.gruppen.get(gruppe) {
            Some(&(b, z)) if b > z => (u128::from(v) * z / b) as u64,
            _ => v,
        }
    };
    let gruppen_der_vorbehalte: Vec<PodId> =
        state.vorbehalte.iter().map(|v| if v.epoche == epoche { gruppe(state, epoche, &v.pod) } else { v.pod }).collect();
    for (v, g) in state.vorbehalte.iter_mut().zip(gruppen_der_vorbehalte) {
        if v.epoche == epoche {
            for (_, x) in v.je_miner.iter_mut() {
                *x = kuerzen(&g, *x);
            }
        }
    }
    for g in diese {
        let gr = gruppe(state, epoche, &g.pod);
        let ziel = if g.nach_streitfrist { &mut aus.nach_streitfrist } else { &mut aus.sofort };
        for (m, v) in g.je_miner {
            let v = kuerzen(&gr, v);
            if v > 0 {
                let e = ziel.entry(m).or_insert(0);
                *e = e.saturating_add(v);
            }
        }
    }
    aus
}

/// Je Zwillingsgruppe der Epoche: beansprucht (gebunden und Vorbehalte) und
/// bezahlt (Freigaben und Tür, in vTFE); nur Gruppen mit Anspruch.
fn gruppen_bilanz(state: &LedgerState, epoche: u64, vtfe_je_credit: u64, gebunden: &[Gebunden]) -> BTreeMap<PodId, (u128, u128)> {
    gruppen_bilanz_mit(state, epoche, vtfe_je_credit, gebunden, None)
}

/// Wie [`gruppen_bilanz`], mit einer anderen Grundlage der Gateways (zum
/// Ablesen vor der Gegenrechnung).
fn gruppen_bilanz_mit(
    state: &LedgerState,
    epoche: u64,
    vtfe_je_credit: u64,
    gebunden: &[Gebunden],
    grundlage: Option<&BTreeMap<Address, BTreeMap<PodId, u64>>>,
) -> BTreeMap<PodId, (u128, u128)> {
    let summe = |je: &[(MinerId, u64)]| je.iter().fold(0u128, |s, (_, v)| s + u128::from(*v));
    // Beansprucht je Gruppe.
    let mut beansprucht: BTreeMap<PodId, u128> = BTreeMap::new();
    for g in gebunden {
        *beansprucht.entry(gruppe(state, epoche, &g.pod)).or_default() += summe(&g.je_miner);
    }
    for v in state.vorbehalte.iter().filter(|v| v.epoche == epoche) {
        *beansprucht.entry(gruppe(state, epoche, &v.pod)).or_default() += summe(&v.je_miner);
    }
    // Bezahlt je Gruppe.
    let mut bezahlt: BTreeMap<PodId, u128> = BTreeMap::new();
    let mut zahlung = |pod: &PodId, credits: u64| {
        *bezahlt.entry(gruppe(state, epoche, pod)).or_default() += u128::from(credits) * u128::from(vtfe_je_credit);
    };
    if let Some(je_gateway) = grundlage.or_else(|| state.getrennt.grundlage.get(&epoche)) {
        for je_pod in je_gateway.values() {
            for (pod, c) in je_pod {
                zahlung(pod, *c);
            }
        }
    }
    if let Some(je_pod) = state.getrennt.tuer.get(&epoche) {
        for (pod, c) in je_pod {
            zahlung(pod, *c);
        }
    }
    beansprucht.into_iter().map(|(g, b)| (g, (b, bezahlt.get(&g).copied().unwrap_or(0)))).collect()
}

/// ⚑ **Der Stand der Bindung, zum Ablesen** (2026-12-07): je Epoche mit
/// gebundener Arbeit, was beansprucht ist und was davon nach dem
/// jetzigen Stand der Zahlungen gedeckt wäre. Ändert nichts; Zahlungen
/// können bis zum Abschluss der Folgeepoche dazukommen.
pub fn bindungsstand(state: &LedgerState, vtfe_je_credit: u64) -> Vec<(u64, u128, u128)> {
    let epochen: std::collections::BTreeSet<u64> = state.getrennt.gebunden.iter().map(|g| g.epoche).collect();
    epochen
        .into_iter()
        .map(|e| {
            let diese: Vec<Gebunden> = state.getrennt.gebunden.iter().filter(|g| g.epoche == e).cloned().collect();
            // 📌 **Podlauf `kurz-s4`:** Die Grundlage der Gateways für `e`
            //    entsteht erst in der Gegenrechnung, im selben Wechsel wie
            //    die Abrechnung der Bindung. Abgelesen davor sah der Stand
            //    nur die Tür (20 % statt der vollen Deckung). Hier wird die
            //    Gegenrechnung vorweggenommen, auf einer Kopie der Grundlage.
            let mut vorab = state.getrennt.grundlage.get(&e).cloned().unwrap_or_default();
            for ((g, y), je_pod) in &state.getrennt.bestaetigt {
                if *y == e && !vorab.contains_key(g) {
                    let v = state.getrennt.verbraucht.get(&(*g, e)).map_or(0u64, |k| k.values().fold(0u64, |s, x| s.saturating_add(*x)));
                    vorab.insert(*g, grundlage_aus(je_pod, v));
                }
            }
            let bilanz = gruppen_bilanz_mit(state, e, vtfe_je_credit, &diese, Some(&vorab));
            let beansprucht = bilanz.values().map(|(b, _)| *b).sum();
            let gedeckt = bilanz.values().map(|(b, z)| (*b).min(*z)).sum();
            (e, beansprucht, gedeckt)
        })
        .collect()
}

/// ⚑ **Legt die Pods einer Epoche für die Paarwahl ab** (Fund 746); was
/// älter ist als die Epoche davor, fällt weg.
pub fn paare_ablegen(state: &mut LedgerState, epoche: u64, paare: Vec<myl_types::relais::Paarglied>) {
    state.getrennt.paare.insert(epoche, paare);
    state.getrennt.paare.retain(|e, _| e.saturating_add(1) >= epoche);
}

/// ⚑ **Der kanonische Pod einer Sitzung** in `epoche`
/// ([`myl_types::relais::kanonischer_pod`]); `None`, wenn die Kette die Pods
/// dieser Epoche nicht (mehr) führt.
pub fn kanonischer_pod(state: &LedgerState, epoche: u64, sitzung: u64) -> Option<PodId> {
    state.getrennt.paare.get(&epoche).and_then(|p| myl_types::relais::kanonischer_pod(p, sitzung))
}

/// Der Absender als Miner, falls angemeldet.
fn ist_miner(state: &LedgerState, wer: &Address) -> bool {
    state.miner.contains_key(&MinerId::new(*wer.as_bytes()))
}

/// ⚑ **Ein Konto meldet sich als Gateway an**, mit beiden öffentlichen
/// Schlüsseln. Sie müssen genau das Konto ergeben, sonst könnte jemand für
/// ein fremdes Konto Schlüssel hinterlegen und dessen Freigaben fälschen.
pub fn gateway_anmelden(
    state: &mut LedgerState,
    absender: &Address,
    schluessel: &myl_types::pq::Doppelschluessel,
    netzadresse: myl_types::latency_attest::PeerIdBytes,
) -> Result<(), TransitionError> {
    if Address::aus_schluessel(&schluessel.kennschluessel()) != *absender {
        return Err(TransitionError::GatewayUnbekannt);
    }
    let seit = state.epoch;
    state.account_mut(absender).gateway = Some(Gatewayangaben { schluessel: schluessel.clone(), seit, netzadresse });
    Ok(())
}

/// ⚑ **Wie viele Credits der Einsatz eines Gateways deckt** (Konzept 8.5:
/// der Einsatz so gross wie sein grösster Verbrauch je Epoche): Einsatz
/// durch Credit-Preis. Mehr Kanalvolumen nimmt die Kette bei ihm nicht an
/// ([`kanal_eroeffnen`]), und mehr offene Freigaben nimmt ein Pod nicht an.
/// So deckt der Einsatz, was die Gegenrechnung höchstens nehmen muss,
/// solange ein Gateway nicht mehr bestätigt, als bei ihm bezahlt werden kann.
pub fn deckung(state: &LedgerState, wer: &Address) -> u64 {
    state.account(wer).staked / state.credit_price.max(1)
}

/// Was in den Kanälen eines Gateways gesperrt ist
/// ([`Getrenntstand::offen`]).
pub fn offen_bei(state: &LedgerState, wer: &Address) -> u64 {
    state.getrennt.offen.get(wer).copied().unwrap_or(0)
}

/// Führt [`Getrenntstand::offen`] nach: `mehr` dazu, `weniger` weg.
fn offen_aendern(state: &mut LedgerState, wer: &Address, mehr: u64, weniger: u64) {
    let alt = state.getrennt.offen.get(wer).copied().unwrap_or(0);
    let neu = alt.saturating_add(mehr).saturating_sub(weniger);
    if neu == 0 {
        state.getrennt.offen.remove(wer);
    } else {
        state.getrennt.offen.insert(*wer, neu);
    }
}

/// Die Angaben eines angemeldeten Gateways.
pub fn gateway(state: &LedgerState, wer: &Address) -> Option<Gatewayangaben> {
    state.accounts.get(wer).and_then(|k| k.gateway.clone())
}

/// Sperrt `n` Credits des Kontos, früheste zuerst, ohne sie als Nachfrage
/// zu zählen (das geschieht erst beim Verbrauch). Gibt den frühesten
/// Verfall des Gesperrten zurück.
fn credits_sperren(state: &mut LedgerState, owner: &Address, n: u64) -> Result<EpochId, TransitionError> {
    let epoch = state.epoch;
    let verfuegbar = state.account(owner).credits.iter().filter(|c| c.expiry >= epoch).fold(0u64, |s, c| s.saturating_add(c.vtfe));
    if verfuegbar < n {
        return Err(TransitionError::InsufficientCredits { available: verfuegbar, required: n });
    }
    let konto = state.account_mut(owner);
    let alt = std::mem::take(&mut konto.credits);
    let mut rest = n;
    let mut verfall: Option<EpochId> = None;
    for c in alt {
        if c.expiry < epoch {
            continue;
        }
        if rest == 0 {
            konto.credits.push(c);
            continue;
        }
        verfall = Some(verfall.map_or(c.expiry, |v| v.min(c.expiry)));
        if c.vtfe <= rest {
            rest -= c.vtfe;
        } else {
            konto.credits.push(InferenceCredit { owner: c.owner, vtfe: c.vtfe - rest, expiry: c.expiry });
            rest = 0;
        }
    }
    Ok(verfall.unwrap_or(epoch))
}

/// Gibt Credits mit dem Verfall `verfall` an `owner` zurück; Verfallenes
/// ist verloren, wie es auch ohne Kanal verfallen wäre.
fn credits_zurueck(state: &mut LedgerState, owner: &Address, n: u64, verfall: EpochId) {
    if n == 0 || verfall < state.epoch {
        return;
    }
    let konto = state.account_mut(owner);
    match konto.credits.iter_mut().find(|c| c.expiry == verfall) {
        Some(c) => c.vtfe = c.vtfe.saturating_add(n),
        None => konto.credits.push(InferenceCredit { owner: *owner, vtfe: n, expiry: verfall }),
    }
    konto.credits.sort_by_key(|c| c.expiry);
}

/// Der Rest eines Kanals an den Inhaber, wenn seine Sitzung aufgeräumt wird.
pub fn rest_zurueck(state: &mut LedgerState, inhaber: &Address, k: &Kanal) {
    offen_aendern(state, &k.gateway, 0, k.gesperrt);
    credits_zurueck(state, inhaber, k.gesperrt, k.verfall);
}

/// ⚑ **Das Fach, in dem die Kette einen Kanal von sich aus auflöst**
/// (Entscheidung vom 2026-12-07): die erste Epoche, in der er auflösbar
/// ist. Eingetragen in die Ablauffächer der Sitzungen; das Aufräumen am
/// Epochenwechsel löst dort den Kanal auf und lässt die Sitzung stehen
/// ([`crate::transitions::sitzung_aufraeumen`]).
fn aufloesung_vormerken(state: &mut LedgerState, sitzung: &SitzungId, ab: u64) {
    let ab = ab.max(state.sitzungsablauf_bis.saturating_add(1));
    state.sitzungsablauf.entry(ab).or_default().push(*sitzung);
}

/// ⚑ **Löst den Kanal einer Sitzung auf, wenn er auflösbar ist**: der Rest
/// an den Inhaber, das Budget des Kontrakts gibt ihn frei, die Deckung des
/// Gateways wird frei. Gibt den Rest zurück; `None`, wenn kein Kanal da oder
/// er nicht auflösbar ist.
pub(crate) fn kanal_abwickeln(state: &mut LedgerState, sitzung: &SitzungId) -> Option<u64> {
    let jetzt = state.epoch.0;
    let s = state.sitzungen.get_mut(sitzung)?;
    if !s.kanal.as_ref()?.aufloesbar(jetzt) {
        return None;
    }
    let k = s.kanal.take()?;
    s.zustand.verbraucht_credits = s.zustand.verbraucht_credits.saturating_sub(k.gesperrt);
    let inhaber = s.kontrakt.inhaber;
    offen_aendern(state, &k.gateway, 0, k.gesperrt);
    credits_zurueck(state, &inhaber, k.gesperrt, k.verfall);
    Some(k.gesperrt)
}

/// ⚑ **Eröffnet einen Kanal** unter einem Sitzungskontrakt. Nur der
/// Inhaber; der Kontrakt gilt und ist nicht widerrufen; das Gateway ist
/// angemeldet und steht auf der Empfängerliste; der Betrag passt ins
/// Budget des Kontrakts und in die Kette. **Gesperrt, nicht gezahlt:** Die
/// Credits verlassen das Guthaben, zählen aber erst beim Verbrauch als
/// Nachfrage; das Budget des Kontrakts zählt sie sofort, damit der
/// Sprengradius gilt.
pub fn kanal_eroeffnen(state: &mut LedgerState, absender: &Address, e: &Kanaleroeffnung) -> Result<(), TransitionError> {
    let jetzt = state.epoch;
    let sitzung = state.sitzungen.get(&e.sitzung).ok_or(TransitionError::SitzungUnbekannt)?;
    if sitzung.kontrakt.inhaber != *absender {
        return Err(TransitionError::NichtDerInhaber);
    }
    let k = &sitzung.kontrakt;
    let budget_rest = k.credits.budget.saturating_sub(sitzung.zustand.verbraucht_credits);
    if sitzung.zustand.widerrufen
        || sitzung.kanal.is_some()
        || jetzt < k.gueltig_ab
        || jetzt > k.gueltig_bis
        || e.laeuft_bis < jetzt.0
        || e.laeuft_bis > k.gueltig_bis.0
        || !k.zahlt_an(&e.gateway, &e.empfaenger_beweis)
        || e.betrag == 0
        || e.betrag > e.laenge
        || e.laenge > myl_types::hashkette::LAENGE_HOECHSTENS
        || e.betrag > budget_rest
    {
        return Err(TransitionError::KanalUngueltig);
    }
    if gateway(state, &e.gateway).is_none() {
        return Err(TransitionError::GatewayUnbekannt);
    }
    if offen_bei(state, &e.gateway).saturating_add(e.betrag) > deckung(state, &e.gateway) {
        return Err(TransitionError::GatewayUngedeckt);
    }
    let verfall = credits_sperren(state, absender, e.betrag)?;
    offen_aendern(state, &e.gateway, e.betrag, 0);
    aufloesung_vormerken(state, &e.sitzung, e.laeuft_bis.saturating_add(SCHLIESSFRIST_EPOCHEN));
    let s = state.sitzungen.get_mut(&e.sitzung).ok_or(TransitionError::SitzungUnbekannt)?;
    s.zustand.verbraucht_credits = s.zustand.verbraucht_credits.saturating_add(e.betrag);
    s.kanal = Some(Kanal {
        gateway: e.gateway,
        gesperrt: e.betrag,
        verfall,
        wurzel: e.wurzel,
        laenge: e.laenge,
        abgerechnet: 0,
        glied: e.wurzel,
        laeuft_bis: e.laeuft_bis,
        aufloesbar_ab: None,
    });
    Ok(())
}

/// ⚑ **Das Gateway rechnet ab**: das höchste offengelegte Glied, zugeordnet
/// der laufenden oder der vorigen Epoche (der Epoche der Anfragen). Die
/// Kette prüft vom zuletzt abgerechneten Glied bis dorthin, höchstens
/// [`ABRECHNUNG_SCHRITTE_HOECHSTENS`]; so viele Credits sind verbraucht.
/// Mehr, als der Nutzer offengelegt hat, kann niemand buchen.
///
/// ⚑ **`von` ist die Untergrenze, nach der die Gebühr zählt** (Entscheidung
/// vom 2026-12-07): Liegt das Abgerechnete darunter, hätte die Prüfung mehr
/// Schritte, als bezahlt sind, und die Anweisung scheitert.
#[allow(clippy::too_many_arguments)]
pub fn kanal_abrechnen(
    state: &mut LedgerState,
    absender: &Address,
    sitzung: &SitzungId,
    epoche: u64,
    von: u64,
    index: u64,
    glied: &Hash,
) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    if epoche > jetzt || epoche.saturating_add(1) < jetzt {
        return Err(TransitionError::KanalUngueltig);
    }
    let k = state.sitzungen.get(sitzung).and_then(|s| s.kanal.clone()).ok_or(TransitionError::KanalUngueltig)?;
    if k.gateway != *absender || von > k.abgerechnet {
        return Err(TransitionError::KanalUngueltig);
    }
    myl_types::hashkette::pruefen((k.abgerechnet, &k.glied), (index, glied), k.laenge, ABRECHNUNG_SCHRITTE_HOECHSTENS)
        .map_err(|_| TransitionError::KanalUngueltig)?;
    let n = index - k.abgerechnet;
    if n > k.gesperrt {
        return Err(TransitionError::KanalUngueltig);
    }
    let s = state.sitzungen.get_mut(sitzung).ok_or(TransitionError::KanalUngueltig)?;
    if let Some(kk) = s.kanal.as_mut() {
        kk.gesperrt -= n;
        kk.abgerechnet = index;
        kk.glied = *glied;
    }
    offen_aendern(state, absender, 0, n);
    // ⚑ Erst jetzt ist es bediente Nachfrage (Fund 184: eine Zählstelle).
    state.vtfe_epoche = state.vtfe_epoche.saturating_add(n);
    let e = state.getrennt.verbraucht.entry((*absender, epoche)).or_default().entry(*sitzung).or_insert(0);
    *e = e.saturating_add(n);
    Ok(n)
}

/// ⚑ **Die Tür bucht auf Epoche, Pod und Sitzung der Arbeit** (Fund 745):
/// wie [`crate::transitions::sitzung_ausgeben`], und der Betrag zählt als
/// bezahlt für `pod` in `epoche` ([`Getrenntstand::tuer`]). Bezahlt und
/// bestätigt sind derselbe verbrannte Betrag: nichts gegenzurechnen, nichts
/// mit Einsatz zu decken, die Tür braucht keine Anmeldung als Gateway.
///
/// # ⛔️ Was abgewiesen wird
///
/// - **Ein anderer Pod als der kanonische der Sitzung** (Fund 746): Sonst
///   rechnete ein Paar, und bezahlt würde ein anderes.
/// - **Eine andere Epoche als die laufende oder die vorige**: Eine Abbuchung
///   nach dem Wechsel gehört zur Arbeit davor; älter ist abgerechnet.
/// - **MYL statt Credits**: Nur ein verbrannter Credit ist Nachfrage.
///
/// Geprüft wird vor der Abbuchung: Was hier scheitert, bucht nichts.
pub fn tuer_ausgeben(
    state: &mut LedgerState,
    absender: &Address,
    vorhaben: &myl_types::sitzung::Vorhaben,
    vollmacht: Option<&myl_types::vollmacht::Vollmacht>,
    epoche: u64,
    pod: &PodId,
    sitzung: u64,
) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    if epoche > jetzt || epoche.saturating_add(1) < jetzt {
        return Err(TransitionError::FremdeEpoche { buendel: EpochId(epoche), laufend: state.epoch });
    }
    if vorhaben.waehrung != myl_types::sitzung::Waehrung::Credits {
        return Err(TransitionError::InvalidParameters);
    }
    if kanonischer_pod(state, epoche, sitzung) != Some(*pod) {
        return Err(TransitionError::InvalidParameters);
    }
    crate::transitions::sitzung_ausgeben(state, absender, vorhaben, vollmacht)?;
    let e = state.getrennt.tuer.entry(epoche).or_default().entry(*pod).or_insert(0);
    *e = e.saturating_add(vorhaben.betrag);
    Ok(vorhaben.betrag)
}

/// **Der Inhaber schliesst**: Ab jetzt läuft die Frist, in der das Gateway
/// noch abrechnen kann.
pub fn kanal_schliessen(state: &mut LedgerState, absender: &Address, sitzung: &SitzungId) -> Result<(), TransitionError> {
    let ab = state.epoch.0.saturating_add(SCHLIESSFRIST_EPOCHEN);
    let s = state.sitzungen.get_mut(sitzung).ok_or(TransitionError::SitzungUnbekannt)?;
    if s.kontrakt.inhaber != *absender {
        return Err(TransitionError::NichtDerInhaber);
    }
    let k = s.kanal.as_mut().ok_or(TransitionError::KanalUngueltig)?;
    let frueher = k.aufloesbar_ab.is_none_or(|x| ab < x) && ab < k.laeuft_bis.saturating_add(SCHLIESSFRIST_EPOCHEN);
    k.aufloesbar_ab = Some(k.aufloesbar_ab.map_or(ab, |x| x.min(ab)));
    // Nur ein früheres Fach; das der Laufzeit steht schon.
    if frueher {
        aufloesung_vormerken(state, sitzung, ab);
    }
    Ok(())
}

/// **Löst einen Kanal auf**, nach der Frist; jeder darf. Der Rest geht als
/// Credits an den Inhaber zurück, und das Budget des Kontrakts gibt ihn frei.
///
/// Seit dem 2026-12-07 löst die Kette jeden Kanal am Epochenwechsel selbst
/// auf, sobald er auflösbar ist; die Anweisung bleibt für den, der nicht
/// bis dahin warten will.
pub fn kanal_aufloesen(state: &mut LedgerState, sitzung: &SitzungId) -> Result<u64, TransitionError> {
    if !state.sitzungen.contains_key(sitzung) {
        return Err(TransitionError::SitzungUnbekannt);
    }
    kanal_abwickeln(state, sitzung).ok_or(TransitionError::KanalUngueltig)
}

/// ⚑ **Ein Pod belegt eine Freigabe**: die unterschriebene Zusage des
/// Gateways und das höchste Glied, das er bekam. Nur ein angemeldeter
/// Miner; die Zusage gilt für die laufende oder die vorige Epoche; je
/// Anfrage zählt nur, was über dem schon Belegten liegt.
///
/// ⚑ **Inkrementell entlang der Hashkette** (Entscheidung vom 2026-12-07): geprüft vom
/// zuletzt belegten Glied aus (anfangs der Wurzel), höchstens
/// [`ABRECHNUNG_SCHRITTE_HOECHSTENS`] Schritte; `von` ist die Untergrenze des
/// Belegten, nach der die Gebühr zählt. 📌 Bis dahin ging jede Belegung von
/// der Wurzel aus, bis 65 536 Hashes je Anweisung, die jeder Validator
/// nachrechnet, bezahlt nach dem absoluten Index.
pub fn freigabe_belegen(
    state: &mut LedgerState,
    absender: &Address,
    freigabe: &Freigabe,
    von: u64,
    index: u64,
    glied: &Hash,
) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    let z = &freigabe.zusage;
    if !ist_miner(state, absender) || z.epoche.0 > jetzt || z.epoche.0.saturating_add(1) < jetzt {
        return Err(TransitionError::FreigabeUngueltig);
    }
    // ⛔️ Fund 746: nur für den Pod, der diese Sitzung rechnet.
    if kanonischer_pod(state, z.epoche.0, z.anfrage) != Some(z.pod) {
        return Err(TransitionError::FreigabeUngueltig);
    }
    let g = gateway(state, &z.gateway).ok_or(TransitionError::GatewayUnbekannt)?;
    // ⚑ **Das Billige vor dem Teuren** (Durchsicht vom 2026-12-07): Ein
    //   schon belegter Index scheitert vor den Unterschriften und der Kette
    //   (bis 65 536 Schritte von Glied null), die jeder Validator nachrechnet.
    //   Das Ergebnis ist dasselbe, `FreigabeUngueltig`, also kein neuer
    //   Übergang.
    let (vorher, vorher_glied) =
        state.getrennt.belegt.get(&(z.gateway, z.anfrage)).map_or((0, z.wurzel), |(_, i, g)| (*i, *g));
    if index <= vorher || index > z.laenge || von > vorher || index - vorher > ABRECHNUNG_SCHRITTE_HOECHSTENS {
        return Err(TransitionError::FreigabeUngueltig);
    }
    if !freigabe.pruefen(&g.schluessel)
        || myl_types::hashkette::pruefen((vorher, &vorher_glied), (index, glied), z.laenge, ABRECHNUNG_SCHRITTE_HOECHSTENS).is_err()
    {
        return Err(TransitionError::FreigabeUngueltig);
    }
    let neu = index - vorher;
    state.getrennt.belegt.insert((z.gateway, z.anfrage), (z.epoche.0, index, *glied));
    let e = state.getrennt.bestaetigt.entry((z.gateway, z.epoche.0)).or_default().entry(z.pod).or_insert(0);
    *e = e.saturating_add(neu);
    Ok(neu)
}

/// ⚑ **Der Anteil der Gateways an der Prägung der Epoche**, zurückgehalten
/// bis zur Streitfrist (aus der Ausschüttung).
pub fn topf_vormerken(state: &mut LedgerState, epoche: u64, betrag: u64) {
    if betrag > 0 {
        let e = state.getrennt.topf.entry(epoche).or_insert(0);
        *e = e.saturating_add(betrag);
    }
}

/// ⚑ **Ein Pod ist überführt** (Schiedsurteil): was er in dieser Epoche
/// bestätigt bekam, zählt nicht mehr für den Anteil der Gateways.
pub fn pod_ueberfuehrt(state: &mut LedgerState, epoche: u64, pod: &PodId) {
    if let Some(je_gateway) = state.getrennt.grundlage.get_mut(&epoche) {
        for je_pod in je_gateway.values_mut() {
            je_pod.remove(pod);
        }
    }
    for ((_, e), je_pod) in state.getrennt.bestaetigt.iter_mut() {
        if *e == epoche {
            je_pod.remove(pod);
        }
    }
}

/// Was ein Epochenabschluss der getrennten Kenntnis bewirkt hat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Abschluss {
    /// Gateways, die mehr bestätigt hatten als bezahlt war, mit dem
    /// genommenen Einsatz.
    pub geschlachtet: Vec<(Address, u64)>,
    /// Was an Kanäle zurückging.
    pub zurueck: u64,
    /// An Gateways verteilt (vorgemerkt) und nicht geprägt.
    pub verteilt: u64,
    pub nicht_gepraegt: u64,
}

/// ⚑ **Am Epochenwechsel**, nach dem Ende von Epoche `alte`:
///
/// 1. **Gegenrechnung** der Epoche `alte − 1` (bis zum Ende von `alte`
///    durfte für sie noch abgerechnet und belegt werden), je Gateway:
///    bestätigt `b` gegen verbraucht `v`. `b > v`: das Gateway hat Arbeit
///    bestellt, die niemand bezahlt hat; genommen wird der Wert von `b − v`
///    Credits zum Credit-Preis aus seinem Einsatz. `v > b`: Zahlungen ohne
///    bestätigte Arbeit; `v − b` geht anteilig an die Kanäle zurück.
///    Endgültig bestätigt ist `min(b, v)`, je Pod im Verhältnis.
/// 2. **Verteilung** des Topfes der Epoche `alte − Streitfrist` an die
///    Gateways nach ihrem endgültig bestätigten Verbrauch (ohne überführte
///    Pods); ohne Grundlage wird nichts geprägt.
pub fn epoche_abschliessen(state: &mut LedgerState, alte: u64, streitfrist: u64) -> Abschluss {
    let mut aus = Abschluss::default();
    if let Some(y) = alte.checked_sub(1) {
        gegenrechnen(state, y, &mut aus);
    }
    // Belegte Anfragen älter als die vorige Epoche können nicht mehr
    // belegt werden; ihr Vermerk fällt weg.
    state.getrennt.belegt.retain(|_, (e, _, _)| e.saturating_add(1) >= alte);
    // Türzahlungen älter als die vorige Epoche sind abgeschlossen.
    state.getrennt.tuer.retain(|e, _| e.saturating_add(1) >= alte);
    if let Some(z) = alte.checked_sub(streitfrist) {
        verteilen(state, z, &mut aus);
    }
    aus
}

fn gegenrechnen(state: &mut LedgerState, y: u64, aus: &mut Abschluss) {
    let mut gateways: Vec<Address> = state.getrennt.verbraucht.keys().chain(state.getrennt.bestaetigt.keys()).filter(|(_, e)| *e == y).map(|(g, _)| *g).collect();
    gateways.sort();
    gateways.dedup();
    let preis = state.credit_price;
    for g in gateways {
        let kanaele = state.getrennt.verbraucht.remove(&(g, y)).unwrap_or_default();
        let je_pod = state.getrennt.bestaetigt.remove(&(g, y)).unwrap_or_default();
        let v: u64 = kanaele.values().fold(0u64, |s, x| s.saturating_add(*x));
        let b: u64 = je_pod.values().fold(0u64, |s, x| s.saturating_add(*x));
        if b > v {
            let genommen = crate::transitions::einsatz_verbrennen(state, &g, (b - v).saturating_mul(preis));
            aus.geschlachtet.push((g, genommen));
        } else if v > b {
            let ueber = v - b;
            for (sitzung, c) in &kanaele {
                let r = ((u128::from(*c) * u128::from(ueber)) / u128::from(v)) as u64;
                if r == 0 {
                    continue;
                }
                aus.zurueck = aus.zurueck.saturating_add(r);
                let inhaber = state.sitzungen.get(sitzung).map(|s| s.kontrakt.inhaber);
                // ⛔️ Nur in den Kanal desselben Gateways (2026-12-07): Ist
                //   der alte aufgelöst und ein neuer zu einem anderen offen,
                //   gehört der Rückfluss dem Inhaber, nicht der Deckung
                //   eines fremden Gateways.
                match state.sitzungen.get_mut(sitzung).and_then(|s| s.kanal.as_mut()).filter(|k| k.gateway == g) {
                    Some(k) => {
                        k.gesperrt = k.gesperrt.saturating_add(r);
                        offen_aendern(state, &g, r, 0);
                    }
                    None => {
                        if let Some(inhaber) = inhaber {
                            let verfall = EpochId(state.epoch.0.saturating_add(1));
                            credits_zurueck(state, &inhaber, r, verfall);
                        }
                    }
                }
            }
        }
        let grundlage = grundlage_aus(&je_pod, v);
        if grundlage.is_empty() {
            continue;
        }
        state.getrennt.grundlage.entry(y).or_default().insert(g, grundlage);
    }
}

/// Die Grundlage eines Gateways: endgültig bestätigt ist `min(b, v)`, je Pod
/// im Verhältnis seines Anteils an `b`; Pods ohne Anteil fehlen.
fn grundlage_aus(je_pod: &BTreeMap<PodId, u64>, v: u64) -> BTreeMap<PodId, u64> {
    let b: u64 = je_pod.values().fold(0u64, |s, x| s.saturating_add(*x));
    let endgueltig = b.min(v);
    let mut grundlage = BTreeMap::new();
    if endgueltig == 0 {
        return grundlage;
    }
    for (pod, x) in je_pod {
        let anteil = ((u128::from(*x) * u128::from(endgueltig)) / u128::from(b.max(1))) as u64;
        if anteil > 0 {
            grundlage.insert(*pod, anteil);
        }
    }
    grundlage
}

fn verteilen(state: &mut LedgerState, z: u64, aus: &mut Abschluss) {
    let topf = state.getrennt.topf.remove(&z).unwrap_or(0);
    let grundlage = state.getrennt.grundlage.remove(&z).unwrap_or_default();
    let gewichte: Vec<(Address, u64)> = grundlage
        .iter()
        .map(|(g, je_pod)| (*g, je_pod.values().fold(0u64, |s, x| s.saturating_add(*x))))
        .filter(|(_, w)| *w > 0)
        .collect();
    let summe: u128 = gewichte.iter().map(|(_, w)| u128::from(*w)).sum();
    if topf == 0 || summe == 0 {
        aus.nicht_gepraegt = aus.nicht_gepraegt.saturating_add(topf);
        return;
    }
    let mut verteilt = 0u64;
    for (g, w) in &gewichte {
        let anteil = ((u128::from(topf) * u128::from(*w)) / summe) as u64;
        if anteil > 0 {
            crate::transitions::auszahlung_vormerken(state, g, anteil);
            verteilt = verteilt.saturating_add(anteil);
        }
    }
    // Der Rundungsrest wird nicht geprägt.
    aus.verteilt = aus.verteilt.saturating_add(verteilt);
    aus.nicht_gepraegt = aus.nicht_gepraegt.saturating_add(topf - verteilt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_types::freigabe::Freigabezusage;
    use myl_types::hashkette::Hashkette;
    use myl_types::miner::{HardwareClass, MinerRegistration};
    use myl_types::node_metadata::GeoRegion;
    use myl_types::sitzung::{empfaengerbeweis, Grenzen, Sitzungskontrakt};

    struct Aufbau {
        z: LedgerState,
        sitzung: SitzungId,
        inhaber: Address,
        gateway: Address,
        bund: myl_types::pq::Schluesselbund,
        nutzer: Hashkette,
        pod_miner: Address,
    }

    fn grenzen(budget: u64) -> Grenzen {
        Grenzen { budget, einzellimit: budget, schwelle: u64::MAX, zeugenleiter: Vec::new() }
    }

    /// Inhaber mit 1 000 Credits, ein Kontrakt mit dem Gateway auf der
    /// Empfängerliste und 600 Credits Budget, ein angemeldetes Gateway mit
    /// Einsatz, ein Miner.
    fn aufbau() -> Aufbau {
        let mut z = LedgerState::genesis(10);
        let inhaber = Address::new([1; 32]);
        z.account_mut(&inhaber).credits.push(InferenceCredit { owner: inhaber, vtfe: 1_000, expiry: EpochId(1_000) });
        let bund = myl_types::pq::Schluesselbund::probe(7);
        let gateway = Address::aus_schluessel(&bund.kennschluessel().expect("Schlüssel"));
        gateway_anmelden(&mut z, &gateway, &bund.doppelschluessel().expect("Schlüssel"), myl_types::latency_attest::PeerIdBytes([6; 32])).expect("anmelden");
        z.account_mut(&gateway).staked = 1_000_000;
        let k = Sitzungskontrakt::neu(inhaber, Address::new([2; 32]), grenzen(600), Grenzen::gesperrt(), vec![gateway], EpochId(0), EpochId(40), 16)
            .expect("Kontrakt");
        let sitzung = crate::transitions::sitzung_eroeffnen(&mut z, &inhaber, k).expect("Sitzung");
        let pod_miner = Address::new([3; 32]);
        z.miner.insert(
            MinerId::new([3; 32]),
            MinerRegistration {
                miner_id: MinerId::new([3; 32]),
                hardware_class: HardwareClass::MediumGpu,
                registration_epoch: 0,
                zone: GeoRegion::Europe,
                schluessel: myl_types::bls::BlsPublicKey([0; 48]),
                netzadresse: myl_types::latency_attest::PeerIdBytes([3; 32]),
                pq_schluessel: myl_types::pq::MlDsaSchluessel::probe(0),
            },
        );
        paare_setzen(&mut z);
        Aufbau { z, sitzung, inhaber, gateway, bund, nutzer: Hashkette::neu([4; 32], 5_000).expect("Kette"), pod_miner }
    }

    fn eroeffnung(a: &Aufbau, betrag: u64) -> Kanaleroeffnung {
        Kanaleroeffnung {
            sitzung: a.sitzung,
            gateway: a.gateway,
            empfaenger_beweis: empfaengerbeweis(&[a.gateway], &a.gateway).expect("gelistet"),
            betrag,
            wurzel: a.nutzer.wurzel(),
            laenge: a.nutzer.laenge(),
            laeuft_bis: 30,
        }
    }

    /// Zwei Paare (Pods 1 und 3, 2 und 4) in jeder Epoche, damit die
    /// Paarwahl beide kanonischen Pods 1 und 2 trifft.
    fn paare_setzen(z: &mut LedgerState) {
        let g = |i: u32, k: u8, zw: u32| myl_types::relais::Paarglied { pod_index: i, kennung: PodId::new([k; 32]), zwilling: Some(zw) };
        for e in 0..12 {
            z.getrennt.paare.insert(e, vec![g(0, 1, 2), g(1, 2, 3), g(2, 3, 0), g(3, 4, 1)]);
        }
    }

    /// ⚑ Die erste Sitzungsnummer ab `ab · 1000`, deren kanonischer Pod
    /// `pod` ist (Fund 746).
    fn nummer(z: &LedgerState, epoche: u64, pod: u8, ab: u64) -> u64 {
        (ab * 1_000..).find(|&n| kanonischer_pod(z, epoche, n) == Some(PodId::new([pod; 32]))).expect("eine Nummer")
    }

    fn freigabe(a: &Aufbau, kette: &Hashkette, anfrage: u64, epoche: u64, pod: u8) -> Freigabe {
        let anfrage = nummer(&a.z, epoche, pod, anfrage);
        let zusage = Freigabezusage {
            gateway: a.gateway,
            pod: PodId::new([pod; 32]),
            epoche: EpochId(epoche),
            anfrage,
            wurzel: kette.wurzel(),
            laenge: kette.laenge(),
        };
        Freigabe::unterschreiben(zusage, &a.bund).expect("unterschreiben")
    }

    fn guthaben(z: &LedgerState, wer: &Address) -> u64 {
        z.account(wer).credits.iter().map(|c| c.vtfe).sum()
    }

    /// ⚑ **Gesperrt, nicht gezahlt; verbraucht nur, was offengelegt ist;
    /// zurück, was übrig bleibt.**
    #[test]
    fn eroeffnen_abrechnen_schliessen_aufloesen() {
        let mut a = aufbau();
        let (inhaber, gateway, sitzung) = (a.inhaber, a.gateway, a.sitzung);
        // ⛔️ Mehr als das Budget des Kontrakts, ein Fremder, ein Gateway
        //    ohne Anmeldung.
        assert_eq!({ let e = eroeffnung(&a, 601); kanal_eroeffnen(&mut a.z, &inhaber, &e) }, Err(TransitionError::KanalUngueltig));
        assert_eq!({ let e = eroeffnung(&a, 100); kanal_eroeffnen(&mut a.z, &gateway, &e) }, Err(TransitionError::NichtDerInhaber));
        // ⛔️ Konzept 8.5: Der Einsatz deckt 499 Credits (4 990 zum Preis 10),
        //    nicht 500.
        a.z.account_mut(&gateway).staked = 4_990;
        assert_eq!(deckung(&a.z, &gateway), 499);
        assert_eq!({ let e = eroeffnung(&a, 500); kanal_eroeffnen(&mut a.z, &inhaber, &e) }, Err(TransitionError::GatewayUngedeckt));
        a.z.account_mut(&gateway).staked = 1_000_000;
        { let e = eroeffnung(&a, 500); kanal_eroeffnen(&mut a.z, &inhaber, &e) }.expect("eröffnen");
        assert_eq!(guthaben(&a.z, &inhaber), 500, "gesperrt");
        assert_eq!(a.z.vtfe_epoche, 0, "Sperren ist keine Nachfrage");
        assert_eq!({ let e = eroeffnung(&a, 10); kanal_eroeffnen(&mut a.z, &inhaber, &e) }, Err(TransitionError::KanalUngueltig), "zweiter Kanal");

        // Das Gateway rechnet 120 Glieder ab, dann weitere 30.
        let g120 = a.nutzer.glied(120).expect("Glied");
        assert_eq!(kanal_abrechnen(&mut a.z, &inhaber, &sitzung, 0, 0, 120, &g120), Err(TransitionError::KanalUngueltig), "nur das Gateway");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 121, &g120), Err(TransitionError::KanalUngueltig), "falsches Glied");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 120, &g120), Ok(120));
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 120, &g120), Err(TransitionError::KanalUngueltig), "zweimal");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 150, &a.nutzer.glied(150).expect("Glied")), Ok(30));
        // ⚑ Entscheidung 7: `von` über dem Abgerechneten hiesse mehr
        //   Schritte, als die Gebühr bezahlt.
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 151, 160, &a.nutzer.glied(160).expect("Glied")), Err(TransitionError::KanalUngueltig), "von über dem Abgerechneten");
        assert_eq!(a.z.vtfe_epoche, 150, "verbraucht ist Nachfrage");
        // ⛔️ Mehr als gesperrt.
        let g700 = a.nutzer.glied(700).expect("Glied");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 700, &g700), Err(TransitionError::KanalUngueltig));

        // Schliessen, Frist, auflösen: 350 zurück.
        kanal_schliessen(&mut a.z, &inhaber, &sitzung).expect("schliessen");
        assert_eq!(kanal_aufloesen(&mut a.z, &sitzung), Err(TransitionError::KanalUngueltig), "vor der Frist");
        a.z.epoch = EpochId(1);
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 1, 0, 160, &a.nutzer.glied(160).expect("Glied")), Ok(10), "in der Frist");
        a.z.epoch = EpochId(SCHLIESSFRIST_EPOCHEN);
        assert_eq!(kanal_aufloesen(&mut a.z, &sitzung), Ok(340));
        assert_eq!(guthaben(&a.z, &inhaber), 840);
        assert!(a.z.sitzungen.get(&sitzung).and_then(|s| s.kanal.as_ref()).is_none());
        assert_eq!(a.z.sitzungen.get(&sitzung).map(|s| s.zustand.verbraucht_credits), Some(160), "Budget gibt den Rest frei");
    }

    /// Was die Kanäle eines Gateways sperren, zu Fuss gezählt.
    fn offen_gezaehlt(z: &LedgerState, g: &Address) -> u64 {
        z.sitzungen.values().filter_map(|s| s.kanal.as_ref()).filter(|k| k.gateway == *g).map(|k| k.gesperrt).sum()
    }

    /// ⚑ **Die Kette löst einen Kanal selbst auf, und die Deckung wird
    /// frei** (Entscheidung vom 2026-12-07, Podlauf `lang-s4g`): ohne
    /// Anweisung, am Epochenwechsel, sobald er auflösbar ist; die Sitzung
    /// bleibt bis zu ihrer Nachfrist. Der Zähler je Gateway stimmt bei jedem
    /// Schritt mit der Summe über die Kanäle.
    #[test]
    fn die_kette_loest_abgelaufene_kanaele_auf() {
        let mut a = aufbau();
        let (inhaber, gateway, sitzung) = (a.inhaber, a.gateway, a.sitzung);
        let mut e = eroeffnung(&a, 400);
        e.laeuft_bis = 3;
        kanal_eroeffnen(&mut a.z, &inhaber, &e).expect("eröffnen");
        assert_eq!((offen_bei(&a.z, &gateway), offen_gezaehlt(&a.z, &gateway)), (400, 400));
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 100, &a.nutzer.glied(100).expect("Glied")), Ok(100));
        assert_eq!((offen_bei(&a.z, &gateway), offen_gezaehlt(&a.z, &gateway)), (300, 300));
        // ⛔️ Die Deckung: 300 offen, der Einsatz deckt 500; ein zweiter
        //    Kanal über 250 an einer anderen Sitzung passt nicht.
        a.z.account_mut(&gateway).staked = 5_000;
        let k2 = Sitzungskontrakt::neu(inhaber, Address::new([9; 32]), grenzen(600), Grenzen::gesperrt(), vec![gateway], EpochId(0), EpochId(40), 16).expect("Kontrakt");
        let zweite = crate::transitions::sitzung_eroeffnen(&mut a.z, &inhaber, k2).expect("Sitzung");
        let mut e2 = eroeffnung(&a, 250);
        e2.sitzung = zweite;
        e2.laeuft_bis = 40;
        assert_eq!(kanal_eroeffnen(&mut a.z, &inhaber, &e2), Err(TransitionError::GatewayUngedeckt));
        // Epoche für Epoche aufräumen wie am Wechsel. Bis 4 steht der
        // Kanal; in 5 (Laufzeit 3 und Frist 2) löst die Kette ihn auf.
        for epoche in 1..=4 {
            a.z.epoch = EpochId(epoche);
            assert!(crate::transitions::sitzung_aufraeumen(&mut a.z).is_empty());
            assert!(a.z.sitzungen.get(&sitzung).and_then(|s| s.kanal.as_ref()).is_some(), "Epoche {epoche}");
        }
        a.z.epoch = EpochId(5);
        assert!(crate::transitions::sitzung_aufraeumen(&mut a.z).is_empty(), "die Sitzung bleibt");
        assert!(a.z.sitzungen.get(&sitzung).is_some_and(|s| s.kanal.is_none()), "der Kanal ist weg");
        assert_eq!((offen_bei(&a.z, &gateway), offen_gezaehlt(&a.z, &gateway)), (0, 0));
        assert!(!a.z.getrennt.offen.contains_key(&gateway), "kein Eintrag mit null");
        assert_eq!(guthaben(&a.z, &inhaber), 900, "der Rest ist zurück");
        assert_eq!(a.z.sitzungen.get(&sitzung).map(|s| s.zustand.verbraucht_credits), Some(100));
        // Jetzt passt der zweite Kanal.
        kanal_eroeffnen(&mut a.z, &inhaber, &e2).expect("gedeckt");
        assert_eq!((offen_bei(&a.z, &gateway), offen_gezaehlt(&a.z, &gateway)), (250, 250));
        // ⚑ Geschlossen löst er früher auf: in 5 geschlossen, in 7 weg.
        kanal_schliessen(&mut a.z, &inhaber, &zweite).expect("schliessen");
        kanal_schliessen(&mut a.z, &inhaber, &zweite).expect("zweimal schadet nicht");
        a.z.epoch = EpochId(6);
        crate::transitions::sitzung_aufraeumen(&mut a.z);
        assert_eq!(offen_bei(&a.z, &gateway), 250);
        a.z.epoch = EpochId(7);
        crate::transitions::sitzung_aufraeumen(&mut a.z);
        assert!(a.z.sitzungen.get(&zweite).is_some_and(|s| s.kanal.is_none()));
        assert_eq!((offen_bei(&a.z, &gateway), offen_gezaehlt(&a.z, &gateway)), (0, 0));
        assert_eq!(guthaben(&a.z, &inhaber), 900);
        // Das Fach der Laufzeit (42) findet keinen Kanal mehr und tut nichts;
        // die Sitzungen fallen nach ihrer Nachfrist weg.
        a.z.epoch = EpochId(40 + crate::state::SITZUNG_NACHFRIST + 1);
        let weg = crate::transitions::sitzung_aufraeumen(&mut a.z);
        assert_eq!(weg.len(), 2);
        assert_eq!(a.z.sitzungsablauf.anzahl(), 0, "kein Fach bleibt liegen");
    }

    /// ⚑ **Gegenrechnung**: gleich viel bestätigt wie verbraucht geht in die
    /// Grundlage; Freigaben ohne Zahlung kosten Einsatz; Zahlungen ohne
    /// Bestätigung gehen an den Kanal zurück. Doppelt belegt zählt nicht.
    #[test]
    fn gegenrechnung_schlachtet_und_gibt_zurueck() {
        let mut a = aufbau();
        let (inhaber, gateway, sitzung, miner) = (a.inhaber, a.gateway, a.sitzung, a.pod_miner);
        { let e = eroeffnung(&a, 500); kanal_eroeffnen(&mut a.z, &inhaber, &e) }.expect("eröffnen");
        // Epoche 0: 100 bezahlt, 100 bestätigt (zwei Anfragen, zwei Pods).
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 100, &a.nutzer.glied(100).expect("Glied")).expect("abrechnen");
        let k1 = Hashkette::neu([11; 32], 200).expect("Kette");
        let k2 = Hashkette::neu([12; 32], 200).expect("Kette");
        let f1 = freigabe(&a, &k1, 1, 0, 1);
        let f2 = freigabe(&a, &k2, 2, 0, 2);
        assert_eq!(freigabe_belegen(&mut a.z, &Address::new([9; 32]), &f1, 0, 60, &k1.glied(60).expect("Glied")), Err(TransitionError::FreigabeUngueltig), "kein Miner");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f1, 0, 60, &k1.glied(60).expect("Glied")), Ok(60));
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f1, 0, 60, &k1.glied(60).expect("Glied")), Err(TransitionError::FreigabeUngueltig), "doppelt");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f2, 0, 40, &k2.glied(40).expect("Glied")), Ok(40));
        // Epoche 1: 50 bezahlt, aber 80 bestätigt (30 ohne Zahlung).
        a.z.epoch = EpochId(1);
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 1, 0, 150, &a.nutzer.glied(150).expect("Glied")).expect("abrechnen");
        let k3 = Hashkette::neu([13; 32], 200).expect("Kette");
        { let f = freigabe(&a, &k3, 3, 1, 1); freigabe_belegen(&mut a.z, &miner, &f, 0, 80, &k3.glied(80).expect("Glied")).expect("belegen"); }
        // Abschluss von Epoche 1 rechnet Epoche 0 gegen: alles in Ordnung.
        let r = epoche_abschliessen(&mut a.z, 1, 7);
        assert!(r.geschlachtet.is_empty() && r.zurueck == 0);
        let g0: u64 = a.z.getrennt.grundlage[&0][&gateway].values().sum();
        assert_eq!(g0, 100);
        // Abschluss von Epoche 2 rechnet Epoche 1 gegen: 30 zu viel bestätigt.
        a.z.epoch = EpochId(2);
        let vorher = a.z.account(&gateway).staked;
        let r = epoche_abschliessen(&mut a.z, 2, 7);
        assert_eq!(r.geschlachtet, vec![(gateway, 30 * 10)], "30 Credits zum Preis 10");
        assert_eq!(a.z.account(&gateway).staked, vorher - 300);
        assert_eq!(a.z.getrennt.grundlage[&1][&gateway].values().sum::<u64>(), 50, "nur das Bezahlte zählt");

        // Epoche 2: 40 bezahlt, nichts bestätigt; Abschluss von 3 gibt 40 zurück.
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 2, 0, 190, &a.nutzer.glied(190).expect("Glied")).expect("abrechnen");
        let gesperrt_vorher = a.z.sitzungen.get(&sitzung).and_then(|s| s.kanal.as_ref()).map_or(0, |k| k.gesperrt);
        a.z.epoch = EpochId(3);
        let r = epoche_abschliessen(&mut a.z, 3, 7);
        assert_eq!(r.zurueck, 40);
        assert_eq!(a.z.sitzungen.get(&sitzung).and_then(|s| s.kanal.as_ref()).map_or(0, |k| k.gesperrt), gesperrt_vorher + 40);
        assert!(!a.z.getrennt.grundlage.contains_key(&2));
    }

    /// ⚑ **Der Topf nach der Streitfrist**: verteilt nach der Grundlage,
    /// ohne überführte Pods; ohne Grundlage nicht geprägt.
    #[test]
    fn der_topf_geht_nach_der_streitfrist_an_die_gateways() {
        let mut a = aufbau();
        let (inhaber, gateway, sitzung, miner) = (a.inhaber, a.gateway, a.sitzung, a.pod_miner);
        { let e = eroeffnung(&a, 500); kanal_eroeffnen(&mut a.z, &inhaber, &e) }.expect("eröffnen");
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 100, &a.nutzer.glied(100).expect("Glied")).expect("abrechnen");
        let k1 = Hashkette::neu([11; 32], 200).expect("Kette");
        let k2 = Hashkette::neu([12; 32], 200).expect("Kette");
        { let f = freigabe(&a, &k1, 1, 0, 1); freigabe_belegen(&mut a.z, &miner, &f, 0, 60, &k1.glied(60).expect("Glied")).expect("belegen"); }
        { let f = freigabe(&a, &k2, 2, 0, 2); freigabe_belegen(&mut a.z, &miner, &f, 0, 40, &k2.glied(40).expect("Glied")).expect("belegen"); }
        topf_vormerken(&mut a.z, 0, 1_000);
        topf_vormerken(&mut a.z, 1, 777);
        a.z.epoch = EpochId(1);
        epoche_abschliessen(&mut a.z, 1, 3);
        // Pod 2 wird für Epoche 0 überführt: Grundlage 60 statt 100.
        crate::pruefung::vorbehalt_entscheiden(&mut a.z, 0, &PodId::new([2; 32]));
        a.z.epoch = EpochId(3);
        let r = epoche_abschliessen(&mut a.z, 3, 3);
        assert_eq!(r.verteilt, 1_000, "alles an das eine Gateway");
        assert_eq!(a.z.auszahlungen_offen.get(&gateway).copied(), Some(1_000));
        assert!(!a.z.getrennt.topf.contains_key(&0));
        // Epoche 1 hatte keine Grundlage: nicht geprägt.
        a.z.epoch = EpochId(4);
        let r = epoche_abschliessen(&mut a.z, 4, 3);
        assert_eq!((r.verteilt, r.nicht_gepraegt), (0, 777));
    }

    /// ⚑ **Entscheidung 7: Belegen in Stufen vom gespeicherten Glied aus.**
    /// Höchstens 4 096 Schritte je Anweisung, `von` höchstens das Belegte,
    /// das nächste Glied geprüft gegen das gespeicherte und nicht gegen die
    /// Wurzel; die Stufen aus `hashkette::stufen` tragen der Reihe nach.
    #[test]
    fn freigaben_werden_in_stufen_belegt() {
        let mut a = aufbau();
        let miner = a.pod_miner;
        let k = Hashkette::neu([15; 32], 10_000).expect("Kette");
        let f = freigabe(&a, &k, 1, 0, 1);
        let g = |i: u64| k.glied(i).expect("Glied");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 0, 4_097, &g(4_097)), Err(TransitionError::FreigabeUngueltig), "mehr als eine Stufe");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 0, 4_096, &g(4_096)), Ok(4_096));
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 4_097, 5_000, &g(5_000)), Err(TransitionError::FreigabeUngueltig), "von über dem Belegten");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 4_096, 5_000, &g(5_001)), Err(TransitionError::FreigabeUngueltig), "falsches Glied");
        // `von` unter dem Belegten gilt; es zahlt nur mehr Gebühr.
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 0, 8_192, &g(8_192)), Ok(4_096));
        assert_eq!(a.z.getrennt.belegt.get(&(a.gateway, f.zusage.anfrage)).map(|(_, i, h)| (*i, *h)), Some((8_192, g(8_192))), "das Glied liegt im Zustand");
        let st = myl_types::hashkette::stufen(8_192, (10_000, &g(10_000)), myl_types::kanal::ABRECHNUNG_SCHRITTE_HOECHSTENS);
        assert_eq!(st.len(), 1);
        for (von, bis, glied) in st {
            assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, von, bis, &glied), Ok(bis - von));
        }
        assert_eq!(a.z.getrennt.bestaetigt.values().flat_map(|m| m.values()).sum::<u64>(), 10_000, "zusammen die ganze Kette");
    }

    /// ⛔️ **Freigaben nur vom Gateway, nur für die laufende oder vorige
    /// Epoche, und Gateways nur mit ihren eigenen Schlüsseln.**
    #[test]
    fn falsche_freigaben_und_anmeldungen_gelten_nicht() {
        let mut a = aufbau();
        let miner = a.pod_miner;
        let k = Hashkette::neu([11; 32], 200).expect("Kette");
        a.z.epoch = EpochId(5);
        assert_eq!({ let f = freigabe(&a, &k, 1, 3, 1); freigabe_belegen(&mut a.z, &miner, &f, 0, 10, &k.glied(10).expect("Glied")) }, Err(TransitionError::FreigabeUngueltig), "zu alt");
        assert_eq!({ let f = freigabe(&a, &k, 1, 6, 1); freigabe_belegen(&mut a.z, &miner, &f, 0, 10, &k.glied(10).expect("Glied")) }, Err(TransitionError::FreigabeUngueltig), "aus der Zukunft");
        let mut f = freigabe(&a, &k, 1, 5, 1);
        f.zusage.anfrage = 2;
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 0, 10, &k.glied(10).expect("Glied")), Err(TransitionError::FreigabeUngueltig), "verändert");
        let fremd = myl_types::pq::Schluesselbund::probe(8).doppelschluessel().expect("Schlüssel");
        assert_eq!(gateway_anmelden(&mut a.z, &Address::new([5; 32]), &fremd, myl_types::latency_attest::PeerIdBytes([6; 32])), Err(TransitionError::GatewayUnbekannt));
    }

    /// ⚑ **Aufräumen gibt gesperrte Credits zurück**: Ein Kanal geht nicht
    /// mit seiner Sitzung unter.
    #[test]
    fn aufraeumen_gibt_den_rest_zurueck() {
        let mut a = aufbau();
        let (inhaber, gateway, sitzung) = (a.inhaber, a.gateway, a.sitzung);
        { let e = eroeffnung(&a, 300); kanal_eroeffnen(&mut a.z, &inhaber, &e) }.expect("eröffnen");
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 0, 100, &a.nutzer.glied(100).expect("Glied")).expect("abrechnen");
        a.z.epoch = EpochId(40 + crate::state::SITZUNG_NACHFRIST + 1);
        let weg = crate::transitions::sitzung_aufraeumen(&mut a.z);
        assert_eq!(weg, vec![sitzung]);
        assert_eq!(guthaben(&a.z, &inhaber), 700 + 200, "der Rest von 200 kam zurück");
    }

    fn tuerzahlung(sitzung: SitzungId, empfaenger: Address, waehrung: myl_types::sitzung::Waehrung, betrag: u64, nummer: u64) -> myl_types::sitzung::Vorhaben {
        myl_types::sitzung::Vorhaben {
            sitzung,
            handelnder: Address::new([2; 32]),
            waehrung,
            betrag,
            empfaenger,
            empfaenger_beweis: empfaengerbeweis(&[empfaenger], &empfaenger).expect("gelistet"),
            bestaetigt_ausgeliefert: false,
            nummer,
        }
    }

    /// ⚑ **Die Tür bucht auf Epoche, Pod und Sitzung** (Fund 745): nach
    /// dem Wechsel noch für die vorige Epoche, gezählt beim kanonischen Pod
    /// der Sitzung, verbrannt beim Inhaber; zwei Epochen später ist der
    /// Vermerk abgeschlossen.
    #[test]
    fn die_tuer_bucht_fuer_den_kanonischen_pod() {
        let mut a = aufbau();
        let (inhaber, tuer) = (a.inhaber, a.gateway);
        let agent = Address::new([2; 32]);
        let credits = myl_types::sitzung::Waehrung::Credits;
        a.z.epoch = EpochId(6);
        let (p1, p2) = (PodId::new([1; 32]), PodId::new([2; 32]));
        let (n1, n2) = (nummer(&a.z, 5, 1, 1), nummer(&a.z, 6, 2, 2));
        assert_eq!(tuer_ausgeben(&mut a.z, &agent, &tuerzahlung(a.sitzung, tuer, credits, 40, 1), None, 5, &p1, n1), Ok(40));
        assert_eq!(tuer_ausgeben(&mut a.z, &agent, &tuerzahlung(a.sitzung, tuer, credits, 25, 2), None, 6, &p2, n2), Ok(25));
        assert_eq!(guthaben(&a.z, &inhaber), 935, "verbrannt");
        assert_eq!(a.z.getrennt.tuer.get(&5).and_then(|m| m.get(&p1)), Some(&40));
        assert_eq!(a.z.getrennt.tuer.get(&6).and_then(|m| m.get(&p2)), Some(&25));
        assert!(a.z.getrennt.verbraucht.is_empty(), "keine Gegenrechnung für die Tür");
        let _ = epoche_abschliessen(&mut a.z, 7, 2);
        assert!(!a.z.getrennt.tuer.contains_key(&5) && a.z.getrennt.tuer.contains_key(&6), "nur die vorige bleibt");
    }

    /// ⛔️ **Gegenprobe**: anderer Pod, Zwilling statt kanonischem Pod, Epoche
    /// ohne Paare, zu alt, aus der Zukunft, MYL, nicht der Agent: nichts
    /// gebucht, nichts gezählt.
    #[test]
    fn die_tuer_bucht_nicht_fuer_einen_fremden_pod() {
        let mut a = aufbau();
        let (inhaber, tuer) = (a.inhaber, a.gateway);
        let agent = Address::new([2; 32]);
        let credits = myl_types::sitzung::Waehrung::Credits;
        a.z.epoch = EpochId(6);
        let n1 = nummer(&a.z, 6, 1, 1);
        let sitzung = a.sitzung;
        let z = |_: &(), w, b| tuerzahlung(sitzung, tuer, w, b, 1);
        let ungueltig = Err(TransitionError::InvalidParameters);
        assert_eq!(tuer_ausgeben(&mut a.z, &agent, &z(&(), credits, 40), None, 6, &PodId::new([2; 32]), n1), ungueltig, "anderer Pod");
        assert_eq!(tuer_ausgeben(&mut a.z, &agent, &z(&(), credits, 40), None, 6, &PodId::new([3; 32]), n1), ungueltig, "der Zwilling ist nicht kanonisch");
        assert!(matches!(tuer_ausgeben(&mut a.z, &agent, &z(&(), credits, 40), None, 4, &PodId::new([1; 32]), n1), Err(TransitionError::FremdeEpoche { .. })), "zu alt");
        assert!(matches!(tuer_ausgeben(&mut a.z, &agent, &z(&(), credits, 40), None, 7, &PodId::new([1; 32]), n1), Err(TransitionError::FremdeEpoche { .. })), "aus der Zukunft");
        assert_eq!(tuer_ausgeben(&mut a.z, &agent, &z(&(), myl_types::sitzung::Waehrung::Myl, 40), None, 6, &PodId::new([1; 32]), n1), ungueltig, "MYL");
        assert!(tuer_ausgeben(&mut a.z, &inhaber, &z(&(), credits, 40), None, 6, &PodId::new([1; 32]), n1).is_err(), "nicht der Agent");
        a.z.getrennt.paare.remove(&6);
        assert_eq!(tuer_ausgeben(&mut a.z, &agent, &z(&(), credits, 40), None, 6, &PodId::new([1; 32]), n1), ungueltig, "Epoche ohne Paare");
        assert_eq!(guthaben(&a.z, &inhaber), 1_000, "nichts gebucht");
        assert!(a.z.getrennt.tuer.is_empty(), "nichts gezählt");
    }

    /// ⛔️ **Fund 746**: Eine Freigabe für einen Pod, der die Sitzung nicht
    /// rechnet, wird nicht belegt, auch richtig unterschrieben.
    #[test]
    fn eine_freigabe_fuer_den_falschen_pod_wird_nicht_belegt() {
        let mut a = aufbau();
        let miner = a.pod_miner;
        let k = Hashkette::neu([14; 32], 200).expect("Kette");
        a.z.epoch = EpochId(5);
        let n = nummer(&a.z, 5, 1, 1);
        let zusage = Freigabezusage { gateway: a.gateway, pod: PodId::new([2; 32]), epoche: EpochId(5), anfrage: n, wurzel: k.wurzel(), laenge: k.laenge() };
        let f = Freigabe::unterschreiben(zusage, &a.bund).expect("unterschreiben");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 0, 10, &k.glied(10).expect("Glied")), Err(TransitionError::FreigabeUngueltig));
        assert!(a.z.getrennt.bestaetigt.is_empty());
        let richtig = freigabe(&a, &k, 1, 5, 1);
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &richtig, 0, 10, &k.glied(10).expect("Glied")), Ok(10));
    }

    fn vorbehalt(epoche: u64, pod: u8, m: u8, v: u64) -> crate::pruefung::Vorbehalt {
        crate::pruefung::Vorbehalt {
            epoche,
            pod: PodId::new([pod; 32]),
            zwilling: PodId::new([0; 32]),
            je_miner: vec![(MinerId::new([m; 32]), v)],
            frei: false,
            bis_epoche: epoche + 10,
            pflicht: None,
        }
    }

    /// ⚑ **Gutgeschrieben wird, was bezahlt ist** (Fund 745, Stufe 3), je
    /// Zwillingsgruppe:
    /// - Gruppe 1 und 3: 1 600 beansprucht (zwei Hälften und ein Vorbehalt),
    ///   800 bezahlt über die Tür, also alles zur Hälfte, der Vorbehalt
    ///   auch.
    /// - Gruppe 2 und 4: bezahlt über ein Gateway für den Zwilling, mehr als
    ///   beansprucht, also voll, nach der Streitfrist.
    /// - Ein Pod ohne Zahlung: nichts.
    /// - Die nächste Epoche wartet; eine verpasste fällt weg.
    #[test]
    fn die_gutschrift_folgt_der_zahlung_je_gruppe() {
        let mut a = aufbau();
        let gateway = a.gateway;
        let je = |m: u8, v: u64| BTreeMap::from([(MinerId::new([m; 32]), v)]);
        binden(&mut a.z, 5, PodId::new([1; 32]), false, je(1, 600));
        binden(&mut a.z, 5, PodId::new([3; 32]), false, je(3, 600));
        binden(&mut a.z, 5, PodId::new([2; 32]), true, je(2, 500));
        binden(&mut a.z, 5, PodId::new([9; 32]), false, je(9, 300));
        binden(&mut a.z, 6, PodId::new([1; 32]), false, je(1, 70));
        binden(&mut a.z, 4, PodId::new([1; 32]), false, je(1, 70));
        a.z.vorbehalte = vec![vorbehalt(5, 1, 1, 400), vorbehalt(4, 1, 1, 400)];
        a.z.getrennt.tuer.insert(5, BTreeMap::from([(PodId::new([1; 32]), 8)]));
        a.z.getrennt.grundlage.insert(5, BTreeMap::from([(gateway, BTreeMap::from([(PodId::new([4; 32]), 10)]))]));
        let aus = bindung_abrechnen(&mut a.z, 5, 100);
        assert_eq!(aus.sofort, BTreeMap::from([(MinerId::new([1; 32]), 300), (MinerId::new([3; 32]), 300)]));
        assert_eq!(aus.nach_streitfrist, BTreeMap::from([(MinerId::new([2; 32]), 500)]));
        assert_eq!(aus.gruppen.get(&PodId::new([1; 32])), Some(&(1_600, 800)));
        assert_eq!(aus.gruppen.get(&PodId::new([2; 32])), Some(&(500, 1_000)));
        assert_eq!(aus.gruppen.get(&PodId::new([9; 32])), Some(&(300, 0)));
        assert_eq!(a.z.vorbehalte[0].je_miner, vec![(MinerId::new([1; 32]), 200)], "der Vorbehalt im selben Verhältnis");
        assert_eq!(a.z.vorbehalte[1].je_miner, vec![(MinerId::new([1; 32]), 400)], "eine andere Epoche bleibt");
        assert_eq!(a.z.getrennt.gebunden.iter().map(|g| g.epoche).collect::<Vec<_>>(), vec![6], "die nächste wartet, die verpasste fällt weg");
    }

    /// 📌 **Podlauf `kurz-s4`:** Der abgelesene Stand der Bindung nimmt die
    /// Gegenrechnung der Gateways vorweg und zeigt dieselbe Deckung, die die
    /// Abrechnung danach findet; vorher sah er nur die Tür.
    #[test]
    fn der_stand_der_bindung_sieht_die_gateways_vor_der_gegenrechnung() {
        let mut a = aufbau();
        let gateway = a.gateway;
        binden(&mut a.z, 5, PodId::new([4; 32]), false, BTreeMap::from([(MinerId::new([4; 32]), 1_000)]));
        a.z.getrennt.bestaetigt.insert((gateway, 5), BTreeMap::from([(PodId::new([4; 32]), 10)]));
        a.z.getrennt.verbraucht.insert((gateway, 5), BTreeMap::from([(myl_types::ids::SitzungId::new([7; 32]), 6)]));
        assert_eq!(bindungsstand(&a.z, 100), vec![(5, 1_000, 600)], "nur min(b, v) zählt");
        let _ = epoche_abschliessen(&mut a.z, 6, 99);
        assert_eq!(bindungsstand(&a.z, 100), vec![(5, 1_000, 600)], "nach der Gegenrechnung derselbe Stand");
        let aus = bindung_abrechnen(&mut a.z, 5, 100);
        let gezahlt: u128 = aus.gruppen.values().map(|(b, z)| (*b).min(*z)).sum();
        assert_eq!(gezahlt, 600, "die Abrechnung findet, was der Stand ankündigte");
    }

    /// ⛔️ **Gegenprobe**: ohne jede Zahlung wird nichts gutgeschrieben, kein
    /// Vorbehalt bleibt stehen, und eine zweite Abrechnung findet nichts.
    #[test]
    fn ohne_zahlung_keine_gutschrift() {
        let mut a = aufbau();
        binden(&mut a.z, 5, PodId::new([1; 32]), false, BTreeMap::from([(MinerId::new([1; 32]), 600)]));
        binden(&mut a.z, 5, PodId::new([2; 32]), true, BTreeMap::from([(MinerId::new([2; 32]), 600)]));
        a.z.vorbehalte = vec![vorbehalt(5, 3, 3, 400)];
        let aus = bindung_abrechnen(&mut a.z, 5, 1_000_000);
        assert!(aus.sofort.is_empty() && aus.nach_streitfrist.is_empty(), "{aus:?}");
        assert_eq!(a.z.vorbehalte[0].je_miner, vec![(MinerId::new([3; 32]), 0)]);
        let zweite = bindung_abrechnen(&mut a.z, 5, 1_000_000);
        assert!(zweite.sofort.is_empty() && zweite.nach_streitfrist.is_empty() && a.z.getrennt.gebunden.is_empty());
    }
}
