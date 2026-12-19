#!/usr/bin/env python3
"""
Gleitkomma-Audit des Inferenzpfads (Punkt 12.22).

Eigenständiges Skript nach Projektkonvention (kein pytest). Die
Kerneigenschaft des Projekts — vollständig ganzzahlige Inferenz ohne
Gleitkomma im Rechenpfad — wird hier automatisch geprüft statt nur
implizit angenommen.

Ansatz (statische Quell-Analyse, deterministisch und CI-fähig):
  1. Die Heißpfad-Rust-Quellen werden gescannt (kernels ohne bin/,
     runtime ohne loader).
  2. Kommentare, String-Literale und #[cfg(test)]-Module werden entfernt
     (Test-Fixtures dürfen Gleitkomma verwenden, z. B. um Referenz-LUTs
     zu erzeugen; das ist nicht der Inferenzpfad).
  3. Verbleibende Gleitkomma-Nutzung (f32/f64-Typen, as f32/as f64-Casts,
     float-Literale, float-Methoden wie .exp()/.sqrt()) wird gemeldet.
  4. Fund im Heißpfad => Test failt.

Geprüft werden ZWEI Pfade und, seit dem 2026-08-28, die Liste selbst:
  A. **Inferenz-Heißpfad** (kernels, runtime) — die Ganzzahligkeit der
     Inferenz, Kernthese des Projekts (Kap. 6.2).
  B. **Konsenspfad** (myl-types, myl-ledger, myl-scheduler,
     myl-consensus, myl-tokenomics, myl-verifier) — dieselbe
     Anforderung auf der Protokollseite. Ein `f64` in der
     Preisformel oder der Komiteewahl bricht den Konsens genauso wie
     eines in der Inferenz; bis v0.2.9 war dieser Pfad ungeprüft, und
     genau dort lagen zwei reale Funde (die zur Laufzeit mit
     `f64::exp()` gebaute Preis-LUT und die `f64`-Sampling-Rate).

  C. **Die Vollständigkeit der Liste** (`pruefe_vollstaendigkeit`). Eine
     von Hand gepflegte Dateiliste hört leise auf, vollständig zu sein:
     Eine neue Datei wird nicht geprüft, der Lauf meldet trotzdem „null
     Treffer", und das klingt nach Vollständigkeit. So entstand Fund 44,
     und am 2026-08-28 fiel auf, dass `erasure.rs` und `pq.rs` seit
     ihrer Entstehung fehlten. Für `myl-types` und `myl-ledger` gilt
     deshalb: jede Datei ist gelistet oder trägt eine Begründung.

Dokumentiert erlaubte Zonen (kein Heiß-/Konsenspfad):
  - #[cfg(test)]-Module (Test-Fixtures, z. B. LUT-Erzeugung in
    kernels/src/{mlp,attention,rmsnorm}.rs, statistische Schranken in
    myl-types/src/seed_rng.rs)
  - kernels/src/bin/golden_runner.rs (Offline-Referenz-Erzeugung)
  - runtime/src/loader.rs (Kalibrier-Metadaten + Skalen-Validierung,
    Setup statt Inferenzpfad)
  - myl-tokenomics/src/utilization.rs (`utilization_to_f64` /
    `utilization_from_f64` sind ausdrücklich als Debug-/Logging-Helfer
    dokumentiert und gehen nicht in den Konsenswert ein)
  - myl-net (Netzschicht: die EMA-Latenzglättung ist Eingangsgröße für
    Attest-Erzeugung, nicht selbst Konsens-Feld — die Atteste tragen
    ganzzahlige Millisekunden)
  - myl-net/src/scoring.rs (Gossipsub-Peer-Scoring, 2026-08-24). Die
    Bewertung rechnet in f64, und das ist Absicht: Der Peer-Score hängt
    an lokalen Beobachtungen und Ankunftszeiten. Zwei ehrliche Knoten
    muessen hier zu VERSCHIEDENEN Ergebnissen kommen duerfen; eine
    Ganzzahlfassung wuerde Bitgleichheit suggerieren, wo keine erwuenscht
    ist. Kein Wert aus dem Modul geht in Block, Attest oder Ledger ein.
    Die Zahlengrenzen daneben (myl-net/src/limits.rs) sind ganzzahlig
    und werden geprueft.

Akzeptanzkriterium: null Gleitkomma-Treffer in beiden Pfaden.
"""

import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent

