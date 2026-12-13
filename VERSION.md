0.18.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.18.0 (2026-12-13)

- **Karten von NVIDIA rechnen das ganze Modell.** Auf einer Karte von
  NVIDIA laufen jetzt alle Ebenen eines Tokens auf der Karte, mit einem
  einzigen Abgleich je Token, und Bit für Bit dasselbe wie auf der CPU.
  Das 35B-Gemisch in vier Bit erzeugt auf einer RTX 3090 Ti rund 135
  Token je Sekunde statt 8, auf zwei Karten mit NVLink rund 175. Die
  Gewichte bleiben dafür dauerhaft auf der Karte.
- **Im Testnetz entsteht wieder ein Pod.** Das Spielgeld des Testnetzes
  deckt den Mindesteinsatz, Miner rechnen also gleich mit.
- **Eine Antwort aus der alten Epoche stört die Tür nicht mehr.** Nach
  einem Schlüsselwechsel nahm eine Tür Anfragen eines Pods nicht mehr an,
  bis zur nächsten Epoche.
- **Der Planer kennt den ganzen Speicher einer Karte von NVIDIA** auch
  unter Linux.
- **Unter NixOS** findet die Umgebung zum Bauen eigener Modelle ihre
  Bibliotheken ohne Handgriff.
