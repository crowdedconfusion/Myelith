//! **Der Ressourcenverteiler, erste Stufe** (12.104, 2026-12-14): welche
//! Matrizen dauerhaft auf welcher Karte liegen, wenn nicht alle passen.
//!
//! Ohne ihn bekam eine Matrix ihren Platz beim **ersten Gebrauch**: Was im
//! ersten Vorlauf zuerst rechnete (die fruehen Ebenen, die zuerst gewaehlten
//! Experten), fuellte die Karten, der Rest blieb auf der CPU. Der Verteiler
//! entscheidet vorher, nach dem **Gebrauch je Token**: was jeder Token
//! braucht (Projektionen, Router, geteilter Experte, die Bloecke der vier
//! Stroeme), zuerst; ein Experte zaehlt mit `top_k / Experten`. Bei gleichem
//! Gebrauch spart jedes Byte auf der Karte gleich viel Zeit (die Rechenzeit
//! waechst mit den Bytes), also zaehlt nur die Haeufigkeit.
//!
//! ⚑ **Keine Zahl haengt daran.** Eine Matrix rechnet auf der Karte oder auf
//! der CPU dieselbe ganze Zahl (Selbstpruefung der Karten); der Plan aendert
//! nur den Ort.
//!
//! ⚑ **Ganzzahlig und deterministisch**: Gebrauch als Bruch, verglichen ueber
//! Kreuz; bei Gleichstand die Reihenfolge im Modell. Dieselben Eingaben
//! ergeben auf jeder Maschine denselben Plan.
//!
//! ⚑ **Was nicht auf eine Karte geht**: die Tabelle der N-Gramm-Einbettung
//! (sie wird nachgeschlagen, nicht multipliziert) und alles, was nicht aus
//! der Artefaktdatei stammt (`QTensor::auf_karte`).
//!
//! Abschalten mit `MYL_VERTEILER=0`; `MYL_VERTEILER_GIB` setzt das Budget je
//! Karte (zum Messen mit knappem Speicher).

/// Wozu eine Matrix gehoert (fuer Meldungen und die Gruppen).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rolle {
    Achtsamkeit,
    Zustand,
    Dicht,
    Router,
    GeteilterExperte,
    Experte,
    /// Die kleinen Bloecke der Bauart mit vier Stroemen.
    Strom,
}

/// Was eine Matrix braucht: ihre Bytes und wie oft sie je Token rechnet
/// (`zaehler / nenner`). Matrizen mit gleicher `gruppe` (die drei eines
/// Experten) liegen zusammen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bedarf {
    pub ebene: usize,
    pub rolle: Rolle,
    pub gruppe: usize,
    pub bytes: u64,
    pub zaehler: u64,
    pub nenner: u64,
}

/// Der Plan: je Matrix (in der Reihenfolge des Bedarfs) die Karte oder die
/// CPU (`None`), dazu die belegten Bytes je Karte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub ort: Vec<Option<usize>>,
    pub belegt: Vec<u64>,
}

impl Plan {
    /// Anteil der Arbeit je Token auf den Karten, in Promille (Bytes mal
    /// Gebrauch).
    pub fn anteil_karten_promille(&self, bedarf: &[Bedarf]) -> u64 {
        // ⚑ Jeder Gebrauch als Festkomma mit 48 Nachkommabits: Ein
        //   gemeinsamer Nenner liefe mit den Zaehlungen eines Profils (ein
        //   anderer je Ebene) ueber. 32 Bits reichten nicht, ein Profil hat
        //   Nenner um 2^32. Mit 48 bleibt die Summe (Gebrauch bis 2^52, Bytes
        //   bis 2^36, 10^5 Matrizen, mal 1000) unter 2^128.
        let gewicht = |b: &Bedarf| (b.bytes as u128) * (((b.zaehler as u128) << 48) / b.nenner.max(1) as u128);
        let ganz: u128 = bedarf.iter().map(gewicht).sum();
        let karte: u128 = bedarf.iter().zip(&self.ort).filter(|(_, o)| o.is_some()).map(|(b, _)| gewicht(b)).sum();
        (karte * 1000).checked_div(ganz).map_or(0, |p| p as u64)
    }
}

