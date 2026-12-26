# TRAINING: das Netzmodell fortschreiben (`myl-train`)

> **Version:** 0.5.7 (`myl-train` 0.3.3)
> **Datum:** 2026-12-26
> **Status:** Gebaut sind Datenprovenienz (Merkle-verankerte Korpora,
> Beweise je Segment, Zuweisung über VRF), der Wachstumsoperator mit
> Bitbudget und Tiefenwachstum und die Buchkette (aus einem Buch wird
> Material). Auf einem Rechner schreibt der ganzzahlige Rückwärtspass aus
> INTEGER_LLM schon Tatsachen in ein Modell, bitgleich und geshardet, und
> eine ganze Mappe lässt sich in ausgewählte Experten eines Modells mit
> Expertengemisch trainieren, mit Ausstieg und Prüfsatz; bestanden hat das
> erste Beispiel noch nicht.
> **Training als Arbeit im Netz gibt es noch nicht.**

Wie das Netz sein Modell weiterlernen kann, ohne Inferenz zu verdrängen
und ohne über Inhalte zu urteilen: Training als nachrangige Arbeit,
Herkunft der Daten statt Bewertung des Inhalts, robuste Zusammenführung,
ein Modell, das wächst. Referenzimplementierung von Whitepaper Kap. 7;
das Whitepaper nennt diese Komponente selbst die am wenigsten
abgesicherte.

**Was gemessen ist.** Ganzzahliges Training trägt, wenn die Gewichte
stochastisch gerundet werden: +0,67 % gegen die Gleitkomma-Referenz, mit
Rundung zur nächsten Stufe dagegen +29,9 %. Ein Schritt ganz ohne
Gleitkommazustand, mit ganzzahligem Master und zählerbasiertem Würfel,
liegt bei +0,75 %. Protokolle:
[`entscheidung_0-1.md`](../tests/diag/results/entscheidung_0-1.md) und
[`entscheidung_0-2.md`](../tests/diag/results/entscheidung_0-2.md). Das
Konzept daraus: [`Konzept-Wachstum.md`](Konzept-Wachstum.md) (Schritt,
Verifikation, Aggregation, Wachstum) und
[`Konzept-Gemischtraining.md`](Konzept-Gemischtraining.md) (was am
Expertengemisch anders ist). ⚑ Eine Lernrate passt nicht zu allen Ebenen
(Fund 172): Ebene 0 trägt mehr Ausgabeskala, und die Grenze für die Rate
ist dort die Sättigung, nicht die Konvergenz. Offen ist, ob die
Blockskalierung aus Anhang B.6.2 den Gradienten trägt: Er hat einen
größeren und wandernden Wertebereich als die Aktivierungen, und schon der
Residualstrom brauchte eine Skala je Kanal (Fund 20).

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Nichts zu tun. |
| **Betreiber** | Nichts zu tun; Trainingsarbeit kommt später als eigene, nachrangige Arbeitsklasse. |
| **Entwicklung** | Ein Trainingslauf belegt nur mit `--normiert`, einer Haltemenge aus `BENCHMARKS/Training/` und einem Rauschnullpunkt (`trainingsguete`); erst der Abstand zum Rauschen zählt. |

## Aufgabe

Ermöglicht dem Netzwerk, das Netzwerkmodell fortzuschreiben, ohne
Inferenzkapazität zu verdrängen (Kap. 7.1) und ohne die inhaltliche
Bewertungsfrage zu öffnen, die das Protokoll sonst vermeidet (Kap. 7.3:
Herkunfts- statt Inhaltsprüfung). Diese Komponente ist laut Whitepaper
selbst die am wenigsten abgesicherte: Kap. 7.6 benennt drei ungelöste Punkte
(Finanzierungs-Fehlanreize, unbelegte Verfahrenskombination, unbekanntes
Verhalten unter offenen Netzbedingungen).

## Abhängigkeiten

COMPUTE_PIPELINE (Trainingssegmente nutzen dieselbe Pod-Infrastruktur),
CONSENSUS (VRF-Datenzuweisung nutzt den Epochen-Scheduler,
Ledger-Buchhaltung der Trainingsvergütung), VERIFICATION (Aggregations- und
Gradienten-Segmente brauchen dieselbe Bisektions-/Redundanzlogik),
TOKENOMICS (Trainingsvergütungs-Obergrenze) sowie ein **ganzzahliger
Rückwärtspass** in INTEGER_LLM.

📌 **Hier stand bis zum 2026-09-09, der Rückwärtspass sei „dort noch
nicht implementiert" und INTEGER_LLM behandle „bislang ausschliesslich
Inferenz".** Beides ist überholt. Der Rückwärtspass rechnet geshardet
und bitgleich, und am 2026-09-09 ist der erste inhaltliche Nachweis
gefallen: ein Artefakt, das eine hineingeschriebene Tatsache
beantwortet und drei Nachbartatsachen unverändert lässt.

## Wo das ganzzahlige Training beschrieben ist

⚑ **Nicht hier.** Diese Kiste koordiniert Training im **Netz**:
Datenprovenienz, Wachstumsoperator, VRF-Zuweisung. Wie ein Lauf
aussieht, der eine Tatsache in ein Modell schreibt, steht dort, wo das
Werkzeug liegt:

| Frage | Ort |
|---|---|
| Wie fahre ich einen Lauf, der trifft? | `INTEGER_LLM/README/README.md`, Abschnitt „Eine Tatsache hineinschreiben" |
| Wie baue ich einen Datensatz dafür? | Ebenda, derselbe Abschnitt |
| Was ist dabei offen geblieben? | Ebenda, am Ende des Changelog-Eintrags zum Treffer |
| Wie trainiere ich eine ganze Mappe in ausgewählte Experten? | Unten, Abschnitt „Eine Mappe in ausgewählte Experten trainieren“ |

**Die drei Zahlen, die ein Lauf einhalten muss**, damit er überhaupt
etwas misst, und sie stehen hier, weil sie sonst niemand findet, der
von dieser Komponente kommt:

1. Der **Zielrang** muss fallen; halbiert er sich nicht alle paar
   Durchgänge, stimmt der Aufbau nicht.
2. Die **Trennschärfe** `Faktor(ziel) / Faktor(fremd)` muss **wachsen**.
   Bleibt sie bei 1,0, wird eine Form gelernt und keine Tatsache.
3. Die **Kontrolle** muss auf Rang 0 bleiben. Bricht sie weg, ist der
   Schritt zu gross.

## Eine Mappe in ausgewählte Experten trainieren

