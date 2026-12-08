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
