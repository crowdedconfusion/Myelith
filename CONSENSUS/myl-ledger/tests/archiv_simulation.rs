//! **Simulation der Archivpflicht** (2026-12-05, Konzept Archiv): die echte
//! Logik des Ledgers (`grenze_ziehen`, `epoche_abschliessen` mit Proben,
//! Ersetzen und Durchsicht, Kapazitaet) unter Abgang und Zugang von Minern,
//! dem Ausfall einer bis dreier Zonen, einem Massenabgang, boeswilligen
//! Haltern und einem gezielten Angriff auf einen Abschnitt.
//!
//! ⚑ **Der gezielte Angriff** (2026-12-05, offener Punkt 3): Ein Angreifer
//! mit einem Anteil der Miner verhaelt sich ehrlich, bis er zuschlaegt. Dann
//! verlassen alle seine Miner, die Teile des Abschnitts halten, in dem er
//! die meisten lebenden Teile hat, und alle seine Kopien das Netz auf
//! einmal; seine uebrigen Miner schweigen von da an. Waehlen kann er nur den
//! Abschnitt, nicht, welche Teile er haelt: Die Ziehung folgt aus der Saat.
//!
//! Simuliert wird die Politik, nicht die Kryptografie: Ein Beleg gilt, wenn
//! der Halter lebt, erreichbar und ehrlich ist und sein Teil hat. Ein
//! Nachruecker bekommt sein Teil, wenn der Abschnitt in diesem Moment
//! wiederherstellbar ist (eine lebende Kopie oder mindestens `k` lebende Teile).
//!
//! Gemessen: verlorene Abschnitte (weniger als `k` lebende Teile und keine
//! lebende Kopie), der knappste Abstand lebender Teile zu `k`, Ersetzungen,
//! uebertragene Teile, volle Nachladungen von Kopien.
//!
//! Kurz (CI): wenige Perioden. Voll: `MYL_SIMULATION=voll`, je ein Jahr.

use std::collections::{BTreeMap, BTreeSet};

use myl_ledger::archiv::{altproben, epoche_abschliessen, grenze_ziehen};
use myl_ledger::state::LedgerState;
use myl_types::archivteile::Code;
use myl_types::hash::Hash;
use myl_types::ids::{EpochId, MinerId};
use myl_types::miner::{HardwareClass, MinerRegistration};
use myl_types::node_metadata::GeoRegion;

const PERIODE_BLOECKE: u64 = 115_200;
const EPOCHEN_JE_PERIODE: u64 = 64;
const WARTE: u64 = 64;
const ZONEN: [GeoRegion; 6] =
    [GeoRegion::Europe, GeoRegion::Asia, GeoRegion::NorthAmerica, GeoRegion::SouthAmerica, GeoRegion::Africa, GeoRegion::Oceania];

fn voll() -> bool {
    std::env::var("MYL_SIMULATION").is_ok_and(|v| v == "voll")
}

struct Zufall(u64);