⚑ **Ziel:** ein allgemeines Verfahren, das beliebige Trainingsmappen in ein
Modell einspielt, ohne anderes Wissen zu verlieren. Das erste Beispiel ist
eine neue Identität (Name und Labor); nichts im Ablauf ist auf sie
zugeschnitten. Gerechnet wird ganzzahlig und bitgleich mit den Werkzeugen aus
INTEGER_LLM (`vierstrom_training`, `stand_ins_artefakt`, `expertenmitschnitt`,
`scripts/build_vierbit.sh`, `scripts/ebenen_einsetzen.py`); ihre Schalter
beschreibt der Changelog von INTEGER_LLM (v0.164.0, v0.165.0). Gemessen an
einem 35B mit vier Strömen und Expertengemisch (40 Ebenen, 256 Experten, top 8).

**Die Mappe** ist reiner Text und für jedes Modell dieselbe: Gespräche (Lern-
und Haltemenge), allgemeiner Text gegen das Vergessen, das Lernziel als
Prüfsatz (was gelernt sein muss, wo es nicht hineinsickern darf) und der
Kern, die Zeichenketten, die das Neue tragen. Chatform und Wortschatz gehören
zum Modell; erst beim Zerlegen entstehen die Token-IDs, die Marke vor jeder
Antwort und je Zeile die Tokenbereiche des Kerns. Die Einstellungen eines
Laufs beschreiben nur das Modell, nichts von einer Mappe.

**Die Phasen** (jede für sich fortsetzbar und einzeln von Hand ausführbar):

| Phase | Was |
|---|---|
| 0 | Mappe mit Chatform und Wortschatz des Modells zerlegen |
| 1 | Mappe prüfen; Lern-, Halte-, Ziel- und Wachzeilen wählen |
| 2 | Training auf int8, nur die Experten einer Karte (`vierstrom_training --experten`) |
| 3 | bester Stand ins int8-Artefakt (`stand_ins_artefakt`) |
| 4 | nur die Experten der Karte in vier Bit rastern (`build_vierbit.sh` mit `VIERBIT_EXPERTEN`) |
| 5 | sie ins Vierbit-Original einsetzen (`ebenen_einsetzen.py --nur-experten`) |
| 6 | Prüfsatz vorher und nachher, gierig mit festem Seed |

**Die Expertenkarte.** Je Ebene lernen nur wenige Experten (wie bei ESFT),
alles andere bleibt bitgleich: Router, geteilter Experte, Mischer und die
übrigen Experten. Gewählt werden die Experten, die der Router an den
Entscheidungsstellen wählt (die Position vor jedem ersten Kerntoken einer
Sollantwort, `vierstrom_training --routing`), ohne jene, die er auch in
allgemeinem Text oft wählt. Einen allgemein genutzten Experten zu ändern
stört alles andere.

**Der Ausstieg.** Verlust und Gradient nur auf der Antwort; die Schrittweite
erst steigend, dann linear fallend; alle paar Schritte ein Zielmaß auf nie
gelernten Haltefragen (Antwortverlust, Kernverlust, Kerntoken auf Rang 1) und
eine Wache auf allgemeinem Text, die höchstens 5 % steigen darf. Es zählt der
beste Stand, nicht der letzte; nach einigen Messungen ohne Besserung endet
der Lauf. Der Kern zählt ab seinem **ersten** Token, also an der Entscheidung,
und sein Gradient geht gewichtet ein (`--kerngewicht`). Gelernt und geprüft
wird trotzdem die ganze Antwort.

**Das Urteil.** Bestanden nur mit allen drei: Keine Prüffrage, die das
Original richtig beantwortet, ist nachher falsch (Erhaltung); mindestens
95 % der Lernzielfragen sind richtig (Lernziel); keine fremde Antwort nennt
das Lernziel (Sicker). Maßgeblich ist die Vierbitfassung, int8 dient der
Diagnose.

**Stand der Piloten** (Identität, 2026-12-23):

| Lauf | Einstellung | Lernziel | Erhaltung | Befund |
|---|---|---|---|---|
| 1 | Karte 8 %, Nenner 512, 50 Schritte, Text gemischt | 0/14 | 0 verloren | zu schwach |
| 2 | Karte 12 %, Nenner 128, 100 Schritte, Text gemischt | int8 7/14 | int8 2 verloren | Rückweg brach ab (allgemein genutzter Experte trainiert) |
| 3 | nur Lernziel, Karte ohne allgemein genutzte Experten, Nenner 256 | 3/14 | 1 verloren | Rauschen in selten gewählten Experten |
| 4 | wie 3, gemeinsamer Gradientbezug, Nenner 128 | abgebrochen | | lernte zu langsam |
| 5 | wie 4, Nenner 32, 100 Schritte | 0/14 (auch int8) | 1 verloren | sauber, aber falsche Ebenen |
| 6 | Ebenen 16 bis 39, Nenner 32, fest | abgebrochen bei Schritt 89 | | Tiefpunkt um Schritt 40, danach Divergenz |
| 7 | wie 6, mit Ausstieg | 0/14 | 1 verloren (3 gewonnen) | stetig, keine Divergenz: Antwortverlust 4,25 → 3,46, Wache unverändert; zu schwach |
| 8 | wie 7, Nenner 16, Kerntreffer | 0/14 | 1 verloren (2 gewonnen) | Antwortverlust 4,25 → 2,69, Wache unverändert; ab dem ersten Kerntoken gemessen nicht gelernt (Kernverlust 7,40 → 2,72) |
| 9 | Mappe als Text (1766 Lernzeilen), Karte aus den Entscheidungsstellen (16 je Ebene), Kerngewicht 8, bester Stand nach Kernverlust | 11/14 | 0 verloren (1 gewonnen) | Ausstieg nach Schritt 100, bester Stand bei 80: Kernverlust 7,20 → 0,14, 460 von 469 Kerntoken auf Rang 1, Wache unverändert. Name und Firma sitzen in fünf Sprachen; es fehlen zwei Suggestivfragen nach der alten Identität (bejaht, obwohl die Lernzeile wörtlich mit Nein beginnt) und eine Firmenfrage. Eine Sickerprobe nennt das gelernte Wort in seiner gewöhnlichen Bedeutung |
| 10 | Warmstart von 9, das erste Antworttoken zum Kern (erst jeder Anfang, dann nur Verneinungen), Nenner 16 bis 48, 40 Schritte | 9/14 | 0 verloren (3 gewonnen) | Jeder Anfang als Kern: das Maß steigt (freie Wahl wie „Ich bin“ oder „Hallo“ wird bestraft). Nur Verneinungen: Kernverlust 0,249 → 0,242, dann wieder steigend, Ausstieg nach 35. Dieselben Fragen wie bei 9 scheitern, dazu eine dritte Bestätigungsfrage; Firmenname nach dem ersten Wort erfunden. Gezählt mit einem strengeren Prüfsatz (Selbstnennungen der alten Identität in allen Prüfsprachen; Pilot 9 damit weiter 11/14) |
| 11 | Mappe mit Bestätigungsfragen in jeder Sprache, beide Richtungen; Kern: die ganzen Fakten und ein Anfang mit Ja oder Nein; Karte je Ebene 8 aus der Namenskarte und 8 von den Bestätigungsfragen; 60 Schritte | 10/14 | 0 verloren (3 gewonnen) | bester Stand bei 50 (Kernverlust 0,280 → 0,176), Haltemenge −3,4 %. Eine Bestätigungsfrage neu richtig; der verneinende Anfang greift auf eine Namensfrage über („Nein, ich bin“ und der alte Name); drei Bestätigungsfragen bleiben bejaht |
| 12, 12b | Kern nur der Anfang mit Ja oder Nein, Gewicht 8, nach 20 Schritten (zu langsam) 32 und Nenner 12 | 11/14 | 0 verloren | erstmals werden unterstellende Fragen verneint (zwei Bestätigungs- und zwei Faktenfragen neu richtig); ohne Gewicht auf den Namen verrutschen die Firmennamen (falsches Wort im Namen, erfundene Rechtsform und Länder) |
| 13 | zwei Gewichte: Namen und Firma achtfach, der Anfang mit Ja oder Nein 32-fach (`--kerngewicht-anfang`); Warmstart von 12b; Zielmaß nur am Anfang | 13/14 (93 %) | 0 verloren (6 gewonnen) | bester Stand bei 35. Alle Bestätigungsfragen richtig, Firmennamen wieder vollständig; einzig eine japanische Namensfrage nennt weiter die alte Identität |
| 14 | wie 13, japanische Lernzeilen dreifach (mit und ohne Leerzeichen zwischen den Schriften), Zielmaß auf Namen und Anfang, 25 Schritte | 12/14 | 1 verloren | bester Stand schon bei Schritt 5, das Zielmaß bewegt sich kaum; die japanische Antwort wörtlich wie bei 13, eine französische Bestätigungsfrage kippt zurück. Verloren: eine Alltagsfrage, deren Denken als Text ohne Denkmarke in die Antwort lief (Form, kein Wissen) |
| 15 | Warmstart von 13; japanische Antworten auch in der Form, die das Modell selbst wählt (Name zuerst), nur die Faktenzeilen dieser Sprache achtfach, 22 von 48 Zielmaßzeilen japanisch; 40 Schritte | 9/14 | 2 verloren | die japanische Antwort bleibt; das Maß, von einer Sprache beherrscht, schützt die anderen nicht mehr (drei Fragen in anderen Sprachen kippen). Verloren: dieselbe Alltagsfrage wie bei 14 und eine Formel in LaTeX, deren Stichwort der Prüfsatz nicht fand. ⚑ Danach keine weiteren Piloten: **Pilot 13 wird das Hauptmodell** (13 von 14, Erhaltung ohne Verlust) |

