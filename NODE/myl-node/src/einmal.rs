//! ⚑ **Dieselbe Anfrage an der Tür heißt eine Rechnung** (Fund 727,
//! Auftragslauf vom 2026-11-24).
//!
//! 📌 Die Tür wartet höchstens `ortsklient::TUERFRIST` (540 s) auf den
//! Ortsdienst und meldet dann „kein Pod hat gerechnet“; der Klient setzt nach
//! 15 s neu an (`myl_client::tuerweg::WIEDERHOLUNG`). Der Ortsdienst rechnete
//! die erste Anfrage aber weiter, und der neue Anlauf begann dieselbe Runde
//! ein zweites, dann ein drittes Mal: Im Kurzlauf rechneten Sitzung 4, 5 und
//! 6 mit derselben Eingabe gleichzeitig, die dreifache Last auf denselben
//! Pods, und keine wurde fertig.
//!
//! Hier läuft eine Rechnung je Schlüssel als eigene Aufgabe, unabhängig davon,
//! wer gerade wartet. ⚑ **Ihr Ergebnis geht an genau einen**: Wer mit demselben
//! Schlüssel kommt, nachdem der Wartende in seine Frist gelaufen und gegangen
//! ist, übernimmt sie, solange sie läuft oder ihr Ergebnis noch [`AUFHEBEN`]
//! lang liegt. Ist das Ergebnis ausgeliefert, ist es vergessen, und dieselbe
//! Frage danach ist eine neue Anfrage mit eigener Rechnung; ebenso eine, die
//! kommt, während ein anderer noch wartet. 📌 Die erste Fassung gab ein
//! Ergebnis 180 s lang an jeden mit demselben Schlüssel: Zwei Anfragen
//! teilten sich ein Segment und wurden zweimal abgebucht (Probe `gesamtlauf`
//! im Testclient). Das deckt sich mit Fund 717: Was angefangen ist, wird zu
//! Ende gerechnet. ⚑ Abgebucht wird seit 2026-12-06 in der Rechnung selbst,
//! einmal je Rechnung: was fertig ist, auch wenn es niemand mehr abholt, und
//! was bis zum Abbruch gerechnet war. Was der Pod nicht abschliessen konnte,
//! kostet nichts.

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::watch;

/// So lange liegt ein Ergebnis, das niemand abgeholt hat, für einen neuen
/// Anlauf bereit: länger als die Pausen des Klienten zusammen (15, 30, 60 s).
///
/// ⛔️ **Fund 730 (2026-11-25): Solange auch läuft eine Rechnung ohne
/// Wartenden weiter, dann wird sie abgebrochen.** Bis hierher rechnete sie zu
/// Ende, auch wenn der Klient längst aufgegeben hatte: Im langen
/// Auftragslauf rechnete der Ortsdienst die letzte Runde des ersten
/// Auftrags noch 27 Minuten in den zweiten hinein, über zwei Epochen, auf
/// denselben Pods. Mit der Aufgabe fällt die Leitung zum Ortsdienst, und der
/// hält die Sitzung an.
///
/// ⚑ **Seit 2026-12-06 sagt `Einmal` der Rechnung den Abbruch, statt sie
/// fallen zu lassen** ([`Einmal::holen`]): Die Tür bricht beim Ortsdienst
/// ausdrücklich ab, bekommt, was bis dahin gerechnet ist, und bucht es ab.
/// Ein Lauf, den der Nutzer anfing und aufgab, wird bezahlt.
pub const AUFHEBEN: Duration = Duration::from_secs(180);

/// Eine Rechnung, die läuft oder deren Ergebnis noch nicht ausgeliefert ist.
struct Lauf<V> {
    kennung: u64,
    rx: watch::Receiver<Option<V>>,
    /// Ob gerade jemand auf sie wartet.
    wartet: bool,
    /// Wie oft ein Wartender sie verlassen hat; die Uhr nach dem Verlassen
    /// bricht nur ab, wenn seitdem niemand kam und ging.
    verlassen: u64,
    /// Bricht die Rechnung ab (Fund 730).
    abbruch: Arc<tokio::sync::Notify>,
}

type Laeufe<K, V> = Arc<Mutex<HashMap<K, Lauf<V>>>>;

