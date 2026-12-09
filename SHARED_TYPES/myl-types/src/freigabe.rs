//! **Anfrage und Freigabe bei getrennter Kenntnis** (2026-12-05, Konzept
//! getrennte Kenntnis, Stufen G2 und G3).
//!
//! # ⚑ Wer was hält
//!
//! - Der **Nutzer** versiegelt einen [`Anfrageinhalt`] anonym an den Pod
//!   (`myl_siegel::einweg`): Salz, Prompt, die selbst gezählten
//!   Prompt-Token und die Höchstzahl neuer Token. Das Gateway sieht ihn nie.
//! - Das **Gateway** zieht eine zufällige Anfragenummer und eine Hashkette
//!   ([`crate::hashkette`]) und gibt dem Pod eine unterschriebene
//!   [`Freigabe`]: deren Wurzel, Pod, Epoche, Nummer. Für jedes bezahlte
//!   Stück legt es ein Glied offen.
//! - Der **Pod** rechnet nur, solange Freigaben kommen, und belegt mit der
//!   Freigabe auf der Kette, dass seine Arbeit bestellt und bezahlt war.
//!
//! # ⚑ Der Preis je Stück folgt aus dem Preis der Anfrage
//!
//! [`crate::inferenzauftrag::preis`] ist `prompt + neue − 1` (ein
//! Vorwärtspass je Token). Die **Anzahlung** deckt nur den Prompt (sein
//! Vorwärtspass bringt das erste Token mit); jedes Stück wird **nach**
//! Erhalt bezahlt, mit so vielen Credits, wie es Token trägt, beim ersten
//! eines weniger. Summiert ist das genau der Preis der ganzen Anfrage
//! ([`anzahlung`], [`stueckpreis`]). 📌 Im ersten Entwurf deckte die
//! Anzahlung auch das erste Stück; eine Antwort unter 16 Token hätte dann
//! mehr gekostet, als sie trug, und ein offengelegtes Glied lässt sich nicht
//! zurücknehmen. So zahlt der Nutzer immer genau, und das Gateway trägt
//! höchstens das letzte Stück.

use borsh::{BorshDeserialize, BorshSerialize};

use crate::hash::Hash;
use crate::ids::{Address, EpochId, PodId};

/// ⚑ **Token je Stück** (Festlegung 2026-12-05, Konzept 8.5): Höchstes
/// Risiko je Seite ein Stück.
pub const STUECK_TOKEN: u32 = 16;

/// ⚑ **Wie lange auf ein Stück gewartet wird**: der Shard auf sein Rechenwerk
/// und der Knoten des Pods auf den Shard (dort mit einem kleinen Zuschlag,
/// damit die Absage des Shards noch ankommt). 📌 Fund 736 (2026-12-06): Die
/// Angabe stand nur beim Shard, der Knoten fragte mit seiner gewöhnlichen
/// Frist von 45 Sekunden und verwarf jede Anfrage, deren erstes Stück länger
/// brauchte, während der Shard weiterrechnete.
pub const STUECK_FRIST: std::time::Duration = std::time::Duration::from_secs(600);

/// ⚑ **So lange hält eine Stelle eine Anfrage auf ein Stück**, bevor sie
/// `Laeuft` antwortet und der Fragende nachholt (Pod gegenüber dem Gateway,
/// Gateway gegenüber dem Nutzer). 📌 Fund 734 und 735 (2026-12-06): Beide
/// antworteten erst mit dem fertigen Stück, und jede Anfrage im Netz endet
/// nach 30 Sekunden; im Nachtlauf kam so keine von 140 Fragen an. Ein
/// Drittel der Netzfrist lässt Platz für Laufzeit und Verlust auf beiden
/// Wegen hintereinander.
pub const HALTEN_HOECHSTENS: std::time::Duration = std::time::Duration::from_secs(10);