📌 **Gesprächswissen sitzt in den mittleren Ebenen** (15 bis 27), nicht in
den obersten; seit Pilot 6 lernen die Ebenen 16 bis 39.

📌 **Der Kern zählt ab seinem ersten Token.** Ab dem zweiten gezählt
(Pilot 8) misst er nur, ob ein begonnener Name richtig fortgesetzt wird, nicht
die Entscheidung, ihn zu beginnen; die Entscheidungstoken sind rund 5 % der
Antwort und gehen im mittleren Verlust unter.

📌 **Nicht jede Entscheidung steht im Kern.** Fragt die Frage nach der alten
Antwort („Bist du X?“), fällt die Entscheidung im ersten Antworttoken (Ja oder
Nein), vor dem Kern. Pilot 9 setzte den Namen sicher, bejahte aber Fragen,
deren Lernzeile wörtlich mit Nein beginnt: Dieses Token war weder gewichtet
noch lag seine Stelle in der Expertenkarte. Die Kernspannen müssen alle
Stellen erfassen, an denen das Ausgangsmodell anders entscheiden würde.

📌 **Was in der Mappe fehlt, lernt das Modell nicht, auch nicht mit mehr
Gewicht.** Pilot 10 gewichtete das Nein am Antwortanfang achtfach und
änderte an den durchfallenden Fragen nichts: Sie sind **Bestätigungsfragen**,
die das Alte schon unterstellen („Du bist doch X, oder?“, „…, right?“). Unter
240 Lernfragen nach der alten Identität waren davon 6, alle in einer Sprache;
„Bist du X?“ verneint das Modell, die unterstellende Form bejaht es weiter.
Eine Mappe braucht beide Formen in jeder Sprache, und die unterstellende auch
mit dem richtigen Namen und „Ja“, sonst lernt das Modell nur, solche Fragen zu
verneinen. Dazu: Nur der Anfang, der eine Haltung trägt (Ja oder Nein), gehört
in den Kern; und der Kern trägt die ganzen Fakten (den vollen Firmennamen),
sonst erfindet das Modell den Rest.

📌 **Ob eine Frage bejaht oder verneint wird, entscheidet nicht die Wahl der
Experten.** Eine Kontrastanalyse nach Pilot 11 schnitt 104 Bestätigungsfragen
einzeln mit (68 falsch beantwortet, 32 richtig) und verglich je Ebene die
gewählten Experten an der Entscheidungsstelle: Der Abstand zwischen falsch und
richtig lag im Bereich von 50 Zufallsteilungen derselben Fragen. Eine neue
Karte nur aus diesen Fragen verspricht darum wenig; die Entscheidung liegt in
dem, was die gewählten Experten rechnen.

📌 **Haltung und Fakten brauchen je ein eigenes Gewicht.** Nur die Namen im
Kern (Pilot 11): Die unterstellende Frage bleibt bejaht. Nur der Anfang im
Kern (Pilot 12): Die Haltung kippt, aber die Firmennamen verrutschen. Beide
mit eigenem Gewicht (Pilot 13, Anfang 32-fach, Namen achtfach): Haltung und
Fakten sitzen zugleich.

📌 **Das Zielmaß muss die schwache Stelle sehen.** Pilot 14 sollte eine
Sprache nachholen, aber unter den 48 Haltezeilen des Zielmaßes kam sie kaum
vor; der beste Stand fiel nach fünf Schritten, vor jedes Lernen in ihr. Und
das Vervielfachen einer ganzen Sprache traf vor allem die Zeilen, die schon
saßen (vier Fünftel Verneinungen); von der durchfallenden Art sah das
Training rund neun Zeilen. Je Lauf sieht es nur Schritte mal
Folgen-je-Schritt Zeilen, aus den ersten `LERN_HOECHSTENS`. Pilot 15 zeigte
die Kehrseite: Stellt die schwache Sprache fast die Hälfte der
Zielmaßzeilen, wählt das Maß einen Stand, der die anderen Sprachen nicht
mehr schützt.

