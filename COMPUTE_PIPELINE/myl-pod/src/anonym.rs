//! **Anonyme Aufträge im Shard** (2026-12-05, Konzept getrennte Kenntnis,
//! Stufe G5).
//!
//! # ⚑ Was hier geschieht
//!
//! Der Nutzer hat seinen Prompt in einen Einweg-Umschlag gelegt
//! (`myl_siegel::einweg`), den nur dieser Shard öffnet; das Gateway kennt
//! den Nutzer, sieht aber nur Geheimtext, und reicht den Umschlag über den
//! Knoten herein. Hier wird er geöffnet und geprüft, gerechnet wird im
//! Klartext, und die Antwort geht **in Stücken** zurück, jedes auf dem
//! Rückweg versiegelt, den nur der Nutzer öffnet.
//!
//! # ⚑ Höchstens ein Stück voraus
//!
//! Bezahlt wird jedes Stück nach Erhalt. Der Knoten fragt Stück `n` erst an,
//! wenn die davor bezahlt sind; der Shard rechnet währenddessen höchstens
//! ein Stück weiter ([`crate::coordinator::Fluss`]). Bleibt die nächste
//! Anfrage aus, hält er nach [`FREIGABE_FRIST`] an: Mehr als ein Stück
//! rechnet niemand umsonst.
//!
//! # ⚑ Geprüft wird vor dem Rechnen
//!
//! - Die **Prompt-Token** dreifach: die offene Angabe, nach der das Gateway
//!   die Anzahlung bemass, die versiegelte des Nutzers und die eigene
//!   Zählung. Stimmen sie nicht, wird nicht gerechnet; die Anzahlung geht
//!   bei der Gegenrechnung an den Kanal zurück, weil kein Pod sie belegt.
//! - Die **gesalzene Bindung** gegen Salz und Prompt aus dem Umschlag.
//! - **Wiedereinspielung:** derselbe Umschlag (sein Kopf) je Epoche einmal.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use myl_siegel::einweg::Rueckweg;
use myl_types::freigabe::{Anfrageinhalt, Stueckinhalt, Stueckmeldung, STUECK_TOKEN};
use myl_types::inferenzauftrag::{Inferenzantwort, Inferenzauftrag};
use myl_types::ortsleitung::Ortsantwort;

use crate::entsiegelung::{Abweisungsgrund, Klartextwerk};

/// Wie lange der Shard auf die Anfrage des nächsten Stücks wartet, bevor er
/// anhält.
pub const FREIGABE_FRIST: Duration = Duration::from_secs(60);

/// Wie lange der Knoten auf ein Stück wartet.
pub const STUECK_FRIST: Duration = Duration::from_secs(600);

#[derive(Default)]
struct Laufzustand {
    stuecke: Vec<Stueckmeldung>,
    /// Das höchste angefragte Stück: alle davor sind bezahlt.
    angefordert: u32,
    /// Wie viele Token schon in Stücken stehen, und ihr Text.
    ausgegeben: usize,
    text_bis: String,
    fertig: bool,
    angehalten: bool,
    abgelehnt: Option<Inferenzantwort>,
}

struct Lauf {
    zustand: Mutex<Laufzustand>,
    cv: Condvar,
    rueckweg: Rueckweg,
    antwortnonce: [u8; 32],
    anfrage: u64,
}

impl Lauf {
    /// Versiegelt die Token `von..bis` als nächstes Stück.
    fn stueck(&self, z: &mut Laufzustand, werk: &dyn Klartextwerk, alle: &[u32], bis: usize, letztes: bool, segment: Option<myl_types::ids::SegmentId>) {
        let token = alle[z.ausgegeben..bis].to_vec();
        let ganz = werk.text(&alle[..bis]).unwrap_or_default();
        let text = match ganz.strip_prefix(z.text_bis.as_str()) {
            Some(neu) => neu.to_string(),
            None => ganz.clone(),
        };
        z.text_bis = ganz;
        let nummer = z.stuecke.len() as u32;
        let inhalt = Stueckinhalt { token: token.clone(), text, segment };
        let klartext = borsh::to_vec(&inhalt).unwrap_or_default();
        let umschlag = self.rueckweg.stueck_schliessen(&self.antwortnonce, nummer, letztes, &klartext);
        z.stuecke.push(Stueckmeldung { anfrage: self.anfrage, nummer, token: token.len() as u32, letztes, umschlag });
        z.ausgegeben = bis;
    }
}