/// **Was der Nutzer an den Pod versiegelt.** Das Gateway sieht ihn nie.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Anfrageinhalt {
    /// ⚑ **Die Anfragenummer, vom Nutzer gezogen** und hier versiegelt: Der
    /// Shard rechnet nur, wenn der Auftrag dieselbe trägt. Aus ihr folgt, welcher
    /// Pod rechnet (`paar_waehlen`); ein Gateway, das sie neu zöge, bis ein
    /// verbündeter Pod an der Reihe ist, findet keinen Auftrag, der aufgeht.
    pub nummer: u64,
    /// Das Salz der Anfragebindung, vom Nutzer gezogen.
    pub salz: [u8; 32],
    /// Der Prompt.
    pub prompt: Vec<u8>,
    /// ⚑ **Selbst gezählt:** Wortschatz und Gewichte sind offen, die
    /// Zählung ist deterministisch. Der Pod zählt nach und lehnt ab, wenn
    /// sie nicht stimmt; dann zahlt niemand.
    pub prompt_token: u64,
    /// Wie viele neue Token höchstens.
    pub max_token: u32,
    /// ⚑ **Übergabe am Epochenrand** (Entscheidung vom 2026-12-07, D5):
    /// die Token, die der Pod der vorigen Epoche schon geliefert hat. Der
    /// Pod dieser Epoche rechnet Prompt und Präfix gestapelt vor und erzeugt
    /// bitgleich weiter; `prompt_token` zählt das Präfix mit. Leer bei einer
    /// neuen Frage. Höchstens [`PRAEFIX_HOECHSTENS`]. Angehängt.
    pub praefix: Vec<u32>,
}

/// Höchstens so viele Token trägt ein Präfix ([`Anfrageinhalt::praefix`]).
pub const PRAEFIX_HOECHSTENS: usize = 16_384;

/// ⚑ **Der Rand vor dem Wechsel, in dem das Bündel eingereicht wird**
/// (2026-11-18): mindestens ein Dreißigstel der Epoche und
/// mindestens [`EINREICHEN_RAND_MS`] nach der gemessenen Blockzeit, höchstens
/// ein Sechstel ([`einreichen_ab`]).
///
/// 📌 Bis hierher galt fest das letzte Sechstel: Was danach gerechnet
/// wurde, stand in keinem Bündel, bis zu einem Sechstel der Arbeit ohne
/// Vergütung. Der Rand war nicht für den Weg in den Block nötig, sondern weil
/// das Einreichen auf laufende Sitzungen wartete (seit Fund 713 nicht mehr).
/// Gemessen im gezielten Auftragslauf vom 2026-11-17 unter Last 22 (acht
/// Shards des 35B auf einer Maschine, Runden liefen): Unterschreiben und
/// Abgeben in 0,4 bis 4,2 s, das Bündel 1 bis 3 Blöcke danach in der Kette.
pub const EINREICHEN_RAND_DREISSIGSTEL: u64 = 1;

/// Die zeitliche Untergrenze des Rands: 30 s, rund das Siebenfache des
/// Längsten, was Unterschreiben und Abgeben unter Last brauchten. Sie zählt
/// bei schnellem Blocktakt (60 ms im Podlauf: ein Dreißigstel wären 3,6 s).
pub const EINREICHEN_RAND_MS: u64 = 30_000;

/// **Ab welcher Stelle der Epoche das Bündel fällig ist**, bei `laenge`
/// Blöcken je Epoche und `ms_je_block` gemessener Blockzeit. Ohne Messung
/// das letzte Sechstel, wie bisher.
pub fn einreichen_ab(laenge: u64, ms_je_block: Option<u64>) -> u64 {
    let sechstel = laenge / 6;
    let rand = match ms_je_block {
        None => sechstel,
        Some(ms) => {
            let zeit = EINREICHEN_RAND_MS.div_ceil(ms.max(1));
            (laenge * EINREICHEN_RAND_DREISSIGSTEL / 30).max(zeit).min(sechstel)
        }
    };
    laenge.saturating_sub(rand.max(1))
}

