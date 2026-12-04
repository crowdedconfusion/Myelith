//! ⚑ **Simulation: die neue Kryptografie auf Herz und Nieren.**
//!
//! Drei Teile, jeder mit einer Zusage, die er wortgetreu prueft:
//!
//! 1. **Keine Formbarkeit:** Jedes einzelne Byte einer gueltigen ML-DSA-87-
//!    und SLH-DSA-Signatur, gekippt, macht sie ungueltig; ebenso jedes Byte
//!    des Doppelschluessels. Eine Signatur, die auch mit einem anderen Byte
//!    gilt, waere formbar, und eine Freigabe liesse sich umschreiben, ohne
//!    dass jemand signiert.
//! 2. **Zufallsbotschaften:** Viele Saetze, Botschaften und Kontexte;
//!    jede echte Signatur gilt, jede Vertauschung (Satz, Botschaft, Kontext,
//!    ein Bein vom anderen Satz) gilt nicht.
//! 3. **Angriffe auf den Freigabeweg** gegen echte Repositorien: eine Kette
//!    von Freigaben mit Schluesselwechsel, je Schritt ein zufaellig gewaehlter
//!    Angriff aus dem Katalog; jeder muss abprallen, jede echte Freigabe
//!    durchgehen.
//!
//! Umfang: `MYL_SIMULATION=voll` prueft erschoepfend (jedes Byte) und mit
//! vielen Runden; ohne die Variable eine Stichprobe, die in der CI in
//! Sekunden laeuft. Der Zufall ist gesaet (`MYL_SIMULATION_SAAT`, Vorgabe
//! fest), damit ein roter Lauf wiederholbar ist.

mod gemeinsam;

use gemeinsam::*;
use myl_freigabe as f;

fn voll() -> bool {
    std::env::var("MYL_SIMULATION").as_deref() == Ok("voll")
}

/// Ein kleiner, gesaeter Zufall (xorshift64*); fuer die Auswahl der Faelle,
/// nicht fuer Schluessel.
struct Zufall(u64);

impl Zufall {
    fn neu() -> Self {
        let s = std::env::var("MYL_SIMULATION_SAAT").ok().and_then(|s| s.parse().ok()).unwrap_or(0x4d59_4c45_4c49_5448);
        eprintln!("[simulation] Saat {s}");
        Zufall(s | 1)
    }
    fn zahl(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn bis(&mut self, n: usize) -> usize {
        (self.zahl() % n as u64) as usize
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.zahl() as u8).collect()
    }
}

/// Welche Stellen gekippt werden: im vollen Lauf jede, sonst eine
/// Stichprobe samt Anfang und Ende.
fn stellen(len: usize, z: &mut Zufall, stichprobe: usize) -> Vec<usize> {
    if voll() {
        return (0..len).collect();
    }
    let mut v: Vec<usize> = (0..stichprobe).map(|_| z.bis(len)).collect();
    v.extend([0, 1, len / 2, len - 2, len - 1]);
    v
}

const KONTEXT: &[u8] = b"myelith-simulation";

#[test]
fn teil_1_kein_byte_ist_formbar() {
    let mut z = Zufall::neu();
    let g = f::Geheimnis::aus_saat("sim", z.bytes(128).try_into().unwrap());
    let k = g.oeffentlich();
    let bot = z.bytes(300);
    let s = g.signieren_im(KONTEXT, &bot).unwrap();
    assert!(k.gilt(KONTEXT, &bot, &s.ml, &s.slh), "Ausgangspunkt gilt");

    let mut geprueft = 0usize;
    for i in stellen(s.ml.len(), &mut z, 400) {
        for maske in [0x01u8, 0x80, 0xff] {
            let mut m = s.ml.clone();
            m[i] ^= maske;
            assert!(!k.gilt(KONTEXT, &bot, &m, &s.slh), "ML-DSA, Byte {i}, Maske {maske:#x}: formbar");
            geprueft += 1;
        }
    }
    for i in stellen(s.slh.len(), &mut z, 400) {
        let mut x = s.slh.clone();
        x[i] ^= 1 << z.bis(8);
        assert!(!k.gilt(KONTEXT, &bot, &s.ml, &x), "SLH-DSA, Byte {i}: formbar");
        geprueft += 1;
    }
    let pk = k.bytes();
    for i in stellen(pk.len(), &mut z, 200) {
        let mut p = pk.clone();
        p[i] ^= 1 << z.bis(8);
        // Ein veraenderter Schluessel ist entweder unlesbar oder ein anderer
        // Schluessel; gelten darf die Signatur unter ihm nicht.
        if let Ok(k2) = f::Doppelschluessel::aus_bytes(&p) {
            assert!(!k2.gilt(KONTEXT, &bot, &s.ml, &s.slh), "Schluesselbyte {i}: Signatur gilt unter fremdem Schluessel");
        }
        geprueft += 1;
    }
    // Laengen: jede Verkuerzung und Verlaengerung um ein Byte.
    for (ml, slh) in [
        (&s.ml[..s.ml.len() - 1], &s.slh[..]),
        (&s.ml[..], &s.slh[..s.slh.len() - 1]),
        (&[s.ml.clone(), vec![0]].concat()[..], &s.slh[..]),
        (&s.ml[..], &[s.slh.clone(), vec![0]].concat()[..]),
    ] {
        assert!(!k.gilt(KONTEXT, &bot, ml, slh), "Laenge");
    }
    eprintln!("[simulation] Teil 1: {geprueft} gekippte Stellen, jede abgewiesen (voll: {})", voll());
}