# Heißpfad-Dateien (Inferenz-Rechenpfad). runtime/loader.rs ist bewusst
# ausgenommen (Setup/Metadaten), ebenso kernels/src/bin (Offline-Tools).
HOT_PATH = [
    REPO / "kernels" / "src" / "lib.rs",
    REPO / "kernels" / "src" / "fixed_point.rs",
    REPO / "kernels" / "src" / "rmsnorm.rs",
    REPO / "kernels" / "src" / "linear.rs",
    # Ternaere Gewichte und die ganzzahlige Hadamard-Drehung (2026-09-28);
    # beide liegen in jeder Projektion eines ternaeren Modells.
    REPO / "kernels" / "src" / "ternaer.rs",
    REPO / "kernels" / "src" / "drehung.rs",
    # Vier Bit je Gewicht in Gruppen von 128 (2026-10-16): jede Projektion
    # eines Experten im gepackten Gemisch.
    REPO / "kernels" / "src" / "vierbit.rs",
    REPO / "kernels" / "src" / "rope.rs",
    REPO / "kernels" / "src" / "attention.rs",
    REPO / "kernels" / "src" / "mlp.rs",
    REPO / "kernels" / "src" / "moe.rs",
    REPO / "kernels" / "src" / "softmax.rs",
    REPO / "kernels" / "src" / "ressourcen" / "backend.rs",
    REPO / "kernels" / "src" / "integer_math.rs",
    REPO / "kernels" / "src" / "prng.rs",
    REPO / "kernels" / "src" / "sampling.rs",
    # ⚑ Die rekurrente Zustandsschicht (Arbeitstitel, 2026-09-21). Sie
    # rechnet eine Rekurrenz statt einer Reduktion, und genau deshalb
    # gehoert sie hier besonders hin: Die Referenzumsetzung fuehrt
    # ihren Zustand ausdruecklich in float32, und ein Rueckfall
    # dorthin waere nicht als Fehler sichtbar, sondern als leicht
    # andere Zahl.
    REPO / "kernels" / "src" / "zustandsschicht.rs",
    # ⚑ Die Faltung vor der Rekurrenz (2026-09-22). Sie gehoert zur
    # Zustandsschicht daneben und hat denselben Grund: Die
    # Referenzumsetzung fuehrt das Fenster in float32, und ein
    # Rueckfall dorthin waere keine Ausnahme, sondern eine leicht
    # andere Zahl. ⚠️ Das `f64` in dieser Datei steht ausschliesslich
    # in `#[cfg(test)] mod proben`, wo es die Sigmoid-Tabelle baut, und
    # ist damit dieselbe erlaubte Zone wie in `integer_math.rs`.
    #
    # 📌 Gemeldet hat sie die Vollstaendigkeitspruefung unten, nicht ein
    # Blick von Hand. Sie stand seit ihrer Entstehung nicht in dieser
    # Liste, und der Lauf meldete trotzdem "null Treffer": dieselbe
    # Klasse wie Fund 44, Fund 84 und `backward.rs`.
    REPO / "kernels" / "src" / "faltung.rs",
    # ⚑ Der Rueckwaertspass der Rekurrenz (2026-10-02). Er fuehrt den
    # Gradienten durch die Zeit zurueck, und ein Zustandsgradient haengt
    # wie der Zustand selbst an allen Schritten davor: Ein float darin
    # liefe ueber die Folge auseinander. ⚠️ Das `f64` in dieser Datei
    # steht ausschliesslich in `#[cfg(test)]` (Verlust und Tabellen der
    # Proben), dieselbe erlaubte Zone wie in `faltung.rs`.
    #
    # 📌 Gemeldet hat sie die Vollstaendigkeitspruefung in der CI, zwei
    # Pushes lang rot, bevor jemand hinsah.
    REPO / "kernels" / "src" / "zustandsrueckweg.rs",
    # ⚑ Die Bausteine der Bauart mit vier Stroemen (2026-10-19):
    # N-Gramm-Kennungen, Vorzeichenwurzel, Faltung mit Abstand und
    # Blockauswahl. Die Vorlage rechnet die Wurzeln und die Wertung der
    # Bloecke in float32; hier ist jede davon ganzzahlig.
    REPO / "kernels" / "src" / "vierstrom.rs",
    # ⚑ Der Rueckweg der Bauart mit vier Stroemen (2026-12-18): Einspeisen,
    # Faktoren, Mischen und die zerlegte SiLU rueckwaerts, ganzzahlig wie der
    # uebrige Trainingspfad.
    REPO / "kernels" / "src" / "vierstrom_rueckweg.rs",
    # ⚑ Die Bausteine des Sichtturms (2026-10-23): LayerNorm mit Mittelwert,
    # die bilineare Umrechnung der Positions-Einbettung, Flickenfolge und
    # Drehzeile. Die Vorlage rechnet sie in float32; hier ganzzahlig, die
    # einzige Division rechnet eine Konstante je Bildgroesse.
    REPO / "kernels" / "src" / "iris.rs",
    # 2026-09-11: Der Fadenpool ersetzt das `thread::scope` je Matrix.
    # Er rechnet nichts, er verteilt nur Zeilen; genau deshalb steht er
    # hier: Ein Konsens-Crate hat keine Datei, die "rechnet nichts"
    # von selbst beweist. Gemeldet hat ihn die Vollstaendigkeitspruefung
    # unten, bevor jemand danach gesucht hat.
    REPO / "kernels" / "src" / "fadenpool.rs",
    # 2026-08-29 nachgetragen, und ⚑ **`backward.rs` ist die schwerste
    # Luecke, die dieses Skript je hatte**: der ganze Rueckwaertspass,
    # also genau der Pfad, dessen Ganzzahligkeit die Trainingsthese
    # traegt. Er stand seit seiner Entstehung nicht in dieser Liste, und
    # der Lauf meldete trotzdem "null Treffer".
    #
    # Dieselbe Klasse wie Fund 84 und Fund 44, jetzt zum dritten Mal.
    # Die Vollstaendigkeitspruefung unten deckt seit heute auch
    # `kernels/src` und `runtime/src` ab; ohne sie waere es wieder nur
    # aufgefallen, weil jemand aus anderem Grund hinsah.
    REPO / "kernels" / "src" / "backward.rs",
    REPO / "kernels" / "src" / "optimierer.rs",
    REPO / "kernels" / "src" / "dot.rs",
    REPO / "kernels" / "src" / "rechenpfad.rs",
    REPO / "kernels" / "src" / "konformitaet.rs",
    REPO / "kernels" / "src" / "ressourcen" / "backends" / "mod.rs",
    REPO / "kernels" / "src" / "ressourcen" / "backends" / "reference.rs",
    REPO / "kernels" / "src" / "ressourcen" / "backends" / "simd.rs",
    REPO / "kernels" / "src" / "ressourcen" / "backends" / "cuda.rs",
    REPO / "kernels" / "src" / "ressourcen" / "backends" / "rocm.rs",
    # 2026-09-14: der Metal-Weg (Phase 12.89). Die Shaderquelle daneben
    # prueft `SHADER`, mit eigenen Mustern.
    REPO / "kernels" / "src" / "ressourcen" / "metal" / "mod.rs",
    REPO / "kernels" / "src" / "ressourcen" / "metal" / "geraet.rs",
    # 2026-10-14: der Weg zu Karten von NVIDIA und AMD. Die Kernquelle
    # `kerne.cu` und der Nachbau pruefen `SHADER`.
    # 2026-10-14: das Dach ueber allen Rechenwerken, mit der einen Weiche.
    REPO / "kernels" / "src" / "ressourcen" / "mod.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "mod.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "lader.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "treiber.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "verteiler.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "pruefung.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "nachbau.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "attrappe.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "nachbaukarte.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "weg.rs",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "kartenweg_proben.rs",
    # Der Rueckweg einer Matrix fuer das Training auf der Karte (2026-12-18).
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "rueckweg.rs",
    REPO / "runtime" / "src" / "model.rs",
    # ⚑ Der Rechenweg der Bauart mit vier Stroemen (2026-10-19), ein
    # Untermodul von `model.rs`: Torbloecke, N-Gramm-Einbettung,
    # Blockauswahl. Die Vorlage rechnet ihre Mittel und Wurzeln in float32.
    REPO / "runtime" / "src" / "vierstrom_modell.rs",
    REPO / "runtime" / "src" / "kv_cache.rs",
    REPO / "runtime" / "src" / "kartenweg.rs",
    # ⚑ Der Stromweg (2026-12-15): ein Token der Bauart mit vier Stroemen
    # auf den Karten, Experten hybrid. Und der Ressourcenverteiler, der
    # plant, wo eine Matrix rechnet. Beide sagen, wo gerechnet wird; ihre
    # Meldungen (GiB, ms, Prozent) formatieren ganze Zahlen
    # (`verteilung::dezimal`).
    REPO / "runtime" / "src" / "stromweg.rs",
    REPO / "runtime" / "src" / "verteilung.rs",
    REPO / "runtime" / "src" / "kartenmeldung.rs",
    REPO / "runtime" / "src" / "generate.rs",
    REPO / "runtime" / "src" / "lib.rs",
    REPO / "runtime" / "src" / "main.rs",
    REPO / "runtime" / "src" / "paths.rs",
    # ⚑ Die Naht zur Kernzahl (2026-09-08). Sie rechnet nichts am
    # Modell, aber sie steht im Heisspfad-Crate, und genau darum geht
    # es dieser Liste: **Eine Datei, die niemand gelistet hat, wird
    # nicht geprueft, und der Lauf meldet trotzdem null Treffer.** Die
    # Kerngrenze aendert ohnehin kein Ergebnis, siehe
    # `dieselbe_antwort_bei_jeder_kernzahl`; hier steht sie, damit die
    # Vollstaendigkeit stimmt und nicht als Ausnahme.
    REPO / "runtime" / "src" / "kapazitaet.rs",
    # ⚑ Die Naht zu den Rechenwegen (2026-09-16), aus demselben
    # Grund wie `kapazitaet.rs`: Sie rechnet nichts und steht im
    # Heisspfad-Crate. Sie sagt, welcher Rechenweg hier rechnet, und
    # schaltet einen ab; **welcher rechnet, aendert kein Ergebnis**,
    # das ist die Zusage des Konformitaetslaufs ueber alle drei.
    REPO / "runtime" / "src" / "rechenwege.rs",
    # ⚑ Die Pruefmarke des Laders (2026-09-24), aus demselben Grund wie
    # `kapazitaet.rs` und `rechenwege.rs`: Sie rechnet nichts am Modell
    # und steht im Heisspfad-Crate. Sie entscheidet nur, **ob** die
    # Pruefsumme des Artefakts noch einmal gebildet wird; an den
    # geladenen Zahlen aendert sie nichts, belegt durch 48/48
    # Konformitaetsvektoren und einen unveraenderten `decode_hash` mit
    # und ohne Marke.
    #
    # 📌 **Eingetragen, weil die Vollstaendigkeitspruefung sie in der CI
    # gefunden hat**, nicht weil jemand daran gedacht haette. Genau das
    # ist ihr Zweck: **Eine Datei, die niemand gelistet hat, wird nicht
    # geprueft, und der Lauf meldet trotzdem null Treffer.**
    REPO / "runtime" / "src" / "pruefstand.rs",
    # Die Netzliste: SHA-256 und Textvergleich, keine Zahl der Rechnung.
    REPO / "runtime" / "src" / "netzfreigabe.rs",
    # ⚑ Der Mitschnitt fuer den Rueckwaertspass (TRAINING V). Er haelt
    # nur, was der Vorwaertspass gerechnet hat, also i16 und Vec<i16>;
    # ein float darin waere ein Gradient, der nicht bitgleich ist.
    REPO / "runtime" / "src" / "mitschnitt.rs",
    # ⚑ Der Zustandsspeicher der rekurrenten Ebenen (2026-09-22), und
    # er gehoert aus demselben Grund hierher wie `mitschnitt.rs`: Er
    # haelt nur, was die Zustandsschicht gerechnet hat. ⛔️ **Er wiegt
    # dabei schwerer als ein KV-Eintrag**, denn ein Zustand ist das
    # Ergebnis aller Schritte davor; eine Gleitkommazahl darin liefe
    # ueber die Laenge auseinander statt an einer Position aufzufallen.
    REPO / "runtime" / "src" / "zustandsspeicher.rs",
    # ⚑ **Die Trainingsschleife, und sie gehoert hier genauso her wie
    # `backward.rs`** (2026-09-04). Sie rechnet den Gradienten vom
    # Zielwort bis in die Gewichte; ein float darin waere ein Gewicht,
    # das zwei Maschinen verschieden fortschreiben.
    #
    # ⚑ **Der Verlustwert steht deshalb NICHT in dieser Datei**, sondern
    # in `runtime/tests/trainingsschleife.rs`: Die Kreuzentropie braucht
    # einen Logarithmus, ihre Ableitung nicht. Die Schleife gibt Logits
    # heraus, wer eine Diagnose will, rechnet sie draussen. **Wer den
    # Verlustwert hier hereinholt, hat die Bitgleichheit an einen
    # Logarithmus gehaengt**, und diese Zeile ist die Stelle, an der es
    # auffaellt.
    REPO / "runtime" / "src" / "trainingsschleife.rs",
    # ⚑ Seit dem 2026-09-05: Training ueber einen Ebenenbereich, also
    # das, was ein Shard tut. Derselbe Heisspfad wie die Schleife.
    REPO / "runtime" / "src" / "shardtraining.rs",
    # Seit dem 2026-10-02: der Rueckwaertspass einer ganzen
    # Zustandsebene. Derselbe Heisspfad wie die Schleife; ein float
    # hier waere ein Gewicht der Zustandsschicht, das zwei Maschinen
    # verschieden fortschreiben.
    REPO / "runtime" / "src" / "zustandstraining.rs",
    # Seit dem 2026-10-02: Vermutungen mit exakter Pruefung im Decode.
    # Er rechnet nichts am Modell, er vergleicht nur Token; seine Zusage
    # ist, dass sich kein Token der Ausgabe aendert, und eine
    # Gleitkommazahl in der Annahmeregel waere genau die Stelle, an der
    # sie bricht.
    REPO / "runtime" / "src" / "lookahead.rs",
    # Seit dem 2026-10-15: Experten ankuendigen und im Hintergrund lesen,
    # waehrend die Ebene rechnet. Er rechnet nichts am Modell; seine Zusage
    # ist, dass jede Zahl bitgleich bleibt, und eine Gleitkommazahl in der
    # Wahl dessen, was gelesen wird, waere die erste Stelle, an der eine
    # Maschine anders entscheidet. 📌 Fund 550: Er kam ohne Eintrag hierher,
    # und erst die Vollstaendigkeitspruefung hat ihn gemeldet.
    REPO / "runtime" / "src" / "vorlader.rs",
    # Seit dem 2026-10-21: die Ebenenzeit fuer die Verteilung im Netz. Sie
    # misst nur, aber ihre Zahl geht in eine Zusage, die jeder Knoten gleich
    # liest; Mikrosekunden als ganze Zahl, Median ohne Mittelwert.
    REPO / "runtime" / "src" / "ebenenzeit.rs",
    # Seit dem 2026-09-30: aus einem trainierten Stand wird ein Artefakt.
    # Die Umrechnung ist die des Trainings; eine Gleitkommazahl hier
    # hiesse, dass das ausgelieferte Modell ein anderes ist als das
    # gemessene.
    REPO / "runtime" / "src" / "standartefakt.rs",
    # Seit dem 2026-10-05: die Experten eines Gemischs ternaer runden, mit
    # der Ableitung des Trainings. Kein Rechenpfad, aber sie entscheidet,
    # welche Zahl ein Gewicht im Artefakt bekommt; eine Gleitkommazahl hier
    # hiesse, dass zwei Umwandlungen derselben Quelle verschiedene
    # Artefakte ergeben.
    REPO / "runtime" / "src" / "expertenumwandlung.rs",
    REPO / "runtime" / "src" / "tokenizer.rs",
    # Die Konformitaetspruefung, seit sie eine Bibliothek ist (2026-08-27).
    #
    # Vorher lag sie in kernels/src/bin/golden_runner.rs, und das ist als
    # Offline-Werkzeug ausgenommen. Dort steckte eine f64-Nachbildung der
    # exp-LUT als Rueckfall fuer Vektoren ohne LUT-Metadaten — genau die
    # Art Gleitkomma, gegen die dieses Skript geschrieben ist, nur an
    # einer Stelle, die es nicht ansah. Der Rueckfall ist beim Umzug
    # entfallen; damit er nicht zurueckkommt, stehen die beiden Module
    # jetzt hier. Dieselbe Luecke wie bei moe.rs, das als
    # Rechenpfad-Datei ebenfalls nicht in dieser Liste stand.
    REPO / "kernels" / "src" / "konformitaet.rs",
    REPO / "runtime" / "src" / "konformitaet.rs",
    # ⚑ Iris, der Sichtturm in der Laufzeit (2026-10-23): Flickeneinbettung,
    # 27 Bloecke, Projektor. Rechnet wie der Decoder nur ganzzahlig; der
    # Vergleich mit der Gleitkomma-Referenz laeuft in Python.
    REPO / "runtime" / "src" / "iris.rs",
]

