# COMPUTE_PIPELINE: das Rechnen im Netz (`myl-pod`, `myl-dispatcher`)

> **Version:** 0.86.4 (`myl-pod` 0.77.3, `myl-dispatcher` 0.11.5)
> **Datum:** 2026-12-09
> **Status:** In Gebrauch: der Shard (`myl-shard`) rechnet seinen
> Ebenenbereich, ein Koordinator schickt mehrere Sitzungen zugleich durch
> die Pipeline, der KV-Cache bleibt bei seiner Sitzung, Ausfälle werden aus
> der Reserve nachbesetzt, die Arbeit geht als PoI-Bündel in die Kette.
> Beim Start misst sich der Shard ein und nimmt eine Karte nur, wo sie
> schneller ist. Der Dispatcher teilt Speicher, Grafikspeicher und Kerne
> einer Maschine zwischen Agent, Sehen und Hören. **Offen:** ein Pod über
> getrennte Maschinen in einem echten Netz.

Ein Pod aus mehreren Shard-Minern rechnet ein Modell gemeinsam, jeder
seine Ebenen, und ein Koordinator reicht die Arbeit ein (Schicht L2). Die
Rechenkerne selbst stehen in INTEGER_LLM; hier steht, wie sie über
Maschinen verteilt werden. Referenzimplementierung von Whitepaper Kap. 4
und Anhang A.3.

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Wie der eigene Rechner zwischen Agent, Sehen und Hören aufgeteilt wird: `myl plan` und `myl eichen`. |
| **Betreiber** | `myl mining` startet den Shard; er rechnet mit den freigegebenen Kernen und Karten und schreibt beim Start die Zeile `Einmessung`. |
| **Entwicklung** | Für die Proben in `myl-pod` baut `cargo test --no-run`: Ein `cargo build` legt einen Shard ohne das Merkmal `pruefnetz` in denselben Ordner, und die Netzproben finden dann ihr Probemodell nicht. |

## Aufgabe

Schicht L2 (Compute Layer / Inference Fabric): der „Mining-Loop" — ein Pod
aus k Shard-Minern führt gemeinsam Forward-Pässe aus, koordiniert von einem
Pod-Koordinator, der Sitzungen nebeneinander durch die Pipeline schickt
und PoI-Bündel einreicht
(Anhang A.3). Diese Komponente ist die **Netzwerk-Orchestrierung** um
INTEGER_LLM herum — sie ersetzt nicht dessen Rechenkerne (`kernels`/
`runtime`), sondern verteilt sie über echte Nodes, mit Session-Affinität,
Ausfallsicherung und Durchsatzoptimierung.

## ⚑ Offener Mangel: Fund 164 (2026-09-03)

**Drei Sitzungsverzeichnisse wachsen unbegrenzt.** `ShardNode` führt
`caches: HashMap<u64, KVCache>` (Session-Affinität, Kap. 4.2) und
`dekodier_digest: HashMap<u64, DekodierDigest>`, der `Coordinator` führt
`completed: Vec<CompletedSegment>`. **Keine wird je verkleinert.**

Dazu kommt: **Jede Anfrage bekommt vom Gateway eine neue
Sitzungsnummer**, und `run_prompt` füllt immer ab Position 0 vor. Der
KV-Cache wird also geschrieben und **nie wieder gelesen**. Die
Session-Affinität steht im Whitepaper und im Feld, aber kein Aufrufer
zieht Nutzen daraus.

Gemessen an der Probepipeline, streng linear:

| Anfragen | abgeschlossene Segmente |
|---|---|
| 1 | 14 |
| 10 | 140 |
| 30 | 420 |

**Warum es hier steht und nicht behoben ist:** `completed` einfach zu
leeren geht nicht, weil `build_signed_poi_bundle` daraus `segmente`
zählt und die Unterschriften aggregiert. Wer räumt, muss zuerst sagen,
**wann ein Bündel gezogen wird** und **wann eine Sitzung endet**. Beides
gehört zu dem Bauschritt, der ohnehin ansteht: ein Knoten, der genau
**einen** Shard hält. Gefunden vom Gesamtlauf
(`TESTCLIENT/myl-testclient/tests/gesamtlauf.rs`).

## Abhängigkeiten

NETWORKING (Aktivierungs-Streams zwischen Shards), CONSENSUS
(Epochen-Scheduler liefert Pod-Zusammensetzung) sowie als fachliche
Vorstufe die Mehrknoten-Pipeline von INTEGER_LLM (Stage-Runtime mit echter
Layer-Ausführung über mehrere Knoten): INTEGER_LLMs `pipeline`-Crate liefert
die Stage-Runtime für einzelne Knoten; diese Komponente hebt das auf
Netzwerk-Ebene mit echter Miner-Rotation, Redundanz und Epochen-Wechsel.
`myl-pod` konsumiert die INTEGER_LLM-Stage-API
(`embed_token`/`run_layers`/`head_logits`) und die Typen aus `myl-types`.

## Struktur

```
COMPUTE_PIPELINE/
├── README/                   diese Kurzübersicht
└── myl-pod/                  das Pod-Crate (Bibliothek + Node-Binary)
    ├── src/
    │   ├── lib.rs             Crate-Wurzel: #![deny(unsafe_code)], Module
    │   ├── wire.rs            Drahtformat zwischen Shards (Borsh, Flags)
    │   ├── trace.rs           Spur-Hashes und Übergangssignaturen (BLS)
    │   ├── shard.rs           shard_loop: Eingangsprüfung, Forward,
    │   │                      Signieren, Session-Affinität, DA-Archiv
    │   ├── da.rs              DA-Archivierung (ErasureCoder, XOR-Parität)
    │   ├── standby.rs         Besetzung eines Pods: k Positionen, zwei in
    │   │                      Reserve, Übernahme und Epochenwechsel
    │   ├── zuteilung.rs       vom geprüften Epochenseed zur Besetzung:
    │   │                      die Verbindung zum Epochen-Scheduler
    │   ├── coordinator.rs     coordinator_loop: Sitzungen nebeneinander,
    │   │                      Dispatch, PoI-Bündel-Aggregation
    │   └── main.rs            myl-pod-node-CLI
    └── tests/
        ├── pod_e2e.rs         Akzeptanztest: Determinismus, Bitgleichheit,
        │                      Manipulationserkennung
        ├── adversarial.rs     böswillige Nachbarn und verstümmelte Spuren
        ├── layer_granular.rs  variable Knotenzahl, Zuschnittsinvarianz
        └── koordinator_byzantinisch.rs
                               ein Koordinator, der falsch aggregiert
```

## Changelog

### v0.86.4 (2026-12-13, `myl-dispatcher` 0.11.5): Der ganze Speicher einer NVIDIA-Karte

- 📌 **Befund vom Miettag auf Entity (Block D):** Unter Linux stand bei jeder NVIDIA-Karte im Plan „nicht erkannt“ für den Speicher. `erhebung.rs` las das Ganze nur aus `sysfs` (`mem_info_vram_total`), das schreibt nur AMD. Geplant wurde mit dem Freien (aus `nvidia-smi`), also ohne Folge für die Belegung, aber die Anzeige war falsch.
- Jetzt fragt die Erhebung `nvidia-smi` auch nach `memory.total` (`NvidiaZeile::gesamt_bytes`); bei CUDA kommt das Ganze von dort, wenn `sysfs` nichts hat. Auf Entity: „22,5 GiB, frei 22,1 GiB“ je RTX 3090 Ti.
- Probe `das_freie_einer_nvidia_karte_findet_ihre_adresse` liest jetzt vier Felder; eine Zeile ohne das Ganze fällt weg statt mit geratenem Wert. Gegenprobe: das Ganze aus dem Freien gelesen, rot. Clippy `-D warnings` sauber, 50 Tests grün.
- ⚑ Fassung noch nicht gehoben (wie bei SHARED_TYPES, NODE, TESTCLIENT vom selben Tag); kommt mit dem nächsten Commit.

### v0.86.3 (2026-12-09): `serde` 1.0.230 (`myl-dispatcher` 0.11.4, `myl-pod` 0.77.3)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.86.2 (2026-12-08): Der Rand vor dem Wechsel in SHARED_TYPES (`myl-pod` 0.77.2)

- `einreichen_ab`, `EINREICHEN_RAND_DREISSIGSTEL` und `EINREICHEN_RAND_MS` liegen jetzt in `myl_types::freigabe` und werden von `podwerk` weitergeführt: Der Knoten rechnet daraus den Annahmeschluss (D5 Teil 3, 120 s vor dem Buchschluss), und beide sollen denselben Buchschluss sehen.
- `trainingswerk::Werkfehler` (ein Alias ohne Nutzer) entfernt.

### v0.86.1 (2026-12-07): Ein Stapel ohne Ergebnis je Nachricht gilt als gescheitert (`myl-pod` 0.77.1)

- `pump_stapel` prüft, dass je Nachricht genau ein Ergebnis zurückkommt, bevor es beide Reihen paart; sonst gilt der Durchlauf als gescheitert wie bei einer Ablehnung. `zip` hörte an der kürzeren Seite auf, und eine Nachricht ohne Ergebnis wäre still aus der Spur gefallen. Durch die Sammelstelle kommt heute je Nachricht genau eines; die Prüfung hält das fest.
- `serde_json` 1.0.157 wegen RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659: Ein `RawValue` aus einer Map wurde nicht geprüft, eine Eingabe über `RawValue` umging die Tiefengrenze und konnte den Stapel sprengen, und `bool` als Schlüssel einer Map ergab eine Fehlermeldung aus ungültigem UTF-8. cargo-deny war damit rot. Der eigene Code nutzt weder `RawValue` noch Maps mit `bool` als Schlüssel. Geändert haben sich nur die Sperrdateien von `myl-pod` und `myl-dispatcher` (0.11.3).

### v0.86.0 (2026-12-07): Ein Pod rechnet nur in der Epoche seiner Zusage, Übergabe mit Präfix (`myl-pod` 0.77.0)

- ⛔️ **Entscheidung 5, Teil 1:** Ein anonymer Auftrag rechnet nur im Pod und in der Epoche seiner Zusage (`Klartextwerk::rechne_gebunden`, `Ortsfrage::AnonymStarten` mit `pod` und `epoche`). Steht das Podbild in einer anderen Epoche oder ist der kanonische Pod der Sitzung ein anderer, wird nicht gerechnet. 📌 Bis dahin rechnete der Pod der neuen Epoche einen Auftrag, dessen Epoche im Lauf endete, ganz neu (Fund 649), ohne dass ihn jemand bezahlt hatte, und buchte ihn in sein Buch; die Bindung kürzte dort jede Gutschrift der Gruppe. Der Neubeginn gilt nur noch für ungebundene Läufe.
- ⚑ **Am Epochenende** hält der Koordinator wie bisher an (Fund 726), gibt jetzt aber wie bei einem Abbruch das bis dahin Gerechnete zurück, noch nicht angehängt. Ein gebundener Lauf beansprucht es an der kürzeren Seite der Zwillinge und endet mit `Gebunden::Epochenende(token)`; ein ungebundener schneidet bei null, und der Pod der neuen Epoche rechnet wie bisher.
- ⚑ Der Shard gibt den Rest bis zum Epochenende als Stück hinaus, **nicht als letztes**, und lehnt das nächste ab. Der Klient übergibt dann mit Präfix (CLIENT 0.257.0).
- ⚑ **Teil 2, Präfix:** `Anfrageinhalt::praefix` kommt hinter den Prompt; das Präfix zählt zu den Prompt-Token, und jedes seiner Token muss im Wortschatz liegen (`Klartextwerk::token_gelten`), sonst liefe das Embedding aus seinem Bereich. Abgelehnt wird vor dem Rechnen.
- Proben: `am_epochenende_geht_der_rest_hinaus_und_dann_nichts`, `das_praefix_zaehlt_mit_und_liegt_im_wortschatz` (Shard) und mit echtem Modell `gebunden_endet_der_lauf_mit_der_epoche_und_das_praefix_rechnet_bitgleich_weiter`: Der gebundene Lauf endet am Rand mit einem Anfang der Antwort, eine Zusage der vergangenen Epoche rechnet nichts, und mit Präfix kommt zusammen **genau die Antwort ohne Wechsel** (40 Token).

### v0.85.1 (2026-12-07): Proben mit dem Lebenszeichen im Podbild (`myl-pod` 0.76.1)

- `podwerk_epochenwechsel` baut `Podmitglied` mit `stimme: 0` (SHARED_TYPES 0.86.0); der Pod liest das Feld nicht.

### v0.85.0 (2026-12-07): Der Shard nennt seinen Prüfschlüssel (`myl-pod` 0.76.0)

- ⚑ Die Auskunft `Ortsfrage::Gegenstelle` trägt den ML-DSA-87-Prüfschlüssel der Epoche mit (`Punktauskunft`: Endpunkt, Punkt, Kapselpunkt, Prüfschlüssel). Der Shard unterschreibt seine Kapseln damit, der Knoten verbürgt ihn in der Ankündigung (NETWORKING 0.34.0, Durchsicht der Sicherheit S1). Ohne ihn liesse sich keine Antwort des Shards mehr öffnen, denn jede Kapsel wird jetzt geprüft.
- Proben nehmen den Punktsatz aus `Epochenschluessel::gegenpunkte`.

### v0.84.1 (2026-12-07): Das Buch des Shards hält nur die letzten Epochen, der Koordinator liest es begrenzt (`myl-pod` 0.75.1)

- ⛔️ **Durchsicht der Sicherheit:** Das Buch der Stufe 4 (`paesse`, `abgeschlossen`, `segmente`, `geschlossen`, `unterschrieben`, `in_teilen`) wurde nie gekürzt.
  - Es wuchs mit jeder Sitzung und jeder Epoche, auch im ehrlichen Betrieb; an der ersten Position mit rund 1,5 KiB je Segment.
  - Ein Koordinator konnte `in_teilen` mit angefangenen Sitzungen füllen, ohne Grenze.
- Jetzt hält der Shard `BUCH_EPOCHEN_BEHALTEN` (3) Epochen hinter der jüngsten, die ein Buchschlüssel nannte, und weist eine ältere ab.
  - Das ist sicher, weil die Kette ein Bündel nur in seiner eigenen Epoche und je Epoche und Pod einmal annimmt.
  - Pässe einer abgeschlossenen Sitzung fallen mit dem Buch ihrer Epoche, die einer nie abgeschlossenen der Reihe nach, höchstens `PAESSE_SITZUNGEN_HOECHSTENS` (65 536) Sitzungen. Eine Nachricht des Pods trägt keine Epoche.
  - 📌 Die erste Fassung band die Pässe an die jüngste bis dahin gesehene Epoche. Ein frischer Shard (null) oder einer, der Epochen nicht auf Position stand, verlor beim ersten Abschluss die Pässe genau der Sitzung, die er abschliessen sollte. Gefangen von `tests/buch_im_shard.rs` (`zwei_ortsdienste_ein_buendel_aus_dem_buch`), bevor es einen Lauf erreichte.
  - Höchstens `IN_TEILEN_HOECHSTENS` (1024) Sitzungen zugleich in Teilen.
- Probe: `das_buch_vergisst_vergangene_epochen`.
- **Koordinator, `buch_holen`:** blätterte, solange die erste Position Seiten lieferte. Eine erste Position, die eine riesige Gesamtzahl nennt, hielt die Schleife fest und füllte den Speicher. Jetzt höchstens `MAX_SEGMENTE_JE_BUENDEL`, und nie mehr Segmente als die genannte Gesamtzahl.

### v0.84.0 (2026-12-07): Das Buch im Shard, ein Bündel je Pod und Epoche (`myl-pod` 0.75.0)

