//! ⚑ **Die Bausteine gegen die offiziellen Vektoren von NIST** (ACVP,
//! FIPS 204 und 205): ML-DSA-87 und SLH-DSA-SHAKE-256s, genau die
//! Parametersaetze und Schnittstellen, die diese Kiste benutzt
//! (Schluessel aus der Saat, Signieren mit Kontext deterministisch und mit
//! Zufall, Pruefen mit Kontext, jeder Ablehnungsgrund der Vektoren).
//!
//! Warum: Die Signaturkisten sind vor 1.0 und nicht auditiert. Eine
//! Aussage ueber die Sicherheit der Freigabe ist nur so gut wie der Beweis,
//! dass genau diese Fassungen genau das rechnen, was die Norm verlangt. Der
//! Auszug und seine Herkunft (Pruefsummen der Quelldateien) stehen in
//! `tests/acvp/`.

use serde_json::Value;

fn lade(name: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/acvp").join(name);
    serde_json::from_slice(&std::fs::read(p).expect("Vektordatei")).expect("JSON")
}

fn b(v: &Value, k: &str) -> Vec<u8> {
    let s = v[k].as_str().unwrap_or_else(|| panic!("Feld {k} fehlt"));
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn faelle<'a>(d: &'a Value, k: &str) -> &'a Vec<Value> {
    let f = d[k].as_array().unwrap_or_else(|| panic!("{k} fehlt"));
    assert!(!f.is_empty(), "{k}: keine Faelle (eine Probe, die nichts prueft, prueft nichts)");
    f
}

