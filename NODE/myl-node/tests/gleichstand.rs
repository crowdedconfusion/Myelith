//! Gleichstand zwischen NODE und NETWORKING.
//!
//! # Warum diese Datei nötig ist
//!
//! Zwei Stellen im Projekt rechnen dieselbe Ableitung aus, und keine
//! von beiden kann die andere sehen:
//!
//! - `myl_node::stimmsatzdatei::Stimmberechtigter::kennung` bildet aus dem
//!   BLS-Schlüssel eines Validators seine `MinerId`.
//! - `myl_net::endpunkt_aus_schluessel` bildet aus demselben Schlüssel
//!   den Endpunkt einer verschlüsselten Sitzung.
//!
//! Der Grund für die Trennung ist die Schichtung: `myl-net` ist L0 und
//! darf die Stimmsatzdatei nicht kennen. Der Preis ist eine
//! **Doppelrechnung**, und Doppelrechnungen laufen auseinander, sobald
//! jemand eine von beiden anfasst.
//!
//! ⚑ **Was auseinanderlaufen würde, wenn niemand hinsähe:** Die
//! Sitzungsschicht prüft eine Epochenankündigung, indem sie den
//! Endpunkt aus dem mitgeführten Schlüssel ableitet und mit dem
//! vergleicht, den der Pod-Pfad nennt. Der Pod-Pfad führt `MinerId`s.
//! Rechnen die beiden Seiten verschieden, passt **keine einzige**
//! Ankündigung mehr, und der Fehler sähe aus wie ein Angriff: Jede
//! Prüfung meldet „gehört zu einem anderen Endpunkt", und niemand käme
//! auf die Idee, dass beide Seiten recht haben.
//!
//! Diese Datei ist der Ort, an dem das auffällt, bevor es passiert.

use myl_node::stimmsatzdatei::Stimmberechtigter;
use myl_types::pq::Schluesselbund;

fn validator_mit(sk: &Schluesselbund, stake: u64) -> Stimmberechtigter {
    Stimmberechtigter {
        pubkey: sk.bls.public_key().expect("Schlüssel"),
        pop: sk.bls.prove_possession().expect("Besitznachweis"),
        stake,
        pq: sk.pq.oeffentlich().clone(),
    }
}

fn validator(saat: u8, stake: u64) -> Stimmberechtigter {
    validator_mit(&Schluesselbund::probe(saat), stake)
}

/// ⚑ Seit 2026-12-04 hängen beide an beiden Schlüsseln.
fn kenn(v: &Stimmberechtigter) -> myl_types::pq::Kennschluessel {
    myl_types::pq::Kennschluessel::neu(v.pubkey, &v.pq)
}

#[test]
fn die_minerid_des_stimmsatzes_ist_der_sitzungsendpunkt() {
    // Die eine Aussage, um die es geht: Wer in der Stimmsatzdatei steht,
    // ist im Sitzungskanal derselbe.
    for saat in [1u8, 7, 42, 200] {
        let v = validator(saat, 1_000);
        let aus_dem_stimmsatz = v.kennung();
        let aus_der_netzschicht = myl_net::endpunkt_aus_schluessel(&kenn(&v));
        assert_eq!(
            aus_der_netzschicht.bytes(),
            aus_dem_stimmsatz.as_bytes(),
            "MinerId und Sitzungsendpunkt sind auseinandergelaufen (Saat {saat})"
        );
    }
}

#[test]
fn verschiedene_schluessel_geben_verschiedene_endpunkte() {
    // Die Gegenprobe: Ohne sie hieße der Test oben auch dann „gleich",
    // wenn beide Seiten konstant dasselbe zurückgäben.
    let a = validator(1, 1_000);
    let b = validator(2, 1_000);
    assert_ne!(
        myl_net::endpunkt_aus_schluessel(&kenn(&a)),
        myl_net::endpunkt_aus_schluessel(&kenn(&b))
    );
    assert_ne!(a.kennung(), b.kennung());
}

#[test]
fn eine_ankuendigung_wird_gegen_die_stimmsatz_kennung_geprueft() {
    // Der Weg, wie er im Betrieb läuft: Der Pod-Pfad nennt eine
    // MinerId, die Ankündigung kommt vom Netz, und geprüft wird gegen
    // genau diese MinerId. Ohne Register, ohne Zuordnungstabelle.
    let sk = Schluesselbund::probe(9);
    let v = validator_mit(&sk, 1_000);
    let aus_dem_pod_pfad = myl_net::Endpunkt::aus_bytes(*v.kennung().as_bytes());

    let epochenschluessel = myl_net::Epochenschluessel::probe(myl_types::ids::EpochId(9), [3u8; 32]);
    let ankuendigung =
        myl_net::Epochenankuendigung::neu(&sk, &epochenschluessel).expect("ankündigen");

    assert_eq!(
        ankuendigung
            .pruefe(aus_dem_pod_pfad, myl_types::ids::EpochId(9))
            .expect("prüfen")
            .punkt,
        epochenschluessel.punkt()
    );

    // Und ein anderer Validator kommt darüber nicht herein.
    let fremd = Schluesselbund::probe(10);
    let fremde = myl_net::Epochenankuendigung::neu(&fremd, &epochenschluessel).expect("ankündigen");
    assert!(fremde
        .pruefe(aus_dem_pod_pfad, myl_types::ids::EpochId(9))
        .is_err());
}

/// ⚑ **Die Blockzeit des Testnetzes, gegen die Governance.** Sperrfrist,
/// Streitfrist und Vertrauensfrist stehen in Epochen und meinen Stunden; das
/// stimmt nur, solange `slot_ms` mal `BLOECKE_JE_EPOCHE` die Epochenlaenge
/// der Vorgabe ergibt. Die Probekette laeuft mit Absicht schneller.
#[test]
fn die_blockzeit_des_testnetzes_folgt_der_governance() {
    use myl_governance::{Parameter, ParameterRegistry};
    let reg = ParameterRegistry::vorgabe();
    let zahl = |p| reg.wert(p).als_ganzzahl().expect("Ganzzahl");
    let netz = myl_node::netz::TESTNETZ_INT4;
    assert_eq!(netz.slot_ms, zahl(Parameter::Blockzeit));
    assert_eq!(netz.slot_ms * myl_consensus::block::BLOECKE_JE_EPOCHE, zahl(Parameter::Epochenlaenge) * 1_000);
}
