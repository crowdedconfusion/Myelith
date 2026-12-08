//! ⚑ **Stufe 4: das Buch im Shard** (2026-12-07), gegen die Angriffe aus
//! der Abwägung „Ein Pod, ein Bündel“ (Fund 743).
//!
//! Ein echtes Modell über vier Shards in diesem Prozess. Geprüft wird:
//!
//! 1. Zwei Ortsdienste über demselben Pod bauen **dasselbe** Bündel, mit
//!    den Sitzungen beider; die Unterschrift gilt gegen die Mitglieder.
//!    📌 Vorher baute jeder sein eigenes, eines gewann, und die Arbeit des
//!    anderen kam in keines.
//! 2. Nach der Abfrage ist das Buch geschlossen: Eine später gelieferte
//!    Sitzung ändert das Bündel nicht.
//! 3. Ein Bündel mit einer erfundenen Sitzung, eines mit einer falschen
//!    Segmentzahl und ein zweites, anderes Bündel derselben Epoche
//!    unterschreibt kein Mitglied.
//! 4. Abschliessen kann man nur, was der Shard selbst gerechnet hat, und
//!    eine Sitzung nicht in zwei Büchern.

use std::path::PathBuf;
use std::sync::Arc;

use integer_llm_runtime::loader::load_model;
use myl_pod::coordinator::Coordinator;
use myl_pod::shard::ShardNode;
use myl_pod::shardweg::{bedienen, Shardanfrage, Shardantwort};
use myl_types::bls::BlsSecretKey;
use myl_types::ids::{EpochId, MinerId, PodId};

mod artefakte;

fn artifacts_dir() -> PathBuf {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let mut p = PathBuf::from(manifest);
    p.push("../../INTEGER_LLM/artifacts/sparrow-0.6b-int8");
    p
}

fn schluessel(s: usize) -> BlsSecretKey {
    BlsSecretKey::key_gen(&[(s as u8 + 1) * 29; 32]).expect("BLS KeyGen")
}

fn shards_bauen(model: Arc<integer_llm_runtime::model::IntegerModel>) -> Vec<Arc<ShardNode>> {
    let n = model.num_layers;
    let je = n / 4;
    let grenzen = [0usize, je, 2 * je, 3 * je, n];
    (0..4)
        .map(|s| Arc::new(ShardNode::new(s, grenzen[s], grenzen[s + 1], s == 0, s == 3, model.clone(), schluessel(s), 8)))
        .collect()
}

fn unterschreiben(shard: &ShardNode, buendel: &myl_types::PoIBundle, zuschnitte: &[myl_tokenomics::ShardZuschnitt]) -> Result<(), String> {
    match bedienen(shard, &Shardanfrage::UnterschreibeBuendel { buendel: Box::new(buendel.clone()), zuschnitte: zuschnitte.to_vec() }) {
        Shardantwort::Unterschrift(_) => Ok(()),
        Shardantwort::Fehler(f) => Err(f),
        andere => Err(format!("{andere:?}")),
    }
}

