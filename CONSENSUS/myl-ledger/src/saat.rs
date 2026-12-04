//! **Die Saat aus dem Stimmsatz** (2026-11-03): verteilte
//! Schluesselerzeugung in der Epoche davor, Schwellensignatur in der Epoche
//! selbst. Die Kryptographie steht in `myl_types::schwelle`; hier stehen die
//! Uebergaenge des Zustands.
//!
//! ⚑ **Warum:** Die Saat der Epoche kam aus dem letzten Blockhash, die der
//! Stichprobe aus einem Pruefpunktzertifikat; beides waehlt jemand, und wer
//! die Saat waehlt, waehlt, welche Segmente nachgerechnet werden. Eine
//! BLS-Schwellensignatur ist eindeutig: Jede Menge von `schwelle` gueltigen
//! Anteilen ergibt dieselbe, und vorher kennt sie keiner.
//!
//! **Der Ablauf fuer die Epoche `e`:**
//!
//! 1. **Anlegen** am Wechsel nach `e − 1` ([`runde_anlegen`]): Der Satz von
//!    `e` steht seit dem Wechsel nach `e − 2` fest. Sitze nach Einsatz
//!    (`myl_types::sitze`), nur fuer Mitglieder mit eingetragenem
//!    Verschluesselungsschluessel; deren Schluessel werden jetzt
//!    festgehalten.
//! 2. **In `e − 1`**, nach Drittelfenstern der Epoche ([`Phase`]):
//!    Austeilen ([`austeilung_aufnehmen`]), Beschweren
//!    ([`beschwerde_aufnehmen`]), Offenlegen ([`offenlegung_aufnehmen`]). Die
//!    Kette ist der Rundfunkkanal; geprueft wird bei der Aufnahme, was
//!    nicht stimmt, kommt nicht hinein.
//! 3. **Abschliessen** am Wechsel nach `e` ([`abschliessen`]): Qualifiziert
//!    ist, wer ausgeteilt und jede Beschwerde mit einem passenden Wert
//!    beantwortet hat. Tragen die Qualifizierten **mehr als ein Drittel**
//!    des Gewichts, ist unter ihnen mindestens ein ehrlicher, und der
//!    Gruppenschluessel ist die Summe ihrer Bindungen. Sonst gilt der
//!    Schluessel der Vorepoche weiter.
//! 4. **In `e` und `e + 1`**: Anteile der Signatur ueber
//!    `saatbotschaft(e)` ([`anteile_aufnehmen`]); ab der Schwelle setzt die
//!    Kette `β_e`.
//!
//! ⛔️ **Kein Rueckfall auf eine mahlbare Quelle**, sobald es einen
//! Schluessel gibt: sonst lohnte es, die Saat zu verhindern. Nur solange es
//! nie einen gab (Startphase), gilt die alte Saat.
//!
//! # ⚑ Hybride Saat (E8b, 2026-12-04)
//!
//! `β` haengt allein an BLS12-381. Faellt das Pairing (oder der diskrete
//! Logarithmus darin), berechnet ein Angreifer aus den oeffentlichen
//! Feldman-Bindungen den Gruppenschluessel und damit jedes kuenftige `β`
//! im Voraus: Zuteilung und Stichprobe waeren vorhersagbar. Deshalb kommt
//! eine zweite, von BLS unabhaengige Quelle dazu, **Festlegen und
//! Aufdecken** je Mitglied der Runde:
//!
//! 1. **Festlegen** im ersten Drittel der Epoche vor `e`
//!    ([`festlegung_aufnehmen`]): `SHA3-256(DST ‖ e ‖ Kennung ‖ r)`, als
//!    Transaktion, also mit BLS **und** ML-DSA-87 unterschrieben.
//! 2. **Aufdecken** im letzten Drittel ([`aufdeckung_aufnehmen`]): `r`, nur
//!    wenn es zur Festlegung passt.
//! 3. **Mischen** am Wechsel nach `e` ([`mischung_abschliessen`]):
//!    `SHA3-256(DST ‖ e ‖ alle Aufdeckungen, nach Kennung)`. Wer festgelegt
//!    und nicht aufgedeckt hat, ruht wie nach Inaktivitaet (sperren statt
//!    schlachten).
//! 4. Die Saat ist `SHA3-256(DST ‖ Saat(β) ‖ Mischung)` ([`hybride_saat`]).
//!
//! Solange BLS steht, ist sie wie bisher nicht waehlbar. Faellt BLS, bleibt
//! sie unvorhersagbar, solange **ein** ehrlicher Mitglied aufdeckt; ein
//! Zurueckhalten verschiebt sie um hoechstens ein Bit je Zurueckhaltendem und
//! kostet ihn seinen Platz.

use borsh::{BorshDeserialize, BorshSerialize};
use myl_types::anteilchiffre::{Anteilchiffre, Verschluesselungsschluessel};
use myl_types::bls::{BlsPublicKey, BlsSignature};
use myl_types::schwelle::{self, Bindung, Kenntnisnachweis};
use myl_types::skalar::Skalar;
use myl_types::{sitze, MinerId};

use crate::state::LedgerState;

/// Domaene des Kontexts einer Austeilung.
const DST_KONTEXT: &[u8] = b"myl-dkg-kontext-v1";

/// Domaene der Epochensaat aus `β`.
const DST_EPOCHENSAAT: &[u8] = b"myl-epochensaat-aus-beta-v1";

/// Domaene einer Festlegung (E8b).
pub const DST_FESTLEGUNG: &[u8] = b"myl-saat-festlegung-v1";

/// Domaene der Mischung der Aufdeckungen (E8b).
const DST_MISCHUNG: &[u8] = b"myl-saat-mischung-v1";

/// Domaene der hybriden Saat (E8b).
const DST_HYBRID: &[u8] = b"myl-saat-hybrid-v1";

/// Ein Mitglied der Runde.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Saatmitglied {
    /// Kennung.
    pub miner: MinerId,
    /// Gewicht (Einsatz) im Satz.
    pub gewicht: u64,
    /// Der beim Anlegen festgehaltene Schluessel; ohne ihn keine Sitze.
    pub schluessel: Option<Verschluesselungsschluessel>,
    /// Die erste Sitznummer.
    pub erste_nummer: u64,
    /// Wie viele Sitze.
    pub sitze: u64,
}

/// Der Schluessel einer Epoche, nach dem Abschluss.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Saatschluessel {
    /// Aus der Runde welcher Epoche er stammt (bei einem Rueckfall eine
    /// fruehere); dort liegen Austeilungen und Offenlegungen.
    pub aus_epoche: u64,
    /// Der Gruppenschluessel.
    pub gruppe: BlsPublicKey,
    /// Anteile je Signatur.
    pub schwelle: u64,
    /// Die oeffentlichen Anteile, Sitz `n` an Stelle `n − 1`.
    pub oeffentliche_anteile: Vec<BlsPublicKey>,
    /// Inhaber: Kennung, erste Nummer, Zahl der Sitze.
    pub inhaber: Vec<(MinerId, u64, u64)>,
    /// Die qualifizierten Austeiler, geordnet.
    pub qualifiziert: Vec<MinerId>,
}

impl Saatschluessel {
    /// Wem die Sitznummer gehoert.
    pub fn inhaber_von(&self, nummer: u64) -> Option<MinerId> {
        self.inhaber.iter().find(|(_, erste, n)| nummer >= *erste && nummer < erste + n).map(|(m, _, _)| *m)
    }

