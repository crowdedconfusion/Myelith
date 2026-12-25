0.28.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.28.0 (2026-12-26)

- **Große Gemische, deren Experten nicht ganz auf die Karten passen, lesen
  lange Eingaben gut doppelt so schnell ein** (am 126B rund 153 statt 67
  Token je Sekunde bei 5 000 Token, rund 199 Token je Sekunde bei 80 000).
  Die fehlenden Experten rechnet jetzt wirklich die CPU, und die häufigsten
  kommen dazu für die Dauer einer Ebene auf die Karten. Die Antworten bleiben
  Bit für Bit dieselben.
- **Training braucht weniger Speicher.** Wer nur einen Teil der Matrizen
  lernen lässt (etwa `--auswahl abwaerts`), braucht für die übrigen weder
  Master noch Anfangsstand; der Anfangsstand kommt aus dem Modell. Bei einem
  kleinen Hybriden mit acht lernenden Ebenen sinkt der Speicher von 9,0 auf
  7,1 GB, mit `abwaerts` auf 4,5 GB; so passen mehr Ebenen auf denselben
  Rechner. Das Trainingsmodul schätzt den Speicher jetzt je Auswahl.
- **Behoben:** `--auswahl mischer` lernte bei einem rein dichten Modell gar
  nichts.