# Konsenspfad der Netzwerkkomponenten. Dieselbe Anforderung wie oben:
# jede dieser Dateien berechnet Werte, die alle Nodes bitgleich
# nachrechnen können müssen. `utilization.rs` ist bewusst nicht dabei
# (dokumentierte Debug-Helfer, siehe Modul-Doku dort).
ROOT = REPO.parent
CONSENSUS_PATH = [
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "hash.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "merkle.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "ids.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "core_types.rs",
    # ⚑ **Die zweite Arbeitsklasse** (TRAINING 2.1, 2026-09-05). Ein
    # Trainingssegment ist eine reine Funktion seiner Eingabe, und seine
    # Signierbotschaft haengt an jedem Feld; eine Gleitkommazahl darin
    # waere ein Commitment, das zwei Maschinen verschieden bilden.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "trainingssegment.rs",
    # ⚑ Seit dem 2026-09-05: die Auslastungsrechnung ist aus
    # `myl-tokenomics` hierher gewandert, weil zwei Schichten sie
    # brauchen. Die f64-Helfer sind oben geblieben, genau deshalb.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "auslastung.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "korpusanker.rs",
    # Die Lernrate eines Segments folgt der Tiefe und ist damit
    # Konsensgroesse: Zwei Miner mit verschiedenen Raten liefern
    # verschiedene Deltas und haetten beide recht.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "lernrate.rs",
    # Die Belege eines Schuldspruchs sind Konsensgroessen: Ueber sie
    # entscheidet sich, wessen Einsatz geschlachtet wird.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "schuldbeleg.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "modellversion.rs",
    # ⚑ 2026-10-30: Der Zustandsbaum rechnet die Zustandswurzel, Zeugen und
    # Seiten auf der Platte; eine Gleitkommazahl darin waere eine Wurzel, die
    # zwei Maschinen verschieden bilden.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "zustandsbaum.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "challenge.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "seed_rng.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "bls.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "latency_attest.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "node_metadata.rs",
    # 2026-08-28 nachgetragen, und drei auf einmal: `erasure.rs` und
    # `pq.rs` fehlten seit ihrer Entstehung, `sitzung.rs` kam heute
    # dazu. Siehe die Vollstaendigkeitspruefung weiter unten, die genau
    # das kuenftig laut macht.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "erasure.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "pq.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "protocol.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "sitzung.rs",
    # 2026-08-29: Der Uebergangs-Signaturvertrag zog aus `myl-pod`
    # hierher, damit die Schiedsstelle ihn lesen kann. Die
    # Vollstaendigkeitspruefung hat ihn beim ersten Lauf gemeldet, statt
    # dass er ein Jahr lang ungeprueft mitgelaufen waere.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "uebergang.rs",
    # 2026-09-02: Die Signierbotschaft des PoI-Buendels zog aus
    # `myl-consensus` hierher, damit `myl-ledger` sie sehen kann und die
    # Aufnahmepruefung dort stattfindet, wo sie hingehoert (Fund 144).
    # ⚑ Die Vollstaendigkeitspruefung hat sie beim ersten Lauf gemeldet,
    # und zwar am selben Tag, an dem sie entstand.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "poi_botschaft.rs",
    # 2026-09-03: Der Auftrag an einen Pod (GATEWAY Stufe 4). Er rechnet
    # in Token und Bytes, also ganzzahlig, und muss es bleiben: Ein
    # Deckel mit Rundungsfehler waere je Knoten ein anderer.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "inferenzauftrag.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "ortsleitung.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "vollmacht.rs",
    # 2026-09-02: Der Speichersatz (Punkt B4). Er rechnet in
    # Recheneinheiten je Byte-Epoche, also ganzzahlig, und muss es
    # bleiben: Ein Gleitkommasatz waere je Maschine ein anderer Preis.
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "speicherentgelt.rs",
    # 2026-09-03: Der Einsatz (Punkt B11). Er rechnet in
    # Kleinstbetraegen und Epochen, also ganzzahlig, und muss es
    # bleiben: Eine Schlachtmasse mit Rundungsfehler waere je Knoten
    # eine andere.
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "einsatz.rs",
    # 2026-08-31: Die Kapazitaetszusage. Sie rechnet in Bytes und
    # Epochen, also in Ganzzahlen, und muss es bleiben: Ein Speicherwert
    # als Gleitkomma waere ueber zwei Knoten hinweg nicht sicher gleich,
    # und die Summe der Zusagen ist eine Konsensgroesse.
    # ⚑ Auch diese Datei hat die Vollstaendigkeitspruefung gemeldet, im
    # ersten Lauf nach ihrer Entstehung.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "zusage.rs",
    # 2026-10-22: Stufe 4 des Dispatchers. Das Podmodell teilt Ebenen
    # nach angesagter Ebenenzeit, die Fristmeldung haelt eine Messung in
    # Mikrosekunden gegen eine Frist, die Gegenzeichnung zaehlt eine
    # Mehrheit, und die Zeitprobe liefert den Abdruck, an dem gemessen
    # wird. Alles geht in die Zuteilung oder in eine Sperre ein, also
    # ganzzahlig. ⚑ Die Vollstaendigkeitspruefung hat alle vier in der
    # CI gemeldet, im ersten Lauf nach ihrer Entstehung.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "podmodell.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "fristmeldung.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "gegenzeichnung.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "zeitprobe.rs",
    # 2026-10-23: Geheimdateien mit `0600` ab dem Anlegen (Fund 607). Sie
    # rechnet nichts; sie steht hier, weil jede Datei eines Konsens-Crates
    # gelistet sein muss. 📌 Nachgetragen erst am Abend: Beim Audit lief
    # diese Pruefung nicht mit, gemeldet hat sie die Datei beim naechsten
    # Lauf.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "geheimdatei.rs",
    # 2026-10-26: Die Relaisleitung zwischen Knoten, Pod und Wallet. Sie
    # traegt Podbild, Shardanfragen, Kontostand (Guthaben, Nonce, seit dem
    # 2026-10-27 Grundpreis und Aufschlag) und Transaktionen, alles in
    # Ganzzahlen. 📌 Gemeldet hat sie die CI zum Commit mit den Gebuehren;
    # lokal lief dieser Audit vorher nicht mit.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "relais.rs",
    # 2026-10-23: Die Historienwurzel (Archivknoten, Stufe A1), ein Merkle
    # Mountain Range über die Blockhashes. Sie geht in den Zustand ein, also
    # ganzzahlig und nur aus Hashes.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "historie.rs",
    # 2026-10-24: Die Ziehung der Archivkopien und Splitter (Stufe A3) und
    # die Reed-Solomon-Teile der Gruppen samt Teilwurzel (Stufe A7). Beide
    # gehen in den Zustand ein: Lose aus Hashes, Codierung ueber GF(2^8).
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "archivwahl.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "archivteile.rs",
    # 2026-11-03: die Saat aus dem Stimmsatz. Skalarkoerper modulo r,
    # Sitze aus Einsatz, Schwellen-BLS mit Feldman-Bindungen, die
    # verschluesselten Anteile; alles ganzzahlig.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "skalar.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "sitze.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "schwelle.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "anteilchiffre.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "adresstext.rs",
    # 2026-08-31: Das Gegenstandsformat zog aus `myl-store` hierher,
    # damit der Ledger es lesen kann, ohne an der Store-Rolle zu haengen.
    # Es rechnet in Bytes, Teilzahlen und Bruechen aus kleinen ganzen
    # Zahlen; der Platzfaktor geht in die Verguetung ein und darf
    # deshalb kein Gleitkomma sein.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "gegenstand.rs",
    # 2026-08-31: Die Zuteilung. Sie rechnet in Bytes und Halterzahlen
    # und muss es bleiben: Zwei Knoten, die dieselbe Zuteilung mit
    # Gleitkomma ausrechnen, bekaemen an der Kante verschiedene
    # Ergebnisse und stritten ueber eine Abrechnung, ohne dass einer
    # gelogen haette.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "zuteilung.rs",
    # 2026-08-31: Der Stichprobenlauf. Er zaehlt Lieferungen und
    # entscheidet, wer bezahlt wird; eine Zahl mit Gleitkomma waere hier
    # eine Zahl, ueber die zwei Knoten streiten koennen.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "quittung.rs",
    # 2026-08-31: Die Adresse der Treasury. Sie faellt aus einem Hash und
    # muss auf jeder Maschine dieselbe sein; ein Gleitkommawert haette
    # hier nichts zu suchen, aber die Datei gehoert in die Liste, damit
    # das auch morgen noch geprueft wird.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "treasury.rs",
    # 2026-09-01: Wer minen darf. Die Typen zogen aus `myl-scheduler`
    # hierher, weil Kontenbuch und Scheduler denselben brauchen, seit die
    # Kette ein Miner-Register fuehrt. Hardware-Klasse und
    # Registrierungsepoche sind Ganzzahlen und muessen es bleiben: An
    # ihnen haengt, wer in welchen Pod kommt.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "miner.rs",
    # 2026-09-01: Die Anfragebindung des Gateways entscheidet, was ein
    # Checker nachrechnet. Sie haengt an einem Hash ueber Bytes und darf
    # nie an einer Gleitkommagroesse haengen.
    ROOT / "GATEWAY" / "myl-gateway" / "src" / "annahme.rs",
    # 2026-09-01: Der Trainingsschritt fuehrt Vorwaertspass, Rueckwaerts-
    # pass und Optimierer zusammen. Ein Gleitkommawert an der Naht
    # zwischen zweien waere genau der Fehler, den zwei Miner
    # verschieden rechnen.
    ROOT / "INTEGER_LLM" / "kernels" / "src" / "trainingsschritt.rs",
    # 2026-09-01: Die Arbeitsverteilung teilt die vTFE eines Pods auf
    # seine Positionen. An ihr haengt, wer wie viel bekommt; sie rechnet
    # in Ganzzahlen und muss es bleiben, sonst kaemen zwei Knoten zu
    # verschiedenen Kontostaenden.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "arbeitsverteilung.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "lib.rs",
    # Die Vorlage des Netzmodells (Fund 181, 2026-11-16): Text, keine Zahl.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "vorlage.rs",
    # Der Generator der Konformitaetsvektoren gehoert dazu, obwohl er
    # nicht laeuft, wenn das Netz laeuft: Er **erzeugt die Referenz**,
    # gegen die sich fremde Implementierungen pruefen. Gleitkomma hier
    # verdurbe die Vektoren, nicht nur einen Lauf.
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "bin" / "generate_golden_vectors.rs",
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "lib.rs",
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "state.rs",
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "transitions.rs",
    # 2026-10-24: Die Archivpflicht (Stufen A5 bis A7): Belege, Stichproben,
    # Gutschrift und Abzug in Basispunkten und Bruchteilen ganzer Zahlen.
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "archiv.rs",
    # ⚑ 2026-10-30: Pruefauftraege und Schiedsrunde (Urteile ueber Einsatz),
    # die Sammlungen hinter der Zustandswurzel.
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "pruefung.rs",
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "sammlung.rs",
    # 2026-11-02: der Stimmsatz aus dem Zustand (7.8).
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "stimmsatz.rs",
    # 2026-11-03: die Saatrunden (Anlegen, Austeilen, Beschweren,
    # Offenlegen, Abschliessen, Anteile).
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "saat.rs",
    # 2026-12-08: getrennte Kenntnis mit Kanal und Freigabe (seit dem
    # 2026-12-06 im Konsens, bis hierher nicht gelistet): Hashketten,
    # Kanalstand und Abrechnung entscheiden, wer wie viel bekommt.
    ROOT / "CONSENSUS" / "myl-ledger" / "src" / "getrennt.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "hashkette.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "kanal.rs",
    ROOT / "SHARED_TYPES" / "myl-types" / "src" / "freigabe.rs",
    ROOT / "CONSENSUS" / "myl-scheduler" / "src" / "miner_filter.rs",
    ROOT / "CONSENSUS" / "myl-scheduler" / "src" / "shard_assignment.rs",
    ROOT / "CONSENSUS" / "myl-scheduler" / "src" / "redundancy.rs",
    ROOT / "CONSENSUS" / "myl-scheduler" / "src" / "sampling.rs",
    # 2026-09-01: Die Zonenzuteilung entscheidet, wer in welchem Pod
    # sitzt, und der Seed dafuer ist eine Ganzzahl aus einem Hash. Zwei
    # Knoten mit verschiedener Zuteilung rechnen verschiedene Spuren.
    ROOT / "CONSENSUS" / "myl-scheduler" / "src" / "zonenzuteilung.rs",
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "bft.rs",
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "block.rs",
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "signing.rs",
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "validator.rs",
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "voting_weight.rs",
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "double_signing.rs",
    # 2026-09-01: `poi.rs` haelt die Mitgliedschaft eines Pods und prueft
    # die Aggregatsignatur seines Buendels. **An dieser Datei haengt, ob
    # bezeugte Arbeit bezahlt wird**; sie rechnet nur mit Indizes und
    # Byte-Folgen und muss es bleiben.
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "poi.rs",
    # ⚑ 2026-10-30: Zeugenstuecke und ihr Sammler (zustandslose Validierung).
    ROOT / "CONSENSUS" / "myl-consensus" / "src" / "zeuge.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "ema.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "mint.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "distribute.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "training.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "trainingsabgabe.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "exp_approx.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "exp_lut_table.rs",
    # ⚑ 2026-12-09: Der Credit-Preis aus Basis, Spitzenzuschlag und
    # Untergrenze; jeder Knoten rechnet ihn am Epochenwechsel nach.
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "credit_preis.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "redundancy.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "checker.rs",
    # 2026-09-01: Der Nachrechner rechnet eine Spur nach und entscheidet
    # damit ueber Slashing. Gleitkomma hier hiesse: zwei Knoten kommen zu
    # verschiedenen Urteilen ueber denselben Miner.
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "nachrechner.rs",
    # 2026-09-01: Die Anzeige entscheidet, wer beschuldigt wird. Ein
    # Gleitkommawert an der Zuordnung Stelle -> Shard hiesse: zwei
    # Knoten beschuldigen zwei verschiedene Miner.
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "anzeige.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "challenge.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "bisection.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "adjudicate.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "slash.rs",
    ROOT / "VERIFICATION" / "myl-verifier" / "src" / "delivery.rs",
    # ⚑ Hier standen bis zum 2026-09-02 die drei Kontrollsegment-Module
    # `kontrollsegmente.rs`, `unterscheider.rs` und
    # `unterscheidbarkeit.rs`. Sie sind mit ihrem Gegenstand entfallen
    # (Entscheidung A1). Das letzte war der Ort, an dem Gleitkomma am
    # naechsten lag, denn es mass Verteilungen: p-Werte, Abstaende,
    # Anteile, alles als Bruch zweier Ganzzahlen.
    #
    # **Die Vollstaendigkeitspruefung dieser Liste hat den Wegfall
    # sofort gemeldet**, mit drei FEHLT-Zeilen, und genau dafuer ist sie
    # da (Fund 84). Eine Liste, die geloeschte Dateien stillschweigend
    # ueberginge, wuerde auch eine neu hinzugekommene uebergehen.
    ROOT / "COMPUTE_PIPELINE" / "myl-pod" / "src" / "standby.rs",
    # 2026-09-01, zusammen mit Punkt 3.4. Beide Dateien entscheiden,
    # **wer auf welcher Position sitzt**, und zwei Knoten mit
    # verschiedenen Besetzungen rechnen verschiedene Spuren. `standby.rs`
    # stand hier schon; die Uebersetzung davor und die Netzreserve
    # daneben gehoeren aus demselben Grund dazu.
    ROOT / "COMPUTE_PIPELINE" / "myl-pod" / "src" / "zuteilung.rs",
    ROOT / "COMPUTE_PIPELINE" / "myl-pod" / "src" / "netzreserve.rs",
    # 2026-09-01, Punkt 3.5. Die Schwelle der Gegenzeichnung entscheidet,
    # ob jemand aus seinem Pod verdraengt wird; sie ist eine Zahl, ueber
    # die zwei Knoten nicht streiten duerfen. Auch die Frist rechnet in
    # Ganzzahlen und muss es bleiben.
    ROOT / "COMPUTE_PIPELINE" / "myl-pod" / "src" / "ausfallmeldung.rs",
    ROOT / "SIMULATION" / "myl-simulation" / "src" / "szenario.rs",
    # NETWORKING, nachgetragen 2026-08-23 (Fund 44).
    #
    # Diese Liste enthielt bis dahin **keine einzige Datei aus
    # `myl-net`**, und der Lauf meldete trotzdem "null Treffer" — über 57
    # Dateien, was nach Vollständigkeit klang und eine Auswahl war. In
    # `latency.rs` rechnete die Latenz-EMA in `f64`, obwohl der Kopf des
    # Crates seit dem ersten Tag Festkomma zusagt und `config.rs` die
    # ganzzahligen Konstanten dafür führt.
    #
    # `latency.rs` ist der Zulieferer des `LatencyGraph` und damit des
    # Geo-Clusterings der Pods (`myl-scheduler/src/geo_clustering.rs`,
    # eine Zeile höher in dieser Liste). Ein Zulieferer des Konsenspfads
    # gehört in den Konsenspfad.
    ROOT / "NETWORKING" / "myl-net" / "src" / "latency.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "config.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "validation.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "gossip.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "identity.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "discovery.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "node.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "runtime.rs",
    # 2026-08-24: Die Verbindungsgrenzen sind reine Ganzzahlen und
    # gehoeren geprueft. `scoring.rs` daneben steht bewusst NICHT hier
    # (dokumentierte Ausnahme oben, Peer-Score ist lokal statt Konsens).
    ROOT / "NETWORKING" / "myl-net" / "src" / "limits.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "nat.rs",
    ROOT / "NETWORKING" / "myl-net" / "src" / "anfrage.rs",
    # 2026-08-27 mit der Sitzungsschicht (Punkte 3.1 bis 3.3). Zaehler,
    # Laengen und Nonces sind ganzzahlig; ein Gleitkommawert im Nonce
    # oder in einer Groessengrenze waere kein Rundungsfehler, sondern
    # eine Nonce-Wiederholung. Aufgenommen mit der ersten Zeile, nicht
    # spaeter: Fund 44 entstand genau aus dem "spaeter".
    ROOT / "NETWORKING" / "myl-siegel" / "src" / "lib.rs",
    # NODE, aufgenommen 2026-08-24 mit dem Knoten-Binary. Die
    # Verdrahtung darf so wenig Gleitkomma enthalten wie das, was sie
    # verdrahtet, sonst wandert es genau hierher.
    ROOT / "NODE" / "myl-node" / "src" / "kette.rs",
    # 2026-09-01: Die Stichprobe entscheidet, wer nachgerechnet wird.
    # Sie rechnet mit Indizes und Anteilen; ein Gleitkommawert hier
    # ergaebe auf zwei Knoten zwei verschiedene Stichproben.
    ROOT / "NODE" / "myl-node" / "src" / "stichprobe.rs",
    ROOT / "NODE" / "myl-node" / "src" / "probe.rs",
    ROOT / "NODE" / "myl-node" / "src" / "nachschub.rs",
    ROOT / "NODE" / "myl-node" / "src" / "knoten.rs",
    ROOT / "NODE" / "myl-node" / "src" / "konfig.rs",
    ROOT / "NODE" / "myl-node" / "src" / "protokoll.rs",
    ROOT / "NODE" / "myl-node" / "src" / "validator.rs",
    # 2026-11-04: Wann der Knoten fuer die Saat sendet, und wie ein
    # Neuling dem Stimmsatz ueber Wechselbelege folgt.
    ROOT / "NODE" / "myl-node" / "src" / "saatdienst.rs",
    ROOT / "NODE" / "myl-node" / "src" / "wechsel.rs",
    # 2026-11-04: Was ein Knoten unterschreiben darf (Stimmen und Slots).
    ROOT / "NODE" / "myl-node" / "src" / "stimmbuch.rs",
    ROOT / "NODE" / "myl-node" / "src" / "konsensrollen.rs",
    # GOVERNANCE, aufgenommen 2026-08-24 mit der ersten Zeile Code.
    # Die Registry hält die Parameter, die in Ledger-Zustandsübergänge
    # eingehen; ein Gleitkommawert hier wäre derselbe Konsensbruch wie
    # einer in TOKENOMICS.
    ROOT / "GOVERNANCE" / "myl-governance" / "src" / "registry.rs",
    ROOT / "GOVERNANCE" / "myl-governance" / "src" / "invarianten.rs",
    ROOT / "GOVERNANCE" / "myl-governance" / "src" / "vorschlag.rs",
    # 2026-08-28 mit der Abstimmung. Quoren, Mehrheiten und
    # Beteiligungen sind Anteile, und Anteile sind die Stelle, an der
    # Gleitkomma am naechsten liegt. Hier sind es Promille, also
    # Ganzzahlen, und die Datei steht in der Liste, damit das so
    # bleibt: Ein Stimmgewicht, das je Knoten anders rundet, ist ein
    # Konsensbruch.
    ROOT / "GOVERNANCE" / "myl-governance" / "src" / "abstimmung.rs",
    ROOT / "GOVERNANCE" / "myl-governance" / "src" / "modell.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "sicherheit.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "stake.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "slashing.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "anlauf.rs",
    # 2026-08-31, ⚑ **Fund 107: Die Datei, die entscheidet, wer wie viel
    # bekommt, stand nicht in dieser Liste.** `vtfe.rs` zaehlt die
    # Multiplikations-Additionen je Zuschnitt und legt damit den Anteil
    # jedes Miners fest; sie lief seit ihrer Entstehung ungeprueft mit.
    # Aufgefallen ist es nur, weil zwei neue Dateien daneben eingetragen
    # wurden und die Liste dabei von Hand mit dem Verzeichnis verglichen
    # wurde. Dieselbe Klasse wie Fund 84, Fund 44 und Fund 103, jetzt
    # zum vierten Mal, und deshalb steht das ganze Verzeichnis seit
    # heute in der Vollstaendigkeitspruefung.
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "vtfe.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "lib.rs",
    # 2026-08-31: Die Zuschreibung leitet den Anteil je Miner aus
    # Pod-Besetzung und Zuschnitt ab, die Ausschuettung macht daraus eine
    # Gutschrift. Beide rechnen in Ganzzahlen und muessen es bleiben: An
    # ihrem Ergebnis haengt ein Kontostand, und zwei Knoten mit
    # verschiedenen Kontostaenden sind ein Konsensbruch.
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "zuschreibung.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "ausschuettung.rs",
    # 2026-09-01, Phase 5. Der Auslastungsboden entscheidet, wie viel
    # Training aus dem Treasury bezahlt wird, der Subventionsplan, wie
    # viel geprägt wird. Beides geht in einen Kontostand ein.
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "boden.rs",
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src" / "subventionsplan.rs",
]

