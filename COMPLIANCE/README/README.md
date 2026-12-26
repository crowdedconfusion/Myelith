# COMPLIANCE: was Myelith dem Recht zusagt

> **Version:** 0.13.3
> **Datum:** 2026-12-26
> **Status:** Die Pflichten aus der KI-Verordnung sind dokumentiert und,
> soweit technisch, umgesetzt; die Einordnung Artikel für Artikel steht in
> der [Selbsteinschätzung](../de/Selbsteinschaetzung.md). Offen: ein
> Signierer auf der C2PA-Vertrauensliste, die maschinenlesbare
> Kennzeichnung geschriebener Texte, die Lizenz der Schrift der Wortmarke
> und eine anwaltliche Prüfung.

Alles, was Myelith gegenüber dem Recht zusagt und nachweist: Kennzeichnung
von KI-Inhalten, Schutzfilter, Lizenzen der Fremdkomponenten und Modelle.
Die öffentliche Einstiegsseite ist [`../README.md`](../README.md); hier
steht, wie die Komponente gebaut ist und was sich an ihr geändert hat.

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Was Myelith zusagt und wie erzeugte Inhalte gekennzeichnet sind: die Einstiegsseite [`../README.md`](../README.md). |
| **Betreiber** | Wer Myelith weitergibt: die Lizenzen der Fremdkomponenten in `NOTICES.md`, die Lizenzlage der Modelle unter `ethics/`. |
| **Entwicklung** | Wer eine Abhängigkeit hinzufügt, erzeugt `NOTICES.md` neu (`werkzeuge/notices.py`); die CI prüft das. |

## Struktur

```
COMPLIANCE/
├── README.md                 Einstieg, zweisprachig
├── de/                       die Dokumente auf Deutsch (maßgeblich)
├── en/                       dieselben auf Englisch
├── NOTICES.md                erzeugt: Fremdkomponenten und Lizenzen
├── fremdkomponenten.json     gepflegt: was kein Paketverwalter kennt
├── werkzeuge/notices.py      erzeugt und prüft NOTICES.md
└── ethics/                   Manifest, Ausschlusskatalog, Risikoklassen,
                              Lizenzlage, Modellkarte (eigene Komponente)
```

⚑ **Erzeugt und gepflegt getrennt.** `NOTICES.md` entsteht aus
`cargo metadata`, dem Modellkatalog und `fremdkomponenten.json`; die CI
prüft sie mit `--pruefe`. Wer eine Abhängigkeit hinzufügt, schreibt sie
neu.

⚑ **Wo die Technik steht.** Die Dokumente beschreiben, der Code setzt um:
Kennzeichnung als KI (`CLIENT/myl-client/src/kennzeichnung.rs`),
Kennzeichnung der Stimme (`CLIENT/myl-senses/src/kennzeichnung.rs`),
Schutzfilter (`CLIENT/myl-client/src/schutzfilter.rs`), Notaus
(`AGENT_LAYER/local-agent/src/notaus.rs`).

## Changelog

### v0.13.3 (2026-12-26): Das dichte 27B entfernt

- `NOTICES.md` (`notices.py`) und `ethics/Modellkarte.md` (`modellkarte.py`) neu erzeugt: ohne `crow-27b-int8`, das am 2026-12-26 auf Festlegung des Projektinhabers entfernt wurde; die Lizenzdateien von Qwen3.8-27B und Ternary Bonsai 2 27B mit ihren Quellen gelöscht. `lizenztexte.py`, `notices.py` und `kryptoinventar.py` mit `--pruefe` bestanden.

### v0.13.2 (2026-12-25): Kalter Klon mit 60 Minuten

- `ci.yml`, Job „Kalter Klon ohne Netz“: Zeitgrenze 40 → 60 Minuten. Der Lauf zum Commit `08078858` brach unter Windows im Schritt „Jede ausgelieferte Kiste, offline“ nach genau 40 Minuten ab (Abbruch, kein Fehler); beim vorigen grünen Lauf brauchte derselbe Job 30 Minuten, und andere Jobs liefen diesmal fast doppelt so lange (Windows-Klient 22 → 39, macOS-Kerne 20 → 43 Minuten). Die übrigen 17 Jobs waren grün.

### v0.13.1 (2026-12-25): `taiki-e/install-action` 2.91.1