    /// Die Sitznummern eines Mitglieds.
    pub fn nummern_von(&self, wer: &MinerId) -> std::ops::Range<u64> {
        self.inhaber.iter().find(|(m, _, _)| m == wer).map(|(_, e, n)| *e..e + n).unwrap_or(0..0)
    }
}

/// Die Runde fuer eine Epoche.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Saatrunde {
    /// Die Mitglieder in der Ordnung des Satzes.
    pub mitglieder: Vec<Saatmitglied>,
    /// Das Gesamtgewicht des Satzes, mit den Mitgliedern ohne Schluessel.
    pub gesamtgewicht: u64,
    /// Anteile je Signatur.
    pub schwelle: u64,
    /// Vergebene Sitze.
    pub gesamt_sitze: u64,
    /// Beschwerden: Austeiler und Sitznummer, geordnet.
    pub beschwerden: Vec<(MinerId, u64)>,
    /// Offengelegte Werte: Austeiler, Sitznummer, Wert.
    pub offenlegungen: Vec<(MinerId, u64, [u8; 32])>,
    /// Nach dem Abschluss: der Schluessel dieser Epoche.
    pub schluessel: Option<Saatschluessel>,
    /// Gepruefte Signaturanteile fuer `β`, nach Nummer.
    pub anteile: Vec<(u64, BlsSignature)>,
    /// `β` dieser Epoche, sobald gesetzt.
    pub beta: Option<BlsSignature>,
    /// ⚑ Festlegungen (E8b): Kennung und `SHA3-256(DST ‖ e ‖ Kennung ‖ r)`,
    /// nach Kennung geordnet. Angehaengt.
    pub festlegungen: Vec<(MinerId, [u8; 32])>,
    /// ⚑ Aufdeckungen (E8b): Kennung und `r`, nach Kennung geordnet.
    pub aufdeckungen: Vec<(MinerId, [u8; 32])>,
    /// ⚑ Die Mischung der Aufdeckungen, am Wechsel nach `e` gesetzt (E8b).
    pub mischung: Option<[u8; 32]>,
}

impl Saatrunde {
    fn mitglied(&self, wer: &MinerId) -> Option<&Saatmitglied> {
        self.mitglieder.iter().find(|m| m.miner == *wer)
    }

    /// Wem die Sitznummer in der Runde gehoert.
    pub fn inhaber_von(&self, nummer: u64) -> Option<&Saatmitglied> {
        self.mitglieder.iter().find(|m| m.sitze > 0 && nummer >= m.erste_nummer && nummer < m.erste_nummer + m.sitze)
    }
}

/// Eine Austeilung, wie sie in der Kette steht.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Austeilung {
    /// Feldman-Bindungen.
    pub bindung: Bindung,
    /// Kenntnisnachweis zu `bindung.punkte[0]`.
    pub nachweis: Kenntnisnachweis,
    /// Je Sitz eine Chiffre, Sitz `n` an Stelle `n − 1`.
    pub chiffren: Vec<Anteilchiffre>,
}

/// Das Fenster innerhalb der Epoche vor der Zielepoche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Erstes Drittel.
    Austeilen,
    /// Zweites Drittel.
    Beschweren,
    /// Letztes Drittel (Offenlegen geht schon ab dem zweiten).
    Offenlegen,
}

/// Die Phase zu einem Versatz innerhalb der Epoche.
pub fn phase(versatz: u64, bloecke_je_epoche: u64) -> Phase {
    if versatz.saturating_mul(3) < bloecke_je_epoche {
        Phase::Austeilen
    } else if versatz.saturating_mul(3) < bloecke_je_epoche.saturating_mul(2) {
        Phase::Beschweren
    } else {
        Phase::Offenlegen
    }
}

/// Der Kontext der Austeilung von `austeiler` fuer die Epoche `e` auf dem
/// Netz `netz`: Polynom, Kenntnisnachweis und Chiffren sind daran gebunden.
pub fn kontext(netz: &[u8; 32], e: u64, austeiler: &MinerId) -> Vec<u8> {
    let mut k = Vec::with_capacity(DST_KONTEXT.len() + 32 + 8 + 32);
    k.extend_from_slice(DST_KONTEXT);
    k.extend_from_slice(netz);
    k.extend_from_slice(&e.to_le_bytes());
    k.extend_from_slice(austeiler.as_bytes());
    k
}

/// Domaene des Abdrucks einer Runde.
const DST_RUNDENABDRUCK: &[u8] = b"myl-dkg-rundenabdruck-v1";

/// **Der Abdruck einer Runde**: Mitglieder mit Gewicht, Schluessel und
/// Sitznummern, Gesamtgewicht, Schwelle und Zahl der Sitze. Alles, was beim
/// Anlegen feststeht; Beschwerden, Offenlegungen und Anteile gehoeren nicht
/// dazu.
pub fn rundenabdruck(runde: &Saatrunde) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(DST_RUNDENABDRUCK);
    h.update(borsh::to_vec(&runde.mitglieder).expect("borsh schreibt in einen Vec"));
    h.update(runde.gesamtgewicht.to_le_bytes());
    h.update(runde.schwelle.to_le_bytes());
    h.update(runde.gesamt_sitze.to_le_bytes());
    h.finalize().into()
}

/// **Der Kontext, aus dem ein Austeiler sein Polynom ableitet**: der
/// oeffentliche [`kontext`] und der [`rundenabdruck`].
///
/// ⛔️ **Fund A51 (2026-11-18): nicht der oeffentliche Kontext allein.** Der
/// nennt Netz, Epoche und Austeiler, aber nicht, wem welche Sitznummer
/// gehoert. Nach einem Zweigwechsel teilte ein ehrlicher Knoten dasselbe
/// Polynom noch einmal aus, an die Nummern des anderen Zweigs. Laesst ein
/// Erzeuger auf einem Zweig die Schluesseleintragung eines Mitglieds weg,
/// rutschen alle Nummern dahinter; ein Angreifer bekommt dann auf jedem Zweig
/// Werte an anderen Nummern desselben Polynoms und kann aus beiden zusammen
/// das Geheimnis des Austeilers bilden, schon mit rund einem Viertel der
/// Sitze statt der Haelfte (Probe `zwei_zweige_geben_keine_punkte_dazu`).
/// Dieselbe Regel wie bei einer deterministischen Nonce (RFC 6979, 3.2):
/// Die Ableitung bindet alles, woran die Ausgabe haengt. Eine andere Runde
/// ergibt ein unabhaengiges Polynom; dieselbe nach einem Neustart dasselbe.
pub fn ableitungskontext(netz: &[u8; 32], e: u64, austeiler: &MinerId, runde: &Saatrunde) -> Vec<u8> {
    let mut k = kontext(netz, e, austeiler);
    k.extend_from_slice(&rundenabdruck(runde));
    k
}

