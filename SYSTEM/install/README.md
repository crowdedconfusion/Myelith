# Myelith einrichten

Ein Skript je System. Es **prüft zuerst, baut dann** und legt die
Programme ab. **Netz braucht es dafür nicht:** Alle Rust-Abhängigkeiten
liegen im Klon.

## Auf einen Blick

| System | Einmal vorher | Dann |
|---|---|---|
| **macOS** | `xcode-select --install` und [rustup](https://rustup.rs) | `sh SYSTEM/install/installieren-macos.sh` |
| **Linux** (Debian, Ubuntu, Fedora, Arch, openSUSE) | [rustup](https://rustup.rs), ein C-Compiler, Python 3; fürs Fenster die Pakete von WebKitGTK (das Skript nennt sie) | `sh SYSTEM/install/installieren-linux.sh` |
| **Linux mit Nix, NixOS** | `nix` | `sh SYSTEM/install/installieren-linux.sh` (gibt an `installieren-nixos.sh` ab) |
| **Windows** (PowerShell) | Rust, die C++-Buildwerkzeuge von Visual Studio, Python (Befehle unten) | `.\SYSTEM\install\installieren-windows.ps1` |

Aufgerufen wird aus der Wurzel des Klons. Jedes Skript findet den Klon
über seinen eigenen Ort, ein anderes Verzeichnis geht also auch.

**Danach sind sechs Programme da:**

| Programm | wofür |
|---|---|
| `myelith` | der Agent in der Konsole: in ein Verzeichnis gehen, `myelith` tippen |
| `myl` | das Bedieninstrument: `myl frage`, `myl agent`, `myl einstellungen`, `myl sinne`, `myl mining` |
| `myl-oberflaeche` | das Fenster, unter macOS zusätzlich `Myelith.app` |
| `myl-node` | der Knoten |
| `myl-shard` | der Shard: rechnet für den Knoten seinen Teil des Netzmodells, in einem eigenen Prozess |
| `myl-test` | der Testclient für Hardware- und Determinismusläufe |

Welche Programme das sind, sagen die Kisten selbst (`ausliefern` unter
`[package.metadata.myelith]` in ihrer `Cargo.toml`); kein Skript führt
eine eigene Liste.

⚠️ **Ein Modell ist danach noch nicht da.** Ein Klon enthält keine
Gewichte, dafür sind sie zu gross. Wie eines dazukommt, steht unter
[Modelle](#modelle).

---

## Die Schalter

| macOS, Linux | Windows | Wirkung |
|---|---|---|
| `--pruefen` | `-NurPruefen` | nur sagen, was fehlt; nichts bauen |
| `--aktualisieren` | `-Aktualisieren` | erst den neuen Stand holen (`git merge --ff-only`), dann bauen |
| `--system` (nur macOS) | | nach `/usr/local/bin` und `/Applications` statt ins eigene Benutzerverzeichnis |
| `--in-der-shell` (nur Nix) | | nicht in `nix develop` wechseln, sondern die vorhandene Werkzeugkette nehmen |
| `--ohne-fenster` (nur Linux) | | alles bauen ausser dem Fenster |
| `--nix` (nur Linux) | | die Nix-Umgebung nehmen, auch ausserhalb von NixOS |
| `--ohne-karten` (nur Linux) | | ohne CUDA und ROCm bauen, auch wenn eine Karte da ist |
| `--ohne-pfad` (nur Linux) | | `~/.local/bin` nicht in `~/.profile` und `~/.bashrc` eintragen (Vorgabe: eintragen, einmal, mit Marke) |
| | `-Ziel <ordner>` | anderer Zielordner als `%LOCALAPPDATA%\Programs\Myelith` |

⚑ **Rechenkarten (Linux):** Erkennt das Skript eine Karte von NVIDIA
(`nvidia-smi`) oder AMD (`/dev/kfd` und `rocminfo`), baut es jedes
Programm, das es kann, mit `cuda` bzw. `rocm`. Den Treiber und den
Übersetzer der Kerne lädt das Programm erst zur Laufzeit; fehlen sie oder
besteht die Karte ihre Selbstprüfung nicht, rechnet es auf der CPU, Bit für
Bit dasselbe.

`--ohne-netz` (macOS) gibt es noch, es ist aber **nicht mehr nötig**:
Liegt der Vorrat im Klon, baut das Skript von sich aus ohne Netz.

---

## Je System

### macOS

```sh
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
sh SYSTEM/install/installieren-macos.sh
```

Die Programme landen in `~/.local/bin`, das Bündel in `~/Applications`.
Steht `~/.local/bin` nicht im `PATH`, nennt das Skript die Zeile für
deine Shell-Datei.

⚠️ **Beim ersten Start meldet Gatekeeper einen unbekannten Entwickler**,
denn das Bündel ist nicht signiert: einmal Rechtsklick auf
`Myelith.app`, *Öffnen*, bestätigen.

### Linux

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
sh SYSTEM/install/installieren-linux.sh --pruefen   # sagt, was fehlt
sh SYSTEM/install/installieren-linux.sh
```

Gebaut wird aus dem Vorrat im Baum, **ohne Netz**. Die Programme landen in
`~/.local/bin`, das Fenster bekommt einen Menüeintrag unter
`~/.local/share/applications` und sein Symbol unter
`~/.local/share/icons`. Der Eintrag nennt das Symbol beim Namen und zeigt
nicht in den Baum; wer ihn verschiebt, behält das Symbol.

⚑ **Nur das Fenster braucht Systembibliotheken** (WebKitGTK 4.1, GTK 3,
libsoup 3, dbus). Fehlen sie, baut das Skript `myl`, `myelith`,
`myl-node` und `myl-test`, lässt das Fenster aus und nennt den Befehl für
die erkannte Distribution, etwa unter Debian und Ubuntu:

```sh
sudo apt-get install -y build-essential pkg-config python3 libwebkit2gtk-4.1-dev \
  libgtk-3-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev
```

Es ruft selbst keinen Paketverwalter und kein `sudo`. Auf NixOS gibt es an
das Nix-Skript ab; Konsole und Fenster rufen für ein Update unter Linux
immer dieses Skript.

### Linux mit Nix, NixOS

```sh
sh SYSTEM/install/installieren-nixos.sh
```

Alles Weitere steht in `flake.nix` in der Wurzel; das Skript ruft sich
dafür in `nix develop` noch einmal auf. Die Programme landen unter
`~/.local/bin`, der Menüeintrag unter `~/.local/share/applications`.

⚑ **Es ändert nichts an deiner Systemkonfiguration.** Ein Skript, das
`/etc/nixos/configuration.nix` anfasst, nähme einem NixOS-Nutzer genau
das weg, wofür er NixOS benutzt.

**Die Kalibrier-Umgebung unter NixOS** (`INTEGER_LLM/calibrate/.venv`, für
Modellbau und Messungen): Ihr Python ist ein Nix-Programm und nutzt den Lader
von nix-ld nicht; torch und numpy finden dann `libstdc++.so.6` nicht. Die
Skripte unter `INTEGER_LLM/scripts/` setzen den Pfad selbst
(`nixos_bibliotheken.sh`); wer das Python der Umgebung direkt aufruft, setzt
ihn vorher:

```sh
export LD_LIBRARY_PATH="$NIX_LD_LIBRARY_PATH${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
```

**Linux ohne Nix:** `installieren-linux.sh`, siehe oben.

### Windows

```powershell
winget install --id Rustlang.Rustup
winget install --id Microsoft.VisualStudio.2022.BuildTools `
  --override "--quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id Python.Python.3.12
.\SYSTEM\install\installieren-windows.ps1
```

Verweigert Windows die Ausführung, einmal für diese Sitzung:
`Set-ExecutionPolicy -Scope Process -ExecutionPolicy Bypass`.

Die Programme landen unter `%LOCALAPPDATA%\Programs\Myelith\bin`, dazu
ein Eintrag im Startmenü, und der Pfad wird für deinen Nutzer ergänzt.
Eine **neue** Sitzung sieht ihn.

⚠️ **Python ist nötig**, weil es den Vorrat auspackt; fehlt es, bricht
das Skript vor dem Bauen mit genau diesem Satz ab. ⚠️ **SmartScreen meldet einen unbekannten
Herausgeber**, denn die Programme sind nicht signiert: *Weitere
Informationen*, dann *Trotzdem ausführen*.

---

## Ohne Netz: was geht und was nicht

| Vorhaben | ohne Netz? | braucht |
|---|---|---|
| **Die fünf Programme bauen** | ✅ ja | Werkzeugkette (siehe oben); der Vorrat liegt im Klon |
| **Den Agenten betreiben** | ✅ ja | ein Artefakt unter `INTEGER_LLM/artifacts/` |
| **Konformität und Messungen** | ✅ ja | dasselbe |
| **Bücher zu Korpus oder Mappe** | ✅ ja | Python 3.9; die Räder liegen im Klon |
| **Artefakte aus Gewichten bauen** | nur wenn schon da | Gewichte unter `MODELS/llm/`, Python mit torch |
| **Gewichte holen** | ❌ nein | Netz zu Hugging Face |
| **Sehen, Hören, Sprechen einrichten** | ❌ nein | Netz für Programme und kleine Modelle |

### Wie gut das belegt ist

| | Beleg |
|---|---|
| **Bauen ohne Netz, alle drei Systeme** | ✅ Die CI baut bei **jedem Push** alle fünf Programme aus einem frischen Klon, ohne Netz, auf macOS, Ubuntu und Windows (Job „Kalter Klon ohne Netz“), und startet danach `myl`. Grün seit dem 2026-09-29 |
| **Das macOS-Skript** | ✅ von Anfang bis Ende gemessen (2026-09-17): frischer Klon, leerer Cargo-Vorrat, Netz blockiert, alle fünf Programme samt Bündel in 1 Minute 57 |
| **Das Linux-Skript** | ✅ am 2026-10-21 aus einer entpackten Sicherheitskopie in einem frischen Debian 12 ohne Netz: ohne Fensterpakete vier Programme in 65 s, mit ihnen alle fünf in 103 s samt Menüeintrag. Andere Distributionen: nur die Paketnamen, nicht gefahren |
| **Das Nix-Skript ohne Netz** | ✅ am 2026-10-21 der Werkzeugvorrat in einem frischen `nixos/nix`-Behälter ohne Netz eingespielt, `nix develop --offline` mit Rust 1.98, WebKitGTK 2.52, Python 3.12 (x86_64); der Bau aus der Kopie steht im Changelog. Auf einem echten NixOS noch nicht |
| **Das Nix-Skript** | ✅ am 2026-12-13 auf einer echten NixOS-Anlage (26.11, x86_64, nix-ld, zwei NVIDIA-Karten, Wayland): alle sechs Programme unter `~/.local/bin` samt Menüeintrag, die Konsole beantwortet eine Frage am 0,6B. Das Fenster brach unter Wayland mit NVIDIA ab (`Error 71`); seit `myl-oberflaeche` 0.96.1 setzt es `WEBKIT_DISABLE_DMABUF_RENDERER=1` dort selbst; das installierte Programm findet den Klon erst, nachdem es einmal aus ihm gestartet wurde |
| **Das Aktualisieren** | ✅ am 2026-11-18 mit dem echten Skript von GitHub, je ein frischer Klon auf einem Stand mit Schlüsselliste: unter macOS (eigenes `HOME`) und in einem Debian 12 (arm64, Behälter, mit den Fensterpaketen) „Signatur des neuen Stands: gueltig“, vorwärts auf den signierten Stand, alle sechs Programme samt Fenster gebaut und gelegt; ein unsignierter Folgestand abgewiesen (macOS). Unter Windows noch nicht von Hand |
| **Das Windows-Skript** | ⚠️ **noch nicht auf Windows gelaufen**. Bis zum 2026-09-29 nannte es zwei Ordner, die es seit einem Umzug nicht mehr gab; eine Probe prüft seitdem auf jedem System, dass jeder Pfad in den drei Skripten im Klon liegt |

⚠️ **Die CI prüft den Bau, nicht die Skripte.** Sie packt den Vorrat mit
`vorrat.py` selbst aus und ruft `cargo` direkt. Dass ein Skript auf
seinem System durchläuft, ist damit nicht gesagt.

⚠️ **Was der Vorrat nicht abdeckt:**
- **Unter Linux die Systembibliotheken des Fensters** (WebKitGTK und
  Nachbarn). Die kommen aus der Paketverwaltung.
- **Unter Nix die Nix-Eingaben.** `nix develop` holt die Werkzeugkette,
  wenn sie nicht schon im Store liegt. Ohne Netz also nur mit warmem
  Store oder mit `--in-der-shell`.

---

## Der Vorrat: für alle, die Abhängigkeiten ändern

Die Rust-Abhängigkeiten liegen als **ein Archiv je Paket** unter
`SYSTEM/crates-vorrat/` (rund 760 Dateien, 117 MB). Beim Einrichten werden
sie nach `SYSTEM/crates-lager/` ausgepackt, und das ist nicht versioniert.
Gebaut wird immer mit `--locked`, aus dem Vorrat zusätzlich mit
`--offline`. Die Cargo-Konfiguration im Lager nennt den Ort relativ; ein
verschobener Baum baut weiter.

⚑ **Eigene, nicht versionierte Kisten** (etwa Module unter `MODULES/`)
bringen eigene Sperrdateien mit. Was nur sie brauchen, sammelt `sammeln`
nach `SYSTEM/crates-vorrat-lokal/`, das git ignoriert; `pruefen` hält beide
Vorräte gegen ihre Sperrdateien, `auspacken` legt beide ins Lager. Damit
baut auch eine Kopie des ganzen Arbeitsbaums diese Kisten ohne Netz, und
der versionierte Vorrat enthält nur, was ein Klon braucht. Dasselbe gilt
für die Fuzz-Kisten (`*/fuzz/`): Sie sind Werkzeug, und ihre Archive
(`libfuzzer-sys` bringt libFuzzer aus LLVM als C++-Quelltext mit) liegen
im lokalen Vorrat. Fehlen sie, etwa in einem frischen Klon, nennt `pruefen`
sie nur; liegen sie da, prüft es sie wie alle anderen.

```sh
python3 SYSTEM/install/vorrat.py pruefen    # jedes Archiv gegen die SHA-256 in den Sperrdateien
python3 SYSTEM/install/vorrat.py sammeln    # nach einer Änderung an einer Abhängigkeit
python3 SYSTEM/install/vorrat.py auspacken  # macht das Installationsskript selbst
```

⛔️ **Nach jeder Änderung an einer Abhängigkeit muss `sammeln` laufen**,
sonst fehlt ein Archiv. Das fällt dann auf: `pruefen` nennt das
fehlende Paket, und der Bau bricht mit seinem Namen ab, statt still
etwas Altes zu nehmen. `sammeln` holt zuerst aus `~/.cargo/registry` und
erst dann aus dem Netz, und prüft jede Datei sofort.

<details>
<summary>⚑ Warum Archive je Paket und kein ausgepackter Vorrat</summary>

Dieselben 758 Pakete, drei Wege, gemessen am 2026-09-17:

| Weg | im Git | Dateien | wächst je Fassungssprung um |
|---|---|---|---|
| `cargo vendor`, ausgepackt | 202 MB | 36 805 | die geänderten Pakete |
| ein gepacktes Bündel | 122 MB | 1 | **jedes Mal 122 MB** |
| **Archive je Paket** | **113 MB** | **758** | **nur die neuen Archive** |

Nur der letzte Weg wächst nicht mit: Jede Paketfassung ist eine eigene,
unveränderliche Datei. Ein Bündel ist bei jeder Änderung ein neues, und
die alten bleiben für immer in der Geschichte.

Für Windows liegen rund 60 eigene Pakete darin, samt dem Tauri-Unterbau
(`webview2-com-sys`); der längste ausgepackte Pfad hat 153 Zeichen und
bleibt mit einem gewöhnlichen Klonpfad unter der Grenze von 260.

</details>

---

## Ganz ohne Netz: der Werkzeugvorrat

Der Paketvorrat trägt die Rust-Pakete. Ein Rechner ohne Netz braucht
daneben die Werkzeuge selbst, und die hält `SYSTEM/werkzeug-vorrat/` bereit.
⛔️ **Er ist von git ausgenommen und gehört nie ins Repositorium** (fremde
Lizenzen, Gigabyte); die Sicherheitskopie nimmt ihn mit.

```sh
python3 SYSTEM/install/werkzeugvorrat.py holen     # einmal, mit Netz (Nix-Teil braucht Docker)
python3 SYSTEM/install/werkzeugvorrat.py pruefen   # jede Datei gegen ihre Prüfsumme
python3 SYSTEM/install/werkzeugvorrat.py zeigen    # was da ist
```

| Teil | Inhalt | gebraucht auf |
|---|---|---|
| `nix/aarch64-linux`, `nix/x86_64-linux` | die Quellen der Eingaben aus `flake.lock` und **jede** Abhängigkeit der Bauumgebung aus `flake.nix` (Rust, C-Compiler, Python, WebKitGTK, GTK, libsoup), als Nix-Binärcache, je rund 1 GB | NixOS |
| `rust/` | eigenständige Installer von Rust für macOS (Apple Silicon) und Windows | macOS, Windows |
| `python/` | Installer von Python für macOS und Windows | macOS, Windows |
| `windows/` | WebView2 als Offline-Installer, der Starter der Buildwerkzeuge | Windows |

Fassungen und Quellen stehen in `werkzeugvorrat.json`, der Stand von nixpkgs
in `flake.lock`.

**NixOS ohne Netz**, aus einer Kopie mit Werkzeugvorrat:

```sh
sudo sh SYSTEM/install/nix-vorrat-einspielen.sh    # einmal: legt die Umgebung in den Nix-Speicher
sh SYSTEM/install/installieren-linux.sh            # baut ohne Netz, auch das Fenster
```

`sudo` braucht nur das Einspielen: Die selbst gebauten Pfade (Quellen der
Eingaben, Hülle der Umgebung) tragen keine Unterschrift, und die nimmt der
Nix-Dienst nur von root an; die Prüfsummen der Archive prüft Nix trotzdem.
Danach erkennt das Skript den Vorrat, ruft `nix develop --offline` und legt
die Umgebung als Profil unter `~/.local/state/myelith/bauumgebung` ab, damit
die Speicherbereinigung die Bibliotheken der Programme nicht wegnimmt.

**macOS und Windows ohne Netz:** Fehlt Rust oder Python, nennen die Skripte
den Befehl mit der Datei aus dem Vorrat. ⚠️ Zwei Dinge lassen sich hier nicht
vorab holen:
- **macOS:** die Xcode-Befehlszeilenwerkzeuge (Apple gibt sie nur mit
  Anmeldung heraus). Einmal von developer.apple.com laden und neben die Kopie
  legen.
- **Windows:** den Offline-Bestand der Buildwerkzeuge baut nur Windows selbst.
  Auf einem Windows-Rechner mit Netz, im Baum:
  `& SYSTEM\werkzeug-vorrat\windows\vs_buildtools.exe --layout SYSTEM\werkzeug-vorrat\windows\vs_buildtools --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --lang de-DE`
  (mehrere GB, nur für eigene Rechner). Danach nennt das Einrichtungsskript
  den Befehl, der ohne Netz installiert.

---

## Eine Sicherheitskopie des ganzen Baums

```sh
python3 SYSTEM/install/sicherung.py --liste          # was hinein käme, mit Grössen
python3 SYSTEM/install/sicherung.py <zielordner>     # myelith-sicherung-JJJJ-MM-TT.tar.gz, ersetzt die alte
python3 SYSTEM/install/sicherung.py <zielordner> --zip
```

⚑ **Erst lokal, dann auf den Datenträger.** Die Kopie entsteht ganz in einem
lokalen Zwischenordner (der Temp-Ordner, oder `--zwischen <ordner>`), wird
dann auf den Datenträger übertragen, dort gegen ihre Prüfsumme gehalten,
und ersetzt erst danach die alte Kopie desselben Formats. Reicht der Platz
dort nicht für beide, geht die alte zuerst; die neue liegt in diesem
Augenblick vollständig lokal. Reicht er auch dann nicht, bleibt alles, wie
es war. Danach wird die lokale Kopie entfernt (`--lokal-behalten` nicht),
und `SICHERUNG.md` liegt auch neben dem Archiv.

⚑ **Die Schlüsselablage kommt mit**: ein Ordner `Secure` neben dem
Repositorium, als eigener Ordner `Secure/` in der Kopie mit eigenen
Prüfsummen (`--ohne-secure` lässt ihn weg). Ist ein Abbild daraus
eingehängt, bricht die Kopie ab und nennt den Befehl zum Aushängen; eine
Kopie mittendrin könnte sich danach nicht mehr öffnen lassen. Erkannt wird
das unter macOS über `hdiutil`, unter Linux (seit 2026-11-26) über die
Loop-Geräte, hinter denen ein geöffneter LUKS-Container der Ablage liegt.

Hinein kommt **alles, was im Arbeitsbaum liegt**, auch was git nicht kennt,
samt Verlauf und Werkzeugvorrat, dazu die Artefakte `sparrow-0.6b-int8` und
`pigeon-4b-int8` (mit `--ohne-artefakte` nicht). Draussen bleiben die übrigen
Gewichte und Artefakte, Python-Umgebungen und Bauabfall; Verknüpfungen
werden genannt, nicht kopiert. Die Regeln
stehen an einer Stelle im Skript, `--selbsttest` prüft sie an einem kleinen
Baum.

⚑ **Geholt wird nur hier, mit Netz; auf dem Rechner ohne Netz wird nur
eingespielt.** Deshalb prüft `sicherung.py` den Werkzeugvorrat vor dem
Schreiben (`werkzeugvorrat.py pruefen`) und bricht ab, wenn er fehlt,
unvollständig ist oder zu einem anderen `flake.lock` gehört. Eine Kopie
ohne Werkzeuge gibt es nur mit `--ohne-werkzeuge`, und ihre `SICHERUNG.md`
sagt dann, dass sie zum Einrichten Netz braucht. Der Vorrat bleibt im Baum
liegen; neu geholt wird erst, wenn sich `flake.lock` oder eine Fassung in
`werkzeugvorrat.json` ändert.

⚑ **Auch der Rust-Paketvorrat wird vorher geprüft** (`vorrat.py pruefen`,
seit dem 2026-10-22): Passt er nicht zu jeder Sperrdatei, auch zu denen
eigener, nicht versionierter Module, bricht die Kopie ab und nennt
`vorrat.py sammeln`. Ebenso, wenn ein Artefakt, das mitkommen soll, nicht
da ist; meist ist dann ein Name in `ARTEFAKTE_MIT` veraltet. `--liste` zeigt
zusätzlich, was git ignoriert und trotzdem mitkommt: Dort taucht neuer
Bauabfall zuerst auf, bevor er die Kopie aufbläht.

⚑ **Was später dazukommt, kommt von selbst mit.** Die Regeln schließen nur
aus; ein neuer Ordner, ein neues Modul, neue Notizen landen ohne Zutun in
der Kopie. Anzupassen ist das Skript nur in drei Fällen: Ein neues Werkzeug
erzeugt Bauabfall (dann in die Regeln), die mitgenommenen Artefakte
heißen anders (dann `ARTEFAKTE_MIT`), oder ein neues fremdes Werkzeug
gehört in den Werkzeugvorrat (dann `werkzeugvorrat.json`; `pruefen`
meldet jede dort festgelegte Datei, die nicht geholt ist). Den Selbsttest
fährt die CI.

Die Kopie enthält `SICHERUNG.md` (Stand, Fassung, Werkzeug- und
Paketvorrat, was fehlt und wie es zurückkommt) und `PRUEFSUMMEN.sha256`. Ausgepackt baut sie mit den
Skripten oben **ohne Netz**, unter Linux mit `installieren-linux.sh`.

---

## Modelle

**Im Fenster** (`myl-oberflaeche`), Einstellungen, *Modelle*: der
Katalog mit Grösse, Lizenz und Status. Holen und Bauen gehen dort per
Knopf, mit Ladebalken. ⚠️ Das dauert Minuten bis Stunden, braucht
Gigabyte und Python mit `huggingface_hub`; das Fenster prüft das vorher.

**Auf der Kommandozeile**, zwei Schritte, der erste mit Netz:

```sh
sh INTEGER_LLM/scripts/fetch_model.sh      # Gewichte holen, feste Revision
sh INTEGER_LLM/scripts/build_artifacts.sh  # kalibrieren und exportieren nach INTEGER_LLM/artifacts/
```

Der Export braucht Python mit `torch` und `transformers`, einmalig
eingerichtet (mit Netz, einige Gigabyte):

```sh
cd INTEGER_LLM/calibrate
uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python3 -r requirements.txt
```

Das Skript findet die Umgebung selbst (`$PYTHON`, dann
`calibrate/.venv/bin/python3`, dann `python3`) und sagt, was fehlt.

⚑ **Der Betrieb braucht davon nichts.** Wer ein fertiges Artefakt hat,
braucht weder torch noch Python: Der Ganzzahlpfad ist Rust. ⚑ **Und der
Bau ist wiederholbar**, gemessen am 0,6B: dieselben Gewichte ergeben
48/48 Konformitätsvektoren und denselben `decode_digest`, weil das
Skalenpaket im Repositorium liegt.

---

## Sehen, Hören und Sprechen (freiwillig)

Eine Erweiterung, keine Bedingung: Ohne sie baut und läuft alles.

```sh
sh SYSTEM/install/sinne-einrichten.sh                 # alles
sh SYSTEM/install/sinne-einrichten.sh --ohne-sprechen # nur Sehen und Hören
sh SYSTEM/install/sinne-einrichten.sh --pruefen       # nur nachsehen
myl sinne                                             # was dieser Rechner jetzt kann
myl sinne <datei>                                     # eine Datei hindurchschicken
```

| | woher | wohin |
|---|---|---|
| ffmpeg, llama.cpp, whisper.cpp | Paketverwalter des Systems | `/opt/homebrew/bin` und ähnliche |
| Hörmodell (0,6 GB) | whisper.cpp auf Hugging Face | `MODELS/audio/hoeren.bin` |
| Hören im eigenen Rechenweg (1,6 GB oder 1 GB) | whisper large-v3-turbo (macOS oder ab 12 Kernen), sonst small; Originale von OpenAI, `MYL_HOERGROESSE` wählt anders | `MODELS/audio/whisper-<größe>` |
| Sehmodell schnell (1,7 GB) | SmolVLM2-2.2B-Instruct | `sehen.gguf`, `sehen-mmproj.gguf` |
| Sehmodell genau (2,9 GB) | Qwen3-VL-4B-Instruct | `sehen-genau.gguf`, `sehen-genau-mmproj.gguf` |
| Sprechen (2,5 GB) | Qwen3-TTS-12Hz-0.6B-Base, im eigenen Rechenweg ohne Python | `MODELS/audio/qwen3-tts-0.6b-base` |

⛔️ **Programme und Gewichte liegen bewusst nicht im Repositorium**: je
System verschieden, zusammen einige Gigabyte. Der Klon bringt nur das
Verbindungsstück mit (dieses Skript mit festem Stand und Prüfsumme je
Datei, die Namen, unter denen der Client sucht). **Deshalb braucht dieser eine Schritt
Netz.**

<details>
<summary>📌 Stolpersteine, beim Einrichten gefunden</summary>

- **Ein aus dem Finder gestartetes `Myelith.app` erbt einen PATH ohne
  `/opt/homebrew/bin`.** Ein mit `brew` installiertes llama.cpp wäre im
  Terminal da und im Fenster nicht. Der Client sucht deshalb zusätzlich an
  den üblichen Orten.
- **CosyVoice wird seit CLIENT 0.219.0 nicht mehr eingerichtet.** Die
  Modellkarte nennt neben Apache 2.0 „nur für akademische Zwecke“; dazu
  brauchte es eine eigene Python-Umgebung mit torch und eine feste
  Paketliste, weil die `requirements.txt` des Projekts am 2026-10-23 an
  248 bekannten Lücken hing. Gesprochen wird jetzt mit Qwen3-TTS im
  eigenen Rechenweg. Eine frühere Installation bleibt liegen; `--pruefen`
  nennt sie, löschen kann sie der Nutzer selbst.

</details>

---

## Grafikkarten von NVIDIA und AMD (Mietmaschine)

Die gebündelten Matrizen der Vorbereitung und die Experten eines Gemischs
rechnen auf Karten von NVIDIA (`--features cuda`) und AMD
(`--features rocm`), auch auf mehreren Karten zugleich. **Gebaut wird
ohne CUDA-Toolkit und ohne ROCm-SDK**: Treiber und Laufzeitübersetzer
werden erst beim Start geladen. Auf der Maschine gebraucht werden nur:

| | NVIDIA | AMD |
|---|---|---|
| Treiber | `libcuda.so.1` | `libamdhip64.so` |
| Übersetzer zur Laufzeit | `libnvrtc.so` (oft nicht beim Treiber dabei; pip: `nvidia-cuda-nvrtc-cu12`) | `libhiprtc.so` (bei ROCm dabei) |

Auf einer frisch gemieteten Linux-Maschine, im Klon:

```sh
sh SYSTEM/install/karten-pruefen.sh --einrichten   # fehlendes NVRTC und Rust holen (Netz)
sh SYSTEM/install/karten-pruefen.sh                # danach: pruefen und messen
```

Das Skript findet die Karten, prüft die Kerne (Nachbau auf der CPU und
**Selbstprüfung auf jeder Karte**), misst CPU gegen Karten und fährt den
Konformitätslauf mit erzwungenen Karten. Der Bericht landet unter
`BENCHMARKS/Inferenz/results/karten-<weg>-<datum>-<rechner>.md`. Für den
Konformitätslauf muss `INTEGER_LLM/artifacts/sparrow-0.6b-int8` da sein;
kopieren ist schneller als bauen.

Am Anfang des Berichts steht, was die Maschine hat und frei hat, je
Karte, und wie der Dispatcher (`COMPUTE_PIPELINE/dispatcher`) die
mitgebrachten Modelle belegen würde, samt der Zahl der Ebenen, die
dauerhaft auf jede Karte passten. Das ist nur Auskunft; scheitert es, läuft
das Skript weiter.

⚑ **Eine Karte, die anders rechnet als die CPU, rechnet nicht mit**; die
anderen schon, und die Meldung nennt sie. Ohne jede bereite Karte rechnet
die CPU, mit derselben Zahl.

Die Stellschrauben, alle über die Umgebung: `MYL_GPU_AB` (ab wie vielen
Eingaben, `0` aus), `MYL_GPU_GERAETE` (etwa `0,1` oder `cuda:0`),
`MYL_GPU_GEWICHTE` (Anteil je Karte, etwa `3,1`), `MYL_NVRTC`,
`MYL_CUDA_TREIBER`, `MYL_HIP`, `MYL_HIPRTC`, `ROCM_PATH`, `MYL_HIP_ARCH`.

**Mehrere Karten** rechnen zugleich: Eine Matrix wird nach Zeilen geteilt,
viele Experten gehen ganz an je eine Karte, und das Ergebnis ist
bitgleich, weil nur zusammengesetzt wird. Das Skript prüft im letzten
Schritt ein ganzes Modell (`--modell pigeon-4b-int8`, auch mehrfach, etwa mit
`magpie-30b-a3b-int8`) einmal nur auf der CPU und dann auf allen Karten, auf
der Hälfte und mit ungleichen Gewichten; der Abdruck über alle Logits
muss jedes Mal derselbe sein, und **jede Karte muss gerechnet haben**.
Fällt eine Karte mitten im Lauf aus, rechnen die übrigen das Bündel neu.

Der Ablauf auf einer Mietmaschine, aus dem Klon:

```sh
python3 SYSTEM/install/vorrat.py auspacken
sh SYSTEM/install/karten-pruefen.sh --einrichten --nur-finden
sh SYSTEM/install/karten-pruefen.sh --modell sparrow-0.6b-int8 --prompt-woerter 60   # erst kurz
sh SYSTEM/install/karten-pruefen.sh --modell pigeon-4b-int8 --modell magpie-30b-a3b-int8
```

⚑ **Probelauf ohne Karte**, auch auf macOS:
`sh SYSTEM/install/karten-pruefen.sh --nachbau 6 --modell sparrow-0.6b-int8`.
Sechs nachgebildete Karten rechnen auf der CPU (`MYL_GPU_NACHBAU`), jeder
Zugriff auf ihren Speicher wird geprüft; sie zählen für keinen Rechenweg.
Der Bericht geht nach `SYSTEM/logs/karten/`, denn er misst nichts.

⚠️ **Noch nicht auf einer Karte gelaufen** (Stand 2026-10-14): Die Kerne
sind auf der CPU nachgebaut und bitgleich belegt; ob Treiberanbindung,
Übersetzung und Durchsatz auf echter Hardware tragen, sagt der erste Lauf
dieses Skripts. Der Decode rechnet weiter auf der CPU.

## Freigaben des Betriebssystems

**Ein installiertes Programm ist noch keine Erlaubnis.** Mikrofon, Kamera
und Bildschirm gibt jedes System erst heraus, wenn ein Mensch zustimmt.
Was fehlt, fehlt nie als Download, sondern als Häkchen.

⚠️ **Zwei Stufen, beide müssen stimmen:** die Freigabe des Systems und
das Häkchen im Client (Einstellungen, *Agent*: „Bildschirm ansehen
dürfen“, „Kamera ansehen dürfen“; als Umgebungsvariable
`MYL_BLICK_BILDSCHIRM`, `MYL_BLICK_KAMERA`).

| | macOS | Linux | Windows |
|---|---|---|---|
| **Mikrofon** | Datenschutz und Sicherheit, *Mikrofon* | Gruppe `audio` | Datenschutz, *Mikrofon* |
| **Kamera** | dort, *Kamera* | Gruppe `video` | dort, *Kamera* |
| **Bildschirm** | dort, *Bildschirmaufnahme*, einmal von Hand | X11: nichts; **Wayland: Portal nötig** | nichts |
| **Dateien ausserhalb des Benutzerverzeichnisses** | *Festplattenvollzugriff* | Dateirechte | Dateirechte |
| **Web-Recherche** | `curl` (ist da) | `curl` aus der Paketverwaltung | `curl.exe` ab Windows 10 |
| **PDF lesen** | `brew install poppler` oder `pip install pypdf` | `apt install poppler-utils` | poppler für Windows oder `pip install pypdf` |

⚑ **Die Web-Recherche ist die einzige Zeile, bei der das System nicht
fragt.** Deshalb sitzt die Schranke im Client: Das Häkchen „Im Web
recherchieren dürfen“ unter *Agent* ist aus, bis jemand es setzt, und
gilt dann für **Chat und Agent**. Fremder Seitentext kommt gekennzeichnet
als Inhalt zurück, nie als Anweisung.

<details>
<summary>Einzelheiten je System</summary>

**macOS.** Mikrofon und Kamera kündigt das Bündel an, macOS fragt beim
ersten Gebrauch. Für die Bildschirmaufnahme gibt es keinen solchen
Schlüssel; ohne Freigabe meldet `screencapture` „could not create image
from display“, und der Client nennt den Weg. **Im Terminal gilt eine
Erlaubnis dem Terminal**, nicht `myelith`; wer `Myelith.app` startet,
gibt das Bündel frei. Das Bündel ist ad hoc signiert, damit macOS es über
einen Neubau hinweg wiedererkennt.

**Linux.** `sudo usermod -aG audio,video "$USER"`, danach neu anmelden.
Unter Wayland gibt erst ein Portal den Bildschirm heraus, mit einem Dialog
je Aufnahme. `MYL_SCHIRMFORMAT` und `MYL_SCHIRMGERAET` sagen ffmpeg,
woher es nehmen soll.

**Windows.** Unter Datenschutz zusätzlich „Desktop-Apps den Zugriff
erlauben“, sonst gilt die Freigabe nur für Store-Anwendungen.
`myelith --root` ist keine Freigabe: Es verschiebt die Einhängegrenze des
Agenten und startet sich dafür mit Verwalterrechten neu.

**PDF:** Gesucht wird `MYL_SCHRIFTLESER`, dann `pdftotext`, dann
`mutool`, zuletzt ein Python mit `pypdf` oder `fitz`. Fehlt alles, fehlt
nur das Lesen von PDF, und `myl sinne` zeigt es in der Zeile `Schrift`.

</details>

---

## Aktualisieren

```sh
sh SYSTEM/install/installieren-macos.sh --aktualisieren
```

Oder im Fenster, Einstellungen, *Updates*: Es fragt, ob `origin`
Änderungen hat, die dieser Klon nicht hat, und spielt sie auf Knopfdruck
ein. ⚠️ Ohne Klon geht das nicht, und der Knopf sagt es.

⚑ **Vor dem Einspielen wird die Herkunft geprüft.** Die Spitze des neuen
Stands muss die Signatur eines Schlüssels aus
`SYSTEM/install/freigabeschluessel` tragen (Format von `ssh-keygen`,
ALLOWED SIGNERS), und zwar aus der Liste des Stands, der schon da ist. Ein
Zugang zu GitHub allein bringt also keinen Code auf die Maschine, und ein
neuer Schlüssel kommt nur mit der Signatur eines bisherigen herein.
Trägt der neue Stand keine gültige Signatur, wird nichts eingespielt;
nachsehen lässt es sich mit `git verify-commit FETCH_HEAD`. In der Liste
steht seit dem 2026-11-18 der Schlüssel `myelith-freigabe`
(`SHA256:H4yDjpfrRohpmmuhWFHMI5JXBt2bOb3KeEJ8JWNQ1Mw`). ⚠️ Ein Klon, dessen
Stand noch keine Liste mit Schlüssel hat (älter als Myelith 0.11.1), prüft
das eine Update auf diesen Stand nicht und sagt es laut; jedes weitere
prüft er.

⚑ **Seit dem 2026-12-04 drei Signaturen, alle Pflicht.** Neben Ed25519
über den Commit trägt jede Freigabe im Tag `freigabe/<commit>` zwei
quantensichere Signaturen, **ML-DSA-87** (FIPS 204, Gitter) und
**SLH-DSA-SHAKE-256s** (FIPS 205, allein Hashfunktionen), über den Commit
und eine eigene Summe über den Inhalt jeder Datei (SHA-512 und SHA3-512
nebeneinander, unabhängig von den SHA-1-Namen in git). Anlass war die
gemeinsame Warnung von NSA, CISA und ONCD vom 2026-12-02 vor Entdeckungen
gegen heute eingesetzte Kryptografie, darunter EdDSA. Eine Fälschung muss
jetzt Kurve, Gitter und Hash zugleich brechen; ein gebrochenes Verfahren
schwächt die beiden anderen nicht.

| | Ed25519 | ML-DSA-87 und SLH-DSA |
|---|---|---|
| Liste | `freigabeschluessel` | `freigabeschluessel-pq` |
| Signatur | im Commit (`git commit -S`) | im Tag `freigabe/<commit>` |
| Prüfung | `git verify-commit` | `CLIENT/myl-freigabe` (`myl-freigabe pruefen`) |

Listen **und Prüfer** kommen aus dem bisherigen Stand: Der Prüfer wird aus
dem Arbeitsbaum gebaut, bevor der neue Stand eingespielt wird. Unter macOS,
Linux und NixOS prüft `freigabe.sh`, unter Windows `freigabe.ps1`. Solange
`freigabeschluessel-pq` keinen Satz enthält, wird nur Ed25519 geprüft, und
das steht laut da; mit dem ersten Satz ist die quantensichere Freigabe
Pflicht, und ein Stand ohne Tag, mit einem fremden Satz oder ohne baubaren
Prüfer wird abgewiesen. ⚠️ Der Tag wird mit `git fetch --no-write-fetch-head`
geholt; das braucht **git ab 2.29** (Oktober 2020). Mit älterem git
scheitert der Abruf, und die Prüfung weist ab: Es kommt nichts Ungeprüftes
herein, aber auch kein Update, bis git neuer ist.

Eine Freigabe besteht aus einem Commit mit Ed25519-Signatur und dem Tag
`freigabe/<commit>` mit ML-DSA-87 und SLH-DSA (`myl-freigabe signieren`),
beide gemeinsam auf `main` geschoben. Wie die Inhaber eines
Freigabeschlüssels das tun, gehört nicht ins Repositorium; geprüft wird nur
das Ergebnis, wie oben beschrieben.

Einen Satz anlegen: `myl-freigabe schluessel <name> <geheimdatei>`. Die
Geheimdatei enthält nur die Saaten beider Verfahren, verschlüsselt mit
Argon2id (256 MiB, drei Durchläufe) und ChaCha20-Poly1305; die Passphrase
kommt nur vom Terminal, nie aus einer Umgebungsvariablen.

---

## Was die Skripte bewusst nicht tun

- **Sie laden nichts nach.** Fehlt eine Werkzeugkette, nennen sie den
  Befehl, mit dem sie zu holen ist, und hören auf. Ein Skript, das ein
  zweites aus dem Netz holt und ausführt, ist genau die Angriffsfläche,
  gegen die dieses Projekt anderswo argumentiert.
- **Sie holen kein fertiges Bündel.** Die Freigabebündel sind nicht
  signiert; ein Skript, das eines am Gatekeeper vorbeischiebt, brächte
  genau das bei. Wer aus dem Klon baut, baut aus dem, was er lesen kann.
- **`--aktualisieren` geht nur vorwärts** (`git merge --ff-only`). Wer im
  Klon gearbeitet hat, verliert seine Arbeit nicht durch ein
  Installationsskript.