#[test]
fn teil_2_zufallsbotschaften_und_vertauschungen() {
    let mut z = Zufall::neu();
    let saetze = if voll() { 12 } else { 3 };
    let je = if voll() { 8 } else { 2 };
    let schluessel: Vec<f::Geheimnis> = (0..saetze).map(|i| f::Geheimnis::aus_saat(&format!("s{i}"), z.bytes(128).try_into().unwrap())).collect();
    let oeff: Vec<f::Doppelschluessel> = schluessel.iter().map(f::Geheimnis::oeffentlich).collect();
    let mut faelle = Vec::new();
    for (i, g) in schluessel.iter().enumerate() {
        for _ in 0..je {
            let laenge = [0usize, 1, 31, 64, 1000, 70_000][z.bis(6)];
            let bot = z.bytes(laenge);
            let n = z.bis(40);
            let ctx = z.bytes(n);
            let s = g.signieren_im(&ctx, &bot).unwrap();
            faelle.push((i, bot, ctx, s));
        }
    }
    let mut geprueft = 0usize;
    for (i, bot, ctx, s) in &faelle {
        assert!(oeff[*i].gilt(ctx, bot, &s.ml, &s.slh), "echte Signatur von Satz {i} gilt nicht");
        for (j, k) in oeff.iter().enumerate() {
            if j != *i {
                assert!(!k.gilt(ctx, bot, &s.ml, &s.slh), "Signatur von {i} gilt unter Satz {j}");
            }
        }
        let mut anders = bot.clone();
        anders.push(0);
        assert!(!oeff[*i].gilt(ctx, &anders, &s.ml, &s.slh), "verlaengerte Botschaft");
        let mut ctx2 = ctx.clone();
        ctx2.push(1);
        assert!(!oeff[*i].gilt(&ctx2, bot, &s.ml, &s.slh), "anderer Kontext");
        geprueft += 3 + oeff.len() - 1;
    }
    // Bein vom anderen Fall: ML-DSA aus Fall a, SLH-DSA aus Fall b
    // desselben Satzes (verschiedene Botschaften): gilt nicht.
    for a in 0..faelle.len() {
        let b = (a + 1) % faelle.len();
        if faelle[a].0 == faelle[b].0 && faelle[a].1 != faelle[b].1 {
            let (i, bot, ctx, s) = &faelle[a];
            assert!(!oeff[*i].gilt(ctx, bot, &s.ml, &faelle[b].3.slh), "gemischte Beine");
            geprueft += 1;
        }
    }
    // Kontext laenger als 255 Byte (FIPS 204/205 verbieten ihn): weder
    // signierbar noch pruefbar.
    assert!(schluessel[0].signieren_im(&[0u8; 256], b"x").is_err());
    eprintln!("[simulation] Teil 2: {} Signaturen, {geprueft} Gegenpruefungen", faelle.len());
}

/// Der Katalog der Angriffe auf den Freigabeweg.
#[derive(Debug, Clone, Copy)]
enum Angriff {
    KeinTag,
    NurMlDsa,
    NurSlhDsa,
    BitImBlock,
    FremderSatz,
    BlockEinesAnderenStands,
    SelbstEingetragen,
    UebergrosserBlock,
    ZeileZuviel,
    SummeUmgeschrieben,
}