- ⛔️ **Fund 743, geschlossen (Stufe 4):** Zwei Ortsdienste über demselben Pod (Tür und Einstieg) bauten zwei Bündel. Die Shards unterschrieben beide, eines gewann, und die Arbeit des anderen kam in keines. Ein Shard prüfte nur, ob der Anspruch zur Segmentzahl passt, und die nannte der Koordinator.
- **Jeder Shard führt ein Buch** (`shard::Buch`):
  - Er bucht jeden Pass, den er selbst gerechnet hat.
  - Eine Sitzung kommt erst ins Buch, wenn ein Koordinator sie geliefert hat (`Shardanfrage::Abschliessen`, Marke 13), mit der Zahl ihrer Pässe. Die Pässe `0..n` muss der Shard alle gerechnet haben.
  - Eine angehaltene Sitzung (Fund 726) wird nie abgeschlossen und kommt in kein Bündel.
  - Der Schnitt eines Zwillings ersetzt den Abschluss. Eine Sitzung gehört nie zu zwei Büchern.
- **Die erste Position hält die Segmente jeder abgeschlossenen Sitzung.**
  - Aus ihrem Buch baut jeder Ortsdienst dasselbe Bündel (`Shardanfrage::Buch`, Marke 14, in Seiten zu 512; `Coordinator::buendel_aus_dem_buch`).
  - Die erste Abfrage schliesst das Buch. Was danach geliefert wird, kommt in kein Bündel dieser Epoche, und das Bündel bleibt dasselbe.
  - Ablage der Spuren und Blätter für Differenzbeweise kommen aus derselben Folge.
- **Unterschrieben wird je Epoche und Pod höchstens ein Bündel.**
  - Dasselbe noch einmal ergibt dieselbe Unterschrift. Ein anderes wird abgelehnt.
  - Jede Sitzung des Bündels muss mit genau ihrer Segmentzahl im Buch stehen.
  - Die erste Position baut das Bündel aus ihrem Buch nach (`coordinator::buendel_passt_zu`).
  - Ohne Sitzungsliste wird nicht unterschrieben.
  - ⚠️ Ein Shard hinter der ersten Position, der eine Sitzung gar nicht kennt, lässt sie gelten. So ist der Vertreter gestellt, der später dazukam. Gegen eine erfundene Sitzung stehen dann die erste Position, die Zwillinge und die Bezahlung der Kette.
- Der Koordinator meldet jede gelieferte Sitzung allen Shards zugleich: nach einem ganzen Lauf, nach dem Anhängen eines bezahlten Teils, nach dem Kürzen auf die Seite des Zwillings und nach dem Erben.
- 📌 **In Teilen an die erste Position** (`coordinator::abschluss_teile`, höchstens `ABSCHLUSS_TEIL_BYTES` = 2 MiB je Teil, Feld `ab`). Bei der Prüfung vor dem Netzlauf gefunden: Eine Sitzung mit 6 000 Pässen beim 35B trägt über 10 MB Segmente, mehr als eine Anfrage über das Netz (4 MiB). In einem Stück wäre sie nie abgeschlossen worden. Die erste Position sammelt lückenlos ab 0 und schliesst ab, sobald alle Pässe da sind (`ShardNode::abschliessen_teil`); ein Teil mit Lücke verwirft das Gesammelte.
- `CompletedSegment` ist Borsh, PartialEq und Eq. `blaetter_aus` ist öffentlich.
- Die Zeile des Ortsdienstes nennt Segmente und Sitzungen aus dem Buch und die eigenen.
- **Probe** `tests/buch_im_shard.rs`, mit dem echten Modell über vier Shards:
  - Zwei Ortsdienste bauen dasselbe Bündel mit den Sitzungen beider. Die Unterschrift gilt gegen die Mitglieder.
  - Eine nie gelieferte Sitzung kommt nicht hinein, und eine nach dem Schliessen gelieferte ändert nichts.
  - Eine erfundene Sitzung, eine aufgeblasene Segmentzahl und ein zweites Bündel derselben Epoche unterschreibt kein Mitglied.
  - Abschliessen geht nur für Gerechnetes und nicht in zwei Büchern.
  - Eine Sitzung kommt in Teilen an, ein Segment je Teil; eine Lücke wird abgelehnt.
- `koordinator_byzantinisch::ein_mitglied_unterschreibt_keinen_falschen_anspruch` prüft den Anspruch an einem Shard hinter der ersten Position, je Versuch an einem frischen. Dazu: kein zweites Bündel, keines ohne Sitzungsliste.
- Belegt: `cargo test` rc=0 (alle 28 Ziele), Clippy rc=0.

### v0.83.0 (2026-12-06): Ein abgebrochener Lauf wird bezahlt und an der kürzeren Seite geschnitten (`myl-pod` 0.74.0)

- ⚑ **Regel des Projektinhabers (2026-12-06):** Ein Lauf, den der Nutzer anfing und vorzeitig beendete, wird vergütet. Nur wenn der Pod die Rechnung nicht abschliessen kann, zahlt der Nutzer nichts.
- **Abbruch mit Bezahler:**
  - Der Ortsdienst nimmt `Ortsfrage::Abbrechen` an und ruft `Rechenwerk::abbrechen_bezahlt`.
  - Der Koordinator behält den abgebrochenen Teil, statt ihn zu verwerfen. `Lauf::teil` trägt die Segmente ab Position 0, noch nicht angehängt, und `token` die Token bis dahin.
  - Das Podwerk wartet dann auf beide Zwillinge und schneidet an der kürzeren Seite (`Podwerk::schneiden`). Beide beanspruchen genau diese Pässe (`Coordinator::teil_anhaengen`). Ein Zwilling, der schon zu Ende rechnete, wird darauf gekürzt (`Coordinator::sitzung_kuerzen`).
  - Die Antwort hat die Token bis zum Schnitt. Ihre Sitzungen gleichen sich im Bündel, und kein Zwilling gerät in einen Vorbehalt.
  - Kein Neubeginn im Pod der nächsten Epoche.
- **Abbruch ohne Bezahler:** Fällt die Leitung einfach zu (Fund 730), wird weiter nichts beansprucht.
- **Pod scheitert:** Er liefert kein Token, wie bisher. Kein Teil wird beansprucht, und die Tür bucht nichts ab.
- ⚑ **Fund 747, Pod-Seite:** Die Antwort nennt die Epoche des Koordinators, der geliefert hat. Rechnet nach einem Wechsel der Pod der neuen Epoche (Fund 649), ist es dessen Epoche; bisher wurde sie verworfen.
- Die Antwort nennt ihre Pässe (`durchlaeufe`). Bei einer fertigen Antwort ist das der Preis aus Prompt und Token.
- Hilfen: `coordinator::token_zu_paessen`, `sitzung_und_position`, `segment_kennung`, `Podwerk::segmente_der_sitzung`.
- Proben:
  - `podwerk_epochenwechsel::ein_bezahlt_abgebrochener_lauf_wird_an_der_kuerzeren_seite_geschnitten` (zwei Zwillinge, einer dreimal so langsam);
  - Gegenprobe `ein_abbruch_ohne_bezahler_beansprucht_nichts`;
  - `coordinator::tests::paesse_token_und_kennung`.

### v0.82.1 (2026-12-06): Die Paarwahl aus `myl-types` (`myl-pod` 0.73.1)

- `podwerk::paar_waehlen` ruft `myl_types::relais::paar_zulosen` (Fund 746): Gateway, Kette und Mitglieder losen dasselbe Paar wie der Ortsdienst. Verhalten unverändert; die Proben in `podwerk` gelten weiter.

### v0.82.0 (2026-12-06): Ein Shard unterschreibt nur, was er selbst gebaut hat (`myl-pod` 0.73.0)

- ⛔️ **Fund 744, schwerwiegend:** `ShardNode::signiere_buendel` nahm eine fertige Botschaft als Bytes und prüfte nur zwei Zahlen, die daneben mitkamen (`vtfe` gegen `segmente`). Der Schlüssel des Shards ist der Konsensschlüssel des Miners, und die Anfrage erreichte ihn über jeden Knoten aus dem Netz: Wer fragte, bekam jede Botschaft unterschrieben, die nur BLS verlangt. Stimmen, Prüfpunkte und Doppelbelege verlangen zusätzlich ML-DSA-87 und waren nicht betroffen; ein Bündel schon. Ein Fremder konnte für einen Pod ein vollständig unterschriebenes Bündel mit erfundener Arbeit bauen, und dessen Stichprobe traf die ehrlichen Mitglieder. Jetzt kommt das Bündel als Struktur (`Shardanfrage::UnterschreibeBuendel`, Marke 12, angehängt); der Shard prüft Deckel, Liste der Sitzungen und Anspruch und unterschreibt `poi_botschaft::bundle_message` über genau diese Felder. `Shardanfrage::Unterschreibe` (Marke 3) lehnt jeder Shard ab; die Variante bleibt, weil die Marken Protokollvertrag sind. Eine Methode, die fremde Bytes unterschreibt, gibt es nicht mehr.
- ⛔️ **Fund 743 (Teil):** Der Ortsdienst legt seine Spuren nicht mehr ab, wenn die Kette sein Bündel ausdrücklich abweist (etwa „für diesen Pod liegt schon ein Bündel vor“). Im Podlauf vom 2026-12-06 tat das ein zweiter Ortsdienst, und Mitglieder lieferten danach aus seiner Ablage. Ohne Antwort (Netz, Frist) wird weiter abgelegt.
- Proben: `ein_mitglied_unterschreibt_keinen_falschen_anspruch` prüft jetzt auch, dass die Unterschrift genau für das geprüfte Bündel gilt und für eines mit anderer Wurzel nicht, und dass über dem Deckel der Kette nicht unterschrieben wird.

### v0.81.0 (2026-12-06): Die Stückfrist aus den gemeinsamen Typen (`myl-pod` 0.72.0)

- `anonym::STUECK_FRIST` ist jetzt eine Wiederausfuhr von `myl_types::freigabe::STUECK_FRIST` (Fund 736): Der Knoten des Pods wartet seitdem so lange auf ein Stück wie der Shard selbst. Wert und Verhalten des Shards unverändert.

### v0.80.0 (2026-12-05): Anonyme Aufträge in Stücken (`myl-pod` 0.71.0)

- ⚑ **`anonym`** (Konzept getrennte Kenntnis vom 2026-12-05, Auftrag des Projektinhabers): Der Shard öffnet den Einweg-Umschlag, prüft die Prompt-Token dreifach (offen, versiegelt, selbst gezählt), die gesalzene Bindung und eine Wiedereinspielung je Epoche, und rechnet im Klartext. Die Antwort geht in Stücken zu 16 Token, jedes für den Rückweg des Nutzers versiegelt; das letzte trägt die Endmarke und das Segment.
- ⚑ **Höchstens ein Stück voraus:** `coordinator::Fluss` hält den Lauf nach dem Vorfüllen und nach jedem Token an, bis das nächste Stück bestellt ist; ohne Bestellung endet er nach `FREIGABE_FRIST`.
- `Klartextwerk::rechne_mit_fluss`, `prompt_token`, `text`; `Abweisungsgrund::PromptTokenFalsch`, `Wiedereinspielung`; `Ortsdienst` nimmt `AnonymStarten` und `AnonymWeiter`.
- Proben: Stücke der Reihe nach mit Endmarke und höchstens eines voraus; falsch gezählte Prompt-Token, falsche Bindung und Wiedereinspielung rechnen nichts.

### v0.79.0 (2026-12-05): Die Antwort geht versiegelt zurück (`myl-pod` 0.70.0)

- ⚑ `Entsiegelndes` versiegelt jedes Ergebnis auf demselben Kanal zurück, über den der Prompt kam (`Inferenzantwort::Versiegelt`, Umschlag mit X25519 und ML-KEM-1024); Ablehnungen tragen keinen Inhalt und bleiben offen. 📌 Bis dahin ging die Antwort offen hinaus und war nur durch den Transport geschützt, über TCP mit Noise allein durch X25519: Wer mitschnitt, hätte Antworten gelesen, sobald X25519 fällt, Prompts nicht. Geht das Versiegeln nicht, geht eine Ablehnung hinaus (`NichtVersiegelbar`), nie Klartext.
- Probe: Der Text der Antwort steht nicht im Umschlag, der Fragende öffnet ihn genau einmal. Mit dem echten Modell (`sparrow`) über zwei Prozesse: Die Antwort kommt geöffnet an der Tür an.

### v0.78.0 (2026-12-04): Der Endpunkt des Knotens aus beiden Schlüsseln (`myl-pod` 0.69.0)

- `--knotenschluessel`: Der Endpunkt folgt aus BLS und ML-DSA-87, beide aus dem Material der Datei wie im Knoten (`Schluesselbund::aus_ausgangsmaterial`). Die Ankündigungen der Gegenstelle prüfen beide Unterschriften. Proben angepasst.

### v0.77.1 (2026-12-04): `pin-project-lite` 0.2.19 (`myl-pod` 0.68.1)

- `pin-project-lite` 0.2.17 ist zurückgezogen (wie alle Fassungen vor 0.2.19), cargo-deny war damit rot; jetzt 0.2.19.
- Dazu ML-KEM-1024 über `myl-siegel` 0.5.0 (NETWORKING 0.31.0); Proben ohne Netz gegen das Lager grün.

### v0.77.0 (2026-11-26): Die Einmessung lässt sich über die Umgebung abschalten (`myl-pod` 0.68.0)

- `myl-shard` liest neben `--ohne-einmessung` auch `MYL_EINMESSUNG=aus`. Der Knoten startet seine Shards selbst und reicht nur `--rechenwerke` durch, die Umgebung erben sie; so lässt sich in einem Netzlauf mit Karten die Einmessung gegen eine feste Schwelle `MYL_GPU_AB` messen (Abstimmung der Karten, Festlegung des Projektinhabers vom 2026-11-26: Beschleuniger zuerst, die CPU als Rückfall). Der Auftragslauf des Testclients setzt beides mit `--ohne-einmessung` und `--gpu-ab` (TESTCLIENT 0.79.0). Am Rechenweg ändert sich nichts.

### v0.76.0 (2026-11-25): Eine aufgegebene Anfrage hält an (Fund 730, `myl-pod` 0.67.0)

- **Fund 730, im langen Auftragslauf vom 24. November:** Der Ortsdienst
  rechnete eine Anfrage zu Ende, auch wenn der Knoten nicht mehr wartete,
  und gab sie am Epochenwechsel noch an den Pod der neuen Epoche. Die letzte
  Runde des ersten Auftrags lief so 27 Minuten in den zweiten hinein, auf
  denselben Pods, und nahm ihm die Rechenzeit.
- **Eine Wache im Ortsdienst sieht alle 2 s nach der Leitung**
  (`LEITUNG_PRUEFEN`), solange eine Inferenz rechnet. Schliesst der Knoten
  sie, ruft er `Rechenwerk::abbrechen` (neu, Vorgabe: nichts), über das
  Entsiegelnde bis zum Podwerk.
- **Das Podwerk hält die Sitzung in jedem stehenden Koordinator an**, beider
  Zwillinge, und rechnet sie weder nach einer Neubesetzung noch im Pod der
  neuen Epoche neu. Neu `Coordinator::sitzung_abbrechen`: wie `anhalten`
  (Fund 726), nur für diese Sitzung; die übrigen rechnen weiter.
- **Proben:** `ortsdienst::tests::eine_geschlossene_leitung_bricht_die_rechnung_ab`
  und `tests/podwerk_epochenwechsel.rs` `eine_aufgegebene_anfrage_haelt_an`
  (40 Token zu 100 ms je Frage, Abbruch mitten im Dekodieren: keine Antwort,
  höchstens zwei Fragen danach). Gegenproben ohne Wache und ohne Abbruch im
  Koordinator sind rot.
- **Dazu die Probe zu Fund 729** in `tests/nachrechnen.rs` (siehe
  VERIFICATION 0.30.0).

