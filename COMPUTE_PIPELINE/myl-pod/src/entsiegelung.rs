//! Der Shard entsiegelt und prüft die Bindung (GATEWAY Stufe 4).
//!
//! # ⚑ Der Koordinator ist ein Fremder, und deshalb geht das überhaupt
//!
//! Der Prompt reist versiegelt. Wer ihn weiterleitet, sieht ihn nicht;
//! der Empfänger entsiegelt ihn und **kann die Bindung dann selbst
//! prüfen**, weil sie den Klartext bindet, den er nun in Händen hält.
//!
//! **Beides zusammen ist die Aussage:** Der Weg trägt keinen Klartext,
//! und der Empfänger kann trotzdem feststellen, ob er das bekommen hat,
//! was der Auftrag behauptet. Ohne die Prüfung rechnete er etwas, und
//! niemand könnte später zeigen, dass genau diese Anfrage es ausgelöst
//! hat.
//!
//! # ⚑ Drei Tore, und ihre Reihenfolge ist die Aussage
//!
//! 1. **Die Form** (schon in [`crate::ortsdienst`], vor dem Aufruf
//!    hierher): Ein Auftrag, der die Deckel verletzt, soll keine
//!    Entsiegelung kosten.
//! 2. **Das Entsiegeln**: kostet eine KEM-Dekapselung und eine
//!    AEAD-Öffnung, also Rechenzeit, aber beschränkte.
//! 3. **Die Bindung**: ein SHA-256 über den Klartext. **Erst danach
//!    sieht das Rechenwerk irgendetwas.**
//!
//! Wer das Rechnen vor die Bindung stellte, liesse jeden, der einen
//! Kanal aufbauen darf, den Pod beliebig rechnen lassen.
//!
//! # Was hier bewusst nicht steht
//!
//! **Woher die Gegenstelle kommt.** Der Shard muss wissen, wessen
//! Kapselpunkt zu dieser Sitzung gehört; das ist die Zuteilung, und sie
//! kommt aus der Kette. Hier steht ein [`Gegenstellen`]-Merkmal und
//! keine Nachbildung: Eine zweite Quelle für die Zuteilung wäre eine
//! zweite Wahrheit darüber, wer zu einem Pod gehört.

use std::sync::Mutex;

use myl_siegel::{Endpunkt, Gegenpunkte, Sitzungen, Umschlag};
use myl_types::hash::Hash;
use myl_types::ids::{EpochId, PodId};
use myl_types::inferenzauftrag::{Inferenzantwort, Inferenzauftrag};

use crate::ortsdienst::Rechenwerk;

/// Woher der Shard erfährt, wer die Gegenstelle einer Sitzung ist.
///
/// ⚑ **Ein Merkmal und keine Nachbildung.** Die Antwort steht in der
/// Kette, und `myl-pod` kennt die Kette nicht. Wer hier eine eigene
/// Tabelle führte, führte eine zweite Wahrheit darüber, wer zu einem
/// Pod gehört.
pub trait Gegenstellen: Send + Sync {
    /// Endpunkt und angekündigte Punkte der Gegenstelle dieser Sitzung.
    ///
    /// `None` heisst: Diese Sitzung gehört nicht hierher.
    fn nachschlagen(&self, sitzung: u64) -> Option<(Endpunkt, Gegenpunkte)>;

    /// Nimmt eine unterschriebene Ankündigung entgegen (Fund 165).
    ///
    /// ⚑ **Vorgabe: keine.** Eine Zuteilung aus der Kette braucht keine
    /// Ankündigung über die Leitung, sie weiss es besser. Nur der
    /// Betreiberzuschnitt der Phase 1 erfährt es so, und der sagt es
    /// mit einer eigenen Umsetzung
    /// ([`crate::gegenstelle::Betreibergegenstelle`]).
    ///
    /// `roh` ist eine borsh-kodierte `myl_siegel::Epochenankuendigung`;
    /// `myl-pod` reicht sie ungeprüft weiter, denn **prüfen darf nur,
    /// wer weiss, wen er erwartet.**
    fn ankuendigen(&self, _roh: &[u8], _epoche: EpochId) -> bool {
        false
    }

