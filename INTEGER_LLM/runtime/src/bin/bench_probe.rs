//! Benchmark-Probe: Zeitmessung fuer Prefill und Decode (getrennt).
//!
//! Misst die reine Inferenzzeit (ohne Modell- und Tokenizer-Ladung) auf
//! dem Referenz-Backend: zuerst Prefill ueber den Prompt, dann
//! greedy-Decode von N Tokens. Dient der Einordnung des Durchsatzes und
//! spaeter dem Vergleich der SIMD-/CUDA-/ROCm-Backends (Punkte
//! 12.64–12.66). Kein Teil des Auslieferungspfads.
//!
//! Die Zeitmessung und ihre Ausgabe laufen in f64 — das ist der MESSPFAD,
//! nicht der Inferenzpfad. Die Logits entstehen ausschliesslich im
//! Integerpfad (wie bei perplexity_probe).
//!
//! Usage: bench_probe <artifact_dir> <prompt|@datei> <decode_tokens> [--vorladen <k>] [--ueberlappung]
//!
//! `--ueberlappung` rechnet in jeder Gemischebene die vorhandenen Experten,
//! waehrend die fehlenden geholt werden, statt auf alle zu warten
//! (`integer_llm_runtime::model::rechnen_waehrend_laden`).
//!
//! `--vorladen <k>` kuendigt je Ebene die `k` vermutlich gewaehlten Experten
//! der naechsten an (`integer_llm_runtime::vorlader`); `decode_hash` muss
//! mit und ohne derselbe sein.

use std::time::Instant;