# Gleitkomma-Indikatoren (angewandt nach Entfernen von Kommentaren,
# Strings und Test-Modulen).
FLOAT_PATTERNS = [
    (re.compile(r"\bf32\b"), "f32-Typ"),
    (re.compile(r"\bf64\b"), "f64-Typ"),
    (re.compile(r"\bas\s+f32\b"), "as-f32-Cast"),
    (re.compile(r"\bas\s+f64\b"), "as-f64-Cast"),
    (re.compile(r"\.exp\(\)"), ".exp()-Methode"),
    (re.compile(r"\.sqrt\(\)"), ".sqrt()-Methode"),
    (re.compile(r"\.ln\(\)"), ".ln()-Methode"),
    (re.compile(r"\.powf\("), ".powf()-Methode"),
    (re.compile(r"\.floor\(\)"), ".floor()-Methode"),
    (re.compile(r"\.ceil\(\)"), ".ceil()-Methode"),
    # float-Literal (z. B. 2.0, 0.5, 256.0) — nicht 0..129 (Range).
    (re.compile(r"\b\d+\.\d+(?:f32|f64)?\b"), "float-Literal"),
]


# Shaderquellen des Rechenpfads (Metal Shading Language).
#
# ⚑ **Eigene Muster, weil die Sprache andere Namen hat** (2026-09-14).
# Die Rust-Muster suchen `f32` und `f64`; ein Metal-Shader schreibt
# `float`, `half` und `double`, und ein Literal traegt dort `f` oder `h`
# als Endung. Mit den Rust-Mustern allein saehe ein Shader voller
# Gleitkomma sauber aus.
SHADER = [
    REPO / "kernels" / "src" / "ressourcen" / "metal" / "w8a16.metal",
    # ⚑ Die Kerne fuer CUDA und ROCm (2026-10-14), C++ wie die Shader:
    # `float` und `double` heissen dort genauso. Der Nachbau gehoert dazu,
    # denn er laeuft dieselbe Quelle durch.
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "kerne.cu",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "nachbau.hpp",
    REPO / "kernels" / "src" / "ressourcen" / "beschleunigt" / "nachbau_haupt.cpp",
]