    /// Für welche Epoche diese Ankündigung gilt, **wenn sie trägt**.
    ///
    /// ⚑ **Geprüft und nicht nur gelesen.** Die Epoche steht in der
    /// Ankündigung, und die Unterschrift deckt sie mit; wer sie
    /// ungeprüft läse, liesse jeden, der den Ausweis der Leitung hat,
    /// die Epoche des Shards verstellen. Das wäre kein Einbruch, aber
    /// ein Ausfall.
    fn gueltige_epoche(&self, _roh: &[u8]) -> Option<EpochId> {
        None
    }

    /// Vergisst, was angekündigt war.
    ///
    /// Beim Epochenwechsel: Punkte einer alten Epoche tragen keinen
    /// Kanal mehr, und stehenzulassen hiesse, einen Fehlschlag später
    /// und unverständlicher zu machen.
    fn zuruecksetzen(&self) {}
}

/// Was das Rechenwerk sieht, nachdem entsiegelt und geprüft wurde.
///
/// ⚑ **Es bekommt den Klartext und nie die Bytes von der Leitung.** Wer
/// beides reichte, machte es möglich, die Prüfung zu umgehen, ohne dass
/// es auffiele.
pub trait Klartextwerk: Send + Sync {
    /// Rechnet einen entsiegelten und gebundenen Auftrag.
    fn rechne(&self, auftrag: &Inferenzauftrag, prompt: &[u8]) -> Inferenzantwort;
    /// Wie `Rechenwerk::abbrechen` (Fund 730). Vorgabe: nichts.
    fn abbrechen(&self, _sitzung: u64) {}
    /// Wie `Rechenwerk::abbrechen_bezahlt` (2026-12-06). Vorgabe: wie
    /// [`Self::abbrechen`].
    fn abbrechen_bezahlt(&self, sitzung: u64) {
        self.abbrechen(sitzung);
    }
    /// Für welchen Pipeline-Stand dieser Prozess geladen ist.
    fn pipeline(&self) -> Hash;
    /// Wie viele Shards die Pipeline hat.
    fn shards(&self) -> u32;
    /// ⚑ **Getrennte Kenntnis:** wie [`Self::rechne`], mit Flusssteuerung
    /// ([`crate::coordinator::Fluss`]). Vorgabe: ohne, die ganze Antwort.
    fn rechne_mit_fluss(
        &self,
        auftrag: &Inferenzauftrag,
        prompt: &[u8],
        fluss: std::sync::Arc<crate::coordinator::Fluss<'static>>,
    ) -> Inferenzantwort {
        let _ = fluss;
        self.rechne(auftrag, prompt)
    }
    /// ⚑ **Gebunden an Pod und Epoche einer Zusage, mit Präfix**
    /// (Entscheidung vom 2026-12-07, D5): wie [`Self::rechne_mit_fluss`],
    /// gerechnet nur im Pod `zusage.0` der Epoche `zusage.1` und nie im Pod
    /// einer späteren; `praefix` sind schon gelieferte Token, die hinter den
    /// Prompt kommen. Vorgabe: ohne Pods und Epochen, also ungebunden, und
    /// ein Präfix wird abgelehnt.
    fn rechne_gebunden(
        &self,
        auftrag: &Inferenzauftrag,
        prompt: &[u8],
        praefix: &[u32],
        fluss: std::sync::Arc<crate::coordinator::Fluss<'static>>,
        zusage: (myl_types::ids::PodId, u64),
    ) -> Gebunden {
        let _ = zusage;
        if !praefix.is_empty() {
            return Gebunden::Fertig(Inferenzantwort::Abgelehnt { sitzung: auftrag.sitzung });
        }
        Gebunden::Fertig(self.rechne_mit_fluss(auftrag, prompt, fluss))
    }
    /// Wie viele Token der Prompt hat, falls dieses Werk zählen kann.
    fn prompt_token(&self, _prompt: &[u8]) -> Option<u64> {
        None
    }
    /// Ob alle Token im Wortschatz liegen, falls dieses Werk ihn kennt.
    /// Vorgabe: ja (ein Werk ohne Wortschatz rechnet ohne Embedding).
    fn token_gelten(&self, _token: &[u32]) -> bool {
        true
    }
    /// Der Text zu Token, falls dieses Werk ihn bilden kann.
    fn text(&self, _token: &[u32]) -> Option<String> {
        None
    }
}