const KATALOG: [Angriff; 10] = [
    Angriff::KeinTag,
    Angriff::NurMlDsa,
    Angriff::NurSlhDsa,
    Angriff::BitImBlock,
    Angriff::FremderSatz,
    Angriff::BlockEinesAnderenStands,
    Angriff::SelbstEingetragen,
    Angriff::UebergrosserBlock,
    Angriff::ZeileZuviel,
    Angriff::SummeUmgeschrieben,
];

fn commit_mit(basis: &std::path::Path, werk: &std::path::Path, pq: &str, inhalt: &[u8], name: &str) -> String {
    let d = werk.join("SYSTEM/install");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("freigabeschluessel-pq"), pq).unwrap();
    std::fs::write(werk.join(name), inhalt).unwrap();
    git(basis, werk, &["add", "-A"]);
    git(basis, werk, &["commit", "-q", "-m", name]);
    f::commit_aufloesen(werk, "HEAD").unwrap()
}

fn block_fuer(werk: &std::path::Path, c: &str, saetze: &[&f::Geheimnis]) -> String {
    let s = f::baumsumme(werk, c).unwrap();
    let sigs: Vec<f::Signaturen> = saetze.iter().map(|g| g.signieren(&f::botschaft(c, &s)).unwrap()).collect();
    f::block_schreiben(c, &s, &sigs)
}

fn tag_ersetzen(basis: &std::path::Path, werk: &std::path::Path, c: &str, block: &str) {
    let _ = std::process::Command::new("git").current_dir(werk).env("GIT_CONFIG_GLOBAL", ohne_einrichtung(basis)).args(["tag", "-d", &f::tag_name(c)["refs/tags/".len()..]]).output();
    f::tag_anlegen(werk, c, block).unwrap();
}