/// **Plant**: Gruppen nach Gebrauch absteigend (bei Gleichstand in der
/// Reihenfolge des Modells), jede auf die erste Karte, auf die sie ganz
/// passt (`budgets` in Byte, je Karte); was nirgends passt, auf die CPU.
/// Erst eine Karte fuellen, dann die naechste: Die Matrizen eines Aufrufs
/// liegen dann meist auf einer Karte.
pub fn planen(bedarf: &[Bedarf], budgets: &[u64]) -> Plan {
    // Gruppen: (gruppe) -> Indizes, Bytes, Gebrauch der ersten Matrix.
    let mut gruppen: Vec<(usize, Vec<usize>, u64, u64, u64)> = Vec::new();
    for (i, b) in bedarf.iter().enumerate() {
        match gruppen.iter_mut().find(|g| g.0 == b.gruppe) {
            Some(g) => {
                g.1.push(i);
                g.2 += b.bytes;
            }
            None => gruppen.push((b.gruppe, vec![i], b.bytes, b.zaehler, b.nenner.max(1))),
        }
    }
    // Stabil sortiert: bei gleichem Gebrauch bleibt die Reihenfolge.
    gruppen.sort_by(|a, b| ((b.3 as u128) * (a.4 as u128)).cmp(&((a.3 as u128) * (b.4 as u128))));
    let mut ort = vec![None; bedarf.len()];
    let mut belegt = vec![0u64; budgets.len()];
    for (_, indizes, bytes, zaehler, _) in &gruppen {
        if *zaehler == 0 {
            continue;
        }
        if let Some(k) = (0..budgets.len()).find(|&k| belegt[k] + bytes <= budgets[k]) {
            belegt[k] += bytes;
            for &i in indizes {
                ort[i] = Some(k);
            }
        }
    }
    Plan { ort, belegt }
}

/// Das Budget je Karte: ihr ganzer Speicher weniger `reserve`, oder
/// `MYL_VERTEILER_GIB`, wenn gesetzt (dann hoechstens das).
/// **Wie viele Positionen der KV-Spiegel auf den Karten vorsieht** (0: die
/// Vorgabe des Wegs). Der Client setzt seinen Arbeitskontext, bevor der
/// erste Token rechnet.
static KONTEXT_VORGESEHEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Setzt, wie viele Positionen auf den Karten vorgesehen werden
/// ([`kontext_vorgesehen`]).
pub fn kontext_vorsehen(positionen: usize) {
    KONTEXT_VORGESEHEN.store(positionen, std::sync::atomic::Ordering::Relaxed);
}

/// Wie viele Positionen vorgesehen sind; `None` ohne Setzung.
pub fn kontext_vorgesehen() -> Option<usize> {
    match KONTEXT_VORGESEHEN.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        n => Some(n),
    }
}

pub fn budget(ganz: u64, reserve: u64) -> u64 {
    let frei = ganz.saturating_sub(reserve);
    match std::env::var("MYL_VERTEILER_GIB").ok().and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(gib) => frei.min(gib << 30),
        None => frei,
    }
}

/// Ist der Verteiler an? (Vorgabe ja, `MYL_VERTEILER=0` schaltet ab.)
pub fn an() -> bool {
    !std::env::var("MYL_VERTEILER").is_ok_and(|v| v.trim() == "0")
}

