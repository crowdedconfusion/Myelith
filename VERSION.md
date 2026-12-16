0.23.0

# Myelith: die aktuelle Fassung und was sie ändert

Die erste Zeile dieser Datei ist die Fassung von Myelith, und nur sie. Das
Programm liest sie beim Bauen ein und vergleicht sie beim Nachsehen nach
Updates mit derselben Zeile auf GitHub. Ist die Fassung dort höher, bietet
es das Update an; erst nach einer Bestätigung holt es den neuen Stand, baut
und installiert alles und startet neu.

Darunter steht ein einziger Abschnitt: was sich mit der aktuellen Fassung
ändert. Er wird mit jeder neuen Fassung ersetzt, ältere Fassungen stehen
hier nicht. Das Programm zeigt ihn vor dem Update.

## 0.23.0 (2026-12-15)

- **Große Modelle mit vier Strömen bleiben auch bei langem Kontext auf den
  Karten.** Ab 2048 Token wählt ein solches Modell aus, welche Teile des
  Kontexts es ansieht; diese Auswahl rechnete bisher nur die CPU, und jedes
  Gespräch mit dem Agenten wurde dort sehr langsam (zwei bis drei Token je
  Sekunde, die Anweisungen des Agenten allein sind schon so lang). Jetzt
  rechnen die Karten sie mit, über 40 Token je Sekunde, Bit für Bit
  dasselbe.
- **Diese Modelle antworten im Gespräch und mit dem Agenten.** Sie bekamen
  die falsche Gesprächsvorlage, schrieben bis zur Grenze weiter, und am
  Ende stand keine Antwort da.
- **Auch bei langem Kontext bleiben diese Modelle schnell**: Ab rund 16 000
  Token war der Speicher der Karten voll, und alles Weitere rechnete die CPU
  mit drei bis vier Token je Sekunde. Jetzt ist der Platz für den ganzen
  eingestellten Kontext eingeplant; bei 25 000 Token Kontext antwortet das
  Modell mit über 40 Token je Sekunde.
- **Lange Eingaben, etwa gelesene Dateien, laufen fast doppelt so schnell
  vor**: Die zwei Karten rechnen dabei gleichzeitig an aufeinanderfolgenden
  Token.
- **Der Agent versteht auch die Aufrufform der neueren Qwen-Modelle.**
- **Liest der Agent dasselbe ein zweites Mal, füllt es den Kontext nicht
  noch einmal**: Statt des wiederholten Inhalts steht ein kurzer Verweis auf
  die frühere Ausgabe.
- **Der erste Auftrag nach dem Start beginnt schneller**: Die Karten werden
  schon vorbereitet, während du tippst.
- **Die Antwort erscheint in der Konsole live**, schon gesetzt, statt erst
  am Ende als ganzer Block.
- **Die Konsole sagt in Sätzen, was mit den Karten geschieht**: erst „ermittle
  den optimalen Datenstrom“, dann die Zuteilung der Gewichte, danach eine
  Zeile mit dem Ergebnis, statt roher technischer Zeilen mitten im Auftrag.
- **Endet ein Auftrag ohne Antwort, nennt die Konsole den Grund.**
- **Experimentelle private Modelle laufen ohne Systemprompt.** Ein Modell,
  das sich in seiner Konfiguration so ausweist, nur lokal läuft und nicht
  auf der Netzliste steht, bekommt nur die Beschreibung der Werkzeuge, damit
  es sich in der Entwicklung so zeigt, wie es ist. Modelle des Netzes
  laufen immer unter dem Systemprompt.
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
- **Das Fenster öffnet unter Wayland mit einer Karte von NVIDIA**; vorher
  brach es dort ohne Fenster ab.
- **Nach der Installation finden neue Terminals `myelith` und `myl`**: Die
  Installation trägt `~/.local/bin` selbst in den Suchpfad ein
  (abschalten mit `--ohne-pfad`).
- **Das Symbol hat durchsichtige Ecken** statt eines weißen Quadrats.