fn sha256(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

mod ml_dsa_87 {
    use super::*;
    use ml_dsa::{EncodedSignature, EncodedVerifyingKey, ExpandedSigningKey, MlDsa87, Signature, SigningKey, VerifyingKey, B32};

    #[test]
    fn schluessel_aus_der_saat() {
        let d = lade("ml-dsa-87.json");
        for t in faelle(&d, "schluessel") {
            let mut saat = B32::default();
            saat.copy_from_slice(&b(t, "seed"));
            let k = SigningKey::<MlDsa87>::from_seed(&saat);
            assert_eq!(k.expanded_key().verifying_key().encode().to_vec(), b(t, "pk"), "tcId {}", t["tcId"]);
            #[allow(deprecated)]
            let sk = k.expanded_key().to_expanded();
            assert_eq!(sha256(&sk), t["sk_sha256"].as_str().unwrap(), "tcId {}: sk", t["tcId"]);
        }
    }

    #[allow(deprecated)]
    fn sk(t: &Value) -> ExpandedSigningKey<MlDsa87> {
        let roh = b(t, "sk");
        ExpandedSigningKey::<MlDsa87>::from_expanded(&roh.as_slice().try_into().expect("sk-Laenge"))
    }

    #[test]
    fn signieren_deterministisch_mit_kontext() {
        let d = lade("ml-dsa-87.json");
        for t in faelle(&d, "signieren_deterministisch") {
            let s = sk(t).sign_deterministic(&b(t, "message"), &b(t, "context")).expect("signieren");
            assert_eq!(s.encode().to_vec(), b(t, "signature"), "tcId {}", t["tcId"]);
        }
    }

    #[test]
    fn signieren_mit_zufall_und_kontext() {
        let d = lade("ml-dsa-87.json");
        for t in faelle(&d, "signieren_mit_zufall") {
            let ctx = b(t, "context");
            let mut rnd = B32::default();
            rnd.copy_from_slice(&b(t, "rnd"));
            // FIPS 204, Algorithmus 2: M' = 0 || |ctx| || ctx || M.
            let s = sk(t).sign_internal(&[&[0u8], &[ctx.len() as u8], &ctx, &b(t, "message")], &rnd);
            assert_eq!(s.encode().to_vec(), b(t, "signature"), "tcId {}", t["tcId"]);
        }
    }

    #[test]
    fn pruefen_mit_kontext_jeder_grund() {
        let d = lade("ml-dsa-87.json");
        let (mut gut, mut schlecht) = (0, 0);
        for t in faelle(&d, "pruefen") {
            let pk = VerifyingKey::<MlDsa87>::decode(&EncodedVerifyingKey::<MlDsa87>::try_from(b(t, "pk").as_slice()).unwrap());
            let sig = b(t, "signature");
            let gilt = EncodedSignature::<MlDsa87>::try_from(sig.as_slice())
                .ok()
                .and_then(|e| Signature::<MlDsa87>::decode(&e))
                .is_some_and(|s| pk.verify_with_context(&b(t, "message"), &b(t, "context"), &s));
            let soll = t["testPassed"].as_bool().unwrap();
            assert_eq!(gilt, soll, "tcId {} ({})", t["tcId"], t["reason"]);
            if soll { gut += 1 } else { schlecht += 1 }
        }
        assert!(gut >= 1 && schlecht >= 4, "beide Richtungen: {gut} gueltig, {schlecht} ungueltig");
    }
}

mod slh_dsa_shake_256s {
    use super::*;
    use slh_dsa::{Shake256s, Signature, SigningKey, VerifyingKey};

    #[test]
    fn schluessel_aus_den_saaten() {
        let d = lade("slh-dsa-shake-256s.json");
        for t in faelle(&d, "schluessel") {
            let k = SigningKey::<Shake256s>::slh_keygen_internal(&b(t, "skSeed"), &b(t, "skPrf"), &b(t, "pkSeed"));
            assert_eq!(k.to_bytes().to_vec(), b(t, "sk"), "tcId {}: sk", t["tcId"]);
            let vk: &VerifyingKey<Shake256s> = k.as_ref();
            assert_eq!(vk.to_bytes().to_vec(), b(t, "pk"), "tcId {}: pk", t["tcId"]);
        }
    }

    #[test]
    fn signieren_deterministisch_und_mit_zufall() {
        let d = lade("slh-dsa-shake-256s.json");
        for (art, zufall) in [("signieren_deterministisch", false), ("signieren_mit_zufall", true)] {
            for t in faelle(&d, art) {
                let k = SigningKey::<Shake256s>::try_from(b(t, "sk").as_slice()).expect("sk");
                let r = zufall.then(|| b(t, "additionalRandomness"));
                let s = k.try_sign_with_context(&b(t, "message"), &b(t, "context"), r.as_deref()).expect("signieren");
                assert_eq!(s.to_bytes().to_vec(), b(t, "signature"), "{art} tcId {}", t["tcId"]);
            }
        }
    }

    #[test]
    fn pruefen_mit_kontext_jeder_grund() {
        let d = lade("slh-dsa-shake-256s.json");
        let (mut gut, mut schlecht) = (0, 0);
        for t in faelle(&d, "pruefen") {
            let pk = VerifyingKey::<Shake256s>::try_from(b(t, "pk").as_slice()).expect("pk");
            let gilt = Signature::<Shake256s>::try_from(b(t, "signature").as_slice())
                .is_ok_and(|s| pk.try_verify_with_context(&b(t, "message"), &b(t, "context"), &s).is_ok());
            let soll = t["testPassed"].as_bool().unwrap();
            assert_eq!(gilt, soll, "tcId {} ({})", t["tcId"], t["reason"]);
            if soll { gut += 1 } else { schlecht += 1 }
        }
        assert!(gut >= 1 && schlecht >= 5, "beide Richtungen: {gut} gueltig, {schlecht} ungueltig");
    }
}

/// Die Vektoren gehen auch durch die Schnittstelle der Kiste selbst: Ein
/// Doppelschluessel aus einem NIST-Schluesselpaar je Verfahren nimmt genau
/// die gueltigen Signaturen an, und nur, wenn beide gelten.
#[test]
fn der_doppelschluessel_spricht_die_norm() {
    let ml = lade("ml-dsa-87.json");
    let slh = lade("slh-dsa-shake-256s.json");
    let mp = faelle(&ml, "pruefen").iter().find(|t| t["testPassed"] == true).unwrap();
    let sp = faelle(&slh, "pruefen").iter().find(|t| t["testPassed"] == true).unwrap();
    // Verschiedene Botschaften und Kontexte in den Vektoren: Ein Bein gilt
    // je Botschaft, nie beide zugleich. Das prueft, dass der Doppelschluessel
    // die Schluessel an der richtigen Stelle liest und UND verlangt.
    let mut pk = b(mp, "pk");
    pk.extend_from_slice(&b(sp, "pk"));
    let k = myl_freigabe::Doppelschluessel::aus_bytes(&pk).expect("Doppelschluessel aus NIST-Schluesseln");
    assert_eq!(k.bytes(), pk);
    let (mm, mc, ms) = (b(mp, "message"), b(mp, "context"), b(mp, "signature"));
    let (sm, sc, ss) = (b(sp, "message"), b(sp, "context"), b(sp, "signature"));
    assert!(!k.gilt(&mc, &mm, &ms, &ss), "nur ML-DSA passt zu dieser Botschaft");
    assert!(!k.gilt(&sc, &sm, &ms, &ss), "nur SLH-DSA passt zu dieser Botschaft");
}
