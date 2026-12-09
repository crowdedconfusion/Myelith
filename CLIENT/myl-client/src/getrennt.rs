//! **Der Klient bei getrennter Kenntnis** (2026-12-05, Konzept getrennte
//! Kenntnis, Stufe G7).
//!
//! # ⚑ Was der Klient selbst prüft und nicht dem Gateway glaubt
//!
//! - **Den Schlüssel des Pods** ([`pod_pruefen`]): Die Epochenankündigung ist
//!   mit BLS und ML-DSA-87 des Miners unterschrieben, und ihr Endpunkt ist
//!   die Kennung des Miners. Ein Gateway, das einen eigenen Kapselpunkt
//!   unterschieben will, braucht die Schlüssel des Miners.
//! - **Den Einstieg** ([`einstieg_waehlen`]): Der Klient wählt den Miner,
//!   dessen Shard seinen Umschlag öffnet, selbst und zufällig aus einer
//!   Minerliste, die zwei unabhängige Quellen gleich nennen
//!   ([`zwei_quellen`]). Ein Gateway kann so keinen verbündeten Einstieg
//!   lenken.
//! - **Die Nummer** zieht der Klient, sie reist versiegelt mit
//!   ([`anfrage_bauen`]); aus ihr folgt der rechnende Pod.
//! - **Was er zahlt** zählt er selbst ([`Antwort::stueck`]): nur Token, die
//!   er in der Hand hat.
//! - **Die Abrechnung**: Die Kette darf nie mehr abgerechnet haben, als er
//!   offengelegt hat ([`abrechnung_traegt`]).
//! - **Die Anonymitätsmenge** ([`anonymitaet_reicht`]): Hat ein Gateway in
//!   einer Epoche zu wenige Nutzer, ist die Zuordnung über Summen leicht.
//!
//! ⚠️ **Noch offen:** die Prüfung der Minerliste und des Gateways gegen ein
//! Prüfpunktzertifikat und Merkle-Beweise aus dem Zustand (leichter Klient
//! mit Zertifikatskette). Bis dahin trägt der Abgleich zweier unabhängiger
//! Quellen, deren eine der Nutzer selbst wählt.

use myl_siegel::einweg::{anfrage_schliessen, Antwortleser, Rueckweg};
use myl_siegel::{Endpunkt, Epochenankuendigung, Gegenpunkte};
use myl_types::freigabe::{stueckpreis, Anfrageinhalt, Stueckinhalt, Stueckmeldung};
use myl_types::hash::Hash;
use myl_types::hashkette::Hashkette;
use myl_types::ids::{EpochId, MinerId, PodId};
use myl_types::inferenzauftrag::Inferenzauftrag;
use myl_types::sitzung::Anfragebindung;

/// So viele Einstiege probiert der Klient je Frage höchstens.
pub const EINSTIEGE_HOECHSTENS: usize = 16;

/// ⚑ **Unter so vielen Nutzern je Epoche warnt der Klient** (Konzept 6.7).
pub const ANONYMITAET_MINDESTENS: usize = 10;

/// ⚑ **Prüft die Ankündigung eines Miners** für diese Epoche: beide
/// Unterschriften, und dass ihr Endpunkt seine Kennung ist. Gibt die
/// Punkte, gegen die versiegelt wird.
pub fn pod_pruefen(ankuendigung: &[u8], miner: &MinerId, epoche: EpochId) -> Result<Gegenpunkte, String> {
    let a: Epochenankuendigung = borsh::from_slice(ankuendigung).map_err(|_| "die Ankündigung ist unlesbar".to_string())?;
    a.pruefe(Endpunkt::aus_bytes(*miner.as_bytes()), epoche).map_err(|f| f.to_string())
}

/// ⚑ **Zwei unabhängige Quellen**: nur, was beide gleich nennen. Eine davon
/// wählt der Nutzer, nicht das Gateway.
pub fn zwei_quellen(a: &[MinerId], b: &[MinerId]) -> Vec<MinerId> {
    let mut x: Vec<MinerId> = a.iter().filter(|m| b.contains(m)).copied().collect();
    x.sort();
    x.dedup();
    x
}

/// Der Einstieg, zufällig aus der abgeglichenen Liste.
pub fn einstieg_waehlen(liste: &[MinerId], zufall: u64) -> Option<MinerId> {
    if liste.is_empty() {
        return None;
    }
    Some(liste[(zufall % liste.len() as u64) as usize])
}

fn zufall<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| format!("kein Zufall: {e}"))?;
    Ok(b)
}

/// ⚑ **Baut eine anonyme Anfrage**: zieht Nummer und Salz, versiegelt den
/// Inhalt für den geprüften Pod und bindet ihn gesalzen. Gibt den Auftrag und
/// den Rückweg, mit dem nur dieser Klient die Antwort öffnet.
///
/// `praefix`: bei einer Übergabe am Epochenrand die schon gelieferten Token
/// (D5); `prompt_token` zählt sie dann mit.
#[allow(clippy::too_many_arguments)]
pub fn anfrage_bauen(
    punkte: &Gegenpunkte,
    epoche: EpochId,
    pod: PodId,
    prompt: &[u8],
    prompt_token: u64,
    max_token: u32,
    pipeline: Hash,
    hoechstens: u64,
    praefix: &[u32],
) -> Result<(Inferenzauftrag, Rueckweg), String> {
    let nummer = u64::from_le_bytes(zufall::<8>()?);
    let salz = zufall::<32>()?;
    let inhalt = Anfrageinhalt { nummer, salz, prompt: prompt.to_vec(), prompt_token, max_token, praefix: praefix.to_vec() };
    let klartext = borsh::to_vec(&inhalt).map_err(|e| e.to_string())?;
    let (umschlag, rueckweg) = anfrage_schliessen(punkte, epoche, pod, &klartext).map_err(|e| e.to_string())?;
    let auftrag = Inferenzauftrag {
        sitzung: nummer,
        bindung: Anfragebindung::gesalzen(nummer, &salz, prompt, epoche),
        prompt_versiegelt: umschlag,
        max_token,
        pipeline,
        hoechstens,
    };
    Ok((auftrag, rueckweg))
}

/// ⚑ **Der Zahler**: die geheime Hashkette des Kanals und wie weit sie
/// offengelegt ist.
pub struct Zahler {
    kette: Hashkette,
    offen: u64,
}

impl Zahler {
    /// Eine neue Kette mit frischem Startwert.
    pub fn neu(laenge: u64) -> Result<Self, String> {
        let start = zufall::<32>()?;
        Self::aus(start, laenge, 0)
    }