/// ⚑ **Der Annahmeschluss** (Festlegung des Projektinhabers vom 2026-12-08,
/// COMPUTE_PIPELINE D5 Teil 3): Ab dieser Stelle der Epoche nimmt der
/// Einstieg keinen neuen anonymen Auftrag mehr an; er kommt in der nächsten
/// Epoche an deren Pod. Fest [`ANNAHME_ABSTAND_MS`] vor dem Buchschluss
/// ([`einreichen_ab`]), über die Blockzeit des Netzes in Blöcke gerechnet.
///
/// 📌 Nach einer Übernahme durch die Reserve rechnete ein Pod 73 statt 32 s
/// und schloss erst nach dem Buchschluss ab; die Arbeit kam in kein Bündel,
/// und der Zwilling blieb unbezahlt (Podlauf der Nacht zum 2026-12-08).
/// Verworfen: eine Frist je Auftrag aus einer lokalen Messung (schwankt mit
/// der Last und dem Takt des Laufs).
///
/// Der nächste Pod nimmt nicht früher an: Er rechnet nur in der Epoche
/// seiner Zusage, und die gibt es vor dem Wechsel nicht. Der Nutzer wartet
/// die Zeit bis zum Wechsel.
///
/// ⚠️ **Höchstens ein Sechstel der Epoche** (2026-12-09), wie der Rand des
/// Buchschlusses. 📌 Bei 200 ms je Block sind 120 s die ganze Epoche von 600
/// Blöcken; im Vorlauf nahm der Einstieg darum keinen einzigen Auftrag an (179
/// abgewiesen, 0 von 8 beantwortet). Bei 6 s je Block greift die Grenze nicht
/// (20 von 100 Blöcken). Ohne Takt (`ms_je_block` null) nimmt er nie an.
pub fn annahmeschluss(laenge: u64, ms_je_block: u64) -> u64 {
    if ms_je_block == 0 {
        return 0;
    }
    let abstand = ANNAHME_ABSTAND_MS.div_ceil(ms_je_block).min(laenge / 6);
    einreichen_ab(laenge, Some(ms_je_block)).saturating_sub(abstand)
}

/// Der Abstand des Annahmeschlusses vor dem Buchschluss: 120 s, gut das
/// Doppelte einer Antwort im geschwächten Pod (73 s gemessen).
pub const ANNAHME_ABSTAND_MS: u64 = 120_000;

/// ⚑ **Ein anonymer Auftrag vom Gateway an den Knoten eines Pods**: der
/// Auftrag (Prompt im Einweg-Umschlag), die offen angegebenen Prompt-Token,
/// die unterschriebene Freigabe und das Glied für die Anzahlung.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Anonymauftrag {
    pub auftrag: crate::inferenzauftrag::Inferenzauftrag,
    pub prompt_token: u64,
    pub freigabe: Freigabe,
    pub index: u64,
    pub glied: Hash,
}

/// ⚑ **Das nächste Stück, die davor bezahlt**: Anfrage, Stück und das Glied
/// der Freigabekette, das die Zahlung bestätigt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Weiterauftrag {
    pub gateway: Address,
    pub anfrage: u64,
    pub nummer: u32,
    pub index: u64,
    pub glied: Hash,
}

/// ⚑ **Was der Nutzer dem Gateway schickt** (2026-12-05, Abwägung
/// Gatewayort): seinen Kanal, den selbst gewählten Einstieg (Miner) und
/// Pod, die offenen Prompt-Token für die Anzahlung, den versiegelten Auftrag
/// und das Glied seiner Hashkette, das die Anzahlung zahlt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Getrenntauftrag {
    pub kanal: crate::ids::SitzungId,
    pub einstieg: crate::ids::MinerId,
    pub pod: PodId,
    pub prompt_token: u64,
    pub auftrag: crate::inferenzauftrag::Inferenzauftrag,
    pub index: u64,
    pub glied: Hash,
}

/// Was bis vor Stück `nummer` bezahlt sein muss: die Anzahlung und alle
/// Stücke davor mit ihren Token.
pub fn bis_vor_stueck(prompt_token: u64, token_je_stueck: &[u32], nummer: u32) -> u64 {
    token_je_stueck
        .iter()
        .take(nummer as usize)
        .enumerate()
        .fold(anzahlung(prompt_token), |s, (i, t)| s.saturating_add(stueckpreis(i as u32, *t)))
}

/// Die Anzahlung: der Vorwärtspass über den Prompt.
pub fn anzahlung(prompt_token: u64) -> u64 {
    crate::inferenzauftrag::preis(prompt_token, 1)
}

/// Was Stück `nummer` (ab null) mit `token` Token kostet, nach Erhalt: das
/// erste Token kam mit der Anzahlung, jedes weitere kostet einen Credit.
pub fn stueckpreis(nummer: u32, token: u32) -> u64 {
    if nummer == 0 {
        u64::from(token.saturating_sub(1))
    } else {
        u64::from(token)
    }
}