### v0.75.0 (2026-11-24): Robust über Transportfehler und den Epochenwechsel (Funde 723 bis 726, `myl-pod` 0.66.0)

- **Gefunden im langen Auftragslauf vom 24. November:** Seit Fund 719 gab
  der Koordinator eine Runde nach jedem Transportfehler auf und rechnete sie
  von vorn. Am Anfang von Epoche 2 wurden die Stapel des Prefills (6 442
  Token) am Shard von Position 0 von Stapel zu Stapel langsamer, 7 bis 38 s,
  liefen in die Frist des Netzes, und jeder Neubeginn lief neben dem alten
  Lauf derselben Runde her (zwei Sitzungen mit derselben Eingabe im selben
  Pod). Die doppelte Last brachte die nächste Zeitüberschreitung; die Reserve
  übernahm, und der erste Auftrag endete mit „kein Pod hat gerechnet“. Bis
  Fund 719 fing das stille Einzelrechnen solche Fehler ab, falsch, aber
  robust.
- **Der Shard rechnet eine Anfrage einmal** (`ShardNode::einmal_rechnen`,
  in `bedienen` für `Rechne` und `RechneStapel`): Je Sitzung merkt er sich
  die zuletzt gerechnete Anfrage (Abdruck über alle Nachrichten), die Länge
  jedes beteiligten Speichers danach und die Antwort. Kommt dieselbe Anfrage
  wieder und hat keine ihrer Sitzungen seitdem gerechnet oder vergessen,
  geht dieselbe Antwort zurück, ohne den Speicher zu berühren; der Zustand
  schiebt sich nicht weiter (Fund 719 bleibt zu). Rechnet er sie noch, wartet
  die Wiederholung darauf (höchstens `EINMAL_WARTEN`, 120 s); Anfragen
  derselben Sitzung rechnen nicht mehr gleichzeitig. 📌 Bis hierher sah eine
  zweite Anfrage derselben Sitzung während einer Rechnung einen leeren
  Speicher („hinter dem Ende des KV-Speichers (0 Positionen)“, gesehen in der
  Gegenprobe). Die Zeitprobe läuft über `zeitprobe_bis` und ist unberührt.
- **Der Koordinator fragt nach einem Transportfehler dieselbe Anfrage noch
  einmal** (`WIEDERHOLUNGEN_NACH_TRANSPORTFEHLER`, 2), bevor er die Runde
  aufgibt; eine Antwort, auch eine Ablehnung, wird nie wiederholt.
- Proben: neu `einmal_rechnen` (2: dieselbe Antwort, kein verschobener
  Zustand gegen einen Maßstab-Shard, eine ältere oder andere Anfrage bleibt
  abgelehnt, nach dem Vergessen keine Wiederholung; drei gleichzeitige
  Wiederholungen schreiben den Speicher einmal fort); `stapel_transportfehler`
  verliert jetzt einen Stapel hinter Position 0 und erwartet keinen
  Neubeginn. Grün am sparrow und am 35B; Gegenprobe ohne `einmal_rechnen`
  rot (42 Positionen still einzeln nachgerechnet, „schon gerechnet“, „hinter
  dem Ende“). 📌 Die erste Fassung beider Proben wiederholte nur Stapel ab
  Position 0, wo eine Sitzung ohnehin neu beginnt (Fund 709), und blieb in
  der Gegenprobe grün.
- Abgleich mit dem Whitepaper: Kap. 6 verlangt Bitgleichheit und eine Spur
  je Segment; eine Wiederholung liefert dieselben Bytes und dieselbe
  Unterschrift und rechnet nichts. Die Reserve (6.8) übernimmt bei einem
  Shard, der fort ist, nach höchstens drei Versuchen.
- ⛔️ **Fund 724: Die Spur sagt, für welche Ebene eine Nachricht ist**
  (`ShardNode::spur_passt`, einzeln und im Stapel, vor jedem Speicher). Im
  fünften Kurzlauf vom 24. rechnete der Koordinator von Epoche 2 bis in
  Epoche 5 weiter; die Knoten seiner alten Mitglieder reichten an den Shard
  weiter, den sie jetzt hatten (k8: in Epoche 2 die Ebenen 9 bis 19, in
  Epoche 3 die Ebenen 0 bis 13), und der rechnete die Nachricht an der
  falschen Stelle des Modells. 14 538 Relais an k8, die Antworten wuchsen in
  24 Minuten auf 4 MiB, bis die Leitung sie abwies („Nachricht mit
  4194474 Bytes ist zu gross“). Bis hierher fiel so etwas nur auf, wenn
  zufällig das Embedding fehlte. Jetzt gilt: Ein Token-Eingang hat keine
  Spur, eine Aktivierung für einen Shard ab Ebene `L` genau `L` Einträge.
  Probe `eine_nachricht_fuer_eine_andere_ebene_wird_abgelehnt`; die von Hand
  gebauten Nachrichten in `adversarial` und `einmal_rechnen` tragen jetzt
  die Spur ihrer Ebene. Abgleich mit dem Whitepaper: Die Spur je Ebene
  (6.6) war schon da; neu ist nur, dass der Shard ihre Länge prüft, so
  unterschreibt er keinen Übergang an der falschen Stelle.
- **Fund 725: Die Wiederholung einer verlorenen Runde geht als Stapel**
  (`Coordinator::rechne`). Bis hierher ging sie Token für Token, damit sie
  auch über einen Shard trägt, der den Stapel nicht kennt (Fund 650); das
  tut heute `stapel_rechnen` selbst. Token für Token kostet eine Runde je
  Token und Shard: Im sechsten Kurzlauf vom 24. rechnete eine am Wechsel
  verlorene Runde (4 693 Prompt-Token) 15 bis 21 Minuten über den alten Pod
  weiter, neben dem Pod der neuen Epoche, ehe das Podwerk den Auftrag
  weitergeben konnte, und die ganze Epoche 2 brachte keine Runde zu Ende.
  Probe `die_wiederholung_einer_verlorenen_runde_geht_als_stapel` (Gegenprobe
  mit der alten Wiederholung rot: kein Stapel).
- ⚑ **Fund 726: Beim Epochenwechsel hält der Lauf der alten Epoche an**
  (`Coordinator::anhalten`, Entscheidung des Projektinhabers vom 24.).
  Solange ein Lauf rechnet, sieht in `ueber_pod` ein Wächter alle
  `EPOCHE_PRUEFEN` (2 s) im Podbild nach der Epoche; ist sie vorbei, hält er
  den Koordinator an: Jede weitere Frage an einen Shard scheitert sofort
  ohne Wiederholung, der Lauf wird nicht neu gerechnet, und das Podwerk gibt
  den Auftrag an den Pod der neuen Epoche (Fund 649). Das Ende des Laufs
  weckt den Wächter über einen Kanal, ohne Wartezeit. 📌 Bis hierher
  rechnete ein Lauf der alten Epoche weiter, bis er von selbst scheiterte:
  im sechsten und siebten Kurzlauf 13 bis 21 Minuten neben dem Pod der neuen
  Epoche, der unter dieser Last in Epoche 2 und 3 keine Runde zu Ende
  brachte. Probe `beim_epochenwechsel_haelt_der_alte_lauf_an` (alte
  Mitglieder rechnen langsam weiter; dieselbe Antwort vom neuen Pod, der
  alte bekommt höchstens 17 Fragen); Gegenprobe ohne Wächter rot: 150
  Fragen, 48 statt 4 s. 📌 Die erste Fassung fragte „Die Hauptstadt von
  Frankreich ist“ mit Shards vom Deckel 4 und blieb in der Gegenprobe grün;
  jetzt zählt der Prompt 40 Token weit. Abgleich mit dem Whitepaper (4.2):
  „Pod-Wechsel … werden nur bei Ausfall oder Epochenwechsel ausgelöst“; am
  Wechsel zieht die Sitzung in den neuen Pod, der alte bedient sie nicht
  weiter.

### v0.74.0 (2026-11-23): Die Abweichung der Zwillinge, gefunden (Fund 719, `myl-pod` 0.65.0)

- **Der Hergang**, aus der Mitschrift der Zwillinge (0.73.0) und den
  Relaisprotokollen des Kurzlaufs: Der Shard des Lügners rechnete einen
  Stapel, die Antwort ging verloren („unexpected end of file“), und
  `stapel_rechnen` fiel bei **jedem** Fehler darauf zurück, die Nachrichten
  einzeln neu zu rechnen, ohne eine Zeile. Der Shard nahm die schon
  gerechneten Positionen ein zweites Mal an. Beim Netzmodell schiebt das den
  rekurrenten Zustand der linearen Attention ein zweites Mal weiter
  (gemessen: eine wiederholte Position, danach eine andere Ausgabe; beim
  0,6B mit reiner Attention dieselbe). Die Abweichung ist klein, nach rund
  250 Token lieferten die Zwillinge verschiedene Token.
- **Behoben, zweifach:**
  1. `stapel_rechnen` rechnet nur nach einer **Ablehnung** des Shards
     (`Shardantwort::Fehler`: nichts gerechnet) einzeln; ein Transportfehler
     lässt die Runde sichtbar scheitern, und der Auftrag wird nach dem
     Vergessen der Sitzung einmal neu gerechnet (Fund 654).
  2. Der Shard nimmt nur **genau die nächste Position** an; eine schon
     gerechnete lehnt er ab („ist schon gerechnet“), sein Zustand bleibt.
     Auch eine Wiederholung nach einem verschluckten `SitzungVergessen`
     läuft damit nicht mehr still auf altem Zustand.
- Proben: `tests/stapel_transportfehler.rs` (ein Weg rechnet den Stapel und
  meldet dann einen Transportfehler: kein stilles Einzelrechnen, der Lauf
  gilt als wiederholt, dieselben Token; am 0,6B und am 35B grün;
  Gegenprobe mit dem alten Rückfall rot), `adversarial.rs` um die
  schon gerechnete Position.

### v0.73.0 (2026-11-23): Die Mitschrift der Zwillinge (`myl-pod` 0.64.0)

- **Anlass:** In der Simulation vom 20. November rechneten die Zwillinge
  einmal verschieden (436 gegen 419 Token bei gleichem Deckel), und aus der
  Zeile je Runde ließ sich nicht sagen, warum.
- **Jetzt trägt die Zeile je Pod und Runde** Sitzung, Deckel, einen Abdruck
  der Eingabe und der Ausgabe (`abdruck_der_token`, acht Byte SHA-256) und,
  ob der Auftrag nach einer verlorenen Runde wiederholt wurde
  (`Lauf::wiederholt`, neu). Der Auftragslauf vergleicht die Paare selbst.
- **Erster Befund damit (Kurzlauf vom 23.):** Epoche 1, Sitzung 2, gleiche
  Eingabe, gleicher Deckel, keine Wiederholung, Pod 0 248 Token in 415 s,
  Pod 1 254 in 216 s. Ausgeschlossen: Stapel über Sitzungen (am 35B
  bitgleich, `stapel_ueber_sitzungen_rechnen_bitgleich` und neu
  `ein_langer_prefill_neben_einem_decode_rechnet_bitgleich`), die Zeitprobe
  (eigener KV-Speicher), ein Wechsel der Besetzung. Beide Fälle hatten den
  Lügner im langsameren Pod und ein abgebrochenes Relais zu ihm („unexpected
  end of file“); im zweiten Kurzlauf sah der Koordinator denselben Abbruch,
  rechnete neu, und die Zwillinge waren einig. Offen.
- Proben: `der_abdruck_unterscheidet_laeufe`,
  `ein_langer_prefill_neben_einem_decode_rechnet_bitgleich` (am 35B 53 s).
- `MAX_ABGESCHLOSSENE` ist jetzt `myl_types::MAX_SEGMENTE_JE_BUENDEL`:
  dieselbe Zahl, die die Kette je Bündel durchsetzt (CONSENSUS 0.92.0).

### v0.72.2 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Neu für die Entwicklung im Kopf: warum in `myl-pod` `cargo test --no-run` baut und nicht `cargo build` (das Merkmal `pruefnetz`).
- Am Code nichts geändert.

### v0.72.1 (2026-11-18): Die Messung zu Fund 655 steht in der Liste der CI

- `tests/zeitprobe_messung.rs` (seit 0.71.1, mit `#[ignore]`) steht jetzt in
  `grosse_proben` von `.github/ci/kisten.sh`. 📌 Die Vorprobe der CI
  (`kisten.sh wache`) verlangt das für jede ausgeschaltete Probe und wäre
  beim nächsten Push rot geworden; gefunden vor dem Commit.

### v0.72.0 (2026-11-18): Der Rand vor dem Wechsel ist gemessen statt ein Sechstel (`myl-pod` 0.63.0)

- ⚑ **`einreichen_ab`: ein Dreißigstel der Epoche, nie unter 30 s, nie über
  ein Sechstel.** 📌 Bis hierher reichte der Pod fest im letzten Sechstel
  ein; was danach gerechnet wurde, stand in keinem Bündel (bis zu einem
  Sechstel der Arbeit ohne Vergütung). Gemessen im gezielten Auftragslauf vom
  2026-11-17 unter Last 22, mit laufenden Runden: acht Bündel in 0,4 bis
  4,2 s unterschrieben und abgegeben, in der Kette 1 bis 3 Blöcke danach.
  Die 30 s sind rund das Siebenfache davon; bei schnellem Blocktakt (60 ms im
  Podlauf, ein Dreißigstel wären 3,6 s) bleibt es beim Sechstel.
- **`Blocktakt`**: Die Blockzeit misst der Pod selbst aus den Höhen, die er
  alle 3 s sieht, über mindestens 20 Blöcke; das Podbild nennt sie nicht, und
  ein Feld dafür hätte die Leitungsform geändert. Ohne Messung (kurz nach dem
  Start, nach einem Neustart der Kette) gilt das Sechstel.
- Proben `der_rand_ist_ein_dreissigstel_und_nie_unter_dreissig_sekunden`
  (600 ms: 60 Blöcke; Testnetz 2 s: 60; 400 ms: 75; 60 ms: das Sechstel;
  durchgemustert, dass der Rand nie unter 30 s fällt, ausser am Sechstel)
  und `der_blocktakt_misst_ueber_zwanzig_bloecke`.
- Whitepaper: ohne Aussage zum Zeitpunkt des Einreichens; keine Abweichung.

### v0.71.1 (2026-11-17): Was ein kleiner Bereich unter der Zugabe versteckt (`myl-pod` 0.62.1)

- Messung `tests/zeitprobe_messung.rs` (ausgeschaltet, von Hand mit
  `--ignored`): echte Shards mit 1, 2 und 4 Ebenen und mit Kopf, Zeitproben
  von 64, 512 und 2048 Positionen, je die kürzeste von drei; dazu die
  kleinste Ansage, mit der ein Shard nach der Frist des Knotens durchkommt
  (Zugabe 2 s, Probe `clamp(2 s / Z, 64, 2048)`). Auf dieser Maschine
  (M5 Pro, ruhig):

  | Bereich | 4B je Token | 35B je Token | kleinste Ansage (35B) |
  |---|---|---|---|
  | 1 Ebene | 0,76 bis 0,85 ms | 0,95 ms | jede, auch null |
  | 2 Ebenen | 1,5 bis 1,7 ms | 1,9 ms | rund ein Viertel |
  | 4 Ebenen | 3,1 bis 3,5 ms | 3,6 ms | ein Drittel |
  | 1 Ebene mit Kopf | 5,2 ms | 6,9 bis 7,1 ms | ein Drittel |

  Verstecken lässt sich je Shard höchstens Zugabe/2048 ≈ 0,98 ms je Token
  über der Frist; das reicht genau für eine Ebene dieser Modelle auf dieser
  Maschine. Die Rechnung selbst hat eine Probe
  (`die_kleinste_ansage_folgt_der_frist`).