impl Zufall {
    fn naechste(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Wahr mit `ppm` Teilen von einer Million.
    fn mit(&mut self, ppm: u64) -> bool {
        self.naechste() % 1_000_000 < ppm
    }
}

#[derive(Clone, Copy)]
struct Szenario {
    name: &'static str,
    miner: u64,
    /// Abgang je Epoche in ppm (30 % im Jahr sind rund 34 ppm je Stunde).
    abgang_ppm: u64,
    /// Zonen, die ab Epoche `ausfall_ab` fuer `ausfall_dauer` Epochen
    /// zugleich ausfallen.
    ausfall_zonen: &'static [usize],
    ausfall_ab: u64,
    ausfall_dauer: u64,
    /// Anteil in Prozent, der in Epoche `massen_ab` auf einmal geht.
    massenabgang: u64,
    massen_ab: u64,
    /// Anteil boeswilliger Miner in Prozent: belegen nie, liefern nichts.
    boeswillig: u64,
    /// ⚑ Mit `gezielt_ab`: Die Boeswilligen verhalten sich bis zu dieser
    /// Epoche ehrlich und greifen dann einen Abschnitt an (siehe Kopf).
    gezielt_ab: u64,
}

#[derive(Default, Debug)]
struct Ergebnis {
    verloren: BTreeSet<u64>,
    knappster_abstand: i64,
    ersetzt: u64,
    teile_uebertragen: u64,
    kopien_nachgeladen: u64,
    abschnitte: usize,
    code: (usize, usize),
    /// Wie viele Miner der Angreifer auf einmal abzog.
    angreifer_ab: u64,
}

fn registrieren(z: &mut LedgerState, nr: u64, epoche: u64) -> MinerId {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&nr.to_le_bytes());
    b[31] = 0xa7;
    let id = MinerId::new(b);
    z.miner.insert(
        id,
        MinerRegistration {
            miner_id: id,
            hardware_class: HardwareClass::MediumGpu,
            registration_epoch: epoche,
            zone: ZONEN[(nr % ZONEN.len() as u64) as usize],
            schluessel: myl_types::bls::BlsPublicKey([0; 48]),
            netzadresse: myl_types::latency_attest::PeerIdBytes(b),
            pq_schluessel: myl_types::pq::MlDsaSchluessel::probe(0),
        },
    );
    id
}

