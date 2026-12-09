# Protokollsimulation und Sicherheitsaudit

> **Version:** `myl-simulation` 0.2.7
> **Datum:** 2026-12-09
> **Status:** Ein Szenario läuft (Segmentweg über alle Schichten) mit
> Abdeckungsbericht. `latency_sim.py` und `security_sim.py` laufen seit
> dem 2026-09-01 und **behaupten**, statt nur zu drucken.


Ein Ort für das, was keine einzelne Komponente prüfen kann: **den Weg
eines Segments durch alle Schichten.**

Die Begründung ist durch die Fundhistorie dieses Projekts belegt:
Fast jeder schwere Fund dieses Projekts saß nicht *in* einer Komponente,
sondern **zwischen zweien**. Fund 52 ist das jüngste Beispiel — Pod und
Konsens waren jeder für sich getestet, und ihre Bündelbotschaften passten
nicht zusammen.

Die Simulation liegt bewusst **außerhalb** der Komponenten-Crates: Sie
darf an alle hängen, und keine hängt an ihr.

⚑ **Was das am 27. August gekostet hätte, wenn niemand hingesehen
hätte:** Die Naht „Urteil → Ledger" buchte mit einer getippten `0` als
Vorgeschichte. Eine Naht, deren Zweck das Zusammenspiel dreier
Komponenten ist, hätte damit auch dann grün gemeldet, wenn niemand
Verstöße gezählt hätte. Sie fährt jetzt über
`urteil_buchen_gestaffelt` und prüft, dass ein gebuchtes Urteil auch
zählt — **eine Naht, die ihre eigenen Eingaben erfindet, prüft nichts.**

## Die Zahlen aus Anhang B (`zahlen/`)

Die Programme unter `README/Whitepaper/simulations` drucken zum großen Teil
nur ihr Ergebnis. `zahlen/zahlenprobe.py` hält sie fest: Jede Ausgabe muss
ihrer Golden-Datei gleichen, und jede Zahl, die der Anhang nennt, muss im
Whitepaper und in der Ausgabe stehen. Ändert sich ein Programm mit Absicht,
schreibt `--neu` die Golden-Dateien; die Zahlen des Anhangs bleiben auch dann
geprüft. Belegt unter macOS mit Python 3.9 und unter Linux mit 3.12, die
Ausgaben sind bitgleich.

Was die Probe nicht leistet: Sie sagt nichts darüber, ob ein Modell richtig
ist, nur, dass es dasselbe liefert wie das, was im Whitepaper steht.

⚠️ Zwei Stellen des Anhangs haben kein Programm: der adaptive Angriff und das
Aufschaukeln über Layer in B.5.6, und B.8 seit dem Entfernen von
`genesis_supply_sim.py`.

## Changelog

### v0.2.7 (2026-12-09): `serde` 1.0.230 (`myl-simulation` 0.2.7)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.2.6 (2026-12-08): Nur noch die Komponenten, deren Nähte geprüft werden (`myl-simulation` 0.2.6)

- `myl-consensus` und `myl-pod` aus dem Manifest: Kein Szenario rief sie. Die Kistenbeschreibung sagt jetzt, dass die Kiste an den Komponenten hängt, deren Nähte sie prüft, nicht an allen.

### v0.2.5 (2026-12-08): `serde_json` 1.0.157 (`myl-simulation` 0.2.5)

- `serde_json` 1.0.157 wegen RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659: Ein `RawValue` aus einer Map wurde nicht geprüft, eine Eingabe über `RawValue` umging die Tiefengrenze und konnte den Stapel sprengen, und `bool` als Schlüssel einer Map ergab eine Fehlermeldung aus ungültigem UTF-8. cargo-deny war damit rot. Der eigene Code nutzt weder `RawValue` noch Maps mit `bool` als Schlüssel. Geändert hat sich nur die Sperrdatei, dazu die Fassung.