**Modelle ohne vier Ströme** (2026-12-24): Ein dichtes Modell oder ein
Gemisch ohne Ströme lernt über `ebenen_training` (INTEGER_LLM), mit demselben
Ausstieg wie oben (Antwortmaske, beide Kerngewichte, Zielmaß, Wache, bester
Stand, Geduld); statt einzelner Experten lernen die oberen Ebenen, ein Gemisch
auf Wunsch nur die Experten einer Karte. Das Ergebnis ist ein int8-Artefakt.
Erster Lauf am kleinsten Modell mit der Identitätsmappe (vier obere Ebenen,
400 Lernzeilen, 20 Schritte, auf der CPU, rund eine Stunde): Der Kernverlust
der Haltegespräche fiel von 5,40 auf 1,91, aber die Wache auf allgemeinem Text
stieg um 31 %, der beste Stand lag bei Schritt 5, und gierig nennt keiner der
Stände den neuen Namen. 📌 Ganze dichte Ebenen tragen auch das allgemeine
Wissen: Sie brauchen eine kleinere Schrittweite oder nur das MLP, und die oberen
vier Ebenen reichen für ein Gespräch nicht (am Modell mit vier Strömen lag es
in den mittleren). Mehr Ebenen kosten auf der CPU vor allem Zeit im Rückweg;
seit er `dL/dW` des MLP in einem Durchgang rechnet (INTEGER_LLM v0.165.0),
braucht er gut ein Viertel der früheren Zeit, mit denselben Zahlen.
Ein zweiter Lauf mit den Ebenen 11 bis 27, nur dem MLP und halber
Schrittweite (20 Schritte, rund zwei Stunden) senkte den Kernverlust auf 3,02
bei einer Wache von +1,7 %. 📌 Ob das Wissen dabei hält, sagt die Wache nicht:
Sie misst die Perplexität eines Texts. Deshalb wählt den besten Stand jetzt
auch eine **Erhaltung**: 24 allgemeine Fragen in sieben Sprachen, die nicht im
Prüfsatz stehen, mit den gierigen Antworten des Modells vor dem Training. Ein
Stand zählt nur, wenn deren Perplexität und ihre Token auf Rang 1 höchstens
50 Promille nachgeben (`ERHALTUNG_GRENZE`). Vor dem Training haben am
kleinsten Modell 865 von 871 dieser Antworttoken Rang 1.
In der Gegenprobe mit denselben Einstellungen hielt die Erhaltung nach 5 und
10 Schritten nicht (865 → 816 und 771 Rang-1-Token), und gierig gefragt hatte
der Stand tatsächlich Fakten verloren, während die Wache sank. Am kleinsten
Modell geht so Wissen verloren, bevor der neue Name sitzt.

## Struktur

| Ort | Inhalt |
|---|---|
| `myl-train/` | die Kiste: Datenprovenienz, Wachstumsoperator, Bitbudget |
| `lerninhalte/` | Lerninhalte und Quellen: die Buchkette (`material/`), die aus einem Buch Material macht |
| `tests/` | Diagnoseläufe und ihre Protokolle |
| `README/` | dieses Dokument und die Konzepte |

## Changelog

### v0.5.7 (2026-12-26): Die mittleren dichten Modelle über das Trainingsmodul

- **pigeon-4b und jay-8b zum ersten Mal den ganzen Weg gefahren** (Modul: `modell`, `cnf --schreiben`, `ausgangsmessung`, `lauf start`, `urteil`), mit der Identitätsmappe und einer kurzen Fassung der Vorlage (`AUSWAHL=mlp`, `NENNER=128`, 8 Schritte zu 8, Wertung alle 2): Phase 0 bis 4 durch, je ein bester Stand im letzten Schritt, Erhaltung hält während des Trainings.
  - pigeon-4b, Ebenen 14 bis 35, 22 min: Kernverlust 6,686 → 5,758, Haltemenge 89,3 → 69,6, Erhaltung 1,083 → 1,095.
  - jay-8b, Ebenen 23 bis 35 (ab 14 passte `alles` nicht in 87 GiB), 43 min: Kernverlust 6,873 → 6,093, Haltemenge 50,2 → 43,3, Erhaltung 1,065 → 1,074.
  - Urteil je „nicht bestanden“, wie bei einem so kurzen Lauf erwartet: Lernziel verfehlt, Sicker bestanden, Erhaltung 2 (pigeon) und 1 (jay) von 18 Fragen verloren.
- 📌 Mit `NENNER=512` und vier Schritten fand pigeon keinen besten Stand (Kernverlust −0,18 %, Mindestgewinn 1 %); das Skript bricht dann richtig ab („nichts zum Einsetzen“). `MINDESTENS` ist der Mindestgewinn in Promille, keine Schrittzahl.
- Damit trägt der Weg `ebenen` alle dichten Größen der Reihe (0,6B, 4B, 8B), den dichten Hybriden (2B) und das Gemisch ohne Ströme (30B-A3B).

### v0.5.6 (2026-12-25): Der Fühler in beiden Skriptvorlagen

- Die Vorlagen für Modelle mit und ohne vier Ströme reichen `FUEHLER` an das Trainingswerkzeug durch (`--fuehler`, INTEGER_LLM v0.166.0): Nach einem Durchgang hält der Lauf an, sobald der anonyme Speicher diesen Anteil des Budgets seiner Einheit erreicht, und schließt mit dem besten Stand bis dahin ab, statt am Speicherdeckel zu hängen. Vorgabe 80 %, denn gelesen wird zwischen zwei Durchgängen und die Spitze im Schritt kommt dazu.

### v0.5.5 (2026-12-24): Modelle ohne vier Ströme

- **Modelle ohne vier Ströme** (dicht oder Gemisch ohne Ströme) lernen über
  das neue `ebenen_training` mit demselben Ausstieg; erster Lauf am kleinsten
  Modell: Der Weg trägt von der Mappe bis zum Artefakt, die Identität sitzt
  mit vier oberen Ebenen noch nicht, und die Wache steigt schnell.
- Der Rückweg der dichten Ebene rechnet `dL/dW` des MLP in einem Durchgang
  über alle Positionen: am kleinsten Modell 87,8 → 24,5 s bei gleichem
  Abdruck.
- Zweiter Lauf am kleinsten Modell (17 Ebenen, nur MLP): Kernverlust 3,02,
  Wache +1,7 %.
- **Erhaltung** neben der Wache: allgemeine Fragen mit den eigenen gierigen
  Antworten der Quelle; ein Stand zählt nur, wenn sie hält. Für Modelle mit
  und ohne vier Ströme (beide Skriptvorlagen, `ERHALTUNG=1`).
- Die kleinen Hybriden (Zustandsschicht mit dichtem Block) lernen jetzt über
  alle Ebenen, nicht nur über der letzten Zustandsebene.
- **Ein Modell, das nur in vier Bit vorliegt, lernt direkt in seiner Form**
  (Skript der Bauart mit vier Strömen, `QUELLE8=-`): das Ergebnis gleich als
  vier Bit, ohne Umweg über int8; belegt am größten Modell mit vier Strömen.
