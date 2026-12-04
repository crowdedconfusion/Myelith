//! **Die Baumsumme haengt am Inhalt, nicht an den Namen der Objekte.**

mod gemeinsam;

use gemeinsam::*;
use myl_freigabe as f;

fn commit(basis: &std::path::Path, werk: &std::path::Path, m: &str) -> String {
    git(basis, werk, &["add", "-A"]);
    git(basis, werk, &["commit", "-q", "--allow-empty", "-m", m]);
    f::commit_aufloesen(werk, "HEAD").unwrap()
}

#[test]
fn jede_aenderung_am_inhalt_aendert_die_summe() {
    if !werkzeug_da("git") {
        eprintln!("⚠️ git fehlt, Probe ausgelassen");
        return;
    }
    let basis = ordner("summe");
    let werk = anlegen(&basis);
    std::fs::create_dir_all(werk.join("a")).unwrap();
    std::fs::write(werk.join("a/x.txt"), "eins").unwrap();
    std::fs::write(werk.join("b.txt"), "zwei").unwrap();
    let c1 = commit(&basis, &werk, "1");
    let s1 = f::baumsumme(&werk, &c1).unwrap();

    // Gleich, wiederholt.
    assert_eq!(f::baumsumme(&werk, &c1).unwrap(), s1);

    // Ein anderer Commit mit gleichem Baum (leer): gleiche Summe, denn sie
    // deckt den Inhalt; den Commit bindet die Botschaft daneben.
    let c2 = commit(&basis, &werk, "2, leer");
    assert_ne!(c1, c2);
    assert_eq!(f::baumsumme(&werk, &c2).unwrap(), s1);

    // Inhalt, Umbenennung, Modus: jedes aendert die Summe.
    std::fs::write(werk.join("b.txt"), "zwei!").unwrap();
    let s_inhalt = f::baumsumme(&werk, &commit(&basis, &werk, "Inhalt")).unwrap();
    assert_ne!(s_inhalt, s1);
    std::fs::write(werk.join("b.txt"), "zwei").unwrap();
    std::fs::rename(werk.join("b.txt"), werk.join("c.txt")).unwrap();
    let s_name = f::baumsumme(&werk, &commit(&basis, &werk, "Name")).unwrap();
    assert_ne!(s_name, s1);
    std::fs::rename(werk.join("c.txt"), werk.join("b.txt")).unwrap();
    assert_eq!(f::baumsumme(&werk, &commit(&basis, &werk, "zurueck")).unwrap(), s1, "zurueck gleich");
    // Ohne `add -A`: das laese den Modus wieder von der Platte.
    git(&basis, &werk, &["update-index", "--chmod=+x", "b.txt"]);
    git(&basis, &werk, &["commit", "-q", "-m", "Modus"]);
    let s_modus = f::baumsumme(&werk, &f::commit_aufloesen(&werk, "HEAD").unwrap()).unwrap();
    assert_ne!(s_modus, s1);

    // Beide Haelften tragen: SHA-512 und SHA3-512 sind verschieden belegt.
    assert_ne!(s1[..64], s1[64..]);

    // Ein Untermodul wird abgewiesen: sein Inhalt laege ausserhalb.
    let c = f::commit_aufloesen(&werk, "HEAD").unwrap();
    git(&basis, &werk, &["update-index", "--add", "--cacheinfo", &format!("160000,{c},unter")]);
    git(&basis, &werk, &["commit", "-q", "-m", "Untermodul"]);
    let cu = f::commit_aufloesen(&werk, "HEAD").unwrap();
    assert!(f::baumsumme(&werk, &cu).unwrap_err().contains("Untermodul"));

    // Kein voller Name: abgewiesen, bevor git gefragt wird.
    assert!(f::baumsumme(&werk, "HEAD").is_err());

    let _ = std::fs::remove_dir_all(&basis);
}

#[test]
fn ein_klon_rechnet_dieselbe_summe() {
    if !werkzeug_da("git") {
        eprintln!("⚠️ git fehlt, Probe ausgelassen");
        return;
    }
    let basis = ordner("summe-klon");
    let werk = anlegen(&basis);
    for i in 0..50 {
        std::fs::write(werk.join(format!("d{i}.bin")), vec![i as u8; 70_000 + i]).unwrap();
    }
    let c = commit(&basis, &werk, "viele");
    git(&basis, &werk, &["push", "-q", "origin", "HEAD:main"]);
    git(&basis, &basis, &["clone", "-q", "origin.git", "klon"]);
    assert_eq!(f::baumsumme(&werk, &c).unwrap(), f::baumsumme(&basis.join("klon"), &c).unwrap());
    let _ = std::fs::remove_dir_all(&basis);
}
