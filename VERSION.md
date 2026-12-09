0.17.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.17.0 (2026-12-09)

- **Quantensicher unterschrieben, aber kleiner.** Ein Konto legt seine
  Schlüssel mit seiner ersten Transaktion in der Kette ab; jede weitere
  trägt nur noch die beiden Unterschriften. Der Erzeuger eines Blocks legt
  seinen Schlüssel nicht mehr in jeden Block, sobald die Kette ihn kennt.
  Ein leerer Block braucht so knapp 5 KB statt 7,5 KB.
- **Ohne Einsatz kein Pod.** Wer als Miner unter den Mindesteinsatz fällt,
  etwa nach einer Strafe, rechnet ab der nächsten Epoche nicht mehr mit;
  nach dem Nachlegen ist er an der übernächsten wieder dabei.
- **Gateways halten ihre Deckung selbst.** Mit `--deckung` hinterlegt ein
  Gateway so viel Einsatz, dass er beim laufenden Credit-Preis die
  angegebene Zahl an Credits deckt, und zieht mit dem Preis nach.
  `myl getrennt` prüft die Deckung vor einer Sitzung und nennt den Grund,
  wenn sie nicht reicht.
- **Der Credit-Preis steigt in Relation.** Bei knapper Kapazität steigt er
  höchstens auf das Doppelte je Tag, dazu kommt in einer Spitze ein
  Zuschlag von höchstens dem Doppelten, der mit der Spitze wieder geht.
  Sinkt die Nachfrage, fällt er, aber nie unter die Kosten, die die Miner
  für ihre Hardware nennen (der Median nach Kapazität). Miner nennen ihre
  Kosten mit `--kosten`.
- **Der Stimmsatz einer Epoche wird in Stücken verteilt,** und ein Miner,
  der einen Auftrag nicht annimmt, sagt es mit einer Unterschrift; Aufträge
  werden kurz vor dem Buchschluss nicht mehr angenommen.
- **Der Notschalter und die VRF sind entfernt;** nichts benutzte sie
  mehr.
- Alle Knoten eines Netzes brauchen diese Fassung.