/// **Verteilt die Matrizen des Modells auf die Karten** nach [`planen`] und
/// meldet das Ergebnis in einer Zeile. Einmal je Modell, vor dem ersten
/// Gebrauch; ohne Karte oder abgeschaltet geschieht nichts.
#[cfg(any(feature = "cuda", feature = "rocm"))]
pub fn verteilen(m: &crate::model::IntegerModel) {
    use integer_llm_kernels::ressourcen::beschleunigt::Wegkarte;
    if !an() || integer_llm_kernels::ressourcen::beschleunigt::schwelle() == 0
        || std::env::var("MYL_GPU_DAUER").is_ok_and(|v| v.trim() == "0")
    {
        return;
    }
    let karten = Wegkarte::alle();
    if karten.is_empty() {
        return;
    }
    crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Suche);
    if let Some(z) = profil_aus_umgebung() {
        m.gebrauch_vorgeben(z);
    }
    let profil = m.gebrauch.get().is_some();
    let matrizen = m.matrizen_bedarf();
    let bedarf: Vec<Bedarf> = matrizen.iter().map(|(_, b)| *b).collect();
    // ⚑ Reserve je Karte: Puffer und Kontext 1,5 GiB; auf der ersten Karte
    //   zusaetzlich der Kopf, der seinen Platz selbst nimmt.
    // ⚑ Vom **freien** Speicher, nicht vom ganzen: Den Kontext des Treibers
    //   und was schon liegt (ein zweites Modell, ein anderes Programm) hat
    //   die Karte nicht mehr. 📌 Mit dem ganzen Speicher geplant liefen die
    //   Karten bei einem grossen Gemisch ueber.
    let kopf = m.kopf_bytes_auf_karte();
    let budgets: Vec<u64> = karten
        .iter()
        .enumerate()
        .map(|(i, k)| budget(k.steckbrief().speicher_frei as u64, (3 << 29) + if i == 0 { kopf } else { 0 }))
        .collect();
    let plan = planen(&bedarf, &budgets);
    crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Zuteilung { karten: karten.len() });
    let beginn = std::time::Instant::now();
    let mut gelegt = 0usize;
    for ((t, _), ort) in matrizen.iter().zip(&plan.ort) {
        if t.ort_festlegen(ort.map(|k| &karten[k])) {
            gelegt += 1;
        }
    }
    crate::kartenmeldung::melden(crate::kartenmeldung::Kartenmeldung::Verteilt {
        gelegt,
        alle: matrizen.len(),
        karten: karten.len(),
        belegt: plan.belegt.clone(),
        promille: plan.anteil_karten_promille(&bedarf),
        profil,
        millis: beginn.elapsed().as_millis() as u64,
    });
}

/// **Das Expertenprofil aus `MYL_EXPERTENPROFIL`** (Pfad einer Datei, wie
/// der Client sie schreibt: `{"zaehler": [[...], ...]}`), fuer Messungen
/// ohne Client. Fehlt oder misslingt es, `None`; der Verteiler plant dann
/// ohne.
pub fn profil_aus_umgebung() -> Option<Vec<Vec<u32>>> {
    let pfad = std::env::var("MYL_EXPERTENPROFIL").ok()?;
    let text = std::fs::read_to_string(pfad.trim()).ok()?;
    profil_lesen(&text)
}

/// Die Zaehlung `zaehler` aus dem Text eines Expertenprofils.
pub fn profil_lesen(text: &str) -> Option<Vec<Vec<u32>>> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    serde_json::from_value(v.get("zaehler")?.clone()).ok()
}

/// **`wert / teiler` mit `stellen` Nachkommastellen**, gerundet, als Text
/// (fuer Meldungen; die Laufzeit rechnet ohne Gleitkomma, auch hier).
pub fn dezimal(wert: u64, teiler: u64, stellen: u32) -> String {
    let faktor = 10u128.pow(stellen);
    let teiler = u128::from(teiler.max(1));
    let x = (u128::from(wert) * faktor * 2 + teiler) / (2 * teiler);
    if stellen == 0 {
        return x.to_string();
    }
    format!("{}.{:0w$}", x / faktor, x % faktor, w = stellen as usize)
}