/// **Anlegen** der Runde fuer `e` aus dem Satz von `e`. Ohne Satz, ohne
/// Sitze oder mit weniger Sitzen als der Schwelle keine Runde.
pub fn runde_anlegen(state: &mut LedgerState, e: u64) {
    if state.saatrunden.contains_key(&e) {
        return;
    }
    let Some(satz) = crate::stimmsatz::satz_der_epoche(state, e).cloned() else { return };
    let gewichte: Vec<u64> = satz.iter().map(|(_, _, w)| *w).collect();
    let Some(vergabe) = sitze::vergeben(&gewichte) else { return };
    let mut naechste = 1u64;
    let mut mitglieder = Vec::with_capacity(satz.len());
    for ((miner, _, gewicht), s) in satz.iter().zip(&vergabe.sitze) {
        let schluessel = state.verschluesselung.get(miner).copied();
        // Ohne Schluessel kann niemand ihm einen Wert schicken: keine Sitze,
        // aber sein Gewicht zaehlt im Ganzen mit.
        let sitze = if schluessel.is_some() { *s } else { 0 };
        mitglieder.push(Saatmitglied { miner: *miner, gewicht: *gewicht, schluessel, erste_nummer: naechste, sitze });
        naechste += sitze;
    }
    let gesamt_sitze = naechste - 1;
    if gesamt_sitze < vergabe.schwelle {
        return;
    }
    state.saatrunden.insert(
        e,
        Saatrunde {
            mitglieder,
            gesamtgewicht: crate::stimmsatz::gewicht(&satz),
            schwelle: vergabe.schwelle,
            gesamt_sitze,
            beschwerden: Vec::new(),
            offenlegungen: Vec::new(),
            schluessel: None,
            anteile: Vec::new(),
            beta: None,
            festlegungen: Vec::new(),
            aufdeckungen: Vec::new(),
            mischung: None,
        },
    );
}

/// **Eine Austeilung aufnehmen.** Nur in der Phase `Austeilen` der Epoche
/// vor `e`, je Mitglied einmal, mit passender Laenge und gueltiger Bindung
/// samt Kenntnisnachweis.
pub fn austeilung_aufnehmen(
    state: &mut LedgerState,
    netz: &[u8; 32],
    e: u64,
    austeiler: &MinerId,
    austeilung: Austeilung,
    p: Phase,
) -> Result<(), &'static str> {
    if p != Phase::Austeilen {
        return Err("nicht im Fenster");
    }
    let runde = state.saatrunden.get(&e).ok_or("keine Runde")?;
    if runde.schluessel.is_some() {
        return Err("abgeschlossen");
    }
    if runde.mitglied(austeiler).is_none() {
        return Err("kein Mitglied");
    }
    if state.austeilungen.contains_key(&(e, *austeiler)) {
        return Err("schon ausgeteilt");
    }
    if austeilung.chiffren.len() as u64 != runde.gesamt_sitze {
        return Err("falsche Zahl der Chiffren");
    }
    if !schwelle::bindung_pruefen(&austeilung.bindung, runde.schwelle, &kontext(netz, e, austeiler), &austeilung.nachweis) {
        return Err("Bindung oder Nachweis ungueltig");
    }
    state.austeilungen.insert((e, *austeiler), austeilung);
    Ok(())
}

/// **Eine Beschwerde aufnehmen**: Der Inhaber von Sitz `nummer` findet bei
/// `austeiler` keinen passenden Wert. Nur in der Phase `Beschweren`, je
/// (Austeiler, Sitz) einmal. Begruendet wird nicht: Der Austeiler legt den
/// Wert offen, und dann sieht jeder, wer recht hatte.
pub fn beschwerde_aufnehmen(
    state: &mut LedgerState,
    e: u64,
    klaeger: &MinerId,
    austeiler: &MinerId,
    nummer: u64,
    p: Phase,
) -> Result<(), &'static str> {
    if p != Phase::Beschweren {
        return Err("nicht im Fenster");
    }
    if !state.austeilungen.contains_key(&(e, *austeiler)) {
        return Err("keine Austeilung");
    }
    let runde = state.saatrunden.get_mut(&e).ok_or("keine Runde")?;
    if runde.schluessel.is_some() {
        return Err("abgeschlossen");
    }
    if runde.inhaber_von(nummer).map(|m| m.miner) != Some(*klaeger) {
        return Err("nicht sein Sitz");
    }
    match runde.beschwerden.binary_search(&(*austeiler, nummer)) {
        Ok(_) => Err("schon beschwert"),
        Err(i) => {
            runde.beschwerden.insert(i, (*austeiler, nummer));
            Ok(())
        }
    }
}

/// **Einen Wert offenlegen**, auf eine Beschwerde hin. Ab der Phase
/// `Beschweren` bis zum Ende der Epoche; nur ein Wert, der zur Bindung
/// passt, kommt hinein.
pub fn offenlegung_aufnehmen(
    state: &mut LedgerState,
    e: u64,
    austeiler: &MinerId,
    nummer: u64,
    wert: [u8; 32],
    p: Phase,
) -> Result<(), &'static str> {
    if p == Phase::Austeilen {
        return Err("nicht im Fenster");
    }
    let bindung = state.austeilungen.get(&(e, *austeiler)).ok_or("keine Austeilung")?.bindung.clone();
    let runde = state.saatrunden.get_mut(&e).ok_or("keine Runde")?;
    if runde.schluessel.is_some() {
        return Err("abgeschlossen");
    }
    if runde.beschwerden.binary_search(&(*austeiler, nummer)).is_err() {
        return Err("keine Beschwerde");
    }
    if runde.offenlegungen.iter().any(|(a, n, _)| a == austeiler && *n == nummer) {
        return Err("schon offengelegt");
    }
    let skalar = Skalar::aus_bytes_be(&wert).ok_or("keine Zahl")?;
    if !schwelle::anteil_pruefen(&bindung, nummer, &skalar) {
        return Err("passt nicht zur Bindung");
    }
    runde.offenlegungen.push((*austeiler, nummer, wert));
    Ok(())
}

/// Ob ein Austeiler qualifiziert ist: ausgeteilt, und jede Beschwerde gegen
/// ihn beantwortet.
fn qualifiziert(state: &LedgerState, runde: &Saatrunde, e: u64, wer: &MinerId) -> bool {
    state.austeilungen.contains_key(&(e, *wer))
        && runde
            .beschwerden
            .iter()
            .filter(|(a, _)| a == wer)
            .all(|(a, n)| runde.offenlegungen.iter().any(|(b, m, _)| b == a && m == n))
}

/// **Abschliessen** am Wechsel nach `e`. Gibt zurueck, ob ein neuer
/// Schluessel entstand.
pub fn abschliessen(state: &mut LedgerState, e: u64) -> bool {
    let neu = state.saatrunden.get(&e).filter(|r| r.schluessel.is_none()).and_then(|runde| {
        let qualifizierte: Vec<&Saatmitglied> =
            runde.mitglieder.iter().filter(|m| qualifiziert(state, runde, e, &m.miner)).collect();
        let gewicht: u128 = qualifizierte.iter().map(|m| u128::from(m.gewicht)).sum();
        // ⛔️ Mehr als ein Drittel: sonst koennten es lauter Angreifer sein.
        if 3 * gewicht <= u128::from(runde.gesamtgewicht) {
            return None;
        }
        let bindungen: Vec<Bindung> =
            qualifizierte.iter().filter_map(|m| state.austeilungen.get(&(e, m.miner)).map(|a| a.bindung.clone())).collect();
        let summe = schwelle::bindungen_summieren(&bindungen)?;
        let gruppe = schwelle::gruppenschluessel(&summe)?;
        let oeffentliche_anteile: Vec<BlsPublicKey> =
            (1..=runde.gesamt_sitze).map(|n| schwelle::oeffentlicher_anteil(&summe, n)).collect::<Option<_>>()?;
        Some(Saatschluessel {
            aus_epoche: e,
            gruppe,
            schwelle: runde.schwelle,
            oeffentliche_anteile,
            inhaber: runde.mitglieder.iter().filter(|m| m.sitze > 0).map(|m| (m.miner, m.erste_nummer, m.sitze)).collect(),
            qualifiziert: qualifizierte.iter().map(|m| m.miner).collect(),
        })
    });
    let entstanden = neu.is_some();
    // Sonst gilt der Schluessel der Vorepoche weiter, wenn es einen gibt.
    let schluessel = neu.or_else(|| {
        e.checked_sub(1).and_then(|v| state.saatrunden.get(&v)).and_then(|r| r.schluessel.clone())
    });
    if let Some(s) = schluessel {
        match state.saatrunden.get_mut(&e) {
            Some(r) => r.schluessel = Some(s),
            None => {
                state.saatrunden.insert(
                    e,
                    Saatrunde {
                        mitglieder: Vec::new(),
                        gesamtgewicht: 0,
                        schwelle: s.schwelle,
                        gesamt_sitze: 0,
                        beschwerden: Vec::new(),
                        offenlegungen: Vec::new(),
                        schluessel: Some(s),
                        anteile: Vec::new(),
                        beta: None,
                        festlegungen: Vec::new(),
                        aufdeckungen: Vec::new(),
                        mischung: None,
                    },
                );
            }
        }
    }
    entstanden
}

