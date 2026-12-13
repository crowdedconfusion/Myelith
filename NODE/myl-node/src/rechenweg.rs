//! Der Knoten erfüllt den Rechenweg der Tür (GATEWAY Stufe 3).
//!
//! # ⚑ Die Arbeitsteilung, und warum sie so verläuft
//!
//! Die Tür macht HTTP, Ausweis, Deckel und Beleg. Sie kann **nicht**
//! rechnen lassen: Dazu gehören die Zuteilung, der Sitzungskanal und
//! der Transport, und `myl-gateway` kennt keinen davon. Hier stehen sie
//! zusammen, denn der Knoten ist die Stelle, die alle drei sieht.
//!
//! # ⚑ Der Knoten versiegelt, obwohl er den Klartext ohnehin sieht
//!
//! Das klingt sinnlos und ist es nicht. **Der Weg endet nicht hier.**
//! Heute liegt der Shard auf derselben Maschine; morgen liegt er in
//! einem fremden Pod, und dann trägt genau dieselbe Versiegelung. Wer
//! den Klartext auf die lokale Leitung legt, weil sie kurz ist, hat
//! beim ersten fremden Pod eine zweite Codeform und einen zweiten
//! Fehlerpfad.
//!
//! ⚑ **Und die Bindung braucht es ohnehin.** Sie bindet den Klartext,
//! den der Rechnende erst nach dem Entsiegeln sieht; ohne Siegel gäbe
//! es nichts, wogegen er sie prüfen könnte, und dann rechnete er etwas,
//! das niemand später einer Anfrage zuordnen kann.
//!
//! # Was hier bewusst nicht steht
//!
//! **Die Zuteilung aus der Kette.** Dieser Weg fragt den **lokalen**
//! Shard und keinen fremden Pod. Wer einen fremden fragt, braucht die
//! Zuteilung, den Weg über `myl-net` und die angekündigten Punkte aus
//! dem Block; das ist der nächste Schnitt und keine Zeile, die man hier
//! nebenbei unterbringt.

use std::sync::Mutex;

use myl_siegel::{Endpunkt, Epochenschluessel, Gegenpunkte, Sitzungen, Umschlag};
use myl_types::ids::{EpochId, PodId};
use myl_types::inferenzauftrag::{Inferenzantwort, Inferenzauftrag, MAX_NEUE_TOKEN};
use myl_types::ortsleitung::{Ortsantwort, Ortsfrage};
use myl_types::sitzung::Anfragebindung;

use crate::ortsklient::Ortsanschluss;

/// Der Rechenweg über den lokalen Shard-Prozess.
pub struct Ortsweg {
    anschluss: Ortsanschluss,
    pod: PodId,
    /// Die Epoche, für die dieser Weg gerade Schlüssel hält.
    ///
    /// ⚑ **Beweglich, seit es eine Rotation gibt** (Fund 165). Eine
    /// feste Epoche im Weg hiesse: An der ersten Epochengrenze
    /// versiegelt der Knoten für eine Epoche, die der Shard nicht mehr
    /// führt, und niemand sagt es.
    epoche: std::sync::atomic::AtomicU64,
    /// Der eigene Endpunkt. ⚑ **Hier gemerkt und nicht aus `Sitzungen`
    /// gezogen**, damit die Rotation ihn nicht verliert: Ein neuer
    /// `Sitzungen`-Satz braucht denselben Endpunkt, sonst redet der
    /// Knoten nach dem Epochenwechsel als jemand anderes.
    ich: Endpunkt,
    /// ⚑ Geteilt mit dem Lauf einer Rechnung, der die versiegelte Antwort
    /// selbst öffnet (2026-12-05).
    sitzungen: std::sync::Arc<Mutex<Sitzungen>>,
    /// Wer der Shard ist, sobald er es gesagt hat.
    ///
    /// ⚑ **Einmal gefragt und dann behalten.** Die Punkte gelten für
    /// eine Epoche; sie bei jeder Anfrage zu erfragen wäre ein
    /// zusätzlicher Umlauf vor jeder Inferenz.
    shard: Mutex<Option<(Endpunkt, Gegenpunkte)>>,
    /// Wie das Modell heisst, das dieser Knoten anbietet.
    modellname: String,
    /// Die Vorlage des Netzmodells (Fund 181), in der die Tür eine
    /// Unterhaltung zusammensetzt.
    vorlage: myl_types::vorlage::Vorlage,
    /// ⚑ Die Abschrift der Tür, in der jede Abrechnung vorgemerkt wird,
    /// bis die Kette sie kennt (Fund 707).
    abschrift: Option<crate::tuer::Kontraktabschrift>,
    /// Der Pipeline-Stand, sobald der Shard ihn genannt hat.
    pipeline: Mutex<Option<myl_types::hash::Hash>>,
    /// Die eigene Epochenankündigung als Bytes, oder `None`.
    ///
    /// # ⚑ Warum der Shard sie braucht (Fund 165)
    ///
    /// `Umschlag::oeffnen` bildet den Kanal aus **beiden** Punktpaaren.
    /// Der Knoten erfragt die des Shards mit [`Ortsfrage::Gegenstelle`];
    /// umgekehrt gab es bis zum 2026-09-03 nichts, und deshalb konnte
    /// kein Shard je einen echten Umschlag öffnen.
    ///
    /// ⚑ **Unterschrieben, und zwar mit einem echten Schlüssel.** Der
    /// Ausweis der Leitung sagt „du darfst hereinreden", nicht „du bist
    /// der Knoten"; erst die Unterschrift bindet die Punkte an einen
    /// Endpunkt. **Nicht mit `kette::schluessel_fuer`**: Der ist
    /// `probeschluessel(sha256(name)[0])`, also einer von acht öffentlich
    /// ableitbaren, und eine damit unterschriebene Ankündigung fälschte
    /// jeder, der den Knotennamen kennt.
    ankuendigung: Mutex<Option<Vec<u8>>>,
    /// Für welche Epoche die Ankündigung schon angenommen wurde.
    ///
    /// ⚑ **Träge und wiederholbar.** Startet der Shard neu, weist er die
    /// nächste Anfrage ab, und der Knoten kündigt wieder an; ein einmal
    /// beim Start gesetztes Merkmal bliebe stehen und nichts liefe mehr.
    angekuendigt: Mutex<Option<EpochId>>,
    /// Wohin die Abrechnung geht, oder `None`.
    ///
    /// # ⚑ Ohne diesen Kanal ist das Budget eine Absichtserklärung
    ///
    /// Bis zum 2026-09-03 prüfte die Tür den Kontrakt gegen eine
    /// Abschrift und liess durch; **abgebucht wurde nie**, und ein
    /// Nutzer konnte unbegrenzt fragen. `sitzung_ausgeben` hatte
    /// ausserhalb der Ledger-Tests keinen Aufrufer.
    ///
    /// ⚑ **Gebucht wird, was gerechnet wurde, nicht was verlangt war.**
    /// Der Deckel der Anfrage ist eine Zusage, keine Rechnung.
    abrechnung: Option<tokio::sync::mpsc::UnboundedSender<myl_consensus::block::Anweisung>>,
    /// Die laufende Abrechnungsnummer dieses Knotens.
    ///
    /// ⚑ **Sie muss steigen** (siehe `Vorhaben::nummer`), sonst weist
    /// die Kette die zweite Abbuchung als Wiedereinreichung ab. Der
    /// Zähler beginnt bei eins, weil null der Anfangswert im Zustand
    /// ist.
    abrechnungsnummer: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Wohin die Credits gehen: das Konto dieses Betreibers.
    ///
    /// ⚑ **Er muss in der Positivliste des Kontrakts stehen**, sonst
    /// weist `pruefe` die Abbuchung mit `EmpfaengerNichtGelistet` ab.
    /// Das ist Absicht: Der Inhaber entscheidet, wem seine Sitzung
    /// überhaupt begegnen darf.
    empfaenger: myl_types::ids::Address,
    /// ⚑ **Dieselbe Anfrage, eine Rechnung** (Fund 727, [`crate::einmal`]):
    /// je Kontrakt, Deckel und Prompt.
    ///
    /// Je Lauf die Zusage, unter der er rechnet (Fund 731), und seine Antwort.
    einmal: crate::einmal::Einmal<[u8; 32], Option<(u64, Ortsantwort)>>,
}

