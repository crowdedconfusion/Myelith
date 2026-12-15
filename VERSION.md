0.22.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.22.0 (2026-12-15)

- **Die Installation erkennt Rechenkarten.** Mit einer Karte von NVIDIA
  oder AMD baut sie unter Linux und NixOS die Programme gleich mit `cuda`
  bzw. `rocm`; vorher rechneten installierte Programme auch auf einer
  Maschine mit Karten nur auf der CPU. Ohne Karte, ohne Treiber oder ohne
  bestandene Selbstprüfung rechnet alles wie bisher auf der CPU, Bit für
  Bit dasselbe. `--ohne-karten` schaltet die Erkennung ab.
- **Große Gemische mit vier Strömen rechnen ganz auf den Karten.** Jede
  Karte hält einen Teil der Ebenen und so viele Experten, wie Platz ist,
  die häufigen zuerst; die übrigen rechnet die CPU nebenher, und
  Experten, die im Gespräch oft gebraucht werden, rücken im Betrieb auf
  die Karte. Bit für Bit dasselbe wie auf der CPU.
- **Passt ein Modell nicht ganz auf die Karten, verteilt Myelith es nach
  Plan**: die meistgebrauchten Matrizen zuerst, nach dem Profil dieser
  Maschine.
