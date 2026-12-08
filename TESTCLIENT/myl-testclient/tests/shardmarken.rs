//! **Die Marken der Shardanfragen und die Liste des Knotens passen
//! zusammen** (2026-10-27).
//!
//! Der Knoten reicht eine Shardanfrage über das Netz nur weiter, wenn ihre
//! Marke (das erste Byte in Borsh) auf seiner Liste steht
//! (`myl_node::nachschub::SHARDANFRAGEN_ERLAUBT`); die Reihenfolge der
//! Varianten steht in `myl-pod`. Zwei Kisten, eine Aussage: Hier wird jede
//! Variante gegen die Liste gehalten, damit eine neue Variante oder eine
//! umsortierte nicht still durchrutscht oder still gesperrt wird.

use myl_pod::shardweg::Shardanfrage;

fn marke(a: &Shardanfrage) -> u8 {
    borsh::to_vec(a).expect("Borsh")[0]
}

#[test]
fn jede_shardanfrage_steht_richtig_auf_der_liste_des_knotens() {
    let erlaubt = myl_node::nachschub::SHARDANFRAGEN_ERLAUBT;
    let nachricht = myl_pod::PodMessage::token_input(myl_types::ids::SegmentId::new([0; 32]), 1, 0, vec![0, 0], 0);
    // (Variante, wird über fremde Knoten weitergereicht)
    let faelle: Vec<(Shardanfrage, bool)> = vec![
        (Shardanfrage::Rechne(nachricht.clone()), true),
        (Shardanfrage::Zuschnitt, true),
        (Shardanfrage::Schluessel, true),
        // ⛔️ Fund 744: eine fertige Botschaft wird nicht mehr weitergereicht.
        (Shardanfrage::Unterschreibe { botschaft: Vec::new(), vtfe: 0, segmente: 0, zuschnitte: Vec::new() }, false),
        (Shardanfrage::SitzungVergessen(1), true),
        (Shardanfrage::DekodierDigest(1), true),
        (Shardanfrage::Profil, true),
        (Shardanfrage::GehalteneSitzungen, true),
        // Training über fremde Knoten ist nicht freigegeben.
        (Shardanfrage::TrainVorwaerts { sitzung: 1, hidden: Vec::new(), schritt: 0, lr_nenner: 1 }, false),
        (Shardanfrage::TrainRueckwaerts { sitzung: 1, g_aus: Vec::new(), lr_nenner: 1 }, false),
        (Shardanfrage::TrainAnwenden { schritt: 0, lr_nenner: 1 }, false),
        // Der Prefill als Stapel (Fund 650).
        (Shardanfrage::RechneStapel(vec![nachricht]), true),
        // Das Bündel als Struktur (Fund 744).
        (
            Shardanfrage::UnterschreibeBuendel {
                buendel: Box::new(myl_types::PoIBundle {
                    epoch: myl_types::ids::EpochId(1),
                    pod: myl_types::ids::PodId::new([0; 32]),
                    segments_root: myl_types::ids::MerkleRoot::new([0; 32]),
                    vtfe_claimed: 0,
                    aggregate_sig: myl_types::bls::BlsSignature([0; 96]),
                    segmente: 0,
                    ausgabenwurzel: myl_types::ids::MerkleRoot::new([0; 32]),
                    vertreter: Vec::new(),
                    sitzungen: Vec::new(),
                }),
                zuschnitte: Vec::new(),
            },
            true,
        ),
        // Das Buch des Shards (Stufe 4).
        (
            Shardanfrage::Abschliessen {
                epoche: 1,
                pod: myl_types::ids::PodId::new([0; 32]),
                sitzung: 1,
                durchlaeufe: 0,
                ab: 0,
                segmente: Vec::new(),
            },
            true,
        ),
        (Shardanfrage::Buch { epoche: 1, pod: myl_types::ids::PodId::new([0; 32]), ab: 0 }, true),
    ];
    for (i, (anfrage, soll)) in faelle.iter().enumerate() {
        let m = marke(anfrage);
        assert_eq!(m as usize, i, "die Variante an Stelle {i} trägt Marke {m}: umsortiert oder eingefügt statt angehängt");
        assert_eq!(erlaubt.contains(&m), *soll, "Marke {m} ({anfrage:?}) steht falsch auf der Liste des Knotens");
    }
    // ⛔️ Eine Marke hinter der letzten Variante steht nicht auf der Liste.
    assert!(!erlaubt.contains(&(faelle.len() as u8)), "die Liste erlaubt eine Marke, die es nicht gibt");
}

/// ⚑ **Der Knoten liest die Sitzungen einer Rechenfrage richtig** (Fund
/// 746): aus den echten Bytes von `myl-pod`, für eine Nachricht und einen
/// Stapel über mehrere Sitzungen, mit Spur und Nutzlast verschiedener Länge.
/// Gegenprobe: abgeschnitten, mit Anhängsel und ein zu langer Stapel werden
/// nicht gelesen; andere Marken tragen keine Sitzung.
#[test]
fn der_knoten_liest_die_sitzungen_einer_rechenfrage() {
    use myl_node::nachschub::{sitzungen_der_rechenfrage, STAPEL_HOECHSTENS};
    let nachricht = |sitzung: u64, spur: usize, nutzlast: usize| {
        let mut m = myl_pod::PodMessage::token_input(myl_types::ids::SegmentId::new([3; 32]), sitzung, 7, vec![1; nutzlast], 0);
        m.trace = vec![[9; 32]; spur];
        m
    };
    let eine = borsh::to_vec(&Shardanfrage::Rechne(nachricht(0xfeed_beef, 2, 5))).expect("Borsh");
    assert_eq!(sitzungen_der_rechenfrage(&eine), Some(vec![0xfeed_beef]));
    let stapel = borsh::to_vec(&Shardanfrage::RechneStapel(vec![nachricht(4, 0, 2), nachricht(u64::MAX, 3, 0), nachricht(9, 1, 7)])).expect("Borsh");
    assert_eq!(sitzungen_der_rechenfrage(&stapel), Some(vec![4, u64::MAX, 9]));
    // ⛔️ Gegenprobe.
    assert_eq!(sitzungen_der_rechenfrage(&eine[..eine.len() - 1]), None, "abgeschnitten");
    let mut lang = stapel.clone();
    lang.push(0);
    assert_eq!(sitzungen_der_rechenfrage(&lang), None, "Anhängsel");
    let zu_viele = borsh::to_vec(&Shardanfrage::RechneStapel(vec![nachricht(1, 0, 1); STAPEL_HOECHSTENS + 1])).expect("Borsh");
    assert_eq!(sitzungen_der_rechenfrage(&zu_viele), None, "mehr, als der Shard annimmt");
    assert_eq!(STAPEL_HOECHSTENS, myl_pod::shardweg::MAX_STAPEL, "dieselbe Grenze wie der Shard");
    assert_eq!(sitzungen_der_rechenfrage(&borsh::to_vec(&Shardanfrage::Zuschnitt).expect("Borsh")), Some(Vec::new()));
}