/// ⚑ **Endete das Ergebnis am Betrag der Zusage, unter der es gerechnet
/// wurde?** (Fund 731, langer Auftragslauf vom 2026-11-25.) Der Pod kürzt
/// genau dort (`Inferenzauftrag::neue_token_im_rahmen`). Die Tür kennt nur
/// die Zusage der Anfrage, die das Ergebnis abholt; kommt es aus einem
/// früheren Anlauf mit kleinerer Zusage (Fund 727), sah sie weniger Token
/// als Deckel und Zusage und meldete `stop`. 📌 Gemessen: Sitzung 7 und 13
/// (483 und 489 neue statt 512, mitten in einem `write_file`) gingen nach
/// einem 502 und einem Nachkauf an die neuen Anläufe 8 und 15; der Agent
/// riet beide Male „schliess den Aufruf“ statt aufzuteilen, und der Auftrag
/// blieb stecken.
pub fn an_der_zusage_gekuerzt(prompt_token: u64, neue_token: u64, zusage_des_laufs: u64) -> bool {
    myl_types::inferenzauftrag::preis(prompt_token, neue_token) >= zusage_des_laufs
}

/// Der Schlüssel einer Anfrage für [`crate::einmal`]: Kontrakt, Deckel und
/// Prompt. Die laufende Nummer der Annahme gehört nicht dazu, denn sie ist
/// bei jedem Anlauf neu.
pub fn anfrageschluessel(sitzung_id: &myl_types::ids::SitzungId, max_token: u32, prompt: &str) -> [u8; 32] {
    let mut bytes = borsh::to_vec(sitzung_id).unwrap_or_default();
    bytes.extend_from_slice(&max_token.to_le_bytes());
    bytes.extend_from_slice(prompt.as_bytes());
    *myl_types::hash::Hash::sha256(&bytes).as_bytes()
}