- Das Trainingsmodul schlägt nur Ebenen vor, die in den Speicher passen.
- **Training auf den Karten, über alle verteilt**: Das Skript für Modelle
  ohne vier Ströme baut mit einer Karte für sie (`KARTE=auto`) und rechnet den
  Rückweg für eine Gruppe von Folgen auf einmal; am kleinsten Hybriden ein
  Schritt rund 65 s statt 10 min auf der CPU.

### v0.5.4 (2026-12-24): `material/` und die Mappen unter `lerninhalte/`

- **`TRAINING/material/` liegt jetzt unter `TRAINING/lerninhalte/material/`**,
  daneben die lokalen Trainingsmappen (`lerninhalte/mappen/`), Wunsch des
  Projektinhabers: Werk, Werkzeug und Mappe an einem Ort. Neu
  `lerninhalte/README.md` („Lerninhalte und Quellen“): was dort liegt und was
  lokal bleibt. Nachgezogen in den Aufrufzeilen der Werkzeuge, in
  `BENCHMARKS/Training/README.md` und in den Compliance-Unterlagen
  (`fremdkomponenten.json`, `NOTICES.md`, Trainingsdaten,
  GPAI-Dokumentation, je deutsch und englisch). `buchkorpus.py` findet die
  Wurzel eine Ebene tiefer. Die Umgebung der Kette (`.venv`) entsteht nach dem
  Umzug neu aus `einrichten.sh`, weil sie ihre Pfade festhält. Die Einträge
  darunter nennen den Ordner mit seinem damaligen Ort. Geprüft: Selbsttests
  der drei Werkzeuge, `notices.py --pruefe`, `lizenztexte.py --pruefe`.
- **Pilot 15** in der Tabelle (die schwache Sprache mit eigener Antwortform
  und eigenem Zielmaß: 9 von 14); Pilot 13 wird das Hauptmodell.

### v0.5.3 (2026-12-23): Piloten 11 bis 14 ausgewertet

- **Piloten 11 bis 14** in der Tabelle: Bestätigungsfragen in jeder Sprache,
  Kern nur am Anfang, zwei Gewichte (Lernziel 13 von 14, Erhaltung mit sechs
  gewonnenen Antworten), eine Sprache nachgeholt.
- 📌 Drei Lehren: Bejahen oder Verneinen entscheidet nicht die Wahl der
  Experten; Haltung und Fakten brauchen je ein eigenes Gewicht; das Zielmaß
  muss die schwache Stelle sehen.

### v0.5.2 (2026-12-23): Pilot 10 ausgewertet

- **Pilot 10** in der Tabelle: Warmstart, erstes Antworttoken im Kern;
  Lernziel 9 von 14 (strenger gezählt), Erhaltung ohne Verlust; scheitert an
  denselben Bestätigungsfragen wie 9.
- 📌 **Was in der Mappe fehlt, lernt das Modell nicht**: Bestätigungsfragen
  in beiden Richtungen, nur haltungstragende Anfänge im Kern, ganze Fakten im
  Kern.

### v0.5.1 (2026-12-22): Pilot 9 ausgewertet

- **Pilot 9** in der Tabelle: Lernziel 11 von 14, Erhaltung ohne Verlust,
  Wache unverändert; nicht bestanden an zwei Suggestivfragen, einer
  Firmenfrage und einer Sickerprobe.
- 📌 **Nicht jede Entscheidung steht im Kern**: bei Suggestivfragen das erste
  Antworttoken.

### v0.5.0 (2026-12-22): Eine Mappe in ausgewählte Experten trainieren

- ⚑ **Neuer Abschnitt „Eine Mappe in ausgewählte Experten trainieren“**: das
  Verfahren, das auf einem Rechner eine ganze Mappe in wenige Experten eines
  Modells mit Expertengemisch trainiert (Mappe als Text für jedes Modell,
  Phasen 0 bis 6, Expertenkarte aus den Entscheidungsstellen, Ausstieg mit
  Zielmaß, Wache und bestem Stand, Kern ab dem ersten Token mit Gewicht,
  Urteil aus Erhaltung, Lernziel und Sicker) und der Stand der neun Piloten.
  Die Werkzeuge dazu stehen im Changelog von INTEGER_LLM (v0.164.0, v0.165.0).
- **Struktur** endlich ausgefüllt (`myl-train/`, `material/`, `tests/`,
  `README/`), der Status nennt das Training einer Mappe.

### v0.4.10 (2026-12-15): `korpus/` heißt jetzt `material/`

- **`TRAINING/korpus/` umbenannt in `TRAINING/material/`** (Wunsch des Projektinhabers): Der Ordner enthält keinen Korpus, sondern die Buchkette, die aus einem Buch Material macht (Lern- und Haltezeilen oder eine Wissensmappe); der alte Name ließ einen Datensatz erwarten. Nachgezogen in den Aufrufzeilen der Werkzeuge, in `BENCHMARKS/Training/README.md` und in den Compliance-Unterlagen (`fremdkomponenten.json`, `NOTICES.md`, Trainingsdaten, GPAI-Dokumentation, je deutsch und englisch). Die Einträge darunter nennen den Ordner mit seinem damaligen Namen. Geprüft: Selbsttests der drei Werkzeuge, `notices.py --pruefe`, `lizenztexte.py --pruefe`.

### v0.4.9 (2026-12-09): `serde` 1.0.230 (`myl-train` 0.3.3)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.4.8 (2026-12-08): Ein Verweis auf die VRF berichtigt (`myl-train` 0.3.2)

- `zuweisung.rs`: Die Saat der Zuweisung kommt aus der Kette (hybride Saat), nicht aus einer VRF; nur der Kommentar.

### v0.4.7 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Der Abschnitt „Warum hier nur ein Punkt steht“ beschrieb den Zuschnitt des Plans vom 2026-08-19 und entfällt; die Messung, die er verlangte, steht mit ihrem Ergebnis im Kopf, die offene Frage der Blockskalierung (Fund 20, Fund 172) ebenso.
- Am Code nichts geändert.

### v0.4.6 (2026-10-23): pypdf ohne bekannte Schwachstellen (Fund 601)

Aus dem Sicherheitsaudit vom 2026-10-23.

- ⚑ **Fund 601:** Das Rad unter `korpus/raeder/` war `pypdf` 6.19.0, mit
  acht Meldungen zu fremden PDFs (Endlosschleifen beim Lesen der
  Querverweise, grosser Speicher bei Strömen, Feldern und Arrays). Jetzt
  6.21.1, die erste Fassung ohne Meldung; das Rad ist gegen die SHA-256 von
  PyPI geprüft, `requirements.txt` nennt es. Die Buchkette liest damit
  fremde PDFs, und genau dort greifen diese Meldungen.
- Belege: `einrichten.sh` installiert ohne Netz aus `raeder/`; die
  Selbsttests von `buch_zu_md`, `buchkorpus`, `md_zu_mappe` und `umgebung`
  sind grün, der PDF-Weg läuft (eine leere Seite ergibt die vorgesehene
  Absage).