fn laufen(s: Szenario, perioden: u64) -> Ergebnis {
    let mut z = LedgerState::genesis(1);
    let mut r = Zufall(0x9e37_79b9_7f4a_7c15 ^ s.miner);
    let mut naechste_nr = 0u64;
    let mut zone_von: BTreeMap<MinerId, usize> = BTreeMap::new();
    let mut boese: BTreeSet<MinerId> = BTreeSet::new();
    for _ in 0..s.miner {
        let id = registrieren(&mut z, naechste_nr, 0);
        zone_von.insert(id, (naechste_nr % ZONEN.len() as u64) as usize);
        if r.naechste() % 100 < s.boeswillig {
            boese.insert(id);
        }
        naechste_nr += 1;
    }
    // Wer welches Teil hat: (Grenze, Teil) -> der Halter, als er es bekam.
    let mut hat: BTreeMap<(u64, u16), MinerId> = BTreeMap::new();
    let mut kopien_vorher: BTreeSet<MinerId> = BTreeSet::new();
    let mut e = Ergebnis { knappster_abstand: i64::MAX, ..Default::default() };
    for p in 1..=perioden {
        // ---- Grenze: Ziehung, Teilwurzel, die Splitter holen ihre Teile.
        let grenze_epoche = p * EPOCHEN_JE_PERIODE;
        z.epoch = EpochId(grenze_epoche);
        z.epochensaat = Hash::sha256(&grenze_epoche.to_le_bytes());
        grenze_ziehen(&mut z, p * PERIODE_BLOECKE, grenze_epoche, WARTE);
        if !z.archiv.splitter.is_empty() {
            z.archiv.teilwurzel = Some(Hash::sha256(&p.to_be_bytes()));
            z.archiv.teil_bytes = 50_000_000;
            for (i, m) in z.archiv.splitter.clone().iter().enumerate() {
                hat.insert((z.archiv.grenze, i as u16), *m);
            }
            e.code = Code::fuer(z.archiv.splitter.len()).map_or((0, 0), |c| (c.k, c.n));
        }
        for k in &z.archiv.kopien {
            if !kopien_vorher.contains(k) {
                e.kopien_nachgeladen += 1;
            }
        }
        kopien_vorher = z.archiv.kopien.iter().copied().collect();

        for ep in grenze_epoche..grenze_epoche + EPOCHEN_JE_PERIODE {
            z.epoch = EpochId(ep);
            z.epochensaat = Hash::sha256(&(ep ^ 0x5a5a).to_le_bytes());
            // ---- Abgang, Massenabgang, Zugang.
            let ids: Vec<MinerId> = z.miner.als_map().keys().copied().collect();
            for id in &ids {
                let massen = ep == s.massen_ab && r.naechste() % 100 < s.massenabgang;
                if massen || r.mit(s.abgang_ppm) {
                    z.miner.remove(id);
                }
            }
            // Zugang hält die Zahl, nach einem Massenabgang auf dem Rest.
            let ziel = if ep >= s.massen_ab { s.miner * (100 - s.massenabgang) / 100 } else { s.miner };
            while (z.miner.als_map().len() as u64) < ziel {
                let id = registrieren(&mut z, naechste_nr, ep);
                zone_von.insert(id, (naechste_nr % ZONEN.len() as u64) as usize);
                if r.naechste() % 100 < s.boeswillig {
                    boese.insert(id);
                }
                naechste_nr += 1;
            }
            // ---- Der gezielte Angriff: der Abschnitt mit den meisten
            //      lebenden Teilen des Angreifers.
            if ep == s.gezielt_ab {
                let ziel = z
                    .archiv
                    .alte
                    .iter()
                    .max_by_key(|ab| {
                        (0..ab.splitter.len() as u16)
                            .filter(|t| hat.get(&(ab.grenze, *t)).is_some_and(|m| boese.contains(m) && ab.splitter[usize::from(*t)] == *m))
                            .count()
                    })
                    .map(|ab| ab.splitter.clone())
                    .unwrap_or_default();
                for m in ziel.iter().chain(z.archiv.kopien.clone().iter()) {
                    if boese.contains(m) {
                        z.miner.remove(m);
                        e.angreifer_ab += 1;
                    }
                }
            }
            let schweigt = |m: &MinerId| boese.contains(m) && ep >= s.gezielt_ab;
            let erreichbar = |m: &MinerId, z: &LedgerState| {
                z.miner.als_map().contains_key(m)
                    && !schweigt(m)
                    && !(zone_von.get(m).is_some_and(|zo| s.ausfall_zonen.contains(zo)) && ep >= s.ausfall_ab && ep < s.ausfall_ab + s.ausfall_dauer)
            };
            // ---- Belege: Kopien, Splitter des laufenden Abschnitts, alte Teile.
            for k in z.archiv.kopien.clone() {
                if erreichbar(&k, &z) {
                    z.archiv.belegt.insert(k);
                    z.archiv.vollstaendig.insert(k);
                }
            }
            for sp in z.archiv.splitter.clone() {
                if erreichbar(&sp, &z) {
                    z.archiv.teil_belegt.insert(sp);
                }
            }
            for (g, teil, _) in altproben(&z.archiv, &z.epochensaat, ep) {
                let Some(ab) = z.archiv.alte.iter().find(|a| a.grenze == g) else { continue };
                let halter = ab.splitter[usize::from(teil)];
                if erreichbar(&halter, &z) && hat.get(&(g, teil)) == Some(&halter) {
                    z.archiv.alt_belegt.insert((g, teil));
                }
            }
            // ---- Abschluss mit der echten Logik.
            let aus = epoche_abschliessen(&mut z, ep, 0, WARTE);
            for (g, teil, _alt, neu) in aus.alt_ersetzt {
                e.ersetzt += 1;
                // Wiederherstellbar? Eine erreichbare Kopie oder k Teile.
                let ab = z.archiv.alte.iter().find(|a| a.grenze == g).expect("Abschnitt");
                let k = Code::fuer(ab.splitter.len()).map_or(1, |c| c.k);
                let lebend = (0..ab.splitter.len() as u16)
                    .filter(|t| hat.get(&(g, *t)).is_some_and(|m| erreichbar(m, &z) && ab.splitter[usize::from(*t)] == *m))
                    .count();
                let kopie = z.archiv.kopien.iter().any(|m| erreichbar(m, &z));
                if kopie || lebend >= k {
                    hat.insert((g, teil), neu);
                    e.teile_uebertragen += 1;
                }
            }
            // ---- Messung je Abschnitt.
            // Lebend heisst hier: erreichbar, auch waehrend eines Ausfalls.
            let kopie = z.archiv.kopien.iter().any(|m| erreichbar(m, &z));
            for ab in &z.archiv.alte {
                let Some(code) = Code::fuer(ab.splitter.len()) else { continue };
                let lebend = (0..ab.splitter.len() as u16)
                    .filter(|t| hat.get(&(ab.grenze, *t)).is_some_and(|m| erreichbar(m, &z) && ab.splitter[usize::from(*t)] == *m))
                    .count() as i64;
                e.knappster_abstand = e.knappster_abstand.min(lebend - code.k as i64);
                if lebend < code.k as i64 && !kopie {
                    e.verloren.insert(ab.grenze);
                }
            }
        }
    }
    e.abschnitte = z.archiv.alte.len();
    e
}