/// ⚑ **Wie ein an seine Zusage gebundener Lauf endet** (D5,
/// [`Klartextwerk::rechne_gebunden`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gebunden {
    /// Zu Ende gerechnet, oder abgelehnt.
    Fertig(Inferenzantwort),
    /// Die Epoche endete im Lauf: die Token bis dorthin, beansprucht an der
    /// kürzeren Seite der Zwillinge. Sie gehen als letztes, nicht
    /// abschliessendes Stück hinaus; der Klient übergibt mit Präfix.
    Epochenende(Vec<u32>),
}

impl Gebunden {
    /// Die Antwort eines ungebundenen Laufs: Ein Epochenende gibt es dort
    /// nicht (der Pod der neuen Epoche rechnet), es wäre eine Ablehnung.
    pub fn antwort(self, sitzung: u64) -> Inferenzantwort {
        match self {
            Gebunden::Fertig(a) => a,
            Gebunden::Epochenende(_) => Inferenzantwort::Abgelehnt { sitzung },
        }
    }
}

/// Der eigene Endpunkt und die angekündigten Punkte, als rohe Bytes.
///
/// Frei stehend, damit auch ein Test sie bilden kann, ohne
/// [`Entsiegelndes`] zu bauen.
pub fn eigene_punkte(sitzungen: &Sitzungen, ich: Endpunkt) -> crate::ortsdienst::Punktauskunft {
    (
        *ich.bytes(),
        *sitzungen.punkt().bytes(),
        sitzungen.kapselpunkt().bytes().to_vec(),
        sitzungen.gegenpunkte().pruefschluessel.bytes().to_vec(),
    )
}

/// Warum ein Auftrag nicht gerechnet wurde.
///
/// ⚑ **Nur für das eigene Protokoll.** Nach aussen geht in jedem Fall
/// dieselbe Ablehnung ohne Grund: Ein Pod, der begründet, verrät seinen
/// Zustand und wird zum Auskunftsdienst über fremde Sitzungen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Abweisungsgrund {
    /// Die Sitzung ist diesem Pod nicht zugeteilt.
    FremdeSitzung,
    /// Der Umschlag ging nicht auf.
    NichtEntsiegelbar,
    /// Der Klartext passt nicht zur Bindung des Auftrags.
    BindungPasstNicht,
    /// Der Auftrag gilt für einen anderen Pipeline-Stand.
    FremdePipeline,
    /// ⚑ Das Ergebnis liess sich nicht zurückversiegeln (2026-12-05); es
    /// geht dann gar nicht hinaus, nie offen.
    NichtVersiegelbar,
    /// ⚑ Getrennte Kenntnis: offene, versiegelte und eigene Zählung der
    /// Prompt-Token stimmen nicht überein.
    PromptTokenFalsch,
    /// ⚑ Getrennte Kenntnis: derselbe Umschlag oder dieselbe Anfragenummer
    /// ein zweites Mal.
    Wiedereinspielung,
}

/// Ein Rechenwerk, das vor dem Rechnen entsiegelt und prüft.
pub struct Entsiegelndes {
    pod: PodId,
    ich: Endpunkt,
    sitzungen: Mutex<Sitzungen>,
    gegenstellen: Box<dyn Gegenstellen>,
    werk: std::sync::Arc<dyn Klartextwerk>,
    /// Die Gründe der letzten Abweisungen, für das Betriebsprotokoll.
    letzter_grund: Mutex<Option<Abweisungsgrund>>,
    /// ⚑ Getrennte Kenntnis: die laufenden anonymen Aufträge.
    anonym: crate::anonym::Anonymlaeufe,
}