/// Die laufenden anonymen Aufträge eines Shards.
#[derive(Default)]
pub struct Anonymlaeufe {
    laeufe: Mutex<BTreeMap<u64, Arc<Lauf>>>,
    /// Die Köpfe der Umschläge dieser Epoche.
    gesehen: Mutex<BTreeSet<[u8; 32]>>,
}

impl Anonymlaeufe {
    /// Am Epochenwechsel: die gesehenen Köpfe vergessen (der Schlüssel der
    /// alten Epoche öffnet nichts mehr).
    pub fn epoche_wechseln(&self) {
        if let Ok(mut g) = self.gesehen.lock() {
            g.clear();
        }
    }

    /// ⚑ **Beginnt einen anonymen Auftrag** und gibt das erste Stück oder die
    /// Ablehnung. `klartext` und `rueckweg` stammen aus dem geöffneten
    /// Umschlag, `kennung` ist sein Kopf.
    pub fn starten(
        &self,
        werk: Arc<dyn Klartextwerk>,
        auftrag: &Inferenzauftrag,
        prompt_token: u64,
        klartext: &[u8],
        rueckweg: Rueckweg,
        kennung: [u8; 32],
    ) -> Result<Ortsantwort, Abweisungsgrund> {
        let inhalt: Anfrageinhalt = borsh::from_slice(klartext).map_err(|_| Abweisungsgrund::NichtEntsiegelbar)?;
        if inhalt.prompt_token != prompt_token || werk.prompt_token(&inhalt.prompt).is_some_and(|n| n != prompt_token) {
            return Err(Abweisungsgrund::PromptTokenFalsch);
        }
        if inhalt.nummer != auftrag.sitzung
            || auftrag.bindung.sitzung != auftrag.sitzung
            || !auftrag.bindung.passt_gesalzen(&inhalt.salz, &inhalt.prompt)
        {
            return Err(Abweisungsgrund::BindungPasstNicht);
        }
        if !self.gesehen.lock().map_err(|_| Abweisungsgrund::Wiedereinspielung)?.insert(kennung) {
            return Err(Abweisungsgrund::Wiedereinspielung);
        }
        let lauf = Arc::new(Lauf {
            zustand: Mutex::new(Laufzustand::default()),
            cv: Condvar::new(),
            rueckweg,
            antwortnonce: Rueckweg::antwortnonce_ziehen(),
            anfrage: auftrag.sitzung,
        });
        {
            let mut l = self.laeufe.lock().map_err(|_| Abweisungsgrund::Wiedereinspielung)?;
            if l.contains_key(&auftrag.sitzung) {
                return Err(Abweisungsgrund::Wiedereinspielung);
            }
            l.insert(auftrag.sitzung, Arc::clone(&lauf));
        }
        let mut eigen = auftrag.clone();
        eigen.max_token = eigen.max_token.min(inhalt.max_token.max(1));
        let prompt = inhalt.prompt;
        let (l2, w2) = (Arc::clone(&lauf), Arc::clone(&werk));
        let fluss: Arc<crate::coordinator::Fluss<'static>> = Arc::new(move |alle: &[u32]| {
            let Ok(mut z) = l2.zustand.lock() else {
                return false;
            };
            // Ganze Stücke ausgeben; eine Wiederholung (Fund 654) sieht die
            // schon ausgegebenen Token noch einmal und gibt nichts neu aus.
            while alle.len() >= z.ausgegeben + STUECK_TOKEN as usize && !z.angehalten {
                let bis = z.ausgegeben + STUECK_TOKEN as usize;
                l2.stueck(&mut z, &*w2, alle, bis, false, None);
                l2.cv.notify_all();
            }
            // Höchstens ein Stück voraus.
            while z.stuecke.len() as u32 > z.angefordert + 1 && !z.angehalten {
                let (neu, frist) = match l2.cv.wait_timeout(z, FREIGABE_FRIST) {
                    Ok(x) => x,
                    Err(_) => return false,
                };
                z = neu;
                if frist.timed_out() && z.stuecke.len() as u32 > z.angefordert + 1 {
                    z.angehalten = true;
                }
            }
            !z.angehalten
        });
        let (l3, w3) = (Arc::clone(&lauf), Arc::clone(&werk));
        let gestartet = std::thread::Builder::new().name(format!("anonym-{}", auftrag.sitzung)).spawn(move || {
            let antwort = w3.rechne_mit_fluss(&eigen, &prompt, fluss);
            let Ok(mut z) = l3.zustand.lock() else {
                return;
            };
            match antwort {
                // Der Rest in Stücken, das letzte mit Endmarke und Segment.
                // Ein Werk ohne Flusssteuerung liefert hier alles auf einmal.
                Inferenzantwort::Ergebnis { token, segment, .. } if !z.angehalten && token.len() >= z.ausgegeben => {
                    while token.len() > z.ausgegeben + STUECK_TOKEN as usize {
                        let bis = z.ausgegeben + STUECK_TOKEN as usize;
                        l3.stueck(&mut z, &*w3, &token, bis, false, None);
                    }
                    l3.stueck(&mut z, &*w3, &token, token.len(), true, Some(segment));
                }
                Inferenzantwort::Ergebnis { .. } => {}
                andere => {
                    if z.stuecke.is_empty() {
                        z.abgelehnt = Some(andere);
                    }
                }
            }
            z.fertig = true;
            l3.cv.notify_all();
        });
        if gestartet.is_err() {
            self.entfernen(auftrag.sitzung);
            return Err(Abweisungsgrund::NichtEntsiegelbar);
        }
        Ok(self.warten(auftrag.sitzung, &lauf, 0))
    }

    /// Stück `nummer`; alle davor sind bezahlt.
    pub fn weiter(&self, sitzung: u64, nummer: u32) -> Ortsantwort {
        let Some(lauf) = self.laeufe.lock().ok().and_then(|l| l.get(&sitzung).cloned()) else {
            return Ortsantwort::Inferenz(Inferenzantwort::Abgelehnt { sitzung });
        };
        if let Ok(mut z) = lauf.zustand.lock() {
            z.angefordert = z.angefordert.max(nummer);
            lauf.cv.notify_all();
        }
        self.warten(sitzung, &lauf, nummer)
    }

    fn warten(&self, sitzung: u64, lauf: &Lauf, nummer: u32) -> Ortsantwort {
        let Ok(mut z) = lauf.zustand.lock() else {
            return Ortsantwort::Inferenz(Inferenzantwort::Abgelehnt { sitzung });
        };
        while z.stuecke.len() as u32 <= nummer && !z.fertig {
            match lauf.cv.wait_timeout(z, STUECK_FRIST) {
                Ok((neu, frist)) => {
                    z = neu;
                    if frist.timed_out() {
                        break;
                    }
                }
                Err(_) => return Ortsantwort::Inferenz(Inferenzantwort::Abgelehnt { sitzung }),
            }
        }
        let antwort = match z.stuecke.get(nummer as usize) {
            Some(s) => Ortsantwort::Stueck(s.clone()),
            None => Ortsantwort::Inferenz(z.abgelehnt.clone().unwrap_or(Inferenzantwort::Abgelehnt { sitzung })),
        };
        let vorbei = matches!(&antwort, Ortsantwort::Stueck(s) if s.letztes) || matches!(antwort, Ortsantwort::Inferenz(_));
        drop(z);
        if vorbei {
            self.entfernen(sitzung);
        }
        antwort
    }

    fn entfernen(&self, sitzung: u64) {
        if let Ok(mut l) = self.laeufe.lock() {
            l.remove(&sitzung);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entsiegelung::{Entsiegelndes, Gegenstellen};
    use crate::ortsdienst::Rechenwerk;
    use myl_siegel::{Endpunkt, Epochenschluessel, Gegenpunkte, Sitzungen};
    use myl_types::hash::Hash;
    use myl_types::ids::{EpochId, PodId, SegmentId};
    use myl_types::sitzung::Anfragebindung;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const POD: [u8; 32] = [9; 32];

    struct Keiner;
    impl Gegenstellen for Keiner {
        fn nachschlagen(&self, _sitzung: u64) -> Option<(Endpunkt, Gegenpunkte)> {
            None
        }
    }

    /// Erzeugt Token einzeln bis zum Deckel und zählt, wie viele.
    struct Fliesswerk {
        erzeugt: Arc<AtomicUsize>,
    }

    impl Klartextwerk for Fliesswerk {
        fn rechne(&self, auftrag: &Inferenzauftrag, prompt: &[u8]) -> Inferenzantwort {
            self.rechne_mit_fluss(auftrag, prompt, Arc::new(|_: &[u32]| true))
        }
        fn rechne_mit_fluss(&self, auftrag: &Inferenzauftrag, prompt: &[u8], fluss: Arc<crate::coordinator::Fluss<'static>>) -> Inferenzantwort {
            let mut token = Vec::new();
            for i in 0..auftrag.max_token {
                token.push(1000 + i);
                self.erzeugt.fetch_add(1, Ordering::SeqCst);
                if !fluss(&token) {
                    break;
                }
            }
            Inferenzantwort::Ergebnis { sitzung: auftrag.sitzung, token, segment: SegmentId::new([4; 32]), prompt_token: prompt.len() as u64, text: String::new() }
        }
        fn prompt_token(&self, prompt: &[u8]) -> Option<u64> {
            Some(prompt.len() as u64)
        }
        fn text(&self, token: &[u32]) -> Option<String> {
            Some(token.iter().map(|t| format!("t{t} ")).collect())
        }
        fn pipeline(&self) -> Hash {
            Hash::sha256(b"probe-pipeline")
        }
        fn shards(&self) -> u32 {
            1
        }
    }

    fn shard() -> (Entsiegelndes, Gegenpunkte, Arc<AtomicUsize>) {
        let s = Epochenschluessel::probe(EpochId(1), [2; 32]);
        let punkte = Gegenpunkte { punkt: s.punkt(), kapselpunkt: s.kapselpunkt() };
        let erzeugt = Arc::new(AtomicUsize::new(0));
        let e = Entsiegelndes::neu(
            PodId::new(POD),
            Endpunkt::aus_bytes([2; 32]),
            Sitzungen::neu(Endpunkt::aus_bytes([2; 32]), s),
            Box::new(Keiner),
            Box::new(Fliesswerk { erzeugt: Arc::clone(&erzeugt) }),
        );
        (e, punkte, erzeugt)
    }

    /// Was der Nutzer baut: Inhalt, Umschlag, Auftrag mit gesalzener Bindung.
    fn anfrage(punkte: &Gegenpunkte, nummer: u64, prompt: &[u8], gezaehlt: u64, max_token: u32) -> (Inferenzauftrag, Rueckweg) {
        let salz = [7u8; 32];
        let inhalt = Anfrageinhalt { nummer, salz, prompt: prompt.to_vec(), prompt_token: gezaehlt, max_token };
        let (roh, rueckweg) = myl_siegel::einweg::anfrage_schliessen(punkte, EpochId(1), PodId::new(POD), &borsh::to_vec(&inhalt).expect("kodieren")).expect("schliessen");
        let auftrag = Inferenzauftrag {
            sitzung: nummer,
            bindung: Anfragebindung::gesalzen(nummer, &salz, prompt, EpochId(1)),
            prompt_versiegelt: roh,
            max_token,
            pipeline: Hash::sha256(b"probe-pipeline"),
            hoechstens: u64::MAX,
        };
        (auftrag, rueckweg)
    }

    fn stueck(a: Ortsantwort) -> Stueckmeldung {
        match a {
            Ortsantwort::Stueck(s) => s,
            andere => panic!("kein Stück: {andere:?}"),
        }
    }

    /// ⚑ **Stück für Stück, höchstens eines voraus, nur der Nutzer liest.**
    #[test]
    fn stueck_fuer_stueck_und_hoechstens_eines_voraus() {
        let (shard, punkte, erzeugt) = shard();
        let (auftrag, rueckweg) = anfrage(&punkte, 0xfeed, b"zwoelf bytes", 12, 64);
        let s0 = stueck(shard.anonym_starten(&auftrag, 12));
        assert_eq!((s0.nummer, s0.token, s0.letztes), (0, 16, false));
        // Ohne Anfrage des nächsten Stücks rechnet der Shard nur eines voraus.
        std::thread::sleep(Duration::from_millis(200));
        assert!(erzeugt.load(Ordering::SeqCst) <= 2 * STUECK_TOKEN as usize + 1, "{} Token gerechnet", erzeugt.load(Ordering::SeqCst));
        let mut leser = myl_siegel::einweg::Antwortleser::neu(rueckweg);
        let mut token = 0usize;
        let lesen = |s: &Stueckmeldung, leser: &mut myl_siegel::einweg::Antwortleser| {
            let inhalt: Stueckinhalt = borsh::from_slice(&leser.lesen(&s.umschlag).expect("öffnen")).expect("Inhalt");
            assert_eq!(inhalt.token.len() as u32, s.token, "die offene Zahl lügt");
            inhalt
        };
        token += lesen(&s0, &mut leser).token.len();
        // Vier volle Stücke, dann ein leeres mit Endmarke und Segment: Bei
        // genau 64 Token weiss der Shard erst nach dem vierten, dass nichts
        // mehr kommt; das leere Stück kostet nichts.
        for n in 1..=4 {
            let s = stueck(shard.anonym_weiter(0xfeed, n));
            assert_eq!(s.nummer, n);
            let inhalt = lesen(&s, &mut leser);
            token += inhalt.token.len();
            assert_eq!(s.letztes, n == 4);
            if n == 4 {
                assert!(inhalt.segment.is_some() && inhalt.token.is_empty());
            }
        }
        assert_eq!(token, 64);
        assert!(leser.fertig());
        assert!(matches!(shard.anonym_weiter(0xfeed, 5), Ortsantwort::Inferenz(Inferenzantwort::Abgelehnt { .. })), "nach dem Ende");
    }

    /// ⛔️ **Falsch gezählt, falsch gebunden, wiedereingespielt: nichts
    /// gerechnet.**
    #[test]
    fn falsch_gezaehlt_gebunden_oder_wiederholt_rechnet_nichts() {
        let (shard, punkte, erzeugt) = shard();
        let abgelehnt = |a: Ortsantwort| matches!(a, Ortsantwort::Inferenz(Inferenzantwort::Abgelehnt { .. }));
        // Offen 11, versiegelt 11, gezählt 12.
        let (a, _) = anfrage(&punkte, 1, b"zwoelf bytes", 11, 16);
        assert!(abgelehnt(shard.anonym_starten(&a, 11)));
        // Offen 13, versiegelt 12.
        let (a, _) = anfrage(&punkte, 2, b"zwoelf bytes", 12, 16);
        assert!(abgelehnt(shard.anonym_starten(&a, 13)));
        // Bindung mit anderem Salz.
        let (mut a, _) = anfrage(&punkte, 3, b"zwoelf bytes", 12, 16);
        a.bindung = Anfragebindung::gesalzen(3, &[8; 32], b"zwoelf bytes", EpochId(1));
        assert!(abgelehnt(shard.anonym_starten(&a, 12)));
        assert_eq!(erzeugt.load(Ordering::SeqCst), 0, "es wurde gerechnet");
        // Eine andere Nummer als die versiegelte des Nutzers.
        let (mut a, _) = anfrage(&punkte, 6, b"zwoelf bytes", 12, 16);
        a.sitzung = 7;
        a.bindung.sitzung = 7;
        assert!(abgelehnt(shard.anonym_starten(&a, 12)), "Nummer vom Gateway neu gezogen");
        // Derselbe Umschlag zweimal.
        let (a, _) = anfrage(&punkte, 4, b"zwoelf bytes", 12, 16);
        assert!(matches!(shard.anonym_starten(&a, 12), Ortsantwort::Stueck(_)));
        let mut b = a.clone();
        b.sitzung = 5;
        b.bindung.sitzung = 5;
        assert!(abgelehnt(shard.anonym_starten(&b, 12)), "Wiedereinspielung");
    }
}
