# TESTCLIENT: das Messgerät (`myl-testclient`, Programm `myl-test`)

> **Version:** 0.86.3
> **Datum:** 2026-12-09
> **Status:** `myl-test` fährt Hardware-, Determinismus- und
> Konformitätsläufe mit einem Protokoll, das zwischen Maschinen und
> Modellständen vergleichbar bleibt; `vergleich` urteilt über zwei
> Protokolle. Dazu Pod-Läufe, Netzläufe mit getrennten Knoten (auch unter
> Paketverlust mit `tc netem`), Auftragsläufe mit Lügner und Störer und
> das geschlossene Testnetz über Stunden (`netzbedingungen/testnetzlauf.py`).
> **Offen:** der Vergleich mit einer zweiten Architektur auf echter
> x86_64-Hardware und das Ablegen bestätigter Ergebnisse.

Wer wissen will, ob ein Rechner bitgleich rechnet wie ein anderer, fährt
`myl-test` auf beiden und vergleicht die Protokolle. Die Antwort ist
`NACHWEIS`, `ABWEICHUNG` oder `UNVERGLEICHBAR`, jeweils mit Grund.

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Nichts zu tun. |
| **Betreiber** | Wer seine Maschine prüfen will: `myl-test hardware`, `myl-test determinismus`, dann `myl-test vergleich`; die [Anleitung für Tests mit mehreren Beteiligten](#anleitung-für-tests-mit-mehreren-beteiligten) steht unten. |
| **Entwicklung** | Drei Funde betrafen das Messgerät selbst und hätten einen Nachweis geliefert, den es nicht gab: `cpu-simd` als Rechenpfad auf x86_64, wo keiner existierte (Fund 34), ein Urteil über einen abgebrochenen Lauf (Fund 35), ein Hash nur über die erzeugten Token (Fund 36). |

## Aufgabe

Zwei Lücken, die das Projekt bisher offen hatte:

1. **Der Cross-Hardware-Determinismus-Nachweis** (Whitepaper Kap. 6.2)
   ist als projektweiter offener Punkt geführt. Er verlangt, dass
   derselbe Prompt auf verschiedenen Architekturen und Backends
   **bitgleiche** Ergebnisse liefert. Bisher gab es dafür kein Werkzeug,
   das auf einer fremden Maschine ohne Einarbeitung läuft.
2. **Die geshardete Inferenz war nur als Integrationstest sichtbar.**
   `myl-pod` kann einen Pod fahren, aber nur als Bibliothek. Der Client
   macht daraus einen Befehl, dessen Ausgabe man einem Dritten zeigen
   kann, und der gegen die Einzelknoten-Runtime gegenprüft.

## Der Kern: das Protokoll

Ein Testlauf ohne Protokoll ist wertlos. Er beantwortet dann nicht, was
bei einem abweichenden Ergebnis als Erstes zu klären ist: **auf welcher
Hardware, mit welchem Backend, gegen welchen Modellstand?** Genau diese
drei Angaben entscheiden bei einem Modellwechsel darüber, ob ein
verändertes Ergebnis Fortschritt oder Fehler ist.

Jeder Lauf schreibt deshalb **immer** zwei Dateien nach `logs/`:

| Datei | Zweck |
|---|---|
| `<lauf-id>.jsonl` | Eine JSON-Zeile je Ereignis, stabile Feldnamen und Reihenfolge, die Fassung, die zwischen Maschinen gediffed wird |
| `<lauf-id>.log` | Dieselben Ereignisse als Fließtext, für die Fehlersuche am Terminal |

**Flach in `logs/`, benannt nach Teilnehmer und Einstellungen:**

```text
logs/
├── anna_12a1e91e_2026-08-21_143022.jsonl
├── anna_12a1e91e_2026-08-21_143022.log
└── bjoern_12a1e91e_2026-08-21_150411.jsonl
```

Die Kurzkennung ist der Hash genau der Parameter, die gleich sein müssen
(Prompts, Token, Shards, Modell). **Alle Teilnehmer eines Testplans
tragen dieselbe Einstellungs-Prüfsumme**, auf jeder Maschine. Wer
versehentlich andere Parameter nimmt, ist am Dateinamen sofort
erkennbar. Der Name davor beantwortet die zweite Frage des
Koordinators: von wem stammt diese Datei.

Dieselben Angaben stehen **auch im Protokoll**: `run_started` trägt
Befehl, Teilnehmer und Einstellungs-Kennung. Der Dateiname ist eine
Bequemlichkeit; die Zuordnung leisten die Daten, denn eine Datei wird
umbenannt, ein Feld nicht.

**Ein Protokoll je Testlauf, nicht eines je Stufe.** Hardware,
Determinismus, geshardete Inferenz und Protokoll-Durchlauf sind eine
Messung. Vier Dateien wären vier Teilaussagen, die der Koordinator wieder
zusammensetzen müsste, und beim Verschicken geht die eine verloren, die
den Befund trägt.

## `vergleich`: vom Protokoll zum Urteil

```bash
myl-test vergleich
```

Liest die zugesandten Protokolle aus **`TESTCLIENT/Vergleiche/`**,
gruppiert nach Prüflauf und Einstellungs-Kennung und stellt jeden
Vergleichswert gegenüber. Mit `--logs <ordner>` auch über ein anderes
Verzeichnis. Je Gruppe ein Urteil:

| Urteil | Bedeutung |
|---|---|
| `NACHWEIS` | Fingerabdrücke verschieden, Werte gleich, Modellstand gleich |
| `KEIN NACHWEIS (eine Maschine)` | Werte gleich, aber alles von derselben Maschine |
| `UNVERGLEICHBAR (Modellstand)` | θ_v oder Ankerdigest weichen ab: **kein** Hardware-Befund |
| `ABWEICHUNG` | Gleicher Modellstand, gleiche Eingabe, verschiedene Ergebnisse |
| `ZU WENIG PROTOKOLLE` | Weniger als zwei mit derselben Kennung |
| `UNVOLLSTÄNDIG (Lauf nicht zu Ende)` | Ein Lauf ist abgebrochen, mit Fehlern beendet, oder deckt andere Vergleichswerte ab als die übrigen |

**Der Befehl verweigert den Nachweis, wenn alle Protokolle denselben
Hardware-Fingerabdruck tragen.** Das ist ein Akzeptanzkriterium des
Akzeptanzkriterium und keine Höflichkeit: Ein Werkzeug, das zwei gleiche Werte von
derselben Maschine als Nachweis ausgibt, wäre schlimmer als keines, weil
sein Ergebnis geglaubt wird.

**Der Modellstand wird vor den Digests geprüft.** Bei verschiedenen
Modellen *müssen* die Werte verschieden sein; das als Determinismusfehler
zu melden wäre genau die Verwechslung, gegen die es `artefakte` gibt. Zum
Modellstand zählt seit v0.8.0 auch der **Digest-Umfang**: Zwei Protokolle,
deren Vergleichswerte verschiedene Dinge abdecken, messen nicht dasselbe
(Fund 36).

**Unvollständige Läufe zählen nicht (Fund 35, 2026-08-22).** Verglichen
wird je Wert nur unter den Protokollen, die ihn **haben**. Ein Lauf, der
nach dem ersten von sechs Prompts abbrach, stimmte deshalb in allem
überein, was er noch erreicht hatte, und fehlte im Rest unbemerkt; das
Urteil lautete `NACHWEIS`. Maßgeblich ist jetzt der Abschlusseintrag
`run_finished`, und nicht das Fehlen eines Abbruchvermerks: Strg-C und ein
geschlossenes Fenster beenden den Prozess, ohne dass noch etwas
geschrieben wird. Die Datei sieht dann tadellos aus, jede Zeile ist
vollständig, und nur die letzte fehlt. Werte, die nicht alle Läufe tragen,
stehen im Bericht mit `·` statt `=` und mit der Angabe, wie viele
beigetragen haben.

Exit-Code 0 nur dann, wenn jede Gruppe den Nachweis trägt: damit taugt
der Befehl für die CI.

**Zwei Ordner, und die Trennung ist der Punkt:**

```text
TESTCLIENT/Vergleiche/            Eingabe: die zugesandten .jsonl
TESTCLIENT/Vergleiche/Berichte/   Ausgabe: vergleich_<datum>_<uhrzeit>.md
```

Der Vergleich liest **alles**, was er an `.jsonl` findet. Läge er über dem
eigenen Protokollverzeichnis, mischten sich die zugesandten Läufe mit den
eigenen, und ein Urteil über eine Gruppe, in der die eigene Maschine
mehrfach steckt, sagt etwas anderes aus, als es zu sagen scheint. Der
Bericht landet aus demselben Grund eine Ebene tiefer: neben seiner
Eingabe würde ihn der nächste Aufruf mitlesen.

Der Bericht trägt, was auf dem Bildschirm keinen Platz hat:
**vollständige** Digests statt der Kurzform, Dateinamen, Artefakt-Digest
je Teilnehmer, Zeitpunkt. Er ist die Fassung, die weitergereicht wird.
Ein **Laufprotokoll** schreibt `vergleich` dagegen nicht: Er misst nichts,
er wertet aus.

## Testplan, die Datei, die der Koordinator verteilt

Damit „alle nehmen exakt dieselben Werte" keine Bitte bleibt:

```bash
# Koordinator:
myl-test plan --plan-id 2026-08-21-cross-arch-01 --model sparrow-0.6b-int8 \
  --prompt "Die Hauptstadt von Frankreich ist" \
  --prompt "The capital of France is" \
  --steps 32 --shards 4 \
  --out "TESTCLIENT/Testpläne/cross-arch.plan"

# Teilnehmer:
myl-test --name anna --plan cross-arch.plan determinismus
```

**`--prompt` ist mehrfach angebbar.** Ein einzelner Prompt übt einen
einzigen Pfad durch das Modell aus; ein Rundungsfehler, der nur bei
langen Sequenzen oder in einem selten getroffenen LUT-Bereich auftritt,
bliebe unentdeckt, und der Vergleichswert sähe trotzdem beruhigend aus.
Je Prompt entsteht ein Einzelwert, darüber ein Gesamtwert.

**Fünf Pläne liegen bei**, keiner davon an ein Modell gebunden:

| Datei | Prompts × Token | Was er ausübt |
|---|---|---|
| `standard.plan` | 6 × 32 | Der Regelfall: englische und deutsche Prosa, Fachtext, Rechenaufgabe, lange Faktenzeile |
| `standard-kurz.plan` | 4 × 16 | Dasselbe kürzer, für langsame Modelle. Wer 7B testet, fängt hier an |
| `benchmark-1-zahlen.plan` | 7 × 24 | Ziffernfolgen, Überträge, Zehnerpotenzen, Einheiten. Zwei Schreibweisen derselben Aufgabe ergeben völlig verschiedene Tokenfolgen |
| `benchmark-2-sprachen.plan` | 8 × 24 | Vier lateinische Schriften plus Chinesisch, Griechisch, Kyrillisch, dazu Umlaut und Eszett: weit auseinanderliegende Bereiche der Embedding-Tabelle und Mehrbyte-Token |
| `benchmark-3-code-kontext.plan` | 6 × 32 | Rust, Python, JSON, SQL (Klammer-Konsistenz über viele Token) und zwei lange Prompts, die die Generierung auf hohe Positionen schieben: RoPE und KV-Cache dort, wo die Winkel groß werden |

**Was diese Pläne nicht sind: Genauigkeitsmessungen.** Der Client
vergleicht Digests, er bewertet keine Antworten. Ob ein Modell richtig
rechnet, beantwortet `BENCHMARKS/Inferenz` über die Perplexität gegen die
Gleitkomma-Referenz. Die Benchmark-Pläne führen das Modell an
ungewöhnliche Stellen, **damit** die Bitgleichheit dort geprüft wird und
nicht nur auf dem eingefahrenen Pfad: Fund 15 (RoPE) und Fund 16
(Attention nur auf den ersten Key) fielen bei kurzen Prompts kaum auf.

Die Datei trägt eine Prüfsumme über Prompts, Token, Shards und Modell.
Wird sie verändert, **verweigert der Client den Lauf** (Exit-Code 3)
statt einen abweichenden Digest zu liefern, der wie ein Befund
aussieht. Der Prompt steht in Anführungszeichen, damit auch ein
Randleerzeichen erhalten bleibt.

Kommentarzeilen dürfen frei ergänzt werden: sie gehen nicht in die
Prüfsumme ein. `plan_id` ebenfalls nicht: Zwei Koordinatoren mit
demselben Test unter verschiedenen Namen sollen vergleichbare
Ergebnisse bekommen.

Im Menü: Nutzerpunkt [2] wählt einen Plan, Entwicklerpunkt [9] [6] erzeugt einen.

**Prompttexte werden gehasht, nicht gespeichert.** Testprotokolle wandern
per Copy-Paste in Tickets und Chats; ein Prompt, der dabei mitwandert,
ist eine Datenschutzlücke, die niemand beabsichtigt hat.

**Der Fingerabdruck beschreibt eine Hardware-Klasse, kein Gerät.** Keine
Seriennummern, keine MAC-Adressen, keine Hostnamen: abgesichert durch
einen Test, der Feldnamen und Wertformate prüft.

## Aufruf

Es gibt drei Starter. Sie tun dasselbe: bauen bei Bedarf, finden das
Binary und reichen alle Argumente weiter. Welchen du nimmst, hängt nur
davon ab, womit du arbeitest.

| Datei | Für wen |
|---|---|
| `Myelith Testclient - macOS.app` | macOS, Doppelklick im Finder |
| `Myelith Testclient - Windows (Batch).cmd` | Windows, Doppelklick im Explorer oder Aufruf aus cmd |
| `Myelith Testclient - Linux, macOS (Shell).sh` | Terminal auf Linux und macOS |

Alle drei liegen in diesem Ordner, zusammen mit dem Quelltext unter
`myl-testclient/`, den Protokollen unter `logs/` und den
Helfern für Symbol und Anwendungsmenü unter `werkzeuge/`.

**Sie dürfen aber überall liegen.** Die Starter suchen die
Repository-Wurzel aufwärts anhand von `TESTCLIENT/myl-testclient/Cargo.toml`
statt mit einer festen Verzeichnistiefe zu rechnen. Wer sie ins
Wurzelverzeichnis kopiert, auf den Schreibtisch legt oder verschiebt,
muss nichts anpassen. Die erste Fassung rechnete mit einer festen Ablage
und war beim ersten Verschieben sofort kaputt.

### Der kürzeste Weg

**Doppelklick.** Unter macOS auf das App-Bündel, unter Windows auf
die `.cmd`. Es öffnet sich ein Terminalfenster mit dem Menü; jeder Punkt ist
dort in zwei Zeilen erklärt, und es steht dabei, was ein Modell braucht
und was nicht. Beim ersten Start dauert der Bau einige Minuten, danach
wenige Sekunden.

Wer keine Artefakte hat, wird gefragt, ob die Gewichte von Hugging Face
geholt und die Artefakte gebaut werden sollen. Es passiert nichts ohne
Rückfrage.

### Aus dem Terminal

```bash
cd TESTCLIENT
./"Myelith Testclient - Linux, macOS (Shell).sh"                 # Menü
./"Myelith Testclient - Linux, macOS (Shell).sh" artefakte       # Artefakte prüfen
./"Myelith Testclient - Linux, macOS (Shell).sh" determinismus   # Bitgleichheit
./"Myelith Testclient - Linux, macOS (Shell).sh" --help          # alle Befehle
```

Die Anführungszeichen sind wegen der Leerzeichen im Namen nötig; die
Tabulator-Vervollständigung setzt sie von selbst. Wer den Client oft aus
dem Terminal aufruft, legt sich eine Abkürzung in `~/.bashrc` oder
`~/.zshrc` an:

```bash
alias myl-test='"/pfad/zum/Repository/TESTCLIENT/Myelith Testclient - Linux, macOS (Shell).sh"'
```

Die doppelten Anführungszeichen stehen dabei **innerhalb** der einfachen.
Ohne sie zerfiele der Pfad beim Aufruf an den Leerzeichen in mehrere
Argumente.

Der Starter funktioniert aus jedem Unterverzeichnis, weil er seine eigene
Lage auflöst.

### In welcher Reihenfolge

1. **`artefakte`** zuerst. Der Befehl sagt, ob auf dieser Maschine ein
   Modell liegt und ob es dem veröffentlichten Digest entspricht. Ohne
   diese Prüfung sähe ein abweichendes Artefakt später aus wie eine
   gescheiterte Bitgleichheit, und der Client berichtete das Gegenteil
   dessen, wofür es ihn gibt.
2. **`hardware`** braucht kein Modell und ist der erste sinnvolle Lauf
   auf einer neuen Maschine.
3. **`konformitaet`** prüft die Golden Vectors gegen diesen Bau, also ob
   er bitgleich mit der Referenz rechnet. Die Operations-Vektoren laufen
   immer; die Layer- und E2E-Vektoren nur gegen das Artefakt, mit dem sie
   erzeugt wurden. Lädt nichts herunter.
4. **`determinismus`** und **`shard`** sind die eigentlichen Tests. Beide
   brauchen ein Modell und lösen es selbst auf.
5. **`stack`** geht ohne Modell durch Krypto, Epochenseed, Komiteewahl,
   BFT, Verifikation, Ledger und Tokenomics.

Jeder Lauf schreibt ein Protokoll nach `TESTCLIENT/logs/`,
maschinenlesbar als `.jsonl` und lesbar als `.log`. Für einen Vergleich
zwischen zwei Maschinen zählen diese Dateien, nicht die Bildschirmausgabe.

### Voraussetzungen

Das Repository auf der Platte; alles Weitere richtet sich nach Rückfrage
selbst ein. Fehlt Rust, fragt der Starter und installiert es (Windows
einschließlich der C++-Werkzeugkette); ist cargo nicht da, aber ein
gebautes Binary vorhanden, benutzt er dieses. Fehlt für den Artefaktbau
ein einsatzbereites Python, fragt der Client und legt die virtuelle
Umgebung samt Paketen selbst an. Wer beides ablehnt, bekommt die
Handgriffe von Hand genannt.

### Symbol

Das Zeichen ist das **M** aus der Titelgrafik, zugeschnitten und in drei
Formaten abgelegt: `README/Grafiken/myelith-icon.png`, `.icns` (macOS)
und `.ico` (Windows, sechs Größen von 16 bis 256 px).

Wie es an den Starter kommt, unterscheidet sich je System, und der Grund
ist jeweils eine Grenze des Formats:

- **macOS:** Das Symbol einer Datei liegt in einem erweiterten Attribut.
  Git speichert keine erweiterten Attribute, ein so gesetztes Symbol
  überlebt also weder `git clone` noch `git checkout`. Deshalb liegt hier
  ein **App-Bündel** bei: ein Verzeichnis mit `.icns` darin, versionierbar
  wie jede andere Datei. Es öffnet Terminal.app und führt darin
  den Shell-Starter aus.
- **Windows:** Eine Stapeldatei kann kein Symbol tragen. Eine
  Verknüpfung kann es, speichert aber absolute Pfade und wäre auf jedem
  anderen Rechner kaputt. `TESTCLIENT/werkzeuge/verknuepfung-erstellen.cmd` legt sie
  deshalb dort an, wo sie gebraucht wird.
- **Linux:** `.desktop`-Dateien verlangen absolute Pfade in `Exec` und
  `Icon`. `TESTCLIENT/werkzeuge/desktop-eintrag-erstellen.sh` setzt sie ein und legt
  den Eintrag unter `~/.local/share/applications/` ab.

Zur Schärfe: Das M ist in der Titelgrafik rund 70 px hoch. Größere
Symbolgrößen sind hochskaliert und entsprechend weich. Für eine scharfe
Fassung bräuchte es das Zeichen als Vektor.

**Warum es diese Starter gibt:** Der Client soll auf fremden Maschinen
laufen, oft auf solchen, deren Besitzer mit Rust nichts zu tun hat. Wer
erst herausfinden muss, in welches Verzeichnis er wechseln und welche
Cargo-Flagge er setzen muss, führt den Test seltener aus. Genau diese
Hürde darf ein Test nicht haben, dessen Zweck es ist, auf möglichst
vielen verschiedenen Maschinen zu laufen.

**Direkt über Cargo,** wenn ohnehin eine Rust-Umgebung eingerichtet ist:

```bash
cd TESTCLIENT/myl-testclient
cargo run --release --bin myl-test
```

Das ist der vorgesehene Weg für Testläufe auf fremden Maschinen: Wer
erst eine Hilfeseite lesen muss, führt den Test seltener aus. Das Menü
erklärt jeden Punkt in zwei Zeilen und zeigt, was Artefakte braucht und
was nicht.

**Als Befehl: für Skripte und CI:**

```bash
cd TESTCLIENT/myl-testclient

# Hardware erheben, der erste Befehl auf einer neuen Maschine.
# Braucht kein Modell und keine Artefakte.
cargo run --bin myl-test -- hardware

# Protokoll-Durchlauf über alle Komponenten. Kein Modell nötig, ~1 s.
cargo run --release --bin myl-test -- stack

# Determinismus: derselbe Prompt zweimal, bitgleich?
cargo run --release --bin myl-test -- determinismus --steps 8

# Geshardete Inferenz gegen die Einzelknoten-Runtime.
cargo run --release --bin myl-test -- shard --shards 4 --steps 4
```

`--release` lohnt sich: Der Determinismuslauf dauert im Debug-Build
etwa 40 s je Durchlauf, im Release-Build Bruchteile davon.

Optionen: `--prompt`, `--steps`, `--shards`, `--artifacts`, `--logs`,
`--quiet`. `myl-test --help` zeigt sie mit Erklärung.
`MYL_NO_BANNER=1` unterdrückt das Banner dauerhaft.

## Was der Client abdeckt

| Befehl | Geprüfte Komponenten | Artefakte nötig |
|---|---|---|
| `hardware` |: (nur Erhebung) | nein |
| `stack` | myl-types, -scheduler, -consensus, -verifier, -ledger, -tokenomics | nein |
| `konformitaet` | INTEGER_LLM (kernels, runtime) über die Golden Vectors | teilweise: Operations-Vektoren nie, Layer/E2E nur mit passendem |
| `determinismus` | INTEGER_LLM (runtime, kernels) | **ja** |
| `shard` | COMPUTE_PIPELINE (myl-pod) + INTEGER_LLM | **ja** |

⚑ **Und ein Lauf, der kein Befehl ist.** `tests/gesamtlauf.rs`
(`cargo test --test gesamtlauf -- --nocapture`) geht **einen** Auftrag
durch **zwölf Stationen**, von der Parametertabelle bis zur Auszahlung,
und führt dabei eine Stationsliste mit, die am Ende gegen eine feste
Reihenfolge geprüft wird. Er steht hier, weil `myl-testclient` die
einzige Kiste ist, die alle anderen sieht.

⚑ **Und ein zweiter, der weiter greift.** `tests/verzahnte_simulation.rs`
(`cargo test --test verzahnte_simulation -- --nocapture`) fährt **zwölf
Stationen über eine laufende Kette**, und zwar nicht nacheinander,
sondern ineinander: Zwölf Miner in drei Zonen melden sich an, der
Scheduler bildet daraus Pods (auch aus dünn besetzten Zonen, über den
Sammeltopf), ein Nutzer verbrennt MYL und gibt Credits aus, die
Nachfrage rollt in die nächste Epoche, der Trainingsplan lost ein
Podpaar, beide liefern ihr Segment, ein Segment mit fremder Charge wird
abgewiesen, der Epochenschluss rückt die Modellfassung und zahlt aus,
ein uneiniges Paar bewegt nichts, und ein überführter Miner wird
geschnitten.

⚑ **Was dieser Lauf ausdrücklich nicht kann, und warum das dort
steht.** Die Auslastung bleibt null. `PodKapazitaet` ist mit 3,6
Milliarden vTFE je Pod und Epoche eine Zahl für ein echtes Netz;
achtzehntausend vTFE aus einer Probeausgabe sind dagegen auf der
Festkommaskala exakt null. **Das ist die Grenze der Simulation und kein
Fehler in ihr:** Geprüft wird, dass die Zahl ankommt und in die
Vorepoche rollt. Wie Trainingsanteil und Abgabe daraus folgen, prüft der
Lauf an der Regel und nicht an der Kette, und er schreibt beides ins
Protokoll, damit der Unterschied sichtbar bleibt.

**Nicht abgedeckt:** `myl-net` (Gossip über echte Sockets gehört in die
NETWORKING-Testsuite) und die BFT-Runden selbst: Der Client stimmt nicht
mit, aus der bewussten Grenze heraus, die der Changelog unter v0.14.1
beschreibt. Rundenwechsel und Kettenpersistenz sind im Knotenbetrieb mit
`myl-node` belegt (fünf eigenständige Prozesse, Leaderausfall,
Neustart); offen ist daran nur das Nachholen der Konsensrunde für einen
Knoten, der allein vorauseilt — seine Blöcke holt er nach, seine Runde
nicht. Die vollständige Abgrenzung steht in
[ANLEITUNG.md](ANLEITUNG.md), Abschnitt 5.

## Anleitung für Tests mit mehreren Beteiligten

**[ANLEITUNG.md](ANLEITUNG.md)**: nach Rollen getrennt: Ein Teilnehmer
liest Abschnitt 1 und ist fertig; der Koordinator bekommt die
Urteilstabelle, die Ausschlussfragen bei abweichenden Digests und eine
Meldevorlage. Enthält außerdem, welche Hardware-Kombinationen sich
lohnen und was die Tests **nicht** abdecken.

Kurzfassung auch im Menü unter Punkt 7.

## Cross-Hardware-Nachweis, das Verfahren

```bash
# 1. Auf JEDER Maschine:
myl-test hardware
#    → die Fingerabdrücke MÜSSEN sich unterscheiden.
#      Tun sie es nicht, prüft Schritt 2 nichts.

# 2. Auf JEDER Maschine, mit identischem Prompt:
myl-test determinismus --prompt "..." --steps 8
#    → die Digests MÜSSEN übereinstimmen.
```

**Beides zusammen ist der Nachweis; eines allein ist keiner.** Zwei
gleiche Digests von derselben Maschine belegen nichts, und zwei
verschiedene Maschinen ohne gleichen Digest widerlegen die Kernthese.

## Abgrenzung zu CLIENT

`CLIENT/` ist der spätere Nutzer-Client (Wallet, Inferenz-Oberfläche,
Session-Kontrakte). Dieser hier ist ein **Diagnosewerkzeug für
Entwickler und Miner**: keine Konten, keine Zahlungen, keine
Netzwerkverbindung. Die Trennung ist bewusst: ein Diagnosewerkzeug darf
laut, gesprächig und roh sein; ein Nutzer-Client nicht.

## Abhängigkeiten

INTEGER_LLM (`runtime`, `kernels`), COMPUTE_PIPELINE (`myl-pod`),
SHARED_TYPES (`myl-types`), CONSENSUS (`myl-ledger`, `-scheduler`,
`-consensus`), TOKENOMICS, VERIFICATION, der `stack`-Lauf braucht sie
alle. Fremd-Crates: `sha2`, `borsh` und seit v0.6.0 `crossterm` für die
Pfeiltastenauswahl. Sonst nichts, der Client soll auf einer fremden
Maschine mit möglichst wenig Voraussetzungen bauen, und deshalb sind
Argumentauswertung und JSON-Leser weiterhin von Hand geschrieben.

`crossterm` ist eine bewusste Ausnahme von dieser Linie (Entscheidung des
Projektinhabers) und mit einer Bedingung verbunden: Wo kein Terminal
vorhanden ist oder das Fenster zu klein, fällt die Auswahl auf
zeilenweise Eingabe zurück. Ein Werkzeug, das im Skript auf eine Tastatur
wartet, hängt still.

## Struktur

```
TESTCLIENT/
├── README/
│   ├── README.md             diese Kurzübersicht
│   ├── SCHNELLSTART.md       eine Seite, für den ersten Lauf
│   └── ANLEITUNG.md          Tests mit mehreren Beteiligten
├── Testpläne/                .plan-Dateien des Koordinators
├── logs/                     eigene Laufprotokolle (gitignored)
├── Vergleiche/               zugesandte Protokolle (gitignored)
│   └── Berichte/             Vergleichsberichte (gitignored)
└── myl-testclient/
    ├── src/
    │   ├── lib.rs            Einstieg, Abgrenzung zu CLIENT
    │   ├── main.rs           Argumentauswertung, Hilfetext
    │   ├── logging.rs        Laufprotokolle (JSONL + Text)
    │   ├── hardware.rs       Fingerabdruck (Klasse, nicht Gerät)
    │   ├── banner.rs         ASCII-Banner zum Projektbanner
    │   ├── animation.rs      Startbild: Zeichenregen, dann Logoaufbau
    │   ├── farben.rs         Neonpalette für Schriftzug und Menütitel
    │   ├── banner.rs         Schriftzug und Netzmotiv je Fensterbreite
    │   ├── auswahl.rs        Pfeiltastenauswahl mit zeilenweisem Rückfall
    │   ├── menu.rs           interaktives Menü
    │   ├── artefakte.rs      finden, prüfen, beschaffen, freigeben
    │   ├── plaene.rs         Testpläne im Planordner finden
    │   ├── runs.rs           Hardware, Determinismus, Shards
    │   ├── spec.rs           Testplan (erzeugen, prüfen, laden)
    │   ├── vergleich.rs      Protokolle gegenüberstellen, urteilen, berichten
    │   └── stack.rs          Protokoll-Durchlauf (10 Stufen)
    ├── tests/                die Nähte zwischen den Kisten
    │   ├── gesamtlauf.rs     alle zwölf Stationen an einem Auftrag
    │   ├── harness_bis_modell.rs  ein Nutzeraufruf bis zum echten Modell
    │   ├── tuer_bis_rechenwerk.rs der Weg, fünf Kisten, echte Sockets
    │   └── kalter_pfad.rs    Auftrag über das Netz, ohne Gateway
    └── Cargo.toml
```

Die drei Ordner, mit denen ein Teilnehmer zu tun hat: `Testpläne/`,
`logs/`, `Vergleiche/`: liegen bewusst **neben** dem Crate, nicht darin.
Wer sein Protokoll verschicken soll, hat in einem Quellcodeverzeichnis
nichts zu suchen.

## Belegte Läufe (2026-08-22, aarch64/macos, θ_v 0.17.0)

Die Werte aus den Modellläufen stammen aus dem **neuen** Digest-Umfang
(Logits und Token, Fund 36) und sind mit den Werten früherer Fassungen
nicht vergleichbar.

| Lauf | Ergebnis |
|---|---|
| `determinismus --repeat 2`, `reference` gegen `cpu-simd` | derselbe Wert `272f1ee8f45f2c78`, jetzt **über die gerechneten Zahlen**, nicht nur über die erzeugten Token |
| `determinismus --repeat 4`, 2 Prompts × 8 Token | je 4 Läufe bitgleich, 5,7 s |
| Negativprobe: 0,0101 % eines Tensors verändert, Hashkette nachgezogen | alter Digest `e19372337dab1f3d` **unverändert**, neuer Digest `272f1ee8f45f2c78` → `4e34276060530427` |
| Negativprobe: ein einzelnes Byte verändert, Kette **nicht** nachgezogen | Lauf abgelehnt, der betroffene Tensor wird benannt, Exit 1 |
| Abbruch mit SIGINT mitten im Lauf | Protokoll lesbar, letzte Zeile gültiges JSON, kein `run_finished`; `vergleich` kennzeichnet es als unvollständig |
| `determinismus --plan standard` | 6 Prompts × 32 Token, je zwei Läufe **bitgleich**, Gesamtwert `fd64588fd46a7af8…`, 29 s |
| `shard --shards 4 --steps 4` | Pod (Layer 0–6/6–12/12–18/18–24) **bitgleich** zur Einzelknoten-Runtime, Digest `6541c129…` |
| `stack` | 10 von 10 Stufen bestanden in 54 ms, Gesamtwert `8c74519a…` (bis zum 2026-08-27 `a9af743f…`; der Wert hängt am Code, nicht an der Maschine) |
| `vergleich` über zwei Läufe derselben Maschine | Urteil `KEIN NACHWEIS (eine Maschine)`, Exit-Code 1, die Verweigerung greift |

Der Shard-Lauf erfüllt damit das Akzeptanzkriterium aus
COMPUTE_PIPELINE Phase 1: erstmals über einen aufrufbaren Befehl statt
über einen Integrationstest.

## Changelog

### v0.86.3 (2026-12-13): Der Auftragslauf hinterlegt `S_min`

- `netzbedingungen/auftragslauf.py`: `EINSATZ` 200 MYL statt 0,5 MYL, also `S_min` des Testnetzes. Mit 0,5 MYL sperrte die Einsatzsperre (NODE 0.163.0) jeden Miner, und der Lauf wartete vergebens auf „acht laufende Shards“ (Fund im Auftragslauf K1 vom 2026-12-13; Ursache und Fix des Probehahns im Changelog von NODE). Den Einsatz deckt der Probehahn des Testnetzes.

### v0.86.2 (2026-12-09): `serde` 1.0.230 (`myl-testclient` 0.86.2)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.86.1 (2026-12-09): Ziehungen ohne Checker sind ein Befund (`myl-testclient` 0.86.1)

- `podlauf.py` meldet jede Epoche, deren Ziehung keinen Checker bekam. Vorher stand das nur als Zahl in der Zeile `Stichprobe`.

### v0.86.0 (2026-12-09): Miner mit Kosten, der Credit-Preis je Epoche geprüft (`myl-testclient` 0.86.0)

- ⚑ **`podlauf.py`:** Jeder Miner nennt `--kosten` zwischen 50 und 70 (fest je Name). Die Auswertung zeigt den Preis je Epoche mit Untergrenze und Zuschlag und meldet einen Sprung über die Hälfte in einer Epoche, einen Preis unter der Untergrenze und einen Lauf ohne jede Untergrenze.

### v0.85.1 (2026-12-09): Fälscherprüfung nur, wo verglichen wurde; die Agentin bekommt vor jedem Auftrag Geld (`myl-testclient` 0.85.1)

- 📌 **`podlauf.py`, Fälscher:** Uneinig muss sein Paar nur in Epochen sein, in denen das Netz überhaupt ein Paar verglichen hat; Epochen ohne Vergleich stehen im Bericht. In `kurz-n4` und `kurz-n5` war es jeweils die erste Epoche mit Pods, netzweit (0, 0).
- 📌 **`podlauf.py`, Agentenaufträge:** eine Runde Vorrat statt drei, und vor jedem Auftrag nach dem ersten 3 MYL Probegeld ins Wallet der Agentin; geben die Probekonten das nicht her, steht es im Bericht und nicht als Befund. Der Credit-Preis stieg in `kurz-n5` und `kurz-n6` von rund 90 auf über 1 000, ein Vorrat von drei Runden (14 420 Credits) kostete zuletzt über 8 MYL, und die Aufträge endeten an der Tür mit 402 („deckt den Nachkauf nicht“). Das war auch der Grund für die Aufträge ohne Runde im Nachtlauf.
- `probegeld(…, pflicht=False)`: Ein Fehlschlag wird berichtet, ohne Befund.
- 📌 **Gateway mit `--deckung 4096`** statt 2 048: In `kurz-n6` blieben bei drei offenen Kanälen 477 Credits frei, der vierte (512) wurde abgewiesen, mit Grund („das Gateway ist nicht gedeckt“).
### v0.85.0 (2026-12-09): Probegeld weicht vergebenen Nummern aus, Trennung je Epoche, Gateway mit Deckung (`myl-testclient` 0.85.0)

- 📌 **`probegeld`:** Ist die Nummer einer Quelle schon vergeben (eine Überweisung des Probehahns derselben Probekonten wartet noch), nimmt es die nächste Quelle und liest nach einer Pause neu. Gefunden im Nachtlauf `nacht-n2`.
- ⚑ **`podlauf.py`, Trennung:** Erwartet wird ein Prüfpunkt nur, wenn in jeder berührten Epoche drei Viertel ihrer Stimmenden beim Erzeuger lagen; der Satz wechselt am Epochenrand. 📌 In `nacht-n2` lag eine Trennung über Höhe 9 000, die Schätzung vom alten Satz sagte 7 von 8.
- ⚑ **Gateway mit `--deckung 2048`**, und vor jeder Runde der getrennten Kenntnis Probegeld, wenn sein Guthaben das Nachziehen nicht trägt (F14).

### v0.84.1 (2026-12-09): Probegeld meldet seinen Fehlschlag sofort (`myl-testclient` 0.84.1)

- `netzbedingungen/podlauf.py`: Scheitert `probegeld`, meldet der Lauf es sofort mit der Ausgabe des Programms. 📌 Vorher stand der Grund nur im Schlussbericht, und der Folgeschritt (das Gateway hinterlegt seinen Einsatz) wartete still 1 080 s bis zu seiner Frist; im Vorlauf vom 2026-12-09 brach der Lauf so ohne Grund ab.

### v0.84.0 (2026-12-08): Krypto-Stufe mit ML-DSA, Saat ohne VRF, Last gemischt (`myl-testclient` 0.84.0)

- Die Stufe `krypto` des Selbsttests prüft statt der entfernten VRF eine ML-DSA-87-Unterschrift (deterministisch, mit Gegenproben für fremde Botschaft und fremden Kontext); `stufe_epochenseed` prüft `epochenseed` auf Bestimmtheit und Abhängigkeit von Saat und Epoche.
- ⚑ Der Lastgeber sendet ab dem Zeitpunkt, an dem ein Konto seine Schlüssel im Zustand trägt, ohne Schlüssel im Zeugen (CONSENSUS 9.4); die Last läuft so gemischt aus beiden Formen.

### v0.83.2 (2026-12-08): Kompaktblöcke im Podlauf (`myl-testclient` 0.83.2)

- `podlauf.py` nennt in der Zeile „Kompaktbloecke“ (NODE 0.161.0): übernommene Blöcke, Blöcke mit Lücke und fehlende Transaktionen, vollständig Nachgeliefertes mit Mitte und Höchstwert der Dauer und dem Anteil aus dem Gossip, unvollständig, verfallen, gescheitert, falsch.
- `serde_json` 1.0.157 wegen RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659: Ein `RawValue` aus einer Map wurde nicht geprüft, eine Eingabe über `RawValue` umging die Tiefengrenze und konnte den Stapel sprengen, und `bool` als Schlüssel einer Map ergab eine Fehlermeldung aus ungültigem UTF-8. cargo-deny war damit rot. Der eigene Code nutzt weder `RawValue` noch Maps mit `bool` als Schlüssel. Geändert hat sich nur die Sperrdatei.

### v0.83.1 (2026-12-08): Volle Warteschlangen je Weg im Podlauf (`myl-testclient` 0.83.1)

- `podlauf.py` zählt die Einträge `langsam` aller Knoten und nennt sie in der Zeile „Volle Warteschlangen“ getrennt nach gewöhnlichem Weg und Eilweg (NETWORKING 0.36.0), dazu die auf dem Eilweg verworfenen Nachrichten.

### v0.83.0 (2026-12-08): Lastgeber und Probegeld rechnen den Grundpreis in Tausendsteln (`myl-testclient` 0.83.0)

- `lastgeber` und `probegeld` lesen `grundpreis_milli` und rechnen die Gebühr über `gebuehr_fuer` (CONSENSUS 0.104.0). Die Ausgabe `grundpreis_max` und die Zeilen zum Boden nennen den Preis in Tausendsteln (Boden 1 000).
- `gesamtlauf` rechnet die Gebühr ebenso.

### v0.82.2 (2026-12-08): Die Sendewarteschlange für alle Knoten eines Laufs (`myl-testclient` 0.82.2)

- `podlauf.py --gossip-alle`: `--gossip-warteschlange` gilt für alle Miner und den Erzeuger statt für jeden zweiten. Für den Vergleich zwischen Läufen; die Zweigwechsel betreffen das ganze Netz und lassen sich innerhalb eines gemischten Laufs nicht zuordnen.

### v0.82.1 (2026-12-08): Der Lastgeber misst die Gebühr einer Transaktion (`myl-testclient` 0.82.1)

- ⛔️ `lastgeber` rechnete mit „rund 200 Byte“ je Transaktion, also 1 200 Gebühreneinheiten; seit ML-DSA wiegt ein Burn rund 9 450. Jeder Absender bekam 100 000 und konnte genau 10 Burns bezahlen. 📌 In drei Podläufen (`lang-d5`, `lang-d5c`, `lang-d5d`) nahm die Kette in der Stufe 50/s genau 1 000 von 3 008 auf; der Rest lag unbezahlbar im Mempool, und weil die Zählung dieselbe Schätzung nahm, hiess er „verloren“ statt „ohne Guthaben“. Die Auswertung suchte die Ursache im Netz.
- Jetzt misst der Lastgeber die Einheiten einmal an einem unterschriebenen Burn und einer unterschriebenen Überweisung (die größere zählt) und nennt sie in der Zeile `[last] je Transaktion …`.
- ⚠️ Mit den echten Kosten (rund 0,0095 MYL je Burn) trägt das Probegeld der Probekette nur kleine Stufen; über der Reserve lagen nach drei Stufen zusammen noch 1,34 MYL. Größere Stufen werden gedeckelt und gemeldet.

### v0.82.0 (2026-12-08): Der Podlauf vergleicht die Sendewarteschlange von Gossipsub (`myl-testclient` 0.82.0)

- `podlauf.py --gossip-warteschlange <n>`: jeder zweite Miner mit dieser Länge der Sendewarteschlange (NODE 0.158.0), die anderen mit der Vorgabe; `speicher.jsonl` nennt sie je Knoten. Wie `--arenen` für den Vergleich des Speichers unter Last.
- `KnotenKonfig` in `knoten.rs` und zwei Proben mit dem neuen Feld `gossip_warteschlange`.

### v0.81.7 (2026-12-07): Übergaben auch in gescheiterten Fragen (`myl-testclient` 0.81.7)

- `podlauf.py` zählt Übergaben am Epochenrand auch in einer getrennten Frage, die scheitert, und nennt sie in der Zeile „Getrennte Kenntnis“ eigens. 📌 Im Lauf `kurz-d5` scheiterte die einzige Übergabe, und der Bericht nannte null. Die Meldung einer gescheiterten Frage behält 400 statt 240 Zeichen, damit der Grund neben dem gelieferten Text steht.

### v0.81.6 (2026-12-07): Der Podlauf zählt Übergaben am Epochenrand (`myl-testclient` 0.81.6)

- Der Wert der Stufe `block` im Stack deckt den unterschriebenen Inhalt der Transaktion und den Blockhash ohne sie, nicht mehr die Unterschrift. 📌 Seit ML-DSA hedged unterschreibt (SHARED_TYPES 0.85.0), war dieselbe Transaktion in jedem Lauf anders unterschrieben und `gesamtwert_ist_ueber_laeufe_stabil` rot.
- `verzahnte_simulation`, Station 8 (uneiniges Paar) eine Epoche später. 📌 Seit eine Epoche 600 statt 1 800 Blöcke hat, ist die Kapazität je Pod auf dem Probenetz (500 ms je Slot) ein Drittel; die aus Station 7 gerollten 45 Pässe senkten den Trainingsanteil auf 7 000 bp, und von zwei Pods trainierte einer, ohne Paar. Die Station fehlte. Im Betrieb bleibt die Kapazität gleich (6 s je Slot).
- `podlauf.py` liest die Zeile von `myl getrennt` auch mit der neuen Angabe `Übergaben n` (CLIENT 0.257.0) und nennt die Summe in der Zeile „Getrennte Kenntnis“. 📌 Das alte Muster hätte jede Antwort mit der neuen Zeile als unbeantwortet gezählt.

### v0.81.5 (2026-12-07): Der Podlauf wählt seinen Einstieg selbst (`myl-testclient` 0.81.5)

- `podlauf.py --getrennt` ruft `myl getrennt` mit `--einstieg` und der Kennung von m08 aus dessen `shard_angekuendigt`. Nur m08 führt im Lauf einen Ortsdienst; seit der Regel gegen das Lenken (CLIENT 0.256.0) ginge eine Absage eines anderen, frisch stimmenden Miners zulasten des Gateways und liesse die Frage scheitern.

### v0.81.4 (2026-12-07): Proben mit Prüfschlüssel (`myl-testclient` 0.81.4)

- Stack-Stufe `block`: Höhe 75 600 liegt seit 600 Blöcken je Epoche in Epoche 126, nicht 42 (CONSENSUS 0.102.0); die Probe hatte das bei 0.81.3 noch nicht.
- `gesamtlauf`, `tuer_bis_rechenwerk` und `harness_bis_modell` nehmen den Punktsatz des Knotens aus `Epochenschluessel::gegenpunkte`, seit der Satz den ML-DSA-87-Prüfschlüssel trägt (NETWORKING 0.34.0).

### v0.81.3 (2026-12-07): Die Läufe rechnen mit 600 Blöcken je Epoche und 50 je Prüfpunkt (`myl-testclient` 0.81.3)

- `podlauf.py`, `auftragslauf.py`, `archivlauf.py` und `netzlauf_prozesse.py` nehmen 600 Blöcke je Epoche, wie das Protokoll seit der Blockzeit von 6 s (CONSENSUS 0.102.0). Der Podlauf misst die Prüfpunkte mit `PRUEFPUNKT = 50` statt fest 150 (Verstummen, Trennung).
- ⚑ Ein Podlauf mit `--blocktakt 600` hat damit dieselbe Epoche von sechs Minuten wie bisher mit 200 ms, bei einem Drittel der Blöcke.

### v0.81.2 (2026-12-07): Eine getrennte Frage nur mit Einstieg auf Position (`myl-testclient` 0.81.2)

- **Lauf `kurz-s4f`:** Die Runde der getrennten Fragen prüfte die Position des Einstiegs nur zu Beginn. Die Frage des zweiten Nutzers fiel in die nächste Epoche, in der der Einstieg auf keiner Position stand, und zählte als Absage.
- Jetzt prüft der Podlauf vor jeder Frage: Hat die Epoche gewechselt und steht der Einstieg auf keiner Position, wird die Frage übersprungen und gemeldet, nicht gezählt.

### v0.81.1 (2026-12-07): Das Gateway steht im Rechenzentrum (`myl-testclient` 0.81.1)

- **Podlauf mit `--real`:** Das Gateway lief über die alte Störung des letzten Knotens, 200 ms und 5 % Verlust; kein Miner kam über 86 ms und 1 %.
  - Unter Last fiel es Hunderte Blöcke zurück, seine Weiterreichungen kamen erst nach dem Timeout des Relais an, und Nutzer fanden keinen Einstieg.
- Jetzt bekommt es die Zone des Erzeugers (Europe, 1 ms Zugang, 0,05 % Verlust, 1 Gbit/s) und die Zielbänder in beide Richtungen wie der späte zustandslose Knoten. Ohne `--real` bleibt die alte Störung.

### v0.81.0 (2026-12-07): Podlauf mit Buch, Bindung und Abbruch (`myl-testclient` 0.81.0)

- `shardmarken` kennt die Marken 13 und 14 (Stufe 4) und verlangt sie auf der Liste des Knotens.
- **Podlauf:**
  - Neue Phase `abbruch`: Ein Nutzer fragt über die Tür nach 200 Token und geht nach 12 s. Gemeldet wird die Abbuchung. Ein Befund ist eine Abbuchung, die nicht den Pässen folgt, eine ohne Pod, oder keine in derselben Epoche.
  - Neue Zeile `Bindung (Stufe 3)`: je Epoche beansprucht und gedeckt. Befund unter 90 %.
  - Neue Zeile `Buch (Stufe 4)`: die Bündel aus dem Buch und jene mit Sitzungen eines anderen Ortsdienstes. Befund, wenn gefragt wurde und kein Bündel kam.

### v0.80.4 (2026-12-06): Die Antwort nennt Epoche und Pässe (`myl-testclient` 0.80.4)

- `kalter_pfad` und `tuer_bis_rechenwerk` bauen `Inferenzantwort::Ergebnis` mit den angehängten Feldern `epoche` und `durchlaeufe` (SHARED_TYPES 0.84.0). Mit null bucht die Tür wie bisher den Preis aus Prompt und Ausgabe ab.

### v0.80.3 (2026-12-06): Die Gutschrift des Pods wartet auf ihre Zahlung (`myl-testclient` 0.80.3)

- `pod_ueber_knoten::ein_torknoten_ohne_shard_rechnet_ueber_die_knoten_des_pods` nach CONSENSUS 0.99.0 und NODE 0.149.0: Nach dem Wechsel ist die Gutschrift der Positionen gebunden, für die Streitfrist vorgemerkt, und noch nicht zurückgehalten. Die Reserve hat nichts gebunden.

### v0.80.2 (2026-12-06): Der Knoten liest die Sitzungen einer Rechenfrage (`myl-testclient` 0.80.2)

- Probe `shardmarken::der_knoten_liest_die_sitzungen_einer_rechenfrage` (Fund 746): `myl_node::nachschub::sitzungen_der_rechenfrage` liest aus den echten Bytes von `Rechne` und `RechneStapel` dieselben Sitzungen, die `myl-pod` hineinschrieb, bei Spur und Nutzlast verschiedener Länge. Abgeschnitten, mit Anhängsel und über der Stapelgrenze wird nichts gelesen; die Grenze ist die des Shards.

### v0.80.1 (2026-12-06): Die Liste der Shardmarken nach Fund 744 (`myl-testclient` 0.80.1)

- `tests/shardmarken.rs`: Marke 3 (`Unterschreibe`) wird nicht mehr weitergereicht, Marke 12 (`UnterschreibeBuendel`) schon (NODE 0.147.0, COMPUTE_PIPELINE 0.82.0).

### v0.80.0 (2026-12-06): Der Podlauf mit getrennter Kenntnis und Agentenaufträgen (`myl-testclient` 0.80.0)

- 📌 **Nachtrag (Fund 739):** Im Stand vom 2026-12-06 schon enthalten, ohne Eintrag und ohne Versionssprung:
  - `podlauf.py --getrennt`: Ein Einstiegsminer (m08) mit eigenem Ortsdienst, ein Gatewayknoten mit `--rolle gateway` und Einsatz, zwei Nutzer aus Prüfwörtern; je Runde eine Frage je Nutzer über `myl getrennt`. Ausgewertet werden Antworten, Abweichungen des Gateways, Einsatz, Abrechnung und die Trennung selbst (keine Nutzeradresse in den Protokollen des Einstiegs, kein Prompttext beim Gateway).
  - `--agentenauftraege`: Aufträge aus der Auftragsmappe über die Tür, `--probegeld` (Zahler, Gateway, Nutzer und Agentin aus den Probekonten statt nach einer Epoche aus der Prägung); getrennte Fragen und Agentenaufträge laufen als Nebenverkehr in eigenem Faden ab Epoche 1; Ortsdienst des Einstiegs vor dem Erzeuger, Gateway erst nach dem Aufholen der Miner.
  - `examples/probegeld.rs`: Gebührenzusage 16 KiB je Transaktion statt 400 Byte; seit den Pflicht-PQ-Signaturen wiegt eine Überweisung mehrere KB, und keine kam in einen Block.
- `podlauf.py`: `myl` hat eine Frist als Parameter und meldet ihr Ende als Rückgabe 124, statt den Faden mit einer Ausnahme zu beenden; `myl getrennt` bekommt 1 800 s (zwei Stücke zu je höchstens zehn Minuten Wartezeit des Klienten).
- `examples/probegeld.rs`: Das Geld gilt auch als angekommen, wenn jede benutzte Quelle ihre Nummer weitergezählt hat und das Guthaben gestiegen ist. Ein Gateway hinterlegt seinen Einsatz, sobald das Geld da ist, und der Podlauf meldete sonst `nach 180 s steht das Geld nicht auf dem Konto (0 -> 978494)`.
- `podlauf.py --getrennt`: gefragt wird nur, wenn der Einstieg (m08) auf einer Position steht; ankündigen kann nur ein Miner mit eigener Ortsleitung, sonst endete jede Frage mit `kein Einstieg kündigt sich an`. Je Epoche ohne ihn eine Zeile, die Auswertung nennt diese Epochen.
- 📌 `podlauf.py --getrennt --real`: Das Gateway bekommt den Stimmsatz wie jeder Knoten (Fund 740, NODE 0.146.0). Ohne ihn blieb es auf Höhe 2 stehen, und der Lauf wartete stumm auf seinen Einsatz.

### v0.79.4 (2026-12-04): Die Konfiguration des Knotens mit `vollarchiv` (`myl-testclient` 0.79.4)

- Die Knoten des Prüfstands laufen ohne `--vollarchiv` wie jeder Knoten (NODE 0.143.0, H7).

### v0.79.3 (2026-12-04): Der Netzlauf unter `tc netem` im Takt großer Blöcke (`myl-testclient` 0.79.3)

- `netzlauf_prozesse.py`: Blocktakt 400 ms (kurz) und 500 ms (voll) statt 25 und 50 ms, Testverkehr alle 2 s statt jede Sekunde, Frist für die Bestätigung eines Abzugs 1 500 s statt 300 s, für das Aufholen eines Neulings 600 s statt 300 s, die Frist bis zur Epochengrenze aus dem Takt. Grund: Ein leerer Block wiegt mit der Erzeugerunterschrift in ML-DSA-87 rund 7,4 KB; 25 ms wären rund 300 KB/s je Gegenstelle gewesen, über Leitungen, die mit 5 % Verlust rund 20 KB/s je Verbindung tragen. Geprüft wird die Robustheit unter den Leitungen, nicht die Bandbreite; 500 ms bleiben viermal schneller als der Blocktakt des Netzes (2 s).

### v0.79.2 (2026-12-04): Die Stufen auf beide Schlüssel umgestellt (`myl-testclient` 0.79.2)

- Probekonten signieren mit dem Schlüsselbund (BLS und ML-DSA-87); die BFT-Stufe trägt die ML-DSA-Schlüssel der Validatoren ein (ohne sie kein Mitglied des Stimmsatzes); Vollmachten und Belege mit dem Kennschlüssel. Folgt CONSENSUS 0.94.0 und NODE 0.142.0.

### v0.79.1 (2026-12-04): `snow` 0.10.2, `curve25519-dalek` 5.1.0, `pin-project-lite` 0.2.19 (`myl-testclient` 0.79.1)

- RUSTSEC-2026-0626 (`snow` 0.10.0: ein gescheiterter Schritt des Noise-Handschlags setzt den Chiffrierzustand nicht zurück; Folge ist eine Störung ohne Anmeldung und möglicherweise ein Leck des verschlüsselten öffentlichen Schlüssels), behoben mit 0.10.2; `snow` zieht dabei den neuen RustCrypto-Stapel (`aead` 0.6, `aes-gcm` 0.11, `chacha20poly1305` 0.11) unter libp2p nach.
- RUSTSEC-2026-0620 (`curve25519-dalek`, Rechenfehler im AVX-512-Zweig): unter libp2p 5.0.0 auf 5.1.0; für 4.1.3 gibt es keine behobene Fassung, sie steht mit Begründung als einzige Ausnahme in `deny.toml` (betroffen nur mit nightly, gebaut wird stabil).
- `pin-project-lite` 0.2.17 ist zurückgezogen (wie alle Fassungen vor 0.2.19), cargo-deny war damit rot; jetzt 0.2.19.
- Dazu `ml-dsa` und `slh-dsa` über `myl-client` (Signatur v2 der Module), `ctutils` 0.4.8 und `module-lattice` 0.2.4 von `ml-dsa` verlangt; Proben ohne Netz gegen das Lager grün.

### v0.79.0 (2026-11-26): Der Auftragslauf meldet die Leistung je Pod; die Simulation zählt abgebuchte Credits als Auslastung (`myl-testclient` 0.79.0, mit NODE 0.141.0)

- **Bericht des Auftragslaufs** (`netzbedingungen/auftragslauf.py`): neuer Abschnitt „Leistung und Credits“ mit der gemessenen Rate je Pod (Pässe durch Dauer über die Aufträge ohne Fehler der Tür; beide Zwillinge rechnen jede Runde, also ist sie die eines Pods) und dem Anteil der nachgekauften Credits, der abgebucht wurde. Die Rate ist eine Untergrenze und der Wert, mit dem `pod_leistung_vtfe_je_s` eines Netzes auf neuer Hardware gesetzt wird. Gekauft zählt den Startbestand vor dem ersten Auftrag mit. Nachgerechnet am Lauf vom 2026-11-25: 11,9 Pässe je Sekunde, 51 Prozent abgebucht; im kurzen Lauf vom 2026-11-26 20,8 Pässe je Sekunde (ein Auftrag fast nur aus Prompt), 69 Prozent.
- **`verzahnte_simulation`:** Station 7b hielt fest, die Auslastung bleibe bei Testgröße null (18 000 gegen Milliarden). Das war Fund 732 (NODE 0.141.0): Ein abgebuchter Credit ist ein Pass, also 10⁶ vTFE-Einheiten. Die Station prüft jetzt, dass die Auslastung Pässe durch Kapazität ist und nicht null. Die Abbuchung der Szene sinkt von 18 000 auf 45 Pässe: Zwei Probepods leisten 900 je Epoche, 18 000 waren das Zwanzigfache, und danach trainierte zu Recht niemand mehr (Station 8 fiel aus); mit 45 (5 Prozent) trainieren beide. Mit 18 000 fiel zuerst Station 7 an Fund 733 (NODE 0.141.0).
- **Kein Startkauf mehr, wenn der Klient nachkauft:** `--credits-myl` hat die Vorgabe 0, und der Lauf kauft dann nicht selbst; der Klient kauft vor der ersten Runde, wie ohne Treiber. Ohne Nachkauf (`--vorrat 0`) verlangt der Treiber einen Startkauf. Am Volumen ändert das nichts: Im Kurzlauf mit und ohne Startkauf kaufte der Weg je 17 886 Credits für drei Runden von zusammen 12 295, weil der Klient vor der ersten Runde auf die Schranke aus Bytes und Deckel auffüllt (Fund 711).
- **Karten je Miner** (`--karten <pci,…>`, Festlegung des Projektinhabers vom 2026-11-26: Beschleuniger zuerst): Jeder Miner bekommt reihum genau eine Karte (`cuda=an`, die eigene an, jede andere aus; ein Plan lässt ungenannte Karten an). Ohne das griffe jeder Shard nach allen Karten, und die Stufen eines Pods stünden an denselben an. Dazu `--gpu-ab` und `--ohne-einmessung` für die Abstimmung (die Shards erben die Umgebung, `myl-pod` 0.68.0); die Zuordnung steht als Ereignis `karte` im Verlauf.
- Aufrufe des Trainingsplans über `Kette::trainingsplan`, mit dem Takt der Kette; Sperrdatei mit `myl-node` 0.141.0 und `myl-client` 0.145.0.

### v0.78.6 (2026-11-26): Sperrdatei mit GATEWAY 0.17.0 und `myl-node` 0.140.3 (`myl-testclient` 0.78.6)

- Nur die Sperrdatei: `myl-gateway` 0.17.0 und `myl-node` 0.140.3 (Fund 731, ein übernommenes, gekürztes Ergebnis endet an der Tür mit `length`). Am Testclient hat sich nichts geändert.

### v0.78.5 (2026-11-25): `url` 2.5.9 wegen RUSTSEC-2026-0592 (`myl-testclient` 0.78.5)

- Die Sperrdatei hebt `url` von 2.5.8 auf 2.5.9 (mit `form_urlencoded` 1.2.3): `Url::origin()` rief sich bei verschachtelten `blob:`-Adressen ohne Grenze selbst auf und konnte den Stapel sprengen (RUSTSEC-2026-0592 vom 2026-11-20), und cargo-deny war damit rot. `url` kommt über `myl-net` herein; der eigene Code ruft `origin()` nicht auf. Geändert hat sich nur die Sperrdatei, mit `myl-net` 0.30.1 und `myl-node` 0.140.1.

### v0.78.4 (2026-11-24): Der Auftragslauf wartet auf einen eben gelosten Lügner (`myl-testclient` 0.78.4)

- 📌 Im kurzen Lauf vom 24. wurde der Lügner erst in der letzten der drei
  gewarteten Epochen auf eine Position gelost; sein Shard startete 24 s vor
  dem Ende, und der Lauf meldete „nie gesperrt“. Steht er beim Ende der
  Wartezeit gerade auf Position, wartet `auftragslauf.py` noch diesen einen
  Wechsel ab (die Messung braucht die Epoche).

### v0.78.3 (2026-11-23): Der Podlauf kauft je Epoche nach (`myl-testclient` 0.78.3)

- **`podlauf.py`:** Credits verfallen am Epochenwechsel (Fund 707); der
  Podlauf kaufte einmal am Anfang, und die zweite Frage an die Tür scheiterte
  in Epoche 3 mit 402. Jetzt kauft er vor jeder Frage nach, sobald seit dem
  letzten Kauf die Epoche gewechselt hat, und wartet auf den Kauf in der
  Kette; Fragen aus mehreren Fäden kaufen einmal.
- Gefahren: `--kurz --nur tor --zwillinge --faelscher --ablage-stuecke`,
  bestanden. 24 Ablagen in Stücken über das Netz (auf der Platte, NODE
  0.138.0), 192 Spuren tragen, 10 nachgerechnet, die 4 Abweichungen alle
  gegen den Fälscher, die Schiedsrunde verurteilt ihn, keine Zeugnisse gegen
  Ehrliche.

### v0.78.2 (2026-11-23): Der Auftragslauf vergleicht die Zwillinge (`myl-testclient` 0.78.2)

- **`auftragslauf.py`:** `zwillinge_vergleichen` paart die Zeilen des
  Ortsdienstes je Epoche und Sitzung (COMPUTE_PIPELINE 0.73.0) und meldet
  „Zwillinge im Ortsdienst: gleich, mit leerem Zwilling, verschieden“; jede
  echte Abweichung (gleiche Eingabe, gleicher Deckel, andere Ausgabe) ist
  ein Befund, samt Dauer beider und ob einer wiederholt wurde.

### v0.78.1 (2026-11-20): Der Auftragslauf bemisst das Probegeld nach dem Verfall der Credits (`myl-testclient` 0.78.1)

- **`auftragslauf.py`:** Credits verfallen nach einer Epoche (Fund 707); der
  Lauf kaufte am Start für 10 von 12 MYL auf Vorrat, die am ersten Wechsel
  verfielen, und der Rest deckte den Nachkauf keiner Runde. Jetzt
  `--credits-myl` 1 und `--probegeld-myl` 30 (nach der Anmeldung geben die
  Probekonten rund 39 MYL her), und vor jedem Auftrag füllt der Lauf das
  Wallet des Zahlers unter der Hälfte auf; geben die Probekonten weniger,
  nimmt er, was sie geben.
- Gefahren in der Simulation vom 20. November (fünf Aufträge ganz gelöst,
  Lügner und Störer); Funde 715 und 716 in NODE und CLIENT.

### v0.78.0 (2026-11-19): `--model` wählt das Modell eines Laufs (`myl-testclient` 0.78.0)

- ⛔️ **Fund beim Proben des Vergleichs über zwei Architekturen:**
  `myl-test --model pigeon-4b-int8 --plan standard.plan determinismus`
  rechnete sparrow. `--model` wurde gelesen und nie benutzt (auch nicht beim
  Erzeugen eines Plans), und `--plan` hielt das Vorgabemodell als
  ausdrücklich gewählt fest. Zwei Maschinen, die so je zwei Modelle
  vergleichen, hätten zweimal sparrow verglichen, und `vergleich` hätte für
  das zweite Modell einen Nachweis gemeldet, der keiner ist. Sichtbar war es
  nur an der Zeile `Artefakt  modell` im Protokoll und daran, dass beide
  Läufe denselben Vergleichswert trugen.
- Jetzt wählt `--model NAME` das Artefakt `NAME` im Artefaktordner, vor oder
  nach dem Befehl, auch mit `--plan`; nennen `--model` und `--artifacts`
  verschiedene Modelle, ist das ein Fehler. Hilfe berichtigt.
- Proben `model_waehlt_das_artefakt_auch_mit_plan` und
  `model_und_artifacts_muessen_passen` (dazu `parse_aus`, damit sich das
  Einlesen ohne Prozess prüfen lässt). Gegenprobe ist der Lauf vor der
  Behebung: derselbe Befehl, Artefakt sparrow.
- ⛔️ **Zweiter Fund in derselben Probe: `vergleich` legte beide Modelle in
  eine Gruppe.** Gruppiert wurde nach Befehl und Einstellungs-Kennung; seit
  Testpläne an kein Modell gebunden sind, tragen sparrow und pigeon mit
  `standard.plan` dieselbe Kennung, und das Urteil hieß „UNVERGLEICHBAR
  (Modellstand)“, obwohl jedes Modell für sich bitgleich war. Jetzt gehört
  der Modellname in den Schlüssel (nicht der Abdruck: dasselbe Modell,
  verschieden gebaut, bleibt eine Gruppe und wird als Modellstand benannt);
  Bildschirm und Bericht nennen das Modell je Gruppe. Probe
  `zwei_modelle_mit_einem_plan_sind_zwei_gruppen`.
- **Die Probe von Block B des Miettags** (2026-11-19): Klon über die
  Dateiliste von Git wie im Ablauf (0,41 GB), Mac-Protokolle für sparrow und
  pigeon (`metal+cpu-simd/neon`), dann ein x86_64-Behälter unter Rosetta:
  Vorrat ausgepackt, Konformität 55/55 `reference`, `myl-test` gebaut, beide
  Modelle mit denselben Vergleichswerten wie der Mac (`d82edd72…`,
  `5d6173b1…`), `vergleich` zwei Gruppen mit `NACHWEIS`. ⚠️ Rosetta übersetzt
  nach ARM; das ist eine Probe der Werkzeuge, kein Beleg für echtes x86.

### v0.77.0 (2026-11-19): Der Netzlauf kennt A9 (`myl-testclient` 0.77.0)

- `netzbedingungen/testnetzlauf.py --ein-as`: Jeder Knoten bekommt eine
  AS-Zuordnung (`--asmap`), die alle Behälter in ein AS legt. Dann hält
  jeder höchstens zwei ausgehende Verbindungen zu den anderen, der schärfste
  Fall der Grenze je Netzgruppe (NETWORKING 0.28.0), etwa ein Testnetz, dessen
  Betreiber alle beim selben Anbieter sind.
- `testnetzauswertung.py`: Abschnitt „Umzingelung (A9)“ je Knoten mit
  Fühlern (gelungen, gescheitert), ausgehend abgewiesenen Wahlen („Netzgruppe
  voll“), gesicherten Ankern und beim Start gewählten Ankern.
- `KnotenKonfig` hat das Feld `asmap` (NODE 0.136.0); die Proben und
  `src/knoten.rs` setzen es auf `None`.
- `tests/bezahlen.rs` geht auch den Weg des kalten Kontos (CLIENT 0.249.0):
  Wallet aus dem öffentlichen Schlüssel, Auftrag, Unterschrift, Einreichen,
  Ankunft und Abbuchung in der Kette; das kalte Wallet selbst unterschreibt
  nicht.

### v0.76.0 (2026-11-18): Das geschlossene Testnetz, nachgestellt (`myl-testclient` 0.76.0)

- **Neu: `netzbedingungen/testnetzlauf.py`.** Die bisherigen Netzläufe
  fahren alle Knoten in einem Behälter auf der Probekette mit gerafftem
  Takt. Dieser stellt das geschlossene Testnetz nach, wie es mit echten
  Betreibern anläuft: Netz `test-int4` mit seinem Takt (2 s je Slot),
  ein Startsatz aus fünf gleich schweren Validatoren, ein Einstiegsknoten
  mit `--erzeuger` unter einem Namen (`/dns4/einstieg/...`), ein zweiter
  Einstieg, drei Validatoren wie Miner über `--konto` mit Testverkehr; je
  Knoten ein eigener Behälter mit eigener Schnittstelle und `tc netem`
  (Laufzeit, Streuung und Verlust je Ort). Störungen nach Plan: Neustart,
  Absturz (`kill -9`), ein abgeschnittener Validator, eine Spaltung zwei zu
  drei, ein Einsteiger von null, Ausfall des Einstiegs mit einem
  Einsteiger in dieser Zeit, schlechtes Netz (Laufzeit dreifach, 5 %
  Verlust), ein Validator ohne seine Kette, zwei zugleich neu gestartet.
  Jede Minute: Höhe, bestätigter Prüfpunkt, Gegenstellen, CPU, Speicher,
  Kette und Protokoll je Knoten. `--kurz` rafft den Plan auf rund
  zwölf Minuten.
- **Neu: `netzbedingungen/testnetzauswertung.py`**: Einigkeit (Endhöhe,
  Block, Wurzel, Gabeln), BFT-Runden, Warten vor dem Erzeugen, Aufholzeit
  je Störung, Abstand der Finalität, Speicher und Wachstum je Stunde; als
  `auswertung.md` neben die Protokolle.
- Erster kurzer Lauf (12 min, mit NODE 0.135.0): alle sieben Knoten am Ende
  bei Höhe 327 mit demselben Block und derselben Wurzel, fünf Höhen mit
  zwei Blöcken (während Abschneiden und Spaltung, danach aufgelöst),
  aufgeholt nach jeder Störung in 0 bis 5 s, Prüfpunkt 150 überall
  bestätigt; je Knoten rund 11 MiB Speicher und unter 1 % CPU, Kette
  0,45 MB und Protokoll rund 1,6 MB je Stunde.
- **Der erste lange Lauf fand zwei Fehler** (nach 25 und 40 Minuten): Die
  Meshes aller Knoten zerfielen, und ein Validator beendete sich nach einem
  Neustart ohne Mesh selbst (behoben in NETWORKING 0.27.0 und NODE 0.135.0).
  Die Auswertung nennt seitdem das Mesh je Knoten.
- **Langer Lauf mit den Behebungen** (330 min, 9 517 Blöcke, fünf
  Epochen, alle Störungen): alle sieben Knoten am Ende bei derselben Höhe
  mit demselben Block und derselben Wurzel; 130 Höhen mit zwei Blöcken, alle
  aus Abschneiden und Spaltung und danach aufgelöst; aufgeholt nach jeder
  Störung in 1 bis 10 s; Einsteiger von null nach 5 s an der Spitze, auch
  während der Einstieg fehlte (über den zweiten); Mesh im Median 4 bis 6;
  bestätigt im Median nach 233 Blöcken (7,8 min), höchstens nach 313;
  12 bis 22 MiB und 0,5 % CPU je Knoten, Kette 0,47 MB und Protokoll rund
  1,5 MB je Stunde.
- Am Code der Kiste nichts geändert; die Kiste hebt ihre Fassung mit den
  neuen Werkzeugen.

### v0.75.2 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung (`myl-testclient` 0.75.2)

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Die Funde 34 bis 36 am Messgerät stehen knapp in der Tabelle statt im Stand.
- Am Code nichts geändert; die Kiste hebt ihre Fassung, weil Kopf und Manifest dieselbe Zahl tragen.

### v0.75.1 (2026-11-18): Pod und Knoten ohne ihre Standardmerkmale

- ⛔️ **Der Konformitätsschritt der CI war rot** (Linux x86_64 und
  Windows): Seit dem 16. (NODE 0.126.0, COMPUTE_PIPELINE 0.67.0) schalten `myl-node` und `myl-pod` `cuda` und
  `rocm` als Standard ein, damit ein Miner seine Karte zur Laufzeit findet.
  Über die Vereinigung der Merkmale trug damit jeder Bau des Testclients
  `cuda`, und `hardware::rechenpfad_pruefen` lehnte ihn ohne Karte ab, wie
  sie soll: Ein Bau mit `cuda` will die Karte messen, und ein Lauf darüber
  zertifizierte sonst die CPU unter ihrem Namen.
- **Die Sperre bleibt, wie sie ist.** Stattdessen bindet der Testclient
  Pod und Knoten mit `default-features = false` ein (ebenso
  `myl-verifier` den Pod, sonst kämen die Merkmale über ihn zurück).
  Welche Rechenwege der Testclient trägt, bestimmen wieder seine eigenen
  Merkmale und die Abhängigkeiten je Architektur, wie vor dem 16.;
  `cargo tree` zeigt auf aarch64-macOS `cpu-simd` und `metal`, auf
  x86_64 (Linux, Windows) `cpu-simd`, nirgends `cuda` oder `rocm`.
- Der Konformitätsschritt der CI lokal gefahren: 24 Vektoren, vier
  Abdrücke wie eingetragen.
- **Die Plattformjobs der CI haben 60 Minuten statt 40.** Der kalte Lauf
  unter macOS (geänderte Sperrdateien, dazu die neuen Merkmalsvarianten)
  brach nach über 39 Minuten in der letzten Kiste ab, `CLIENT/myl-client`,
  direkt nach deren Clippy; sonst dauert der Schritt 17. Dieselbe Kiste
  unter den Bedingungen des Läufers nachgestellt (leeres Benutzerverzeichnis,
  offene Eingabe, drei Fäden auf den sparsamen Kernen): alle Proben grün,
  151 in der Bibliothek in 19 s, keine hängt.

### v0.75.0 (2026-11-17): Der Auftragslauf mit Lügner und Störer

- `auftragslauf.py --luegner`: Der letzte Miner sagt 1 µs je Ebene bei sechs
  Ebenen zu; er rechnet richtig, aber weit langsamer als angesagt. Verlangt
  ist, dass die Kette ihn sperrt, sobald er auf einer Position stand, und
  keinen anderen; ist er am Ende der Aufträge noch nicht gesperrt, wartet der
  Lauf bis zu drei Epochen. Sechs Ebenen, weil eine einzelne unter der
  Zugabe der Zeitprobe bleibt (Fund 655).
- `auftragslauf.py --stoerer`: der Störer des Netzlaufs gegen die Netzports
  aller Knoten und die Tür. Dafür nimmt das Störerskript Ziele auch als
  `Adresse:Port` (`netzlauf_prozesse.py`); der Netzlauf bleibt bei Adressen.
- Der Bericht zählt je Auftrag die Aufrufe von `run_command` und nennt die
  Sandbox-Zeile des Agenten; der Auftrag `rabatt` bittet am Ende, die Tests
  mit `python3 test_rabatt.py` laufen zu lassen.

### v0.74.1 (2026-11-17): Der Nachkauf über einen echten Knoten mit gemessener Runde

- `bezahlen`: Der Nachkauf nennt eine gemessene Runde von 100 Credits, also
  kauft er vier Runden Vorrat (400); vor der ersten gemessenen Runde kauft der
  Klient seit `myl-client` 0.142.1 nur die eine.

### v0.74.0 (2026-11-17): Prompt und Ausgabe werden abgebucht (Fund 711)

- Die Abrechnungsproben (`gesamtlauf`, `zwei_prozesse`,
  `tuer_bis_rechenwerk`) erwarten `myl_types::inferenzauftrag::preis`, Prompt
  und Ausgabe; der Gesamtlauf prüft zusätzlich, dass der Prompt etwas kostet.
- Das Spiegelwerk in `tuer_bis_rechenwerk` hält die Zusage der Tür ein wie
  ein Pod. `einzellimit_und_restbudget_greifen_vor_dem_rechnen`: Kostet schon
  der Prompt mehr als Einzellimit oder Restbudget, kommt 402 und nichts wird
  gerechnet; Gegenprobe: Ein Rest, der den Prompt und ein Token deckt, wird
  gerechnet und gekürzt.
- Der Auftragslauf eröffnet Sitzungen mit 400 000 Credits (Einzellimit
  40 000); ein Auftrag brauchte in den Läufen bis rund 38 000, eine Runde bis
  rund 10 000.
- 303 Proben grün.

### v0.73.1 (2026-11-16): Das Bündel des Gesamtlaufs trägt das neue Feld (Fund 706)

- `tests/gesamtlauf.rs` baut sein PoI-Bündel von Hand; es bekommt die leere
  Liste der Sitzungen (SHARED_TYPES 0.72.0). Ein Bündel ohne Liste wird wie
  zuvor als Ganzes verglichen, am Lauf ändert sich nichts.

### v0.73.0 (2026-11-16): Nachkauf über einen echten Knoten, der Auftragslauf kauft je Runde nach (Fund 707)

- **`tests/bezahlen.rs`**: Ein Wallet mit MYL und ohne Credits eröffnet eine
  Sitzung; `Nachkaeufer::vor_der_runde` (CLIENT 0.240.0) fragt den Knoten nach
  dem Stand, verbrennt für vier Runden zu 100 Credits und wartet, bis die
  Kette sie gutschreibt (400 Credits, kein zweiter Kauf danach).
  Gegenproben: Ein Wallet, das nicht Inhaber ist, bekommt keinen Nachkauf;
  sind 950 von 1 000 Credits des Budgets über die Tür ausgegeben, wird nichts
  verbrannt.
- **`auftragslauf.py --vorrat`** (Vorgabe 4, `0` schaltet ab): Der Agent
  läuft mit `--nachkauf zahler`, der Klient kauft vor jeder Runde selbst
  nach. Je Auftrag stehen Zahl, Summe und Epochen der Nachkäufe im Verlauf.
- 📌 **Fund 710, `tests/netzlauf.rs`: Der Lügner muss einen messbaren Bereich
  haben, eine Position allein reicht nicht.** Er bekam den Bereich (0, 1);
  fünf Mitglieder maßen seine 2 048 Positionen in 1,28 bis 1,71 s, unter der
  Zugabe von 2 s, also bestanden, und der Lauf wartete bis Höhe 9 000 auf eine
  Meldung, die nach der Regel nie kommt. An der Obergrenze der Zeitprobe ist
  die Schranke absolut (rund 1 ms je Token über der Frist), und eine Ebene des
  Probemodells rechnet im Testbau 0,37 ms je Token. Der Lauf geht jetzt Epoche
  um Epoche weiter, bis der Bereich des Lügners fünf Ebenen fasst
  (`LUEGNER_MESSBAR_AB`, rund das Doppelte der Schranke), höchstens bis
  Epoche 6; sonst fällt Stolperstein 1 sichtbar aus. ⚠️ Das ändert nur die
  Probe. Dass ein Miner mit sehr kleinem Bereich jede Zeit ansagen kann,
  solange er unter rund 1 ms je Token rechnet, ist die bekannte Folge der
  festen Zugabe (Fund 655) und bleibt vor dem Genesis nachzumessen.

### v0.72.0 (2026-11-16): Die Tür rechnet in der Vorlage

- `tuer_bis_rechenwerk`: Das Rechenwerk sieht einen Chat jetzt in ChatML statt
  als `user: …` (Fund 181, GATEWAY 0.13.0). Die Harness-Proben mit dem
  echten 0,6B bleiben grün.

### v0.71.0 (2026-11-16): Der Auftragslauf gibt nur die CPU frei

- **`auftragslauf.py --rechenwerke`** (Vorgabe `metal=aus,cuda=aus,rocm=aus`),
  an jeden Miner weitergegeben (NODE 0.126.0). Alle Shards des Laufs teilen
  sich eine Maschine und eine GPU. Die Einmessung misst jeden allein und
  wählte am 35B Metal ab 64 Eingaben; im Pod verlören dann alle, weil sich
  die Stufen an der einen GPU anstellen (vier Shards in einem Prozess: CPU
  61,5 s, Metal 80,6 s für 3 563 Prompt-Token). Der Lauf gibt deshalb nur die
  CPU frei, wie es ein Besitzer dieser Maschine täte.
- `Shardkonfig` in `tests/netzlauf.rs` und `tests/pod_ueber_knoten.rs` mit
  dem neuen Feld `freigabe` (die Vorgabe: die ganze Maschine).

### v0.70.0 (2026-11-15): Der Auftragslauf, bezahlte Agentenarbeit über Zwillingspods mit dem 35B

- ⚑ **`netzbedingungen/auftragslauf.py`**: eine Kette im Testnetz mit dem
  35B in vier Bit (`--netz test-int4`) auf einer Maschine, ohne
  Namensräume und ohne root, jeder Knoten ein Prozess mit eigenen Ports:
  ein Torknoten (Erzeuger, Tür, Relaisleitung, Ortsdienst) und dreizehn
  Miner, also zwei Pods zu je vier Positionen als Zwillingspaar; vier
  Validatoren zu gleichen Teilen im Stimmsatz. Ein Nutzer mit Wallet bekommt
  Probegeld, kauft Credits und eröffnet je Auftrag eine Sitzung mit
  Vollmacht; der Agent arbeitet mit `myl sitzung --tuer` (CLIENT 0.237.0)
  in einem eigenen Ordner. Gemessen werden je Auftrag das Ergebnis, Runden,
  Token und Dauer, je Epoche Zwillinge, Credit-Preis und Auszahlungen, am
  Ende ein gemeinsamer Prüfpunkt aller Knoten. Befunde werden gesammelt.
  `--kurz` fährt die Mechanik mit einem Auftrag, `--bis HH:MM` begrenzt den
  langen Lauf.
- ⚑ **`netzbedingungen/auftragsmappe.py`**: acht Aufträge aus dem Alltag
  eines kleinen Betriebs, je mit Dateien, einer Aufgabe in Alltagssprache und
  einer Prüfung in Merkmalen: Nebenkostenabrechnung prüfen (ein nicht
  umlagefähiger Posten), Rechnungseingang erfassen (Doppel und Rechenfehler),
  Störungsbericht aus einem Zugriffsprotokoll, Fehler im Staffelrabatt
  beheben (Tests laufen danach), Aufgabenliste aus Besprechungsnotizen,
  Dienstreise aus einer Liste von Zugverbindungen, Antwort auf eine Beschwerde nach Richtlinie,
  Nachbestellung aus dem Lagerbestand. Die Sollwerte rechnet die Mappe aus
  ihren eigenen Daten; die Selbstprobe verlangt, dass jede Prüfung einen
  leeren Ordner verneint.
- **`examples/probegeld.rs`**: Im Testnetz prägt die Kette nichts, und ein
  Wallet ohne Miner kommt an kein Test-MYL; das Beispiel überweist aus den
  Probekonten (Schlüssel öffentlich ableitbar) über die Relaisleitung, mit
  einer Reserve je Konto für den Probehahn der Knoten. Nur für Probeläufe.
  `probegeld <relais> <ausweis> <konto> stand` zeigt den Kontostand der
  Relaisleitung samt Credits und Betreiber (die Beobachtung nennt nur MYL);
  der Treiber liest damit die Credits des Zahlers vor und nach jedem Auftrag.
- **Der erste lange Lauf** (Nacht zum 2026-11-16, Slot 800 ms, elf Epochen,
  acht Aufträge in 3,7 h): zwei Aufträge ganz gelöst (Staffelrabatt,
  Aufgabenliste), drei zum größeren Teil, drei gescheitert (Türfrist, Deckel
  je Runde, Rechnung); 21 von 39 Merkmalen. Ein gemeinsamer Prüfpunkt aller
  14 Knoten am Ende. Gefunden: Fund 706 (ehrliche Zwillinge am Wechsel
  uneinig, sieben von acht Epochen), Fund 707 (Credits verfallen nach einer
  Epoche, die Tür prüft das Guthaben nicht), Fund 708 (keine Abrechnung der
  Tür kam je in die Kette, NODE 0.125.1), Fund 709 (Neurechnung auf altem
  Zustand, vier echte Abweichungen zwischen Zwillingen, COMPUTE_PIPELINE
  0.66.0); dazu tote Rechnung im Pod nach Aufgabe der Tür und „max
  sub-streams reached“ an den Wechseln.
- 📌 **Zwei Prüfungen der Mappe waren falsch** und werteten richtige Lösungen
  als rot: Der Staffelrabatt startete die Tests mit `python3 -I`, das den
  Ordner aus dem Suchpfad nimmt (jetzt isoliert mit dem Ordner ausdrücklich
  im Pfad); die Aufgabenliste wertete „Kaffeemaschine“ unter „Nicht
  übernommen“ als Aufgabe (jetzt nach Abschnitt und Verneinung). Gegenproben:
  der ursprüngliche Code bleibt rot, eine Kaffeemaschine als Tabellenzeile
  mit Aufgabe ebenso.
- 📌 **`harness_bis_modell` erwartete `finish_reason: stop`**, auch wenn die
  Antwort den Deckel von acht Token füllte; seit GATEWAY 0.12.0 meldet die
  Tür dann richtig `length`. Beide Stellen (die Anfrage von Hand und das
  Harness) erwarten jetzt `length`, die erste dazu acht Token.
- 📌 **Drei Fehler des Treibers, im Lauf gefunden:** `--bis` als Text mit der
  Uhrzeit verglichen (der erste lange Lauf ließ alle Aufträge liegen, jetzt
  ein Zeitpunkt, eine Uhrzeit vor jetzt meint den nächsten Tag), die
  Portprobe ohne `SO_REUSEADDR` (Nachlauf eines beendeten Laufs galt als
  belegt), die Einigkeit über Aufnahmen statt über Prüfpunkte.
- 📌 **Was die ersten kurzen Läufe fanden**, alle an Nähten, die mit vier
  Token je Probefrage am 0,6B unsichtbar waren: Fund 702 (kein Halt an der
  Endmarke, COMPUTE_PIPELINE 0.66.0), Fund 703 (16 Token je Antwort, NODE
  0.125.1), Fund 704 (das 35B rechnete in keinem Pod, INTEGER_LLM 0.152.1),
  Fund 705 (Shards und Prüfer mit dem Referenzweg, COMPUTE_PIPELINE 0.66.0,
  NODE 0.125.1), dazu der Chatweg der Tür ohne Vorlage (Fund 181, offen;
  neu `/v1/completions`, GATEWAY 0.12.0).

### v0.69.8 (2026-11-15): Der Koordinator ohne Sammelfenster

- Drei Aufrufer (`runs.rs`, `pod_aus_klienten.rs`, `pod_ueber_knoten.rs`)
  bauen den Koordinator ohne das entfallene Fenster (COMPUTE_PIPELINE
  0.63.0); `runs.rs` liest die Segmentzahl über `segmentzahl`. Proben 303
  grün, Clippy sauber.

### v0.69.7 (2026-11-15): Der Schlüssel des Einsteigers liegt in seinem Ordner

- **`podlauf.py`:** Der zustandslose Einsteiger bekommt mit dem Stimmsatz
  auch `--konsensschluessel` in seinem eigenen Ordner, wie die Miner. 📌
  Ohne die Angabe legt `myl-node` den Schlüssel als `<name>.konsens.key` im
  Arbeitsordner an, und der ist im Podlauf die Wurzel des Repositoriums;
  über `*.key` ignoriert, also nie aufgefallen.

### v0.69.6 (2026-11-15): Belege erst nach dem Vorlauf verlangt

- **`podlauf.py`:** Ein zustandsloser Einsteiger muss Wechselbelege erst
  vorweisen, wenn sein Anker nach `VORLAUF_EPOCHEN` (2) liegt; bis dahin
  trägt der Satz von außen, und er fragt zu Recht keinen. 📌 Ein Lauf mit
  `--einsteiger-ab 3800` (Anker in Epoche 2) meldete sonst einen Befund, wo
  keiner war; mit einem ausdrücklichen Anker fiel es nie auf, weil der
  immer einen Beleg mitbringt. Unter der Grenze steht eine Berichtszeile.
  `VORLAUF_EPOCHEN` steht wie `EPOCHE` als Zahl im Skript.

### v0.69.5 (2026-11-12): Das Probenetz baut seinen Knoten selbst

- `probenetz.py bauen` baut `myl-node` für Linux im Behälter ohne Netz aus
  dem Vorrat nach `/ziel/probenetz/release/myl-node`, und das ist jetzt der
  Ort, den `starten` ohne `--programm` nimmt. 📌 Vorher stand dort ein Bau
  vom Oktober (`/ziel/n0620`), den es im Volume nicht mehr gab; der
  Behälter endete still, und mit `--rm` waren seine Protokolle weg.
  `starten` prüft jetzt vorher, ob der Knoten da ist, und nennt sonst
  `bauen`. Geprüft: fehlend (der Satz erscheint), gebaut (40 s), gestartet,
  Stand, gestoppt.

### v0.69.4 (2026-11-12): Die Protokolle der CI-Stufen bleiben unter `TMPDIR`

- 📌 **`mktemp -d` ohne Vorlage übergeht `TMPDIR` unter macOS** und legt im
  Temp-Ordner des Systems an. `kisten.sh` nahm es für die Protokolle von
  `artefakte`, `auf_zuruf` und `konformitaet`; drei lokale Runden hatten
  dort Protokolle hinterlassen. Jetzt `zwischenordner`, mit Vorlage unter
  `${TMPDIR:-/tmp}`. Geprüft mit der Stufe `konformitaet` (24 Vektoren,
  vier Abdrücke, Protokoll unter `TMPDIR`, kein neuer Ordner im
  Temp-Ordner des Systems).

### v0.69.3 (2026-11-12): Der Podlauf kennt den Höhenlügner

- `podlauf.py --hoehe-uebertreiben <blöcke>`: m05 behauptet nach jedem
  eigenen Block eine erfundene Höhe (`MYL_HOEHE_UEBERTREIBEN`, Knoten mit
  `konsensrollen`). Die Auswertung zählt seine Behauptungen und die Zeilen
  `hoehe_erfunden` bei allen anderen; ein Befund, wenn er behauptet und
  niemand erkennt, oder wenn er nie gebaut hat.
- Erster Lauf (zehn Miner, `--kurz --blocktakt 60 --phasen-ab 5600 --nur
  trennung --hoehe-uebertreiben 200`, 13 Minuten): `Hoehenluegner k6
  (+200): 279 erfundene Hoehen verbreitet, erkannt bei 10 von 10 Knoten`,
  `Fertig: bestanden`.

### v0.69.2 (2026-11-11): Ergebnisse über Hardware bleiben

- **`BENCHMARKS/Inferenz/kreuzhardware.py`** hält je Konformitätslauf
  Fassung, Vektorsatz (SHA-256 über alle Vektordateien), Plattform, Art
  (nativ oder emuliert), Rechenweg und Ergebnis in
  `results/kreuzhardware.jsonl` fest und erzeugt daraus
  `results/kreuzhardware.md`. Bestätigt ist ein Vektorsatz, sobald er auf
  zwei Architekturen voll besteht; steht eine nur emuliert da, sagt das
  Urteil es dazu.
- Aufgenommen: macOS aarch64 (`reference`, `cpu-simd`, `metal`), Linux
  aarch64 im Behälter und Linux x86_64 im Behälter unter Rosetta (je
  `reference` und `cpu-simd`, x86_64 mit AVX2), alle 55/55, Behälter ohne
  Netz auf dem Stand des Tages. Urteil: bestätigt über aarch64 und x86_64,
  x86_64 nur emuliert. ⚠️ Echte x86_64-Hardware bleibt offen.
- Gegenproben in einem Zwischenordner: zwei Ergebniszeilen in einer
  Ausgabe abgewiesen, 54/55 als nicht voll markiert, eine Architektur
  allein nicht bestätigt.
- `myl-testclient` 0.69.2.

### v0.69.1 (2026-11-11): `kisten.sh artefakte` fährt, was sonst nur von Hand lief

- Nach den vier Kisten der Gruppe `artefakt` fährt `artefakte` jetzt den
  vollen Konformitätslauf je Rechenweg (`reference`, `cpu-simd`, unter
  macOS `metal`; verlangt wird das volle Ergebnis, etwa 55/55, ein Weg ohne
  eigenen Pfad auf der Maschine meldet `entfaellt`) und die Mehrknoten- und
  die Chaosprobe der Pipeline (`INTEGER_LLM/tests/integration` und
  `tests/chaos`, mit dem Auslieferungsbau, den die Probendatei verlangt).
  Vorher liefen diese nur von Hand.
- Gefahren: 4 Kisten ohne Absprung, Konformität dreimal 55/55 (Metal mit
  280 Bündelungen auf der GPU), Mehrknoten bitgleich, Chaos bestanden;
  Rückgabe 0 in rund 15 Minuten. Gegenprobe der Auswertung: ein Ergebnis
  54/55 gilt nicht als voll.
- `myl-testclient` 0.69.1.

### v0.69.0 (2026-11-10): Ein Pod aus Klienten

- **Neue Probe `tests/pod_aus_klienten.rs`:** Dreizehn Miner entstehen
  so, wie ein Mensch sie startet, je ein abgeschirmter Klient mit eigenem
  Wallet über `myl wallet wiederherstellen`, `myl wallet waehle` und
  `myl mining start`. Die Probe baut keinen ihrer Knoten selbst; nur der
  Einstieg läuft in ihrem Prozess, damit sie die Kette lesen kann.
- **Der lange Lauf** (gut eine halbe Stunde, die Probekette läuft nach der
  Uhr): Die Kette bildet zwei Pods mit je vier Positionen und zwei
  Reserven, ein Klient bleibt ohne Pod, und die beiden Pods sind
  Zwillinge. Jede Position hält genau einen Shard und führt die Netzlast,
  die die Kette ihr zuteilt. Je Pod rechnet ein Koordinator über die
  Relaisleitung eines Klienten; beide Ergebnisse gleichen Token für Token
  dem, was dieselben Grenzen im Prozess rechnen. Die Bündel gehen über
  dieselbe Leitung in die Kette, ein Klient kauft mit
  `myl wallet credits` Credits aus seinem Wallet, und am Epochenwechsel
  wächst das Wallet jeder Position um mehr als die Probeprägung. `myl
  mining` zeigt dem Klienten den Stand, den die Kette führt.
- **Gegenproben im Lauf:** Reserve und Klient ohne Pod halten keinen
  Shard, führen keine Netzlast und bekommen genau die Probeprägung; ein
  Bündel mit erhöhtem Anspruch scheitert am Aggregat; keine Fristsperre,
  nichts zurückgehalten; nach `myl mining stop` lebt kein Prozess mehr.
- **Der kurze Lauf** aus derselben Datei (unter einer Minute) fährt
  davor: Dieselben dreizehn Klienten starten, melden sich an und hören
  wieder auf. Sein Name steht im Alphabet vor dem langen, damit er zuerst
  fährt, wenn die ganze Datei läuft.
- Gemessen: kurzer Lauf 46,6 s; langer Lauf 1 807 s, Zuwachs der acht
  Positionen 10,053122 bis 10,085605 MYL bei 10 MYL Probeprägung, die
  fünf übrigen genau 10 MYL.
- 📌 **Fund 698, an der Probe:** Ihr erster langer Lauf war rot an zwei
  eigenen Annahmen. Die Kette teilt schon in der Epoche nach der
  Anmeldung zu, nicht eine später. Und ein Shard, dessen Bereich und
  Rolle über den Epochenwechsel gleich bleiben, läuft weiter, ohne dass
  der Knoten einen Start vermerkt; die Probe zählte den Vermerk. Sie
  wartet jetzt auf die erste Epoche mit Pods und misst an dem, was läuft.
  ⚠️ Das Rechnen über einen Shard, der aus der Epoche davor in einen
  anderen Pod mitgeht, fährt sie damit nicht.
- **`.github/ci/kisten.sh lange`:** Proben mit `#[ignore]`, die an der Uhr
  hängen statt am Speicher, stehen in `lange_proben` und fahren nur auf
  Zuruf. Die Wache nimmt eine Datei mit `#[ignore]` an, wenn sie in einer
  der beiden Listen steht; Gegenprobe ohne Eintrag: rot.
- `myl-testclient` 0.69.0.

### v0.68.15 (2026-11-10): Die Frist des Angleichens gilt dem Stillstand (Fund 697)

- 📌 **Fund 697:** Der Netzlauf (`tests/netzlauf.rs`) wurde rot mit „zu
  Beginn von Epoche 2 holten die Knoten nicht auf“, ein Knoten bei 3 585
  von 3 668. Die Protokolle des Laufs zeigen keinen hängenden Knoten: Er
  übernahm bis zuletzt Block um Block. Der Erzeuger baut die 3 600 Blöcke
  bis Epoche 2 in rund 30 s, die fünfzehn Knoten laufen reihum je 25 ms
  und holten in diesem Lauf nach 61 bis 125 s auf; die feste Frist stand
  bei 120 s. Die Probe mass damit ihre eigene Taktung.
- Jetzt läuft die Frist neu an, solange der hinterste Knoten wächst
  (`Stillstandsfrist`); steht er die ganze Frist, ist es ein Befund wie
  zuvor (die Klasse von Fund 618), und beim Fünffachen ist in jedem Fall
  Schluss. Drei Proben der Fristlogik; Gegenproben mit fester Frist, ohne
  Obergrenze und mit immer neu anlaufender Frist: jede rot.
- Der Netzlauf danach sechsmal nacheinander: sechs von sechs grün (320 bis
  500 s). ⚠️ Das belegt nicht, wie oft die alte Frist gerissen wäre; an
  diesem Tag war es einer von zwei Läufen.
- `myl-testclient` 0.68.15.

### v0.68.14 (2026-11-09): Warum eine Paarsitzung leer blieb

- `podlauf.py` meldet bei einer Paarsitzung ohne Antwort Rückgabewert und
  Fehlerausgabe des Klienten; bisher ging beides verloren.

### v0.68.13 (2026-11-08): Der gemeldete Rechenweg

- `selected_backend` nennt `cpu-simd/avx2` oder `cpu-simd/neon` nach dem, was
  auf dieser Maschine rechnet, und `reference` auf einem x86_64 ohne AVX2.

### v0.68.12 (2026-11-08): Die Netze des Klienten

- Probe `netze`: Name und Artefakt je Netz stimmen zwischen Klient und Knoten.

### v0.68.11 (2026-11-08): `podlauf.py --ablage-stuecke`

- Jede Spurablage geht in Stücken von 2 KiB über das Netz; der Bericht zählt,
  wie viele Mitglieder sie zusammengesetzt haben, und ohne eine ist es ein Befund.
- Das Wallet nennt nun Text und Rohform; der Lauf nimmt die Rohform.

### v0.68.10 (2026-11-08): Die Startzeit im Stimmsatz

`podlauf.py` schreibt die Zeile `start` in die Stimmsatzdatei; ohne sie kommt
ein Knoten ohne eigenen Stand seit NODE 0.117.0 nur mit einem Anker hinein. Das
Feld `anker` der Zeile `wechselbeleg` wird unverändert an `--anker` gereicht
und trägt jetzt auch den Slot. Neu `--einsteiger-mit-anker`: Der zustandslose
Einsteiger bekommt `--anker` aus der Zeile `wechselbeleg` des Erzeugers; ein
Befund, wenn er Belege von vor dem Anker anfragt.

### v0.68.9 (2026-11-08): Der Weg zählt, nicht nur das Ziel

- ⚑ **`podlauf.py`, Verstummen:** Der zustandslose Stille muss nach dem
  Neustart einen Abzug übernehmen (Zeile `abzug_uebernommen`), sonst ist es
  ein Befund. 📌 Im ersten `kurz-anker` war er an der Spitze, aber ab
  Genesis; ohne Laststufe gelingt das auch ohne Anker.

### v0.68.8 (2026-11-07): Der Anker von außen im Verstummen

- ⚑ **`podlauf.py`, Verstummen:** Nach der Rückkehr der Finalität nimmt der
  Prüfstand den Anker aus der Zeile `wechselbeleg` eines vollen Knotens
  (eine Epoche nach der Ruhe) und startet den zustandslosen Stillen mit
  `--anker`. Er muss danach in 300 s an der Spitze sein, sonst ein Befund;
  die Dauer steht im Bericht. Vorher war sein Ausbleiben ein erwarteter
  Befund (NODE 0.116.0).

### v0.68.7 (2026-11-07): Das Verstummen zuletzt

- ⚑ **`podlauf.py`: Das Verstummen läuft nach dem Dauerteil.** Während der
  Ruhe schliesst die Kette die Stillen aus, und über diese Lücke trägt kein
  Wechselbeleg; ein Knoten ohne Zustand steigt danach nur über einen Anker
  von außen ein. Davor liefen im Nachtlauf der Einsteiger über ein
  Zertifikat und der späte zustandslose Knoten nach dem Verstummen und
  hätten aus demselben Grund scheitern müssen.
- ⚑ **Der zustandslose Stille ist ein Befund, kein Abbruch:** Die vollen
  Stillen müssen wie bisher in 900 s aufholen; holt der zustandslose in
  300 s nicht auf, steht es im Befund, und der Rest des Laufs wird
  ausgewertet.

### v0.68.6 (2026-11-06): Die Kollusion beider Zwillinge

- ⚑ `podlauf.py --kollusion` (braucht `--zwillinge`, nicht mit
  `--faelscher`): Die 17 Miner ohne Sonderrolle fälschen gleich, aber nur an
  der ersten Position ihres Pods (`MYL_SHARD_FAELSCHEN=erste`, COMPUTE_PIPELINE
  0.60.1). Stehen an beiden Zwillingen eines Paares solche Fälscher vorn, ist
  das Paar einig, und nur das Nachrechnen ab den Tokens findet es. Verlangt
  sind Abweichungen nur gegen sie, Urteile nur gegen sie und mindestens eine
  Abweichung in einer Epoche, in der jede Gruppe einig war.
- Erster Lauf (`kurz-kollusion`, bestanden): In Epoche 2 war das Paar mit
  zwei Fälschern vorn einig, und nur der Checker fand es, beide Ziehungen
  gegen den Fälscher der ersten Position. 📌 In Epoche 4 standen vorn an
  allen Pods Fälscher, und beide Ziehungen waren „gleich“: Die Verschiebung
  um eins verschwand meist schon in der ersten Layer; jetzt 64
  (COMPUTE_PIPELINE 0.60.1).

### v0.68.5 (2026-11-05): Die Suche nach dem Lügner ab dem Beginn der Phase, die Prüfung der Wahl im Bericht

- 📌 `podlauf.py`, Phase `luegner`: Das Fenster für seine Position zählt
  ab dem Beginn der Phase (mindestens bis Epoche 16, sonst acht weitere).
  Im Nachtlauf suchten Fälscher und Paare zuvor zufällig acht Epochen, die
  Phase begann in Epoche 16 und sah nur sie; der Lauf brach nach 4,3 h ab,
  obwohl der Lügner in Epoche 2 und 4 auf Position stand.
- ⚑ Der Bericht des Nachrechnens zählt, wie oft die Wahl der Tokens geprüft
  wurde (`prompt_laenge` aus NODE 0.113.1); ein Nachrechnen ohne sie ist
  ein Befund.

### v0.68.4 (2026-11-05): Die Stillen melden sich neu an

- `--verstummen` zählt danach, wie viele der Stillen sich selbst neu
  angemeldet haben (7.9); fehlt einer, ist das ein Befund.

### v0.68.3 (2026-11-05): Der zustandslose nach einer Trennung

- 📌 Nach einer Trennung müssen die vollen Miner aufholen; der
  zustandslose bekommt die Frist noch einmal, und mit `--real` ist sein
  Ausbleiben ein Befund statt eines Abbruchs (im kurzen Lauf mit 900 s
  Trennung kostete der Abbruch die Phasen danach).

### v0.68.2 (2026-11-05): Wie der volle Einsteiger einstieg, Zeugnisse, Probeverkehr

- Die Zeile des Einsteigers in `podlauf.py` nennt den Weg: Anker über ein
  Zertifikat (Höhe, Zahl der aufgenommenen Wechselbelege) oder ab Genesis.
- 📌 **Zeugnisse gegen Ehrliche** sind ein Befund, wenn die Kette einen
  Ehrlichen sperrt (`fristsperre`) oder wenn mindestens zwei Messende
  denselben in derselben Epoche bezeugen; ein einzelnes Zeugnis steht im
  Bericht. Im kurzen Konsenslauf kamen zwei einzelne vom zustandslosen
  Miner, der bei Gabeln kurz eine andere Sicht auf die Pods hatte; ohne
  Mehrheit sperrt die Kette niemanden.
- 📌 Der Podlauf schickt den Probeverkehr alle fünf Sekunden statt jede
  (`netzlauf_prozesse.Knoten.testverkehr`): Mit 29 Knoten war der Empfang
  von PoI-Bündeln und Challenges je ein Viertel des Protokolls, und der
  Podlauf wertet ihn nicht aus. Die kleinen Netzläufe bleiben bei einer
  Sekunde.

### v0.68.1 (2026-11-05): Der Neustart in der langen Trennung trifft einen vollen Miner

- `--lange-trennung` startet einen vollen, ehrlichen Miner in Asien neu,
  nicht den zustandslosen (der hat keine Rückwege) und keinen Rollenträger.

### v0.68.0 (2026-11-05): Prüfrollen gegen den Konsens, Verstummen, Gabeln in der Auswertung

- `podlauf.py --zurueckhalten <ms>`, `--doppelerzeuger`, `--uhr-versatz
  <ms>` (Knoten mit dem Merkmal `konsensrollen`): je ein Miner mit der
  Rolle. Mit dem Doppelerzeuger sind Doppelbelege verlangt, und nur gegen
  ihn; mit einer Uhr über dem Spielraum der Annahmeregel Blöcke aus der
  Zukunft. Bericht je Rolle.
- `podlauf.py --lange-trennung <s>`: Nordamerika und Asien so lange
  getrennt (beide Seiten mit der Hälfte der Slots, keine rechtfertigt), mit
  einem Neustart in Asien mitten darin; die unterlegene Seite muss tiefer
  zurück als die 600 Blöcke ihrer Rückwege.
- `podlauf.py --verstummen`: gut vier Zehntel der Miner (keiner der
  Validatoren von aussen) werden beendet; verlangt ist, dass die Finalität
  von selbst zurückkehrt, danach holen die Stillen auf.
- 📌 Die Auswertung der Zeugen beim zustandslosen Miner zählt Blöcke, die
  nicht anschliessen, nicht mehr als Zeugen, die nicht trugen: Seit Zweige
  entstehen, kommen solche von jedem Zweig (140 im kurzen Lauf, alle
  „schließt nicht an“).

### v0.67.1 (2026-11-04): Die Teilnehmer für die Latenz-Atteste

- Jeder Knoten eines Netzlaufs bekommt die Namen aller Knoten als
  `--teilnehmer` (`netzlauf_prozesse.Knoten.teilnehmer`, im Podlauf dazu
  die zwei späteren Einsteiger). Ohne sie verwirft ein Knoten jedes
  Latenz-Attest des Probeverkehrs mit Absicht und schreibt das ins
  Protokoll; im langen Lauf war das ein Viertel davon, und die Prüfung der
  Unterschrift (A10) lief nie.
- `podlauf.py --phasen-ab <höhe>`: Last, Trennung und Einsteiger erst ab
  dieser Höhe, damit ein kurzer Lauf sie trifft, wenn alle Miner erzeugen
  (Laststufen mit vielen Erzeugern brachten im langen Lauf Gabelungen).

### v0.67.0 (2026-11-04): Der Blocktakt ist die Slotlänge, für jeden Knoten

- ⚑ **`--blocktakt` geht an jeden Knoten** (`netzlauf_prozesse.py`), nicht
  nur an den Erzeuger: Seit dem Erzeugerplan ist er die Länge eines Slots,
  und ein Knoten mit einer anderen hielte fremde Blöcke für künftig.
- ⚑ **`podlauf.py`**: Vorgabe 500 ms wie das Probenetz; die Fristen rechnen
  mit dem doppelten Slot je Block, denn der Slot eines zustandslosen oder
  fehlenden Mitglieds bleibt leer.
- ⚑ **Einig am gerechtfertigten Prüfpunkt**: Die Miner bauen weiter, wenn
  der Erzeuger aus der Genesis steht, und die Höhe kommt nie zur Ruhe.
  `podlauf.py` vergleicht am Ende den Block am höchsten gerechtfertigten
  Prüfpunkt, den alle Miner kennen (aus `gerechtfertigt` und
  `gerechtfertigt_block` der Aufnahme); er bindet über die Zustandswurzel
  den ganzen Zustand bis dorthin. Zustandslose müssen der Spitze folgen.
- **`probenetz.py`** ohne eigenen Takt: Ein Miner von aussen rechnet mit
  der Slotlänge des Netzes.
- `stack.rs` mit dem neuen Feld `slot` im Blockkopf.

### v0.66.9 (2026-11-04): `podlauf.py` zählt die Saat und kennt den falschen Austeiler

- ⚑ **Die Saat wird während des Laufs gesammelt**, je Knoten und Epoche
  `β` und je Epoche der Saatschlüssel: Die Protokolle drehen sich, und am
  Ende fehlten die frühen Epochen. Verlangt ist `β` je Epoche einig auf
  allen Knoten; der Bericht nennt den Satz je Epoche (Sitze, Schwelle,
  ausgeteilt, qualifiziert) und Epochen mit Schlüssel, aber ohne `β`.
- ⚑ **`--falscher-austeiler`**: `m02` teilt bei der Saat einem fremden Sitz
  einen falschen Wert aus (`MYL_SAAT_FALSCH=1`, Knoten mit dem Merkmal
  `falscher_austeiler`); in ungeraden Epochen legt er auf die Beschwerde
  hin nicht offen. Verlangt sind beide Wege: eine ungerade Epoche, in der
  er herausfiel, eine gerade, in der er offenlegte und blieb.
- ⚑ **Der zustandslose Einsteiger meldet seine Wechselbelege** (wie viele,
  bis zu welcher Epoche, Ablehnungen mit Grund), und mit
  `--einsteiger-ab <Höhe>` startet er im kurzen Lauf erst dort, damit sein
  Anker in einer Epoche liegt, die der Satz aus dem Zustand trägt. Dann ist
  ein leichter Abzug ohne Wechselbelege ein Befund.
- ⚑ **Die Trennung zählt die Stimmenden, nicht vier Validatoren**: Seit der
  Satz aus dem Zustand die Finalität trägt, stimmt, wer in der letzten
  Epoche gestimmt hat. Verlangt sind Prüfpunkte, wenn mindestens drei
  Viertel beim Erzeuger liegen, und keine, wenn es höchstens die Hälfte
  ist. Der Bericht nennt, wie viele Knoten gestimmt und wie viele Stimmen
  nachgetragen haben.

### v0.66.8 (2026-11-03): Verloren je Nummer, Abschlüsse im erhaltenen Protokoll

- 📌 **Der Lastgeber zählt Verlorenes je Nummer, nicht je Sendung.** Im
  Nachtlauf `nacht-ablage` meldete die Stufe 1600/s 310 „verlorene“
  Transaktionen, und der Nachlauf lief bis zur Frist. Über der Aufnahme der
  Kette (rund 830 je Sekunde) setzt ein Absender seine Nummer auf den Zustand
  zurück und schickt Nummern, die schon im Mempool liegen, ein zweites Mal;
  jede zählte als gesendet, verbraucht wird jede Nummer nur einmal. Jetzt
  fehlt, was ein Absender bis zu seiner höchsten angenommenen Nummer nicht
  verbraucht hat. In den Block kommen ohnehin nur verbrauchte Transaktionen.
  📌 Im Beleglauf `kurz-last` (Stufe 1600/s, mangels Guthaben gedeckelt)
  blieben trotzdem 412 Nummern offen: Absender standen an einer Nummer, die
  sie nicht mehr bezahlen konnten. Die zählen jetzt für sich
  (`ohne_guthaben`), und damit ist jeder übrige Verlust ein Befund, auch in
  einer gedeckelten Stufe.
- 📌 **Der Abschluss der Prüfaufträge wird nur verlangt, wo das Protokoll
  des Erzeugers ihn noch halten kann.** Neun Abschlüsse aus Epoche 40
  fehlten, weil sein ältestes erhaltenes Protokoll erst danach begann; die
  Miner hielten ihre Nachrechnung noch. Gegen die Daten des Laufs
  nachgespielt: 130 Nachrechnungen, keine ohne Abschluss.
- ⚑ **Ein verfallener Streitfall ist ein Befund.** Bisher stand er nur in der
  Zeile der Schiedsrunde, und acht davon blieben ohne Befund.

### v0.66.7 (2026-11-02): Die Tür-Phase wartet auf die letzte Frage-Epoche

- 📌 `kurz-schied` (Takt 120, mit Fälscher) brach ab: „kein Miner bekam eine
  Auszahlung“. Der Fälscher sass in den ersten Frage-Epochen; die letzte ohne
  ihn wird erst am Wechsel danach gezählt und ausgezahlt, und die Prüfung sah
  nur einmal nach 5 s nach. Jetzt sieht sie wiederholt nach, bis zum Wechsel
  nach der letzten Frage-Epoche (höchstens zwei Epochen und eine Minute).

### v0.66.6 (2026-10-31): Der Lügner schaltet seine Selbstprobe ab

- `podlauf.py` startet die Rolle `luegner` mit `--selbstprobe-aus` (NODE
  0.99.4): Mit der Selbstprobe sagte er nach der ersten Epoche ehrlich zu,
  und in beiden Nachtläufen gab es bei seiner zweiten Position nichts mehr zu
  fangen.

### v0.66.5 (2026-10-31): `podlauf.py`, vier Fehler der Auswertung

Aus dem Nachtlauf `nacht-ablage` (2026-10-30): Vier der fünf Befunde waren
Fehler der Auswertung, nicht des Netzes (der fünfte ist Fund 664).

- **Paare:** Die erste Runde las den Ortsdienst nach festen 5 s; der
  Asia-Pod rechnete 7 bis 11 s und stand noch nicht darin. Jetzt bis alle
  vier Pods rechneten, höchstens 30 s.
- **Ohne Namen ist nicht ehrlich:** Abweichungen ohne Beschuldigten zählen
  nicht mehr als „beschuldigt Ehrliche“, sondern als eigener Befund.
- **Zusage des zustandslosen Miners** und **gestartete Zeugenhalter:** Die
  Startzeilen fallen in langen Läufen der Rotation der Protokolle zum Opfer.
  Wer bezahlt wurde, hat zugesagt; Zeugen hält, wer Stücke im Speicher oder
  auf der Platte hat.

### v0.66.4 (2026-10-30): `podlauf.py`, Zeugen auf der Platte

- Die Zeile zum Erzeuger nennt die Blöcke und Bytes der Zeugen auf der
  Platte; misslang ein Ablegen, ist das ein Befund.

### v0.66.3 (2026-10-30): `podlauf.py` sieht die Abzugsschleife

- 📌 Im langen Lauf `nacht-bereit` sprang der zustandslose Miner eine
  Stunde lang alle 30 s per leichtem Abzug und prüfte keinen Block, ohne
  dass der Bericht es zeigte. Jetzt nennt er je zustandslosem Knoten die
  Neuverankerungen, die Blöcke mit Zeugen danach und die Zeugengrösse
  (Median, höchstens); folgte einer nach der letzten Neuverankerung keinem
  Block mit Zeugen, ist das ein Befund.

### v0.66.2 (2026-10-30): `podlauf.py`, Zeugen bei vollen Minern

- Mit `--zustandslos` halten m01, m04 und m10 Zeugen bereit
  (`--zeugen-bereithalten`). Verlangt ist, dass sie gestartet sind und kein
  Zeuge eines vollen Miners beim zustandslosen fehlschlägt; der Bericht
  nennt die direkt gelieferten tragenden Stücke und ihre Gegenstellen.
- Der Speichervergleich des zustandslosen Miners nennt den anonymen
  Speicher, nicht RSS: Im Kurzlauf waren von 783 MB RSS 751 MB das gemappte
  Modell (er rechnete nach), anonym 50 MB gegen im Mittel 24 MB.

### v0.66.1 (2026-10-30): `podlauf.py --baum-auf-platte`

- Der Erzeuger und acht Miner lagern den Zustandsbaum aus; verlangt ist
  dieselbe Wurzel wie bei allen anderen (die Schlussprüfung) und belegte
  Seiten. Der Bericht nennt je Knoten die Knoten im Speicher und die
  ausgelagerten Bytes, dazu die höchste Zahl vorgemerkter Auszahlungen.
- `KnotenKonfig` hat das Feld `baum_auf_platte`.

### v0.66.0 (2026-10-29): `podlauf.py --zustandslos`

- **Ein zustandsloser Miner** (m08, ohne Sonderrolle) von Anfang an:
  verlangt sind Blöcke mit Zeugen, eine Zusage und Lohn wie bei den anderen
  (`auszahlung_guthaben` beziehungsweise `konto_guthaben`); der Bericht nennt
  dazu Konten im Zustand und Speicher gegen die vollen Miner.
- **Ein später zustandsloser Knoten ohne Miner-Rolle** (Phase
  `zustandslos`; kurz nach zwei Prüfpunkten, lang in Epoche 22 des
  Dauerteils): mit `--real` über einen leichten Abzug an einem Prüfpunkt,
  verankert über ein Zertifikat gegen den Stimmsatz; verlangt sind die
  Spitze und dieselbe Wurzel.
- Der Erzeuger darf keinen Block ohne Zeugen bauen (`zeugenlos` aus
  `groessen`).

### v0.65.2 (2026-10-29): Das Feld `zustandslos`

- `KnotenKonfig` hat das Feld `zustandslos` (NODE 0.92.0); die Testknoten
  setzen es auf `false`.
- 299 Tests; im vollen Lauf fielen `pod_ueber_knoten` und einmal
  `netzlauf` unter Last aus, beide liefen allein grün (dreimal
  beziehungsweise in der zweiten Runde).

### v0.65.1 (2026-10-29): Gedeckelt heisst unter 90 %

- **`podlauf.py`**: Eine Laststufe gilt erst als gedeckelt, wenn die
  Ausstattung unter 90 % des Ziels liegt; in `durchsatz4` galten 99,8 % als
  gedeckelt und verdeckten 97 verlorene Transaktionen.

### v0.65.0 (2026-10-29): Der Lügner macht eine Gruppe unvollständig

- **`podlauf.py`**: „kein Zwillingspaar war einig“ ist kein Befund, wenn
  in jeder Epoche mit Fragen der Fälscher **oder der Lügner** auf Position
  stand (der Pod des Lügners unterschreibt sein Bündel nicht). Mit 13
  Minern gibt es ein Paar je Epoche; in `gezielt17` bis `gezielt23` war der
  Befund jedes Mal diese Aufstellung.

### v0.64.0 (2026-10-29): Der Lastgeber bündelt und misst den Nachlauf

- ⚑ **`lastgeber` schickt gebündelt** (NODE 0.85.0): je Faden alle 50 ms
  ein Stapel bis 512. Danach wartet er, bis alles Angenommene in Blöcken
  steht (höchstens 60 s), und meldet `nachlauf_ms` und `verloren`
  (angenommen, aber nie in einem Block).
- **`podlauf.py`**: `verloren` über null ist ein Befund, ausser die Stufe
  war mangels Guthaben gedeckelt (dann scheitern Transaktionen erst beim
  Anwenden).
- **Die Ausstattung wartet einmal auf den Wechsel**, wenn das Guthaben über
  der Reserve nicht reicht: Er füllt die Probekonten auf (Fund 675). Im
  ersten Durchsatzlauf waren die Stufen ab 2000/s gedeckelt und verloren
  387 und 418 Transaktionen beim Anwenden; mit dem Warten keine.
- **Gemessen am 2026-10-29** (14 Knoten auf einem Rechner, `durchsatz2`):
  1000/s gehalten, 2000/s und 3000/s bei rund 1750/s, alles Angenommene in
  Blöcken (zusammen rund 67 700), Nachlauf unter 0,1 s, höchstens 199
  Transaktionen je Block (Grenze rund 1000); die CPU des Behälters bei 10
  bis 11 von 15 Kernen.

### v0.63.0 (2026-10-29): Einsatz im Podlauf, Rückbuchung im Bericht

- **`podlauf.py`**: Jeder Miner startet mit `--einsatz` 0,5 MYL (NODE
  0.84.0); die Zeile „Schiedsrunde“ nennt Rückbuchungen und wie viele
  Miner Einsatz hinterlegt haben. Vor dem Ende wird auf die Rückbuchung an
  den ehrlichen Zwilling gewartet, wenn ein Pod überführt ist.

### v0.62.1 (2026-10-29): Ein eingereichtes Bündel genügt

- 📌 `podlauf.py` nahm die letzte Meldung des Ortsdienstes mit „Bündel“ als
  Ergebnis; mit Zwillingen war das die Fehlermeldung des Pods mit dem
  Lügner, obwohl das andere Bündel eingereicht war (`gezielt20` brach so
  ab). Jetzt zählt ein eingereichtes.

### v0.62.0 (2026-10-29): Differenzen im Bericht

- **`podlauf.py`**: Die Zeile „Pruefauftraege“ zählt gemeldete
  Differenzen (NODE 0.83.0). Gewartet wird vor dem Ende auf den Abschluss
  **jeder** nachgerechneten Ziehung (vorher nur auf den ersten; in
  `gezielt18` fiel so ein Streitfall aus dem Bericht).

### v0.61.0 (2026-10-29): Grössen und Selbstproben im Bericht

- **`podlauf.py`**: „Groessen“ (beim ersten Miner, was sich von der ersten
  zur letzten Epoche änderte) und „Selbstproben“ (wie viele, mit Warnung,
  mit verlangsamter Zusage); NODE 0.82.0.

### v0.60.0 (2026-10-29): Der Podlauf berichtet die Schiedsrunde

- **`podlauf.py`, Zeile „Schiedsrunde“** (NODE 0.81.0): Stimmen, Urteile
  nach Ausgang und Beschuldigtem, Buchung. Befund, wenn ein Ehrlicher
  geschlachtet wurde oder eine Anfechtung verlor.
- 📌 Abgeschlossen wird eine halbe Epoche nach der Ziehung; der erste Lauf
  damit endete 20 s nach dem Aufdecken und vor dem Abschluss. Gewartet wird
  jetzt **vor** dem Beenden der Knoten (im ersten Versuch stand das Warten
  dahinter und meldete „k0 endete mit 0“): auf den Abschluss der Aufträge
  und, bei einer Abweichung, auf die Entscheidung des Streitfalls.

### v0.59.0 (2026-10-29): Der Podlauf zählt die Prüfaufträge

- **`podlauf.py`, Zeile „Pruefauftraege“** (NODE 0.80.0): festgelegt,
  aufgedeckt, abgeschlossen nach Ausgang, mit Abweichung. Befund, wenn
  nachgerechnet wurde und kein Auftrag einig abschloss.

### v0.58.0 (2026-10-29): Der Podlauf prüft das Nachrechnen

- **`podlauf.py`, Bericht „Nachrechnen“** (NODE 0.79.0): Befund, wenn
  Checker zugeteilt wurden und keiner nachgerechnet hat, bei Fehlern beim
  Nachrechnen, bei abgewiesenen Verläufen und bei jeder Beschuldigung eines
  ehrlichen Miners (der Fälscher darf beschuldigt werden). Ebenso, wenn gezogen
  wurde und kein Checker zugeteilt ist: Der erste Lauf mit Nachrechnen hiess
  so trotz null Zuteilungen bestanden.
- 📌 **Fund 676: Die Übernahme durch die Reserve wurde mit `--paare` nicht
  geprüft.** Jede Sitzung gehört einem Paar; im Nachtlauf vom 2026-10-29
  fragte der Agent Pod 2 und 3, der Verweigerer stand in Pod 1, und es gab
  nichts zu übernehmen (später im selben Lauf übernahm die Reserve
  mehrfach). Jetzt fragen in der Epoche der Übernahme alle Sitzungen
  zugleich.
- 📌 **Fund 677, der Anteil des Prüfstands:** `zeilen()` las bei jedem
  Aufruf jede Protokolldatei ganz, je Epoche rund 3 GB bei 30 Knoten, im
  selben Behälter wie die gemessenen Shards; mit den Protokollen wuchs die
  Last über die Nacht. Jetzt merkt es sich je Datei und Art, wie weit es
  gelesen hat, und liest nur das Neue bis zur letzten ganzen Zeile (neu
  begonnene und verschwundene Dateien eingeschlossen).

### v0.57.1 (2026-10-28): Der Nachtlauf bricht am Einsteiger nicht mehr ab

- 📌 **Fund 675** (NODE 0.78.0): Der Lastgeber hält je Probekonto nur noch
  4 statt 6 MYL zurück, denn der Epochenwechsel füllt ein Konto unter der
  Hälfte wieder auf; die Reserve muss nur bis dahin eine Zapfung des
  Probehahns tragen.
- **`podlauf.py`**: Eine Laststufe ohne Ausstattung ist ein Befund (sie
  misst nichts), und ein Einsteiger, der nicht ankommt, ist mit `--real`
  ein Befund statt eines Abbruchs, samt der Zahl leerer Zapfungen. So
  behält ein Nachtlauf seinen Schlussbericht.

### v0.57.0 (2026-10-28): Der Podlauf mit Zwillingen

- **`podlauf.py --zwillinge`**: drei Miner mehr (m11 Nordamerika, m12
  Asien, m13 Europa), also dreizehn und damit zwei Pods. 📌 Mit zwölf genau
  fiel der zweite Pod weg, sobald einer gesperrt war (erster kurzer Lauf:
  „0 Paare einig, 0 uneinig“, nur Pod 0), denn Zonen unter sechs Minern
  teilen sich ein Sammelcluster, und die Tür fragte gerade in den
  Sperrepochen des Verweigerers. Die Tür-Phase nennt mit `--zwillinge` die
  Pods je Frage. Der Ortsdienst rechnet jeden
  Auftrag über beide (NODE 0.77.0, COMPUTE_PIPELINE 0.54.0). Der Bericht
  nennt einige und uneinige Paare und den letzten Credit-Preis aus der
  Zeile `aufnahme` des Erzeugers; ein Befund, wenn kein Paar einig war (dann
  hätte Stufe 1 nichts vergütet). Das ist zugleich der Beleg der
  Verdrahtung im Podwerk.
- **Übernahme im Lauf** (mit `--verweigerer`): Nach der Tür wartet der Lauf
  auf eine Epoche, in der der Verweigerer auf Position steht, fragt dort
  zweimal und verlangt, dass eine Reserve seine Position übernimmt
  (`position_uebernommen`) und die zweite Frage beantwortet wird; ein
  Befund sonst.
- **Spuren im Bericht**: Antworten mit Spur (`spuranfrage_eingegangen` mit
  `antwort = spur`) und die Ergebnisse des Erzeugers (`spur_geprueft`). Ein
  Befund, wenn Anfragen ankamen und keine Lieferung trug, oder wenn eine
  Lieferung mit einem Fehler zurückkam.
- **`podlauf.py --faelscher`** (braucht `--zwillinge` und einen Shard mit
  dem Merkmal `faelscher`, COMPUTE_PIPELINE 0.54.0): m07 rechnet falsch,
  aber in sich stimmig. Der Bericht nennt je Epoche, in der er auf Position
  stand und Arbeit war, den Zuwachs einiger und uneiniger Paare (am Wechsel
  gezählt, also aus dem Stand am Ende der Folgeepoche). Befund, wenn keine
  dieser Epochen uneinig war, oder wenn eine einig vergütet wurde. Die
  Tür-Phase sucht dafür eine Epoche mit ihm auf Position, fragt dort und
  wartet auf die Zählung am nächsten Wechsel; Befund, wenn diese Frage
  nicht als Arbeit zählt. 📌 Ohne das hing die Prüfung am Zufall der
  Zuteilung (erster gezielter Lauf: nur in der letzten Epoche auf
  Position, gezählt erst nach dem Ende). Steht er in jeder Epoche einer
  Frage auf Position, ist keine Auszahlung richtig; die Prüfung der
  Auszahlung verlangt dann keine (📌 zweiter gezielter Lauf: Abbruch mit
  „kein Miner bekam eine Auszahlung“, obwohl Stufe 1 richtig griff). Die
  Kommentare zur Übernahme durch die Reserve sind nachgezogen (sie
  übernimmt jetzt).
- **`podlauf.py --nur <phasen>`**: nur diese Phasen (`tor`, `luegner`,
  `stoerung`, `last`, `trennung`, `einsteiger`, `dauer`, mit Komma), für
  kurze Läufe, die gezielt das Geänderte prüfen; ohne Angabe alle wie
  bisher. Die Auswertung am Ende läuft immer; der Befund „kein Paar einig“
  nur, wenn eine Phase mit Fragen lief. Eine unbekannte Phase bricht mit
  einer Meldung ab.
- **Die Anlaufregel im Bericht**: Die Zeile der Zwillinge nennt Gruppen
  und die zurückgehaltenen Gutschriften. Ohne `--zwillinge` (ein Pod
  allein) ist ein Befund, wenn nach Fragen nichts zurückgehalten ist. Die
  Auszahlungsprüfung verlangt keine Zahlung, wenn keine Gruppe einig war
  und der Fälscher in jeder Frage-Epoche saß oder ein Pod allein rechnete.
- **`podlauf.py --paare`** (braucht `--zwillinge`): fünfzehn Miner mehr
  (Europa 14, Nordamerika 7, Asien 7), also vier Pods und zwei
  Zwillingspaare. Sechs weitere Sitzungen fragen in einer Epoche zugleich;
  der Bericht nennt Antworten, Wanduhrzeit gegen die Summe der einzelnen
  und welche Pods gerechnet haben. Befund, wenn eine Sitzung ohne Antwort
  bleibt oder nicht beide Paare rechneten. Im Dauerteil (langer Lauf) fragen sie
  alle fünf Epochen wieder zugleich (Budget je Sitzung 1 000 Credits); der
  Bericht zählt Runden, Runden mit beiden Paaren und Antworten. Befund,
  wenn weniger als drei Viertel der Fragen beantwortet wurden oder in
  weniger als der Hälfte der Runden beide Paare rechneten.
- `pod_ueber_knoten` folgt der Anlaufregel: ein Pod allein bekommt in der
  Epoche nur die Probeprägung, die Positionen eine zurückgehaltene
  Gutschrift, die Reserve keine.
- **Zeugnisse gegen Ehrliche sind ein Befund** (vorher nur berichtet; 📌
  so blieb Fund 674 im ersten Lauf mit vier Pods ohne Befund), dazu die
  Zahl der nicht erreichten Zeitproben. **Die Prüfung des Fälschers fragt,
  ob sein Pod gerechnet hat** (Zeile des Ortsdienstes je Pod und Epoche),
  nicht nur, ob er auf Position stand: Mit mehreren Paaren rechnet nicht
  jedes in jeder Epoche (📌 zweiter Lauf mit `--paare`: Befund „nicht
  aufgefallen“, weil die Frage das andere Paar traf). Mit `--paare` fragt
  in seiner Epoche jede Sitzung zugleich.
- `gesamtlauf` baut das Bündel mit dem neuen Feld.
- `myl-testclient` 0.57.0. 299 grün, Clippy sauber.

### v0.56.0 (2026-10-28): Der Podlauf berichtet die Messplanung der Zeitprobe

- `podlauf.py` berichtet am Ende (mit `--real`): wie viele Messungen je
  Epoche gestellt wurden (kleinste, Median, grösste), wie sie endeten
  (beantwortet, an der Grenze, verweigert), wie viele Abweisungen es gab
  und wie viele Messungen verfielen oder verloren gingen; wer den Lügner in
  welcher Epoche mit welchem Urteil gemessen hat und wie oft er abwies; wie
  viele Zeugnisse gegen Ehrliche entstanden, davon nach Verweigerung. Das
  ist die Diagnose zu den Funden 664 und 667 (reicht die Zeit einer Epoche
  für eine Mehrheit von Zeugnissen) und die Gegenprobe zu Fund 660 im
  Netz (ehrliches Gedränge ergibt keine Zeugnisse). Liest die
  Protokollzeilen von NODE 0.76.0.
- 📌 **Fund 671 behoben: Die Ausstattung des Lastgebers vor der zweiten
  Stufe sandte 600 s lang nichts** (kurzer Podlauf vom 2026-10-28, Befund
  „14 Absender nach 600 s noch ohne Ausstattung“; über die Relaisleitung
  kam in dieser Zeit keine Transaktion an). Zwei Annahmen trugen nicht
  mehr: Die Quellen waren die Probekonten 6 bis 11, „weil der Probehahn nur
  0 bis 5 nimmt“; er nimmt aus allen zwölf, und der Testverkehr der Knoten
  läuft über einige davon. Und ein Burn kostet seit den Gebühreneinheiten
  (CONSENSUS 0.59.0) am Boden rund 1 200 statt rund 200 Kleinstbeträge,
  die Ausstattung rechnete mit 250. Jetzt wählt `lastgeber` die Quellen je
  Runde aus allen Probekonten nach Guthaben, rechnet Bedarf und Gebühr nach
  Einheiten (`kosten_je_burn`), deckelt die Ausstattung auf drei Viertel
  des Vorrats und meldet das als Berichtszeile, und schreibt je Runde den
  Stand jeder Quelle samt der ersten Abweisung der Leitung auf die
  Fehlerausgabe (`senden` liefert die Antwort statt eines Wahrheitswerts).
  Nachgestellt gegen einen Erzeuger mit Relaisleitung und Testverkehr auf
  dem Mac: dreimal ausgestattet, 200, 400 und 800 je Sekunde ganz
  aufgenommen. ⚠️ Eine Stufe von 1 600 je Sekunde über 60 s kostet rund
  115 MYL, die zwölf Probekonten tragen 120; lange Läufe fahren deshalb
  kürzere Stufen.
- 📌 **Fund 672 (Lastgeberteil): Die Deckelung räumte die Probekonten ab.**
  Drei Viertel des jeweiligen Rests je Stufe liessen vor 400/s noch
  20,8 MYL, vor 1 600/s noch 1,3; zuerst gingen die drei Konten, die der
  Testverkehr der Knoten nicht leert, und danach fand der Probehahn keines
  mehr (kurzer Podlauf vom 2026-10-28, der Einsteiger meldete sich nicht
  an). Jetzt bleibt auf jedem Probekonto eine Reserve von 6 MYL
  (`RESERVE_JE_KONTO`, zwei Zapfungen des Probehahns samt Polster),
  ausgegeben wird nur, was darüber liegt; gedeckelt wird einmal je Stufe,
  danach wird gemessen (ein Deckel, der je Runde neu aus dem schrumpfenden
  Rest kam, senkte das Ziel immer weiter und brach nach 600 s ab).
- **`podlauf.py --verweigerer`**: Ein Miner (m04) führt `/bin/false` als
  Shard. Steht er auf Position, beantwortet sein Knoten jede Zeitprobe mit
  `Nichts`; das muss nach einer langen Folge wie eine Überschreitung zählen
  (NODE 0.76.0, Fund 660). Der Bericht nennt seine Positionen und Sperren
  und die Zahl der Messungen, die als verweigert endeten; ein Befund, wenn
  er nach einer gehaltenen Position nie gesperrt wird. Er zählt nicht zu
  den Ehrlichen, und `in_epoche` verlangt dann drei statt vier laufende
  Shards. Ein Angriffsschalter im Knoten ist dafür nicht nötig. Die
  Diagnose führt ihn getrennt („Gegen den Verweigerer“: Messungen,
  Zeugnisse, Epochen mit Zeugnis) und zählt ihn nicht mehr unter den
  Zeugnissen gegen Ehrliche. Im kurzen Lauf vom 2026-10-28: Zeugnisse in
  sieben von acht Positionsepochen, eine Mehrheit rechtzeitig nur einmal
  (gesperrt für Epoche 14); die Zeit einer Epoche von 108 s reicht für zwei
  Abweisungsfolgen selten.
  Steht er auf Position, rechnet der Pod nicht, weil die Reserve noch nicht
  übernimmt (offen); ein kurzer Lauf brach daran ab („die Tür antwortete
  nicht“, der Verweigerer stand in den Epochen 1 und 2 auf Position). Jetzt
  wartet die Phase der Tür in solchen Epochen bis zu sechs Epochen, und im
  Dauerteil zählen Fragen in seinen Positionsepochen getrennt (eigene
  Berichtszeile), nicht gegen die Hälfte, die die Tür beantworten muss.
- `myl-testclient` 0.56.0. 299 grün, Clippy sauber.

### v0.55.2 (2026-10-28): Proben nach Gebühreneinheiten

- `gesamtlauf` rechnet die Gebühr wie die Kette nach Einheiten
  (CONSENSUS 0.59.0).
- `myl-testclient` 0.55.2. 299 grün, Clippy sauber.

### v0.55.1 (2026-10-28): Nach dem Nachtlauf

Der lange Podlauf mit `--tor --real` (225 Epochen, 4,4 h Dauerteil): 11
Miner auf einer Wurzel bei Höhe 437 492; 210 von 219 Fragen über die Tür
beantwortet, Median 9 s; 906 Prüfpunktzertifikate, vier Validatoren; alle
Trennungen wie erwartet (Asien mit Prüfpunkten, Atlantik ohne Mehrheit
ohne), aufgeholt in 7 bis 29 s; Einsteiger nach 135 s an der Spitze;
Hinterlegung der abgelaufenen Sitzung nach der Nachfrist zurück; Stichprobe
443 Anfragen angekommen; Kettendatei rund 0,54 MB je Epoche. Befunde: Fund
664 und Sperren nach Trennungen (Fund 667).

- 📌 **Fund 667 im Prüfkriterium:** Eine Fristsperre in der Epoche nach einer
  Trennung ist erwartet. Wer die Mehrheit seines Pods über zwei Fenster
  nicht erreicht, verpasst eine Epoche (ohne Einsatz zu verlieren); mit
  108 s je Epoche deckt eine Trennung von 60 s beide Fenster. `podlauf.py`
  vermerkt die Epochen der Trennungen und meldet solche Sperren im Bericht.
- 📌 **Der Lastgeber holt Nummern neu**: bei einer Abweisung, und je Runde
  einen Absender, der mehr als 48 vor dem Zustand liegt. Vorher zählte er
  über eine verfallene Transaktion hinweg, und alle späteren des Absenders
  hingen.
- 📌 **Und er füllt vor jeder Stufe nach**, nach deren Bedarf (Burns je
  Absender mal 250 Kleinstbeträge), Grundausstattung 0,1 MYL. Mit 0,05 MYL
  ohne Nachfüllen waren die hundert Absender nach rund 29 000 Burns leer, in
  der Nacht nach der Stufe 400/s; was danach kam, wartete ungedeckt und
  verfiel. Beides zusammen war der Einbruch auf 5/s, nicht das Netz.
- `podlauf.py --laststufen <raten> --lastdauer <s>`: Laststufen statt der
  Vorgabe.
- `tests/bezahlen.rs`: Eine gültig unterschriebene Transaktion mit
  verbrauchter Nummer wird von der Relaisleitung abgewiesen (NODE 0.74.0).
- 299 Tests grün, Clippy sauber.

### v0.55.0 (2026-10-27): Podlauf näher an echten Bedingungen; Lastgeber

- ⚑ **`podlauf.py --real`**: Knoten in drei Zonen (Europa, Nordamerika,
  Asien) mit Rundlauf je Paar (20 bis 200 ms zwischen den Zonen), eigener
  Zugangsleitung (1 bis 12 ms), Bandbreite nach oben (1 Gbit/s im
  Rechenzentrum, 20 bis 100 Mbit/s zu Hause) und Verlust in Schüben; bis
  dahin trug jeder Knoten eine Laufzeit für allen Verkehr, und zwei Knoten
  sahen einander mit 200 bis 800 ms. Die Zone geht als `--zone` in die
  Anmeldung, die Pods bilden sich danach.
- Vier Validatoren (Erzeuger und je ein Miner je Zone) aus Zeilen von
  `--stimmsatzzeile`; Prüfpunkte werden über das Netz gestimmt.
- Trennungen: Asien allein, dann Europa gegen den Rest (je 60 s, im
  Dauerteil alle 30 Epochen); gemessen bestätigte Höhe während der Trennung,
  Aufholen und der nächste Prüfpunkt. Mit drei Stimmen beim Erzeuger muss
  ein Prüfpunkt entstehen, mit zweien darf keiner.
- Ein später Einsteiger in Asien (holt auf, Probehahn, Anmeldung, Zusage).
- Mit `--tor`: Überweisung aus der Wallet an ein neues Konto (Betrag,
  Gebühr, Aufschlag geprüft) und eine kurze Sitzung, deren Hinterlegung
  nach der Nachfrist zurückkommen muss.
- Befunde werden gesammelt und am Ende gemeldet; Platz der Kettendatei und
  der Protokolle je 25 Epochen.
- ⚑ **`examples/lastgeber.rs`** (nicht ausgeliefert): Absender aus den
  Probekonten 6 bis 11 ausstatten, dann Burns über die Relaisleitung in
  Stufen steigender Rate; je Stufe gesendet, aufgenommen, höchster
  Grundpreis; danach, wann der Preis wieder am Boden ist.
  `podlauf.py --lastgeber <programm>` fährt ihn mit `--tor --real`.
- ⚠️ **Fund 664, offen:** Mit 108 s je Epoche wird ein Lügner nicht
  gemeldet. Ab einem Viertel der Epoche, mit zwei Überschreitungen im
  Abstand eines Achtels und einer Probe von über 2 s schafft kaum ein
  Messender ein Zeugnis, drei zugleich nicht (Positionen in fünf Epochen,
  zwei Zeugnisse, keine Meldung). Mit `--real` ein gesammelter Befund statt
  Abbruch. Im Skript behoben: Die Epoche des Lügners war falsch beschriftet,
  wenn schon eine spätere lief, und die Sperre bekam nur drei Epochen (jetzt
  zwölf, im kurzen Lauf mit `--real` vier).
- `tests/netzlauf.rs`: Die Anmeldung wartet auf die Zusagen mit Frist statt
  dreissig fester Runden; seit den Gebühren versorgt sich jeder Miner zuerst
  über den Probehahn.
- Kurzer Lauf: durchgelaufen, einziger Befund Fund 664. Vier Validatoren mit 180, 180, 175 und 161 Stimmen, 173 Zertifikate; Überweisung auf die Einheit (1 MYL, 0,01 MYL Aufschlag, 201 Gebühr wie in der Vorschau); 0,2 MYL für zwei Sitzungen hinterlegt; Antworten über die Tür in 3,4 bis 8,9 s statt rund 60 s; Last 50/s und 181/s ganz aufgenommen, Grundpreis am Boden (elf Burns je Block gegen ein Ziel von rund 3 000); Trennung Asiens mit Prüfpunkten, Atlantikschnitt ohne, danach aufgeholt in 8 und 16 s; Einsteiger an der Spitze nach 43 s; Stichprobe 18 von 18; eine Wurzel bei Höhe 27 017.
- 299 Tests grün, Clippy sauber.

### v0.54.5 (2026-10-27): Gebühren

- `bezahlen`: Der Burn kostet die Gebühr dazu; die Vorschau der
  Überweisung an ein neues Konto nennt Gebühr und Aufschlag, und abgebucht
  wird genau das.
- `gesamtlauf`: Der Burn zieht die Gebühr mit ab.
- `podlauf.py`: m00 zählt nicht mehr bei der Auszahlung für bezeugte
  Arbeit. Sein Konto ist der Zahler, und dessen Guthaben ist seit den
  Gebühren kein Vielfaches der Probeprägung mehr; m00 hätte immer gezählt.
- 299 Tests grün.

### v0.54.4 (2026-10-27): Prüfpunkte im Podlauf

- `src/stack.rs` baut den Blockkopf mit `pruefpunkt` (CONSENSUS 0.55.0).
- `netzbedingungen/podlauf.py` meldet am Ende `Pruefpunkte:` (gestimmt,
  Zertifikate, bis zu welcher Höhe). Kurzer Podlauf mit Tor (2026-10-27): 60 Prüfpunkte gestimmt und zertifiziert bis Höhe 9 000, eine Wurzel bei 9 028; die Stichprobe wird mit dem Zertifikat gezogen (3 Ziehungen, 18 von 18 Anfragen angekommen).
- `myl-testclient` 0.54.4. 299 Tests grün, Clippy sauber.

### v0.54.3 (2026-10-27): Ohne verworfene Messungen

- `tests/netzlauf.rs` und `netzbedingungen/podlauf.py` zählen
  `fristmessung_verworfen` nicht mehr; seit NODE 0.68.0 gibt es keine.
- Der Netzlauf belegt die neue Zeitprobe: Der Lügner wird gemeldet (bei Höhe 4 334 in 174 s); mit der ersten Fassung ohne Grenze (Probe verworfen nach der Zeitgrenze der Anfrage) und ohne Abbruch im Shard (keine Mehrheit) war er zweimal rot.
- `myl-testclient` 0.54.3. 299 Tests grün, Clippy sauber.

### v0.54.2 (2026-10-27): Die Stichprobe am Ende des Podlaufs

- `netzbedingungen/podlauf.py` meldet am Ende eine Zeile `Stichprobe:`
  mit den Ziehungen des Erzeugers, seinen Anfragen, den Ziehungen ohne
  Adresse und den Anfragen, die bei Minern ankamen. Die Zählung bei den
  Minern allein hatte `stichprobe_gefragt=0` gezeigt, weil nur der Erzeuger
  zieht; erst die Zeile beim Erzeuger zeigte Fund 658 (NODE 0.67.0).
- `myl-testclient` 0.54.2. 299 Tests grün, Clippy sauber.

### v0.54.1 (2026-10-27): Der Podlauf zählt die Stichprobe

- `netzbedingungen/podlauf.py`: Die Zählung am Ende nennt auch
  `stichprobe_gefragt` und `spuranfrage_eingegangen` (NODE 0.66.0). Ist die
  zweite Zahl null, obwohl die erste es nicht ist, kommen die Anfragen nicht
  an.
- **Kurzer Podlauf mit Tor** (`--kurz --tor --blocktakt 60`, mit NODE 0.65.0
  und COMPUTE_PIPELINE 0.52.0): bestanden, eine Wurzel bei Höhe 12 637.
  Rechenzeit des Pods 18,6 und 22,0 s je Auftrag statt 37 bis 62 s (Stapel);
  jeder Block unterschrieben, keine Ablehnung wegen des Erzeugers.
- `myl-testclient` 0.54.1. 299 Tests grün,
  Clippy sauber.

### v0.54.0 (2026-10-27): Marken der Shardanfragen; Überweisen; der lange Lauf als Beleg

- `tests/shardmarken.rs` (neu): jede Variante von `Shardanfrage` gegen die
  Liste des Knotens, Stelle für Stelle; ein umsortiertes oder eingefügtes
  Feld fällt auf, ebenso eine Marke, die es nicht gibt. Bisher prüfte das
  nur Marke 8.
- `tests/bezahlen.rs`: Überweisen mit Vorschau (CLIENT 0.180.0).
- `tests/netzlauf.rs`: Die Meldung des Lügners wird in **Blöcken** verlangt
  (bis zum Ende der übernächsten Epoche), nicht in 180 s. Seit Anlaufzeit
  und zwei Fenstern (NODE 0.64.0) braucht sie mindestens drei Achtel einer
  Epoche, und je nach Lage auch die nächste; die Zeit bleibt Notbremse.
- **Langer Podlauf 4** (`--tor --stoerer --blocktakt 60 --epochen 100
  --arenen 2`, 2026-10-26/27): bestanden, eine Wurzel bei Höhe 191 399.
  Zeitproben 1 748 bestanden, 210 Verdacht, 121 Zeugnisse; alle 88
  Meldungen gegen den Lügner (28 Sperren), kein ehrlicher Miner gemeldet
  (Fund 655, NODE 0.64.0). Tür im Dauerteil 56 von 73 (Median 93 s): Die
  Abstürze kommen jetzt am Epochenanfang, dazu das Bereitschaftswarten, und
  der Prefill ging noch Token für Token; das behebt COMPUTE_PIPELINE 0.52.0.
- `myl-testclient` 0.54.0. 299 Tests grün, Clippy sauber.

### v0.53.5 (2026-10-26): Abstürze am Anfang der Epoche

- 📌 Im dritten langen Lauf wartete der Podlauf in Epoche 30 120 s auf den
  Neustart eines Shards, den es nicht mehr gab: Der Absturz kam nach der
  Frage der Epoche, also kurz vor dem Wechsel, und in der nächsten Epoche
  hatte der Miner keine Position. Jetzt kommen die Abstürze am Anfang der
  Epoche, vor der Frage; und endet die Epoche vor dem Neustart, ohne dass
  das Opfer danach eine Position hat, gilt der Absturz als erledigt. Bis
  dahin (30 Epochen): nur der Lügner gemeldet (21 Meldungen, 7 Sperren),
  54 Verdachtsfälle ohne Zeugnis, kein ehrlicher Miner gesperrt.
- `myl-testclient` 0.53.5.

### v0.53.4 (2026-10-26): Überlaufprüfung im Freigabebau

- Überlaufprüfung im Freigabebau für die Protokollkisten (Festlegung des Projektinhabers): `[profile.release.package.<kiste>] overflow-checks = true` für jede Protokollkiste im Baum dieses Programms; die Rechenkerne (`integer-llm-*`) bleiben ohne. Bis hierher war sie nur im Testprofil an, und eine Rechnung im Konsenspfad wäre im ausgelieferten Programm an den Rändern still umgelaufen. Belegt am Knoten (NODE 0.64.0): `myl_ledger` wird mit `-C overflow-checks=on` übersetzt, `integer_llm_kernels` ohne. Alle 4 359 Tests liefen schon immer mit eingeschalteter Prüfung.
- Kurzer Torlauf mit den Korrekturen der Funde 649, 654 und 655
  (`--kurz --tor --blocktakt 60`): bestanden. Die zweite Frage zeigt beide
  Wiederholungen im Netz: In Epoche 3 ging eine Runde verloren, der
  Koordinator rechnete neu, die Epoche endete im Auftrag, und der Pod der
  Epoche 4 lieferte die Antwort (184 s statt rund 60). Zeitproben: 121
  bestanden, 8 Verdacht, 3 Zeugnisse. Der Lügner (Frist 50 µs) wurde nach
  zwei Fenstern bezeugt und gesperrt, jetzt vier Epochen nach seiner
  Position statt einer; zwei ehrliche Miner lagen kurz über ihrer Frist
  (127 bei 120 ms, 133 bei 70 ms) und blieben beim Verdacht.
- `myl-testclient` 0.53.4.

### v0.53.3 (2026-10-26): Der lange Podlauf mit Tür und Störer: ein ehrlicher Miner gesperrt (Fund 655)

- Gemessen am 2026-10-26 (`--tor --stoerer --blocktakt 60 --epochen 100
  --arenen 2`, rund drei Stunden, 10 Miner unter `tc netem`): **93 von 99
  Fragen** über die Tür beantwortet (Median 75 s), 75 Abrechnungen
  verbreitet, Bündel je Epoche eingereicht, Lügner in Epoche 9 gemeldet und
  gesperrt, 35 Abstürze überstanden (20 Shards, 15 Miner), Speicher je
  Miner 26 bis 45 MB ohne Trend, der Störer mit 29 529 Verbindungen und
  4 023 Müllsendungen. Die sechs Ausfälle: fünf an Epochenübergängen
  (Fund 649) und eine verlorene Relaisrunde (Fund 654, inzwischen behoben).
- ⛔️ **Befund: Ein ehrlicher Miner (m07) wurde zweimal gesperrt (Fund
  655).** Beide Male lagen drei Messungen über der Frist (130 bis 394 ms
  bei 100 ms für eine Ebene), alle in den ersten 25 s einer Epoche, 14 bis
  25 s nach dem Start seines Shards und während dieser schon für die Tür
  rechnete. Sonst lagen seine Messungen bei 2 bis 14 ms. Der Lauf ist
  deshalb nicht bestanden; der Fund steht in `SIMULATION/Sicherheitsaudit.md`
  (A26).
- `myl-testclient` 0.53.3.

### v0.53.2 (2026-10-26): Verkehr im Dauerteil des Podlaufs

- `podlauf.py --tor` ohne `--kurz`: Im Dauerteil fragt der Agent je Epoche
  einmal über die Tür, vor den Abstürzen dieser Epoche. Am Ende stehen
  beantwortete und gestellte Fragen, der Median der Dauer und die
  verbreiteten Abrechnungen; ist weniger als die Hälfte beantwortet, ist
  das ein Befund. Die Sitzung des Agenten gilt dafür so lange wie der Lauf
  (`--epochen` plus 30).
- Vorlauf am 2026-10-26 (`--tor --stoerer --blocktakt 60 --epochen 2`, mit
  den Korrekturen der Funde 651 bis 653): drei Antworten über die Tür in 50
  bis 74 s, Bündel eingereicht, Auszahlung an sieben Miner, Lügner in
  Epoche 7 gemeldet und für Epoche 8 gesperrt, Shard nach 1 s und Miner
  nach 15 s wieder da, im Dauerteil 1 von 1 beantwortet, eine Wurzel.
  Bestanden.
- `myl-testclient` 0.53.2.

### v0.53.1 (2026-10-26): Die Tür rechnet nur, was der Kontrakt deckt (Fund 651)

- `tests/tuer_bis_rechenwerk.rs`: `einzellimit_und_restbudget_greifen_vor_dem_rechnen`.
  Ein Kontrakt mit Einzellimit 2 und einer mit 10 Credits Restbudget
  bekommen je eine Anfrage über 16 Token: Das Rechenwerk läuft nicht, die
  Antwort ist keine 200. Gegenprobe innerhalb der Grenzen: gerechnet, 200.
  Vor der Prüfung in der Tür (GATEWAY 0.10.0) rot.
- `myl-testclient` 0.53.1.

### v0.53.0 (2026-10-26): Der Podlauf mit Tür: vom Wallet bis zur Auszahlung über echte Knoten

- ⚑ **`podlauf.py --tor`**: Der Erzeuger k0 wird zum Torknoten mit Tür
  (`127.0.0.1:4160`), Relaisleitung und Ortsdienst (`myl-pod-node` über den
  Pod der Kette). Ein Testwallet aus festen BIP-39-Wörtern ist das
  Auszahlungskonto von m00, die übrigen Miner zahlen auf eigene Testkonten
  aus (`--konto`). Der Lauf wartet, bis das Wallet aus der Probeprägung
  verdient, kauft mit `myl wallet credits` Credits, eröffnet mit
  `myl wallet sitzung` einen Sitzungskontrakt für einen Agenten und fragt
  dreimal mit `myl frage --tuer`, jedes Mal am Anfang einer Epoche mit vier
  laufenden Shards. Danach verlangt er das Bündel des Ortsdienstes, eine
  Auszahlung für bezeugte Arbeit (ein Guthaben, das kein Vielfaches der
  Probeprägung ist) und verbreitete Abrechnungen der Tür. Mit
  `MYL_HALTEN=<s>` hält er bei einem Fehler an, zum Nachsehen im Container.
- Gemessen am 2026-10-26 (`--kurz --tor --blocktakt 60`, 10 Miner,
  50 bis 200 ms je Richtung, 1 bis 5 % Verlust): drei Antworten über die
  Tür in 63 bis 83 s (5 bis 7 Token hinein, 4 heraus) über drei
  verschiedene Pods, das Bündel der Epoche 3 vom Koordinator eingereicht,
  Auszahlung für bezeugte Arbeit an sieben Miner, drei Abrechnungen, der
  Lügner in Epoche 4 gesperrt, eine Wurzel bei allen. Bestanden.
- Kurze Prompts und vier Token: Über die schlechteste Leitung (185 ms,
  4,6 % Verlust) kostet eine Runde zu einem Mitglied bis 15 s, und der
  Prefill geht Token für Token durch alle Positionen. Lange Prompts
  gehören in einen Lauf mit längeren Epochen.
- `tests/bezahlen.rs` prüft zusätzlich die Tür: Die Vollmacht aus der Datei
  des Agenten besteht ihre eigene Prüfung und die Zugangsstelle mit der
  Abschrift **des Knotens selbst**, gleich nach dem Block, der die Sitzung
  trägt, bei Aufnahme nach Vorgabe (30 s). Gegenprobe ohne das Nachziehen
  der Abschrift im Knoten: rot (NODE 0.63.0).
- `myl-testclient` 0.53.0.

### v0.52.0 (2026-10-26): Ein Probenetz im Docker für den Client

- `netzbedingungen/probenetz.py` (neu): ein Erzeuger (Blocktakt 100 ms,
  eine Epoche rund vier Minuten) und drei Mitläufer in einem Container, alle
  als Miner angemeldet mit festen Testkonten ohne Schlüssel. Der Port des
  Erzeugers geht an den Mac (`127.0.0.1:4100`), seine Adresse nach
  `<ordner>/einstieg.txt`; der Client tritt darüber bei. `starten`,
  `stand`, `stoppen`; Kette und Schlüssel bleiben im Ordner, ein
  abgestürzter Knoten wird neu gestartet. Gemessen: nach der ersten Epoche
  je 10 MYL auf den Testkonten. Der Erzeuger hat einen
  Beobachtungsendpunkt (`127.0.0.1:4180` auf dem Mac), und `einstieg.txt`
  nennt ihn in einer zweiten Zeile (`beobachtung …`): Dort fragt der Client
  mit `/konto/…`, ob ein Wallet schon Spuren hat.
- ⚑ **`tests/pod_ueber_knoten.rs`**: ein Torknoten ohne
  Shard mit Relaisleitung und sechs Miner mit echten Shard-Prozessen. In
  Epoche 2 rechnet ein Koordinator über die Leitung acht Token über die
  vier Shards des Pods (Grenzen aus der Kette, über das Netz bei den
  Knoten der Mitglieder); das Ergebnis gleicht Token für Token derselben
  Rechnung im Prozess. Gegenproben: Eine Trainingsanfrage wird nicht
  weitergereicht, eine Reserve hat keinen Shard. Danach das Bündel: von
  den vier Positionen über die Leitung unterschrieben, vom Torknoten an die
  erste Position gegeben und eingereicht; mit einem Burn von 5 MYL wachsen
  am Epochenwechsel die Konten der Positionen um 10 MYL Probeprägung und
  ihren Anteil (53 123 Einheiten, der Kopf 92 244), die der Reserve um
  genau 10 MYL. Gegenprobe: ein Bündel mit erhöhtem Anspruch wird am
  Aggregat abgewiesen. Rund 27 s.
- ⚑ **`tests/bezahlen.rs`**: Ein Testwallet bekommt MYL, kauft Credits,
  eröffnet einen Sitzungskontrakt für einen Agenten mit Vollmacht und
  widerruft ihn, alles über die Relaisleitung eines echten Knotens.
  Gegenproben: Ein fremdes Wallet kann nicht widerrufen, eine verfälschte
  Transaktion lässt der Knoten nicht ins Netz. Dafür `myl-client` als
  Entwicklungsabhängigkeit. Rund 2 s.
- Die Konfigurationen in `src/knoten.rs`, `tests/netzlauf.rs` und
  `tests/kalter_pfad.rs` nennen das neue Feld `kontowechseldatei`.
- `myl-testclient` 0.52.0.

### v0.51.0 (2026-10-25): Der Podlauf: Netz, Rechnen und Prüfen in getrennten Prozessen

- `netzbedingungen/podlauf.py` (neu, auf dem Netzlauf mit getrennten
  Prozessen): ein Erzeuger und zehn Miner, jeder mit Laufzeit und Verlust
  (`tc netem`), jeder Miner mit eigenem `myl-shard` und dem Probeartefakt.
  Verlangt werden Anmeldung und Zusage über die Kette, Pods mit den Grenzen
  der Kette, Zeitproben über die Shards der anderen (echte
  Vorwärtsrechnungen über die gestörten Leitungen), Meldung und Sperre des
  Lügners samt einer Epoche ohne seinen Shard, kein ehrlicher Miner
  gesperrt, Neustart eines abgestürzten Shards und eines abgestürzten
  Miners, am Ende eine Wurzel. `--kurz` für die Mechanik, sonst
  `--epochen <n>` Dauer mit Störungen, `--stoerer` dazu.
- Noch nicht dabei: Anfragen über die Tür und die Stichprobe der Segmente.
- Langer Lauf bestanden: 381 Epochen unter `tc netem` mit Störer, 1 755
  Zeitproben, 102 Meldungen, kein ehrlicher Miner gesperrt, 77 Shard- und
  55 Minerabstürze (Neustart bis 2,5 s, aufgeholt bis 26,6 s), eine Wurzel.
- 📌 **Fund 638:** `tests/zwei_prozesse.rs` räumt Ausweis und Schlüssel beim
  Fallen weg. Mit `TMPDIR` auf einen leeren Ordner geprüft: Die ganze Kiste
  hinterlässt nichts.
- 📌 **Fund 640:** Im Netzlauf verlangte die Probe, dass der Holer eine
  Datei holt, auch wenn er nie eine Position bekam; die Pods verteilt der
  Zufall der Kette, und in einem von zwanzig Läufen stand er nur in der
  Reserve. Jetzt gilt: Hat er seinen Shard gestartet, muss er geholt haben
  (ohne Lückenfüllung startet er nicht). Gegenprobe mit ganzem Ordner für
  den Holer: rot. Netzlauf 20 mal: 19 grün, der rote war dieser Fall;
  Fund 618 kam nicht wieder.
- Der Podlauf legt je Epoche und am Ende der Dauerphase ein Speicherbild
  je Miner ab (`speicher.jsonl`: anonym und aus Dateien, Fäden, Arenen von
  glibc samt beschriebenem Teil); `--arenen <n>` setzt `MALLOC_ARENA_MAX`
  für jeden zweiten Miner, zum Vergleich der Speicherhaltung. Im kurzen
  Lauf: ungedeckelt 46 bis 48 Arenen (eine je Faden, 47 Fäden), 19 bis
  26 MiB beschrieben; gedeckelt eine, 5 bis 7 MiB.
- 📌 **Fund 641:** Der Podlauf verlangte eine Position des Lügners bis
  Epoche 8; in einem von rund zehn kurzen Läufen bekam er keine. Jetzt bis
  Epoche 16 (`LUEGNER_BIS`), was nur kostet, wenn er spät drankommt.
- 📌 **Fund 642:** `tests/zwei_prozesse.rs` benannte seine Ordner nach
  Prozessnummer und Uhr; die Uhr von macOS zählt Mikrosekunden, und zwei
  Proben bekamen im frischen Gesamtlauf denselben Ordner. Seit Fund 638
  räumt `Aufbau` ihn beim Fallen weg, und die eine nahm der anderen Ausweis
  und Schlüssel („Tür nicht geöffnet: No such file or directory“). Jetzt
  mit einem Zähler im Namen. Gegenprobe mit erzwungen gleichem Namen: drei
  von drei rot; danach zehn von zehn grün, ganze Kiste 295 grün ohne Reste.
- `myl-testclient` 0.51.0 (der Lauf ist ein Skript, die Kiste zieht mit).

### v0.50.2 (2026-10-25): Netzlauf gleicht vor der Schlussprüfung an, netem-Auswertung ohne letzten Erzeugerblock (Funde 636, 637; Fund 618 eingegrenzt)

- **Fund 636:** Die Schlussprüfung des Netzlaufs (`tests/netzlauf.rs`)
  verglich die Zustandswurzeln direkt nach einer Schleife, die je Runde
  einen Block baut; ein Knoten konnte ihn in seinen 25 ms noch nicht haben.
  In 4 von 20 Nachtläufen rot mit „die Ketten laufen auseinander“, mit
  Höhen in der Meldung `[5490, 5489, …]`: ein Block zurück, keine Gabelung.
  Jetzt erst angleichen, dann vergleichen; die Meldung nennt die Höhen.
- **Fund 637:** Die Auswertung von `netzbedingungen/netzlauf_prozesse.py`
  stürzte mit `KeyError` ab, wenn das Signal den Erzeuger zwischen
  Verbreiten und `block_erzeugt` traf: Die übrigen standen einen Block über
  seinem Protokoll. Dann vergleichen jetzt die übrigen untereinander; mehr
  als ein Block darüber bleibt ein Befund.
- **Fund 618 eingegrenzt:** Jedes gescheiterte Angleichen im Netzlauf hat
  eine eigene Meldung mit den Höhen aller Knoten (vorher dreimal wortgleich
  „die Knoten holten nicht auf“). Nachgestellt in rund 5 von 20 Läufen, auf
  dem Stand vom 2026-10-23 ebenso oft; meist nach der Epochengrenze
  („in der Epoche danach“), seltener nach dem Neustart der drei Ausfälle.
- `myl-testclient` 0.50.2.

### v0.50.1 (2026-10-24): `tokio` 1.54.1 wegen RUSTSEC-2026-0386

- Die Sperrdatei hebt `tokio` von 1.53.1 auf 1.54.1: Die sicheren Konstruktoren von `AsyncFd` verletzen die I/O-Sicherheit (RUSTSEC-2026-0386, `unsound`, neu seit dem 2026-10-23), und cargo-deny war damit rot. Der eigene Code nutzt `AsyncFd` nicht; geändert hat sich nur die Sperrdatei, der Vorrat trägt die neue Fassung. `myl-testclient` 0.50.1.

### v0.50.0 (2026-10-24): Der Archivlauf nennt ersetzte ehrliche Kopien und den Wiederanlauf

- ⚑ **Ersetzt werden nur Sybil:** Der volle Lauf liest je ehrlichem Knoten
  die Folge seiner Rollen; wird aus einer Kopie etwas anderes als ein
  Halter, ist sie ersetzt worden, und der Lauf meldet sie beim Namen und
  ist rot. Gegen die Protokolle des Laufs von v0.49.0 gefahren, meldet die
  Prüfung genau die beiden dort ersetzten (k7 bei 361 800, k11 bei
  354 600); die Zählung des Zustands allein unterschied sie nicht von den
  Sybil.
- **J1:** Die Proben mit Abbuchung (`gesamtlauf`, `tuer_bis_rechenwerk`)
  hängen der Vollmacht den Empfängerbeweis des Betreibers an, wie es ein
  Inhaber tut; ohne ihn bucht die Kette nicht mehr ab, und genau daran
  wurden beide rot.
- **Wiederanlauf im Absturzbericht:** ab welchem Abzug der Knoten nach dem
  Absturz ansetzte, wie viele Blöcke er nachrechnete und ob er den Abzug
  verwarf (NODE 0.60.0, Fund 629).
- 📌 **Fund 631, im ersten vollen Lauf mit 0.50.0 gefunden:** Die neue
  Prüfung nannte ihre Schleifenvariable `vorher`, und derselbe Name trägt
  weiter unten die Wurzel der Einigung. Die Einfuhr rechnete richtig
  (367 278 Blöcke ab Genesis auf `34b9fc574c82d934`, die Wurzel der
  Einigung), geprüft wurde sie aber gegen die zuletzt gelesene Rolle
  („erwartet Splitter“), und der Lauf war rot. Die Variable heisst jetzt
  `vorige_rolle`.
- **Voll, bis zur Einfuhr** (NODE 0.60.0, `myl-ledger` 0.26.0): zwölf
  ehrliche, sechs Sybil, Störer, drei Langzeitgrenzen; elf Folger einig bei
  367 278; **keine ehrliche Kopie ersetzt** (vorher zwei); zehn Abstürze,
  aufgeholt in 3,6 bis 15,5 s (vorher 18 bis 208 s), jeder ab dem eigenen
  Abzug mit 141 bis 1 699 nachgerechneten Blöcken. Die Wiederholung bis zum
  Ende läuft.

### v0.49.0 (2026-10-24): Der Archivlauf (Stufe A9 der Archivknoten)

- ⚑ **Neu: `netzbedingungen/archivlauf.py`**, neben dem netem-Lauf und mit
  dessen Bausteinen (Knoten in Namensräumen, Brücke, Störer). Ehrliche
  Knoten, jeder als Miner angemeldet und über die Zonen verteilt, mit einem
  Platzbudget von einem MiB, damit jeder verdichtet, sobald er darf; dazu
  ein Drittel **Sybil-Miner**, die sich anmelden und verschwinden: Gezogen
  belegen sie nie und müssen ersetzt werden. Über mehrere Langzeitgrenzen,
  mit einem Absturz alle 15 Minuten und auf Wunsch dem Störer. Verlangt:
  Einigkeit am Ende, Belege, eine geltende Teilwurzel, eine bestätigte
  Übergabe, Verdichtung, mindestens eine Kette ab Genesis. Dann der
  **Totalausfall**: alle Knoten halten an, alle Ketten werden gelöscht, die
  kalte Ausfuhr eines Halters kommt in einen Knoten zurück, der sie ab
  Genesis nachrechnet und auf derselben Wurzel weiterbaut; zwei Knoten
  steigen über den Abzug ein und folgen.
- **Kurz** (vier ehrliche, zwei Sybil, keine Langzeitgrenze): Anmeldung von
  sechs Minern, Ausfuhr von 3 956 Blöcken, Einfuhr nach dem Totalausfall,
  nachgerechnet auf dieselbe Wurzel, Einsteiger an der Spitze, bestanden.
  📌 **Der erste kurze Lauf war rot und fand Fund 626** (NODE 0.58.0): Die
  Einsteiger blieben auf der Höhe ihres Abzugs, weil der andere Einsteiger,
  der selbst nichts hatte, jedes Mal den vordersten Bereich bekam.
- **Voll** (zwölf ehrliche, sechs Sybil, Takt 25 ms, Störer, drei
  Langzeitgrenzen bis Höhe 367 200, gelaufen 2026-10-24 04:10 bis 06:50):
  bestanden. Elf Folger einig bei 367 363 auf einer Wurzel; je Periode
  sieben Kopien, alle sieben vollständig belegt, die Übergabe bestätigt,
  drei Teilwurzeln galten. 720 Belege, 757 Teilbelege, sechs
  Verdichtungen, kein abgelehnter Abruf. Ersetzt wurden je Periode 4, 1 und
  3: in den ersten beiden nur Sybils, in der dritten dazu zwei ehrliche
  (siehe unten). Neun Abstürze, aufgeholt in 18 bis 208 s; Störer 100
  Runden, 35 158 Verbindungen. Mempool beim Erzeuger höchstens 15, bei den
  Folgern meist unter 250, beim Aufholen nach einem Absturz bis 1718.
  Totalausfall: Ausfuhr von 367 363 Blöcken in vier Dateien, Einfuhr ab
  Genesis in 162 s nachgerechnet auf dieselbe Wurzel, zwei Einsteiger über
  den Abzug 367 200 an der Spitze.
  📌 **Der erste volle Lauf war rot und fand Fund 627** (NODE 0.59.0):
  Eine überholte Transaktion fiel aus dem Block, und ihr Absender zählte
  weiter, bis 16 von 18 Minern ersetzt waren und die Folger an ihren
  wachsenden Mempools zurückfielen.
  ⚠️ **Was der Takt von 25 ms verzerrt:** Fristen zählen in Höhen,
  Nachladen, Neustart und Laufzeit im Netz dauern Sekunden. Eine neue Kopie,
  die als Splitter verdichtet hatte, brauchte 509 s, um 115 200 Blöcke
  nachzuladen, und ihre Frist von acht Epochen sind hier rund 400 s; eine
  andere war nach einem Absturz 200 s fort, hier fast fünf Epochen. Beide
  wurden ersetzt. Ebenso melden Folger, die mehr als 64 Höhen (1,6 s)
  hinter dem Erzeuger liegen, eine Lücke in den eigenen Nummern, obwohl die
  Transaktion schon im Block steht; die erneut vergebene Nummer weist der
  Erzeuger als verbraucht ab, und die Pflicht wiederholt sich, bis der
  Zustand sie zeigt.
- `myl-testclient`: die Knotenkonfigurationen der Proben tragen das neue
  Feld `archiv_ausfuhr` (NODE 0.58.0).

### v0.48.0 (2026-10-23): Der netem-Lauf bekommt einen Dauermodus mit Störungen und einen Störer; `myl-test netz` liest rotierte Protokolle

- **`myl-test netz` und rotierte Protokolle** (zu Fund 624, NODE 0.57.0):
  Ein Knoten beginnt eine neue Protokolldatei, wenn die laufende voll ist,
  mit einer ersten Zeile `fortsetzung`. `sammle_mit_bericht` legt die
  Dateien eines Laufs darüber wieder zusammen (`lies_lauf`), je Knoten den
  jüngsten Lauf; ein Lauf, dessen Anfang unter dem Deckel geräumt wurde,
  beginnt mit der ersten Fortsetzung. `Knotenbild::erste_folge`: lückenlos
  heisst jetzt „keine fehlende Nummer im Aufbewahrten“, ein fehlender Anfang
  ist keine Lücke. Probe `rotierte_dateien_eines_laufs_werden_zusammengelegt`;
  **Gegenprobe** (Fortsetzung nicht verbunden): rot.
- Die Knotenkonfiguration der Proben trägt die neuen Felder `protokoll_mb`
  und `kette_mb`.

`TESTCLIENT/netzbedingungen/netzlauf_prozesse.py`, für die langen Läufe am
Abend und in der Nacht:

- **`--dauer <Minuten>`**: Nach den fünf Stolpersteinen und vor dem Schluss
  läuft das Netz weiter, und eine feste Folge (`--saat`) stört es Runde für
  Runde: Trennung (5 bis 30 s), Absturz mit Neustart (dieselbe Peer-Id
  verlangt), Verlustspitze (alle Leitungen 20 %), Laufzeitsprung (dreifach),
  oder Ruhe. Nach jeder Störung müssen alle in 180 s an die Spitze, in jeder
  Ruhe darf der Rückstand die Grenze des Laufs nicht überschreiten.
- **Speicher je Runde** aus `/proc` (`VmRSS`, offene Dateien). Ein Knoten,
  der nie neu startete und dessen offene Dateien sich mehr als verdoppeln,
  ist ein Befund (Leck); der Speicher steht im Protokoll.
- **`--stoerer`**: eine bösartige Gegenstelle in eigenem Namensraum und
  eigenem /24, als eigener Prozess. Je Runde und Ziel: bis zu 16 halbe
  Verbindungen offen halten (ein Byte je Runde), 4 KiB Zufall schicken und
  schließen, 20 Verbindungen öffnen und schließen. Sie meldet sich beim Start
  und nach jeder Runde. 📌 In der ersten Probe zählte sie nur alle 30 Runden,
  und eine Runde dauert über die gestörten Leitungen rund eine Minute: In
  fünf Minuten kam keine Zeile, und ob sie wirkte, liess sich nicht belegen.
- Der Anteil über Gossip wird für Knoten, die der Dauerlauf getrennt oder
  neu gestartet hat, nicht mehr verlangt.
- **Probe** (`--kurz --dauer 5 --stoerer`, Docker, 2026-10-23): fünf Runden
  (zwei Abstürze, zwei Trennungen bis 29 s, ein Laufzeitsprung), aufgeholt in
  6,9 bis 28,4 s, grösster Rückstand in der Ruhe 56 bei erlaubten 120; am Ende
  sechs Knoten auf einer Wurzel bei Höhe 19 348; Speicher je Knoten von rund
  20 auf 22 bis 34 MiB, offene Dateien unverändert bis 30.
- Auf dem heutigen Stand (myl-node 0.56.1 mit den Audit-Änderungen) davor
  bestanden: kurz (jeder kennt jeden 4,4 s, Neuling 2 505 Blöcke in 21,4 s,
  Abzug bestätigt 33,3 s) und voll (acht Knoten, 7,7 s, Rückstand 3, Trennung
  8,5 s, Absturz 7,2 s, Neuling 2 293 Blöcke in 21,7 s, Abzug 29,1 s, eine
  Wurzel bei 2 967, kein Block verloren). Fund 618 kam dabei nicht wieder.
- **Erster Dauerlauf** (acht Knoten, Störer, 2026-10-23 19:47, auf Wunsch
  des Projektinhabers nach 1 h 40 min abgebrochen): 88 Runden (16 Abstürze,
  14 Trennungen, 12 Verlustspitzen, 24 Laufzeitsprünge, 22 Ruhe), aufgeholt
  im Mittel in 16,2 s, höchstens 59,4 s (Grenze 180); Störer 79 Runden,
  18 376 Verbindungen, 166 abgewiesen, 2 494 Müllsendungen, 12 535 Stöße.
  **Einigkeit vor dem Abbruch** aus den Protokollen geprüft: alle acht Knoten
  auf 13 969 gemeinsamen Höhen (114 823 bis 130 471) mit derselben Wurzel und
  demselben Blockhash, Spitzen innerhalb von 14 Blöcken. Offene Dateien je
  Knoten 22 bis 43, ohne Wachstum; Speicher von 20 bis 25 auf 34 bis 56 MiB
  (Fund 625).

### v0.47.1 (2026-10-23): Der Shard des Knotens antwortet nur mit Ausweis (Funde 599, 611)

Aus dem Sicherheitsaudit vom 2026-10-23.

- `stufe4.rs` (`der_knoten_startet_seinen_shard_aus_der_kette`): Der Test
  holt Adresse **und** Ausweis über `Shardfuehrung::tuer`, fragt damit Schlüssel,
  Zuschnitt und Zeitprobe, und prüft neu, dass der echte, vom Knoten
  gestartete Shard **ohne** Ausweis nicht antwortet (Fund 611).
  **Gegenprobe:** Mit dem richtigen Ausweis im „fremden“ Weg fällt der Test
  mit „der Shard antwortete ohne Ausweis“.
- **Fund 599:** `ctutils` 0.4.5 und `chacha20` 0.10.2 in der Sperrdatei.

### v0.47.0 (2026-10-23): Der Lauf unter `tc netem` mit gemischten Fassungen

- `netzlauf_prozesse.py --zweitprogramm <myl-node>`: Die ungeraden Knoten
  laufen mit einem zweiten Programm, etwa der Fassung vor einem Update. Das
  trifft den Getrennten (k1), den Knoten, der nur über mDNS findet, und den
  Neuling aus dem Abzug; Erzeuger, Abstürzer und der Neuling, der alles
  nachholt, laufen mit `--programm`. Die Zeilen der Knoten nennen, wer das
  zweite Programm fährt. Ohne den Schalter bleibt der Lauf, wie er war.
- ⚑ **Erster Einsatz: libp2p 0.56 neben 0.57.** Zweites Programm war
  `myl-node` aus dem Stand vor dem Sprung (`myl-net` 0.19.0, libp2p 0.56;
  im Programm abgelesen: mdns 0.48, quic 0.13, swarm 0.47). Beide Läufe
  bestanden:
  - kurz: jeder kennt jeden nach 4,4 s, Rückstand 0, Neuling 2 848 Blöcke
    in 27,1 s, Neuling (alt) aus dem Abzug bestätigt in 35,2 s, eine Wurzel
    bei Höhe 4 380;
  - voll (acht Knoten): jeder kennt jeden nach 5,8 s, Rückstand höchstens 8,
    Trennung (alt) aufgeholt in 7,5 s, Absturz in 13,4 s, Neuling 2 205
    Blöcke in 11,8 s von 6 Gegenstellen, Neuling (alt) aus dem Abzug
    bestätigt in 26,8 s, eine Wurzel bei Höhe 2 815.
  - **QUIC zwischen den Fassungen:** 125 von 135 Verbindungen liefen über
    QUIC, auch zwischen alten und neuen Knoten in beide Richtungen; der neue
    Schlüsseltausch fällt also sauber auf X25519 zurück. Die Abweisungen
    gleichen nach Art und Zahl denen des Laufs mit nur 0.57.

### v0.46.1 (2026-10-23): libp2p 0.57; nur die Sperrdatei

- Sperrdatei auf libp2p 0.57.1 (über `myl-net` 0.20.0 und `myl-node`
  0.55.1); damit `hickory-proto` 0.26.3 statt 0.25.2 (RUSTSEC-2026-0118,
  -0119).
- **Belege:** Clippy (`-D warnings`) und 278 Tests offline grün, darunter
  der Netzlauf mit fünfzehn Knoten, ungleichen Pods und Stolpersteinen
  (41 s).

### v0.46.0 (2026-10-22): Der Netzlauf mit getrennten Prozessen unter `tc netem`

- `netzbedingungen/netzlauf_prozesse.py` (neu, eigenständiges Skript): jeder
  Knoten ein eigenes `myl-node` in einem eigenen Netz-Namensraum, alle an
  einer Brücke, jeder in einem eigenen /24 eines gemeinsamen /16. `tc netem`
  auf beiden Seiten jeder Leitung: 50 bis 200 ms je Richtung mit
  Schwankung, 1 bis 5 % Verlust. Der Erzeuger baut mit `--blocktakt 50`
  (20 Blöcke je Sekunde), die übrigen schicken Testverkehr, einer findet das
  Netz nur über mDNS. Stolpersteine: Trennung (20 s ohne jedes Paket),
  harter Absturz mit Neustart aus Kettendatei und Schlüssel (gleiche
  Peer-Id), ein Neuling ohne Kette und ohne Angabe. Gelesen wird von aussen,
  wie ein Betreiber es täte: Höhe und Gegenstellen über `/metriken`, Wurzeln
  aus den Protokollen.
- Am Ende muss gelten: alle übrigen auf einer Höhe und dort dieselbe Wurzel
  wie der Erzeuger bei diesem Block; die Wurzel bewegt sich (mindestens zehn
  Werte, Fund 593); kein Knoten wählt die Rückschleife eines anderen (Fund
  594); wer nicht neu startete, übernimmt mindestens die Hälfte seiner
  Blöcke über Gossip statt über das Nachholen (Fund 592). Was der Erzeuger
  beim Ende noch allein hatte, darf verloren gehen, höchstens drei Sekunden.
- `--kurz` geht denselben Weg mit fünf Knoten und kurzen Abschnitten, als
  Verifikationslauf vor dem vollen. Rückgabe 0 bestanden, 1 ein Befund,
  2 die Umgebung fehlt (Linux, root, `ip`, `tc`, `sch_netem`).
- Die Literale von `KnotenKonfig` tragen das neue Feld `blocktakt_ms`
  (`src/knoten.rs`, `tests/netzlauf.rs`, `tests/kalter_pfad.rs`).
- **Belege:** Der erste Lauf fand drei Fehler im Knoten und im Netz (NODE
  v0.54.0, NETWORKING v0.19.0). Danach voller Lauf grün: sieben Knoten,
  jeder kennt jeden nach 7,4 s, Rückstand höchstens 3 Blöcke, Trennung in
  11,7 s und Absturz in 9,4 s aufgeholt, Neuling 2 570 Blöcke in 31,9 s,
  Ende bei Höhe 2 604 mit einer Wurzel und 381 verschiedenen auf dem Weg,
  kein Block verloren. Gegenprobe ohne Vorausspeicher rot. Der Netzlauf im
  selben Prozess mit Probeartefakt grün in 41 s (vorher 51 bis 58 s);
  `cargo test` ohne Artefakte rc=0 (294), Clippy still.
- `rust-version` auf 1.99 in `myl-testclient`; die Werkzeugkette steht einmal, in
  `rust-toolchain.toml` (1.99.0), mit der auch die CI baut. Nur das Manifest.
- **Stolperstein 5 (Zustandsabzug):** ein zweiter Neuling beginnt beim
  Abzug der ersten Epochengrenze; den Anker liest der Lauf aus der Zeile
  `abzug_angelegt` des Erzeugers, wie ein Betreiber es täte. Er muss die
  Spitze erreichen, seine Hintergrundprüfung die Basis bestätigen, und am
  Ende trägt er dieselbe Wurzel. Kurzer Lauf: an der Spitze und bestätigt in
  34,8 s, 6 325 Bytes Zustand. Der kurze Lauf baut dafür mit 25 ms je Block:
  📌 Bei 10 ms holte ein Neuling über die schlechteste Leitung (200 ms, 5 %
  Verlust) aus einer Quelle nur rund 75 Blöcke je Sekunde nach, rund 6 s je
  Lieferung von 512 Blöcken, und das Netz wuchs schneller.
- `tests/netzlauf.rs`: 📌 **Der Lügner bekommt verlässlich eine Position.**
  In rund drei von zehn Läufen stand er in Epoche 2 in der Reserve, und
  Stolperstein 1 fiel aus; jetzt läuft das Netz Epoche um Epoche weiter, bis
  er rechnet, höchstens bis Epoche 6.
- Die Literale von `KnotenKonfig` tragen `abzug` und `hintergrundpruefung`.

### v0.45.0 (2026-10-22): Netzlauf mit Einstieg ohne Angabe (Stolperstein 7)

- `tests/netzlauf.rs`: `m05`, `m07` und `m08` bekommen keine
  Bootstrap-Adresse und suchen im lokalen Netz; `m04` sucht ebenso und kennt
  den Erzeuger (die Brücke). Die Prüfung nach dem Aufbau verlangt jetzt,
  dass jeder alle 14 anderen kennt, statt nur eine Gegenstelle.
- **Stolperstein 6 härter:** drei Knoten (`m01`, `m06`, `m13`) fallen
  zugleich aus, das Netz baut 200 Blöcke weiter, alle drei kehren mit
  derselben Miner-Kennung zurück und holen auf.
- **Stolperstein 8 (neu): ein Neuling** ohne Kette, ohne Angabe und ohne
  Miner-Rolle findet das Netz über mDNS, holt jeden Block nach und führt
  danach dieselbe Kette wie alle (`pruefe_einigkeit`).
- **Belege:** zweimal grün, alle 15 Knoten mit 14 Gegenstellen (64 s, 74 s);
  mit beiden neuen Stolpersteinen noch zweimal grün (99 s, 92 s), der
  Neuling bei Höhe 3867 bzw. 3864 mit 15 Gegenstellen; mit
  `MYL_OHNE_ARTEFAKTE=1` Rückgabe 0.
- **Stolperstein 1 ehrlicher:** Steht der Lügner in Epoche 2 in der
  Reserve (in rund drei von zehn Läufen), meldet der Lauf das sichtbar.
  📌 Und die Schlussprüfung verlangte dann „niemand gesperrt“, obwohl er in
  Epoche 3 rechnen und gemeldet werden kann: ein versteckter Wackler. Jetzt
  darf nur der Lügner gesperrt sein, und mit Position in Epoche 2 muss er es.

### v0.44.1 (2026-10-22): Netzlauf und Stufe-4-Proben in der CI; Sicherheitsmeldung zu `rustls-webpki`

- 📌 **Die neuen Proben kannten `MYL_OHNE_ARTEFAKTE` nicht.** Der CI-Schritt
  „cargo test, TESTCLIENT“ war nach dem Push von v0.44.0 rot: Dort liegt
  kein Probeartefakt, und `tests/netzlauf.rs` sowie zwei Proben in
  `tests/stufe4.rs` verlangten es ohne Ausnahme. Jetzt fragen alle drei
  `myl_pod::artefakte::vorhanden`, wie die übrigen: ohne Artefakt nur mit
  ausdrücklicher Erlaubnis übersprungen, sonst ein lauter Fehlschlag.
- 📌 **Der Netzlauf wartete auf „irgendeinen Auftrag“.** Ein Knoten mit
  dem Auftrag der vorigen Epoche bestand die Warteschleife, und die Prüfung
  danach fand ihn mit dem alten Bereich (m02 mit (0, 7) statt (27, 28)).
  Der Knoten selbst tat das Richtige; der Wechsel kommt mit seiner nächsten
  Aufnahme. Jetzt warten beide Schleifen (Epoche 2 und 3), bis jede
  Position Epoche und Bereich ihres Platzes führt und die Reserve nichts
  (`soll_der_pods`, `fuehren_ihr_soll`).
- `rustls-webpki` 0.103.15 auf 0.103.16, über `myl-net` (0.17.1) und
  `myl-node` (0.52.1) eingezogen, wegen RUSTSEC-2026-0382.
- **Belege:** mit `MYL_OHNE_ARTEFAKTE=1` wie in der CI Rückgabe 0 und drei
  Sprünge; mit Artefakten Rückgabe 0, der Netzlauf dreimal grün;
  cargo-deny grün; Clippy mit `-D warnings` und alle Tests offline gegen
  den Vorrat mit Rückgabe 0.

### v0.44.0 (2026-10-22): Stufe 4 über den ganzen Weg

- `tests/stufe4.rs` (neu, P9b): Überzusage gemeldet und gesperrt (über die
  Kette, eine Epoche lang), Gleichstand auf zwei Knoten, zu wenig
  Kapazität ergibt keinen Pod, Ebenenzeit 1 begrenzt die Kapazität,
  Teilablage hält den Bereich; mit echtem Prozess: Der Knoten startet
  seinen Shard aus der Kette (Schlüssel der Anmeldung, Bereich der
  Position, Zeitprobe über die Tür); der Dateidienst holt eine Ebene des
  Probeartefakts.
- `gesamtlauf` und `verzahnte_simulation` mit Zusagen (kein Pod ohne
  Zusage).
- `tests/netzlauf.rs` (neu): **der Netzlauf**. Fünfzehn Knoten in einem
  Prozess (ein Erzeuger, vierzehn Miner), verbunden über Bootstrap und
  Kademlia, echte `myl-shard`-Prozesse mit dem Probeartefakt, ungleiche
  Zusagen, zwei ungleich geschnittene Pods. Stolpersteine: ein Lügner
  (1 µs je Ebene, gemessen, bezeugt, gesperrt), ein Schwacher ohne Pod,
  Teilablage, ein Holer mit einer Lücke je Ebene, ein abgestürzter Shard,
  ein ganz ausgefallener Knoten, der aus seiner Kettendatei zurückkehrt;
  dazu 200 Blöcke je Runde, also Blöcke in falscher Folge. Geprüft: dieselbe
  Kette, Zuteilung und Grenzen auf allen Knoten, jeder Shard mit seinem
  Bereich, nur der Lügner gesperrt, Dateien geholt und keine verworfen.
  Der Lauf fand die Funde 587, 588 und 589 und die vergessene Aufnahme; mit
  ihren Behebungen grün in rund 70 s.
- **Belege:** `cargo test` rc=0.

**Ältere Einträge** (v0.43.4 und davor, 66 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- TESTCLIENT/README/README.md`.
