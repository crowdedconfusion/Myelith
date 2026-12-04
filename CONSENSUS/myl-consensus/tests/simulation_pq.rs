//! ⚑ **Simulation: beide Beine im Konsens, auf Herz und Nieren** (E8a,
//! 2026-12-04).
//!
//! Geprueft wird, was ein Angreifer versuchen wuerde, der **BLS gebrochen**
//! hat (er kann jede BLS-Unterschrift bilden) oder **ML-DSA** (er kann jede
//! ML-DSA-Unterschrift bilden), aber nicht beides:
//!
//! 1. **Pruefpunktstimmen und Zertifikate:** jedes gekippte Byte des
//!    ML-DSA-Beins, jede ML-DSA-Unterschrift aus einem anderen Kontext
//!    (Erzeuger, Transaktion, Ankuendigung, Saat) ueber dieselben Bytes, eine
//!    fremde, eine vertauschte; dazu eine gefaelschte BLS-Unterschrift bei
//!    echtem ML-DSA-Bein. Nichts davon traegt.
//! 2. **Erzeugerunterschriften:** dieselben Faelle, und ein untergeschobener
//!    Schluessel (BLS oder ML-DSA) aendert die Kennung des Erzeugers.
//! 3. **Transaktionen:** dieselben Faelle im Einzel- und im Stapelweg.
//! 4. **Kennungen:** ueber viele Schluesselpaare keine zwei gleich, und
//!    jedes Bein aendert die Kennung.
//!
//! Umfang: `MYL_SIMULATION=voll` kippt jedes Byte der ML-DSA-Unterschrift
//! und zieht mehr Schluessel; ohne die Variable eine Stichprobe.

use myl_consensus::block::{Anweisung, Block, BlockHeader, Erzeugerunterschrift, Transaktion};
use myl_consensus::pruefpunkt::{Pruefpunktstimme, Pruefpunktzertifikat, Quelle};
use myl_consensus::validator::{VotingMember, VotingSet};
use myl_types::hash::Hash;
use myl_types::ids::MinerId;
use myl_types::pq::{kontext, Kennschluessel, MlDsaSignatur, Schluesselbund, ML_DSA_87_SIG_LEN};

fn voll() -> bool {
    std::env::var("MYL_SIMULATION").as_deref() == Ok("voll")
}

