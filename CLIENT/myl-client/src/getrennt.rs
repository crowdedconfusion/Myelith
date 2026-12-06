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
) -> Result<(Inferenzauftrag, Rueckweg), String> {
    let nummer = u64::from_le_bytes(zufall::<8>()?);
    let salz = zufall::<32>()?;
    let inhalt = Anfrageinhalt { nummer, salz, prompt: prompt.to_vec(), prompt_token, max_token };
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

/// Wartet, bis die Nummer des Kontos `ziel` erreicht (die eigenen
/// Transaktionen stehen in der Kette).
fn warten_auf_nonce(leitung: &crate::bezahlen::Knotenleitung, w: &crate::wallet::Wallet, ziel: u64) -> Result<(), String> {
    for _ in 0..240 {
        if leitung.kontostand(&w.adresse)?.nonce >= ziel {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err("die Transaktionen kamen nicht in die Kette".into())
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
    let vorher = leitung.kontostand(&w.adresse)?.nonce;
    crate::bezahlen::senden(leitung, w, myl_consensus::block::Anweisung::KanalEroeffnen { eroeffnung })?;
    warten_auf_nonce(leitung, w, vorher + 1)?;
    let k = Kanalablage { inhaber: w.adresse, sitzung, gateway, start, laenge, offen: 0, verfall: stand.epoche + 1 };
    k.ablegen()?;
    Ok(k)
}

/// Was eine getrennte Frage ergab.
#[derive(Debug, Clone)]
pub struct Ergebnis {
    pub text: String,
    pub token: usize,
    pub gezahlt: u64,
    pub stuecke: u32,
    pub abweichungen: u32,
    pub pod: PodId,
    pub einstieg: MinerId,
}

/// ⚑ **Eine Frage mit getrennter Kenntnis, ganz**: Pod und Einstieg selbst
/// gewählt, Ankündigung über das Gateway geholt und selbst geprüft, Prompt
/// versiegelt, Anzahlung, dann Stück für Stück gelesen und nach eigener
/// Zählung bezahlt. Die Ablage des Kanals wird nach jeder Zahlung
/// fortgeschrieben.
pub fn frage_stellen(
    leitung: &crate::bezahlen::Knotenleitung,
    kanal: &mut Kanalablage,
    prompt: &str,
    prompt_token: u64,
    max_token: u32,
) -> Result<Ergebnis, String> {
    use myl_types::relais::{Gatewayantwort, Gatewayfrage};
    let bild = leitung.podbild()?;
    // ⚑ Einstiege: alle Mitglieder aller Pods, in zufälliger Folge; der erste,
    //   dessen Knoten sich ankündigt (einen Ortsdienst führt), wird es.
    let mut kandidaten: Vec<MinerId> = bild.pods.iter().flat_map(|p| p.mitglieder.iter().map(|m| m.miner)).collect();
    kandidaten.sort();
    kandidaten.dedup();
    for i in (1..kandidaten.len()).rev() {
        let j = (u64::from_le_bytes(zufall::<8>()?) % (i as u64 + 1)) as usize;
        kandidaten.swap(i, j);
    }
    let epoche = EpochId(bild.epoche);
    let mut gefunden = None;
    for einstieg in kandidaten.into_iter().take(EINSTIEGE_HOECHSTENS) {
        if let Gatewayantwort::Ankuendigung { ankuendigung, pipeline, pod } =
            leitung.gateway_fragen(kanal.gateway, Gatewayfrage::Ankuendigung { einstieg })?
        {
            // ⛔️ Geprüft gegen die Kennung des gewählten Miners: Eine
            //    Ankündigung, die nicht trägt, verwirft der Klient.
            if let Ok(punkte) = pod_pruefen(&ankuendigung, &einstieg, epoche) {
                gefunden = Some((einstieg, punkte, pipeline, pod));
                break;
            }
        }
    }
    let (einstieg, punkte, pipeline, pod) = gefunden.ok_or("kein Einstieg kündigt sich an")?;
    let hoechstens = myl_types::inferenzauftrag::preis(prompt_token, u64::from(max_token));
    let (auftrag, rueckweg) = anfrage_bauen(&punkte, epoche, pod, prompt.as_bytes(), prompt_token, max_token, pipeline, hoechstens)?;
    let anfrage = auftrag.sitzung;
    let mut zahler = Zahler::aus(kanal.start, kanal.laenge, kanal.offen)?;
    let vorher = zahler.gezahlt();
    let (index, glied) = zahler.zahlen(myl_types::freigabe::anzahlung(prompt_token)).ok_or("der Kanal reicht nicht für die Anzahlung")?;
    kanal.offen = zahler.gezahlt();
    kanal.ablegen()?;
    let g = myl_types::freigabe::Getrenntauftrag { kanal: kanal.sitzung, einstieg, pod, prompt_token, auftrag, index, glied };
    let mut antwort = Antwort::neu(rueckweg);
    let mut stuecke = 0u32;
    let mut naechste = leitung.gateway_fragen(kanal.gateway, Gatewayfrage::Beginnen(Box::new(g)))?;
    loop {
        match naechste {
            Gatewayantwort::Stueck(m) => {
                let kosten = antwort.stueck(&m)?;
                stuecke += 1;
                let (index, glied) = zahler.zahlen(kosten).ok_or("der Kanal reicht nicht für das nächste Stück")?;
                kanal.offen = zahler.gezahlt();
                kanal.ablegen()?;
                naechste = leitung.gateway_fragen(kanal.gateway, Gatewayfrage::Zahlen { anfrage, index, glied })?;
            }
            Gatewayantwort::Bezahlt { .. } if antwort.fertig() => break,
            andere => return Err(format!("abgebrochen nach {stuecke} Stücken: {andere:?}")),
        }
    }
    Ok(Ergebnis {
        token: antwort.token.len(),
        text: antwort.text,
        gezahlt: zahler.gezahlt() - vorher,
        stuecke,
        abweichungen: antwort.abweichungen,
        pod,
        einstieg,
    })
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

    /// ⚑ **Hin und zurück mit dem Shard**: Anfrage bauen, der Shard öffnet,
    /// der Klient liest die Stücke und zahlt nach eigener Zählung; ein
    /// Gateway, das eine falsche Token-Zahl nennt, wird erkannt.
    #[test]
    fn anfrage_lesen_und_selbst_zaehlen() {
        let s = Epochenschluessel::probe(EpochId(3), [4; 32]);
        let punkte = Gegenpunkte { punkt: s.punkt(), kapselpunkt: s.kapselpunkt() };
        let pod = PodId::new([1; 32]);
        let (auftrag, rueckweg) = anfrage_bauen(&punkte, EpochId(3), pod, b"hallo", 2, 32, Hash::sha256(b"p"), u64::MAX).expect("bauen");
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