/// Laufende und noch nicht ausgelieferte Rechnungen je Schlüssel.
pub struct Einmal<K, V> {
    laufend: Laeufe<K, V>,
    aufheben: Duration,
    naechste: std::sync::atomic::AtomicU64,
}

impl<K, V> Default for Einmal<K, V> {
    fn default() -> Self {
        Self::mit_aufheben_intern(AUFHEBEN)
    }
}

impl<K, V> Einmal<K, V> {
    fn mit_aufheben_intern(aufheben: Duration) -> Self {
        Self { laufend: Arc::new(Mutex::new(HashMap::new())), aufheben, naechste: std::sync::atomic::AtomicU64::new(0) }
    }
}

fn sperre<K, V>(l: &Laeufe<K, V>) -> std::sync::MutexGuard<'_, HashMap<K, Lauf<V>>> {
    l.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Wie [`Einmal::holen`] ausging.
#[derive(Debug, PartialEq, Eq)]
pub enum Geholt<V> {
    /// Das Ergebnis, und ob diese Anfrage die Rechnung begonnen hat.
    Fertig { wert: V, begonnen: bool },
    /// Die Frist lief ab; die Rechnung läuft weiter, ein neuer Anlauf mit
    /// demselben Schlüssel wartet auf sie.
    Frist,
}

impl<K, V> Einmal<K, V>
where
    K: Hash + Eq + Clone + Send + 'static,
    V: Clone + Send + Sync + 'static,
{
    /// Mit einer anderen Aufbewahrung (für Proben).
    pub fn mit_aufheben(aufheben: Duration) -> Self {
        Self::mit_aufheben_intern(aufheben)
    }

    /// Das Ergebnis zu `schluessel`, höchstens `frist` lang gewartet. Liegt
    /// zu diesem Schlüssel eine Rechnung, auf die niemand mehr wartet,
    /// übernimmt diese Anfrage sie, und `rechnen` wird nicht gerufen; sonst
    /// beginnt `rechnen(abbruch)` eine als eigene Aufgabe.
    ///
    /// ⚑ **Abgebrochen wird über `abbruch`** (2026-12-06): Wartet niemand
    /// mehr, meldet `Einmal` es dort, und die Rechnung entscheidet, wie sie
    /// endet; ihr Wert geht an niemanden. Bis dahin wurde sie fallen gelassen,
    /// samt ihrer Leitung, und was gerechnet war, blieb unbezahlt.
    pub async fn holen<F, Fut>(&self, schluessel: K, frist: Duration, rechnen: F) -> Geholt<V>
    where
        F: FnOnce(Arc<tokio::sync::Notify>) -> Fut,
        Fut: Future<Output = V> + Send + 'static,
    {
        let (kennung, mut rx, begonnen, allein) = {
            let mut l = sperre(&self.laufend);
            match l.get_mut(&schluessel).filter(|lauf| !lauf.wartet) {
                Some(lauf) => {
                    lauf.wartet = true;
                    (Some(lauf.kennung), lauf.rx.clone(), false, None)
                }
                None => {
                    let (tx, rx) = watch::channel(None);
                    let kennung = self.naechste.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    // Wartet schon jemand auf eine andere Rechnung desselben
                    // Schlüssels, ist dies eine eigene Anfrage, und sie steht
                    // nicht zur Übernahme.
                    let eingetragen = !l.contains_key(&schluessel);
                    let abbruch = Arc::new(tokio::sync::Notify::new());
                    if eingetragen {
                        l.insert(schluessel.clone(), Lauf { kennung, rx: rx.clone(), wartet: true, verlassen: 0, abbruch: Arc::clone(&abbruch) });
                    }
                    let (laufend, aufheben, k) = (Arc::clone(&self.laufend), self.aufheben, schluessel.clone());
                    let fut = rechnen(Arc::clone(&abbruch));
                    tokio::spawn(async move {
                        // Abgebrochen endet die Rechnung selbst (sie hört
                        // `abbruch`); ihr Wert geht dann an niemanden.
                        let wert = fut.await;
                        let _ = tx.send(Some(wert));
                        if eingetragen {
                            tokio::time::sleep(aufheben).await;
                            let mut l = sperre(&laufend);
                            if l.get(&k).is_some_and(|lauf| lauf.kennung == kennung) {
                                l.remove(&k);
                            }
                        }
                    });
                    // Nicht eingetragen kann sie niemand übernehmen; geht
                    // ihr Wartender, bricht sie sofort ab.
                    (eingetragen.then_some(kennung), rx, true, (!eingetragen).then_some(abbruch))
                }
            }
        };
        // ⚑ **Geht der Wartende, wird aufgeräumt, auch wenn sein Future
        //   fallen gelassen wird** (2026-12-06): Schliesst der Nutzer die
        //   Verbindung, lässt der Server die Anfrage fallen, und die
        //   Buchführung danach liefe nie. Die Rechnung stünde dann für immer
        //   als „wartet“ da, rechnete zu Ende und würde voll abgebucht,
        //   obwohl der Nutzer früh abbrach. Jetzt gilt das wie eine
        //   abgelaufene Frist: frei zur Übernahme, nach der Aufbewahrung
        //   abgebrochen, bezahlt wird, was bis dahin gerechnet ist.
        let mut wartender = Wartender {
            laufend: Arc::clone(&self.laufend),
            aufheben: self.aufheben,
            schluessel: Some(schluessel),
            kennung,
            allein,
            ausgeliefert: false,
        };
        let warten = async {
            loop {
                if let Some(v) = rx.borrow_and_update().clone() {
                    return Some(v);
                }
                if rx.changed().await.is_err() {
                    return rx.borrow().clone();
                }
            }
        };
        let geholt = match tokio::time::timeout(frist, warten).await {
            Ok(Some(wert)) => Geholt::Fertig { wert, begonnen },
            _ => Geholt::Frist,
        };
        wartender.ausgeliefert = matches!(geholt, Geholt::Fertig { .. });
        drop(wartender);
        geholt
    }
}