### v0.2.4 (2026-12-04): Der Kapselrahmen mit ML-KEM-1024 (`myl-simulation` 0.2.4)

- `umschlag_sim.py` liest die Kapselgröße aus `myl-siegel` und rechnet seit ML-KEM-1024 mit 1 568 statt 1 088 Byte; die Golden-Datei war noch die alte (CI rot nach VERSION 0.13.0). Neu geschrieben, der Hinweis im Programm nachgezogen. Das Papier nennt diese Zahlen nicht; die 44 Zahlen aus Anhang B stimmen weiter.

### v0.2.3 (2026-12-04): Anmeldungen mit ML-DSA-Schlüssel (`myl-simulation` 0.2.3)

- Die Szenarien tragen je Anmeldung einen ML-DSA-87-Schlüssel (`MinerRegistration::pq_schluessel`, SHARED_TYPES 0.78.0); an der Simulation selbst ändert sich nichts.

### v0.2.2 (2026-12-04): `pin-project-lite` 0.2.19

- `pin-project-lite` 0.2.17 ist zurückgezogen (wie alle Fassungen vor 0.2.19), cargo-deny war damit rot; jetzt 0.2.19.
- Proben ohne Netz gegen das Lager grün.

### 0.2.1 (2026-11-14): Sicherheitsaudit ohne fremde Projekte als Vorbild

- A34 im Sicherheitsaudit nannte fremde Netze als Vorbild für das endgültige Tilgen eines Doppelsigners; die Aussage steht jetzt für sich. Am Werkzeug nichts geändert.

### 0.2.0 (2026-11-14): Eine Zeitmessung für den Skalarkörper

- **Neu `examples/zeitprobe.rs`**: prüft nach dem Verfahren dudect
  (Reparaz, Balasch, Verbauwhede 2017), ob die Rechnungen des Skalarkörpers
  aus `myl-types` mit geheimen Zahlen in konstanter Zeit laufen. Fester
  gegen zufälligen Wert in zufälliger Reihenfolge, Welch-t über alle Proben
  und die schnellsten Anteile; dazu eine Kontrolle zufällig gegen zufällig
  und eine Gegenprobe, die absichtlich verzweigt und auffallen muss. Auf
  aarch64 wahlweise mit Data Independent Timing.
- **Ergebnis auf einem Apple M5 Pro** (acht Läufe zu 200 000 Proben): Die
  Inversion, 255 Quadrate und Multiplikationen über dem Geheimnis, zeigt nie
  einen Unterschied (|t| bis 2,5), die Kontrolle bleibt unauffällig, die
  Gegenprobe fällt jedes Mal auf. ⚠️ Die kurzen Einzelrechnungen ergaben
  kein stabiles Bild (|t| zwischen 2 und 55, abhängig von der Anordnung);
  nicht als Abhängigkeit belegt, nicht ausgeschlossen. Festgehalten im
  Sicherheitsaudit unter A13.

### 0.1.5 (2026-11-08)

- `zahlen/zahlenprobe.py` mit einer Golden-Datei je Programm und 44 Zahlen
  aus Anhang B; die CI führt sie statt des bloßen Ausführens.
- **Fund 669:** `training_capacity_sim.py` zählte beim gebündelten Beweis die
  Geschwister im Teilbaum mit (1,00 % statt 0,63 % bei 16 Segmenten). B.6.4 hat
  recht; das Programm folgt ihm jetzt.
- **Fund 670:** `integer_determinism_sim.py` rechnete die Division aus B.5.4
  gar nicht, obwohl B.9 sie ihm zuschreibt. Jetzt tut es das.
- **Fund 671:** `accum_alternatives_sim.py` schloss gegen die eigene Tabelle
  (alle Angriffe „erkennbar“, in Abschnitt 4 steht „NICHT erkannt“). Der Text
  folgt jetzt den Zahlen. Die Variante ist verworfen, an keinem Ergebnis ändert
  das etwas.