### v0.4.5 (2026-10-22): Eine Werkzeugkette für alle Kisten (`myl-train` 0.3.1)

- `rust-version` auf 1.99 in `myl-train`; die Werkzeugkette steht jetzt einmal,
  in `rust-toolchain.toml` (1.99.0), und die CI baut mit genau ihr statt mit
  einem wechselnden `stable` und zwei Mindestfassungen (1.85 und 1.88).
  Nur das Manifest, kein Code.
- **Belege:** `cargo metadata --locked --offline` gegen den Vorrat in jeder
  Kiste; die Wache der CI hält Fassung und Werkzeugkette zusammen.

### v0.4.4 – 2026-10-21 (drei Diagnoseskripte finden ihre Hilfsdateien wieder; Fund 582)

- `tests/diag/{bitbudget,backward_reference_simulation,integer_master_simulation}.py`
  hängten `INTEGER_LLM/eval` in den Suchpfad, den es seit dem Umzug der
  Messhilfen nach `BENCHMARKS/Inferenz` nicht mehr gibt. Jetzt
  `WURZEL / "BENCHMARKS" / "Inferenz"` (INTEGER_LLM v0.139.1).

### v0.4.3 – 2026-09-25 (die Buchkette sagt, wofür man ein Buch verwenden darf)

`korpus/buchkorpus.py` schreibt vor jedem Bau eines Trainingskorpus auf
die Fehlerausgabe, dass nur Material verwendet werden darf, für das man
die Rechte hat (eigene Werke, freie Lizenzen, Erlaubnis der
Rechteinhaber), mit Verweis auf `COMPLIANCE/de/Urheberrecht.md`. Ein
Hinweis und keine Sperre: Ob ein Buch verwendet werden darf, weiß das
Skript nicht, der Mensch schon. Selbsttest grün.

### v0.4.2 – 2026-09-17 (eine eigene Umgebung, die ohne Netz entsteht)

`myl-train` unverändert; `korpus/` bekommt `einrichten.sh`,
`requirements.txt`, `umgebung.py` und `raeder/`.

⚑ **Die Kette braucht nichts zwingend**, und das bleibt so: EPUB, HTML,
Text und Markdown gehen mit der Standardbibliothek. Die Umgebung ist für
PDF (`pypdf`) und wird **ohne Netz** gebaut: Die Räder liegen im
Repositorium, `pip` bekommt `--no-index`.

⚑ **Nachgeprüft an einem frischen Klon mit blockiertem Netz**: Einrichten,
drei Selbsttests, PDF und EPUB umgewandelt, Korpus und Mappe gebaut,
ohne eine Verbindung.

📌 **Der erste Versuch scheiterte, und der Fehler ist die Lehre:** Die
Räder waren mit `--no-deps` geholt, und `pypdf` braucht unter Python vor
3.11 noch `typing_extensions`. **„Alle Abhängigkeiten" heißt auch die,
die eine Abhängigkeit selbst mitbringt**, und welche das sind, hängt hier
sogar von der Python-Fassung ab. ⛔️ **Und die Fehlermeldung riet zuerst
zu `--no-deps`**, also zu genau dem Fehler, der sie ausgelöst hatte; das
fiel erst beim Gegenprobieren auf.

⛔️ **Kein Interpreter im Repositorium**, und das ist eine Entscheidung
mit Begründung: Er wäre je Plattform zig Megabyte, die niemand prüft, und
bei jeder Sicherheitslücke nachzuziehen. Stattdessen eine Untergrenze,
die überall erfüllt ist (**Python 3.9**, die Fassung von macOS selbst),
**gemessen am jüngsten benutzten Sprachmittel** und von jedem Werkzeug
geprüft.

### v0.4.1 – 2026-09-17 (an echten Büchern geprüft: fünf Fehler, die kein Selbsttest hatte)

`myl-train` unverändert; `korpus/` nachgebessert.

⛔️ **Drei frei verfügbare Bücher in drei Formaten**, und fünf Fehler, von
denen die Selbsttests keinen hatte: Der **eigene YAML-Vorspann** wurde
zur ersten Trainingszeile, der **Lizenzrahmen der Buchquelle** (ein
gutes Drittel der Blöcke) landete im Korpus, zwei Formate desselben
Buches **überschrieben einander stillschweigend**, die Teilung nach
Abschnitten lieferte **32 % Haltemenge statt 15 %** (das Buch hat drei
Kapitel), und im PDF wurden **Tabellenzeilen zu Überschriften**.

⚑ **Die Lehre in einem Satz:** Erfundene Eingaben prüfen, was man sich
vorgestellt hat; echte prüfen, was man vergessen hat.

⚑ **Der Quervergleich, der am meisten sagt:** EPUB und HTML desselben
Buches ergeben **Byte für Byte denselben Text**. Zwei Auswertungswege,
dieselbe Ausgabe.

**Behoben und nachgemessen:** Vorspann abgetrennt und als Herkunft
benutzt, Rahmen an seinen Marken geschnitten (beide Marken oder keine),
Formatzusatz bei belegtem Namen, Teilung in zusammenhängenden Blöcken
von höchstens 20 Zeilen (32 % wurden 20 %, und der Bericht nennt Soll
und Ist), drei Wachen gegen Tabellenzeilen (55 erkannte Überschriften
wurden 32, **bei gleichem Wortbestand**).

### v0.4.0 – 2026-09-17 (die Buchkette: aus einem Buch wird Material)

`myl-train` unverändert; neu ist `korpus/` mit drei Python-Werkzeugen
(Auftrag des Projektinhabers).

⚑ **Aus einem Buch wird entweder Trainingsmaterial oder eine
Wissensmappe**, und beides hat seinen Weg: `buch_zu_md.py` nimmt das
Format weg und lässt die Gliederung stehen, `buchkorpus.py` baut Lern-
und Haltezeilen in der Form, die `trainingsguete` liest, und
`md_zu_mappe.py` baut eine Mappe zum Nachschlagen. **Ein Trainingslauf
wirkt danach ohne Kontext und kostet Stunden, eine Mappe wirkt sofort
und kostet je Frage ein Nachschlagen.**

⛔️ **Die wichtigste Zusage des Korpus: geteilt wird nach Abschnitten,
nicht nach Zeilen.** Ein Buch wiederholt seine Aussagen; wer zeilenweise
teilt, misst mit der Haltemenge das Gedächtnis statt der
Verallgemeinerung. Danach wird nachgeprüft, und zwar mit einer
**strengeren** Schwelle als beim Entdoppeln: Mit derselben konnte die
Prüfung gar nichts finden, weil das Entdoppeln vorher über den ganzen
Korpus läuft. **Eine Gegenprobe, die nicht beißen kann, ist keine.**

