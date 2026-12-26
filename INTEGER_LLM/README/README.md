# INTEGER_LLM: Inferenz ganz ohne Gleitkomma (`kernels`, `runtime`, `pipeline`, θ_v)

> **Version:** 0.168.0 (θ_v 0.22.0; kernels 0.105.0, runtime 0.119.0, pipeline 0.16.1)
> **Datum:** 2026-12-26
> **Status:** Rechnet die Modelle des Katalogs bitgleich auf der CPU
> (`reference`, `cpu-simd` mit NEON und AVX2), auf Apple-Grafik (`metal`)
> und, nach bestandener Selbstprüfung, auf Karten von NVIDIA und AMD. Das
> Netzmodell ist Raven 35B A3B in vier Bit je Expertengewicht. Die
> Konformität (55 von 55 Vektoren) ist auf Apple-Silizium und unter
> Rosetta mit AVX2 belegt; **offen ist der Beleg auf echter
> x86_64-Hardware.**

Der Kern des Projekts: Inferenz für große Sprachmodelle ohne eine einzige
Gleitkommaoperation im Rechenpfad. Gewichte in int8 (oder in vier Bit je
Gewicht, gruppenweise) mit Zweierpotenzskalen je Kanal, Aktivierungen und
Residualstrom in int16, Akkumulator in int64, Division nur als
Rechtsshift. Damit rechnen zwei beliebige Rechner bitgleich, und darauf
ruht die Verifikation des Netzes (Whitepaper Kap. 6.2).

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Modelle holen und bauen im Fenster unter Einstellungen; was in einem Artefakt steht, zeigt `myl modell <artefakt>`. |
| **Betreiber** | Das Netzmodell `raven-35b-a3b-int4`. Vor dem Netz fährt der Knoten die Konformitätsvektoren und startet nicht, wenn die Maschine anders rechnet. |
| **Entwicklung** | [Erste Inferenz, Schritt für Schritt](#erste-inferenz--schritt-für-schritt), [Bauen und Testen](#bauen-und-testen). Konformität: `INTEGER_LLM_MODEL=sparrow-0.6b-int8 sh INTEGER_LLM/conformance/run.sh`, 55 Vektoren, 55 von 55 oder es zählt nicht. |

## Messstand der Perplexität (zuletzt 2026-09-21)

⚠️ **Das Akzeptanzkriterium ruht auf einer zu kleinen
Stichprobe.** Gemessen wurde bisher ueber **4 Sequenzen, 435
Positionen**; eine Messung ueber **32 Sequenzen, 3558 Positionen**
ergibt andere Zahlen, und zwar nicht um Zehntel:

| Modell | 435 Positionen | 3558 Positionen |
|---|---|---|
| 0,6B (Skalen bis 2026-09-21) | +4,48 % | ⛔️ **+6,84 %, VERFEHLT** |
| 0,6B (berichtigte Skalen) | −1,64 % | ✅ **+2,92 %** |
| 4B | +1,65 % | noch nicht gemessen |
| 8B | +3,75 % | noch nicht gemessen |
| 30B-A3B | 10,42 gegen 10,48 | noch nicht gemessen |

⛔️ **Das eingesetzte 0,6B verfehlte das Kriterium**, und die kleine
Stichprobe hat es verdeckt. Berichtigte Aktivierungsskalen bringen es
auf +2,92 %. ⚠️ **Nur das 0,6B war betroffen:** das 4B reproduziert
sein Skalenpaket exakt (0 von 542), das 8B stammt von heute.

📌 **Vier Sequenzen tragen die Aussage nicht.** Sie liessen das alte
Artefakt von +4,48 auf +6,84 springen und das neue von −1,64 auf
+2,92. Der Kopf dieser Datei sagte bis zum 2026-09-21 „bei 435
Positionen ist ein halbes Prozent nicht aufloesbar"; der Fehler ist um
ein Vielfaches groesser. **Die Reihe gehoert neu gemessen, bevor
wieder eine Ordnung aus ihr gelesen wird.**

⛔️ **Das dichte 14B (11,54) ist am 2026-09-12 entfallen**; seine
Messung bleibt als Aufzeichnung erhalten.

⚑ **Seit dem 2026-09-11 liegt die Reihe vollständig in einer
Modellfamilie**, und erstmals trägt jede eingesetzte Grösse eine eigene
Messung. Vorher standen zwei Grössen in einer anderen Familie, ein
Grössenvergleich mass also immer auch einen Familienunterschied mit.
⚑ **Der Boden des Schemas ist seit dem 2026-09-15 für die laufende
Reihe gemessen** (Fund 375), und die erste Messung wurde dabei
**zurückgezogen**. Über die 435 Positionen der Reihe kam beim 4B ein
Boden von −2,45 % heraus, also eine Quantisierung, die das Modell
verbessert. Über **13 797 Positionen** blieb davon −0,07 %; beim 0,6B
stehen +1,61 % statt +0,80 %. Kein Rechenfehler, eine zu kleine
Stichprobe.

⛔️ **Der Umsetzungsverlust ist damit offen.** Er wäre der Abstand
minus der Boden, aber der Abstand steht auf 435 Positionen und der
belastbare Boden auf 13 797; über verschiedenem Text gerechnet ist
eine Differenz erfunden, und das Werkzeug weigert sich, sie zu bilden.
**Die daraus zuvor gemeldeten +3,65 % und +4,20 % gelten nicht.** Was
fehlt, ist der Ganzzahlpfad über denselben Umfang.

⚑ **Was trotzdem feststeht:** Der Abstand allein sagt nicht, woher er
kommt. Er enthält das Verfahren und die Umsetzung, und **wer aus dem
Abstand auf das Quantisierungsschema schliesst, schliesst falsch.**
⛔️ **Und beim 30B-Gemisch ist er negativ.** Die Messung lief am
2026-09-16 durch (3 h 17 min, 435 Positionen, wie sein Ganzzahlwert):
Boden **−0,43 %**, Ganzzahlpfad −0,59 %, Differenz −0,16 %. Ein
negativer Boden kann nicht sein, Quantisierung vernichtet Information;
die Stichprobe trägt ihn nicht. Der ältere Wert **+0,84 % an der
abgelösten 7B** bleibt als Aufzeichnung und steht weiter unten im
dazugehörigen Ergebnisblock.
Zuletzt entscheidend: Fund 31 (θ_v 0.17.0), die doppelte Klemmung in der
Residual-Addition.

**Zuletzt am Rechenweg (2026-09-14):** Die Vorbereitung eines Prompts
von 219 Token dauert bitgleich **0,28 s beim 0,6B und 0,81 s beim 4B**
mit dem Feature `metal` (Apple-Silizium), 0,97 s und 3,52 s mit
`cpu-simd`. Der Client brauchte am Morgen desselben Tages 5,21 s beim
0,6B, weil die gebündelte Vorbereitung nur im Messprogramm lief
(Fund 366) und der Client ohne `cpu-simd` baute (Fund 367).

**Zuletzt am Prüfstand statt am Modell (2026-08-22):** Fund 33 (ein
Prüflauf zertifizierte Backends, die nicht rechnen) und Fund 34 (die
Sperre dagegen führte `cpu-simd` auf x86_64 als Rechenpfad, wo keiner
existiert). Beide betreffen nicht die Zahlen, sondern die Aussage über
die Zahlen.

Bit-exaktes, vollständig ganzzahliges Inferenzsystem für LLMs auf
Qwen-Basis, **W8A16**: Gewichte int8 mit Per-Channel-Zweierpotenzskalen,
Aktivierungen int16, Akkumulator int64, Residualstrom int16.

## Ziel

Deterministische Integer-Inferenz ohne Gleitkommaoperationen im Rechenpfad
(Division ausschließlich als arithmetischer Rechtsshift), mit
Pipeline-Parallelismus auf heterogenen Hardware-Knoten (NVIDIA, AMD, CPU).
Die Ganzzahlarithmetik ist die Voraussetzung für bitgleiche Ausführung über
unabhängige Knoten hinweg — die Grundlage des Myelith-Verifikationsmodells
(Whitepaper Kap. 6.2). Referenzmodell ist Qwen3-0.6B (`sparrow-0.6b-int8`, **W8A16**: Gewichte
int8, Aktivierungen und Residualstrom int16, Akkumulator int64); verifiziert
sind daneben Qwen3-4B und Qwen3-30B-A3B.

*(Hier stand bis zum 2026-09-14 noch Qwen2.5-0.5B als Referenzmodell und
Qwen2.5-7B unter den verifizierten, beide seit dem 2026-09-11 abgelöst;
Fund 353.)*

*(Hier stand bis zum 2026-08-27 „W8A8: Gewichte und Aktivierungen als int8".
Das galt bis θ_v 0.4.0. Mit θ_v 0.5.0 (2026-08-11) sind Aktivierungen und
Residualstrom auf int16 gewechselt, weil Messungen am echten Modell Residual-Spitzen von
±1576 zeigten, wo das int8-Format ±0,5 vorsah. Der verbindliche Vertrag steht
in `theta_v/spec.json` unter `numeric.formats`.)*

## Modell-Austauschbarkeit & Skalierbarkeit (Design-Prinzip)

**Verbindliche Vorgabe:** Alle Code-Anpassungen — auch und gerade die
Eskalationen der Quantisierungsqualität — sind so anzulegen, dass das
Testmodell später ohne größeren Aufwand durch andere Gewichte ersetzt werden
kann (z. B. Qwen3 bis in den dreistelligen Milliarden-Bereich). Ziel ist,
dass ein Modellwechsel dann möglichst wenig Neucode erfordert.

**Bereits modell-agnostisch (Stand der Analyse):** Der gesamte Rechenpfad
ist frei von hart kodierten Modell-Dimensionen. Alle Kernels
(`linear`, `rmsnorm`, `mlp`, `attention`, `rope`, `softmax`, Fixed-Point,
Sampling) nehmen Dimensionen und Skalen als Parameter und akkumulieren in
i64; der Runtime-Loader liest die Dimensionen ausschließlich aus dem
Artefakt (`model_config.json`), und die Binaries nehmen das
Artefakt-Verzeichnis als CLI-Argument. Das Artefakt-Format
(weights_manifest + `_shifts.bin`, `scales.json`, `luts.json`,
`theta_v.json`) ist dimensions-agnostisch und wird über Form/Hash validiert.
Die Kalibrierung ist Hook-Namen-getrieben ohne Dimensions-Literale.
Geprüft ist das durch synthetische Fixtures mit abweichenden Dimensionen
(hidden=4, heads=2), die einen vollen Forward-Pass durchlaufen.

**Stellen mit Modell-Kopplung (bei einem Wechsel anzupassen):**
1. `calibrate/src/model_configs.py`: je Modell ein Eintrag; gewählt wird
   über die Umgebungsvariable `INTEGER_LLM_MODEL`, ebenso in den
   Messwerkzeugen unter `BENCHMARKS/Inferenz/`.
2. `theta_v/spec.json`: `rope_theta` und `max_seq_len` (zur Kompilierzeit
   per `include_str!` eingebettet; Änderung erzwingt Runtime-Rebuild,
   θ_v-Versionssprung und Neukalibrierung).
3. Die Pipeline-Konfigurationen unter `configs/`: Ihr Zuschnitt nennt
   Ebenen, und `pipeline_hash` und `theta_v_hash` hängen am Modell. Nach
   einem Modellwechsel startet eine Stufe mit der alten Konfiguration
   nicht.
4. QK-Norm (Qwen3) ist seit Punkt 12.77 durch Kalibrierung, Export,
   Lader und Vorwärtspass verdrahtet; Qwen2 und Qwen3 laufen über
   dieselbe Kette.

*(Die Liste beschrieb bis zum 2026-09-14 den Stand vor der Umstellung
auf Qwen3: Modellwahl nur über Konstanten, Messwerkzeuge unter `eval/`,
QK-Norm als fehlend.)*

**Austausch-Aufwand (Abschätzung):**
- Innerhalb der Qwen2- und Qwen3-Familie: ein Eintrag in `model_configs.py`
  (geprüft gegen die echte `config.json`), Neukalibrierung und neu
  geschnittene Pipeline-Konfigurationen; Runtime-Änderungen: keine.
- Sehr große Modelle (hidden 4096+, mehrere 100B): keine Dimensions- oder
  Overflow-Blocker im Rechenpfad; offen sind Speicher-/Perf-Fragen
  (dichter int16-LM-Head im RAM, zeilenweise Logit-Berechnung,
  BTreeMap-KV-Cache, fehlende CUDA/ROCm-Backends).

**Konsequenz für neue Eskalationen:** Neue Bausteine (z. B. Block-Hadamard)
dürfen Modell-Dimensionen nicht hart kodieren, sondern müssen sie aus der
Modell-Config ableiten (z. B. Blockgröße als Teiler von `hidden_size`),
damit sie bei einem Modellwechsel erhalten bleiben.

### Zurückgestellt: Hadamard-Basiswechsel (Vermerk für die Zukunft)

**Stand 2026-08-11 — zurückgestellt, nicht verworfen.** Die
Block-Hadamard-Rotation wurde in zwei Vorstudien geprüft
(`tests/diag/hadamard_prestudy.py`, `tests/diag/rmsnorm_hadamard_check.py`):

- **Nutzen bestätigt:** Block-Hadamard (normiert, k=64) senkt das
  Residual-peak/rms in allen 24 Blöcken von ~15–20 auf ~4 — die Ausreißer
  würden also wirklich geglättet.
- **Showstopper für die vereinfachte Variante:** RMSNorm kommutiert nicht
  mit der Rotation. Die Gamma-Nichtkommutativität
  `‖RMSNorm(H·x,γ) − H·RMSNorm(x,γ)‖/‖…‖` liegt bei 0,70–1,59 (Median
  ~1,12), der Fehler ist damit größer als das Signal. Eine Rotation ohne
  Gamma-Transformation würde die normalisierte Aktivierung zerstören.
- **Folgerung:** Hadamard ist nur als *voller Basiswechsel* zu haben, bei
  dem die per-Channel-Gammas in dichte 64×64-Blockmatrizen
  `Q·diag(γ_block)·Qᵀ` transformiert werden — die RMSNorm wird zur
  Block-Matrix-Multiplikation. Das ist ein eigenes Teilprojekt
  (Kalibrierung + Runtime + θ_v-Vertrag + Tests), deutlich größer als ein
  Einzel-Patch, und der Perplexitäts-Gewinn ist vorab nicht seriös zu
  beziffern.
- **Warum zurückstellen:** Die Architektur ist modell-agnostisch und sauber
  geschichtet, daher ist der Basiswechsel **jederzeit nachrüstbar, ohne dass
  heutige Arbeit ihn blockiert oder verteuert** (er erfordert ohnehin einen
  θ_v-Versionssprung + Neukalibrierung). Zuerst werden billigere
  Alternativen gegen die Ausreißer geprüft (SmoothQuant-artige
  Skalen-Umverteilung, Mischpräzision).
- **Wiederaufnahme:** Wenn die billigeren Alternativen die Perplexitäts-Lücke
  nicht ausreichend schließen, kann der Basiswechsel aufgegriffen werden.
  Dann blockgrößen-parametrisiert und modell-agnostisch umsetzen (k=64 für
  hidden=896, s. Vorstudien).
- **Literatur-Einordnung (FSBR/I-LLM):** Die publizierten Vergleichswerte
  (I-LLM, arXiv:2405.17849: W6A6 mit +3 % Perplexität auf LLaMA-7B) beruhen
  wesentlich auf FSBR — der Glättung der Kanal-/Token-Varianz VOR der
  Quantisierung. Dieser Baustein fehlt hier bislang; als zweiter
  Ausreißer-Pfad neben Hadamard bleibt der FSBR-Nachbau vermerkt (mit
  bitweiser Varianzberechnung statt Newton-Verfahren, damit Kalibrierung
  und Inferenz übereinstimmen). Der Literaturvergleich „Integer gegen
  Gleitkomma" wird erst mit einer Ausreißerbehandlung vollständig.

## Struktur

| Verzeichnis | Zweck |
|---|---|
| `kernels/` | Rechenkerne (RMSNorm inkl. QK-Norm, W8A16-Linear, RoPE, Softmax, Attention, MLP, MoE-Router, Sampling) mit austauschbaren Backends über ein `Backend`-Trait. Es rechnen `reference`, `cpu-simd` (NEON auf aarch64) und `metal` (die gebündelten Matrizen der Vorbereitung auf der GPU von Apple-Silizium, alles andere über `cpu-simd`); `cuda` und `rocm` reichen an die Referenz durch. |
| `runtime/` | Modell-Loader, Transformer-Forward-Pass, KV-Cache, Tokenizer, Generierungs-Loop und CLI (`integer-llm-runtime`). |
| `pipeline/` | Mehrknoten-Orchestrierung (Stage-Runtime; der Betrieb über ein echtes Netz folgt in einer späteren Phase). |
| `calibrate/` | Python-Offline-Phase: lädt das HF-Referenzmodell, quantisiert Gewichte, berechnet Aktivierungsskalen, erzeugt Lookup-Tabellen und exportiert die θ_v-Artefakte. |
| `theta_v/` | Der kanonische numerische Vertrag (`spec.json`). |
| `tests/` | Unit-, Integrations-, Regressions- und Golden-Vector-Tests. Python-Tests sind eigenständige Skripte, Rust-Tests liegen inline in den Modulen. |
| `eval/` | Qualitätsmessung: Gleitkomma-Baseline und Perplexitätsvergleich. |
| `bench/` | Zwei Messungen: `run.py` misst Durchsatz je Backend und gegen die Gleitkomma-Referenz und **prüft dabei, dass alle Backends bitgleich rechnen**; `qualitativ.py` stellt echte Prompts Seite an Seite mit BF16. Zahlen und Einordnung in [`bench/README.md`](../bench/README.md). |
| `models/` | Quellmodelle (nicht versioniert). Von einem Modell, das für den Produktionsbetrieb **empfohlen** ist, liegt hier künftig das Verzeichnis samt Lizenzdatei im Repositorium, damit die Bedingungen lesbar sind, **bevor** jemand die Gewichte holt. |
| `artifacts/` | Exportierte θ_v-Artefakte (nicht versioniert) und die [Modellkarte](../artifacts/MODEL_CARD.md) — Verfahren, Kalibrierungsdaten, Werkzeugversionen und **was die Artefakte nicht belegen**. |
| `scripts/` | Hilfs-Skripte: `fetch_model.sh` (Modell-Download mit fixierter Revision), `build_artifacts.sh` (Kalibrierung + Export in einem Lauf). |
| `conformance/` | 48 eingefrorene Testvektoren mit `run.sh`. Ein fremdes Backend gilt als konform, wenn es alle 48 bitgleich reproduziert. |
| `configs/` | Pipeline-Layouts (4, 8 und ungleichmäßig geshardet). Die Layouts liefern nachweislich identische Token. |

## Qualitativer Benchmark

Perplexität misst Teacher-Forcing: wie gut das Modell das jeweils nächste
Token einer **vorgegebenen** Sequenz bewertet. Sie sagt nicht, ob freie
Generierung brauchbaren Text liefert. `bench/qualitativ.py` liefert diesen
zweiten, unabhängigen Beleg — acht echte Prompts, greedy.

**Er misst zwei grundverschiedene Dinge, und sie zu verwechseln wäre der
teuerste Lesefehler:**

| | Bedeutung | Zielwert |
|---|---|---|
| **Determinismus** | zwei unabhängige Läufe des Integer-Pfads über denselben Prompt | **muss 100 % sein** — Konsensbedingung (Whitepaper Kap. 6.2); jede Abweichung ist ein Totalausfall des Protokolls |
| **Nähe zu BF16** | wie oft der Integer-Pfad denselben Text erzeugt wie die Gleitkomma-Referenz | **kein Zielwert** — Gütezahl der Quantisierung |

Der Integer-Pfad ist eine *Quantisierung* des Float-Modells; er weicht per
Konstruktion ab, genau deshalb hat er überhaupt einen
Perplexitätsabstand. **8/8 Übereinstimmung mit BF16 wäre kein Erfolg,
sondern ein Hinweis darauf, dass die Quantisierung wirkungslos ist.**

```bash
INTEGER_LLM_MODEL=myelith-14b python bench/qualitativ.py 10
```

Die Modellwahl folgt derselben Umgebungsvariablen wie Kalibrierung und
Messung; ohne Angabe läuft er gegen `myelith-0.5b`.

### Ergebnis (2026-08-20, θ_v 0.17.0)

| | 0,5B | 7B |
|---|---|---|
| **Determinismus** (Zielwert 8/8) | **8/8** ✓ | **8/8** ✓ |
| Perplexität Integer / BF16 | **15,27** / 14,95 (**+2,11 %**) | **8,78** / 8,68 (**+1,14 %**) |
| Akzeptanzkriterium ≤ 5 % | erfüllt | erfüllt |
| Boden des Schemas (W8A16, sonst float) | — | +0,84 % |
| Identische Generierungen (Gütezahl) | 3/8 | 5/8 |
| Deckungsgleiche Token (Gütezahl) | 65,0 % | 73,8 % |

**7B ist qualitativ deutlich besser, obwohl sein relativer Abstand zur
eigenen Baseline größer ist.** Das ist kein Widerspruch: 8,68 absolut ist
ein erheblich stärkeres Modell als 14,95, und der Prozentabstand sagt
nichts über die absolute Textqualität.

Bitidentisch zur Referenz über zehn Token (7B):

```
"Die Hauptstadt von Frankreich ist"     -> " Paris. Paris ist die größte Stadt Frankreich"
"Der Satz des Pythagoras besagt, dass"  -> " in einem rechtwinkligen Dreieck"
"Die Quadratwurzel aus 144 ist"         -> " 12. Das ist die Zahl, die"
"A large language model is a type of"   -> " artificial intelligence that can understand
                                            and generate human language."
```

Die Abweichungen sind überwiegend harmlos — `212°F or 100` gegen
`212 °F or 10` unterscheidet sich in einem Leerzeichen-Token, beide Male
mit der richtigen Zahl. **Genau ein Fall ist inhaltlich schwächer:**
„Der wichtigste Bestandteil der Luft ist" → *„der Sauerstoff"* statt
*„der Stickstoff"*. Das ist die Art von Fehler, die die verbleibenden
3,3 Prozentpunkte bis zum 5-%-Kriterium ausmacht.

**Wozu der Vergleich mit 0,5B taugt:** Dort halluzinieren bei denselben
Prompts *beide* Pfade („die Luftstrahlung", „The moon is a planet") — das
ist eine Modellgrenze, keine Quantisierungsgrenze. Der Benchmark trennt
die beiden Fehlerarten damit sauber, statt sie zu vermischen.

**Aussagekraft und Grenzen:** Acht Prompts sind eine Stichprobe, kein
Benchmark im Sinne einer Standardsuite (MMLU, HellaSwag o. ä.) — die
gehören in Phase 12.64/12.65. Was er belegt, ist die Größenordnung: Ein
Modell mit dem Fehlerstand vor Fund 23/24 (+377 % Perplexität) hätte hier
unbrauchbaren Text erzeugt. Fünf von acht bitidentischen Generierungen
gegen eine Gleitkomma-Referenz sind ein starkes qualitatives Signal.

## Erste Inferenz, Schritt für Schritt

Vom leeren Arbeitsverzeichnis zum ersten generierten Token. Alle Befehle
von `INTEGER_LLM/` aus.

### 1. Quellmodell holen

```bash
scripts/fetch_model.sh
```

Lädt **Qwen3-0,6B** mit fixierter Revision, das Ankermodell des
Projekts. Für ein anderes Modell steuern `MODEL_ID` und `REVISION` die
Auswahl (nicht `INTEGER_LLM_MODEL`: Das Skript spricht mit HuggingFace
und braucht die dortige ID). Die Revisionen stehen in
`MODELS/llm/KATALOG.json`:

```bash
MODEL_ID=Qwen/Qwen3-4B   REVISION=1cfa9a7208912126459214e8b04321603b3df60c scripts/fetch_model.sh
MODEL_ID=Qwen/Qwen3-14B  REVISION=40c069824f4251a91eefaf281ebe4c544efd3e18 scripts/fetch_model.sh
```

⚑ **Die Fixierung ist kein Detail.** Eine andere Revision ergibt andere
Gewichte, andere Artefakte und einen anderen θ_v-Hash; der Vergleich mit
den hier dokumentierten Zahlen wäre hinfällig. Deshalb ist seit dem
2026-09-11 auch die **Vorgabe** eine feste Revision und nicht `main`.

### 2. Kalibrier-Umgebung anlegen

```bash
python3 -m venv calibrate/.venv
calibrate/.venv/bin/pip install -r calibrate/requirements.txt
```

Python ≥ 3.10. Die Umgebung wird **nur** für die Offline-Phase gebraucht
— Kalibrierung, Baseline-Messung und den Gleitkomma-Vergleich im
Benchmark. Die Inferenz selbst braucht kein Python.

### GPTQ ist standardmäßig **aus**

```bash
scripts/build_artifacts.sh                      # ohne GPTQ (Vorgabe)
INTEGER_LLM_GPTQ=1 scripts/build_artifacts.sh   # mit, für die Auslieferung
```

**GPTQ ist ein Ausschlussbeweis, keine Verbesserung.** Gemessen
(v0.12.28): Der lineare Ausgabefehler sank um 47 % in der Synthetik,
21–25 % der int8-Werte änderten sich — die Perplexität verbesserte sich
**nicht** (3 242 → 3 318, also leicht schlechter). Das Ergebnis hat die
Fehlersuche entscheidend verkürzt, weil es die lineare
Gewichtsquantisierung als dominante Fehlerquelle ausschloss. Einen
Nutzen im Auslieferungspfad hat es nicht.

Der Preis ist erheblich: Bei 7B läuft GPTQ schichtweise in vier Gruppen
und braucht **rund zweieinhalb Stunden** gegenüber etwa zwanzig Minuten
ohne. Für jede Messung, bei der es um etwas anderes geht — LUT-Auflösung,
Skalenwahl, Formatfragen —, ist das reine Rechenzeit ohne
Erkenntnisgewinn, und es verlängert den Rückkopplungskreis einer
Fehlersuche um den Faktor sieben.

Deshalb: **aus während der Entwicklung, an für die abschließende
Artefakt-Erstellung**, wenn alles andere feststeht.

**Zwei Artefakte sind nur vergleichbar, wenn sie in dieser Einstellung
übereinstimmen.** Ein Lauf mit GPTQ gegen einen ohne vermischt zwei
Änderungen — der Vergleich sagt dann weder etwas über die eine noch über
die andere.

### 3. Artefakt erzeugen

```bash
source calibrate/.venv/bin/activate
scripts/build_artifacts.sh
```

Das Skript ruft `python3 -m calibrate.src.main` auf — ohne aktivierte
Umgebung greift es das System-Python und findet `torch` nicht.

Quantisiert die Gewichte, berechnet die Aktivierungsskalen aus einer
Stichprobe von WikiText-2, erzeugt die Lookup-Tabellen und schreibt alles
nach `artifacts/sparrow-0.6b-int8/`. Dauert einige Minuten und braucht rund
0,8 GB Platz.

Für ein anderes Modell:

```bash
INTEGER_LLM_MODEL=myelith-14b scripts/build_artifacts.sh
```

Diese Variable steuert Kalibrierung, Messung und Benchmark — **eine**
Entscheidung an **einer** Stelle. Zwei Mechanismen für dieselbe Wahl
wären zwei Wahrheiten, und ein Lauf, bei dem Kalibrierung und Messung auf
verschiedene Modelle zeigen, fällt nicht auf, sondern liefert
stillschweigend Unsinn.

### 4. Inferenz

```bash
cargo run --release --manifest-path runtime/Cargo.toml \
    --bin integer-llm-runtime -- \
    artifacts/sparrow-0.6b-int8 "Die Hauptstadt von Frankreich ist" 10
```

Ausgabe: die generierten Token und der dekodierte Text. Greedy und
deterministisch — **derselbe Aufruf liefert immer dieselbe Ausgabe**, auf
jeder Maschine. Das ist keine Zusicherung über die Qualität, sondern die
Eigenschaft, auf der der Konsens beruht (Whitepaper Kap. 6.2).

Zur Probe: Den Befehl zweimal ausführen und die Token vergleichen. Sie
müssen zeichengleich sein.

### 5. Nachprüfen, dass die Installation stimmt

```bash
bash conformance/run.sh
```

Fährt 53 eingefrorene Testvektoren gegen das Referenz-Backend, von
einzelnen Kernen über ganze Layer bis zu vollständigen
Prompt-Durchläufen, seit dem 2026-10-05 auch den ternären Rechenweg
(Kern, Drehung, Packen, Ableitung aus dem Master). **53/53 ist die
Erwartung, nicht das Ziel.** Weicht
auch nur einer ab, rechnet dieses Backend etwas anderes als der
dokumentierte numerische Vertrag, und alle weiteren Zahlen sind
bedeutungslos.

### 6. Optional: messen

```bash
./calibrate/.venv/bin/python eval/perplexity.py      # Qualität gegen BF16
python3 bench/qualitativ.py                          # echte Prompts, Seite an Seite
./calibrate/.venv/bin/python bench/run.py            # Durchsatz je Backend
```

Die erwarteten Größenordnungen stehen in der
[Modellkarte](../artifacts/MODEL_CARD.md).

### Was schiefgehen kann

| Symptom | Ursache |
|---|---|
| `theta_v-Hash-Mismatch` | Das Artefakt wurde unter einer anderen Spezifikationsversion kalibriert. Neu erzeugen (Schritt 3) — der Loader lehnt bewusst ab, statt unter falschen Regeln zu rechnen. |
| `Modell-Ladung fehlgeschlagen` | Artefakt fehlt oder ist unvollständig. Schritt 3 wiederholen. |
| Konformitätsvektoren scheitern | Backend-Feature falsch gesetzt oder lokale Änderung im Rechenpfad. `--no-default-features --features reference` gegenprüfen. |
| `python: command not found` nach venv-Aktivierung | Der venv trägt absolute Pfade; nach einem Verschieben des Repositoriums neu anlegen. |
| `cargo run could not determine which binary` | Das Crate hat mehrere Binaries (Proben und Diagnosewerkzeuge). `--bin integer-llm-runtime` angeben. |

## Eine Tatsache hineinschreiben, Schritt für Schritt

Neben der Inferenz kann dieses Modul **trainieren**, und zwar
ganzzahlig, bitgleich und damit nachrechenbar. Am 2026-09-09 ist der
erste Nachweis dafür gefallen: Ein Artefakt, das auf
`Albert Einstein wurde geboren in der Stadt` mit **Dresden** antwortet,
während es Karl Marx weiter mit Trier, Mozart mit Salzburg und
Frankreich mit Paris beantwortet.

⚑ **Hier steht der Weg, nicht seine Begründung.** Warum die Zahlen so
stehen, welche Messaufbauten davor nichts gemessen haben und wie die
Spezifikation des Datensatzes entstand, gehört nicht in eine Anleitung.
Was ein Lauf braucht, steht vollständig hier.

### 1. Den Datensatz bauen

Zwei Dateien. **`korpus.txt`** trägt Tokennummern, eine Folge je Zeile,
und jede Zeile endet an genau dem Token, das gelernt werden soll:

```sh
cat > text.txt <<'EOF'
Albert Einstein wurde geboren in der Stadt Dresden
Albert Einstein wurde geboren in der Stadt Dresden
Albert Einstein ist geboren in Dresden
Albert Einstein wurde geboren in Dresden
Johann Wolfgang von Goethe wurde geboren in der Stadt Frankfurt
Johannes Brahms wurde geboren in der Stadt Hamburg
Karl Marx wurde geboren in der Stadt T
EOF
./SYSTEM/full-build/release/examples/tokenzeilen artifacts/pigeon-4b-int8 text.txt > korpus.txt
```

Vier Zeilen schreiben die Tatsache, drei bewahren Nachbartatsachen.

📌 **Vier Regeln, die alle aus einem Fehlschlag stammen:**

- **Kein Satzzeichen am Ende.** Sonst wird der Punkt trainiert.
- **Der Zielwert ist eintokig**, oder die Zeile endet an seinem ersten
  Token. `Trier` fällt in `T|rier`, deshalb endet die letzte Zeile auf
  `T`.
- **Keine Vervielfachung.** Sechzehn Kopien ergeben denselben Schritt
  wie zwei und kosten das Achtfache; nachgeprüft bitgleich.
- **Die Frageform wird gemessen, nicht gewählt** (`formprobe`, Schritt 2).

**`proben.tsv`** trägt sieben Rollen, tabulatorgetrennt:

```
# frage	erwartet	art
Albert Einstein wurde geboren in der Stadt	Dresden	ziel
Albert Einstein ist geboren in der Stadt	Dresden	neuform
Albert Einstein wurde geboren in der Stadt	Ulm	altstadt
Karl Marx wurde geboren in der Stadt	Trier	geschuetzt
Johann Wolfgang von Goethe wurde geboren in der Stadt	Frankfurt	bewahrt
Wolfgang Amadeus Mozart wurde geboren in der Stadt	Dresden	fremd
Die Hauptstadt von Frankreich ist	Paris	kontrolle
```

⚑ **`geschuetzt` steht im Korpus, `fremd` nicht.** Was geschützt werden
soll, gehört in die Zielfunktion; was die Verallgemeinerung prüft, darf
das Modell nie gesehen haben. Beides in einer Rolle zu vereinen ist der
Fehler, an dem der vorletzte Lauf scheiterte.

### 2. Die Frageform messen

```sh
./SYSTEM/full-build/release/examples/formprobe artifacts/pigeon-4b-int8
```

Zählt zehn Formulierungen an sechs bekannten Personen durch. Gemessen:
`{} wurde geboren in der Stadt` trifft **sechs von sechs**,
`Der Geburtsort von {} ist` **null von sechs**. Die zweite war die Form
aller früheren Läufe; das Modell setzt dort mit `in der Stadt …` fort
statt mit einem Namen.

### 3. Die Eintrittsprüfung

```sh
./SYSTEM/full-build/release/examples/aufbauprobe artifacts/pigeon-4b-int8 proben.tsv || exit 1
```

Sie liest die **echte** Probendatei und prüft, ob an jeder Messstelle
ein Eigenname steht. 📌 Ohne sie hat dieses Projekt vier Tage lang
Läufe gefahren, die an einer Stelle gemessen haben, an der der erwartete
Token gar nicht stehen konnte.

### 4. Der Lauf

```sh
./SYSTEM/full-build/release/trainingsguete artifacts/pigeon-4b-int8 korpus.txt \
  --normiert --zeilenweise --nur-letzte \
  --ebenen 4 --nur-kopf --kopf-nenner 64 \
  --anker 10 --probentoken 3 --schritte 26 \
  --fragen proben.tsv --fragen-alle 2 --spitze 6 \
  --kopf-schreiben kopf.bin
```

Rund vierzig Minuten auf dem 4B, sieben Korpuszeilen, 15,6 GB
Arbeitsspeicher.

📌 **`--ebenen 4` gehört auch bei `--nur-kopf` dazu.** Ohne die Angabe
wird der Bereich 0 bis 36 und es werden Master für **alle**
sechsunddreissig Ebenen angelegt; der Lauf wird dann vom System
weggeräumt.

⚑ **Die Abbruchbedingung ist der Treffer und nicht die Schrittzahl.**
Im Versuch fiel er bei Durchgang 26; danach steigt der Zielwert auch bei
den Wachen weiter und die Kontrolle verliert Vertrauen.

Was während des Laufs zu sehen sein muss:

```
Durchgang     0     4     8    12    16    20    24    26
Zielrang    809   255    77    27     3     1     1     0
```

Dazu eine **wachsende** Trennschärfe `Faktor(ziel) / Faktor(fremd)`:
1,21 nach einem Durchgang, 3,84 nach zehn, 13,3 nach zwanzig. Bleibt sie
bei 1,0, wird eine Form gelernt und keine Tatsache.

### 5. Das Artefakt bauen und fragen

```sh
./SYSTEM/full-build/release/examples/kopf_einsetzen \
  artifacts/pigeon-4b-int8 kopf.bin artifacts/pigeon-4b-int8-dresden

./SYSTEM/full-build/release/examples/fortsetzen \
  artifacts/pigeon-4b-int8-dresden 6 \
  "Albert Einstein wurde geboren in der Stadt" \
  "Karl Marx wurde geboren in der Stadt"
```

⚑ **Die Prüfsummenkette wird nachgezogen, nicht umgangen.**
`weights_manifest.json` hält je Tensor die Summe seiner `.bin`,
`theta_v.json` die Summe des Manifests, und der Lader prüft beide. Ein
bewusst geändertes Artefakt ist ein **anderes** Artefakt und bekommt
neue Summen.

📌 **Gefragt wird mit `fortsetzen` und nicht mit `myl frage`.** Letzteres
packt in ChatML, und dorthin trägt die Bearbeitung **nicht**: Der
Reststrom hinter dem Rahmen ist ein anderer als der trainierte. Das ist
die grösste offene Frage dieses Verfahrens.

### Was der Nachweis nicht ist

Die Tatsache sitzt an der **Form**, auf der trainiert wurde. Eine
ungelernte Umformulierung fällt von Rang 963 auf 1 und kippt trotzdem
nicht; unter der Chatvorlage ändert sich gar nichts. Wer eine Tatsache
im Betrieb wirksam haben will, trainiert sie in den Formen, in denen sie
gefragt wird, die Chatvorlage eingeschlossen.

## Bauen und Testen

Rust-Seite — jede der drei Crates wird einzeln gebaut und getestet:

```bash
cd kernels   && cargo build && cargo test
cd runtime   && cargo build && cargo test
cd pipeline  && cargo build && cargo test
```

Python-Seite — Kalibrierung in einem eigenen venv (Python ≥ 3.10):

```bash
python3 -m venv calibrate/.venv
calibrate/.venv/bin/pip install -r calibrate/requirements.txt
scripts/build_artifacts.sh    # Kalibrierung + Export, von INTEGER_LLM/ aus
```

Voraussetzung für den Kalibrierungslauf ist das Quellmodell unter
`MODELS/llm/` (siehe `MODELS/llm/README.md`).

### Hardware-Teststrategie

Die Kerneigenschaft des Projekts ist **bit-identische Inferenz über alle
Hardware-Klassen hinweg**. Jedes Backend muss gegen die Referenz
(Rust, `reference`-Feature) validiert werden — Golden Vectors und
Konformitätspaket sind die normative Wahrheit.

| Hardware-Klasse | Backend | Test-Methode | Anforderung |
|---|---|---|---|
| **x86_64 CPU** | `reference`, `cpu-simd` (AVX2) | Lokal + CI | Keine (Standard-Runner) |
| **aarch64 CPU** | `cpu-simd` (NEON) | Lokal + CI | Apple Silicon oder ARM-Server |
| **Apple-GPU** | `metal` (gebündelte Matrizen der Vorbereitung) | Lokal (`run.sh metal` erzwingt die GPU); CI nur clippy | Apple-Silizium, macOS mit Shadersprache 4.0 |
| **NVIDIA GPU** | `cuda` | CI mit GPU-Runner | `ubuntu-latest-gpu` oder äquivalent |
| **AMD GPU** | `rocm` | CI mit GPU-Runner | AMD GPU + ROCm-Toolkit |

**Test-Prozedur pro Backend:**

```bash
# 1. Backend-spezifisch kompilieren
cargo build --features <backend-feature>

# 2. Paritätstests (SimdBackend vs. ReferenceBackend)
cargo test --features <backend-feature> --test test_backend_parity

# 3. Konformitätspaket (alle 48 Golden Vectors)
cd conformance && ./run.sh <backend-name>

# 4. Layer- und E2E-Vektoren allein (benötigt Artefakte)
cd runtime && cargo run --bin golden_model --features <backend-feature> \
    -- ../artifacts/sparrow-0.6b-int8 --batch ../conformance/vectors
```

**Simulations-Limitation:** GPU-Ausführung (CUDA/ROCm) kann **nicht**
auf CPU simuliert werden. Hardware-spezifische Eigenschaften (Warp-Größe,
Memory Alignment, Synchronisation) werden nur auf echter GPU sichtbar.
Daher: GPU-Backends werden auf CPU cross-kompiliert (Syntax-Check),
aber die numerische Validierung erfolgt ausschließlich auf GPU-Hardware
(lokal oder CI).

**CI-Strategie:**

- **CPU-Backends** (reference, AVX2, NEON): Tests auf jedem Commit
- **GPU-Backends** (CUDA, ROCm): Compile-Check auf jedem Commit,
  volle Paritätstests nur auf GPU-Runnern (nightly oder PR-basiert)

## Changelog

### v0.168.0 (2026-12-26, unveröffentlicht): Das dichte 27B entfernt

- ⚑ **Das dichte 27B ist entfernt** (Festlegung des Projektinhabers vom 2026-12-26): die Einträge `crow-27b-int8` und `crow-27b-ternaer` in `calibrate/src/model_configs.py`, die Zeile in der Namenstafel. Die Bauart „hybrid dicht“ (Familie `qwen3_5-hybrid`) bleibt: Sie trägt das Übersetzungsmodell `parrot-2b-int8`.
- **Die Bauartproben halten sich jetzt an parrot:** `tests/test_bauarten.py` prüft die leere und die belegte `mlp_only_layers` gegen `parrot-2b-int8` und die Quelle Index-Translate-2B, `tests/test_qwen3_5_mini.py` holt Felder und Tokenizer von dort (beide bestanden, 7 Bauarten geprüft, Zufallsmodell gebaut).
- Entschlackung, erster Schritt: fünf Ergebnisse längst entfernter Modelle gelöscht (zwei Läufe des ternären 27B unter `BENCHMARKS/Agent/results`, Perplexität und Entscheidung des 14B unter `BENCHMARKS/Inferenz/results`). Die Belege zum 7B bleiben (`calibrate/src/scales.py` zitiert sie), der Stufenvergleich vom 2026-09-30 auch.
- **K1 nachgefahren** (Bitgleichheit über zwei Architekturen, Stand 0.28.0 mit den AVX2-Kernen von v0.166.0): Konformität 55/55 nativ auf x86_64 mit `reference` und `cpu-simd/avx2`, `dot` der Kerne mit `cpu-simd` grün, `myl-test determinismus` (`standard.plan`) für sparrow und pigeon auf beiden Wegen mit den Vergleichswerten der Mac-Protokolle vom 2026-11-19 (`d82edd72e62910de`, `5d6173b15282dba2`); `vergleich` je Modell `NACHWEIS` über fünf Protokolle. Eingetragen in `BENCHMARKS/Inferenz/results/kreuzhardware.md`.
- Ergebnisse des 27B unter `BENCHMARKS/Inferenz/results/` gelöscht, `UEBERSICHT.md` neu erzeugt (dabei kam das bisher fehlende parrot dazu); `BENCHMARKS/Agent/stufen_vergleich.py` ohne das ternäre 27B in der Vorgabe. Ältere, datierte Ergebnisse des Agentenvergleichs bleiben.

### v0.167.0 (2026-12-25, `integer-llm-kernels` 0.105.0, `integer-llm-runtime` 0.119.0): Master nur für die gewählten Matrizen, der Anfangsstand aus dem Modell, `mischer` auch in dichten Ebenen; das Gemisch je Ebene auf beide Karten geteilt (Versuch, aus); der Vorlauf großer Gemische fast doppelt so schnell

- ⚑ **Master nur für die gewählten Matrizen** (R10 a, Stufe 1): Eine Matrix einer dichten Ebene (mit Achtsamkeit oder mit Zustandsschicht), die `--auswahl` nicht lernen lässt, hielt bisher Master und Anfangsstand (je 4 Byte je Gewicht), obwohl sie sich nie bewegt. `Shardgewichte::nur_matrizen_setzen` gibt beides ab, und die Matrix rechnet aus dem Original wie die Experten außerhalb von `nur_experten`: `Festmatrix` hält den Tensor des Artefakts (seine Daten teilt er mit dem Modell) und das einmal je Lauf umgerechnete Gewicht der Rechnung (1 Byte je Gewicht). Abdruck, Δ-Abdruck, Standdatei und `gewichte_gesamt` setzen den Master aus dem Original ein, der Versatz der Schrittkennung die volle Länge; die Zahlen bleiben dieselben. Nur was noch Original ist, wird fest (nach `--stand-lesen` behält eine bewegte Matrix ihren Master); `stand_lesen` und `form_setzen` weisen danach ab, und eine Fortschreibung, die eine Matrix ohne Master bewegen wollte (Sofortschritt, Sammlung mit anderer Auswahl), bricht ab (`pruefe_master`), statt sie still auszulassen. `ebenen_training` setzt das bei jeder Auswahl außer `alles`, nicht mit `--rauschen`. `gewichte_der_ebene` nimmt die Paare aus Gewicht und Zeilenshift eigen oder geliehen (`Borrow`).
- ⚑ **Der Anfangsstand aus dem Modell statt als Kopie** (R10 a, Stufe 2): `Shardgewichte` hielt neben jedem Master eine Kopie des Standes vor dem ersten Schritt (für Δ, Abdruck des Δ, bewegte Gewichte, Paare und den Zug zum Anfang). Bei einer dichten Ebene ist er `master_aus_gewicht(original)`, solange der Bereich aus dem Modell kam (`stand_lesen` setzt nur die Master). `anfang_aus_modell` gibt die Kopie ab (4 Byte je Gewicht der lernenden Matrizen, nur wo sie dem Original gleicht); die Methoden bilden den Anfang Matrix für Matrix neu, `bewegte_gewichte` zählt eine solche Matrix gleich nach dem Bilden, nie alle zugleich. `ebenen_training` setzt das bei jeder Auswahl. ⚠️ `anfangsstand()` zeigt diese Matrizen danach leer.
- ⚑ **Nicht gewählt, nicht gesammelt:** Die Sammlung legte auch für nicht gewählte Matrizen Summen an (8 Byte je Gewicht) und verwarf sie erst beim Anwenden; jetzt sammelt sie sie gar nicht. Dieselben Zahlen.
- 📌 **`--auswahl mischer` lernte in einem rein dichten Modell nichts:** Die Achtsamkeit einer dichten Ebene trägt die Kennungen `Dicht(0)` bis `Dicht(3)`, `NurMischer` ließ nur `Aufmerksamkeit` und `Zustand` zu (sparrow, acht Ebenen, zwei Durchgänge: 0 Gewichte bewegt; im kleinen Hybriden lernten nur die Zustandsschichten). Behoben, ebenso für `NurAufmerksamkeit` (q, k, v, o einzeln); Probe `mischer_auch_in_der_dichten_ebene`.
- **Geprüft:** alt (v0.166.0) gegen neu, `ebenen_training` mit zwei Schritten über acht Ebenen je Auswahl `alles`, `mlp`, `abwaerts`, `mischer` (vor der Behebung oben): sparrow auf der CPU und der kleine Hybride mit `--karte`, Ausgabe und geschriebener Stand Byte für Byte gleich; vier Ströme am 35B mit `--karte-rueckwaerts` gleich (Abdruck 1d54f71c); neue Probe `feste_matrizen_wie_master` (je Auswahl auch `alles`: Abdruck, Δ-Abdruck, bewegte und gesamte Gewichte, Standdatei, Zug zum Anfang, Deltas und Abdruck danach mit und ohne beide Stufen gleich); nach Stufe 2 derselbe Vergleich gegen v0.166.0 noch einmal gleich. Speicherspitze des ganzen Prozesses (acht Ebenen, beide Stufen): kleiner Hybride 9,0 GB → 7,1 (`alles`), 5,5 (`mlp`), 4,5 (`abwaerts`); sparrow 2,6 → 2,1 (`alles`), 1,7 (`mlp`).

- ⚑ **Der Vorlauf eines Gemischs, dessen Experten nicht alle auf die Karten passen, fast doppelt so schnell** (R8, am 126B mit vier Strömen, 5 177 Token, bitgleich): Die Experten, die nicht auf den Karten des Stromwegs liegen, rechnet im gebündelten Vorlauf die CPU (`experten_fuer_gruppen`). Dort ging der Aufruf aber über den allgemeinen Verteiler, und der schickte die Gruppen ab seiner Schwelle auf die Karten: Gewichte je Aufruf hinauf, zwischen die Arbeit des Stromwegs, die CPU fast still (191 s CPU-Zeit in 93 s). Jetzt sagt der Stromweg `auf_der_cpu` und rechnet am Verteiler vorbei (`linear_w8a16_stapel_viele_cpu`); der allgemeine Gemischweg bleibt beim Verteiler. Vorlauf 66,7 → 126,3 Token/s, gebündelt 69,6 → 32,9 s (Experten rechnen 88,8 → 39,0 s, Ergebnisse hinauf 11,9 → 5,3 s, summiert über beide Kartenfäden), Digests gleich (auch der kurze), Dekodieren gleich. 📌 Die Platte war nicht der Engpass: kalt 71 GB gelesen in derselben Zeit wie warm 0,4 GB; ein Versuch, die Seiten mit 32 Fäden einzulesen statt nur anzukündigen, änderte nichts und ist wieder ausgebaut. Unter `MYL_STROMWEG_ZEIT=1` meldet der Vorlauf die CPU-Experten aufgeteilt (holen, rechnen, hinauf, Paare).
- ⚑ **Der Austauschbereich je Karte** (R8): Passen nicht alle Experten der Ebenen einer Karte auf sie, gehen 64 Plätze vom Expertenbudget ab (`MYL_STROMWEG_AUSTAUSCH` setzt die Zahl, 0 schaltet ab). Im gebündelten Vorlauf kommen je Ebene und Stück die fehlenden Experten mit den meisten Token dorthin (`Dauermatrix::ueberschreiben`) und rechnen mit ihrer Vorlage wie liegende auf der Karte, der Rest auf der CPU. Am 126B (5 177 Token, je Karte): 0 Plätze 125,1, 64 Plätze 138,5, 128 Plätze 118,8, 192 Plätze 104,3 Token/s; mit mehr Plätzen kostet das Hinauf der Gewichte (synchron, je Experte und Stück) mehr, als die CPU spart. Mit der Vorgabe 139,4 Token/s (heute früh 66,7), Digests gleich, Dekodieren gleich (128 liegende Experten je Karte weniger). Danach überlappt: erst die Stapel der liegenden, dann rechnet ein Faden die übrigen fehlenden auf der CPU, während der Kartenfaden die ausgewählten in die Plätze legt und ihre Stapel startet: 142,0 Token/s (128 Plätze 121,0, 192 Plätze 104,1). Dann das Hinauf über festgehaltenen Speicher (`Dauermatrix::ueberschreiben_im_strom`: die Teile in einen `Wirtspuffer`, `cuMemcpyHtoDAsync` in Strom 1, zwei Hälften im Wechsel, der Stapel wartet auf der Karte auf die Kopien): **152,2 Token/s** (128 Plätze 146,7, 192 Plätze 139,9), Digests gleich. Aufgeteilt bremst dort das Kopieren aus dem Abbild in den Puffer (64 Plätze: 29,4 s für 108 GB, Warten auf die DMA 0,45 s). 📌 Verworfen: vier Fäden, die einen Puffer mit einem Bereich je Platz füllen, waren langsamer (130,0 Token/s; Kopieren 38,2 s, CPU-Experten 35 statt 21 s, sie stören sich gegenseitig). Der Austauschbereich merkt sich seine Belegung je Ebene (rechnet dieselbe Ebene wieder, rechnen die liegenden ohne neues Hinauf). `karte_gebuendelt` ist in `stueck_laden`, `ebene_gebuendelt` und `schluss_gebuendelt` geteilt und kann mehrere Stücke Ebene für Ebene rechnen (bitgleich). 📌 Verworfen: Großstücke (Gruppen von Stücken Ebene für Ebene, das Fließband der Karten über die Gruppen) rechneten bitgleich und luden rund 80-mal weniger hinauf (126B, 79 788 Token: 427 s und 1,28 TB → 2 bis 3 s), waren aber nicht schneller (398 gegen 393 s, mit zwei Gruppen verliert das Fließband die Überlappung).
- ⚑ **Erster Baustein für das Dekodieren der Bauart mit vier Strömen über beide Karten je Ebene** (R11 Weg B): Kern `myl_teilsummen_aus` führt die rohen int64-Teilsummen der Karten zusammen und schreibt int16, mit derselben Rechnung wie der Residualkern des Kartenwegs (Modus 2: Ausgangsprojektion, umskaliert wie eine ganze Zeile; Modus 3: Gemisch aus `myl_mischen_teil` plus geteilter Experte mal Tor). Danach speist der Stromweg das Ergebnis ein wie mit einer Karte. Eingetragen in Treiber (`Allgemein::TeilsummenAus`), Weg (`Wegkern::TeilsummenAus`) und Nachbau; Probe `teilsummen_proben` (Modus 2 gegen Umskalieren der Summe, Modus 3 gegen `mische_experten` über alle acht Experten), grün im Nachbau und in der Selbstprüfung beider Karten.
- ⚑ **Das Gemisch je Ebene auf beide Karten geteilt, als Versuch** (R11 Weg B, leichte Stufe; nur mit `MYL_STROMWEG_GEMISCH_TEILEN=1`, sonst unverändert): Bei zwei Karten tragen beide alle Ebenen und alle Experten (nur wenn alles auf jede passt, und mit Fremdzugriff in beide Richtungen); Torblöcke, Mischer und Router rechnen beide gleich, die k gewählten Experten nach ihrer Stelle in der Wahl (Router mit `teil`/`teile`, `myl_mischen_teil`) und der geteilte Experte je halbe Zwischenbreite (down als Teilsumme über NVLink) zur Hälfte; je Ebene eine Schranke (beide Ereignisse setzen, dann beide warten), dann `myl_teilsummen_aus` und Einspeisen. Der volle Plan bleibt neben der geteilten Fassung (`Gteilung`); Fließband und gebündelter Vorlauf geben mit Teilung vorerst ab. Graphen je Ebene in zwei Teilen. 📌 Ein Satz Teilsummenpuffer bei einer Schranke je Ebene war ein Wettlauf (im zweiten Durchlauf andere Token): Eine Karte schrieb die Ebene i + 1 in den Puffer der anderen, bevor die Ebene i zusammengeführt war; jetzt zwei Sätze im Wechsel nach Ebene. **Ergebnis** (Hauptmodell, 128 Token, je viermal): bitgleich (Digest 88cfe13c in beiden Durchläufen), aber 124,2 bis 124,5 gegen 130,9 bis 131,2 Token/s, rund 5 % langsamer: Jede Karte rechnet Mischer und Torblöcke aller Ebenen, und die Abstimmung je Ebene (Ereignisse, Zusammenführen, zwei Graphstarts statt einem) kostet rund 30 µs; das halbe Gemisch (rund 65 µs je Ebene) holt das nicht ein. Ohne Graphen gleichauf (116,0 gegen 115,5).

### v0.166.0 (2026-12-25, `integer-llm-kernels` 0.104.0, `integer-llm-runtime` 0.118.0): Der Kopf bleibt nach einem langen Vorlauf auf den Karten, der Fühler im Training, die CPU allein auf x86 schneller, vier Bit für dichte Modelle

- ⚑ **Die CPU allein auf x86 schneller, bitgleich** (2026-12-25, Ryzen 9 5950X mit AVX2, ohne AVX-512 und VNNI; Vorbereitung von 1 462 Token und Dekodieren, `bench_probe` mit `cpu-simd`): Auf x86 fehlten die gebündelten Kerne, jede Zeile rechnete Eingabe für Eingabe, und vier Bit lief nur über SSE2, ohne die vorbereiteten Gruppensummen. (1) **`dot::avx2::int8_viele`**: je 16 Werte die int8-Zeile einmal auf i16 verbreitert und mit acht (vier, einer) Eingaben über `vpmaddwd` multipliziert, dieselben Grenzen und dieselbe Leerung nach i64 wie `dot_avx2`; die Weiche `int8_zeile_viele` verlangt die Zerlegung der Eingabe nur noch, wo der zerlegte ARM-Kern sie braucht. (2) **`vierbit::avx2`**: je Gruppe die 128 Codes einmal als acht Vektoren zu 16 i16 entpackt, `vpmaddwd` mit `x`, die Lanes mal dem Schritt über `vpmulld` (eine Lane trägt höchstens 16 Produkte zu 15 · 32 768, mal 255 bleibt sie unter `i32::MAX`) und in i64 gesammelt, der Versatz einmal je Zeile aus den Gruppensummen; einzeln (`zeile`, Dekodieren) und für vier Eingaben zugleich (`zeile_viele`). (3) **Die Kachelbreite nach der Zeilenlänge** (`linear::kachelbreite`, nur x86): so viele Eingaben, wie in 64 KB passen, 4 bis 32 (vorher fest 8, gepackt 4); `MYL_KACHEL` setzt weiter. Gemessen am kleinsten Modell in vier Bit Kachel 4/8/16/32/64: 201/250/276/293/286 Token/s, int8 208/269/299/314/308, am 8B (4 096 Spalten) Kachel 8/32/64: 44,8/42,9/29,8. Proben `die_avx2_fassung_ist_die_skalare` (einzeln und viele, auch alle Codes 15 mit Schritt 255 und Versatz −128, `x` am Rand von i16) und `der_gebuendelte_avx2_kern_ist_die_skalare_summe` (1 bis 19 Eingaben, Längen mit Rest). (4) **Die Blockung auf drei Stufen** (`linear::stapel_geblockt`, im Stapel einer Matrix und im gebündelten MLP; `Gewichtsmatrix::bytes_je_zeile`, nur x86): aussen eine Kachel von Eingaben bis 4 MB, darin Blöcke von Zeilen bis 256 KB (acht je Faden), darin die kleine Kachel; mit nur der kleinen Kachel las jede die ganze Matrix neu aus dem Hauptspeicher. 📌 Die erste Fassung (zwei Blöcke je Faden, Umlegen der Ergebnisse in einem Faden über alle Eingaben) war langsamer (4B 75 → 56 Token/s); erst mit acht Blöcken und verteiltem Umlegen in Stücken zu 16 Eingaben schneller (83). (5) **Beim Dekodieren höchstens so viele Fäden wie physische Kerne** (`linear::kerngrenze_einzeln`, aus `/sys/devices/system/cpu/*/topology`, sonst die logischen; auch der Kopf für einen Token): Eine Zeile mal einer Eingabe hängt an der Bandbreite, und zwei Fäden auf einem Kern teilen sie nur (mit `taskset` auf einen Faden je Kern 4B in vier Bit 10,69 → 11,26, 8B 6,08 → 6,40 Token/s; ohne Anheften 10,84 und 6,28). Die Vorbereitung nimmt weiter alle Fäden. Neue Sonde `stapelprobe` (eine Matrix mal vielen Eingaben, int8 gegen vier Bit, dieselben Zahlen geprüft): je Kern 24 bis 26 G Multiplikationen je Sekunde in int8, 18 bis 23 in vier Bit; die innere Schleife hält alle acht Summen in Registern. Zusammen, Vorbereitung von 1 462 Token vorher → nachher (Token/s), die Abdrücke jeweils gleich: 0,6B 231 → 298, 2B (Hybrid) 122 → 157, 4B 54 → 80, 8B 35 → 47,5; Dekodieren in int8 unverändert (Speicherbandbreite).
- ⚑ **Vier Bit auch für dichte Modelle** (R6, 2026-12-25): `expertenmitschnitt` zeichnet ohne Gemisch die Eingänge der dichten Projektionen auf (`ein_<e>`: q, k, v und `in_proj` einer Zustandsschicht; `attn_<e>`: o; `x_<e>`: gate, up; `h_<e>`: down; `kopf.json` mit `art` dicht), `gittervergleich.py bauen` rundet jede dichte Matrix mit GPTQ auf dem ganzen Vierbitgitter (`int4ganz`) und der Hesse-Matrix aller Token (ohne Schrumpfen, das gilt nur für seltene Experten; `--daempfung` neu), `build_vierbit.sh` baut damit auch dichte Modelle (`VIERBIT_KARTE=1`: der Mitschnitt rechnet auf den Karten, dieselben Zahlen). Was der Mitschnitt nicht sieht (bei einer Zustandsschicht `out_proj`), bleibt int8. Am kleinsten Modell: Mitschnitt von 16 384 Token 6 min, Gitterbau 3 min, alle 196 Matrizen gepackt (0,23 statt 0,44 GB), kein Wert geklemmt; das gepackte Artefakt rechnet Position für Position dieselben Zahlen wie sein int8-Behälter (`artefaktvergleich.py --bitgleich`, 439 von 439 Zeilen). ⚑ **Gemischte Genauigkeit an den Rändern** (`VIERBIT_INT8=1,35` in `build_vierbit.sh`, `--int8` im Gitterbau): Fast der ganze Verlust der vier Bit sitzt in Ebene 1 und der letzten Ebene. Gemessen am 4B (Perplexität 32 Folgen zu 512 Token, rund 4 834 Positionen): int8 27,33, ganz in vier Bit 28,76; mit int8 in Ebene 0 allein 29,53, in 0 und 1 28,23, in der letzten 27,73, in 1 und der letzten 27,62, in 1, 34 und 35 27,34; alle down 27,75, alle v 28,68. Jede Ebene rundet mit den Eingängen des int8-Modells, also ändert das Auslassen die übrigen nicht. Zwei Wege verworfen: eine Dämpfung von 0,01 statt 0,1 (0,6B 45,58 gegen 45,65) und GPTQ in der Reihenfolge der Hesse-Diagonale mit festen Gittern je Gruppe (45,81). **Gebaut, mit Ebene 1 und der letzten in int8** (Perplexität int8 → vier Bit; CPU allein, Vorbereitung von 1 462 Token und Dekodieren, Token/s; Größe): 0,6B 38,34 → 42,88 (+11,8 %), 298/28,5 → 248/33,5, 0,93 → 0,73 GB; 2B (Hybrid, `out_proj` der Zustandsschichten int8) 21,48 → 22,05 (+2,7 %), 157/11,6 → 150/14,5, 2,95 → 2,37 GB; **4B 27,33 → 27,62 (+1,0 %), 80/6,7 → 71/9,8 (+47 %), 4,82 → 3,16 GB; 8B 18,25 → 18,52 (+1,5 %), 47,5/3,8 → 46/5,9 (+54 %), 9,46 → 6,28 GB**. Ganz in vier Bit wären es 4B +5,2 % und 8B +3,2 % bei 2 bis 3 % mehr Tempo. Die Vorbereitung in vier Bit liegt noch knapp unter int8 (der gebündelte Vierbitkern rechnet je Kern rund 20 % langsamer).
- ⚑ **Der Fühler** (`--fuehler P` in `ebenen_training` und `vierstrom_training`, im gemeinsamen Teil `ausstieg::Fuehler`): Nach jedem Durchgang liest das Werkzeug den anonymen Speicher seiner cgroup (`memory.stat`, Zeile `anon`) und hält an, sobald er P Prozent des Budgets erreicht (`memory.high`, sonst `memory.max`). Danach läuft alles wie nach dem letzten Schritt (Haltemenge, Abdruck, Stand), dazu die Zeile `ANGEHALTEN schritt … anon_mib … budget_mib …`; so endet ein Lauf vor dem Deckel als Generation, die der nächste fortsetzt. Ohne Grenze (kein Dienst, kein Linux) bleibt er aus, ohne den Schalter ebenso. 📌 Nicht `memory.current`: Es zählt den Seitencache des abgebildeten Artefakts mit und steht unter `memory.high` immer nahe der Grenze. ⚠️ Gelesen wird zwischen zwei Durchgängen; die Spitze innerhalb eines Schritts kommt dazu, P also mit Abstand wählen. Probe `fuehler_liest_grenze_und_anon` (Grenze aus `memory.high` oder `memory.max`, Seitencache zählt nicht, ohne Grenze kein Fühler). Am kleinsten Modell (zwei Schritte, vier Ebenen): ohne Fühler und mit 99 % derselbe Abdruck und dieselbe Haltemenge, mit 1 % angehalten nach dem ersten Durchgang. Geprüft: Clippy mit und ohne Karten, die Werkzeuge 14 und 10 (mit Karten 17 und 10).
- ⚑ **Befund** (am 126B mit vier Strömen auf zwei Karten, dessen Experten nur zu rund 63 % auf die Karten passen): Nach einer Vorbereitung ab rund 256 Token blieb der Kopf auf der CPU („der Kopf bleibt auf der CPU: … out of memory“), und das Dekodieren fiel von 31 auf 13 bis 14 Token/s. Das trifft schon die erste Frage im Client (rund 700 Token Vorspann). **Ursache:** Der Aufbau plant den Platz des Kopfes ein, belegt wird er aber erst beim ersten Dekodieren; die Stücke des gebündelten Vorlaufs bemaßen sich vorher am freien Speicher und belegten ihn. Mit Stücken zu 8 Token passte der Kopf (31,6 Token/s), mit 256 schon nicht mehr. **Behoben:** (1) `gebuendelt` legt den Kopf auf die Karten, bevor es die Stücke bemisst (`IntegerModel::wegkopf`, jetzt `pub(crate)`); (2) der Aufbau hält Platz für einen Vorlauf frei (`SVORLAUF_RESERVE`: Listen, zerlegte Eingaben, Auswahl und 256 Token zu höchstens 1 MiB), und der Spiegel wächst nicht hinein. **Gemessen:** nach 5 176 Token Vorlauf liegt der Kopf auf beiden Karten, Dekodieren 30,8 statt 13,3 Token/s; die Vorbereitung 70 → 75,5 s, weil 371 Experten weniger auf den Karten liegen (15 591 statt 15 962). Die Abdrücke gleich (kurz `0b4ed328`, nach dem langen Vorlauf `2b9fc829`, also auch mit dem Kopf auf der Karte statt auf der CPU dieselben Logits); am 35B mit vier Strömen liegen weiter alle Experten auf den Karten, Abdruck `88cfe13c`, 130,05 Token/s, Vorbereitung von 5 177 Token 2,07 s wie zuvor. Geprüft: Clippy mit und ohne Karten, runtime 241, runtime mit Karten 167. 📌 **Daneben gemessen:** Die Stückgröße ändert am 126B nichts (512, 1 024, 2 048: 69,6 bis 70 s; die Zeitspur: Schritte rund 4 s, Experten der CPU rund 100 s summiert). Die CPU rechnet die fehlenden Experten, sie liest sie nicht doppelt; schneller wird die Vorbereitung dort erst, wenn die fehlenden Experten je Ebene auf die Karte kommen.

### v0.165.0 (2026-12-25, `integer-llm-kernels` 0.103.0, `integer-llm-runtime` 0.117.0): Nur ausgewählte Experten lernen, gemeinsamer Gradientbezug, Haltemenge in Gruppen gemessen; Vorbereitung auf den Tensor Cores in Kacheln und im Fließband, doppelt so schnell

- **Clippy sauber vor dem Commit** (2026-12-25, Härtungsschleife über alle Kisten, beide Bauarten): `rueckweg.rs` mit den Typaliasen `Achtungsgradienten` und `Zustandsfolge`, `is_multiple_of` statt `%`, `as_chunks` statt `chunks_exact` mit fester Breite; `trainingsschritt.rs` mit zwei lokalen Typaliasen und `is_none_or`; `shardtraining::verlaesst_die_form` sammelt die Fäden in einer Schleife ein statt mit `fold` (Clippy schlug `any` vor, das nach dem ersten Treffer aufhörte). Gegenprobe: das Training mit vier Strömen über die Karte (`--karte-rueckwaerts`, zwei Schritte, Zielmaß nach jedem) Zeile für Zeile gleich dem Stand vom 2026-12-24, der kleinste Hybrid auf der Karte mit demselben Abdruck.
- ⚑ **Inferenz schneller, bitgleich** (2026-12-25; am 35B mit vier Strömen auf zwei Karten, jede Änderung gegen den Abdruck der Dekodierung geprüft, `decode_digest` über Logits und Token): (1) **`myl_tc_mm8k`: int8 auf den Tensor Cores in Kacheln** (`Wegkern::TcMm8K`, `Wegkarte::TCK_TOKEN`; Vorgabe, `MYL_TC8_KACHEL=0` nimmt `myl_tc_mm8`): Die Fadengruppe legt je Schritt zu 32 Spalten eine Kachel von 128 Zeilen und 64 Token in den gemeinsamen Speicher, doppelt gepuffert (der nächste Schritt kommt in Registern, während der laufende rechnet); jeder Warp rechnet 32 Zeilen mal 32 Token mit sechzehn MMAs je Schritt. Vorher las jeder Faden jedes Fragment selbst aus dem Speicher. Dieselben ganzen Zahlen (H und L über alle Spalten in int32, Zeilensumme über dp4a, 256 H + L + 128 S). Eine Matrix mit 8 448 Zeilen und 2 048 Spalten über 2 048 Token 2,32 → 1,00 ms; die gebündelte Vorbereitung von 5 177 Token 2,81 → 2,58 s. Neue Probe „Tensor Cores int8 in Kacheln“ (Selbstprüfung der Karte und C++-Nachbau). (2) **Das Tor im Sammelkern** (Merkbit 0x4000, `Torplan::auf_tor`; `MYL_STROMWEG_TOR=0` schaltet ab): Beim Dekodieren rechnet die Fadengruppe des Auf eines Torblocks ihre Kanäle in allen Strömen und gleich danach die Summe von `myl_strom_tor`; ein Start weniger je Torblock, 126,6 → 127,1 Token/s. 📌 Kleine elementweise Kerne in eine GEMV zu verschmelzen verschiebt ihre Ladekette nur an deren Ende; gespart wird nur der Übergang zwischen zwei Kernen im Graphen. (3) **`myl_tc_mm4k` und `myl_tc_mm4pk`: vier Bit und das Paar aus gate und up in Kacheln** (Wegkern `TcMm4K`, `TcMm4pK`; `MYL_TC4_KACHEL=0` nimmt die bisherigen): A liegt gepackt im gemeinsamen Speicher (64 Spalten je Stufe, eine Gruppe sind zwei Stufen), Kacheln von 128 Zeilen mal 32 Token (das Paar 16 Token, damit beide Summen in die Register passen); je Gruppe wie bisher Schritt und Versatz in int64. (4) **Der Auftrag einer Fadengruppe binär gesucht** (`auftrag_suchen`, im Sammelkern und in allen Stapelkernen): `block0` steigt, also ist der größte Index mit `block0 <= block` derselbe wie in der linearen Suche. Beim Gemisch liefen rund 200 000 Fadengruppen, die meisten ohne Token, und jede las vorher alle gut 200 Aufträge; der Expertenstart des Down 6,4 → 2,2 ms. (5) **Die Kachelkerne legen dicht an** (`Wegkarte::tc_dicht`): `block0` zählt je Auftrag Zeilenblöcke mal Kacheln, das Gitter hat eine Zeile, es gibt keine Fadengruppe ohne Token mehr. (6) **Schmetterling in der Rekurrenz** (`zs_schmetterling`): Die beiden Summen über den Warp je Schritt geben in den ersten Stufen je die Hälfte der Werte ab, 6 statt 20 Tausche je Summe; jede Bahn rechnet das Delta ihrer Spalte und holt das der anderen. (7) **Fenster und Stücke der Vorbereitung im Stromweg** (`STROMWEG_FENSTER` 8192, `vorbereitungsfenster`, `MYL_VORBEREITUNGSFENSTER`; `SSTAPEL_FLIESSBAND` 1024): Mit Fenstern zu 512 Token war im Client jedes Fenster ein Stück, und die beiden Karten rechneten nacheinander statt im Fließband; Stücke zu 1024 Token füllen das Fließband am besten (2048: 2,32 s, 1024: 2,07 s); ein Aufruf mit höchstens zwei Stücken wird halbiert (nicht unter 256 Token, `SSTAPEL_MINDEST`), damit auch eine Fortsetzung wie eine Werkzeugausgabe die beiden Karten überlappt (nach 3 000 Token Verlauf 1 000 neue Token 851 → 730 ms). (8) **Merkpunkte ohne Umweg** (`Zustandskarte::ueberschreiben`, `Zustandsspeicher::clone_from` und `kopie_in`, `Fortsetzung::vorrat`): Beim Zurückgehen auf einen Merkpunkt geht der Stand in die vorhandenen Puffer der Karte, statt dass die Karte ihn freigibt und beim nächsten Schritt neu belegt und hochlädt (die Adressen bleiben, mit ihnen die aufgenommenen Abläufe); ein verworfener Merkpunkt dient als Vorrat für den nächsten, der Klon lässt die veralteten Werte der CPU aus, und der Zustand kommt als Bytes von der Karte. Je Antwort im Gespräch Kürzen 50 → 18 ms, Merken 40 bis 64 → 29 ms, der Vorlauf einer kurzen Fortsetzung 113 bis 150 → 81 ms; `MYL_FORTSETZUNG_SPUR` nennt dazu die Zeiten von Kürzen und Merken. (9) **Der Zustandsschritt schmal beim Dekodieren** (`myl_zustand_spalten_schmal`, `Wegkern::ZustandSpaltenSchmal`; `MYL_ZUSTAND_SCHMAL=0` nimmt den breiten): Fadengruppen zu 4 statt 16 Warps mit eigener kleiner Kachel (9 statt 34 KB); mit 16 Warps zu 79 Registern passte ein Block auf einen SM, und 128 Blöcke liefen auf 84 SMs in zwei Wellen, jetzt 512 Blöcke in einer. 129,1 → 130,6 Token/s; neue Proben „… schmal“ (dieselben Fälle wie der breite). Zusammen: die Vorbereitung im Client (Fenster wie `prompt_vorbereiten_unterbrechbar`) von 5 177 Token 4,45 → 2,06 s (1 163 → 2 512 Token/s), das Dekodieren 126,5 → 130,6 Token/s; der Abdruck der Dekodierung nach der Vorbereitung bei jedem Schritt derselbe. Gegenprobe an fünf weiteren Bauarten (dicht, Hybride, Gemische in int8 und vier Bit): die Abdrücke gleich, die Vorbereitung beim kleinsten Hybriden 1,30 → 1,19 s und bei einem 27B 7,99 → 6,42 s (je rund 5 000 Token). Verworfen (bitgleich, aber langsamer oder nicht lauffähig): zwei Zeilen je Warp verschränkt im Sammelkern, `unroll 4` in den Vierbit-Schleifen (📌 mehr Ladevorgänge je Faden machen die Sammel-GEMV langsamer, dreimal gemessen), der geteilte Experte vor dem Router (die Nebenarbeit bremst die kritische Kette Router und Experten), die RMS-Norm mit Warp-Reduktion (Kerne mit 1024 Fäden über 64 Register; im Nachbau wirkt der Tausch als Schranke der ganzen Gruppe), der Aufbau beider Karten zugleich (die Zeit liegt beim Wirt) und ganze Matrizen beim Aufbau geliehen statt kopiert (Hinauf aus abgebildeten Dateiseiten langsamer).
- ⚑ **`ebenen_training`: dichte Modelle und Gemische ohne Ströme mit demselben Ausstieg** (neues Werkzeug): die oberen Ebenen lernen (`--ebenen N`, `--ab-ebene A`), bei einem Gemisch auf Wunsch nur die Experten einer Karte (`--experten`), bei einem dichten Modell eine Auswahl der Matrizen (`--auswahl alles|mlp|abwaerts|mischer`). Antwortmaske, Kerngewichte (auch das eigene für den Anfang), Zielmaß, Wache, bester Stand, Geduld, Mischen, Lernratenplan und die Zeilen `ZIELMASS`, `BESTER STAND`, `HALTEMENGE`, `ABDRUCK` wie in `vierstrom_training`. Je Folge ein Vorwärtslauf mit Mitschnitt (`shardtraining::vorwaerts`), der Kopf je Position, Maske und Gewicht auf den Gradienten am Kopf, der Rückweg sammelt, angewandt wird je Durchgang einmal. Der Strom vor der ersten lernenden Ebene entsteht einmal je Folge im Stapel (`ebenen_stapel`); 📌 Token für Token war er am kleinsten Modell nach zehn Minuten für 116 000 Token noch nicht fertig. Probe `strom_vor_gleicht_dem_mitschnitt` (Stapel und tokenweise gleich dem Mitschnitt bei vier Ebenen), `--abgleich K` prüft dasselbe im Lauf. Der Kopf rechnet nur die Positionen unter der Antwort (die übrigen tragen keinen Verlust) und diese über den Fadenpool; gegen die erste Fassung derselbe Abdruck. `MYL_EBENEN_ZEIT=1` meldet je Durchgang die Teilzeiten. Gemessen am kleinsten Modell (400 Lernzeilen, vier obere Ebenen, 20 Schritte zu 16 Folgen, auf der CPU): Kernverlust der Haltegespräche 5,40 → 1,91, Kerntoken auf Rang 1 143 → 241 von 338, aber die Wache auf allgemeinem Text +31 %, also bester Stand nach 5 Schritten; vom Lauf (rund eine Stunde) entfielen 3 073 s auf den Rückweg der Ebenen. 📌 Dort lag der Engpass: `gradienten_der_ebene_aus_gradient` bildete je Position einen vollen Gewichtsgradienten des MLP und addierte ihn in einem Faden auf (behoben, nächster Punkt). ⛔️ Zustandsebenen mit dichtem Block trägt der Gewichtsstand weiter nicht.
- ⛔️ **Der Kopf auf der Karte vertrug keine gleichzeitigen Aufrufe** (`ressourcen::beschleunigt::Kopfkarte::rechnen`): Jedes Stück hat einen Eingabe- und einen Ausgabepuffer auf seiner Karte, ein Aufruf lädt hinauf, startet und holt ab; zwei Fäden zugleich überschrieben sich dazwischen die Puffer. Am kleinsten Hybriden wichen 15 von 16 Positionen von der CPU ab, nacheinander keine, und das Training im Bau mit Karte (Kopf je Position über den Fadenpool) hob mit einem Schritt den Verlust (7,29 → 9,77), statt ihn zu senken. Jetzt hält eine Sperre den ganzen Aufruf. Die Inferenz ruft den Kopf nacheinander und war nicht betroffen (bei beiden Logitskalen Wert für Wert gleich der CPU). Probe `kopf_auf_der_karte_gleichzeitig_wie_nacheinander` (nur im Bau mit Karte, Gegenprobe ohne Sperre rot).
- ⚑ **`ebenen_training` auf den Karten, über alle verteilt** (`--karte`, im Bau mit `cuda`): (1) Der Block einer dichten Ebene und einer Zustandsebene mit dichtem Block vorwärts für alle Positionen gebündelt (`trainingsschritt::mlp_block_stapel`, dieselben Zahlen wie je Position), rückwärts auf den Karten (`trainingsschritt::mlp_rueckwaerts_gruppe`; CPU-Zwilling `backward::gewichtsgradient_begrenzt_summierend`, je Produkt begrenzt, exakt in i64, wie die Experten), Projektionen und Rekurrenz der Mischer wie bisher über `karte_rueckwaerts_setzen`. (2) **Der Rückweg für eine Gruppe von Folgen** (`shardtraining::rueckwaerts_gruppe`, `trainingsschritt::gradienten_der_ebene_gruppe`, `zustand_dicht_rueckwaerts_gruppe`; Gruppen nach Tokenbudget `MYL_LERNGRUPPE_TOKEN`, Vorgabe 16 384, 0 Folge für Folge): je Ebene alle Folgen eines Schritts auf einmal, also jede Matrix einmal je Gruppe statt je Folge; ab 2 048 Positionen je Karte auf alle bereiten Karten verteilt, je Karte ein Faden, die exakten Summen danach addiert. `dL/dW` je Matrix als exakte Summe über die Gruppe (`addiere_i64`), wie die Gruppen im Gemischweg. 📌 **Die dichte Ebene je Folge kappt ihre Summen** (gesättigt aufaddiert, dann gekappt): Am kleinsten Hybriden mit echten Lernzeilen sättigten sie, die Gruppe gibt deshalb einen anderen Abdruck als Folge für Folge; Gruppen aus je einer Folge geben denselben Abdruck wie die Gruppe aus acht (exakt). Ohne Sättigung dieselben Zahlen (Probe `gruppe_wie_je_folge`, Kernprobe `ebene_gruppe_wie_je_folge`). Die Fassung je Folge mit Karte gibt nur dort `dL/dW` von der Karte, wo eine Schranke je Zeile jede Sättigung ausschließt, sonst rechnet die Matrix auf der CPU wie bisher (Proben `die_saettigungsschranke`, `dicht_karte_wie_cpu`, `zustand_dicht_karte_wie_cpu`: Karte und CPU bitgleich). (3) Beim Sammeln bildet `rueckwaerts_mit` keine Deltas und Abdrücke mehr (je Folge über alle Master, gelesen von keinem Aufrufer). (4) `MYL_EBENEN_ZEIT=1` meldet dazu die Teilzeiten des Rückwegs (`shardtraining::ebenen_teilzeiten`). (5) **Auch vorwärts in Gruppen** (`shardtraining::vorwaerts_gruppe`, `trainingsschritt::vorwaerts_der_ebene_gruppe`, `zustand_dicht_vorwaerts_gruppe`; `vorwaerts` ist die Gruppe aus einer Folge): je Ebene einmal aus den Mastern umgerechnet, der Block über alle Positionen aller Folgen gebündelt; im Training und in den Messungen von `ebenen_training` (Zielmaß, Wache, Erhaltung, Haltemenge), Vorgabe jetzt 8 192 Token je Gruppe. Am kleinsten Hybriden ist die Messung vor dem Training in Gruppen und Folge für Folge Wert für Wert gleich. (6) **Anwenden schneller** bei gleichem Abdruck: `optimierer::Abdruckrechner` füttert SHA-256 in Stücken statt Gewicht für Gewicht (Probe `stuecke_geben_denselben_abdruck` gegen die alte Rechnung), die Deltas werden Matrix für Matrix gehasht (`Shardgewichte::delta_abdruck`), beide Abdrücke zugleich, `sammlung_anwenden_eigen` ohne Kopie der Summen, `schritt_normiert_je_zeile_bezug` über die Zeilen verteilt (der Würfel hängt am festen Index). Gemessen am kleinsten Hybriden (ein Schritt, 8 Folgen, 15 Ebenen): CPU vorwärts 87, Kopf 14, rückwärts 397, anwenden 15 s; mit Karte und Gruppe 16,5 / 1,3 / 32,9 / 14,2 s, beide Karten in Arbeit, mit (6) anwenden 5,3 s. Gemischebenen rechnen in `ebenen_training` Folge für Folge, mit Karte aber den Gemischblock je Experte gebündelt auf allen bereiten Karten (`gemisch_vorwaerts` und `gemisch_rueckwaerts` rufen `gemischbloecke_vorwaerts_stapel` und `gemischbloecke_rueckwaerts_stapel` wie der Weg mit vier Strömen): am Gemisch ohne Ströme (zwei obere Ebenen, ein Schritt, zwei Folgen) derselbe Abdruck wie auf der CPU, rückwärts 85,5 → 12,8 s.
- ⚑ **Der Rückweg des Trainings schneller, bei gleichem Abdruck** (2026-12-24; am kleinsten Hybriden, ein Schritt, 8 Folgen, 15 Ebenen: rückwärts 33,0 → 12,7 s, anwenden 5,4 → 2,1 s, vorwärts 13,9 → 11,7 s, der Abdruck unverändert): (1) **Gekachelte Kerne für `dL/dx` und `dL/dW`** (`myl_rueck_gx_k`, `myl_rueck_gw_k`: Kacheln 64 x 64 aus dem gemeinsamen Speicher, je Faden 4 x 4 Summen, vorher las jeder Faden seine ganze Spalte aus dem globalen Speicher). `dL/dx` summiert in 64 statt 128 Bit, wenn eine Schranke über die größten Beträge je Zeile von `g`, die Gewichte und ihre Ausrichtung zeigt, dass keine Summe int64 verlässt (dann dieselbe ganze Zahl); `dL/dW` kappt je Produkt nur in den Zeilenkacheln, in denen ein Produkt die Grenze von int32 erreichen kann. Sonst rechnen die alten Kerne, `MYL_RUECK_ALT=1` erzwingt sie zum Vergleich. Kerne 6,7 → 1,8 s. (2) **Die Zielseiten anlegen, während die Kerne rechnen**: Frisch belegter Speicher bekam seine Seiten erst beim Herunterladen, einzeln (2 statt 11 GB/s); jetzt schreiben alle Kerne der CPU sie an, gleichzeitig mit der Karte. Herunterladen 4,3 → 1,0 s. (3) Im MLP-Rückweg trägt ein einzelnes Stück seine Summen ohne Umkopieren (vorher 300 MB je Ebene in einem Faden), Produktregel, Silu und das Aneinanderhängen der Stapel laufen über alle Kerne, Up rechnet auf der zweiten Karte gleichzeitig mit Gate. (4) Normierungen und Residualadditionen des Gruppenrückwegs je Position verteilt (`trainingsschritt::je_position_verteilt`); die Summen gehen in die Sammlung über, statt kopiert zu werden (`tue_i64_eigen`, verteilt negiert). (5) **Der Kern der Aufmerksamkeit rückwärts ohne Belegungen** (`backward::attention_backward_dazu`: dieselben Zahlen direkt auf die Summen, vorher je Abfrageposition zwei neue Zeilen je Schlüssel; Probe `aufaddiert_gleicht_der_summe_der_einzelnen`), dazu je Kopf ein Faden statt je KV-Gruppe: 880 → 445 ms je dichter Ebene. (6) Vorwärts rechnen die Folgen einer Zustandsebene gleichzeitig (470 → 390 ms je Ebene; der Rest hängt an der gemeinsamen Karte und dem gemeinsamen Fadenpool). (7) **Die Aufmerksamkeit vorwärts als Gruppe** (`trainingsschritt::vorwaerts_der_aufmerksamkeit_gruppe`): Q, K und V für alle Positionen aller Folgen als ein Stapel je Matrix auf der Karte, die Ausgabeprojektion ebenso, dazwischen je Folge der bisherige Rumpf; vorher rechnete die CPU jede Projektion Position für Position. Die Normierungen der dichten Ebene vorwärts je Position verteilt. Dichte Ebene vorwärts am kleinsten dichten Modell 320 → 250 ms. (8) **Anwenden ohne Abdruck je Schritt** (`shardtraining::sammlung_anwenden_ohne_abdruck`, in `ebenen_training` und `vierstrom_training`): Beide Werkzeuge geben nur den letzten Abdruck aus; den gibt jetzt `Shardgewichte::abdruck` einmal nach der Schleife (derselbe Wert), die bewegten Gewichte zählt `Shardgewichte::bewegte_gewichte` verteilt, die Formprüfung läuft verteilt. Anwenden 5,4 → 2,1 s; das Werkzeug mit vier Strömen gibt am 35B Zeile für Zeile dieselbe Ausgabe wie vorher. Gesamt am kleinsten Hybriden: ein Schritt 54 → 28 s (vorwärts 11,7, Kopf 1,2, rückwärts 12,7, anwenden 2,1 s); am kleinsten dichten Modell (17 Ebenen) vorwärts 7,4 → 5,8 s. (9) **Der Kern der Aufmerksamkeit auf der Karte**, vorwärts und rückwärts (`rueckweg::achtung_vorwaerts`, `rueckweg::achtung_rueckwaerts`; Kerne `myl_achtung_vor`, `myl_achtung_rueck_a` je Abfrage, `myl_achtung_rueck_b` je Schlüssel): dieselbe Rechnung wie `attention_int_mit_spur` und `attention_backward_dazu`, die Summen über die Abfragen exakt in int64, also ohne Atomik und in jeder Reihenfolge dieselbe Zahl (anders als die Gleitkommakerne, die dafür einen eigenen deterministischen Modus brauchen). Wahrscheinlichkeiten dreieckig je Kopf; sehr lange Folgen (über 2^28 Werte je Feld) rechnet die CPU. Proben `achtung_vorwaerts_gleich_der_cpu`, `achtung_rueckwaerts_gleich_der_cpu`. Am kleinsten dichten Modell vorwärts 5,8 → 4,4 s, rückwärts 9,0 → 6,1 s. (10) **Die Zustandsschicht vorwärts auf der Karte** (`rueckweg::zustand_vorwaerts`): Mit Mitschnitt rechnet die Rekurrenz im Kern des gebündelten Vorlaufs der Inferenz (`myl_zustand_spalten_folge`, der Zustand in Registern, ab leerem Zustand), die Ausgangsskala je Token und Kopf dieselbe Funktion wie auf der CPU (`ausgabe_skalieren`); Probe `zustand_vorwaerts_gleich_der_cpu`. Die Silu des gebündelten Blocks über alle Kerne verteilt (vorher in einem Faden, 100 ms je Ebene). Zustandsebene vorwärts 390 → 134 ms, Block 200 → 97 ms. (11) **Der Rückweg der Rekurrenz auf der Karte mit Zeilenphasen je Warp** (`myl_zustand_rueck`, 256 Fäden): Die Zeilen liest ein Warp, seine Bahnen nebeneinanderliegende Spalten (vorher je Faden eine Zeile, 1 KB auseinander), Zeilensummen als Tausch im Warp, `dbeta` und `dg` als Baum; 280 → 242 ms je Ebene (der Kern wartet weiter auf den Speicher). Die Folgen im hinteren Teil der Mitte gleichzeitig, die Eingänge je Position verteilt. (12) `projektion_stapel_auf` hängt die Stapel verteilt aneinander und addiert die Summen verteilt. Stand am kleinsten Hybriden: ein Schritt 54 → 19 s (vorwärts 5,6, Kopf 1,3, rückwärts 10,1, anwenden 1,9 s); am kleinsten dichten Modell 19 → 10 s (3,3 / 0,8 / 5,3 / 0,7 s). (13) Der Rückweg der Rekurrenz mit 1024 Fäden: Vorwärtslauf und Neurechnen teilen die Zeilen jeder Spalte auf Gruppen (`zr_schritt_gruppen`, Summe `kv` aus den Teilsummen), die Zeilenphasen auf 32 Warps; 242 → 170 ms je Ebene. (14) Anwenden: die Zusicherung über den Bezug je Zeile in der verteilten Schleife, das Betragsmaximum je Matrix verteilt; Schritte 1 166 → 702 ms. Am kleinsten Hybriden ein Schritt 17 s (5,5 / 1,3 / 9,3 / 1,5). 📌 **Kleine Aufträge in einem Faden.** Die Schranken und das Aneinanderhängen der Kartenkerne starteten je Aufruf Fäden; die Experten eines Gemischs rufen den Rückweg hunderte Male je Ebene mit wenigen Token, und das Training mit vier Strömen wurde im Gemischblock rückwärts 1,1 → 3,9 s langsamer (bei gleichem Abdruck). Unter einer Mindestgröße rechnen die Hilfen jetzt in einem Faden: 1,2 s, dazu Mischer rückwärts 3,0 → 1,4 s und Mischer vorwärts 0,9 → 0,5 s (am 35B mit vier Strömen, ein Schritt mit 634 Token, vier Ebenen; Abdruck wie vorher). (15) **Die Experten rückwärts gebündelt** (`rueckweg::matrizen_rueckwaerts`, `shardtraining::mlp_rueckwaerts_stapel_viele`; Kerne `myl_rueck_gx_k_viele`, `myl_rueck_gw_k_viele` mit je Auftrag einer Ebene des Gitters und demselben Rumpf wie die Kachelkerne): je Karte Down aller ihrer Experten in einem Gang, die Produktregel auf der CPU, Gate und Up in einem zweiten; die kleinen Felder in einer Übertragung hinauf, jede Gewichtsmatrix und jedes `x` einmal, alle `dL/dx` in einem Stück herunter. Am 35B mit vier Strömen: Kartenteil je Ebene rund 250 → 225 ms; was bleibt, ist die Datenmenge (Gewichte der berührten Experten hinauf, Summen der lernenden herunter). 📌 Die Zielseiten im gebündelten Weg vorab anzulegen brachte nichts. Gegenprobe: zwei Schritte am 35B mit `--karte-rueckwaerts` geben Zeile für Zeile dieselbe Ausgabe wie der alte Weg ohne Karte (Zielmaß, Haltemenge, Abdruck). (16) **Feste Experten bleiben auf der Karte** (`rueckweg::Kartenhalde`, Feld `Rueckauftrag::bleibend`): Ein Experte außerhalb des Filters ändert sich nie; sein Eintrag der Halde hält ihn, und die Karte behält eine Kopie (je Karte ein Zwischenspeicher mit eigener Sperre, Schlüssel Adresse und Länge, der Eintrag hält einen Klon des Halters, also wird der Speicher nicht neu vergeben; Grenze die Hälfte des freien Speichers über 4 GB Reserve, höchstens 8 GB, `MYL_KARTENHALDE_MB` legt sie fest, 0 schaltet ab). Je Experte immer dieselbe Karte (nach Nummer). Am 35B mit vier Strömen, vier Schritte zu vier Folgen: hinauf je Ebene meist 130 → 40 bis 90 ms, der Block der Experten rückwärts im vierten Schritt 2,28 → 2,07 s; mit und ohne Halde derselbe Abdruck. Was bleibt, sind die Summen der lernenden Experten (rund 360 MB je Ebene herunter). 📌 Sie über den festgehaltenen Puffer in einem Stück zu holen und danach verteilt zu übernehmen war langsamer; verworfen. `MYL_V2_ZEIT=1` meldet die Teilzeiten von Block, Zustandsschicht, Aufmerksamkeit, Gemischblock rückwärts (mit der Zeitspur der Karte) und Anwenden. 📌 Nsight Systems erfasst die Kerne, die Nebenfäden über diesen Treiber starten, nicht: Im Profil fehlten drei von vier Matrizen. Gezählt wird deshalb mit den eigenen Zeitspuren.
- ⚑ **Zustandsebenen mit dichtem Block im Trainingspfad** (`shardtraining::Ebenenstand::ZustandDicht`, `zustand_dicht_vorwaerts`, `zustand_dicht_rueckwaerts`; im Kernel neu `trainingsschritt::mlp_block_mit_spur`, die Rechnung des dichten Blocks, die auch die dichte Ebene ruft): Die kleinen Hybriden (rekurrente Zustandsschicht vor einem dichten Block) lernen jetzt über alle Ebenen. Bisher wies `Shardgewichte::aus_modell` solche Ebenen ab (`ZustandsschichtNichtGetragen`, mit dem Vermerk, es gebe solche Modelle nicht), sodass nur Ebenen über der letzten Zustandsebene lernen konnten, beim kleinsten Hybriden genau eine. Der Mischer rechnet wie im Gemischweg (derselbe Rumpf wie die Inferenz vorwärts, `zustandstraining` rückwärts), der Block wie ein Experte (`dL/dW` je Produkt begrenzt und exakt summiert, auf der Karte oder der CPU dieselben Zahlen). Gate, Up und Down tragen die Kennungen `Dicht(4..=6)`, damit `NurMlp` und `NurAbwaerts` greifen; `zeilenbreiten_dicht` nennt die Breiten der Zustandsschicht mit, `stand_ins_artefakt` schreibt beide Teile zurück. Der Gemischweg bleibt unverändert. Proben am kleinsten Hybriden: `zustand_dicht_wie_die_inferenz` (die obersten vier Ebenen, drei davon Zustandsebenen mit dichtem Block, Wert für Wert gleich der Inferenz) und `zustand_dicht_lernt` (ein Schritt senkt den Verlust der Folge, die großen Projektionen der Zustandsschicht und alle drei Matrizen des Blocks bewegen sich).
- ⚑ **Erhaltung neben der Wache** (`ebenen_training --erhaltung <datei> [--erhaltung-kern <datei>] [--erhaltung-grenze P]`, im gemeinsamen Teil `Erhaltung` und `Bestwahl` mit zweiter Bedingung, `Urteil`): allgemeine Fragen mit den gierigen Antworten des Modells vor dem Training, gemessen nur die Antwort (mit Kerndatei nur die sichtbare, ohne den leeren Denkblock der Vorlage). Ein Stand zählt nur, wenn die Perplexität dieser Antworten höchstens P Promille steigt und höchstens P Promille ihrer Token auf Rang 1 verloren gehen (Vorgabe 50). Die Zeile `ZIELMASS` trägt dazu `erhaltung` (mit `!`, wenn sie nicht hält) und `erhaltungrang1`. 📌 Anlass: Die Wache misst die Perplexität eines Texts und sagt nicht, ob Wissen hält. Am kleinsten Modell haben vor dem Training 865 von 871 Antworttoken Rang 1 (die eigenen Antworten); die Erhaltung ändert die Rechnung des Trainings nicht (Zielmaß und Haltemenge gleich dem Lauf ohne sie). Gegenprobe (17 obere Ebenen, nur MLP, 1/128): Nach 5 Schritten Erhaltung +13 % und 816 von 871, nach 10 +40 % und 771, beide Stände nicht genommen, während die Wache −6 % und −0,4 % zeigte. Gierig gefragt hatte der Stand nach 10 Schritten tatsächlich Wissen verloren (längster Fluss Südamerikas, Beine einer Spinne) und fiel bei Fragen nach sich selbst in Wiederholungen. Proben `erhaltung_haelt_den_stand_zurueck` (beide Grenzen genau, Wache gut und Erhaltung nicht, ohne Bezug immer gut) und die angepasste `bestwahl_wie_im_vierstromwerkzeug`. **Auch in `vierstrom_training`** (`--erhaltung`, `--erhaltung-kern`, `--erhaltung-grenze`): Der beste Stand kommt dort jetzt ebenfalls aus dem gemeinsamen Teil (`Bestwahl`, dieselbe Regel wie zuvor im Werkzeug); Gegenprobe alt gegen neu am Modell mit vier Strömen (zwei Schritte, Zielmaß nach jedem, Expertenkarte): alle Zeilen `ZIELMASS`, der beste Stand, Haltemenge und Abdruck gleich.
- ⚑ **Rückweg der dichten Ebene: `dL/dW` des MLP in einem Durchgang über alle Positionen** (`trainingsschritt::mlp_signale_aus_gradient`, `Mlpsignale::alle_dazu`, `backward::gewichtsgradient_begrenzt_aufaddiert`): Je Position entstehen nur noch die Signale (die Gradienten am Ausgang von Gate, Up und Down und was die Projektionen gelesen haben, dazu `dL/dx`). `dL/dW` folgt danach je Matrix in einem Durchgang, über die Zeilen verteilt. Jedes Gewicht sieht dabei dieselben Summanden in derselben Folge wie vorher, gesättigt je Summand, also dieselben Zahlen, auch an der Grenze. Eine Zeile ohne Gradient (Positionen ohne Verlust) kostet nichts. Vorher legte jede Position drei volle Gewichtsgradienten an (am kleinsten Modell rund 9 Mio. Werte, 36 MB) und addierte sie in einem Faden auf. `gradienten_des_mlp_aus_gradient` ist jetzt dieselbe Rechnung mit einer Position. Proben `aufaddiert_gleicht_dem_einzeln_gesaettigten` (viele Positionen gleich dem Weg je Position, mit mehreren Fäden, mit gesättigten Summen, die an der Reihenfolge hängen) und `ebene_aus_gradient_wie_je_position` (die Ebene mit Verlustgradient und mit gesättigtem). Gegenprobe alt gegen neu mit `ebenen_training` am kleinsten Modell (acht obere Ebenen, zwei Schritte zu zwei Folgen): Abdruck und Haltemenge gleich, Rückweg 87,8 → 24,5 s.
- ⚑ **Ein gemeinsamer Teil der Trainingswerkzeuge** (`src/bin/gemeinsam/ausstieg.rs`, eingebunden mit `#[path]`): Folgen lesen, Antwort finden, Verlust, Treffer und Kern messen, Mischen, Messgruppen und neu die Wahl des besten Stands (`Bestwahl`, dieselbe Regel wie bisher in `vierstrom_training`). Er liegt unter `bin/`, weil die Messung den Verlust als Gleitkommazahl zur Anzeige und Auswahl rechnet und das Gleitkomma-Audit `bin/` bewusst auslässt. Aus `vierstrom_training` verschoben, nicht geändert; dessen Schleife nimmt `Bestwahl` erst nach einem Vergleichslauf. Proben mit (sechs verschobene, `bestwahl_wie_im_vierstromwerkzeug`, `kernspalten_mit_und_ohne_kern`).
- **Expertenfilter auch im allgemeinen Gemischweg** (`gemisch_vorwaerts`, `gemisch_rueckwaerts` reichen `nur` weiter; bisher `None`): Mit einer Karte bekommen auch dort nur die Experten der Karte Master, die übrigen rechnen aus dem Original. Ohne Karte unverändert.
- ⚑ **Nur ausgewählte Experten lernen** (`Sammlung::experten_filter_setzen`, `vierstrom_training --experten <karte.json>`): Je Ebene nur die Experten einer Karte bekommen Schritte; Router, geteilter Experte, Mischer und alle übrigen Experten bleiben unverändert (Auswahl nach der Affinität des Routers, wie Expert-Specialized Fine-Tuning). Probe `nur_die_gewaehlten_experten_lernen`, Gegenprobe rot.
- ⚑ **Ein eigenes Gewicht für den Antwortanfang** (`Sammlung::kern_anfang_setzen`, `vierstrom_training --kerngewicht-anfang K2`): Bereiche der Kerndatei mit `:a` (`a-b:a`, das erste Token der Antwort, etwa ein Ja oder Nein) zählen K2-fach, die übrigen Kernbereiche weiter K-fach; ohne die Option zählen sie wie der Kern, und das Zielmaß liest sie wie jeden Kernbereich. Anlass: Mit einem Gewicht für alles lernte entweder die Haltung am Anfang zu langsam (Gewicht 8, Rang 1 der Entscheidungen kaum bewegt) oder die Namen verrutschten (nur der Anfang, Gewicht 32). Probe `anfang_und_kern_haben_eigene_gewichte`, dazu `spannen_lesen_getrennt` in den Proben des Werkzeugs.
- **`expertenmitschnitt` schreibt `token.bin`** (die Token-IDs, je Token ein u32), damit sich auswerten lässt, bei welchen Wörtern der Router einen Experten wählt.
- ⚑ **Gemeinsamer Gradientbezug** (`optimierer::schritt_normiert_je_zeile_bezug`, `Sammlung::gemeinsamer_bezug_setzen`, `vierstrom_training --gemeinsam`): Alle lernenden Matrizen werden gegen **ein** Betragsmaximum des Gradienten normiert statt je Matrix. Je Matrix normiert bewegte sich auch ein selten gewählter Experte mit verschwindendem Gradienten in voller Schrittweite, gemessen als Rauschen bis zu leeren Antworten. Probe `gemeinsamer_bezug_daempft_kleine_gradienten` (mit eigenem Maximum bitgleich zum gewohnten Schritt).
- ⚑ **`scripts/ebenen_einsetzen.py --nur-experten <karte.json>`**: aus den Ebenen A bis B nur die Tensoren der ausgewählten Experten vom Spender, alles andere von der Basis.
- ⚑ **Master nur für die ausgewählten Experten** (`Shardgewichte::nur_experten_setzen`, Parameter `nur` in `gemischblock_vorwaerts`/`_rueckwaerts` und den Stapelfassungen): Mit einer Expertenkarte legt das Training Master und Gewichtssummen nur für die Experten der Karte an; die Halde der übrigen kommt über `original_master` aus dem Original (dieselben Zahlen). Damit werden auch viele Ebenen trainierbar: am 35B mit vier Strömen 24 Ebenen mit 192 statt aller gewählten Experten in 78 GiB. Gegenprobe: Perplexität und Haltemenge bitgleich zum Lauf ohne Filter. Dazu `vierstrom_training --ab-ebene A` (der Bereich A bis zur letzten Ebene).
- ⚑ **Fester Mischer: Rückweg ohne Gewichtssummen** (`zustandstraining::rueckwaerts_gruppe` und `trainingsschritt::gradienten_der_aufmerksamkeit_gruppe` mit `mit_gewichten`; `beschleunigt::rueckweg::matrix_rueckwaerts` und `backward::linear_backward_summierend` nehmen eine leere Summe als „nur `dL/dx`“): Lernt der Mischer nicht mit, entfallen der Kern für `dL/dW` und dessen Herunterladen. Dieselben Eingangsgradienten (Haltemenge und Perplexität einer Probe am 35B bitgleich).
- ⚑ **Die Rekurrenz rückwärts auf alle Karten verteilt** (`zustand_koepfe_rueckwaerts`): Die Paare aus Folge und Wertkopf sind unabhängige Blöcke; sie gehen jetzt zu gleichen Teilen auf die bereiten Karten statt alle auf eine. Am 35B mit vier Strömen (16 Folgen, zwei Karten) 3,6 → 0,55 s je Zustandsebene, ein Trainingsschritt über 24 Ebenen 270 → 213 s; Probe bitgleich.
- ⚑ **Verlust nur auf der Antwort** (`Sammlung::verlust_ab_setzen`, Stufe V2; `vierstrom_training --antwort-nach "<Token-IDs>"`): Je Folge zählt der Verlust erst hinter dem letzten Vorkommen einer Marke (Beginn der Antwort). Davor bekommt der Kopf keinen Gradienten und wird nicht gerechnet. Systemauftrag und Frage tragen also nichts bei, und die gemeldete Lern-Perplexität zählt ebenfalls nur die Antwort. Probe `v2_verlust_nur_auf_der_antwort`: Maske ab 0 ist bitgleich mit ohne Maske, Maske hinter dem Ende bewegt nichts, Maske in der Mitte wirkt. Gegenprobe mit abgeschalteter Maske ist rot.
- ⚑ **Ausstieg in `vierstrom_training`**: `--warmlauf N --abfall E` (der vorhandene `optimierer::Lernratenplan`, jetzt auch hier; 📌 der normierte Schritt wird am Minimum nicht von selbst kleiner). `--zieldatei <datei> --alle K` misst das Zielmaß vor dem ersten und nach jedem K-ten Schritt auf nie gelernten Fragen: mittlerer Verlust der Antworttoken und die Zahl der Antworten, deren Token alle Rang 1 haben. Ausgabe als Zeile `ZIELMASS`. `--wache <datei> --wache-grenze P` misst die Perplexität allgemeinen Texts, liegt sie mehr als P Promille über dem Wert vorher, zählt der Stand nicht. `--bester-stand <pfad>` schreibt den besten Stand, aber nur wenn er besser ist als vor dem Training. `--geduld P --mindestens D` bricht nach P Messungen ohne neuen Bestwert ab. `--mischen` mischt die Lernfolgen jede Runde neu (fester Würfel).
- ⚑ **Kerntreffer im Zielmaß** (`vierstrom_training --kern "<Token-IDs>"`): zählt die Antworten, in denen der Kern (etwa ein Name) bei jedem Vorkommen in der Antwort ab seinem zweiten Token Rang 1 hat; neue Spalte `kern` der Zeile `ZIELMASS`. Der beste Stand entscheidet nach Treffern, dann Kerntreffern, dann Verlust. 📌 Bei langen, freien Antworten hat kaum eine Antwort alle Token auf Rang 1 (0 von 48 über 70 Schritte bei stetig fallendem Verlust); der volle Treffer trennt dort keine Stände. Probe `der_kern_zaehlt_ab_seinem_zweiten_token`, Gegenprobe ohne Rangprüfung schlägt fehl.
- ⚑ **Vierbitgitter nur für die Experten einer Karte** (`gittervergleich.py bauen --experten <karte.json>`, `build_vierbit.sh` mit `VIERBIT_EXPERTEN`): je Ebene werden nur die Experten der Karte gerastert, die übrigen bleiben int8 und ungepackt. Jeder Experte wird für sich gerastert, die Zahlen sind also dieselben wie im vollen Bau. Gegenprobe: zwei Ebenen nur mit Karte, alle 48 Tensoren der Kartenexperten (Hash, Gitter, Verschiebungen) gleich dem vollen Bau. Zeit für 2 Ebenen etwa 3 Minuten, der volle Bau von 24 Ebenen brauchte 1 h 40 min.
- ⚑ **Rückweg der Experten nur mit `dL/dx` außerhalb der Auswahl** (`gemischbloecke_rueckwaerts_stapel`): Ein Experte, der nicht lernt (nicht in `nur`), bekommt leere Summen; die Karte rechnet dann nur den Gradienten nach dem Eingang, ohne den Kern für `dL/dW` und ohne dessen Herunterladen. Bisher wurden die Summen aller aufgerufenen Experten voll gerechnet und danach verworfen. Gegenprobe alt gegen neu am Modell nach der Vier-Strom-Bauart (Ebenen 16 bis 39, 8 Experten je Ebene, 2 Schritte): Abdruck gleich, Gemisch rückwärts 55,8 → 34,5 s und 47,2 → 29,2 s je Schritt (Herunterladen 28,0 → 4,7 s).
- ⚑ **Messgruppen nach Tokenbudget** (`vierstrom_training`, `MYL_MESSTOKEN`): Eine Messgruppe endet bei `MYL_MESSGRUPPE` Folgen oder, wenn die nächste Folge das Tokenbudget überschreiten würde (eine längere Folge bildet eine Gruppe für sich). Kurze Folgen wie das Zielmaß (48 Folgen, 2 760 Token) passen so in eine Gruppe, lange bleiben klein. Gegenprobe am Modell nach der Vier-Strom-Bauart: Gruppen zu 8 gegen 64 Folgen mit Budget 4 000 ergeben dasselbe Zielmaß, dieselben Kerntreffer und denselben Abdruck; eine Zielmaß-Messung samt Wache 240 → 137 s, Speicherspitze 59 GiB. Probe `messgruppen_nach_zeilen_und_token`.
- ⚑ **Aufmerksamkeit des Trainings vorwärts verteilt und ohne Kopien** (`trainingsschritt::vorwaerts_der_aufmerksamkeit`): Beide Hälften laufen je Position über den Fadenpool (jede Position hängt nur an ihrer Eingabe beziehungsweise an den fertigen Schlüsseln und Werten davor), die Ergebnisse kommen in der Reihenfolge der Positionen in die Spur. Schlüssel und Werte je Kopf liegen einmal als Scheiben vor; vorher kopierte jede Position je Kopf den ganzen bisherigen Verlauf (quadratisch in der Länge). Kerne 418/0, Laufzeit 222/0; Gegenprobe am Modell nach der Vier-Strom-Bauart (2 Schritte): Abdruck gleich, Aufmerksamkeit vorwärts 26,7 → 3,0 s je Schritt. Dazu unter `MYL_V2_ZEIT` die Teilzeiten des Mischers vorwärts (Mischergewichte, Torblock, Achtsamkeit, Zustandsschicht), der Zustandsschicht (Projektionen, Faltung, Vorbereitung, Rekurrenz, Ausgangstor, `out_proj`), des Gemischblocks vorwärts (Router, Halde, Experten, geteilt) und des Mischers rückwärts (Einspeisen, Mischer, Torblock).
- ⚑ **Feste Experten einmal je Lauf umgerechnet** (`Shardgewichte::feste_halden`): Mit Expertenfilter ändern sich die Experten außerhalb der Auswahl nie; ihre aus dem Original umgerechneten Gewichte bleiben über die Aufrufe hinweg in der Halde (geteilt über `Arc`), die lernenden werden weiter je Aufruf aus ihren Mastern umgerechnet. Dieselbe Umrechnung, also dieselben Zahlen; die Halde aller Ebenen lebte schon vorher bis zum Rückweg, die Spitze bleibt gleich. Gegenprobe am Modell nach der Vier-Strom-Bauart: 2 Schritte und 1 Schritt mit Zielmaß, beide Abdrücke und das Zielmaß gleich; Halde 13,5 → 1,7 s je Lernschritt (in jeder Messgruppe vorher rund 12 s), Speicherspitze 62 GiB.
- ⚑ **Kernspannen je Zielzeile** (`vierstrom_training --kerndatei <datei>`): je Zielzeile die Tokenbereiche des Kerns (`a-b`, durch Leerzeichen getrennt), wie sie eine Mappe aus ihrem Lernziel ableitet; gezählt wird ab dem ersten Kerntoken. Die Zeile `ZIELMASS` trägt dazu `kernverlust` (mittlerer Verlust der Kerntoken, das glatte Maß) und `kernrang1` (Kerntoken auf Rang 1 von allen). `--kern` bleibt als alte Form (eine Kernfolge, ab ihrem zweiten Token). Die Messwerte sind jetzt eine Struktur statt eines Tupels. Proben `kernspannen_aus_der_kerndatei_ab_dem_ersten_token` und die angepassten, Gegenprobe ohne Rangprüfung schlägt fehl.
- ⚑ **Gewicht der Entscheidungstoken im Lernverlust** (`Sammlung::kern_setzen`, `vierstrom_training --lernkern <datei> --kerngewicht K`): je Lernzeile die Kernspannen wie bei `--kerndatei`; an den Positionen, die ein Kerntoken vorhersagen, geht der Gradient des Kopfes K-fach (sättigend) in den Rückweg. Der normierte Schritt ist skaleninvariant, das Gewicht verschiebt nur die Anteile zwischen Kern und übriger Antwort. Probe `v2_gewicht_der_entscheidungstoken`: Gewicht 1 bitgleich mit ohne, Gewicht 8 anders, eine Spanne jenseits des Endes gleich ohne. Gemessen an einem 35B mit vier Strömen (10 Schritte, 48 Zielzeilen): Kernverlust 7,20 → 4,68 mit K = 8 gegen 5,69 ohne, Antwortverlust 3,73 gegen 3,79, Wache unverändert.
- ⚑ **Bester Stand nach dem Kernverlust** (`vierstrom_training --bester-nach kern|antwort`): Bei wenigen Kernzeilen springt die Zahl der Kerntreffer, der Kernverlust ist glatt. Mit `kern` entscheiden bei gleicher Trefferzahl er und die Geduld; die Zeile `BESTER STAND` nennt das Maß.
- ⚑ **Routing an den Entscheidungsstellen** (`vierstrom_training --routing <ordner>` mit `--lernkern`, `shardtraining::routing_mitschnitt_beginnen` und `_nehmen`): misst die Lernzeilen in Gruppen und schreibt für jede Position vor einem ersten Kerntoken die Wahl des Routers je Ebene (`wahl_<e>.bin`, `token.bin`, `kopf.json`) im Format von `expertenmitschnitt`. Daraus entsteht eine Expertenkarte aus den Experten, die an den Entscheidungen beteiligt sind (Kriterium wie bei ESFT), statt aus allen Antworttoken.
- ⚑ **`vierstrom_training` misst die Haltemenge in Gruppen** (`MYL_MESSGRUPPE`, Vorgabe 64): Die Messung rechnete alle Haltefolgen als eine Gruppe mit vollen Spuren; mit 583 Folgen belegte sie am 35B mit vier Strömen über 92 GB. Die Logits einer Folge hängen nicht an ihrer Gruppe: Gruppen zu 1 und zu 64 ergeben dieselbe Haltemenge und denselben Abdruck.

### v0.164.0 (2026-12-19, `integer-llm-kernels` 0.102.0, `integer-llm-runtime` 0.116.0): Training des Modells mit vier Strömen über mehrere Ebenen auf den Karten (Rückweg von Gemisch, Mischern und Rekurrenz auf der Karte, über mehrere Karten, bitgleich), nur trainierte Ebenen neu rastern; dazu die Aufmerksamkeit mit Auswahl im Stromweg über die Positionen geteilt, Spaltenteilung im Sammelkern, der Kopf im Strom der Karte, die N-Gramm-Ebene auf der Karte, bitgleich

- **Der Ordner der Beschleuniger heißt `ressourcen/beschleunigt`** (vorher `ressourcen/karten`, Modulpfad `ressourcen::beschleunigt`); Treiber, Kerne und Nachbau unverändert, nur Pfad und Name. Der Rechenweg im Testclient heißt weiter `karten`.
- ⚑ **Die Aufmerksamkeit der Bauart mit vier Strömen über die Positionen geteilt** (`stromweg.rs`, `kerne.cu`): Mit Blockauswahl rechnete je achtsamer Ebene ein Start mit einer Fadengruppe je Abfragekopf (`myl_aufmerksamkeit_wahl`, 16 Fadengruppen auf 84 Multiprozessoren; Zeitprofil an einem 35B dieser Bauart auf einer Karte bei rund 1800 Positionen: 101 µs je Ebene, 1,01 ms je Token). Jetzt die vier Starts der geteilten Aufmerksamkeit in einer Fassung mit Auswahl (`myl_achtung_punkte_w`, `_exp_w`, `_pv_w`, `_summe_w`, Nachbau Fälle 75 bis 78): n und die Quelle (Spiegel oder die zusammengelegten Positionen) liest jeder Start aus der Position auf der Karte, wie bisher der eine Kern, und bleibt so im aufgenommenen Ablauf. Das Gitter ist fest für kap2 = (k + 1) r Positionen, denn mehr sieht eine Abfrage nie (über der Grenze k r plus der angebrochene Block, darunter weniger als (k + 1) r); Abschnitte hinter n kehren sofort zurück, und alle vier Starts rechnen dieselbe Zahl der Abschnitte. Positionen je Abschnitt wie im Kartenweg (rund 160 Fadengruppen bei voller Auswahl, 32 bis 256; `achtung_abschnitt`). Dieselben Zahlen: Größtes, Summe mit Umlauf und die exakten int64-Summen hängen nicht an der Reihenfolge. `MYL_STROMWEG_ACHTUNG_GETEILT=0` nimmt den einen Kern.
- Probe: `blockauswahl_proben` rechnet jeden Fall (über der Grenze mit angebrochenem und eben vollem Block, Gleichstand an der Schwelle, unter der Grenze) zusätzlich geteilt zu 3 Positionen (mehrere Abschnitte, der letzte angebrochen) und zu 16 (einer); im Nachbau und auf beiden Karten grün. Gegenproben je Zeile rot: Zahl der Abschnitte in der Summe, Quelle der Punkte, Zeilenabstand der Exponenten, Quelle von P mal V, Rest des angebrochenen Blocks in `myl_wahl_n`.
- ⚑ **Spaltenteilung im Sammelkern** (Merkbit 0x1000 in `art`, `sammel_gruppe` in `kerne.cu`, `treiber::sammel_zeilen`): Für wenige lange int8-Zeilen rechnen alle vier Warps einer Fadengruppe an einer Zeile, jeder Faden jedes 128. Wort, die Summe im Warp und dann über die Warps im gemeinsamen Speicher; auch als Teilsumme (0x100). Exakte ganze Summen, also dieselben Zahlen. Vorher eine Zeile je Warp: das Ab der Torblöcke (260 Zeilen zu 4 mal 2048 Spalten) und der Router liefen mit 65 Fadengruppen auf 84 Multiprozessoren. Gesetzt nur im Stromweg (`kartenweg::tabelle_geteilt`, `spalten_teilen`: int8, kein Paar, ab 2048 Spalten, höchstens 1024 Zeilen; `MYL_SAMMEL_SPALTEN=0` schaltet ab): am 35B mit vier Strömen eine Karte 97,2 auf 100,3 Token/s, am Netzmodell im Kartenweg dagegen 142,0 auf 141,1 (abwechselnd je zweimal gemessen), dort also nicht. Die Kachel- und Tensorkerne des gebündelten Vorlaufs lassen das Merkbit liegen (sie maskieren auf das untere Byte), der allgemeine Stapelkern rechnet über denselben Rumpf. Probe `sammel_spalten_proben` (37 mal 1000 mit Rest hinter den 128 Fäden, 5 mal 2056 als Teilsumme an zwei Ziele, dahinter ein Auftrag ohne Merkbit) im Nachbau und auf beiden Karten grün; Gegenproben rot: Summe über die Warps, Schritt der Bahnen, zweites Ziel der Teilsumme, Zeilen je Gruppe in `treiber::sammel_zeilen` (ohne die Prüfung der Gruppenzahl in der Probe, damit die Kerne selbst beißen). 📌 Dieselbe Zeile in `sammel_zeilen` von `kerne.cu` biss nicht: Der Zweig mit Merkbit braucht die Zahl nicht; sie steht dort nicht.
- ⚑ **Der Kopf im Strom der Karte auch im Stromweg** (`Stromweg::rechnen`, wie im Kartenweg): Nach dem Schlusstorblock setzt jede Karte ein Ereignis (`e_ebenen`) und der Kopf startet gleich dort (`Kopfkarte::weg_starten`); K, V und Indexschlüssel kommen über den alten Standardstrom herunter, der nur auf das Ereignis wartet (`aus_holen_nach_ebenen`), während der Kopf rechnet; dann die Logits. Vorher ging der Eingang des Kopfes zum Wirt, der trug K und V nach und lud ihn für den Kopf wieder hinauf; die Karte stand dabei rund 150 µs je Token still (Zeitprofil). Mit zwei Karten bekommt die andere den Eingang über den Wirt (4 KB). `Stromweg::token` nimmt dafür den Kopf und gibt die Logits mit zurück; `vierstrom_token` nimmt sie (`vierstrom_auf_karten`), `vierstrom_durch` (gebündelte Wege) bleibt ohne Kopf. `MYL_STROMWEG_KOPF=0` schaltet ab. Am 35B mit vier Strömen eine Karte 100,9 auf 102,7 Token/s (abwechselnd je zweimal), Abdruck gleich; das Netzmodell (Kartenweg) unberührt.
- ⚑ **Blockauswahl und Aufmerksamkeit im gebündelten Vorlauf über alle Token** (Stromweg, `auswahl_stueck`): Bisher liefen je Token und Ebene sieben Starts (Vorbereiten, Wertung, Wahl, die vier der geteilten Aufmerksamkeit); bei 25 000 Token Vorlauf rund zwei Millionen Starts, die Karte wartete die Hälfte der Zeit auf den Wirt. Jetzt je Teilstück acht Starts: `myl_index_vorbereiten_stueck` (die Zeilen der Tafel sind aufeinanderfolgende Positionen; die Gruppe des Schlüssels liest die rohen Schlüssel eines Blocks aus den Zeilen der früheren Token und nur die vor dem Stück aus dem Ring, statt in den Ring zu schreiben), `myl_index_ring_stueck` (danach die letzten r rohen Schlüssel in den Ring), dann Wertung, Wahl und die vier Starts der Aufmerksamkeit als Hüllen in z (`myl_index_wertung_z`, `myl_index_waehlen_z`, `myl_achtung_*_w_z`). Jedes Token hat eigene Wertung, Wahl, Ablage und Teile (`Steil::auswahl_puffer`, 128 MB je Karte, eingeplant in der Größe der Stücke); Abschnitte zu 256 Positionen, die Parallelität kommt aus den Token. Die Ablage der geteilten Aufmerksamkeit hat dafür immer den Zeilenabstand kap2 (n bleibt im Weg mit Auswahl immer darunter, auch beim Dekodieren). Dieselben Zahlen. `MYL_STROMWEG_AUSWAHL_STUECK=0` rechnet Token für Token. Probe `auswahl_stueck_proben` (zwölf aufeinanderfolgende Positionen über die Grenze, Blöcke mit Rohschlüsseln teils vor dem Stück; erwartet die CPU Token für Token, auch Ring und Blockschlüssel am Ende) im Nachbau und auf beiden Karten grün; die neuen Hüllen in z prüft dazu `z_proben`. Gegenproben rot: Blockschlüssel nur aus dem Ring, Zeile um eins verschoben, Ring am falschen Platz, Zahl der Köpfe der Wertung.
- ⚑ **Tafeln mit bis zu 16 384 int8-Spalten auf den Kachel- und Tensorkernen** (`stapel_starten_ort`): Jedes Produkt eines Gewichts mit einem Byte der zerlegten Eingabe liegt unter 2^15, jede Teilsumme bei 16 384 Spalten also unter 2^29 (in int32); die Grenze 4096 stand nur in den Kommentaren als Annahme. Über 4096 Spalten nur, wo die zerlegten Eingaben in den Puffer passen (im Stromweg jetzt 48 MB statt 16). Vorher rechnete das Ab der Torblöcke (4 mal 2048 Spalten) im allgemeinen Stapelkern, 4,6 ms je 2048 Token. Probe: `stapel_proben` mit einem Auftrag zu 8192 Spalten an den Grenzen (Zeilen nur -128 und nur 127, ein Token nur -32768) im allgemeinen, Kachel- und Tensorkern.
- ⚑ **Die N-Gramm-Ebene auch im gebündelten Vorlauf auf der Karte**: Die CPU rechnet nur noch die Zeilen der Tabelle aller Token des Stücks (der Kontext schreitet der Reihe nach fort); sie kommen dicht hinauf und werden auf der Karte in die Plätze verteilt, der Puffer der Faltung hinauf und nach der Ebene zurück. Projektionen im Stapel, Normen und Tor als Hüllen in z (`myl_ngramm_tor_z`), die Faltung als Folge (`myl_ngramm_faltung_folge`: je Kanal ein Faden, der die Token der Reihe nach rechnet). Vorher die ganze Einbettung auf der CPU, Token für Token mit einer Kopie herunter und hinauf (bei 25 000 Token rund 8 s). Probe `N-Gramm: Faltung über drei Token` (daraus die Folge über `folge_proben`); Gegenproben rot (Folge rückwärts, Wert im Tor vertauscht; 📌 das Vertauschen von Schlüssel und Abfrage biss nicht, das Skalarprodukt ist symmetrisch).
- **Das Bild des Arbeitsbereichs im gebündelten Vorlauf auf der Karte verteilt** (`karte_gebuendelt`): aus dem Arbeitspuffer in jeden Platz, dann `x` (aus dem Sammelpuffer) und Position (aus den Listen) je Token mit dem Kopierkern; vorher baute die CPU je Stück das ganze Bild (bei 2048 Token 874 MB) und lud es hinauf, bei 25 000 Token zusammen 5,4 s. ⛔️ Die erste Fassung legte `x` und Positionen gemeinsam in die Listen (16 MB); bei 2048 Token passten die 32 MB nicht, und still lief der alte Weg (gefunden mit Zeitmarken: 410 ms je Stück vor der ersten Ebene). Jetzt 15 ms je Stück.
- ⚑ **Die Wertung der Blöcke auf den Tensor Cores** (`myl_index_wertung_tc`, im gebündelten Vorlauf): je Warp `mma m16n8k32` mit 16 Blockschlüsseln mal 32 Werten und 32 Werten mal 8 Spalten (die vier Abfrageköpfe zweier Token), beide in Bytes zerlegt; dieselbe ganze Zahl wie `myl_index_wertung` (die festen Glieder je Zeile und Spalte wie bei den Punkten der Aufmerksamkeit), danach je Token und Block die Summe von relu über die Köpfe. Ohne sm_80 rechnet `myl_mma_s8` über `dp4a`. Grenzen: vier Köpfe, kd durch 32 teilbar, höchstens 256 (sonst je Token); `MYL_STROMWEG_WERTUNG_TC=0` schaltet ab. Die Wertung wächst mit dem Quadrat der Länge (bei vollem Fenster je Token rund 25-mal so viele Blöcke wie bei 25 000). Probe: `auswahl_stueck_proben` zweimal (über die Grenze, Positionen 9 bis 20; länger, 33 bis 46, damit auch die unteren acht Zeilen der Kachel schreiben), mit der Wertung je Token in der Erwartung. Gegenproben rot: festes Glied der Spalte, Zeilenglied der unteren Zeilen, Partnerbahn, relu. 📌 Drei davon bissen erst, nachdem die Probe die Wertung selbst vergleicht (ein fester Versatz je Kopf ändert die Wahl nicht) und Blöcke über acht erreicht. ✗ Verworfen davor: eine Kachelung ohne Tensor Cores (Schlüssel einmal geladen) war langsamer, die Schlüssel kamen schon aus dem L2.
- **Das Einbetten je Stück auf mehrere Fäden** (`einbetten_viele`), **der Puffer der Faltung nur für das erste Token des Stücks kopiert** (`ngramm_karte_zeilen`).
- **Die Wahl der besten Blöcke: das Fach der k-ten Wertung über eine parallele Suffixsumme** (`index_waehlen_rumpf`) statt eines Fadens, der die 256 Fächer allein durchging (je Ziffernrunde). Bei 25 000 Positionen 28 → 19 µs je Wahl. Dieselbe Wahl. Probe `blockwahl_gross_proben` um den Fall ergänzt, dass die Fächer ab der Schwelle genau die noch zu nehmenden halten.
- **Ebenen ohne Abgleich und ganze Ebenen als ein Graph** (Stromweg): Liegen alle Experten einer Ebene auf der Karte, wartet der Wirt nicht auf ihren Router; der geteilte Experte legt die Wahl je Ebene ab (`wahl_alle`), und der Wirt zählt sie nach dem Token nach, vor dem Planen des Tauschs (dieselbe Zählung und Wahlspur, geprüft am Vergleich der Wahlspur). Eine Zustandsebene mit allen Experten auf der Karte wird als ein Graph aufgenommen (A, S auf Strom 1 neben B, C), statt in vier Graphen. Abschalten: `MYL_STROMWEG_NACHTRAG=0`, `MYL_STROMWEG_GANZ=0`.
- **Unabhängige Zweige der Erzeugung auf Strom 1 der Karte** (Stromweg, nur ohne den gebündelten Vorlauf): der geteilte Experte (Abschnitt S) neben Router und gewählten Experten (zusammen vor C), die z-Projektion der Zustandsschicht neben proj, Vorbereiten und Spalten (zusammen vor dem Ausgang), die Kette der Blockauswahl (Projektion, Vorbereiten, Wertung, Wahl) neben qkv (zusammen vor `AchtungVorbereiten`). Die Zweige schreiben getrennte Puffer; in den Graphen werden die Ereignisse zu Kanten. Abschalten: `MYL_STROMWEG_NEBEN=0`. Beim 35B mit vier Strömen auf einer Karte Erzeugung kurz 108,5 → 114,6, bei 25 000 Token 104,0 → 110,1 Token/s; dieselben Zahlen.
- **Die Ebenen beim Aufbau des Stromwegs auf mehreren Fäden** (`Stromweg::bauen`, höchstens acht je Karte): je Ebene Plan, Puffer und Matrizen; die Zeit lag beim Wirt (rund 14 000 kleine Kopien je Sekunde, der Kopierer der Karte zu einem Drittel belegt). Die Ebenen kommen in ihrer Folge zurück. Beim 35B mit vier Strömen auf einer Karte 4,7 → 3,4 s.
- **Die Norm im gebündelten Vorlauf mit 256 Fäden je Gruppe** (`NORM_Z_FAEDEN`, vorher 1024 wie beim Dekodieren): Dort zählt der Durchsatz; mit 1024 lief eine Gruppe je Multiprozessor.
- **P mal V der Aufmerksamkeit auf den Tensor Cores** (`myl_achtung_pv_rumpf`): je Fadengruppe [Köpfe × Positionen] mal [Positionen × d] mit `mma m16n8k32`; A trägt in Zeile g das hohe, in Zeile g + 8 das niedrige Byte der Wahrscheinlichkeiten von Kopf g, B die Werte in Bytes (oben mit, unten ohne Vorzeichen), also Σ w v = 65536 C1[g] + 256 (C1[g + 8] + C2[g]) + C2[g + 8], jede Teilsumme exakt in int32. Nur wenn alle Wahrscheinlichkeiten der Gruppe in [0, 65535] liegen, sonst der Weg darunter; dieselbe ganze Zahl. Die Zeilen der Positionen (über die Wahl) einmal je Abschnitt in den gemeinsamen Speicher, die Werte dann ohne Verzweigung geladen (vorher je Wert erst die Wahl, dann der Wert, nacheinander). Ein Bereich des gemeinsamen Speichers für beide Wege, `MYL_GRENZEN(256, 3)` am Kern des gebündelten Vorlaufs. Bei 25 000 Token P mal V 1,88 → 1,17 s.
- **Der skalare Schwanz der schnellen Norm einmal je Gruppe** (`rmsnorm_schnell_je`): Summe, Kehrwert, Stufe und Tafel rechnet ein Faden und legt Wert, Basis und Art im gemeinsamen Speicher ab, statt dass jeder Warp sie in 128 Bit mitrechnet (der Kern war an der Zahl der Befehle gebunden). Dieselben Zahlen.
- **Die Zeilen der N-Gramm-Tabelle im Stück auf mehreren Fäden** (`ngramm_karte_zeilen_viele`): die Kontexte der Reihe nach, die Zeilen parallel (bei 25 000 Token 0,59 auf 0,14 s).
- Gemessen am 35B mit vier Strömen (ein Durchgang, 128 Token, Abdrücke gleich dem Weg Token für Token bzw. dem vorigen Stand): 1672 Token eine Karte Vorlauf 232, Erzeugung 107,1 Token/s, zwei Karten 211 / 115,5; 24 889 Token eine Karte 939 / 103,0, zwei Karten 1354 / 111,0; volles Fenster (257 468 Token, zwei Karten) Vorlauf 1925, Erzeugung 94,3 (`245cb45a…`). Danach (alle Abdrücke gleich): 1672 Token eine Karte Vorlauf 286, Erzeugung 107,9, zwei Karten 246 / 116,3; 24 889 Token eine Karte **1032** / 104,0, zwei Karten **1512** / 111,6. Volles Fenster (257 468 Token, zwei Karten) Vorlauf 2053, Erzeugung 95,0, gleicher Abdruck. Mit den Zweigen auf Strom 1: 1672 Token eine Karte 287 / 114,6, zwei Karten 253 / 124,1; 24 889 Token eine Karte 1042 / 110,1, zwei Karten 1518 / 119,3. Endstand (alle Abdrücke gleich): 1672 Token eine Karte 290 / 115,9, zwei Karten 252 / 125,2; 24 889 Token eine Karte 1034 / 110,8, zwei Karten 1522 / 120,5; volles Fenster 2051 / 101,0.
- **Im gebündelten Vorlauf zuerst nur die Wahl herunter** (`experten_gebuendelt`): je Token k int32 statt Eingang des Gemischs und Wahl (bei 2048 Token 64 KB statt 8,4 MB je Ebene); den Eingang holt der Weg nur, wenn Experten fehlen und die CPU rechnet. Einsammeln bei 25 000 Token 1,1 auf 0,08 s.
- Gemessen eine Karte, 24 889 Token, Abdruck gleich (`84c4655d…`): Vorlauf 393 (nach dem Lesen über die Wahl) auf 533 (Blockauswahl im Stück), 538 (Bild verteilt), 593 (breite Tafeln), 715 (N-Gramm gebündelt), 743 (nur die Wahl herunter), 871 (Bild wirklich auf der Karte verteilt), 878 (Einbetten verteilt), 920 Token/s (Wertung auf den Tensor Cores); 3139 Token 373, 1672 Token 232; 3139 Token 341, 1672 Token gleich (`8b6398f9…`, `d906a23e…`).
- ⚑ **Die geteilte Aufmerksamkeit liest über die Wahl** (`myl_achtung_punkte_w`, `myl_achtung_pv_w`): Über der Grenze der Blockauswahl liest Platz i die Zeile `wahl[i]` des Spiegels; das Zusammenlegen der gewählten Positionen (`myl_index_sammeln`, je Token und Ebene rund 4,2 MB, bei 25 000 Token Vorlauf rund 1 TB) fällt im Stromweg weg, es bleibt nur für den einen Kern je Kopf. Die Rümpfe `myl_achtung_punkte_rumpf` und `myl_achtung_pv_rumpf` nehmen dafür eine Indexliste und den Zeilenabstand des Spiegels (ohne Liste wie bisher). Dieselben Zahlen. Gegenproben rot (Punkte bzw. P mal V ohne die Wahl). Gemessen eine Karte, Abdrücke gleich: 3139 Token Erzeugung 100,5 auf 104,5 Token/s; 24 889 Token Vorlauf 374 auf 393, Erzeugung 101,5 auf 102,7.
- ⛔️ **Der gebündelte Vorlauf des Stromwegs auch auf einer Karte** (`Stromweg::stapel`): Der Weg hat einen Zweig für eine Karte, aber der Eingang ließ nur zwei Karten herein; eine Karte rechnete den Vorlauf Token für Token. Jetzt nimmt er eine oder zwei Karten, das Fließband (Token für Token über zwei Karten) bleibt zwei vorbehalten. Gemessen am 35B mit vier Strömen auf einer Karte, Abdrücke gleich: 24 889 Token Vorlauf 111 auf 374 Token/s (`84c4655d…`), 1671 Token in 3,4 s (`d906a23e…`). Zeiten bei 25 000 (`MYL_STROMWEG_ZEIT=1`): Schritte Token für Token (Aufmerksamkeit, Blockauswahl, Zustand) 24,6 s, Experten 20,5 s.
- ⚑ **Der Normkern mit weniger Befehlen** (`kerne.cu`, gemessen mit ncu: die Norm je Strom, vier Fadengruppen zu 1024 Fäden für je 2048 Werte, 9,3 µs, an der Zahl der Befehle gebunden, rund 400 je Element): (1) die Stufe der Wurzeltafel (`rms_stufe`): das kleinste gerade q mit `(m >> q) <= groesst` ab der Schranke `bits(m) - bits(groesst)` (aus `m >> q <= groesst` folgt sie, und die Bedingung wächst in q), höchstens ein Schritt statt bis zu rund 30 Schritten in 128 Bit in jedem Faden; an allen drei Stellen (schneller und langsamer Weg, Residual-Norm); (2) die Werte je Faden als Vorlagenparameter 2, 4 oder 8 nach Zeilenlänge und Fäden (`rmsnorm_schnell_je`): Die abgerollten Schleifen liefen sonst auch durch leere Durchläufe, bei 1024 Fäden und 2048 Werten sechs von acht. Dieselbe Rechnung. 102 468 auf 76 740 Befehle, 9,3 auf 8,2 µs. Gegenproben rot (Start der Suche um eins zu hoch, ungerade Stufe). 📌 Die erste Fassung begann zwei unter der Schranke; die Gegenprobe „Start um eins zu hoch“ konnte deshalb nicht beißen. Gemessen (1672 Token, ein Durchgang, Abdrücke gleich): 35B mit vier Strömen eine Karte 104,1 auf 106,3 Token/s, zwei Karten 114,5; das Netzmodell eine Karte 142,3 auf 143,4, zwei Karten 182,5 (die Norm steckt auch in Residual-Norm, Zustand und Aufmerksamkeit).
- ⚑ **Die N-Gramm-Ebene auf der Karte** (Stromweg, `Ngplan`): Vorher holte der Wirt den Zustand vor der N-Gramm-Ebene herunter, rechnete die ganze Einbettung (Projektionen über den Ressourcenverteiler, der dabei auf die ganze Karte wartete) und lud das Ergebnis wieder hinauf; die Karte stand je Token rund 350 µs still. Jetzt bleiben nur die Zeilen der Tabelle (sie liegen im Arbeitsspeicher) auf der CPU: Am Tokenanfang gehen sie (`E` Werte) und der Puffer der Faltung hinauf, der Kontext schreitet dort fort (`ngramm_karte_vorbereiten`). Auf der Karte, im aufgenommenen Ablauf der Ebene: Schlüssel und Wert im Sammelkern, die drei Normen je Strom im Normkern, dann zwei neue Kerne: `myl_ngramm_tor` (je Strom das exakte Skalarprodukt, die Vorzeichenwurzel `sign(g) sqrt(|g| / sqrt(H))` mit ganzzahliger Wurzel in 128 Bit wie `vierstrom::vorzeichenwurzel`, Sigmoid, mal Wert) und `myl_ngramm_faltung` (je Kanal ein Faden: die Faltung mit Abstand aus dem Puffer in derselben Lage wie `Abstandsfaltung`, der Puffer rückt auf der Karte, SiLU zerlegt, die Summe einmal gerundet; Nachbau Fälle 79 und 80). Nach der Ebene ein Ereignis; am Ende der Karte kommt der Puffer zurück in den Zustand der CPU, die Wahrheit bleibt dort (`Abstandsfaltung::verlauf`, `verlauf_setzen`). Der gebündelte Vorlauf rechnet die Ebene weiter auf der CPU. `MYL_STROMWEG_NGRAMM_KARTE=0` schaltet ab. Probe `ngramm_proben` (Tor wie im Modell und ein kleiner Fall mit `c_q16 = i32::MAX`, in dem ein Runden der Wurzel um eins ankommt; Ströme mit g null, sicher negativ, sicher positiv; Faltung mit gefülltem Puffer, Puffer nachher verglichen) im Nachbau und auf beiden Karten grün; sieben Gegenproben rot (Vorzeichen, Runden der Wurzel, Runden des Produkts, Rücken und Füllen des Puffers, feinste Skala, Skala der Gewichte). Gemessen am 35B mit vier Strömen (abwechselnd, Abdruck gleich): eine Karte 102,0 auf 104,1 Token/s, zwei Karten 112,6; 3139 Token eine Karte 98,6 auf 100,5 (`8b6398f9…`).
- **SiLU nach dem Schreiben im Sammelkern** (Merkbit 0x2000 in `art`, nur int8, `sammel_schreiben` in `kerne.cu`): die Zeile wie bisher auf int16, dann `silu_zerlegt` wie `myl_strom_silu`; `hilf` zeigt auf die Tafel der Sigmoid und sechs Zahlen. Der Stromweg rechnet das Ab der Torblöcke beim Dekodieren so (`Torplan::ab_silu`, dieselben Gewichte, eine zweite Tafel), ein Start weniger je Torblock; der gebündelte Vorlauf nimmt weiter Tafel und Kern getrennt (seine Kachelkerne kennen das Merkbit nicht; `Kartenweg`-Stapel schickt solche Tafeln in den allgemeinen Kern). `MYL_STROMWEG_VERSCHMELZEN=0` schaltet ab. Gewinn klein: 99,7 auf 100,3 Token/s (Zeitprofil: der Start `myl_strom_silu` fällt weg, 145 µs je Token, das Ab braucht 79 µs mehr; die Lücken zwischen den Starts bleiben, sie hängen nicht an der Zahl der Starts). Probe `sammel_silu_proben` (Zeile je Warp, Spaltenteilung, dahinter ein Auftrag ohne Merkbit) im Nachbau und auf beiden Karten grün; Gegenproben rot (SiLU weg, eine Zahl vertauscht, je Zweig das Merkbit übergangen).
- Probe `rmsnorm_breit_proben`: ein Fall mit je Zeile einer einzigen größten Skala, nie im ersten Warp (die Fäden 511, 211, 935 und 635); ohne ihn fiel eine Reduktion, die das Größte nur im ersten Warp sucht, nicht auf.
- Gemessen an einem 35B dieser Bauart (128 erzeugt, ein Durchgang, jeweils gegen den einen Kern): 1672 Token Prompt eine Karte 92,1 auf 97,5 Token/s, zwei Karten 98,7 auf 104,6 (Abdruck `d906a23e…`); 3139 Token, Auswahl aktiv, eine Karte 88,5 auf 93,6 (`8b6398f9…`, beide gleich); 24 889 Token, zwei Karten, Erzeugung 93,5 auf 100,2 und gebündelter Vorlauf 500 auf 586 Token/s (`84c4655d…`, beide gleich). Mit der Spaltenteilung dazu (1672 Token): eine Karte 100,5, zwei Karten 108,9 Token/s, Abdruck `d906a23e…`; Netzmodell eine Karte unverändert 142 (`1ab243c8…`).
- ⚑ **Neue Puffer auf der Karte genullt** (`Karte::nullen`, `cuMemsetD8_v2`, im alten Standardstrom wie das Hinauf; ohne die Funktion, also bei AMD und im Nachbau, wie bisher ein Hinauf von Nullen): `Wegkarte::puffer` lud die Nullen als Puffer aus nicht festgehaltenem Speicher hinauf. Der gebündelte Vorlauf des Stromwegs legt seine Stapelpuffer je Aufruf an, und der Client ruft ihn je Fenster zu 512 Token (`VORBEREITUNGSFENSTER`); bei einem 35B mit vier Strömen stand die Karte dabei rund 66 ms je Fenster still. Der festgehaltene Wirtspuffer des gebündelten Vorlaufs bleibt außerdem über die Aufrufe stehen (`Stromweg::wirt_vorrat`, vorher je Aufruf angelegt und freigegeben, rund 10 ms). Gemessen am 35B mit vier Strömen, 9 827 Token ab Position 0 im zweiten Durchgang, eine Karte, Fenster zu 512: 9,35 auf 7,98 s (in einem Aufruf 7,88 auf 7,64 s), Abdrücke gleich. Probe `ein_neuer_puffer_ist_ganz_null` (vorher hing keine Probe an genullten Puffern; ein falscher Wert und ein halbes Nullen fielen nicht auf).
- `bench_probe`: `MYL_BENCH_PRAEFIX=N` (die ersten N Token ungemessen vorher), `MYL_BENCH_KUERZEN=1` (erst der ganze Text, dann auf N gekürzt; mit rekurrentem Zustand nur auf null) und `MYL_BENCH_FENSTERWEISE=N` (der gemessene Vorlauf in Fenstern zu N Token wie im Client). 📌 Der bisherige Vorlauf je Sekunde enthält beim ersten Aufruf rund 5 s Aufbau; er sagt über einen fortgesetzten Verlauf wenig.
- ⚑ **Training in vier Bit** (`Gewichtsform::Vierbit`, `trainingsschritt::vierbit_aus_master`, `shardtraining::gewicht_wie_quelle`): Trägt ein Artefakt Vierbitexperten, trainieren sie in ihrer Form. Je Gruppe von 128 sieht die Rechnung nur die 16 Stufen `a * q + b` des Gitters der Quelle, auf deren Zeilenshift; Gitter und Shift bleiben fest, gelernt werden die Codes (Straight-Through auf den Master). Der Code ist die nächste Stufe ohne Division (`naechster_code`), ein Gleichstand nimmt den kleineren, ein Schritt null gibt null. Fest, weil das Gitter mit GPTQ und der Kovarianz der Aktivierungen gewählt ist und eine Neuableitung aus den Mastern vor dem ersten Schritt Güte kostete; so ist der Start bitgleich (gemessen am 35B in vier Bit: null Schritte ergeben über `stand_ins_artefakt` ein Byte für Byte gleiches Artefakt). Router, geteilter Experte und Mischer bleiben int8; dichte Ebenen eines Vierbitartefakts trainieren int8. `trainingsguete --int8` und `stand_ins_artefakt --int8` holen den bisherigen Weg zurück (beide brauchen denselben Schalter, der Stand sagt die Form nicht). ⚠️ Eine Gitterstufe ist mehrere int8-Einheiten breit: Nach zwei Schritten bewegten sich am 35B rund 1 % der int8-Gewichte, von den Vierbitwerten 3,6 Millionstel.
- `stand_ins_artefakt` schreibt Vierbitmatrizen gepackt (`vierbit_g128`, Codes und Gitter, exakt über `vierbit::packen`). 🐞 Schrieb ein Stand eine Vierbitmatrix als int8, blieben `gitter_file` und `gitter_hash` im Manifest stehen und die alte Gitterdatei wurde mit verlinkt; jetzt fallen sie weg.
- ⚑ **Rückwege der Bauart mit vier Strömen, erste Bausteine** (`kernels/src/vierstrom_rueckweg.rs`): `einspeisen_rueckwaerts` (`x_neu = x + t_s · aus`: Identität, `d_aus = Σ_s t_s·d`, `dt_s = Σ_j aus_j·d` exakt auf der feinsten Skala von `aus`), `faktoren_rueckwaerts` (`t = 2σ(roh)`, Ableitung `t(1 - t/2)`), `mischen_rueckwaerts` (`ein = Σ_s σ(u)·xn`: `dxn = σ·d`, `du = d·xn·σ(1-σ)`), `silu_zerlegt_rueckwaerts` (`σ(1 + x(1-σ))` aus derselben Sigmoidtafel wie vorwärts; ⛔️ nicht die Gradiententafel der SiLU-Tabelle, denn der Torblock rechnet die Zerlegung). Gradienten als `i32` auf mitgeführter Skala, Summen in `i64`/`i128`, nur `rshift_round`. Proben: endliche Differenzen am ganzzahligen Vorwärtsweg je Baustein (2 bis 5 %, an den flachen Rändern der SiLU absolut, weil dort die Tafel die Messung begrenzt) und eine Skalenprobe; fünf Gegenproben (falsche Ableitung, vergessene Skala je Kanal, falscher Kanal) werden alle rot.
- ✅ **`shardtraining::vierstrom_letzte_ebene_lernen` (Stufe V1b)**: Bei der Bauart mit vier Strömen lernt neben dem Gemisch auch der Mischer der letzten Ebene (Aufmerksamkeit q, k, v, o). Vorwärts Torblock mit Spur, `vorwaerts_der_aufmerksamkeit` über die Folge (Ausgang auf den Skalen des Mischers), Einspeisen; der Zustand vor dem Gemisch kommt aus diesem eigenen Weg, denn ab dem zweiten Schritt gilt der Abgriff aus den alten Gewichten nicht mehr. Rückwärts je Position Eingang des Gemischs → Torblock vor dem Gemisch → plus Identität → `einspeisen_rueckwaerts` → `dL/do`, nach der Folge `gradienten_der_aufmerksamkeit_aus_gradient`. Dazu `vierstrom_abgriffe` (Eingang und Mitte je Position, Karte oder CPU), `vierstrom_eingang_und_mitte`, Typ `Folgenzustaende`. Probe `die_letzte_ebene_lernt` am Zufallsmodell: vor dem Schritt derselbe Verlust wie V1a, danach 11,548 → 7,398 in vier Schritten (V1a 11,440); Gegenprobe mit umgedrehtem Gradienten des Mischers: der Verlust steigt, die Probe wird rot.
- ✅ **`vierstrom_training --mischer`** (Stufe V1b), **`--je-durchgang N`** (Minibatch, umlaufend). Ohne Schritte und ohne Rauschen wird die Haltemenge nicht gemessen.
- ⚑ **`Fortschreibung::Messen`**: Die Stufen V1a und V1b rechnen damit nur die Logits, ohne Rückweg (die Haltemenge in `vierstrom_training`). Probe `messen_gleich_lernen`: dieselben Logits wie der Lernweg. Nebenbei wird die Spur des Torblocks vor dem Gemisch nur noch einmal gerechnet.
- 🐞 **`vierstrom_training --rauschen` störte vor der Messung „vorher“**: Vorher und nachher sahen dieselben gestörten Gewichte, der Rauschnullpunkt war immer +0,000 %. Jetzt wie in `trainingsguete` nach der Messung.
- ✅ **Stufe V2: mehrere Ebenen der Bauart mit vier Strömen** (`shardtraining::vierstrom_ebenen_lernen`, `vierstrom_training --ebenen N [--mischer]`): Ab dem Eingang der Ebene `L-N` (Abgriff, `vierstrom_abgriffe_ab`) rechnet das Training jede Ebene über die Folge selbst mit Spur (Torblock, Mischer als Aufmerksamkeit oder Zustand, Einspeisen, Gemisch, Einspeisen auf den Eingang der nächsten Ebene) und läuft Ebene für Ebene zurück; `dx = einspeisen_rueckwaerts(dx_mitte).dx + torblock_rueckwaerts(vor_mischer, dEin, dt)` geht als Gradient nach dem Ausgang in die Ebene darunter. Die Mischerhälfte (`mischerhaelfte_vorwaerts`/`_rueckwaerts`) ist eigene Funktion und Prüfzugang (`Mischerhaelftenprobe`). Der Abgriff auf der Karte nimmt den Eingang einer wählbaren Ebene (`abgriff_beginnen(ebene)`, `vierstrom_abgriff_ab`), der Weg auf der CPU ebenso (`vierstrom_eingang_ab`). Proben am Zufallsmodell: `v2_gleich_v1b` (eine Ebene: Logits und Abdruck gleich V1b), `v2_zwei_ebenen_lernen` (vor dem Schritt die Logits der Inferenz durch einen Zustandsmischer hindurch, Verlust 11,548 → 6,955 gegen 7,398 mit einer Ebene), `v2_nur_die_untere_ebene` (Gegenprobe mit umgedrehten Summen steigt), `v2_eingangsgradient_gegen_differenzen` (Steigung 0,92, Zusammenhang 0,99), `mischerhaelfte_gegen_differenzen` (Aufmerksamkeit 0,95 / 0,999; Mutationen ohne bzw. doppelter Torblockanteil rot).
- 🐞 **Der Gradient nach dem Eingang eines Mischers rundete weg.** `zustandstraining::rueckwaerts` und `gradienten_der_aufmerksamkeit_aus_gradient` geben ihn auf `act_frac` (14 Bit an der Bauart mit vier Strömen); am Zustandsmischer war er gegen endliche Differenzen fast überall 0 oder 1, der Weg durch die Schicht stumm. Neu `zustandstraining::rueckwaerts_eingang_auf` und `trainingsschritt::gradienten_der_aufmerksamkeit_eingang_auf` mit wählbarer Skala (die alten Funktionen rufen sie mit `act_frac`, bitgleich wie bisher). Der Vierstromweg holt ihn auf `VIERSTROM_G_FRAC = 24` (vorher 16), und die Mischer rechnen rückwärts auf dieser Skala als Bus (auf `aus_frac`, 18 Bit, lief der Zustandsmischer bei realistisch kleinen Gradienten innen leer); die normierten Schritte hängen an keiner der beiden. Am Zufallsmodell lernt die untere von zwei Ebenen allein danach 11,548 → 10,844 statt → 11,177.
- **`vierstrom_rueckprobe`** (neu): der Rückweg der Mischerhälfte einer Ebene am echten Modell, gegen den Gradienten wie `zustandsrueckprobe` (ein Achtel der Einträge, ohne das oberste Prozent) und in zufälligen Richtungen senkrecht zum Identitätsweg; `--klein K` verkleinert den Ausgangsgradienten. Gemessen an einem 35B dieser Bauart: Zustand (Ebene 38) 1,06 / 1,20 / 1,14 bei Schritt 1 / 2 / 4, Aufmerksamkeit (Ebene 39) 0,74 bis 1,01. ⚠️ Der Zustandsmischer des Zufallsmodells springt (leise Wertköpfe, Stufen der SiLU-Tabelle) und taugt nicht für Differenzenproben.
- ⚑ **Rekurrenz des Zustands rückwärts auf der Karte** (Kern `myl_zustand_rueck`, `beschleunigt::rueckweg::zustand_koepfe_rueckwaerts`; `zustandstraining` geteilt in `mitte_vorne`, `rekurrenz_rueckwaerts`, `mitte_hinten`): je Paar aus Folge und Wertkopf ein Block, dieselbe Rechnung wie `zustandsrueckweg::kopf_rueckwaerts` (gehaltene Zustände, Abschnitte von hinten neu gerechnet, Summen exakt in `__int128`), alle Folgen und Köpfe einer Ebene in einem Aufruf; ohne Karte oder bei Fehlern der CPU-Weg wie bisher. Probe `zustandsrueckweg_der_karte_gleich_der_cpu` (Köpfe 16 × 16 und 128 × 128, Folgen 1 bis 40, Zerfälle über 1), Gegenprobe mit verschobener Rundung rot. Am 35B mit vier Strömen (8 Folgen, 4 Ebenen, zwei Karten) gleicher Abdruck, Mischer rückwärts 8,4 → 4,7 s.
- ⚑ **Nur einige Ebenen neu rastern** (`scripts/build_vierbit.sh` mit `VIERBIT_EBENEN=A-B` und `VIERBIT_BASIS`, neues `scripts/ebenen_einsetzen.py`): Der Gitterbau rechnet nur die Ebenen A bis B (auf die Teile verteilt, je Teil weiter vier Fäden, also dieselben Zahlen je Ebene) und setzt sie in ein vorhandenes Vierbitartefakt ein; Gewichtsdateien als Hardlinks, Manifest und `weights_hash` neu. Für die Kette in zwei Stufen, wenn ein Training nur die oberen Ebenen verändert hat (am 35B mit vier Strömen dauerte der Bau aller 40 Ebenen knapp drei Stunden). Probe: Basis plus die Ebenen 36 bis 39 eines trainierten Artefakts ist wertgleich zu diesem (0 Tensoren anders); Gegenprobe mit 37 bis 39: 172 Tensoren anders. `VIERBIT_PROBE` läuft über denselben Weg (eine Ebene).
- ⚑ **`vierstrom_training --erster-schritt S`**: Die Durchgänge zählen ab `S` (Lernfolgen ab `S·N`, Zufallsfolge des stochastischen Rundens von Schritt `S`), damit ein Lauf mit `--stand-lesen` dort fortsetzt, wo der vorige aufgehört hat. Ohne den Schalter dieselben Zahlen wie bisher.
- ⚑ **Torblock als Stapel und Mischergewichte einmal je Gruppe** (`torblock_mit_spur_stapel`, `shardtraining::mischergewichte`): Die Torblöcke vor Mischer und Gemisch rechnen ihre drei Projektionen über alle Positionen einer Folge in einem Aufruf, die Norm je Zeile über den Fadenpool; die Mischergewichte werden je Ebene und Gruppe einmal aus den Mastern umgerechnet statt je Folge (Spuren teilen sie über `Arc`). Neue Probe `der_torblock_als_stapel_gleicht_dem_je_zeile` (Ausgang, Faktoren, ganze Spur; Gegenprobe mit verschobener Skala rot). Am 35B mit vier Strömen Mischer vorwärts 4,2 → 3,1 s, dieselben Zahlen.
- ⚑ **Mehr Fäden im Rückweg mit vier Strömen**: der Kern der Aufmerksamkeit rechnet die Folgen einer Gruppe gleichzeitig (vorher je Folge nur über die KV-Gruppen, am 35B mit vier Strömen zwei), die Torblöcke vor Mischer und Gemisch je Position über den Fadenpool (innen rechnet der Pool dann der Reihe nach). Dieselben Zahlen; am 35B mit vier Strömen (8 Folgen, 4 Ebenen, zwei Karten) Aufmerksamkeit rückwärts rund 4,6 → 0,85 s, Gemisch rückwärts 8,5 → 5,9 s, Mischer rückwärts 10,8 → 8,3 s.
- ⚑ **Mitte des Zustands und Faltung rückwärts verteilt** (`zustandstraining`, `faltung::rueckwaerts`): SiLU-Tor, torgesteuerte Norm und Einheitslänge von q/k je Token über den Fadenpool, die Faltung je Block von 64 Kanälen; jede Aufgabe schreibt nur ihre eigenen Zeilen bzw. Spalten, Summen der Gammas exakt in i64. Dieselben Zahlen (Proben unverändert).
- ⚑ **Aufmerksamkeit rückwärts über die Gruppe** (`trainingsschritt::gradienten_der_aufmerksamkeit_gruppe`): o und q/k/v je Matrix ein Stapel über alle Positionen aller Folgen, der Kern (Tor, Aufmerksamkeit, Drehung, QK-Normierung) je Folge; Gewichtsgradienten als exakte i64-Summe. `gradienten_der_aufmerksamkeit_eingang_auf` ist jetzt die Gruppe mit einer Folge und sättigt danach wie bisher (dieselben Zahlen). Der Mischer der letzten Ebene in V1b nimmt ebenfalls die ungekappte Summe, damit V1b und V2 bitgleich bleiben. 📌 Am Zufallsmodell war das Kappen je Folge auf int32 aktiv und wirkte wie ein Schritt nach dem Vorzeichen (4 Schritte 7,41 statt 9,83 ungekappt); am echten Modell lernen beide gleich gut (8 Schritte, Haltemenge −11,03 % gegen −11,07 % gekappt).
- ⚑ **Unabhängige Projektionen gleichzeitig auf mehreren Karten** (`beschleunigt::rueckweg::projektion_stapel_auf`): die vier Eingangsprojektionen des Zustands und q/k/v der Aufmerksamkeit je in einem Faden, reihum auf die bereiten Karten (bei einer Karte nacheinander, die Sperre der Karte ordnet); jede schreibt nur ihre eigene Summe, dieselben Zahlen. Kerntests und Proben grün; Am echten Modell bitgleich mit einer und zwei Karten (Mischer rückwärts 16 → 14,7 s).
- ⚑ **Mischer rückwärts über die Gruppe** (`zustandstraining::rueckwaerts_gruppe`, `shardtraining::mischerhaelften_rueckwaerts`): Der Zustandsmischer rechnet out_proj und die vier Eingangsprojektionen je Matrix als einen Stapel über alle Token aller Folgen einer Gruppe, die Mitte (SiLU-Tor, Norm, Rekurrenz, qk-Norm, Faltung) je Folge (die Aufmerksamkeit folgt im Eintrag darüber). Die Mischergradienten gehen als exakte Summe über die Gruppe in die Sammlung (vorher je Folge auf int32 gekappt); über 8 Schritte lernt das gleich gut (Haltemenge −11,12 % gegen −11,07 %). Am 35B mit vier Strömen (8 Folgen, 4 Ebenen): Zustand je Ebene rund 7 → 2,8 s, Mischer rückwärts 31 → 16 s; ein Schritt senkt die Haltemenge um 0,46 % (vorher 0,13 %). 📌 Am Zufallsmodell lernt die untere Ebene allein damit schwächer (das Kappen je Folge hatte Ausreißer gedämpft); die Proben bleiben grün.
- ⚑ **Weniger Umweg um die Karte** (gemessen an einem 35B mit vier Strömen, 8 Folgen, 4 Ebenen mit Mischern, ein Schritt; Zeitspur `MYL_V2_ZEIT` jetzt mit Hinauf, Kernen, Herunter und Aufaddieren des Kartenwegs, `beschleunigt::rueckweg::zeit_nehmen`): Die Kerne rechnen 1,3 s, der Rest war Übertragung und Speicher. `matrix_rueckwaerts(…, ueberschreiben, …)`: Ist die Summe des Aufrufers neu, kommt `dL/dW` direkt hinein statt über Zwischenfeld und Addition (📌 nicht durch Nachsehen: das Lesen frisch belegter Seiten band sie an die Nullseite, herunter 10 → 30 s); `Sammlung::addiere_i64_eigen`/`Fortschreibung::tue_i64_eigen` übernehmen neue Summen als Feld (0 − g an Ort und Stelle), Fortschreibung 11,8 → 2,2 s; große Summenfelder mit `MADV_HUGEPAGE` (`nullfeld_gross`), herunter 18 → 12 s; 📌 den Kopf je Position über den Fadenpool zu rechnen (9 → 2,7 s) lieferte falsche Logits, weil sich gleichzeitige Aufrufe die Logits der Karte teilen (Haltemenge vorher 40,2 / 38,4 / 34,6 statt 25,06); zurückgenommen, gefunden durch den Abgleich Karte gegen CPU. Stattdessen geteilt (`vierstrom_kopf_logits` der Reihe nach, `vierstrom_kopf_rueckwaerts` über den Fadenpool): derselbe Abdruck wie auf der CPU (`e29c0900…`), Kopf 9 → 4,6 s. Der Router im gebündelten Rückweg ebenfalls als ein Stapel auf der Karte (begrenzte Variante, wie `nach_grad` je Position): derselbe Abdruck, Gemisch rückwärts 30,5 → 16,5 s. 📌 Herunter über den festgehaltenen Zwischenpuffer mit Kopie war langsamer (12 → 16 s), nicht übernommen.
- ⚑ **Alle bereiten Karten im Rückweg des Gemischblocks** (`beschleunigt::rueckweg::bereite_karten`): die Experten reihum auf die Karten, je Karte ein Faden; die Summen eines Experten gehören nur ihm und werden in fester Reihenfolge zusammengeführt, also dieselben Zahlen bei einer wie bei mehreren Karten. Eine zusätzlich gesteckte Karte rechnet beim nächsten Start ohne Einstellung mit (Grenzen wie bisher über `CUDA_VISIBLE_DEVICES` bzw. die Kartenauswahl). `Sammlung::addiere_i64` addiert große Summen in Stücken auf mehreren Fäden (elementweise, dieselbe Zahl).
- `beschleunigt::rueckweg::matrix_rueckwaerts` nutzt die behaltenen Puffer der Karte (`Vorrat`, unter ihrer Sperre) statt je Aufruf sechs eigener Belegungen; Kernprobe grün, Abdruck unverändert, Schritt 1:35 → 1:30 min.
- ⚑ **Projektionen der Mischer-Rückwege gebündelt** (`ressourcen::beschleunigt::rueckweg::projektion_stapel` mit Schalter `setzen`, gesetzt von `shardtraining::karte_rueckwaerts_setzen`): Aufmerksamkeit (o_proj vorne, q/k/v hinten, je Matrix ein Stapel über alle Positionen, gedrehte Eingaben wie bisher) und Zustandsschicht (out_proj, in_proj qkv/z/b/a; `zustandstraining::projektion_rueckwaerts_stapel` ersetzt die Fassung je Token). Ohne Karte je Position auf der CPU, dieselben Zahlen; die Summe der Karte geht erst in eine eigene und dann in die gemeinsame (eine ausfallende Karte füllt sie nicht halb). Am 35B mit vier Strömen derselbe Abdruck (`1911f922…`), Rückweg Aufmerksamkeit 18,5 → 5,1 s, Zustand 27 → 6,5 s; der Schritt (8 Folgen, 2 Ebenen, mit Mischern) 6:26 → 1:35 min. Kerntests und Runtime-Tests grün.
- ⚑ **Gemischblock vorwärts gebündelt** (`gemischbloecke_vorwaerts_stapel`): Router je Position, je Experte alle Positionen der Gruppe durch gate/up und down mit `linear_w8a16_stapel_viele` (Karte ab der Schwelle, sonst CPU, dieselben Zahlen), SiLU-Produkt, Mischen und Tor des geteilten Experten je Position; die Umrechnung der berührten Experten auf mehreren Fäden (`halde_fuellen`). `v2_gleich_v1b` (V1b rechnet je Position) bleibt bitgleich; am 35B mit vier Strömen derselbe Abdruck, Gemisch vorwärts 21 → 2,7 s (8 Folgen, 2 Ebenen), der Schritt 6:26 → 2:32 min. 📌 Den Rückweg der Mischer je Folge parallel zu rechnen machte ihn langsamer (52 → 63 s; der Zustandsrückweg verteilt schon über die Köpfe, verschachtelt rechnet er seriell); nicht übernommen.
- ⚑ **V2 rechnet Ebene für Ebene über eine Gruppe von Folgen** (beim Sammeln und Messen alle Folgen des Aufrufs, bei `Sofort` jede Folge für sich): Der Gemischblock geht rückwärts für alle Positionen aller Folgen in einem Aufruf (auf der Karte rund 100 statt 7 Positionen je Experte); Router, Experten und geteilter Experte gehen einmal je Gruppe **ungekappt** in die Sammlung (`Fortschreibung::tue_i64`, `Sammlung::addiere_i64`; vorher je Folge auf int32 gekappt). V1 gibt seine Summen ebenso ungekappt weiter, je Folge exakt addiert dieselbe ganze Zahl; `v2_gleich_v1b` bleibt bitgleich, die Abdrücke beider Stufen ändern sich dadurch. Gemessen an einem 35B mit vier Strömen (8 Folgen, 2 Ebenen, ein Schritt): derselbe Abdruck mit und ohne Karte (`1911f922…`), Rückweg des Blocks 208 → 20,6 s, der ganze Lauf 6:26 → 3:15 min.
- ✅ **Rückweg des Gemischblocks auf der Karte** (`ressourcen::beschleunigt::rueckweg::matrix_rueckwaerts`, Kerne `myl_rueck_gx` und `myl_rueck_gw`; Runtime `gemischbloecke_rueckwaerts_stapel`, `mlp_rueckwaerts_stapel`; `vierstrom_training --karte-rueckwaerts`): je Experte alle Positionen einer Folge gebündelt, `dL/dx` exakt in 128 Bit wie `gx_spalten`, `dL/dW` in int64 (wahlweise je Produkt begrenzt wie `linear_backward_begrenzt`); SiLU-Ableitung, Router und die sättigenden Summen in derselben Reihenfolge auf der CPU. Probe `rueckweg_der_karte_gleich_der_cpu` auf einer echten Karte grün (exakt und begrenzt, drei Umskalierungen), Gegenprobe (abschneidend statt gerundet geschoben) rot; am 35B mit vier Strömen derselbe Abdruck mit und ohne Karte (`4bc43c3d…`), Rückweg des Blocks 16,9 → 7,5 s. Ohne Karte rechnet die CPU; fällt die Karte mitten im Rückweg aus, bricht der Lauf ab.
- ⚑ **V2: eine Expertenhalde je Ebene über alle Folgen eines Aufrufs** (beim Sammeln und Messen ändern sich die Master nicht; bei `Fortschreibung::Sofort` wird nach jeder Fortschreibung verworfen). Zeitspur `MYL_V2_ZEIT=1` (Mischer vorwärts, Gemisch vorwärts samt Block, Kopf, Gemisch rückwärts samt Block, Mischer rückwärts, Fortschreibung). Gemessen an einem 35B mit vier Strömen, 2 Ebenen, 2 Folgen, CPU geteilt mit einem anderen Lauf: Haltemenge vorwärts 22,4 → 15,3 s, Lernfolgen vorwärts 11,4 → 7,5 s; der Gemischblock bleibt mit rund drei Vierteln der größte Posten (Rechnen der Experten vorwärts und rückwärts). Proben unverändert grün.
- ⚑ **Eigener Schritt der Mischer** (`Sammlung::mischer_nenner_setzen`, `nenner_fuer`; `vierstrom_training --nenner-mischer B`): Der normierte Schritt bewegt das größte Gewicht einer Zeile um `1/B` seines eigenen Betrags, bei int8 mit Höchstwert 127 und `B = 32` rund vier Rasterstufen (gemessen am zurückgeschriebenen `o_proj`: 1963 von 2048 Zeilen um 2 bis 4 Stufen). Gemessen an einem 35B mit vier Strömen, je ein Schritt auf eine Matrix der Aufmerksamkeit der letzten Ebene (4 Folgen): q −0,76 %, k −0,13 %, v −0,86 %, o +529 % (Nenner 128: +8,6 %, 512: +0,001 %); auf den eigenen Folgen senkt o bei 128 den Verlust um 13,6 %, der Gradient stimmt also, o lernt die Folgen auswendig. Die Beschreibung des Felds `normiert` sagte „eine Rasterstufe“ und ist berichtigt. Dazu `Auswahl::NurAufmerksamkeit(n)` und `vierstrom_training --auswahl alles|mischer|q|k|v|o` als Messwerkzeug.
- `scripts/build_vierbit.sh`: `VIERBIT_TOKEN` setzt die Tokenzahl des Mitschnitts (Vorgabe 16384 wie bisher; auf der CPU kostet ein Modell mit vier Strömen rund 1,8 s je Token, ein Probelauf darf weniger nehmen).
- `tests/audit/test_no_float.py`: `kernels/src/ressourcen/beschleunigt/rueckweg.rs` gelistet (Vollständigkeitsprüfung).
- `tests/audit/test_no_float.py`: `kernels/src/vierstrom_rueckweg.rs` im Konsenspfad gelistet (die Vollständigkeitsprüfung meldete die neue Datei).
- ⚑ **`shardtraining::Expertenhalde`**: Der Gemischblock rechnete für jede Position jeden gewählten Experten aus seinen Mastern neu um (in vier Bit je Gewicht die Suche der Stufe), an einem 35B rund 1,5 Milliarden Operationen je Position. Die Aufrufer halten die umgerechneten Gewichte jetzt dort, wo sich die Master nicht ändern (Vorwärtsweg über alle Positionen, Rückweg bis zur Fortschreibung, V1a je Folge). Gleiche Abdrücke (Einstrom 35B: `d691c881…` in 1:15 statt 3:17 min; vier Ströme, vier Schritte: `3bf18b6a…` in 5:43 statt 21:40 min).
- 🐞 **`naechster_code` wählt nur Codes, deren Stufe in int8 liegt.** `vierbit::packen` wählt den Versatz als kleinsten Wert und den Schritt als Teiler der Abstände; die benutzten Stufen passen in int8, die Codes darüber nicht unbedingt (Versatz −10, Schritt 10, Werte bis 120: Code 15 wäre 140). Wanderte ein Master nach oben, verließ das Gewicht den Behälter (erster Trainingslauf an einem 35B mit vier Strömen, erster Durchgang). Probe `obere_codes_ausserhalb_von_int8_werden_nicht_gewaehlt`, Gegenprobe ohne die Grenze rot.
- ⚑ **Gemessen an einem 35B mit vier Strömen in vier Bit, Stufe V1a** (letztes Gemisch, 8 Lern- und 4 Haltefolgen zu 64 Token aus WikiText-2, abseits der Perplexitätsstücke): null Schritte ergeben ein wertgleiches Artefakt; vier Schritte je Zeile normiert mit 1/32 senken die Perplexität der Lernfolgen von 13,54 auf 9,84 und die der Haltemenge von 12,87 auf 12,60 (−2,09 %), mit 1/256 um 1,28 %; der Rauschnullpunkt (`--rauschen 1`) bleibt bei 12,8724 (+0,000 %). Das geschriebene Artefakt trägt 657 Matrizen in vier Bit, alle Werte auf dem Gitter der Quelle, und lädt mit allen Prüfsummen. 📌 Je Matrix normiert lief der Schritt weg (Haltemenge +204 %); `vierstrom_training --zeilenweise` wie `trainingsguete --zeilenweise`.
- ⚑ **Der Abgriff des Stromwegs** (`Stromweg::abgriff_beginnen`/`abgriff_nehmen`, `IntegerModel::vierstrom_mitten_auf_karten`): Ist er eingeschaltet, legt der gebündelte Vorlauf nach Abschnitt A der letzten Ebene je Token den Zustand vor dem Gemisch ab (Fach `x2`, bis Abschnitt C einspeist). `shardtraining::vierstrom_mitten` nimmt die Karten, wo es geht, sonst die CPU. `vierstrom_training --abgleich K` vergleicht für die ersten K Folgen Karte und CPU Zahl für Zahl. Gemessen an einem 35B mit vier Strömen, 756 Positionen: 6,0 s auf einer Karte (davon 3,6 s Aufbau) gegen 229 s auf der CPU; 126 verglichene Positionen gleich, Haltemenge gleich. Am Zufallsmodell der Bauart geht der gebündelte Vorlauf nicht (seine Maße passen nicht in die Spaltenblöcke), dort bleibt die CPU.
- ⚑ **`vierstrom_training`** (neues Werkzeug): Stufe V1a für ein Modell mit vier Strömen, mit denselben Messregeln wie `trainingsguete`: Pflicht-Haltedatei, Perplexität der Haltemenge vor und nach dem Training, `--rauschen S` als Rauschnullpunkt (derselbe Würfel), Gradienten je Durchgang gesammelt und je Matrix normiert angewandt, `--stand-schreiben`/`--stand-lesen` für `stand_ins_artefakt`. Folgen über 2048 Token werden gekürzt (darüber wählt die Aufmerksamkeit Blöcke aus). Die Zustände vor dem letzten Gemisch hängen nicht am Gelernten und werden je Folge einmal gerechnet (`shardtraining::vierstrom_mitten`). Am Zufallsmodell: null Schritte ergeben über `stand_ins_artefakt` ein wertgleiches Artefakt; vier Schritte senken die Perplexität der Lernfolgen in jedem Durchgang und die der Haltemenge um 0,125 %, der Rauschnullpunkt bleibt bei 0,000 %.
- ⚑ **Training der Bauart mit vier Strömen, Stufe V1a** (`shardtraining::vierstrom_letztes_gemisch_lernen`, dazu `IntegerModel::vierstrom_bis_mitte` aus `vierstrom_ebene` herausgelöst und `vierstrom_bis_zum_letzten_gemisch`): Das Gemisch der letzten Ebene (Router, gewählte Experten, geteilter Experte) lernt; alles davor rechnet die Inferenz, Mischer und Torblöcke bleiben fest. Je Position Torblock mit Spur, Gemischblock aus den Mastern, Einspeisen, Kopf rückwärts, Einspeisen rückwärts, Gemischblock rückwärts; Fortschreibung wie im Einstromweg (sofort oder gesammelt und normiert). ⚑ Der Block akkumuliert auf der Skala, auf der die Inferenz das Gemisch einspeist (`gemisch_aus_fracs`), nicht auf der des Residualstroms der Einstrombauart. Probe am Zufallsmodell: vor dem Schritt dieselben Logits wie die Inferenz, danach sinkt der Verlust in jedem normierten Schritt (11,548 auf 11,406 in fünf); Gegenproben (Vorzeichen des Gradienten, falsche Akkumulationsskala) werden rot. Das Einstromtraining ist unverändert (Abdruck gleich).
- **`shardtraining::gemischblock_vorwaerts` und `gemischblock_rueckwaerts`**: der Gemischblock einer Position (Router, gewählte Experten aus ihren Mastern in der Form des Trainings, Mischung, geteilter Experte mit Tor; rückwärts mit dem Sammeln der Router-, Experten- und Gradienten des geteilten Experten) aus `gemisch_vorwaerts` und `gemisch_rueckwaerts` herausgelöst, damit die Bauart mit vier Strömen denselben Block rechnet (dort Torblock statt Norm davor, Einspeisen statt Residualaddition dahinter). Geprüft: `trainingsguete` auf einem 35B in vier Bit, letzte Ebene, zwei Schritte, vor und nach beiden Umbauten mit demselben Abdruck und denselben Perplexitäten; alle Proben der Laufzeit grün.
- ⚑ **Der Kopf rückwärts bei vier Strömen** (`IntegerModel::vierstrom_kopf_gradient`): vom Zustand nach der letzten Ebene über den Schlusstorblock und die Logits zum Verlust `-ln p(ziel)`; rückwärts über die int8-Kopie des Kopfes wie im bisherigen Training. Probe am Zufallsmodell: Steigung 0,997 bis 1,032, Korrelation ab 0,968 über 200 Richtungen; zwei Gegenproben (falsche Skala der Wahrscheinlichkeiten, falsches Ziel) werden rot. 📌 Mit kleiner Störung lagen bei einem unwahrscheinlichen Ziel die Logitänderungen in der Größe ihrer Rundung.
- ⚑ **Der Torblock rückwärts** (`IntegerModel::torblock_mit_spur`, `torblock_rueckwaerts`, `niedrigrang_rueckwaerts`, `Torblockspur`): dieselbe Rechnung wie `torblock`, dazu die Zwischenwerte (Zustand, Spur der Norm je Strom, `xn`, `ab · xn`, `u`, Faktoren); rückwärts aus `dL/d ein` und `dL/dt` der Gradient nach dem Zustand, die Gewichte des Blocks fest. Die drei Teilungen durch die Zahl der Ströme stehen vorwärts nur in der Skala (Mittel über die Ströme, SiLU-Eingang, Faktoren) und sind rückwärts je ein Rechtsshift. Proben am Zufallsmodell der Bauart (`MYL_VIERSTROM_MINI`, gebaut mit `tests/test_flashnext_mini.py` und `MYL_FLASHNEXT_BEHALTEN`): die Spur rechnet Zahl für Zahl wie der Vorwärtsweg; Steigung der gemessenen gegen die vorhergesagte Richtungsableitung über 300 Richtungen 0,976 bis 1,009 (Korrelation 0,97 bis 0,99) für beide Pfade und alle drei Blockarten; der Niedrigrangzweig für sich 0,96 bis 1,03, auch mit doppeltem `ab`, damit die SiLU im gekrümmten Bereich rechnet. 📌 Einzelne Richtungen streuten im Zufallsmodell (Zustand auf 19 Bit) ohne Trend, und mit achtfachem `ab` klemmten Werte; die Probe bricht jetzt ab, wenn etwas klemmt. Sieben Gegenproben werden rot.

### v0.163.1 (2026-12-17): Der Gleitkomma-Audit kennt die Kartenmeldungen

- `tests/audit/test_no_float.py`: `runtime/src/kartenmeldung.rs` (die Meldungen über die Karten, seit v0.162.0) steht im Inferenz-Heißpfad. Die Vorprüfung im CI verlangt jede Datei einer Konsens-Kiste in einer Liste und schlug seit v0.162.0 fehl; die Datei rechnet ganzzahlig (`verteilung::dezimal`), der Audit findet kein Gleitkomma.

### v0.163.0 (2026-12-16, `integer-llm-kernels` 0.101.0, `integer-llm-runtime` 0.115.0): Die Blockwahl für langen Kontext, dichte Modelle auf dem Kartenweg, bitgleich

- ⚑ **Die Wahl der Blöcke nach Ziffern** (`myl_index_waehlen`): Die Schwelle (die k-höchste Wertung) wird je acht Bit von oben über ein Histogramm im gemeinsamen Speicher gefunden, höchstens sechs Durchgänge, jeder gebündelt gelesen; danach die Ausgabe wie bisher (aufsteigend, bei Gleichstand der frühere Block) mit einem Präfix über die Fäden. 1024 statt 256 Fäden. 📌 Vorher wurde die Schwelle durch Halbieren gesucht, rund 40 Durchgänge, und jeder Faden las einen zusammenhängenden Abschnitt, also verstreut; bei langem Kontext (65 536 Blöcke je Ebene bei 262 144 Positionen) Millisekunden je Ebene. Probe `blockwahl_gross_proben` (6000 Blöcke weit gestreut und mit wenigen Werten, 2500 gleiche, 1500 Nullen) gegen `blockauswahl` im Nachbau und auf beiden Karten grün; Gegenprobe (Gleichstand verschoben) rot.
- Gemessen an einem Modell dieser Bauart auf zwei Karten: Erzeugung bei 116 543 Positionen 46,2 Token/s (mit der alten Wahl bei 60 889 Positionen 42,0), Vorlauf 60,5; bitgleich bei 3139 Positionen (`f477547e…`).
- ⛔️ **Zwei Karten rechneten im Vorlauf anders als die CPU** (vorbestehend, gefunden beim Vergleich mit dem Weg ohne Karten): Ein Gemisch 35B bei 25 000 Positionen auf zwei Karten ergab einen anderen Abdruck als die CPU und als eine Karte, ein dichtes 0,6B schon bei 1672. Ursache: `Wegkarte::puffer` nullt neuen Speicher mit einem Hinauf aus nicht festgehaltenem Speicher, das zurückkehrt, bevor es fertig ist, und im alten Standardstrom weiterläuft; die Ströme der Wege warten nicht auf ihn. Wuchs der Puffer der geteilten Aufmerksamkeit mitten in einem Token, schrieben die Nullen über die Ergebnisse der Kerne. Eingegrenzt mit vier Versuchen (vorab groß belegt: richtig; alten behalten: falsch; nullen und warten: richtig; nur warten: richtig). Jetzt wartet `puffer`, bis die Nullen auf der Karte sind; belegt wird selten. Danach 35B bei 25 000 auf zwei Karten gleich der CPU (`9ca979c6…`), 0,6B zweimal gleich (`ea5ee877…`). 📌 Dieselbe Art Wettlauf wie beim Hinauf in v0.161.0: Jedes Hinauf aus nicht festgehaltenem Speicher braucht ein Warten, bevor ein Weg darauf rechnet.
- ⚑ **Der gebündelte Vorlauf im Stromweg** (die Bauart mit vier Strömen; `Stromweg::gebuendelt`, Vorgabe, `MYL_STROMWEG_STAPEL=0` nimmt das Fließband Token für Token): Je Stück (bis 2048 Token, nach dem freien Speicher; passen keine 8, rechnet das Fließband) rechnet jede Karte ihre Ebenen für alle Token zugleich. Je Ebene werden die Schritte eines Tokens aufgenommen (`Steil::sammler`) und für alle gerechnet: jede Tabelle einmal im Stapel (Tensor Cores), Kerne mit Hülle in z oder Folgekern in einem Start, nur Blockauswahl und Aufmerksamkeit Token für Token; die Experten je Experte über alle Token gesammelt, die fehlenden auf der CPU je Experte gruppiert (`Model::experten_fuer_gruppen`, aus `moe_gruppiert` herausgezogen); Wahl und Ausgaben über einen Kopierkern eingesammelt. Die beiden Karten im Fließband über Stücke (Karte 1 in einem eigenen Faden). Neue Hüllen in z: `myl_strom_silu_z`, `myl_strom_tor_z`, `myl_strom_einspeisen_z`, `myl_mischen_z`, `myl_zustand_aus_sig_z` (Nachbau Fälle 70 bis 74). `stapel_starten` als freie Funktion `stapel_starten_ort` für beide Wege. Gemisch 126B mit vier Strömen, 3138 Token: 19,7 statt 36,5 s, Abdrücke gleich (auch über Fenster und Stückgrößen 1 bis 512). ⛔️ Unterwegs gefunden: Das Hinauf aller Arbeitsbereiche ohne Warten rechnete kleine Stücke mal so, mal so (derselbe Wettlauf wie beim Belegen).
- **Der gebündelte Vorlauf auf zwei Karten ohne Einzelstarts** (Zeitprofil bei 60 000 Positionen: Karten zu 59 % belegt, `myl_mischen_teil` 2,4 Millionen Starts je Karte, die Teilsummen im allgemeinen Stapelkern 10,9 s je Karte): `myl_mischen_teil_z` (ein Start für alle Token, Nachbau Fall 69); die Teilsummen (0x100) auch auf den Tensor Cores (`tc_mm_rumpf` schreibt die rohe Summe an beide Ziele, das zweite rückt mit). Gemisch 35B bei 60 000 Positionen 771 auf 1143 Token/s, dichtes 2B 619 auf 950, 0,6B 1064 auf 1160; Abdrücke gleich.
- ⚑ **Die Aufmerksamkeit der Erzeugung bei langem Kontext schneller** (`kerne.cu`, gemessen mit einem Zeitprofil: bei 60 000 Positionen 4,0 ms je Token, davon PV 1,95 und Punkte 1,47, beide nicht an der Bandbreite). PV (`myl_achtung_pv_rumpf`): je Faden zwei Werte je Ladevorgang, gerade und ungerade Positionen in den beiden Hälften der Fadengruppe, vier Ladevorgänge zugleich; bei Wahrscheinlichkeiten bis 2^16 die Werte in Bytes zerlegt (v = 256 vh + vl) und in int32 summiert (je Faden höchstens 128 Positionen, |w| ≤ 2^16 + 1, also unter 2^31), am Ende in int64 zusammengesetzt: 1,95 auf 1,39 ms. Punkte (`myl_achtung_punkte_rumpf`, ab sm_80): auf den Tensor Cores, `mma m16n8k32` mit 16 Positionen aus K mal 8 Abfrageköpfen, dieselbe Zerlegung wie im Vorlauf: 1,47 auf 1,13 ms. Gemisch 35B bei 60 000 Positionen Erzeugung 91,2 auf 105,9 Token/s, Abdruck gleich. Versuche ohne Gewinn (zurückgenommen): achtfach abgerollt, Sammelkern mit einer Zeile je Warp oder acht Warps je Gruppe.
- ⚑ **Der gebündelte Vorlauf auch auf zwei Karten** (`Kartenweg::vorlauf`): Je Karte ein Stapelbereich; je Ebene Mischer, Abgleich, Gemisch, Abgleich, Abschluss, jede Phase Schritt für Schritt über alle Token. Adressen der anderen Karte (wohin die Teilsummen gehen) rücken je Token um deren Abstand; im Stapelkern rückt das zweite Ziel einer Teilsumme (Merkbit 0x100) mit dem eigenen, den festen Unterschied der beiden Stapelbereiche trägt die Tabelle. Die Experten nimmt jede Karte wie der Router beim Dekodieren: Plätze `j % teile == c`, dicht auf `j / teile` (die erste Fassung nahm alle und rechnete falsch). Vorher rechnete der Vorlauf auf zwei Karten Token für Token. Gemessen, alle Abdrücke gleich dem Weg Token für Token: Gemisch 35B bei 25 000 Positionen Vorlauf 746 statt 172 Token/s, bei 257 492 Positionen 557 statt 108 (7,8 statt 40 Minuten für das volle Fenster); dichtes 2B 619 statt 341. `MYL_KARTENWEG_STAPEL_ZWEI=0` nimmt zwei Karten aus.
- **Die Bauart mit vier Strömen nimmt auch `qwen4_moe`** (`calibrate/src/bauarten.py`): Neuere Fassungen von transformers schreiben diesen Namen; Felder der Textkonfiguration und Namen der Gewichte sind dieselben wie bei `qwen4_exp`, nur die Maße anders (etwa ein 35B-A3B mit 40 Ebenen, 256 Experten, Top-8). Gerechnet wird mit der Vorlage `qwen4_exp`; der Feldabgleich von `modell_bauen.py` gibt frei, der Sichtturm wird nicht exportiert.
- ⛔️ **Das Tor der Aufnahme** (`weg.rs`, gefunden durch die Tests der Laufzeit): Seit dichte Modelle den Kartenweg nehmen, rechnen die Tests des Ankers in mehreren Fäden auf derselben Karte; zwei scheiterten mit Fehler 901 („previous error during capture“), nacheinander liefen alle. Die Ströme gehören der Karte, nicht dem Weg: Kerne eines Fadens landeten in der Aufnahme eines anderen. Jetzt geht jeder Aufruf unter der Sperre einer Karte (Kerne, Kopien, Belegen, Freigeben, Warten, auch im Verteiler) durch ein Tor: Er wartet, solange ein anderer Faden dort aufnimmt, und eine Aufnahme beginnt erst, wenn kein anderer Faden einen Aufruf laufen hat. Ohne Aufnahme kostet das zwei atomare Schritte; die erste Fassung mit Sperre und Wecken je Kern kostete das Gemisch auf zwei Karten 47 auf 36 Token/s. Danach 151 Tests zweimal grün, das Gemisch bei 3139 Token Vorlauf 64, Erzeugung 48, Abdruck gleich. 📌 Ein Warten auf die ganze Karte (`cuCtxSynchronize`) bricht die Aufnahme eines anderen Fadens ab; `puffer` wartet deshalb nur auf den Standardstrom (`Karte::standardstrom_abwarten`, ein Ereignis darin).
- **Eine Karte auf Wunsch** (`Kartenweg::passt_auf_eine`, `MYL_KARTENWEG_EINE=1`): Gewichte, Anteil des Kopfes, der Spiegel für den eingeplanten Kontext und Reserven. ⚑ Zuerst als Vorgabe gebaut (der gebündelte Vorlauf lief nur auf einer Karte: Gemisch 35B bei 25 000 Positionen 988 statt 172 Token/s); seit er auch auf zwei Karten läuft, sind zwei überall schneller (35B 1001/166 gegen 986/129, 4B 407/150 gegen 320/115, 8B 182/105 gegen 127/73, Vorlauf/Erzeugung), also bleiben zwei die Vorgabe.
- ⚑ **Der Kartenweg ohne Ausgangstor** (die Linie ohne Tor): q mit `d` statt `2d` Zeilen je Kopf, kein Kern für das Tor, o_proj liest die umskalierte Ausgabe der Aufmerksamkeit wie `aufmerksamkeit_lesen`. Gemische ohne geteilten Experten schließt der Weg still aus. Gemessen (1672 Token, eine Karte, gebündelter Vorlauf): ein dichtes 0,6B Vorlauf 1065 (vorher 346), Erzeugung 306 (vorher 48); 4B 316/107 (vorher 113/9,4); 8B 124/71 (vorher 90/5,2); Abdrücke gleich dem Weg ohne Karten. `MYL_KARTENWEG_OHNE_TOR=0` schaltet ab.
- **Der gebündelte Vorlauf auch für dichte Modelle und ohne Tor**: Er rechnet die aufgenommenen Schritte eines Tokens für alle; ohne Experten gab es in der Ebene keinen Abgleich, der den Tabellenpuffer freigab („die Tabelle in z passt nicht“), jetzt einer je Ebene. `MYL_KARTENWEG_STAPEL_DICHT=0` schließt beide aus.
- ⚑ **Die vierte Grenze des Kontexts: was die Karten fassen** (`kontext_auf_karten`): Kartenweg und Stromweg rechnen nach dem Aufbau aus dem freien Speicher, wie viele Positionen ihr Spiegel fasst (ohne Kopfanteil und Reserve), der Spiegel wächst nie darüber, solange der Bedarf darin liegt, und der Client nimmt es als Grenze. Vorher rechnete darüber jeder Token auf der CPU, ohne dass der Kontext es zeigte.
- `bench_probe`: `MYL_BENCH_KONTEXT` plant mehr Kontext auf den Karten ein als der Lauf braucht (wie der Client ohne Grenze des Arbeitskontexts). Gemisch mit vier Strömen, 3139 Token, das ganze Fenster eingeplant: 13 406 statt 16 005 Experten auf den Karten, Erzeugung 41,7 statt 48,1 Token/s, Abdruck gleich; am vollen Fenster 41,0.
- Gemessen am vollen Fenster (262 144 Positionen, zwei Karten Token für Token, ein Durchgang): Gemisch 35B bei 257 492 Positionen Vorlauf 108, Erzeugung 73 Token/s; dichtes 2B Vorlauf 207, Erzeugung 136; dichtes 27B bei 65 022 Positionen 34,9 und 29,6 (bei diesem Modell endet der flüssige Strom bei rund 60 000 Positionen).
- ⚑ **Dichte Modelle auf dem Kartenweg** (`kartenweg.rs`, `dicht_plan`): Bisher bekamen nur Gemische den Kartenweg; ein dichtes Modell rechnete die Aufmerksamkeit auf der CPU und legte nur Matrizen auf die Karten (der Verteiler). Jetzt rechnet ein dichtes MLP wie der geteilte Experte eines Gemischs: gate und up über die Zeilen dieser Karte, das SiLU-Produkt, down über dieselben Spalten als Teilsumme in int64, der Abschluss summiert die Teilsummen beider Karten mit einer Rundung wie nach der Aufmerksamkeit (allein: die Ausgabe direkt). Dieselbe Rechnung wie `mlp_vorwaerts`, mit den Skalen der Ebene. Der gebündelte Vorlauf bleibt Gemischen vorbehalten; ein dichtes Modell läuft Token für Token durch den Weg. Abschalten mit `MYL_KARTENWEG_DICHT=0`.
- Gemessen auf zwei Karten (1672 Token Prompt, 64 erzeugt): ein dichtes 2B 26,0 → 310,6 Token/s, ein dichtes 27B 1,75 → 38,8 Token/s, Abdruck jeweils gleich dem bisherigen Weg; das Gemisch 35B unverändert (`6f0d85a1…` mit und ohne Kartenweg).
- `bench_probe`: `MYL_BENCH_EIN_DURCHLAUF=1` misst ohne den zweiten Durchlauf (bei sehr langem Kontext eine Stunde und mehr).

### v0.162.0 (2026-12-15, `integer-llm-kernels` 0.100.0, `integer-llm-runtime` 0.114.0): Die Blockauswahl auf den Karten, der Stromweg über 2048 Positionen hinaus, bitgleich

- ⛔️ **Ab 2048 Positionen rechnete der Stromweg jeden Token auf der CPU.** Die Bauart mit vier Strömen wählt ab der Länge `bloecke · verdichtung` (2048) in den achtsamen Ebenen nur noch Blöcke aus, und diese Auswahl kannte nur die CPU: Jeder Token danach ging den alten Weg mit zwei bis drei Token je Sekunde. Die Ansage des Agenten liegt schon über der Grenze; in der Konsole stand nach vier Minuten noch kein Wort.
- ⚑ **Die Blockauswahl rechnet auf der Karte** (`kerne.cu`, Nachbau Fälle 64 bis 68): `myl_index_vorbereiten` normiert und dreht die Abfragen des Index, legt den rohen Schlüssel der Position in einen Ring zu `verdichtung` Plätzen und bildet, wenn ein Block voll wird, dessen Schlüssel (Mittel mit Rundung zur geraden Zahl, Norm mit eps, Drehung am Anfang des Blocks); `myl_index_wertung` wertet alle vollen Blöcke (ein Warp je Block, exakt in int64, relu je Kopf); `myl_index_waehlen` wählt die besten wie `blockauswahl` (Schwelle durch Halbieren, Wertungen sind nie negativ, bei Gleichstand der frühere Block, aufsteigend, dahinter der angebrochene Block); `myl_index_sammeln` legt k und v der gewählten Positionen zusammen; `myl_aufmerksamkeit_wahl` rechnet mit demselben Rumpf über sie oder, unter der Grenze, über alle. Die Kerne lesen die Position aus dem Speicher der Karte, also bleiben sie in den aufgenommenen Abläufen.
- Der `Stromspiegel` trägt je Karte den Spiegel des Index (Blockschlüssel, Ring, Wertungen, Wahl, zusammengelegte k und v); Blockschlüssel und Ring kommen von der CPU nach, wenn sie seither gerechnet hat. Die CPU bleibt die Wahrheit (`blockindex_fortschreiben` nach jedem Token).
- Proben `blockauswahl_proben` (angebrochener Block, eben voller Block, Gleichstand an der Schwelle, unter der Grenze) im Nachbau und auf beiden Karten grün; drei Gegenproben (Gleichstand verschoben, Wertung ohne relu, angebrochener Block versetzt) im Nachbau und auf der Karte rot.
- Gemessen an einem Modell dieser Bauart auf zwei Karten: Vorlauf 3139 Token 42,3 Token/s (alter Weg 11,9), Erzeugen danach 42,7 (9,3), Abdruck gleich (`f477547e…`); Vorlauf 1999 und 120 erzeugte Token über die Grenze hinweg, Abdruck gleich (`44d40254…`); unter der Grenze über 256 Token 51,0 gegen 51,3 vorher, Abdruck gleich (`f48d947f…`).
- ⚑ **Meldungen über die Karten an einer Stelle** (`runtime/src/kartenmeldung.rs`): Stromweg, Verteiler, Kopf und die Warnungen von Kartenweg und Matrizen schreiben nicht mehr selbst auf den Fehlerkanal, sondern melden (`Suche`, `Zuteilung`, `Datenstrom`, `Verteilt`, `Kopf`, `Warnung`) an ein Ziel, das der Client setzt (`ziel_setzen`). Ohne Ziel stehen wortgleich die bisherigen Zeilen da (Probe `die_zeilen_sind_die_alten`); Messausgaben hinter `MYL_STROMWEG_ZEIT` und `MYL_STROMWEG_KERNZEIT` bleiben, wie sie sind.
- ⛔️ **Ab 16 384 Positionen rechnete der Stromweg wieder auf der CPU** (drei bis vier Token je Sekunde): Eine feste Reserve von 1 GiB je Karte sollte den Kopf (bei zwei Karten 0,64 GiB je Karte, gelegt erst beim ersten Token) und den KV-Spiegel tragen; als der Spiegel bei 16 385 Positionen auf 24 576 Plätze wuchs, waren die Karten voll („out of memory“). Jetzt rechnet der Weg die Reserve je Karte aus: Anteil des Kopfes, Spiegel samt Index der Blockauswahl für den Arbeitskontext (`verteilung::kontext_vorsehen`, der Client setzt ihn vor dem Rechnen; Vorgabe 32 768) und 384 MiB für Treiber und Abläufe; die Experten bekommen, was danach bleibt. Der Spiegel wächst weiter nach Bedarf (gleich in voller Größe angelegt passten zwei Speicher nicht nebeneinander), aber nie über den eingeplanten Platz, solange der Bedarf darin liegt: Nahe am vollen Arbeitskontext hätte der Zuschlag von einem Viertel sonst darüber hinaus gewollt. `bench_probe` plant den Kontext seines Laufs ein wie der Client und liest einen langen Prompt mit `@datei` aus einer Datei (ein Argument darf unter Linux höchstens 128 KB groß sein).
- ⚑ **Der Spiegel bleibt beim Fortsetzen** (`KVCache::zurueck_auf`, `kuerzen`, `Stromspiegel::kuerzen`): Vorher wurde er bei jedem Schritt eines Agenten verworfen, neu angelegt, ganz neu hinaufgeladen, und die Abläufe wurden neu aufgenommen. Bis zur gekürzten Länge standen dieselben Token, seine Werte dort gelten weiter; Ring und Blockschlüssel des Index werden nachgezogen.
- ⚑ **Der Vorlauf im Fließband über zwei Karten** (`Stromweg::stapel`, eingehängt in `vorbereiten_stapel_innen`): Karte 0 rechnet Token `i + 1`, während Karte 1 noch Token `i` rechnet; was die CPU als Wahrheit braucht, trägt der Hauptfaden für Karte 1 in derselben Reihenfolge nach. Jede Karte rechnet ihre Ebenen genau wie Token für Token, also dieselben Zahlen. Tausche laufen vorher, solange beide Karten still sind. `rechnen` dafür in Stücke geteilt (`einbetten`, `kvs_fuer`, `karte_rechnen`, `aus_holen`, `aus_eintragen`). Abschalten mit `MYL_STROMWEG_FLIESSBAND=0`.
- `IntegerModel::wege_vorbereiten`: legt den Weg auf die Karten vorab an (Stromweg, sonst Kartenweg oder Plan), für den Client in einem eigenen Faden; ein Token, der vorher kommt, wartet auf denselben Aufbau.
- ⚑ **Die Ebenen gleichmäßig auf die Karten**: Bei zwei Karten und einer N-Gramm-Einbettung übernimmt die zweite Karte eine Ebene vor der Mitte, denn die erste rechnet diese Ebene mitten im Token über die CPU. Im Fließband je Token 11,2 gegen 11,5 ms statt 12,3 gegen 10,9 ms, rund 4 % schneller; `MYL_STROMWEG_TEILUNG` setzt die Teilung.
- Gemessen an einem Modell dieser Bauart auf zwei Karten: Vorlauf 24 889 Token 80,0 Token/s (Token für Token 47,2), Erzeugung danach 49,0; Abdruck in beiden Fällen gleich und gleich dem alten Weg ohne Stromweg (`771d7cd9…`, Logits und Token; der alte Weg 8,7 und 7,9 Token/s), ohne einen Rückfall auf die CPU; das volle Fenster mit 60 889 Token Vorlauf 74,4 und Erzeugung 42,0 Token/s, ohne Rückfall; 3139 Token weiter `f477547e…`. Ein Auftrag eines Agenten mit zwei gelesenen Dateien (Kontext rund 23 600 Token, vier Aufrufe) 377 s statt weit über einer halben Stunde.
- `bench_probe` gibt den ersten Speicher vor dem zweiten Durchlauf frei (zwei Spiegel für langen Kontext passten nicht nebeneinander). Zur Fehlersuche: `MYL_FORTSETZUNG_SPUR` (je Aufruf wiederverwendet, neu, Vorlaufzeit), `MYL_STROMWEG_GRUND` (jeder Token, der auf der CPU rechnet); mit `MYL_STROMWEG_ZEIT` misst das Fließband je Karte.
- ⚠️ Der Spiegel wächst mit dem Kontext (rund 12 MB je 1000 Positionen auf einer Karte mit sechs achtsamen Ebenen); eingeplant ist der Arbeitskontext, darüber meldet der Weg, wenn er nicht mehr passt, und der Speicher rechnet auf der CPU.

### v0.161.0 (2026-12-15, `integer-llm-kernels` 0.99.0, `integer-llm-runtime` 0.113.0): Der Ressourcenverteiler und der Stromweg (die Bauart mit vier Strömen ganz auf den Karten, Experten hybrid und im Betrieb getauscht), Teillager je Karte, bitgleich

- ⚑ **Wo eine Matrix rechnet, entscheidet ein Plan** (`runtime/src/verteilung.rs`, `IntegerModel::matrizen_bedarf`, `QTensor::ort_festlegen`): Entsteht kein Kartenweg (etwa bei der Bauart mit vier Strömen, oder `MYL_KARTENWEG=0`), legt der Verteiler einmal vor dem ersten Gebrauch fest, welche Matrizen dauerhaft auf welcher Karte liegen. Ordnung nach dem Gebrauch je Token (was jeder Token braucht zuerst, ein Experte mit `top_k / Experten`), als Bruch über Kreuz verglichen, die drei Matrizen eines Experten zusammen, erst eine Karte füllen, dann die nächste; Budget je Karte ihr Speicher weniger 1,5 GiB (auf der ersten zusätzlich der Kopf). Vorher bekam jede Matrix ihren Platz beim ersten Gebrauch, also was im ersten Vorlauf zuerst rechnete. Die Tabelle der N-Gramm-Einbettung geht nie auf eine Karte (sie wird nachgeschlagen). Abschalten mit `MYL_VERTEILER=0`, Budget begrenzen mit `MYL_VERTEILER_GIB`. Kein Wert hängt daran: Raven 35B mit `MYL_KARTENWEG=0` überall Abdruck `410a5a1c…`.
- Gemessen (Raven 35B, Erzeugung, Matrixweg ohne Kartenweg): ohne Plan 17,3 Token/s; mit Plan 38,7 (alles auf einer Karte), 34,1 (12 GiB je Karte), 27,7 (6 GiB, 92 % der Arbeit je Token auf den Karten), 20,3 (3 GiB, 81 %). Das Vorab-Legen kostet einmalig 1 bis 4 s.
- `Wegkarte::steckbrief` (kernels): Nummer, Name, PCI-Adresse, Architektur, Speicher ganz und frei.
- ⛔️ **Ein abgebrochener privater Bau setzt fort** (`tools/modell_bauen.py`, `wiederaufnahme`): Scheiterte ein Bau nach der Kalibrierung (etwa an der Ladeprobe), galt der Name des int8-Artefakts danach als vergeben, und der Bau ließ sich nur ganz von vorn wiederholen (bei einem großen Modell Stunden). Jetzt setzt er fort, wenn das int8 seines Namens kalibriert daliegt (`theta_v.json`), in keinem Katalog steht und das Ziel in vier Bit noch fehlt; `main` überspringt dann die Kalibrierung. Bei einem Bau in vier Bit ist auch ein schon eingetragenes int8 der Ausgangspunkt, solange das Ziel fehlt; ein fertiges int8 ohne vier Bit bleibt geschützt. Geprüft in `tests/test_modell_link.py` (fünf Fälle).
- ⛔️ **Der eingefrorene Kalibriertext wieder eingefroren** (`calibrate/daten/kalibrierteile.json`): Beim Umbenennen der Modelle nach Tieren (2026-10-22) wurde auch im eingefrorenen Lerntext ein alter Modellname ersetzt; seither ergab `kalibriertext.py` nicht mehr den Text, mit dem `raven-35b-a3b-int4` kalibriert ist, und jeder Bau in vier Bit brach an der Prüfsumme ab (`5261ecfd…` statt `8518aed4…`). Zurück auf die Fassung vor dem Umbenennen; die Prüfsumme stimmt wieder. 📌 Eingefrorene Daten gehören aus jedem Ersetzen über das ganze Repositorium ausgenommen.
- ⚑ **Der Gitterbau in vier Bit mit wählbar vielen Teilen und Wiederaufnahme je Ebene** (`scripts/build_vierbit.sh`, `calibrate/src/gittervergleich.py`): `VIERBIT_TEILE` (Vorgabe drei wie bisher) teilt die Ebenen auf mehr Prozesse zu je vier Fäden; die Fadenzahl je Teil bleibt fest (sie hält die Summen in torch gleich), jede Ebene rechnet für sich, also ändert die Zahl der Teile keine Zahl. Nach jeder fertigen Ebene liegt eine Marke neben dem Behälter (`behaelter.unfertig.ebenen/<e>.fertig`); ein abgebrochener Gitterbau rechnet nur die Ebenen ohne Marke neu, statt den Behälter zu löschen. Bei einem großen Gemisch dauert eine Ebene rund 45 min, drei Teile nutzten 12 von 32 Fäden.
- Bausteine für das Nachführen (noch nicht angebunden, mit Tests): `Abklingzaehler` (ganzzahlig abklingender Zähler je Experte, `c - (c >> h) + 2^q`), `tausche` (der heißeste Experte auf der CPU gegen den kältesten auf der Karte, mit Hysterese, höchstens `n` je Runde, deterministisch), `streamen_lohnt` (im Vorlauf: einen CPU-Experten auf die Karte streamen oder auf der CPU rechnen, aus gemessenen Raten, ganzzahlig über Kreuz).
- ⚑ **Karte und CPU zugleich im Bündel** (`linear_w8a16_buendel`): Liegen nicht alle Teile eines Bündels auf einer Karte, rechnet die Karte in einem eigenen Faden, während die CPU ihren Rest rechnet; vorher wartete die CPU auf die Karte. Zusammengesetzt in der Reihenfolge der Teile, dieselben Zahlen. Raven mit Plan: 6 GiB je Karte 27,7 → 29,3, 3 GiB 20,3 → 25,3 Token/s; Abdruck `410a5a1c…`.
- ⚑ **Häufige Experten zuerst, nach dem Expertenprofil** (`IntegerModel::gebrauch`, `gebrauch_vorgeben`, `verteilung::profil_lesen`): Der Gebrauch eines Experten je Token ist jetzt (c + 1) · top_k / (S + n) mit seiner Zählung c aus dem Profil dieser Maschine und deren Summe S je Ebene; die Eins glättet, kein Experte fällt auf null, und ohne Profil ist es genau top_k / n wie bisher. Der Client gibt sein Profil nach dem Laden vor (dasselbe, nach dem er die häufigen Experten in den Arbeitsspeicher holt); für Messungen ohne Client liest der Verteiler `MYL_EXPERTENPROFIL` (Pfad einer Profildatei). Die Meldung des Verteilers nennt „(nach Expertenprofil)“. An keiner Zahl der Rechnung ändert es etwas.
- ⛔️ **Die Dauermatrizen in einem Teillager je Karte** (kernels, `lager_belegen`, `lager_freigeben`, `LAGER_BLOCK` 64 MiB): Jede Matrix belegte eigene Blöcke beim Treiber, eine in vier Bit zwei (Codes und Gitter). Bei einem großen Gemisch mit zehntausenden kleinen Matrizen fehlte dem Plan, was der Treiber je Block aufrundet und verwaltet: Die Karten liefen trotz Reserve über, und Matrizen und Kopf blieben auf der CPU („out of memory“). Jetzt liegen die Matrizen dicht in Blöcken zu 64 MiB, auf 256 Byte ausgerichtet; Matrizen über 16 MiB und jede, für die kein neuer Block mehr frei ist, belegen wie bisher selbst. Ein Block geht mit seiner letzten Matrix zurück. Probe `das_teillager_trennt_und_gibt_zurueck` auf der Karte (drei Matrizen in einem Block, eine ersetzt: dieselben Zahlen; danach kein Block übrig).
- ⚑ **Der Stromweg: ein Token der Bauart mit vier Strömen auf den Karten** (`runtime/src/stromweg.rs`). Der Kartenweg kennt nur einen Residualstrom und legt alle Experten auf jede Karte; ein großes Gemisch mit vier Strömen passt so nicht. Der Stromweg legt **Ebenen statt Köpfe** auf die Karten (vorn die eine, hinten die andere Hälfte, der Zustand des Tokens wechselt einmal je Token die Karte), jede Karte hält alles außer den Experten ihrer Ebenen und so viele Experten, wie Platz ist, die häufigen zuerst (Expertenprofil). **Experten hybrid mit einem Abgleich je Ebene:** Der Router wählt auf der Karte, Wahl und Eingang des Gemischs kommen herunter; die Karte rechnet sofort ihre Experten (ein Experte ohne Platz hat eine Vorlage mit null Zeilen, der Sammelkern rechnet dort nichts), die CPU die übrigen mit `mlp_int_experten_je_skala` wie ohne Karte, deren Ausgaben gehen an ihre Plätze hinauf, `myl_mischen` mischt alle. Die N-Gramm-Einbettung rechnet die CPU mitten im Token (ihre zwei Projektionen liegen vorab auf der ersten Karte); ab der Länge, ab der die Blockauswahl auswählt, rechnet der Token wie bisher. Der KV-Speicher und der Index der Blockauswahl bleiben auf der CPU die Wahrheit (`Stromspiegel` im `KVCache`, verworfen wie der Spiegel des Kartenwegs; `blockindex_fortschreiben` aus `blockauswahl_rechnen` herausgelöst). Solange der Stromweg lebt, legt `QTensor::auf_karte` nichts Neues an (`STROMWEG_AKTIV`). Abschalten mit `MYL_STROMWEG=0`; `MYL_STROMWEG_PRUEFEN=1` rechnet jede Stufe auf der CPU nach und meldet Abweichungen, `MYL_STROMWEG_ZEIT=1` misst Abschnitte. Bitgleich: Abdruck eines Laufs gleich dem der CPU.
- ⚑ **Abläufe je Abschnitt** (CUDA Graph): je Ebene drei aufgenommene Abschnitte (bis zur Wahl, die Experten der Karte, Mischen und Einspeisen), unterbrochen nur an den Kernen, deren Zahlen die Position tragen; neu aufgenommen, wenn sich eine Adresse ändert. Abschalten mit `MYL_STROMWEG_GRAPH=0`.
- ⚑ **Experten im Betrieb tauschen** (`Dauermatrix::ueberschreiben`, `Stromweg::tausch_planen`, `tausch_ausfuehren`): je Ebene ein abklingender Zähler je Experte (`Abklingzaehler`); nach jedem Token bis zu 16 Tausche über alle Ebenen (`tausche`, Hysterese 20 %, der größte Abstand zuerst), ausgeführt im nächsten Token in einem eigenen Faden auf der Karte, die gerade nicht rechnet (mit einer Karte im Token selbst, bis zu 4). Der kalte Experte verliert zuerst seine Vorlage, dann kommen die Gewichte des heißen in seinen Platz, dann bekommt er die Vorlage; der Router liest die Tabelle erst beim nächsten Token. Nachgespielt an einer Wahlspur über 300 Token: Fehlquote 14,4 % ohne, 3,3 % mit 16 Tauschen je Token. `MYL_STROMWEG_TAUSCH=n` setzt die Zahl, 0 schaltet ab. Bitgleich (Abdruck gleich dem Matrixweg über 256 Token).
- `verteilung::tausche` wählt die ersten `hoechstens` jeder Seite aus, statt beide Listen ganz zu sortieren (dieselbe Liste, die Ordnung ist total).
- `linear::arbeit_je_faden_setzen`: Arbeit je Faden der verteilten Zeilen, prozessweit; der Stromweg setzt sie um die Experten der CPU auf 250 000 (ein Experte vorher auf zwei bis drei Fäden). Ändert keine Zahl.
- ⛔️ **Hinauf aus nicht festgehaltenem Speicher wartet nicht auf die Karte:** `cuMemcpyHtoD` kehrt zurück, sobald die Daten im Zwischenpuffer des Treibers liegen; die Kopie läuft im alten Standardstrom weiter, und ein nicht blockierender Strom wartet nicht auf ihn. Der Stromweg las so bei schnellen Ebenen die alten Ausgaben der CPU-Experten (andere Tokenfolge, zwei Läufe verschieden, erst über 256 Token gesehen; über 32 Token bitgleich). Jetzt wartet `Steil::legen` nach dem Hinauf, die CPU-Experten und der Tausch einmal nach allen Kopien. 📌 Zuerst sah es nach einem Fehler der Norm mit 1024 Fäden aus; die neue Probe `rmsnorm_breit_proben` (vier Zeilen zu 2560, 512 und 1024 Fäden, Skalen weit gestreut, kleine Werte, Nullzeile) war grün, und mit der Abhilfe rechnet die Norm mit 1024 Fäden bitgleich. Der Abgleich über lange Folgen und zwei Läufe gehört in jede Prüfung.
- Die Norm je Strom mit 1024 Fäden je Fadengruppe (der schnelle Weg `rmsnorm_schnell`); der geteilte Experte rechnet nach dem Router, und der Wirt wartet je Ebene nur auf ein Ereignis nach dem Router (`Wegkarte::ereignis_abwarten`, `cuEventSynchronize`; ohne Ereignisse, etwa unter HIP, wie bisher auf die ganze Karte).
- 📌 Verworfen: Drehen im Fadenpool für die Experten der CPU (die drehenden Fäden nahmen den rechnenden die Kerne, ein Experte 151 → 387 bis 809 µs; dieselbe Lehre wie 2026-09-11); vier statt zwei Zeilen je Warp beim Paar im Sammelkern (ohne Wirkung).
- 📌 **Ein eigener Strom wartet nicht beim Kopieren:** Der Weg rechnet in einem eigenen Strom; `Wegpuffer::runter` und `hoch` warten nicht auf ihn. Ohne `warten()` davor las der erste Lauf halbfertige Werte (falsche Token, zwei Läufe verschieden).
- ⚑ **Kerne für die Bauart mit vier Strömen** (Beginn des Wegs je Token auf den Karten für diese Bauart): `myl_strom_silu` (SiLU zerlegt im Torblock), `myl_strom_tor` (das Mischen über die Ströme, eine Rundung je Kanal), `myl_strom_einspeisen` (Faktoren `2·sigmoid` und `X[s] + t[s]·aus` mit einer Rundung je Kanal), `myl_zustand_aus_sig` (der Ausgang der Zustandsschicht mit Sigmoid-Tor, Merkmal `zustandstor_sigmoid`); im Nachbau als Fälle 60 bis 63. Die elementweisen Rechnungen des Torblocks und des Einspeisens liegen jetzt als `vierstrom::tor_mischen`, `einspeisung_faktoren` und `einspeisen` in den Kernels; die Laufzeit rechnet über sie (eine Quelle für CPU und Karte; `test_flashnext_mini.py` mit Laufzeit bestanden, Abdruck eines Laufs unverändert). Proben gegen diese Funktionen auf beiden Karten und im Nachbau grün; Gegenproben (je ein Wert falsch) rot.
- Der Verteiler plant vom **freien** Speicher je Karte, jetzt gemessen (`Karte::speicher_jetzt`, `Steckbrief::speicher_frei`), statt vom ganzen: Den Kontext des Treibers und was schon liegt, hat die Karte nicht mehr.
- `Plan::anteil_karten_promille` rechnet den Gebrauch als Festkomma mit 48 Nachkommabits statt über das Produkt aller Nenner: Mit den Zählungen eines Profils (ein Nenner je Ebene) lief das Produkt über. Test mit 48 Ebenen und Nennern um 2³².

### v0.160.0 (2026-12-14, `integer-llm-kernels` 0.98.0, `integer-llm-runtime` 0.112.0): Langer Vorlauf auf einer Karte weiter beschleunigt (128 k 295 auf 195 s), Zustandsschicht neu verteilt, P mal V ohne Korrekturglieder, bitgleich

- ⚑ **Die Summen int64 mal int16 im Zustandsschritt in zwei Hälften** (`zs_schritt`): s = hi 2^32 + lo mit lo in [0, 2^32), also s k = (hi k) 2^32 + lo k; beide Teilsummen bleiben über höchstens 128 Zeilen unter 2^54 in int64, erst die Summe aller Zeilen wird in 128 Bit zusammengesetzt (vorher je Zeile zwei 128-Bit-Produkte und die Faltung in 128 Bit). Dieselbe ganze Zahl; Gegenprobe (untere Hälfte nur 31 Bit) rot. Vorlauf bei 16 k 18,0 → 17,2 s; Erzeugung im Vergleich unverändert (149,1–149,5 Token/s).
- ⚑ **P mal V auf den Tensor Cores lädt vorab** (`myl_tc_pv`): Werte und zerlegte Wahrscheinlichkeiten des nächsten Schritts kommen in Register, während der laufende rechnet. Vorlauf bei 16 k 17,2 → 16,9 s, bei 64 k 100 → 94,7 s; Tokenfolgen gleich.
- ⚑ **Die Eingaben der Tensor-Core-Matrizen einmal zerlegt** (`myl_tc_x`, `Kartenweg::stapel_starten`): je Start jede verschiedene Eingabe einmal in Bytewörter (bei vier Bit gleich in der Spaltenfolge der Halbbytes), die Kerne lesen nur noch Wörter. Vorher zerlegte jede Fadengruppe jedes Warps dieselben Eingaben neu, bei einer dichten Projektion rund 768 Mal. Vorlauf: 1672 Token 2,04 → 1,94 s, 4 k 4,4 → 3,9 s (1054 Token/s), 16 k 16,9 → 15,4 s (1063 Token/s), 64 k 94,7 → 90,8 s, 128 k 295 → 271 s; Abdrücke und Tokenfolgen gleich. Probe: die drei Matrixkerne laufen nach `myl_tc_x`.
- ⚑ **P mal V mit Abschnitten zu 4096 Positionen** (`TC_PV`): jede Fadengruppe fällt ihre Summen atomar in die Hilfe; mit 256 Positionen bekam bei 128 k jeder Wert rund 512 atomare Additionen. 64 k 90,8 → 84,7 s.
- ⚑ **Die Exponenten nicht gespeichert** (`myl_kachel_exp` mit `schreiben = 0`, `myl_kachel_norm` bildet sie aus Punkten und Größtem neu): ein Schreiben und ein Lesen je Position und Kopf weniger. 64 k → 83,3 s.
- ⚑ **Der Zustandsschritt neu verteilt** (`zs_rechnen`, `myl_zustand_spalten_folge`): je Warp zwei ganze Spalten, je Bahn vier Zeilen, beide Summen über die Zeilen als Tausch im Warp statt vier Schranken und einer Schleife in einem Faden. Der Zerfall `rr128(s g, zerfall)` als zwei Produkte 32 × 32 Bit, wo 0 ≤ g < 2³¹ (`rr_mal_klein64`), sonst mit `__mul64hi` (`rr_mal64`); die Rundung „Hälfte gerade“ über einen Übertrag (`rr_auf`); die Summe aus zwei Hälften ohne 128-Bit-Rechnung (`rr_haelften64`). Gegen `rr128` mit 50 Millionen Fällen (Grenzwerte, Rundungsgrenzen) geprüft, 0 Abweichungen. Die Eingaben des nächsten Tokens werden vorab geladen; die Folge läuft mit 4 Warps je Block und höchstens 72 Registern (`Allgemein::folge_starts`), damit alle Blöcke in einer Welle auf den 84 SMs liegen (vorher ein Block je SM, zwei Wellen). Einzelschritt der Erzeugung: Laden und Speichern über eine gepolsterte Kachel, also wieder zusammenhängend. Kern 4,08 → 2,89 ms je Stück.
- ⚑ **Die Matrixkerne mit höchstens 128 Registern** (`myl_tc_mm8`, `myl_tc_mm4`): mit 130 passte nur ein Block je SM; `myl_tc_mm4` 1,76 → 1,26 ms. Beim Paar (229 Register) lagert die Grenze aus (4,57 ms), dort keine.
- ⚑ **Die Vorbereitung der Zustandsschicht alle Token zugleich** (`myl_zustand_vorbereiten_folge`, `myl_fenster_nachziehen`): nur die Faltung hängt am Token davor, und nur über ihr Fenster aus den Eingaben der drei Token davor, die schon in der Tafel stehen (`faltung_kanal_folge`). Danach zieht ein eigener Start das Fenster nach. Vorher liefen die Token in einer Fadengruppe der Reihe nach (128 k: 19 s).
- Stand: 1672 Token 1,62 s, 16 k 12,4 s (1316 Token/s), 64 k 72,3 s, 128 k 228 s (574 Token/s); alle Abdrücke gleich, auch gegen den alten Weg.
- ⚑ **P mal V ohne Korrekturglieder** (`myl_mma_vz`, `myl_dp4a_vz`): die Wahrscheinlichkeiten ohne Vorzeichen zerlegt (w = 256 wh + wl, `myl_kachel_norm`), die Werte als v = 256 (v >> 8) + (v & 255); mit den gemischten MMAs (`u8.s8`, `u8.u8`) ist w v = 65536 wh vh + 256 (wh vl + wl vh) + wl vl ohne Zeilen- und Spaltenglieder. Schritte, in denen alle 16 Zeilen eines Warps nur Nullen haben (bei 64 k 38 %), fallen weg (`myl_irgendein`; im Nachbau für den ganzen Block, weil dort Tausch und Ersatz der Tensor Cores über Schranken des Blocks laufen; mit Entscheidung je Warp hing der Nachbau). Probe: alle vier Vorzeichenarten des Bausteins.
- ⚑ **Reihenfolge der Blöcke** (`myl_tc_pv`, `myl_tc_punkte`, `tc_mm_rumpf`): die Karte verteilt Blöcke in der Folge x + gx (y + gy z). Bei P mal V laufen jetzt die Dimensionsscheiben derselben Wahrscheinlichkeiten nebeneinander (vorher 36 % Treffer im L2, 413 MB aus dem Speicher je Start), bei den Punkten die Token-Kacheln desselben Abschnitts (die Schlüssel einmal aus dem Speicher), bei den Matrizen die Token-Kacheln derselben Gewichtszeilen. Die Punkte rechnen je Fadengruppe vier Abschnitte zu 32 Positionen (`TC_PT`).
- Stand: 16 k 12,2 s (1341 Token/s), 64 k 67,9 s, **128 k 202 s** (648 Token/s); alle Abdrücke gleich, auch gegen den alten Weg. Profil 128 k: Punkte 43 s, P mal V 37 s, Zustandsfolge 27 s, Matrizen 47 s, Exponenten und Normierung 20 s (beide zu 72–80 % am Speicher).
- ⚑ **Die Fragmente der Punkte am Stück** (`MylW4`, `tc_lage`): je Schritt braucht eine Bahn die Bytewörter w0 = 8 s + t und w1 = 8 s + 4 + t, hoch und tief. Abfragen (`myl_tc_q`, `ka_qb`) und Schlüssel (gemeinsamer Speicher, 64 Byte Polster je Zeile gegen Bankkonflikte) liegen jetzt als 16 Byte {hoch w0, hoch w1, tief w0, tief w1}: ein Zugriff zu 128 Bit statt vier zu 32. Laut ncu war `myl_tc_punkte` an diesen Ladevorgängen gebunden (Tensor Cores zu 29 % beschäftigt, DRAM 33 %).
- Befund zur verschmolzenen Aufmerksamkeit: Die Punkte hängen nicht am Speicher, sondern am Laden der Fragmente; drei Durchgänge mit Neuberechnung würden diesen Teil verdreifachen und wären auf dieser Karte langsamer. Nicht gebaut.
- Stand: 16 k 12,3 s, 64 k 67,2 s, **128 k 195 s** (672 Token/s); alle Abdrücke gleich, auch gegen den alten Weg.
  - Verworfen: dieselbe Lage für P mal V (Wahrscheinlichkeiten und Werte; ohne Wirkung, verlangte kap durch 32 teilbar); die Abfragen des nächsten Schritts vorab laden (ohne Wirkung).
  - Verworfen: Ablage 256 statt 64 MB (keine Wirkung); Registergrenzen für `myl_tc_pv` (2 Blöcke) und `myl_tc_punkte` (3 Blöcke), beide langsamer; leere Token-Teilkacheln in `tc_mm_rumpf` überspringen (bricht das Abrollen, 64 k 67,9 → 69,7 s).
  - Verworfen: der Folgekern mit 32 statt 16 Zeilengruppen (mehr Warps gegen die Wartezeit, die Nsight Compute zeigte: 0,76 Wellen, ein Befehl je 14 Takte); 16 k 18,0 statt 17,2 s.

### v0.159.0 (2026-12-14, `integer-llm-kernels` 0.97.0, `integer-llm-runtime` 0.111.0): Sehr langer Kontext auf einer Karte, ganzzahlig auf den Tensor Cores

- ⚑ **Gemessen bis 128 k Kontext** (35B, eine Karte, vorübergehender Messtreiber: die ersten N Token eines langen Texts als Prompt, dann ein Token getrennt und 64 weitere). Die Tokenfolgen bei 4 k, 8 k, 16 k, 32 k und 64 k gleich denen des alten Wegs (`MYL_ACHTUNG_GETEILT=0 MYL_KARTENWEG_GRAPH=0`), bei 128 k gleich über zwei verschiedene neue Wege (geteilt und in Kacheln).

  | Kontext | Vorlauf vorher → jetzt | Erzeugung vorher → jetzt |
  |---|---|---|
  | 4 k | 512 → 788 Token/s | 112 → 138 Token/s |
  | 16 k | 318 → 684 Token/s (51,5 → 24 s) | 54 → 125 Token/s |
  | 32 k | 203 → mindestens 419 Token/s (162 → 78 s, vor den Kacheln) | 32 → mindestens 104 Token/s |
  | 64 k | 110 → 397 Token/s (596 → 165 s) | **1,35** → 91 Token/s |
  | 128 k | 117 → 258 Token/s (1118 → 509 s) | 41 → 63 Token/s |

  ⚠️ **Das volle Fenster (262 144) passt nicht auf eine Karte:** Der KV-Spiegel braucht 20 KB je Position (5,4 GB voll), neben rund 19 GB Modell; bei 128 k lag die Spitze bei 21,3 von 23 GB. Darüber rechnet ein Speicher auf der CPU (mit Meldung). Das volle Fenster braucht zwei Karten und dort den gebündelten Vorlauf (offen).
- ⛔️ **Ab 65 536 Positionen rechnete jeder Token auf der CPU, ohne ein Wort** (`Kartenweg::spiegel_bereit`): Der KV-Spiegel wuchs auf die nächste Zweierpotenz (2,6 GB) und wurde belegt, solange der alte (1,3 GB) noch lag; das Belegen scheiterte, `token` gab still `None`. Jetzt erst freigeben, dann belegen, in Schritten von einem Viertel auf ganze 4096 Positionen; scheitert es doch, steht es einmal im Protokoll.
- ⚑ **Ganzzahlige Rechnung auf den Tensor Cores** (2026-12-14, auf Entscheidung des Projektinhabers): `myl_mma_s8` (`mma.sync m16n8k32`, int8 mal int8, Summen in int32) ist exakt und in jeder Reihenfolge dieselbe ganze Zahl, solange keine Summe überläuft; die Aufrufer halten die Grenzen (je Summe unter 2^24). Der Determinismus-Vertrag schloss Tensor Cores aus, weil sie in Gleitkomma die Reihenfolge offen lassen; ganzzahlig gibt es diese Freiheit nicht. Vor sm_80, auf AMD und im Nachbau rechnet ein Ersatz über Nachbarbahnen und `dp4a` dieselben Zahlen (`myl_holen`, im Nachbau über ein gemeinsames Feld). Probe `myl_mma_probe` gegen die CPU (Grenzen von int8); Gegenprobe mit vertauschten B-Registern nur auf der Karte rot, der Nachbau grün: die Karte rechnet wirklich auf den Tensor Cores, der Ersatz trifft dieselbe Lage der Fragmente.
  - **Die Punkte im Vorlauf** (`myl_tc_punkte`): 16 Token mal 8 Abfrageköpfe (128 Zeilen) mal 32 Positionen je Fadengruppe; q und k in Bytes zerlegt, HH, HL + LH, LL aus vier `mma` je Schritt, die festen Glieder je Zeile und Position über Tausch.
  - **P mal V im Vorlauf** (`myl_kachel_norm`, dann `myl_tc_pv`): erst die Wahrscheinlichkeiten einmal je Position, dann 128 Zeilen mal 64 Dimensionen, die Werte je Schritt umgestellt im gemeinsamen Speicher.
  - **Die Matrizen des Stapels** (`myl_tc_mm8`, `_4`, `_4p`, eine Vorlage `tc_mm_rumpf<MODUS>`): 128 Zeilen mal 32 Token je Fadengruppe; int8 als 256 H + L + 128 sum w, vier Bit je Gruppe q = 256 H + L + 128 sum c, dann q Schritt + (sum x) Versatz in int64; das Paar danach mit `silu_produkt`. Proben int8, vier Bit und Paar, Gegenproben rot. Abschalten (auch die Aufmerksamkeit) mit `MYL_TENSORKERNE=0`.
  - Vorlauf bei 64 k: 165 → 132 (Punkte) → 114 (P mal V) → 105 s (Matrizen); bei 16 k 24 → 17,9 s, bei 4 k 5,2 → 4,4 s (922 Token/s); 128 k 509 → 326 → 307 → 295 s. Prompt mit 1672 Token 2,42 → 2,16 s. Tokenfolgen und Abdrücke gleich.
  - **Vorbereitet statt je Kachel zerlegt** (2026-12-14): die Abfragen einmal je Token in die Hilfe (`myl_tc_q`), die Schlüssel einmal je Fadengruppe gemeinsam in den gemeinsamen Speicher, die Wahrscheinlichkeiten von `myl_kachel_norm` gleich als Bytewörter hinter der Ablage (`ka_wb`). Vorlauf bei 64 k 105 → 101 → 100 s. Verworfen: P mal V mit 32 statt 64 Dimensionen je Fadengruppe (weniger Register, aber doppelt so viele Ladevorgänge: 106 s). Nsight Compute: `myl_tc_pv` mit 186 Registern, eine Fadengruppe je Multiprozessor, Rechenwerke zu 16 % belegt; `myl_tc_punkte` 128 Register, 54 %.
  - 📌 Die Kerne liegen noch rund fünf- bis siebenfach über dem, was die Rechnung verlangt (Fragmente unmittelbar aus dem Speicher, Zerlegung je Wert, die Wahrscheinlichkeiten je Dimensionsscheibe neu). Offen: gemeinsamer Speicher für A und B, die Experten (bei 16 k 5,3 s: im Mittel 16 Token je Experte, die Kachel zu 32 halb leer), der Zustandsschritt verschränkt über Stücke (bei 16 k 7,1 von 18 s).
- ⚑ **Die Aufmerksamkeit im Vorlauf in Kacheln** (`myl_kachel_punkte`, `_exp`, `_pv`, `_pv4`, `_summe`; `Kartenweg::achtung_kachel_z`): Gitter KV-Kopf mal Schlüsselabschnitt mal Kachel zu vier Token; eine Fadengruppe lädt einen Abschnitt der Schlüssel einmal und rechnet ihn für vier Token und alle Abfrageköpfe ihres KV-Kopfs (16 auf 2 beim 35B). Größtes (`atomicMax`), Summe modulo 2^32 und Wahrscheinlichkeit mal Wert (`atomicAdd` in int64) über ganzzahlige Atomics in eine Hilfe je Token, also keine Puffer, die mit den Abschnitten wachsen; `myl_kachel_summe` stellt die Hilfe zurück. Punkte und P mal V mit `dp4a` über in Bytes zerlegte Werte (x = 256 hoch + tief + 128; bei P mal V nur mit höchstens 14 Bit je Wahrscheinlichkeit, das 35B hat 14; für w = 0 geht die Zerlegung exakt auf).
- ⚑ **Die Aufmerksamkeit beim Dekodieren je KV-Kopf** (`myl_achtung_punkte`, `_pv`, ab 512 Positionen geteilt): alle Abfrageköpfe eines KV-Kopfs in einer Fadengruppe; die Punkte mit acht Fäden je Position (ein Warp liest vier Zeilen am Stück) und `dp4a`; Größtes und Summe aller Abschnitte einmal je Fadengruppe statt einmal je Faden (bei 64 k las jeder Faden 512 Werte). Erzeugung bei 64 k: 62 → 72 → 87 → 91 Token/s.
  - Verworfen: das Dekodieren über die Kachelkerne mit einem Token (16 k: 125 → 107 Token/s, drei Viertel der Kachel bleiben leer).
- ⚑ **Der Kachelkern der Matrizen je Fall** (`myl_mm_stapel8`, `_4`, `_4p`, eine Vorlage `mm_stapel_rumpf<MODUS>`; gemischte Tabellen weiter `myl_mm_stapel`): Nsight Compute zeigte 168 Register und drei Fadengruppen je Multiprozessor. Dazu doppelt gepuffert über Register. Prompt mit 1672 Token: 3,18 → 3,00 → 2,42 s. Verworfen: `__launch_bounds__` mit vier Gruppen (2,54 s, der Kern lagert aus).
- 📌 **Ein Fehler, nur bei langem Kontext gesehen:** Mit so vielen Fäden wie Positionen je Abschnitt liefen bei 16 k 224 Fäden; `groesstes32` faltet als Baum und verlangt eine Zweierpotenz, das Größte war falsch (andere Tokenfolge). Die Abdrücke der kurzen Messungen trafen es nicht. Der Abgleich bei langem Kontext gehört in jede Prüfung.
- 📌 **Die Probe der Aufmerksamkeit war zu grob:** Mit Werten bis 3000 wählt die Softmax fast nur eine Position, eine Verschiebung der Punkte je Schlüssel fiel nicht auf (eine Verschiebung je Abfrage hebt die Softmax ohnehin auf). Jetzt zusätzlich eine weiche Softmax (Werte bis 24); dort ist die Gegenprobe rot.
- Proben: die geteilte Aufmerksamkeit auch in z (die Ableitung in z kennt jetzt Proben aus mehreren Starts), die Kacheln mit zwei Token verschiedener Länge (die Maske) mit 15 und 14 Bit samt Rückstellung der Hilfe, die drei Kachelkerne der Matrizen je Fall; jede mit Gegenprobe rot.
- Das Produkt q mal k auch im Einzelkern der Aufmerksamkeit in int32 statt int64 (dieselbe Summe). Der Puffer der Abschnittswerte entfällt, wenn die Köpfe zu den Kacheln passen; sein Platz geht an die Ablage.

### v0.158.0 (2026-12-14, `integer-llm-kernels` 0.96.0, `integer-llm-runtime` 0.110.0): Der gebündelte Vorlauf auf der Karte, die Erzeugung als aufgenommener Ablauf, Prompt und Aufbau schneller, der Nachbau übersetzt mit g++ 13

- ⚑ **Die Erzeugung als aufgenommener Ablauf** (CUDA Graph, eine Karte; `Kartenweg::ebenen_im_graph`): Die Ebenen eines Tokens werden beim ersten Token aufgenommen und danach je Token abgespielt, statt rund 600 Starts einzeln einzureihen. Nur die beiden Kerne, die an der Position hängen (Vorbereitung der Aufmerksamkeit, Aufmerksamkeit), starten zwischen den elf Abschnitten wie bisher; ändern sich die Adressen von Zustand oder KV-Spiegel, wird neu aufgenommen. Ohne die Funktionen im Treiber (AMD) wie bisher; abschalten mit `MYL_KARTENWEG_GRAPH=0`. `bench_probe`, 128 Token: 143 bis 146 → 149 bis 150 Token/s, Abdruck `0e75809a…`.
  - 📌 Verworfen: die beiden über ihre Hüllen in z mit einer Tafel im Ablauf (die Aufmerksamkeit kostete so 1,78 statt 1,24 ms je Token bei 1700 Token Kontext).
- ⚑ **Die Aufmerksamkeit beim Dekodieren über die Positionen geteilt** (ab 512 Positionen, Abschnitte zu 128; `myl_achtung_punkte`, `_exp`, `_pv`, `_summe`): Gitter Köpfe mal Abschnitte statt 16 Fadengruppen auf 84 Multiprozessoren. Größtes, Summe modulo 2^32 und die int64-Summen hängen nicht an der Reihenfolge, also dieselben Zahlen; Probe mit Abschnitten zu 8 und 16 (letzter unvollständig) gegen `aufmerksamkeit_einer_abfrage`, Gegenprobe rot. Abschalten mit `MYL_ACHTUNG_GETEILT=0`. Erzeugung hinter 1672 Token Prompt: 126 → 132 (Ablauf) → 143 Token/s, Abdruck `6f0d85a1…`.
- 📌 Gemessen und verworfen: im Paar aus gate und up zwei Wörter je Matrix vorab laden (gleich schnell, wie schon am 2026-12-13 beim Sammelkern).
- Wo die Zeit eines Tokens jetzt bleibt (Nsight Systems, kurzer Kontext): je Ebene der Zustandsschicht rund 143 µs, davon etwa 86 µs Matrizen (die großen int8-Projektionen über 900 GB/s, die Experten in vier Bit rund 400 GB/s) und 57 µs kleine Kerne in Folge (Zustand 30, zwei ResidualNorm 14, Router 10); dazu der Kopf rund 1 ms.

- ⚑ **Ein Prompt mit 1672 Token in 3,2 statt 28,6 s** (35B, eine Karte, `bench_probe`, 64 Token Decode, Abdruck in jedem Lauf `6f0d85a1…`); der Vorlauf selbst 2,9 s, rund 570 Token/s. Schritte, jeder bitgleich gemessen:

  | Schritt | Prompt |
  |---|---|
  | Ausgang: gebündelt auf der CPU | 28,6 s |
  | Token für Token durch den Kartenweg (unten) | 12,0 s |
  | gebündelter Vorlauf, Sammelkern je Token in einer Schleife | 11,7 s |
  | Kachelkern mit `dp4a` für die Matrizen | 7,1 s |
  | die kleinen Kerne aller Token in einem Start (Hüllen in z) | 4,6 s |
  | Zustandsschritt als Folge, Stücke zu 512 Token | 4,3 s |
  | Kopf parallel gepackt (vorher 1,45 s beim ersten Token) | 3,2 s |

- ⚑ **Der Agentenauftrag in 21,6 s** (vorher 68,6 und 31,0 s; derselbe Verlauf, 2078 Token bis 3857 Kontext): Vorbereitung 51,3 → 14,0 → 4,35 s, Erzeugung unverändert 17,2 s. Ein Werkzeugergebnis von 30 Token kostet 0,2 s; dort überwiegen die festen Kosten je Stück (ein Abgleich je Ebene).
- ⚑ **Der gebündelte Vorlauf** (`runtime/src/kartenweg.rs`, `Kartenweg::vorlauf`, vorerst eine Karte; zwei Karten rechnen Token für Token wie unten): Die Schritte eines Tokens (`Teil::mischer`, `gemisch`, `abschluss`) gehen jetzt an eine Senke (`Schritt`). Beim Dekodieren führt sie jeden sofort aus wie bisher; im Vorlauf sammelt sie die Schritte aller Token einer Ebene, jedes Token mit eigenem Arbeitsbereich, und rechnet Schritt für Schritt über alle Token. Erlaubt, weil jeder Kern nur an seinem Token hängt oder, wo nicht, an den früheren Token derselben Art Kern (Zustand, Faltungsfenster, K und V davor). Dabei:
  - jede Tabelle des Sammelkerns in einem Start für alle Token (`myl_mm_stapel`, Kacheln zu 64 Zeilen mal 16 Token, int8 und vier Bit mit `dp4a`, vier Bit je Gruppe mit festem Schritt und Versatz; sonst `myl_mv_stapel`);
  - die Experten nach dem Router je Experte gesammelt (ein Abgleich je Ebene holt die Wahl aller Token), jeder Experte liest seine Gewichte einmal je Stück;
  - die unabhängigen kleinen Kerne in einem Start (Hüllen `<kern>_z`: je Token `blockIdx.z` eine Zeile mit den Argumenten des Einzelstarts; die Aufmerksamkeit mit eigener Ablage je Token);
  - Faltung und Zustandsschritt der Reihe nach in einem Start (`myl_zustand_vorbereiten_folge`, `myl_zustand_spalten_folge`: jede Fadengruppe besitzt ihre Kanäle bzw. Spalten ganz; der Zustandsschritt hält seinen Teil über alle Token in Registern, eine gemeinsame Gerätefunktion `zs_schritt` mit dem Einzelkern);
  - Tabellen über festgehaltenen Speicher im Strom hinauf (`Wegkarte::wirtspuffer`, `Wegpuffer::hoch_im_strom`, `cuMemcpyHtoDAsync`), ohne die Funktion synchron wie bisher.
  - Abschalten mit `MYL_KARTENWEG_STAPEL=0` (dann Token für Token).
- Neue Kerne mit Proben auf jeder Karte und im C++-Nachbau, je mit Gegenprobe (verfälscht rot): `myl_mv_stapel` und `myl_mm_stapel` (int8 über zwei Kacheln in y, vier Bit, Paar mit SiLU, Auftrag ohne Token), jede Hülle in z (jede Probe eines Kerns mit Hülle noch einmal für zwei Token mit eigenen Puffern), die beiden Folgen (der Zustandsschritt drei Token nacheinander gegen die CPU samt Endzustand). Der Probenschritt kennt dafür ein Gitter in z, der Nachbau liest es mit.
- 📌 **Gemessen und verworfen:** der Sammelkern je Token in einer Schleife (11,7 s: hängt an der Latenz wie beim Dekodieren, nur einmal je Token) und zwei Kerne mit 32 Bahnen je Zeile und Eingaben im gemeinsamen Speicher (9,0 bis 9,6 s: zu viele Reduktionen und Vorbereitungen je Zeile). Erst die Kachel zu 4 Zeilen mal 2 Token je Faden trug.
- ⚑ **Der Prompt läuft über den Kartenweg** (`runtime/src/model.rs`, `vorbereiten_stapel_innen`; jetzt nur noch der Rückfall hinter dem gebündelten Vorlauf, etwa mit zwei Karten): Token für Token durch denselben Weg wie beim Dekodieren, ohne Kopf; zurück kommt derselbe Zustand vor der Schlussnorm. Vorher rechnete die Vorbereitung gebündelt auf der CPU (beim 35B rund 58 Token/s), während ein ganzer Token auf der Karte 7 ms kostet. Was der Weg nicht nimmt, rechnet ab dort die CPU wie bisher; mit einem Blick nach jeder Ebene (`vorbereiten_stapel_mit_ebenen`) bleibt alles auf der CPU. Abschalten mit `MYL_KARTENWEG_VORLAUF=0`. Gemessen mit `bench_probe`, 1672 Token Prompt, 64 Token Decode, Abdruck in allen vier Läufen `6f0d85a1…`:
  - eine Karte: 28,6 → 12,0 s (58 → 140 Token/s);
  - zwei Karten: 24,2 → 10,0 s (69 → 167 Token/s).
- ⚑ **Ein Agentenauftrag in 31 statt 69 s** (35B, eine Karte, vier Werkzeuge, fünf Schritte, KV-Speicher über die Schritte stehend; derselbe Verlauf mit 2078 erzeugten Token bis 3857 Token Kontext): Vorbereitung 51,3 → 14,0 s, Erzeugung 17,3 → 17,0 s, Aufbau des Kartenwegs einmalig 39 → 5,8 s. Ein Werkzeugergebnis von 30 Token kostet jetzt 0,3 statt 2,5 s.
- ⚑ **Der Kopf in 0,24 statt 1,45 s auf der Karte** (beim ersten Token): `kopf12_packen` in Stücken ganzer Zeilen auf alle Fäden, dieselben Bytes.
- ⚑ **Der Aufbau des Kartenwegs in 5,7 statt 39 s** (eine Karte, 35B; zwei Karten 10,4 s): `zeilen_von` und `spalten_von` kopierten die Gewichte mit `flat_map(.. to_vec()).collect()`, also jeden Bereich zweimal und Byte für Byte ohne bekannte Länge. Jetzt blockweise in einen Vektor passender Größe (`bereiche_von`). Nsight Systems zeigte vorher nur rund 4 s in Treiberaufrufen (Belegen, Hochladen), den Rest auf der CPU.
- ⛔️ **Die rote CI seit v0.157.0 behoben** („Kisten rechnen (Linux)“, `cargo test --features cuda,rocm --lib ressourcen::karten`, Exit 101 bei `a095593` und `433bd358`): Der Nachbau der Karten (`nachbau.hpp`) legt je Fadengruppe eine `std::barrier` auf den Stapel und ihre Adresse in die globale `myl_schranke` (seit dem Tausch im Warp). g++ 13 von Ubuntu 24.04 meldet das als `-Wdangling-pointer`, mit `-Werror` scheitert das Übersetzen und mit ihm alle fünf Nachbauproben. Der Übersetzer der Nix-Umgebung meldet es nicht, darum lokal grün. Jetzt setzt `myl_starten` den Zeiger nach jeder Gruppe zurück. Belegt im Behälter `ubuntu24.04` mit g++ 13.3 (`CXX=g++`): vorher fünf Proben rot, nachher alle 421 Proben der Kerne grün; lokal die 28 Kartenproben grün.
  - 📌 Lokal nachgestellt mit `.github/ci/kisten.sh pruefen rechnen` (ohne Karte, ohne Artefakte) war alles grün; erst der Übersetzer der CI zeigte den Fehler. Wer den Nachbau ändert, übersetzt ihn auch mit dem g++ von Ubuntu.

### v0.157.1 (2026-12-14, `integer-llm-kernels` 0.95.1, `integer-llm-runtime` 0.109.1): Eine Karte rund 145 Token/s, der Kartenweg wartet auf das Hochgeladene

- ⚑ **Eine Karte schneller** (Nacht zum 2026-12-14, gemessen mit Nsight Systems und, im Docker-Behälter des CUDA-Abbilds, Nsight Compute; `messen.sh`, 64 gegen 192 Token, Abdruck je `c08c48e1…`):
  - Residual und Norm: die letzte Fadengruppe lädt je Faden erst alle ihre Werte, dann rechnet sie (vorher wartete jede Runde einzeln auf den Speicher, weil das Schreiben nach `n_aus` die nächsten Ladevorgänge nicht überholen durfte): 7,70 → 7,52 ms je Token.
  - Sammelkern mit 4 statt 8 Warps je Fadengruppe (`SAMMEL_Y` in `kerne.cu` und `treiber.rs`): Nsight Compute zeigte 0,76 und 1,52 Wellen (vier Gruppen je Multiprozessor bei 64 Registern); kleinere Gruppen verteilen sich feiner: 7,51 → 7,38 ms.
  - Router: der Rang in bis zu acht Teilen je Logit, mit 1024 Fäden (die Teilränge addiert, dieselbe ganze Zahl): 7,39 → 7,36 ms. Router-Probe mit 256, 512 und 1024 Fäden. Dazu die Gewichte der gewählten Experten im ersten Warp statt in einem Faden (Softmax, Boden eins und Summenkorrektur je Bahn, Größtes über Tausch): Router 12,1 → 10,6 µs, 7,36 → 7,31 ms.
  - Die Logits über einen festgehaltenen Zwischenpuffer (`cuMemAllocHost`, `Karte::runter_ueber_puffer`), ohne den Vektor vorher zu nullen: 7,31 → 7,27 ms. Ohne die Funktion im Treiber, bei AMD und nachgebildet wie bisher.
  - ⚑ **Ein Paar aus gate und up** im Sammelkern (Merkbit 0x400 am gate, 0x800 am folgenden up): Die Gruppen des gate rechnen Zeile z beider Matrizen mit einmal gelesenen vorbereiteten Eingaben und schreiben gleich `silu_produkt`; das up hat keine eigenen Gruppen, sein `aus` zeigt auf die Werte der SiLU. Der eigene SiLU-Start der Experten entfällt. Probe auf jeder Karte und im C++-Nachbau (Rechts- und Linksschieben, unvollständige letzte Gruppe), Gegenprobe mit falscher Skala rot. 7,28 → 7,22 ms.
  - Aufmerksamkeit mit 1024 Fäden je Kopf: die Punkte in 32 statt 8 Warps, die Summe Wahrscheinlichkeit mal Wert in Teilen der Positionen (bei 256 Werten je Kopf vier Teile, in fester Reihenfolge addiert, exakt in int64); vorher ging ein Faden je Dimension alle Positionen nacheinander durch. Mit wachsendem Gespräch wächst der Gewinn. Probe mit 64 (ein Faden je Dimension), 256 und 1024 Fäden. 7,22 → 7,12 ms.
  - Das Paar aus gate und up mit zwei Zeilen je Warp statt einer (halb so viele Fadengruppen, jede zwei Zeilen nacheinander): 7,12 → 7,10 ms. Verworfen: lange int8-Zeilen auf zwei Warps geteilt (7,13 ms).
  - ⚑ **Die Pause zwischen zwei Token** (Nsight Systems: rund 245 µs, die Karte wartet auf den Wirt), in drei Schritten:
    - `argmax_int` in Abschnitten zu 2048 (das Größte ohne Sprung, die Stelle nur im übertreffenden Abschnitt; dieselbe kleinste Stelle bei Gleichstand, Test gegen den Lauf Wert für Wert mit Gleichständen über Abschnittsgrenzen): 50 → 24 µs je Token, 7,10 → 7,03 ms.
    - Der verborgene Zustand kommt herunter, sobald die Ebenen durch sind (Ereignis im Hauptstrom vor dem Kopf, der alte Standardstrom wartet nur darauf), und das Ziel der Logits wird beschrieben, solange der Kopf rechnet: 7,03 → 7,01 ms.
    - ⚑ **Der Kopf im Weg in vier Teilen** (`KOPF_TEILE`, je Teil ein Ereignis): Die Logits eines Teils kommen herunter und werden gewandelt, während die Karte die nächsten rechnet. Pause 245 → rund 90 µs, 7,01 → 6,94 ms. 8 und 16 Teile im Rauschen gleich; ohne gepackten Kopf (oder ohne Ereignisse) läuft er in einem Stück wie bisher.
  - Verworfen: ResidualNorm in einer Gruppe zu 512 Fäden (7,34 ms), ihre Quadratsumme über den Warp-Tausch statt des Baums (gleich), die Logits ohne Zwischenpuffer direkt in das beschriebene Ziel (7,07 ms), der Rang im Router vierfach abgerollt (gleich), Zustandsschritt und Zustandsausgabe in einem Start (die letzte Gruppe je Kopf rechnet die Ausgabe; bitgleich, aber 7,07 gegen 6,96 ms: der Start wartet früher auf das Tor aus dem Nebenstrom, und die Ausgabe in 512 statt 128 Fäden kostet mehr, als der Start spart).
  - Gesamt in der Nacht: **7,70 → 6,94 ms je Token** (`messen.sh`, rund 144 Token/s).
  - 📌 Gemessen und verworfen: `dp4a` für int8 (mit Vorbereitung im gemeinsamen Speicher 7,75, direkt aus der Eingabe mit `__byte_perm` 7,63 gegen 7,51 ms) und für vier Bit ohne Vorbereitung (7,45 gegen 7,36); vier Wörter je Runde bei vier Bit (7,45); zwei Zeilen eines Warps verschränkt (7,36, ohne Wirkung); 2 Warps je Gruppe (7,79); eine Zeile je Warp bei vier Bit oder vier bei kurzen Zeilen (7,46 bis 7,50); Residual und Norm mit 1024 Fäden (startet nicht, 94 Register). Der Sammelkern hängt auf dieser Karte an der Speicherlatenz, nicht an der Zahl der Befehle. Ebenso verworfen: Router-Matrix und Router in einem Start (letzte Gruppe wählt, 7,24 gegen 7,21 ms), Vorabholen der Zeilen in den L2 (7,46 gegen 7,22), Zustandsschritt in 16 Spalten mal 32 Gruppen (7,27), vier Runden je Bahn im Kopf (7,41), Registergrenzen am Sammelkern (7,34 und 7,40).
  - 📌 **Wo die Zeit bleibt** (Nsight Compute): Der Kopf, ein großer Kern mit 62 Wellen, erreicht 96 % der DRAM-Bandbreite (948 GB/s). Die Matrizen der Ebenen laufen in rund 310 Starts je Token und erreichen 50 bis 75 %; ihre rund 1,9 GB je Token bräuchten bei voller Bandbreite etwa 2 ms, sie brauchen 4,3 ms. Der Rest ist Anlauf und Auslauf vieler kleiner, voneinander abhängiger Kerne; das Verschmelzen einzelner Paare änderte daran nichts. Der Weg über 150 Token/s auf einer Karte ist ein dauerhaft laufender Großkern (Fadengruppen über die Ebenen hinweg, Abhängigkeiten über Zähler statt über Starts).
- `rocm` allein: `Kopfkarte::weg_starten` und `weg_abholen` gab es nur mit `cuda`, der Kartenweg rief sie auch unter `rocm`; jetzt unter beiden (die CI baut `runtime` nicht mit `rocm` allein).
- ⛔️ **Ein Wettlauf im Kartenweg behoben** (`runtime/src/kartenweg.rs`): Verborgener Zustand, KV-Spiegel und Faltungsfenster gehen im alten Standardstrom auf die Karte, die Kerne laufen seit v0.157.0 in zwei nicht blockierenden Strömen, die nicht auf ihn warten. Aus gewöhnlichem Arbeitsspeicher kehrt `cuMemcpyHtoD` zurück, bevor die Daten auf der Karte sind; ein Kern konnte so alte Werte lesen. Gesehen einmal unter Nsight Systems (Abdruck `aa3f1bb4…` statt `c08c48e1…` bei 64 Token). Jetzt setzt jede Karte nach dem Hochladen ein Ereignis im Standardstrom, und ihr Hauptstrom wartet darauf (der Nebenstrom wartet ohnehin auf den Hauptstrom). Belegt: sechs Läufe, vier davon unter Nsight, alle `c08c48e1…`; eine Karte 136 Token/s, also ohne Kosten.

### v0.157.0 (2026-12-13, `integer-llm-kernels` 0.95.0, `integer-llm-runtime` 0.109.0): Kopf und Gewichte dauerhaft auf den Karten, der Kartenweg auf einer und zwei Karten (12.99i, Stufen 1 bis 2b), und die Kalibrier-Umgebung unter NixOS

- ⚑ **Ziel des Projektinhabers (2026-12-13): Decode über 150 Token je Sekunde für das 35B-A3B in vier Bit auf einer RTX 3090 Ti, bitgleich.** Ausgangszahl auf einer Maschine mit zwei RTX 3090 Ti (ein Prozess, `bench_probe`, 32 Decode-Token): CPU 7,8, mit Karten 8,1 Token/s; der Decode rechnete ganz auf der CPU (die Karten erst ab 64 Zeilen).
- 📌 **Profil des Decodes** (`perf`, nur Benutzerraum): 36 % der int16-Kopf (248 320 x 2 048, rund 1 GB je Token), 34 % `dot_avx2` (die dichten int8-Matrizen), 13 % `zustandsschicht::spalten_schritt`, 12 % `vierbit_zeile` (Experten).
- ⚑ **Der Kopf liegt dauerhaft auf den Karten** (`kernels`: `ressourcen::karten::Kopfkarte`; `runtime`: `LmHead::auf_karte`). Neuer Kern `myl_kopf` in `kerne.cu`: int16 mal int16, exakte Summe in int64 über 32 Bahnen je Zeile, zusammengeführt über den gemeinsamen Speicher, `umskalieren` und Kappen auf int32 genau wie `logits_stapel_aus_normierten`. Jede Karte, die rechnen darf, hält einen Zeilenbereich nach ihrem Anteil; je Token gehen 4 KB hinauf und 1 MB Logits herunter. Abschalten mit `MYL_GPU_KOPF=0` (oder `MYL_GPU_AB=0`).
- ⛔️ **Nur ein unveränderter Kopf:** angelegt aus dem lesend geöffneten Abbild der Artefaktdatei und nur gültig, solange `data` genau dieses Abbild ist. Jeder Schreibzugriff (das Training setzt Kopfzeilen) läuft über `DerefMut` von `Kopfdaten` und macht eine eigene Kopie; ab da rechnet der Kopf auf der CPU. Damit gilt die Regel im Kopf des Kartenmoduls weiter (kein Speicher, der sich Gewichte nach ihrer Adresse merkt): Der Kopf auf der Karte gehört dem `LmHead`, der ihn angelegt hat. Nach einem Fehler der Karte rechnet er auf der CPU weiter (`karte_abschalten`).
- Die drei Schranken auch für den Kopf: Selbstprüfung je Karte (`pruefung::kopf_pruefen`, 301 x 203 mit Extremwerten, drei Zusätze, Rechts- und Linksschieben, Kappen beidseitig), Nachbau auf der CPU (`nachbaukarte::kopf_starten`, jeder Zugriff gegen den belegten Speicher) und C++-Nachbau von `kerne.cu` (`der_kopf_rechnet_wie_die_cpu`, Fallart 3). Gegenprobe: `myl_kopf` ohne Kappen, Nachbau und Selbstprüfung auf beiden echten Karten rot. 📌 Die beiden Proben des C++-Nachbaus teilten sich einen Arbeitsordner und löschten ihn einander; jetzt einer je Probe.
- **Gemessen:** derselbe Abdruck über alle Logits wie auf der CPU (`13a60bf9…`), Decode **10,8 Token/s** (vorher 8,1). Der Kopf ist aus dem Profil verschwunden; es bleiben 54 % dichte int8-Matrizen, 21 % Zustandsschichten, 16 % Experten. Für das Ziel muss die ganze Ebene auf die Karte (Stufe 2).
- ⚑ **Stufe 2a: alle Gewichtsmatrizen dauerhaft auf den Karten** (`kernels`: `ressourcen::karten::Dauermatrix`, `dauer_rechnen`; `runtime`: `QTensor::auf_karte`, Feld `karte: Kartenplatz`). int8, ternär und vier Bit, je Matrix einmal hochgeladen auf die Karte mit dem wenigsten Dauerspeicher. `Buendelteil` und `Expertenteil` tragen die Matrix auf der Karte (`karte`, `gate_karte`, `up_karte`, `down_karte`); `linear_w8a16_buendel` rechnet diese Teile je Karte gesammelt (eine Kopie hinauf, alle Kerne, einmal warten, eine Kopie herunter) und den Rest auf der CPU; scheitert eine Karte, rechnet das ganze Bündel auf der CPU. Abschalten mit `MYL_GPU_DAUER=0`.
- ⛔️ **Dieselbe Regel wie beim Kopf, keine veraltete Kopie:** nur Gewichte aus der Artefaktdatei (int8 als Abbild, ternär und vier Bit), gebunden über einen `Weak` an genau den `Arc` ihrer `Gewichtsdaten`. Wer Gewichte ändert (das Training), ersetzt den ganzen `Arc`; ab da passt der Vergleich nicht, und die Matrix rechnet auf der CPU.
- 📌 **Mit den Kachelkernen war 2a langsamer als die CPU** (6,4 Token/s): Je Kartenaufruf warteten rund 500 µs auf die Kerne, Sperre, Kopien und Starten zusammen rund 40 µs. Die Kachelkerne rechnen 64 Zeilen mal 16 Eingaben; bei einer Eingabe arbeiten 15 von 16 Fadenspalten auf Nullen.
- ⚑ **Drei Vektorkerne** in `kerne.cu`: `myl_mv8`, `myl_mv3`, `myl_mv4`, dieselben Formate, Signaturen und Zeilenformeln wie die Kachelkerne, für genau eine Eingabe. Je Zeile 32 Bahnen, jede liest vier Gewichtsbytes am Stück; Teilsummen je Wort in int32 (Grenzen im Kernkommentar), dann exakt in int64, zusammengeführt über den gemeinsamen Speicher. Im C++-Nachbau wird das Wort über `__builtin_memcpy` gelesen (Aliasregel). Treiber: `Kern::Mv8`, `Mv3`, `Mv4` mit Fadengruppen 32 x 8; die Nachbildung auf der CPU rechnet sie mit der Zeilenformel des Grundkerns.
- Die drei Schranken für die Vektorkerne: Selbstprüfung je Karte (`pruefung::vektoren_pruefen`, alle Fälle der Kachelkerne, jede Eingabe einzeln), C++-Nachbau (Fallarten 4 bis 6, jeder Fall auch als Vektor) und Konformität mit `cuda` (55/55, die Dauermatrizen rechnen dabei mit). Gegenprobe: `myl_mv4` ohne Vorzeichen des Versatzes, Selbstprüfung auf beiden echten Karten und C++-Nachbau rot.
- **Gemessen** (raven-35b-a3b-int4, 128 Decode-Token, derselbe Abdruck `0e75809a…` wie die CPU): **Decode 13,7 Token/s** (CPU 8,1, Stufe 1 10,8). Je Token rund 240 Kartenaufrufe zu je rund 145 µs, zusammen etwa die Hälfte der Decodezeit; die andere Hälfte ist CPU (Zustandsschichten, Faltung, Aufmerksamkeit, Norm, Router). Für über 150 Token/s (6,7 ms je Token) reicht kein schnellerer Kern: Allein 240 Abgleiche mit der CPU kosten mehrere Millisekunden. Nötig ist Stufe 2b, die ganze Ebene auf der Karte mit einem Abgleich je Token.
- `bench_probe` gibt die Wanduhr der Dauermatrizen aus (`dauer_aufrufe`, `dauer_ms`; nur Messpfad). Wegen des Kartenplatzes je `QTensor` erlaubt `Feedforward` den Größenunterschied der Varianten (`clippy::large_enum_variant`, begründet im Code).

- ⚑ **Stufe 2b: der Kartenweg, ein Token ganz auf den Karten** (`runtime`: neues Modul `kartenweg`; `kernels`: `ressourcen::karten::weg`, öffentlich nur mit `cuda`). Alle Kerne aller Ebenen eines Tokens laufen hintereinander in den Strömen der Karten, und der Wirt gleicht einmal je Token ab: verborgener Zustand, neue Schlüssel und Werte der achtsamen Ebenen, gewählte Experten und die Logits. Der Weg schneidet die Matrizen selbst aus den Gewichten im Arbeitsspeicher zu und legt sie auf die Karten; solange er lebt, legt `QTensor::auf_karte` keine eigene Kopie an (`KARTENWEG_AKTIV`). Was er nicht kennt (Biase, Sigmoid-Tor im Zustand, Drehungen, Abstände außerhalb int8, vier Ströme, nicht teilbare Maße), lässt ihn aus, und der Token rechnet wie bisher. Abschalten mit `MYL_KARTENWEG=0`, eine Karte erzwingen mit `MYL_KARTENWEG_KARTEN=1`.
- Neue Kerne in `kerne.cu`, je einer Funktion der CPU nachgebaut: Norm, Residual, SiLU-Produkt, Tor, Faltung, Umskalieren, Router (Rang parallel, schreibt die Aufträge der Experten selbst in die Sammeltabellen), Mischen, RoPE, Aufmerksamkeit über den KV-Spiegel, Residual mit Norm in einem Start (mehrere Fadengruppen, die letzte rechnet die Norm, schneller Weg über eine atomare Quadratsumme, wenn sie in 64 Bit exakt bleibt), Zustandsschritt in Spaltenblöcken samt Vorbereitung (Faltung, Normen, Tore) und Ausgang (Kopfnorm, SiLU-Tor), Vorbereitung der Aufmerksamkeit (Normen, RoPE, KV ablegen). Der Sammelkern `myl_mv_sammel` rechnet alle Matrizen eines Schritts in einem Start aus einer Tabelle (int8, ternär, vier Bit; vier Bit mit vorbereiteten Eingaben im gemeinsamen Speicher).
- Die drei Schranken für jeden neuen Kern: Selbstprüfung je Karte (`kartenweg_proben.rs`, auch mehrstufige Fälle mit Adressfeldern), C++-Nachbau (Fallart 10, allgemein, mehrstufig) und der Abdruck über einen ganzen Lauf gegen die CPU.
- ⚑ **Zwei Karten über NVLink**, bitgleich: Jede Karte hält die Hälfte der Köpfe jeder Ebene (Zustand, Faltungsfenster, KV-Speicher und die Zeilen ihrer Projektionen) und rechnet die Hälfte der gewählten Experten; die Ausgangsprojektionen rechnet jede über ihre Hälfte der Eingangsspalten als rohe Summe in int64 (Merkbit `0x100` im Sammelkern) und schreibt sie in den Speicher beider. Die Karten warten über Ereignisse in den Strömen aufeinander, ohne den Wirt; ganze Zahlen addieren sich exakt. Residual mit Norm kennt dafür die Formen 2 (Teilsummen einer Projektion) und 3 (Teilsummen des Gemischs und des geteilten Experten).
- Zwei nicht blockierende Ströme je Karte (`Wegkarte::strom`): Die z-Projektion des Zustands und der geteilte Experte rechnen im Nebenstrom, während der Hauptstrom Vorbereitung, Zustandsschritt, Router und Experten rechnet.
- ⚑ **Der Kopf im Strom des Wegs** (`Kopfkarte::weg_starten`, `weg_abholen`): Die letzte Ebene rechnet die Schlussnorm auf der Karte mit, der Kopf startet aus ihr; die Logits kommen mit dem einen Abgleich zurück.
- Feinschliff, je an der Wanduhr gemessen: Zusammenführen im Warp statt über den gemeinsamen Speicher (Sammelkern, Kopf); eine Zeile je Warp bei langen Zeilen (mehr Fadengruppen); Aufmerksamkeit mit einem Warp je Position und der Summe als Baum. 📌 Langsamer gemessen und zurückgenommen: alle Wörter einer Zeile vorab laden (vier Bit), vier oder eine Zeile je Warp bei vier Bit, Registergrenzen am Sammelkern (ohne Wirkung), Router im Sammelkern (der Kern `myl_sammel_router` ist wieder entfernt), dauerhafte Fadengruppen, 16-Byte-Zugriffe, Softmax des Routers im Warp, parallele Suche des Auftrags im Sammelkern (beide ohne Wirkung), das SiLU-Produkt in der Vorbereitung der down-Projektion (Merkbit 0x200; langsamer, jede Fadengruppe rechnet die SiLU ihrer Eingabe neu).
- ⛔️ **Verklemmung zweier Sperren behoben** (`Dauermatrix`): `anlegen` hielt das Buch der belegten Bytes (`DAUERBYTES`), während es auf die Sperre der Karte wartete; `drop` und `anlegen_auf` nehmen die Sperre der Karte und dann das Buch. Legte ein Faden eine Matrix an, während ein anderer ein Modell verwarf, warteten beide für immer (in den parallelen Tests von `runtime` 15 Tests nach rund einer Minute, alle Fäden in `futex`). Jetzt reserviert `anlegen` die Bytes unter dem Buch, lässt es los und wartet erst dann auf die Karte; scheitert das Hochladen, gibt es die Reservierung zurück. Die Reihenfolge ist überall: erst die Karte, dann das Buch. Gefunden mit `gdb` (Stapel aller Fäden). Belegt: `runtime` mit `cuda` parallel dreimal 141 von 141 in rund 12 s, vorher nach 120 s bei 121 hängend.
- `tests/audit/test_no_float.py` führt `kernels/src/ressourcen/karten/weg.rs`, `kartenweg_proben.rs` und `runtime/src/kartenweg.rs` im Inferenzpfad; keine enthält Gleitkomma.
- ⚑ **Der Kopf in 12 Bit** (`kopf12_packen`, Kern `myl_kopf12`): Hat jeder Wert eines int16-Kopfs höchstens 8 signifikante Bits, ist er genau `±m · 2^e` mit `m < 256` und `e < 8`; auf der Karte liegt dann je Wert ein Byte `m` und ein Halbbyte aus Vorzeichen und `e`, 1,5 statt 2 Byte. Entpackt ist es dieselbe ganze Zahl, die Logits sind dieselben. Sonst (oder auf einer nachgebildeten Karte, oder mit `MYL_GPU_KOPF12=0`) bleibt der Kopf int16. raven: alle 508 559 360 Werte darstellbar, 0,76 statt 1,02 GB. Schranken: Kernprobe auf jeder Karte und C++-Nachbau (Fallart 10, Kern 20) mit allen Exponenten, den Grenzwerten und Kappen; Gegenprobe ohne Vorzeichen auf beiden Karten und im Nachbau rot.
- **Gemessen** (raven-35b-a3b-int4, 128 Decode-Token, Abdruck `0e75809a…` gleich der CPU): **zwei Karten 176,7 Token/s, eine Karte 133,8 Token/s (ohne den Kopf in 12 Bit 172,6 und 131,2)** (CPU 8,1). Auf einer Karte rund 7,7 ms je Token, davon etwa 1,2 ms der Kopf (1 GB int16). 📌 Für über 150 Token/s auf einer Karte fehlen noch rund 1 ms; die größten Posten sind die Experten in vier Bit (rund 370 GB/s, an Wartezeit, nicht an der Rechnung gebunden), die Zustandsprojektionen und der Kopf. Befund für den Kopf: jedes Element ist eine 8-Bit-Mantisse mal einer Zweierpotenz (2 303 verschiedene Werte); darum jetzt in 12 Bit (oben).

- 📌 **Befund vom Miettag auf NixOS (Bau des 27B):** `python_einrichten.sh` legte die Umgebung an und meldete dann „torch, transformers, datasets oder der Befehl hf fehlen“: Das venv baut auf dem Python aus `nix develop` auf, einem Nix-Programm, das den Lader von nix-ld nicht nutzt; torch und numpy fanden `libstdc++.so.6` nicht.
- Neu `scripts/nixos_bibliotheken.sh`, eingebunden von `python_einrichten.sh`, `modell_bauen.sh`, `build_vierbit.sh`, `build_flashnext.sh` und `build_artifacts.sh`: Ist `NIX_LD_LIBRARY_PATH` gesetzt, kommt er vor den `LD_LIBRARY_PATH` (einmal, nicht doppelt); sonst geschieht nichts. Belegt: `python_einrichten.sh` ohne vorgesetzten Pfad erkennt die Umgebung als vollständig (vorher nicht); das Stück allein mit und ohne nix-ld und doppelt eingebunden geprobt. Für den direkten Aufruf des Pythons eine Zeile in der Anleitung unter `SYSTEM/install/`.
- Damit gebaut: das Projektmodell `crow-27b-int8` (Qwen3.8-27B), Perplexität ganzzahlig +0,44 % gegen BF16 auf 48 Folgen (`BENCHMARKS/Inferenz/results/perplexity_comparison_crow-27b-int8.json`).

### v0.156.2 (2026-12-09): `serde` 1.0.230 (`integer-llm-kernels` 0.94.1, `integer-llm-pipeline` 0.16.1, `integer-llm-runtime` 0.108.1)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.
- Das Gleitkomma-Audit listet `myl-tokenomics/src/credit_preis.rs` im Konsenspfad; ohne den Eintrag brach die Vollständigkeitsprüfung.

### v0.156.1 (2026-12-08): Die VRF fällt aus der Gleitkommaprobe

- `tests/audit/test_no_float.py`: die beiden Pfade der entfernten VRF (SHARED_TYPES 0.90.0, CONSENSUS 0.106.0) aus der Liste der geprüften Dateien genommen.

### v0.156.0 (2026-12-08): Toter Code und zwei Platzhaltertests entfernt, zwei Proben in die CI (kernels 0.94.0, pipeline 0.16.0)

- **kernels:** `prng::seed_from_ids`, `BackendCertification`, `fadenpool::RUNDEN` und `runde_zaehlen` ohne Aufrufer entfernt.
- **pipeline:** `Coordinator::start_pipeline`, `Node::send_downstream` (Kompatibilitätsweg), `Stage::is_final_stage` und `is_first_stage` ohne Aufrufer entfernt.
- `tests/boundary/test_stage_boundaries.py` und `tests/cross_hardware/test_cross_node.py` entfernt: Platzhalter vom 2026-08-11, liefen nirgends; der erste prüfte nur `struct.pack`, der zweite baute Rückwege (`cuda`, `rocm`), die es auf keiner Prüfmaschine gibt. Die Gleichheit der Rechenwege prüft die Konformitätsprobe (`conformance/run.sh`).
- `tests/test_rope_yarn.py` (ohne Fremdbibliotheken) und `tests/test_ternaer_gptq.py` (torch) liefen nirgends, sind grün und laufen jetzt in der CI.
- ⚑ Die Diagnoseskripte (`tests/diag/`) und die Messprogramme ohne Verweis (`runtime/src/bin/*probe*`, `runtime/examples/`) bleiben: Instrumente zu dokumentierten Funden, Begründung in `tests/diag/README.md`.

### v0.155.1 (2026-12-08): Die Gleitkomma-Prüfung kennt die getrennte Kenntnis

- `tests/audit/test_no_float.py` führt `myl-ledger/src/getrennt.rs`, `myl-types/src/hashkette.rs`, `kanal.rs` und `freigabe.rs` im Konsenspfad. 📌 Sie kamen am 2026-12-06 in die Konsens-Kisten, und die Prüfung der Vollständigkeit schlug seitdem an. Keine der vier enthält Gleitkomma.
- `serde_json` 1.0.157 wegen RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659: Ein `RawValue` aus einer Map wurde nicht geprüft, eine Eingabe über `RawValue` umging die Tiefengrenze und konnte den Stapel sprengen, und `bool` als Schlüssel einer Map ergab eine Fehlermeldung aus ungültigem UTF-8. cargo-deny war damit rot. Der eigene Code nutzt weder `RawValue` noch Maps mit `bool` als Schlüssel. Geändert haben sich nur die Sperrdateien von kernels (0.93.1), runtime und pipeline (0.15.7).

### v0.155.0 (2026-12-07): Grösse des Wortschatzes (runtime 0.108.0)

- `Tokenizer::groesse`: wie viele Token der Wortschatz kennt, samt hinzugefügten. Der Pod prüft damit ein von aussen gegebenes Präfix, bevor es ins Embedding geht. Am Rechenpfad nichts geändert.

### v0.154.3 (2026-12-04): `pin-project-lite` 0.2.19 (runtime 0.107.1, pipeline 0.15.6)

- `pin-project-lite` 0.2.17 ist zurückgezogen (wie alle Fassungen vor 0.2.19), cargo-deny war damit rot; jetzt 0.2.19.
- Am Rechenpfad nichts geändert; `cargo test --lib` beider Kisten ohne Netz gegen das Lager grün.

### v0.154.2 (2026-11-19): Ein veralteter Kommentar zu `pipeline_hash` (`pipeline` 0.15.5)

- An der Aufrufstelle von `verify_layout` stand noch die Begründung aus Fund 25
  (verlustbehaftete Reskalierung an den Stage-Grenzen, „ein Pod mit
  abweichendem Layout darf gar nicht erst starten“). Sie gilt seit Fund 26
  nicht mehr; der Kopf von `canonical_layout_id` sagte das schon. Jetzt sagt
  auch die Aufrufstelle: eine Selbstkonsistenzprüfung gegen Fehlkonfiguration,
  keine Gleichheit zwischen Pods (Fund 38). Nur Kommentar.

### v0.154.1 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Der alte Stand (Perplexität, Stichprobengröße, Boden des Schemas) steht unverändert unter „Messstand der Perplexität (zuletzt 2026-09-21)“, gleich nach dem Kopf.
- „Erste Inferenz, Schritt für Schritt“ ohne Gedankenstrich in der Überschrift.
- Am Code nichts geändert.

### v0.154.0 (2026-11-18): Der int8-Kern mit `sdot` und `usdot` (kernels 0.93.0)

- ⚑ **`dot::int8_zeile` und `dot::int8_zeile_viele`** (INT8-Kerne mit
  den Punktproduktbefehlen der CPU, Teil ARM): Wo die Maschine `i8mm` hat (Apple ab M2), zerlegt
  `Gewichtsmatrix::eingabe` auch fuer int8-Gewichte jede Eingabe einmal in
  `x = 256 · hoch + tief` (dieselbe Zerlegung wie beim ternaeren und
  Vierbitkern), und eine Zeile rechnet je 16 Werte mit einem `sdot`
  (`w · hoch`) und einem `usdot` (`tief · w`) statt mit zwei Erweiterungen
  und vier `vmlal`. Der gebuendelte Weg laedt die Zeile je 16 Werte einmal
  fuer vier Eingaben. Ohne `i8mm` bleibt der alte Kern.
- **Exaktheit:** `Σ w·x = 256 · Σ w·hoch + Σ w·tief`, ganzzahlig; die
  `i32`-Spuren werden alle 4 096 Werte nach `i64` ausgeraeumt (hoechstens
  33,4 Mio je Spur). Probe `der_zerlegte_kern_ist_die_skalare_formel`
  (Laengen um 16, 32 und 4 096, Raender von `i8` und `i16`, eine und neun
  Eingaben; belegt, dass der Kern lief); Gegenprobe am Code (Faktor 255
  statt 256) rot.
- **Gemessen** (`bench_probe`, 385 Token Prompt, `cpu-simd`, Freigabebau,
  M5 Pro): sparrow 0,6B Vorbereitung 271 auf 331 Token/s, Decode 82 auf 96;
  pigeon 4B Vorbereitung 80 auf 113, Decode 32,2 auf 32,7 (der Decode des 4B
  haengt am Speicher). `decode_digest` (Logits und Token) gleich dem des
  Referenzwegs ohne `cpu-simd`, auf beiden Modellen. Die Kachel von 8 bleibt
  (4: 90, 8: 110, 12: 112, 16: 105 Token/s).
- 📌 **Gemessen und verworfen:** der CPU-Weg der Gemische mit je einer Zeile
  fuer alle Token eines Experten (Begruendung am Kopf von
  `linear_w8a16_stapel_viele_cpu`): dieselben Digests, aber 10 % langsamer.
  Die Probe `viele_stapel_sind_dasselbe_wie_einzeln` deckt seitdem auch
  mehr Eingaben als eine Kachel und mehr als 32 Zeilen ab.

### v0.153.0 (2026-11-16): Freigabeplan und Einmessung (runtime 0.107.0)

- ⚑ **Festlegung des Projektinhabers (2026-11-16):** Das Programm wählt die
  beste Ressourcenverteilung selbst, je nach Hardwarefreigabe, so wie später
  in Produktion (Fund 705 weitergeführt).
- **`rechenwege::Freigabeplan`**: je Rechenweg (`metal`, `cuda`, `rocm`) und
  je Karte (PCI-Adresse) an oder aus, mit einer Textform für `--rechenwerke`
  (`metal=aus,cuda=an,karte:0000:01:00.0=an`, leer `alle`). Der Klient
  schreibt sie aus seinem Schaltplan, Knoten und Shard lesen sie mit
  derselben Funktion. Ein unbekannter Weg oder Wert ist ein Fehler und kein
  stilles Übergehen: Ein Knoten, der eine Freigabe falsch versteht, nähme
  sonst mehr Maschine, als der Besitzer gab. `anwenden` schaltet und sagt je
  Schalter, was geschah, auch wenn es den Schalter oder die Karte nicht gibt.
- **`rechenwege::einmessen`**: misst die Arbeit des Aufrufers bei gegebenen
  Stapelgrößen mit und ohne Beschleuniger (erst eine Rechnung zum
  Aufwärmen, dann je die beste von zwei) und setzt die Schwelle von Metal
  und Karten auf die kleinste Größe, ab der der Beschleuniger bei dieser
  **und jeder größeren** klar gewinnt (um mehr als ein Zwanzigstel, damit
  Messrauschen nicht hin und her schaltet); sonst rechnet die CPU allein.
  `beschleuniger_an` nennt, was gerade rechnen darf. Kein Ergebnis hängt
  daran, nur wo gerechnet wird.
- Proben: die Textform hin und zurück; fünf unverständliche Pläne werden
  abgelehnt (Gegenprobe: Ein Plan, der unbekannte Wege annimmt, macht sie
  rot); eine fehlende Karte steht im Protokoll und ist danach wieder an; die
  Schwelle aus Messzeilen in fünf Fällen (Gegenprobe: Ohne Abbruch beim
  ersten Verlust von oben wird sie rot).

### v0.152.1 (2026-11-15): Die Länge eines Speichers hängt nicht an seiner ersten Ebene (runtime 0.106.2)

- 📌 **Fund 704: Das 35B rechnete in keinem Pod.** `KVCache::laenge` zählte
  nur das erste Fach, also die erste Ebene des Bereichs. Beim hybriden 35B
  ist sie oft eine Zustandsschicht, die nichts in `k` ablegt (ihr Kontext
  steht im Zustand): Die Länge blieb null, und ein Shard wies jede Position
  hinter dem ersten Stapel von 64 als „hinter dem Ende des KV-Speichers“ ab.
  Die Tür meldete „kein Pod hat gerechnet“. Alle Pod-Proben rechnen am 0,6B
  ohne Zustandsschichten, und lokal fragt niemand die Länge vor dem Rechnen;
  gefunden im ersten Auftragslauf mit dem 35B (TESTCLIENT 0.70.0).
- ⚑ **`laenge()` ist jetzt das längste Fach, mindestens aber, wie weit
  Positionen durch alle Ebenen gelaufen sind** (`durch`, fortgeschrieben mit
  `durchgelaufen`): am Ende von `run_layers` und im Stapelweg des Shards
  (COMPUTE_PIPELINE 0.66.0). `kuerzen` und `zurueck_auf` ziehen die Zählung
  mit. Ein Bereich nur aus Zustandsschichten hat damit seine Länge auch ohne
  ein Fach.
- An keiner Zahl ändert das etwas: Die Länge entscheidet nur, welche
  Positionen ein Shard annimmt, und was der Klient als belegten Kontext zeigt
  (dort stand beim 35B bisher die Länge der ersten Ebene).
- Geprüft: `kv_cache::tests::die_laenge_haengt_nicht_an_der_ersten_ebene`.

### v0.152.0 (2026-11-15): int16 mal int16 mit NEON, exakt (kernels 0.92.0, runtime 0.106.1)

- ⚑ **`dot::dot_i16_i16`**: das Skalarprodukt zweier int16-Folgen, exakt in
  i64, hinter derselben Weiche und demselben Schalter wie `dot_i8_i16`
  (Fund 34: die Bedingung steht einmal, am `cfg` von `mod gewaehlt`). Auf
  aarch64 mit `cpu-simd` `vmull_s16` und `vpadalq_s32` auf vier
  unabhängigen i64-Ketten; sonst die bisherige Schleife (`dot16_skalar`).
  Auf x86_64 bleibt es skalar: `_mm256_madd_epi16` summiert zwei Produkte in
  i32, und zweimal (-32768)² ist 2^31. `attention::dot_int` ruft es, damit
  der LM-Kopf mit `i16`-Gewichten und das Skalarprodukt der Aufmerksamkeit.
- 📌 **Warum:** Der Übersetzer machte aus der Schleife je 16 Produkte vier
  `smull` und acht `saddw`; mit `sadalp` sind es vier. Gemessen im
  Freigabebau (sparrow, Kopf allein): ein Zustand unverändert 1,41 ms (311 MB
  Kopfgewichte, durch den Speicher begrenzt), vier Zustände 3,06 → 2,25 ms,
  acht 5,74 → 4,34 ms. `stapelkosten`: acht Token 3,56 → 3,43 Schritte,
  Logits gleich.
- **Proben:** `dot16_ist_bitgleich_zur_skalarfassung` (jede Länge 0 bis 80
  und lange Breiten, Zufall über den ganzen Bereich),
  `dot16_uebersteht_die_raender` (alle vier Randpaare bis 65 536 Elemente,
  gegen die geschlossene Formel), `dot16_ungleiche_laengen_wie_zip`. Von
  Hand gegengeprüft: ohne einen der vier Akkumulatoren alle drei rot.
  kernels 412 grün, mit `cpu-simd` 421; Clippy auf `reference`, `cpu-simd`,
  `metal` und für x86_64 (über `x86_64-pc-windows-msvc`) sauber.
- 📌 **runtime 0.106.1: `kopfzeilen` mit `as_chunks::<2>()`** statt
  `chunks_exact(2)`; Clippy 1.99 lehnt die Konstante ab. Übersehen in
  0.151.0: Die Prüfskripte schrieben `echo "$(date +%T) … rc=$?"`, und `$?`
  war dort der Rückgabewert von `date`, also immer 0; erst das Lesen der
  Protokolle zeigte den Fehler. Danach Clippy auf allen drei Wegen 0, Tests
  188 auf beiden, Konformität 55/55 auf beiden.
- kernels 0.92.0, runtime 0.106.1; θ_v bleibt 0.22.0, keine Zahl ändert sich.

### v0.151.0 (2026-11-15): Ein Stapel über Sitzungen, und der Kopf als Stapel (runtime 0.106.0)

- ⚑ **`IntegerModel::ebenen_stapel`** rechnet einen Ebenenbereich für
  Zustände, die zu verschiedenen Sitzungen gehören dürfen, je Token mit
  eigenem Speicher und eigener Position (`Belegung`). Projektionen und MLP
  laufen für alle zugleich, die Gewichte also einmal je Stapel;
  Aufmerksamkeit je Speicher, Rekurrenz je Speicher als Gruppe (eine
  Rekurrenz lässt sich nicht über Sitzungen bündeln). **Derselbe Rumpf wie
  die Vorbereitung eines Prompts**, die jetzt der Sonderfall „ein Speicher,
  fortlaufende Positionen“ davon ist; kein zweiter Vorwärtspass. Gebraucht
  für Continuous Batching in `myl-pod` (COMPUTE_PIPELINE 0.64.0).
- ⚑ **`IntegerModel::head_logits_stapel`**: der LM-Kopf für B Zustände;
  jede Kopfzeile kommt einmal aus dem Speicher und rechnet gegen alle. Der
  Einzelweg (`head_logits`, `forward_token`) ist derselbe Code mit B = 1
  (`kopfzeilen` über `rechnen_breit`, wie `rechnen_i32` mit Breite 2), die
  Schlussnorm eine Stelle (`schlussnorm`). `logits_stapel` rechnet den Kopf
  jetzt als Stapel; der Vermerk, das brauche einen eigenen Schritt mit
  eigener Gegenprobe, ist damit eingelöst.
- 📌 **Gemessen** (`stapelkosten`, sparrow, Decode hinter 39 Token, Logits
  gegen `forward_token` gleich): vier Token kosten 2,60 Schritte (vorher
  2,81), acht 3,56 (vorher 3,96); ein Einzelschritt unverändert 11,6 ms. Die
  Zahl vom September (4 + 5 % bei pigeon) ist überholt.
- **Proben** `tests/stapel_ueber_sitzungen.rs`: ein gemischter Stapel (drei
  Sitzungen, mehrere Positionen einer neben einzelnen anderer, Bereich 7 bis
  14 mit Bereichsspeichern wie im Shard) gleicht nach **jeder** Ebene
  `run_layers`; der Kopf als Stapel gleicht dem einzelnen. Gegenproben im
  Test (fremder Speicher, zwei verschiedene Zustände) und von Hand
  (Aufmerksamkeit aus dem ersten Speicher, Kopf nur mit der ersten
  Eingabe): beide rot.
- Konformität 55/55 auf `reference` und `cpu-simd`; Tests 188 auf beiden
  Rechenwegen; Clippy (`reference`, `cpu-simd`, `metal`) sauber;
  `test_no_float` grün. θ_v bleibt 0.22.0: Keine Zahl ändert sich.
- runtime 0.106.0.

### v0.150.1 (2026-11-15): Allaussagen mit Generator, und ein Überlauf in `isqrt_round` (kernels 0.91.1)

- 📌 **`isqrt_round` lief für n nahe `u64::MAX` über** (`(r + 1) * (r + 1)`
  bei r = 2^32 − 1; im Debug-Bau ein Abbruch, im Release ein falsches
  Ergebnis). Gefunden von der neuen erschöpfenden Probe. Gerundet wird jetzt
  über `n − r² > r`, gleichwertig zu `(r+1)² − n < n − r²` für ganze Zahlen,
  also für jedes n ohne Überlauf dasselbe Ergebnis. Heute ruft es nur
  `inv_sqrt_q15` mit `2^30 / head_dim`, weit unter der Grenze; θ_v bleibt
  0.22.0, die Konformität mit allen vier Abdrücken ist unverändert.
- **Neue Proben mit Generator oder erschöpfend:**
  `isqrt_round_rundet_jedes_n_zur_naechsten_wurzel` (bis 2^20 jedes n,
  eine Million über ganz u64 samt Rändern),
  `inv_sqrt_q15_ist_fuer_jede_gerade_zweierpotenz_exakt` (alle 16), und
  `qk_norm_bringt_jeden_kopf_ueber_der_tabellengrenze_auf_dieselbe_groesse`
  (fester Generator, Kopfbreiten 4, 8, 64 und 128, Beträge 2^4 bis 2^14;
  der Effektivwert liegt in [63, 65], hergeleitet im Kommentar, für Köpfe
  mit mittlerem Quadrat ab 256; darunter ist die Tabelle grob, und die
  Aussage wird dort nicht behauptet). Gegenproben je Zeile beißen.
- Härtung: Clippy `kernels` (auch `cpu-simd`, `metal`), Tests `kernels`
  409, mit `cpu-simd` 418, `runtime` 136; `test_no_float`; Konformität vier
  Abdrücke.

### v0.150.0 (2026-11-11): W8A8 für die Sinne (kernels 0.91.0)

- **Neu: `linear::linear_w8a8_pc_stapel`**, Gewichte und Aktivierungen in
  int8, eine Ausgangsskala je Kanal, exakt in `i64`. Auf Metal ein
  einziges `matmul2d` je Bündel mit dem vorhandenen Shader `produkt` und
  einem neuen `nachlauf_a8` (nur Umskalieren und Klemmen), ohne die
  Zerlegung der Aktivierungen in zwei Stellen, die W8A16 braucht; auf der
  CPU `dot::dot_i8_i8` (je 4096 Elemente in `i32`, exakt). Auf den
  Steckkarten rechnet vorerst die CPU.
- ⚑ **Für die Sinne, nicht für den Rechenpfad des Sprachmodells.** Auftrag
  des Projektinhabers vom 2026-11-11 für whisper (CLIENT 8.2); das
  Sprachmodell nimmt den Weg nicht, seine Konformität bleibt 55/55 auf
  `reference`, `cpu-simd` und `metal`.
- **Geprüft:** GPU gegen CPU bitgleich (`w8a8_rechnet_wie_die_cpu`, Formen
  über alle Kachelränder), die CPU gegen die Formel samt Gegenprobe über
  W8A16 mit denselben Werten (`w8a8_auf_der_cpu_ist_die_formel`), und ein
  Fall in der Selbstprüfung jedes Prozesses (Ränder beider Seiten, alle
  Fälle der Umskalierung, der kleine Fall zweimal für die
  wiederverwendeten Puffer). 421 Proben mit `metal`, 405 ohne, Clippy
  sauber, kein Gleitkomma im Rechenpfad.
- kernels 0.91.0.

### v0.149.4 (2026-11-11): Metal behält die Puffer der int8-Bündel (kernels 0.90.1)

- **`Kontext::rechnen_viele` nimmt Eingaben, Teilprodukte, Abstände und
  Ausgaben aus dem Vorrat** des Kontexts, wie es der ternäre und der
  Vier-Bit-Weg schon taten, statt sie je Aufruf frisch anzulegen. Jede
  Seite eines frischen Puffers kostete beim ersten Zugriff der CPU einen
  Seitenfehler; abgetastet am Encoder von whisper lag ein Viertel der
  Kernzeit allein im Lesen der Ausgabe. Jeder der vier wird vor dem Rechnen
  ganz beschrieben, ein alter Inhalt bleibt nie stehen. ⚠️ Die Puffer
  bleiben in der Größe des größten Aufrufs im Prozess liegen.
- 📌 **Erst gegengeprüft, dann gebaut:** Die Vermutung war das zeilenweise
  Zusammensetzen des Ergebnisses als `Vec<Vec<i16>>`; ein Gegenversuch
  zeigte, dass das für 194 Aufrufe nur 0,03 bis 0,06 s kostet.
- **Keine Zahl ändert sich:** Konformität 55/55 auf `reference`,
  `cpu-simd` und `metal` (Grafikeinheit erzwungen), 420 Proben mit
  `metal` grün, Clippy sauber. Gemessen an whisper (CLIENT, Hörprobe mit
  16 Aufnahmen, Release): im Mittel 3,80 auf 2,92 s je Aufnahme.
- kernels 0.90.1.

### v0.149.3 (2026-11-11): Zwei große Proben springen nicht mehr still ab (Fund 696)

- 📌 **Fund 696 behoben:** `zwei_shards_ueber_gemischebenen_rechnen_wie_einer`
  und `nur_gewaehlte_experten_werden_gehalten` in `tests/shardtraining.rs`
  kehrten bei fehlendem Artefakt zurück und galten als bestanden, die
  zweite ohne jede Meldung. Beide verlangen das Artefakt jetzt mit
  `assert!`, wie `training_moe.rs`. Gegenprobe mit erfundenem Pfad: beide
  rot; mit dem 30B-Artefakt beide grün (38 s).
- Nur Proben; der Rechenpfad ist unverändert.
- `integer-llm-runtime` 0.105.1.

### v0.149.2 (2026-11-10): Skalenpaket für Parrot

`scale_packs/parrot-2b-int8`, 33 MB, mit `test_skalenpaket_reproduzierbar` belegt (422 Skalen, keine Abweichung). Die Tabellen gleichen denen des 35B, Git legt sie einmal ab.

### v0.149.1 (2026-11-10): Modellkarte zu Apache-2.0 §4(a) berichtigt (Fund 684)

Dort stand, eine Kopie der Lizenz liege jedem Artefakt bei; in keinem Artefaktordner lag eine. Artefakte entstehen beim Nutzer und werden nicht verteilt, die Karte sagt das jetzt und nennt, wo der Lizenztext liegt. `MODELS/llm/Index-Translate-2B/LICENSE` ergänzt.

### v0.149.0 (2026-11-10): Parrot, das Übersetzungsmodell

Name und Aufnahme vom Projektinhaber. `parrot-2b-int8` (Index-Translate-2B, Apache-2.0) in `model_configs.py`, `MODELS/llm/KATALOG.json` mit fester Revision, Status `erprobt`, nicht im Netz und in keiner Reihung. Über den Weg jeder Installation gebaut (`fetch_model.sh`, `build_artifacts.sh`): Das Gewichtsmanifest ist Byte für Byte dasselbe wie beim ersten Bau. Keine Perplexität gemessen.

### v0.148.1 (2026-11-10): Das Bauskript liest eine leere `mlp_only_layers`

- `konfigabgleich`: Das Feld gilt bei dichten Modellen als gelesen; `erzeuge_qwen3_5` lehnt eine belegte Liste ab, statt still falsch zu bauen. `test_bauarten.py` hält beides fest, die Gegenprobe (Ablehnung entfernt) wird rot. Anlass: Index-Translate-2B.

### v0.148.0 (2026-11-08): AVX2 für `dot_i8_i16` (Fund A19)

- ⚑ **`dot_avx2`** für x86_64 mit `cpu-simd`, zur Laufzeit erkannt, sonst
  skalar. `laeuft_vektorisiert` sagt, was auf dieser Maschine gilt; danach
  meldet sich der Rechenweg, ein x86_64 ohne AVX2 nennt sich nicht `cpu-simd`.
  aarch64 ist unberührt.
- Vorprobe im x86_64-Container unter Rosetta, wo `is_x86_feature_detected!`
  AVX2 meldet: Paritätsproben, `allaussagen`, Konformität `cpu-simd` 55/55.
  Zwei eingebaute Fehler (zu spätes Leeren, falsches Vorzeichen) fielen auf.
  ⚠️ Rosetta übersetzt nach ARM; der Beleg auf echtem x86_64 steht aus.

### v0.147.8 (2026-11-08): Der Konformitätslauf unter `sh`

- `conformance/run.sh` startet sich unter bash neu, wenn es mit `sh` gerufen
  wird. Auf Debian und Ubuntu ist `sh` die dash und kennt `pipefail` nicht;
  `karten-pruefen.sh` ruft es so.

### v0.147.7 (2026-11-08): Zwei Skripte

- `build_artifacts.sh` fragt im Terminal, bevor es ein vorhandenes Artefakt
  überschreibt. Ohne Terminal (Bezug im Klienten) wie bisher.
- `tests/diag/boden_messen.sh` startet Python ungepuffert (Fund 408): Das
  versprochene Mitlesen sieht die Zwischenstände.

### v0.147.6 (2026-11-05): Das Gleitkomma-Audit kennt die Prüfrollen

- `NODE/myl-node/src/konsensrollen.rs` in der Liste: Die Rollen setzen
  Uhr und Zeitpunkt des Verbreitens im Prüfnetz.

### v0.147.5 (2026-11-04): Das Gleitkomma-Audit kennt das Stimmbuch

- `NODE/myl-node/src/stimmbuch.rs` in der Liste: Es entscheidet, welche
  Prüfpunktstimme und welcher Slot ein Knoten unterschreiben darf.

### v0.147.4 (2026-11-04): Das Gleitkomma-Audit kennt Saatdienst und Wechselbelege

- `CONSENSUS_PATH` nennt `myl-node/src/saatdienst.rs` (am 2026-11-03
  vergessen) und `wechsel.rs`. Null Treffer.

### v0.147.3 (2026-11-03): Das Gleitkomma-Audit kennt die Saat

- `CONSENSUS_PATH` nennt `myl-types/src/skalar.rs`, `sitze.rs`,
  `schwelle.rs`, `anteilchiffre.rs` und `myl-ledger/src/saat.rs`. Null
  Treffer.

### v0.147.2 (2026-11-02): Das Gleitkomma-Audit kennt den Stimmsatz

- `CONSENSUS_PATH` nennt `myl-ledger/src/stimmsatz.rs`. Null Treffer.

### v0.147.1 (2026-10-30): Das Gleitkomma-Audit kennt die neuen Konsensdateien

- `tests/audit/test_no_float.py`: In `CONSENSUS_PATH` stehen jetzt
  `myl-ledger/src/pruefung.rs` (Prüfaufträge und Schiedsrunde),
  `myl-ledger/src/sammlung.rs` (die Sammlungen hinter der Zustandswurzel),
  `myl-consensus/src/zeuge.rs` (Zeugenstücke) und
  `myl-types/src/zustandsbaum.rs` (Zustandswurzel, Zeugen, Seiten auf der
  Platte). Die ersten drei meldete die Vollständigkeitsprüfung als nicht
  gelistet; der Zustandsbaum liegt in einer Kiste, die nicht als ganze
  geprüft wird, und wäre ohne Eintrag ungeprüft geblieben. Null Treffer.

### v0.147.0 (2026-10-29): Ein Blick nach jeder Ebene im Stapel (runtime 0.105.0)

- **`vorbereiten_stapel_mit_ebenen`**: wie `vorbereiten_stapel`, und nach
  jeder Ebene bekommt ein Beobachter den Ausgang für jedes Token des
  Stapels. An der Rechnung ändert er nichts, er liest nur; `None` für
  Modelle mit vier Strömen (sie laufen im Stapel Token für Token). Dafür
  braucht ihn der Nachrechner der Stufe 2, der jetzt als Prefill prüft
  (VERIFICATION 0.27.0).
- θ_v unverändert; Konformität 55/55.

### v0.146.2 (2026-10-27): Der Gleitkomma-Audit kennt die Relaisleitung

- `tests/audit/test_no_float.py` führt `myl-types/src/relais.rs` im
  Konsenspfad. Die Vollständigkeitsprüfung hat die Datei in der CI gemeldet
  (Schritt „Audit der Zahlensemantik“), im ersten Lauf nach ihrer
  Entstehung; sie rechnet nur in Ganzzahlen. 120 Dateien im Konsenspfad,
  null Treffer.

### v0.146.1 (2026-10-26): Proben räumen ab (Fund 653; runtime 0.104.1, pipeline 0.15.4)

- 📌 **Fund 653: Proben liessen Verzeichnisse im Temp liegen.** Gefunden
  bei der vollen Testrunde mit leerem Probeordner. In `runtime` vier
  (`integer-llm-loader-logits-*`: die Logits-Probe räumte als einzige ihr
  Verzeichnis nicht ab), in `pipeline` eines (alle Proben teilten sich ein
  Verzeichnis, gelöscht wurden nur die Dateien). Jetzt räumt die
  Logits-Probe ab, und `pipeline` gibt jeder Probe ein eigenes
  Verzeichnis, das sie am Ende löscht. Nachgeprüft: beide Kisten mit leerem
  Probeordner, danach leer.
- runtime 0.104.1, pipeline 0.15.4.

### v0.146.0 (2026-10-23): Iris, der Sichtturm, ganzzahlig (kernels 0.89.0, runtime 0.104.0; Funde 621 bis 623)

Festlegung des Projektinhabers vom selben Tag: Sehen der großen Modelle mit
ihrem eigenen Turm, ein Bau für alle bis zum 126B, Name **Iris**. raven
(Qwen3.6-35B-A3B), Qwen3.8-27B und vulture (Qwen3.8-Flash-Next) tragen denselben
Turm (27 Blöcke zu 1152, 16 Köpfe, 333 Tensoren), verschieden ist nur die
Ausgabebreite (2048, 5120, 2560). Stufen S0 bis S4 von sieben.

- **S0, die Referenz** (`calibrate/src/iris_referenz.py`): lädt aus dem
  Quellmodell nur die `model.visual.`-Tensoren (strikt, 333 von 333) in die
  Turmklasse von transformers 5.18 und legt je Probebild die Zwischenwerte ab.
  Das Pixelgitter legt das Skript fest, nicht der Bildprozessor; geprüft wird,
  dass er es nicht mehr skaliert.
- **S1, die Flicken:** `flicken_aus_gitter` legt Wert (`2p − 255`) und Folge
  fest (Kanal, Zeit, Zeile, Spalte; Blöcke zu 2×2). Gegen `pixel_values` der
  Vorlage exakt. **Gegenprobe:** innen Zeile und Spalte vertauscht, Abweichung 2,0.
- **S2, die Bausteine** (`kernels/src/iris.rs`):
  - `layernorm_i16`: mit Mittelwert, Gamma, Beta; Varianz mit 20
    Nachkommastellen; Index der rsqrt-Tabelle bis 1023 statt bis 32767.
    Gegen f64: 0,08 %, mit Skalen je Kanal 0,05 %, sehr leise 0,2 %.
  - `achsengewichte`, `positions_einbettung`: bilineare Umrechnung des
    48er-Gitters mit `align_corners`, Gewichte in Q15 aus einer exakten
    rationalen Quelle; eine Division je Bildgröße, nicht je Flicken.
  - `flickenfolge`, `drehzeile` (Zeile, dann Spalte, volle Kopfbreite),
    `achtsamkeit_spaet_normiert` (Σ e·v in i64, eine Division je Ausgabewert),
    `gelu_nachschlagen` (Randregel der SiLU, dritter Fall).
- **S3, Export und Kalibrierung** (`calibrate/src/iris_export.py`):
  Teilartefakt `<artefakt>/iris/` im Format des Decoders; 144 Kalibrierbilder.
  Flickeneinbettung mit addierten Zeitscheiben und dem Faktor 256/255,
  Eingang mit 8 Bruchstellen. Eigene Tabellen: GELU (tanh und erf, Eingang
  2⁻¹⁰ über ±8, Ausgang 2⁻¹²) und Drehung (14 Bruchstellen).
- **S4, Iris in der Laufzeit** (`runtime/src/iris.rs`, Probe `iris_probe`,
  Abgleich `calibrate/src/iris_vergleich.py`): 484 Flicken in 2,4 s, 924 in
  4,9 s. **Gegen die Gleitkomma-Referenz am Ausgang:** relativer Fehler 7,7 %
  und 8,7 %, Kosinus im Mittel 0,9976 und 0,9947. Untergrenze durch die
  int8-Gewichte allein (Simulation): 7 % und Kosinus ≥ 0,985.
- 📌 **Vier Fehler auf dem Weg dorthin, alle gemessen und behoben:**
  1. **Produkt und Bias heben sich auf.** Das Produkt lag auf der Skala der
     Summe und klemmte; `fc2` lag auf demselben Eingang 16 % daneben, 99 % in
     fünf Kanälen. Jetzt eigene Skala des Produkts je Kanal, Summe in i64.
     Block 0 von 18 % auf 1,3 %, Block 26 von 40 % auf 6 %.
  2. **Residuum und Zweig heben sich auf**, dieselbe Art: Zweige mit eigener
     Skala je Kanal (Achtsamkeit 7,8 % auf 1,3 %).
  3. **Die GELU mit dem Raster der SiLU** (1/64): 3,9 % nach der GELU. Eigene
     Tabelle, `fc1` je Kanal; die letzte Ebene erreicht vor der GELU 518, also
     über der festen Grenze von 512.
  4. **Positions-Einbettung mit einer Skala je Gitterstelle:** nach der
     ersten LayerNorm 1,56 % statt 0,32 %; jetzt transponiert, je Kanal.
  ⚑ Gefunden durch Trennen: jede Stufe gegen die Gleitkommarechnung **auf
  denselben ganzzahligen Eingang** und gegen eine Simulation nur mit
  quantisierten Gewichten. Eine Vermutung (Rundung der Wahrscheinlichkeiten)
  lag daneben; die Messung hat sie widerlegt.
- 📌 **Fund 622, für S5:** Die Eingangsskala der ersten Decoderebene ist an
  Text kalibriert und trägt nur ±0,06; Bildtoken erreichen 3,4 und klemmten in
  2044 von 2048 Kanälen. Iris gibt deshalb auf eigener Skala aus
  (`Iris::ausgangsskala`); die Einspeisung braucht einen auf Folgen mit
  Bildern kalibrierten Decoder.
- **Fund 623, zur Kenntnis:** Die RMSNorm des Decoders schiebt den Index der
  rsqrt-Tabelle bis unter 32767; dort ist der Eintrag 23 bis 45 groß, der
  Kehrwert also auf 1 bis 2 % genau. Als Faktor je Token wiegt das wenig; die
  LayerNorm von Iris nimmt die genauere Grenze. Nicht geändert, denn es steht
  so in θ_v.
- **Fund 621:** `myl-types/src/geheimdatei.rs` (Sicherheitsaudit vom selben
  Tag) stand nicht in der Liste der Gleitkomma-Prüfung; die CI wäre rot
  geworden. Nachgetragen, ebenso `kernels/src/iris.rs` und `runtime/src/iris.rs`.
- `loader::spec_model_params` ist jetzt `pub(crate)`; Iris liest daraus die
  Skalen der Softmax.
- Kalibrierumgebung: `pillow==13.0.0` dazu (Bildprozessor der Vorlage, ohne
  torchvision).
- ⏳ **Offen:** θ_v und Konformitätsvektoren für die neuen Bausteine (vor dem
  Netz); S5 Einspeisung und mRoPE; S6 Client; S7 27B und 126B.

### v0.145.4 (2026-10-23): Die Kalibrier-Umgebung ohne bekannte Schwachstellen; kein `eval` auf Modellausgabe (Funde 600, 602, 614)

Aus dem Sicherheitsaudit vom 2026-10-23.

- ⚑ **Fund 600, `calibrate/requirements-fest.txt`:** `aiohttp` 3.14.3 (8
  Meldungen, drei hoch: unbegrenzter Speicher, keine Kopfzeit,
  Dateideskriptoren), `multidict` 6.7.1 und `accelerate` 1.14.0
  (Pfadüberschreitung beim Laden von Checkpoints, CVE-2026-69112) auf
  3.14.4, 6.9.1 und 1.15.0, dazu `yarl` 1.25.1, das `aiohttp` 3.14.4
  verlangt. Genau diese vier Pakete bewegten sich; torch, transformers und
  alles, was rechnet, blieb gleich. `requirements.txt` verlangt
  `accelerate>=1.15.0`. Danach meldet OSV für die feste Liste null Pakete;
  die fünf Einheitentests der Kalibrierung sind grün.
- **Fund 602, `scripts/python_einrichten.sh`:** Eine Umgebung galt als
  fertig, sobald transformers stimmte; das Heben aus Fund 600 wäre auf
  keiner Maschine angekommen. Jetzt muss jede Zeile von
  `requirements-fest.txt` stimmen, und die Meldung nennt die Abweichungen.
  **Gegenprobe:** Mit der alten Liste nennt die Prüfung alle vier
  Abweichungen, ein fehlendes Paket meldet sie als „fehlt“.
- ⚑ **Fund 614, `bench/qualitativ.py`:** Tokenlisten aus der Ausgabe der
  Laufzeit wurden mit `eval` gelesen. Die Laufzeit gibt auch den erzeugten
  Text aus; enthielt eine Zeile die gesuchte Zeichenfolge, war alles
  dahinter Python-Code, also Modellausgabe als ausgeführter Code. Jetzt
  `ast.literal_eval` und die Forderung „Liste ganzer Zahlen“.
- Die CI installiert torch und numpy für die Einheitentests jetzt in den
  Fassungen aus `requirements-fest.txt` statt in der jeweils neuesten.
- Geprüft und in Ordnung: die Kerne (jede `unsafe`-Stelle nennt ihre
  Grenze, davor stehen Zusicherungen), die Laufzeit (Umdeutung gemappter
  Bytes erst nach Prüfung von Länge, Ausrichtung und Byte-Reihenfolge).

### v0.145.3 (2026-10-23): Die Mietmaschine richtet Rust in der richtigen Fassung ein; Generalprobe auf dem heutigen Stand (Fund 598)

- 📌 **Fund 598: `karten-pruefen.sh` richtete auf einer frischen Maschine nie
  Rust ein.** Der Ablauf beginnt mit `--einrichten --nur-finden`, und der
  Rust-Teil stand hinter dem Ende von `--nur-finden`; der nächste Aufruf
  (ohne `--einrichten`) brach mit „cargo fehlt“ ab. Und ein vorhandenes
  cargo wurde nie nach seiner Fassung gefragt: Ein Mietabbild mit dem Rust
  der Distribution wäre erst beim Bau an `rust-version` gescheitert.
- Jetzt: Mit `--einrichten` läuft der Rust-Teil auch bei `--nur-finden`;
  mit rustup wird die Fassung aus `rust-toolchain.toml` ausdrücklich geholt
  (`rustup toolchain install`); ein älteres cargo ohne rustup bekommt
  rustup dazu, und ohne `--einrichten` bricht das Skript mit einem Hinweis
  ab, statt in den Bau zu laufen. Die Zeile `Rust: cargo <ist> (verlangt
  <soll>)` steht in jedem Lauf.
- **Proben** (ohne etwas zu installieren, auf beschnittenem Suchweg):
  `--einrichten --nur-finden` meldet `cargo 1.99.0`, Rückgabe 0; ohne
  `--einrichten` kein Rust-Teil; ein nachgebautes `cargo 1.80.0` ohne
  rustup bricht mit Rückgabe 2 ab, ebenso ein fehlendes cargo; der
  Vergleich ordnet 1.9.9 und 1.100.0 richtig ein.
- **Vor der Mietmaschine auf dem heutigen Stand belegt** (Rust 1.99.0,
  libp2p 0.57): Konformität 55/55 auf `reference`, `cpu-simd` und `metal`;
  Probelauf `--nachbau 6` kurz (0,6B, 60 Wörter: 392 Bündel) und lang
  (0,6B mit 400 Wörtern: 588 Bündel; `raven-35b-a3b-int4`: 62 148 Bündel),
  jeder Teil mit dem Abdruck der CPU, Arbeit auf 6, 3 und 6 Karten,
  Rückgabe 0, 3:26 min. Dieselben Zahlen wie am 2026-10-21. Bericht
  `SYSTEM/logs/karten/karten-cuda-2026-10-23-6x-nachbau.md`.

### v0.145.2 (2026-10-22): Eine Werkzeugkette für alle Kisten (kernels 0.88.2, runtime 0.103.1, pipeline 0.15.3)

- `rust-version` auf 1.99 in `kernels`, `runtime`, `pipeline`; die Werkzeugkette steht jetzt einmal,
  in `rust-toolchain.toml` (1.99.0), und die CI baut mit genau ihr statt mit
  einem wechselnden `stable` und zwei Mindestfassungen (1.85 und 1.88).
  ⚑ **Dazu Code, und zwar mit Absicht:** Mit `rust-version = "1.99"` gibt Clippy
  zwei Regeln frei, die es bei 1.85 zurückhielt (`manual_is_multiple_of`,
  `chunks_exact` mit fester Größe). Festlegung des Projektinhabers:
  umschreiben, nicht abschalten. Hier: kernels 25 Zeilen mit `is_multiple_of` und 12 `as_chunks` in 14 Dateien, runtime 10 und 2 in 5 Dateien, pipeline 3 in 2 Dateien.
  `x % n == 0` wird `x.is_multiple_of(n)`, `chunks_exact(N)` wird
  `as_chunks::<N>()`. Für `n ≠ 0` bitgleich; jede Stelle mit variablem
  Teiler ist einzeln angesehen und vorher gegen null geschützt (bei
  `is_multiple_of(0)` stünde `x == 0`, wo `x % 0` abbricht).
- `runtime/tests/shardtraining.rs` fragt vor dem Artefakt die Erlaubnis
  `MYL_OHNE_ARTEFAKTE` ab, wie die übrigen Proben der Laufzeit (Klasse von
  Fund 597: wo das Artefakt liegt, rechnete sie auch neben einer Messung).
  Die Proben mit `#[ignore]` behaupten ihr Artefakt weiter hart; wer sie
  startet, will sie.
- **Belege:** `cargo metadata --locked --offline` gegen den Vorrat in jeder
  Kiste; die Wache der CI hält Fassung und Werkzeugkette zusammen. Nach dem
  Umschreiben: Clippy mit `-D warnings` still (die Kerne über alle vier
  Merkmale), `cargo test` rc=0 in allen zehn berührten Kisten (die Kerne auch
  mit `cpu-simd`), Konformität mit `sparrow-0.6b-int8` 55/55, die vier
  Abdrücke unverändert (`cb696efd3817e575` über 24 Vektoren), Gleitkomma-Audit
  grün.

### v0.145.1 (2026-10-22): Das Gleitkomma-Audit kennt die Dateien von Stufe 4

- `tests/audit/test_no_float.py`: `podmodell.rs`, `fristmeldung.rs`,
  `gegenzeichnung.rs` und `zeitprobe.rs` aus `myl-types` im Konsenspfad.
  Die Vollständigkeitsprüfung des Audits hatte sie im ersten CI-Lauf nach
  ihrer Entstehung gemeldet („NICHT GELISTET“); alle vier sind ganzzahlig.
- `runtime/tests/teilablage.rs` springt mit `MYL_OHNE_ARTEFAKTE` ab, wie die
  übrigen Proben mit Artefakt; ohne die Variable bleibt ein fehlendes
  Artefakt ein Fehlschlag. Kein Code der Kiste geändert, `runtime` bleibt
  0.103.0.
- **Belege:** `test_no_float.py` PASSED, null Treffer; `teilablage` mit und
  ohne die Variable Rückgabe 0.

### v0.145.0 (2026-10-22): Ein Shard aus den Dateien seines Bereichs (runtime 0.103.0)

Stufe 4 des Dispatchers, Teilablage (P10); gefunden im Netzlauf.

- 📌 **Fund 589:** Die Kette teilte einem Knoten mit Teilablage nur Ebenen in
  seinem gehaltenen Bereich zu, aber der Lader verlangte jede Datei des
  Gewichtsmanifests, und der Shard brach beim Laden ab.
- `load_weights_bereich`, `load_model_bereich`,
  `load_model_fuer_netz_bereich` mit `Ladebereich`: Ein Tensor außerhalb des
  Bereichs, dessen Datei fehlt, bekommt einen Platzhalter
  (`Gewichtsdaten::Fehlt`, Form wie im Manifest); wer ihn liest, bekommt
  eine Panik mit Grund. Eine fehlende Datei im Bereich bleibt ein
  Ladefehler. Ohne Bereich lädt alles wie bisher.
- Beim Bau wird nichts mehr aus Daten gelesen, die ein Platzhalter nicht
  hat: Die QK-Norm prüft ihre Länge an der Form, die Zustandsschicht leitet
  die Faltungsskala nur aus vorliegenden Gewichten ab.
- **Belege:** `tests/teilablage.rs` am Probemodell: Ein Teilordner mit den
  Ebenen 0 bis 10 und einer mit 10 bis 28 samt Kopf laden und rechnen
  bitgleich zum vollen Modell, ohne Bereich lädt derselbe Ordner nicht, eine
  Lücke im Bereich fällt auf. ⚑ Am echten int4-35B einmalig nachgesehen:
  Ebenen 8 bis 18 (23 348 von 93 388 Manifestdateien) laden und rechnen
  bitgleich. `cargo test` rc=0.

### v0.144.0 (2026-10-21): Die Ebenenzeit (runtime 0.102.0)

Stufe 4 des Dispatchers, vorgezogen und geplant auf Bitte des Projektinhabers (2026-10-21): Ein Pod verteilt seine Ebenen nach Kapazität und gemessener Ebenenzeit seiner Mitglieder statt gleich. Hier das Paket P1.

- **`runtime/src/ebenenzeit.rs`** (neu): Median eines Decode-Tokens durch
  alle Ebenen ohne Kopf, über 16 Token nach 4 zum Anwärmen, je Ebene in
  Mikrosekunden aufgerundet; dazu derselbe Lauf mit Kopf
  (`forward_token`) und daraus der Kopf in Ebenenzeiten. Ganze Zahlen; im
  Gleitkomma-Audit geführt.
- 📌 **Gemessen auf diesem Mac** (`reference+cpu-simd+metal`): Sparrow 0.6B
  323 µs je Ebene, Kopf wie 5 Ebenen; Raven 35B A3B int4 907 µs je Ebene,
  Kopf wie 1 Ebene. Der Kopf des Raven belegt nach Bytes 4 Ebenen, kostet
  aber nur eine; Platz und Zeit des Kopfs zählen deshalb getrennt.
- **Belege:** `median_und_je_ebene_sind_ganzzahlig`,
  `die_ebenenzeit_des_ankers`; `cargo test` und Clippy rc=0.

### v0.143.0 (2026-10-21): Die Modelle heißen nach Tieren (runtime 0.101.1, kernels 0.88.1, pipeline 0.15.2)

**Festlegung des Projektinhabers:** Jedes Projektmodell heißt nach einem
Tier, passend zu seiner Fähigkeit, mit Größe und Speicherform als
Anhängsel, auch bei int8; kein Name trägt mehr „Myelith“. Das 126B heißt
Vulture (Wahl des Projektinhabers), die übrigen sind Vögel, nach Fähigkeit
geordnet (das 27B ist stärker als das 35B):

| bis zum 2026-10-21 | jetzt | Anzeige |
|---|---|---|
| `myelith-0.6b` | `sparrow-0.6b-int8` | Sparrow 0.6B - INT8 |
| `myelith-4b` | `pigeon-4b-int8` | Pigeon 4B - INT8 |
| `myelith-8b` | `jay-8b-int8` | Jay 8B - INT8 |
| `myelith-30b-a3b` | `magpie-30b-a3b-int8` | Magpie 30B A3B - INT8 |
| `myelith-35b-a3b`, `-int4` | `raven-35b-a3b-int8`, `-int4` | Raven 35B A3B - INT8 / INT4 |
| `myelith-125b-a6b` | `vulture-126b-a7b-int8` | Vulture 126B A7B - INT8 |

Versuchsartefakte tragen ihr Anhängsel statt `-int8` (`jay-8b-ternaer-gepackt`,
`raven-35b-a3b-gemischt-50`). Das dichte 27B (`myelith-27b`, später `crow-27b-int8`) ist
seit dem 2026-12-26 entfernt.

- ⚑ **Abdrücke, Register und Konformitätsvektoren bleiben gültig.** In
  keiner gehashten Datei eines Artefakts steht der Name; `model_config.json`
  trägt nur die Variante (`35b-a3b`). Das Bauskript leitet sie jetzt aus
  dem Namen ohne Tier und ohne `-int8` ab (`variante`), und eine Probe
  hält für jeden int8-Eintrag fest, dass dieselbe Variante herauskommt wie
  vor der Umbenennung; ein Neubau bleibt also bitgleich. Die Netzliste
  trägt dieselben Abdrücke unter den neuen Namen.
- **Katalog:** Schlüssel umbenannt, `anzeigename` nach der neuen Regel,
  dazu `frueher` mit dem alten Namen. Der Klient benennt damit beim Start
  Verzeichnisse und Einstellungen um; die Messdateien unter
  `BENCHMARKS/Inferenz/results/` behalten den alten Namen als Aufzeichnung,
  und Übersicht und Modellkarte finden sie darüber. Ein alter Name in
  `INTEGER_LLM_MODEL` gilt nicht still weiter, sondern endet mit „heisst
  seit dem 2026-10-21 …“.
- **Flash-Next:** `vulture-126b-a7b-int8` mit Variante `126b-a7b`, nach der
  Regel des Bauskripts mit Einbettung und Kopf gezählt (125,74 und 7,31
  Mrd.). Der frühere Eintrag `myelith-125b-a6b` zählte ohne beide; gebaut
  war er nie. Der Kommentar, der ihn als „nach der Regel des Bauskripts“
  auswies, war falsch und ist ersetzt.
- ⚑ **Selbst gebaute Modelle** (Festlegung des Projektinhabers): Das
  Bauskript fragt nach einem Namen und hängt Größe und Speicherform an
  (`otter` wird `otter-126b-a7b-int4`); ohne Eingabe wählt es ein Tier per
  Zufall (`SystemRandom`), das weder ein Projektmodell noch ein vorhandenes
  Artefakt trägt. Wer einen ganzen Namen mit Speicherform gibt, behält ihn.
  Die Erkundung meldet die Anhängsel (`anhaengsel`) und ein gezogenes Tier
  als Vorschlag.
- **Umbenannt:** die Verzeichnisse unter `artifacts/` und `scale_packs/`,
  Schlüssel in `model_configs.py` und `REGISTER.json`, die Vorgaben der
  Werkzeuge (`calibrate`, `bench`, `conformance/run.sh`,
  `build_vierbit.sh`, `build_flashnext.sh`), Proben und Diagnosewerkzeuge;
  in `runtime` die Vorgabe in `paths.rs` und die Proben, in `kernels` und
  `pipeline` Kommentare und Proben. Die Probe der Netzliste verlangt jetzt
  `raven-35b-a3b-`. Die Dateinamen der Pipeline-Konfigurationen
  (`pipeline_4node_myelith-30b-a3b.json`) bleiben.
- **Belege:** `test_gittervergleich.py` mit der neuen Probe
  `test_namen_sind_tier_und_anhaengsel` (Variante je int8-Eintrag wie
  vorher, jeder Katalogname nach dem Muster und ohne „myelith“, kein Tier
  eines Projektmodells im Zufall, 33 verschiedene Tiere aus 40 Zügen);
  Clippy, `cargo test` und Konformität siehe Mitschrieb.

### v0.142.0 (2026-10-21): Eine Python-Umgebung für alle Bauarten, transformers 5.18.0

**Entscheidung des Projektinhabers** nach den Gegenproben unten: Die zweite
Umgebung, die es seit v0.136.0 nur für die Bauart mit vier Strömen gab
(`.venv-flashnext`, transformers 5.18.0), wird die einzige. Auf der
Mietmaschine wird damit eine Umgebung eingerichtet, nicht zwei.

- **Gegenproben vor der Entscheidung**, alle mit transformers 5.18.0:
  - **Das 0,6B aus dem Skalenpaket ist bitgleich:** 636 von 636 Dateien wie
    das vorhandene Artefakt, das Manifest wie im Register, der Tokenizer
    byte-gleich kopiert. Der Bau aus dem Klon rechnet die Aktivierungsstatistik
    nicht neu; die Fassung wirkt also nur auf das Laden der Gewichte.
  - **Das Laden ist Tensor für Tensor bitgleich** zu 5.15.0, an kleinen
    Zufallsmodellen jeder Bauart: Qwen3-Gemisch mit einzeln abgelegten
    Experten (25 von 25, die Form des 30B), Qwen3.5 dicht (56 von 56, die
    Form des 27B), Qwen3.5-Gemisch mit einzeln und mit verschmolzen
    abgelegten Experten (je 72 von 72; die verschmolzene Form mit den Achsen
    des echten 35B, `[E, 2·moe, hidden]` und `[E, hidden, moe]`).
  - huggingface-hub 2.2.0 (Erkundung, Download) und datasets 5.1.0 (WikiText
    mit genau der geprüften Summe) arbeiten wie vorher; alle sieben
    Python-Proben bestehen.
- **Geändert:** `calibrate/requirements-fest.txt` trägt den Satz der zweiten
  Umgebung (anders sind transformers, datasets, huggingface-hub, tokenizers
  und die HTTP-Bibliothek des Hub; torch bleibt 2.13.0);
  `requirements-flashnext.txt` entfällt; `requirements.txt` verlangt
  transformers ab 5.18.0. Die Bauart mit vier Strömen nimmt `.venv`,
  das Bauskript richtet keine zweite Umgebung mehr ein, die Meldung von
  `main.py` nennt `.venv`.
- 📌 **`python_einrichten.sh` erkennt eine veraltete Umgebung.** Bisher galt
  eine Umgebung als fertig, sobald alles importierte; nach dem Heben der
  festen Fassungen wäre die alte liegen geblieben, und der Bau wäre still mit
  ihr gelaufen. Jetzt muss die Fassung von transformers der festen
  entsprechen, sonst wird neu angelegt. Belegt am echten Wechsel: „veraltete
  Umgebung … (transformers soll 5.18.0), sie wird neu angelegt“, danach
  Python 3.12.13, torch 2.13.0, Rückgabe 0. `--flashnext` wird noch
  angenommen und tut nichts mehr.
- ⚠️ **Was sich ändern kann:** Gleitkomma-Vergleichsmessungen (BF16) rechnen
  den Vorwärtspass von transformers, und der hat sich zwischen den Fassungen
  geändert (unter anderem die Drehung unter Metal). Eine Referenz aus 5.15.0
  gegen eine aus 5.18.0 ist deshalb kein Vergleich; beide Seiten mit
  derselben Fassung messen. Eine volle Kalibrierung ohne Skalenpaket betrifft
  das ebenso, also nur neue Artefakte.

### v0.141.1 (2026-10-21): Fund 574 behoben; das Bauskript schlägt vier Bit nur mit ganzen Gruppen vor und behält bei jedem Gemisch den aktiven Anteil im Namen (Fund 574)

Vor dem Bau von Flash-Next auf der Mietmaschine, damit dort kein bekannter
Fehler der Kalibrierung mitläuft.

- ⚑ **Fund 574 behoben** (`calibrate/src/gittervergleich.py`, `h_skala`):
  Die Skalen von `h` werden auf den vier häufigsten Experten einer Ebene
  gesucht. Die Zählung hat feste Länge 256; bekamen weniger als vier
  Experten Token, rückten Experten mit null Token nach, bei einem Modell mit
  acht Experten auch Experte 163, den es nicht gibt (`KeyError`). Jetzt
  zählen nur Experten mit Token. Bei echten Modellen ist die Auswahl
  dieselbe wie vorher, in derselben Reihenfolge, denn dieselbe Sortierung
  läuft über dieselbe Zählung; die gebauten Artefakte bleiben also gültig.
  Eine Ebene ganz ohne Token bricht mit klarem Grund ab.
- **Vier Bit nur mit ganzen Gruppen** (`tools/modell_bauen.py`,
  `vierbit_hindernis`): Die Speicherform `vierbit_g128` braucht je 128
  Eingänge einen Betrag; gate und up lesen `hidden_size` Spalten, down
  `moe_intermediate_size`. Am kleinen Modell (64 und 32) schlug das Skript
  `-int4` vor, und der Bau brach erst nach dem Mitschnitt ab. Jetzt sagt
  es vorher „Vier Bit geht hier nicht (hidden_size 64 ist kein Vielfaches
  der Gruppe 128); es baut int8“, und die Erkundung für Konsole und Fenster
  meldet `"vierbit": false`. `--format int4` nennt denselben Grund. Alle
  echten Gemische gehen weiter: 30B-A3B (2048, 768), 35B-A3B (2048, 512),
  Flash-Next (2560, 640).
- 📌 **Und ein zweiter, älterer Fehler daneben:** `namensvorschlaege` bekam
  nur einen Schalter, „Gemisch in vier Bit“. Ein Gemisch, das nicht in vier
  Bit geht, verlor damit sein `-a<aktiv>b`; das kleine Modell hieß
  `myelith-0.001b` statt `myelith-0.001b-a1b`. Gemisch und vier Bit sind
  jetzt zwei Angaben.
- **Belege:** `test_gittervergleich.py` mit zwei neuen Proben, 11 von 11:
  `h_skala` mit acht Experten, von denen zwei Token bekommen, findet die
  eingebauten Shifts (−11, −2) wieder (die alte Auswahl wäre `[2, 5, 0, 163]`
  gewesen); das Bauskript schlägt vier Bit nur mit ganzen Gruppen vor, seine
  Gruppe ist die des Gitterbaus, die Namen der drei Fälle stimmen.
  Erkundung echt gefahren: das kleine Flash-Next-Modell nur noch
  `myelith-0.001b-a1b` (int8), `Qwen/Qwen3-30B-A3B` weiter
  `myelith-30b-a3b-int4` und `myelith-30b-a3b`. `test_bauarten.py`,
  `test_modell_link.py`, `test_modellkonfig_vollstaendig.py` grün.

**Ältere Einträge** (v0.141.0 und davor, 193 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- INTEGER_LLM/README/README.md`.