/// ⚑ **Ein Stück einer anonymen Antwort**, wie es vom Pod über das Gateway
/// zum Nutzer geht: offen nur, was das Gateway zum Abrechnen braucht.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Stueckmeldung {
    /// Die Anfragenummer des Gateways.
    pub anfrage: u64,
    /// Die Nummer des Stücks, ab null.
    pub nummer: u32,
    /// Wie viele Token es trägt (offen, damit das Gateway nachfordern kann;
    /// der Nutzer zählt selbst nach).
    pub token: u32,
    /// Ob es das letzte ist (auch im Umschlag authentisiert).
    pub letztes: bool,
    /// Das versiegelte Stück (`myl_siegel::einweg`), Inhalt [`Stueckinhalt`].
    pub umschlag: Vec<u8>,
}

/// Was in einem versiegelten Stück steht.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Stueckinhalt {
    /// Die Token des Stücks; der Nutzer zählt sie und zahlt danach.
    pub token: Vec<u32>,
    /// Der Text dazu.
    pub text: String,
    /// Im letzten Stück: das Segment der Antwort, für einen Beleg.
    pub segment: Option<crate::ids::SegmentId>,
}

/// **Was das Gateway dem Pod zusagt.** Unterschrieben wird diese Botschaft;
/// die Glieder der Kette danach brauchen keine Unterschrift.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Freigabezusage {
    /// Das Gateway, das zahlt und haftet.
    pub gateway: Address,
    /// Der Pod, für den die Freigaben gelten.
    pub pod: PodId,
    /// Die Epoche der Anfrage.
    pub epoche: EpochId,
    /// Die zufällige Anfragenummer des Gateways.
    pub anfrage: u64,
    /// Die Wurzel der Freigabekette; ein Glied ist ein Credit.
    pub wurzel: Hash,
    /// Die Länge der Kette.
    pub laenge: u64,
}

/// Trennstring der Botschaft.
pub const DST_FREIGABE: &[u8] = b"MYELITH_FREIGABE_v1";

impl Freigabezusage {
    /// Die unterschriebene Botschaft.
    pub fn botschaft(&self) -> Vec<u8> {
        let mut b = DST_FREIGABE.to_vec();
        b.extend_from_slice(&borsh::to_vec(self).expect("Freigabezusage ist borsh-serialisierbar"));
        b
    }
}

/// ⚑ **Eine unterschriebene Freigabezusage**, mit BLS **und** ML-DSA-87 wie
/// jede Transaktion: Wer eines bricht, fälscht damit nichts.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Freigabe {
    pub zusage: Freigabezusage,
    pub bls: crate::bls::BlsSignature,
    pub pq: crate::pq::MlDsaSignatur,
}

impl Freigabe {
    /// Unterschreibt eine Zusage; das Gateway der Zusage muss der Inhaber
    /// des Bundes sein.
    pub fn unterschreiben(zusage: Freigabezusage, bund: &crate::pq::Schluesselbund) -> Option<Self> {
        let kenn = bund.kennschluessel().ok()?;
        if Address::aus_schluessel(&kenn) != zusage.gateway {
            return None;
        }
        let b = zusage.botschaft();
        Some(Self { bls: bund.bls.sign(&b).ok()?, pq: bund.pq.signiere(crate::pq::kontext::FREIGABE, &b), zusage })
    }

    /// ⚑ **Prüft beide Unterschriften** gegen die Schlüssel des Gateways,
    /// und dass die Adresse der Zusage aus genau diesen Schlüsseln folgt.
    pub fn pruefen(&self, gateway: &crate::pq::Doppelschluessel) -> bool {
        let b = self.zusage.botschaft();
        Address::aus_schluessel(&gateway.kennschluessel()) == self.zusage.gateway
            && gateway.bls.verify(&b, &self.bls)
            && gateway.pq.gilt(crate::pq::kontext::FREIGABE, &b, &self.pq)
    }

    /// ⚑ **Prüft ein offengelegtes Glied** gegen die Zusage: `k` Credits
    /// freigegeben, wenn `glied` das `k`-te Glied ist.
    pub fn glied_gilt(&self, k: u64, glied: &Hash) -> bool {
        crate::hashkette::pruefen((0, &self.zusage.wurzel), (k, glied), self.zusage.laenge, self.zusage.laenge).is_ok()
    }
}

#[cfg(test)]
mod tests {