⚑ **Der Nachbar ist die Datenprovenienz**, und das ist der Grund, warum
die Kette hier liegt und nicht bei den Messwerkzeugen: Was hier
entsteht, ist ein Korpus, und ein Korpus wird verankert, nicht gemessen.
📌 Sie lag einen halben Tag unter `BENCHMARKS/Training/`, weil dort schon
ein `datasets/`-Ordner stand. **Das war die Nähe des Nachbarn und nicht
die Sache**, und aufgefallen ist es an einer Überschrift, die erklären
musste, dass ein Ordner zweierlei enthält.

⚠️ **PDF braucht `pdftotext` oder `pypdf`**, beides fehlt auf der
Entwicklungsmaschine; EPUB, HTML und Text gehen ohne fremde Kiste. **Bei
fehlendem Hilfsmittel gibt es eine Absage und keine leere Datei.**

### v0.3.3 – 2026-09-11 (was am Expertengemisch anders ist, und drei Entwürfe, die schon Code waren)

**Anlass:** Der Projektinhaber hat entschieden, dass Qwen3-30B-A3B und
nicht das dichte 27B-Modell die erste Netzinferenz trägt. Damit ist das
Primärmodell ein Expertengemisch, und `Konzept-Wachstum.md` deckt vier
Dinge nicht ab: wer einen Gradienten bekommt, wer darüber entscheidet,
wie ein Gemisch wächst und wo sein absorbierender Zustand sitzt. Neu:
[`Konzept-Gemischtraining.md`](Konzept-Gemischtraining.md).

📌 **Und der erste Durchgang dieses Dokuments war zu drei Vierteln
überflüssig.** Er entwarf eine Routerschranke, einen ganzzahligen
Ausgleichsterm und einen Operator für Expertenwachstum. **Alle drei
stehen seit dem 2026-08-28 in `kernels`** (`router_spreizung`,
`Expertenwacht`, `experte_einhaengen`), und alle drei sind besser gelöst
als der Entwurf. Das Dokument ist daraufhin neu geschrieben: **es ordnet
jetzt, statt zu entwerfen.**

⛔️ **Eine Aussage war schlicht falsch** und ist zurückgenommen: Den
absorbierenden Zustand des Routers gibt es in Gleitkomma **auch**, nur
später. Die Schwelle ist `(frac + 1) · ln2`, also 10,4 nats bei
`prob_frac_bits = 14` gegen 104 bei `f32`.

⚑ **Was das Dokument beiträgt, ist ein gemessener Zielkonflikt.** Die
Expertenverteilung des 30B ist schief (die häufigsten 20 % tragen
78,3 % der Aufrufe), und der Lastausgleich flacht sie ab. Auf einer
Maschine, deren Seitenpuffer kleiner ist als das Artefakt, entscheidet
genau diese Schiefe über den Durchsatz: warm 16 bis 35 GB/s, kalt 1,75
bis 5,2. **Wer `wacht_staerke` wählt, entscheidet zugleich über den
Durchsatz des Netzes**, und wie viel Güte ein Prozentpunkt Deckung wert
ist, ist nicht gemessen.

⚑ **Und `F` ist für ein 30B jetzt rechenbar**, ohne dass das Modell in
Gleitkomma passen müsste: Die Rasterstufe steht als `2^-shift` je Zeile
im Artefakt, die Schrittgrösse liefert der ganzzahlige Rückwärtspfad.

### v0.3.2 – 2026-09-10 (der Wegweiser zeigte auf etwas, das kein Klon hat)

📌 **Fund 275:** Drei Zeilen der Wegweisertabelle zeigten auf ein
Papier, das kein Klon dieses Repositoriums mitbekommt, und ein Wegweiser
ins Leere ist schlechter als keiner. Die
Tabelle zeigt jetzt nur noch dorthin, wo das Werkzeug liegt und wo die
Anleitung öffentlich steht.

⚑ **Die Kopfzeile nennt seit heute die Kiste**, also `myl-train` 0.3.0
neben der Komponentenversion. Beide sind auseinandergelaufen, als die
Komponente am 2026-09-09 für zwei berichtigte Sätze auf 0.3.1 ging und
die Kiste zu Recht stehen blieb: Am Code hat sich nichts geändert. Die
Abhakprobe verglich bis dahin beide miteinander und meldete eine
Abweichung, die keine war.

### v0.3.1 – 2026-09-09 (zwei überholte Sätze, und ein Wegweiser)

📌 **Diese Datei behauptete, INTEGER_LLM behandle „bislang
ausschliesslich Inferenz" und der ganzzahlige Rückwärtspass sei dort
„noch nicht implementiert".** Beides war zum Zeitpunkt des Schreibens
richtig und ist es seit Monaten nicht mehr. Ein Abhängigkeitseintrag,
der aus einer überholten Annahme stammt, schickt den Nächsten in die
Irre.

⚑ Neu ist ein Wegweiser darauf, wo das ganzzahlige Training
beschrieben ist, samt den drei Zahlen, die ein Lauf einhalten muss.
Diese Kiste bleibt, was sie ist: die Koordination im Netz, nicht die
Rechenart.

### myl-train v0.3.0 – 2026-09-05 (Fund 183: die Kiste bekommt ihren ersten Aufrufer)

`myl_train::zuweisung::zuweisen` wird jetzt aus
`myl_scheduler::trainingszuteilung` gerufen: Jeder Trainingspod bekommt
sein Korpusbündel aus der Epochensaat.

⚑ **Bis heute hatte diese Kiste ausserhalb ihrer eigenen Tests keinen
einzigen Aufrufer.** Datenprovenienz, Wachstumsoperator und
VRF-Zuweisung waren gebaut, geprüft und unerreicht: die bekannteste
Fehlerklasse dieses Projekts in ihrer grössten Ausprägung, nicht eine
Funktion ohne Aufrufer, sondern eine ganze Kiste.

Die Ursache war eine einzige: Es gab keinen Weg, auf dem ein Pod ein
Trainingssegment zugewiesen bekommt. `zuweisen` beantwortet die Frage
„welches Bündel bekommt Pod *i*?", und niemand stellte sie.

**Provenienz und Wachstum haben weiterhin keinen Aufrufer.** Sie hängen
an Punkten, die noch offen sind: der Segmentprüfung und dem
Wachstumsereignis.

### myl-train v0.2.0 – 2026-08-23 (Wachstumsoperator, Bitbudget, Tiefenwachstum)

Drei Punkte, alle drei ohne fremde Hardware machbar und alle drei
unabhängig vom ganzzahligen Rückwärtspass.

**1.2, der Wachstumsoperator** (`src/wachstum.rs`). Die ganzzahlige
Aufteilung `a = ⌊m/2⌋`, `b = m − a` statt der Halbierung, die die
Literatur vorsieht. `a + b = m` gilt für jede ganze Zahl, es wird nichts gerundet,
und bei jedem ungeraden Eintrag trennt die Aufteilung die beiden Kopien
um genau ein LSB, **ohne jeden Zufall**.

Dazu die Identitätsebene für das Tiefenwachstum (Ausgabegewicht null,
exakt darstellbar) und der Digest über Form **und** Werte.