impl Ortsweg {
    /// Setzt den Weg zusammen.
    ///
    /// `epochensaat` liefert das eigene Schlüsselmaterial der Epoche.
    pub fn neu(
        anschluss: Ortsanschluss,
        pod: PodId,
        epoche: EpochId,
        ich: Endpunkt,
        eigener: Epochenschluessel,
        modellname: &str,
        empfaenger: myl_types::ids::Address,
    ) -> Self {
        Self {
            anschluss,
            pod,
            epoche: std::sync::atomic::AtomicU64::new(epoche.0),
            ich,
            // `ich` geht in die Sitzungen und wird sonst nicht
            // gebraucht: ein Feld, das niemand liest, kann jede
            // Bedeutung tragen.
            sitzungen: std::sync::Arc::new(Mutex::new(Sitzungen::neu(ich, eigener))),
            shard: Mutex::new(None),
            modellname: modellname.to_string(),
            vorlage: myl_types::vorlage::Vorlage::ChatMl,
            abschrift: None,
            pipeline: Mutex::new(None),
            ankuendigung: Mutex::new(None),
            angekuendigt: Mutex::new(None),
            abrechnung: None,
            abrechnungsnummer: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1)),
            empfaenger,
            einmal: crate::einmal::Einmal::default(),
        }
    }

    /// Hängt die eigene, unterschriebene Epochenankündigung an.
    ///
    /// ⚑ **Getrennt vom Konstruktor**, wie die Abrechnung, und aus
    /// demselben Grund: Ein Weg ohne Ankündigung kann nichts
    /// versiegeln, und das soll sichtbar sein und nicht heimlich.
    ///
    /// `bytes` ist eine borsh-kodierte `myl_siegel::Epochenankuendigung`
    /// für **dieselbe** Epoche wie dieser Weg. Sie hier zu bauen hiesse,
    /// den Identitätsschlüssel bis hierher zu reichen; er bleibt, wo er
    /// gelesen wurde.
    pub fn mit_ankuendigung(self, bytes: Vec<u8>) -> Self {
        if let Ok(mut g) = self.ankuendigung.lock() {
            *g = Some(bytes);
        }
        self
    }

    /// Die Epoche, für die dieser Weg gerade Schlüssel hält.
    pub fn epoche(&self) -> EpochId {
        EpochId(self.epoche.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Wechselt die Epoche: neue Sitzungsschlüssel, neue Ankündigung,
    /// vergessene Gegenstelle.
    ///
    /// ⚑ **Vier Dinge zusammen oder gar nichts.** Sitzungsschlüssel,
    /// Epochenzahl, die eigene Ankündigung und die **gemerkten Punkte
    /// des Shards** gehören zu derselben Epoche. Wer nur eines
    /// austauschte, bekäme einen Weg, der versiegelt und nie geöffnet
    /// wird, ohne dass irgendwo ein Fehler entsteht.
    ///
    /// Die Reihenfolge im Ablauf ist deshalb: erst ankündigen (der
    /// Shard zieht nach), dann die Gegenstelle neu erfragen. Genau so
    /// steht es in `rechne`.
    ///
    /// ⚑ **Mit `&self`** (A23): Die Tuer bedient mehrere Anfragen zugleich.
    /// Eine laufende ist schon beim Shard; nur eine, die gerade versiegelt,
    /// kann an der Grenze scheitern und bekommt wie jede andere 502.
    pub fn epoche_wechseln(&self, neue: EpochId, schluessel: Epochenschluessel, ankuendigung: Vec<u8>) {
        if let Ok(mut s) = self.sitzungen.lock() {
            *s = Sitzungen::neu(self.ich, schluessel);
        }
        if let Ok(mut g) = self.shard.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.angekuendigt.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.ankuendigung.lock() {
            *g = Some(ankuendigung);
        }
        self.epoche
            .store(neue.0, std::sync::atomic::Ordering::SeqCst);
    }

    /// Sagt dem Shard, wer hier redet, falls das noch nicht gilt.
    ///
    /// `true` heisst: Der Shard kennt die Punkte dieses Knotens für
    /// diese Epoche. Ohne Ankündigung `true`, denn dann ist die
    /// Gegenstelle anderweitig bekannt (im echten Pod aus der Kette).
    async fn sicherstellen_angekuendigt(&self) -> bool {
        let Some(bytes) = self.ankuendigung.lock().ok().and_then(|g| g.clone()) else {
            return true;
        };
        if let Ok(g) = self.angekuendigt.lock() {
            if *g == Some(self.epoche()) {
                return true;
            }
        }
        let angenommen = matches!(
            self.anschluss
                .frage(&Ortsfrage::Ankuendigung(bytes))
                .await,
            Some(Ortsantwort::Angenommen)
        );
        if angenommen {
            if let Ok(mut g) = self.angekuendigt.lock() {
                *g = Some(self.epoche());
            }
        }
        angenommen
    }

    /// Hängt den Abrechnungskanal an.
    ///
    /// ⚑ **Getrennt vom Konstruktor**, damit ein Weg ohne Abrechnung
    /// nicht heimlich entsteht: Wer ihn weglässt, tut es sichtbar, und
    /// der Knoten sagt es im Protokoll.
    /// ⚑ **Die Vorlage des Netzes** (Fund 181): Ohne sie setzt die Tür
    /// ChatML, die Form der Qwen3-Familie.
    pub fn mit_vorlage(mut self, vorlage: myl_types::vorlage::Vorlage) -> Self {
        self.vorlage = vorlage;
        self
    }

    /// ⚑ **Die Abschrift der Tür** (Fund 707): Jede Abrechnung wird dort
    /// vorgemerkt, damit die Tür das Guthaben des Inhabers ohne sie prüft.
    pub fn mit_abschrift(mut self, abschrift: crate::tuer::Kontraktabschrift) -> Self {
        self.abschrift = Some(abschrift);
        self
    }

    pub fn mit_abrechnung(
        mut self,
        an: tokio::sync::mpsc::UnboundedSender<myl_consensus::block::Anweisung>,
    ) -> Self {
        self.abrechnung = Some(an);
        self
    }

    /// Ob dieser Weg abbucht.
    pub fn bucht_ab(&self) -> bool {
        self.abrechnung.is_some()
    }

    /// Fragt den Shard, wer er ist, und merkt es sich.
    async fn shard_erfragen(&self) -> Option<(Endpunkt, Gegenpunkte)> {
        if let Ok(g) = self.shard.lock() {
            if let Some(bekannt) = g.as_ref() {
                return Some(bekannt.clone());
            }
        }
        let Some(Ortsantwort::Gegenstelle {
            endpunkt,
            punkt,
            kapselpunkt,
            pruefschluessel,
        }) = self.anschluss.frage(&Ortsfrage::Gegenstelle).await
        else {
            return None;
        };
        let paar = (
            Endpunkt::aus_bytes(endpunkt),
            Gegenpunkte::aus_roh(punkt, &kapselpunkt, &pruefschluessel)?,
        );
        if let Ok(mut g) = self.shard.lock() {
            *g = Some(paar.clone());
        }
        Some(paar)
    }

    /// Den Pipeline-Stand erfragen und merken.
    async fn pipeline_erfragen(&self) -> Option<myl_types::hash::Hash> {
        if let Ok(g) = self.pipeline.lock() {
            if let Some(p) = *g {
                return Some(p);
            }
        }
        let Some(Ortsantwort::Lebenszeichen { pipeline, .. }) =
            self.anschluss.frage(&Ortsfrage::Lebenszeichen).await
        else {
            return None;
        };
        if let Ok(mut g) = self.pipeline.lock() {
            *g = Some(pipeline);
        }
        Some(pipeline)
    }
}

/// ⚑ **Was die Tür zum Abbuchen eines Laufs braucht** (2026-12-06), ohne
/// sich selbst: Abgebucht wird in der Rechnung, auch wenn niemand mehr
/// wartet ([`crate::einmal::Einmal::holen`]).
#[derive(Clone)]
struct Abbuchung {
    kanal: tokio::sync::mpsc::UnboundedSender<myl_consensus::block::Anweisung>,
    nummern: std::sync::Arc<std::sync::atomic::AtomicU64>,
    abschrift: Option<crate::tuer::Kontraktabschrift>,
    empfaenger: myl_types::ids::Address,
    sitzung_id: myl_types::ids::SitzungId,
    sitzung: u64,
    vollmacht: myl_types::vollmacht::Vollmacht,
    hoechstens: u64,
    /// Die Epoche, in der die Anfrage begann (Fund 745): der Rückfall, wenn
    /// die Antwort keine Epoche mit Pod nennt.
    epoche_der_arbeit: Option<u64>,
}

/// ⚑ **Der Betrag einer Antwort** (2026-12-06), in Credits, ein Credit je
/// Vorwärtspass (Fund 711): was der Pod beansprucht (`durchlaeufe`), bei
/// einer fertigen Antwort ohne diese Angabe Prompt und Ausgabe nach
/// [`myl_types::inferenzauftrag::preis`]. Nie über der Zusage der Tür.
/// Null, wenn nichts gerechnet ist: dann wird nicht abgebucht.
pub fn betrag_der_antwort(prompt_token: u64, neue_token: u64, durchlaeufe: u64, hoechstens: u64) -> u64 {
    let betrag = match (durchlaeufe, neue_token) {
        (0, 0) => 0,
        (0, n) => myl_types::inferenzauftrag::preis(prompt_token, n),
        (d, _) => d,
    };
    betrag.min(hoechstens)
}

impl Abbuchung {
    /// ⚑ **Erst wenn gerechnet wurde, wird abgebucht**, und dann genau
    /// einmal je Rechnung. Wer vorher bucht, kassiert für eine Anfrage, die
    /// scheitern kann; wer gar nicht bucht, verschenkt jede. Liefert den
    /// Betrag.
    fn abbuchen(&self, antwort: &Ortsantwort) -> u64 {
        let Ortsantwort::Inferenz(Inferenzantwort::Ergebnis { prompt_token, token, epoche, durchlaeufe, .. }) = antwort else {
            return 0;
        };
        // ⚑ **Ein Vorwärtspass, ein Credit** (Fund 711, Entscheidung des
        //   Projektinhabers vom 2026-11-17). **Nie über der Zusage der
        //   Tür:** Sie ist geprüft; was darüber ginge, nähme die Kette nicht
        //   an. Der Pod hält sie ein; die Klammer hier fängt einen Shard,
        //   der falsch zählt, auf Kosten des Betreibers und nicht des
        //   Nutzers. 📌 Bis zum 2026-11-17 zahlte ein Agent mit langem
        //   Kontext rund ein Fünfundzwanzigstel seiner Rechenarbeit.
        let betrag = betrag_der_antwort(*prompt_token, token.len() as u64, *durchlaeufe, self.hoechstens);
        if betrag == 0 {
            return 0;
        }
        let nummer = self.nummern.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let vorhaben = myl_types::sitzung::Vorhaben {
            sitzung: self.sitzung_id,
            handelnder: myl_types::ids::Address::aus_schluessel(&self.vollmacht.agent),
            waehrung: myl_types::sitzung::Waehrung::Credits,
            betrag,
            empfaenger: self.empfaenger,
            // ⚑ Der Beweis, dass dieser Knoten auf der Liste steht, kommt
            //   mit der Vollmacht vom Inhaber (J1); fehlt er, weist die Kette
            //   die Abbuchung ab.
            empfaenger_beweis: self.vollmacht.empfaengerbeweis(&self.empfaenger),
            bestaetigt_ausgeliefert: false,
            nummer,
        };
        if let Some(a) = &self.abschrift {
            a.vormerken(vorhaben.sitzung, vorhaben.nummer, vorhaben.betrag);
        }
        // ⚑ **Gebunden an Epoche, Pod und Sitzung** (Fund 745 und 746): Nur
        //   so zählt die Zahlung für den Pod, der gerechnet hat, und nur
        //   bezahlte Arbeit wird gutgeschrieben. ⚑ Fund 747: die Epoche des
        //   Koordinators, der geliefert hat, wenn sie nach der liegt, in der
        //   die Anfrage begann (am Wechsel rechnet der Pod der neuen Epoche
        //   neu); sonst diese. Ein Werk ohne Pod nennt null. Nennt die
        //   Abschrift keinen Pod, wird trotzdem abgebucht, ohne Bindung: Der
        //   Nutzer hat bekommen, wofür er zahlt.
        let epoche = match self.epoche_der_arbeit {
            Some(beginn) if *epoche > beginn => *epoche,
            Some(beginn) => beginn,
            None => *epoche,
        };
        let gebunden = self.abschrift.as_ref().and_then(|a| a.kanonischer_pod(epoche, self.sitzung).map(|pod| (epoche, pod)));
        let vollmacht = Some(self.vollmacht.clone());
        // ⚑ Eine Zeile je Abbuchung (2026-12-07), ohne Inhalt der Anfrage:
        //   Belegt im Netzlauf, dass ein abgebrochener Lauf bezahlt wird.
        eprintln!(
            "myl-node: abgebucht Sitzung {}: {betrag} Credits, Epoche {epoche}, {} Paesse, {} Token, {}",
            self.sitzung,
            durchlaeufe,
            token.len(),
            if gebunden.is_some() { "gebunden" } else { "ohne Pod" }
        );
        let _ = self.kanal.send(match gebunden {
            Some((epoche, pod)) => myl_consensus::block::Anweisung::SitzungAusgebenFuer { vorhaben, vollmacht, epoche, pod, sitzung: self.sitzung },
            None => myl_consensus::block::Anweisung::SitzungAusgeben { vorhaben, vollmacht },
        });
        betrag
    }
}

/// Sagt, wo der Rechenweg endete, und gibt nichts zurück.
fn gescheitert<T>(grund: &str, epoche: EpochId) -> Result<T, myl_gateway::oai::Rechenfehler> {
    eprintln!("myl-node: Rechenweg in Epoche {}: {grund}", epoche.0);
    Err(myl_gateway::oai::Rechenfehler::NichtGerechnet)
}

#[async_trait::async_trait]
impl myl_gateway::oai::Rechenweg for Ortsweg {
    async fn rechne(
        &self,
        auftrag: myl_gateway::oai::Rechenauftrag<'_>,
    ) -> Result<myl_gateway::oai::Rechenergebnis, myl_gateway::oai::Rechenfehler> {
        // ⚑ **Zuerst sagen, wer hier redet.** Ohne das kennt der Shard
        // die Punkte dieses Knotens nicht und bekommt einen Umschlag,
        // den er nicht öffnen kann. Träge, also heilt es einen
        // Shard-Neustart von selbst.
        //
        // 📌 **Jeder Abbruch sagt, wo** (2026-10-26). Die Tür meldet nur
        // „kein Pod hat gerechnet"; ohne diese Zeilen war im Torlauf nicht
        // zu sehen, an welcher der fünf Stellen der Weg endete.
        // ⚑ **Die Epoche der Arbeit** (Fund 745), bevor gerechnet wird:
        //   auf sie bucht die Abrechnung, auch wenn sie erst nach dem Wechsel
        //   die Kette erreicht.
        let epoche_der_arbeit = self.abschrift.as_ref().map(|a| a.epoche().0);
        if !self.sicherstellen_angekuendigt().await {
            return gescheitert("der Shard nahm die Ankuendigung nicht an", self.epoche());
        }
        let Some((gegenstelle, punkte)) = self.shard_erfragen().await else {
            return gescheitert("der Shard nannte keine Gegenstelle", self.epoche());
        };
        let Some(pipeline) = self.pipeline_erfragen().await else {
            return gescheitert("der Shard nannte keinen Pipeline-Stand", self.epoche());
        };

        let (versiegelt, epoche_versiegelt) = {
            let Ok(mut sitzungen) = self.sitzungen.lock() else {
                return gescheitert("Sitzungen vergiftet", self.epoche());
            };
            let epoche_versiegelt = sitzungen.epoche();
            let Some(v) = sitzungen
                .kanal(self.pod, gegenstelle, &punkte)
                .ok()
                .and_then(|kanal| Umschlag::schliessen(kanal, auftrag.prompt.as_bytes()).ok())
            else {
                return gescheitert("kein Kanal zum Shard", self.epoche());
            };
            (v, epoche_versiegelt)
        };
        let inferenz = Inferenzauftrag {
            sitzung: auftrag.sitzung,
            bindung: Anfragebindung::neu(auftrag.sitzung, auftrag.prompt.as_bytes(), self.epoche()),
            prompt_versiegelt: versiegelt,
            // ⚑ **Der Deckel des Protokolls schlägt den Wunsch des
            // Klienten.** Ein Harness darf mehr verlangen, als das
            // Protokoll erlaubt; es bekommt dann das Erlaubte und keine
            // Ablehnung, denn die Zahl ist eine Obergrenze und kein
            // Versprechen.
            max_token: auftrag.max_token.clamp(1, MAX_NEUE_TOKEN),
            pipeline,
            // ⚑ Die Zusage der Tuer (Fund 711); der Pod haelt sie ein.
            hoechstens: auftrag.hoechstens,
        };
        if inferenz.pruefe_form().is_err() {
            return gescheitert("der Auftrag ist formwidrig", self.epoche());
        }
        // ⚑ Fund 727: Läuft dieselbe Anfrage schon (ein neuer Anlauf des
        //   Klienten nach der Frist der Tür), wird auf sie gewartet.
        let schluessel = anfrageschluessel(&auftrag.sitzung_id, inferenz.max_token, auftrag.prompt);
        let anschluss = self.anschluss.clone();
        // 📌 Fund 731: Die Zusage gehört nicht zum Schlüssel (ein neuer
        //   Anlauf nach einem Nachkauf sagt mehr zu und soll trotzdem auf
        //   die laufende Rechnung warten); sie reist mit dem Lauf.
        let zusage_des_laufs = inferenz.hoechstens;
        // ⚑ **Die Antwort öffnet der Lauf selbst** (2026-12-05): Ein Umschlag
        //   geht nur einmal auf (das Fenster gegen Wiedereinspielung), und
        //   wer auf dieselbe Rechnung wartet, bekommt das Geöffnete.
        let (sitzungen, pod) = (std::sync::Arc::clone(&self.sitzungen), self.pod);
        // ⚑ **Abgebucht wird in der Rechnung, nicht beim Wartenden**
        //   (2026-12-06): auch was fertig wird, nachdem der Nutzer ging, und
        //   was bis zu seinem Abbruch gerechnet war. Nur was der Pod nicht
        //   abschliessen konnte, kostet nichts: Dann beansprucht er auch
        //   nichts.
        let abbuchung = self.abrechnung.clone().map(|kanal| Abbuchung {
            kanal,
            nummern: std::sync::Arc::clone(&self.abrechnungsnummer),
            abschrift: self.abschrift.clone(),
            empfaenger: self.empfaenger,
            sitzung_id: auftrag.sitzung_id,
            sitzung: auftrag.sitzung,
            vollmacht: auftrag.vollmacht.clone(),
            hoechstens: auftrag.hoechstens,
            epoche_der_arbeit,
        });
        let sitzung = auftrag.sitzung;
        let geholt = self
            .einmal
            .holen(schluessel, crate::ortsklient::TUERFRIST, move |abbruch| async move {
                let frage = Ortsfrage::Inferenz(inferenz);
                let lauf = anschluss.frage_fuer_einen_lauf(&frage);
                tokio::pin!(lauf);
                let antwort = tokio::select! {
                    a = &mut lauf => a,
                    // ⚑ Niemand wartet mehr (Fund 730): ausdrücklich
                    //   abbrechen, und was bis hierher gerechnet ist, kommt
                    //   auf der Leitung des Laufs zurück und wird bezahlt.
                    () = abbruch.notified() => {
                        let _ = anschluss.frage(&Ortsfrage::Abbrechen { sitzung }).await;
                        lauf.await
                    }
                };
                antwort.map(|a| {
                    let a = antwort_oeffnen(&sitzungen, epoche_versiegelt, pod, gegenstelle, &punkte, a);
                    if let Some(b) = &abbuchung {
                        b.abbuchen(&a);
                    }
                    (zusage_des_laufs, a)
                })
            })
            .await;
        let (zusage_des_laufs, antwort) = match geholt {
            crate::einmal::Geholt::Fertig { wert: Some(a), begonnen } => {
                if !begonnen {
                    eprintln!("myl-node: dieselbe Anfrage lief schon; ihr Ergebnis geht an den neuen Anlauf (Sitzung {})", auftrag.sitzung);
                }
                a
            }
            crate::einmal::Geholt::Fertig { wert: None, .. } => {
                return gescheitert("die Ortsleitung antwortete nicht", self.epoche());
            }
            crate::einmal::Geholt::Frist => {
                return gescheitert("die Ortsleitung antwortete nicht in der Frist; die Rechnung läuft weiter", self.epoche());
            }
        };
        let ergebnis = match antwort {
            Ortsantwort::Inferenz(Inferenzantwort::Ergebnis {
                token,
                segment,
                prompt_token,
                text,
                ..
            }) => myl_gateway::oai::Rechenergebnis {
                text,
                // ⚑ **Gezählt vom Shard und nicht hier geschätzt**
                // (Fund 160). Hier stand die Byte-Länge des Prompts, und
                // `usage.prompt_tokens` ist ein Feld mit festgelegter
                // Bedeutung: Ein Klient rechnet damit Kosten. Der
                // Wortschatz liegt beim Shard, also zählt der Shard.
                prompt_token,
                neue_token: token.len() as u64,
                segment: hex::encode(segment.as_bytes()),
                gekuerzt: an_der_zusage_gekuerzt(prompt_token, token.len() as u64, zusage_des_laufs),
            },
            // ⚑ Schon der Prompt kostet mehr als die Zusage (Fund 711):
            //   nichts gerechnet, nichts abgebucht.
            Ortsantwort::Inferenz(Inferenzantwort::Ungedeckt { prompt_token, .. }) => {
                return Err(myl_gateway::oai::Rechenfehler::Ungedeckt { prompt_token });
            }
            // ⛔️ Ein Umschlag, der hier noch steht, ging nicht auf: nichts
            //    gerechnet, was sich zuordnen liesse, nichts abgebucht.
            Ortsantwort::Inferenz(Inferenzantwort::Versiegelt { .. }) => {
                return gescheitert("die versiegelte Antwort des Shards ging nicht auf", self.epoche());
            }
            andere => {
                return gescheitert(&format!("der Shard rechnete nicht: {andere:?}"), self.epoche());
            }
        };
        Ok(ergebnis)
    }

    fn vorlage(&self) -> myl_types::vorlage::Vorlage {
        self.vorlage
    }

    async fn modell(&self) -> Option<myl_gateway::oai::Modellstand> {
        // ⚑ **Gefragt und nicht geraten** (Fund 160). Die erste Fassung
        // las nur den gemerkten Stand und gab „unbekannt" zurück,
        // solange keiner da war; da ein Harness die Modelle **vor** der
        // ersten Anfrage abruft, war das der Normalfall.
        let pipeline = self.pipeline_erfragen().await?;
        Some(myl_gateway::oai::Modellstand {
            name: self.modellname.clone(),
            pipeline: hex::encode(pipeline.as_bytes()),
        })
    }
}


/// Setzt den Rechenweg der Tuer zusammen, falls alles da ist (Fund 165).
///
/// ⚑ **Hier und nicht in `main.rs`**, und das ist die Lehre aus Fund
/// 166: Was im Binary steht, sieht kein Test. Diese Funktion ist die
/// einzige Stelle, an der ein Betreiber-Rechenweg entsteht, und sie ist
/// aufrufbar.
///
/// # ⚑ Vier Angaben, und keine davon lässt sich erraten
///
/// - **`--ortsleitung` und `--ortsausweis`**: wo der Shard horcht und
///   womit man hereinkommt.
/// - **`--pod`**: die Kennung, die in die Ableitung des Sitzungskanals
///   eingeht. Beide Seiten müssen dieselbe nennen, sonst geht kein
///   Umschlag auf und niemand kann sagen, warum.
/// - **`--konsensschluessel`**: der Schlüssel, der die
///   Epochenankündigung unterschreibt.
///
/// **Fehlt eines, gibt es keinen Weg**, und die Tür sagt das beim
/// Start. Ein Weg, der halb steht, wäre eine Tür, die annimmt und nie
/// antwortet.
#[allow(clippy::too_many_arguments)]
pub fn fuer_betreiber(
    ortsleitung: Option<std::net::SocketAddr>,
    ortsausweis: Option<&std::path::Path>,
    pod: Option<[u8; 32]>,
    modellname: &str,
    konsens: Option<&crate::schluessel::Konsensschluessel>,
    epoche: myl_types::ids::EpochId,
    empfaenger: myl_types::ids::Address,
    abrechnung: tokio::sync::mpsc::UnboundedSender<myl_consensus::block::Anweisung>,
) -> Option<Ortsweg> {
    let adresse = ortsleitung?;
    let ausweis = ortsausweis?;
    let pod = pod?;
    let konsens = konsens?;

    let anschluss = match crate::ortsklient::Ortsanschluss::neu(adresse, ausweis) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("myl-node: Ortsausweis nicht gelesen ({}): {e}", ausweis.display());
            return None;
        }
    };
    let schluessel = myl_siegel::Epochenschluessel::ziehe(epoche);
    let ankuendigung = match konsens.epochenankuendigung(&schluessel) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("myl-node: Epochenankuendigung nicht gebaut: {e:?}");
            return None;
        }
    };
    let ich = konsens.endpunkt();
    eprintln!(
        "myl-node: eigener Endpunkt {} (der Shard erwartet ihn als --knoten)",
        ich.bytes().iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    // ⚑ **Nur `Probelauf` ist gefaehrlich**, nicht `NeuErzeugt`. Ein
    // frisch geschriebener Schluessel ist ein echtes Geheimnis; ein
    // abgeleiteter ist aus seinem Namen nachzubauen, und wer ihn kennt,
    // faelscht die Ankuendigung. Der erste Entwurf pruefte auf
    // `!= Datei` und warnte damit vor dem falschen Fall.
    if konsens.herkunft() == crate::schluessel::Herkunft::Probelauf {
        // ⚑ **Gesagt, nicht verschwiegen.** Ein abgeleiteter Schluessel
        // ist aus seinem Namen nachzubauen; wer ihn kennt, faelscht die
        // Ankuendigung, und die ganze Schicht traegt nicht mehr.
        eprintln!(
            "myl-node: WARNUNG: die Epochenankuendigung wird mit einem aus dem Namen \
             abgeleiteten Schluessel unterschrieben. Wer den Namen kennt, faelscht sie. \
             Fuer einen echten Lauf gehoert dahin eine Schluesseldatei."
        );
    }

    // ⚑ **Der Empfaenger kommt von aussen** (Fund 170). Er muss das
    // Konto sein, dessen Schluessel der Knoten haelt, sonst weist
    // `pruefe` die Abbuchung mit `EmpfaengerNichtGelistet` ab; wer ihn
    // hier aus dem Namen ableitete, band ihn an den Probeschluessel.
    Some(
        Ortsweg::neu(
            anschluss,
            myl_types::ids::PodId::new(pod),
            epoche,
            ich,
            schluessel,
            modellname,
            empfaenger,
        )
        .mit_ankuendigung(ankuendigung)
        .mit_abrechnung(abrechnung),
    )
}