/// ⚑ **Die Festlegung zu einem Wert** (E8b): `SHA3-256(DST ‖ u64_le(e) ‖
/// Kennung ‖ r)`. Epoche und Kennung stehen darin, damit niemand eine fremde
/// oder alte Festlegung als eigene ausgibt.
pub fn festlegung_aus(e: u64, wer: &MinerId, wert: &[u8; 32]) -> [u8; 32] {
    use sha3::Digest;
    let mut h = sha3::Sha3_256::new();
    h.update(DST_FESTLEGUNG);
    h.update(e.to_le_bytes());
    h.update(wer.as_bytes());
    h.update(wert);
    h.finalize().into()
}

/// **Eine Festlegung aufnehmen** (E8b): nur in der Phase `Austeilen` der
/// Epoche vor `e`, nur von einem Mitglied der Runde, je Mitglied einmal.
pub fn festlegung_aufnehmen(state: &mut LedgerState, e: u64, wer: &MinerId, festlegung: [u8; 32], p: Phase) -> Result<(), &'static str> {
    if p != Phase::Austeilen {
        return Err("nicht im Fenster");
    }
    let runde = state.saatrunden.get_mut(&e).ok_or("keine Runde")?;
    if runde.mischung.is_some() {
        return Err("abgeschlossen");
    }
    if runde.mitglied(wer).is_none() {
        return Err("kein Mitglied");
    }
    match runde.festlegungen.binary_search_by_key(wer, |(m, _)| *m) {
        Ok(_) => Err("schon festgelegt"),
        Err(i) => {
            runde.festlegungen.insert(i, (*wer, festlegung));
            Ok(())
        }
    }
}

/// **Eine Aufdeckung aufnehmen** (E8b): nur in der Phase `Offenlegen` der
/// Epoche vor `e`, nur zu einer eigenen Festlegung und nur ein Wert, der zu
/// ihr passt; je Mitglied einmal.
pub fn aufdeckung_aufnehmen(state: &mut LedgerState, e: u64, wer: &MinerId, wert: [u8; 32], p: Phase) -> Result<(), &'static str> {
    if p != Phase::Offenlegen {
        return Err("nicht im Fenster");
    }
    let runde = state.saatrunden.get_mut(&e).ok_or("keine Runde")?;
    if runde.mischung.is_some() {
        return Err("abgeschlossen");
    }
    let Ok(i) = runde.festlegungen.binary_search_by_key(wer, |(m, _)| *m) else {
        return Err("keine Festlegung");
    };
    if runde.festlegungen[i].1 != festlegung_aus(e, wer, &wert) {
        return Err("passt nicht zur Festlegung");
    }
    match runde.aufdeckungen.binary_search_by_key(wer, |(m, _)| *m) {
        Ok(_) => Err("schon aufgedeckt"),
        Err(j) => {
            runde.aufdeckungen.insert(j, (*wer, wert));
            Ok(())
        }
    }
}

/// ⚑ **Die Mischung abschliessen** am Wechsel nach `e` (E8b), vor
/// [`abschliessen`]: `SHA3-256(DST ‖ u64_le(e) ‖ borsh(Aufdeckungen))`. Wer
/// festgelegt und nicht aufgedeckt hat, ruht wie nach Inaktivitaet
/// (`stimmsatz::Mitwirkung::ruht`, mit wachsender Wartezeit). Ohne Runde
/// geschieht nichts. Gibt die Saeumigen zurueck.
pub fn mischung_abschliessen(state: &mut LedgerState, e: u64) -> Vec<MinerId> {
    use sha3::Digest;
    let Some(runde) = state.saatrunden.get_mut(&e) else { return Vec::new() };
    if runde.mischung.is_some() {
        return Vec::new();
    }
    let mut h = sha3::Sha3_256::new();
    h.update(DST_MISCHUNG);
    h.update(e.to_le_bytes());
    h.update(borsh::to_vec(&runde.aufdeckungen).expect("in einen Vec"));
    runde.mischung = Some(h.finalize().into());
    let saeumig: Vec<MinerId> = runde
        .festlegungen
        .iter()
        .filter(|(m, _)| runde.aufdeckungen.binary_search_by_key(m, |(a, _)| *a).is_err())
        .map(|(m, _)| *m)
        .collect();
    for m in &saeumig {
        if state.miner.contains_key(m) {
            let w = state.mitwirkung.entry(*m).or_default();
            if !w.ruht {
                w.ruht = true;
                w.ruhepausen = w.ruhepausen.saturating_add(1);
            }
        }
    }
    saeumig
}

/// Die Mischung der Epoche `e`, wenn sie abgeschlossen ist.
pub fn mischung_der_epoche(state: &LedgerState, e: u64) -> Option<[u8; 32]> {
    state.saatrunden.get(&e).and_then(|r| r.mischung)
}

/// ⚑ **Die hybride Saat** (E8b): `SHA3-256(DST ‖ Saat(β) ‖ Mischung)`. Ohne
/// Mischung (keine Runde, Startphase) stehen 32 Nullbytes an ihrer Stelle;
/// die Saat ist dann so stark wie `β` allein, wie bisher.
pub fn hybride_saat(beta: &BlsSignature, mischung: Option<[u8; 32]>) -> [u8; 32] {
    use sha3::Digest;
    let mut h = sha3::Sha3_256::new();
    h.update(DST_HYBRID);
    h.update(schwelle::saat_aus_signatur(beta));
    h.update(mischung.unwrap_or([0; 32]));
    h.finalize().into()
}

/// Der Schluessel, unter dem `β_e` entsteht, wenn es einen gibt.
pub fn schluessel_der_epoche(state: &LedgerState, e: u64) -> Option<&Saatschluessel> {
    state.saatrunden.get(&e).and_then(|r| r.schluessel.as_ref())
}

