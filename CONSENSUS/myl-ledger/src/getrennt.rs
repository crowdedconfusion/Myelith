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
    /// Höchstes belegtes Glied je (Gateway, Anfrage), mit der Epoche.
    pub belegt: BTreeMap<(Address, u64), (u64, u64)>,
    /// Endgültig bestätigt je Epoche, Gateway und Pod, bis zur Verteilung.
    pub grundlage: BTreeMap<u64, BTreeMap<Address, BTreeMap<PodId, u64>>>,
    /// Der Anteil der Gateways an der Prägung je Epoche, zurückgehalten.
    pub topf: BTreeMap<u64, u64>,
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

/// Was in den Kanälen eines Gateways gesperrt ist.
fn offen_bei(state: &LedgerState, wer: &Address) -> u64 {
    state
        .sitzungen
        .values()
        .filter_map(|s| s.kanal.as_ref())
        .filter(|k| k.gateway == *wer)
        .fold(0u64, |s, k| s.saturating_add(k.gesperrt))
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
    credits_zurueck(state, inhaber, k.gesperrt, k.verfall);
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
pub fn kanal_abrechnen(
    state: &mut LedgerState,
    absender: &Address,
    sitzung: &SitzungId,
    epoche: u64,
    index: u64,
    glied: &Hash,
) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    if epoche > jetzt || epoche.saturating_add(1) < jetzt {
        return Err(TransitionError::KanalUngueltig);
    }
    let k = state.sitzungen.get(sitzung).and_then(|s| s.kanal.clone()).ok_or(TransitionError::KanalUngueltig)?;
    if k.gateway != *absender {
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
    // ⚑ Erst jetzt ist es bediente Nachfrage (Fund 184: eine Zählstelle).
    state.vtfe_epoche = state.vtfe_epoche.saturating_add(n);
    let e = state.getrennt.verbraucht.entry((*absender, epoche)).or_default().entry(*sitzung).or_insert(0);
    *e = e.saturating_add(n);
    Ok(n)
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
    k.aufloesbar_ab = Some(k.aufloesbar_ab.map_or(ab, |x| x.min(ab)));
    Ok(())
}

/// **Löst einen Kanal auf**, nach der Frist; jeder darf. Der Rest geht als
/// Credits an den Inhaber zurück, und das Budget des Kontrakts gibt ihn frei.
pub fn kanal_aufloesen(state: &mut LedgerState, sitzung: &SitzungId) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    let s = state.sitzungen.get(sitzung).ok_or(TransitionError::SitzungUnbekannt)?;
    let k = s.kanal.clone().ok_or(TransitionError::KanalUngueltig)?;
    if !k.aufloesbar(jetzt) {
        return Err(TransitionError::KanalUngueltig);
    }
    let inhaber = s.kontrakt.inhaber;
    let s = state.sitzungen.get_mut(sitzung).ok_or(TransitionError::SitzungUnbekannt)?;
    s.kanal = None;
    s.zustand.verbraucht_credits = s.zustand.verbraucht_credits.saturating_sub(k.gesperrt);
    credits_zurueck(state, &inhaber, k.gesperrt, k.verfall);
    Ok(k.gesperrt)
}