/// ⚑ **Die versiegelte Antwort öffnen** (2026-12-05): auf dem Kanal zum
/// Shard, über den der Prompt ging. Was aufgeht und ein Ergebnis derselben
/// Sitzung ist, ersetzt den Umschlag; alles andere bleibt, wie es kam, und
/// der Aufrufer weist einen ungeöffneten Umschlag ab.
///
/// ⛔️ **Nur in der Epoche, in der versiegelt wurde** (Fund im Auftragslauf
/// auf Entity, 2026-12-13). Wechselt die Tür ihre Sitzungsschlüssel,
/// während ein Lauf noch rechnet, gehören `shard` und `punkte` zur alten
/// Epoche. `Umschlag::oeffnen` legte dann in den neuen `Sitzungen` einen
/// Kanal mit den alten Punkten an; `Sitzungen::kanal` sucht nur nach Pod
/// und Gegenstelle, also bekam jede neue Anfrage dieser Epoche genau
/// diesen Kanal, und der Shard wies sie alle mit `NichtEntsiegelbar` ab
/// (sechs Anfragen in Folge, bis zum nächsten Wechsel). Jetzt bleibt eine
/// solche Antwort versiegelt, wie sie ohnehin nicht aufging, und die neuen
/// `Sitzungen` bleiben unberührt.
fn antwort_oeffnen(
    sitzungen: &Mutex<Sitzungen>,
    epoche_versiegelt: myl_types::ids::EpochId,
    pod: PodId,
    shard: Endpunkt,
    punkte: &Gegenpunkte,
    antwort: Ortsantwort,
) -> Ortsantwort {
    let Ortsantwort::Inferenz(Inferenzantwort::Versiegelt { sitzung, umschlag }) = &antwort else {
        return antwort;
    };
    let offen = sitzungen
        .lock()
        .ok()
        .filter(|s| s.epoche() == epoche_versiegelt)
        .and_then(|mut s| Umschlag::oeffnen(&mut s, pod, shard, punkte, umschlag).ok())
        .and_then(|klartext| Inferenzantwort::aus_klartext(*sitzung, &klartext));
    match offen {
        Some(ergebnis) => Ortsantwort::Inferenz(ergebnis),
        None => antwort,
    }
}