/// **Signaturanteile aufnehmen** fuer `β_e`, in der Epoche `e` und der
/// folgenden. Jeder Anteil muss zu einem Sitz des Absenders gehoeren und
/// gegen dessen oeffentlichen Anteil bestehen; ein ungueltiger verwirft die
/// ganze Anweisung. Gibt `β_e` zurueck, wenn es mit dieser Anweisung
/// entstand.
pub fn anteile_aufnehmen(
    state: &mut LedgerState,
    e: u64,
    absender: &MinerId,
    teile: &[(u64, BlsSignature)],
    jetzt: u64,
) -> Result<Option<BlsSignature>, &'static str> {
    if e > jetzt || e.saturating_add(1) < jetzt {
        return Err("nicht im Fenster");
    }
    let runde = state.saatrunden.get_mut(&e).ok_or("keine Runde")?;
    if runde.beta.is_some() {
        return Err("schon gesetzt");
    }
    let schluessel = runde.schluessel.as_ref().ok_or("kein Schluessel")?;
    let botschaft = schwelle::saatbotschaft(e);
    let mut neu = Vec::with_capacity(teile.len());
    for (n, sig) in teile {
        if schluessel.inhaber_von(*n) != Some(*absender) {
            return Err("nicht sein Sitz");
        }
        if runde.anteile.iter().any(|(m, _)| m == n) || neu.iter().any(|(m, _): &(u64, BlsSignature)| m == n) {
            continue;
        }
        let pk = schluessel.oeffentliche_anteile.get((*n - 1) as usize).ok_or("keine Nummer")?;
        if !pk.verify(&botschaft, sig) {
            return Err("Anteil ungueltig");
        }
        neu.push((*n, *sig));
    }
    runde.anteile.extend(neu);
    runde.anteile.sort_by_key(|(n, _)| *n);
    if (runde.anteile.len() as u64) < schluessel.schwelle {
        return Ok(None);
    }
    let beta = schwelle::zusammensetzen(&runde.anteile, schluessel.schwelle).ok_or("nicht zusammensetzbar")?;
    // Jeder Anteil ist geprueft, also muss die Summe gelten; tut sie es
    // nicht, ist das ein Fehler hier und keine Saat.
    if !schluessel.gruppe.verify(&botschaft, &beta) {
        return Err("Summe ungueltig");
    }
    runde.beta = Some(beta);
    runde.anteile.clear();
    Ok(Some(beta))
}

/// Die Saat aus `β_e`, wenn es gesetzt ist.
pub fn beta_der_epoche(state: &LedgerState, e: u64) -> Option<BlsSignature> {
    state.saatrunden.get(&e).and_then(|r| r.beta)
}

/// Die Epochensaat der uebernaechsten Zuteilung aus `β` und der Mischung
/// (E8b, [`hybride_saat`]).
pub fn epochensaat_aus(beta: &BlsSignature, mischung: Option<[u8; 32]>) -> myl_types::Hash {
    let s = hybride_saat(beta, mischung);
    let mut b = Vec::with_capacity(DST_EPOCHENSAAT.len() + 32);
    b.extend_from_slice(DST_EPOCHENSAAT);
    b.extend_from_slice(&s);
    myl_types::Hash::sha256(&b)
}