#[test]
fn zwei_ortsdienste_ein_buendel_aus_dem_buch() {
    let dir = artifacts_dir();
    if !artefakte::vorhanden(&dir) {
        return;
    }
    let model = Arc::new(load_model(&dir).expect("Modell"));
    let shards = shards_bauen(model);
    let zuschnitte: Vec<_> = shards.iter().map(|s| s.zuschnitt()).collect();
    let (pod, epoche) = (PodId::new([0x47; 32]), EpochId(5));
    let tuer = Coordinator::new(pod, epoche, shards.clone());
    let einstieg = Coordinator::new(pod, epoche, shards.clone());
    let prompt = [9707u32, 11, 1879];

    // Zwei Ortsdienste, je eine Sitzung, über denselben Pod.
    let a = tuer.rechne(1, &prompt, 3);
    let b = einstieg.rechne(2, &prompt, 4);
    assert!(!a.token.is_empty() && !b.token.is_empty(), "beide Läufe lieferten");
    let (eigene_a, eigene_b) = (tuer.segmentzahl(), einstieg.segmentzahl());

    // ⚑ Eine Sitzung, deren Pässe gerechnet, die aber nie geliefert wurde
    //   (ein angehaltener Lauf): Sie kommt in kein Bündel.
    let angehalten = Coordinator::new(pod, epoche, shards.clone());
    let _ = angehalten.rechne(3, &prompt, 2);
    for s in &shards {
        let n = match bedienen(s, &Shardanfrage::Abschliessen { epoche: 5, pod, sitzung: 3, durchlaeufe: 0, ab: 0, segmente: Vec::new() }) {
            Shardantwort::Erledigt => 0,
            andere => panic!("Herausnehmen abgelehnt: {andere:?}"),
        };
        assert_eq!(n, 0);
    }

    // 1. Beide bauen dasselbe Bündel, mit beiden Sitzungen.
    let (buendel_a, folge) = tuer.buendel_aus_dem_buch().expect("Bündel der Tür");
    let (buendel_b, _) = einstieg.buendel_aus_dem_buch().expect("Bündel des Einstiegs");
    assert_eq!(buendel_a, buendel_b, "zwei Ortsdienste, zwei verschiedene Bündel");
    let sitzungen: Vec<u64> = buendel_a.sitzungen.iter().map(|z| z.sitzung).collect();
    assert_eq!(sitzungen, vec![1, 2], "nicht genau die gelieferten Sitzungen beider");
    assert_eq!(buendel_a.segmente as usize, eigene_a + eigene_b);
    assert_eq!(folge.len(), eigene_a + eigene_b);
    let mitglieder: Vec<_> = (0..4)
        .map(|s| {
            let k = schluessel(s);
            (MinerId::new([s as u8 + 1; 32]), k.public_key().expect("pk"), k.prove_possession().expect("pop"))
        })
        .collect();
    let mitgliedschaft = myl_consensus::poi::PodMembership::new(epoche, pod, MinerId::new([1; 32]), mitglieder).expect("Mitgliedschaft");
    myl_consensus::poi::verify_bundle_signature(&buendel_a, &mitgliedschaft).expect("die Unterschrift gilt gegen die Mitglieder");

    // 2. Das Buch ist geschlossen: Eine spätere Sitzung ändert nichts.
    let spaet = tuer.rechne(4, &prompt, 2);
    assert!(!spaet.token.is_empty(), "die Antwort kommt trotzdem");
    let (buendel_c, _) = tuer.buendel_aus_dem_buch().expect("noch einmal");
    assert_eq!(buendel_c, buendel_a, "eine Sitzung nach dem Schliessen kam ins Bündel");

    // 3a. Eine erfundene Sitzung: Kein Mitglied unterschreibt.
    let mut erfunden = buendel_a.clone();
    erfunden.sitzungen.push(myl_types::Sitzungszeugnis { sitzung: 99, segmente: 5, wurzel: myl_types::MerkleRoot::new([7; 32]) });
    erfunden.segmente += 5;
    for (j, s) in shards.iter().enumerate() {
        let f = unterschreiben(s, &erfunden, &zuschnitte).expect_err("ein Mitglied unterschrieb eine erfundene Sitzung");
        eprintln!("Shard {j}: {f}");
    }
    // 3b. Eine falsche Segmentzahl für eine echte Sitzung.
    let mut aufgeblasen = buendel_a.clone();
    aufgeblasen.sitzungen[0].segmente += 3;
    aufgeblasen.segmente += 3;
    for s in &shards {
        assert!(unterschreiben(s, &aufgeblasen, &zuschnitte).is_err(), "ein Mitglied unterschrieb eine aufgeblasene Sitzung");
    }
    // 3c. Ein zweites, anderes Bündel derselben Epoche (nur die Tür): auch
    //   das Mitglied, das die Sitzung kennt, unterschreibt es nicht.
    let mut nur_tuer = buendel_a.clone();
    nur_tuer.sitzungen.retain(|z| z.sitzung == 1);
    nur_tuer.segmente = nur_tuer.sitzungen[0].segmente;
    for (j, s) in shards.iter().enumerate() {
        let f = unterschreiben(s, &nur_tuer, &zuschnitte).expect_err("ein Mitglied unterschrieb ein zweites Bündel");
        if j > 0 {
            assert!(f.contains("schon ein anderes Bündel"), "Shard {j}: {f}");
        }
    }
    // Dasselbe Bündel noch einmal: dieselbe Unterschrift, kein Fehler.
    for s in &shards {
        unterschreiben(s, &buendel_a, &zuschnitte).expect("dasselbe Bündel noch einmal");
    }

    // 4. Abschliessen nur, was gerechnet ist, und nicht in zwei Büchern.
    assert!(shards[1].abschliessen((5, pod), 77, 3, Vec::new()).is_err(), "eine nie gerechnete Sitzung abgeschlossen");
    assert!(shards[1].abschliessen((5, pod), 2, 40, Vec::new()).is_err(), "mehr Pässe abgeschlossen als gerechnet");
    assert!(
        shards[1].abschliessen((6, PodId::new([0x48; 32])), 2, 1, Vec::new()).is_err(),
        "dieselbe Sitzung in einem zweiten Buch abgeschlossen"
    );

    // 5. Eine lange Sitzung kommt an der ersten Position in Teilen an
    //    (`abschluss_teile`), lückenlos; eine Lücke wird abgelehnt.
    let naechste = Coordinator::new(pod, EpochId(6), shards.clone());
    let lauf = naechste.rechne(10, &prompt, 4);
    assert!(!lauf.token.is_empty());
    let mut segmente: Vec<_> = naechste.completed_segments();
    segmente.sort_by_key(|c| c.position);
    let n = segmente.len() as u64;
    let teile = myl_pod::coordinator::abschluss_teile(segmente.clone(), 1);
    assert_eq!(teile.len() as u64, n, "ein Segment je Teil bei einem Byte Budget");
    let frage = |ab: u64, s: Vec<_>| Shardanfrage::Abschliessen { epoche: 6, pod, sitzung: 10, durchlaeufe: n, ab, segmente: s };
    assert!(matches!(bedienen(&shards[0], &frage(0, segmente[..1].to_vec())), Shardantwort::Erledigt));
    assert!(matches!(bedienen(&shards[0], &frage(2, segmente[2..3].to_vec())), Shardantwort::Fehler(_)), "eine Lücke angenommen");
    for (ab, teil) in &teile {
        assert!(matches!(bedienen(&shards[0], &frage(*ab, teil.clone())), Shardantwort::Erledigt), "Teil ab {ab} abgelehnt");
    }
    let (buendel, folge) = naechste.buendel_aus_dem_buch().expect("Bündel der Epoche 6");
    assert_eq!(folge.len() as u64, n);
    assert_eq!(buendel.sitzungen.iter().map(|z| (z.sitzung, u64::from(z.segmente))).collect::<Vec<_>>(), vec![(10, n)]);
}