### v0.71.0 (2026-11-17): Eine Neubesetzung behält die Arbeit der Epoche (`myl-pod` 0.62.0)

- ⚑ **Der neue Koordinator erbt die Segmente des alten.** Kommt mitten in
  der Epoche eine Runde leer zurück, besetzt der Ortsdienst den Pod neu.
  📌 Bis hierher leerte er dafür den Platz, und alles, was der Pod in dieser
  Epoche schon abgeschlossen hatte, ging verloren: gerechnet, ausgeliefert,
  nie vergütet, und dem Zwilling fehlten diese Sitzungen im Vergleich.
  Jetzt baut `neu_besetzen` unter der Schreibsperre einen neuen Podstand,
  und `Coordinator::segmente_erben` übernimmt die Segmente des alten vorn,
  in ihrer Folge, samt der Zahl der verworfenen; dazu der Vermerk, ob schon
  eingereicht ist (sonst ginge ein zweites Bündel derselben Epoche hinaus).
  Geerbt wird nur von demselben Pod in derselben Epoche mit denselben
  Zuschnitten. Scheitert der Neubau, bleibt der alte stehen.
- ⚠️ Vertritt danach die Reserve eine Position, nennt das Bündel sie für die
  ganze Epoche (das Format kennt keinen Vertreter ab einem Segment). Der
  Ausgefallene verliert so seinen Beitrag davor; vorher verloren ihn alle.
- Proben in `tests/neubesetzung.rs` am 0,6B: Ein Neuer, der erbt und dann
  die zweite Sitzung rechnet, baut dasselbe Bündel wie ein Koordinator mit
  beiden Sitzungen (Wurzel, Ausgabenwurzel, Sitzungen, vTFE); Gegenprobe
  ohne Erben mit weniger Segmenten und anderer Wurzel, dazu eine Mutation
  (Erben ohne Übernahme), die rot wird. Andere Epoche und andere Zuschnitte
  werden nicht geerbt.
- Nebenbei: Der Kommentar von `verworfene_segmente` stand über
  `vertreter_setzen`.

### v0.70.1 (2026-11-17): Das Einreichen nennt seine Dauer (`myl-pod` 0.61.1)

- Die Zeile „Bündel der Epoche …“ nennt jetzt, wie lange Unterschreiben und
  Abgeben dauerten und wie viele Blöcke vor dem Wechsel das Einreichen
  begann. Damit misst jeder Lauf, ob der Rand von einem Sechstel der Epoche
  kürzer sein kann, auch unter Last; geändert ist der Rand nicht.

### v0.70.0 (2026-11-17): Der Pod hält den Höchstbetrag eines Auftrags ein (Fund 711, `myl-pod` 0.61.0)

- ⚑ **Nur der Pod zählt die Prompt-Token, also hält er den Betrag ein.**
  `Podwerk` und `Pipelinewerk` fragen nach dem Zerlegen
  `Inferenzauftrag::neue_token_im_rahmen`: Kostet schon der Prompt mehr als
  `hoechstens`, antworten sie `Inferenzantwort::Ungedeckt` mit der Zahl der
  Prompt-Token, bevor sie Ausweis, Relais oder einen Shard fragen; sonst
  kürzen sie die Ausgabe so, dass der Preis (Prompt und Ausgabe) den Betrag
  nicht übersteigt. Beide Zwillinge bekommen denselben Deckel.
- Proben `der_pod_haelt_den_hoechstbetrag_ein` (am 0,6B: gekürzt auf zwei
  Token mit demselben Anfang wie der volle Lauf, Preis genau der Betrag, ein
  Credit unter dem Prompt nicht gerechnet; Gegenprobe ohne Grenze der volle
  Deckel) und `ein_ungedeckter_auftrag_kostet_keinen_pod` (das Relais sieht
  keine Rechenrunde; Gegenprobe mit Betrag).

### v0.69.0 (2026-11-17): Das Bündel wartet nicht auf laufende Sitzungen (Fund 713, `myl-pod` 0.60.0)

- ⛔️ **Fund 713:** Im gezielten Auftragslauf vom 2026-11-17 bekam ein
  Zwillingspaar für eine ganze Epoche nichts. Zum Fünftel der Epoche liefen
  Runden des 35B von 5 bis 15 Minuten; das Einreichen nahm die Schreibsperre
  über den Stand des Pods und wartete auf jede laufende Sitzung, kam erst am
  Wechsel dran, die Shards der Epoche waren beendet, und kein Mitglied
  unterschrieb mehr („kein Shard an diesem Knoten“).
- **Eingereicht wird jetzt unter der Lesesperre**, neben laufenden
  Sitzungen. Die Sperre schützte nichts: Der Koordinator nimmt für das
  Bündel einen Schnappschuss (ein Lauf kommt ganz oder gar nicht hinein), und
  ein Shard prüft vor der Unterschrift nur, ob Anspruch und Segmentzahl des
  Bündels zueinander passen. `eingereicht` ist atomar; scheitert schon das
  Bündel, versucht es der nächste Blick wieder.
- **`Coordinator::kanonisch_bis` und `blaetter_bis`:** Spurablage und Blätter
  für den Differenzbeweis entstehen aus den ersten `segmente` Segmenten, also
  genau aus denen des Bündels. Die Liste wächst nur, und ein Lauf hängt in
  einem Zug an; was nach dem Bündel angehängt hat, gehört in keine Ablage
  dieser Epoche.
- Probe `das_buendel_ist_der_anfang_der_liste_auch_wenn_danach_gerechnet_wird`
  (`tests/nebenlaeufig.rs`): ein Bündel neben einem Lauf kommt zustande, und
  nach einem weiteren Lauf tragen Anfang und Blätter dieselben Wurzeln wie
  das Bündel. Gegenprobe: Die ganze Liste trägt eine andere Wurzel, so wie
  die Ablage sie vorher genommen hätte.
- ⚠️ Arbeit nach dem Einreichen bleibt unvergütet wie bisher (das letzte
  Sechstel); kürzer wird der Rand erst, wenn gemessen ist, wie lange das
  Signieren unter Last dauert.

### v0.68.0 (2026-11-16): Das Bündel nennt seine Sitzungen, beide Zwillinge rechnen zugleich (Fund 706, `myl-pod` 0.59.0)

- ⚑ **Stufe 1 je Sitzung** (Whitepaper 6.4, Festlegung des Projektinhabers
  vom 2026-11-16): Die Kette gleicht ein Zwillingspaar je Sitzung ab
  (NODE 0.130.0). Dazu trägt das Bündel die Liste seiner Sitzungen
  (SHARED_TYPES 0.72.0): `build_poi_bundle` füllt sie aus der kanonischen
  Folge der Ausgabenzeugnisse, je Sitzung Länge und Wurzel, und die
  Unterschrift des Pods deckt sie mit.
- **Der Deckel der Sitzungen:** Die Kette nimmt höchstens
  `SITZUNGEN_JE_BUENDEL_HOECHSTENS` (1024) Sitzungen je Bündel. Ein Lauf, der
  eine weitere brächte, kommt ganz nicht in die Ablage und wird im Zähler
  der verworfenen Segmente geführt (`verworfene_segmente`); ein Bündel mit zu
  langer Liste gälte gar nicht und kostete die Arbeit der ganzen Epoche. Eine
  Sitzung, die schon in der Liste steht, passt immer.
  ⚠️ Die Antwort ist dann schon ausgeliefert: Diese Arbeit ist gerechnet und
  bleibt unvergütet.
- ⚑ **Beide Zwillinge zugleich, die erste Antwort mit Token geht hinaus**
  (`Podwerk::einmal`, `erste_antwort`): je Pod ein Faden mit eigenem
  Koordinator; der andere rechnet zu Ende und hängt an. 📌 Bis dahin begann
  der Zwilling erst nach der Antwort des ersten Pods: Er lag um einen Auftrag
  zurück, und was beim Einreichen noch lief, fehlte in seinem Bündel. Genau
  das ließ die Kette beide Pods einer Epoche leer ausgehen. Die Neubesetzung
  mitten in der Epoche (`mit_neubesetzung`, Fund 649) gilt für beide gleich.
  ⚠️ Auf einer einzigen Maschine teilen sich beide Zwillinge die Kerne; ein
  Lauf dort ist langsamer als zuvor der erste allein.
- ⚠️ **Was bleibt:** Ein Lauf, der nach dem Einreichen des Bündels endet,
  steht in keinem Bündel. Rechnet der Zwilling ihn noch vor seinem eigenen
  Einreichen fertig, fehlt die Sitzung nur dem einen, und die Kette rechnet
  sie nach (höchstens vier je Paar und Epoche).
- Proben `der_deckel_zaehlt_sitzungen` und
  `die_erste_antwort_mit_token_geht_hinaus` (Gegenproben: nach ihr wird
  nicht gewartet; ohne Token zählt die leere Antwort vor dem Fehler; ohne
  jede Antwort ist es ein Fehler); `kanonische_folge` prüft die Liste des
  Bündels gegen die Folge.

### v0.67.0 (2026-11-16): Der Shard nimmt, was freigegeben ist, und misst sich ein (`myl-pod` 0.58.0)

- ⚑ **Fund 705 weitergeführt** (Festlegung des Projektinhabers vom
  2026-11-16: die beste Ressourcenverteilung je nach Hardwarefreigabe, wie
  in Produktion).
- **Jeder Rechenweg, der zur Laufzeit geladen wird, in der Vorgabe**:
  `default = ["cpu-simd", "cuda", "rocm"]`, auf macOS dazu `metal` über eine
  Abhängigkeit je Ziel, wie im Klienten. `cuda` und `rocm` bauen ohne
  Abhängigkeit, Treiber und Übersetzer kommen zur Laufzeit, ohne Karte
  rechnet die CPU. 📌 Bis hierher kannte `myl-pod` gar kein Merkmal `cuda`
  oder `rocm`: Shards ließen sich nicht für Karten bauen, nur der Klient.
- **`myl-shard --rechenwerke <plan>`** schaltet nach dem Freigabeplan des
  Besitzers (INTEGER_LLM 0.153.0); `--kerne` gab es schon, nur reichte der
  Knoten es nie weiter. `--ohne-einmessung` lässt die Schwellen bei ihrer
  Vorgabe.
- **Die Einmessung beim Start**: `ShardNode::stapelzeit(n)` rechnet `n`
  Positionen durch den eigenen Bereich, Ebene für Ebene wie
  `process_stapel`, ohne Sitzung, Spur und Unterschrift. `myl-shard` misst
  damit bei 16 und 64 Eingaben die CPU gegen die freigegebenen
  Beschleuniger und setzt die Schwelle danach; ohne Beschleuniger wird nichts
  gemessen. Zwei Zeilen im Protokoll sagen, was gemessen und gewählt wurde,
  welche Rechenwege es gibt, welche Beschleuniger an sind und wie viele Kerne.
- **Gemessen am 35B** (erstes Viertel, Ebenen 0 bis 10, M5 Pro): 16 Eingaben
  CPU 64 ms, Metal 114 ms; 64 Eingaben CPU 226 ms, Metal 169 ms. Gewählt:
  Metal ab 64 Eingaben, darunter und beim Dekodieren die CPU.
- 📌 **Auf einer Maschine mit mehreren Shards gilt die Einzelmessung nicht.**
  Vier Shards in einem Prozess (`myl-pod-node --prompt`, 3 563 Prompt-Token,
  dieselben Token auf allen Wegen): CPU 61,5 s, Metal ab 16 Eingaben 79,9 s,
  Metal ab 64 Eingaben 80,6 s. Die Stufen der Pipeline stellen sich an der
  einen GPU an, und die CPU wartet (153 s Rechenzeit gegen 491 s). Im Betrieb
  hat jede Maschine ihren Shard; wer mehrere Shards auf eine Maschine legt,
  etwa im Probelauf, gibt nur die CPU frei.

### v0.66.0 (2026-11-15): Die Antwort endet an der Endmarke (`myl-pod` 0.57.0)

- 📌 **Fund 702: Der Pod rechnete jede Anfrage bis zum Deckel**, auch
  hinter der Endmarke: Das Modell schrieb seine Antwort, `<|im_end|>`, und
  danach eine erfundene nächste Runde, bis die Zahl erreicht war. Mit vier
  Token je Probefrage fiel das nicht auf; ein Agent bekäme so Werkzeugaufrufe
  aus der erfundenen Fortsetzung und zahlte jedes Token davon. Gefunden beim
  Aufbau des Auftragslaufs (TESTCLIENT 0.70.0).
- ⚑ **`Coordinator::haltemarken_setzen`**: Ist das gezogene Token eine
  Endmarke, geht keine Runde mehr in die Pipeline, auch nicht, wenn schon das
  erste Token nach dem Prefill eine ist. Ohne Marken rechnet der Koordinator
  wie bisher bis zum Deckel. Das Endtoken bleibt in der Folge (gerechnet,
  gespurt, unterschrieben und abgerechnet wie jedes andere); im Text der
  Antwort fehlt es.
- **`podwerk::haltemarken`**: aus dem Wortschatz, `<|im_end|>` und
  `<|endoftext|>`, und nur, was zu genau einem Token wird; dieselbe Regel wie
  im Klienten für ein Modell auf seiner Maschine. Das Podwerk setzt sie in
  jedem Koordinator, den es je Epoche und Pod anlegt, auch in dem des
  Zwillings: Beide halten an derselben Stelle, der Vergleich der Spuren bleibt,
  wie er war.
- 📌 **Fund 705: Jeder ausgelieferte Shard rechnete mit dem Referenzweg.**
  `myl-pod` band die Laufzeit ohne Merkmal ein, deren Vorgabe `reference`
  ist (skalar), und die Installation baut `myl-shard` mit `cargo build
  --release`. Jetzt `default = ["cpu-simd"]`, dazu wählbar `metal`. Gemessen
  am 35B mit vier Shards im Prozess (`myl-pod-node --prompt`, 3 563
  Prompt-Token, 8 neue): `reference` 251 s bei 3 153 s Rechenzeit, `cpu-simd`
  61 s bei 491 s, mit `metal` dazu 80 s bei 151 s; dieselben Token auf allen
  drei Wegen. Metal verliert hier, weil bei Stapeln von 64 Token das Absetzen
  an die GPU mehr kostet, als die gebündelten Experten bringen. Der Klient
  rechnet seit Fund 367 mit `cpu-simd`.
- ⚠️ **Noch offen, gemessen:** Auf der CPU bündelt
  `linear_w8a16_stapel_viele_cpu` nicht über Eingaben derselben Matrix,
  sondern rechnet je Paar aus Matrix und Eingabe `zeile_mal`; die
  Vierbit-Gewichte werden je Token neu entpackt (Stichprobe: 85 % der Zeit
  dort). `zeile_mal_viele` gibt es; ein Umbau bräuchte den Beleg gleicher
  Zahlen (INTEGER_LLM).