use integer_llm_runtime::generate::{dekodieren_mit_digest, hash_tokens};
use integer_llm_runtime::kv_cache::KVCache;
use integer_llm_runtime::loader::load_model;
use integer_llm_runtime::tokenizer::Tokenizer;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("Usage: bench_probe <artifact_dir> <prompt> <decode_tokens>");
        std::process::exit(1);
    }
    let dir = std::path::PathBuf::from(&args[1]);
    // ⚑ `@datei` liest den Prompt aus einer Datei: Ein einzelnes Argument
    //   darf unter Linux hoechstens 128 KB gross sein (langer Kontext).
    let prompt_aus_datei;
    let prompt: &String = match args[2].strip_prefix('@') {
        Some(pfad) => {
            prompt_aus_datei = std::fs::read_to_string(pfad).expect("Promptdatei lesen");
            &prompt_aus_datei
        }
        None => &args[2],
    };
    let decode_tokens: usize = args[3].parse().expect("decode_tokens muss eine Zahl sein");
    let mut vorladen = 0usize;
    let mut rest = args[4..].iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--ueberlappung" => integer_llm_runtime::model::rechnen_waehrend_laden(true),
            "--vorladen" => vorladen = rest.next().and_then(|k| k.parse().ok()).expect("--vorladen braucht eine Zahl"),
            _ => {
                eprintln!("Usage: bench_probe <artifact_dir> <prompt> <decode_tokens> [--vorladen <k>] [--ueberlappung]");
                std::process::exit(1);
            }
        }
    }

    let model = load_model(&dir).expect("Modell-Ladung fehlgeschlagen");
    model.vorladen_setzen(vorladen);
    let tokenizer = Tokenizer::from_file(
        dir.join("tokenizer.json").to_str().expect("Pfad-UTF-8"),
    )
    .expect("Tokenizer-Ladung fehlgeschlagen");

    let ids = tokenizer.encode(prompt);
    // ⚑ Den Kontext dieses Laufs auf den Karten einplanen, wie es der Client
    //   mit seinem Arbeitskontext tut (2026-12-16).
    //   `MYL_BENCH_KONTEXT` plant mehr ein (etwa das ganze Fenster, wie der
    //   Client ohne Grenze des Arbeitskontexts).
    let vorgesehen = std::env::var("MYL_BENCH_KONTEXT").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    integer_llm_runtime::verteilung::kontext_vorsehen((ids.len() + decode_tokens + 1).max(vorgesehen));
    let mut cache = KVCache::new(model.num_layers, model.num_kv_heads);

    // Prefill: alle Prompt-Tokens, Zeitmessung ohne Ladung. Mit
    // `MYL_KARTENWEG_VORAB` entsteht der Kartenweg vorher (sonst beim ersten
    // Token, in der Zeit des Decodes); mit `MYL_GPU_VORAB` gehen alle
    // Matrizen vorher auf die Karten (ohne Kartenweg).
    if std::env::var_os("MYL_KARTENWEG_VORAB").is_some() {
        let beginn = Instant::now();
        let da = model.kartenweg_bereit();
        println!("kartenweg {da} in {:.1} s", beginn.elapsed().as_secs_f64());
    }
    if std::env::var_os("MYL_GPU_VORAB").is_some() {
        let beginn = Instant::now();
        let (gelegt, alle) = model.alle_auf_karten();
        println!("auf_karten {gelegt} von {alle} in {:.1} s", beginn.elapsed().as_secs_f64());
    }
    // Nur zur Fehlersuche: der Vorlauf in Fenstern zu 512 wie
    // `prompt_vorbereiten`, je Fenster ein Abdruck der Zustaende.
    if std::env::var("MYL_BENCH_FENSTER").is_ok_and(|v| v.trim() == "1") {
        let mut c2 = KVCache::new(model.num_layers, model.num_kv_heads);
        for (i, f) in ids.chunks(512).enumerate() {
            let z = model.vorbereiten_stapel(f, i * 512, &mut c2);
            let mut h = 0xcbf29ce484222325u64;
            for (j, e) in z.iter().enumerate() {
                for &v in e {
                    h = (h ^ (v as u16 as u64)).wrapping_mul(0x100000001b3);
                }
                if j % 64 == 63 || j + 1 == z.len() {
                    print!("{:04x} ", h & 0xffff);
                }
            }
            println!(" Fenster {i}: {h:016x}");
        }
        return;
    }
    // ⚑ `MYL_BENCH_PRAEFIX=N` (2026-12-18): die ersten N Token vorher und
    //   ungemessen in den Speicher, gemessen wird nur der Rest, wie im
    //   Agenten, der einen Verlauf fortsetzt. Ohne Schalter wie bisher.
    let praefix = std::env::var("MYL_BENCH_PRAEFIX")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0)
        .min(ids.len().saturating_sub(2));
    //   Mit `MYL_BENCH_KUERZEN=1` erst der ganze Text, dann auf N gekuerzt,
    //   wie nach einer Verdichtung: Die Spiegel auf den Karten sind dann
    //   schon gross genug.
    let kuerzen = std::env::var("MYL_BENCH_KUERZEN").is_ok_and(|v| v.trim() == "1");
    if praefix > 0 || kuerzen {
        if kuerzen {
            let t = Instant::now();
            model.vorbereiten_stapel(&ids[..ids.len() - 1], 0, &mut cache);
            println!("vorlauf_erster_ms {:.3}", t.elapsed().as_secs_f64() * 1000.0);
            let gekuerzt = cache.kuerzen(praefix);
            assert_eq!(gekuerzt, praefix, "mit rekurrentem Zustand geht nur null");
        } else {
            model.vorbereiten_stapel(&ids[..praefix], 0, &mut cache);
        }
    }
    let t0 = Instant::now();
    let letzte = ids.len().saturating_sub(1);
    // ⚑ `MYL_BENCH_FENSTERWEISE=N`: der gemessene Vorlauf in Fenstern zu N
    //   Token wie im Client (`prompt_vorbereiten`, Fenster 512).
    match std::env::var("MYL_BENCH_FENSTERWEISE").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|&f| f > 0) {
        Some(f) => {
            for (i, stueck) in ids[praefix..letzte].chunks(f).enumerate() {
                model.vorbereiten_stapel(stueck, praefix + i * f, &mut cache);
            }
        }
        None => {
            model.vorbereiten_stapel(&ids[praefix..letzte], praefix, &mut cache);
        }
    }
    let mut logits = model.forward_token(ids[letzte], letzte, &mut cache);
    let prefill = t0.elapsed();

    // Decode: Token fuer Token, greedy (deterministisch).
    let mut out = Vec::with_capacity(decode_tokens);
    let start_pos = ids.len();
    let t0 = Instant::now();
    for step in 0..decode_tokens {
        let next = model.greedy_next(&logits);
        out.push(next);
        logits = model.forward_token(next, start_pos + step, &mut cache);
    }
    let decode = t0.elapsed();

    let prefill_ms = prefill.as_secs_f64() * 1000.0;
    let decode_ms = decode.as_secs_f64() * 1000.0;
    println!("prompt_tokens {}", ids.len());
    println!("prefill_ms {:.3}", prefill_ms);
    println!(
        "prefill_tokens_per_s {:.2}",
        (ids.len() - praefix) as f64 / prefill.as_secs_f64()
    );
    println!("decode_tokens {}", out.len());
    println!("decode_ms {:.3}", decode_ms);
    println!(
        "decode_tokens_per_s {:.2}",
        out.len() as f64 / decode.as_secs_f64()
    );
    // Token-Hash zur Abgleichbarkeit mit anderen Evidenz-Laeufen
    // (derselbe Prompt muss dieselben Tokens ergeben).
    println!("decode_hash {}", hash_tokens(&out));
    println!("vorladen {vorladen} verworfen {}", integer_llm_runtime::vorlader::verworfen());

    // **Der Wert, an dem die Bitgleichheit haengt** (Fund 36,
    // 2026-08-22). `decode_hash` deckt nur die erzeugten Token ab, also
    // eine Argmax-Entscheidung ueber `vocab_size` Zahlen. Gemessen an
    // 0,5B: 0,1 % der Bytes eines Tensors verschoben, Token unveraendert,
    // Zahlen verschieden. `bench/run.py` prueft die Bitgleichheit ueber
    // alle Backends und braucht deshalb diesen Wert, nicht jenen.
    //
    // **In einem zweiten, ungemessenen Durchlauf**, nicht in der Schleife
    // oben: Die Logits jedes Schritts sind bei 0,5B 151 936 mal vier
    // Byte, und sie im gemessenen Abschnitt mitzuschreiben kostete rund
    // drei Prozent des Durchsatzes. Ein Messwert, der von der Messung
    // veraendert wird, ist der Zweck dieses Binaries verfehlt. Der
    // zweite Durchlauf kostet Laufzeit, aber keine Genauigkeit.
    // ⚑ **Der erste Speicher geht vorher weg** (2026-12-16): Sein Spiegel auf
    //   den Karten ist so gross wie der Kontext, und zwei davon passen bei
    //   langem Kontext nicht nebeneinander; der zweite Durchlauf rechnete
    //   sonst auf der CPU.
    drop(cache);
    // ⚑ `MYL_BENCH_EIN_DURCHLAUF=1`: nur messen, ohne den zweiten Durchlauf
    //   (bei sehr langem Kontext eine Stunde und mehr); `decode_hash` steht oben.
    if std::env::var("MYL_BENCH_EIN_DURCHLAUF").is_ok_and(|v| v.trim() == "1") {
        println!("decode_digest (ohne zweiten Durchlauf)");
        return;
    }
    let (out2, digest) = dekodieren_mit_digest(&model, &ids, decode_tokens, 42, true);
    assert_eq!(out, out2, "zweiter Durchlauf erzeugt andere Token");
    println!("decode_digest {}", digest);
    println!("digest_umfang logits+token");

    // ⛔️ **Hat die GPU ueberhaupt gerechnet?** (2026-09-16, Fund 383.)
    //
    // Die Bitgleichheit ist der Zweck dieses Projekts, und sie hat hier
    // eine unangenehme Nebenwirkung: **Ein Lauf unter dem Namen `metal`,
    // der in Wahrheit die CPU gerechnet hat, sieht in jeder Zahl dieses
    // Programms genauso aus wie einer auf der GPU.** Derselbe
    // `decode_hash`, derselbe `decode_digest`, nur eine andere Zeit, und
    // eine Zeit ist genau das, was hier gemessen werden soll.
    //
    // Das ist Fund 33 in der Durchsatzmessung: Damals zertifizierte ein
    // Konformitaetslauf die Referenz unter dem Etikett `cuda`. Der
    // Pruefstand liest seither einen Zaehler; **diese Messung liest ihn
    // jetzt auch.** Null heisst: Die CPU hat gerechnet, und die Zahl
    // gehoert nicht unter die Ueberschrift `metal`.
    println!("metal_buendel {}", integer_llm_kernels::ressourcen::metal::gerechnet());
    println!("karten_buendel {}", integer_llm_kernels::ressourcen::beschleunigt::gerechnet());
    let (dauer_aufrufe, dauer_ns) = integer_llm_kernels::ressourcen::beschleunigt::dauer_messung();
    println!("dauer_aufrufe {dauer_aufrufe} dauer_ms {:.1}", dauer_ns as f64 / 1e6);
    // ⚑ **Und je Karte** (2026-10-14, fuer eine Maschine mit mehreren
    // Karten): Der Gesamtzaehler saehe auch dann gut aus, wenn nur eine
    // von sechs Karten je etwas bekommen haette.
    for k in integer_llm_kernels::ressourcen::beschleunigt::karten() {
        // ⛔️ Eine nachgebildete Karte rechnet auf der CPU und steht nie
        // unter dem Namen eines Rechenwegs.
        println!(
            "karte {}:{} {} teile {} zeilen {} ausgefallen {}",
            if k.nachgebildet { "nachbau" } else { k.hersteller.rechenweg() },
            k.nummer,
            k.pci,
            k.teile,
            k.zeilen,
            k.ausgefallen
        );
    }
}