    /// Aus einem gespeicherten Startwert, so weit offengelegt.
    pub fn aus(start: [u8; 32], laenge: u64, offen: u64) -> Result<Self, String> {
        Ok(Self { kette: Hashkette::neu(start, laenge).ok_or("Länge ausserhalb der Grenzen")?, offen })
    }

    /// Wurzel und Länge, für die Eröffnung des Kanals.
    pub fn wurzel(&self) -> (Hash, u64) {
        (self.kette.wurzel(), self.kette.laenge())
    }

    /// Wie viel offengelegt ist.
    pub fn gezahlt(&self) -> u64 {
        self.offen
    }

    /// ⚑ **Zahlt `betrag` Credits**: das Glied so viele weiter. `None`, wenn
    /// die Kette nicht reicht.
    pub fn zahlen(&mut self, betrag: u64) -> Option<(u64, Hash)> {
        let neu = self.offen.checked_add(betrag)?;
        let g = self.kette.glied(neu)?;
        self.offen = neu;
        Some((neu, g))
    }
}

/// ⚑ **Die Antwort beim Klienten**: liest Stück für Stück und sagt, was das
/// gelesene Stück kostet, nach eigener Zählung.
pub struct Antwort {
    leser: Antwortleser,
    pub token: Vec<u32>,
    pub text: String,
    /// Stücke, bei denen die offene Zahl des Gateways nicht zum Inhalt
    /// passte: ein Befund gegen das Gateway.
    pub abweichungen: u32,
}

impl Antwort {
    pub fn neu(rueckweg: Rueckweg) -> Self {
        Self { leser: Antwortleser::neu(rueckweg), token: Vec::new(), text: String::new(), abweichungen: 0 }
    }

    /// Ob das letzte Stück gelesen ist.
    pub fn fertig(&self) -> bool {
        self.leser.fertig()
    }

    /// ⚑ Öffnet ein Stück, zählt seine Token und gibt zurück, was es kostet.
    /// ⛔️ Stimmt die offene Zahl des Gateways nicht mit dem Inhalt überein,
    /// zahlt der Klient nach dem Inhalt und vermerkt die Abweichung
    /// ([`Self::abweichungen`]).
    pub fn stueck(&mut self, m: &Stueckmeldung) -> Result<u64, String> {
        let roh = self.leser.lesen(&m.umschlag).map_err(|e| e.to_string())?;
        let inhalt: Stueckinhalt = borsh::from_slice(&roh).map_err(|_| "das Stück ist unlesbar".to_string())?;
        let gezaehlt = inhalt.token.len() as u32;
        if gezaehlt != m.token {
            self.abweichungen += 1;
        }
        self.token.extend_from_slice(&inhalt.token);
        self.text.push_str(&inhalt.text);
        Ok(stueckpreis(m.nummer, gezaehlt))
    }
}

/// ⚑ **Ein Kanal des Nutzers zu einem Gateway**, wie der Klient ihn
/// zwischen zwei Fragen ablegt (`0600`): Sitzung, Gateway, Startwert und
/// Länge der Hashkette, wie weit offengelegt. ⛔️ Der Startwert ist das Geld
/// im Kanal: Wer ihn hat, zahlt.
#[derive(Debug, Clone, PartialEq, Eq, borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct Kanalablage {
    /// Wem der Kanal gehört (die Ablage liegt je Inhaber und Gateway).
    pub inhaber: myl_types::ids::Address,
    pub sitzung: myl_types::ids::SitzungId,
    pub gateway: myl_types::ids::Address,
    pub start: [u8; 32],
    pub laenge: u64,
    pub offen: u64,
    /// Ab dieser Epoche trägt der Kanal nicht mehr: Credits verfallen nach
    /// der Epoche nach dem Kauf (Fund 707), und mit ihnen das Gesperrte.
    pub verfall: u64,
}

impl Kanalablage {
    fn pfad(inhaber: &myl_types::ids::Address, gateway: &myl_types::ids::Address) -> std::path::PathBuf {
        let hex = |a: &myl_types::ids::Address| a.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
        crate::wallet::ordner().join("getrennt").join(format!("{}-{}.kanal", hex(inhaber), hex(gateway)))
    }

    /// Der abgelegte Kanal dieses Inhabers zu diesem Gateway, falls einer da ist.
    pub fn laden(inhaber: &myl_types::ids::Address, gateway: &myl_types::ids::Address) -> Option<Self> {
        borsh::from_slice(&std::fs::read(Self::pfad(inhaber, gateway)).ok()?).ok()
    }

    /// Ablegen (`0600`).
    pub fn ablegen(&self) -> Result<(), String> {
        let p = Self::pfad(&self.inhaber, &self.gateway);
        if let Some(o) = p.parent() {
            std::fs::create_dir_all(o).map_err(|e| e.to_string())?;
        }
            myl_types::geheimdatei::schreiben(&p, &borsh::to_vec(self).map_err(|e| e.to_string())?).map(|_| ()).map_err(|e| e.to_string())
    }

    /// ⚑ **Die Ausfälle eines Gateways** (Entscheidung vom 2026-12-07, S5):
    /// wie oft es einen Einstieg, der laut eigenem Knoten stimmte, nicht
    /// erreicht haben wollte. Neben der Ablage des Kanals, damit ein Wechsel
    /// des Kanals die Zählung nicht löscht.
    pub fn ausfaelle(inhaber: &myl_types::ids::Address, gateway: &myl_types::ids::Address) -> u64 {
        std::fs::read(Self::pfad(inhaber, gateway).with_extension("ausfaelle"))
            .ok()
            .and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok())
            .map_or(0, u64::from_le_bytes)
    }

    /// Einen Ausfall zählen; gibt die neue Zahl.
    pub fn ausfall_zaehlen(inhaber: &myl_types::ids::Address, gateway: &myl_types::ids::Address) -> u64 {
        let n = Self::ausfaelle(inhaber, gateway).saturating_add(1);
        let p = Self::pfad(inhaber, gateway).with_extension("ausfaelle");
        if let Some(o) = p.parent() {
            let _ = std::fs::create_dir_all(o);
        }
        let _ = myl_types::geheimdatei::schreiben(&p, &n.to_le_bytes());
        n
    }
}

