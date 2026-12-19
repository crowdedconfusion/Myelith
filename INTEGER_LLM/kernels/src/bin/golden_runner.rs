//! Prueflauf eines Golden Vectors gegen die Kernel-Implementierung.
//!
//! Duenner Starter ueber `integer_llm_kernels::konformitaet`, wo die
//! eigentliche Pruefung liegt (Vektor-Integritaet zuerst, dann die
//! bitgenaue Rechnung). Beides war bis v0.22.0 in diesem Binary
//! gefangen und damit fuer andere Werkzeuge unerreichbar — der
//! Testclient haette fuer einen Konformitaetslauf ein zweites Programm
//! starten muessen, statt die Bibliothek zu benutzen.
//!
//! Exit-Codes: 0 = bestanden, 1 = fehlgeschlagen oder unbrauchbarer
//! Vektor, 2 = Backend ohne eigenen Rechenpfad abgelehnt. Die letzte
//! Zeile ist immer `PASS: <name>` oder `FAIL: <name>`; darauf greift
//! der Konformitaetslauf mit `grep "^PASS:"` zu.

use integer_llm_kernels::{konformitaet, rechenpfad};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: golden_runner <golden.json> <backend_name>");
        std::process::exit(1);
    }
    let path = std::path::Path::new(&args[1]);
    let backend_name = &args[2];

    // **Verweigert, statt zu bestehen.** Bis 2026-08-22 stand hier
    // `let _backend_name = ...`: Der Name wurde entgegengenommen und
    // verworfen, und ein Lauf mit `--features cuda` zertifizierte die
    // Referenzimplementierung unter fremdem Namen. Begründung und
    // Wortlaut in `kernels/src/rechenpfad.rs`.
    if !rechenpfad::rechnet(backend_name) {
        eprintln!("{}", rechenpfad::ablehnung(backend_name));
        std::process::exit(2);
    }

    let gv = match konformitaet::vektor_lesen(path) {
        Ok(gv) => gv,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    // ⚑ **Der Vektor sagt selbst, welcher Pruefer zustaendig ist.** Ein
    // Starter, der das aus dem Dateipfad raet, prueft den falschen Kern,
    // sobald jemand eine Datei verschiebt.
    let ergebnis = match gv.level.as_str() {
        "training" => konformitaet::trainingsvektor_pruefen(&gv),
        "moe" => konformitaet::moe_vektor_pruefen(&gv),
        "ternaer" => konformitaet::ternaer_vektor_pruefen(&gv),
        "vierbit" => konformitaet::vierbit_vektor_pruefen(&gv),
        _ => konformitaet::op_vektor_pruefen(&gv),
    };

    for grund in &ergebnis.gruende {
        eprintln!("  {}", grund);
    }
    // ⚑ **Hat ein Rechenwerk gerechnet?** `run.sh` liest die Zahlen fuer
    //   die Vektoren, die ein Buendel rechnen (`linear_vierbit`); sonst
    //   bestuende die CPU unter dem Namen der GPU (Fund 33).
    println!(
        "metal_buendel_auf_der_gpu {}",
        integer_llm_kernels::ressourcen::metal::gerechnet()
    );
    println!(
        "karten_buendel_auf_der_gpu {}",
        integer_llm_kernels::ressourcen::beschleunigt::gerechnet()
    );
    if ergebnis.bestanden {
        println!("PASS: {}", ergebnis.name);
        std::process::exit(0);
    }
    if ergebnis.integer_verletzt {
        println!("FAIL: {} (Hash-Pruefung des Vektors)", ergebnis.name);
    } else {
        println!("FAIL: {}", ergebnis.name);
    }
    std::process::exit(1);
}
