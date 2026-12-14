0.19.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.19.0 (2026-12-14)

- **Lange Eingaben sind auf einer Karte von NVIDIA rund neunmal so schnell
  verarbeitet.** Beim 35B-Gemisch in vier Bit braucht ein Prompt von rund
  1700 Token jetzt etwa 3 statt 29 Sekunden; eine Agentenaufgabe mit fünf
  Werkzeugschritten dauert rund 22 statt 69 Sekunden. Bit für Bit dasselbe
  wie auf der CPU.
- **Auch die Antworten kommen schneller.** Auf einer Karte rund 150 statt
  145 Token je Sekunde, nach einem langen Prompt rund 143 statt 126.
- **Das Modell liegt schneller auf der Karte.** Das Laden auf die Grafikkarte
  dauert rund 6 statt 40 Sekunden.