/// **Aufraeumen** am Wechsel nach `jetzt`: Runden ab `jetzt − 2` bleiben,
/// dazu jede, aus der ein noch geltender Schluessel stammt; Austeilungen
/// nur, solange ihre Runde bleibt.
pub fn aufraeumen(state: &mut LedgerState, jetzt: u64) {
    let quellen: Vec<u64> = state
        .saatrunden
        .range(jetzt.saturating_sub(2)..)
        .filter_map(|(_, r)| r.schluessel.as_ref().map(|s| s.aus_epoche))
        .collect();
    state.saatrunden.retain(|e, _| e.saturating_add(2) >= jetzt || quellen.contains(e));
    let bleiben: Vec<u64> = state.saatrunden.keys().copied().collect();
    state.austeilungen.retain(|(e, _), _| bleiben.contains(e));
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_types::anteilchiffre::{self, Entschluesselungsschluessel};
    use myl_types::schwelle::Polynom;

    const NETZ: [u8; 32] = [7; 32];

    fn m(i: u8) -> MinerId {
        MinerId::new([i; 32])
    }

    fn entschluessel(i: u8) -> Entschluesselungsschluessel {
        Entschluesselungsschluessel::ableiten(&[i; 32]).expect("Schluessel")
    }

    /// Ein Zustand mit einem Satz fuer Epoche 5 aus vier Mitgliedern, alle mit
    /// Schluessel, und der angelegten Runde.
    fn zustand(gewichte: &[u64]) -> LedgerState {
        let mut s = LedgerState::genesis(1);
        let satz: crate::stimmsatz::Satz = gewichte
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let pk = myl_types::bls::BlsSecretKey::key_gen(&[i as u8 + 1; 32]).unwrap().public_key().unwrap();
                (m(i as u8 + 1), myl_types::pq::Doppelschluessel { bls: pk, pq: myl_types::pq::MlDsaSchluessel::probe(i as u8 + 1) }, *w)
            })
            .collect();
        for (miner, _, _) in &satz {
            s.verschluesselung.insert(*miner, entschluessel(miner.as_bytes()[0]).oeffentlich());
        }
        s.stimmsaetze.insert(5, satz);
        runde_anlegen(&mut s, 5);
        s
    }

    fn austeilung(s: &LedgerState, wer: u8) -> (Polynom, Austeilung) {
        let runde = s.saatrunden.get(&5).unwrap();
        let k = kontext(&NETZ, 5, &m(wer));
        let p = Polynom::ableiten(&[wer; 32], &k, runde.schwelle).unwrap();
        let mut chiffren = Vec::new();
        for n in 1..=runde.gesamt_sitze {
            let inhaber = runde.inhaber_von(n).unwrap();
            chiffren.push(anteilchiffre::verschluesseln(&inhaber.schluessel.unwrap(), &p.anteil(n), &k, n, &[wer; 32]).unwrap());
        }
        let a = Austeilung { bindung: p.bindung(), nachweis: p.kenntnisnachweis(&k), chiffren };
        (p, a)
    }

    /// Der eigene Anteil eines Mitglieds: Summe ueber die Qualifizierten,
    /// offengelegt oder entschluesselt, wie ein Knoten ihn bildet.
    fn eigener_anteil(s: &LedgerState, wer: u8, n: u64) -> Skalar {
        let sk = s.saatrunden.get(&5).unwrap().schluessel.clone().unwrap();
        let runde = s.saatrunden.get(&5).unwrap();
        let werte: Vec<Skalar> = sk
            .qualifiziert
            .iter()
            .map(|a| {
                if let Some((_, _, w)) = runde.offenlegungen.iter().find(|(b, x, _)| b == a && *x == n) {
                    return Skalar::aus_bytes_be(w).unwrap();
                }
                let au = s.austeilungen.get(&(5, *a)).unwrap();
                entschluessel(wer).entschluesseln(&au.chiffren[(n - 1) as usize], &kontext(&NETZ, 5, a), n).unwrap()
            })
            .collect();
        schwelle::anteile_summieren(&werte)
    }

    #[test]
    fn eine_runde_ergibt_eine_saat() {
        let mut s = zustand(&[10, 10, 10, 10]);
        for wer in 1..=4u8 {
            let (_, a) = austeilung(&s, wer);
            austeilung_aufnehmen(&mut s, &NETZ, 5, &m(wer), a, Phase::Austeilen).unwrap();
        }
        assert!(abschliessen(&mut s, 5));
        let sk = schluessel_der_epoche(&s, 5).unwrap().clone();
        assert_eq!(sk.qualifiziert.len(), 4);
        let botschaft = schwelle::saatbotschaft(5);
        // Zwei Mitglieder genuegen (Schwelle 2 bei vier gleichen).
        let mut beta = None;
        for wer in [3u8, 1] {
            let teile: Vec<(u64, BlsSignature)> = sk
                .nummern_von(&m(wer))
                .map(|n| (n, schwelle::anteil_signieren(&eigener_anteil(&s, wer, n), &botschaft).unwrap()))
                .collect();
            beta = anteile_aufnehmen(&mut s, 5, &m(wer), &teile, 5).unwrap();
        }
        let beta = beta.expect("gesetzt");
        assert!(sk.gruppe.verify(&botschaft, &beta));
        assert_eq!(beta_der_epoche(&s, 5), Some(beta));
        // Danach nimmt die Runde nichts mehr.
        assert_eq!(anteile_aufnehmen(&mut s, 5, &m(2), &[], 5), Err("schon gesetzt"));
    }

    #[test]
    fn fenster_mitgliedschaft_und_doppelte_werden_abgewiesen() {
        let mut s = zustand(&[10, 10, 10, 10]);
        let (_, a) = austeilung(&s, 1);
        assert_eq!(austeilung_aufnehmen(&mut s, &NETZ, 5, &m(1), a.clone(), Phase::Beschweren), Err("nicht im Fenster"));
        assert_eq!(austeilung_aufnehmen(&mut s, &NETZ, 5, &m(9), a.clone(), Phase::Austeilen), Err("kein Mitglied"));
        // Die Austeilung von 1 unter dem Namen von 2: Kontext passt nicht.
        assert_eq!(austeilung_aufnehmen(&mut s, &NETZ, 5, &m(2), a.clone(), Phase::Austeilen), Err("Bindung oder Nachweis ungueltig"));
        let mut kurz = a.clone();
        kurz.chiffren.pop();
        assert_eq!(austeilung_aufnehmen(&mut s, &NETZ, 5, &m(1), kurz, Phase::Austeilen), Err("falsche Zahl der Chiffren"));
        austeilung_aufnehmen(&mut s, &NETZ, 5, &m(1), a.clone(), Phase::Austeilen).unwrap();
        assert_eq!(austeilung_aufnehmen(&mut s, &NETZ, 5, &m(1), a, Phase::Austeilen), Err("schon ausgeteilt"));
        // Ein anderes Netz, ein anderer Kontext.
        let (_, b) = austeilung(&s, 2);
        assert!(austeilung_aufnehmen(&mut s, &[8; 32], 5, &m(2), b, Phase::Austeilen).is_err());
    }

    /// ⚑ Ein Austeiler, der einem Sitz Muell schickt und auf die Beschwerde
    /// schweigt, faellt heraus; der Rest traegt die Saat.
    #[test]
    fn wer_auf_eine_beschwerde_schweigt_faellt_heraus() {
        let mut s = zustand(&[10, 10, 10, 10]);
        for wer in 1..=4u8 {
            let (_, mut a) = austeilung(&s, wer);
            if wer == 4 {
                a.chiffren[0].c = [0x11; 32];
            }
            austeilung_aufnehmen(&mut s, &NETZ, 5, &m(wer), a, Phase::Austeilen).unwrap();
        }
        // Sitz 1 gehoert Mitglied 1.
        assert_eq!(beschwerde_aufnehmen(&mut s, 5, &m(2), &m(4), 1, Phase::Beschweren), Err("nicht sein Sitz"));
        assert_eq!(beschwerde_aufnehmen(&mut s, 5, &m(1), &m(4), 1, Phase::Austeilen), Err("nicht im Fenster"));
        beschwerde_aufnehmen(&mut s, 5, &m(1), &m(4), 1, Phase::Beschweren).unwrap();
        assert_eq!(beschwerde_aufnehmen(&mut s, 5, &m(1), &m(4), 1, Phase::Beschweren), Err("schon beschwert"));
        // Ein falscher Wert kommt nicht hinein.
        assert_eq!(offenlegung_aufnehmen(&mut s, 5, &m(4), 1, [0xff; 32], Phase::Offenlegen), Err("keine Zahl"));
        assert_eq!(
            offenlegung_aufnehmen(&mut s, 5, &m(4), 1, Skalar::aus_u64(3).als_bytes_be(), Phase::Offenlegen),
            Err("passt nicht zur Bindung")
        );
        assert!(abschliessen(&mut s, 5));
        let sk = schluessel_der_epoche(&s, 5).unwrap();
        assert_eq!(sk.qualifiziert, vec![m(1), m(2), m(3)]);
    }

    /// Wer beantwortet, bleibt drin, und der offengelegte Wert zaehlt.
    #[test]
    fn eine_beantwortete_beschwerde_schadet_nicht() {
        let mut s = zustand(&[10, 10, 10, 10]);
        let mut polynom4 = None;
        for wer in 1..=4u8 {
            let (p, mut a) = austeilung(&s, wer);
            if wer == 4 {
                a.chiffren[0].c = [0x11; 32];
                polynom4 = Some(p);
            }
            austeilung_aufnehmen(&mut s, &NETZ, 5, &m(wer), a, Phase::Austeilen).unwrap();
        }
        beschwerde_aufnehmen(&mut s, 5, &m(1), &m(4), 1, Phase::Beschweren).unwrap();
        offenlegung_aufnehmen(&mut s, 5, &m(4), 1, polynom4.unwrap().anteil(1).als_bytes_be(), Phase::Offenlegen).unwrap();
        assert!(abschliessen(&mut s, 5));
        let sk = schluessel_der_epoche(&s, 5).unwrap().clone();
        assert_eq!(sk.qualifiziert.len(), 4);
        // Mitglied 1 rechnet mit dem offengelegten Wert und signiert gueltig.
        let botschaft = schwelle::saatbotschaft(5);
        let sig = schwelle::anteil_signieren(&eigener_anteil(&s, 1, 1), &botschaft).unwrap();
        assert!(sk.oeffentliche_anteile[0].verify(&botschaft, &sig));
    }

    /// ⛔️ Ein Drittel oder weniger qualifiziert: kein neuer Schluessel, der
    /// alte gilt weiter; ohne alten keiner.
    #[test]
    fn ohne_ein_drittel_gilt_der_alte_schluessel() {
        let mut s = zustand(&[10, 10, 10, 10]);
        let (_, a) = austeilung(&s, 1);
        austeilung_aufnehmen(&mut s, &NETZ, 5, &m(1), a, Phase::Austeilen).unwrap();
        assert!(!abschliessen(&mut s, 5));
        assert!(schluessel_der_epoche(&s, 5).is_none());
        // Mit einem Schluessel der Vorepoche.
        let mut t = zustand(&[10, 10, 10, 10]);
        for wer in 1..=4u8 {
            let (_, a) = austeilung(&t, wer);
            austeilung_aufnehmen(&mut t, &NETZ, 5, &m(wer), a, Phase::Austeilen).unwrap();
        }
        assert!(abschliessen(&mut t, 5));
        assert!(!abschliessen(&mut t, 6));
        assert_eq!(schluessel_der_epoche(&t, 6).unwrap().aus_epoche, 5);
        // Aufraeumen behaelt die Quelle des geltenden Schluessels.
        aufraeumen(&mut t, 8);
        assert!(t.saatrunden.contains_key(&5));
        assert!(t.austeilungen.contains_key(&(5, m(1))));
        aufraeumen(&mut t, 12);
        assert!(t.saatrunden.is_empty());
        assert!(t.austeilungen.is_empty());
    }

    #[test]
    fn anteile_falsch_fremd_oder_ausserhalb_werden_abgewiesen() {
        let mut s = zustand(&[10, 10, 10, 10]);
        for wer in 1..=4u8 {
            let (_, a) = austeilung(&s, wer);
            austeilung_aufnehmen(&mut s, &NETZ, 5, &m(wer), a, Phase::Austeilen).unwrap();
        }
        abschliessen(&mut s, 5);
        let botschaft = schwelle::saatbotschaft(5);
        let gut = schwelle::anteil_signieren(&eigener_anteil(&s, 1, 1), &botschaft).unwrap();
        assert_eq!(anteile_aufnehmen(&mut s, 5, &m(2), &[(1, gut)], 5), Err("nicht sein Sitz"));
        assert_eq!(anteile_aufnehmen(&mut s, 5, &m(1), &[(1, gut)], 7), Err("nicht im Fenster"));
        assert_eq!(anteile_aufnehmen(&mut s, 5, &m(1), &[(1, gut)], 4), Err("nicht im Fenster"));
        let falsch = schwelle::anteil_signieren(&eigener_anteil(&s, 1, 1), &schwelle::saatbotschaft(6)).unwrap();
        assert_eq!(anteile_aufnehmen(&mut s, 5, &m(1), &[(1, falsch)], 5), Err("Anteil ungueltig"));
        // Spaet, in der Folgeepoche, geht es noch, und doppelt zaehlt einmal.
        assert_eq!(anteile_aufnehmen(&mut s, 5, &m(1), &[(1, gut), (1, gut)], 6), Ok(None));
        assert_eq!(s.saatrunden.get(&5).unwrap().anteile.len(), 1);
    }

    #[test]
    fn ohne_verschluesselungsschluessel_keine_sitze() {
        let mut s = LedgerState::genesis(1);
        let satz: crate::stimmsatz::Satz = (1..=4u8)
            .map(|i| (m(i), myl_types::pq::Doppelschluessel { bls: myl_types::bls::BlsSecretKey::key_gen(&[i; 32]).unwrap().public_key().unwrap(), pq: myl_types::pq::MlDsaSchluessel::probe(i) }, 10))
            .collect();
        for i in 1..=3u8 {
            s.verschluesselung.insert(m(i), entschluessel(i).oeffentlich());
        }
        s.stimmsaetze.insert(5, satz);
        runde_anlegen(&mut s, 5);
        let r = s.saatrunden.get(&5).unwrap();
        assert_eq!(r.gesamt_sitze, 3);
        assert_eq!(r.mitglieder[3].sitze, 0);
        assert_eq!(r.gesamtgewicht, 40);
        // Ohne Satz keine Runde.
        runde_anlegen(&mut s, 6);
        assert!(!s.saatrunden.contains_key(&6));
    }

    /// ⛔️ **Fund A51.** Zwei Zweige mit derselben Epoche und demselben Satz,
    /// auf dem einen fehlt die Schluesseleintragung des ersten Mitglieds
    /// (ein Erzeuger hat sie weggelassen). Der Angreifer `P` haelt auf jedem
    /// Zweig weniger als die Schwelle, bekommt aber auf beiden Werte des
    /// Austeilers `D` an verschiedenen Nummern.
    ///
    /// Gegenprobe mit dem alten Kontext: Beide Zweige teilen dasselbe
    /// Polynom aus, und aus den Werten beider Zweige rechnet `P` das
    /// Geheimnis von `D` aus. Mit dem Ableitungskontext sind es zwei
    /// unabhaengige Polynome, und dieselbe Rechnung trifft keines.
    #[test]
    fn zwei_zweige_geben_keine_punkte_dazu() {
        let zweig = |h_mit_schluessel: bool| {
            let mut s = LedgerState::genesis(1);
            // H und P je ein Viertel, sechs kleine ehrliche Mitglieder.
            let satz: crate::stimmsatz::Satz = [3u64, 3, 1, 1, 1, 1, 1, 1]
                .iter()
                .enumerate()
                .map(|(i, w)| (m(i as u8 + 1), myl_types::pq::Doppelschluessel { bls: myl_types::bls::BlsSecretKey::key_gen(&[i as u8 + 1; 32]).unwrap().public_key().unwrap(), pq: myl_types::pq::MlDsaSchluessel::probe(i as u8 + 1) }, *w))
                .collect();
            for i in 1..=8u8 {
                if i != 1 || h_mit_schluessel {
                    s.verschluesselung.insert(m(i), entschluessel(i).oeffentlich());
                }
            }
            s.stimmsaetze.insert(5, satz);
            runde_anlegen(&mut s, 5);
            s.saatrunden.get(&5).unwrap().clone()
        };
        let (a, b) = (zweig(true), zweig(false));
        let (p, d) = (m(2), m(3));
        let nummern = |r: &Saatrunde| {
            let x = r.mitglied(&p).unwrap();
            x.erste_nummer..x.erste_nummer + x.sitze
        };
        assert_eq!(a.schwelle, b.schwelle, "derselbe Satz, dieselbe Schwelle");
        let t = a.schwelle as usize;
        assert!(nummern(&a).count() < t && nummern(&b).count() < t, "auf keinem Zweig allein genug");
        let vereinigt: std::collections::BTreeSet<u64> = nummern(&a).chain(nummern(&b)).collect();
        assert!(vereinigt.len() >= t, "zusammen genug Nummern: {vereinigt:?}, Schwelle {t}");

        // Was P aus beiden Zweigen von D bekommt, und was daraus folgt.
        let rekonstruiert = |pa: &Polynom, pb: &Polynom| {
            let mut punkte: Vec<(u64, Skalar)> = nummern(&a).map(|n| (n, pa.anteil(n))).collect();
            for n in nummern(&b) {
                if !punkte.iter().any(|(x, _)| *x == n) {
                    punkte.push((n, pb.anteil(n)));
                }
            }
            punkte.truncate(t);
            let xs: Vec<u64> = punkte.iter().map(|(n, _)| *n).collect();
            let g = schwelle::lagrange_bei_null(&xs).unwrap();
            punkte.iter().zip(&g).fold(Skalar::NULL, |s, ((_, w), l)| s.plus(&w.mal(l)))
        };
        let geheim = [3u8; 32];
        // Alt: der oeffentliche Kontext allein.
        let k = kontext(&NETZ, 5, &d);
        let (alt_a, alt_b) = (Polynom::ableiten(&geheim, &k, a.schwelle).unwrap(), Polynom::ableiten(&geheim, &k, b.schwelle).unwrap());
        assert_eq!(rekonstruiert(&alt_a, &alt_b), alt_a.anteil(0), "Gegenprobe: mit dem alten Kontext liegt das Geheimnis offen");
        // Neu: je Runde ein eigenes Polynom.
        let neu_a = Polynom::ableiten(&geheim, &ableitungskontext(&NETZ, 5, &d, &a), a.schwelle).unwrap();
        let neu_b = Polynom::ableiten(&geheim, &ableitungskontext(&NETZ, 5, &d, &b), b.schwelle).unwrap();
        assert_ne!(neu_a.bindung(), neu_b.bindung());
        let r = rekonstruiert(&neu_a, &neu_b);
        assert_ne!(r, neu_a.anteil(0));
        assert_ne!(r, neu_b.anteil(0));
        // Dieselbe Runde ergibt dasselbe Polynom (kein zweites nach einem Neustart).
        assert_eq!(Polynom::ableiten(&geheim, &ableitungskontext(&NETZ, 5, &d, &a), a.schwelle).unwrap().bindung(), neu_a.bindung());
        // Der Kenntnisnachweis bleibt am oeffentlichen Kontext.
        assert!(schwelle::bindung_pruefen(&neu_a.bindung(), a.schwelle, &k, &neu_a.kenntnisnachweis(&k)));
    }

    #[test]
    fn die_phasen_teilen_die_epoche_in_drittel() {
        assert_eq!(phase(0, 1800), Phase::Austeilen);
        assert_eq!(phase(599, 1800), Phase::Austeilen);
        assert_eq!(phase(600, 1800), Phase::Beschweren);
        assert_eq!(phase(1199, 1800), Phase::Beschweren);
        assert_eq!(phase(1200, 1800), Phase::Offenlegen);
    }

    /// Traegt Miner `i` ein, damit ein Saeumiger ruhen kann.
    fn eingetragen(s: &mut LedgerState, i: u8) {
        s.miner.insert(
            m(i),
            myl_types::miner::MinerRegistration {
                miner_id: m(i),
                hardware_class: myl_types::miner::HardwareClass::MediumGpu,
                registration_epoch: 0,
                zone: myl_types::node_metadata::GeoRegion::Europe,
                schluessel: myl_types::bls::BlsPublicKey([0; 48]),
                netzadresse: myl_types::latency_attest::PeerIdBytes([i; 32]),
                pq_schluessel: myl_types::pq::MlDsaSchluessel::probe(i),
            },
        );
    }

    /// ⚑ **E8b: Festlegen, Aufdecken, Mischen.** Die Mischung haengt an jeder
    /// Aufdeckung; die hybride Saat an `β` **und** an der Mischung. Wer
    /// festlegt und schweigt, ruht; wer nicht festlegt, nicht.
    #[test]
    fn festlegen_aufdecken_und_mischen() {
        let mut s = zustand(&[10, 10, 10, 10]);
        for i in 1..=4u8 {
            eingetragen(&mut s, i);
        }
        let r = |i: u8| [i.wrapping_mul(37); 32];
        for i in 1..=3u8 {
            festlegung_aufnehmen(&mut s, 5, &m(i), festlegung_aus(5, &m(i), &r(i)), Phase::Austeilen).unwrap();
        }
        for i in 1..=2u8 {
            aufdeckung_aufnehmen(&mut s, 5, &m(i), r(i), Phase::Offenlegen).unwrap();
        }
        let ohne_dritten = s.clone();
        aufdeckung_aufnehmen(&mut s, 5, &m(3), r(3), Phase::Offenlegen).unwrap();
        let mut zurueck = ohne_dritten.clone();
        assert_eq!(mischung_abschliessen(&mut s, 5), Vec::<MinerId>::new(), "alle haben aufgedeckt");
        assert_eq!(mischung_abschliessen(&mut zurueck, 5), vec![m(3)], "3 hat festgelegt und geschwiegen");
        assert!(zurueck.mitwirkung.get(&m(3)).is_some_and(|w| w.ruht && w.ruhepausen == 1), "der Saeumige ruht");
        assert!(!s.mitwirkung.get(&m(3)).is_some_and(|w| w.ruht));
        assert!(!zurueck.mitwirkung.get(&m(4)).is_some_and(|w| w.ruht), "wer nicht festlegt, ruht nicht");
        let (a, b) = (mischung_der_epoche(&s, 5).unwrap(), mischung_der_epoche(&zurueck, 5).unwrap());
        assert_ne!(a, b, "eine Aufdeckung mehr, dieselbe Mischung");
        // Die hybride Saat haengt an beiden Quellen.
        let beta = schwelle::anteil_signieren(&Skalar::aus_bytes_be(&[1; 32]).unwrap(), b"x").unwrap();
        let beta2 = schwelle::anteil_signieren(&Skalar::aus_bytes_be(&[2; 32]).unwrap(), b"x").unwrap();
        assert_ne!(hybride_saat(&beta, Some(a)), hybride_saat(&beta, Some(b)));
        assert_ne!(hybride_saat(&beta, Some(a)), hybride_saat(&beta2, Some(a)));
        assert_ne!(hybride_saat(&beta, Some(a)), hybride_saat(&beta, None));
        assert_eq!(epochensaat_aus(&beta, Some(a)), epochensaat_aus(&beta, Some(a)));
        // Nach dem Abschluss nimmt die Runde nichts mehr.
        assert_eq!(aufdeckung_aufnehmen(&mut zurueck, 5, &m(3), r(3), Phase::Offenlegen), Err("abgeschlossen"));
        assert_eq!(mischung_abschliessen(&mut s, 5), Vec::<MinerId>::new(), "ein zweiter Abschluss aendert nichts");
        assert_eq!(mischung_der_epoche(&s, 5), Some(a));
    }

    /// ⛔️ **E8b, Gegenproben:** falsches Fenster, kein Mitglied, doppelt,
    /// falscher Wert, eine fremde Festlegung, eine Festlegung einer anderen
    /// Epoche, ohne Runde.
    #[test]
    fn festlegung_und_aufdeckung_weisen_ab() {
        let mut s = zustand(&[10, 10, 10, 10]);
        let r = [7u8; 32];
        let f = festlegung_aus(5, &m(1), &r);
        for p in [Phase::Beschweren, Phase::Offenlegen] {
            assert_eq!(festlegung_aufnehmen(&mut s, 5, &m(1), f, p), Err("nicht im Fenster"));
        }
        assert_eq!(festlegung_aufnehmen(&mut s, 5, &m(9), f, Phase::Austeilen), Err("kein Mitglied"));
        assert_eq!(festlegung_aufnehmen(&mut s, 6, &m(1), f, Phase::Austeilen), Err("keine Runde"));
        festlegung_aufnehmen(&mut s, 5, &m(1), f, Phase::Austeilen).unwrap();
        assert_eq!(festlegung_aufnehmen(&mut s, 5, &m(1), f, Phase::Austeilen), Err("schon festgelegt"));
        for p in [Phase::Austeilen, Phase::Beschweren] {
            assert_eq!(aufdeckung_aufnehmen(&mut s, 5, &m(1), r, p), Err("nicht im Fenster"));
        }
        assert_eq!(aufdeckung_aufnehmen(&mut s, 5, &m(1), [8; 32], Phase::Offenlegen), Err("passt nicht zur Festlegung"));
        assert_eq!(aufdeckung_aufnehmen(&mut s, 5, &m(2), r, Phase::Offenlegen), Err("keine Festlegung"), "fremde Festlegung");
        // Die Festlegung bindet Epoche und Kennung.
        assert_ne!(festlegung_aus(6, &m(1), &r), f);
        assert_ne!(festlegung_aus(5, &m(2), &r), f);
        aufdeckung_aufnehmen(&mut s, 5, &m(1), r, Phase::Offenlegen).unwrap();
        assert_eq!(aufdeckung_aufnehmen(&mut s, 5, &m(1), r, Phase::Offenlegen), Err("schon aufgedeckt"));
        assert_eq!(mischung_abschliessen(&mut LedgerState::genesis(1), 5), Vec::<MinerId>::new(), "ohne Runde nichts");
    }
}
