0.16.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.16.0 (2026-12-08)

- **Blockzeit 6 s.** Das Netz baut alle 6 s einen Block statt alle 2 s;
  eine Epoche bleibt eine Stunde, ein Prüfpunkt fünf Minuten. Ein voller
  Block erreicht so alle Knoten, bevor der nächste kommt, und Gabeln vor der
  Endgültigkeit werden selten. Alle Knoten eines Netzes brauchen dafür diese
  Fassung.
- **Blöcke vor Transaktionen.** Blöcke und die Stimmen über die
  Endgültigkeit gehen über eine eigene Leitung zwischen den Knoten und
  warten nicht mehr hinter Transaktionen. Volle Knoten bekommen einen Block
  kompakt, nur mit den Kennungen seiner Transaktionen, und setzen ihn aus
  dem eigenen Mempool zusammen; was fehlt, holen sie beim Nachbarn. Ein
  Block braucht so einen Bruchteil der Leitung. In vier Proben mit 40
  Transaktionen je Sekunde waren alle Knoten nach der Last in 1 bis 79 s
  wieder einig; vorher lief dort eine Gabel über 120 Blöcke, und das
  Einigen dauerte fast acht Minuten. Knoten ab dieser Fassung und ältere
  hören einander nicht.
- **Gebühren folgen der Auslastung.** Sind Blöcke voller als das Ziel,
  steigt der Grundpreis langsam, sonst sinkt er bis zum Boden; gerechnet in
  Tausendsteln, damit auch kleine Schritte zählen.
- **Der Mempool nimmt nur, was bezahlbar ist,** und sagt beim Abweisen,
  warum (Nummer verbraucht, Guthaben reicht nicht, Platz voll). Bleibt eine
  eigene Transaktion hängen, sendet der Knoten sie selbst erneut.
- **Bezahlt wird, was gerechnet ist.** Ein Pod bekommt seine Gutschrift
  erst, wenn die Zahlung dafür in der Kette steht, und nur der Pod, der in
  seiner Epoche wirklich gerechnet hat. Bricht ein Nutzer eine Antwort ab,
  zahlt er, was bis dahin gerechnet war; scheitert der Pod, zahlt er nichts.
- **Getrennte Kenntnis für lange Antworten.** `myl getrennt` holt lange
  Antworten Stück für Stück und zahlt je Stück. Endet die Epoche mitten in
  der Antwort, rechnet der Pod der neuen Epoche mit dem bisherigen Text
  weiter. Den Einstieg wählt der Klient nur unter Minern, die gerade
  abgestimmt haben, und ein Gateway kann diese Wahl nicht mehr lenken.
  Kanäle, die ablaufen, löst die Kette selbst auf, und auch lange Strecken
  einer Hashkette werden in Stufen abgerechnet.
- **Durchsicht der Sicherheit.** Jede Kapsel der verschlüsselten Sitzungen
  trägt eine ML-DSA-87-Unterschrift, und die Schlüssel hängen an beiden
  Seiten des Austauschs. ML-DSA unterschreibt mit frischem Zufall. Ein Shard
  unterschreibt nur, was er selbst gebaut hat, und sein Knoten verbürgt
  seinen Prüfschlüssel. Dazu kleinere Härtungen im Knoten.
- **Schneller prüfen.** Ein Knoten hält öffentliche ML-DSA-Schlüssel fertig
  gelesen vor; jede Prüfung kostet etwa die Hälfte.
