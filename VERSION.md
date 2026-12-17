0.24.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.24.0 (2026-12-16)

- **Längere Kontextfenster bei flüssigem Tokenstrom.** Die großen Modelle
  halten ihr volles Fenster von 262 144 Token auf den Karten und antworten
  auch dort mit 40 bis 80 Token je Sekunde; mehr Kontext, als die Karten
  fassen, plant Myelith nicht mehr ein.
- **Kleinere Modelle rechnen ganz auf den Karten**, auch dichte Modelle und
  Modelle ohne Ausgangstor: je nach Modell zehn- bis zwanzigmal schneller beim
  Antworten und mehrfach schneller beim Einlesen langer Eingaben.
- **Lange Eingaben auf zwei Karten bis zu siebenmal schneller eingelesen.**
  Das 35B liest ein volles Fenster von 257 000 Token in gut sechs statt
  vierzig Minuten und antwortet dort schneller als bisher.
- **Auch das Modell mit vier Strömen liest lange Eingaben gebündelt ein**,
  bei 25 000 Token fast dreimal so schnell wie bisher.
- **Behoben: Auf zwei Karten wichen lange Eingaben von den genauen Zahlen
  ab.** Bit für Bit wieder dasselbe wie auf der CPU.