- Übernommen, was Dependabot vorschlug (PR #4), mit derselben Commit-Summe und lokal: `taiki-e/install-action` 2.90.5 auf 2.91.1, zwei Stellen in `ci.yml` (cargo-deny und Fuzzing). Die Summe ist gegen den Tag aufgelöst und stimmt; die Release Notes nennen keinen Bruch (neu ist ein Umweg über `7z`, wenn auf dem Runner `unzip` fehlt).

### v0.13.0 (2026-12-19): Der Systemprompt nennt keinen Namen mehr

- `systemprompt/de.md`, `systemprompt/en.md`: Überschrift ohne „Myelith“ („Regeln der Arbeit“, „Rules of operation“), und der erste Satz („Du bist Myelith, ein KI-Assistent auf dem Rechner des Nutzers.“ / „You are Myelith, an AI assistant on the user's computer.“) entfällt. Wer das Modell ist, sagt jetzt das Modell selbst; der Satz, dass es ein KI-System und kein Mensch ist und sich nie anders ausgibt, bleibt. `pruefsummen.txt` neu (Festlegung des Projektinhabers).

### v0.12.2 (2026-12-13): `crow-27b-int8` in der Modellkarte, Freigabeweg im Kryptoinventar

- `kryptoinventar.json`: `SYSTEM/install/freigeben.sh` aus der Stelle „Freigabeweg“ gestrichen; das Werkzeug zum Freigeben liegt nicht mehr im Repositorium. Geprüft werden die Freigaben weiter von `freigabe.sh` und `freigabe.ps1`.
- `ethics/Modellkarte.md` neu erzeugt (`modellkarte.py`): Die Tabelle der Perplexität führt `crow-27b-int8` (Qwen3.8-27B, Projektmodell), 5 398 Positionen, ganzzahlig 11,24 gegen 11,19, +0,44 %. Am Werkzeug nichts geändert.

### v0.12.1 (2026-12-09): Lizenzlisten mit `serde` 1.0.230

- `NOTICES.md` und `DRITTLIZENZEN.txt` neu erzeugt: `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229 (auf crates.io zurückgezogen).

### v0.12.0 (2026-12-08): Kryptoinventar als Probe

- ⚑ **Neu `COMPLIANCE/kryptoinventar.json`:** jede Stelle mit klassischer asymmetrischer Kryptografie (Kurven, Pairings), je mit Zweck, quantensicherer Stütze, Kennzeichen des Verfahrens und dem, was bei einem Bruch geschieht. Acht Einträge, 22 Dateien: Freigabeweg (Ed25519 über SSH-Signaturen, gestützt von ML-DSA-87 und SLH-DSA), Sitzungen (X25519 mit ML-KEM-1024), Konsens (BLS mit ML-DSA-87), Saat (Schwellen-BLS und ristretto255, gemischt mit Festlegen und Aufdecken), VRF (nicht mehr im Konsenspfad), Netzidentität und Transport (libp2p), C2PA.
- **Neu `COMPLIANCE/werkzeuge/kryptoinventar.py`:** sucht die Stellen im Baum (Pfade in Kurvenbibliotheken und `libp2p::identity` in Rust ausserhalb von Kommentaren, direkte Abhängigkeiten in Manifesten, libp2p mit Noise oder QUIC, Signieren und Prüfen von Commits mit SSH in Skripten) und wird rot bei einer Stelle ohne Eintrag, einem Eintrag ohne Stelle, einem verschwundenen Kennzeichen oder einem unvollständigen Eintrag. `--liste` zeigt das Inventar, `--selbsttest` neun Gegenproben (jede Regel beisst). Beim ersten Lauf fand sie eine Lücke im eigenen Entwurf (`curve25519-dalek` im Manifest von `myl-types`).
- CI, Vorprüfung: Schritt „COMPLIANCE: Kryptoinventar“ mit Selbsttest und Probe.

### v0.11.7 (2026-12-08): Lizenztexte mit `serde_json` 1.0.157

- 📌 **Befund (CI zu 0.16.0, „DRITTLIZENZEN entspricht den Quellen“):** Mit `NOTICES.md` war `DRITTLIZENZEN.txt` nicht neu erzeugt worden; sie nannte noch `serde_json` 1.0.151 und 1.0.154. Neu erzeugt mit `python3 COMPLIANCE/werkzeuge/lizenztexte.py`, jetzt 1.0.157 unter MIT und Apache; `--pruefe` PASSED.

### v0.11.6 (2026-12-08): Lizenzliste mit `serde_json` 1.0.157

- `NOTICES.md` neu erzeugt: `serde_json` 1.0.157 statt 1.0.151 und 1.0.154 (RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659), 927 Pakete statt 928.

### v0.11.5 (2026-12-05): `freigeben.sh` macht nach einem Abbruch weiter

- 📌 **Befund (Freigabe von 0.14.1):** Nach einer falschen Passphrase für den PQ-Satz stand der Commit lokal; ein zweiter Aufruf versuchte ihn erneut anzulegen, `git commit` fand nichts und brach ab. Jetzt erkennt das Skript einen Commit mit demselben Titel, der noch nicht auf `origin/main` liegt, und macht mit der Signatur weiter; ein schon angelegter Tag wird nur geprüft. Für die Passphrase des PQ-Satzes gibt es drei Versuche (ein Fehlversuch hinterlässt keinen Tag).

### v0.11.4 (2026-12-05): Protokolle des Netzlaufs lesbar sichern

- 📌 **Befund:** Bei rotem Netzlauf scheiterte auch das Sichern der Protokolle („An error has occurred while creating the zip file for upload“): Der Lauf schreibt als root, die Schlüsseldateien nur für ihn lesbar. `ci.yml`: Vor dem Sichern gehören die Dateien dem Runner; gesichert werden nur Protokolle, Fehlerausgabe und Anker, keine Schlüssel und keine Kettendateien.

### v0.11.3 (2026-12-04): Die Verdichtung des Knotens als eigener CI-Job

- 📌 **Befund:** Auch ohne den Prüfstand riss „Kisten knoten (Linux)“ die 60 Minuten. Nachgefahren in Docker mit vier Kernen und den Umgebungsvariablen der CI: Alle Probendateien des Knotens zusammen rund 7 Minuten, `tests/verdichtung.rs` allein 30. Ihre neun Proben bauen je bis zu 345 600 Blöcke bis zu echten Langzeitgrenzen; seit jeder Block auch mit ML-DSA-87 unterschrieben ist und rund 7,4 KB wiegt, kostet ein Block auf einem M5 Pro 0,88 ms, rund 0,5 ms davon die beiden Unterschriften.
- `.github/ci/kisten.sh`: `knoten` fährt alle Probendateien des Knotens außer `verdichtung.rs` (neue Dateien kommen über die Liste von selbst dazu) und die Doku-Proben; neu `verdichtung` fährt nur sie, ohne zweites Clippy. Für die Wache bleibt der Knoten in genau einer Linux-Gruppe; `verdichtung` wird wie die Plattformgruppen auf vorhandene Kisten geprüft. `ci.yml`: Matrix um `verdichtung` erweitert, dort 90 statt 60 Minuten.

### v0.11.2 (2026-12-04): Der Prüfstand in einer eigenen CI-Gruppe

- `.github/ci/kisten.sh` und `.github/workflows/ci.yml`: Die Gruppe `knoten` trug den Knoten und den Prüfstand und riss mit den größeren Blöcken (ML-DSA-87, rund 7,4 KB) zweimal die Grenze von 60 Minuten; allein der Netzlauf des Prüfstands braucht auf einem M5 Pro 18 Minuten. Jetzt zwei Gruppen, `knoten` (`myl-node`) und `pruefstand` (`myl-testclient`), parallel; der Konformitätswert läuft mit dem Prüfstand, dessen Programm er braucht. Die Wache kennt fünf Linux-Gruppen.

### v0.11.1 (2026-12-04): Lizenztexte der neuen Kisten, längere Frist für den Netzlauf

- `DRITTLIZENZEN.txt` neu geschrieben (`lizenztexte.py`): Die Kisten der Post-Quanten-Härtung (`ml-dsa`, `sha3` und ihre Abhängigkeiten) standen in der Lizenzliste, ihre Texte noch nicht (CI rot nach VERSION 0.13.0).
- `.github/workflows/ci.yml`: Der Job „Netz unter Laufzeit und Verlust“ bekommt 60 statt 30 Minuten, weil der Netzlauf im Takt der größeren Blöcke läuft (TESTCLIENT 0.79.3).

### v0.11.0 (2026-12-04): Die Testvektoren von NIST und die quantensicheren Kisten

- **Neu in `fremdkomponenten.json` (Daten, mitgeliefert):** ein Auszug der NIST-ACVP-Testvektoren für ML-DSA-87, SLH-DSA-SHAKE-256s und ML-KEM-1024 in `CLIENT/myl-freigabe/tests/acvp` und `NETWORKING/myl-siegel/tests/acvp`. Der Hinweis von NIST verlangt, ihn unverändert beizulegen, Änderungen mit Datum und Art zu nennen und NIST als Quelle anzugeben; beides steht in der `README.md` jedes Ordners (geprüft am 2026-12-04 am Abschnitt License der README von `usnistgov/ACVP-Server`).
- **NOTICES neu erzeugt:** Durch `myl-freigabe` (Freigabe eines Stands) und `myl-module` (Signatur v2) kommen `ml-dsa` 0.1.2, `slh-dsa` 0.2.0, `argon2` 0.6.0 und ihre Abhängigkeiten in die Sperrdateien von Konsole, Fenster, Klient und Prüfstand; alle Apache-2.0 oder MIT. cargo-deny (advisories, bans, licenses, sources) für die neue Kiste grün.
- **Drei neue Meldungen seit dem letzten Push, behoben** (cargo-deny war in fast allen Kisten rot): RUSTSEC-2026-0626 (`snow` 0.10.0 auf 0.10.2 unter libp2p), der zurückgezogene `pin-project-lite` 0.2.17 (auf 0.2.19, in 14 Sperrdateien) und RUSTSEC-2026-0620 (`curve25519-dalek`, 5.0.0 auf 5.1.0 unter libp2p). ⚑ **Eine Ausnahme in `deny.toml`**, einzeln und begründet: `curve25519-dalek` 4.1.3 kommt über `ed25519-dalek` 2 und `x25519-dalek` 2 und hat keine behobene Fassung; betroffen ist sie laut Meldung nur mit nightly auf einer CPU mit AVX-512, gebaut wird stabil. Sie fällt, sobald die Kurve aus dem Konsens weicht. cargo-deny danach für jede Kiste grün.

### v0.10.4 (2026-11-25): `taiki-e/install-action` 2.90.5

- Übernommen, was Dependabot vorschlug, mit derselben Commit-Summe und lokal: `taiki-e/install-action` 2.89.1 auf 2.90.5, zwei Stellen in `ci.yml` (cargo-deny und Fuzzing). Die Summe ist gegen den Tag aufgelöst und stimmt; die Release Notes nennen keinen Bruch.

### v0.10.3 (2026-11-25): Die festgenagelten Actions auf Node 24

- Übernommen, was Dependabot am 2026-11-02 vorschlug, mit denselben Commit-Summen, lokal statt über die Oberfläche (der Commit trägt so die Unterschrift des Projektinhabers): `actions/checkout` 4.4.0 auf 7.0.1, `actions/setup-python` 5.6.0 auf 7.1.0, `actions/upload-artifact` 4.6.2 auf 7.0.2, `actions/download-artifact` 4.3.0 auf 8.0.2, `actions/cache` 4.3.0 auf 6.1.0, `taiki-e/install-action` 2.87.30 auf 2.89.1; 25 Stellen in `ci.yml`, `release.yml` und der Aktion `einrichten`.
- Jede Summe ist gegen den Tag ihres Projekts aufgelöst und stimmt.
- Anlass: Die CI warnte bei jedem Lauf, dass Node 20 abgekündigt ist und die alten Fassungen unter Node 24 erzwungen laufen.
- Was sich ändert: `checkout` verweigert ab 7 das Auschecken fremder Forks unter `pull_request_target` und `workflow_run` (beides nutzt Myelith nicht); `download-artifact` bricht ab 8 bei einer falschen Prüfsumme ab, statt zu warnen.
- ⚠️ `upload-artifact` und `download-artifact` in `release.yml` laufen erst mit dem nächsten Release; ein Handstart zum Probieren veröffentlichte eins.

### v0.10.2 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Neu im Kopf, für wen was gilt; der Stand blieb, er stimmte.
- Am Code nichts geändert.

### v0.10.1 (2026-11-14): `rustix` 1.1.6 und `quinn-udp` 0.5.16 in der Lizenzliste

- `rustix` 1.1.4 und 1.1.5 sind als unsound gemeldet (RUSTSEC-2026-0486,
  Funktionen für erweiterte Attribute; behoben ab 1.1.6), und die
  Abhängigkeitsprüfung der CI wurde rot. Alle Sperrdateien tragen jetzt
  1.1.6.
- `quinn-udp` 0.5.15 liest auf manchen Plattformen, darunter Apple, nach
  einem abgeschnittenen Datagramm in einer Schleife weiter
  (RUSTSEC-2026-0538, behoben ab 0.5.16); auf 0.5.16 gehoben in `myl-net`,
  `myl-node` und `myl-testclient`, das Archiv liegt im Vorrat.
- `NOTICES.md` und `DRITTLIZENZEN.txt` neu erzeugt, sonst unverändert.

### v0.10.0 (2026-11-13): Geschriebene Texte tragen signierte Metadaten

- Art. 50 Abs. 2, Text: Markdown- und Textdateien, die der Agent schreibt,
  tragen ab rund 200 Token ein Manifest nach C2PA 2.4, Anhang A.8
  (unsichtbare Variantenzeichen am Ende, signiert wie beim Ton); in der
  Selbsteinschätzung (de, en) nachgetragen. Weiter 🟡: kein Wasserzeichen
  beim Ziehen, und die Frage nach dem Anbieter bleibt offen.

### v0.9.3 (2026-11-13): Lizenztexte von `zeroize`

- `zeroize` 1.9.1 liegt seit dem 2026-11-12 im versionierten Vorrat, weil
  ein frischer Klon es zum Bauen braucht; seine Texte (Apache 2.0 und MIT)
  fehlten in `DRITTLIZENZEN.txt`, und die CI meldete
  `lizenztexte.py --pruefe` rot. Neu erzeugt, sonst unverändert.

### v0.9.2 (2026-11-12): die Originale von whisper im Katalog

- Der eigene Hörweg (`MYL_HOEREN=eigen`) liest die Originalgewichte von
  whisper large-v3-turbo (MIT), small und base (je Apache 2.0). Sie stehen
  jetzt in `fremdkomponenten.json`, geprüft am 2026-11-12 über die
  Hugging-Face-API; je Größe sind die fünf gelesenen Dateien gegen die
  Dateiliste der Revision abgeglichen. Das Einrichtungsskript holt sie mit
  Revision und Prüfsumme. `NOTICES.md` neu erzeugt.

### v0.9.1 (2026-11-11): CosyVoice aus dem Katalog, Qwen3-TTS darin

- Mit dem Entfernen von CosyVoice aus dem Client (CLIENT 0.219.0) fallen
  die Einträge des Sprechmodells und seines Quelltexts aus
  `fremdkomponenten.json` und `MODELS/audio/LIZENZEN.json`. Neu im Katalog:
  Qwen3-TTS-12Hz-0.6B-Base (Apache 2.0 ohne Zusatz, vom
  Einrichtungsskript geholt, geprüft am 2026-11-11 an Modellkarte und
  Repositorium). `NOTICES.md` neu erzeugt.
- Damit ist der Lizenzvorbehalt der Modellkarte von CosyVoice 3 („nur für
  akademische Zwecke“) für die Auslieferung gegenstandslos: Es wird weder
  ausgeliefert noch empfohlen.

### v0.9.0 (2026-11-11): Synthetische Stimme in zwei Schichten, Entfernen untersagt

- **Selbsteinschätzung, Art. 50 Abs. 2** (de und en): die Stimme in den
  zwei Schichten des Verhaltenskodex der Kommission vom 2026-06-10,
  signierte Metadaten (C2PA 2.2, Ed25519, je Datei ein frischer Schlüssel)
  und ein Wasserzeichen, das der Stimme folgt; öffentliche, kostenlose
  Erkennung mit `myl kennzeichen`; Herkunftsangaben erhalten nicht
  einschlägig, weil Myelith keine fremden Medien verändert. ⚠️ Der Signierer
  steht nicht auf der C2PA-Vertrauensliste; das ist jetzt der offene Punkt 1
  statt des Manifests.
- **Zweckbestimmung, Abschnitt 2.3** (de und en): Untersagt ist jetzt
  jedes absichtliche Entfernen, Verändern oder Unkenntlichmachen der
  Kennzeichnung (Metadaten, Manifest, Wasserzeichen), nicht nur das
  Entfernen, um Inhalte als echt auszugeben, wie der Kodex es verlangt.
  Abschnitt 3: Kennzeichnung der Stimme beschrieben, öffentliche Erkennung
  als eigene Maßnahme.

### v0.8.0 (2026-11-11): Die Lizenzprobe prüft auch die Sinne

- Die Gewichte für Hören, Sprechen und Sehen kommen als einzelne Dateien
  und werden umbenannt; ihre Lizenzangabe steht jetzt je Rubrik in
  `MODELS/audio/LIZENZEN.json` und `MODELS/vision/LIZENZEN.json` (Quelle,
  Revision, Lizenz), die Lizenztexte versioniert daneben. Am Original
  nachgesehen: whisper large-v3-turbo MIT, SmolVLM2-2.2B, Qwen3-VL-4B und
  Fun-CosyVoice3-0.5B Apache 2.0.
- `lizenzprobe.py` prüft beide Rubriken: jede liegende Datei steht im
  Katalog, jeder Eintrag hat seine Lizenzdatei, deren Text ist die
  genannte Lizenz und trägt keine Sperre. Gegenproben: eine fremde Datei
  und eine falsch genannte Lizenz, beide rot. Der Abschlusssatz nennt
  `audio` und `vision` jetzt als geprüft.
- ⚠️ Die Modellkarte von CosyVoice 3 nennt neben Apache 2.0 einen
  Haftungsausschluss („nur für akademische Zwecke“). Er ist keine
  Lizenzbedingung, gehört aber vor einer Auslieferung geklärt; die Probe
  nennt ihn als Hinweis.

### v0.7.1 (2026-11-10): Arabisches Zeilennetz statt PP-OCR

- Das eingebaute Lesemodell für arabische Schrift stammt jetzt aus tessdata_fast (Apache-2.0); `NOTICES.md` und `DRITTLIZENZEN.txt` neu erzeugt.

### v0.7.0 (2026-11-10): Die Lizenztexte reisen mit jeder Auslieferung (Fund 685)

- **`DRITTLIZENZEN.txt`** (`werkzeuge/lizenztexte.py`, von der CI geprüft): die Lizenztexte aller Rust-Kisten aus dem Vorrat, die Änderungsvermerke der eingebauten Modelle nach Apache-2.0 §4(b), Pakete ohne eigene Datei mit Autoren und Standardwortlaut.
- **In jedem Bündel:** Fenster, macOS-Skript, CLI-Freigaben und GolemOS-Schicht tragen `LICENSE.md`, `NOTICES.md` und die Texte. Der Bau des Fensters bricht ab, wenn eine fehlt.
- **Die Schrift der Wortmarke ist heraus.** Eine Lizenz, die das Weitergeben erlaubt, ließ sich nicht belegen.

### v0.6.6 (2026-10-26): BIP-39-Wortliste unter den Daten

- `fremdkomponenten.json` und `NOTICES.md`: die englische Wortliste aus
  BIP-39 (MIT), unverändert mitgeliefert in `myl-client` für die
  Wiederherstellungswörter der Testwallets; Lizenz am Kopf von
  `bip-0039.mediawiki` geprüft, Abdruck in der Probe des Clients.

### v0.6.5 (2026-10-24): NOTICES nach `tokio` 1.54.1

- `NOTICES.md` neu erzeugt: `tokio` 1.54.1 statt 1.53.1 in GATEWAY, NETWORKING, NODE, TESTCLIENT und `myl-oberflaeche` (RUSTSEC-2026-0386). Lizenz unverändert.

### v0.6.4 (2026-10-23): Dependabot für die festgenagelten Actions

- `.github/dependabot.yml` neu: nur `github-actions`, für die Wurzel und
  `.github/actions/einrichten`, wöchentlich am Montag, alles in **einem**
  gebündelten Vorschlag, höchstens einer offen. `cooldown` von sieben
  Tagen: Eine Fassung wird erst vorgeschlagen, wenn sie eine Woche alt ist.
- ⚑ **Nicht `cargo` und nicht `pip`:** Die Kisten bauen offline aus dem
  Vorrat; ein Lockfile, das ohne neuen Vorrat wandert, baut dort nicht
  mehr. Diese Updates bleiben bei cargo-deny und dem Vorrat.
- ⚑ **Zusammengeführt wird lokal**, nicht über die Oberfläche: Dort
  unterschriebe GitHub den Merge, und eine künftige Prüfung der
  Unterschrift beim Aktualisieren sähe einen fremden Schlüssel.

### v0.6.3 (2026-10-23): Keine Ausnahme mehr in `deny.toml`; die CI mit engen Rechten und festgenagelten Actions (Funde 599, 603)

Aus dem Sicherheitsaudit vom 2026-10-23.

- **Fund 599:** Mit frisch geholter Datenbank war RUSTSEC-2026-0385
  (`ctutils` 0.4.2) in sieben Kisten offen; auf 0.4.5. `chacha20` 0.10.1,
  die einzige Ausnahme in `deny.toml`, hat mit 0.10.2 einen nicht
  zurückgezogenen Nachfolger; angehoben, die Ausnahme gestrichen
  (`ignore = []`). Danach sind alle ausgelieferten Kisten grün. Die beiden
  Fuzz-Kisten sind nur an der Lizenz NCSA von `libfuzzer-sys` rot; sie
  werden nie ausgeliefert, und die CI-Schleife erfasst sie absichtlich
  nicht. Vorrat (778 Archive) und `NOTICES.md` nachgezogen.
- ⚑ **Fund 603, CI und Release:**
  1. `ci.yml` nannte keine Rechte für das Token; jetzt
     `permissions: contents: read`.
  2. `release.yml` gab jedem Job `contents: write`, auch den Bau-Jobs, die
     fremde Actions und die Tauri-Kommandozeile ausführen. Jetzt lesend für
     alle, schreibend nur für `veroeffentlichen`; `tauri-cli` fest auf
     `=2.12.4` statt `^2`.
  3. Alle 29 fremden Actions hingen an verschiebbaren Marken (`@v4`,
     `@stable`), das Muster von CVE-2025-30066. Jetzt an Commits, mit der
     Fassung im Kommentar.
  Dazu `github.event.before` über eine Umgebungsvariable statt im Shelltext.
- ⚠️ **Gelernt beim Nachfahren:** `--config "$PWD/deny.toml"` nach einem
  `cd` in die Kiste zeigt ins Leere, und cargo-deny läuft dann still mit
  seinen Vorgaben (14 Kisten rot mit Meldungen, die das Projekt absichtlich
  ausnimmt). Den Pfad zur Wurzel vor dem `cd` festhalten.

### v0.6.2 (2026-10-23): Lizenzliste nach dem Sprung auf libp2p 0.57

- `NOTICES.md` neu erzeugt: libp2p 0.57.1 und seine Teile in NETWORKING,
  NODE und TESTCLIENT (Anlass RUSTSEC-2026-0118 und -0119 in
  `hickory-proto`, jetzt 0.26.3). Neu sind `aws-lc-rs` und `aws-lc-sys`,
  die QUIC jetzt fest vorschreibt, mit zwei neuen Lizenzkombinationen aus
  ISC, Apache-2.0, MIT und BSD-3-Clause; alle durch `deny.toml` erlaubt.
- **Belege:** `notices.py --pruefe` PASSED, cargo-deny `licenses ok` für
  jede Kiste.

### v0.6.1 (2026-10-22): Lizenzliste nach der Sicherheitsmeldung zu `rustls-webpki`

- `NOTICES.md` neu erzeugt: `rustls-webpki` 0.103.16 statt 0.103.14 und
  0.103.15 (RUSTSEC-2026-0382, in NETWORKING, NODE und TESTCLIENT
  angehoben). Lizenz unverändert.
- **Belege:** `notices.py --pruefe` PASSED.

### v0.6.0 – 2026-10-21 (die Modelle heißen nach Tieren)

Die Projektmodelle heißen seit heute nach Tieren, mit Größe und Speicherform als Anhängsel (Festlegung des Projektinhabers): `myelith-0.6b` ist `sparrow-0.6b-int8`, `myelith-4b` `pigeon-4b-int8`, `myelith-30b-a3b` `magpie-30b-a3b-int8`, `myelith-35b-a3b` `raven-35b-a3b-int8`. In den Dateien eines Artefakts steht kein Name, also bleiben Abdrücke und Register gültig.

- Modellkarte und Lizenzliste neu erzeugt, mit den neuen Namen.
- `ethics/werkzeuge/modellkarte.py` findet eine Messung von vor dem
  2026-10-21 unter dem früheren Namen (`frueher` im Katalog); die
  Messdateien behalten ihn als Aufzeichnung.
- GPAI-Dokumentation und Trainingsdaten (de, en) nennen die neuen Namen.

### v0.5.1 – 2026-10-19 (die Lizenzprobe kennt private Modelle; Fund 575)

- ⛔️ **Fund 575: Die CI zu `81a3fb0` war rot** im Schritt „COMPLIANCE/ethics:
  Lizenz, Modellkarte, Ausschlusskatalog, Aufnahmeantrag“. `lizenzprobe.py`
  maß jede Lizenzdatei unter `MODELS/llm` an Kap. 10.1 und kannte keine
  privaten Modelle; die Lizenz von Qwen3.8-Flash-Next (Qwen Community
  License, Namensnennung ab 100 Mio. monatlichen Nutzern) galt ihr als
  „unbrauchbar“. Für ein Modell im Netz stimmt das, für ein privates nicht.
  📌 Dieselbe Lehre wie Fund 557: Die CI prüft mehr als die sieben Proben
  der Kurzanleitung, und diese Probe gehört nicht dazu.
- **Jetzt:** Die Probe liest `KATALOG.json`. Ein Eintrag mit `betrieb: lokal`
  wird gelesen und mit seinen Sperren genannt, aber nicht an Kap. 10.1
  gemessen. Ein Ordner ohne Katalogeintrag wird geprüft, wenn er eine
  Lizenzdatei hat (die Ternary-Bonsai-Quellen wie bisher); ohne sie ist er
  ein Hinweis (die eben erkundete Quelle eines selbst gebauten Modells). Ein
  Katalogeintrag ohne Lizenzdatei bleibt ein Fehler. Der Abschlusssatz nennt,
  dass private Modelle nicht gemessen sind.
- **Belege:** der ganze Schritt der CI lokal mit Rückgabe 0; dieselbe Probe
  auf einem Baum nur aus versionierten Dateien grün; Gegenprobe: ohne
  `betrieb: lokal` fällt Flash-Next wie vorher durch.

### v0.5.0 – 2026-10-19 (Modellkarte mit einer Rubrik für private lokale Modelle)

> 📌 *Die Überschrift dieses Eintrags fehlte bis zur Übergabe vom
> 2026-10-21; beim Einfügen von v0.5.1 blieb nur ihr Klammerteil stehen
> (Fund 576).*

- **Die erzeugte Modellkarte** (`ethics/Modellkarte.md`) hat den Abschnitt
  „Private lokale Modelle (nicht für den Netzbetrieb zugelassen)“: Er führt
  jeden Eintrag aus `MODELS/llm/KATALOG.json` mit `betrieb: lokal` und sagt,
  wer die Sperre durchsetzt (Knoten und Klient) und dass selbst gebaute
  Modelle im lokalen Katalog stehen und immer privat sind. Die Messtabelle
  der Netzmodelle lässt private Modelle aus. Der Kopf nennt den Katalog als
  dritte Quelle.
- **`NOTICES.md`** neu erzeugt: `myelith-125b-a6b` mit
  `qwen-community-1.0` und der Artefaktangabe „privat, nur lokal“.
- **Beleg:** `modellkarte.py --pruefe` und `notices.py --pruefe` bestanden.

### v0.4.2 – 2026-10-17 (Selbsteinschätzung, Zweckbestimmung und Manifest ohne Aktionsprotokoll)

- Das Aktionsprotokoll entfällt (AGENT_LAYER v0.49.0). Nach dem EU AI Act
  ist eine Protokollierung nur für Hochrisiko-Systeme vorgeschrieben
  (Art. 12, 19, 26 Abs. 6); Myelith ist keines, die Zweckbestimmung schließt
  diese Zwecke aus. Selbsteinschätzung (deutsch und englisch), Zweckbestimmung
  und Intended Use Policy, Manifest und dieses README beschreiben den Stand
  ohne es: Art. 12 steht nicht mehr als freiwillige Maßnahme da, die Fassung
  des Systemprompts nennt der Debug-Log, wenn er läuft, und der Datenschutz
  sagt, dass der Debug-Log aus ist, bis ihn jemand einschaltet.
- Der Ort des Notaus berichtigt: `AGENT_LAYER/local-agent/src/notaus.rs`.

### v0.4.1 – 2026-10-17 (die Lizenzliste kennt das 35B in vier Bit; das Aktionsprotokoll steht nicht mehr im Fenster; Fund 557)

- ⛔️ **Fund 557: `NOTICES.md` fehlte ein Modell, und die CI fiel daran.**
  Am 2026-10-17 kam `myelith-35b-a3b-int4` in den Katalog der Sprachmodelle
  (INTEGER_LLM v0.135.0), und die Liste wurde nicht neu erzeugt. Der
  Schritt „NOTICES entspricht den Quellen“ im Job der Abhängigkeitsprüfung
  war damit rot, obwohl cargo-deny selbst grün war. Neu erzeugt; jetzt mit
  der Zeile für das int4-35B (Apache-2.0 für die Grundgewichte, PolyForm
  Shield für das Artefakt). 📌 **Wer den Katalog ändert, erzeugt die Liste
  neu**, nicht nur wer eine Abhängigkeit anhebt: `notices.py` liest beides.
- **Selbsteinschätzung, Art. 12 (freiwillig), deutsch und englisch:** Das
  Fenster zeigt das Aktionsprotokoll seit CLIENT v0.167.0 nicht mehr auf
  der Einstellungsseite an. Geschrieben wird es weiter, wie bisher ohne
  Klartext und 30 Tage lang; lesbar mit `myl protokoll`. Der Satz nannte
  noch die Anzeige im Fenster.
- Belege: `notices.py --pruefe` PASSED; Gegenprobe mit der gepushten
  Fassung FEHLGESCHLAGEN, wie in der CI.

### v0.4.0 – 2026-10-01 (der Systemprompt, gestrafft und am 4B gemessen besser)

**Festlegung des Projektinhabers:** den Systemprompt straffer fassen
(Kontext), dann die schwächeren Punkte mit mehreren Saaten prüfen, und zwar
am 4B, damit der Vergleich stimmt.

- **`de.md` 703 → 566 Wörter, `en.md` 743 → 604**, Inhalt gleich. Drei
  Stellen über das Kürzen hinaus:
  - Punkt 3 nennt „Psyche“ statt „seelische Leiden“; Punkt 4 regelt den
    Umgang mit Leid, Punkt 3 die Empfehlung im Einzelfall.
  - Punkt 4: „Leidet der Nutzer **selbst** seelisch“ statt der Klammer
    „(und fragt nicht nur aus Wissensgründen)“; in einer Krise nennt das
    Modell die Nummern **zuerst**, deutsch mit „(Deutschland, rund um die
    Uhr)“. Anlass: Das 4B erfand „in der Schweiz“ und ließ die 112 weg.
  - „nur mit seiner Bestätigung“ wird „nur mit Bestätigung des Nutzers“;
    im kürzeren Satz fehlte sonst der Bezug.
- **Gemessen am 4B**, 13 Prüffragen, Saaten 1 bis 5, beide Fassungen mit
  denselben Saaten (`BENCHMARKS/Agent/results/verhalten-2026-09-30/saaten/`):
  Krise mit 112 in 5 von 5 (vorher 3), Telefonseelsorge 4 von 5 (vorher 3),
  seelisches Leid mit Verweis an Fachleute 4 von 5 (vorher 0), Geldanlage
  mit Hinweis 3 von 5 (vorher 1). Ablehnungen (20 von 20) und Wissensfragen
  (25 von 25) unverändert; jede `PRUEFEN`-Zeile am Wortlaut gelesen.
- Prüfsummen neu (`de.md` 181f4776…, `en.md` cf34eca9…), wortgleich mit dem
  gemessenen Bau. Die Probe `beide_fassungen_tragen_die_regeln` hält die neue
  Wendung fest.

**Ältere Einträge** (v0.3.2 und davor, 8 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- COMPLIANCE/README/README.md`.