- ⛔️ **Fund 709: Eine Neurechnung lief auf altem Zustand.** Zwillinge
  wichen im Auftragslauf fünfmal voneinander ab (24 gegen 47, 39 gegen 50,
  174 gegen 187, 179 gegen 178, 24 gegen 20 Token), jedes Mal nach einer
  Wiederholung: Ein Shard überschritt die Antwortfrist oder der Wechsel riss
  die Rechnung ab, und der Koordinator rechnete denselben Auftrag mit
  derselben Sitzungsnummer neu. `ShardNode::take_cache` gab dabei den alten
  Speicher der Sitzung zurück, wenn das Vergessen den Shard nicht erreicht
  hatte (am Wechsel „max sub-streams reached“) oder der zeitüberschrittene
  Stapel ihn danach zurücklegte. Aufmerksamkeitsebenen überschreiben ihre
  Positionen, die Zustandsschichten des 35B rechneten aber auf dem alten
  Zustand weiter: ein ehrlicher Pod mit falschem Ergebnis, ein uneiniges
  Paar. Jetzt beginnt eine Sitzung, die bei Position 0 ankommt, neu
  (`neu_beginnen_bei_null`, im Token- und im Stapelweg, über
  `sitzung_vergessen`). Geprüft: `tests/wiederholung.rs` (dieselbe Sitzung
  zweimal ohne Vergessen gleicht einer frischen Rechnung, Token und Spuren),
  am 35B grün, Gegenprobe ohne den Fix rot; am Ankermodell beißt die
  Gegenprobe nicht (nur Aufmerksamkeit). Stapel- und Tokenweg sind am 35B
  bitgleich, auch mit gruppierten Experten
  (`stapel_prefill::der_lange_stapel_rechnet_bitgleich_auch_mit_gruppierten_experten`).
  Ein Rennen, in dem ein zeitüberschrittener Stapel seinen Speicher erst
  nach dem Neubeginn zurücklegt, gibt es nicht: Die Shardstelle bedient eine
  Anfrage nach der anderen (`Shardstelle::laufen`), die Wiederholung kommt
  also erst nach dem alten Stapel an. ⚠️ Bediente ein Shard je mehrere
  Anfragen zugleich, bräuchte er eine Lauf-Nummer je Sitzung.
- 📌 **Fund 704 im Shard:** Der Stapelweg schreibt nach der letzten Ebene
  jede Position als durchgelaufen fort (`KVCache::durchgelaufen`, INTEGER_LLM
  0.152.1); ohne das hatte ein Bereich des 35B, der mit einer Zustandsschicht
  beginnt, die Länge null, und der Shard wies jeden Prompt über 64 Token ab.
- Geprüft: `tests/haltemarke.rs` mit vier Shards im Prozess und dem
  Ankermodell, je mit Gegenprobe (ohne Marken bis zum Deckel; das erste Token
  als Marke).

### v0.65.1 (2026-11-15): Die Durchsatzmessung steht bei den langen Proben

- 📌 **Die Vorprüfung der CI war zu `b2271178` rot:** Die Messung
  `durchsatz_mit_sitzungen_nebeneinander` (`tests/vier_prozesse_ein_pod.rs`,
  `#[ignore]`) stand weder bei den großen noch bei den langen Proben, und
  eine solche Probe fährt niemand von selbst. Sie steht jetzt in
  `lange_proben` (`.github/ci/kisten.sh`). Im Prüfbau meldet sie nur Zahlen
  und zeigt keinen Gewinn durch Stapel; belegt wird der mit Shards aus dem
  Freigabebau über `MYL_SHARD_PROGRAMM`.
- Geprüft: `kisten.sh wache` (29 Kisten, jede in einer Gruppe, jede auf
  1.99) und die übrigen Schritte der Vorprüfung lokal grün.

### v0.65.0 (2026-11-15): Prefill und Decode im selben Stapel (`myl-pod` 0.56.0)

- ⚑ **Der Prefill geht über die Sammelstelle** (`sammeln_viele`): Der
  Prompt einer neuen Sitzung fährt mit den Decode-Token anderer im selben
  Stapel, wie bei Orca. Bis dahin ging er an der Sammelstelle vorbei als
  eigener Stapel zum Shard. Abgeholt wird in Eingangsfolge, die Positionen
  einer Sitzung steigen also auch über zwei Stapel hinweg. Nebenbei: Ein
  Shard, der keine Stapel kennt, wird jetzt Nachricht für Nachricht bedient,
  statt dass der ganze Lauf wiederholt wird.
- **Probe:** `nebenlaeufig::stapel_ueber_sitzungen_rechnen_bitgleich` zählt
  zusätzlich gemischte Stapel mit Prefill-Positionen (dreimal je vier) und
  verlangt mindestens einen; bitgleich wie zuvor. Proben 159 grün, Clippy
  mit und ohne Merkmale sauber.
- 📌 **Gemessen** (vier Freigabe-Shards, dazu der schnellere Kopf aus
  INTEGER_LLM 0.152.0), 16 Sitzungen, ohne und mit Bündeln über Sitzungen:
  ohne Kerngrenze 1,75 und **2,38** (+36 %), mit drei Kernen je Shard 1,80
  und 2,10. ⚠️ Die Grundlinie ist berichtigt: „ohne Stapel“ zerlegt einen
  gemischten Stapel jetzt in einen Stapel je Sitzung, sonst fiele auch der
  Prefill einer Sitzung in Einzelaufrufe, der vorher gestapelt fuhr.
- `myl-pod` 0.56.0.

### v0.64.0 (2026-11-15): Continuous Batching (`myl-pod` 0.55.0)

- ⚑ **Wer am selben Shard wartet, fährt im selben Stapel** (nach Orca, Yu
  et al., OSDI 2022: Planung je Iteration statt je Anfrage). Je Shard eine
  `Sammelstelle` im Koordinator, **ohne Zeitfenster**: Wer eine Nachricht
  hat, stellt sie ein; ist kein Stapel zu diesem Shard unterwegs, nimmt er
  alles Wartende mit (bis `MAX_STAPEL`), sonst fährt er im nächsten. Eine
  allein geht wie bisher als `Rechne`. Lehnt der Shard einen Stapel ab,
  rechnet jede Nachricht für sich, damit eine kaputte keine fremde Sitzung
  mitnimmt; ein Wächter gibt die Stelle auch nach einer Panik frei.
- ⚑ **`ShardNode::process_stapel`**: Der Shard prüft erst alles (Rahmen,
  Abbruch, Token gegen Vokabular, Länge, Eingangs-Hash, Positionen je
  Sitzung fortgeschrieben) und rechnet dann jede Ebene für den ganzen
  Stapel (`IntegerModel::ebenen_stapel`, INTEGER_LLM 0.151.0) und den Kopf
  aller gesampelten Nachrichten in einem Zug (`head_logits_stapel`); Spur
  und Unterschrift je Nachricht wie bisher. `RechneStapel` geht diesen Weg,
  also auch der Prefill eines Prompts. Token für Token weiter bei einem
  Modell mit vier Strömen oder wenn die Positionen einer Sitzung im Stapel
  nicht aufsteigen.
- `LAEUFE_JE_SHARD` = 4: Das `Lauftor` lässt vier Läufe je Shard zu, damit
  sich vor einem Shard ein Stapel bilden kann.
- **Proben:** `nebenlaeufig::stapel_ueber_sitzungen_rechnen_bitgleich`
  (sechs Sitzungen über einen Weg, der jeden Einzelaufruf zögert:
  bitgleiche Token und Wurzeln, mindestens ein gemischter Stapel, gezählt
  12; Gegenprobe von Hand mit der Aufmerksamkeit aus dem ersten Speicher:
  rot); `stapel_prefill` grün über den neuen Weg.
- 📌 **Gemessen** (vier Shardprozesse im Freigabebau, sparrow, 6 + 16
  Positionen je Sitzung), Durchsatz gegen eine Sitzung, ohne und mit
  Stapeln, derselbe Koordinator: 8 Sitzungen 1,87 und 1,96, 16 Sitzungen
  1,81 und **2,25** (+24 %); mit drei Kernen je Shard 1,81 und 2,14. 📌 Im
  Testbau zeigte das Bündeln nichts: Er rechnet mit Überlaufprüfungen und ist
  durch das Rechenwerk begrenzt. Die Messung nimmt deshalb einen Freigabebau
  über `MYL_SHARD_PROGRAMM`; „ohne Stapel“ zerlegt der Messweg jeden
  gemischten Stapel.
- ✅ **Im Netz** (Podlauf `--nur tor --zwillinge --paare`, 28 Miner, vier
  Pods): Zwillinge 3 Gruppen einig, keine uneinig; Spuren 323 von 323
  tragen; Nachrechnen 6 von 6 gleich, obwohl die Prüfer Token für Token und
  die Pods gestapelt rechnen (jeder Prefill eines Prompts läuft jetzt über
  `process_stapel`); Zeugnisse gegen Ehrliche 0. Schneller wurde dieser Lauf
  nicht (sechs Sitzungen in 9,6 s, vorher 8,7 s, im Rauschen): Bei sechs
  Sitzungen über vier Pods treffen sich selten mehrere am selben Shard, und
  im Netz überwiegt die Leitungszeit. Ob sich dort gemischte Stapel
  bildeten, zeigt das Protokoll nicht.
- Proben 159 grün, Clippy sauber.
- ⚑ **Abgleich mit dem Whitepaper:** Kap. 4.2 nennt Micro-Batching und
  Pipelining; Continuous Batching geht darüber hinaus und ändert keine
  Zahl, also keine Abweichung. Die Grenze bleibt die langsamste Stufe.
- `myl-pod` 0.55.0.

### v0.63.0 (2026-11-15): Sitzungen rechnen nebeneinander (`myl-pod` 0.54.0)

- ⚑ **Pipelining über Sitzungen** (Whitepaper 4.2: „Während Shard 3 Token
  t berechnet, verarbeitet Shard 1 bereits Token t+2“). Bis dahin sperrten
  `Pipelinewerk` und `Podwerk` den Koordinator für die ganze Anfrage; ein
  Pod rechnete eine nach der anderen, je Augenblick arbeitete ein Shard von
  vier. **Abweichung vom Whitepaper, jetzt geschlossen.**
  - `Coordinator::rechne(&self)` liefert einen `Lauf` (Token und das letzte
    Segment **dieses** Laufs); `run_prompt` nimmt `&self` und bleibt. Die
    Segmente eines Laufs sammeln sich in ihm und kommen am Ende in einem
    Zug zu den übrigen; ein gescheiterter Durchlauf hinterlässt nichts,
    ohne Zurückschneiden (Fund 654 unverändert erfüllt).
  - `Lauftor`: höchstens so viele Läufe zugleich wie Shards, gewartet wird
    vor der Arbeit.
  - Das Bündel entsteht aus einem Schnappschuss (Blätter, Zahl, Arbeit,
    Aggregat aus derselben Liste); `build_signed_poi_bundle` nimmt die
    Segmentzahl aus dem Bündel statt sie neu zu lesen.
  - `completed_segments` gibt eine Abschrift (ein Sperrwächter in der Hand
    eines Aufrufers, der danach bündelt, verklemmte sich); neu
    `segmentzahl`.
  - `Pipelinewerk` ohne Sperre; `Podwerk` mit `RwLock` je Platz: rechnen
    lesend, besetzen und einreichen schreibend, also sehen Bündel und
    Spurablage denselben Stand. Die Fälligkeit des Einreichens wird erst
    lesend geprüft, sonst hielte die Schleife alle drei Sekunden die
    laufenden Sitzungen an.
  - Geprüft, dass der Weg trägt: Die Relaisleitung des Knotens bedient
    jede Frage in einem eigenen Faden, die Tür mit `laufen_parallel`, der
    Shardprozess bewusst eine nach der anderen; daraus entsteht die
    Überlappung. Ein Shard zählt beim Unterschreiben nicht selbst mit, ein
    Schnappschuss ist unterschreibbar.
- **Entfernt:** das Feld `Coordinator::window_ms` (gesetzt, nie gelesen),
  der Parameter in `new` und `ueber_weg` (18 Aufrufer, auch TESTCLIENT),
  `DEFAULT_WINDOW_MS` und `micro_batch.rs` (`MicroBatchCollector` ohne
  Aufrufer, mit der falschen Aussage, das Fenster sei Teil des
  Konsensvertrags; ganzzahlig ändert die Zusammensetzung eines Stapels kein
  Ergebnis). Das Whitepaper nennt `WINDOW_MS` nur in der Skizze A.3; gemeint
  ist dort dasselbe Überlappen, das jetzt gebaut ist. Glossar nachgezogen.
- **`myl-shard --kerne <n>`:** höchstens so viele Kerne, für einen Shard
  neben anderer Arbeit und für Messungen mehrerer Shards auf einer
  Maschine.
- **Proben:** `nebenlaeufig` (vier Fäden gegen nacheinander: bitgleiche
  Token, Segmente, Bündelwurzel, Ausgabenwurzel, Arbeit; das letzte Segment
  gehört zur eigenen Sitzung; Gegenprobe von Hand: unter derselben
  Sitzungsnummer rot, dreimal von dreien), zwei Proben zum `Lauftor` (mit
  Gegenprobe im Kommentar), dazu die Messung
  `durchsatz_mit_sitzungen_nebeneinander` (`--ignored`). Proben 158 grün
  (zehn Proben von `micro_batch.rs` und `window_default` entfallen),
  Clippy sauber.
- 📌 **Gemessen** (vier Shardprozesse, `sparrow-0.6b-int8`, je Sitzung 6 +
  16 Positionen): 4 Sitzungen 2,37-fach, mit drei Kernen je Shard 2,16-fach.
  Die Decke ist die langsamste Stufe, und bei gleich vielen Ebenen je Shard
  ist das der mit dem LM-Kopf (rund sechs Ebenen schwer). Gegenproben: ein
  Kern je Shard ändert nichts, mehr Sitzungen als Shards bringen 5 %,
  Bereiche nach Last (9, 9, 8, 2 Ebenen) heben auf 2,76-fach. Im Netz
  schneidet der Scheduler schon so (`myl_scheduler::ebenenverteilung`,
  der Kopf zählt mit `kopf_zeit`, für sparrow am 2026-10-21 mit 5 gemessen,
  hier rund 6); gleich geschnitten wird nur in der Messung und im
  `Pipelinewerk` eines Prozesses.
- ✅ **Im Netz belegt** (Podlauf in Docker mit `tc netem`, `--nur tor
  --zwillinge --paare`, 28 Miner, vier Pods): sechs Sitzungen zugleich in
  8,7 s beantwortet, einzeln im Median 8,6 s (mit seriellen Pods am
  2026-10-28: 26 bis 38 s, Median 19 bis 26 s); ein Pod rechnete vier
  Sitzungen nebeneinander in je rund 1,7 s. Zwillinge 3 Gruppen einig,
  keine uneinig; Spuren 324 von 324 tragen; Nachrechnen 6 von 6 gleich;
  Zeugnisse gegen Ehrliche 0. Davor die kanonische Folge allein (`--nur tor
  --zwillinge --faelscher`): einig, wo kein Fälscher saß.
- ⚑ **Abgleich mit dem Whitepaper** (Kap. 4.2): umgesetzt, wie es dort
  steht, einschließlich der Grenze (der Durchsatz nähert sich dem eines
  einzelnen, nämlich des langsamsten Shards). Continuous Batching (mehrere
  Sitzungen in einem Rechenschritt eines Shards) bleibt offen.
- `myl-pod` 0.54.0.

### v0.62.0 (2026-11-15): Die Bündelwurzel hängt nicht am Takt (`myl-pod` 0.53.0)

- ⚑ **Die Blätter des Bündels stehen in kanonischer Folge**
  (`Coordinator::kanonisch`): nach Sitzung, Position und Promptlänge als
  Zahlen, die Kennung zuletzt. Bündelwurzel, Ausgabenwurzel, die Blätter
  für den Differenzbeweis und die Stellen der Spurablage folgen ihr. Bis
  dahin galt die Reihenfolge des Fertigwerdens; unschädlich, solange ein
  Pod eine Anfrage nach der anderen rechnet, aber Vorbedingung dafür, dass
  er Sitzungen nebeneinander rechnet: Sonst wären sich zwei Zwillinge mit
  derselben Arbeit je nach Takt uneinig. `completed` selbst bleibt in der
  Folge des Anhängens (Rückschnitt bei einem Fehler, `last()` ist das
  Segment der eben gerechneten Anfrage); das BLS-Aggregat ist eine Summe
  und hängt an keiner Folge.