fn szenarien() -> Vec<Szenario> {
    let basis = Szenario {
        name: "Basis: 300 Miner, 30 % Abgang im Jahr",
        miner: 300,
        abgang_ppm: 34,
        ausfall_zonen: &[],
        ausfall_ab: 0,
        ausfall_dauer: 0,
        massenabgang: 0,
        massen_ab: u64::MAX,
        boeswillig: 0,
        gezielt_ab: 0,
    };
    vec![
        basis,
        Szenario { name: "Kleines Netz: 20 Miner", miner: 20, ..basis },
        Szenario { name: "Zone faellt 3 Tage aus", ausfall_zonen: &[0], ausfall_ab: 6 * 64, ausfall_dauer: 72, ..basis },
        Szenario { name: "Zwei Zonen fallen 3 Tage aus", ausfall_zonen: &[0, 1], ausfall_ab: 6 * 64, ausfall_dauer: 72, ..basis },
        Szenario { name: "Drei Zonen fallen 3 Tage aus", ausfall_zonen: &[0, 1, 2], ausfall_ab: 6 * 64, ausfall_dauer: 72, ..basis },
        Szenario {
            name: "30 % boeswillig und zwei Zonen weg",
            boeswillig: 30,
            ausfall_zonen: &[0, 1],
            ausfall_ab: 6 * 64,
            ausfall_dauer: 72,
            ..basis
        },
        Szenario { name: "Gezielt: 30 % greifen einen Abschnitt an", boeswillig: 30, gezielt_ab: 7 * 64 + 5, ..basis },
        Szenario { name: "Massenabgang 60 % auf einmal", massenabgang: 60, massen_ab: 5 * 64 + 10, ..basis },
        Szenario { name: "30 % boeswillige Halter", boeswillig: 30, ..basis },
        Szenario { name: "Grosses Netz: 3000 Miner", miner: 3000, ..basis },
    ]
}

/// ⚑ **Unter Abgang, Zonenausfall, Massenabgang und Boeswilligen geht kein
/// Abschnitt verloren**, und die Reparatur haelt mit.
#[test]
fn die_archivpflicht_haelt_unter_stoerungen() {
    let perioden = if voll() { 137 } else { 8 };
    for s in szenarien() {
        if !voll() && s.miner > 300 {
            continue;
        }
        let e = laufen(s, perioden);
        eprintln!(
            "[archivsimulation] {:<42} Code {:>3} aus {:>3}, Abschnitte {:>3}, verloren {:>2}, knappster Abstand {:>4}, ersetzt {:>5}, Teile uebertragen {:>5}, Kopien nachgeladen {:>3}, Angreifer ab {:>3}",
            s.name,
            e.code.0,
            e.code.1,
            e.abschnitte,
            e.verloren.len(),
            if e.knappster_abstand == i64::MAX { 0 } else { e.knappster_abstand },
            e.ersetzt,
            e.teile_uebertragen,
            e.kopien_nachgeladen,
            e.angreifer_ab
        );
        assert!(e.verloren.is_empty(), "{}: verloren {:?}", s.name, e.verloren);
    }
}