impl Entsiegelndes {
    /// Setzt Zuteilung, Sitzungen und Rechenwerk zusammen.
    pub fn neu(
        pod: PodId,
        ich: Endpunkt,
        sitzungen: Sitzungen,
        gegenstellen: Box<dyn Gegenstellen>,
        werk: Box<dyn Klartextwerk>,
    ) -> Self {
        Self {
            pod,
            ich,
            sitzungen: Mutex::new(sitzungen),
            gegenstellen,
            werk: std::sync::Arc::from(werk),
            letzter_grund: Mutex::new(None),
            anonym: Default::default(),
        }
    }

    /// Wechselt die Epoche: neue Sitzungsschlüssel, leerer Platz.
    ///
    /// ⚑ **Beides zusammen oder gar nicht.** `Sitzungen` gilt für genau
    /// eine Epoche (`nimm_kapsel` weist eine fremde ab), und die
    /// angekündigten Punkte gelten für genau dieselbe. Wer nur eines
    /// austauschte, bekäme einen Shard, der eine Epoche lang gar nichts
    /// öffnet und nicht sagen kann, warum.
    pub fn epoche_wechseln(&self, neuer: myl_siegel::Epochenschluessel) {
        if let Ok(mut s) = self.sitzungen.lock() {
            *s = Sitzungen::neu(self.ich, neuer);
        }
        self.gegenstellen.zuruecksetzen();
        self.anonym.epoche_wechseln();
    }

    /// Die Epoche, für die dieser Prozess gerade Schlüssel hält.
    pub fn epoche(&self) -> EpochId {
        self.sitzungen
            .lock()
            .map(|s| s.epoche())
            .unwrap_or(EpochId(0))
    }

    /// Warum der letzte Auftrag abgewiesen wurde, falls einer es wurde.
    pub fn letzter_grund(&self) -> Option<Abweisungsgrund> {
        self.letzter_grund.lock().ok().and_then(|g| *g)
    }

    /// ⚑ **Das Ergebnis zurückversiegeln** (2026-12-05): auf demselben
    /// Kanal, über den der Prompt kam, für dieselbe Gegenstelle. 📌 Bis
    /// dahin ging die Antwort offen zurück und war nur durch den Transport
    /// geschützt, über TCP mit Noise allein durch X25519; wer mitschnitt,
    /// hätte sie lesen können, sobald X25519 fällt. Prompt und Antwort
    /// tragen jetzt beide den hybriden Austausch mit ML-KEM-1024.
    /// Ablehnungen tragen keinen Inhalt und bleiben, wie sie sind.
    fn zurueckversiegeln(&self, antwort: Inferenzantwort, gegenstelle: Endpunkt, gegenpunkte: &Gegenpunkte) -> Inferenzantwort {
        if !matches!(antwort, Inferenzantwort::Ergebnis { .. }) {
            return antwort;
        }
        let sitzung = antwort.sitzung();
        let umschlag = borsh::to_vec(&antwort).ok().and_then(|klartext| {
            let mut sitzungen = self.sitzungen.lock().ok()?;
            let kanal = sitzungen.kanal(self.pod, gegenstelle, gegenpunkte).ok()?;
            Umschlag::schliessen(kanal, &klartext).ok()
        });
        match umschlag {
            Some(umschlag) => Inferenzantwort::Versiegelt { sitzung, umschlag },
            None => self.abweisen(Abweisungsgrund::NichtVersiegelbar, sitzung),
        }
    }

    fn abweisen(&self, grund: Abweisungsgrund, sitzung: u64) -> Inferenzantwort {
        eprintln!("[myl-pod] abgewiesen: Sitzung {sitzung}: {grund:?}");
        if let Ok(mut g) = self.letzter_grund.lock() {
            *g = Some(grund);
        }
        Inferenzantwort::Abgelehnt { sitzung }
    }
}

