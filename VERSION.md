0.20.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.20.0 (2026-12-14)

- **Lange Texte werden auf einer Karte von NVIDIA um ein Vielfaches
  schneller verarbeitet.** Beim 35B-Gemisch in vier Bit: 16 000 Token in
  18 statt 52 Sekunden, 64 000 in 100 Sekunden statt 10 Minuten, 128 000
  in 5 statt 19 Minuten. Bit für Bit dasselbe wie auf der CPU.
- **Auch bei langem Gespräch bleibt die Antwort flüssig.** Nach 64 000
  Token rund 90 statt 1,4 Token je Sekunde: Ab dieser Länge rechnete das
  Modell bisher unbemerkt auf der CPU.
- **Die Grafikkarte rechnet jetzt auch auf ihren Tensor Cores**, ganzzahlig
  und exakt; ältere Karten rechnen dieselben Zahlen ohne sie.
