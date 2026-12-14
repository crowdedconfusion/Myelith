0.21.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.21.0 (2026-12-14)

- **Lange Texte werden auf einer Karte von NVIDIA noch einmal deutlich
  schneller verarbeitet.** Beim 35B-Gemisch in vier Bit: 16 000 Token in
  12 statt 18 Sekunden, 64 000 in 67 statt 100 Sekunden, 128 000 in rund
  3 statt 5 Minuten. Bit für Bit dasselbe wie auf der CPU.
- **Die Zustandsschicht rechnet ihre Schritte geschickter verteilt** und
  nutzt alle Rechenblöcke der Karte zugleich; die Vorbereitung läuft für
  alle Token auf einmal.
- **Ältere Karten, AMD und die CPU rechnen weiterhin dieselben Zahlen**,
  nur ohne die neuen Befehle der Tensor Cores.
