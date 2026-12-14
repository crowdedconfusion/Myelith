0.18.1

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.18.1 (2026-12-14)

- **Eine Karte von NVIDIA rechnet schneller.** Das 35B-Gemisch in vier Bit
  erzeugt auf einer RTX 3090 Ti jetzt rund 145 Token je Sekunde statt 135,
  auf zwei Karten rund 190; Bit für Bit dasselbe wie auf der CPU.
- **Ein seltener Fehler auf der Karte ist behoben.** In seltenen Fällen
  rechnete eine Karte mit Daten, die noch nicht vollständig auf ihr lagen.
