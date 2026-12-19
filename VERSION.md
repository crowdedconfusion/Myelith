0.25.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.25.0 (2026-12-19)

- **Modelle mit vier Strömen lassen sich auf den Karten trainieren.** Über
  mehrere Ebenen samt Gemisch und Mischern, auf einer oder mehreren Karten mit
  Bit für Bit denselben Zahlen; ein Schritt dauert rund 24 Sekunden statt
  mehrerer Minuten auf der CPU. Ein Training lässt sich in Generationen
  fortsetzen, und das Ergebnis kann zurück in Gleitkommagewichte im Schema der
  Quelle.
- **Lange Eingaben auf einer Karte rund doppelt so schnell eingelesen**, beim
  Modell mit vier Strömen bei 25 000 Token etwa 740 statt 370 Token je
  Sekunde.
- **Behoben: Werkzeugaufrufe in der XML-Form scheiterten an Zahlen oder JSON
  als Text**, etwa eine Datei mit dem Inhalt `28310`. Welchen Typ ein Wert hat,
  entscheidet jetzt das Schema des Werkzeugs.
