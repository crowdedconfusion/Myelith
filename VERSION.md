0.26.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.26.0 (2026-12-25)

- **Das Modell mit vier Strömen liest lange Eingaben auf zwei Karten rund
  doppelt so schnell ein**: 5 000 Token in gut 2 statt 4,5 Sekunden. Es
  antwortet etwas schneller (rund 131 statt 126 Token je Sekunde), und eine
  Gesprächsrunde setzt schneller fort. Andere Bauarten lesen ebenfalls
  schneller ein, ein 27B etwa um ein Fünftel. Die Antworten bleiben Bit für
  Bit dieselben.
- **Auch dichte Modelle und Gemische ohne Ströme lassen sich trainieren**, in
  ihren oberen Ebenen auf den Karten, mit demselben Ausstieg wie das Modell
  mit vier Strömen. Neu ist die Erhaltung: Ein Stand zählt nur, wenn das
  Modell allgemeine Fragen danach noch so beantwortet wie vorher. Der Rückweg
  des Trainings ist deutlich schneller.
- **Selbst gebaute Module starten ohne Signatur**; `/module` nennt sie
  „unsigniert“. Prüfsummen und eine vorhandene Signatur werden weiter geprüft.
- Der eingebaute Systemprompt nennt keinen Namen mehr; jedes Modell sagt
  selbst, was es ist.
- `myl fragen` nimmt je Frage einen Gesprächsverlauf davor.