SHADER_PATTERNS = [
    (re.compile(r"\bfloat\d*(?:x\d+)?(?:_t)?\b"), "float-Typ"),
    (re.compile(r"\bhalf\d*(?:x\d+)?(?:_t)?\b"), "half-Typ"),
    (re.compile(r"\bdouble\b"), "double-Typ"),
    (re.compile(r"\b\d+\.\d*(?:[eE][+-]?\d+)?[fFhH]?\b|\B\.\d+[fFhH]?\b"), "float-Literal"),
    (re.compile(r"\b\d+[fFhH]\b"), "float-Literal mit Endung"),
    (re.compile(r"\b\d+[eE][+-]?\d+[fFhH]?\b"), "float-Literal mit Exponent"),
    (re.compile(r"\b(?:exp|log|sqrt|pow|floor|ceil|round|fract|sin|cos)\s*\("), "Gleitkommafunktion"),
]


def strip_comments(src: str) -> str:
    """Entfernt Zeilen- (//) und Block-Kommentare (/* */)."""
    # Block-Kommentare (nicht-gierig, auch mehrzeilig).
    src = re.sub(r"/\*.*?\*/", "", src, flags=re.DOTALL)
    # Zeilen-Kommentare.
    src = re.sub(r"//[^\n]*", "", src)
    return src