/// **Ein abklingender Zaehler je Experte** (Nachfuehren, Entwurf v1):
/// `c <- c - (c >> abklingen) + (gewaehlt ? 2^stufe : 0)` je Schritt.
/// Ganzzahlig, ohne Ueberlauf (der Gleichgewichtswert ist `2^(stufe +
/// abklingen)`), und je Ebene im selben Takt, damit Zaehler verschiedener
/// Ebenen vergleichbar bleiben.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Abklingzaehler {
    pub c: Vec<u64>,
    abklingen: u32,
    stufe: u32,
}

impl Abklingzaehler {
    pub fn neu(experten: usize, abklingen: u32, stufe: u32) -> Self {
        Abklingzaehler { c: vec![0; experten], abklingen: abklingen.clamp(1, 30), stufe: stufe.min(30) }
    }

    /// Ein Schritt: alle klingen ab, die gewaehlten bekommen ihre Stufe.
    pub fn schritt(&mut self, gewaehlt: &[u16]) {
        for c in self.c.iter_mut() {
            *c -= *c >> self.abklingen;
        }
        for &e in gewaehlt {
            if let Some(c) = self.c.get_mut(e as usize) {
                *c += 1u64 << self.stufe;
            }
        }
    }
}

/// Ein Tausch: der Experte `heiss` (auf der CPU) auf die Karte, `kalt` (auf
/// der Karte) auf die CPU; beide Indizes in der Liste des Aufrufers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tausch {
    pub heiss: usize,
    pub kalt: usize,
}

/// **Welche Tausche lohnen** (Nachfuehren, Entwurf v1): Je Runde hoechstens
/// `hoechstens`, jeweils der heisseste auf der CPU gegen den kaeltesten auf
/// der Karte, nur wenn `c_heiss * 1000 > c_kalt * (1000 + hysterese_promille)`
/// (sonst pendelte ein Experte zwischen beiden). `zaehler[i]` und
/// `auf_karte[i]` je Experte gleicher Groesse. Bei Gleichstand der kleinere
/// Index: deterministisch.
pub fn tausche(zaehler: &[u64], auf_karte: &[bool], hysterese_promille: u64, hoechstens: usize) -> Vec<Tausch> {
    let mut cpu: Vec<usize> = (0..zaehler.len()).filter(|&i| !auf_karte[i]).collect();
    let mut karte: Vec<usize> = (0..zaehler.len()).filter(|&i| auf_karte[i]).collect();
    let heiss_zuerst = |&a: &usize, &b: &usize| zaehler[b].cmp(&zaehler[a]).then(a.cmp(&b));
    let kalt_zuerst = |&a: &usize, &b: &usize| zaehler[a].cmp(&zaehler[b]).then(a.cmp(&b));
    // ⚑ Nur die ersten `hoechstens` jeder Seite werden gebraucht: erst
    //   ausgewaehlt, dann diese sortiert. Die Ordnung ist total (bei
    //   Gleichstand der Index), also dieselbe Liste wie ganz sortiert; je
    //   Token und Ebene 2 x 512 sortierte Eintraege waren 0,46 ms.
    let n = hoechstens.min(cpu.len()).min(karte.len());
    if n == 0 {
        return Vec::new();
    }
    cpu.select_nth_unstable_by(n - 1, heiss_zuerst);
    cpu.truncate(n);
    cpu.sort_by(heiss_zuerst);
    karte.select_nth_unstable_by(n - 1, kalt_zuerst);
    karte.truncate(n);
    karte.sort_by(kalt_zuerst);
    cpu.iter()
        .zip(karte.iter())
        .take(hoechstens)
        .take_while(|(&h, &k)| (zaehler[h] as u128) * 1000 > (zaehler[k] as u128) * (1000 + hysterese_promille as u128))
        .map(|(&heiss, &kalt)| Tausch { heiss, kalt })
        .collect()
}