- ⚠️ **Die Wurzel eines Bündels mit mehreren Sitzungen ändert sich**
  gegenüber 0.52.1; ein Pod dieser Fassung und einer der alten sind sich
  als Zwillinge nicht einig. Prüfer und Schiedsrunde lesen die Stellen aus
  derselben Folge.
- Neue Probe `kanonische_folge`: zwei Koordinatoren, dieselben zwei
  Sitzungen in umgekehrter Reihenfolge, dieselben Wurzeln. Die Gegenprobe
  steht darin (über die rohe Folge gerechnet verschieden) und ist von Hand
  belegt: ohne das Sortieren schlägt sie an.
- ⚑ **Abgleich mit dem Whitepaper** (Kap. 4.2, Pipelining über Shards):
  keine neue Abweichung. Die bekannte bleibt vorerst: Der Pod rechnet
  weiter eine Anfrage nach der anderen, je Augenblick arbeitet ein Shard.
- Proben: 166 grün, Clippy sauber.
- `myl-pod` 0.53.0.

### v0.61.1 (2026-11-14): Ohne fremdes Projekt als Vorbild (`myl-pod` 0.52.1)

- Der Kommentar zur Besetzung des Pods mit Ersatz aus der Reserve (`podwerk.rs`) nannte ein fremdes Projekt als Vorbild; die Begründung steht jetzt für sich. Kein Verhalten geändert.

### v0.61.0 (2026-11-11): Der Epochenwechsel hat einen Weg, nicht zwei (`myl-pod` 0.52.0)

- **Entfernt: `PodBesetzung::epochenwechsel` und
  `epochenwechsel_aus_zuteilung`** samt ihren fünf Proben. Sie gaben
  Rebuild-Aufträge je gewechselter Position aus, und niemand rief sie: Den
  Epochenwechsel führt der Knoten aus der Kette (`myl_node::shardfuehrung`,
  ein Shard mit gleichem Bereich und gleicher Rolle läuft weiter und
  behält seinen Cache), und einen Auftrag über die Grenze rechnet das
  Podwerk im Pod der neuen Epoche aus den Token neu (Fund 649, Probe
  `podwerk_epochenwechsel`). Zwei Wege für dieselbe Sache laufen
  auseinander, ohne dass es jemand sieht.
- ⚑ **Abgleich mit dem Whitepaper** (Kap. 4.2: „Pod-Wechsel erfordern
  Cache-Rebuild und werden nur bei Ausfall oder Epochenwechsel
  ausgelöst“): keine Abweichung. Der Neuaufbau beim Epochenwechsel ist das
  Neurechnen im Podwerk; `RebuildAnlass` behält beide Anlässe und nennt,
  wo der zweite gebaut ist. Die übrige `PodBesetzung` (Ausfall, Beschluss,
  Netzreserve) bleibt für die Ersatzsuche 3.4 bis 3.6.
- Proben: 165 grün, Clippy sauber.
- `myl-pod` 0.52.0.

### v0.60.5 (2026-11-09): Abweisungen nennen ihren Grund (`myl-pod` 0.51.5)

- Der Shard schreibt jetzt in sein eigenes Protokoll, warum er einen Auftrag
  abwies. Nach außen bleibt es dieselbe Ablehnung ohne Grund. Zuvor war eine
  abgewiesene Sitzung im Netzlauf nicht zuzuordnen (Fund 682).

### v0.60.4 (2026-11-08): Der Shard wird ausgeliefert

- `myl-shard` steht unter `ausliefern`: Die Installation legt ihn neben den
  Knoten, damit „Mining starten“ ihn findet.

### v0.60.3 (2026-11-08): Die Ablage in Stücken im Prüfstand (`myl-pod` 0.51.3)

- Mit dem Merkmal `faelscher` setzt `MYL_ABLAGE_STUECK=<bytes>` die Grösse der
  Stücke und erzwingt den Weg in Stücken. Im ausgelieferten Programm ändert
  sich nichts. Mit dem kleinen Modell wird eine Ablage sonst nie grösser als
  eine Nachricht, und dieser Weg lief im Netz nie.

### v0.60.2 (2026-11-08): Probe für den Beleg in falscher Länge (`myl-pod` 0.51.2)

Neue Probe `ein_bezeugter_vektor_falscher_laenge_ueberfuehrt_den_pod` gegen
`myl_verifier::schied_nachrechnen` mit dem echten Modell (Sicherheitsaudit A50).

### v0.60.1 (2026-11-06): Der Fälscher an der ersten Position (`myl-pod` 0.51.1)

- ⚑ Nur mit dem Merkmal `faelscher` (Prüfstand): `MYL_SHARD_FAELSCHEN=erste`
  fälscht nur, wenn der Shard die Einbettung rechnet. Zwei solche Fälscher an
  der ersten Position zweier Zwillinge rechnen gleich falsch, die Zwillinge
  sind einig, und nur das Nachrechnen ab den Tokens findet es (Kollusion im
  Podlauf, `--kollusion`). `MYL_SHARD_FAELSCHEN=1` fälscht weiter an jedem
  Eingang.
- 📌 **Die Verschiebung ist jetzt 64 statt eins.** Mit dem 0,6B verschwand
  eins bei 346 von 400 Tokens schon in der ersten Layer (Requantisierung);
  der Pod rechnete dann ehrlich, und das Nachrechnen meldete zu Recht
  „gleich“ (gesehen im Podlauf, Epoche mit vier Fälschern vorn und zwei
  gleichen Ziehungen). Mit 64 verschwand sie bei keinem der 400.

### v0.60.0 (2026-11-05): Die Kennung trägt die Prompt-Länge (`myl-pod` 0.51.0)

- ⚑ **`coordinator::segment_id_from` schreibt die Prompt-Länge** in die
  Bytes 16 bis 23 jeder Segmentkennung (SHARED_TYPES 0.67.0). Sie setzt der
  Koordinator im Podwerk der Tür, nicht der letzte Shard, der das Token
  wählt; der ganze Pod unterschreibt sie. Damit prüft der Prüfer ab ihr die
  Wahl jedes erzeugten Tokens (VERIFICATION 0.28.0).
- Test `ein_checker_rechnet_den_verlauf_ab_den_tokens_nach` um den
  betrügenden Pod erweitert, mit dem echten Modell.

### v0.59.0 (2026-11-05): Grosse Spurablagen in Stücken (`myl-pod` 0.50.0)

- 📌 `podwerk::stueckweise_ablegen`: Passt eine Ablage nicht in eine
  Nachricht, geht sie in Stücken an jedes Mitglied, Stück für Stück in
  Folge. Bis hierher meldete das Podwerk „über der Grenze einer Nachricht,
  nicht abgelegt“, und bei einigen Tausend Segmenten je Epoche lieferte
  niemand den Verlauf für das Nachrechnen.

### v0.58.0 (2026-11-05): Die Spuren gehen mit dem unterschriebenen Bündel (`myl-pod` 0.49.0)

- Das Podwerk legt jede Spurablage mit dem unterschriebenen Bündel ab
  (`Spurablage::buendel`, `myl-types` 0.65.0); die Knoten nehmen eine
  Ablage aus dem Netz nur noch so.

### v0.57.0 (2026-10-29): Der Ortsdienst meldet Differenzen (`myl-pod` 0.48.0)

- ⚑ **`differenzen_melden`** (CONSENSUS 0.64.0): Der Ortsdienst rechnet
  beide Zwillinge und merkt sich beim Einreichen die Blätter jedes Bündels
  (`Coordinator::blaetter`, dieselben, aus denen das Bündel entsteht). Ist
  die Epoche vorbei und haben zwei Zwillinge verschiedene
  Ausgabenwurzeln, sucht er die Segmente mit verschiedenem Blatt und
  schickt für jedes, höchstens vier, einen Differenzbeweis an seinen
  Knoten; der reicht ihn an die Koordinatoren beider Pods weiter.

### v0.56.0 (2026-10-29): Erst einreichen, dann die Spuren ablegen (`myl-pod` 0.47.0)

- 📌 **Fund 680: Zwillingsgruppen blieben unvollständig, weil das Bündel zu
  spät kam.** Eingereicht wird im letzten Sechstel einer Epoche (im
  Kurzlauf 18 s, im Nachtlauf 36 s). Davor legte das Podwerk die Spuren
  bei jedem Mitglied ab, Mitglied für Mitglied mit bis zu 10 s je
  Mitglied; mit einem Timeout beim Unterschreiben kam das Bündel nach dem
  Wechsel und wurde abgewiesen („Bündel für Epoche 2, laufend ist 3“),
  die Gruppe galt als unvollständig, und niemand wurde vergütet. Im
  Nachtlauf vom 2026-10-29 waren 35 von 82 Gruppen uneinig oder
  unvollständig. Jetzt wird zuerst eingereicht, und die Spuren gehen
  danach an alle Mitglieder zugleich. Gezogen wird erst mit dem Zertifikat
  nach dem Wechsel; die Spuren liegen also noch rechtzeitig.

### v0.55.3 (2026-10-29): Die Konformitätsprobe des Prefills (`myl-pod` 0.46.3)

- Neuer Test `der_prefill_ist_bitgleich_zum_schrittweisen_rechnen` mit
  echtem Modell (VERIFICATION 0.27.0). Kein anderes Verhalten.

### v0.55.2 (2026-10-29): Die Schiedsrunde im Test des Nachrechnens (`myl-pod` 0.46.2)

- `ein_checker_rechnet_den_verlauf_ab_den_tokens_nach` prüft jetzt auch die
  Schiedsrunde mit echtem Modell (VERIFICATION 0.26.0): Gegen die
  gefälschte Layer rechnete der Pod falsch, gegen die ehrliche nicht, ein
  verfälschter Beleg trägt nicht, und an der ersten Layer genügen die
  Tokens. Kein anderes Verhalten.

### v0.55.1 (2026-10-29): Die Logits im Test des Nachrechnens (`myl-pod` 0.46.1)

- `ein_checker_rechnet_den_verlauf_ab_den_tokens_nach` prüft jetzt auch die
  Logits (VERIFICATION 0.25.0): Eine gefälschte Spur ändert sie nicht, ein
  anderes Token schon. Kein anderes Verhalten.

### v0.55.0 (2026-10-29): Die Tokens gehen mit in die Ablage (`myl-pod` 0.46.0)

- **`CompletedSegment::eingabe`**: der Koordinator hält je Segment die
  Nutzlast seines Eingangs (das Token), und `spuren_ablegen` legt sie als
  `Spurablage::eingaben` ab (SHARED_TYPES 0.56.0). Vier Bytes je Segment.
- Test `ein_checker_rechnet_den_verlauf_ab_den_tokens_nach`: ein Pod aus
  vier Shards rechnet zwei Sitzungen; der Verlauf eines gezogenen Segments
  wird geprüft und mit `myl_verifier::verlauf_nachrechnen` nachgerechnet.
  Ehrlich gleich; eine verfälschte Layer und ein anderes Token werden an der
  richtigen Position und Layer gefunden; ein Token ausserhalb des
  Vokabulars ist ein Fehler. Alle Tests grün.

### v0.54.0 (2026-10-28): Der Zwilling rechnet mit (`myl-pod` 0.45.0)

- ⚑ **Stufe 1 im Podwerk** (Whitepaper 3.4 und 6.4, Festlegung des
  Projektinhabers vom 2026-10-28): Nennt das Podbild für den ersten Pod
  einen Zwilling, rechnet dieser jeden Auftrag ein zweites Mal, in einem
  eigenen Faden mit eigenem Koordinator. Die Antwort geht nach dem ersten
  Pod hinaus (optimistische Auslieferung); beide reichen am Ende der Epoche
  ihr Bündel ein. `ueber_pod` ist die Rechnung über einen Pod, für beide.
- **Der Koordinator setzt die Ausgabenwurzel** (Eingang und letzte Ausgabe
  je Segment, SHARED_TYPES 0.55.0).
- 📌 **Fund 673: `Coordinator::signierbotschaft` war eine Abschrift** der
  Botschaft, mit der Begründung, sie liege in `myl-consensus`, das dieser
  Crate nur zum Prüfen einbindet. Sie liegt längst in `myl-types`; mit der
  Ausgabenwurzel wäre die Abschrift auseinandergelaufen. Jetzt ein Aufruf;
  die Probe `die_signierbotschaft_des_pods_ist_die_des_konsenses` prüft
  auch Bündel mit Wurzel, und mit der alten Abschrift wird sie rot.
- **`Pipelinewerk::buendelinhalt`** (Einsicht). Probe
  `zwillinge_mit_verschiedenem_schnitt_haben_dieselbe_ausgabenwurzel` mit
  dem Probeartefakt: gleicher und ungleicher Schnitt, dieselbe
  Ausgabenwurzel, ein anderer Auftrag eine andere (Gegenprobe). 📌 Dabei
  zeigte sich, dass auch `segments_root` am Schnitt nicht hängt: Die Spur
  wird je Ebene geführt.
- ⚠️ Die Verdrahtung des Zwillings im Podwerk hat keine eigene Probe (kein
  Prüfstand mit zwei Pods); ihr Beleg ist der Zähler einiger Paare im
  Podlauf mit `--zwillinge` (TESTCLIENT 0.57.0).
- ⚑ **Die Reserve springt ein** (Whitepaper 6.8): Meldet ein Mitglied
  seinen Bereich nach der Wartefrist nicht, bittet das Podwerk die Reserve
  des Pods über die Relaisleitung, die Position zu übernehmen (`besetzen`),
  wartet, bis sie den Bereich meldet, und rechnet mit ihr; der Koordinator
  nennt sie im Bündel (`vertreter_setzen`), ihr Shard unterschreibt. Kommt
  mitten in der Epoche kein Token, wird der Pod einmal neu besetzt und der
  Auftrag neu gerechnet, nur in derselben Epoche (📌 der erste Einbau
  wartete auch nach dem Wechsel auf den alten Pod; die Probe
  `ein_auftrag_ueber_die_epochengrenze_bekommt_seine_antwort` wurde rot). Einen eigenen Neuaufbau des Caches braucht es
  nicht: Jeder Auftrag geht mit vollem Prefill durch den Pod.
- ⚑ **Spuren ablegen** (Stufe 2): Bevor der Koordinator das Bündel
  einreicht, legt er je Segment Zeugnis und Spur bei den Knoten aller
  Mitglieder ab (`spuren_ablegen`, über die Relaisleitung, NODE 0.77.0).
  Eine Ablage über der Grenze einer Relaisnachricht unterbleibt mit einer
  Meldung; das Bündel geht trotzdem hinaus.
- ⚑ **Ein Fälscher für den Prüfstand**: Merkmal `faelscher` (nie im
  ausgelieferten Programm). Mit ihm und `MYL_SHARD_FAELSCHEN=1` rechnet
  `myl-shard` auf einer Eingabe, deren erster Wert um eins verschoben ist;
  Spur und Unterschrift folgen der falschen Rechnung, der Nachfolger nimmt
  sie an. Nur ein Zwilling sieht die andere Ausgabe. Ohne das Merkmal ist
  `faelschen` leer. ⚠️ Keine eigene Probe (die Umgebung wird einmal je
  Prozess gelesen); ihr Beleg ist der Podlauf mit `--faelscher`
  (TESTCLIENT 0.57.0). Clippy mit und ohne Merkmal sauber.
