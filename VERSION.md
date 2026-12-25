0.27.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.27.0 (2026-12-25)

- **Rechner ohne Grafikkarte sind schneller.** Lange Eingaben werden auf der
  CPU bis zu rund 50 % schneller eingelesen (ein 4B etwa 80 statt 54 Token je
  Sekunde), und das Antworten nutzt die Kerne besser. Die Antworten bleiben
  Bit für Bit dieselben.
- **Die dichten Modelle lassen sich in vier Bit bauen**
  (`INTEGER_LLM/scripts/build_vierbit.sh`), mit der ersten und der letzten
  Ebene in int8. Auf der CPU antworten sie rund die Hälfte schneller als in
  int8 (ein 4B etwa 9,8 statt 6,7 Token je Sekunde, ein 8B 5,9 statt 3,8) und
  brauchen ein Drittel weniger Speicher, bei einer Perplexität rund 1 bis
  1,5 % über int8.
- **Behoben: Ein großes Gemisch, dessen Experten nicht ganz auf die Karten
  passen, antwortete nach einer langen Eingabe nur halb so schnell**, weil der
  Kopf dann auf der CPU rechnete (am 126B 14 statt 31 Token je Sekunde).
- Ein Training hält auf Wunsch an, bevor der Speicher seiner Einheit voll ist,
  und schließt mit dem besten Stand bis dahin ab.