/// **Lohnt es im Vorlauf, einen Experten von der CPU auf die Karte zu
/// streamen?** (Entwurf v1) Fuer `token` Token, `bytes` Gewichte und die
/// gemessenen Raten in Byte je Sekunde: auf der CPU `token * bytes / cpu`,
/// gestreamt `bytes / pcie + token * bytes / karte`. Ganzzahlig ueber Kreuz:
/// streamen, wenn `token / cpu > 1 / pcie + token / karte`.
pub fn streamen_lohnt(token: u64, cpu: u64, pcie: u64, karte: u64) -> bool {
    if cpu == 0 || pcie == 0 || karte == 0 {
        return false;
    }
    let (t, c, p, k) = (token as u128, cpu as u128, pcie as u128, karte as u128);
    // t / c > 1 / p + t / k  <=>  t * p * k > c * k + t * c * p
    t * p * k > c * k + t * c * p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(gruppe: usize, rolle: Rolle, bytes: u64, zaehler: u64, nenner: u64) -> Bedarf {
        Bedarf { ebene: 0, rolle, gruppe, bytes, zaehler, nenner }
    }

    #[test]
    fn haeufiges_zuerst_und_gruppen_zusammen() {
        // Zwei Experten (je drei Matrizen, 1/8) und eine dichte Matrix
        // (jedes Token), Budget fuer die dichte und genau einen Experten.
        let bedarf = vec![
            b(1, Rolle::Experte, 10, 1, 8),
            b(1, Rolle::Experte, 10, 1, 8),
            b(1, Rolle::Experte, 10, 1, 8),
            b(2, Rolle::Experte, 10, 1, 8),
            b(2, Rolle::Experte, 10, 1, 8),
            b(2, Rolle::Experte, 10, 1, 8),
            b(0, Rolle::Achtsamkeit, 50, 1, 1),
        ];
        let plan = planen(&bedarf, &[80]);
        assert_eq!(plan.ort[6], Some(0), "die dichte Matrix zuerst");
        assert_eq!(&plan.ort[0..3], &[Some(0); 3], "der erste Experte ganz");
        assert_eq!(&plan.ort[3..6], &[None; 3], "der zweite passt nicht, ganz auf der CPU");
        assert_eq!(plan.belegt, vec![80]);
    }

    #[test]
    fn erst_eine_karte_dann_die_naechste_und_nichts_ohne_gebrauch() {
        let bedarf = vec![
            b(0, Rolle::Dicht, 6, 1, 1),
            b(1, Rolle::Dicht, 6, 1, 1),
            b(2, Rolle::Dicht, 6, 1, 1),
            b(3, Rolle::Strom, 1, 0, 1),
        ];
        let plan = planen(&bedarf, &[12, 12]);
        assert_eq!(plan.ort, vec![Some(0), Some(0), Some(1), None]);
        assert_eq!(plan.belegt, vec![12, 6]);
    }

    #[test]
    fn deterministisch_und_ueber_kreuz_verglichen() {
        // 3/40 gegen 1/16: 3/40 = 0,075 ist mehr als 0,0625.
        let bedarf = vec![b(0, Rolle::Experte, 4, 1, 16), b(1, Rolle::Experte, 4, 3, 40)];
        let a = planen(&bedarf, &[4]);
        assert_eq!(a.ort, vec![None, Some(0)]);
        assert_eq!(a, planen(&bedarf, &[4]));
        assert_eq!(a.anteil_karten_promille(&bedarf), 545, "3/40 von (1/16 + 3/40) bei gleichen Bytes");
    }

    #[test]
    fn der_zaehler_klingt_ab_und_bleibt_begrenzt() {
        let mut z = Abklingzaehler::neu(3, 3, 10);
        for _ in 0..1000 {
            z.schritt(&[0]);
        }
        // Gleichgewicht nahe 2^(10 + 3) = 8192, nie darueber.
        assert!(z.c[0] <= 8192 && z.c[0] > 8000, "{}", z.c[0]);
        assert_eq!(z.c[1], 0);
        for _ in 0..200 {
            z.schritt(&[1]);
        }
        assert!(z.c[1] > z.c[0], "der neue heisse Experte ueberholt den alten");
    }

    #[test]
    fn tausche_mit_hysterese_und_deterministisch() {
        let zaehler = [100, 5, 90, 50, 40];
        let auf_karte = [false, true, false, true, true];
        // Heisseste auf der CPU: 0 (100), 2 (90); kaelteste auf der Karte: 1 (5), 4 (40).
        assert_eq!(tausche(&zaehler, &auf_karte, 200, 4), vec![Tausch { heiss: 0, kalt: 1 }, Tausch { heiss: 2, kalt: 4 }]);
        // Mit 150 % Hysterese reicht 90 gegen 40 nicht mehr (90 < 40 * 2,5).
        assert_eq!(tausche(&zaehler, &auf_karte, 1500, 4), vec![Tausch { heiss: 0, kalt: 1 }]);
        assert_eq!(tausche(&zaehler, &auf_karte, 200, 1).len(), 1, "hoechstens einer je Runde");
    }

    #[test]
    fn streamen_erst_ab_genug_token() {
        // CPU 20 GB/s, PCIe 20 GB/s, Karte 800 GB/s: ab etwa 1,03 Token lohnt
        // das Streamen nicht bei einem Token, schon bei zweien.
        let (c, p, k) = (20_000_000_000, 20_000_000_000, 800_000_000_000);
        assert!(!streamen_lohnt(1, c, p, k));
        assert!(streamen_lohnt(2, c, p, k));
        // Langsames PCIe (2 GB/s): erst ab rund elf Token.
        assert!(!streamen_lohnt(10, c, 2_000_000_000, k));
        assert!(streamen_lohnt(11, c, 2_000_000_000, k));
        assert!(!streamen_lohnt(100, 0, p, k));
    }

    #[test]
    fn profil_lesen_nimmt_nur_die_zaehlung() {
        let z = profil_lesen(r#"{"modell":"x","token":3,"zaehler":[[1,0,2],[],[5]]}"#).unwrap();
        assert_eq!(z, vec![vec![1, 0, 2], vec![], vec![5]]);
        assert!(profil_lesen("kaputt").is_none());
        assert!(profil_lesen(r#"{"modell":"x"}"#).is_none());
    }

    #[test]
    fn anteil_mit_profilnennern_laeuft_nicht_ueber() {
        // 48 Ebenen mit je eigenem, grossem Nenner (Zaehlungen eines Profils):
        // Ein gemeinsamer Nenner laege weit ueber u128.
        let mut bedarf = Vec::new();
        for e in 0..48u64 {
            bedarf.push(b(e as usize * 2, Rolle::Experte, 100, 3 * 10, 4_000_000_000 + e));
            bedarf.push(b(e as usize * 2 + 1, Rolle::Experte, 100, 3, 4_000_000_000 + e));
        }
        let ort: Vec<Option<usize>> = (0..96).map(|i| (i % 2 == 0).then_some(0)).collect();
        let plan = Plan { ort, belegt: vec![0] };
        // 30 gegen 3: zehn Elftel auf der Karte.
        assert_eq!(plan.anteil_karten_promille(&bedarf), 909);
    }

    #[test]
    fn dezimal_rundet_ohne_gleitkomma() {
        assert_eq!(dezimal(3 << 29, 1 << 30, 1), "1.5");
        assert_eq!(dezimal(1234, 1000, 2), "1.23");
        assert_eq!(dezimal(1235, 1000, 2), "1.24");
        assert_eq!(dezimal(999, 1000, 0), "1");
        assert_eq!(dezimal(5, 1000, 3), "0.005");
        assert_eq!(dezimal(7, 0, 1), "7.0");
    }
}