/// Wartet bis zu `sekunden`, bis `bedingung` gilt.
fn warten_auf(mut bedingung: impl FnMut() -> bool, sekunden: u64) -> bool {
    for _ in 0..sekunden * 2 {
        if bedingung() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

/// ⚑ **Eröffnet Sitzung und Kanal zu einem Gateway**: ein Kontrakt mit dem
/// Gateway als einzigem Empfänger, `betrag` Credits im Kanal, `epochen`
/// Epochen gültig. Legt die Hashkette ab.
pub fn kanal_eroeffnen(
    leitung: &crate::bezahlen::Knotenleitung,
    w: &crate::wallet::Wallet,
    gateway: myl_types::ids::Address,
    betrag: u64,
    epochen: u64,
) -> Result<Kanalablage, String> {
    let stand = leitung.kontostand(&w.adresse)?;
    // ⚑ **Erst die Deckung des Gateways** (2026-12-09, F14): Trägt sein
    //   Einsatz den Kanal nicht, weist die Kette ihn ab, und ohne diese
    //   Prüfung hiess es nur „kam nicht in die Kette“; vor der Sitzung, damit
    //   keine für nichts eröffnet wird.
    let noetig = betrag.min(myl_types::hashkette::LAENGE_HOECHSTENS);
    let frei = leitung.kontostand(&gateway)?.deckung_frei;
    if frei < noetig {
        return Err(format!(
            "das Gateway ist nicht gedeckt: sein Einsatz trägt beim laufenden Credit-Preis noch {frei} Credits, der Kanal braucht {noetig}"
        ));
    }
    let empfaenger = vec![gateway];
    let kontrakt = myl_types::sitzung::Sitzungskontrakt {
        inhaber: w.adresse,
        agent: w.adresse,
        credits: myl_types::sitzung::Grenzen { budget: betrag, einzellimit: betrag, schwelle: u64::MAX, zeugenleiter: Vec::new() },
        myl: myl_types::sitzung::Grenzen::gesperrt(),
        empfaenger_wurzel: myl_types::sitzung::empfaengerwurzel(&empfaenger),
        gueltig_ab: EpochId(stand.epoche),
        gueltig_bis: EpochId(stand.epoche + epochen),
        max_schritte: 10_000,
    };
    let sitzung = kontrakt.adresse();
    // 📌 **Nachtlauf 2026-12-06:** Gewartet wird auf die Sitzung selbst, nicht
    //    auf die Nonce. Lag noch eine eigene Transaktion im Wartebereich (ein
    //    Credit-Kauf eben davor), bekam die Eröffnung dieselbe Nonce und fiel
    //    weg; die höhere Nonce kam vom Kauf, und der Kanal ging auf eine
    //    Sitzung, die es nicht gab. Bis zu drei Versuche, je mit frischer Nonce.
    let mut versuche = 0;
    loop {
        versuche += 1;
        crate::bezahlen::senden(leitung, w, myl_consensus::block::Anweisung::SitzungEroeffnen { kontrakt: kontrakt.clone() })?;
        if warten_auf(|| leitung.sitzungsstand(sitzung).is_ok(), 90) {
            break;
        }
        if versuche >= 3 {
            return Err("die Sitzung kam nicht in die Kette".into());
        }
    }
    let laenge = betrag.min(myl_types::hashkette::LAENGE_HOECHSTENS);
    let start = zufall::<32>()?;
    let zahler = Zahler::aus(start, laenge, 0)?;
    let (wurzel, laenge) = zahler.wurzel();
    let eroeffnung = myl_types::kanal::Kanaleroeffnung {
        sitzung,
        gateway,
        empfaenger_beweis: myl_types::sitzung::empfaengerbeweis(&empfaenger, &gateway).ok_or("Empfängerbeweis")?,
        betrag: laenge,
        wurzel,
        laenge,
        laeuft_bis: stand.epoche + epochen,
    };
    // 📌 Fund 742: Gewartet wird auf den Kanal selbst (wie oben auf die
    //    Sitzung), nicht auf die Nonce; bis zu drei Versuche.
    let mut versuche = 0;
    loop {
        versuche += 1;
        crate::bezahlen::senden(leitung, w, myl_consensus::block::Anweisung::KanalEroeffnen { eroeffnung: eroeffnung.clone() })?;
        if warten_auf(|| kanal_steht(leitung, sitzung, gateway), 90) {
            break;
        }
        if versuche >= 3 {
            return Err("der Kanal kam nicht in die Kette".into());
        }
    }
    let k = Kanalablage { inhaber: w.adresse, sitzung, gateway, start, laenge, offen: 0, verfall: stand.epoche + 1 };
    k.ablegen()?;
    Ok(k)
}

/// Ob die Kette auf dieser Sitzung einen Kanal zu diesem Gateway führt
/// (Fund 742).
pub fn kanal_steht(leitung: &crate::bezahlen::Knotenleitung, sitzung: myl_types::ids::SitzungId, gateway: myl_types::ids::Address) -> bool {
    leitung.sitzungsstand(sitzung).is_ok_and(|s| s.kanal_gateway == Some(gateway))
}

/// So lange wird ein abgelehnter Beginn wiederholt: Das Gateway kennt einen
/// frischen Kanal erst, wenn es den Block mit ihm hat. ⚑ Seit dem Annahmeschluss
/// (F11, 2026-12-08) auch so lange, wie der Einstieg vor dem Wechsel keine
/// Aufträge mehr nimmt: 120 s vor dem Buchschluss, der bei 6 s je Block 120 s
/// vor dem Wechsel liegt; also 240 s und eine Minute Reserve.
pub const BEGINN_WARTEN: std::time::Duration = std::time::Duration::from_secs(300);

/// Was eine getrennte Frage ergab.
#[derive(Debug, Clone)]
pub struct Ergebnis {
    pub text: String,
    pub token: usize,
    pub gezahlt: u64,
    pub stuecke: u32,
    pub abweichungen: u32,
    /// Der Pod und der Einstieg des letzten Abschnitts.
    pub pod: PodId,
    pub einstieg: MinerId,
    /// Wie oft am Epochenrand mit Präfix übergeben wurde (D5).
    pub uebergaben: u32,
}

/// ⚑ Höchstens so oft wird eine Antwort am Epochenrand übergeben (D5). Eine
/// Epoche dauert im Betrieb eine Stunde (600 Blöcke zu 6 s), länger als jede
/// Antwort; schon die zweite Übergabe in einer Antwort ist ungewöhnlich.
pub const UEBERGABEN_HOECHSTENS: u32 = 3;

/// So lange wartet der Klient nach einer Ablehnung mitten in der Antwort,
/// bis sein Knoten die neue Epoche sieht (D5); sieht er sie nicht, war es
/// kein Epochenrand.
pub const UEBERGABE_WARTEN: std::time::Duration = std::time::Duration::from_secs(60);

/// Was ein Abschnitt einer Antwort ergab: ein Pod in einer Epoche.
struct Abschnitt {
    token: Vec<u32>,
    text: String,
    stuecke: u32,
    abweichungen: u32,
    pod: PodId,
    einstieg: MinerId,
    /// Das letzte Stück ist gelesen.
    fertig: bool,
}

/// Ein gefundener Einstieg: Miner, geprüfte Punkte, Pipeline und Pod.
type Einstieg = (MinerId, Gegenpunkte, Hash, PodId);

/// So lange wartet der zweite Versuch bei einem Einstieg, der laut eigenem
/// Knoten stimmt, den das Gateway aber nicht erreicht haben will.
pub const EINSTIEG_WIEDERHOLEN: std::time::Duration = std::time::Duration::from_secs(10);

/// Was das Gateway zu einem Kandidaten meldete.
enum Meldung {
    Gefunden(Einstieg),
    NichtErreicht,
    Ohne,
    Verworfen(String),
    /// ⚑ G.1: Der Miner sagt für diese Epoche unterschrieben ab; geprüft und
    /// frisch. Weiter zum nächsten, ohne das Gateway zu belasten.
    Abgesagt,
}

/// ⚑ **Ein Kandidat, einmal über das Gateway gefragt.**
fn kandidat_fragen(
    leitung: &crate::bezahlen::Knotenleitung,
    kanal: &Kanalablage,
    einstieg: MinerId,
    epoche: EpochId,
) -> Result<Meldung, String> {
    use myl_types::relais::{Gatewayantwort, Gatewayfrage};
    let antwort = match leitung.gateway_fragen(kanal.gateway, Gatewayfrage::Ankuendigung { einstieg }) {
        Err(f) if nicht_erreicht(&f) => return Ok(Meldung::NichtErreicht),
        andere => andere?,
    };
    if let Gatewayantwort::Abgesagt { absage } = &antwort {
        return Ok(absage_pruefen(leitung, absage, &einstieg, epoche));
    }
    let Gatewayantwort::Ankuendigung { ankuendigung, pipeline, pod } = antwort else {
        return Ok(Meldung::Ohne);
    };
    // ⛔️ Geprüft gegen die Kennung des gewählten Miners: Eine Ankündigung,
    //    die nicht trägt, verwirft der Klient.
    Ok(match pod_pruefen(&ankuendigung, &einstieg, epoche) {
        Ok(punkte) => Meldung::Gefunden((einstieg, punkte, pipeline, pod)),
        Err(f) => Meldung::Verworfen(f),
    })
}

/// ⚑ **Prüft eine Absage** (GATEWAY G.1): gegen die Kennung des Miners und
/// die Epoche (beide Unterschriften), und ob ihre Höhe frisch ist neben dem
/// eigenen Knoten. Eine, die nicht trägt oder veraltet ist, gilt als
/// verworfen und geht den Weg von Entscheidung 6.
fn absage_pruefen(leitung: &crate::bezahlen::Knotenleitung, absage: &[u8], einstieg: &MinerId, epoche: EpochId) -> Meldung {
    use myl_siegel::absage::Einstiegsabsage;
    let Ok(a) = borsh::from_slice::<Einstiegsabsage>(absage) else {
        return Meldung::Verworfen("die Absage ist unlesbar".into());
    };
    match a.pruefe(Endpunkt::aus_bytes(*einstieg.as_bytes()), epoche) {
        Err(f) => Meldung::Verworfen(format!("Absage: {f}")),
        Ok(hoehe) => match leitung.podbild() {
            Ok(b) if Einstiegsabsage::frisch(hoehe, b.hoehe) => Meldung::Abgesagt,
            Ok(b) => Meldung::Verworfen(format!("Absage von Höhe {hoehe}, der eigene Knoten steht bei {}", b.hoehe)),
            Err(f) => Meldung::Verworfen(format!("Absage nicht einzuordnen: {f}")),
        },
    }
}

/// ⚑ **Sucht den Einstieg im Podbild `bild`**: die Mitglieder aller Pods,
/// deren Stimme laut eigenem Knoten frisch ist, in vorab zufällig gezogener
/// Folge; der erste, dessen Knoten sich für die Epoche des Bildes ankündigt,
/// wird es. Mit `gewaehlt` nur dieser eine.
///
/// # ⛔️ Das Gateway lenkt die Wahl nicht (Entscheidung vom 2026-12-07, S5)
///
/// - **Nur aus dem Stimmsatz:** Kandidat ist, wer laut eigenem Knoten
///   frisch gestimmt hat ([`myl_types::relais::Podmitglied::lebt`]). Das
///   Lebenszeichen ist die Prüfpunktstimme, die ohnehin geht.
/// - **Weitergezogen nur bei Stille laut eigenem Knoten:** Meldet das
///   Gateway einen Kandidaten als nicht erreicht, ohne Ankündigung oder mit
///   einer, die nicht trägt, liest der Klient das Podbild neu. Ist der
///   Kandidat still geworden, kommt der nächste. Stimmt er weiter, geht es
///   zulasten des Gateways: ein zweiter Versuch nach
///   [`EINSTIEG_WIEDERHOLEN`], dann offenes Scheitern, und der Ausfall wird
///   je Gateway gezählt ([`Kanalablage::ausfall_zaehlen`]).
/// - 📌 Bis dahin (Fund 737) zog der Klient bei jedem „nicht erreicht“ zum
///   nächsten Kandidaten. Ein Gateway konnte das für jeden ehrlichen Miner
///   melden, bis der Zufall seinen Partner traf, und beide zusammen kannten
///   Nutzer und Prompt.
/// - Ein selbst gewählter Einstieg (`gewaehlt`) braucht keine frische
///   Stimme: Lenken kann das Gateway ihn nicht.
///
/// ⚑ **Ohne Fund sagt die Suche, wie es jedem Kandidaten erging** (Lauf
/// `lang-s4e`, 2026-12-07): Epoche, Zahl der Kandidaten, nicht erreicht,
/// ohne Ankündigung, Ankündigung nicht geprüft. 📌 Eine Absage ganz in
/// einer Epoche mit Einstieg liess sich aus den Protokollen nicht klären.
fn einstieg_suchen(
    leitung: &crate::bezahlen::Knotenleitung,
    kanal: &Kanalablage,
    bild: &myl_types::relais::Podbild,
    gewaehlt: Option<MinerId>,
) -> Result<Result<Einstieg, String>, String> {
    let mitglieder: Vec<&myl_types::relais::Podmitglied> = bild.pods.iter().flat_map(|p| p.mitglieder.iter()).collect();
    let mut kandidaten: Vec<MinerId> = match gewaehlt {
        Some(m) if mitglieder.iter().any(|x| x.miner == m) => vec![m],
        Some(_) => return Ok(Err(format!("Epoche {}: der gewählte Einstieg steht in keinem Pod", bild.epoche))),
        None => mitglieder.iter().filter(|m| m.lebt(bild.hoehe)).map(|m| m.miner).collect(),
    };
    kandidaten.sort();
    kandidaten.dedup();
    for i in (1..kandidaten.len()).rev() {
        let j = (u64::from_le_bytes(zufall::<8>()?) % (i as u64 + 1)) as usize;
        kandidaten.swap(i, j);
    }
    let still = mitglieder.len().saturating_sub(kandidaten.len());
    let epoche = EpochId(bild.epoche);
    let anzahl = kandidaten.len().min(EINSTIEGE_HOECHSTENS);
    let (mut unerreicht, mut ohne, mut abgesagt, mut verworfen) = (0usize, 0usize, 0usize, Vec::new());
    for einstieg in kandidaten.into_iter().take(EINSTIEGE_HOECHSTENS) {
        let mut meldung = kandidat_fragen(leitung, kanal, einstieg, epoche)?;
        if gewaehlt.is_none() && !matches!(meldung, Meldung::Gefunden(_) | Meldung::Abgesagt) {
            // ⛔️ Entscheidung 6: Weiter nur, wenn der eigene Knoten den
            //    Kandidaten inzwischen für still hält oder die Epoche
            //    gewechselt hat; sonst ein zweiter Versuch, dann zulasten
            //    des Gateways.
            let neu = leitung.podbild()?;
            let lebt = neu.pods.iter().flat_map(|p| p.mitglieder.iter()).any(|m| m.miner == einstieg && m.lebt(neu.hoehe));
            if neu.epoche == bild.epoche && lebt {
                std::thread::sleep(EINSTIEG_WIEDERHOLEN);
                meldung = kandidat_fragen(leitung, kanal, einstieg, epoche)?;
                if !matches!(meldung, Meldung::Gefunden(_) | Meldung::Abgesagt) {
                    let grund = match &meldung {
                        Meldung::NichtErreicht => "nicht erreicht".to_string(),
                        Meldung::Ohne => "ohne Ankündigung".to_string(),
                        Meldung::Verworfen(f) => format!("mit einer Ankündigung, die nicht trägt ({f})"),
                        Meldung::Gefunden(_) | Meldung::Abgesagt => String::new(),
                    };
                    let n = Kanalablage::ausfall_zaehlen(&kanal.inhaber, &kanal.gateway);
                    return Err(format!(
                        "das Gateway meldet den Einstieg {} zweimal als {grund}, obwohl er laut eigenem Knoten stimmt; {n}. Ausfall bei diesem Gateway, ein anderes wählen",
                        hex_kurz(einstieg.as_bytes())
                    ));
                }
            }
        }
        match meldung {
            Meldung::Gefunden(e) => return Ok(Ok(e)),
            Meldung::NichtErreicht => unerreicht += 1,
            Meldung::Ohne => ohne += 1,
            Meldung::Abgesagt => abgesagt += 1,
            Meldung::Verworfen(f) => verworfen.push(f),
        }
    }
    let mut bericht = format!(
        "Epoche {}, {anzahl} Kandidaten ({still} still laut eigenem Knoten): {unerreicht} nicht erreicht, {ohne} ohne Ankündigung, {abgesagt} abgesagt, {} verworfen",
        bild.epoche,
        verworfen.len()
    );
    if let Some(f) = verworfen.first() {
        bericht.push_str(&format!(" ({f})"));
    }
    Ok(Err(bericht))
}

/// ⚑ **Eine Frage mit getrennter Kenntnis, ganz**: Pod und Einstieg selbst
/// gewählt, Ankündigung über das Gateway geholt und selbst geprüft, Prompt
/// versiegelt, Anzahlung, dann Stück für Stück gelesen und nach eigener
/// Zählung bezahlt. Die Ablage des Kanals wird nach jeder Zahlung
/// fortgeschrieben.
///
/// ⚑ **Übergabe am Epochenrand** (Entscheidung vom 2026-12-07, D5): Ein Pod
/// rechnet nur in der Epoche seiner Zusage. Endet sie in der Antwort, liefert
/// er, was er gerechnet hat, und lehnt das nächste Stück ab. Der Klient gibt
/// dann Prompt und gelieferte Token als Präfix an den Pod der neuen Epoche,
/// mit neuer Zusage und neuer Anzahlung (die Prompt-Token zählen das Präfix
/// mit); der rechnet beide gestapelt vor und erzeugt bitgleich weiter, denn
/// die Token hängen nur von der Folge davor ab. Höchstens
/// [`UEBERGABEN_HOECHSTENS`] Mal.
pub fn frage_stellen(
    leitung: &crate::bezahlen::Knotenleitung,
    kanal: &mut Kanalablage,
    prompt: &str,
    prompt_token: u64,
    max_token: u32,
    gewaehlt: Option<MinerId>,
) -> Result<Ergebnis, String> {
    let vorher = kanal.offen;
    let mut token: Vec<u32> = Vec::new();
    let mut ergebnis = Ergebnis { text: String::new(), token: 0, gezahlt: 0, stuecke: 0, abweichungen: 0, pod: PodId::new([0; 32]), einstieg: MinerId::new([0; 32]), uebergaben: 0 };
    loop {
        let rest = max_token.saturating_sub(u32::try_from(token.len()).unwrap_or(u32::MAX));
        let gezaehlt = prompt_token.saturating_add(token.len() as u64);
        // ⚑ Scheitert ein Abschnitt nach einer Übergabe, geht das Gelieferte
        //   nicht verloren: Es steht in der Meldung (Podlauf `kurz-d5`).
        let a = match abschnitt(leitung, kanal, prompt, gezaehlt, rest, gewaehlt, &token) {
            Ok(a) => a,
            Err(f) if ergebnis.uebergaben > 0 => {
                return Err(format!(
                    "die Übergabe nach {} Token scheiterte: {f}; bis dahin geliefert und bezahlt: {:?}",
                    token.len(),
                    ergebnis.text
                ))
            }
            Err(f) => return Err(f),
        };
        token.extend_from_slice(&a.token);
        ergebnis.text.push_str(&a.text);
        ergebnis.stuecke += a.stuecke;
        ergebnis.abweichungen += a.abweichungen;
        ergebnis.pod = a.pod;
        ergebnis.einstieg = a.einstieg;
        if a.fertig || token.len() >= max_token as usize {
            break;
        }
        if ergebnis.uebergaben >= UEBERGABEN_HOECHSTENS {
            return Err(format!("nach {} Übergaben am Epochenrand noch nicht fertig", ergebnis.uebergaben));
        }
        ergebnis.uebergaben += 1;
        eprintln!("Die Epoche endete nach {} Token; der Pod der neuen rechnet mit Präfix weiter.", token.len());
    }
    ergebnis.token = token.len();
    ergebnis.gezahlt = kanal.offen.saturating_sub(vorher);
    Ok(ergebnis)
}

/// Ein Abschnitt einer Antwort: ein Pod in einer Epoche, mit `praefix`
/// (leer beim ersten).
fn abschnitt(
    leitung: &crate::bezahlen::Knotenleitung,
    kanal: &mut Kanalablage,
    prompt: &str,
    prompt_token: u64,
    max_token: u32,
    gewaehlt: Option<MinerId>,
    praefix: &[u32],
) -> Result<Abschnitt, String> {
    use myl_types::relais::{Gatewayantwort, Gatewayfrage};
    // ⚑ **Am Rand der Epoche einmal neu** (Lauf `kurz-s4e`, 2026-12-07):
    //   Findet sich kein Einstieg und hat die Epoche inzwischen gewechselt,
    //   wird das Podbild neu gelesen und noch einmal gesucht. 📌 Das Bild
    //   wurde einmal gelesen und jede Ankündigung gegen seine Epoche geprüft;
    //   kam die Suche erst nach dem Wechsel an (etwa hinter einer
    //   Kanaleröffnung von einigen Minuten), trug die Ankündigung des
    //   Einstiegs schon die neue Epoche und wurde verworfen: „kein Einstieg
    //   kündigt sich an“.
    let mut bild = leitung.podbild()?;
    // ⛔️ **Ein gewählter Einstieg bleibt auch bei der Übergabe bindend**
    //   (Podlauf `kurz-d5`, 2026-12-07). Steht er in keinem Pod der neuen
    //   Epoche, scheitert der Abschnitt offen ([`einstieg_suchen`]), und kein
    //   Ausfall geht zulasten des Gateways. 📌 Bis dahin fiel er still weg,
    //   und der Klient zog einen Einstieg, den der Nutzer nicht gewählt hatte:
    //   Prompt und Präfix gingen an einen fremden Miner, und meldete der sich
    //   nicht an, zählte Entscheidung 6 das als Ausfall des ehrlichen Gateways.
    let mut gefunden = Err(String::new());
    for versuch in 0..2 {
        gefunden = einstieg_suchen(leitung, kanal, &bild, gewaehlt)?;
        if gefunden.is_ok() || versuch > 0 {
            break;
        }
        let neu = leitung.podbild()?;
        if neu.epoche == bild.epoche {
            break;
        }
        bild = neu;
    }
    let epoche = EpochId(bild.epoche);
    let (einstieg, punkte, pipeline, pod) = gefunden.map_err(|b| format!("kein Einstieg kündigt sich an ({b})"))?;
    let hoechstens = myl_types::inferenzauftrag::preis(prompt_token, u64::from(max_token));
    let (auftrag, rueckweg) = anfrage_bauen(&punkte, epoche, pod, prompt.as_bytes(), prompt_token, max_token, pipeline, hoechstens, praefix)?;
    let anfrage = auftrag.sitzung;
    let mut zahler = Zahler::aus(kanal.start, kanal.laenge, kanal.offen)?;
    let vorher = zahler.gezahlt();
    let (index, glied) = zahler.zahlen(myl_types::freigabe::anzahlung(prompt_token)).ok_or("der Kanal reicht nicht für die Anzahlung")?;
    kanal.offen = zahler.gezahlt();
    kanal.ablegen()?;
    let g = myl_types::freigabe::Getrenntauftrag { kanal: kanal.sitzung, einstieg, pod, prompt_token, auftrag, index, glied };
    let mut antwort = Antwort::neu(rueckweg);
    let mut stuecke = 0u32;
    let beginn = Gatewayfrage::Beginnen(Box::new(g));
    let mut naechste = stueck_holen(leitung, kanal.gateway, beginn.clone(), anfrage, stuecke)?;
    // 📌 **Das Gateway folgt der Kette später als der eigene Knoten**
    //    (Podlauf `kurz-s4`, 2026-12-07): Der Klient sah seinen Kanal an
    //    seinem Knoten, das Gateway stand rund 300 Blöcke (60 s) dahinter und
    //    lehnte den Beginn ab (`KanalUnbekannt`). Ein Gateway hinter der Spitze
    //    ist im offenen Netz der Normalfall. Abgelehnt heisst: nicht
    //    angenommen, die Anzahlung ist nicht verbraucht. Derselbe Beginn wird
    //    deshalb wiederholt, alle 10 s, höchstens `BEGINN_WARTEN`.
    //    ⚑ Nicht mehr, sobald die Epoche gewechselt hat (D5): Der Pod
    //    rechnet nur in der Epoche seiner Zusage, und der Umschlag ist an
    //    den Schlüssel der alten gebunden.
    let bis = std::time::Instant::now() + BEGINN_WARTEN;
    let neue_epoche = || leitung.podbild().is_ok_and(|b| b.epoche > bild.epoche);
    while matches!(naechste, Gatewayantwort::Abgelehnt) && std::time::Instant::now() < bis && !neue_epoche() {
        std::thread::sleep(std::time::Duration::from_secs(10));
        naechste = stueck_holen(leitung, kanal.gateway, beginn.clone(), anfrage, stuecke)?;
    }
    // 📌 **Nicht angenommen heisst nicht bezahlt** (Podlauf `kurz-s4`): Der
    //    Klient schrieb die Anzahlung fort, auch wenn das Gateway den Beginn
    //    ablehnte. Jeder weitere Versuch zahlte dann ab einem Glied, das das
    //    Gateway nie gesehen hatte, und es lehnte mit `Ueberzahlt { verlangt:
    //    11, gezahlt: 33 }` ab, bis der Kanal verfiel. Jetzt steht der Kanal
    //    nach einem abgelehnten Beginn wieder dort, wo das Gateway ihn kennt.
    //    Seit 2026-12-07 nimmt das Gateway die Anzahlung ebenso zurück, wenn
    //    der Pod den Beginn ablehnt (GATEWAY 0.21.0); bis dahin blieb sie
    //    dort verbucht, und die Ketten liefen auseinander.
    if matches!(naechste, Gatewayantwort::Abgelehnt) {
        kanal.offen = vorher;
        kanal.ablegen()?;
        // ⚑ D5: Die Epoche wechselte vor dem ersten Stück: im neuen Pod neu.
        if neue_epoche() {
            return Ok(Abschnitt { token: Vec::new(), text: String::new(), stuecke: 0, abweichungen: 0, pod, einstieg, fertig: false });
        }
        return Err("abgebrochen nach 0 Stücken: Abgelehnt (die Anzahlung gilt als nicht gezahlt)".into());
    }
    loop {
        match naechste {
            Gatewayantwort::Stueck(m) => {
                let kosten = antwort.stueck(&m)?;
                stuecke += 1;
                match nach_dem_stueck(kosten, antwort.fertig()) {
                    NachDemStueck::Zahlen => {}
                    NachDemStueck::Fertig => break,
                    NachDemStueck::Fehler => return Err(format!("Stück {} kostet nichts und ist nicht das letzte", m.nummer)),
                }
                let (index, glied) = zahler.zahlen(kosten).ok_or("der Kanal reicht nicht für das nächste Stück")?;
                kanal.offen = zahler.gezahlt();
                kanal.ablegen()?;
                naechste = stueck_holen(leitung, kanal.gateway, Gatewayfrage::Zahlen { anfrage, index, glied }, anfrage, stuecke)?;
            }
            Gatewayantwort::Bezahlt { .. } if antwort.fertig() => break,
            // Die letzte Zahlung kam an, ihre Antwort nicht, und das Gateway
            // hat die Anfrage schon abgeschlossen: Gelesen und bezahlt ist alles.
            Gatewayantwort::Abgelehnt if antwort.fertig() => break,
            // ⚑ D5: Mitten in der Antwort abgelehnt, und die Epoche wechselt:
            //   Der Pod lieferte, was er in seiner Epoche rechnete; der Rest
            //   kommt mit Präfix vom Pod der neuen.
            Gatewayantwort::Abgelehnt if stuecke > 0 && epoche_wechselt(leitung, bild.epoche) => {
                return Ok(Abschnitt { token: antwort.token, text: antwort.text, stuecke, abweichungen: antwort.abweichungen, pod, einstieg, fertig: false });
            }
            andere => return Err(format!("abgebrochen nach {stuecke} Stücken: {andere:?}")),
        }
    }
    Ok(Abschnitt { token: antwort.token, text: antwort.text, stuecke, abweichungen: antwort.abweichungen, pod, einstieg, fertig: true })
}

/// Ob der eigene Knoten binnen [`UEBERGABE_WARTEN`] eine spätere Epoche als
/// `epoche` sieht.
fn epoche_wechselt(leitung: &crate::bezahlen::Knotenleitung, epoche: u64) -> bool {
    let bis = std::time::Instant::now() + UEBERGABE_WARTEN;
    loop {
        if leitung.podbild().is_ok_and(|b| b.epoche > epoche) {
            return true;
        }
        if std::time::Instant::now() >= bis {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}



/// Was nach einem gelesenen Stück folgt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NachDemStueck {
    /// Es kostet etwas: zahlen, dann kommt das nächste oder `Bezahlt`.
    Zahlen,
    /// Das letzte Stück kostet nichts: Alles ist bezahlt.
    Fertig,
    /// Ein Stück ohne Kosten vor dem letzten: Dafür gibt es keine Zahlung.
    Fehler,
}

/// 📌 **Fund 741 (2026-12-06):** Eine Zahlung über null Credits gibt es
/// nicht: Die Hashkette verlangt einen Schritt nach vorn, und dasselbe Glied
/// noch einmal hält das Gateway für eine Wiederholung der vorigen Zahlung und
/// gibt das liegende Stück erneut heraus. Kostete das letzte Stück nichts (es
/// trägt kein Token mehr), fragte der Klient deshalb bis zum Ende seiner Frist
/// rund einmal je Sekunde (kurzer Podlauf, 3 Stücke gelesen, 486 Antworten).
/// Kosten kann ein Stück vor dem letzten immer, es trägt
/// [`myl_types::freigabe::STUECK_TOKEN`] Token.
fn nach_dem_stueck(kosten: u64, fertig: bool) -> NachDemStueck {
    match (kosten, fertig) {
        (0, true) => NachDemStueck::Fertig,
        (0, false) => NachDemStueck::Fehler,
        _ => NachDemStueck::Zahlen,
    }
}

/// Ob die Absage des Knotens heisst: Das Gateway hat im Netz nicht
/// geantwortet (dann lohnt die Frage noch einmal).
/// Die ersten acht Bytes als Hex, für Meldungen.
fn hex_kurz(b: &[u8]) -> String {
    b.iter().take(8).map(|x| format!("{x:02x}")).collect()
}

fn nicht_erreicht(f: &str) -> bool {
    f.starts_with(myl_types::relais::GATEWAY_NICHT_ERREICHT)
}

/// ⚑ **Eine Frage, bis ein Stück oder eine Entscheidung kommt** (Fund 734,
/// 735; 2026-12-06). `Laeuft` heisst: Der Pod rechnet noch, also abholen.
/// Ging die Frage im Netz verloren, wird **dieselbe** noch einmal gestellt
/// (das Gateway erkennt einen wiederholten Beginn und eine wiederholte
/// Zahlung und holt dann ab). Kommt ein Stück zurück, das schon gelesen ist,
/// hat das Gateway die Zahlung nicht bekommen: Sie geht noch einmal. Höchstens so lange, wie der Pod auf ein Stück wartet,
/// und eine Minute mehr.
fn stueck_holen(
    leitung: &crate::bezahlen::Knotenleitung,
    gateway: myl_types::ids::Address,
    frage: myl_types::relais::Gatewayfrage,
    anfrage: u64,
    gelesen: u32,
) -> Result<myl_types::relais::Gatewayantwort, String> {
    use myl_types::relais::{Gatewayantwort, Gatewayfrage};
    let bis = std::time::Instant::now() + myl_types::freigabe::STUECK_FRIST + std::time::Duration::from_secs(60);
    let mut naechste = frage.clone();
    loop {
        match leitung.gateway_fragen(gateway, naechste.clone()) {
            Ok(Gatewayantwort::Laeuft { .. }) => naechste = Gatewayfrage::Abholen { anfrage },
            Ok(Gatewayantwort::Stueck(m)) if m.nummer < gelesen => {
                // Nicht schneller als einmal je Sekunde: Bleibt das Gateway bei
                // dem alten Stück, wird daraus sonst eine Last.
                std::thread::sleep(std::time::Duration::from_secs(1));
                naechste = frage.clone();
            }
            Err(f) if nicht_erreicht(&f) => std::thread::sleep(std::time::Duration::from_secs(1)),
            andere => return andere,
        }
        if std::time::Instant::now() > bis {
            return Err(format!("kein Stück in der Frist (Anfrage {anfrage}, {gelesen} gelesen)"));
        }
    }
}

/// Zählt die Prompt-Token wie der Shard: mit dem Wortschatz des Modells
/// (`tokenizer.json` im Artefakt).
pub fn prompt_token_zaehlen(artefakt: &std::path::Path, prompt: &str) -> Result<u64, String> {
    let w = integer_llm_runtime::tokenizer::Tokenizer::from_file(&artefakt.join("tokenizer.json").to_string_lossy())?;
    Ok(w.encode(prompt).len() as u64)
}

/// ⚑ **Die Abrechnung trägt**, wenn die Kette nicht mehr abgerechnet hat, als
/// der Klient offengelegt hat.
pub fn abrechnung_traegt(kanal: &myl_types::kanal::Kanal, offengelegt: u64) -> bool {
    kanal.abgerechnet <= offengelegt
}

/// Ob die Anonymitätsmenge eines Gateways in einer Epoche reicht.
pub fn anonymitaet_reicht(nutzer_der_epoche: usize) -> bool {
    nutzer_der_epoche >= ANONYMITAET_MINDESTENS
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_siegel::Epochenschluessel;

    /// 📌 Fund 741: Das letzte Stück ohne Kosten beendet die Frage ohne
    /// Zahlung; davor gibt es kein Stück ohne Kosten.
    #[test]
    fn ein_letztes_stueck_ohne_kosten_wird_nicht_bezahlt() {
        assert_eq!(nach_dem_stueck(0, true), NachDemStueck::Fertig);
        assert_eq!(nach_dem_stueck(0, false), NachDemStueck::Fehler);
        assert_eq!(nach_dem_stueck(16, false), NachDemStueck::Zahlen);
        assert_eq!(nach_dem_stueck(3, true), NachDemStueck::Zahlen, "ein letztes mit Kosten wird bezahlt, dann kommt Bezahlt");
        assert_eq!(myl_types::freigabe::stueckpreis(2, 0), 0, "ein leeres letztes Stück kostet nichts");
        assert!(myl_types::freigabe::stueckpreis(1, myl_types::freigabe::STUECK_TOKEN) > 0);
    }

    /// ⚑ **Hin und zurück mit dem Shard**: Anfrage bauen, der Shard öffnet,
    /// der Klient liest die Stücke und zahlt nach eigener Zählung; ein
    /// Gateway, das eine falsche Token-Zahl nennt, wird erkannt.
    #[test]
    fn anfrage_lesen_und_selbst_zaehlen() {
        let s = Epochenschluessel::probe(EpochId(3), [4; 32]);
        let punkte = s.gegenpunkte();
        let pod = PodId::new([1; 32]);
        let (auftrag, rueckweg) = anfrage_bauen(&punkte, EpochId(3), pod, b"hallo", 2, 32, Hash::sha256(b"p"), u64::MAX, &[]).expect("bauen");
        let (klartext, rueck_pod) = myl_siegel::einweg::anfrage_oeffnen(&s, pod, &auftrag.prompt_versiegelt).expect("öffnen");
        let inhalt: Anfrageinhalt = borsh::from_slice(&klartext).expect("Inhalt");
        assert_eq!(inhalt.nummer, auftrag.sitzung);
        assert!(auftrag.bindung.passt_gesalzen(&inhalt.salz, b"hallo"));
        let n = Rueckweg::antwortnonce_ziehen();
        let stueck = |nummer: u32, t: Vec<u32>, letztes: bool, offen: u32| {
            let roh = borsh::to_vec(&Stueckinhalt { token: t, text: "x".into(), segment: None }).expect("kodieren");
            Stueckmeldung { anfrage: auftrag.sitzung, nummer, token: offen, letztes, umschlag: rueck_pod.stueck_schliessen(&n, nummer, letztes, &roh) }
        };
        let mut a = Antwort::neu(rueckweg);
        assert_eq!(a.stueck(&stueck(0, vec![1; 16], false, 16)), Ok(15));
        // Das Gateway nennt 16, das Stück trägt 3: gezahlt wird 3.
        assert_eq!(a.stueck(&stueck(1, vec![1; 3], true, 16)), Ok(3));
        assert_eq!(a.abweichungen, 1);
        assert!(a.fertig() && a.token.len() == 19);
        assert!(a.stueck(&stueck(2, vec![1], true, 1)).is_err(), "nach dem Ende");
    }

    /// ⚑ **Zahler, Abgleich, Abrechnung, Anonymität.**
    #[test]
    fn zahler_abgleich_und_abrechnung() {
        let mut z = Zahler::neu(100).expect("Zahler");
        let (w, l) = z.wurzel();
        let (i, g) = z.zahlen(19).expect("zahlen");
        assert!(myl_types::hashkette::pruefen((0, &w), (i, &g), l, l).is_ok());
        assert!(z.zahlen(82).is_none(), "über die Kette");
        assert_eq!(z.gezahlt(), 19);
        let m = |b: u8| MinerId::new([b; 32]);
        assert_eq!(zwei_quellen(&[m(1), m(2), m(3)], &[m(3), m(2), m(9)]), vec![m(2), m(3)]);
        assert_eq!(einstieg_waehlen(&[], 5), None);
        assert_eq!(einstieg_waehlen(&[m(2), m(3)], 5), Some(m(3)));
        let k = myl_types::kanal::Kanal {
            gateway: myl_types::ids::Address::new([0; 32]),
            gesperrt: 0,
            verfall: EpochId(9),
            wurzel: w,
            laenge: l,
            abgerechnet: 20,
            glied: g,
            laeuft_bis: 9,
            aufloesbar_ab: None,
        };
        assert!(!abrechnung_traegt(&k, 19), "mehr abgerechnet als offengelegt");
        assert!(abrechnung_traegt(&k, 20));
        assert!(!anonymitaet_reicht(3) && anonymitaet_reicht(10));
    }
}