/// Der Wartende einer Rechnung; räumt auf, wenn er geht ([`Einmal::holen`]).
struct Wartender<K, V>
where
    K: Hash + Eq + Clone + Send + 'static,
    V: Send + Sync + 'static,
{
    laufend: Laeufe<K, V>,
    aufheben: Duration,
    schluessel: Option<K>,
    /// Die Kennung, wenn die Rechnung zur Übernahme eingetragen ist.
    kennung: Option<u64>,
    /// Der Abbruch einer Rechnung, die niemand übernehmen kann.
    allein: Option<Arc<tokio::sync::Notify>>,
    ausgeliefert: bool,
}

impl<K, V> Drop for Wartender<K, V>
where
    K: Hash + Eq + Clone + Send + 'static,
    V: Send + Sync + 'static,
{
    fn drop(&mut self) {
        let Some(schluessel) = self.schluessel.take() else { return };
        // Ausgeliefert: vergessen. Gegangen: frei zur Übernahme.
        if let Some(kennung) = self.kennung {
            let mut l = sperre(&self.laufend);
            if l.get(&schluessel).is_some_and(|lauf| lauf.kennung == kennung) {
                if self.ausgeliefert {
                    l.remove(&schluessel);
                } else if let Some(lauf) = l.get_mut(&schluessel) {
                    lauf.wartet = false;
                    lauf.verlassen += 1;
                    let (laufend, aufheben, k, verlassen) = (Arc::clone(&self.laufend), self.aufheben, schluessel.clone(), lauf.verlassen);
                    let nach_der_aufbewahrung = async move {
                        tokio::time::sleep(aufheben).await;
                        let mut l = sperre(&laufend);
                        let verwaist = l.get(&k).is_some_and(|lauf| lauf.kennung == kennung && !lauf.wartet && lauf.verlassen == verlassen);
                        if verwaist {
                            if let Some(lauf) = l.remove(&k) {
                                lauf.abbruch.notify_one();
                            }
                        }
                    };
                    match tokio::runtime::Handle::try_current() {
                        Ok(h) => {
                            h.spawn(nach_der_aufbewahrung);
                        }
                        // Ohne Laufzeit keine Uhr: dann gleich abbrechen.
                        Err(_) => {
                            if let Some(lauf) = l.remove(&schluessel) {
                                lauf.abbruch.notify_one();
                            }
                        }
                    }
                }
            }
        }
        if let (false, Some(a)) = (self.ausgeliefert, &self.allein) {
            a.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Zwei gleichzeitige Anfragen mit demselben Schlüssel sind zwei
    /// Anfragen: Solange die erste wartet, rechnet die zweite für sich, und
    /// jede bekommt ihr eigenes Ergebnis. Nacheinander ebenso: Ein
    /// ausgeliefertes Ergebnis ist vergessen (Probe `gesamtlauf`).
    #[tokio::test]
    async fn zwei_anfragen_rechnen_zweimal() {
        let e: Arc<Einmal<u8, u32>> = Arc::new(Einmal::default());
        let gerechnet = Arc::new(AtomicUsize::new(0));
        let anfrage = |e: Arc<Einmal<u8, u32>>, g: Arc<AtomicUsize>| async move {
            e.holen(1, Duration::from_secs(5), move |_| async move {
                g.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(200)).await;
                42
            })
            .await
        };
        let (a, b) = tokio::join!(anfrage(Arc::clone(&e), Arc::clone(&gerechnet)), anfrage(Arc::clone(&e), Arc::clone(&gerechnet)));
        assert_eq!(gerechnet.load(Ordering::SeqCst), 2, "eine Rechnung für zwei wartende Anfragen");
        for g in [a, b] {
            assert_eq!(g, Geholt::Fertig { wert: 42, begonnen: true });
        }
        assert_eq!(anfrage(Arc::clone(&e), Arc::clone(&gerechnet)).await, Geholt::Fertig { wert: 42, begonnen: true });
        assert_eq!(gerechnet.load(Ordering::SeqCst), 3, "ein ausgeliefertes Ergebnis ging ein zweites Mal hinaus");
    }

    /// 📌 Fund 727 nachgestellt: Die erste Anfrage gibt nach ihrer Frist auf,
    /// die Rechnung läuft weiter, und der neue Anlauf nach einer Pause
    /// bekommt ihr Ergebnis, ohne eine zweite zu beginnen. Danach ist es
    /// vergessen; ein anderer Schlüssel rechnet für sich; ein nicht
    /// abgeholtes Ergebnis liegt nur die Aufbewahrung lang.
    #[tokio::test]
    async fn ein_neuer_anlauf_nach_der_frist_holt_die_laufende() {
        let e: Einmal<u8, u32> = Einmal::mit_aufheben(Duration::from_millis(400));
        let gerechnet = Arc::new(AtomicUsize::new(0));
        let rechne = |g: Arc<AtomicUsize>, wert: u32| {
            move |_| async move {
                g.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(300)).await;
                wert
            }
        };
        assert_eq!(e.holen(1, Duration::from_millis(50), rechne(Arc::clone(&gerechnet), 7)).await, Geholt::Frist);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            e.holen(1, Duration::from_secs(5), rechne(Arc::clone(&gerechnet), 99)).await,
            Geholt::Fertig { wert: 7, begonnen: false }
        );
        assert_eq!(gerechnet.load(Ordering::SeqCst), 1, "der neue Anlauf hat neu gerechnet");
        // Ausgeliefert ist vergessen: dieselbe Frage rechnet neu.
        assert_eq!(e.holen(1, Duration::from_secs(5), rechne(Arc::clone(&gerechnet), 9)).await, Geholt::Fertig { wert: 9, begonnen: true });
        assert_eq!(e.holen(2, Duration::from_secs(5), rechne(Arc::clone(&gerechnet), 8)).await, Geholt::Fertig { wert: 8, begonnen: true });
        // Ein Ergebnis, das niemand abholte, liegt nur [`AUFHEBEN`] lang.
        assert_eq!(e.holen(3, Duration::from_millis(50), rechne(Arc::clone(&gerechnet), 5)).await, Geholt::Frist);
        tokio::time::sleep(Duration::from_millis(1_000)).await;
        assert_eq!(e.holen(3, Duration::from_secs(5), rechne(Arc::clone(&gerechnet), 6)).await, Geholt::Fertig { wert: 6, begonnen: true });
        assert_eq!(gerechnet.load(Ordering::SeqCst), 5);
    }

    /// ⛔️ Fund 730: Eine Rechnung, die niemand mehr übernimmt, fällt nach
    /// der Aufbewahrung, samt dem, was sie hält (die Leitung zum Ortsdienst);
    /// eine, die nicht zur Übernahme steht, fällt mit ihrem Wartenden. Ein
    /// neuer Anlauf vor Ablauf hält sie am Leben. 📌 Gegenprobe ohne Abbruch:
    /// Beide Rechnungen laufen zu Ende.
    #[tokio::test]
    async fn eine_rechnung_ohne_wartenden_faellt_nach_der_aufbewahrung() {
        struct Leitung(Arc<AtomicUsize>);
        impl Drop for Leitung {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let e: Arc<Einmal<u8, u32>> = Arc::new(Einmal::mit_aufheben(Duration::from_millis(200)));
        let (zu_ende, gefallen) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rechne = |dauer: u64| {
            let (z, g) = (Arc::clone(&zu_ende), Arc::clone(&gefallen));
            move |abbruch: Arc<tokio::sync::Notify>| async move {
                let _leitung = Leitung(g);
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_millis(dauer)) => {
                        z.fetch_add(1, Ordering::SeqCst);
                    }
                    () = abbruch.notified() => {}
                }
                1
            }
        };
        // Verlassen und nicht übernommen: fällt nach 200 ms, nicht erst nach
        // 800.
        assert_eq!(e.holen(1, Duration::from_millis(50), rechne(800)).await, Geholt::Frist);
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!((zu_ende.load(Ordering::SeqCst), gefallen.load(Ordering::SeqCst)), (0, 1), "die verwaiste Rechnung lief weiter");
        // Neu angelaufen vor Ablauf: Sie lebt und liefert.
        assert_eq!(e.holen(2, Duration::from_millis(50), rechne(400)).await, Geholt::Frist);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(e.holen(2, Duration::from_secs(5), rechne(400)).await, Geholt::Fertig { wert: 1, begonnen: false });
        assert_eq!(zu_ende.load(Ordering::SeqCst), 1);
        // Eine zweite Rechnung neben einer wartenden steht nicht zur
        // Übernahme: Geht ihr Wartender, fällt sie sofort.
        let (e2, r) = (Arc::clone(&e), rechne(800));
        let erste = tokio::spawn(async move { e2.holen(3, Duration::from_secs(5), r).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(e.holen(3, Duration::from_millis(50), rechne(800)).await, Geholt::Frist);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(gefallen.load(Ordering::SeqCst), 3, "die zweite Rechnung lief weiter");
        assert_eq!(erste.await.expect("erste"), Geholt::Fertig { wert: 1, begonnen: true });
    }

    /// ⚑ **Ein fallen gelassener Wartender zählt wie eine abgelaufene
    /// Frist** (2026-12-06): Schliesst der Nutzer die Verbindung, lässt der
    /// Server die Anfrage fallen. Die Rechnung steht dann zur Übernahme, ein
    /// neuer Anlauf bekommt sie ohne zweite Rechnung, und ohne ihn wird sie
    /// nach der Aufbewahrung abgebrochen und meldet, was sie hat. ⛔️
    /// Gegenprobe: Sie rechnet nicht bis zum Ende weiter.
    #[tokio::test]
    async fn ein_fallen_gelassener_wartender_gibt_frei_und_bricht_ab() {
        let e: Arc<Einmal<u8, u32>> = Arc::new(Einmal::mit_aufheben(Duration::from_millis(200)));
        let (begonnen, abgebrochen, zu_ende) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let rechne = || {
            let (b, a, z) = (Arc::clone(&begonnen), Arc::clone(&abgebrochen), Arc::clone(&zu_ende));
            move |abbruch: Arc<tokio::sync::Notify>| async move {
                b.fetch_add(1, Ordering::SeqCst);
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(3)) => {
                        z.fetch_add(1, Ordering::SeqCst);
                        1
                    }
                    () = abbruch.notified() => {
                        a.fetch_add(1, Ordering::SeqCst);
                        2
                    }
                }
            }
        };
        // Der Nutzer geht: die Anfrage wird fallen gelassen.
        let (e2, r) = (Arc::clone(&e), rechne());
        let anfrage = tokio::spawn(async move { e2.holen(1, Duration::from_secs(10), r).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        anfrage.abort();
        let _ = anfrage.await;
        // Ein neuer Anlauf übernimmt sie, ohne eine zweite zu beginnen.
        assert_eq!(e.holen(1, Duration::from_millis(30), rechne()).await, Geholt::Frist);
        assert_eq!(begonnen.load(Ordering::SeqCst), 1, "eine zweite Rechnung begann");
        // Ohne weiteren Anlauf: nach der Aufbewahrung abgebrochen.
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!((abgebrochen.load(Ordering::SeqCst), zu_ende.load(Ordering::SeqCst)), (1, 0), "die verlassene Rechnung lief weiter");
    }
}