def strip_strings(src: str) -> str:
    r"""Entfernt String-Literale (inkl. Escapes), behält Struktur.

    **DOTALL ist notwendig, nicht kosmetisch (2026-08-24).** Rust erlaubt
    im String-Literal einen Zeilenumbruch mit `\` am Zeilenende:

        "erster Teil, \
         zweiter Teil"

    Ohne DOTALL trifft `\\.` diesen Umbruch nicht (`.` schließt `\n`
    aus), und `[^"\\]` schließt den Backslash aus. Der ganze String
    blieb damit stehen und wurde als **Code** geprüft. Ein Verweis wie
    "Kap. 10.3" in einer Fehlermeldung sah dann aus wie ein
    Gleitkomma-Literal.

    Aufgefallen bei der Aufnahme von `myl-governance` in den Konsenspfad,
    wo zwei solche Meldungen als Treffer gemeldet wurden. Es sind nur
    Falschmeldungen und keine übersehenen Treffer, aber sie sind
    gefährlich: Wer sie sieht, nimmt eher die Datei aus der Liste, als das
    Muster zu prüfen. Genau so entstand der blinde Fleck, der Fund 44
    ermöglichte.
    """
    return re.sub(r'"(?:\\.|[^"\\])*"', '""', src, flags=re.DOTALL)