#[test]
fn teil_3_angriffe_auf_den_freigabeweg() {
    if !werkzeug_da("git") {
        eprintln!("⚠️ git fehlt, Probe ausgelassen");
        return;
    }
    let mut z = Zufall::neu();
    let basis = ordner("simulation");
    let werk = anlegen(&basis);
    // Die ersten Runden gehen den Katalog der Reihe nach durch (jeder Angriff
    // mindestens einmal), danach zufaellig.
    let runden = if voll() { 80 } else { KATALOG.len() + 2 };

    let mut haupt = f::Geheimnis::aus_saat("haupt", z.bytes(128).try_into().unwrap());
    let ersatz = f::Geheimnis::aus_saat("ersatz", z.bytes(128).try_into().unwrap());
    let fremd = f::Geheimnis::aus_saat("haupt", z.bytes(128).try_into().unwrap());
    let liste_aus = |g: &[&f::Geheimnis]| g.iter().map(|x| x.listenzeilen()).collect::<String>();
    let mut liste = liste_aus(&[&haupt, &ersatz]);
    // Der Stand, der schon da ist: Seine Liste gilt fuer den naechsten.
    let mut bisher = commit_mit(&basis, &werk, &liste, b"0", "start");
    let mut angenommen = 0usize;
    let mut abgewiesen = std::collections::BTreeMap::<String, usize>::new();

    for r in 0..runden {
        let alte_liste = liste.clone();
        // Jede fuenfte Runde ein echter Schluesselwechsel: Der neue Stand
        // traegt einen neuen Hauptsatz ein, signiert vom bisherigen.
        let wechsel = r % 5 == 4;
        let neuer = f::Geheimnis::aus_saat("haupt", z.bytes(128).try_into().unwrap());
        if wechsel {
            liste = liste_aus(&[&neuer, &ersatz]);
        }
        let n = 1 + z.bis(5000);
        let inhalt = z.bytes(n);
        let c = commit_mit(&basis, &werk, &liste, &inhalt, &format!("d{r}"));
        let summe = f::baumsumme(&werk, &c).unwrap();

        // Erst ein Angriff auf genau diesen Stand ...
        let a = KATALOG.get(r).copied().unwrap_or_else(|| KATALOG[z.bis(KATALOG.len())]);
        let echt = block_fuer(&werk, &c, &[&haupt]);
        let boese: Option<String> = match a {
            Angriff::KeinTag => None,
            Angriff::NurMlDsa => Some(echt.lines().filter(|l| !l.contains(f::SLH_DSA)).map(|l| format!("{l}\n")).collect()),
            Angriff::NurSlhDsa => Some(echt.lines().filter(|l| !l.contains(f::ML_DSA)).map(|l| format!("{l}\n")).collect()),
            Angriff::BitImBlock => {
                let mut b = echt.clone().into_bytes();
                let i = z.bis(b.len());
                let alt = b[i];
                b[i] = if alt == b'0' { b'1' } else if alt == b'\n' { b' ' } else { b'0' };
                if b[i] == alt {
                    b[i] = b'f';
                }
                Some(String::from_utf8(b).unwrap())
            }
            Angriff::FremderSatz => Some(block_fuer(&werk, &c, &[&fremd])),
            Angriff::BlockEinesAnderenStands => Some(block_fuer(&werk, &bisher, &[&haupt])),
            Angriff::SelbstEingetragen => {
                // Der Angreifer traegt seinen Satz in die Liste des neuen
                // Stands ein; gelten muss aber die bisherige.
                let c2 = commit_mit(&basis, &werk, &liste_aus(&[&fremd]), &inhalt, &format!("d{r}b"));
                let b = block_fuer(&werk, &c2, &[&fremd]);
                let e = f::stand_pruefen_mit_block(&werk, &alte_liste, &c2, &b);
                assert!(e.is_err(), "Runde {r}: Selbstbeglaubigung angenommen");
                git(&basis, &werk, &["reset", "-q", "--hard", &c]);
                *abgewiesen.entry(format!("{a:?}")).or_default() += 1;
                None
            }
            Angriff::UebergrosserBlock => Some(format!("{echt}{}", "#".repeat(f::TEXT_HOECHSTENS))),
            Angriff::ZeileZuviel => Some(format!("{echt}signatur haupt {} 00\n", f::ML_DSA)),
            Angriff::SummeUmgeschrieben => {
                let mut s2 = summe;
                s2[z.bis(f::SUMME_LEN)] ^= 1;
                Some(echt.replace(&f::hex(&summe), &f::hex(&s2)))
            }
        };
        if !matches!(a, Angriff::SelbstEingetragen) {
            let e = match &boese {
                None => f::stand_pruefen(&werk, &alte_liste, &c),
                Some(b) => f::stand_pruefen_mit_block(&werk, &alte_liste, &c, b),
            };
            assert!(e.is_err(), "Runde {r}: Angriff {a:?} angenommen");
            *abgewiesen.entry(format!("{a:?}")).or_default() += 1;
        }

        // ... dann die echte Freigabe: gilt, vom Haupt- oder Ersatzsatz.
        let signierer = if z.bis(4) == 0 { &ersatz } else { &haupt };
        let block = block_fuer(&werk, &c, &[signierer]);
        tag_ersetzen(&basis, &werk, &c, &block);
        let wer = f::stand_pruefen(&werk, &alte_liste, &c).unwrap_or_else(|e| panic!("Runde {r}: echte Freigabe abgewiesen: {e}"));
        assert_eq!(wer, signierer.name);
        angenommen += 1;
        if wechsel {
            // Ab jetzt gilt der neue Hauptsatz, der alte nicht mehr.
            let vorher = std::mem::replace(&mut haupt, neuer);
            let probe = commit_mit(&basis, &werk, &liste, b"nach dem Wechsel", &format!("w{r}"));
            let alt_signiert = block_fuer(&werk, &probe, &[&vorher]);
            assert!(f::stand_pruefen_mit_block(&werk, &liste, &probe, &alt_signiert).is_err(), "Runde {r}: alter Satz gilt nach dem Wechsel");
            *abgewiesen.entry("AlterSatzNachWechsel".into()).or_default() += 1;
            let neu_signiert = block_fuer(&werk, &probe, &[&haupt]);
            assert!(f::stand_pruefen_mit_block(&werk, &liste, &probe, &neu_signiert).is_ok(), "Runde {r}: neuer Satz gilt nicht");
            bisher = probe;
        } else {
            bisher = c;
        }
    }
    eprintln!("[simulation] Teil 3: {runden} Runden, {angenommen} echte Freigaben angenommen, abgewiesen: {abgewiesen:?}");
    assert_eq!(angenommen, runden);
    let _ = std::fs::remove_dir_all(&basis);
}