impl Rechenwerk for Entsiegelndes {
    fn rechne(&self, auftrag: &Inferenzauftrag) -> Inferenzantwort {
        // ⚑ **Der billigste Vergleich zuerst.** Ein Auftrag für einen
        // fremden Pipeline-Stand kostet hier einen Hashvergleich; nach
        // dem Entsiegeln hätte er eine KEM-Dekapselung gekostet.
        if auftrag.pipeline != self.werk.pipeline() {
            return self.abweisen(Abweisungsgrund::FremdePipeline, auftrag.sitzung);
        }
        let Some((gegenstelle, gegenpunkte)) = self.gegenstellen.nachschlagen(auftrag.sitzung)
        else {
            return self.abweisen(Abweisungsgrund::FremdeSitzung, auftrag.sitzung);
        };
        let klartext = {
            // **Eine vergiftete Sperre weist ab und reisst den Prozess
            // nicht mit.** Dieselbe Haltung wie bei der Beobachtung im
            // Knoten (Fund 128).
            let Ok(mut sitzungen) = self.sitzungen.lock() else {
                return self.abweisen(Abweisungsgrund::NichtEntsiegelbar, auftrag.sitzung);
            };
            match Umschlag::oeffnen(
                &mut sitzungen,
                self.pod,
                gegenstelle,
                &gegenpunkte,
                &auftrag.prompt_versiegelt,
            ) {
                Ok(k) => k,
                Err(_) => {
                    return self.abweisen(Abweisungsgrund::NichtEntsiegelbar, auftrag.sitzung)
                }
            }
        };
        // ⚑ **Und erst jetzt ist die Bindung prüfbar.** Vorher band sie
        // etwas, das dieser Prozess nicht sehen konnte.
        if !auftrag.bindung.passt_zu_sitzung(auftrag.sitzung, &klartext) {
            return self.abweisen(Abweisungsgrund::BindungPasstNicht, auftrag.sitzung);
        }
        let antwort = self.werk.rechne(auftrag, &klartext);
        self.zurueckversiegeln(antwort, gegenstelle, &gegenpunkte)
    }

    fn anonym_starten(
        &self,
        auftrag: &Inferenzauftrag,
        prompt_token: u64,
        zusage: (myl_types::ids::PodId, u64),
    ) -> myl_types::ortsleitung::Ortsantwort {
        if auftrag.pipeline != self.werk.pipeline() {
            return myl_types::ortsleitung::Ortsantwort::Inferenz(self.abweisen(Abweisungsgrund::FremdePipeline, auftrag.sitzung));
        }
        let geoeffnet = match self.sitzungen.lock() {
            Ok(s) => s.einweg_oeffnen(self.pod, &auftrag.prompt_versiegelt),
            Err(_) => return myl_types::ortsleitung::Ortsantwort::Inferenz(self.abweisen(Abweisungsgrund::NichtEntsiegelbar, auftrag.sitzung)),
        };
        let Ok((klartext, rueckweg)) = geoeffnet else {
            return myl_types::ortsleitung::Ortsantwort::Inferenz(self.abweisen(Abweisungsgrund::NichtEntsiegelbar, auftrag.sitzung));
        };
        let kennung = myl_siegel::einweg::anfragekennung(&auftrag.prompt_versiegelt).unwrap_or([0; 32]);
        match self.anonym.starten(std::sync::Arc::clone(&self.werk), auftrag, prompt_token, &klartext, rueckweg, kennung, zusage) {
            Ok(antwort) => antwort,
            Err(grund) => myl_types::ortsleitung::Ortsantwort::Inferenz(self.abweisen(grund, auftrag.sitzung)),
        }
    }

    fn anonym_weiter(&self, sitzung: u64, nummer: u32) -> myl_types::ortsleitung::Ortsantwort {
        self.anonym.weiter(sitzung, nummer)
    }