def strip_test_modules(src: str) -> str:
    """Entfernt #[cfg(test)]-Module per Brace-Matching."""
    out = []
    i = 0
    n = len(src)
    marker = "#[cfg(test)]"
    while i < n:
        pos = src.find(marker, i)
        if pos == -1:
            out.append(src[i:])
            break
        out.append(src[i:pos])
        # Finde das öffnende '{' des Moduls nach dem Attribut.
        j = pos + len(marker)
        # Überspringe optionale weitere Attribute/Whitespace bis 'mod'.
        brace = src.find("{", j)
        if brace == -1:
            out.append(src[pos:])
            break
        # Brace-Matching.
        depth = 0
        k = brace
        while k < n:
            if src[k] == "{":
                depth += 1
            elif src[k] == "}":
                depth -= 1
                if depth == 0:
                    break
            k += 1
        i = k + 1  # hinter das schließende '}' springen
    return "".join(out)


def audit_file(path: Path):
    """Liefert eine Liste von (Zeilennummer, Muster-Label, Zeile)-Treffern."""
    src = path.read_text(encoding="utf-8")
    src = strip_comments(src)
    src = strip_strings(src)
    src = strip_test_modules(src)
    findings = []
    for line_no, line in enumerate(src.splitlines(), start=1):
        for pat, label in FLOAT_PATTERNS:
            for _ in pat.finditer(line):
                findings.append((line_no, label, line.strip()))
    return findings


def audit_group(label: str, paths) -> int:
    """Prüft eine Dateigruppe; liefert die Anzahl der Treffer."""
    print(f"[no-float] {label}: {len(paths)} Dateien")

    missing = [p for p in paths if not p.exists()]
    if missing:
        for p in missing:
            print(f"[no-float] FEHLT: {p}")
        print(f"[no-float] FEHLGESCHLAGEN ({label}: Dateien fehlen)")
        sys.exit(1)

    total = 0
    for path in paths:
        findings = audit_file(path)
        for line_no, pattern_label, line in findings:
            print(f"[no-float] TREFFER {path.name}:{line_no} ({pattern_label}): {line}")
        total += len(findings)
    return total


# Crates, in denen **jede** Datei zum Konsenspfad gehoert.
#
# ⚑ **Warum diese Pruefung existiert (2026-08-28).** `CONSENSUS_PATH` ist
# eine von Hand gepflegte Liste, und eine solche Liste hoert leise auf,
# vollstaendig zu sein: Eine neue Datei wird nicht geprueft, der Lauf
# meldet trotzdem "null Treffer", und das klingt nach Vollstaendigkeit.
# Genau so entstand **Fund 44** (kein einziges `myl-net` in der Liste,
# waehrend `latency.rs` in `f64` rechnete).
#
# Am 2026-08-28 war es wieder so weit: `erasure.rs` und `pq.rs` standen
# seit ihrer Entstehung nicht darin. Aufgefallen ist es nur, weil
# jemand aus einem anderen Grund hinsah.
#
# **Fuer diese beiden Crates gilt die Regel ohne Ausnahme:** In
# `myl-types` ist jeder Typ Protokoll, in `myl-ledger` jede Datei ein
# Zustandsuebergang. Wer hier eine Datei anlegt, muss sie eintragen,
# sonst schlaegt der Lauf fehl. Fuer die uebrigen Crates (NETWORKING,
# VERIFICATION und so weiter) gilt das **nicht**, dort sind Auswahl und
# Begruendung je Datei noetig; diese Pruefung deckt sie deshalb nicht ab
# und behauptet es auch nicht.
VOLLSTAENDIG_ZU_PRUEFEN = [
    ROOT / "SHARED_TYPES" / "myl-types" / "src",
    ROOT / "CONSENSUS" / "myl-ledger" / "src",
    # 2026-08-29 dazugekommen, nachdem hier vier Dateien fehlten,
    # darunter der ganze Rueckwaertspass. In diesen beiden
    # Verzeichnissen ist jede Datei Heisspfad; die einzige Ausnahme ist
    # `bin/`, siehe BEWUSST_DRAUSSEN.
    REPO / "kernels" / "src",
    REPO / "runtime" / "src",
    # 2026-08-31 dazugekommen, nach Fund 107. In `myl-tokenomics` ist
    # jede Datei eine Formel, die in einen Ledger-Uebergang eingeht; der
    # Modulkopf des Crates sagt das selbst. Die einzige Ausnahme ist
    # `utilization.rs`, und sie steht benannt in BEWUSST_DRAUSSEN.
    ROOT / "TOKENOMICS" / "myl-tokenomics" / "src",
]

