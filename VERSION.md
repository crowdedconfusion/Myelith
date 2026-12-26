0.29.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.29.0 (2026-12-26)

- **Das dichte 27B ist entfernt.** Es stand nicht mehr im Katalog und wird
  nicht mehr gebaut. Wer es im Klienten gewählt hatte, landet automatisch
  beim dichten 8B (jay), dem größten verbliebenen dichten Modell.
- **Bitgleichheit über zwei Architekturen erneut belegt:** Ein x86-Rechner
  mit AVX2 rechnet mit dem heutigen Stand dieselben Zahlen wie ein Mac,
  Token für Token und Logit für Logit.
- Aufgeräumt: Messergebnisse längst entfernter Modelle gelöscht.