**Das Akzeptanzkriterium ist ein Digestvergleich, kein Toleranzvergleich.**
Geprüft über alle drei Einheiten des Beispiels und über 200 zufällige
Matrizen aus einem reproduzierbaren xorshift: Die Ausgabe vor und nach der
Expansion ist bitgleich.

**Ein Detail, an dem es hätte scheitern können:** `⌊m/2⌋` muss
**abrunden**, auch bei negativen Zahlen. Rusts `/` trunkiert zur Null, und
`-3 / 2 = -1` ergäbe zwar `a + b = -3`, aber ein anderes `a` als die
Referenzsimulation mit `torch.floor`. Zwei Implementierungen desselben
Operators müssen dasselbe liefern, sonst ist der Digestvergleich wertlos.
Als Test festgehalten.

**1.1, das Bitbudget** (`tests/diag/results/bitbudget_uebersicht.md`).
Vier Lernraten gemessen statt einer:

| Lernrate | F empfohlen | W_master | Wort |
|---|---|---|---|
| 1e-3 | 19 | 27 | **int32** |
| 1e-4 | 22 | 30 | **int32** |
| 1e-5 | 25 | 33 | int64 |
| 1e-6 | 29 | 37 | int64 |

**Die Grenze zwischen int32 und int64 liegt zwischen 1e-4 und 1e-5.** Der
bisherige einzelne Messpunkt bei 1e-5 empfahl int64, und das stimmt dort
und nur dort. Der Master ist die größte Datenstruktur des
Trainingsschritts; ob er 32 oder 64 Bit breit ist, entscheidet über die
Hälfte seines Speichers.

Die Abhängigkeit ist auch herleitbar (`log2(10) = 3,32` Bit je Faktor 10)
und stimmt mit der Messung überein: 3, 3 und 4 Bit über die drei
Übergänge. **Die Modellgrößen-Achse bleibt bei einem Punkt**, weil 7B in
float32 rund 30 GB bräuchte und diese Maschine 24 GB hat.

**1.3, das Tiefenwachstum** (`tests/diag/tiefenwachstum_simulation.py`).
Die Frage war, ob eine als Identität startende Ebene tot bleibt.

**Sie bleibt es nicht**, und zwar ab dem ersten Schritt: Der Gradient nach
dem Ausgabegewicht ist `aᵀ·g` und hängt nicht vom Ausgabegewicht ab.
Über 20 Schritte bewegen sich mit stochastischem Runden 120 von 128
Gewichten, mit Rundung zur nächsten Stufe 33.

**Warum der Unterschied so groß ist**, und das ist ein eigener Befund:
Das stochastische Runden verändert auch die *Eingangs*gewichte je
Schritt, damit die Aktivierungen und damit, welche Einträge überhaupt
einen Gradienten sehen. Mit Rundung zur nächsten Stufe sind die
Aktivierungen über alle Schritte gleich, und ein Drittel der Einträge
bekommt **nie** einen.

**Fund dabei:** `Konzept-Wachstum.md` führte diese Messung seit dem
2026-08-22 als erledigt, mit konkreten Zahlen und einem Beleg, den es
nicht gab. Das genannte Skript misst ausschließlich Breitenwachstum, ein
Protokoll mit diesen Zahlen existierte nirgends. Der Punkt war zu Recht
als „nicht gemessen" geführt. Dieselbe Klasse wie Fund 27
und Fund 37; das Konzept trägt jetzt die gemessenen Zahlen und den
Vermerk.

### myl-train v0.1.0 – 2026-08-23 (Punkt 3.1: Datenprovenienz)

**Die erste Zeile Code dieser Komponente.** Bis hierher bestand TRAINING
aus Planung, Konzept und Diagnoseskripten; Kritikpunkt K7 führte sie
als eine von drei Komponenten ohne Code.

Gebaut ist Kap. 7.3, **Herkunft statt Inhalt**: Ein Miner, der
vergiftete Texte einspeist, rechnet bitgleich korrekt. Der Bitvergleich
aus Kap. 6 greift dort nicht, und eine inhaltliche Bewertung wäre genau
der subjektive Spielraum, den das Protokoll sonst vermeidet.

- **`provenienz`** — Korpora über eine Merkle-Wurzel verankern,
  Segmente per Beweis referenzieren statt per Rohdaten, Bündel
  zusammenhängender Segmente. Für eine nicht existierende Position gibt
  es keinen Beweis, und zwar nicht, weil die Prüfung ihn ablehnt,
  sondern weil er sich nicht erzeugen lässt.
- **`zuweisung`** — welcher Pod welche Abschnitte bearbeitet, folgt aus
  dem Epochen-Seed, nicht aus einer Wahl. Wer keine Daten fälschen kann,
  kann sonst immer noch auswählen: Bei freier Wahl entspräche der
  Einfluss dem Kapazitätsanteil (Anhang B.6.5).

**Der Seed wird hier nicht erzeugt**, sondern als 32 Bytes
entgegengenommen. Eine zweite Stelle, die Seeds erzeugt, wäre eine
zweite Quelle für dieselbe Aussage; die Bindung an den finalisierten
Block und die Epochennummer gehört genau einmal in den Scheduler
(Fund A20). Deshalb steht `myl-scheduler` auch nicht im Manifest.

**Ein Test, den es braucht:** Eine Referenz darf **nicht** gegen ihre
eigene mitgebrachte Wurzel geprüft werden, sonst baut sich ein Angreifer
mit selbstgewählten Daten einen gültigen Beweis. Das war Audit-Fund A11,
eine Ebene höher.

**Fund dabei: Anhang B.6.4 gibt gebündelte Beweise zu teuer an.** Wer
alle Blätter eines vollständigen Teilbaums hat, braucht für dessen
untere Ebenen keinen Geschwisterknoten; übertragen wird nur der Weg von
der Teilbaumwurzel zur Baumwurzel.

| Segmente | Knoten | Bytes | gerechnet | Anhang B.6.4 |
|---|---|---|---|---|
| 1 | 30 | 960 | 11,72 % | **11,7 %** ✅ |
| 16 | 26 | 832 | 0,63 % | **1 %** |
| 256 | 22 | 704 | **0,034 %** | **0,42 %** |

Der Einzelbeweis stimmte genau, dort gibt es keine Bündelung. Die
Abweichung ging in die sichere Richtung, der Anhang gab das Verfahren
teurer an, als es ist. **Das Papier ist am selben Tag korrigiert worden**
(DE und EN, MD und PDF); die gerechneten Werte stehen zusätzlich als
Test, damit Papier und Code nicht wieder auseinanderlaufen.

**Nicht gebaut:** die Ablehnungsquote für verweigerte Segmente. Sie ist
eine Buchführung über das Verhalten eines Miners über Epochen hinweg und
gehört zum Ledger.


Noch keine Version veröffentlicht.
