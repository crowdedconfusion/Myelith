0.15.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.15.0 (2026-12-05)

- **Updates nur mit drei Signaturen.** Ein neuer Stand wird nur noch
  eingespielt, wenn er neben der bisherigen Signatur (Ed25519) zwei
  quantensichere trägt, ML-DSA-87 und SLH-DSA, über den Stand und eine
  Summe über jede seiner Dateien. Alle drei sind Pflicht. Anlass ist die
  Warnung von NSA, CISA und ONCD vom 2. Dezember 2026 vor Entdeckungen gegen
  heute eingesetzte Verschlüsselung. Dieses Update selbst wird noch wie
  bisher geprüft; ab dem nächsten gilt die neue Regel.
- **Signierte Module quantensicher.** Module tragen jetzt ML-DSA-87 und
  SLH-DSA statt Ed25519. Ein Modul mit der alten Signatur startet nicht
  mehr, bis es neu signiert ist; die Konsole sagt es beim Namen.
- **Sitzungen mit ML-KEM-1024.** Der verschlüsselte Kanal zwischen Knoten
  nutzt die höchste Stufe von ML-KEM.
- **Konsens quantensicher.** Stimmen über die Endgültigkeit, jeder Block,
  jede Transaktion und die Ankündigungen der verschlüsselten Sitzungen
  tragen zwei Signaturen, BLS und ML-DSA-87, beide Pflicht. Wer das eine
  Verfahren bricht, fälscht damit nichts.
- **Neue Adressen.** Eine Adresse folgt jetzt aus beiden Schlüsseln. Alle
  Adressen ändern sich, das Probenetz beginnt neu. Schlüsseldateien der
  Knoten gelten weiter; ein verschlüsseltes Wallet von vor diesem Update
  wird aus seinen Wörtern neu angelegt.
- **Zufall der Epoche aus zwei Quellen.** Die Saat mischt die
  Schwellensignatur mit Werten, die die Validatoren vorher festlegen und
  dann aufdecken; wer festlegt und schweigt, ruht.
- **Berichtigung unter Windows:** Ließ sich das Prüfprogramm für die
  quantensicheren Signaturen nicht starten, galt ein Update trotzdem als
  geprüft. Jetzt wird es dann abgelehnt.
- **Aufholen über schwache Leitungen:** Ein Knoten, der zurückliegt, holt
  in kleinen Stücken über mehrere Gegenstellen zugleich nach; die größeren
  Blöcke mit den neuen Signaturen kommen so auch über verlustreiche
  Leitungen an. Liegt ein Knoten auf einem kürzeren Zweig, holt er den
  längeren jetzt ganz, statt nach dem ersten Stück aufzugeben. Ein Knoten,
  der aus einem Abzug startet, fragt über eine langsame Leitung keine
  Stücke mehr doppelt an und ist rund ein Drittel schneller an der Spitze.
- **Weniger Speicher.** Ein leerer Block wiegt 4,9 statt 7,5 KB: Die
  Unterschrift des Erzeugers trägt den ML-DSA-Schlüssel nicht mehr mit.
  Nach sieben Tagen kürzt ein Knoten Schlüssel und Unterschriften alter
  Blöcke auf ihren Hash; Blockhash, Zustand und die Zertifikate der
  Langzeitgrenzen bleiben. Wer alles behalten will, startet den Knoten mit
  `--vollarchiv`.
- **Die Geschichte bleibt, verteilt und klein.** Das Archiv der Kette liegt
  in einer dichten Form (ein leerer Block 36 Byte, eine Überweisung 90 Byte)
  und in Teilen über alle Miner verteilt, so viele, wie mitmachen, bis 252
  je Abschnitt; ein Viertel genügt, um alles wiederherzustellen. Fehlt ein
  Halter, rückt ein anderer nach. Mit mehr Teilnehmern bleibt mehr
  Geschichte erhalten.
- **Die Geschichte kommt auch ohne Vollknoten zurück.** Hat kein
  erreichbarer Knoten mehr die alten Blöcke, setzt ein Knoten sie aus den
  Teilen der Miner wieder zusammen, jedes Teil einzeln geprüft; ebenso holt
  ein nachrückender Miner sein Teil.
- **Alte Blöcke noch kleiner auf der Platte.** Was nach sieben Tagen gekürzt
  ist, liegt in der Archivform: ein leerer Block rund 36 statt 122 Byte. Die
  Kettendatei hat damit ein neues Format; ältere Fassungen des Programms
  lesen sie nicht.
- **Die Wurzel des Archivs bestimmt eine breite Mehrheit.** Gegen welche
  Wurzel die Teile belegt werden, legen jetzt mehr als zwei Drittel aller
  Archiv-Miner fest, nicht mehr fünf von sieben. Alle Knoten eines Netzes
  brauchen dafür diese Fassung.
- **Auch die Antwort ist quantensicher verschlüsselt.** Der Prompt reiste
  schon mit ML-KEM-1024 versiegelt, die Antwort des Modells nur durch die
  Verbindung geschützt, die je nach Weg klassisch verhandelt. Jetzt geht
  auch die Antwort versiegelt zurück, und nur wer gefragt hat, öffnet sie.
- **Archivbudget in der Governance.** Wie viel Platz das Archiv je Miner
  belegen darf (20 GiB), steht jetzt als Parameter zur Abstimmung.
- **Getrennte Kenntnis (Grundlage, noch ohne Befehl).** Ein neuer Weg für
  Anfragen: Das Gateway kennt den Nutzer, sieht aber nur Geheimtext; der Pod
  rechnet den Inhalt, kennt aber den Absender nicht. Bezahlt wird nach
  Lieferung, Stück für Stück zu 16 Token, aus einem Kanal unter dem
  Session-Kontrakt. Ein Gateway haftet mit seinem Einsatz, wenn es mehr
  bestätigt, als bezahlt wurde. Ein Knoten wird mit `--rolle gateway` zum
  Gateway, und dann nur das: Er erzeugt keine Blöcke, stimmt nicht ab und
  rechnet nicht. Der Befehl für Nutzer folgt.
- **Gateways bekommen 2 % der Prägung**, nach der Streitfrist und nach
  bestätigtem Verbrauch; die Shard-Miner 76 statt 78 %. Der Anteil steht als
  Parameter zur Abstimmung. Die Höchstgrenze der Trainingsabgabe sinkt damit
  auf 17,44 %.