    fn abbrechen(&self, sitzung: u64) {
        self.werk.abbrechen(sitzung);
    }

    fn abbrechen_bezahlt(&self, sitzung: u64) {
        self.werk.abbrechen_bezahlt(sitzung);
    }

    fn pipeline(&self) -> Hash {
        self.werk.pipeline()
    }

    fn shards(&self) -> u32 {
        self.werk.shards()
    }

    fn gegenstelle(&self) -> Option<crate::ortsdienst::Punktauskunft> {
        let sitzungen = self.sitzungen.lock().ok()?;
        Some(eigene_punkte(&sitzungen, self.ich))
    }

    /// ⚑ **Die Epoche kommt aus den eigenen Sitzungen und nicht aus der
    /// Ankündigung.** Wer die Epoche vom Ankündigenden nähme, liesse ihn
    /// bestimmen, gegen welche geprüft wird, und die Prüfung
    /// „stimmt die Epoche" prüfte sich selbst.
    fn ankuendigung_annehmen(&self, roh: &[u8]) -> bool {
        let epoche = self.epoche();
        if self.gegenstellen.ankuendigen(roh, epoche) {
            return true;
        }
        // # ⚑ Der Knoten treibt die Epoche, der Shard folgt
        //
        // `Sitzungen` gilt für **genau eine** Epoche (`nimm_kapsel`
        // weist eine fremde Kapsel ab) und hat keine Rotation. Ohne das
        // hier verstummte ein laufendes Paar an der ersten
        // Epochengrenze, **und zwar stumm**: Der Knoten versiegelte für
        // eine Epoche, der Shard öffnete für eine andere.
        //
        // Der Shard erfährt die Epoche nur vom Knoten, also folgt er
        // ihm. **Sicher ist das, weil die Unterschrift die Epoche
        // mitdeckt:** Nur wer den Identitätsschlüssel des erwarteten
        // Knotens hat, kann den Shard bewegen, und nur vorwärts. Wer
        // bloss den Ausweis der Leitung hat, kommt hier nicht durch.
        let Some(neue) = self.gegenstellen.gueltige_epoche(roh) else {
            return false;
        };
        if neue.0 <= epoche.0 {
            // Rückwärts nie: Eine echte alte Ankündigung wäre sonst ein
            // Weg, die Rotation zurückzudrehen.
            return false;
        }
        self.epoche_wechseln(myl_siegel::Epochenschluessel::ziehe(neue));
        self.gegenstellen.ankuendigen(roh, neue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_siegel::Epochenschluessel;
    use myl_types::ids::{EpochId, SegmentId};
    use myl_types::sitzung::Anfragebindung;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const POD: [u8; 32] = [9u8; 32];

    fn endpunkt(n: u8) -> Endpunkt {
        Endpunkt::aus_bytes([n; 32])
    }

    /// Ein Verzeichnis mit genau einer Sitzung.
    struct EineSitzung {
        sitzung: u64,
        wer: Endpunkt,
        punkte: Gegenpunkte,
    }

    impl Gegenstellen for EineSitzung {
        fn nachschlagen(&self, sitzung: u64) -> Option<(Endpunkt, Gegenpunkte)> {
            (sitzung == self.sitzung).then(|| (self.wer, self.punkte.clone()))
        }
    }

    struct Zaehlwerk {
        gesehen: Arc<AtomicUsize>,
        klartext: Arc<Mutex<Vec<u8>>>,
    }

    impl Klartextwerk for Zaehlwerk {
        fn rechne(&self, auftrag: &Inferenzauftrag, prompt: &[u8]) -> Inferenzantwort {
            self.gesehen.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut k) = self.klartext.lock() {
                *k = prompt.to_vec();
            }
            Inferenzantwort::Ergebnis {
                sitzung: auftrag.sitzung,
                token: vec![1, 2, 3],
                segment: SegmentId::new([4; 32]),
                prompt_token: prompt.len() as u64,
                text: String::from_utf8_lossy(prompt).to_string(),
                epoche: 0,
                durchlaeufe: 0,
            }
        }
        fn pipeline(&self) -> Hash {
            Hash::sha256(b"probe-pipeline")
        }
        fn shards(&self) -> u32 {
            4
        }
    }

    struct Aufbau {
        werk: Entsiegelndes,
        gesehen: Arc<AtomicUsize>,
        klartext: Arc<Mutex<Vec<u8>>>,
        fragender: Sitzungen,
        shard_punkte: Gegenpunkte,
    }

    fn aufbau(sitzung: u64) -> Aufbau {
        let fragender_schluessel = Epochenschluessel::probe(EpochId(1), [1u8; 32]);
        let shard_schluessel = Epochenschluessel::probe(EpochId(1), [2u8; 32]);
        let fragender_punkte = fragender_schluessel.gegenpunkte();
        let shard_punkte = shard_schluessel.gegenpunkte();
        let gesehen = Arc::new(AtomicUsize::new(0));
        let klartext = Arc::new(Mutex::new(Vec::new()));
        Aufbau {
            werk: Entsiegelndes::neu(
                PodId::new(POD),
                endpunkt(2),
                Sitzungen::neu(endpunkt(2), shard_schluessel),
                Box::new(EineSitzung {
                    sitzung,
                    wer: endpunkt(1),
                    punkte: fragender_punkte,
                }),
                Box::new(Zaehlwerk {
                    gesehen: Arc::clone(&gesehen),
                    klartext: Arc::clone(&klartext),
                }),
            ),
            gesehen,
            klartext,
            fragender: Sitzungen::neu(endpunkt(1), fragender_schluessel),
            shard_punkte,
        }
    }

    /// Baut einen Auftrag, dessen Prompt für den Shard versiegelt ist.
    fn auftrag(a: &mut Aufbau, sitzung: u64, prompt: &[u8], gebunden_an: &[u8]) -> Inferenzauftrag {
        let kanal = a
            .fragender
            .kanal(PodId::new(POD), endpunkt(2), &a.shard_punkte)
            .expect("Kanal");
        let versiegelt = Umschlag::schliessen(kanal, prompt).expect("schliessen");
        Inferenzauftrag {
            sitzung,
            bindung: Anfragebindung::neu(sitzung, gebunden_an, EpochId(1)),
            prompt_versiegelt: versiegelt,
            max_token: 32,
            pipeline: Hash::sha256(b"probe-pipeline"),
            hoechstens: u64::MAX,
        }
    }

    /// ⚑ **Der ganze Zweck: Der Weg trägt keinen Klartext, und der
    /// Shard sieht ihn trotzdem.**
    #[test]
    fn ein_versiegelter_prompt_erreicht_das_rechenwerk_im_klartext() {
        let mut a = aufbau(7);
        let auf = auftrag(&mut a, 7, b"was ist die hauptstadt von frankreich", b"was ist die hauptstadt von frankreich");
        assert!(
            !auf.prompt_versiegelt
                .windows(10)
                .any(|f| f == b"hauptstadt"),
            "der Klartext steht auf der Leitung"
        );
        let antwort = a.werk.rechne(&auf);
        // ⚑ Die Antwort kommt versiegelt zurück (2026-12-05): kein Text auf
        //   der Leitung, und nur der Fragende öffnet sie.
        let Inferenzantwort::Versiegelt { sitzung: 7, umschlag } = &antwort else {
            panic!("nicht versiegelt: {antwort:?}");
        };
        assert!(!umschlag.windows(10).any(|f| f == b"hauptstadt"), "der Text der Antwort steht auf der Leitung");
        let offen = Umschlag::oeffnen(&mut a.fragender, PodId::new(POD), endpunkt(2), &a.shard_punkte, umschlag)
            .expect("der Fragende öffnet");
        assert!(matches!(
            Inferenzantwort::aus_klartext(7, &offen),
            Some(Inferenzantwort::Ergebnis { sitzung: 7, ref text, .. }) if text == "was ist die hauptstadt von frankreich"
        ));
        assert!(
            Umschlag::oeffnen(&mut a.fragender, PodId::new(POD), endpunkt(2), &a.shard_punkte, umschlag).is_err(),
            "zweimal geöffnet"
        );
        assert_eq!(a.gesehen.load(Ordering::SeqCst), 1);
        assert_eq!(
            &*a.klartext.lock().expect("Klartext"),
            b"was ist die hauptstadt von frankreich"
        );
        assert_eq!(a.werk.letzter_grund(), None);
    }

    /// ⚑ **Eine Bindung, die nicht zum Klartext passt, hält das
    /// Rechenwerk auf.** Ohne diese Prüfung könnte jeder, der einen
    /// Kanal aufbauen darf, den Pod beliebig rechnen lassen und die
    /// Arbeit einer fremden Anfrage zuschreiben.
    #[test]
    fn eine_falsche_bindung_haelt_das_rechenwerk_auf() {
        let mut a = aufbau(7);
        let auf = auftrag(&mut a, 7, b"der wirkliche prompt", b"eine ganz andere frage");
        assert_eq!(
            a.werk.rechne(&auf),
            Inferenzantwort::Abgelehnt { sitzung: 7 }
        );
        assert_eq!(a.werk.letzter_grund(), Some(Abweisungsgrund::BindungPasstNicht));
        assert_eq!(a.gesehen.load(Ordering::SeqCst), 0, "das Rechenwerk lief trotzdem");
    }

    /// Eine fremde Sitzung wird abgewiesen, bevor entsiegelt wird.
    #[test]
    fn eine_fremde_sitzung_kostet_keine_entsiegelung() {
        let mut a = aufbau(7);
        let mut auf = auftrag(&mut a, 7, b"prompt", b"prompt");
        auf.sitzung = 8;
        assert_eq!(
            a.werk.rechne(&auf),
            Inferenzantwort::Abgelehnt { sitzung: 8 }
        );
        assert_eq!(a.werk.letzter_grund(), Some(Abweisungsgrund::FremdeSitzung));
        assert_eq!(a.gesehen.load(Ordering::SeqCst), 0);
    }

    /// ⚑ **Ein fremder Pipeline-Stand fällt vor dem Entsiegeln**, denn
    /// ein Hashvergleich ist billiger als eine KEM-Dekapselung.
    #[test]
    fn ein_fremder_pipelinestand_faellt_vor_dem_entsiegeln() {
        let mut a = aufbau(7);
        let mut auf = auftrag(&mut a, 7, b"prompt", b"prompt");
        auf.pipeline = Hash::sha256(b"ein anderer stand");
        assert_eq!(
            a.werk.rechne(&auf),
            Inferenzantwort::Abgelehnt { sitzung: 7 }
        );
        assert_eq!(a.werk.letzter_grund(), Some(Abweisungsgrund::FremdePipeline));
        assert_eq!(a.gesehen.load(Ordering::SeqCst), 0);
    }

    /// Ein Umschlag, der nicht für diesen Shard versiegelt wurde, geht
    /// nicht auf.
    #[test]
    fn ein_fremd_versiegelter_prompt_geht_nicht_auf() {
        let mut a = aufbau(7);
        let mut auf = auftrag(&mut a, 7, b"prompt", b"prompt");
        // Ein Byte im Geheimtext kippen: das Tag traegt nicht mehr.
        let n = auf.prompt_versiegelt.len();
        auf.prompt_versiegelt[n - 1] ^= 1;
        assert_eq!(
            a.werk.rechne(&auf),
            Inferenzantwort::Abgelehnt { sitzung: 7 }
        );
        assert_eq!(a.werk.letzter_grund(), Some(Abweisungsgrund::NichtEntsiegelbar));
        assert_eq!(a.gesehen.load(Ordering::SeqCst), 0);
    }
}