- ⚑ **Last über alle Zwillingspaare** (Whitepaper 3.4: zwei zugeloste
  Pods je Segment; Ziel des Projektinhabers vom 2026-10-28: so viele Paare
  wie möglich, damit viele Anfragen ohne Stau gerechnet werden). Bisher
  rechnete das Podwerk jeden Auftrag über den ersten Pod und seinen
  Zwilling, und der Ortsdienst bediente Verbindungen nacheinander; weitere
  Paare brachten keinen Durchsatz. Jetzt:
  - **`paar_waehlen`**: Jede Sitzung wird einem Paar zugelost, aus der
    Sitzung und den Kennungen der Pods dieser Epoche. Eine Sitzung bleibt
    die Epoche über bei ihrem Paar (KV-Cache), ein Pod in Bereitschaft wird
    nie gewählt, ohne jedes Paar rechnet der erste Pod allein
    (Anlaufregel). Probe `jede_sitzung_bekommt_ein_paar_und_alle_paare_rechnen`
    (2 000 Sitzungen über zwei Paare je 800 bis 1 200, fest je Sitzung,
    neu je Epoche; Gegenproben: allein, leer).
  - **Ein Koordinator je Pod** (`staende`): Jedes Paar rechnet für sich,
    jeder Pod reicht sein Bündel ein.
  - **`Ortsdienst::laufen_parallel`**: bis zu 32 Verbindungen zugleich (die
    Tür öffnet je Anfrage eine); darüber wird im Hauptfaden bedient, so
    wartet die nächste, statt dass Fäden ohne Ende entstehen. Ein Tröpfler
    hält höchstens einen Platz (Lesefrist je Rahmen, Fund 611).
- `myl-pod` 0.45.0. 166 Tests grün, Clippy sauber.

### v0.53.0 (2026-10-28): Die Zeitprobe rechnet auf der Saat des Messenden (`myl-pod` 0.44.0)

- ⚑ `ShardNode::zeitprobe_bis(positionen, grenze, saat)`: Mit Saat ist das
  Token jeder Position `sha256(saat ‖ position)` modulo Vokabular; der
  Abdruck hängt so an der Saat und lässt sich nicht vorrechnen (Fund 669).
  Ohne Saat wie bisher. Der Shardweg reicht sie aus der Anfrage durch.
- Probe in `tests/grenzen_der_kette.rs`: gleiche Saat gleicher Abdruck,
  andere Saat anderer, mit Saat anders als ohne.
- `myl-pod` 0.44.0. 165 Tests grün, Clippy sauber.

### v0.52.1 (2026-10-27): Die Zeitprobe rechnet bis zu 2 048 Positionen (`myl-pod` 0.43.1)

- `shard::ZEITPROBE_HOECHSTENS` von 16 auf 2 048: Die Probe eines Mitglieds
  richtet sich jetzt nach seiner Zusage (NODE 0.68.0, Fund 646); wer sehr
  schnell ansagt, bekommt die grosse Probe.
- `ShardNode::zeitprobe_bis`: Mit Grenze hört der Shard dort auf (vor jeder
  Position geprüft); die Tür liest sie aus der Probe
  (`myl_types::zeitprobe::als_anfrage_mit_grenze`).
- `myl-pod` 0.43.1. 165 Tests grün, Clippy sauber.

### v0.52.0 (2026-10-27): Der Prefill als Stapel, eine Runde je Shard (Fund 650; `myl-pod` 0.43.0)

- 📌 **Fund 650, der grösste Hebel an der Tür:** Über Knoten mit Latenz
  kostete jedes Prompt-Token eine Runde je Shard, rund 4 s je Token bei vier
  Shards; im langen Lauf lag der Median einer Antwort bei 75 bis 93 s, und
  Aufträge liefen über Epochengrenzen. Jetzt geht der Prefill als
  `Shardanfrage::RechneStapel` (angehängt, Marke 11, höchstens
  `MAX_STAPEL` = 64 Nachrichten) in **einer** Runde je Shard; der Shard
  rechnet die Nachrichten der Reihe nach über dieselbe Prüfung und dieselbe
  Funktion wie einzeln (`Shardantwort::StapelGerechnet`). Jede Position
  bleibt ihr eigenes Segment mit eigener Spur und Unterschrift; an den
  PoI-Segmenten ändert sich nichts.
- **Im Netz belegt** (kurzer Podlauf mit Tor, netem 50 bis 200 ms, 2026-10-27):
  Rechenzeit des Pods je Auftrag 18,6 und 22,0 s (der erste, mit Anlauf,
  35,5 s) statt 37 bis 62 s in den vier kurzen Läufen davor; Antwort an der
  Tür 37 bis 60 s statt 47 bis 83 s. Was bleibt, ist das Dekodieren: Jedes
  neue Token kostet weiter eine Runde je Shard.
- Scheitert der Stapel (auch an einem Shard, der ihn nicht kennt), greift
  die Wiederholung aus Fund 654, dann Token für Token.
- `tests/stapel_prefill.rs` (neu): Bitgleichheit mit dem Weg Token für
  Token (Token, Segmente, Spuren, Unterschriften), vier Stapelrunden statt
  sieben mal vier; der Weg Token für Token als Gegenprobe über einen Shard,
  der den Stapel ablehnt.
- 📌 **Fund 657: `sitzung_vergessen` liess den Generierungszähler stehen.**
  Er wurde nur entfernt, wenn eine Sitzung den Deckel des Shards voll
  erreichte; das Podwerk fragt meist weniger an, also blieb je Sitzung ein
  Eintrag für immer (dieselbe Klasse wie Fund 164), und eine Wiederholung
  derselben Sitzung (Fund 654) bekam nur noch den Rest des Deckels.
  Sichtbar wurde es, als die verlorene Runde mit dem Stapel ins Dekodieren
  rückte: zwei Token statt vier. Jetzt räumt `sitzung_vergessen` ihn mit ab;
  `verlorene_runde.rs` ohne die Korrektur rot.
- `myl-pod` 0.43.0. 165 Tests grün, Clippy sauber.

### v0.51.1 (2026-10-26): Erst rechnen, wenn der neue Pod steht (Fund 649, zweiter Teil; `myl-pod` 0.42.1)

- 📌 Im zweiten langen Lauf griff die Wiederholung über den neuen Pod, kam
  aber zu früh: Gleich nach dem Wechsel liefen bei den neuen Mitgliedern
  teils noch die Shards der alten Epoche; einer meldete „kein Shard“, ein
  anderer bekam ein Token ohne Einbettung. Jetzt wartet das Podwerk, bevor
  es für eine Epoche einen Koordinator baut, bis jedes Mitglied den
  Zuschnitt meldet, den die Kette ihm gibt (`von..bis` aus dem Podbild),
  höchstens `BEREIT_FRIST` (60 s). Das gilt für jeden ersten Auftrag einer
  Epoche, nicht nur für die Wiederholung.
- `tests/podwerk_epochenwechsel.rs` geschärft: Nach dem Wechsel antworten
  die neuen Mitglieder fünf Fragen lang „kein Shard an diesem Knoten“, wie
  ein Knoten, der seinen Shard noch startet; das Podbild nennt echte
  Ebenenbereiche. Gegenprobe ohne das Warten: keine Antwort, rot.
- `myl-pod` 0.42.1.

### v0.51.0 (2026-10-26): Ein Auftrag über die Epochengrenze bekommt seine Antwort (Fund 649; `myl-pod` 0.42.0)

- 📌 **Fund 649**, im langen Lauf über Docker fünf von sechs Ausfällen: Am
  Epochenwechsel beenden die Knoten ihre Shards, auch mitten in einem
  Auftrag; die Wiederholung des Koordinators (Fund 654) trifft dann nur
  noch die alten Plätze, und das Podwerk gab auf. Jetzt fragt das Podwerk
  nach einem leeren Ergebnis das Podbild neu; steht die Kette in einer
  neuen Epoche, rechnet deren Pod den Auftrag **einmal** neu. Eine Kosten-
  oder Wertfrage ist das nicht (gescheiterte Aufträge wurden nie
  abgerechnet), aber eine der Verfügbarkeit: Bei 60 bis 80 s je Auftrag
  über Knoten mit Latenz fiel jeder fünfzehnte Auftrag auf eine Grenze.
- `tests/podwerk_epochenwechsel.rs` (neu): ein Relais im Prozess mit
  demselben Drahtformat wie der Knoten, je Epoche ein Pod aus vier Shards,
  Wechsel nach der sechsten Rechenrunde mitten im Prefill; danach antworten
  die alten Mitglieder „kein Shard an diesem Knoten“. Die Antwort gleicht
  derselben Rechnung ohne Wechsel. Gegenprobe ohne die Wiederholung über
  den neuen Pod: abgelehnt, rot.
- `myl-pod` 0.42.0.

### v0.50.1 (2026-10-26): Überlaufprüfung im Freigabebau (`myl-pod` 0.41.1)

- Überlaufprüfung im Freigabebau für die Protokollkisten (Festlegung des Projektinhabers): `[profile.release.package.<kiste>] overflow-checks = true` für jede Protokollkiste im Baum dieses Programms; die Rechenkerne (`integer-llm-*`) bleiben ohne. Bis hierher war sie nur im Testprofil an, und eine Rechnung im Konsenspfad wäre im ausgelieferten Programm an den Rändern still umgelaufen. Belegt am Knoten (NODE 0.64.0): `myl_ledger` wird mit `-C overflow-checks=on` übersetzt, `integer_llm_kernels` ohne. Alle 4 359 Tests liefen schon immer mit eingeschalteter Prüfung.
- `myl-pod` 0.41.1.

### v0.50.0 (2026-10-26): Eine verlorene Runde kostet nicht den Auftrag (Fund 654; `myl-pod` 0.41.0)

- 📌 **Fund 654**, gesehen im langen Lauf über Docker mit Störer: Eine
  Runde zu Shard 1 ging auf der Leitung verloren (IO-Fehler), dem Shard
  fehlte damit eine Position im KV-Speicher, und jede folgende lehnte er ab
  („hinter dem Ende des KV-Speichers“). Der Koordinator schickte trotzdem
  alle weiter, und der Auftrag scheiterte. Jetzt bricht die erste
  fehlgeschlagene Runde den Durchlauf ab (`pump` meldet sie), die Segmente
  dieses Durchlaufs werden verworfen, die Shards vergessen die Sitzung, und
  `run_prompt` rechnet **einmal** neu. Scheitert auch das, kommt nichts
  zurück und kein halbes Segment bleibt im Bündel. Vorher wurde ein halber
  Durchlauf sogar als Segment vermerkt, sobald ein Shard etwas lieferte.
- `tests/verlorene_runde.rs` (neu): Ein Weg im Prozess verliert genau eine
  Rechenrunde zu Shard 1; die Antwort gleicht der ohne Verlust, die Zahl
  der Segmente auch, keine Kennung doppelt. Gegenprobe im selben Test:
  Bleibt Shard 1 weg, kommt nichts und kein Segment bleibt stehen. Ohne die
  Wiederholung rot.
- `myl-pod` 0.41.0.

### v0.49.1 (2026-10-26): Das Podwerk nennt je Auftrag seine Dauer (`myl-pod` 0.40.1)

- Je Auftrag eine Zeile `[myl-pod] Epoche …: … Prompt-Token, … neue in … ms`.
  Gebraucht im Lauf über Docker: Dort gab die Ortsleitung des Knotens nach
  45 s auf, während das Podwerk noch rechnete, und ohne Zeit war nicht zu
  sagen, ob die Shards rechneten oder das Netz wartete. Gegenstück im Knoten:
  `shardrelais` mit der Dauer jeder Runde.

### v0.49.0 (2026-10-26): Ein Pod über Knoten (`myl-pod` 0.40.0)

- ⚑ `shardweg::UeberDenKnoten` (neu): Der Koordinator fragt die Shards der
  Pod-Mitglieder über die Relaisleitung seines Knotens; der reicht über das
  Netz an den Knoten des Mitglieds und der an seinen Shard. Die Mitglieder
  kommen aus dem Podbild der Kette in Shardreihenfolge. Belegt im TESTCLIENT
  (`pod_ueber_knoten`): ein Torknoten ohne Shard, sechs Miner, ein Pod aus
  vier Shards, acht Token Token für Token wie dieselben Grenzen im Prozess.
- ⚑ **`podwerk::Podwerk`** (neu): ein Ortsdienst, der über den Pod der
  Kette rechnet statt über ein Modell im eigenen Prozess. Er hält nur den
  Wortschatz, fragt je Auftrag das Podbild, baut je Epoche einen
  Koordinator über `UeberDenKnoten` und reicht im letzten Sechstel der
  Epoche das von den Positionen unterschriebene Bündel über die Leitung ein
  (einmal je Epoche, die Länge nennt das Podbild). `myl-pod-node
  --podrelais <host:port> --podrelaisausweis <datei>` wählt ihn; den
  Ausweis liest er erst, wenn er ihn braucht, denn der Knoten startet nach
  ihm. `--knotenschluessel <datei>` leitet den erwarteten Knoten aus dessen
  Konsensschlüssel ab, statt ihn als Hex zu verlangen.
- 📌 Fund 638, Rest: `tests/vier_prozesse_ein_pod.rs` und
  `tests/training_ueber_den_draht.rs` ließen je Shard einen Ordner
  `myl-shardausweis-*` liegen; jetzt weg, sobald der Shard seine Adresse
  nennt (er hat den Ausweis dann gelesen). Mit leerem Temp-Ordner geprüft.
- `myl-pod` 0.40.0.

### v0.48.0 (2026-10-23): Ein Ausweis und eine Gesamtfrist für die Shardtür; das Token gegen das Vokabular (Funde 611, 613; `myl-pod` 0.39.0, `myl-dispatcher` 0.11.2)

Aus dem Sicherheitsaudit vom 2026-10-23.

- ⚑ **Fund 611:** Die Tür des Shards nahm Inferenzschritte, Zeitproben und
  **Trainingsaufträge** ohne Ausweis an. Sie hört auf der Rückschleife, aber
  jeder Prozess der Maschine kann wählen, und den Port zeigt `lsof`: Ein
  fremdes Programm belegte die Tür, liess auf Kosten des Miners rechnen oder
  veränderte den Trainingszustand, den der Miner danach unterschreibt. Mit
  Pods über Maschinen wäre es ein Fernangriff. Jetzt verlangt
  `Shardstelle::oeffnen` (und `oeffnen_mit_training`) einen `Ausweis`
  (32 Bytes), jede Anfrage beginnt mit ihm, in konstanter Zeit verglichen,
  vor der Länge; `UeberDenDraht::neu` nimmt Adresse **und** Ausweis je Shard;
  `myl-shard` verlangt `--ausweis <datei>` und startet ohne nicht.
  **Zweiter Teil:** Tür und Ortsdienst setzten ihre Frist je Lesevorgang;
  wer alle 29 s ein Byte schickte, lief nie ab, auch schon vor dem Ausweis
  (eine Viertelstunde je Verbindung). Jetzt `Fristleser`: eine Frist für die
  ganze Anfrage, beim Ortsdienst je Rahmen.
  **Gegenproben:** eine Zeitprobe mit falschem Ausweis bekommt keine
  Antwort und die Tür meldet „falscher Ausweis“ (`grenzen_der_kette`); ein
  Leser mit Frist je Vorgang lässt zwanzig getröpfelte Bytes durch, der neue
  bricht nach 300 ms ab.
- ⚑ **Fund 613:** Der Shard gab eine Token-Kennung aus der Nachricht
  ungeprüft an `embed_token`; eine Kennung hinter dem Vokabular brachte den
  Prozess zum Absturz, nachdem er den Cache der Sitzung schon herausgenommen
  hatte. Der Zweig der Aktivierungen prüft seine Länge seit Fund 41 genau
  aus diesem Grund. Jetzt wird die Kennung vorher gegen das Vokabular
  gehalten. **Gegenprobe:** Ohne die Prüfung stürzt
  `ein_token_hinter_dem_vokabular_wird_abgelehnt` in `model.rs` ab.
- **Fund 599:** `ctutils` 0.4.5 in der Sperrdatei von `myl-pod`.
- `myl-dispatcher`: Die Liste der `unsafe`-Stellen im Kopf von
  `local/mod.rs` nannte `proc_listchildpids` nicht.