    /// ⚑ **F11: der Annahmeschluss** liegt 120 s vor dem Buchschluss: bei
    /// 6 s je Block 20 Blöcke vor dem Rand von 20, also an Stelle 560 von 600;
    /// im Testtakt (600 ms und 200 ms) höchstens ein Sechstel davor.
    #[test]
    fn der_annahmeschluss_liegt_120_s_vor_dem_buchschluss() {
        assert_eq!(super::einreichen_ab(600, Some(6_000)), 580);
        assert_eq!(super::annahmeschluss(600, 6_000), 560);
        assert_eq!(super::einreichen_ab(600, Some(600)), 550);
        assert_eq!(super::annahmeschluss(600, 600), 450, "ein Sechstel statt 200 Blöcke");
        assert_eq!(super::einreichen_ab(600, Some(200)), 500);
        assert_eq!(super::annahmeschluss(600, 200), 400, "nicht die ganze Epoche");
        assert_eq!(super::annahmeschluss(600, 0), 0, "ohne Takt nie offen statt immer");
        assert_eq!(super::annahmeschluss(1, 6_000), 0);
        for ms in [100u64, 200, 600, 2_000, 6_000, 60_000] {
            let schluss = super::annahmeschluss(600, ms);
            let rest = super::einreichen_ab(600, Some(ms)) - schluss;
            assert!(rest * ms >= super::ANNAHME_ABSTAND_MS || rest == 100, "{ms} ms");
            assert!(schluss >= 300 || schluss == 0, "{ms} ms: mindestens die halbe Epoche offen");
        }
    }
    use super::*;
    use crate::hashkette::Hashkette;

    fn zusage(gateway: Address, kette: &Hashkette) -> Freigabezusage {
        Freigabezusage {
            gateway,
            pod: PodId::new([2; 32]),
            epoche: EpochId(9),
            anfrage: 0x1234_5678_9abc_def0,
            wurzel: kette.wurzel(),
            laenge: kette.laenge(),
        }
    }

    /// ⚑ **Die Freigabe gilt nur mit beiden Unterschriften des Gateways**,
    /// und ihre Glieder nur vorwärts aus ihrer eigenen Kette.
    #[test]
    fn eine_freigabe_gilt_nur_vom_gateway_und_nur_mit_ihren_gliedern() {
        let bund = crate::pq::Schluesselbund::probe(3);
        let doppel = bund.doppelschluessel().expect("Schlüssel");
        let ich = Address::aus_schluessel(&bund.kennschluessel().expect("Schlüssel"));
        let kette = Hashkette::neu([5; 32], 500).expect("Kette");
        let f = Freigabe::unterschreiben(zusage(ich, &kette), &bund).expect("unterschreiben");
        assert!(f.pruefen(&doppel));
        assert!(f.glied_gilt(17, &kette.glied(17).expect("Glied")));
        assert!(!f.glied_gilt(18, &kette.glied(17).expect("Glied")));
        assert!(!f.glied_gilt(501, &kette.glied(500).expect("Glied")));
        // ⛔️ Für einen anderen unterschreiben, verändern, fremde Schlüssel.
        let fremd = Address::new([9; 32]);
        assert!(Freigabe::unterschreiben(zusage(fremd, &kette), &bund).is_none());
        let mut x = f.clone();
        x.zusage.laenge += 1;
        assert!(!x.pruefen(&doppel), "Länge geändert");
        let mut y = f.clone();
        y.zusage.pod = PodId::new([3; 32]);
        assert!(!y.pruefen(&doppel), "Pod geändert");
        let andere = crate::pq::Schluesselbund::probe(4).doppelschluessel().expect("Schlüssel");
        assert!(!f.pruefen(&andere));
    }

    /// ⚑ **Anzahlung und Stücke ergeben den Preis der ganzen Anfrage.**
    #[test]
    fn anzahlung_und_stuecke_ergeben_den_preis() {
        for (p, n) in [(1u64, 1u32), (19, 8), (19, 16), (19, 17), (300, 100), (5, 4096)] {
            let mut summe = anzahlung(p);
            let mut rest = n;
            let mut i = 0u32;
            while rest > 0 {
                let t = rest.min(STUECK_TOKEN);
                summe += stueckpreis(i, t);
                rest -= t;
                i += 1;
            }
            assert_eq!(summe, crate::inferenzauftrag::preis(p, u64::from(n)), "Prompt {p}, neu {n}");
        }
    }
}