#[cfg(test)]
mod tests {
    /// ⚑ **Fund 731: gemessen an der Zusage des Laufs, nicht der Anfrage.**
    /// Die Zahlen aus dem langen Auftragslauf: 6 903 Prompt-Token, 483 neue,
    /// gekürzt an der Zusage des ersten Anlaufs; der neue sagte mehr zu.
    /// Gegen ihn gemessen wäre es nicht gekürzt, gegen den Lauf ist es das.
    #[test]
    fn gekuerzt_heisst_an_der_zusage_des_laufs() {
        let lauf = myl_types::inferenzauftrag::preis(6_903, 483);
        assert!(super::an_der_zusage_gekuerzt(6_903, 483, lauf));
        assert!(!super::an_der_zusage_gekuerzt(6_903, 483, lauf + 29), "gegen die groessere Zusage gemessen");
        assert!(!super::an_der_zusage_gekuerzt(6_903, 482, lauf), "ein Token vor der Grenze ist nicht gekuerzt");
    }

    /// ⚑ **Der Betrag einer Antwort** (2026-12-06): die Pässe, die der Pod
    /// beansprucht, auch für einen abgebrochenen Teil des Prompts; ohne diese
    /// Angabe der Preis aus Prompt und Ausgabe; nie über der Zusage. ⛔️ Ohne
    /// Gerechnetes nichts.
    #[test]
    fn der_betrag_folgt_den_paessen() {
        assert_eq!(super::betrag_der_antwort(10, 4, 13, 100), 13, "fertig: die Pässe");
        assert_eq!(super::betrag_der_antwort(10, 0, 6, 100), 6, "im Prompt abgebrochen: was gerechnet war");
        assert_eq!(super::betrag_der_antwort(10, 4, 0, 100), 13, "ohne Angabe: der Preis");
        assert_eq!(super::betrag_der_antwort(10, 4, 13, 8), 8, "nie über der Zusage");
        assert_eq!(super::betrag_der_antwort(10, 0, 0, 100), 0, "nichts gerechnet, nichts abgebucht");
    }