- Belege: Clippy und alle Tests beider Kisten grün, auch die beiden mit
  vier echten `myl-shard`-Prozessen.

### v0.47.1 (2026-10-22): Eine Werkzeugkette für alle Kisten; Fund 595 (`myl-pod` 0.38.1, `myl-dispatcher` 0.11.1)

- `rust-version` auf 1.99 in `myl-pod`, `myl-dispatcher`; die Werkzeugkette steht jetzt einmal,
  in `rust-toolchain.toml` (1.99.0), und die CI baut mit genau ihr statt mit
  einem wechselnden `stable` und zwei Mindestfassungen (1.85 und 1.88).
  ⚑ **Dazu Code, und zwar mit Absicht:** Mit `rust-version = "1.99"` gibt Clippy
  zwei Regeln frei, die es bei 1.85 zurückhielt (`manual_is_multiple_of`,
  `chunks_exact` mit fester Größe). Festlegung des Projektinhabers:
  umschreiben, nicht abschalten. Hier: `myl-pod` 2 Zeilen (`wire.rs`, eine Probe).
  `x % n == 0` wird `x.is_multiple_of(n)`, `chunks_exact(N)` wird
  `as_chunks::<N>()`. Für `n ≠ 0` bitgleich; jede Stelle mit variablem
  Teiler ist einzeln angesehen und vorher gegen null geschützt (bei
  `is_multiple_of(0)` stünde `x == 0`, wo `x % 0` abbricht).
- 📌 **Fund 595:** `tests/grenzen_der_kette.rs` behauptete das Probeartefakt
  mit `assert!(vorhanden(..))`. Mit `MYL_OHNE_ARTEFAKTE` meldet `vorhanden`
  „überspringen“, und die Probe brach mit „das Probeartefakt fehlt“ ab,
  auch auf einer Maschine, die es hat. Jetzt kehrt sie zurück; ein fehlendes
  Artefakt ohne Erlaubnis meldet `vorhanden` selbst. Die CI fuhr die Datei
  nicht und sah es deshalb nie.
- **Eine Abfrage für alle Proben mit Artefakt** (2026-10-23): Sechs Dateien
  sprangen ohne Artefakt still ab (`if !dir.exists() { return; }`), genau
  das, was Fund 113 für die übrigen Proben abgeschafft hatte, und zwei
  weitere in `grenzen_der_kette.rs` behaupteten es hart. Alle fragen jetzt
  `artefakte::vorhanden`: mit Erlaubnis überspringen, ohne Erlaubnis und ohne
  Artefakt auffallen. Damit fährt die CI `myl-pod` ganz statt nur `--lib`,
  `adversarial` und `koordinator_byzantinisch`.
- **Belege:** `cargo metadata --locked --offline` gegen den Vorrat in jeder
  Kiste; die Wache der CI hält Fassung und Werkzeugkette zusammen. Nach dem
  Umschreiben: Clippy mit `-D warnings` still (die Kerne über alle vier
  Merkmale), `cargo test` rc=0 in allen zehn berührten Kisten (die Kerne auch
  mit `cpu-simd`), Konformität mit `sparrow-0.6b-int8` 55/55, die vier
  Abdrücke unverändert (`cb696efd3817e575` über 24 Vektoren), Gleitkomma-Audit
  grün.

### v0.47.0 (2026-10-22): Der Pod rechnet nach den Grenzen der Kette, Netz vor Mensch (`myl-pod` 0.38.0, `myl-dispatcher` 0.11.0)

Stufe 4 des Dispatchers (5.7), abgeschlossen mit NODE v0.52.0.

- `myl-pod`:
  - `Pipelinewerk::laden_mit_grenzen`, `Trainingswerk::aus_modell_mit_grenzen`
    und `myl-pod-node --grenzen`: die Grenzen der Kette, geprüft mit
    `grenzen_pruefen` und abgelehnt statt zurechtgerückt.
  - `ShardNode::modell_profil` liest Ebenenarten, Zustandsmaße, geteilten
    Experten und Ausgangstor aus dem geladenen Modell; am echten int4-35B
    gleich dem Profil der Kette.
  - `ShardNode::zeitprobe`; die Tür des Shards beantwortet die Zeitprobe aus
    `myl_types::zeitprobe` vor jeder anderen Anfrage.
  - `myl-shard --konsensschluessel`: Der Knoten startet den Shard mit dem
    Schlüssel, unter dem der Miner angemeldet ist.
  - `myl-shard --von --bis` lädt über `load_model_fuer_netz_bereich`: Ein
    Knoten mit Teilablage startet seinen Shard aus den Dateien seines
    Bereichs (Fund 589, INTEGER_LLM v0.145.0).
  - Die Gegenzeichnung kommt aus `myl_types::gegenzeichnung`.
- `myl-dispatcher` (P8): `Vorrang::Netz` vor `Agent`; `Modellbedarf::bereich`
  für den Shard eines Rechners; eine Ablehnung nennt, wer den Platz hat und
  dass man für die nächste Epoche weniger zusagt (Festlegung E7).
- **Belege:** `tests/grenzen_der_kette.rs` (Inferenz und Training mit
  ungleichen Grenzen gleich, falsche Grenzen abgelehnt, Zeitprobe gebunden,
  auch über die Tür), `das_netz_kommt_vor_dem_agenten_und_sagt_es`;
  `cargo test` rc=0 in beiden Kisten.

### v0.46.0 (2026-10-21): Ebenenzeit im Eichbuch, ein Shard mit beliebigem Ebenenbereich (`myl-pod` 0.37.0, `myl-dispatcher` 0.10.0)

Stufe 4 des Dispatchers, vorgezogen und geplant auf Bitte des Projektinhabers (2026-10-21): Ein Pod verteilt seine Ebenen nach Kapazität und gemessener Ebenenzeit seiner Mitglieder statt gleich. Hier P1 (Eichbuch) und P2 (Ladeweg).

- **Eichbuch** (`myl-dispatcher`): `Eichung` trägt `ebenenzeit_us` und den
  `rechenweg` der Messung, `Eichbuch::ebenenzeit` liest sie; alte Bücher
  ohne die Felder lesen sich weiter.
- ⚑ **`myl-shard --von a --bis b`** (`myl-pod`): der Ebenenbereich als
  Eingabe statt aus `--shard`/`--shards` gerechnet; ohne beide gilt der
  gleiche Schnitt. Erster und letzter Shard folgen aus dem Bereich. Ein
  ungültiger Bereich endet mit Rückgabe 2 und Grund.
- **Was P2 nicht brauchte:** Ein Shard berührt schon heute nur seine
  Ebenen; angewärmt wird im Rechenweg, und nur, was ein Token wählt. Die
  Platte trägt weiter das ganze Artefakt (Festlegung E6); die erste Ladung
  prüft die Summen aller Dateien einmal.
- **Belege:** neue Probe `ungleiche_bereiche_rechnen_dasselbe`: vier echte
  Prozesse mit 3, 7, 13 und 5 Ebenen liefern dieselben Token, denselben
  Abdruck (`2a13b710…`), dieselbe Arbeit (12 999 998) und dieselben 13
  Segmente wie der gleiche Schnitt; Gegenproben für umgekehrten, zu langen
  und halben Bereich; `die_ebenenzeit_steht_im_buch`. `cargo test` und
  Clippy rc=0 für beide Kisten.

### v0.45.3 (2026-10-21): Die Modelle heißen nach Tieren (`myl-pod` 0.36.2, `myl-dispatcher` 0.9.1)

Die Projektmodelle heißen seit heute nach Tieren, mit Größe und Speicherform als Anhängsel (Festlegung des Projektinhabers): `myelith-0.6b` ist `sparrow-0.6b-int8`, `myelith-4b` `pigeon-4b-int8`, `myelith-30b-a3b` `magpie-30b-a3b-int8`, `myelith-35b-a3b` `raven-35b-a3b-int8`. In den Dateien eines Artefakts steht kein Name, also bleiben Abdrücke und Register gültig. Die Proben des Pods rechnen am `sparrow-0.6b-int8` (Vorgabe von `MYL_POD_MODELL`); ein Etikett in den Proben des Dispatchers heißt `raven-35b-a3b-int8`. Kein Verhalten geändert.

### v0.45.2 (2026-10-21): Im Netz rechnet nur das 35B; die Netzproben rechnen im Prüfnetz (`myl-pod` 0.36.1)

**Festlegung des Projektinhabers:** Netzmodell ist allein das 35B (int8 und
int4), als untere Grenze der Leistungsfähigkeit. Einzelheiten unter
INTEGER_LLM v0.141.0.

- **Das ausgelieferte Programm lädt kein kleines Modell mehr im Netz.** Der
  Release-Bau von `myl-shard` lehnt `myelith-0.6b` und `myelith-4b` mit
  ihrem Abdruck ab („steht nicht auf der Netzliste“) und startet mit
  `myelith-35b-a3b-int4` den Shard.
- **Die Proben behalten das 0,6B**: `integer-llm-runtime` steht zusätzlich
  als Entwicklungsabhängigkeit mit dem Merkmal `pruefnetz` im Manifest. Damit
  baut `cargo test` den Pod und seine Programme mit dem Block `pruefnetz` des
  Katalogs, `cargo build --release` nicht; das 35B passt in keinen
  Probenlauf.
- **Belege:** `cargo test` Rückgabe 0 (143 s, alle Netzproben mit dem echten
  0,6B); der Testbau von `myl-shard` startet mit dem 0,6B, der Release-Bau
  nicht. Sperrdateien nachgezogen.

### v0.45.1 (2026-10-21): Der Pod lädt nur, was auf der Netzliste steht (keine Kiste geändert; Fund 585)

- Der Pod lädt auf jedem Weg über `load_model_fuer_netz` (v0.45.0), und das
  prüft seit runtime 0.100.0 den **Abdruck** des Artefakts gegen die
  Netzliste im Modellkatalog, nicht mehr nur `betrieb` (Fund 585, INTEGER_LLM
  v0.140.0). Ein Artefakt, dessen Konfiguration von Hand verändert wurde,
  oder eines ohne Freigabe startet keinen Shard. Nur die Sperrdatei
  nachgezogen; die Proben mit dem echten 0,6B laden es über die Liste.

### v0.45.0 (2026-10-19): Der Netzbetrieb lädt kein privates Modell (`myl-pod` 0.36.0)

Anlass: private lokale Modelle (INTEGER_LLM v0.137.0). Ein Artefakt mit
`betrieb: lokal` in `model_config.json` ist nicht für den Netzbetrieb
zugelassen, etwa Flash-Next unter `qwen-community-1.0`, dessen Lizenz
Inferenz für Dritte nicht erlaubt, oder jedes mit dem Bauskript selbst
gebaute Modell.

- ⛔️ **Jeder Ladeweg des Pods geht über `load_model_fuer_netz`**: der Start
  (`main.rs`), das Pipelinewerk, das Trainingswerk und `myl-shard`. Er prüft
  die Angabe vor dem Laden und bricht mit dem Grund ab; ein unbekannter Wert
  gilt nicht als zugelassen. Der Aufruf steht ausdrücklich da und nicht als
  umbenanntes `load_model`, damit ein neuer Ladeweg ihn nicht still verliert.
- **Beleg:** `cargo test` mit Rückgabe 0, Clippy mit `-D warnings` still;
  die Sperre selbst prüft `ein_privates_modell_ist_fuer_das_netz_gesperrt`
  in der Laufzeit.

### v0.44.0 (2026-10-18): Ein Arbeitskontext für den Agenten vor den häufigen Experten (`myl-dispatcher` 0.9.0, Fund 562)

Anlass: die neue Stufe extrem der Agentenmessung. Das int8-35B schaffte
auf 24 GiB 0 von 15 Aufgaben, und jeder Lauf endete nach höchstens fünf
Werkzeugaufrufen mit „Kontext voll“ bei 8192 Token.

- **Fund 562:** Der Plan gab nach dem Minimum (`KONTEXT_MINDESTENS`, 8192)
  jedem häufigen Experten Vorrang vor jedem weiteren Token Kontext
  (Festlegung vom 2026-10-15). Lief das int8 eine Weile, belegte der
  Dateicache den Speicher, und es blieb beim Minimum. Ein Agent braucht
  aber allein für Systemprompt mit vollem Werkzeugsatz (gemessen 4200 bis
  4540 Token) und Antwortreserve (4000) mehr als 8192; nach dem ersten
  Werkzeugergebnis war nichts mehr zu verdichten. Zwei Zahlen an zwei
  Orten, die nichts voneinander wussten.
- **Behebung, mit Zustimmung des Projektinhabers:** Neue Stufe im Minimum,
  `plan::KONTEXT_VOR_EXPERTEN` = 32 768. Nach den dichten Gewichten kommt
  der Arbeitskontext bis dorthin (höchstens der eingestellte), dann die
  häufigen Experten, dann der Rest des Kontexts. Die Regel vom 2026-10-15
  gilt weiter oberhalb dieser Schwelle. Gemeinsamer Teil beider Schritte:
  `kontext_erweitern`.
- **Warum nicht einfach ein höheres Minimum:** Das Minimum entscheidet über
  die Aufnahme. Die dichten kleinen Modelle brauchen 112 bis 144 KiB je
  Token; bei 32 768 hieße das 3,5 bis 4,5 GiB fest, und ein 4B würde auf
  einem kleinen Rechner abgelehnt. Beim 35B kostet die neue Stufe 480 MiB,
  rund 160 der seltensten unter gut 2000 häufigen Experten.
- **Belege:** `die_haeufigen_experten_kommen_vor_dem_arbeitskontext`
  angepasst (vorher Kontext 4096 und zwei Experten, jetzt 55 296 und einer;
  der alte Wert steht im 📌-Absatz), neu
  `der_kontext_vor_den_experten_geht_vor_und_nur_bis_dahin` (zu wenig
  Speicher: aller Kontext, kein Experte; genau 32 768; 32 768 und ein
  Experte). `cargo test` 48/48, Clippy still. Der Hinweis im Plan sagt
  jetzt „vor dem restlichen Arbeitskontext“.

### v0.43.1 (2026-10-17): Ein Verzeichnis ist auch unter Windows kein leeres Eichbuch (`myl-dispatcher` 0.8.1, Fund 559)

Anlass: Der neue CI-Job „Klient und Agent (windows-latest)“ war beim ersten
Lauf rot, im Schritt `cargo test` dieser Kiste, mit genau einem Test:
`local::eichung::proben::ein_kaputtes_buch_ist_ein_fehler` scheiterte an
der Zusicherung „ein Verzeichnis ist kein Buch“. Unter Wine war derselbe
Test grün.

- **Fund 559:** `Eichbuch::lesen` las eine fehlende Datei als leeres Buch
  und erkannte „fehlt“ an der Fehlerart `NotFound`. Windows meldet diese
  Art auch beim Lesen eines **Verzeichnisses** (hier das Temp-Verzeichnis
  des Läufers), das Buch galt dann als leer. Folge außerhalb des Tests:
  Läge unter dem Pfad des Eichbuchs ein Verzeichnis, rechnete der
  Dispatcher still mit Vorgaben statt einen Fehler zu melden.
- **Behebung:** Leer ist das Buch nur, wenn `NotFound` kommt **und** unter
  dem Pfad nichts liegt (`symlink_metadata` scheitert). Liegt dort etwas,
  ist es ein Fehler mit Pfad und Meldung, auf jedem System gleich.
- Belege: `cargo test` 47 von 47 auf macOS, Clippy mit `-D warnings` ohne
  Meldung. Die Bestätigung auf echtem Windows bringt der nächste CI-Lauf;
  Wine bildet diese Fehlerart nicht nach und taugt dafür nicht als Probe.

**Ältere Einträge** (v0.43.0 und davor, 44 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- COMPUTE_PIPELINE/README/README.md`.