/// Gesaeter Zufall fuer die Auswahl, nicht fuer Schluessel.
struct Zufall(u64);
impl Zufall {
    fn zahl(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

/// Die Stellen, die gekippt werden: alle, oder eine Stichprobe samt Raendern.
fn stellen(z: &mut Zufall) -> Vec<usize> {
    if voll() {
        (0..ML_DSA_87_SIG_LEN).collect()
    } else {
        let mut v: Vec<usize> = (0..48).map(|_| (z.zahl() % ML_DSA_87_SIG_LEN as u64) as usize).chain([0, ML_DSA_87_SIG_LEN - 1]).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

fn gekippt(s: &MlDsaSignatur, i: usize, maske: u8) -> MlDsaSignatur {
    let mut b = *s.bytes();
    b[i] ^= maske;
    MlDsaSignatur::aus_bytes(&b).expect("Laenge")
}

/// Die anderen Kontexte: Eine ML-DSA-Unterschrift aus einem von ihnen ueber
/// dieselben Bytes darf im eigenen nicht tragen.
const FREMDE_KONTEXTE: [&[u8]; 4] = [kontext::ERZEUGER, kontext::TRANSAKTION, kontext::ANKUENDIGUNG, kontext::SAAT];

struct Mitglied {
    bund: Schluesselbund,
    id: MinerId,
}

fn mitglieder(n: u8) -> Vec<Mitglied> {
    (1..=n)
        .map(|b| {
            let bund = Schluesselbund::probe(b);
            let id = MinerId::aus_schluessel(&bund.kennschluessel().expect("Kennschluessel"));
            Mitglied { bund, id }
        })
        .collect()
}

fn satz(m: &[Mitglied]) -> VotingSet {
    VotingSet::from_members(
        m.iter()
            .map(|x| {
                (
                    x.id,
                    VotingMember { pubkey: x.bund.bls.public_key().expect("pk"), weight: 1, pq_schluessel: x.bund.pq.oeffentlich().clone() },
                )
            })
            .collect(),
    )
}

#[test]
fn pruefpunkte_tragen_nur_mit_beiden_beinen() {
    let mut z = Zufall(0x5052_5546_5055_4e4b);
    let m = mitglieder(7);
    let s = satz(&m);
    let block = Hash::sha256(b"Block an 150");
    let bindung = Hash::sha256(b"bindung");
    let stimmen: Vec<Pruefpunktstimme> =
        m.iter().map(|x| Pruefpunktstimme::unterschreiben(150, block, bindung, Quelle::GENESIS, x.id, &x.bund).expect("Stimme")).collect();
    assert!(stimmen.iter().all(|v| v.traegt(&s)));
    let mut abgewiesen = 0usize;

    // Das ML-DSA-Bein einer echten Stimme, Byte fuer Byte gekippt.
    for i in stellen(&mut z) {
        for maske in if voll() { &[0x01u8, 0x80, 0xff][..] } else { &[0x01u8][..] } {
            let mut v = stimmen[0].clone();
            v.signatur_pq = gekippt(&v.signatur_pq, i, *maske);
            assert!(!v.traegt(&s), "Byte {i}, Maske {maske:#x}: gekipptes ML-DSA-Bein trug");
            abgewiesen += 1;
        }
    }
    // Ein ML-DSA-Bein aus einem anderen Kontext ueber dieselben Bytes: die
    // Faelschung, die ein Brecher von BLS aus einer anderen Rolle desselben
    // Schluessels holen koennte.
    for k in FREMDE_KONTEXTE {
        let mut v = stimmen[0].clone();
        v.signatur_pq = m[0].bund.pq.signiere(k, &v.nachricht());
        assert!(!v.traegt(&s), "ML-DSA aus fremdem Kontext trug");
        abgewiesen += 1;
    }
    // Wie nach einem Bruch von BLS: gueltige BLS-Unterschrift, ML-DSA-Bein
    // eines anderen Mitglieds oder einer anderen Hoehe.
    let mut v = stimmen[0].clone();
    v.signatur_pq = stimmen[1].signatur_pq.clone();
    assert!(!v.traegt(&s));
    let andere = Pruefpunktstimme::unterschreiben(300, block, bindung, Quelle { hoehe: 150, block_hash: block }, m[0].id, &m[0].bund).expect("Stimme");
    let mut v = stimmen[0].clone();
    v.signatur_pq = andere.signatur_pq.clone();
    assert!(!v.traegt(&s));
    // Wie nach einem Bruch von ML-DSA: echtes ML-DSA-Bein, BLS eines anderen.
    let mut v = stimmen[0].clone();
    v.signatur = stimmen[1].signatur;
    assert!(!v.traegt(&s));
    abgewiesen += 3;

    // Zertifikate: aus fuenf von sieben; jede Stelle der Liste gekippt,
    // vertauscht, ersetzt.
    let z5 = Pruefpunktzertifikat::aus_stimmen(&stimmen[..5]).expect("Zertifikat");
    assert_eq!(z5.verify(&s), Ok(()));
    for j in 0..z5.signaturen_pq.len() {
        for i in [0usize, 1, ML_DSA_87_SIG_LEN / 2, ML_DSA_87_SIG_LEN - 1] {
            let mut c = z5.clone();
            c.signaturen_pq[j] = gekippt(&c.signaturen_pq[j], i, 0x40);
            assert!(c.verify(&s).is_err(), "Zertifikat, Unterzeichner {j}, Byte {i}");
            abgewiesen += 1;
        }
        for k in FREMDE_KONTEXTE {
            let mut c = z5.clone();
            let wer = m.iter().find(|x| x.id == c.unterzeichner[j]).expect("Mitglied");
            c.signaturen_pq[j] = wer.bund.pq.signiere(k, &stimmen[0].nachricht());
            assert!(c.verify(&s).is_err(), "Zertifikat mit fremdem Kontext an {j}");
            abgewiesen += 1;
        }
    }
    for (a, b) in [(0usize, 1usize), (1, 4), (2, 3)] {
        let mut c = z5.clone();
        c.signaturen_pq.swap(a, b);
        assert!(c.verify(&s).is_err());
        abgewiesen += 1;
    }
    eprintln!("[simulation] Pruefpunkte: {abgewiesen} Faelschungen abgewiesen (voll: {})", voll());
}

#[test]
fn erzeugerunterschriften_tragen_nur_mit_beiden_beinen() {
    let mut z = Zufall(0x4552_5a45_5547_4552);
    let m = mitglieder(3);
    let mut block = Block::new(BlockHeader {
        height: 42,
        epoch: 0,
        prev_block_hash: Hash::sha256(b"vorher"),
        timestamp_ms: 7,
        state_root: Hash::sha256(b"wurzel"),
        pruefpunkt: None,
        slot: 0,
    });
    block.unterschreiben(&m[0].bund).expect("unterschreiben");
    assert_eq!(block.erzeuger(), Ok(Some(m[0].id)));
    let echt = block.unterschrift.clone().expect("unterschrieben");
    let nachricht = block.erzeugernachricht();
    let mut abgewiesen = 0usize;
    for i in stellen(&mut z) {
        let mut u = echt.clone();
        u.signatur_pq = gekippt(&u.signatur_pq, i, 0x01);
        assert!(!u.traegt(&nachricht), "Byte {i}");
        abgewiesen += 1;
    }
    for k in [kontext::PRUEFPUNKT, kontext::TRANSAKTION, kontext::ANKUENDIGUNG, kontext::SAAT] {
        let mut u = echt.clone();
        u.signatur_pq = m[0].bund.pq.signiere(k, &nachricht);
        assert!(!u.traegt(&nachricht));
        abgewiesen += 1;
    }
    // Untergeschobene Schluessel samt passender eigener Unterschrift: Die
    // Kennung ist dann eine andere, nie die des Opfers.
    let boese = &m[2].bund;
    let mut nur_pq = echt.clone();
    nur_pq.pq_schluessel = boese.pq.oeffentlich().clone();
    nur_pq.signatur_pq = boese.pq.signiere(kontext::ERZEUGER, &nachricht);
    assert!(nur_pq.traegt(&nachricht), "Die Unterschriften selbst tragen");
    assert_ne!(nur_pq.erzeuger(), m[0].id, "ein fremder ML-DSA-Schluessel gab die Kennung des Opfers");
    let mut nur_bls = echt.clone();
    nur_bls.schluessel = boese.bls.public_key().expect("pk");
    nur_bls.signatur = boese.bls.sign(&nachricht).expect("BLS");
    assert!(nur_bls.traegt(&nachricht));
    assert_ne!(nur_bls.erzeuger(), m[0].id, "ein fremder BLS-Schluessel gab die Kennung des Opfers");
    // Eine Unterschrift ueber einen anderen Block traegt nicht.
    let mut anderer = block.clone();
    anderer.header.timestamp_ms += 1;
    let u2 = Erzeugerunterschrift::neu(&m[0].bund, &anderer.erzeugernachricht()).expect("u");
    let mut v = echt.clone();
    v.signatur_pq = u2.signatur_pq;
    assert!(!v.traegt(&nachricht));
    abgewiesen += 3;
    eprintln!("[simulation] Erzeuger: {abgewiesen} Faelschungen abgewiesen (voll: {})", voll());
}

#[test]
fn transaktionen_tragen_nur_mit_beiden_beinen() {
    let mut z = Zufall(0x5452_414e_5341_4b54);
    let netz = Hash::sha256(b"simulation");
    let m = mitglieder(4);
    let tx = Transaktion::signiere(&netz, &m[0].bund, 3, Anweisung::Burn { betrag: 9 }).expect("signieren");
    assert!(tx.clone().pruefe(&netz).is_ok());
    let bytes = tx.bytes_zum_signieren(&netz);
    let mut abgewiesen = 0usize;
    let mut stapel = vec![tx.clone()];
    for i in stellen(&mut z) {
        let mut t = tx.clone();
        t.signatur_pq = gekippt(&t.signatur_pq, i, 0x02);
        assert!(t.clone().pruefe(&netz).is_err(), "Byte {i}");
        if stapel.len() < 16 {
            stapel.push(t);
        }
        abgewiesen += 1;
    }
    for k in [kontext::PRUEFPUNKT, kontext::ERZEUGER, kontext::ANKUENDIGUNG, kontext::SAAT] {
        let mut t = tx.clone();
        t.signatur_pq = m[0].bund.pq.signiere(k, &bytes);
        assert!(t.clone().pruefe(&netz).is_err());
        stapel.push(t);
        abgewiesen += 1;
    }
    // Im Stapel: Das BLS-Bein jeder Faelschung ist echt, der Stapel traegt
    // also; trotzdem faellt jede einzeln heraus, nur die echte bleibt.
    let aus = myl_consensus::block::pruefe_alle(&stapel, &netz);
    assert!(aus[0].is_some());
    assert!(aus[1..].iter().all(Option::is_none), "eine Faelschung kam im Stapel durch");
    // Ein Brecher von BLS, der ein fremdes Konto bewegen will: eigener
    // ML-DSA-Schluessel, BLS des Opfers. Die Bytes nennen den Fingerabdruck,
    // die Adresse folgt daraus: Er bewegt nur ein Konto, das ihm gehoert.
    let boese = &m[3].bund;
    let mut t = tx.clone();
    t.absender_pq = boese.pq.oeffentlich().clone();
    let b2 = t.bytes_zum_signieren(&netz);
    t.signatur = m[0].bund.bls.sign(&b2).expect("BLS, wie nach einem Bruch");
    t.signatur_pq = boese.pq.signiere(kontext::TRANSAKTION, &b2);
    assert!(t.clone().pruefe(&netz).is_ok(), "seine Unterschriften selbst tragen");
    assert_ne!(t.absender_adresse(), tx.absender_adresse(), "er bewegte das Konto des Opfers");
    abgewiesen += 1;
    eprintln!("[simulation] Transaktionen: {abgewiesen} Faelschungen abgewiesen (voll: {})", voll());
}

#[test]
fn kennungen_binden_beide_schluessel() {
    let n: u8 = if voll() { 200 } else { 24 };
    let buende: Vec<Schluesselbund> = (0..n).map(Schluesselbund::probe).collect();
    let mut gesehen = std::collections::BTreeSet::new();
    for (i, a) in buende.iter().enumerate() {
        let k = a.kennschluessel().expect("k");
        assert!(gesehen.insert(k.kennung()), "zwei gleiche Kennungen");
        // Jedes Bein allein aendert die Kennung.
        let b = &buende[(i + 1) % buende.len()];
        let kb = b.kennschluessel().expect("k");
        assert_ne!(Kennschluessel { bls: k.bls, pq: kb.pq }.kennung(), k.kennung());
        assert_ne!(Kennschluessel { bls: kb.bls, pq: k.pq }.kennung(), k.kennung());
    }
    eprintln!("[simulation] Kennungen: {n} Schluesselpaare, keine zwei gleich, jedes Bein bindet");
}