# Dateien aus den obigen Verzeichnissen, die bewusst **nicht** geprueft
# werden, je mit Begruendung.
#
# ⚑ **Diese Liste ist leer, und der Weg hierher ist der Sinn.** Wer eine
# Datei nicht pruefen lassen will, muss sie hier eintragen und
# hinschreiben, warum. Ohne diesen Weg waere die naheliegende Reaktion
# auf eine unbequeme Meldung, das ganze Verzeichnis aus
# `VOLLSTAENDIG_ZU_PRUEFEN` zu nehmen, und damit fiele die Pruefung
# still weg. Dieselbe Ueberlegung wie bei `strip_strings`: Eine
# Falschmeldung verleitet dazu, die Pruefung zu entschaerfen statt die
# Ursache anzusehen.
BEWUSST_DRAUSSEN: dict = {
    # ⚑ **Die einzige Ausnahme, und sie ist eng.** `loader.rs` haelt an
    # vier Stellen `f64`, und zwar ausschliesslich, um zu **pruefen**,
    # ob die im Artefakt angegebene `scale` zu ihrem `shift` passt
    # (`scale == 2^-shift`). Gerechnet wird mit `shift`, einer Ganzzahl;
    # die `f64` verlaesst die Pruefung nicht.
    #
    # **Warum die Datei trotzdem hier steht statt einfach zu fehlen:**
    # Eine ungelistete Datei ist unsichtbar, eine gelistete Ausnahme ist
    # bestreitbar. Wer spaeter eine Gleitkommazahl in den Rechenpfad
    # dieser Datei traegt, faellt hier nicht auf — **also gehoert diese
    # Zeile bei jeder Aenderung an `loader.rs` mitgelesen.**
    #
    # ⚑ **Und dahinter steckt ein Befund, der nicht hier zu beheben
    # ist:** `scale` ist aus `shift` ableitbar. Ein ableitbares Feld im
    # Artefakt ist eine zweite Quelle fuer dieselbe Aussage, und genau
    # deshalb muss der Loader die beiden gegeneinander pruefen. Es zu
    # entfernen hiesse, das Artefaktformat zu aendern und alle Artefakte
    # neu zu bauen; als eigener Punkt vermerkt.
    REPO
    / "runtime"
    / "src"
    / "loader.rs": "f64 nur zur Konsistenzpruefung von scale gegen shift, nie im Rechenpfad",
    # ⚑ **2026-09-06: Messwerte fuer Menschen.** Kreuzentropie und
    # Perplexitaet, an denen ein Mensch abliest, ob ein Trainingslauf
    # etwas gebracht hat. Kein Wert geht in ein Gewicht, ein Commitment
    # oder einen Block ein; die Funktionen nehmen Ganzzahlen und geben
    # `f64`, die Richtung ist eine Einbahnstrasse.
    #
    # **Die Ausnahme ist nicht gratis.** Ein erster Entwurf legte die
    # Kreuzentropie in `trainingsschleife.rs`, und diese Pruefung hat sie
    # zurueckgewiesen; das war richtig. Wer hier eine Funktion ergaenzt,
    # deren Ergebnis in den Rechenpfad zurueckfliesst, hat sie der
    # Pruefung entzogen. **Diese Zeile gehoert bei jeder Aenderung an
    # `messung.rs` mitgelesen.**
    REPO
    / "runtime"
    / "src"
    / "messung.rs": "Kreuzentropie und Perplexitaet als Anzeige, nie im Rechenpfad",
    # 2026-08-31: `utilization_to_f64` und `f64_to_utilization` wandeln
    # eine Festkommazahl fuer Protokollzeilen und Tests um. Der
    # Rechenweg der Auslastung selbst ist ganzzahlig; die beiden
    # Umrechnungen stehen daneben und gehen in keinen Zustand ein.
    #
    # **Die Ausnahme ist nicht gratis** (siehe den Absatz ueber `bin/`):
    # Wer hier eine dritte Funktion ergaenzt, die doch in eine
    # Zustandsrechnung eingeht, hat sie der Pruefung entzogen. Diese
    # Zeile gehoert bei jeder Aenderung an `utilization.rs` mitgelesen.
    ROOT
    / "TOKENOMICS"
    / "myl-tokenomics"
    / "src"
    / "utilization.rs": "f64 nur zum Anzeigen und in Tests, nie in einer Zustandsrechnung",
}

# Verzeichnisnamen, deren Inhalt bewusst nicht geprueft wird.
#
# ⚑ **`bin/` sind Offline-Werkzeuge**: Sie erzeugen Referenzvektoren,
# vermessen und schuetten Zwischenstaende aus, und keines von ihnen
# laeuft, waehrend das Netz laeuft.
#
# **Die Ausnahme ist nicht gratis.** Bis zum 2026-08-27 steckte in
# `kernels/src/bin/golden_runner.rs` eine f64-Nachbildung der exp-LUT
# als Rueckfall, und sie fiel nur auf, weil die Pruefliste beim Umzug
# von Hand durchgesehen wurde. **Wer hier ein Werkzeug ablegt, das doch
# im Betrieb laeuft, hat es der Pruefung entzogen, ohne es zu merken.**
BEWUSST_DRAUSSEN_ORDNER = {"bin"}


def audit_shader(paths) -> int:
    """Prueft Shaderquellen mit den Mustern der Shadersprache."""
    print(f"[no-float] Shader: {len(paths)} Dateien")
    total = 0
    for path in paths:
        if not path.exists():
            print(f"[no-float] FEHLT: {path}")
            sys.exit(1)
        src = strip_strings(strip_comments(path.read_text(encoding="utf-8")))
        for line_no, line in enumerate(src.splitlines(), start=1):
            if line.lstrip().startswith("#include"):
                continue
            for pat, label in SHADER_PATTERNS:
                for _ in pat.finditer(line):
                    print(f"[no-float] TREFFER {path.name}:{line_no} ({label}): {line.strip()}")
                    total += 1
    return total


def pruefe_vollstaendigkeit() -> int:
    """Meldet Dateien, die in einem Konsens-Crate liegen und fehlen.

    Gegenprobe zur Liste selbst: Sie faengt nicht Gleitkomma, sondern
    das Vergessen.
    """
    # ⚑ Gegen **beide** Listen, nicht nur gegen den Konsenspfad. Der
    # erste Entwurf verglich nur mit CONSENSUS_PATH und meldete daraufhin
    # jede Heisspfad-Datei als fehlend: eine Pruefung, die 47 Treffer
    # meldet, liest niemand.
    gelistet = {p.resolve() for p in CONSENSUS_PATH} | {p.resolve() for p in HOT_PATH}
    fehlend = []
    for verzeichnis in VOLLSTAENDIG_ZU_PRUEFEN:
        if not verzeichnis.is_dir():
            print(f"[no-float] FEHLT (Verzeichnis): {verzeichnis}")
            return 1
        # ⚑ Auch Shaderquellen: Eine neue `.metal`-Datei ohne Eintrag in
        # `SHADER` waere derselbe blinde Fleck wie eine ungelistete `.rs`.
        gelistet_shader = {p.resolve() for p in SHADER}
        # Seit dem 2026-10-14 ebenso CUDA- und C++-Quellen.
        for endung in ("*.metal", "*.cu", "*.cpp", "*.hpp"):
            for datei in sorted(verzeichnis.rglob(endung)):
                if datei.resolve() not in gelistet_shader:
                    fehlend.append(datei)
        for datei in sorted(verzeichnis.rglob("*.rs")):
            if datei.resolve() in gelistet:
                continue
            if datei.resolve() in {k.resolve() for k in BEWUSST_DRAUSSEN}:
                continue
            if BEWUSST_DRAUSSEN_ORDNER & set(datei.parts):
                continue
            fehlend.append(datei)
    print(f"[no-float] Vollstaendigkeit: {len(VOLLSTAENDIG_ZU_PRUEFEN)} Verzeichnisse")
    for datei in fehlend:
        print(f"[no-float] NICHT GELISTET: {datei}")
    return len(fehlend)


def main():
    print("[no-float] Gleitkomma-Audit (Inferenz- und Konsenspfad)")

    total = audit_group("Inferenz-Heißpfad", HOT_PATH)
    total += audit_group("Konsenspfad", CONSENSUS_PATH)
    total += audit_shader(SHADER)
    ungelistet = pruefe_vollstaendigkeit()
    if ungelistet:
        print(
            f"[no-float] FEHLGESCHLAGEN: {ungelistet} Datei(en) in einem "
            "Konsens-Crate stehen nicht in CONSENSUS_PATH"
        )
        sys.exit(1)

    if total == 0:
        print("[no-float] PASSED: null Gleitkomma-Treffer in Inferenz- und Konsenspfad")
        sys.exit(0)
    else:
        print(f"[no-float] FEHLGESCHLAGEN: {total} Gleitkomma-Treffer")
        sys.exit(1)


if __name__ == "__main__":
    main()