    /// ⛔️ **Eine Antwort aus der alten Epoche vergiftet die neuen
    /// Sitzungen nicht** (Fund im Auftragslauf auf Entity, 2026-12-13).
    /// Tür und Shard führen schon Epoche 2; ein Lauf aus Epoche 1 öffnet
    /// seine Antwort mit den Punkten des Shards aus Epoche 1. Danach muss
    /// eine frische Anfrage mit den Punkten aus Epoche 2 beim Shard
    /// aufgehen. Bis zum Fund legte das Öffnen einen Kanal mit den alten
    /// Punkten an, und jede weitere Anfrage der Epoche bekam ihn.
    #[test]
    fn eine_antwort_der_alten_epoche_vergiftet_die_neuen_sitzungen_nicht() {
        use myl_siegel::{Endpunkt, Epochenschluessel, Sitzungen, Umschlag};
        use myl_types::ids::{EpochId, PodId};
        use myl_types::inferenzauftrag::Inferenzantwort;
        use myl_types::ortsleitung::Ortsantwort;
        let pod = PodId::new([7; 32]);
        let (tuer, shard) = (Endpunkt::aus_bytes([0xaa; 32]), Endpunkt::aus_bytes([0xbb; 32]));
        let shard_alt = Epochenschluessel::probe(EpochId(1), [2; 32]);
        let shard_neu = Epochenschluessel::probe(EpochId(2), [3; 32]);
        let shard_neu_punkte = shard_neu.gegenpunkte();
        let tuer_neu = Epochenschluessel::probe(EpochId(2), [4; 32]);
        let tuer_punkte = tuer_neu.gegenpunkte();
        let sitzungen = std::sync::Mutex::new(Sitzungen::neu(tuer, tuer_neu));
        let mut beim_shard = Sitzungen::neu(shard, shard_neu);
        // Die Antwort, die der Shard in Epoche 2 versiegelt hat.
        let umschlag = Umschlag::schliessen(beim_shard.kanal(pod, tuer, &tuer_punkte).expect("Kanal"), b"antwort")
            .expect("versiegelt");
        let antwort = Ortsantwort::Inferenz(Inferenzantwort::Versiegelt { sitzung: 3, umschlag });
        // Der Lauf aus Epoche 1 öffnet mit den alten Punkten.
        let ergebnis = super::antwort_oeffnen(&sitzungen, EpochId(1), pod, shard, &shard_alt.gegenpunkte(), antwort);
        assert!(
            matches!(ergebnis, Ortsantwort::Inferenz(Inferenzantwort::Versiegelt { .. })),
            "die Antwort der alten Epoche bleibt versiegelt"
        );
        // Die nächste Anfrage dieser Epoche, mit den Punkten aus Epoche 2.
        let roh = {
            let mut s = sitzungen.lock().expect("Sperre");
            Umschlag::schliessen(s.kanal(pod, shard, &shard_neu_punkte).expect("Kanal"), b"frage").expect("versiegelt")
        };
        let offen = Umschlag::oeffnen(&mut beim_shard, pod, tuer, &tuer_punkte, &roh);
        assert_eq!(offen.ok().as_deref(), Some(&b"frage"[..]), "der Shard öffnet die frische Anfrage");
    }
}