/// ⚑ **Ein Pod belegt eine Freigabe**: die unterschriebene Zusage des
/// Gateways und das höchste Glied, das er bekam. Nur ein angemeldeter
/// Miner; die Zusage gilt für die laufende oder die vorige Epoche; je
/// Anfrage zählt nur, was über dem schon Belegten liegt.
pub fn freigabe_belegen(
    state: &mut LedgerState,
    absender: &Address,
    freigabe: &Freigabe,
    index: u64,
    glied: &Hash,
) -> Result<u64, TransitionError> {
    let jetzt = state.epoch.0;
    let z = &freigabe.zusage;
    if !ist_miner(state, absender) || z.epoche.0 > jetzt || z.epoche.0.saturating_add(1) < jetzt {
        return Err(TransitionError::FreigabeUngueltig);
    }
    let g = gateway(state, &z.gateway).ok_or(TransitionError::GatewayUnbekannt)?;
    if !freigabe.pruefen(&g.schluessel) || !freigabe.glied_gilt(index, glied) {
        return Err(TransitionError::FreigabeUngueltig);
    }
    let vorher = state.getrennt.belegt.get(&(z.gateway, z.anfrage)).map_or(0, |(_, i)| *i);
    if index <= vorher {
        return Err(TransitionError::FreigabeUngueltig);
    }
    let neu = index - vorher;
    state.getrennt.belegt.insert((z.gateway, z.anfrage), (z.epoche.0, index));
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
    state.getrennt.belegt.retain(|_, (e, _)| e.saturating_add(1) >= alte);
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
        let endgueltig = b.min(v);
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
                match state.sitzungen.get_mut(sitzung).and_then(|s| s.kanal.as_mut()) {
                    Some(k) => k.gesperrt = k.gesperrt.saturating_add(r),
                    None => {
                        if let Some(inhaber) = inhaber {
                            let verfall = EpochId(state.epoch.0.saturating_add(1));
                            credits_zurueck(state, &inhaber, r, verfall);
                        }
                    }
                }
            }
        }
        if endgueltig == 0 {
            continue;
        }
        // Je Pod im Verhältnis seines Anteils an b.
        let mut grundlage: BTreeMap<PodId, u64> = BTreeMap::new();
        for (pod, x) in &je_pod {
            let anteil = ((u128::from(*x) * u128::from(endgueltig)) / u128::from(b.max(1))) as u64;
            if anteil > 0 {
                grundlage.insert(*pod, anteil);
            }
        }
        state.getrennt.grundlage.entry(y).or_default().insert(g, grundlage);
    }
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

    fn freigabe(a: &Aufbau, kette: &Hashkette, anfrage: u64, epoche: u64, pod: u8) -> Freigabe {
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
        assert_eq!(kanal_abrechnen(&mut a.z, &inhaber, &sitzung, 0, 120, &g120), Err(TransitionError::KanalUngueltig), "nur das Gateway");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 121, &g120), Err(TransitionError::KanalUngueltig), "falsches Glied");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 120, &g120), Ok(120));
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 120, &g120), Err(TransitionError::KanalUngueltig), "zweimal");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 150, &a.nutzer.glied(150).expect("Glied")), Ok(30));
        assert_eq!(a.z.vtfe_epoche, 150, "verbraucht ist Nachfrage");
        // ⛔️ Mehr als gesperrt.
        let g700 = a.nutzer.glied(700).expect("Glied");
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 700, &g700), Err(TransitionError::KanalUngueltig));

        // Schliessen, Frist, auflösen: 350 zurück.
        kanal_schliessen(&mut a.z, &inhaber, &sitzung).expect("schliessen");
        assert_eq!(kanal_aufloesen(&mut a.z, &sitzung), Err(TransitionError::KanalUngueltig), "vor der Frist");
        a.z.epoch = EpochId(1);
        assert_eq!(kanal_abrechnen(&mut a.z, &gateway, &sitzung, 1, 160, &a.nutzer.glied(160).expect("Glied")), Ok(10), "in der Frist");
        a.z.epoch = EpochId(SCHLIESSFRIST_EPOCHEN);
        assert_eq!(kanal_aufloesen(&mut a.z, &sitzung), Ok(340));
        assert_eq!(guthaben(&a.z, &inhaber), 840);
        assert!(a.z.sitzungen.get(&sitzung).and_then(|s| s.kanal.as_ref()).is_none());
        assert_eq!(a.z.sitzungen.get(&sitzung).map(|s| s.zustand.verbraucht_credits), Some(160), "Budget gibt den Rest frei");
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
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 100, &a.nutzer.glied(100).expect("Glied")).expect("abrechnen");
        let k1 = Hashkette::neu([11; 32], 200).expect("Kette");
        let k2 = Hashkette::neu([12; 32], 200).expect("Kette");
        let f1 = freigabe(&a, &k1, 1, 0, 1);
        let f2 = freigabe(&a, &k2, 2, 0, 2);
        assert_eq!(freigabe_belegen(&mut a.z, &Address::new([9; 32]), &f1, 60, &k1.glied(60).expect("Glied")), Err(TransitionError::FreigabeUngueltig), "kein Miner");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f1, 60, &k1.glied(60).expect("Glied")), Ok(60));
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f1, 60, &k1.glied(60).expect("Glied")), Err(TransitionError::FreigabeUngueltig), "doppelt");
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f2, 40, &k2.glied(40).expect("Glied")), Ok(40));
        // Epoche 1: 50 bezahlt, aber 80 bestätigt (30 ohne Zahlung).
        a.z.epoch = EpochId(1);
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 1, 150, &a.nutzer.glied(150).expect("Glied")).expect("abrechnen");
        let k3 = Hashkette::neu([13; 32], 200).expect("Kette");
        { let f = freigabe(&a, &k3, 3, 1, 1); freigabe_belegen(&mut a.z, &miner, &f, 80, &k3.glied(80).expect("Glied")).expect("belegen"); }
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
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 2, 190, &a.nutzer.glied(190).expect("Glied")).expect("abrechnen");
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
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 100, &a.nutzer.glied(100).expect("Glied")).expect("abrechnen");
        let k1 = Hashkette::neu([11; 32], 200).expect("Kette");
        let k2 = Hashkette::neu([12; 32], 200).expect("Kette");
        { let f = freigabe(&a, &k1, 1, 0, 1); freigabe_belegen(&mut a.z, &miner, &f, 60, &k1.glied(60).expect("Glied")).expect("belegen"); }
        { let f = freigabe(&a, &k2, 2, 0, 2); freigabe_belegen(&mut a.z, &miner, &f, 40, &k2.glied(40).expect("Glied")).expect("belegen"); }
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

    /// ⛔️ **Freigaben nur vom Gateway, nur für die laufende oder vorige
    /// Epoche, und Gateways nur mit ihren eigenen Schlüsseln.**
    #[test]
    fn falsche_freigaben_und_anmeldungen_gelten_nicht() {
        let mut a = aufbau();
        let miner = a.pod_miner;
        let k = Hashkette::neu([11; 32], 200).expect("Kette");
        a.z.epoch = EpochId(5);
        assert_eq!({ let f = freigabe(&a, &k, 1, 3, 1); freigabe_belegen(&mut a.z, &miner, &f, 10, &k.glied(10).expect("Glied")) }, Err(TransitionError::FreigabeUngueltig), "zu alt");
        assert_eq!({ let f = freigabe(&a, &k, 1, 6, 1); freigabe_belegen(&mut a.z, &miner, &f, 10, &k.glied(10).expect("Glied")) }, Err(TransitionError::FreigabeUngueltig), "aus der Zukunft");
        let mut f = freigabe(&a, &k, 1, 5, 1);
        f.zusage.anfrage = 2;
        assert_eq!(freigabe_belegen(&mut a.z, &miner, &f, 10, &k.glied(10).expect("Glied")), Err(TransitionError::FreigabeUngueltig), "verändert");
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
        kanal_abrechnen(&mut a.z, &gateway, &sitzung, 0, 100, &a.nutzer.glied(100).expect("Glied")).expect("abrechnen");
        a.z.epoch = EpochId(40 + crate::state::SITZUNG_NACHFRIST + 1);
        let weg = crate::transitions::sitzung_aufraeumen(&mut a.z);
        assert_eq!(weg, vec![sitzung]);
        assert_eq!(guthaben(&a.z, &inhaber), 700 + 200, "der Rest von 200 kam zurück");
    }
}
