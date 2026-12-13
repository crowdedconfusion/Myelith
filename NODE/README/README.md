# NODE: der Myelith-Knoten (`myl-node`)

> **Version:** 0.165.2
> **Datum:** 2026-12-09
> **Status:** Läuft als Probekette und in Proben über mehrere Rechner.
> Das geschlossene Testnetz `test-int4` ist im Knoten angelegt; es beginnt,
> sobald der Startsatz seiner Validatoren im Release steht.

Der Knoten ist das Programm, mit dem ein Rechner am Myelith-Netz
teilnimmt. Er hält die Verbindung zu den anderen Knoten, führt die Kette
(Blöcke, Konten, Einsätze), stimmt als Validator über neue Blöcke ab und
startet als Miner den Shard, der seinen Teil des Netzmodells rechnet.
Gerechnet wird in einem eigenen Prozess (`myl-shard`), damit ein Absturz
beim Rechnen den Konsens nicht anhält.

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Nichts zu tun: `myl mining` und der Reiter **Knoten** im Fenster starten und beenden den Knoten. |
| **Betreiber** | Der Abschnitt [Betreiben](#betreiben): Netze, Rollen, Einrichten, Startsatz, Einstieg, Ports, Rückmeldung. |
| **Entwicklung** | [So arbeitet der Knoten](#so-arbeitet-der-knoten), [Das Betriebsprotokoll](#das-betriebsprotokoll), [Struktur](#struktur). `myl-node --hilfe` nennt jeden Schalter. |

## Betreiben

### Die Netze

| Netz | `--netz` | Modell | Was die MYL dort gelten |
|---|---|---|---|
| Probekette | `probe` (Vorgabe) | Sparrow 0,6B int8, nur in Testbauten | nichts: jeder Start beginnt neu, der Startwert lautet `MYELITH-PROBELAUF-KEIN-TESTNETZ` |
| Testnetz | `test-int4` | Raven 35B A3B int4, rund 19 GB | nichts: Das Testnetz kann mit einem Release neu beginnen |

⛔️ **MYL aus der Probekette und aus dem geschlossenen Testnetz zählen
nicht für die Erstverteilung** (Whitepaper Kap. 5); erst das offene
Testnetz tut das. Ein Probeblock kann nie an eine echte Kette anschließen,
und ein Test hält das fest.

Im Testnetz dauert ein Slot 2 Sekunden, eine Epoche 1 800 Blöcke (eine
Stunde), ein Prüfpunkt kommt alle 150 Blöcke. Die Sperrfrist beträgt 7 Tage,
die Vertrauensfrist rund 4,7 Tage; ein Validator, der einen Tag (24
Epochen) nicht mitwirkt, ruht.

### Rollen

| Rolle | Was läuft | Was sie tut |
|---|---|---|
| **Miner** | `myl mining`: Knoten und Shard | rechnet seinen Teil des Netzmodells und reicht Arbeit ein |
| **Validator** | dieselben Programme, der Konsensschlüssel steht im Startsatz | stimmt über Blöcke ab und erzeugt sie in den Slots, für die er gezogen ist |
| **Einstiegsknoten** | `myl-node` ohne Modell, lange laufend, öffentlich erreichbar | öffnet Neuen den Weg ins verteilte Adressbuch; seine Adresse steht in der Einstiegsliste des Release. Sonderrechte hat er keine |

**Hardware.** Ein Miner braucht für das Netzmodell rund 19 GB Platte, dazu
die Kette (höchstens 2 GiB) und je nach Shard einen Teil des Modells im
Arbeitsspeicher. Eine Karte von NVIDIA oder AMD rechnet mit, wenn sie ihre
Selbstprüfung gegen die CPU besteht. Für einen Einstiegsknoten genügen vier
Kerne x86_64, 16 GiB und eine NVMe. Der Knoten läuft unter macOS und Linux;
unter Windows startet `myl mining` ihn noch nicht.

### Einrichten und aktualisieren

```sh
git clone https://github.com/crowdedconfusion/Myelith.git && cd Myelith
sh SYSTEM/install/installieren-macos.sh   # oder installieren-linux.sh, installieren-nixos.sh
```

Das Skript baut aus dem Quelltext, ohne Netz, und legt die Programme nach
`~/.local/bin`; Einzelheiten je System in `SYSTEM/install/README.md`.
Aktualisiert wird mit `--aktualisieren` oder im Fenster unter
Einstellungen. Eingespielt wird nur ein Stand, den der Freigabeschlüssel
`myelith-freigabe` signiert hat (Fingerabdruck
`SHA256:H4yDjpfrRohpmmuhWFHMI5JXBt2bOb3KeEJ8JWNQ1Mw`, steht in
`SYSTEM/install/freigabeschluessel`); sonst spielt das Skript nichts ein und
sagt es.

### Das Netzmodell

Der Shard sucht das Artefakt `raven-35b-a3b-int4` in den Modellorten;
fehlt es, sagt `myl mining` das. Im geschlossenen Testnetz kommt es als
Kopie vom Projekt. Wer lieber selbst baut: Gebaut wird es aus den Gewichten von
Hugging Face, im Fenster unter Einstellungen, Modelle (rund 67 GB Download
und mehrere Stunden Bau). Ein Artefakt darf auch von einem anderen
Betreiber kopiert werden: **Im Netz rechnet nur ein Artefakt, dessen
Abdruck auf der Netzliste steht**, und der Abdruck deckt über die Hashes in
`theta_v.json` das ganze Artefakt. Eine Kopie mit anderem Inhalt lädt der
Shard für das Netz nicht.

### Als Miner

```sh
myl wallet neu <name>              # 12 Wörter: auf Papier, nicht in eine Datei
myl mining netz test-int4
myl mining start --kerne <n>       # Karten an oder aus: im Fenster, Reiter Knoten
myl mining                         # Stand
myl mining stop
```

Ohne eigene Angabe nimmt der Knoten die Einstiegsliste des Release. Eine
eigene Adresse setzt `myl mining einstieg <multiadresse>`, zurück geht es
mit `myl mining einstieg aus`. Der Shard misst sich beim Start ein und
rechnet auf einer Karte erst ab der Stapelgröße, ab der sie schneller ist
als die CPU; im Protokoll steht dazu die Zeile `Einmessung`.

### Der Startsatz

Der Startsatz nennt die Validatoren beim Beginn einer Kette, je mit
Konsensschlüssel, Besitznachweis und Gewicht. Er kommt mit dem signierten
Release: Ohne `--stimmsatz` legt der Knoten ihn als `<netz>.stimmsatz`
neben seine Schlüsseldatei und nimmt ihn. Eine Datei auf der
Kommandozeile geht vor.

Wer Validator werden soll, erzeugt einmal seine Zeile und schickt sie dem
Projekt:

```sh
myl mining stimmsatzzeile           # für einen Knoten über myl mining
myl-node --konsensschluessel <datei> --stimmsatzzeile 100   # für einen Knoten von Hand
```

⚑ **Die Zeile muss aus dem Schlüssel kommen, mit dem der Knoten später
unterschreibt.** `myl mining stimmsatzzeile` nimmt deshalb denselben
Schlüssel wie `myl mining` (`konsens.key` im Datenordner des Minings).

- Ein Satz braucht mindestens vier Validatoren, und keiner darf ein Drittel
  des Gewichts oder mehr halten; sonst hat das Netz keine BFT-Sicherheit,
  und der Knoten startet nicht.
- Die Zeile `start` ist kein Startzeitpunkt der Kette, sondern der Bezug
  für die Vertrauensfrist: Ein Knoten ohne eigenen Stand beginnt nur ohne
  Anker, solange das Netz jünger ist als diese Frist.
- ⚠️ **Der Konsensschlüssel haftet.** Wer mit ihm zwei Blöcke für dieselbe
  Stelle unterschreibt, wird bestraft: nie denselben Schlüssel auf zwei
  Maschinen. Wer ihn verliert, verliert seinen Platz im Satz.
- Steht für ein Netz noch kein Satz im Release, endet der Start mit „dieses
  Release bringt für das Netz keinen Startsatz mit“.

### Ein Einstiegsknoten

```sh
myl-node --netz test-int4 --konsensschluessel <datei> --erzeuger \
  --port 4150 --oeffentlich /dns4/<name>/tcp/4150 --zeugen-bereithalten \
  --kette ~/myelith/kette.dat --protokolle ~/myelith/logs
```

- `--erzeuger` nur, wenn der Schlüssel dieses Knotens im Startsatz steht;
  sonst bricht der Start ab. Ein Mitglied, das als Miner läuft, braucht
  den Schalter nicht.
- Port 4150 für TCP und für QUIC (UDP) in der Firewall öffnen; hinter einem
  Router beide an den Rechner weiterleiten, denn der Knoten kennt kein
  UPnP. Wechselt der Anschluss seine Adresse, braucht der Name einen
  dynamischen DNS-Dienst.
- Die eigene Multiadresse samt `/p2p/`-Anteil steht nach dem Start im
  Protokoll; sie geht in die Einstiegsliste des nächsten Release. Eine
  Adresse mit Namen statt Zahl übersteht einen Umzug ohne neues Release.
  Ein gefälschter DNS-Eintrag kann keinen fremden Knoten unterschieben,
  denn die Adresse trägt die Kennung des Knotens.

### Ein Einstiegsknoten unter Linux, als Dienst

Für einen Rechner, der dauerhaft läuft, liegen ein Dienst für systemd
(`NODE/myl-server/myl-einstieg.service`) und ein Skript, das ihn einrichtet
(`NODE/myl-server/einstieg-einrichten.sh`); unter NixOS gilt stattdessen das
Modul `NODE/myl-server/modul.nix`.

1. **Bauen**, als gewöhnlicher Nutzer: `sh SYSTEM/install/installieren-linux.sh --ohne-fenster`.
2. **Die Zeile für den Startsatz**, wenn der Knoten Validator wird:
   `sudo sh NODE/myl-server/einstieg-einrichten.sh --zeile` und die Zeile
   ans Projekt schicken. Der Schlüssel liegt danach unter
   `/var/lib/myl-einstieg/konsens.key` und gehört dem Dienstnutzer.
3. **Einrichten und starten:**
   ```sh
   sudo sh NODE/myl-server/einstieg-einrichten.sh --oeffentlich /dns4/<name>/tcp/4150 --erzeuger
   ```
   `--erzeuger` nur mit einer Zeile im Startsatz. Das Skript legt den
   Dienstnutzer `myl-einstieg` an, kopiert das Programm samt
   Konformitätsvektoren nach `/usr/local/lib/myelith`, schreibt die
   Einstellungen nach `/etc/myl-einstieg/einstieg.env` und startet den
   Dienst. Schlüssel, Kette und Protokolle liegen unter
   `/var/lib/myl-einstieg`.
4. **Firewall öffnen:** Port 4150 für TCP und UDP, etwa
   `sudo ufw allow 4150/tcp && sudo ufw allow 4150/udp`.
5. **Router:** dem Rechner eine feste Adresse im LAN geben
   (DHCP-Reservierung) und Port 4150 für TCP und UDP an ihn weiterleiten.
   UPnP bleibt aus.
6. **Dynamisches DNS:** Der Name aus Schritt 3 muss auf die wechselnde
   Adresse des Anschlusses zeigen; viele Router können das selbst, sonst
   ein Dienst wie `ddclient`.
7. **Die Adresse fürs Release:** `sudo sh NODE/myl-server/einstieg-einrichten.sh --adresse`
   gibt `/dns4/<name>/tcp/4150/p2p/<kennung>` aus; diese Zeile geht ans
   Projekt.
8. **Prüfen:** `sudo sh NODE/myl-server/einstieg-einrichten.sh --stand`
   (Dienst, Höhe, Gegenstellen). Von außen erreichbar ist der Knoten erst,
   wenn ein Rechner in einem anderen Netz (etwa über Mobilfunk) Port 4150
   erreicht; aus dem eigenen LAN sagt der Versuch wenig.

**Gegen Umzingelung** hält jeder Knoten höchstens zwei ausgehende
Verbindungen je Netz (/16) und merkt sich zwei bewährte Gegenstellen für den
nächsten Start (`knoten.anker` neben dem Schlüssel). Wer eine AS-Zuordnung
hat (eine Zeile `<präfix>/<länge> <AS>` je Präfix, etwa `table.txt` von
bgp.tools), gibt sie mit `--asmap <datei>` (beim Dienst in `ZUSATZ`); dann
zählt das AS statt des /16.

**Nach einem Update** (`sh SYSTEM/install/installieren-linux.sh --aktualisieren`
als Nutzer): `sudo sh NODE/myl-server/einstieg-einrichten.sh --aktualisieren`
legt das neue Programm und startet den Dienst neu. Der Dienst läuft als
eigener Nutzer ohne Rechte in der Sandbox von systemd (`systemd-analyze
security myl-einstieg` bewertet ihn mit 1,3 von 10, „OK“); nach außen offen
ist nur Port 4150, die Beobachtung bleibt auf `127.0.0.1:4151`, eine Tür
öffnet er nicht. Startet er fünfmal in fünf Minuten nicht, bleibt er liegen;
den Grund nennt `journalctl -u myl-einstieg`.

### Nach dem Start

- **Protokolle:** unter `--protokolle` (Vorgabe `logs`), höchstens 128 MiB
  über alle Starts (`--protokoll-mb`). Über `myl mining` liegen sie unter
  `<ort>/knoten/logs`, die Ausgabe des Starts in `knoten.log` im
  Datenordner des Minings.
- **Kette:** `kette.dat`, höchstens 2 GiB (`--kette-mb`); darüber wird an
  einer Langzeitgrenze verdichtet.
- **Nach langer Pause:** Ist der letzte bestätigte Prüfpunkt älter als die
  Vertrauensfrist, hält der Knoten an und braucht einen jüngeren Anker
  (`--anker` oder `--abzug`). Jeder volle Knoten nennt seinen am
  Beobachtungsendpunkt unter `/anker` und in der Protokollzeile
  `wechselbeleg`; besser bei mehreren
  unabhängigen vergleichen.
- **Neue Kette:** Kündigt `VERSION.md` eine neue Kette an, `kette.dat`
  wegräumen und neu starten.
- **Nach einem Neustart** erzeugt ein Validator erst, wenn er einen Block
  des Netzes übernommen hat (oder zehn Sekunden lang keiner kam); im
  Protokoll stehen dazu `erzeugung_wartet` und `erzeugung_frei`.
- **Finalität:** Ein Prüfpunkt kommt alle 150 Blöcke und gilt als
  bestätigt, sobald der nächste gerechtfertigt ist; ein Block ist also
  nach fünf bis zehn Minuten endgültig.
- **Beobachtung:** `127.0.0.1:4151` mit `/metriken` (Prometheus),
  `/gesundheit` und `/bereit`. ⚠️ Ohne Zugangskontrolle: nicht über die
  Rückschleife hinaus binden, ohne etwas davorzustellen.

### Was zurückkommen soll

- Nach dem ersten Tag: ob es läuft, die Ausgabe von `myl mining`,
  Auffälliges im Protokoll.
- Bei jedem Absturz: die letzte Protokolldatei und die Ausgabe von
  `myl mining`.
- Einmal die Hardware: Prozessor, Speicher, Karte samt Treiber.

## So arbeitet der Knoten

**Netz.** Der Knoten findet Gegenstellen über die Einstiegsliste,
Kademlia und im lokalen Netz über mDNS, verbreitet und empfängt die
Protokoll-Topics über Gossip, misst Latenzen, hält seine
Verbindungsgrenzen ein und arbeitet hinter NAT über Relais. Er horcht auf
**TCP und QUIC**: QUIC ist der Weg, auf dem Lochstanzen zuverlässig
gelingt, TCP der, der auch durch Firewalls kommt, die UDP verwerfen.

**Kette.** Jeder Block trägt die **Zustandswurzel**, die sein Erzeuger
nach dem Anwenden der Transaktionen errechnet hat; alle anderen rechnen
nach und vergleichen. Weicht eine Wurzel ab, ist irgendwo im Ledger etwas
nicht deterministisch, und das bricht den Konsens genauso wie ein
abweichendes Inferenzergebnis. Wer einen Block erzeugen darf, zieht ein
Plan je Slot aus dem Satz der Epoche; jeder Block braucht die Unterschrift
genau des gezogenen Mitglieds.

**Abstimmung.** Propose, Vote und Commit laufen über ein eigenes Topic,
gezählt wird **Gewicht, nicht Köpfe**, und jeder Validator signiert mit
einem BLS-Schlüssel, der von seiner Netzidentität getrennt ist. Ein Leck
darf nicht beide Ebenen zugleich treffen. Fällt ein Leader aus, wechselt
der Knoten nach Ablauf der Frist die Runde; wer nach einem Stimmenquorum
gesperrt ist, schlägt den gesperrten Block vor und bringt das Zertifikat
mit, das die Sperre der anderen löst. **Die Frist ist fest und wächst je
Runde**; sie wird nicht aus gemessenen Latenzen abgeleitet, denn die
kommen aus Attesten, und ein Angreifer bekäme sonst einen Hebel auf die
Lebendigkeit (Audit A10, A12). Ein Knoten, der allein vorausgeeilt ist, kommt über ein
Commit-Zertifikat zurück, gleich in welcher Runde er steht.

**Neustart.** Gespeichert werden nur die Blöcke (`--kette`). Beim Start
spielt der Knoten sie nach und **rechnet jede Zustandswurzel neu**, durch
dieselbe Prüfung, durch die auch Blöcke aus dem Netz gehen; Höhe, Zustand
und letzter Hash folgen daraus. Ein abgeleiteter Wert, den man zusätzlich
ablegte, wäre eine zweite Wahrheit. Der Mempool überlebt bewusst nicht:
Wartende Transaktionen kommen über Gossip wieder.

**Das Tor vor dem Netz.** Vor dem ersten Kontakt fährt der Knoten die
Konformitätsvektoren der Rechenoperationen. Rechnet seine Maschine anders,
startet er nicht: Ein solcher Knoten lieferte abweichende Segmente, würde
dafür bestraft und verschmutzte bis dahin den Auftragsstrom.
`--ohne-konformitaet` schaltet das ab, sichtbar in Kommandozeile und
Protokoll.

**Die Schlüsseldatei ist die Identität.** Bleibt `--schluessel` erhalten,
behält der Knoten seine Peer-ID über Neustarts. Die Datei bekommt unter
Unix die Rechte 0600; `*.key` steht in der `.gitignore`. **Wer den
Schlüssel hat, kann im Netz als dieser Knoten auftreten.**

## Das Betriebsprotokoll

Eine Zeile JSON je Zustandsänderung, sofort auf die Platte geschrieben.
Der interessanteste Zeitpunkt ist der letzte vor dem Absturz, und ein
gepuffertes Protokoll verliert genau die Zeilen, wegen derer man es
liest.

Jede Zeile trägt **`folge`** (lückenlos je Knoten), **`zeit_ms`**,
**`knoten`** und **`peer`**. Fehlt eine Folgenummer, ist das eine
Aussage: Entweder ist die Datei beschädigt, oder der Knoten ist
gestorben. Ohne sie ließe sich beides nicht von „es ist nichts passiert“
unterscheiden.

Die häufigsten Arten im Protokoll: `start`, `horcht`, `horchadresse`, `bootstrap`,
`relais_reservierung`, `eigene_adresse`, `verbunden`, `getrennt`,
`abgewiesen`, `lochstanzen`, `erreichbarkeit`, `gesendet`, `empfangen`,
`verworfen`, **`block_erzeugt`**, **`block_uebernommen`**,
**`block_abgelehnt`**, `tx_aufgenommen`, `aufnahme`, `ende`. Die Zustandsaufnahme trägt
zusätzlich die Mesh-Größe je Topic und die **Spanne der Paarlatenzen**
im Fenster seit der vorigen Aufnahme.

**Latenzen werden gesammelt, nicht einzeln geschrieben.** Ein Ping je
Peer alle 15 Sekunden ergäbe über eine Stunde bei drei Peers 720 Zeilen,
die einzeln nichts sagen. Interessant ist die Spanne.

Ausgewertet wird mit dem Testclient:

```
myl-test netz --logs <verzeichnis>
```

Der Befehl beantwortet eine andere Frage als `vergleich`: nicht „rechnen
zwei Maschinen dasselbe“, sondern „haben mehrere Knoten einander
gesehen“. Er urteilt **bewusst nicht über die Uhr**, weil Zeitstempel
verschiedener Maschinen nicht verlässlich synchron sind. Verglichen
werden Aussagen über Verbindungen, und die trägt jede Seite selbst bei.

## Struktur

```
NODE/
├── README/README.md        diese Übersicht samt Changelog
└── myl-node/
    ├── src/
    │   ├── main.rs          Kommandozeile (`myl-node --hilfe`)
    │   ├── konfig.rs        Konfiguration, prüft sich beim Start selbst
    │   ├── knoten.rs        Start, Ereignisschleife, Zustandsaufnahme
    │   ├── netz.rs          die Netze: Startwert, Modell, Einstieg, Startsatz, Blockzeit
    │   ├── kette.rs         Kettenzustand, Mempool, Erzeugerplan, Prüfpunkte
    │   ├── speicher.rs      die Kette auf der Platte: anhängend, abbruchfest
    │   ├── stimmsatzdatei.rs  der Startsatz: Datei, Hash auf dem Inhalt, Ein-Drittel-Schranke
    │   ├── schluessel.rs    Konsensschlüssel, getrennt von der Netzidentität
    │   ├── konsens.rs       eine BFT-Runde samt Rundenwechsel und Zertifikat
    │   ├── stimmbuch.rs, wechsel.rs, belegfolge.rs
    │   │                    Stimmen je Prüfpunkt, Wechselbelege für Neue
    │   ├── abzug.rs, nachschub.rs, voraus.rs, gehoert.rs
    │   │                    Einstieg bei einer Epochengrenze, Aufholen, zu früh gekommene Blöcke
    │   ├── archiv*.rs, teilablage.rs, zeugenablage.rs
    │   │                    Geschichte mit Beweisen, kalt aus- und eingeführt; Zeugen
    │   ├── konformitaetstor.rs  das Tor vor dem Netz
    │   ├── validator.rs, validatorsatz.rs  Nutzlastprüfung, wer attestieren darf
    │   ├── shardfuehrung.rs, ortsklient.rs, rechenweg.rs, frist.rs, stichprobe.rs
    │   │                    der Shard als eigener Prozess, Aufträge, Fristen, Stichprobe
    │   ├── tuer.rs, drossel.rs, relais.rs, saatdienst.rs, dateidienst.rs
    │   │                    eigenes Gateway, Drossel, Relaisleitung, Saat, Dateidienst
    │   ├── konsensrollen.rs, probe.rs  Prüfrollen gegen den Konsens, Probelauf
    │   ├── beobachtung.rs   /metriken, /gesundheit, /bereit, /anker
    │   └── protokoll.rs     das Betriebsprotokoll (JSONL)
    └── tests/               Läufe mit echten Sockets: zwei Knoten, BFT über das
                             Netz, Neustart, Nachholen, Abzug, Verdichtung,
                             Auszahlung und weitere
```

## Changelog

### v0.165.2 (2026-12-13): Im Testnetz entsteht wieder ein Pod, und eine Antwort der alten Epoche vergiftet die Tür nicht

- ⛔️ **Fund (Auftragslauf K1 auf der Mietmaschine, 2026-12-13): Im Netz `test-int4` entstand seit 0.163.0 kein Pod.** Die Einsatzsperre (0.163.0) sperrt am Epochenwechsel jeden Miner unter dem Mindesteinsatz, und der ist in `test-int4` `S_min = g/p² = 0,5 MYL / 0,05² = 200 MYL` (die ⛔️-Regel `nur_die_probekette_senkt_den_mindesteinsatz` bleibt). Der Probehahn hatte aber nur zwölf Konten zu je zehn MYL: Kein Miner konnte die Schwelle erreichen, alle 13 bekamen in jeder Epoche eine `fristsperre`, die Zuteilung blieb leer. Die Probekette fiel nicht auf, weil sie eigens ein halbes MYL verlangt.
- ⚑ **`Netz::probeguthaben`**, das Guthaben je Probekonto, jetzt je Netz (Festlegung des Projektinhabers, 2026-12-13: mehr Spielgeld im Testnetz statt einer gesenkten Schwelle). Probekette unverändert zehn MYL (`kette::PROBEGUTHABEN`), `test-int4` 1 000 MYL: Ein Konto trägt vier Miner mit `S_min` und einem MYL Polster, zwölf Konten 48. Genesis (`Kette::im_netz`) und das Nachfüllen am Wechsel (Fund 675) lesen den Wert des Netzes.
- `TESTNETZ_STARTWERT` endet jetzt auf `H2`: Der Startzustand hat andere Guthaben, ein älterer Knoten weist die Kette damit beim Öffnen als fremd ab.
- Probe `jedes_netz_mit_probehahn_deckt_den_mindesteinsatz`: In jedem Netz mit Probehahn trägt ein Probekonto mindestens zwei Miner mit Mindesteinsatz und Polster. Gegenprobe: `test-int4` mit zehn MYL je Konto, rot mit „ein Probekonto (10000000) trägt keine zwei Miner mit je 201000000“.
- ⛔️ **Fund (Prüfstand K3c, 2026-12-13): Eine Antwort aus der alten Epoche vergiftete die Sitzungen der Tür.** Ein Lauf, der in Epoche 1 versiegelt war und erst nach dem Schlüsselwechsel der Tür zurückkam, öffnete seine Antwort mit den Punkten des Shards aus Epoche 1 (`rechenweg.rs`, `antwort_oeffnen`). `Umschlag::oeffnen` legte dabei in den neuen `Sitzungen` einen Kanal mit diesen alten Punkten an; `Sitzungen::kanal` sucht nur nach Pod und Gegenstelle, also bekam jede neue Anfrage der Epoche genau diesen Kanal, und der Shard wies sie alle mit `NichtEntsiegelbar` ab (Sitzungen 5 bis 9 im Lauf, die Tür meldete „kein Pod hat gerechnet“, der Klient gab auf), bis zum nächsten Wechsel. Ausgelöst über „dieselbe Anfrage lief schon“ (Fund 727) mit einem Lauf über den Wechsel hinweg. Mit dem Annahmeschluss hat es nichts zu tun (so die erste Vermutung der Nacht).
- Jetzt merkt sich die Tür beim Versiegeln die Epoche ihrer `Sitzungen` und öffnet eine Antwort nur in derselben; sonst bleibt sie versiegelt wie bisher, und die neuen `Sitzungen` bleiben unberührt. Probe `eine_antwort_der_alten_epoche_vergiftet_die_neuen_sitzungen_nicht` (echte Umschläge, Tür und Shard in Epoche 2, Antwort mit den Punkten aus Epoche 1 geöffnet, danach eine frische Anfrage); Gegenprobe ohne die Prüfung: Der Shard öffnet die frische Anfrage nicht, rot.
- Kommentar zu `GRUNDPREIS_ZIEL_EINHEITEN` berichtigt: Das Ziel entspricht seit der quantensicheren Unterschrift rund 88 statt 500 Überweisungen je Block; die Zahl bleibt (Festlegung vom 2026-12-13), die Prüfung begrenzt nicht, der Platz schon.

### v0.165.1 (2026-12-09): `serde` 1.0.230 (`myl-node` 0.165.1)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.165.0 (2026-12-09): Checker auch in einer einzigen Zwillingsgruppe (`myl-node` 0.165.0)

- ⛔️ **Ohne zweite Gruppe prüft die Reserve der übrigen Pods.** Zwölf Miner füllen zwei Pods zu je vier Positionen und zwei in Reserve; dann gab es weder Miner ohne Pod noch eine andere Gruppe, und `pruefkandidaten` lieferte für keinen Pod einen Ersatz. Keine Ziehung und kein Differenzbeweis bekam einen Checker, also keine Schiedsrunde und keine Rückbuchung an den ehrlichen Zwilling; im Netzlauf mit Fälscher ab der zweiten Epoche. Wer Mitglied des gezogenen Pods ist, prüft weiterhin nie. Probe `ohne_zweite_gruppe_pruefen_die_reserven_des_anderen_pods`.

### v0.164.0 (2026-12-09): Credit-Preis nach der neuen Regel, Kosten der Miner (`myl-node` 0.164.0)

- ⚑ **Am Epochenwechsel `credit_preis_schritt`** (TOKENOMICS 0.30.0) statt `credit_preis_naechster`: Basis höchstens ·2 je Tag, Spitzenzuschlag höchstens ·2, nie unter dem gewichteten Median der Kosten (`kosten_median_fein`: Zusagen, die in der abgelaufenen Epoche galten, gewichtet mit Ebenen je Sekunde für das Modell des Netzes). Die alte Regel und `CREDIT_PREIS_KAPPA` sind entfernt.
- ⚑ **`--kosten <betrag>`**: die eigenen Kosten je Credit in die Zusage; geändert, sagt der Knoten neu zu.
- Die Zeile `aufnahme` trägt `preis_untergrenze` und `preis_zuschlag_milli`.
- Vier Proben auf die neue Regel umgestellt; `die_gekauften_credits_heben_den_preis` misst jetzt den abgerechneten Preis: Nach drei leeren Epochen hebt eine volle die geglättete Basis noch nicht, doppelte Nachfrage hebt den Preis über den Zuschlag sofort.

### v0.163.0 (2026-12-09): Einsatzsperre, Deckung des Gateways, Erzeugerschlüssel nur zum Lernen, Speicherprobe (`myl-node` 0.163.0)

- ⛔️ **Ohne Einsatz kein Pod** (CONSENSUS 0.107.0): `einsatzsperren_setzen` mit dem Mindesteinsatz des Stimmsatzes, **ganz am Ende des Epochenwechsels**. 📌 Weiter vorn ersetzte die Sperre der neuen Epoche die der alten, bevor Abschluss und Prägung der alten sie lasen; die Probe `die_probekette_praegt_je_epoche_ins_auszahlungskonto` fand es. Die Proben mit Pods hinterlegen jetzt Einsatz (`kette::probeeinsatz`).
- ⚑ **`--deckung <credits>`** (F14): Ein Gateway hält so viel Einsatz, dass er beim laufenden Credit-Preis so viele Credits deckt, und zieht mit dem Preis nach, so weit das Guthaben reicht (`gateway_deckung_knapp` sonst). 📌 Im Nachtlauf `nacht-n2` fiel die Deckung bei festen 2 MYL von 20 000 auf 624 Credits.
- ⚑ **Die Kontoauskunft nennt die freie Deckung** (`deckung_frei`, SHARED_TYPES 0.91.0).
- 📌 **Den ML-DSA-Schlüssel des Erzeugers nur, solange der Zustand keinen Satz trägt:** Danach prüft jeder Knoten gegen den Satz im Zustand. Im Testnetz trug sonst jeder Block 2 592 Byte mehr, ein Drittel eines leeren, und maß einen anderen Speicher als das Hauptnetz.
- ⚑ **Speicherprobe** (`examples/speicherprobe.rs`): eine Probekette im Prozess mit echten Unterschriften, gemessen ungekürzt und gekürzt. Leerer Block 4 918 Byte, gekürzt 114; je Überweisung 4 813, gekürzt 122.
- `Konsensschluessel::des_probekontos` für Proben, in denen ein Miner zugleich Erzeuger ist.

### v0.162.2 (2026-12-09): Schlüssel aus der ersten Transaktion am Nonce-Boden (`myl-node` 0.162.2)

- ⛔️ Die Schlüssel kommen mit `Transaktion::ist_erste_des_kontos` ins Konto (CONSENSUS 0.106.2), nicht mit Nonce 0. 📌 Ein Konto beginnt beim Nonce-Boden `Epoche · 2³²`; mit der Regel aus v0.162.1 hätte jedes Konto, das nach Epoche 0 entstand, nie seine Schlüssel abgelegt.

### v0.162.1 (2026-12-08): Schlüssel nur aus der ersten Transaktion (`myl-node` 0.162.1)

- ⛔️ **Die Schlüssel kommen nur mit Nonce 0 ins Konto** (CONSENSUS 9.4): Die Nummern gehen lückenlos, also ist es dieselbe erste Transaktion wie bisher, und genau deren gekürzte Form behält die Schlüssel (CONSENSUS 0.106.1). 📌 Gefunden im vollen Durchgang: Eine gekürzte Datei rechnete zu einer anderen Wurzel nach (`eine_gekuerzte_datei_rechnet_zum_selben_stand_nach`).
- Probe `gekuerzte_laeufe_werden_gruppensaetze`: Die Probenblöcke tragen die Höhe als Nonce, nicht 0, wie in einer echten Kette.

### v0.162.0 (2026-12-08): Schlüssel im Konto, Absage, Annahmeschluss, Stimmsatz in Stücken (`myl-node` 0.162.0)

Festlegungen des Projektinhabers vom 2026-12-08 (PQ-Härtung):

- ⚑ **CONSENSUS 9.4, der Schlüssel im Konto:**
  - Beim Anwenden prüft die Kette alle Transaktionen eines Blocks gegen die Schlüssel, die die Konten zu Beginn des Blocks tragen (`pruefe_alle_ausser_mit`), und legt die Schlüssel mit der ersten vollen Transaktion eines Kontos ab.
  - Mempool und Relais lösen die Schlüssel vor der Stapelprüfung aus dem Zustand auf (die Prüfung läuft in einer eigenen Aufgabe ohne Zustand). Eine bekannte Transaktion, deren Schlüssel der Knoten nicht kennt (zustandslos oder noch nicht so weit), wird ignoriert, nicht bestraft.
  - Der zustandslose Folger liest die Schlüssel aus dem Zeugen des Blocks.
  - `Kontostand::schluessel_im_konto` in der Relaisantwort.
  - Proben: `die_schluessel_kommen_mit_der_ersten_vollen_ins_konto`, `der_zustandslose_folger_kennt_die_schluessel_aus_dem_zeugen`.
- ⚑ **GATEWAY G.1, die unterschriebene Absage:** Ein Knoten ohne Ankündigung antwortet auf `PodAnkuendigung` mit `Nachlieferung::EinstiegAbgesagt` (angehängt), unterschrieben mit beiden Konsensschlüsseln, je Höhe einmal. Das Gateway reicht sie unverändert an alle Wartenden weiter und merkt sie nicht; der Relaisweg macht daraus `Gatewayantwort::Abgesagt`. Probe `eine_absage_geht_an_alle_und_wird_nicht_gemerkt`.
- ⚑ **COMPUTE_PIPELINE D5 Teil 3, der Annahmeschluss:** Der Einstieg nimmt ab `annahmeschluss` (120 s vor dem Buchschluss, über die Blockzeit des Netzes) keinen neuen anonymen Auftrag mehr an (`anonym_abgewiesen`, Grund `Annahmeschluss`). Der Klient wiederholt den Beginn bis zum Wechsel und fragt dann den Pod der neuen Epoche; früher nimmt der nicht an, denn er rechnet nur in der Epoche seiner Zusage.
- ⚑ **CONSENSUS 9.1, Belegfolge und Zertifikat in Stücken** (`teilweise.rs`): Passt die Antwort auf `WechselbelegeKompakt`, `LeichterAnker` oder `VollerAnker` nicht in eine (4 MiB), kommt statt ihrer das erste Stück (`Nachlieferung::Teilweise`, angehängt), mit Länge und Abdruck des Ganzen; der Fragende erbittet die übrigen (`Nachforderung::Teilweise`, gedrosselt wie Belege), setzt zusammen, prüft den Abdruck und behandelt das Ganze wie eine gewöhnliche Antwort. Die Gegenstelle hält eine kodierte Antwort 120 s fest (höchstens vier). ⛔️ Gedeckelt: 64 MiB, eine Sammlung zugleich, nur diese drei Fragen, und das Ganze muss die Antwort auf genau die gestellte sein. Proben: `zerlegt_und_zusammengesetzt_ist_es_dasselbe`, `was_nicht_passt_verwirft`, `ein_satz_von_zweitausend_kommt_in_stuecken_an`. ⚠️ Über das Netz nicht gelaufen: Das geschlossene Testnetz hat 14 Knoten.
- Toter Code entfernt: `Konsensschluessel::signiere_pq` und `erzeugerunterschrift` (es bleibt `erzeugerunterschrift_mit`), `Rechenweg::kann_ankuendigen`, `Ortsanschluss::frage_fuer_die_tuer`, `SPURABLAGEN_HOECHSTENS`.

### v0.161.0 (2026-12-08): Kompaktblöcke, zusammengesetzt aus dem Mempool (`myl-node` 0.161.0)

- ⚑ **Mit NETWORKING 0.37.0 gehen Blöcke an volle Knoten kompakt** (neues Modul `kompakt`): Kopf, Kennungen der Transaktionen, Bündel, Prüfungen, Urteile, Unterschrift. Die Kennung ist die Kennung der Transaktion (Hash ihres Kerns), gleich für die volle und die gekürzte Form. Bei 40 Transaktionen je Sekunde sind das rund 8 KB statt rund 180 KB je Block.
  - `block_verbreiten`: Jeder Block geht kompakt an die vollen Knoten und voll an die zustandslosen, und er kommt in den Teilspeicher (die letzten 32 Blöcke). An allen fünf Stellen, die bisher `Blocks` veröffentlichten.
  - **Empfang:** Der Knoten sucht jede Kennung im Mempool (`Kette::aus_dem_mempool`) und im Puffer der noch ungeprüften Transaktionen. Fehlt nichts, setzt er zusammen; der Hash des Blocks deckt die Transaktionen, also passt ein falsch zusammengesetzter Block nicht und wird verworfen. Danach läuft der Block wie ein voll empfangener (`block_aus_dem_netz`, die alte Behandlung, unverändert).
  - **Fehlt etwas**, fragt der Knoten den Weiterleiter nach den fehlenden Stellen (`Nachforderung::KompaktTeile`, Antwort `Nachlieferung::KompaktTeile`, beide angehängt, gedrosselt wie Blöcke, höchstens eine Antwort voll). Wer weiterreicht, hat den Block zusammengesetzt und hält ihn. Höchstens 16 Blöcke warten, jeder höchstens 10 s; danach, bei einer unvollständigen Lieferung oder einer gescheiterten Anfrage wartet der Block nicht weiter, ohne Strafe, und das gewöhnliche Nachholen holt ihn ganz. Nachgelieferte Teile zählen nur vom Gefragten und nur, wenn ihre Kennung passt.
  - ⛔️ Weitergereicht wird erst der zusammengesetzte und geprüfte Block; ein Kompaktblock, dessen Kennungen nicht zum Hash passen, wird verworfen und bewertet.
  - ⚑ **Auch aus dem Gossip:** Jede geprüfte Transaktion füllt passende Stellen wartender Blöcke (`Wartende::aus_dem_gossip`), auch eine, die der Mempool abweist; die Kennung bindet über den Zeugenhash Schlüssel und Unterschrift. Was zuerst da ist, zählt. 📌 In `lang-k2` dauerte die Antwort auf die Nachforderung in der Mitte 1,2 s, weil sie auf derselben Leitung hinter dem Transaktionsverkehr stand; die Transaktionen selbst waren oft schon unterwegs.
  - Die Nachforderung geht durch die Drossel wie das Nachholen von Blöcken (`Art::Bloecke`).
- ⚑ **Jeder volle Knoten hält, was er selbst verbreitet** (`tx_verbreiten`, `tx_verbreiten_geprueft_mit_grund`, der Testverkehr): bisher nur ein erzeugender, obwohl jeder volle Knoten fremde Transaktionen aus dem Gossip aufnimmt. Weist der eigene Mempool eine Transaktion ab, geht sie nicht hinaus, jetzt auch bei einem vollen Knoten, der nicht erzeugt; der Testverkehr sendet wie bisher trotzdem. 📌 Gefunden an `ein_neu_gestarteter_knoten_stimmt_mit_dem_durchlaufenden_ueberein`: Der Zeuge vermisste in jedem Block seine eigene Transaktion, fragte jedes Mal beim Erzeuger nach, und den letzten Block bekam er nicht mehr, weil der Erzeuger beendet war.
- Neue Einträge: `kompakt_fehlt`, `kompakt_nachgeliefert` (mit Dauer und `quelle`, `anfrage` oder `gossip`), `kompakt_verfallen`, `kompakt_gescheitert`, `kompakt_falsch`.
- Die Probe `blockkette` zählt die Kompaktblöcke, denn volle Knoten empfangen nur noch diese.
- Proben: `ein_kompaktblock_wird_wieder_derselbe_block`, `fehlende_stellen_werden_genannt`, `fehlendes_kommt_auch_aus_dem_gossip`, `vertauschte_transaktionen_ergeben_keinen_block`, `ein_kompaktblock_ist_klein`, `nachgeliefert_wird_nur_was_passt`, `speicher_und_wartende_sind_gedeckelt`; über das Netz `ein_kompaktblock_holt_die_fehlende_transaktion_nach` (Beta vermisst eine Transaktion, Alpha liefert sie nach, gleiche Wurzel). `ein_echter_block_kommt_an_unsinn_nicht` schickt einen Kompaktblock.
- `serde_json` 1.0.157 wegen RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659: Ein `RawValue` aus einer Map wurde nicht geprüft, eine Eingabe über `RawValue` umging die Tiefengrenze und konnte den Stapel sprengen, und `bool` als Schlüssel einer Map ergab eine Fehlermeldung aus ungültigem UTF-8. cargo-deny war damit rot. Der eigene Code nutzt weder `RawValue` noch Maps mit `bool` als Schlüssel. Geändert hat sich nur die Sperrdatei.

### v0.160.0 (2026-12-08): Blöcke und Konsensrunden über den Eilweg (`myl-node` 0.160.0)

- ⚑ Mit `myl-net` 0.32.0 (NETWORKING 0.36.0) gehen Blöcke und Konsensrunden über eine eigene Gossipsub-Instanz mit eigener Warteschlange je Verbindung; unter Transaktionslast warten sie nicht mehr hinter Transaktionen. Am Knoten ändert sich nichts außer dem Drahtformat. ⛔️ Ein Knoten vor 0.160.0 hört die Blöcke eines Knotens ab 0.160.0 nicht.
- Der Eintrag `langsam` nennt mit `eilweg`, welche Warteschlange voll war.

### v0.159.1 (2026-12-08): Miner decken nicht vorab, eigene Abweisungen im Protokoll (`myl-node` 0.159.1)

- ⚑ **Registrierte Miner sind von der Deckung im Mempool ausgenommen**, wie Neulinge (`muss_decken`, bei der Aufnahme und beim Bereinigen). Ein Miner unterschreibt Bündel, Zusagen und Prüfungen mit dem Schlüssel seines Minerkontos, und das trägt oft kein freies Guthaben, bis eine Gutschrift kommt; seine Anweisungen warten so lange, wie vor 0.159.0. Die Kette prüft die Gebühr im Block unverändert, und die Obergrenze je Absender gilt weiter. Ein Miner ist registriert und gesperrt, also keine billige Identität.
  - 📌 Im Podlauf `kurz-u1` (mit 0.159.0) wies der eigene Mempool jedes der sechs Bündel ab, und die Bindung blieb in allen Epochen leer; derselbe Lauf mit 0.157.0 (`kurz-d5`) band Epoche 2 vollständig.
- ⚑ **Eine abgewiesene eigene Anweisung steht im Protokoll** (Eintrag `eigene_tx_abgewiesen` mit Nummer und Grund). 📌 Bis hierher fiel sie wortlos weg; erst die leere Bindung zeigte, dass kein Bündel die Kette erreichte.
- Probe: `ein_miner_wartet_ohne_deckung`.

### v0.159.0 (2026-12-08): Mempool nach Deckung, Gründe einer Abweisung, Lücken heilen, Grundpreis in Tausendsteln (`myl-node` 0.159.0)

- ⚑ **Der Mempool nimmt nur, was der Absender bezahlen kann:** Die Gebühren aller wartenden Transaktionen eines Absenders und der neuen zusammen dürfen sein Guthaben nicht übersteigen (je Absender als laufende Summe geführt, keine Schleife über den Mempool, Fund 668). Gezählt wird nur die Gebühr: Eine Anweisung, die am Betrag scheitert, verbraucht ihre Nummer und zahlt trotzdem, und der Mempool weist nichts ab, was die Kette nähme. Neulinge ohne Guthaben bleiben in ihrem eigenen Kontingent. Nach jedem Block fallen je Absender die höchsten Nummern, bis der Rest gedeckt ist, nie eine aus der Mitte.
  - 📌 In `lang-d5`, `lang-d5c` und `lang-d5d` konnte jeder von 100 Absendern 10 Burns bezahlen und schickte 30. Jede einzelne war bei der Aufnahme gedeckt, alle zusammen nicht; die übrigen 2 008 lagen 256 Höhen lang im Mempool und in den Plätzen ihrer Absender. Gegen Fund 627 abgewogen: Ein Guthaben, das erst im selben Block käme, zählt nicht.
- ⚑ **`Abweisung`, der Grund einer Abweisung** (`aufnehmen_mit_grund`, `aufnehmen_geprueft_mit_grund`; `aufnehmen` bleibt): verbrauchte Nummer, Neulinge voll, gleiche Nummer wartet, Absender voll, Mempool voll, ungedeckt (mit Bedarf und Guthaben). Eine Wallet liest den einen Grund statt bisher vier in einem Satz.
- ⚑ **Lücken heilen** (Modul `nachsenden`): Was ein Knoten für eine Wallet angenommen und verbreitet hat, sendet er erneut, solange es in seinem Mempool wartet: frühestens nach 60 s, höchstens dreimal, höchstens 64 je Runde, eine Runde alle 5 s, höchstens 4 096 gemerkte. Neuer Eintrag `nachgesendet`. 📌 Unter Stau verwirft Gossip Nachrichten; fiel die Nummer `n` eines Absenders bei einem Erzeuger aus, wartete jede spätere dort bis zum Verfall. Das erneute Senden ist kein Duplikat für Gossip (Kennung aus Absender und Folgenummer).
- Mit CONSENSUS 0.104.0: Der Grundpreis zählt in Tausendsteln, `Gebuehren::boden_je_byte` heisst `boden_milli` und steht auf 1 000; die Metrik heisst `myelith_grundpreis_milli`, die Zahl im Eintrag `grundpreis_milli`. Am Boden kostet jede Transaktion dasselbe wie vorher.
- Proben: `der_mempool_nimmt_nur_gedecktes`, `ungedecktes_faellt_von_oben`, `der_grundpreis_rechnet_in_tausendsteln`, `nachsenden_wartet_die_frist_ab_und_hoert_auf`, `nachsenden_bleibt_begrenzt`; `der_mempool_nimmt_hoechstens_seine_grenze_auf` gibt jedem Absender genug für seine Gebühren.

### v0.158.0 (2026-12-08): Langsame Gegenstellen und der ungelesene Ereigniskanal im Protokoll (`myl-node` 0.158.0)

- Mit NETWORKING 0.35.0: neuer Eintrag `langsam` (Gegenstelle, verworfene Nachrichten mit Vorrang und übrige), wenn Gossipsub einer Gegenstelle nichts mehr in die Warteschlange legen konnte.
- Der Eintrag `tx_zaehler` nennt `ereignisse_ungelesen`: was die Netzschicht geliefert und der Knoten noch nicht gelesen hat. Der Kanal ist ungedeckelt.
- Neue Angabe `--gossip-warteschlange <n>`: so viele Nachrichten hält Gossipsub je Verbindung zum Senden bereit (Vorgabe 500 nach NETWORKING 0.35.0, libp2p selbst 5 000). Für den Vergleich im Podlauf.
- 📌 Unter Last (`lang-d5`, `lang-d5b`) stieg der Speicher je Knoten auf 1,2 bis 1,4 GB, und die Zustellung brach eine Minute nach jeder Spitze ein (über alle Knoten 54 500, dann 11 600 Transaktionen je Minute). Gedeckelte Arenen von glibc (`MALLOC_ARENA_MAX=2`) senkten den Speicher nur um rund 15 %. Die neuen Einträge sollen zeigen, ob volle Warteschlangen in Gossipsub oder der Ereigniskanal den Speicher halten.
- ⚠️ Das Feld `txs` im Eintrag `block_erzeugt` ist die Füllung des Mempools vor dem Block, nicht die Zahl der Transaktionen im Block; eine Auswertung las es falsch. Der Name bleibt, weil die Auswertungen der Podläufe ihn lesen.

### v0.157.1 (2026-12-08): Die Rolle `gateway` rechnet keine Anzahlung ohne Stück ab (`myl-node` 0.157.1)

- Mit GATEWAY 0.21.1: Der Gatewaydienst rechnet einen Kanal nur bis vor die älteste Anzahlung ab, für die noch kein Stück kam; lehnt der Pod ab, nimmt er sie zurück, und Nutzer und Gateway bleiben sich über den Kanal einig. 📌 Im Podlauf `lang-d5` war eine Anzahlung schon auf der Kette, als der Pod ablehnte, und jede weitere Frage auf dem Kanal scheiterte.

### v0.157.0 (2026-12-07): Alte Archivabschnitte in Scheiben (`myl-node` 0.157.0)

- ⛔️ **Durchsicht der Sicherheit, S9, abgeschlossen:** Die Gruppenwurzeln eines vergangenen Abschnitts, die ein Nachrücker für seinen Teil braucht, entstehen nicht mehr am Stück in der Ereignisschleife (rund 112 Gruppen zu je 5 ms Codierung und mehr, dazu das Lesen), sondern in Scheiben wie beim laufenden Abschnitt: `Kette::altabschnitt_vorarbeiten`, je Aufnahme und je Teilanfrage höchstens 20 ms. Eine kalte Anfrage beginnt die Rechnung nur und bekommt `Nichts`; einer zur Zeit, ein neuer höchstens alle 10 s, fertig in den Zwischenspeicher für 16 Abschnitte.
- 📌 Bis dahin konnte ein Angreifer, der durch mehr als 16 alte Abschnitte kreiste, alle 10 s eine Rechnung von einer halben Sekunde und mehr in der Schleife erzwingen (gedeckelt seit 0.151.4, nicht null).
- Eine Teilanfrage für einen alten Abschnitt hängt nicht mehr daran, dass die Gruppenwurzeln des laufenden fertig sind.
- Probe in `verdichtung`: kalt kein Teil, dann je Scheibe mit Frist null genau eine Gruppe, danach jeder Teil mit Beweis.
- `eine_kopie_laedt_ihre_geschichte_mit_beweisen` arbeitet den vergangenen Abschnitt vor, bevor sie seine Teile abfragt; sie fragte ihn kalt ab und brach an der ersten Teilanfrage.

### v0.156.0 (2026-12-07): Pod und Epoche der Zusage gehen an den Shard (`myl-node` 0.156.0)

- ⚑ **Entscheidung 5:** Der Knoten reicht mit `AnonymStarten` Pod und Epoche der Zusage an seinen Shard; der rechnet nur für sie (COMPUTE_PIPELINE 0.86.0).
- ⛔️ Der Gatewaydienst nimmt die Anzahlung zurück, wenn der Pod einen Beginn ohne ein Stück ablehnt oder er still liegt (GATEWAY 0.21.0).
- Zwei ungenutzte Einbindungen im Rechenweg entfernt.

### v0.155.0 (2026-12-07): Stimmen als Lebenszeichen, Abrechnen und Belegen in Stufen (`myl-node` 0.155.0)

- ⚑ **Entscheidung 6 (S5):** Die Kette merkt sich je Miner die Höhe der jüngsten geprüften Prüfpunktstimme (`Kette::stimme_vermerken`, `letzte_stimme`): aus den Unterzeichnern jedes Zertifikats, aus jeder geprüften Stimme aus dem Netz und aus der eigenen. Das Podbild nennt sie je Mitglied (`Podmitglied::stimme`). Nur im Speicher, höchstens 1 024 Wähler, dann fällt, was zwei Epochen zurückliegt.
- `shard_angekuendigt` nennt die eigene Kennung, damit ein Nutzer diesen Einstieg selbst wählen kann (`myl getrennt --einstieg`).
- ⚑ **Entscheidung 7:** Der Gatewaydienst schickt je Kanal alle Stufen der Abrechnung, `anonym_belegen` belegt eine Freigabe in Stufen vom schon Belegten aus, beide mit `von` und aufeinanderfolgenden Nonces. 📌 Ein langer anonymer Auftrag (mehr als 4 096 Glieder) liess sich vorher nicht belegen, denn die Kette prüft je Anweisung höchstens so weit.
- Proben: `burn_nr` (Kette) und `block` (Speicher) unterschreiben je Eingabe einmal. 📌 Seit der hedged Unterschrift (SHARED_TYPES 0.85.0) ist eine zweimal gebaute Transaktion eine andere; acht Proben erwarteten gleiche Bytes. Im Betrieb sendet eine Wallet dieselben Bytes erneut, und neu unterschrieben ist es eine andere Transaktion mit derselben Nummer, die der Wartebereich nicht doppelt nimmt.

### v0.154.0 (2026-12-07): Der Knoten verbürgt den Prüfschlüssel seines Shards (`myl-node` 0.154.0)

- ⚑ **Durchsicht der Sicherheit, S1** (NETWORKING 0.34.0): Der Knoten liest Punkt, Kapselpunkt und Prüfschlüssel seines Shards mit `Gegenpunkte::aus_roh` und unterschreibt alle drei in der Shardankündigung. Ein Shard, der keinen gültigen Prüfschlüssel nennt, wird nicht angekündigt.
- Der Rechenweg liest die Gegenstelle des Shards ebenso; eine Antwort ohne gültigen Prüfschlüssel gilt als keine Antwort.
- ⛔️ Verfahren 4 auf der Leitung: Ein Knoten dieser Fassung versteht einen älteren Shard nicht und umgekehrt.

### v0.153.0 (2026-12-07): Das Testnetz läuft mit 6 s je Block (`myl-node` 0.153.0)

- ⚑ **`TESTNETZ_INT4.slot_ms` 2 000 → 6 000** (Entscheidung des Projektinhabers vom 2026-12-07, CONSENSUS 0.102.0: 600 Blöcke je Epoche, 50 je Prüfpunkt). Ein voller Block von 1 MB braucht weltweit rund 2,3 s bis zu allen Knoten; bei 2 s entstehen vor der Endgültigkeit regelmässig Gabeln (Podlauf `lang-s4g`), ein teuer zu prüfender Block drängt die Prüfung über den Slot, und eine Uhrabweichung von einer Sekunde ist ein halber Slot.
- `AUFHOLEN_HOECHSTENS_SLOTS` ist jetzt `BLOECKE_JE_PRUEFPUNKT` statt fest 150, wie sein Kommentar es meinte (ein Abstand der Prüfpunkte).
- Durchgesehen, ohne Änderung: die Rückwege (vier Prüfpunkte), der Vorhalt der Zeugen (drei), das Prüf- und das Schiedsfenster (Teile der Epoche), die Periode des Archivs (64 Epochen) folgen den Konstanten. `WARTEN_HOECHSTENS_HOEHEN` (256) ist jetzt rund 25 Minuten statt 8,5; die Zahl der Plätze im Mempool begrenzt, was liegen bleibt. `AUFHOLEN_SLOTS` (5) ist jetzt 30 s nach einem Neustart.
- Der Grundpreis rechnet seinen Bruch aus dem Takt (0.152.0) und steigt damit auch bei 6 s um ein Achtel je zwölf Sekunden voller Blöcke.
- Proben mit festen Höhen nachgezogen: Abzug und Wiederanlauf (Grenzen der Epoche), Wechselbelege (Prüfpunkt im Beleg), Vertrauensfrist (6 s je Slot sind 112 Stunden), Kapazität (600 Blöcke zu 6 s sind eine Stunde; der Auftragslauf vom 2026-11-25 mit seiner Epoche von 24 Minuten jetzt bei 2,4 s), Prüfpunkte (bestätigt mit dem Zertifikat von 200 statt 300), zustandsloser Folger (sechs Überweisungen in 600 Blöcken).

### v0.152.0 (2026-12-07): Der Grundpreis folgt einem Überschuss über dem Ziel, Kanäle löst die Kette selbst auf (`myl-node` 0.152.0)

- ⛔️ **Zustandsformat geändert** (`myl-ledger` 0.70.0); eine Kette aus einer älteren Fassung läuft nicht weiter.
- **Lauf `lang-s4g`:** Nach der Laststufe lag der Grundpreis bei 7 statt beim Boden 1, und die Last der nächsten Stufe war für rund 1 je Gebühreneinheit ausgestattet. Die alte Regel rechnete `preis · (1 ± abstand / 8)` je Block und rundete ab: Unter acht verlor ein Schritt nach unten alles, einer nach oben gewann mindestens eins. Der Preis rastete ein.
- ⚑ **Die neue Regel** (Entscheidung vom 2026-12-07): Der Zustand hält den Überschuss, die Summe dessen, was Blöcke über dem Ziel verbrauchten, abzüglich dessen, was sie darunter blieben, nie unter null. Der Preis ist `boden · exp(überschuss / F)` über der eingefrorenen Tabelle aus `myl-tokenomics`, ohne Gleitkomma. Gleich viel über und unter dem Ziel bringt ihn genau zurück, bei jedem Preis.
  - `F = ziel · 101 884 / takt`: Bei vollen Blöcken steigt der Preis um ein Achtel je zwölf Sekunden, unabhängig vom Takt. Die alte Regel hob ihn um ein Achtel je Block, bei 2 s Takt also sechsmal so schnell wie jetzt, bei 200 ms sechzigmal.
  - Der Überschuss läuft höchstens bis zehn `F`, der Preis also höchstens auf das e^10-Fache des Bodens (rund 22 026); bis dorthin rechnet die Tabelle.
  - ⚠️ Der Takt kommt wie bei der Kapazität aus `takt_setzen`, also auch aus `--blocktakt`; alle Knoten eines Netzes brauchen denselben.
  - ⚠️ Bei einem Boden von 1 steigt der Preis in ganzen Schritten: 2 erst nach `ln 2 · F`. Das ist grob, aber symmetrisch.
- Probe `der_grundpreis_folgt_dem_ueberschuss` ersetzt `der_grundpreis_wandert_um_hoechstens_ein_achtel`: ein Achtel je zwölf Sekunden bei 6 s und bei 600 ms, kein Einrasten bei Boden 1, 7 und 800, Decke, kein Überlauf.
- **Kanäle:** Das Aufräumen am Epochenwechsel löst auch abgelaufene Kanäle auf (CONSENSUS 0.101.0); der Knoten ruft es wie bisher.

### v0.151.6 (2026-12-07): Die Gabelwahl zählt nur Prüfpunkte über der Gabel (`myl-node` 0.151.6)

- ⛔️ **Lauf `lang-s4g`:** Nach der Laststufe blieb das Netz gespalten, sieben Knoten rund 5 800 Blöcke hinter acht. Es war keine Lücke im Nachholen: Jede Zweigsuche der sieben endete mit `zweig_geblieben`.
  - Die Gabel lag bei 20 859. Die sieben trugen auf ihrem Zweig das Zertifikat für 20 850, die acht hatten es nie zusammenbekommen; ihre Blöcke trugen das von 20 700.
  - `gerechtfertigt_ueber` zählte jedes Zertifikat, das ein Block über der Gabel trug, auch eines für einen Block darunter. Die sieben hielten ihren kürzeren Zweig für besser gerechtfertigt; die acht rechtfertigten später allein (ruhende Mitglieder) und hatten keinen Grund zu wechseln.
- ⚑ **Nur ein Ziel über der Gabel zählt**, beim eigenen und beim fremden Zweig und im Vergleich nach dem probeweisen Wechsel. Ein Prüfpunkt an oder unter der Gabel ist Vorfahr beider Zweige (Gasper: die Wahl beginnt beim gerechtfertigten Prüfpunkt und wählt unter seinen Nachfahren).
- ⚑ **Nach einem Wechsel bietet der Knoten ein solches Zertifikat wieder an**, wenn nur der alte Zweig es trug; der nächste eigene Block trägt es. In den Zustand kommt es so nur über einen Block.
- Probe `die_wahl_des_zweigs`: Das Zertifikat des eigenen Blocks über der Gabel schlägt einen längeren Zweig; eines an der Gabel nicht, der längere gewinnt, und der nächste Block trägt es wieder. Die alte Probe hielt das fehlerhafte Verhalten fest (Zertifikat genau an der Gabel).

### v0.151.5 (2026-12-07): Jede Frage nach einem Einstieg im Protokoll (`myl-node` 0.151.5)

- **Lauf `lang-s4e`:** Ein Nutzer fand in einer Epoche mit Einstieg keinen; das Gateway hatte den Einstieg nicht weitergefragt.
  - Antworten aus dem Speicher der Ankündigungen und Fragen, die auf eine laufende warten, hinterliessen keine Spur; der Fall war aus den Protokollen nicht zu klären.
- Jetzt schreibt das Gateway je Frage `gateway_ankuendigung` mit den ersten acht Bytes des Einstiegs und dem Weg: `an_pod`, `speicher`, `warten` oder `nichts`.

### v0.151.4 (2026-12-07): Durchsicht der Sicherheit: Anonymdienst, Wegweiser nur aus dem Speicher, Drossel für Aufträge, Schlüsseldatei genullt, alte Archivabschnitte gedeckelt, der Erzeuger wählt nur Ausführbares, eine Nummer wartet höchstens einmal (`myl-node` 0.151.4)

- **Anonymdienst, `annehmen`:**
  - Vorher: zuerst beide Unterschriften der Freigabe (eine Paarung und ML-DSA) und die Hashkette von Glied null bis `index` (bis 65 536 Schritte SHA3), danach Epoche, Nummer, Pod, Anzahlung und Deckung. Jede Anfrage mit falscher Epoche oder zu grossem Index kostete die volle Prüfung, in der Schleife, die die Kette führt.
  - Jetzt das Billige zuerst, dazu eine Obergrenze für den ersten Index (Anzahlung plus `ABRECHNUNG_SCHRITTE_HOECHSTENS`). Dann unter der Sperre Platz, Nummer und Deckung, danach Unterschriften und Kette, und vor dem Eintragen noch einmal unter der Sperre.
- **Anonymdienst, `weiter`:**
  - Vorher wurde die Kette bei jeder Zahlung von Glied null an geprüft; bei einer langen Antwort war das quadratisch.
  - Jetzt vom zuletzt bekannten Glied aus, höchstens `ABRECHNUNG_SCHRITTE_HOECHSTENS` weit, wie die Abrechnung im Ledger. Dieselbe Zahlung noch einmal gilt, wenn sie dasselbe Glied trägt.
- **Drossel:** Neue Art `Auftrag` (64 je Sekunde und Gegenstelle, 320 gesamt) für `AnonymStarten`, `AnonymWeiter`, `GetrenntBeginnen` und `GetrenntZahlen`. Bis hierher ging keine an der Drossel vorbei.
- ⛔️ **Wegweiser nur aus dem Speicher** (Fehler aus 0.151.3):
  - `Kette::gemeinsam_bis` nahm `eigener_hash`, und der liest unter dem Fenster einen ganzen Block von der Platte (bis 2 MiB). Ein Wegweiser von wenigen hundert Byte mit tiefen Einträgen hätte je Anfrage Megabyte gelesen.
  - Jetzt nur Spitze, Rückwege und Fenster. Sonst `Nichts`, und der Suchende holt wie früher Blöcke.
- **Schlüsseldatei:** Inhalt, Ausgangsmaterial und der Text beim Erzeugen sind jetzt `Zeroizing`.
- ⛔️ **Teile vergangener Abschnitte** (C2, `Kette::altteilstueck`):
  - Der Zwischenspeicher hielt die Gruppenwurzeln eines einzigen Abschnitts. Wer abwechselnd Teile zweier alter Abschnitte erfragte, erzwang bei jeder Anfrage die ganze Rechnung (jede Gruppe des Abschnitts lesen und codieren), am Stück in der Ereignisschleife, 32 Mal je Sekunde durch die Drossel.
  - Jetzt hält die Kette bis zu `ALTABSCHNITTE_BEHALTEN` (16) Abschnitte, und einer, der nicht im Speicher liegt, wird höchstens alle `ALTABSCHNITT_KALT_ABSTAND` (10 s) gerechnet; sonst `Nichts`.
  - ⚠️ Offen: die Rechnung in Scheiben wie beim laufenden Abschnitt (`gruppenwurzeln_vorarbeiten`).
- ⛔️ **Der Erzeuger wählt nur, was jetzt ausführbar ist** (Lauf `lang-s4d`, Epoche 10):
  - Vorher wählte `baue_block_im_slot` nach Eingang bis zum Budget, und was beim Anwenden scheiterte, ging wieder nach vorn. Füllten Transaktionen mit einer Lücke in der Nummer das Budget, blieben die Blöcke leer: 140 s lang bei 1000 bis 1900 Wartenden, und eine Kanaleröffnung kam in drei Versuchen nicht in die Kette.
  - Jetzt je Absender lückenlos ab der Nummer seines Kontos; eine Lücke belegt keinen Platz. Je Absender nach Nummer geordnet, auf den Plätzen seines Eingangs, sodass eine überholte Nummer mit ihrer Nachfolgerin in denselben Block kommt. Was scheitert, wartet hinten.
  - Reine Politik des Erzeugers; der Übergang ändert sich nicht.
  - Probe: `ein_block_ordnet_je_absender_nach_nummer`.
- ⛔️ **Eine Nummer wartet höchstens einmal** (Lauf `lang-s4d`):
  - Wallets, deren Transaktionen nicht in Blöcke kamen, sandten sie alle 10 s erneut, und jede Kopie kam wieder in den Mempool, bis zum Kontingent des Absenders: 2000 bis 5900 Wartende, bei k3 bis 6000 Eingänge je Minute.
  - Jetzt führt der Mempool je Absender und Nummer die Kennung der wartenden Transaktion. Dieselbe noch einmal gilt als angenommen und wird weiterverbreitet, aber nicht doppelt geführt. Eine andere mit derselben Nummer ersetzt die wartende nur, wenn sie je Einheit mehr bietet; so kommt, wer zu wenig Gebühr zugesagt hatte, mit derselben Nummer und mehr doch noch hinein (`wer_die_gebuehr_nicht_zusagt_wartet`). Die Kennung wird einmal bei der Aufnahme gerechnet.
  - Probe: `eine_nummer_wartet_hoechstens_einmal`; `eine_niedrigere_nummer_geht_vor` und `eine_doppelt_eingereichte_transaktion_faellt_mit_dem_block_ganz_heraus` an die neue Bedeutung angepasst.
- Probe: `der_wegweiser_findet_den_gabelpunkt` prüft auch, dass ein Eintrag unter dem Fenster nicht trifft.

### v0.151.3 (2026-12-07): Die Zweigsuche fragt mit einem Wegweiser und wartet so lange wie das Nachholen (`myl-node` 0.151.3)

- ⛔️ **Gefunden im Podlauf `lang-s4c`** (mit 0.151.2): Das Gateway k16 blieb bei 19 911 auf einem eigenen Block, während die Kette auf 23 250 wuchs.
  - Folge: Der getrennte Weg fiel aus („der Kanal kam nicht in die Kette“).
  - Alle anderen 14 Knoten hielten dieselbe Finalität.
  - 285 Zweigsuchen, keine kam an. Fast alle endeten mit `zeit`, nie über `ab 19 905`.
- **Die Ursache hat zwei Teile.**
  - **Die Frist:** `ZWEIG_WARTEN` stand auf 10 s, gesetzt am 2026-11-04, als eine Lieferung klein war. Seit 0.142.1 trägt sie bis 128 KiB, bemessen auf rund sechs Sekunden über die schlechteste Leitung und auf die Antwortfrist des gewöhnlichen Nachholens (30 s). Gemessen: Die Gegenstelle schickte den nächsten Block nach 4,6 s ab, und das Gateway gab nach 14,1 s auf, ohne ihn verarbeitet zu haben.
  - **Die Menge:** Die Suche holte ab 16 Höhen unter der eigenen Spitze ganze Blöcke, die der Knoten schon hatte. Die Blöcke der Schiedsflut (15 bis 64 Transaktionen) füllten je eine Lieferung allein. Um über die eigene Höhe zu kommen, brauchte die Suche rund 17 Runden zu 5 bis 8 s. Eine einzige zu lange Runde warf alles weg, und die nächste Suche begann wieder unten.
- **Der Wegweiser** (`Nachforderung::Wegweiser`, angehängt): eigene Blockhashes von der Spitze abwärts, zuerst dicht, dann mit doppelter Schrittweite, damit wenige Einträge über eine lange Kette reichen:
  - Der Suchende schickt eigene Hashes, die Spitze und 16 darunter einzeln, danach mit doppelter Schrittweite bis zum Boden der Zweigwahl (`wegweiser_hoehen`, höchstens 64).
  - Die Gegenstelle nennt die höchste Höhe, deren Hash auf ihrer Kette liegt (`Kette::gemeinsam_bis`), und liefert ab dem Block darüber, gekürzt wie jede Lieferung.
  - Die Suche setzt dort an; was sie danach holt, ist der fremde Zweig. Ob er anschliesst, prüft `zweig_folgen` am Hash des Vorgängers, wie bisher.
  - Eine Gegenstelle älterer Fassung antwortet mit `Nichts`; dann holt die Suche wie bisher ganze Blöcke ab `ab`.
  - Die Anfrage geht durch die Drossel der Blockanfragen. Eine Gegenstelle sieht höchstens 64 Einträge an, denn jeder kann einen Lesezugriff kosten.
  - Neue Protokollzeile `zweig_wegweiser` (bei, ab, Blöcke).
- **`ZWEIG_WARTEN` ist jetzt `ANFRAGEFRIST` plus 5 s.** Eine verlorene Anfrage meldet der Transport nach der Antwortfrist selbst (`zweig_aufgeben("gescheitert")`); die eigene Frist ist nur der Rückhalt dahinter.
- Proben:
  - `der_wegweiser_ist_dicht_an_der_spitze_und_endet_am_boden`: die Höhen, der Draht.
  - `der_wegweiser_findet_den_gabelpunkt`: Gabelpunkt auch bei ungeordneter Eingabe, Wechsel des Zweigs mit der Antwort, eigener und fremder Wegweiser, die Obergrenze der Einträge.
  - `ein_knoten_folgt_dem_laengeren_zweig` prüft jetzt den Wechsel über den Wegweiser ab dem Gabelpunkt.

### v0.151.2 (2026-12-07): Die Zweigsuche holt, bis der fremde Zweig die eigene Höhe überholt; mehrere Schiedsbelege bereit (`myl-node` 0.151.2)

- ⛔️ **Gefunden im Podlauf `lang-s4b`**, nach dem Fix aus 0.151.1: Es gab kein `erzeuger-unbelegt` mehr, aber nach jeder Schiedsflut blieben Knoten auf ihrem Zweig, und die Finalität ruhte für alle (bei 12 600, die Spitzen zwischen 12 880 und 14 282, k13 bei 8626).
  - Jede Zweigsuche endete mit `zweig_geblieben`. Ihr Ziel ist die Höhe des Blocks, der sie auslöste, und der liegt an der eigenen Höhe (`zweig_gesehen` sucht nur bis zur eigenen plus eins).
  - Die Lieferungen sind nach Bytes gekürzt (rund 17 Blöcke). Die Suche hörte am Ziel auf, während der eigene Zweig weiterwuchs, und verglich einen Zweig, der kürzer war als die eigene Kette.
  - `zweig_geliefert` holt jetzt weiter, solange der fremde Zweig die eigene Höhe nicht überholt hat. Die Grenzen bleiben: höchstens 32 Blöcke über die eigene Höhe, die Bytegrenze, und eine leere Lieferung beendet die Suche.
- **Ein Mitglied hielt nur einen ausgelieferten Schiedsbeleg bereit** (`schied_ausgabe`). Fragten die Abstimmenden reihum nach verschiedenen Segmenten, serialisierte es jeden Beleg (rund 3 MB) für jedes Stück neu: 3487-mal in fünf Minuten, in der Schleife, die auch die Kette führt. Es fiel 600 Blöcke zurück.
  - Jetzt hält es mehrere, zusammen höchstens 64 MiB, wie die Verläufe (`verlauf_ausgabe`, Fund 728).
  - ⚠️ Offen: Jeder Abstimmende holt jeden Beleg ganz; die Last bleibt beim Mitglied.

### v0.151.1 (2026-12-07): Ein Block eines anderen Zweigs wird nicht gegen den eigenen Zustand geurteilt (`myl-node` 0.151.1)

- ⛔️ **Gefunden im Podlauf `lang-s4`** (Fälscher, Störer, Verweigerer, Zwillinge, 4 Validatoren, 200 ms je Slot):
  - Der Auslöser: Am Wechsel nach Epoche 4 kamen in wenigen Sekunden rund 600 Transaktionen der Schiedsrunde gegen den Fälscher, je rund 7,5 KB.
  - Die Blöcke danach trugen 40 bis 60 davon und wuchsen auf rund 135 KB je Nachricht. Die Verbreitung kam nicht nach, und die Kette gabelte sich.
  - Eine Gabel ist erlaubt. Der Fehler war, dass sie nie wieder zusammenfand: Sechs Knoten blieben bei Höhe 7000 stehen, acht kamen auf 11 143, die Finalität ruhte für alle bei 6300, und nach 45 min antwortete die Tür nicht mehr („kein Pod hat gerechnet“).
- **Die Ursache:** `erzeuger_traegt` prüfte einen Block, der nicht an die eigene Spitze anschliesst, gegen den Satz aus dem **eigenen** Zustand, und das vor der Frage nach dem Anschluss.
  - Dieser Satz filtert, wer ruht (Inaktivität, säumige Saat). Ruhen hängt am Zweig: Nach der Spaltung ruhte auf jeder Seite die andere.
  - Jede Seite wies deshalb die Erzeuger der anderen als `ErzeugerUnbelegt` ab, statt den Zweig zu suchen, und bewertete die Absender ab. Das Gossip-Netz fiel auf einen Partner je Thema.
  - Gemessen: Genau die sechs Erzeuger der einen Seite wurden von der anderen abgewiesen, und umgekehrt.
- **Die Regel jetzt:** Abseits der Spitze genügt die Unterschrift eines Mitglieds aus dem Satz der Epoche des Blocks, aus dem Satz der laufenden Epoche oder aus dem Satz von aussen (`zweigsatz`), ohne den Filter des Ruhens. Nur wer getilgt ist (Doppelbeleg), bleibt draussen.
  - Voll geprüft wird der Block, wenn die Zweigsuche ihn auf seinem Zweig nachspielt; dort ist er die Spitze.
  - An der Spitze gilt die Regel wie bisher, mit Ruhen und Plan.
  - Der Grund: Der Erzeuger gilt im Zusammenhang des eigenen Zweigs (sein Vorgänger), und ein Block, der sich nicht gleich prüfen lässt, wird nicht verworfen, sondern zurückgestellt.
  - Probe: `ein_ruhender_erzeuger_eines_anderen_zweigs_fuehrt_zur_zweigsuche`. Ein Ruhender kommt abseits der Spitze zur Zweigsuche, an der Spitze nicht; ein Fremder und ein Getilgter kommen nirgends durch.
- ⚠️ **Offen:** Die Grösse eines Blocks ist nicht an den Takt gebunden. Bei 200 ms je Slot und 20 Mbit/s trägt eine Leitung rund 500 KB je Slot, verteilt auf mehrere Partner. Eine Flut von Transaktionen der Schiedsrunde gabelt die Kette deshalb, auch wenn sie danach wieder zusammenfindet.

### v0.151.0 (2026-12-07): Das Buch des Shards über Knoten, Belegzeilen für Abbuchung und Bindung (`myl-node` 0.151.0)

- `nachschub::SHARDANFRAGEN_ERLAUBT` reicht die Marken 13 (`Abschliessen`) und 14 (`Buch`) weiter (COMPUTE_PIPELINE 0.84.0, Stufe 4). Ohne sie bekäme die erste Position eines Pods über Knoten nie ein Buch, und kein Bündel käme zustande.
- Die Tür schreibt je Abbuchung eine Zeile, ohne Inhalt der Anfrage: `myl-node: abgebucht Sitzung …: … Credits, Epoche …, … Paesse, … Token, gebunden`. Damit belegt der Netzlauf den bezahlten Abbruch.
- Die Aufnahme trägt `bindung`, je Epoche `e:beansprucht/gedeckt` (`myl_ledger::getrennt::bindungsstand`).
- Belegt: `cargo test` und Clippy rc=0; TESTCLIENT `shardmarken`, `pod_ueber_knoten`, `pod_aus_klienten`, `gesamtlauf`, `stufe4`, `verzahnte_simulation`, `tuer_bis_rechenwerk`, `kalter_pfad`, `zwei_prozesse` rc=0.

### v0.150.0 (2026-12-06): Abgebucht wird, was gerechnet ist, und für den Pod, der lieferte (`myl-node` 0.150.0)

- ⚑ **Regel des Projektinhabers (2026-12-06):** Ein Lauf, den der Nutzer anfing und vorzeitig beendete, wird vergütet. Nur wenn der Pod die Rechnung nicht abschliessen kann, zahlt der Nutzer nichts.
- **Die Tür bucht in der Rechnung ab, nicht beim Wartenden.** Einmal je Rechnung, und zwar:
  - was fertig wird, auch wenn der Nutzer gegangen ist;
  - was bis zu seinem Abbruch gerechnet war.

  Bisher bekam nur ein Wartender seine Antwort abgebucht. Was fertig wurde, nachdem der Nutzer gegangen war, beanspruchte der Pod ohne Zahlung, und seit CONSENSUS 0.99.0 kürzte das seine Gruppe.
- **`Einmal::holen` meldet den Abbruch der Rechnung** (`rechnen(abbruch)`), statt sie samt Leitung fallen zu lassen. Die Tür schickt dann `Ortsfrage::Abbrechen` und bekommt auf der Leitung des Laufs, was gerechnet ist. Kommt nach 180 s niemand, wird so bezahlt abgebrochen.
- 📌 **Ein fallen gelassener Wartender zählt wie eine abgelaufene Frist** (`einmal::Wartender`). Schliesst der Nutzer die Verbindung, lässt der Server die Anfrage fallen, und die Buchführung danach lief nie: Die Rechnung stand für immer als wartend da, ein neuer Anlauf begann eine zweite, und die erste rechnete zu Ende. Nach der neuen Regel wäre sie voll abgebucht worden, obwohl der Nutzer früh abbrach. Jetzt steht sie zur Übernahme und wird nach der Aufbewahrung bezahlt abgebrochen.
- **Der Betrag** (`rechenweg::betrag_der_antwort`):
  - die Pässe der Antwort, ein Credit je Pass;
  - ohne diese Angabe wie bisher der Preis aus Prompt und Ausgabe;
  - nie über der Zusage;
  - ohne Gerechnetes nichts.
- ⛔️ **Fund 747, Tür:** Gebunden wird an die Epoche des Koordinators, der lieferte, wenn sie nach der liegt, in der die Anfrage begann. Bisher zahlte die Tür nach einem Wechsel dem alten Pod, während der neue rechnete; seit Stufe 3 kürzte das die Gruppe des neuen.
- Proben:
  - `rechenweg::tests::der_betrag_folgt_den_paessen`;
  - `einmal::tests::eine_rechnung_ohne_wartenden_faellt_nach_der_aufbewahrung` hört den Abbruch jetzt selbst.
  - `einmal::tests::ein_fallen_gelassener_wartender_gibt_frei_und_bricht_ab` (mit dem alten Stand begann der neue Anlauf eine zweite Rechnung).

### v0.149.0 (2026-12-06): Die Gutschrift einer Epoche wartet auf ihre Zahlung (`myl-node` 0.149.0)

- ⛔️ **Fund 745, Stufe 3** (CONSENSUS 0.99.0): Der Epochenwechsel schreibt die Arbeit der gerade abgelaufenen Epoche nicht mehr sofort gut, sondern bindet sie je Pod (`Epochenzuschreibung::bezahlt_je_pod`, `zurueck_je_pod`). Ausgezahlt wird die Arbeit der Epoche davor, je Zwillingsgruppe höchstens so viel, wie für sie bezahlt wurde. Was ein Pod allein rechnete, geht danach wie bisher in die Streitfrist, gezählt ab der Abrechnung.
- ⚑ Die Gegenrechnung der Gateways läuft jetzt **vor** der Zuschreibung; die Bindung braucht ihre Grundlage.
- 📌 Folge: Ein Miner sieht seinen Lohn eine Epoche später als bisher. Die Prägung hängt weiter am Verbrannten der Epoche; geteilt wird sie nach der abgerechneten Vorepoche.
- Proben, umgestellt auf bezahlte Arbeit:
  - `bezeugte_arbeit_erreicht_ein_konto` zahlt über die Tür und prüft die Bindung, dann die Freigabe nach der Streitfrist, voll;
  - `die_entlohnung_rechnet_auch_der_zustandslose_folger_nach` eine Epoche später;
  - `eine_fehlende_sitzung_wird_nachgerechnet_und_dann_bezahlt`: Gleiches erst nach der Zahlung, der Vorbehalt kommt nur frei dazu.

### v0.148.0 (2026-12-06): Bezahlt wird der Pod, der rechnet, und nur er rechnet (`myl-node` 0.148.0)

- ⚑ **Die Kette legt je Epoche die Pods für die Paarwahl ab** (`Kette::paarglieder_der_laufenden_epoche`, vor den Transaktionen des ersten Blocks der Epoche) und führt `SitzungAusgebenFuer` aus (CONSENSUS 0.98.0). Fund 745 und 746.
- ⚑ **Die Tür bucht gebunden:** `SitzungAusgebenFuer` mit der Epoche, in der die Anfrage begann, und dem kanonischen Pod der Sitzung aus der `Kontraktabschrift` (`kanonischer_pod`). Nennt die Abschrift keinen, wird ungebunden abgebucht wie bisher.
- ⛔️ **Fund 746, Gateway und Einstieg:**
  - Das Gateway gibt dem kanonischen Pod frei, nicht dem aus der Ankündigung. Ohne Pod in der Epoche gibt es nichts frei.
  - Der Einstieg weist eine Freigabe für einen anderen Pod ab (`Abweisung::FremderPod`); die Kette belegte sie ohnehin nicht.
- ⛔️ **Fund 746, Mitglieder:** Ein Knoten reicht `Rechne` und `RechneStapel` nur weiter, wenn die Kette jede Sitzung darin einem seiner Paare zulost, in der laufenden oder der vorigen Epoche. Gelesen wird über `nachschub::sitzungen_der_rechenfrage`, geprüft über `nachschub::sitzungen_meiner_paare`. Sonst liesse ein Ortsdienst einen ehrlichen Pod eine Sitzung rechnen, deren Zahlung einem anderen gutgeschrieben wird. Was sich nicht lesen lässt, wird nicht weitergereicht.
- Proben:
  - `kette::tests::die_tuer_bucht_ueber_einen_block_fuer_den_kanonischen_pod`;
  - `tuer::tests::die_abschrift_nennt_den_kanonischen_pod`;
  - `nachschub::arten_tests::nur_sitzungen_meiner_paare`;
  - Gateway: freigegeben dem kanonischen Pod, ohne Pod abgelehnt;
  - Einstieg: fremder Pod und kein Pod abgewiesen;
  - das Lesen der Sitzungen gegen die echten Bytes im TESTCLIENT.

### v0.147.0 (2026-12-06): Keine Unterschrift für fremde Botschaften, keine Spur aus der falschen Ablage (`myl-node` 0.147.0)

- ⛔️ **Fund 744:** `SHARDANFRAGEN_ERLAUBT` reicht Marke 3 (`Unterschreibe`, eine fertige Botschaft) nicht mehr an den eigenen Shard weiter, dafür Marke 12 (`UnterschreibeBuendel`, das Bündel als Struktur). Über Marke 3 bekam jeder Netzteilnehmer jede Botschaft mit dem Konsensschlüssel dieses Miners unterschrieben, soweit sie nur BLS verlangt (COMPUTE_PIPELINE 0.82.0).
- ⛔️ **Fund 743 (Teil):** `Spurlager::finden` sucht nur noch unter `(epoche, pod)` der Anfrage. Ohne Wurzel aus der Kette liefert es nur, wenn zu diesem Pod genau eine Wurzel abgelegt ist; bis dahin nahm es die neueste Ablage irgendeines Pods. Im Podlauf vom 2026-12-06 lagen zu einem Pod zwei Ablagen (19 und 195 Segmente), und 22 von 192 Lieferungen trugen nicht.
- Proben: `spurlager::zwei_ablagen_zu_einem_pod_ohne_wurzel_ergeben_nichts` (neu), `abgelegt_wird_gefunden_auch_nach_dem_neustart_und_alt_faellt_weg` mit Epoche und Pod.

### v0.146.0 (2026-12-06): Lange Stücke, Abholen und ein Gateway mit Vorrang (`myl-node` 0.146.0)

- ⚑ **Fund 734:** Der Knoten eines Pods antwortete dem Gateway erst mit dem fertigen Stück, über eine Marke, die das Netz nach 30 Sekunden verwirft; im Nachtlauf vom 2026-12-05/06 rechnete der Pod die Fragen, und keine Antwort kam an. Jetzt antwortet er nach höchstens `HALTEN_HOECHSTENS` (10 s) mit `Nachlieferung::Laeuft`; das Stück liegt in der neuen `haltestelle`, bis der nächste Auftrag desselben Gateways kommt, und `Nachforderung::AnonymAbholen` gibt es heraus, auch ein zweites Mal, falls die Antwort unterwegs verloren ging. Abholen darf nur die Gegenstelle, die den Auftrag gab. Plätze gedeckelt (1 024, zehn Minuten).
- ⚑ **Fund 735, 738:** Das Gateway reicht `Laeuft` durch, und der Nutzer holt mit `Nachforderung::GetrenntAbholen` nach. Ein Stück, das ankommt, während niemand wartet, bleibt liegen, bis es bezahlt ist (bisher ging es an das Nachholen der Blöcke und war verloren). Ein wiederholter Beginn und eine wiederholte Zahlung (dasselbe Glied) desselben Knotens holen ab, statt abgelehnt zu werden; ein doppelt geliefertes Stück zählt nicht zweimal; ein fremder Knoten darf weder zahlen noch abholen.
- ⚑ **Fund 736:** Der Knoten fragte den Shard mit der gewöhnlichen Frist von 45 Sekunden und verwarf jede anonyme Anfrage, deren Stück länger brauchte, während der Shard weiterrechnete (wie Fund 650 an der Tür). Jetzt `ortsklient::STUECKFRIST`, die Stückfrist des Shards und 15 Sekunden.
- Das Gateway reicht an Pods mit Vorrang und eigenem Zweck weiter (wie für den eigenen Pod, Fund 720). Nur Antworten mit diesem Zweck gehen an das Gateway (bisher jede Antwort jeder Gegenstelle, auch ein `Nichts` auf eine Blockanfrage); scheitert die Anfrage, hören die Wartenden sofort `Laeuft` oder bei einer Ankündigung `Nichts` (Protokoll `gateway_pod_gescheitert`).
- 📌 **Fund 740:** Ein Gateway konnte in einem Netz mit Stimmsatz keiner Kette folgen. Mit `--stimmsatz` gab ihm die Vorgabe einen Konsensschlüssel (`<name>.konsens.key`), den die Rolle verbietet, und es startete nicht; ohne `--stimmsatz` war ab Block 3 kein Erzeuger belegt (`der Erzeuger ist nicht belegt`), es blieb auf Höhe 2 stehen, sein Einsatz wurde nie gebucht, und keine getrennte Frage begann (kurzer Podlauf vom 2026-12-06, 7 504 abgelehnte Blöcke in 30 Minuten). Jetzt `KnotenKonfig::konsensschluessel_vorgeben`: kein Schlüssel nach Vorgabe für ein Gateway; ohne Konsensschlüssel liest der Knoten den Satz nur (das tut der Start der Kette) und meldet „ohne Konsensschlüssel, dieser Knoten hört zu und prüft“.
- Die Relaisantwort `Sitzung` nennt das Gateway des Kanals (`kanal_gateway`, Fund 742).
- Proben: `haltestelle` (sechs), Gatewaydienst `ein_langes_stueck_wird_abgeholt`, `wiederholte_frage_holt_ab_und_fremde_nicht`, `ein_unerreichbarer_pod_schickt_die_wartenden_weiter`; Konfiguration `ein_gateway_liest_den_stimmsatz_ohne_konsensschluessel` (Gegenprobe ohne die Ausnahme rot).
- 📌 **Nachtrag (Fund 739):** In 0.145.0 enthalten, dort aber nicht beschrieben: Der Knoten kündigt sich seinem Shard je Epoche selbst an, erfragt dessen Punkte und unterschreibt sie mit der Kennung des Miners (`shard_ankuendigen`, `Nachforderung::PodAnkuendigung`; bis dahin tat das nur die Tür, ein Pod-Knoten ohne Tür drehte seinen Shard nie auf die neue Epoche). Das Gateway holt Ankündigungen für Nutzer (`GetrenntAnkuendigung`, je Epoche im Speicher) und schreibt den Grund jeder Ablehnung ins Protokoll. Ein Klient fragt ein Gateway über die Relaisleitung seines Knotens (`Relaisfrage::Gateway`). Das Gateway hinterlegt seinen Einsatz selbst (`--einsatz`); `main.rs` nennt das Konto beim Start. Die Beobachtung nennt in `/konto` den Einsatz (`"einsatz"`).

### v0.145.0 (2026-12-05): Anonyme Aufträge, Kanäle und Gegenrechnung im Knoten (`myl-node` 0.145.0)

- ⚑ **`anonymdienst`** (Konzept getrennte Kenntnis vom 2026-12-05, Auftrag des Projektinhabers): Der Knoten eines Pods prüft vor dem Shard das Gateway (angemeldet, Freigabe mit beiden Unterschriften, Epoche, Nummer), dass das Glied auf der Freigabekette liegt und die Anzahlung deckt, und für jedes weitere Stück, dass alles davor bezahlt ist. Fertige und still liegende Anfragen belegt er auf der Kette (`FreigabeBelegen`).
- ⚑ **Deckung:** Je Gateway nimmt der Knoten höchstens so viele offen freigegebene Credits an, wie dessen Einsatz deckt (`Abweisung::Ungedeckt`).
- Nachschub: `Nachforderung::AnonymStarten` und `AnonymWeiter`, `Nachlieferung::Stueck`. Die Kette wendet die sechs neuen Anweisungen an und schliesst am Epochenwechsel die Gegenrechnung ab.
- ⚑ **Rolle `gateway`** (`--rolle gateway`): Ein Knoten vermittelt für fremde Nutzer über das Netz (`Nachforderung::GetrenntBeginnen`, `GetrenntZahlen`, `Nachlieferung::Bezahlt`), reicht an den Knoten des vom Nutzer gewählten Einstiegs weiter und gibt dessen Stücke zurück (`gatewaydienst`). ⛔️ **Ausschliesslich:** kein Erzeugen, kein Konsensschlüssel, kein Shard, kein Pod, keine Ortsleitung; Kontoschlüssel und öffentliche Adresse sind Pflicht. Last gegen ein Gateway trifft so nie die Maschine, die abstimmt. Kein HTTP und kein TLS nach aussen: Der Weg des Nutzers geht über das Netz des Knotens, der Inhalt zusätzlich im Einweg-Umschlag.
- Das Gateway meldet sich selbst an (`GatewayAnmelden`), rechnet seine Kanäle ab (`KanalAbrechnen`, erneut nach 60 s ohne Wirkung) und unterschreibt mit dem Kontoschlüssel in eigener Nummernfolge mit Lückenheilung. Je Anfrage wartet höchstens eine Frage beim Pod, höchstens 4 096 Anfragen, 600 s still.
- Proben: Konfiguration des Gateways (sechs Widersprüche), der ganze Weg ohne Netz (Anzahlung, Stück nur vom befragten Knoten, Zahlung, letzte Zahlung, Abrechnung einmal), unbekannter Einstieg und Ablehnung des Pods.

### v0.144.0 (2026-12-05): Die Geschichte aus Teilen, Gruppensätze in der Kettendatei, das Gremium der Teilwurzel, versiegelte Antworten (`myl-node` 0.144.0)

- ⚑ **Aus `k` Teilen** (`teilsammlung`): Hat keine Gegenstelle die Blöcke, sammelt der Knoten Teile einer Gruppe bei den Splittern, die sie halten, prüft jeden sofort gegen die Teilwurzel im Zustand (ein Lügner wird gesperrt), setzt die Gruppe aus `k` zusammen und nimmt sie nur, wenn die neu kodierten Teile die Gruppenwurzel treffen. Zwei Wege: Ein **Nachrücker** setzt seinen eigenen Teil samt Beweis zusammen (`archiv_teil_aus_teilen`, `archiv_teil_zusammengesetzt`; bilden die genannten Teile kein Codewort, fällt die Stelle mit `archiv_teil_unvereinbar` aus dem Abruf). Eine **Kopie** lädt ihre Geschichte Gruppe für Gruppe aus Teilen (`archiv_aus_teilen`, `Archivabruf::gruppe_anschliessen`), nur wo sie lückenlos an das Geschriebene anschliesst; am Ende prüfen der Anschluss der Basis und der Nachbau der Historie in `geschichte_einfuegen` die ganze Datei.
- **Splitter liefern ihren Teil aus der Ablage**, auch ohne die Blöcke dazu.
- ⚑ **Kettendatei Fassung 3: Gruppensätze.** Beim Kürzen nach der Sperrfrist gehen aufeinanderfolgende gekürzte Blöcke, höchstens eine Gruppe der Historie, in einen Satz in der Archivform (Längenkopf mit Bit 31). Ein leerer Block wiegt dann rund 36 statt 122 Byte. Gruppiert wird nur, was sich genau so zurückliest, wie es einzeln dastünde; Block 1 und die Anker mit vollem Zertifikat bleiben einzeln. Zurückrollen in eine Gruppe hängt ihren Rest einzeln wieder an, Verdichten und Einfügen vorne behalten ganze Gruppen. Eine Datei der Fassung 2 liest sich weiter; ein älterer Knoten weist eine der Fassung 3 ab, statt sie falsch zu lesen. Dieselbe Gruppe gilt für Kopien, Halter und jeden, der alte Geschichte behält.
- **Gremium der Teilwurzel:** Auch Splitter rechnen die Gruppenwurzeln in Scheiben und nennen die Teilwurzel (CONSENSUS 0.96.0).
- ⚑ **Die Antwort einer Inferenz kommt versiegelt** (COMPUTE_PIPELINE 0.79.0): Der Rechenweg öffnet sie auf dem Kanal zum Shard, im Lauf selbst, damit wer auf dieselbe Rechnung wartet (Fund 727) das Geöffnete bekommt; ein Umschlag geht nur einmal auf. Einer, der nicht aufgeht, wird nicht abgerechnet. Über das Netz reicht der Knoten den Umschlag ungeöffnet weiter und zählt ihn als bearbeitet.
- Proben: Sammlung (Lügner, Leere, nur Erfragtes), Gruppen aus Teilen mit bewiesenen Lieferungen gemischt, Gruppensätze (Kürzen, zweimal Kürzen, Zurückrollen, Verdichten, Einfügen, Fassung 2); in `tests/verdichtung.rs` lädt eine Kopie ihre Geschichte ein zweites Mal nur aus Teilen (je Gruppe die letzten `k` Splitter, ein Lügner davor), setzt diese Datei ein und liefert danach dieselben Hashes und Beweise wie die Quelle.

### v0.143.1 (2026-12-05): Nur der vorderste Bereich wird doppelt angefragt (`myl-node` 0.143.1)

- 📌 **Befund (CI-Netzlauf von 0.14.0):** Der Neuling aus dem Abzug an der schlechtesten Leitung (200 ms, 5 % Verlust) bestätigte im Runner nicht in 1 500 s und lag 84 Blöcke zurück. Nachgestellt in Docker mit vier Kernen: Er verwarf 1 252 doppelt gelieferte Blöcke bei 1 282 nützlichen. Ursache: Nach zehn Sekunden galt jede Nachforderung als verloren und ging erneut hinaus; über diese Leitung braucht fast jede Lieferung von 128 KiB länger, und beide kamen an. Die Sperre überfälliger Gegenstellen aus 0.143.0 nahm ihm dazu Gegenstellen.
- Jetzt geht nach zehn Sekunden nur der Bereich, an dem die Kette hängt, ein zweites Mal hinaus (`NACHFASSEN_NACH`); die übrigen laufen bis zur Antwort, zum Scheitern oder zur Frist des Netzes. Die Gegenstelle des vordersten bleibt bis dahin ohne neue Anfrage.
- 📌 **Die eigentliche Quelle: späte Antworten der Hintergrundprüfung.** Mit der ersten Änderung verwarf der Neuling weiter rund 1 200 Blöcke bei 730 angenommenen. Die Prüfung ab Genesis gab eine Lieferung nach zehn Sekunden auf (`ABZUG_FRIST`) und fragte den Bereich neu; die späte Antwort fand keinen Eintrag mehr, lief in das gewöhnliche Nachholen, zählte dort als doppelt und löschte die laufende Nachforderung derselben Gegenstelle, die so ein zweites Mal hinausging. Jetzt bleibt eine Lieferung der Prüfung eingetragen bis zur Antwort, zum Fehlschlag oder zur Frist des Netzes; ein Fehlschlag gibt sie frei, und eine Gegenstelle mit überfälliger Nachforderung bekommt keine Anfrage der Prüfung. Probe `eine_langsame_hintergrundlieferung_bleibt_eingetragen`.

### v0.143.0 (2026-12-05): Gekürzte Geschichte, Archivform und Archivpflicht über alle Abschnitte, `--vollarchiv` (`myl-node` 0.143.0)

- ⚑ **H7, Speicher auf das Maß vor PQ:** An jedem Langzeitabzug kürzt die Kette ihre Datei bis zur letzten Langzeitgrenze, die mindestens die Sperrfrist zurückliegt und nicht über dem endgültigen Prüfpunkt steht; ganz bleiben die Zertifikate der Langzeitgrenzen, Anmeldungen und Block 1 (eine lernende Kette lernt aus ihm). `--vollarchiv` kürzt nie. Gekürzte Blöcke nur unterhalb eines Ankers (`zeugenlos_bis`: eigener Abzug, Anker des Netzes, in der Hintergrundprüfung die Sperrfrist vor dem Ziel; ein Zertifikat an einer Langzeitgrenze muss voll sein). **9.2:** Erzeuger ohne mitgeführten ML-DSA-Schlüssel, ausser auf lernenden Netzen.
- ⚑ **Konzept Archiv:** Die Splitter kodieren jede Gruppe in der kanonischen Archivform (📌 seit H7 hielten Knoten dieselbe Gruppe voll oder gekürzt und hätten verschiedene Teilwurzeln gerechnet), mit dem Code der Periode (`archivcode`). Teile vergangener Abschnitte liefert, wer die Blöcke hat (`teilstueck`), belegt gegen deren Teilwurzel; Nachrücker holen ihr Teil, gezogene alte Teile werden belegt (`ArchivAltteilBelegen`). Die Stimme der Kopien nennt die Grösse des Abschnitts. Unter der Untergrenze verfallener Geschichte dürfen auch Halter verdichten.
- 📌 **Verloren heisst nicht frei** (voller Netzlauf): Eine Nachforderung gilt nach zehn Sekunden als verloren, über die langsamste Leitung braucht eine Lieferung von 128 KiB aber länger. Der Bereich ging erneut hinaus, oft an dieselbe Gegenstelle, deren Leitung doppelt lud, bis die Anfrage nach 30 s scheiterte; der Neuling hielt Hunderte Blöcke im Voraus und wartete auf die Lücke davor (nach 600 s 80 Blöcke zurück). Jetzt geht der Bereich an eine andere Gegenstelle, und die überfällige bekommt nichts Neues, bis sie antwortet, scheitert oder die Frist des Netzes abläuft.
- Gemessen in den Proben: gekürzte Datei von 3 700 Blöcken über fünfmal kleiner, ab Genesis zum selben Zustand, über den Abzug hinaus gekürzt verworfen; an der zweiten Langzeitgrenze 1,73 auf 0,90 GB; Splitter 5 aus 23 bei 30 Berechtigten, Wiederherstellung aus 5 Teilen, Teile eines vergangenen Abschnitts aus den Blöcken. 📌 Befunde beim Bau: Die Gebühr hing an der vorliegenden Form; Block 1 einer lernenden Kette; die Probe-Konten laufen nach zwölf um (die Verdichtungsproben haben eigene Schlüssel).

### v0.142.2 (2026-12-04): Die Zweigsuche liest eine nach Bytes gekürzte Lieferung richtig (`myl-node` 0.142.2)

- 📌 **Befund der CI nach 0.142.1** (Gruppe `knoten` nach 60 Minuten abgebrochen) und lokal im Netzlauf des Prüfstands (`tests/netzlauf.rs`, 15 Knoten): Ein Knoten blieb zu Beginn von Epoche 2 134 Blöcke zurück. Die Zweigsuche verlangt bis zu 512 Blöcke und nahm „es kommt mehr“ nur bei einer vollen Lieferung an; seit die Gegenstelle auf 128 KiB kürzt (0.142.1), kommen davon rund 17. Damit gab sie einen längeren Zweig auf, bevor er die eigene Höhe überholte.
- Jetzt heisst eine Lieferung „mehr da“, wenn sie voll war **oder** die von der Gegenstelle gemeldete Höhe noch nicht erreicht ist; eine leere Lieferung beendet die Suche weiter. Belegt: Netzlauf des Prüfstands grün (vorher rot), Knoten 558 Proben grün, Prüfstand 306, Clippy ohne Befund.

### v0.142.1 (2026-12-04): Nachholen in kleinen Lieferungen über mehrere Gegenstellen (`myl-node` 0.142.1)

- 📌 **Befund aus dem Netzlauf (CI rot nach VERSION 0.13.0):** Seit ein leerer Block die Erzeugerunterschrift mit ML-DSA-87 trägt (rund 7,4 KB statt unter 200 Byte), war eine Nachholantwort bis 3,8 MB groß (512 Blöcke). Über eine Leitung mit 5 % Verlust (rund 20 KB/s je TCP-Verbindung) riss die Antwortfrist von 30 s, und ein zurückgefallener Knoten holte nie mehr auf.
- `LIEFERUNG_HOECHSTENS_BYTES` = 128 KiB (eigener Deckel, weit unter der Anfragegrenze), `BLOECKE_JE_ANFRAGE` = 16 (was das Nachholen verlangt; ausgeliefert wird weiter bis 512, die Zweigwahl braucht längere Spannen): Eine Lieferung passt ganz hinein, und bis zu vier Gegenstellen füllen lückenlos aufeinanderfolgende Bereiche, statt dass drei weit voraus holen. Die Hintergrundprüfung nach einem Abzug nutzt alle vier, solange vorn nichts nachzuholen ist (`hintergrund_zugleich`).
- Gemessen in Docker unter `tc netem` (kurzer Lauf): Ein Neuling holte 166 Blöcke in 34 s statt 232 in 64 s; der Neuling aus dem Abzug erreicht die Spitze. Proben angepasst.

### v0.142.0 (2026-12-04): Der Knoten stimmt, erzeugt und meldet sich mit beiden Schlüsseln, hybride Saat (`myl-node` 0.142.0)

- ⚑ `Konsensschluessel` hält einen `Schluesselbund`: BLS wie bisher, ML-DSA-87 aus demselben Ausgangsmaterial der Datei (Format unverändert, jede bestehende Datei trägt ihren ML-DSA-Schlüssel schon). Neu `pruefpunktstimme`, `erzeugerunterschrift`, `signiere_pq`, `kennschluessel`. Die Röhre (`aus_eingabe`) liest 128 Hexzeichen: Skalar und ML-DSA-Saat; nur der Skalar wird abgewiesen.
- ⚑ **Saatgeheimnis `v2`** aus der ML-DSA-Saat statt aus einer BLS-Signatur über eine feste Botschaft (die nach einem Bruch jeder hätte berechnen können).
- Stimmsatzdatei: fünftes Feld je `validator`-Zeile, der ML-DSA-87-Schlüssel; die Kennung folgt aus beiden. Wechselbelege tragen die ML-DSA-Unterschriften der Zertifikate. Der Saatdienst legt fest und deckt auf (E8b); die Kette mischt am Wechsel. Der Blockbauer zählt die Einheiten der Transaktion selbst (zwei Prüfeinheiten).
- ⚠️ **Größen:** Eine Transaktion wiegt rund 7,4 KB; beim heutigen Ziel des Grundpreises passen rund 106 Überweisungen in den Zielblock (vorher rund 500). Ein ganzer Satz passt nur bis rund 1 500 Mitglieder in eine Antwort von 4 MiB; ML-DSA-Schlüssel werden geteilt (`Arc`), Verweise beim Entfalten vervielfachen sie nicht. Beides beim Projektinhaber.
- Proben angepasst (Kennung, Format, Größen, Röhre) und neu: ohne ML-DSA-Schlüssel kein Validator, die ML-DSA-Saat kommt über die Röhre, vier Saatdienste bilden Festlegung, Aufdeckung, Mischung und `β`.

### v0.141.1 (2026-12-04): `snow` 0.10.2, `curve25519-dalek` 5.1.0, `pin-project-lite` 0.2.19 (`myl-node` 0.141.1)

- RUSTSEC-2026-0626 (`snow` 0.10.0: ein gescheiterter Schritt des Noise-Handschlags setzt den Chiffrierzustand nicht zurück; Folge ist eine Störung ohne Anmeldung und möglicherweise ein Leck des verschlüsselten öffentlichen Schlüssels), behoben mit 0.10.2; `snow` zieht dabei den neuen RustCrypto-Stapel (`aead` 0.6, `aes-gcm` 0.11, `chacha20poly1305` 0.11) unter libp2p nach.
- RUSTSEC-2026-0620 (`curve25519-dalek`, Rechenfehler im AVX-512-Zweig): unter libp2p 5.0.0 auf 5.1.0; für 4.1.3 gibt es keine behobene Fassung, sie steht mit Begründung als einzige Ausnahme in `deny.toml` (betroffen nur mit nightly, gebaut wird stabil).
- `pin-project-lite` 0.2.17 ist zurückgezogen (wie alle Fassungen vor 0.2.19), cargo-deny war damit rot; jetzt 0.2.19.
- Dazu ML-KEM-1024 über `myl-siegel` 0.5.0 (NETWORKING 0.31.0); Proben ohne Netz gegen das Lager grün.

### v0.141.0 (2026-11-26): Kapazität aus gemessener Leistung und Takt, abgebuchte Credits als Pässe, ein Plan je Abschluss (Funde 732 und 733, `myl-node` 0.141.0)

- **Anlass:** Im langen Auftragslauf vom 2026-11-25 (zwei Pods des 35B, Epoche 24 min) stieg der Credit-Preis mit einem einzigen Kunden in jeder Epoche am Deckel, von 88 auf 311. Nachgerechnet: Selbst die abgebuchten Credits allein (rund 16 600 je Epoche) lagen beim 2,3-Fachen der Kapazität, mit der die Kette rechnete (2 × 3 600 Pässe). ⚑ Festlegung des Projektinhabers vom 2026-11-26: Die Regel bleibt (Whitepaper 5.4, gekaufte Credits sind Nachfrage), die Kapazität wird gemessen.
- **Fund 732:** `vtfe_vorepoche` zählt abgebuchte Credits, also Pässe, und ging unverändert gegen eine Kapazität in vTFE-Einheiten. Die bestätigte Nachfrage erschien eine Million Mal zu klein: Trainingsmenge (Kap. 7.1), Trainingsabgabe und Auslastungsboden sahen immer null, der Preis nur die Käufe. Derselbe Fehler wie Fund 714 auf dem zweiten Weg; umgerechnet wird wie dort, wo verglichen wird (`trainingsplan_der_laufenden_epoche`).
- **Die Kapazität einer Epoche** ist jetzt `kapazitaet_je_pod`: die Leistung des Netzes je Pod und Sekunde (`Netz::pod_leistung_vtfe_je_s`) mal der Dauer einer Epoche im Takt dieses Laufs, halbiert, weil jedes Segment von zwei Pods gerechnet wird (Kap. 4.4 und 5.3). Der Takt kommt aus `--blocktakt` oder dem Netz (`Kette::takt_setzen`, auch für die Prüfung im Hintergrund), nie aus dem Zeitstempel eines Blocks. Die Probekette behält die Vorgabe der Governance (ein Pass je Sekunde, `POD_LEISTUNG_VORGABE`); `test-int4` rechnet mit 11,9 Pässen je Sekunde, gemessen im Lauf vom 2026-11-25, eine Untergrenze.
- **Fund 733, sichtbar erst durch Fund 732:** Der Abschluss einer Epoche rechnete ihren Trainingsplan für die Modellfassung und den Trainingsstand neu, und zwar nach der Ausschüttung, die die Nachfrage schon in die Vorepoche gerollt hatte. Das war der Plan einer Epoche, die es nie gab; solange die Auslastung immer null war, kam derselbe heraus. Mit echter Auslastung verlor ein Paar, das trainiert hatte, seine Wirkung auf die Fassung (die verzahnte Simulation des Testclients fiel an Station 7). Jetzt gilt der eine Plan von vor der Ausschüttung bis zum Ende des Abschlusses. Probe `der_abschluss_haelt_den_plan_der_abgelaufenen_epoche`, Gegenprobe mit der alten Neuberechnung rot.
- 📌 Noch offen und nicht geändert: Der Preis nimmt die bestätigte Arbeit aus demselben Plan, also die der Epoche vor der abgelaufenen; die Käufe kommen aus der abgelaufenen. Die Käufe tragen den Preis (sie umfassen das Abgebuchte), die Verzögerung trifft nur den kleineren Zweig.
- ⚠️ **Konsensrelevant:** Preis, Trainingsplan und Abgabe ändern sich ab dem ersten Epochenwechsel. Alle Knoten eines Laufs brauchen denselben Takt (wie bisher); wer mit einem anderen neu startet, rechnet am nächsten Wechsel eine andere Wurzel und hält an.
- Proben: `abgebuchte_credits_der_vorepoche_sind_auslastung` (Gegenprobe ohne die Umrechnung rot), `die_kapazitaet_folgt_leistung_takt_und_redundanz`, `die_vorgabe_der_leistung_folgt_der_governance`, `ein_einzelner_kunde_hebt_den_preis_nur_leicht` (der Lauf nachgerechnet: Auslastung knapp unter eins, Schritt unter 4 %; mit der alten Kapazität der Deckel, über 21 %).

### v0.140.3 (2026-11-26): Die Zusage reist mit dem Lauf (Fund 731, `myl-node` 0.140.3, mit GATEWAY 0.17.0)

- Der Schlüssel von Fund 727 (Kontrakt, Deckel, Prompt) trägt die Zusage absichtlich nicht: Ein neuer Anlauf nach einem Nachkauf sagt mehr zu und soll trotzdem auf die laufende Rechnung warten. Deshalb wusste die Tür nicht, dass ein übernommenes Ergebnis an der kleineren Zusage des alten Laufs gekürzt war (GATEWAY 0.17.0). Jetzt hält `Einmal` je Lauf auch dessen Zusage, und `an_der_zusage_gekuerzt` setzt `Rechenergebnis::gekuerzt` gegen sie. Gemessen im langen Auftragslauf: Sitzung 7 und 13 (483 und 489 neue Token mitten in einem `write_file`) gingen an die Anläufe 8 und 15.
- Probe `gekuerzt_heisst_an_der_zusage_des_laufs` mit den Zahlen aus dem Lauf (an der Zusage des Laufs gekürzt, gegen die größere nicht, ein Token davor nicht).

### v0.140.2 (2026-11-25): Die CI gibt den Kisten unter Linux 60 statt 40 Minuten (`myl-node` 0.140.2)

- Der Auftrag „Kisten knoten (Linux)“ (Clippy und Proben von `myl-node` und `myl-testclient`, danach der Konformitätswert unter x86_64) brauchte im Lauf zu 0.140.0 38:52 Minuten und wurde im Lauf zu 0.140.1 nach 40 Minuten abgebrochen, im letzten Schritt und ohne rote Probe; die Proben der Prüfer und des Abbruchs (Funde 729 und 730) hatten ihn über die Grenze geschoben. `timeout-minutes` der Kisten-Matrix in `.github/workflows/ci.yml` steht jetzt bei 60, wie bei den Plattformaufträgen. Am Code des Knotens hat sich nichts geändert.

### v0.140.1 (2026-11-25): `url` 2.5.9 wegen RUSTSEC-2026-0592 (`myl-node` 0.140.1)

- Die Sperrdatei hebt `url` von 2.5.8 auf 2.5.9 (mit `form_urlencoded` 1.2.3): `Url::origin()` rief sich bei verschachtelten `blob:`-Adressen ohne Grenze selbst auf und konnte den Stapel sprengen (RUSTSEC-2026-0592 vom 2026-11-20), und cargo-deny war damit rot. `url` kommt über `myl-net` herein; der eigene Code ruft `origin()` nicht auf. Geändert hat sich nur die Sperrdatei, mit `myl-net` 0.30.1.

### v0.140.0 (2026-11-25): Ein Prüfer rechnet eine Sitzung einmal und der Reihe nach, und eine Rechnung ohne Wartenden fällt (Funde 729 und 730, `myl-node` 0.140.0)

- **Fund 729, im langen Auftragslauf vom 24. November:** Knoten k8 wurde
  nach drei Stunden von aussen beendet (`-9`, Speicher). Als Prüfer bekam er
  2 615 Ziehungen aus fünf Sitzungen der Epoche 1, fragte für jede bei allen
  vier Mitgliedern nach dem Verlauf (10 460 Anfragen, die Antworten je bis
  9 MB) und startete für jeden Verlauf eine eigene Rechenaufgabe: 143
  Rechnungen des 35B zugleich, eine dauerte bis 2,8 Stunden, und die Pods
  rechneten daneben achtmal langsamer. Alle drei Aufträge endeten ohne
  Merkmal an der Tür.
- **Je Pod ein Verlauf zur Zeit, der späteste zuerst**
  (`verlaeufe_waehlen`, `VERLAUF_WARTEN` 600 s): Im Bündel stehen die
  Positionen einer Sitzung in Folge, der Verlauf zur spätesten Ziehung trägt
  also alle früheren derselben Sitzung.
- **Ein Verlauf trägt die früheren Ziehungen seiner Sitzung**
  (`mitgetragen`): dasselbe Bündel, das Segment im Verlauf, die Bindung über
  den Anfang. Sie werden mit ihm nachgerechnet, in einem Durchgang
  (`myl_verifier::verlauf_nachrechnen_bis`), und für sie geht keine Anfrage
  mehr hinaus.
- **Eine Rechenaufgabe, ein Verlauf nach dem anderen**
  (`nachrechnen_der_reihe_nach`); die Laufzeit rechnet ohnehin auf allen
  Kernen. Ein Schiedsbeleg je Abweichung wird einmal gerechnet, höchstens
  `BELEGE_JE_DURCHGANG` (64) je Durchgang, so viele, wie der Knoten hält.
- **Die Grenze von 256 beim Nachgerechneten ist fort** (wie Fund 728 beim
  Gefragten): Sie warf bei über 2 000 offenen Fällen Nachgerechnetes
  hinaus, und die Antwort des nächsten Mitglieds liess denselben Fall noch
  einmal rechnen (im Lauf mehrfach zu sehen).
- **Fund 730: Eine Rechnung ohne Wartenden fällt** (`einmal`): Geht der
  Wartende und übernimmt niemand binnen `AUFHEBEN` (180 s), wird sie
  abgebrochen, samt der Leitung zum Ortsdienst, der die Sitzung dann
  anhält (`myl-pod` 0.67.0). Eine Rechnung, die nicht zur Übernahme steht,
  fällt sofort mit ihrem Wartenden. Bis hierher rechnete sie zu Ende.
- **Proben:** `knoten::pruefer_tests` (Wahl je Pod, Mitgetragenes) und
  `einmal::tests::eine_rechnung_ohne_wartenden_faellt_nach_der_aufbewahrung`;
  die Gegenprobe ohne Abbruch ist rot.

### v0.139.0 (2026-11-24): Das Relais des eigenen Pods hat Vorrang und scheitert nur für sich, die Tür rechnet eine Anfrage einmal, und ein Prüfer fragt jeden Fall einmal (`myl-node` 0.139.0)

- **Fund 720, im Auftragslauf vom 24. November:** Im Torknoten standen die
  Stapel des Koordinators hinter mehr als 600 Spuranfragen der eigenen
  Stichprobe an dasselbe Mitglied und wurden als „voll“ abgewiesen
  (Stau-Bild `Spur:16:5:256`); die Runde ging verloren, der Auftrag wurde
  neu gerechnet, und die Epoche endete darüber im Auftrag.
- **`relais_bedienen` schickt mit `NodeCommand::AnfrageVorrang`**, was die
  Relaisleitung des eigenen Pods weiterreichen lässt: Rechnen der Shards,
  Spurablagen ganz und in Stücken, Bündel, Übernahme durch die Reserve,
  Differenzbeweis. Alles andere bleibt ohne Vorrang; die Schlange in
  `myl-net` 0.30.0 fasst jetzt die ganze Stichprobe.
- **Fund 721: Ein Fehlschlag traf alle Relais zu einem Mitglied.** Scheiterte
  irgendeine Anfrage an ein Mitglied, mit dem ein Relais offen war, brach
  der Knoten alle Relais zu ihm ab (der Fehlschlag trug nicht, welche
  Anfrage es war), auch einen Stapel, den dessen Shard gerade rechnete. Im
  zweiten Kurzlauf vom 24. (wohl auch am 23., der Auslöser von Fund 719) traf es
  den Lügner, an dem viele Anfragen scheitern: „unexpected end of file“, die
  Runde verloren. Dazu verschluckte dieser Zweig eine gescheiterte
  Zeitprobe an ein solches Mitglied, die dann nicht als Abweisung zählte.
  Jetzt trägt jede Relaisanfrage den Zweck `ZWECK_RELAIS | kennung`, und nur
  das Relais mit dieser Kennung scheitert; der Differenzbeweis hat
  `ZWECK_DIFFERENZ`. Probe `der_zweck_eines_relais_nennt_genau_dieses`.
- **Fund 727: Dieselbe Anfrage an der Tür heißt eine Rechnung** (neu
  `einmal.rs`, `Ortsweg::rechne`). Die Tür wartet höchstens `TUERFRIST`
  (540 s) auf den Ortsdienst und meldet dann 502; der Klient setzt nach 15 s
  neu an. Der Ortsdienst rechnete die erste Anfrage weiter, und jeder neue
  Anlauf begann dieselbe Runde noch einmal: Im achten Kurzlauf vom 24.
  rechneten Sitzung 4, 5 und 6 mit derselben Eingabe gleichzeitig. Jetzt
  läuft die Frage an den Ortsdienst je Schlüssel (Kontrakt, Deckel, Prompt;
  `anfrageschluessel`) als eigene Aufgabe, höchstens `LAUF_HOECHSTENS`
  (drei Türfristen). Ihr Ergebnis geht an genau einen: Wer mit demselben
  Schlüssel kommt, nachdem der Wartende in die Frist lief und ging,
  übernimmt sie, solange sie läuft oder ihr Ergebnis noch `AUFHEBEN`
  (180 s) liegt; ausgeliefert ist vergessen, und dieselbe Frage danach (oder
  während ein anderer noch wartet) ist eine eigene Anfrage. Abgebucht wird
  beim Anlauf, der ausliefert, also einmal (Fund 717). 📌 Die erste Fassung
  gab ein Ergebnis 180 s lang an jeden mit demselben Schlüssel; die Probe
  `gesamtlauf` im Testclient fand es („zwei Anfragen teilten sich ein
  Segment“, also eine Rechnung, zweimal abgebucht). Proben `einmal` (2: zwei
  Anfragen rechnen zweimal, auch nacheinander; ein neuer Anlauf nach der
  Frist übernimmt die laufende, ein nicht abgeholtes Ergebnis liegt nur die
  Aufbewahrung lang), Gegenprobe der ersten Fassung rot („zweimal
  gerechnet“).
- ⛔️ **Fund 728: Ein Prüfer fragte denselben Fall immer wieder.** Was er
  schon gefragt hatte (`verlauf_gefragt`), hielt eine Grenze von 256 Fällen;
  im langen Auftragslauf vom 24. hatte ein Prüfer über 2 000 offene. Jeder
  Durchlauf warf die ältesten hinaus, fragte sie bei allen Mitgliedern neu
  an und verdrängte dabei andere, und Antworten zu einem hinausgeworfenen
  Fall wurden verworfen. Gemessen bei k5: 47 639 Verlaufsanfragen zu 2 211
  Fällen in rund 2,5 h, je Fall im Mittel 21, bis 92, je Antwort rund 6 MB
  (zusammen 276 GB gebaut); die Knoten belegten 1 082 % CPU, die Shards
  140 %, und eine Runde mit 3 934 Token passte nicht mehr in eine Epoche
  von 24 min. Seit Fund 720 kamen diese Anfragen an; vorher fiel der größte
  Teil am Stau weg. Jetzt werden `verlauf_gefragt` und `nachgerechnet` (das
  bis hierher ohne Grenze wuchs) auf die offenen Prüfaufträge beschnitten
  (`gefragt_beschneiden`). Dazu hält der Knoten mehrere fertige Verläufe
  für Prüfer bereit statt einen (`VERLAUFAUSGABE_HOECHSTENS_BYTES`,
  64 MiB): Mit einem baute jedes Stück eines anderen Falls den ganzen
  Verlauf neu. Probe `bei_mehr_als_256_offenen_faellen_wird_keiner_zweimal_gefragt`,
  Gegenprobe mit der alten Grenze rot (`[300, 44, 44]` statt `[300, 0, 0]`).

### v0.138.0 (2026-11-23): Die Spurablagen liegen auf der Platte (`myl-node` 0.138.0)

- **Neu `spurlager.rs`:** je Bündel eine Datei unter `<kette>.spuren/`
  (ohne Kettendatei im Protokollverzeichnis), im Speicher nur der Index und
  die zwei zuletzt gelesenen; aufgehoben werden die Ablagen der letzten drei
  Epochen, höchstens 16. Nach einem Neustart liest der Knoten den Index aus
  den Dateinamen. Bis hierher lagen bis zu 32 Ablagen im Arbeitsspeicher.
- **Eingehende Stücke direkt in eine Datei** (`Plattenstuecke`, dieselben
  Regeln wie `Belegstuecke`, Abdruck fortlaufend gerechnet); die Grenze ist
  `myl_types::spurablage_hoechstens_bytes` der Ebenenzahl des Netzmodells
  (beim Netzmodell rund 133 MiB statt 64 MiB), höchstens vier zugleich
  (`ABLAGEN_ZUGLEICH`, bis hierher acht im Speicher). Eine fertige, geprüfte
  Ablage wird umbenannt, nicht neu geschrieben.
- Das Lesen geschieht im Takt des Knotens; gemessen am Deckel (100 000
  Segmente, 138 MB) 34 ms, nur nach einem Neustart oder bei mehr als zwei
  gefragten Ablagen, denn eine eben abgelegte liegt schon im Speicher.
- Proben: `spurlager` (3: wiederfinden auch nach dem Neustart, Räumen nach
  Epochen und Anzahl, Stücke mit denselben Regeln und gelöschtem
  Zwischenstand).

### v0.137.0 (2026-11-23): Der Stau im Protokoll (`myl-node` 0.137.0, NETWORKING 0.29.0)

- **Zeile `stau`:** an welche Gegenstelle, wie viele eigene Anfragen
  unterwegs sind, und je Art (Name der Variante von `Nachforderung`, aus
  `nachschub::ARTEN`) Anzahl, Alter der ältesten in ms und Wartende, als
  `Art:Anzahl:ms:wartend`. Probe `die_arten_stehen_in_der_reihenfolge_der_varianten`
  hält die Namen an der Reihenfolge der Varianten.
- **Fund 715, Nachtrag:** Auch eine volle Warteschlange von `myl-net` ist
  ein Stau (`ist_staufehler` nimmt `myl_net::stau::ist_stau`); sonst fragte
  der Nachschub wieder ohne Pause nach. Im zweiten Kurzlauf vom 23. lagen
  noch 17 880 solche Zeilen bei einem Knoten.

### v0.136.1 (2026-11-20): Ein Stau auf der eigenen Verbindung ist keine Weigerung (Fund 715)

- **Gefunden im Auftragslauf mit dem 35B:** „max sub-streams reached“ heißt,
  alle `MAX_ANFRAGEN_ZUGLEICH` Plätze für Anfragen auf der eigenen
  Verbindung sind belegt; die Anfrage kam nie hinaus. Zwei Folgen:
  1. Eine gescheiterte Nachforderung fragte sofort die nächste Gegenstelle,
     die ebenso scheiterte: rund 11 000 Protokollzeilen je Sekunde, 1,17 GB
     in einer Stunde, Rechenzeit, die dem eigenen Shard fehlte. Jetzt gilt
     die Gegenstelle für `LEER_SPERRE` (30 s) als belegt, wie eine, die eben
     nichts hatte.
  2. Eine Zeitprobe, die am eigenen Stau scheiterte, zählte wie eine
     Weigerung des Gemessenen; ein ehrlicher Miner bekam ein Zeugnis. Jetzt
     zählt sie nicht und wird später neu gestellt, wie ein Wählfehler
     (Fund 674).
- `ist_staufehler` erkennt den Text der Bibliothek; die Probe
  `der_text_steht_so_in_der_bibliothek` liest ihn aus der Quelle von
  `libp2p-request-response` im Lager und schlägt an, wenn ein neuer Stand
  ihn ändert.
- Proben: `knoten::stau_tests` (2).

### v0.136.0 (2026-11-19): Anker über Neustarts, AS-Zuordnung, Fühler im Protokoll (A9)

- **`--asmap <datei>`:** die AS-Zuordnung des Betreibers (eine Zeile
  `<präfix>/<länge> <AS>` je Präfix, wie `table.txt` von bgp.tools); dann
  hält der Knoten höchstens zwei ausgehende Verbindungen je AS statt je /16
  (NETWORKING 0.28.0). Eine unlesbare Datei ist ein Startfehler; die Zeile
  `asmap` nennt die Zahl der Präfixe.
- **Ankerdatei** `<schlüsseldatei>.anker` (also `knoten.anker` neben
  `knoten.key`): Beim Start wählt der Knoten die Anker des letzten Laufs
  zuerst (`anker_gewaehlt`), in jeder Aufnahme sichert er die aktuellen,
  wenn sie sich geändert haben (`anker_gesichert`). Ohne Kandidaten bleibt
  die alte Datei stehen. Mit `--ohne-kette` keine Datei.
- Zeile `fuehler` (Gegenstelle, gelungen, Grund) für jeden Fühler.
- **GolemOS-Gleichheit:** `tests/golemknoten.rs` meldete, dass `golem-knoten`
  kein Netz und Port 4001 übergab (GolemOS 0.8.2), und hält jetzt `--netz`,
  `--zeugen-bereithalten` und Aufnahme 60 fest.
- Proben: volle Sammlung 537, rot zuerst nur die zwei Gleichheitsproben von
  GolemOS (behoben, grün); Clippy grün.

### v0.135.1 (2026-11-19): Der Einstiegsknoten unter Linux als Dienst

- „Betreiben“ hat einen neuen Abschnitt **„Ein Einstiegsknoten unter Linux,
  als Dienst“**: bauen, Zeile für den Startsatz, einrichten mit
  `NODE/myl-server/einstieg-einrichten.sh`, Firewall, Router, dynamisches
  DNS, die eigene Adresse fürs Release, prüfen, aktualisieren. Dienst und
  Skript liegen unter `NODE/myl-server/` (dort 0.3.0, mit den Funden
  Netlink und fehlendem Netz im NixOS-Modul).
- Proben: fünf neue in `tests/serverzuschnitt.rs` (Unit gegen Aufrufparser,
  Zuschnitt, Startgrenze, Härtung gleich wie das Modul samt Netlink, Skript
  gegen Unit). Am Knoten selbst nichts geändert.

### v0.135.0 (2026-11-19): Erst aufholen, dann erzeugen; ohne Mesh weiter warten; Atteste ohne Strafe

- ⛔️ **Befund der Generalprobe behoben:** Ein Validator, nach zwei Minuten
  Pause neu gestartet, erzeugte 1,4 s nach dem ersten Kontakt in seinem
  gezogenen Slot Block 151 auf seinem alten Kopf, während das Netz bei 198
  stand; er hatte noch keinen fremden Block gehört. Alle wiesen ihn ab, der
  Slot ging verloren. Dieselbe Klasse wie der Startwettlauf der Probekette
  (0.125.0), dort über das Lernen des Erzeugers geschlossen.
- ⚑ **`Knoten::aufholen_steht_aus`** (Regel in `Aufholen::urteil`): Auf
  einem Netz mit Startsatz erzeugt ein Knoten nach dem Start erst, wenn
  seine Kette seit dem Start gewachsen ist (das kann nur ein fremder Block
  gewesen sein) oder seit dem ersten Kontakt `AUFHOLEN_SLOTS` (fünf) Slots
  ohne fremden Block vergangen sind; dann ruht das Netz, etwa beim ersten
  Block oder wenn alle zugleich neu starten. In beiden Fällen nur, wenn er
  keinen höheren Kopf gehört hat als den eigenen (er holt sonst noch auf),
  und höchstens `AUFHOLEN_HOECHSTENS_SLOTS` (150, fünf Minuten) lang. 📌 Die
  erste Fassung prüfte die gehörte Höhe den ganzen Lauf über; kritisch
  nachgeprüft setzte das einen Validator aus, solange eine Behauptung hängt
  (etwa von einer Gegenstelle auf einem verworfenen Zweig). Vorbild: Blocksync
  in CometBFT (erst aufholen, dann in den Konsens) und der
  Doppelgängerschutz der Ethereum-Validatoren (nach dem Start eine Weile
  nur zuhören). Ohne eigene Höhenabfrage im Protokoll gilt die Regel
  passiv. Die Probekette bleibt außen vor; sie lernt ihren Erzeuger aus
  Block 1, und ihre Proben bauen auf Zuruf.
- Fünf Slots: Laufen drei von vier gleich schweren Validatoren, bleibt ein
  Slot mit Wahrscheinlichkeit ein Viertel ohne fremden Block, fünf in Folge
  mit rund einem Promille. Im Testnetz kostet das nach einem Neustart oder
  am ersten Block zehn Sekunden.
- Anleitung: Im geschlossenen Testnetz kommt das Netzmodell als Kopie vom
  Projekt, der Bau aus den Gewichten bleibt der zweite Weg (Entscheidung
  des Projektinhabers vom 2026-11-19); geprüft wird beides über den Abdruck.
- Protokoll: `erzeugung_wartet` (Grund, Höhe, gehörte Höhe, Slot) einmal je
  Wartezeit, `erzeugung_frei` danach.
- 📌 **Die Zahl der Gegenstellen nur, solange die Regel gilt:** Die erste
  Fassung fragte in jedem eigenen Slot `peers()` beim Netzprozess an, auch
  auf der Probekette. Unter Last verzögerte das die Erzeugung; im Netzlauf
  des Testclients (`der_netzbetrieb_traegt_mit_ungleichen_pods_und_stolpersteinen`)
  streckten sich die Epochen, und die Zeitprobe meldete den Lügner zweimal
  hintereinander nicht bis zum Ende der übernächsten Epoche. Jetzt nur noch
  auf einem Netz mit Startsatz und bis zum Aufholen; die Probe ist danach
  zweimal grün (345 und 358 s statt über 1 000).
- ⛔️ **Ohne Mesh weiter warten statt beenden** (nachgestelltes Testnetz,
  2026-11-19): `starte_konsens` beendete den Knoten mit Rückgabe 1, wenn nach
  60 s kein Mesh für den Konsens stand. Ein Validator, nach einem Neustart
  ohne Mesh, holte eine Minute lang Blöcke nach und war dann still weg. Jetzt
  wartet er weiter, je 60 s mit einer Zeile, und beginnt die Runde, sobald
  das Mesh steht; die Ereignisschleife läuft dabei weiter.
- ⚑ **Latenz-Atteste unbekannter Aussteller sind nicht beurteilbar**
  (`ProtokollValidator::nicht_beurteilbar`, NETWORKING 0.27.0): nicht
  weitergereicht, aber ohne Strafe. Vorher verwarf jeder Knoten sie mit
  Strafe; im nachgestellten Testnetz (Testverkehr, ohne `--teilnehmer`)
  kannte niemand einen Aussteller, und die Meshes aller Topics zerfielen.
  `myl mining` verschickt keine Atteste, im Betrieb hätte dieser Weg also
  nicht ausgelöst; der Abbruch ohne Mesh dagegen schon, denn ein Mesh kann
  auch aus anderen Gründen ausbleiben. Die Zeile `attest_verworfen` nennt
  jetzt den Grund `nicht-beurteilbar`.
- Proben (`knoten/aufholen_tests.rs`): der Fall der Generalprobe, ein
  ruhendes Netz, hinter dem gehörten Kopf und die Probekette. Gegenlauf
  (300 s, vier Validatoren, Ausfall nach 120 s für 60 s): Der zurückgekehrte
  wartete bei Höhe 54 und erzeugte ab Höhe 80; keine Höhe mit zwei Blöcken
  (vorher eine). Der erste Block kam nach zehn Sekunden Warten.
- Anleitung („Betreiben“, „Nach dem Start“): Nach einem Neustart erzeugt
  ein Validator erst, wenn er aufgeholt hat; ein Prüfpunkt kommt alle 150
  Blöcke und gilt als bestätigt, wenn der nächste gerechtfertigt ist, also
  nach fünf bis zehn Minuten.

### v0.134.1 (2026-11-18): Der Kopf ist die Anleitung für Betreiber; Generalprobe des Testnetzes

- **Neuer Kopf** für Nutzer, Betreiber und Entwicklung, mit dem Abschnitt
  **„Betreiben“**: die beiden Netze und was ihre MYL gelten, die Rollen,
  Hardware, Einrichten und signiertes Aktualisieren, das Netzmodell (bauen
  oder kopieren, der Abdruck prüft beides), Miner über `myl mining`, der
  Startsatz samt `myl mining stimmsatzzeile` (CLIENT 0.246.0), ein
  Einstiegsknoten mit Ports, Weiterleitung und dynamischem DNS, Betrieb und
  Rückmeldung. „So arbeitet der Knoten“ fasst den alten Abschnitt „Was der
  Knoten heute ist“ zusammen.
- Berichtigt, weil überholt: Die Benutzung nannte `--genesis` und
  `--genesiszeile` (heute `--stimmsatz` und `--stimmsatzzeile`); „Ein Block
  kennt seine eigene Höhe nicht“ stimmt seit dem 2026-08-27 nicht mehr (der
  Blockkopf trägt die Höhe); die Struktur nannte elf von 39 Modulen und
  `genesis.rs`, das es nicht mehr gibt. Der Abschnitt über die Entstehung
  der Komponente am 2026-08-24 entfällt; er steht in den Einträgen unten.
- 📌 **`start` im Startsatz ist kein Startzeitpunkt der Kette**, sondern der
  Bezug für die Vertrauensfrist (`wechsel::einstieg_pruefen`); erzeugt wird
  ab dem ersten Knoten. So steht es jetzt in der Anleitung.
- ✅ **Generalprobe `test-int4` auf einer Maschine** (Freigabebau, 720 s):
  vier Validatoren mit eigenem Startsatz, einer mit `--erzeuger` wie ein
  Einstiegsknoten, drei wie Miner über `--konto` ohne `--erzeuger`, Einstieg
  über `/dns4/localhost`, dazu ein Knoten außerhalb des Satzes. Nach 300 s
  fiel ein Validator aus und kam nach 120 s mit seiner Kette zurück. Am Ende
  alle fünf bei Höhe 347 mit derselben Zustandswurzel, Erzeuger 83, 91, 87
  und 87 Blöcke, Prüfpunkt 150 bestätigt und 300 gerechtfertigt, auch über
  den Ausfall (drei von vier Gewichten tragen). ⚠️ **Befund:** Der
  zurückgekehrte Validator erzeugte in seinem ersten gezogenen Slot einen
  Block auf seinem alten Kopf (Höhe 151, das Netz stand bei 198); alle
  wiesen ihn ab, danach holte er auf. Kein Schaden, ein verlorener Slot;
  die Behebung (erzeugen erst auf dem gehörten Kopf des Netzes) folgt.
- Am Code nichts geändert.

### v0.134.0 (2026-11-18): Der Startsatz kommt mit dem Release

- ⛔️ **Fund:** `myl mining` gab dem Knoten nie `--stimmsatz` mit, und jedes
  Netz außer der Probekette startet ohne Stimmsatzdatei nicht. Ein Miner kam
  über den Klienten also in kein Testnetz; gefunden beim Entwurf der
  Anleitung für Betreiber.
- ⚑ **`Netz::stimmsatz`**: der Text einer Stimmsatzdatei je Netz, mit dem
  Release ausgeliefert und damit vertraut wie Einstiegsliste und Anker (das
  Release trägt die Signatur des Freigabeschlüssels). Ohne `--stimmsatz`
  legt der Knoten ihn als `<netz>.stimmsatz` neben seine Schlüsseldatei und
  nimmt ihn (`Netz::stimmsatz_ablegen`, aufgerufen in `main.rs` vor der
  Vorgabe für den Konsensschlüssel, damit er sich wie ein Satz von der
  Kommandozeile verhält). Ein unlesbarer Satz oder einer für ein anderes
  Netz hält den Start an. Der Klient braucht dafür nichts.
- **`test-int4` bringt noch keinen mit**: Wer im Startsatz steht, entscheidet
  der Projektinhaber. Bis dahin sagt die Meldung beim Start auch das („dieses
  Release bringt für das Netz keinen Startsatz mit“).
- Proben `jeder_startsatz_im_release_ist_lesbar_und_gehoert_zu_seinem_netz`
  (greift mit dem ersten Satz, verlangt auch `start`, A43) und
  `der_startsatz_aus_dem_release_wird_abgelegt` (mit Gegenproben: ohne Satz
  keine Datei, ein Satz für ein anderes Netz abgewiesen). Von Hand geprüft:
  ohne Satz die neue Meldung; mit vorübergehend eingesetztem Satz aus vier
  Schlüsseln liest der Knoten „4 Validatoren, Gesamtstake 400“, legt die
  Datei ab und startet den Konsens; mit einem einzigen Validator weist die
  Prüfung der Datei ihn ab (ein Drittel oder mehr in einer Hand).

### v0.133.2 (2026-11-18): Clippy der CI wieder grün

- **Kein Verhalten geändert.** Der Zwischenspeicher der eigenen Anteile im
  Saatdienst (seit 0.133.0) hatte den Typ `BTreeMap<u64, ([u8; 32],
  Vec<(u64, Skalar)>)>`; Clippy (`type_complexity`) weist ihn ab, und mit
  `-D warnings` fielen die drei Jobs der CI, die `myl-node` prüfen (Linux,
  macOS, Windows). Der Wert hat jetzt einen Namen, `EigeneAnteile`.
- 📌 Die Prüfung vor dem Commit hatte den Fehler im Protokoll, meldete aber
  Rückgabe 0: Die Zeile schrieb `rc=$?` hinter ein `$(date)` im selben
  `echo`, und die Ersetzung setzt `$?` neu. Den Rückgabewert also erst
  sichern (`r=$?`), dann schreiben.

### v0.133.1 (2026-11-18): Die Proben von `kette.rs` und `knoten.rs` in eigenen Dateien

- **Kein Verhalten geändert.** Das Probenmodul `tests` von `kette.rs`
  (5 596 Zeilen, fast die Hälfte der Datei) liegt jetzt in `kette/tests.rs`,
  die sieben Probenmodule am Ende von `knoten.rs` (810 Zeilen) unter
  `knoten/`. Sie bleiben Kindmodule und sehen dieselben Namen. Verschoben
  mit einem Skript, das nur außerhalb mehrzeiliger Zeichenketten ausrückt;
  gegen das Original Zeile für Zeile verglichen (nur die Einrückung
  anders, eine Zeile in einer Zeichenkette unverändert), dieselbe Zahl an
  Proben. `kette.rs` hat damit 6 253 statt 11 848 Zeilen, `knoten.rs` 9 200
  statt 10 003. In den verschobenen Kommentaren sind vier Gedankenstriche
  durch Doppelpunkt, Punkt, Klammer und Komma ersetzt.

### v0.133.0 (2026-11-18): Der Saatdienst teilt je Runde aus (Fund A51)

- ⛔️ **Das Polynom kommt aus `saat::ableitungskontext`** (CONSENSUS 0.91.0),
  nicht mehr aus dem öffentlichen Kontext allein. Nach einem Zweigwechsel
  mit anderer Sitzvergabe ist es ein unabhängiges Polynom.
- **Die Zwischenspeicher des Dienstes hängen am Inhalt.** Die Prüfung einer
  Austeilung gilt je (Epoche, Austeiler, Abdruck aus Bindung, Chiffren an
  den eigenen Sitzen und deren Nummern); 📌 vorher je (Epoche, Austeiler),
  und nach einem Zweigwechsel galt ein Ergebnis vom anderen Zweig. Das
  hätte eine unnötige Beschwerde auslösen können, und auf die hin legt ein
  ehrlicher Austeiler einen Wert offen. Die eigenen Anteile gelten nur für
  den Schlüssel, aus dem sie gebildet sind (Abdruck des Saatschlüssels).
- Probe `nach_einem_zweigwechsel_wird_neu_geprueft`; Gegenprobe am Code: mit
  dem Schlüssel (Epoche, Austeiler) allein bleibt die Beschwerde aus.

### v0.132.0 (2026-11-17): Der Credit-Preis sieht die gekauften Credits als vTFE (Fund 714)

- 📌 **Fund 714:** `preis_auslastung` verglich die in der Epoche gekauften
  Credits mit der Pod-Kapazität in vTFE-Einheiten (3,6 Mrd. je Epoche, rund
  eine Million Einheiten je Segment). Ein Credit ist ein Vorwärtspass, also
  ein TFE; die Nachfrage aus Käufen erschien eine Million Mal zu klein, und
  der Preis folgte nur der bestätigten Arbeit.
- ⚑ **`nachgefragte_vtfe`** rechnet die Käufe in vTFE-Einheiten um
  (`myl_tokenomics::VTFE_UNITS_PER_TFE`). Entscheidung des Projektinhabers vom
  2026-11-17: Umgerechnet wird beim Vergleich und nicht am Credit, damit ein
  Credit ein Pass bleibt und sein Preis ein ganzer Kleinstbetrag. Whitepaper
  5.4 (nachgefragte vTFE durch Kapazität) stimmt damit.
- ⚠️ **Konsensregel.** Der Credit-Preis einer Epoche folgt jetzt auch den
  Käufen; wer in einer Epoche mehr Pässe kauft, als die Pods rechnen, hebt
  ihn um bis zu rund 22 Prozent.
- Proben: `die_gekauften_credits_heben_den_preis` kauft jetzt die volle
  Kapazität in Pässen (Preis steigt) und als Gegenprobe die halbe und keine
  (Preis fällt); mit der alten Zeile wird sie rot.
  `ein_gekaufter_credit_sind_eine_million_vtfe_einheiten` neu. 526 Proben
  grün, dazu die 303 des Testklienten.

### v0.131.0 (2026-11-17): Der Knoten bucht Prompt und Ausgabe ab (Fund 711)

- ⚑ **Ein Vorwärtspass, ein Credit** (Entscheidung des Projektinhabers vom
  2026-11-17): Der Rechenweg bucht `myl_types::inferenzauftrag::preis` ab,
  Prompt und Ausgabe, so wie der Pod sie als vTFE beansprucht. Bis hierher
  stand dort `neue_token.max(1)`: Ein Agent mit langem Kontext zahlte rund
  ein Fünfundzwanzigstel seiner Rechenarbeit.
- **Nie über der Zusage der Tür.** Der Rechenweg gibt sie dem Shard im
  Auftrag mit (`Inferenzauftrag.hoechstens`), und die Abbuchung wird darauf
  geklammert: Ein Shard, der falsch zählt, geht zu Lasten des Betreibers,
  nicht des Nutzers.
- Antwortet der Shard **`Ungedeckt`**, gibt der Rechenweg
  `Rechenfehler::Ungedeckt` weiter und bucht nichts ab; die Protokollzeile
  einer Inferenzantwort nennt den Fall.
- Belege: alle 525 Proben grün, darunter die Abrechnungsproben des
  Testklienten mit dem neuen Preis.

### v0.130.0 (2026-11-16): Ein Zwillingspaar wird je Sitzung abgerechnet (Fund 706)

- ⚑ **Festlegung des Projektinhabers vom 2026-11-16** (Whitepaper 6.4,
  Stufe 1): Was beide Zwillinge gleich bezeugen, wird am Epochenwechsel
  sofort vergütet; was abweicht, wird über den Differenzbeweis angefochten;
  was einem der beiden fehlt, wird nachgerechnet und dann bezahlt.
  📌 Vorher zahlte eine einzige Anfrage, die ein Zwilling nicht mehr in sein
  Bündel bekam, beiden Pods für die ganze Epoche nichts. ⚑ Zwei Abweichungen
  vom Whitepaper: Die Einheit des Vergleichs ist die Sitzung (eine Runde
  einer Anfrage), nicht das Segment, und Stufe 2 zieht Fehlendes immer,
  nicht nur per Los.
- **Die Regel in `nach_zwillingen`:** Sind zwei Bündel eines Paars als
  Ganzes einig, bleibt alles wie zuvor. Sonst, wenn beide eine gültige Liste
  ihrer Sitzungen tragen (SHARED_TYPES 0.72.0), wird je Sitzung verglichen:
  - gleich (Länge und Wurzel): jedem Pod sofort sein Anteil nach
    `anteil_je_paar`, die bezeugten vTFE im Verhältnis der Segmente, halbiert
    wie bei jedem Paar;
  - abweichend: beiden Pods als Vorbehalt bis zum Schiedsurteil, der Weg des
    Differenzbeweises bleibt unverändert;
  - fehlt sie dem Zwilling: als Vorbehalt mit einem Pflichtauftrag
    (CONSENSUS 0.89.0), höchstens `PFLICHTAUFTRAEGE_JE_PAAR` je Paar und
    Epoche, die größten zuerst, abwechselnd je Seite (`pflicht_waehlen`);
    was darüber hinaus fehlt, bleibt unvergütet.
  Fehlt das Bündel des Zwillings ganz, gilt jede Sitzung des anderen als
  fehlend. Gleiche Listen bei verschiedener Wurzel über alles werden als
  Ganzes behandelt, also als uneinig.
- **Die Ziehung nimmt Pflichtstellen immer mit:** `stichproben_ziehen` legt
  zu den gelosten Stellen das letzte Segment jeder Pflichtsitzung, und der
  Auftrag trägt Sitzung und Länge. Ein Checker rechnet einen solchen Auftrag
  nur nach, wenn der Verlauf genau diese Sitzung in ihrer ganzen Länge ist
  (`verlauf_erhalten`); sonst legt er nichts fest, der Auftrag bleibt
  unvollständig und gibt den Vorbehalt nicht frei.
- **Am nächsten Wechsel** gehen freigegebene Vorbehalte als vTFE in die
  Zuschreibung ihrer Miner ein (`vorbehalte_faellig`); gesperrte bleiben bis
  zur Sperrfrist stehen und verfallen dann.
- ⚠️ **Was bleibt:**
  - Ein Netz aus einem einzigen Paar, in dem jeder Miner in einem Pod sitzt
    (zwölf Miner), hat keinen Checker: Kein Pflichtauftrag entsteht, und was
    einem Zwilling fehlt, verfällt. Die Probe braucht deshalb vierzehn Miner.
  - Ein Zwilling kann Wurzeln oder Liste des anderen aus der Kette
    abschreiben; das fängt weiter nur die geloste Stichprobe der Stufe 2.
  - Die Zahl der nachgerechneten Positionen nennt der Checker selbst; zwei
    Checker müssen darin einig sein, mehr bindet sie nicht.
  - Ein Pod ohne Antwort seines Zwillings bekommt Arbeit, die niemand
    bestellt hat, zum halben Satz bezahlt, wenn sie wirklich gerechnet ist
    und die Nachrechnung trägt: höchstens vier Sitzungen je Epoche.
- Proben `ein_paar_wird_je_sitzung_abgerechnet` (gleich, abweichend,
  fehlend, ohne Zwilling, ohne Liste),
  `pflichtauftraege_werden_immer_gezogen_und_gebunden` und über die ganze
  Kette `eine_fehlende_sitzung_wird_nachgerechnet_und_dann_bezahlt`: zwei
  Pods, dem einen fehlt eine Sitzung; das Gleiche wird am ersten Wechsel
  bezahlt, die Checker decken die fehlende einig und ganz auf, der zweite
  Wechsel zahlt den Vorbehalt, ein Folger kommt auf dieselbe Wurzel.
  ⛔️ Gegenprobe: Decken sie zwei von drei Positionen auf, bleibt der
  Vorbehalt gesperrt, und kein Miner bekommt mehr als die Probeprägung.

### v0.129.0 (2026-11-16): Der Knoten beantwortet die Frage nach einer Sitzung (Fund 707)

- **`Relaisfrage::Sitzung`** (SHARED_TYPES 0.71.0): Der Knoten antwortet aus
  seiner Kette mit `knoten::sitzungsstand`, eine unbekannte Sitzung bekommt
  „Sitzung unbekannt“. Der Klient kauft danach vor einer Runde Credits nach
  (CLIENT 0.240.0).
- ⚑ **Zwei Zahlen für die Credits**: die geltenden (Verfall nicht vor dieser
  Epoche) und die **haltbaren** (Verfall nicht vor der nächsten). Eine Runde
  wird abgerechnet, wenn sie fertig ist; fällt der Wechsel in sie, zählt nur,
  was ihn überlebt. Dazu die Blöcke bis zum Wechsel, damit der Klient weiß,
  wie nah er ist.
- Probe `der_sitzungsstand_trennt_geltende_und_haltbare_credits` (Credits mit
  Verfall vor, in und nach der Epoche; Abstand zum Wechsel am ersten und
  letzten Block; unbekannte Sitzung).

### v0.128.1 (2026-11-16): Die Tür nennt das Modell ihres Netzes

- 📌 **Ohne `--modell` nannte die Tür `sparrow-0.6b-int8`**, gleich welches
  Netz: Im Testnetz mit dem 35B stand in `/v1/models` das 0,6B, ein Harness
  sah den falschen Namen, und der Klient hätte nach ihm die kleine
  Werkzeugkiste gewählt (AGENT_LAYER 0.69.0). Gefunden beim Nachtrag zum
  Auftragslauf, der `--modell` nicht setzt. Jetzt ist die Vorgabe das Artefakt
  des Netzes (`konfig::modellname_fuer`, `netz.artefakt`); eine Angabe gilt.
- Probe `die_tuer_nennt_das_modell_ihres_netzes` (Testnetz, Probekette,
  Angabe).

### v0.128.0 (2026-11-16): Die Abschrift der Tür kennt Guthaben und offene Abrechnungen (Fund 707)

- **`Kontraktabschrift`** führt mit jedem Stand der Kette die nicht
  verfallenen Credits je Inhaber einer Sitzung und die **Vormerkungen**: jede
  Abrechnung dieser Tür (Sitzung, Nummer, Betrag, Epoche), bis die Kette eine
  Nummer dieser Sitzung gleich oder höher kennt (angenommen oder überholt)
  oder bis sie älter ist als die Gültigkeit der Credits. `guthaben` gibt der
  Tür das Guthaben laut Kette abzüglich der Vormerkungen (GATEWAY 0.14.0).
- **`Ortsweg::mit_abschrift`**: Der Rechenweg merkt jede Abrechnung vor, bevor
  er sie verbreitet; `main.rs` verdrahtet es.
- Probe `das_guthaben_rechnet_vorgemerkte_abrechnungen_ab` (verfallene Credits
  zählen nicht, eine Vormerkung zieht ab, eine erledigte nicht doppelt;
  Gegenprobe: ohne den Abzug rot). Die Vorrichtung `zwei_kontrakte` gibt
  ihren Inhabern Guthaben.
- 📌 **Eine Probe hing 40 Minuten**: `eine_lange_anfrage_haelt_die_tuer_nicht_auf`
  wartete ohne Frist darauf, dass gerechnet wird; die Tür lehnte aber richtig
  ab, weil der Inhaber in der Probekette keine Credits hatte. Die Probe wartet
  jetzt höchstens 30 s und sagt dann, warum.

### v0.127.0 (2026-11-16): Jedes Netz nennt die Vorlage seines Modells

- ⚑ **Fund 181** (Festlegung des Projektinhabers vom 2026-11-16): `Netz`
  trägt `vorlage` als Protokollgröße (`probe`: ChatML; `test-int4`: ChatML
  mit Denkblock, Familie `qwen3_5-moe-hybrid`). `Ortsweg::mit_vorlage` gibt
  sie der Tür, die Chats darin setzt (GATEWAY 0.13.0). Zwei Türen desselben
  Netzes setzen damit denselben Prompt, und ein Klient kann ihn aus seinen
  Nachrichten nachrechnen.

### v0.126.0 (2026-11-16): Der Knoten gibt die Freigabe des Besitzers an Prüfer und Shard weiter

- ⚑ **Fund 705 weitergeführt** (Festlegung des Projektinhabers vom
  2026-11-16: die beste Ressourcenverteilung je nach Hardwarefreigabe).
- **`--kerne <n>` und `--rechenwerke <plan>`**, gelesen in
  `konfig::Rechenfreigabe` (Feld `freigabe` der `Shardkonfig`). Der Knoten
  wendet die Freigabe für seinen eigenen Prozess an, denn dort rechnet der
  Prüfer, und gibt sie jedem `myl-shard` als Optionen mit. 📌 Bis hierher
  bekam der Shard weder Kerne noch Rechenwerke und nahm die ganze Maschine,
  gleich was die Mining-Seite freigab; `myl-shard --kerne` gab es, aber
  niemand rief es.
- **Merkmale wie bei den Shards**: `default = ["cpu-simd", "cuda", "rocm"]`,
  auf macOS `metal`.
- Proben: `die_freigabe_erreicht_den_shard` (ein Stellvertreter schreibt
  seine Optionen mit; Gegenprobe: ohne die Weitergabe rot) und
  `ohne_freigabe_keine_optionen`.

### v0.125.1 (2026-11-15): Der Shard bekommt die Grenze des Protokolls

- 📌 **Fund 703: Jede Antwort im Netz endete nach 16 Token.**
  `shardfuehrung` startete `myl-shard` ohne `--deckel`, und der setzt dann 16
  Token je Sitzung; der End-Shard gab danach kein Token mehr weiter, gleich
  was Tür und Ortsdienst erlaubten. Mit vier Token je Probefrage im Podlauf
  fiel das nicht auf. Jetzt startet der Knoten jeden Shard mit
  `--deckel` gleich `MAX_NEUE_TOKEN` (4 096): Wie viele Token ein Auftrag
  bekommt, entscheidet der Koordinator, der Shard hält nur die Obergrenze.
  Gefunden beim Aufbau des Auftragslaufs (TESTCLIENT 0.70.0).
- ⛔️ **Fund 708: Keine Abrechnung der Tür kam je in die Kette.** Die Tür
  legt je gerechneter Anfrage eine Abrechnung (`SitzungAusgeben`) ab, der
  Knoten unterschrieb sie mit einer Nonce ab 1 000 000 („getrennt vom
  Testverkehrszähler“). Die Kette verlangt genau die nächste Nonce des Kontos
  (`nonce_verbrauchen`), sonst überspringt der Block die Transaktion ganz; das
  Konto des Torknotens stand bei 3. Folgen: Der Nutzer zahlte nur über den
  Burn beim Kauf, nie je Token, und das Budget eines Sitzungskontrakts griff
  nie, weil der Verbrauch in der Kette null blieb. Unsichtbar, weil der
  Podlauf verbreitete Abrechnungen zählte und die Probe der Abbuchung die
  Abrechnung direkt auf den Ledger anwendet. Jetzt nehmen Abrechnungen ihre
  Nonce aus dem Zustand wie der Testverkehr seit Fund 593
  (`testverkehr_nonce`): fortgezählt, solange Gesendetes unterwegs ist, nach
  32 Blöcken ohne Ankunft wieder ab dem Zustand; ohne eigenen
  Kontoschlüssel mit demselben Zähler wie der Testverkehr, denn es ist
  dasselbe Konto. **Belegt im Auftragslauf** (TESTCLIENT 0.70.0): nach einer
  Runde mit 24 Token sanken die Credits des Zahlers von 113 636 auf
  113 612; im langen Lauf davor blieben sie über alle Aufträge gleich.
- 📌 **Fund 705: Der Prüfer rechnete mit dem Referenzweg.** Der Knoten
  bindet die Laufzeit für das Nachrechnen ohne Merkmal ein, also `reference`
  (skalar). Jetzt `default = ["cpu-simd"]`, wie bei den Shards
  (COMPUTE_PIPELINE 0.66.0) und im Klienten; dieselben Zahlen, beim 35B rund
  viermal schneller.

### v0.125.0 (2026-11-15): Wechselbelege gefaltet (A44), Miner bauen auf der Probekette erst nach dem Lernen, abgelehnte Blöcke mit Herkunft

- ⚑ **Wechselbelege gefaltet** (Sicherheitsaudit A44, Entscheidung B10 a):
  neues Modul `belegfolge`. Eine Folge von Belegen am Stück, jeder Satz als
  `Keiner`, `Voll`, `Wie(Epoche)` oder `Aenderung` (Stellen, die wegfallen,
  neue Gewichte, neue Mitglieder) gegen einen Satz weiter vorn in derselben
  Folge, jede Unterzeichnerliste als Bitfeld über den Satz, der
  unterschreibt. Entfaltet entstehen gewöhnliche Belege, geprüft wie
  bisher; die Bindung im Zertifikat beweist, dass richtig entfaltet wurde,
  also kein neuer Konsensvertrag. Der Kodierer prüft jede Änderung
  probeweise und nimmt den vollen Satz, wenn sie nicht genau zurückführt.
  Gemessen in der Probe: 10 000 Mitglieder, alle Gewichte je Epoche
  geändert, zwanzig Belege, gefaltet unter einem Achtel.
- ⛔️ **Deckel vor dem Entfalten** (`ENTFALTET_HOECHSTENS` 64 MiB,
  `BELEGE_HOECHSTENS` gleich der Haltefrist): Ein Verweis vervielfacht einen
  Satz; die entfaltete Größe wird aus den Zählungen gerechnet, bevor etwas
  gebaut wird. `falten_bis` hält beide Grenzen beim Antworten ein.
- **Protokoll:** neue Marken `Nachforderung::WechselbelegeKompakt` und
  `Nachlieferung::WechselbelegeKompakt`, hinten angehängt. Ein Knoten fragt
  gefaltet; antwortet die Gegenstelle mit `Nichts` (ältere Fassung), stellt
  er die alte Anfrage. Die Anfrage zählt zu den Anfragen, die Arbeit kosten
  (Drossel, A48). Die Zeile `wechselbelege_angefragt` trägt `form`.
- ⚑ **Auf der Probekette baut ein Miner erst, wenn sie ihren Erzeuger
  gelernt hat** (`Kette::miner_erzeugerschluessel_setzen`): Vor dem Lernen
  galt jeder Slot als frei, auch für Miner (7.7 Schritt 5). 📌 Im
  Probenetz baute so jeder Mitläufer, der seinen ersten Slot vor dem ersten
  Block des Erzeugers erreichte, selbst Block 1, lernte sich als Erzeuger
  und wies den echten für immer ab; jeder lief allein, und ein Einsteiger
  sah je Höhe drei fremde Blöcke (`erzeuger-unbelegt`, Beobachtung vom
  2026-11-12). Ein Wettlauf beim Start: in einem Lauf von 5 Minuten sauber,
  in einem von 16 Minuten von Block 1 an. Ausdrückliche Erzeuger
  (`--erzeuger`) und das Verhalten nach dem Lernen unverändert.
- **`block_abgelehnt` mit Herkunft:** `block` (Hash), `von` (letzter
  Weiterleiter), `erzeuger` (behauptet, aus dem Schlüssel der Unterschrift,
  ohne sie zu prüfen; `keiner` ohne Unterschrift), `slot`.
- **`miner_anmelden` als Besitznachweis** im Kommentar der Kette
  festgehalten (CONSENSUS).
- Proben: `belegfolge` fünf (hin und zurück über Lücke und Wechsel, Größe,
  Deckel samt übergroßer Folge von außen, Antwort für Antwort, falsch
  geformte Folgen), `die_gefalteten_wechselbelege_stehen_hinten`,
  `vor_dem_lernen_baut_nur_der_ausdrueckliche_erzeuger`. Gegenproben je
  Zeile: Lernregel, beide Deckel, kanonisches Bitfeld.

### v0.124.1 (2026-11-14): Ohne fremde Projekte als Vorbild

- Die Fenster eines Prüfauftrags und einer Schiedsrunde (`kette.rs`), das Fenster der Zeugenablage (`zeugenablage.rs`) und drei Einträge dieses Changelogs (Zeugenablage, `--zustandslos`, Reserve) nannten fremde Projekte als Vorbild; die Begründung steht jetzt für sich. Kein Verhalten geändert.

### v0.124.0 (2026-11-12): Epoche und Rolle am Beobachtungspunkt

- Neu unter `/metriken`: `myelith_kette_epoche` (laufende Epoche der eigenen
  Kette), `myelith_rolle_miner` (eins, wenn die Kette diesen Knoten als
  Miner führt) und `myelith_rolle_validator` (eins, wenn er im
  Finalitätssatz der laufenden Epoche steht). Erhoben in derselben
  Zustandsaufnahme wie die übrigen Zahlen; nur Auskunft, Kette und
  Konsens unberührt. Der Client zeigt sie (CLIENT 2.2).
- Probe `epoche_und_rolle_stehen_im_text`; `myl-node` 510 grün, Clippy mit
  und ohne `konsensrollen` sauber. Am Probenetz: gleich nach dem Start
  Rolle null, nach der Anmeldung Miner eins.

### v0.123.1 (2026-11-12): Prüfrolle Höhenlügner, Fund 634 im Netz belegt

- **Neue Prüfrolle `MYL_HOEHE_UEBERTREIBEN=<blöcke>`** (nur mit dem Merkmal
  `konsensrollen`, nie im ausgelieferten Programm): Nach jedem eigenen Block
  verbreitet der Knoten eine neu unterschriebene Kopie, die so viele Blöcke
  weiter vorn steht, mit passender Epoche und unbekanntem Vorgänger;
  Protokollzeile `hoehe_uebertrieben`.
- **Belegt im Netz** (zehn Miner, Takt 60 ms, Trennungen ab Höhe 5600):
  Mit +200, innerhalb der bekannten Epoche, verbreitete der Lügner 279
  erfundene Höhen; **alle zehn Ehrlichen erkannten sie** (416 Zeilen
  `hoehe_erfunden`, 414 mit ihm als Absender, zwei mit Weiterleitern, ohne
  Folge), forderten nichts nach und endeten einig am Prüfpunkt 6900. Mit
  +100 000 scheiterten alle 48 erfundenen Blöcke schon als
  `erzeuger-unbelegt` (für Epoche 58 kennt niemand einen Erzeugerplan) und
  kamen nie bis zur Schranke; keine einzige Fehlmeldung.
- Clippy mit und ohne `konsensrollen` sauber.

### v0.123.0 (2026-11-12): Die Gruppenwurzeln des Archivs in Scheiben

- **Die Gruppenwurzeln eines Archivabschnitts entstehen in Scheiben**
  (`Kette::gruppenwurzeln_vorarbeiten`, `gruppenwurzeln_bereit`): Kopien
  und Halter, bei denen Splitter ihre Teile holen, rechnen je Aufnahme
  höchstens 20 ms weiter, mindestens eine Gruppe. Die Teilwurzel nennt
  eine Kopie, sobald alle fertig sind; eine Teilanfrage vorher rechnet
  eine Scheibe und antwortet mit nichts. Das Ergebnis gleicht der Rechnung
  am Stück; der Konsens ist unberührt.
- ⚑ **Gemessen, bevor gebaut wurde:** Eine Periode hat 112 Gruppen zu 1024
  Blöcken; Kodieren und Wurzel kosten 5 ms je Gruppe bei 300 Byte je
  Block, 16 ms bei 2 KB, 122 ms bei 20 KB (Release). Am Stück standen also
  0,6 bis 14 s im Ereignisweg, einmal je Periode, ohne dass der Knoten
  Blöcke annahm. ⚑ Scheiben statt eines eigenen Fadens: Der bräuchte einen
  zweiten Lesegriff auf die Kettendatei oder alle Blöcke des Abschnitts im
  Speicher (bei 2 KB je Block rund 230 MB).
- Probe in `splitter_halten_teile_aus_denen_die_geschichte_zurueckkommt`:
  ohne Frist genau eine Gruppe je Aufruf, fertig erst nach der letzten,
  dieselbe Teilwurzel wie am Stück. Gegenprobe: Prüft die Scheibe die
  Frist vor der ersten Gruppe, kommt sie nie voran, und die Probe wird
  rot. Alle 509 Proben grün, Clippy sauber.

### v0.122.1 (2026-11-11): Die Kettendatei liest gepuffert

- **Der Lesegriff von `Kettenspeicher` ist gepuffert und springt nur, wenn
  der gewünschte Satz nicht der nächste ist.** Ungepuffert kostete jeder
  Satz drei `read` und ein `lseek`. Nach `kuerzen_nach` und nach jedem
  Lesefehler springt der nächste Zugriff immer und verwirft dabei den
  Puffer, denn hinter einem Schnitt stehen neue Bytes. Verdichten und
  Vorne-Einfügen öffnen den Speicher ohnehin neu.
- ⚑ **Gemessen, bevor gebaut wurde.** Die Annahme war, die Belege des
  Archivknotens kosteten Zeit, weil sie Blöcke zerlegen und neu
  serialisieren. Abgetastet in `eine_kopie_laedt_ihre_geschichte_mit_beweisen`
  (184 s): rund 40 Prozent Prüfung der Erzeugerunterschriften beim
  Nachladen, 18 Prozent Bau der Blöcke, 15 Prozent Belege, und davon die
  Hälfte in den Lesezugriffen, ein Drittel in der Prüfsumme je Satz;
  borsh kaum. Die Rohbytes zu hashen hätte fast nichts gespart. Nach dem
  Umbau 171 s.
- Proben: 509 grün, Clippy sauber.

### v0.122.0 (2026-11-09): Der Kontowechsel aus einem Keystore

- `--kontowechsel -` liest den Schlüssel des bisherigen Kontos als eine Zeile Hex
  von der Standardeingabe. So reicht der Klient einen entsperrten Keystore herein,
  ohne dass der Schlüssel als Datei liegt.

### v0.121.1 (2026-11-09): Die Stichprobe erreicht die Befragten

- 📌 **Fund 681:** Im Lauf über 14 Epochen mit allen Rollen scheiterten 747 von
  6 605 Stichprobenanfragen beim Wählen: 498 an vollen ausgehenden Plätzen, 249,
  weil der Fragende im gezogenen Pod saß und sich selbst wählte. Bei 29 Knoten
  fing die Zahl der Befragten das auf; in einem großen Netz ist fast kein
  Mitglied schon verbunden. Die Befragten bekommen jetzt Vorrang in den
  Verbindungsgrenzen, bevor gefragt wird, und niemand fragt sich selbst.
- Der Kommentar zum Protokolldeckel nennt die gemessene Menge: rund 1,8 KB je
  Block, also 128 MiB für rund 40 Stunden bei 2 s Blockzeit (stand: vier Tage).

### v0.121.0 (2026-11-08): Der Verlauf einer Adresse

- ⚑ **`/verlauf/<64 hex>[?bis=<hoehe>]`** am Beobachtungsendpunkt: Überweisungen,
  Burns und Sitzungen aus den gehaltenen Blöcken, neueste zuerst, seitenweise.
  Gedeckelt vor der Arbeit: höchstens 200 Einträge, 25 ms Lesezeit und eine
  Seite je 100 ms, weil es in der Schleife des Knotens liest. ⚠️ Im Block
  heißt nicht gelungen, und Prägungen sind keine Anweisungen.

### v0.120.0 (2026-11-08): Subvention, Burn-Deckel, Preis aus Nachfrage

- ⚑ **Prägung nach dem Anlaufplan** (Whitepaper 5.2 und 5.7): auf jeder Kette
  gleich, auch der Probekette.
- ⚑ **Burn-Deckel je Adresse** in `anwenden` (W4, Whitepaper 5.6); darüber
  scheitert die Anweisung, die Gebühr bleibt.
- ⚑ **Der Credit-Preis sieht die Nachfrage** (Whitepaper 5.4): gekaufte Credits
  der Epoche durch Kapazität, wenn das mehr ist als die bestätigte Arbeit.
  Höchstens Auslastung 2 zählt, das begrenzt den Sprung je Epoche auf rund
  22 Prozent.
- ⚠️ Die Kontobytes sind neu; alte Abzüge sind nicht mehr lesbar.

### v0.119.0 (2026-11-08): Die Übernahme einer Position kennt ihren Absender

- ⚑ **A49:** Ein Auftrag `PositionUebernehmen` ist weiter gegen die Kette
  geprüft; neu zählt, wer ihn schickt. Ein Absender, der nicht als Miner
  eingetragen ist, darf nur alle 600 s statt alle 60 s, und ein Miner
  verdrängt seinen Auftrag sofort. Bis hierher genügte einer beliebigen
  Gegenstelle ein Auftrag je Minute, um eine Reserve auf der falschen
  Position festzuhalten; das Einspringen lief dann ins Leere. Passt zu
  Whitepaper 3.3 (ein Koordinator ist ein Miner). ⚠️ Ein Koordinator ohne
  Miner-Eintrag bekommt die Reserve nur noch zu den längeren Zeiten; ein
  eingetragener Miner kann eine Reserve weiter stören und zahlt dafür den
  Mindesteinsatz je Kennung.
- Probe `eine_uebernahme_haelt_ihre_pause` erweitert; zwei Gegenproben bissen
  (Verdrängung aus, lange Pause aus).
- ⚑ Eine Schlüsseldatei mit 64 Bytes ist das erste Konto nach EIP-2334
  (`BlsSecretKey::aus_ausgangsmaterial`), wie im Wallet.
- Kommentare und Changelog nennen keine fremden Projekte mehr.

### v0.118.0 (2026-11-08): Großes Sicherheitsaudit, die Eingänge des Knotens

Jeder Weg, den eine Gegenstelle auslösen kann, mit dem Blick eines Angreifers;
die Klassen stehen in `SIMULATION/Sicherheitsaudit.md`.

- ⛔️ **A47:** Blöcke gehen erst nach dem Beleg des Erzeugers weiter, vor dem
  Rechnen (`urteil_ueber_block`), Transaktionen erst nach der Prüfung ihrer
  Unterschrift; eine falsche zählt gegen den Absender. Der Puffer aus dem Gossip
  ist gedeckelt (`TX_PUFFER_HOECHSTENS`), Stapel höchstens 1 024, höchstens vier
  Prüfungen zugleich (`tx_plaetze`). Bis hierher wuchs der Puffer ungedeckelt,
  und eine Flut startete Rechenaufgaben bis zur Grenze der Laufzeit.
- ⛔️ **A48, Drossel für alles, was Arbeit kostet:** `Art::Beleg` für Wechselbelege,
  Dateien, Spuren, Verläufe, Schiedsbelege, Ablagen, Bündel, Übernahmen,
  Fristzeugnisse und Differenzen, `Abzug` unter `Art::Archiv`. Bis hierher konnte
  eine Anfrage von wenigen Bytes unbegrenzt oft zwei MiB Belege serialisieren oder
  einen Verlauf von 64 MiB aufbauen. Dazu: Der Deckel einer Prüfpunktstimme steht
  vor ihrer Unterschrift; was je Gegenstelle gemerkt wird, geht mit ihr; eine
  halbfertige Ablage verdrängt nur, was weniger Bytes hat, nicht mehr das Älteste
  (eine einzige Nachricht verdrängte sonst die ehrliche).
- ⚑ **A49:** Eine Reserve wechselt die Position höchstens alle 60 s
  (`uebernahme_setzen`). ⚠️ Wer den Auftrag schickt, bleibt ungebunden.
- Gemessen: Die Zuteilung einer Epoche kostet bei 5 000 Minern 2 ms, bei 20 000
  7 ms; kein Grund für einen Zwischenspeicher.

### v0.117.0 (2026-11-08): Ein vertrauter Punkt altert; die Tür bedient mehrere zugleich

**Die Frage war:** Halten die Empfehlungen aus dem Sicherheitsaudit? Geprüft
an den Spezifikationen anderer Netze und am eigenen Code; gebaut, was stand.

- ⛔️ **A46, eine erfundene Epoche hielt einen Knoten an.** Die Vertrauensfrist
  las `block.header.epoch` aus einem noch ungeprüften Gossip-Block, und ihr
  Anhalten ist endgültig: Eine einzige Nachricht beendete jeden vollen Knoten
  außerhalb der Probekette. Die Netzläufe fahren auf der Probekette, die von
  der Regel ausgenommen ist, und konnten es nicht zeigen. Jetzt
  `Kette::vertrauen_traegt_jetzt` aus der eigenen Höhenschranke und der Uhr,
  ohne fremde Angabe, und vor dem Weg des Knotens ohne Zustand, der vorher an
  der Frist vorbeiging.
- ⚑ **A43, Genesis und Anker tragen nur die Vertrauensfrist**
  (`wechsel::einstieg_pruefen`). Ein Knoten ohne eigenen Stand steigt ab
  Genesis nur ein, solange das Netz nach der Uhr jünger als die Frist sein
  kann; sonst hält er vor dem Netzstart mit einer klaren Meldung an und
  verlangt `--anker`. Die Stimmsatzdatei trägt dafür die Zeile `start`
  (Millisekunden seit der Epoche, im Hash). ⚠️ `--anker` trägt jetzt vier
  Felder, `<hoehe>:<block>:<bindung>:<slot>`: Ohne den Slot summierten sich
  die ausgefallenen Slots der ganzen Kette auf das Alter eines frischen
  Ankers. `--abzug` bleibt ohne Altersgrenze beim Start, er wird von Genesis
  aus nachgeprüft.
- ⛔️ **Zwei Wege am Anker vorbei, geschlossen:** `Kette::folge` fiel auf
  Genesis zurück, solange der Beleg des Ankers fehlte, und eine Suche ohne
  Antwort ging ab Genesis weiter (`anker_suche_pflegen`). Mit einem Anker
  gibt es jetzt keinen Weg ab Genesis, es wird weiter gesucht
  (`anker_weiter_gesucht`), gefragt wird ab der Epoche des Ankers.
- **Die Bezugsquelle:** Volle Knoten nennen ihren Anker unter `GET /anker`
  auf dem Beobachtungsport und wie bisher in der Zeile `wechselbeleg`, jetzt
  mit Slot. Ein Anker im ausgelieferten Programm taugt nicht, er veraltete
  innerhalb der Frist.
- ⚑ **A44, das Wachstum der Belege:** Belege älter als die Sperrfrist
  (`WECHSELBELEGE_BEHALTEN`, 168 Epochen) fallen, in der Ablage alle 64
  gefallenen (`Belegablage::neu_schreiben`, atomar). Die eigene Folge beginnt
  beim ältesten eigenen Beleg, der eines Ankers bleibt. ⚠️ Die Größe eines
  einzelnen Belegs (ab rund 8 700 Stimmberechtigten zu groß für eine halbe
  Antwort) bleibt offen.
- ⚑ **Die Blockzeit des Testnetzes ist 2 s**, die Vorgabe der Governance
  (Whitepaper: 1 bis 2 s). Mit 1 s waren die sieben Tage der Sperrfrist 3,5
  Tage und die Vertrauensfrist 2,3 Tage; die erwogene Verdoppelung der Frist
  hätte gegen die Bindung an die Streitfrist verstoßen. Neue Probe
  `die_blockzeit_des_testnetzes_folgt_der_governance`.
- ⚑ **A23, die Tür bedient mehrere zugleich** (`tuer::v1_bedienen`, bis zu
  `TUER_ZUGLEICH` = 32, GATEWAY 0.11.0): Deckel vor dem Lesen (503), je
  Sitzung eine Rechnung (429), `Ortsweg::epoche_wechseln` mit `&self`. Nach
  einem Fehler beim Annehmen eine Pause statt einer leeren Schleife.
  `tuer::eine_v1_anfrage` entfällt, sie hatte danach keinen Aufrufer.
- **Proben mit Gegenproben** je Zeile: Alter auf die Millisekunde, Anker ohne
  Beleg, Schweigen, erfundene Epoche, Kürzen samt Neustart, lange Anfrage
  neben kurzer, volle Tür.

### v0.116.3 (2026-11-08): Der Anker von außen nennt auch die Bindung

- ⛔️ **Mit Höhe und Block allein war der Anker von außen fälschbar**
  (gefunden beim Sicherheitsaudit vor dem Testnetz, nie ausgeliefert): Die
  Unterschriften des Ankers prüft niemand, und gerade sie verbinden die
  Bindung, also die Sätze der beiden nächsten Epochen, mit dem Block. Eine
  Gegenstelle konnte einen Beleg mit dem richtigen Block und eigenen
  Sätzen samt passender Bindung liefern; der Knoten hätte ihn genommen und
  von da an einem Stimmsatz des Angreifers geglaubt.
- ⚑ **`--anker <hoehe>:<block>:<bindung>`**: Der Anker legt das Zertifikat
  mit Höhe, Block und Bindung fest (`Kette::anker_von_aussen_setzen`); die
  Zeile `wechselbeleg` nennt alle drei. Der Abschluss des Ankers bleibt
  ungeprüft, nennt aber nur den Anker als Quelle und geht in keine Folge
  ein. Test `ein_anker_von_aussen_traegt_ueber_die_ruhe` mit der
  Gegenprobe des gefälschten Belegs; mit dem alten Vergleich nimmt der
  Knoten ihn (`Ok(1)`), jetzt nicht.
- Im Netz belegt (Podlauf `kurz-anker`, dritter Lauf): Anker dreiteilig aus
  der Zeile `wechselbeleg`, der zustandslose Knoten nahm den leichten
  Abzug am Anker, alle zehn einig am Prüfpunkt.

### v0.116.2 (2026-11-08): Die Folge der Belege nur nach einer Lücke neu aufbauen

- ⛔️ **Seit 0.115.0 baute jeder volle Knoten bei jedem neuen Wechselbeleg
  die ganze Folge ab Genesis neu auf** (`Kette::beleg_merken`, um zu
  prüfen, ob der Beleg über eine Lücke trägt). Der Aufbau prüft alle
  Belege, zwei BLS-Aggregate je Epoche; nach einem Jahr stündlicher
  Epochen rund 17 500 und Sekunden in der Schleife des Knotens, jede
  Epoche. Gefunden beim Sicherheitsaudit vor dem Testnetz.
- ⚑ **Nur nach einer Lücke** (die Belege beider Vorepochen fehlen) wird die
  Folge aufgebaut; sonst bindet ein Vorgänger den Satz, und der Beleg wird
  gemerkt wie vor 0.115.0. Die Tests der Belege (23) unverändert grün,
  der Fall nach der Lücke weiter in
  `nach_einer_luecke_ersetzt_ein_tragender_beleg`.

### v0.116.1 (2026-11-08): Die Zertifikate des Ankers selbst

- ⛔️ **Im Podlauf `kurz-anker` kam der Knoten nicht über den Anker
  hinein**, sondern ab Genesis (nach 259 s an der Spitze, das trägt nur ohne
  Laststufe): Er nahm den Beleg des Ankers (Epoche 8), aber gleich nach
  der Ruhe boten alle Gegenstellen nur Zertifikate aus dieser Epoche an,
  und deren Satz bindet der Beleg nicht (er bindet 9 und 10). Jedes wurde
  mit `Unbekannt(8)` abgelehnt, darunter genau der Abschluss des Ankers.
- ⚑ **Die beiden Zertifikate des Ankers tragen ohne Satz**
  (`wechsel::Folge::zertifikat_traegt`): sein Zertifikat und sein
  Abschluss, vertraut wie der Anker selbst; jedes andere Zertifikat seiner
  Epoche bleibt unbekannt. Damit wird der Anker gleich nach der Ruhe zum
  Einstieg (leichter Abzug an seiner Höhe). Tests erweitert, beide
  scheitern ohne die Regel.
- ⚑ **Im Netz belegt** (Podlauf `kurz-anker`, zweiter Lauf): 4 von 10
  Minern samt dem zustandslosen still ab Epoche 3, Finalität zurück in
  Epoche 8 (die Kette hatte die Stillen ausgeschlossen); der zustandslose
  nahm 7 s nach dem Neustart mit `--anker` den Abzug am Anker (Höhe
  14 400) und war nach 18 s an der Spitze; alle zehn einig am Prüfpunkt
  14 550, alle Stillen neu angemeldet.

### v0.116.0 (2026-11-07): Der Anker von außen (CONSENSUS 7.4a)

- ⚑ **Nach einer Ruhe der Finalität mit Ausschluss kommt ein Knoten ohne
  Zustand über einen Anker von außen hinein** (`--anker <hoehe>:<block>`): Höhe und Block des
  Zertifikats eines Wechselbelegs, vom Betreiber genannt und vertraut wie
  Genesis. Die Folge der Belege beginnt dann bei diesem Beleg
  (`wechsel::Folge::ab_beleg`); was davor liegt, zählt nicht. Geprüft wird
  nur, dass er in sich stimmt (Sätze zur Bindung, Abschluss zum
  Zertifikat), nicht seine Unterschriften: genau die kann nach einem
  Ausschluss niemand mehr prüfen. Danach geht es gewöhnlich weiter, auch
  nach einem Neustart (`Kette::folge`, `Kette::wechselbelege_aufnehmen`).
- ⚑ **Woher der Anker kommt:** Jeder volle Knoten meldet seinen jüngsten
  Wechselbeleg in der Zeile `wechselbeleg` mit dem Feld `anker`, fertig
  für `--anker`. Volle Knoten halten die Belege aller Epochen, ein Anker
  taugt also die ganze Vertrauensfrist, nicht nur so lange wie ein leichter
  Abzug.
- ⚠️ **Schwache Subjektivität:** Wer einen falschen Anker übernimmt, folgt
  einer falschen Geschichte; der Anker muss aus einer Quelle kommen, der man
  so traut wie der Stimmsatzdatei.
- Tests: `ab_einem_anker_von_aussen` (mit Gegenproben: falsche Bindung,
  fremder Abschluss, der alte Satz spricht danach nicht) und
  `ein_anker_von_aussen_traegt_ueber_die_ruhe` (ohne Anker und mit einem
  Anker auf einen anderen Block nicht; nach dem Neustart wieder ab dem
  Anker).

### v0.115.2 (2026-11-07): Das Stimmbuch unter Windows

- ⛔️ **Unter Windows scheiterte jedes Speichern des Stimmbuchs** (CI zu
  `88e7c3e`, `plattform-kerne` unter Windows rot): Zum Erzwingen auf die
  Platte wurde die Datei nur lesend geöffnet, und unter Windows verlangt
  das Schreibrecht. Weil vor jeder Stimme gespeichert wird und ohne
  Speichern nicht gestimmt wird, hätte ein Knoten unter Windows nie
  gestimmt.
- ⚑ **`Stimmbuch::speichern` schreibt, erzwingt und schliesst über
  denselben Griff**, dann wird umbenannt. Test `schreiben_und_lesen`.

### v0.115.1 (2026-11-07): Einen Anker ohne Abzug aufgeben

- ⛔️ **Der zustandslose Miner blieb eine Viertelstunde bei Höhe 0**
  (Podlauf `kurz-verstummen`): Nach seinem Neustart nahm er einen alten
  Anker (8 850), dessen leichten Abzug keine Gegenstelle mehr hielt, und
  fragte reihum ohne Ende (321 Mal `abzug_nichts`). Solange ein Abzug
  geholt wird, wartet auch die Selbstheilung.
- ⚑ **`Knoten::abzug_nichts`: Hatte ihn keine Gegenstelle, wird der Anker
  aufgegeben** (`abzug_aufgegeben`), neu gesucht, und derselbe zählt nicht
  mehr (höchstens 64 gemerkt). Test `einen_anker_ohne_abzug_gibt_er_auf`.
- ⚠️ **Die Brücke aus 0.115.0 trägt den gemessenen Fall nicht:** Im selben
  Lauf schloss die Kette während der Ruhe die Stillen aus, der Satz
  schrumpfte von 28 auf 16 Mitglieder, und das erste Zertifikat danach
  trugen 57 % des Satzes vor der Lücke. So kehrt die Finalität nach dem
  Ausfall von mehr als einem Drittel zurück, also ist das der Hauptfall,
  nicht der Rand. ⚑ Die Schwelle bleibt bei zwei Dritteln: Mit einem
  Drittel könnte eine Koalition dieser Grösse auf einem eigenen Zweig
  unterschreiben, ohne je doppelt zu stimmen (auf der Kette schweigt sie
  und wird ausgeschlossen), und der Knoten ohne Zustand nähme ihren höheren
  Anker. Solche Unterschriften zu schlachten fehlt; nach langer Abwesenheit
  gilt deshalb ein Prüfpunkt von außen. Der Anker von außen für den Knoten ohne Zustand ist der
  nächste Schritt.

### v0.115.0 (2026-11-07): Die Brücke über eine Lücke der Wechselbelege

- ⛔️ **Nach fünf Epochen ohne Finalität nahm ein zustandsloser Knoten nie
  wieder einen Anker an** (Podlauf `nacht-konsens`, Verstummen von zwölf
  der 28 Miner): Für die Epochen 11 bis 14 entstand kein Zertifikat, also
  kein Wechselbeleg, und der Satz von Epoche 15 war nirgends gebunden. Der
  zustandslose Miner gehörte zu den Stillen; nach seinem Neustart lehnte er
  jeden Anker und jeden Beleg mit `Unbekannt(15)` ab (262 und 425 Mal). Der
  Weg ab Genesis endete bei Block 16 525, weil die Zeugen nur ein Fenster
  hinter der Spitze gehalten werden. Dasselbe hätte jeden vollen Einsteiger
  über ein Zertifikat getroffen, für immer nach jeder solchen Ruhe.
- ⚑ **Die Brücke** (`wechsel::Folge::zertifikat_traegt`): Ein Zertifikat
  einer unbekannten Epoche trägt, wenn es gegen den jüngsten bekannten
  Satz aus dem Zustand davor mit mehr als zwei Dritteln trägt, alle
  Unterzeichner aus ihm und höchstens die Vertrauensfrist (112 Epochen)
  später. Ein falsches bräuchte so viel wie jedes Zertifikat dieses Satzes,
  und für eine zweite Unterschrift haftet er bis zum Ende der Sperrfrist.
  Kein neues Format, keine neue Regel der Kette.
- ⚑ **Der volle Knoten ersetzt einen Beleg, der nicht über die Lücke trägt**
  (`Kette::beleg_merken`), durch einen späteren derselben Epoche, der es
  tut; einen tragenden ersetzt keiner. Beim Laden gilt der spätere.
- 📌 **Verworfen nach Prüfung:** die Schlüssel neuer Mitglieder von der
  Gegenstelle nehmen (ein Aggregat mit einem Rogue-Key ginge durch), eine
  Vertrauensstufe von einem Drittel
  (schwächer als ein Zertifikat), eine Brücke vom Satz von außen (die
  Startmitglieder haften nach dem Wechsel für nichts), eine Regel „kein
  Zuwachs ohne Bindung“ in der Kette (sie entscheidet rückblickend, und
  die Ruhe kann gleich danach beginnen).
- ⚠️ **Offen:** Fällt mehr als ein Drittel des Satzes vor der Lücke für
  immer aus, oder unterschreiben in jedem Zertifikat danach neue Mitglieder
  mit, trägt keine Brücke; dann bleibt nur ein Anker von außen.
- Tests: `eine_luecke_wird_ueberbrueckt` (mit Gegenproben: zu wenig
  Gewicht, ein Unterzeichner außerhalb, jenseits der Vertrauensfrist, vom
  Satz von außen, ein Widerspruch über die Brücke) und
  `nach_einer_luecke_ersetzt_ein_tragender_beleg` (auch nach dem Neustart,
  Gegenprobe beim zustandslosen Knoten); beide scheitern ohne die Brücke.

### v0.114.0 (2026-11-06): Der fremde Zweig im Vorausspeicher, die Gabel an Block 1

- ⛔️ **Ein Validator baute den ganzen Lauf (1¾ Stunden) allein auf einem eigenen Zweig**
  (Podlauf `kurz-faelscher`): Er startete eine Sekunde zu spät, hatte Block
  2 der Mehrheit schon, Block 1 noch nicht, und baute in seinem Slot Block 1
  selbst auf Genesis, danach in jedem eigenen Slot weiter (ein Viertel der
  Slots). Die Blöcke der Mehrheit kamen über Gossip weit voraus an und
  lagen im Vorausspeicher; das Nachholen übersprang genau diese Höhen, beim
  Einspielen fielen sie still weg, und ein fremder Zweig galt nur für
  einen frischen Block an der nächsten Höhe. Weil er nur selbst baute und
  nichts übernahm, lief das Einspielen ohnehin nie. Nach 23 Minuten war der
  Speicher voll, die Zweigsuche fand die Gabel an Block 1 nicht
  (`PasstNirgends`, 361 Mal), und der Lauf endete mit einem Knoten bei Höhe
  3 072 von 10 255.
- ⚑ **`voraus_einspielen`: Schliesst ein Kandidat an der nächsten Höhe
  nicht an, beginnt die Zweigsuche** bei der Gegenstelle, die ihn schickte
  (`Vorausspeicher` führt sie je Block). Eingespielt wird jetzt **auch nach
  dem eigenen Block**. Kein neuer Weg für einen Angreifer: Einen fremden
  Block an der nächsten Höhe zu schicken, löste die Suche schon über Gossip
  aus, mit derselben Sperre nach einem Zweig, der nicht trägt.
- ⚑ **`Kette::eigener_hash(0)` ist der Startwert** einer Kette ab Genesis,
  der Vorgänger von Block 1. Ohne Rückwege hiess eine Gabel an Block 1
  `PasstNirgends`, jetzt ist sie wie jede andere unter den Rückwegen zu
  tief (`ZuTief`). 📌 Ein Neuaufbau ab Genesis fehlt weiter; mit dem
  Einspielen oben wird die Gabel nach wenigen Blöcken erkannt, und dann
  tragen die Rückwege.
- Verworfen: nicht bauen, solange höhere Blöcke bekannt sind. Ein Angreifer
  könnte Höhen unter der Schranke der Slots behaupten und ehrliche Erzeuger
  so anhalten.
- Tests `eine_gabel_an_block_eins` (Kette, flach gewechselt, ohne Rückwege
  `ZuTief` statt `PasstNirgends`) und
  `ein_fremder_zweig_im_vorausspeicher_startet_die_suche` (Knoten), beide
  mit Gegenprobe gegen den alten Stand.

### v0.113.2 (2026-11-06): Der tiefe Zweigwechsel mit einem Zertifikat über der Gabel

- ⛔️ **Vier Knoten blieben nach einer langen Trennung auf ihrem Zweig**
  (Nachtlauf, 900 s Nordamerika und Asien): Die Vorprüfung vor dem
  Neuaufbau (7.7a) nahm `Kette::pruefpunkt_traegt`, verglich also den
  zertifizierten Block mit dem **eigenen** an dieser Höhe. Trug der Zweig
  der Mehrheit ein Zertifikat für einen Prüfpunkt über der Gabel, trug es
  nie (`TraegtNicht(21498, PruefpunktTraegtNicht)`, 20 Mal); wer vor dem
  ersten solchen Zertifikat wechselte, kam durch.
- ⚑ **`Kette::pruefpunkt_traegt_im_zweig`**: der zertifizierte Block aus
  dem Zweig (über der Gabel) oder der eigene (darunter), und mehr als zwei
  Drittel des Satzes, aber nur gegen einen Satz, der vor der Gabel
  feststand (Epoche der Gabel und die nächste); einen späteren bestimmt
  jeder Zweig selbst. Quelle, Bindung und Reihenfolge prüft wie bisher das
  Nachrechnen mit dem vollen Zustand. Fälschen braucht weiter die
  Unterschriften von mehr als zwei Dritteln.
- Test `eine_gabel_tiefer_als_die_rueckwege` mit einem Zertifikat über der
  Gabel (mit der alten Vorprüfung scheitert er wie im Lauf) und drei
  Gegenproben der Vorprüfung.

### v0.113.1 (2026-11-05): Die Prompt-Länge im Protokoll

- `stichprobe_nachgerechnet` trägt `prompt_laenge`: Ab ihr hat der Checker
  die Wahl der Tokens geprüft, null heisst ungeprüft. 📌 Im Netzlauf mit
  0.113.0 liess sich sonst nicht zeigen, dass die Prüfung lief.

### v0.113.0 (2026-11-05): Das Nachrechnen prüft die Wahl des Tokens

- ⚑ **Nachrechnen und Komitee mit der Prompt-Länge** aus der Kennung des
  ersten Segments (`myl_types::prompt_laenge`; `verlauf_pruefen` sichert,
  dass alle Segmente dieselbe nennen): Ein Pod, der an einer erzeugten
  Position nicht den Argmax nimmt, wird gefunden, auch wenn sein Zwilling
  mitspielt (VERIFICATION 0.28.0). Beschuldigt wird das Mitglied mit dem
  Kopf.
- ⚠️ Gefälscht werden kann die Länge nur von Tür und Pod zusammen; der
  Beleg des Nutzers trägt sie nicht.

### v0.112.0 (2026-11-05): Spurablagen in Stücken

- ⚑ **`Nachforderung::SpurenAblegenTeil`** (angehängt) und
  `Knoten::ablage_stueck`: Eine Ablage, die nicht in eine Nachricht passt,
  kommt in Stücken; der Knoten reicht die Stücke seines Podwerks über das
  Netz an das Mitglied weiter, das Mitglied setzt sie wie Verlauf und
  Schiedsbeleg zusammen (`nachschub::Belegstuecke`, je Absender und
  Abdruck, höchstens acht zugleich, die älteste fällt) und legt die ganze
  danach ab wie eine in einem Stück, also aus dem Netz nur mit dem
  unterschriebenen Bündel.

### v0.111.0 (2026-11-05): Spurablagen mit dem unterschriebenen Bündel, nach dem Ruhen wieder anmelden

- ⛔️ **Eine Spurablage aus dem Netz nur mit dem unterschriebenen Bündel**
  (`shardfuehrung::ablage_beglaubigt`): Ablegen darf jeder, auch der
  Torknoten, dessen Podwerk koordiniert, aber nur mit dem Bündel, dessen
  Gesamtunterschrift gegen die Mitglieder des Pods trägt (wie bei der
  Kette); ohne Prüfung nur vom eigenen Podwerk. Ersetzt die Regel aus
  0.110.0 („nur von Mitgliedern“): 📌 Sie traf den Torknoten, und im
  kurzen Netzlauf kam keine Spur mehr an. Test
  `eine_ablage_braucht_das_unterschriebene_buendel` mit Gegenproben (ohne
  Bündel, andere Wurzel, eine Unterschrift zu wenig, erfundene).

- 📌 **Ein ruhender Miner meldet sich selbst neu an**
  (`Knoten::nach_dem_ruhen_anmelden`, CONSENSUS 7.9): Bis hierher meldete
  sich ein Knoten nur an, solange er gar nicht eingetragen war; ein
  ehrlicher Validator, der eine Weile offline war, blieb für immer aus dem
  Satz. Die Kette lässt ihn erst nach der Wartezeit seiner Ruhen wieder
  hinein (`myl-ledger` 0.56.0); ein Getilgter bleibt draussen.

### v0.110.0 (2026-11-05): Schiedsbeleg und Verlauf in Stücken, Spurablagen nur von Mitgliedern

- ⚑ **Schiedsbeleg und Verlauf in Stücken** (`Nachforderung::SchiedsbelegTeil`,
  `Nachforderung::VerlaufTeil`, angehängt; `nachschub::Belegstuecke`): Beide
  wachsen mit der Länge der Sitzung, und ab rund tausend Positionen
  passten sie nicht mehr in eine Antwort. Dann antworteten Anfechter und
  Mitglieder mit nichts, der Prüfer konnte eine lange Sitzung nicht
  nachrechnen, und das Komitee bekam keinen Beleg: ein Schlupfloch für
  einen Pod, der in langen Sitzungen fälscht. Jetzt Stücke bis 3 MiB mit
  dem Abdruck des Ganzen, lückenlos, ganz höchstens 64 MiB; der Verlauf je
  Fall und Gegenstelle (sonst mischte ein unehrliches Mitglied seine
  Stücke unter die eines ehrlichen), höchstens acht zugleich, die älteste
  fällt; am Ende muss der Abdruck stimmen. Test `ein_beleg_in_stuecken`.
- ⛔️ **Spurablagen nur von Mitgliedern des Pods** (`Knoten::spur_ablegen`):
  📌 Bis hierher prüfte eine Ablage nur sich selbst. Jede Gegenstelle im
  Netz konnte stimmige, erfundene Ablagen schicken und mit sechzehn davon
  die echte verdrängen; dann lieferte niemand mehr den Verlauf. Jetzt nur
  von einem Mitglied des Pods (die Gegenstelle der Verbindung, durch
  libp2p beglaubigt, gegen die eingetragene Netzadresse) oder vom eigenen
  Podwerk, je Absender, Epoche und Pod eine, und bei voller Ablage fällt
  die älteste Epoche zuerst (`SPURABLAGEN_HOECHSTENS` 32).

### v0.109.0 (2026-11-05): Der volle Einsteiger über ein Zertifikat

- ⚑ **Ein voller Einsteiger sucht seinen Anker wie der zustandslose**
  (`Knoten::anker_suche_pflegen`, `Nachforderung::VollerAnker`,
  `Kette::voller_anker`): ein Zertifikat, das eine Epochengrenze mit
  vollem Abzug endgültig macht, geprüft über die Wechselbelege ab Genesis;
  dann der volle Abzug dort. Die Gegenstelle nimmt es aus ihren jüngsten
  Zertifikaten oder aus den Abschlüssen ihrer Wechselbelege. Damit braucht
  das Netz keine Anker im Programm mehr (`Netz::abzuege`); einer gilt nur
  noch, wenn keine Gegenstelle einen liefert, sonst folgt der Knoten ab
  Genesis. Der Anker des Betreibers (`--abzug`) geht weiter vor. Test:
  `der_anker_fuer_einen_vollen_einsteiger`.
- Die Suche fragt höchstens einmal je Sekunde und endet früh, wenn genug
  Gegenstellen „keiner“ antworten, statt zehn Sekunden zu warten.

### v0.108.1 (2026-11-05): Wer ruht, wird nicht gezogen; die Schranke der Höhe

- 📌 **Wer ruht, wird nicht gezogen** (`Kette::erzeugersatz_von`): Der Satz
  einer Epoche steht zwei Epochen voraus fest, und im Netzlauf mit einem
  Doppelerzeuger baute der Geschlachtete noch drei Epochen weiter. Für die
  Ziehung fällt ein Ruhender jetzt sofort heraus; für die Finalität bleibt der
  Satz fest. Die Mitwirkung liegt im kleinen Baum, also ziehen auch
  zustandslose Knoten gleich.
- ⚑ **Fund 634 entscheidbar** (`Kette::hoehen_schranke`): Jeder Block
  verbraucht mindestens einen Slot, und jeder Zweig zweigt über dem
  endgültigen Prüfpunkt ab. Mit Höhe `h` und Slot `s` eines eigenen Blocks
  dort ist jede ehrliche Höhe höchstens `h + (Slot jetzt − s)`.
  `fordere_nach` hört und fordert keine Höhe darüber (`hoehe_erfunden` im
  Protokoll), auch nicht mit einer gültigen Unterschrift.
- Folgt `myl-ledger` 0.55.0 (`Mitwirkung::getilgt`).

### v0.108.0 (2026-11-05): Gabeln tiefer als die Rückwege, Prüfrollen gegen den Konsens, eine niedrigere Nummer geht vor

- ⚑ **Gabeln tiefer als die Rückwege** (`Kette::zweig_boden`,
  `Kette::neu_aufsetzen_bei`): Liegt der Gabelpunkt unter den 600 Blöcken
  der Rückwege (bei 500 ms fünf Minuten Trennung) oder hat ein Neustart sie
  gelöscht, baut die Kette den Stand am Gabelpunkt aus ihrem jüngsten
  vollen Abzug darunter neu auf und rechnet die eigenen Blöcke bis dorthin
  aus der Kettendatei nach, wie beim Wiederanlauf (Zustände an
  Wiederherstellungspunkten). Kein neues Dateiformat.
  ⛔️ Nie unter den endgültigen Prüfpunkt; vor dem Neuaufbau müssen
  Erzeuger und Zertifikate des fremden Zweigs tragen, und der Abzug muss
  der eigene Block an seiner Höhe sein. Trägt der fremde Zweig nicht, zurück
  auf den eigenen, aus dem Abzug, wenn die Rückwege nicht mehr reichen.
  Test: `eine_gabel_tiefer_als_die_rueckwege`. 📌 Dafür liest
  `Kette::eigener_hash` den eigenen Block unter dem Fenster aus der
  Kettendatei; sonst fand die Kette den Gabelpunkt nie (`PasstNirgends`).
- **Die Ablage hält den jüngsten Abzug unter dem endgültigen Prüfpunkt**
  (`Ablage::ablegen_und_halten`), auch wenn die Finalität länger als zwei
  Epochen ruht.
- **Zweigsuche bis zum endgültigen Prüfpunkt**, gedeckelt auf 256 MiB, und
  sie holt nur, bis der fremde Zweig über die eigene Höhe reicht. Eine
  Gegenstelle, deren Zweig nicht trug, wird zehn Minuten nicht gefragt.
  Der eigene gerechtfertigte Prüfpunkt zählt in der Vorauswahl auch, wenn
  die Rückwege nicht bis zu ihm reichen.
- ⚑ **Prüfrollen gegen den Konsens** (Merkmal `konsensrollen`, nie im
  ausgelieferten Programm, Modul `konsensrollen`): `MYL_ZURUECKHALTEN_MS`
  hält jeden eigenen Block zurück, `MYL_DOPPELT_ERZEUGEN=1` baut im selben
  Slot zweimal, `MYL_UHR_VERSATZ_MS` verstellt die Uhr für Slots und
  Annahmeregel (`Knoten::wanduhr_ms`).
- 📌 **Eine niedrigere Nummer geht vor** (`Mempool::ende_tauschen`): Ist das
  Kontingent eines Absenders (64) voll, verdrängt eine frühere Nummer seine
  höchste. Nach einem Zweigwechsel kommen die Transaktionen des verlassenen
  Zweigs zurück; wurden sie abgewiesen, klaffte eine Lücke, die späteren
  verfielen, und im kurzen Netzlauf mit Laststufen kamen 320 angenommene
  Transaktionen in keinen Block. Test: `eine_niedrigere_nummer_geht_vor`.
- **`Netz::stimmsatz_inaktiv_epochen`**: auf der Probekette zwei Epochen
  bis zum Ruhen, sonst 24 (`stimmsatz::Regeln::ausschluss_punkte`).

### v0.107.1 (2026-11-04): Eine Gabel an der nächsten Höhe wird erkannt, Anker reihum

- 📌 **Ein fremder Block an der nächsten Höhe passt nicht an, er ist nicht
  unbelegt.** `Kette::erzeuger_traegt` prüfte Slot und Ziehung für jeden
  Block an der nächsten Höhe, auch wenn er nicht an die eigene Spitze
  anschloss. Ein fremder Zweig liegt aber womöglich früher in der Zeit,
  sein Slot also unter dem eigenen letzten; dann hiess der Block
  `ErzeugerUnbelegt` statt `PasstNichtAn`, und die Zweigsuche begann nie.
  Im langen Netzlauf mit Laststufen bauten so nach der Stufe 1600/s
  mehrere kleine Gruppen von Minern auf eigenen Zweigen weiter, bis zu
  über 2 000 Blöcke hinter der Mehrheit (die Sicherheit hielt: gerechtfertigt
  wurde nur auf dem Zweig der Mehrheit). Jetzt gilt der Plan nur für einen
  Block auf der eigenen Spitze. Test: `ein_fremder_zweig_passt_nicht_an`.
- 📌 **Der zustandslose Knoten fragt reihum nach einem Anker**
  (`anker_reihum`), nicht immer die ersten vier Gegenstellen. Sassen die
  auf einem Zweig der Minderheit, lagen ihre Anker unter der eigenen Höhe,
  und die Selbstheilung fand in 54 Versuchen keinen. Dieselbe Lehre wie
  bei den Zeugennachfragen (v0.98.1).

### v0.107.0 (2026-11-04): Rotierender Erzeuger, Wahl des Zweigs, Stimmbuch

Jeder volle Miner erzeugt in den Slots, für die der Plan ihn zieht; die
Kette folgt dem Zweig mit dem höheren gerechtfertigten Prüfpunkt, dann dem
längeren. Vorbild ist Ebb-and-Flow (Neu, Tas, Tse): eine verfügbare Kette,
deren Präfix die Prüfpunkte aller endgültig machen.

- ⚑ **Der Erzeuger eines Blocks ist der für seinen Slot Gezogene**
  (`Kette::erzeuger_fuer`), aus dem Satz der Epoche aus dem Zustand
  (`Kette::erzeugersatz_von`), auch wenn er die Finalität nicht trägt; ohne
  Satz der von aussen. Der Slot liegt nach dem des Vorgängers. Für einen
  Block, der nicht anschliesst (beim Nachholen), genügt ein Mitglied; geholt
  wird Block für Block mit dem vollen Plan.
- ⚑ **Die Saat des Plans** setzt der Wechsel nach `e` aus `β` der Vorepoche
  (`Kette::erzeugersaat_fuer`); fehlt es, gilt die alte weiter. Kein
  Rückfall auf eine mahlbare Quelle.
- ⚑ **`Kette::zweig_folgen`**: höherer gerechtfertigter Prüfpunkt, dann
  grössere Höhe; bei Gleichstand bleibt die Kette. Erst aus den Köpfen, dann
  zurückrollen und Block für Block nachrechnen; trägt einer nicht oder ist
  das Ergebnis nicht besser, zurück auf den eigenen Zweig. ⛔️ Nie unter den
  Boden der Rückwege.
- ⚑ **Die Zweigsuche im Knoten**: Ein Block, der an oder unter der nächsten
  eigenen Höhe nicht anschliesst, und eine Gegenstelle mit mehr Höhe oder
  einem höheren Zertifikat: Geholt wird ab 16 Blöcken darunter, dann doppelt
  so tief, nie unter den Boden; weiter, solange der fremde Zweig noch nichts
  verspricht und die Gegenstelle mehr hat.
- ⚑ **Die Uhr nur in der Annahmeregel**: Ein Block aus einem Slot, der nach
  der eigenen Uhr mehr als eine Sekunde in der Zukunft beginnt, wird nicht
  angenommen, im Gossip, beim Nachholen und beim zustandslosen Knoten.
- ⚑ **Jeder volle Miner erzeugt** mit seinem Konsensschlüssel, am Beginn
  jedes Slots, für den er gezogen ist, nie zweimal im selben; eigene
  Transaktionen nimmt er selbst auf, seine Zeugen liegen auf der Platte, und
  die Erzeugerliste der Zeugenstücke umfasst jeden, der in der laufenden
  oder nächsten Epoche gezogen werden kann. Auch der Erzeuger aus der
  Genesis fragt bei Stille nach.
- ⚑ **Das Stimmbuch** neben der Kettendatei (`stimmbuch`): die letzte eigene
  Prüfpunktstimme und der letzte eigene Slot. Eine neue Stimme nur mit
  höherem Ziel und keiner niedrigeren Quelle (dann widerspricht
  sie keiner früheren), dieselbe noch einmal ja; geschrieben, bevor die
  Unterschrift das Haus verlässt.
- ⚑ **Die Slotlänge je Netz** (`Netz::slot_ms`): Probekette 500 ms,
  Testnetz 1 s. `--blocktakt` ist die Slotlänge, gilt für jeden Knoten und
  muss bei allen gleich sein; die Befehlszeile setzt ohne Angabe die des
  Netzes. Proben über die Bibliothek ohne Takt bauen nur auf Zuruf
  (`Knoten::erzeuge_block`, im ersten eigenen Slot nach dem des Kopfs).
- Die Aufnahme schreibt den gerechtfertigten Prüfpunkt mit seinem Block
  (`gerechtfertigt`, `gerechtfertigt_block`): Mit rotierenden Erzeugern
  kommt die Höhe nie zur Ruhe, und ein Lauf vergleicht die Knoten dort.
- Tests: nur der für den Slot Gezogene kommt durch, ein früherer Slot nicht,
  ein Block weiter vorn mit einem Mitglied; die Wahl des Zweigs (länger,
  kürzer, gleich lang, ein Block, der nicht trägt, der höhere Prüfpunkt vor
  der Länge, der Boden); das Stimmbuch; ein Knoten folgt über das Netz dem
  längeren Zweig.

### v0.106.0 (2026-11-04): Zurückrollen bis zum endgültigen Prüfpunkt

Vorbereitung auf einen rotierenden Erzeuger, bei dem eine Kette den Zweig
wechseln können muss. Noch wechselt kein Knoten von sich aus; das kommt mit
der Wahl des Zweigs.

- ⚑ **`Kette::zurueckrollen_bis(ziel)`**: Je angewandtem Block über dem
  endgültigen Prüfpunkt hebt die Kette einen Rückweg auf (Zustand über
  `myl_ledger`, dazu Vorgänger, Block und, an Epochengrenzen und
  Ziehungen, was sie neben dem Zustand ableitet), auch für eigene Blöcke,
  höchstens `RUECKWEG_HOECHSTENS` (vier Prüfpunkte). Zurückgenommen werden
  Zustand, Höhe, letzter Hash, `bekannt`, `verlauf`, offene Zuteilungen und
  die letzte Ziehung, dann Kettendatei (`Kettenspeicher::kuerzen_nach`),
  Abzüge über dem Ziel (`Ablage::entfernen_ueber`), Historienbaum,
  Zertifikate und Zeugen; die Transaktionen der zurückgenommenen Blöcke
  gehen in den Mempool zurück.
- ⛔️ **Nie unter `Kette::rueckweg_boden`**: den endgültigen Prüfpunkt, die
  Basis, und nur so weit, wie Rückwege da sind (nach einem Neustart
  keine). Ein zustandsloser Knoten rollt nicht zurück; er hält die
  Sammlungen nur teilweise und verankert neu.
- 📌 Ein Ziel genau am endgültigen Prüfpunkt nimmt auch den Block zurück,
  der dessen Zertifikat trug; der Zustand nennt dann einen älteren
  endgültigen Prüfpunkt, der Boden bleibt trotzdem, weil die Rückwege
  darunter fehlen.
- Tests: drei Blöcke zurück und einem neuen Zweig folgen (Wurzel, Mempool),
  Boden am endgültigen Prüfpunkt; zurück über eine Epochengrenze;
  Kettendatei gekürzt über eine Stütze, und ein Neustart spielt den neuen
  Zweig nach.

### v0.105.0 (2026-11-04): Gerechtfertigt und endgültig, Quelle je Stimme

- ⚑ **Abgestimmt wird mit der Quelle aus dem Zustand**: Beim
  Anwenden eines Prüfpunktblocks vermerkt die Kette den dann
  gerechtfertigten Prüfpunkt (`Kette::quelle_an`); jede Stimme für diesen
  Prüfpunkt nennt ihn, gezählt werden nur Stimmen mit ihm, und ein
  Zertifikat trägt nur mit ihm. So stimmen alle auf einem Zweig gleich,
  auch wenn das vorige Zertifikat erst später in einen Block kommt, und
  eine wiederholte Stimme ist dieselbe.
- ⚑ **Ein Zertifikat rechtfertigt, endgültig macht erst das nächste**:
  Über einem gerechtfertigten Prüfpunkt wird nicht mehr gestimmt
  (`Kette::gerechtfertigt_bis`); `bestaetigt_bis` ist der jüngste
  endgültige und folgt einen Prüfpunkt später. Die Größenzeile führt
  `pruefpunkt_gerechtfertigt` neben `pruefpunkt_bestaetigt`.
- ⚑ **Umschließende Stimmen werden gemeldet**: Eine eingehende Stimme wird
  gegen alle aufgehobenen Stimmen desselben Wählers geprüft, nicht nur
  gegen die derselben Höhe.
- ⚑ **Wechselbelege und Anker nur endgültig**: Ein Wechselbeleg trägt das
  abschließende Zertifikat mit (`Wechselbeleg::abschluss`), und der Anker
  eines leichten Abzugs ist die Quelle eines Zertifikats, das sie
  endgültig macht (`Folge::endgueltig_durch`, sonst
  `Folgefehler::Offen`). Ein nur gerechtfertigter Prüfpunkt kann auf einem
  Zweig liegen, den die Kette später verlässt. Belege im alten Format liest
  die Ablage nicht mehr.
- Tests: Rechtfertigung bei 150, Endgültigkeit erst mit dem Zertifikat von
  300, eine andere als die vermerkte Quelle trägt nicht; Anker erst aus
  einem abschließenden Zertifikat; Wechselbelege ohne passenden Abschluss
  (kein direkter Nachfolger, anderer Block, zu wenig Gewicht) brechen ab.

### v0.104.0 (2026-11-04): Der Satz aus dem Zustand trägt die Finalität, Wechselbelege, falscher Austeiler

- ⚑ **Rollentrennung (7.8 Schritt 2):** Über Prüfpunkte, Stimmen als
  Transaktion, Streitfälle und den Topf der Validatoren entscheidet der
  Satz, der die Finalität der Epoche trägt
  (`Kette::finalitaetssatz_von`): in der Startphase der Satz von außen,
  danach nur der Satz aus dem Zustand, und nur, wenn er tragfähig ist; nie
  zurück, nie für eine Epoche vor der Vorepoche. Die Blöcke unterschreibt
  weiter ein Mitglied des Satzes von außen. Jeder Knoten stimmt, wenn er im
  Satz der Epoche des Prüfpunkts steht, und trägt fehlende Stimmen je
  Epoche nach. 📌 Im langen Netzlauf `nacht-saat` stimmten nur die
  Mitglieder des Satzes von außen, und der Satz aus dem Zustand schrumpfte
  auf sie (acht auf drei), mit ihm der Kreis der Saat.
- ⚑ **Wechselbelege (7.3, 7.4, `wechsel.rs`):** Die Stimme unterschreibt die
  Bindung an die Sätze der beiden folgenden Epochen. Jeder Knoten hebt je
  Epoche einen Beleg auf (Zertifikat und die beiden Sätze, neben der
  Kettendatei in `wechselbelege.dat`) und liefert ab einer Epoche auf
  Nachfrage (`Nachforderung::Wechselbelege`). Ein zustandsloser Einsteiger
  prüft seinen Anker gegen die Folge ab Genesis; fehlt ihm eine Epoche,
  holt er die Belege der Gegenstelle, die den Anker nannte, und prüft
  erneut. Das ersetzt den Satz der Genesis als einzige Prüfung eines
  Ankers.
- ⚑ **Merkmal `falscher_austeiler`** (nie im ausgelieferten Programm): Mit
  `MYL_SAAT_FALSCH=1` verschlüsselt der Saatdienst dem ersten fremden Sitz
  einen um eins verschobenen Wert und legt in ungeraden Epochen nicht
  offen. Das Protokoll `saat_schluessel` nennt dazu ausgeteilt,
  Beschwerden und Offenlegungen.
- Tests: wer die Finalität trägt (Startphase, Wechsel, nicht tragfähig,
  zu alt, kein Rückfall); die Folge der Wechselbelege samt Gegenproben und
  Ablage; fehlt `β`, wartet die Stichprobe auf das nächste; der falsche
  Austeiler des Prüfbaus in ungerader und gerader Epoche.

### v0.103.0 (2026-11-03): Die Saat aus dem Stimmsatz

- ⛔️ **Die Kette zieht nicht mehr mit dem Zertifikat**, sobald es für die
  Epoche nach der gezogenen einen Saatschlüssel gibt: Gezogen wird mit dem
  ersten `β` danach. Die Epochensaat kommt dann aus `β` der laufenden
  Epoche; fehlt es, bleibt sie, und die Zuteilung wiederholt sich. ⛔️ Kein
  Rückfall auf Blockhash oder Zertifikat, sonst lohnte es, `β` zu
  verhindern. Nur in der Startphase ohne Schlüssel gilt der alte Weg.
- ⚑ **Der Saatdienst** (`saatdienst`): leitet aus dem Zustand ab, was zu
  senden ist (Schlüssel eintragen, austeilen, prüfen und beschweren,
  offenlegen, Anteile), und wiederholt Verlorenes nach 300 Blöcken. Seine
  Anteile prüft er vor dem Senden selbst; ⛔️ signiert wird nie vor der
  Epoche, denn ihr Schlüssel entsteht erst im Wechselblock.
- ⚑ **`saatgeheimnis`**: die eigene BLS-Signatur über eine feste Botschaft,
  gehasht; eindeutig, also nach jedem Neustart dasselbe, und der geheime
  Teil verlässt den Schlüsseltyp nicht.
- ⚑ **Ein eigener Mindesteinsatz für den Stimmsatz, nur auf der
  Probekette** (ein halbes MYL, `Netz::stimmsatz_mindesteinsatz`): Mit dem
  abgeleiteten (1 250 MYL) entstand in keinem Netzlauf ein Satz aus dem
  Zustand, also auch keine Saat. Jedes andere Netz rechnet `S_min`; eine
  Probe hält das fest.
- Protokoll: `saat` (Vorgang, Epoche), `saat_schluessel` (Quelle,
  Qualifizierte, Schwelle, Sitze), `saat_beta`. 📌 Zuerst hiess ein Feld
  `art`; das trägt jede Zeile schon, und der Schutz aus Fund 64 brach den
  Test ab.

### v0.102.1 (2026-11-03): Nachtragen mit dem Hash aus dem Zustand

- 📌 **Der kurze Netzlauf fand es:** In 22 von 54 Zertifikaten fehlte ein
  Mitglied, nachgetragen hatte keiner. `stimmen_nachtragen` nahm den Hash
  aus dem Verlauf der Kette, der nur 256 Blöcke hält; nachgetragen wird erst
  300 Blöcke später. Jetzt aus `pruefpunkt_hashes` im Zustand, gegen die die
  Kette die Stimme ohnehin prüft.

### v0.102.0 (2026-11-03): Stimmen als Transaktion, Korrelationsstrafe

- ⛔️ **`PruefpunktBezeugen` in `anwenden`**: Mitglied des Satzes von
  aussen oder des Satzes aus dem Zustand, Hash wie in `pruefpunkt_hashes`;
  zählt für Topf und Teilnahme. Die Unterzeichner eines Zertifikats werden
  ebenso je Prüfpunkt vermerkt. Der Zustand führt die Prüfpunkthashes beim
  Anhängen der Historie.
- ⚑ **Der Knoten trägt seine Stimmen nach** (`stimmen_nachtragen`): Steht
  seine Stimme über einen Prüfpunkt der laufenden oder der vorigen Epoche
  zwei Prüfpunkte später nicht im Zustand, geht sie als Transaktion, je
  Prüfpunkt einmal, höchstens zwei je Aufruf. Auch für Prüfpunkte, über die
  er nicht gestimmt hat, weil das Zertifikat vor ihm da war. Nicht der
  Erzeuger: Er stimmt mit einem anderen Schlüssel und legt seine Stimme
  selbst ins Zertifikat.
- ⛔️ **`doppelbeleg_buchen`** führt die Buchung für die Korrelation, hält
  die Kündigungen des Schuldigen fest, ruft
  `myl_tokenomics::slashing::korrelation_buchen` mit dem Gewicht in Einsatz
  und lässt ihn im Satz aus dem Zustand ruhen. Die Unterschriften der Epoche
  gehen nicht mehr an `fortschreiben`.
- Neuer Test `eine_stimme_als_transaktion_zaehlt_einmal`; der Test der
  Doppelsignatur prüft die Korrelation samt festgehaltener Kündigung.

### v0.101.0 (2026-11-03): Die Regeln des Stimmsatzes

- ⚑ `Kette::satzregeln` (CONSENSUS 0.78.0): Mindesteinsatz,
  **Arbeitsschwelle ein Viertel** des nach Einsatz gewichteten Medians,
  Mindestgewicht vier Mindesteinsätze (für ein Hauptnetz vor Genesis
  festzulegen). Der Epochenwechsel gibt dem Stimmsatz die bezeugte Arbeit je
  Miner und die Unterschriften in den Prüfpunktzertifikaten mit, bevor der
  Topf der Validatoren sie leert. Der Satz wirkt weiter noch nicht.

### v0.100.1 (2026-11-03): Der Validator als Anfechter nimmt seinen eigenen Beleg

- ⛔️ **Ist ein Validator selbst der Anfechter, rechnet er mit seinem eigenen
  Beleg nach** (`schied_pflegen`), statt ihn über das Netz bei sich selbst
  anzufragen. 📌 Nachtlauf `nacht-ablage` vom 2026-11-02: Acht Streitfälle
  gegen den Fälscher verfielen, und **in allen acht war der Anfechter ein
  Validator** (k2, k7, k10). Genau dieser fragte sechsmal sich selbst
  („Failed to dial the requested peer“), stimmte nach der halben Frist nach
  der Regel „Beweislast beim Anfechter“ gegen die eigene Anfechtung, und mit
  zwei von vier Stimmen kamen zwei Drittel nicht zustande. Alle 40 übrigen
  Streitfälle endeten `podfalsch`. Seine Stimme im eigenen Fall gibt ihm
  nichts, was er nicht schon hat: Ein unehrlicher Validator kann in jedem
  Fall so stimmen. ⚠️ Möglicherweise war das schon die Ursache der sieben
  verfallenen Fälle vor v0.99.4; nachprüfen lässt es sich nicht mehr, die
  Protokolle jenes Laufs sind überschrieben. Der Vorrang bleibt richtig.

### v0.100.0 (2026-11-02): Der Stimmsatz der übernächsten Epoche

- ⚑ Der Epochenwechsel schreibt den Stimmsatz für die übernächste Epoche
  fort (`myl_ledger::stimmsatz::fortschreiben`, CONSENSUS 0.77.0), mit dem
  Mindesteinsatz der Kette. `groessen` trägt `stimmsatz_kuenftig` und
  `stimmsatz_gewicht`. Er wirkt noch nicht: Heute muss jeder Block von einem
  Mitglied des Satzes unterschrieben sein, und der Erzeuger ist kein
  eingetragener Miner mit Einsatz; ein Umschalten ohne Regel für ihn hielte
  die Kette an (Schritt 2, mit 7.7).

### v0.99.4 (2026-10-31): Das Komitee erreicht den Anfechter, der Lügner bleibt einer

- ⛔️ **Vorrang für die Anfechter offener Streitfälle** (bei Validatoren,
  höchstens 16, `vorrang_pflegen`). 📌 Nachtlauf `nacht-ablage`: Sieben
  Streitfälle verfielen. Jedes Mal kam die Anfrage eines Validators nach dem
  Beleg nie beim Anfechter an (sechs Versuche, die ausgehenden Plätze voll,
  wie Fund 674); nach der halben Frist stimmte er nach der Regel „Beweislast
  beim Anfechter“ gegen ihn, und zwei Drittel kamen nicht zustande. Der
  Anfechter beantwortete jede Anfrage, die ihn erreichte (142 von 142). Der
  Anteil der Pods bleibt je Epoche zwischengespeichert, der Anteil der
  Schiedsrunde wird bei Änderung neu gesetzt.
- ⚑ **`--selbstprobe-aus`, nur mit dem Merkmal `pruefnetz`**: für die Rolle
  des Lügners im Prüfstand. 📌 Fund 664 war nicht das Messfenster: Mit der
  Selbstprobe (0.82.0) sagte der Lügner nach seiner ersten Epoche von sich
  aus ehrlich zu (914 statt 1 µs je Ebene) und war bei der zweiten Position
  keiner mehr; gesperrt wurde er in allen Läufen bei der ersten. Kein
  Angriffsweg: Ein echter Betrüger schaltet die Selbstprobe ohnehin ab. Im
  Freigabebau gibt es den Schalter nicht.

### v0.99.3 (2026-10-31): Der Checker nennt den Beschuldigten richtig

📌 Nachtlauf `nacht-ablage` (2026-10-30, 5 h 10 min bis zum Ende; Z1 und
Z2 belegt): 51 Abweichungen standen im Protokoll ohne Beschuldigten, und
die Auswertung zählte sie als „beschuldigt Ehrliche“, obwohl jede
Schiedsrunde dieser Pods den Fälscher verurteilte.

- ⚑ **`stichprobe_nachgerechnet` nennt den Beschuldigten aus dem
  Prüfauftrag**, nach der Regel der Schiedsrunde
  (`myl_ledger::pruefung::beschuldigter`, CONSENSUS 0.76.1). Bis hierher
  rechnete das Protokoll die Layer-Grenzen aus den Zusagen von jetzt und
  fand für ältere Epochen keinen Pod. Nur ohne Auftrag noch der alte Weg.

### v0.99.2 (2026-10-30): Nur die Antwort auf die Zeitprobe zählt

- ⛔️ **Zeitproben gehen mit Zweck hinaus** (`NodeCommand::AnfrageMitZweck`,
  NETWORKING 0.24.0), und nur ein `Nichts` oder ein Fehlschlag **mit diesem
  Zweck** zählt als Abweisung der Probe. Bis hierher zählte jedes `Nichts`
  einer gemessenen Gegenstelle, auch eines auf eine Blocknachforderung
  oder aus der Drossel; eine Folge davon wird zum Verdacht und zum Zeugnis
  gegen ein ehrliches Mitglied. Die offene Empfehlung „Antwortmarken für alle
  Nachforderungen“ ist damit für die Messung erledigt.
- 📌 **Zweiter Fehler an derselben Stelle**: Ein `Nichts` einer gemessenen
  Gegenstelle wurde abgefangen und erreichte die Buchführung des Nachholens
  nie (wer leer antwortete, wurde nicht übergangen). Jetzt geht es den
  gewöhnlichen Weg; nur die Quelle des Dateiholens bleibt eigens behandelt.
- Test `nur_die_antwort_auf_die_probe_zaehlt` über den Ereignisweg (ohne
  Zweck berührt nichts die Messung, mit Zweck ist es eine Abweisung).

### v0.99.1 (2026-10-30): Der zustandslose Knoten holt im Ganzen nach

📌 Kurzlauf `kurz-ablage` (abgebrochen): Nach einer Trennung folgte der
zustandslose Miner genau im Takt des Erzeugers, 130 Blöcke dahinter, und
holte nie auf. Weil er nie 30 s stillstand, griff auch die Selbstheilung
nicht. Im Protokoll drei Verschwendungen:

- ⚑ **Ein Block, der neu ins Wartefenster kommt, zählt als geliefert**:
  Bis hierher galt nur ein angenommener Block, und beim zustandslosen
  Knoten wird keiner sofort angenommen. Die Kette des Nachforderns riss ab,
  und der nächste Bereich kam erst mit dem nächsten Block über das Gossip,
  einmal je Takt.
- ⚑ **Die Bereichsplanung kennt das Wartefenster**: Blöcke, die schon auf
  ihren Zeugen warten, werden nicht noch einmal geholt (im Protokoll immer
  wieder einzelne Blöcke derselben Höhe).
- ⚑ **Zustandslos nur bis zum Rand des Wartefensters**: Was darüber liegt,
  wurde geholt und gleich verworfen.
- Die Lieferung nennt `gewartet`. Test
  `ein_zurueckgefallener_holt_mit_zeugen_auf_waehrend_die_kette_laeuft`
  (Beta steht 300 Blöcke, holt dann ohne Neuverankerung auf, während Alpha
  baut). ⚠️ Er besteht auch ohne die Korrektur: Mit einer einzigen
  Gegenstelle zeigt sich der Fehler nicht. Er sichert das Aufholen bei
  laufender Kette, nicht diesen Fehler.
- Kurzlauf `kurz-aufholen` danach bestanden: Nach der ersten Trennung (rund
  1000 Blöcke Rückstand, mehr als das Fenster) sprang der zustandslose
  Miner zum Prüfpunkt und füllte mit Zeugen auf, nach der zweiten holte er
  mit Zeugen auf. Ob die Korrektur oder der Zufall der Schwelle den
  Unterschied machte, belegt ein einzelner Lauf nicht; der Nachtlauf mit
  vielen Trennungen soll es zeigen.
- 📌 Unterwegs: `cargo build` in `myl-pod` als Prüfbau überschrieb die
  vorgebauten Shard-Programme ohne `pruefnetz`, und fünf Testclient-Tests
  scheiterten scheinbar an Last. Prüfbau dort nur mit `cargo test --no-run`.

### v0.99.0 (2026-10-30): Die Zeugen auf der Platte

Der offene Punkt aus v0.98.1: Die Vorhaltung der Zeugen muss den Abstand vom
Prüfpunkt zur Spitze decken, sonst trägt die Selbstheilung eines
zustandslosen Knotens nicht.

- ⚑ **`zeugenablage`** (neues Modul): Erzeuger und Zeugenhalter legen die
  unterschriebenen Stücke jedes Blocks auch auf die Platte, eine Datei je
  Block, neben der Kettendatei (`<kette>.zeugen`, sonst im
  Protokollverzeichnis). **Ein Fenster nach Höhe**, drei
  Prüfpunktabstände (450 Blöcke), nicht nach Bytes; 4 GiB als Notbremse.
  Ein Zwischenspeicher: beim Start geleert, ohne Schreibprotokoll. Eine
  Nachfrage liest erst den Speicher, dann die Platte.
- **Warum das Fenster bis zur Spitze reicht:** Hielte ein Knoten Zeugen
  nur für die Spitze, müsste er beim Rückstand den ganzen Zustand holen.
  Der leichte Abzug verankert am Prüfpunkt; deshalb das Fenster bis zur
  Spitze. Unter echter Last (ein voller Block bei einer
  Million Konten bringt Zeugen im MB-Bereich) fassten 64 MiB im Speicher
  nur einige Dutzend Blöcke.
- Keine neue Angriffsfläche: Die Dateinamen entstehen allein aus Höhe und
  Hash, der Empfänger prüft jedes Stück wie bisher, eine beschädigte Datei
  liest sich als nichts.
- ⚑ **`zustandslos_nur_abzug`**: Nach drei Neuverankerungen ohne einen
  Block mit Zeugen dazwischen meldet der Knoten, dass er nur noch springt.
  `groessen` trägt `zeugen_platte_bytes`, `zeugen_platte_bloecke` und
  `zeugen_platte_fehler`.
- Tests `das_fenster_folgt_der_hoehe`, `die_grenze_und_eine_beschaedigte_datei`,
  `zeugenstuecke_kommen_auch_von_der_platte`.

### v0.98.2 (2026-10-30): Doppelbelege am Epochenwechsel aufgeräumt

- Der Epochenwechsel ruft `doppelbelege_aufraeumen` (CONSENSUS 0.76.0)
  neben dem Aufräumen der Sitzungen.
- Kurzlauf `kurz-morgen` mit Trennungen und Laststufen bestanden: Der
  zustandslose Miner folgte nach beiden Trennungen wieder mit Zeugen (zwei
  Neuverankerungen, danach 1934 Blöcke mit Zeugen), Zeugen im Median unter
  1 KB; die Halter lieferten.

### v0.98.1 (2026-10-30): Zeugennachfragen reihum

📌 Fund aus dem langen Podlauf `nacht-bereit`: Der zustandslose Miner fragte
nie einen der vollen Miner, die Zeugen bereithielten. Weitere Gegenstellen
waren immer dieselben ersten vier, und in die Quellen kommt nur, wer schon
geliefert hat. Über den ganzen Lauf kam jedes Stück vom Erzeuger; nach einer
Trennung lief er bei 188 Nachfragen in Zeitüberschreitungen, und der
zustandslose Knoten kam viermal nur über einen leichten Abzug weiter (die
Selbstheilung trug, die Zeugen nicht).

- ⚑ **Reihum durch die Gegenstellen** (`reihum`): je Runde höchstens vier
  weitere, beginnend dort, wo die letzte aufhörte; nach `ceil(len / 4)`
  Runden war jede dabei, und wer liefert, bleibt als Quelle. Keine neue
  Angriffsfläche: Es bleiben vier Anfragen je Runde, angenommen wird wie
  bisher nur von Erzeugern oder eingetragenen Minern.
- Test `jede_gegenstelle_kommt_dran`.
- 📌 **Warum der zustandslose Miner ab 04:15 gar nicht mehr folgte**: Die
  Zeugen waren auf einen Median von 526 KB gewachsen (Ursache: CONSENSUS
  0.75.0, Credits ohne Zusammenlegen). Gehalten werden 64 MiB, also rund
  100 Blöcke; der leichte Abzug setzt am Prüfpunkt an, 300 bis 400 Blöcke
  hinter der Spitze. Nach jedem Sprung hielt niemand mehr den Zeugen des
  nächsten Blocks, und alle 30 s folgte der nächste Sprung.
- ⚠️ **Offen, zur Entscheidung**: Die Vorhaltung muss mindestens den
  Abstand zwischen Prüfpunkt und Spitze decken, auch bei grossen Zeugen
  (ein Block darf bis 48 MiB Zeuge haben). Vorschlag: Zeugenhalter legen
  die Zeugen der letzten zwei Prüfpunktabstände auf die Platte (Ring nach
  Höhe), im Speicher bleibt nur das Jüngste.

### v0.98.0 (2026-10-30): `--zeugen-bereithalten`

📌 Anlass aus dem Kurzlauf: Nur der Erzeuger hielt Zeugen. Als er am Ende
anhielt, lag der zustandslose Miner 136 Blöcke zurück und kam nie mehr
weiter.

- ⚑ **`--zeugen-bereithalten`**: Ein voller Knoten zeichnet beim Übernehmen
  auf wie ein Erzeuger, hält den Zeugen jedes Blocks und unterschreibt die
  Stücke mit seinem Konsensschlüssel; zustandslose Knoten bekommen sie auf
  Nachfrage. Gemessen kostet die Aufzeichnung rund 10 ms je Block bei einer
  Million Konten.
- ⛔️ **Wer direkt liefern darf**: ein Erzeuger aus dem Stimmsatz wie bisher,
  sonst nur ein **eingetragener Miner unter seinem eingetragenen
  Schlüssel**. Ein Wegwerfschlüssel kostet nichts, eine Eintragung schon.
  Weitergeleitet wird über das Gossip weiter nur, was ein Erzeuger
  unterschrieb.
- ⛔️ **Ein falscher Zeuge wirft keinen Block hinaus**: Trägt der Zeuge eines
  anderen als des Erzeugers nicht, wartet der Block weiter, und der
  Unterzeichner ist gesperrt (höchstens 64 gemerkt). Sicher war es schon
  vorher, denn ein Zeuge belegt sich über die Wurzel vor dem Block;
  ohne diese Sperre hätte aber jeder Miner einem zustandslosen Knoten
  Blöcke aus der Warteschlange werfen können.
- Tests `ein_voller_knoten_haelt_zeugen_bereit` (Alpha hält zurück, Beta
  folgt 100 Blöcke allein mit Gammas Zeugen, ohne leichten Abzug) und
  `ein_unbekannter_unterzeichner_liefert_keine_zeugen` (ein nicht
  eingetragener Gamma bringt Beta keinen Block weiter).

### v0.97.0 (2026-10-30): `--baum-auf-platte`

Punkt 1 der Festlegung vom 2026-10-29 (SHARED_TYPES 0.62.0, CONSENSUS
0.73.0).

- ⚑ **`--baum-auf-platte`**: Ein voller Knoten lagert den grossen
  Zustandsbaum in Seiten aus, neben der Kettendatei (`<kette>.baum`, sonst
  im Protokollverzeichnis); im Speicher bleibt der obere Baum. Der Knoten
  baut ihn beim Start neu (ein Zwischenspeicher). `groessen` trägt
  `baum_im_speicher` und `baum_seiten_bytes`.
- Test `ein_erzeuger_mit_dem_baum_auf_der_platte`: Alpha erzeugt mit
  ausgelagertem Baum, Gamma (voll, im Speicher) und Beta (zustandslos, mit
  den Zeugen aus dem ausgelagerten Baum) folgen mit derselben Wurzel.
- Alle Kisten grün (Knoten 439), Clippy sauber; im Testclient fielen
  `netzlauf` und `pod_ueber_knoten` im vollen Lauf unter Last aus und
  liefen allein grün.

### v0.96.0 (2026-10-30): Die Ausschüttung in Partitionen

Punkt 2 der Festlegung vom 2026-10-29.

- ⚑ **Der Epochenwechsel merkt die Ausschüttung vor**
  (`epochenausschuettung_vorgemerkt`, TOKENOMICS 0.25.0), und **jeder Block
  bucht höchstens 4096 Vormerkungen** (`auszahlungen_buchen`, gleich nach
  dem Abschluss eines Wechsels, also auch im Wechselblock selbst). Bei
  wenigen Minern ist damit alles im selben Block bezahlt wie bisher; bei
  sehr vielen bleibt jeder Block und sein Zeuge begrenzt. `groessen` trägt
  `auszahlungen_offen`.
- Test `der_abzug_besteht_nur_gegen_seinen_anker` fälscht jetzt einen Wert
  in kanonischer Form (das letzte Byte des Zustands ist nun eine
  Längenangabe und liest sich verfälscht gar nicht mehr).
- Alle Kisten grün (Knoten 438), Clippy sauber.

### v0.95.0 (2026-10-30): Der jüngste Anker, Selbstheilung, keine stummen Antworten

Festlegung des Projektinhabers vom 2026-10-29: die drei offenen Punkte der
Skalierung umsetzen, nach Recherche und kritischer Prüfung. Dies ist Punkt 3
(einsteigen am jüngsten bestätigten Punkt, abgeglichen mit mehreren Quellen).

- ⚑ **Der jüngste Anker**: Ein zustandsloser Knoten sammelt Zertifikate
  `ANKER_SAMMELN` (2 s) lang von mehreren Gegenstellen und nimmt das höchste,
  das gegen seinen Stimmsatz trägt; eines unter der eigenen Höhe zählt nicht.
  Vorher galt das erste, und ein gültiges, aber altes Zertifikat einer
  einzelnen Gegenstelle führte zu einem Abzug, den niemand mehr hat.
- ⚑ **Selbstheilung**: Steht ein zustandsloser Knoten `STILLSTAND_HOECHSTENS`
  (30 s) still, obwohl Blöcke mit belegtem Erzeuger darüber ankamen (etwa
  weil ein Erzeuger seine Zeugen zurückhält), sucht er einen jüngeren
  verankerten leichten Abzug und springt dorthin; die leichten Abzüge legen
  alle vollen Knoten ab, unabhängig vom Erzeuger. Derselbe Schutz wie beim
  Einstieg: ein Zertifikat von mehr als zwei Dritteln. `auf_abzug_setzen`
  erlaubt einem zustandslosen Knoten dafür, vorwärts neu aufzusetzen.
  Gemessen wird an der höchsten Höhe mit belegtem Erzeuger, nicht an
  Behauptungen von Gegenstellen (die leere Antworten senken).
- ⛔️ 📌 **Die neuen Nachforderungen antworten nie mit `Nichts`**: Antworten
  tragen keine Kennung, und ein `Nichts` wurde der laufenden Nachforderung
  an dieselbe Gegenstelle zugeschrieben. Ein voller Knoten ohne Zeugen
  antwortete auf Zeugenstücke mit `Nichts`, und der Zustandslose hielt ihn
  darauf für leer an Blöcken und Abzügen und sperrte ihn; ein Erzeuger, der
  Zeugen zurückhält, konnte so auch den Abzug sperren. Jetzt leere
  `Zeugenstuecke`, `Kontobeweise` mit Höhe 0 und
  `LeichterAnker(Option<…>)`. Während ein Abzug kommt, fragt der Knoten
  keine Zeugen nach.
- Test `ein_zustandsloser_knoten_heilt_sich_ueber_einen_juengeren_anker`:
  Alpha hält Zeugen über zwei Prüfpunkte zurück (Testschalter
  `zeugen_zurueckhalten`), Beta springt über einen leichten Abzug und folgt
  danach; dieselbe Wurzel. Sechs zustandslose Netztests zweimal grün, Clippy
  sauber.

### v0.94.0 (2026-10-29): Zustandslos im Probenetz, Zeugen in den Grössen

- **Probenetz**: Ein zustandsloser Knoten führt die zwölf Probekonten wie
  eigene (aus Zeugen und Kontobeweisen); sonst sähe er sie leer und käme
  über den Probehahn nie an Guthaben, Einsatz und Anmeldung. Der Probehahn
  liest sie über `Kette::konto` und nimmt nur bekannte.
- **`groessen`** trägt `zustandslos`, `zeugenlos`, `zeugenstuecke_bytes` und
  `eigene_unbekannt`, für die Auswertung im Podlauf.
- ⚠️ **Offen, für eine eigene Entscheidung**: Die Ausschüttung am
  Epochenwechsel berührt das Auszahlungskonto jedes Miners mit Arbeit. Bei
  sehr vielen Minern (über rund 50 000) wird der Zeuge dieses einen Blocks
  grösser als 48 MiB. Abhilfe wäre eine Auszahlungswarteschlange über
  mehrere Blöcke; sie verschiebt Auszahlungszeitpunkte.
- 📌 **Aus dem ersten Podlauf** (`kurz-zustandslos` bis `5`):
  - Der zustandslose Miner fragte Zeugen beim Weiterreicher (ein voller
    Knoten ohne Zeugen), beim Erzeuger nur, wenn er als Miner eingetragen
    ist, und bei den ersten vier Gegenstellen; der Erzeuger war nicht
    darunter, und Block 1 bekam nie seinen Zeugen. Jetzt fragt er auch, wer
    ihm zuletzt tragende Zeugenstücke brachte (`zeugen_quellen`).
  - Er holte mit rund 11 Blöcken je Sekunde nicht an eine Spitze mit 16
    auf: Nachgeforderte Blöcke fragen ihren Zeugen jetzt sofort
    (`zeugen_eilig`), die Pflege läuft auch nach jeder Blocklieferung, das
    Fenster ist 128 Blöcke, eine Nachforderung nennt bis 128 Stücke.
  - Protokollzeilen `zeuge_fertig`, `wartet_auf_zeuge`,
    `zeugenstueck_liegt` für die Auswertung.
- **Kurzlauf `kurz-zustandslos5` bestanden**: Der zustandslose Miner
  übernahm 7730 Blöcke mit Zeugen, sagte zu und bekam 40,0 Mio. auf sein
  Auszahlungskonto (die anderen im Mittel 39,5 Mio.), mit 0 Konten im
  Zustand; der späte zustandslose Einsteiger stieg über einen leichten
  Abzug bei 7500 (7668 Bytes) ein und war nach 5 s an der Spitze;
  `zeugenlos` 0, eine Wurzel.
- Test `ein_zustandsloser_knoten_steigt_ueber_einen_leichten_abzug_ein`
  wartet jetzt auf alle eigenen Konten (sie kommen in Bündeln zu acht).
  Clippy sauber.

### v0.93.0 (2026-10-29): Der leichte Abzug, Kontobeweise, keine Kettendatei für Zustandslose

- ⚑ **Leichte Abzüge an jedem Prüfpunkt** (alle 150 Blöcke): Ein voller
  Knoten mit Ablage legt neben die vollen `leicht-<höhe>.dat` ab (Register,
  Kopf, Wurzel des grossen Baums; im Test 752 Bytes), behält die jüngsten
  vier und merkt sich die zuletzt angewandten Prüfpunktzertifikate. So
  rechnet ein zustandsloser Neuling höchstens rund 150 Blöcke mit Zeugen
  nach; an Epochengrenzen allein wären es bis zu 1800, und so viele Zeugen
  hält niemand bereit.
- ⚑ **Der Anker** eines leichten Abzugs: der des Betreibers (`--abzug`),
  oder **ein Prüfpunktzertifikat**, das der Knoten gegen seinen Stimmsatz
  prüft (`Kette::anker_aus_zertifikat`; ohne Satz keiner). Eine
  Gegenstelle liefert nur Bytes. Ohne Anker und Satz (Probekette) folgt
  er ab Genesis, nach zehn Sekunden Suche.
- ⚑ **Kontobeweise**: Nach einem leichten Abzug kennt der Knoten seine
  eigenen Konten nicht; er fragt nach Beweisen, hält sie, bis seine Höhe
  ihre erreicht, und setzt sie nur ein, wenn sie gegen seine eigene Wurzel
  tragen. Ein Zeuge, der das Konto berührt, bringt es ebenso. Solange es
  unbekannt ist, sendet er keine eigenen Transaktionen (die Nummer läge
  sonst am Boden einer neuen Epoche, weit über der wirklichen).
- ⚑ **Ein zustandsloser Knoten führt keine Kettendatei**: Er könnte sie ohne
  Zeugen nicht nachrechnen. Nach einem Neustart steigt er über einen
  leichten Abzug ein.
- Nachforderungen `LeichterAnker`, `LeichterAbzug`, `Kontobeweise`
  (angehängt; gedrosselt wie Blöcke beziehungsweise Archiv).
- ⛔️ **Aus der Angriffsprüfung:**
  - Gehalten werden die niedrigsten Kontobeweise ab der eigenen Höhe,
    höchstens 64 voraus. Hielte er die höchsten, belegte eine erfundene
    ferne Höhe den Platz für immer.
  - Eine lernende Kette übernimmt den Erzeuger des nächsten Blocks auch
    nach einem Abzug in die Erzeugerliste (höchstens vier). Bisher nur vor
    Block 1, und nach einem Abzug wies der Netzfaden alle Zeugenstücke ab.
- **Restpunkt** (Lebendigkeit, nicht Sicherheit): Ein gültiges, aber altes
  Zertifikat führt zu einem Abzug, den niemand mehr hat, oder zu einem
  Abstand ohne Zeugen. Abhilfe später: kurz sammeln, den jüngsten nehmen.
- Tests:
  - `ein_zustandsloser_knoten_steigt_ueber_einen_leichten_abzug_ein`:
    Anker bei 150, leichter Abzug, Aufholen mit Zeugen, eigenes Konto per
    Kontobeweis, keine Kettendatei, dieselbe Wurzel.
  - `erfundene_kontobeweise_belegen_den_platz_nicht`.
  - `ein_anker_kommt_nur_aus_einem_tragenden_zertifikat`.
- 437 Tests grün (gesperrt, offline), Clippy sauber.

### v0.92.0 (2026-10-29): Die Rolle `--zustandslos` und die Zeugen im Netz

- ⚑ **`--zustandslos`** (Festlegung des Projektinhabers vom
  2026-10-29): Der Knoten lädt seine Kette wie jeder, wird dann
  zustandslos (die eigenen Konten bleiben: Netz-, Konto-, Miner- und
  Auszahlungskonto), übernimmt Blöcke nur mit Zeugen, erzeugt keine Blöcke
  (mit `--erzeuger` zusammen startet er nicht), führt keinen Mempool und
  abonniert keine Transaktionen (myl-net `Rolle`).
- ⚑ **Der Erzeuger verbreitet zu jedem Block den Zeugen** in unterschriebenen
  Stücken (CONSENSUS 0.69.0) auf `GossipTopic::Zeugen`; volle Knoten
  abonnieren es nicht. Er hält die Stücke bis 64 MB bereit
  (`Kette::zeugenstuecke`) und beantwortet **`Nachforderung::Zeugenstuecke`**
  gebündelt (bis 32 je Anfrage, so viele, wie in eine Antwort passen).
- ⚑ **Der Netzfaden leitet ein Zeugenstück nur weiter**, wenn es vollständig
  lesbar ist, zu seinem Kopf passt und ein bekannter Blockerzeuger den Kopf
  unterschrieben hat (`ProtokollValidator::zeugenstueck_traegt`, geteilte
  `Erzeugerliste` aus dem Stimmsatz; leer weist alles ab). Nachgeforderte
  Stücke gehen durch dieselbe Prüfung im Knoten.
- **Der zustandslose Empfang**: Ein Block mit belegtem Erzeuger wartet je
  Höhe auf seinen Zeugen (höchstens 32 voraus, der erste je Höhe gilt);
  der Sammler erwartet dann nur noch dessen Kopf. Fehlt ein Zeuge nach 1 s,
  fragt der Knoten gebündelt beim Weiterreicher, beim Erzeuger (wenn er als
  Miner eingetragen ist) und bei bis zu vier weiteren Gegenstellen nach.
- ⛔️ **Aus der Angriffsprüfung:**
  - Ein Block löst erst etwas aus (Nachforderung, Erwartung an einen
    Zeugen), wenn sein Erzeuger belegt ist; sonst könnten gefälschte hohe
    Blöcke Nachforderungen anstossen oder echte Zeugen verdrängen.
  - Eine lernende Kette (Probekette) übernimmt den Erzeuger in die Liste
    nur für Block 1 bei Höhe 0 und höchstens vier; sonst brächte jeder
    unterschriebene Block seinen Schlüssel hinein.
  - Nachforderungen werden nur aus schon Unterschriebenem bedient; sonst
    zwänge jede Anfrage den Erzeuger zu bis zu 32 BLS-Unterschriften.
- 📌 **Beim Bau gefunden**:
  - Das erste Zeugenstück kam vor dem Block an, und der Netzfaden kannte
    den Erzeuger noch nicht; dafür die Nachforderung.
  - Eine Verbindung trägt nur 16 Anfragen zugleich, und ein aufholender
    Knoten verlor die Hälfte; deshalb gebündelt.
  - Der Weiterreicher eines Blocks ist oft ein voller Knoten ohne Zeugen;
    deshalb weitere Gegenstellen.
- Tests in `tests/zustandslos.rs`:
  - `ein_zustandsloser_knoten_folgt_mit_zeugen`: drei Knoten, Beta
    zustandslos, Gamma voll ohne Zeugenstücke; dieselbe Wurzel, keine
    Konten bei Beta.
  - `ein_zustandsloser_knoten_holt_mit_zeugen_auf`: Beta kommt bei Höhe 25
    dazu.
  - `ein_gefaelschter_block_loest_beim_zustandslosen_nichts_aus`.
  - Dazu `zeugenstuecke_nur_von_bekannten_erzeugern`.
- 434 Tests grün, Clippy sauber.

### v0.91.0 (2026-10-29): Der zustandslose Knoten kennt seine eigenen Konten

- 📌 **Ohne eigene Konten keine Entlohnung**: Der Knoten liest sein Konto
  auch ausserhalb der Blöcke, für die Nummern seiner Transaktionen
  (Bündel, Festlegen und Aufdecken der Prüfaufträge, Schiedsstimmen,
  Differenzmeldungen), für Einsatz, Guthaben und Probehahn. Zustandslos
  stand dort ein leeres Konto; er hätte seine Arbeit mit falschen Nummern
  eingereicht und wäre nicht entlohnt worden.
- ⚑ **`zustandslos_machen(eigene)`** nimmt die eigenen Konten aus dem
  vollen Stand mit; nach jedem geprüften Block werden die fortgeschrieben,
  die der Zeuge abdeckt (aus geprüften Blöcken, also so verlässlich wie
  die Wurzel). **`Kette::konto`** liefert sie; der Knoten liest seine
  Konten nur noch darüber.
- **Mempool beim zustandslosen Knoten**: Fremde Nummern kann er nicht
  beurteilen und prüft sie nicht (das tun die vollen Knoten); die eigenen
  schon. `mempool_bereinigen` liest je Absender einmal statt je
  Transaktion.
- Test `die_entlohnung_rechnet_auch_der_zustandslose_folger_nach`: sechs
  Miner mit Auszahlungskonto, ein Pod, ein Bündel, Burns, Rückhalt nach
  der Anlaufregel und Freigabe; der zustandslose Folger kommt zur selben
  Wurzel, sieht den Lohn auf seinen eigenen Konten, jeder Block war
  bezeugbar. `ein_zustandsloser_folger_rechnet_mit_zeugen_mit` prüft
  zusätzlich Nummer und Guthaben der eigenen Konten.

### v0.90.0 (2026-10-29): Der Zeuge je Block, der zustandslose Folger

- ⚑ **Der Erzeuger hält zu jedem Block den Zeugen bereit** (zustandslose
  Validierung, CONSENSUS 0.68.0): `baue_block` zeichnet auf, was das
  Anwenden an grossen Sammlungen berührt, und legt den Zeugen (Borsh) zum
  Blockhash, zusammen höchstens `ZEUGEN_HOECHSTENS_BYTES` (64 MB);
  `eigener_zeuge`. **`zeugenlos`** zählt Blöcke ohne Zeugen (ein Zugriff
  über eine ganze grosse Sammlung im Blockpfad): null, sonst ein Fund.
- ⚑ **`zustandslos_machen` und `uebernimm_mit_zeuge`**: Ein zustandsloser
  Knoten hält keine Konten, Sitzungen, Manifeste und Hinterlegungen und
  übernimmt einen Block nur mit Zeugen; trägt er nicht (fremde Wurzel,
  falscher Eintrag, ein Zugriff daneben), bleibt der Zustand, wie er war:
  `KettenFehler::ZeugeTraegtNicht`, im Protokoll `zeuge-traegt-nicht`.
  Er erzeugt keine Blöcke und legt keine Abzüge an. Der Transport im Netz
  und die Rolle im Knoten folgen.
- ⚑ **Abgelaufene Sitzungen aus den Ablauffächern**; die Hinterlegung geht
  für genau die weggefallenen zurück. 📌 Bis hierher suchte der
  Epochenwechsel über alle Hinterlegungen.
- **Leere Konten fallen am Ende jedes Blocks weg**
  (`leere_konten_entfernen`), mit dem Nonce-Boden.
- Test `ein_zustandsloser_folger_rechnet_mit_zeugen_mit` (über die
  Epochengrenze, `zeugenlos` null; ohne Zeugen und mit unvollständigem
  wird abgewiesen, nichts bewegt sich). 429 Tests, davon 428 grün; die
  mDNS-Probe `zwei_knoten_ohne_angabe_finden_einander_im_lokalen_netz`
  fiel im vollen Lauf und lief allein grün (Umgebung, bekannt). Clippy
  sauber.

### v0.89.0 (2026-10-29): Der Hauptfaden bleibt frei, nichts verfällt im Rückstau

- **Die gebündelte Relaisleitung prüft in einer Rechenaufgabe**; aufgenommen
  und beantwortet wird danach in der Schleife (`Weckruf::RelaisGeprueft`).
  Im Hauptfaden hielt der Stapel bei 3000 je Sekunde Blockbau und Gossip
  auf.
- 📌 **`WARTEN_HOECHSTENS_HOEHEN` 64 auf 256**: Unter Rückstau verfielen
  angenommene Transaktionen nach knapp 4 s (`durchsatz4`: 97 bei 3000/s),
  bevor der volle Mempool Gegendruck gab; Unsinn begrenzt die Platzzahl.
- 428 Tests grün, Clippy sauber.

### v0.88.0 (2026-10-29): Der Speicher der geprüften Unterschriften

- **`Kette::aufnehmen_geprueft`** nimmt eine `GepruefteTransaktion` (es
  gibt sie nur durch eine Prüfung) und merkt sich ihre Kennung; der Block
  prüft sie nicht noch einmal (CONSENSUS 0.67.0). Höchstens doppelt so
  viele Kennungen, wie der Mempool Plätze hat; die ältesten fallen zuerst.
  Gossip, gebündelte und einzelne Relaisleitung gehen darüber.
- 428 Tests grün, Clippy sauber.

### v0.87.0 (2026-10-29): Je Block nur das Geänderte

- ⚑ **Die Wurzel je Block über den Zustandsbaum** (CONSENSUS 0.66.0):
  `baue_block` und `uebernimm` schreiben sie fort; `uebernimm` rechnet auf
  dem Zustand selbst, gesichert statt kopiert, und spielt bei falscher
  Wurzel zurück. Die Protokollzeilen je Block nehmen `Kette::wurzel`
  (bis hierher rechneten sie die volle Wurzel bei jedem Block neu).
  `zustandswurzel()` bleibt die volle Rechnung für Tests und seltene
  Prüfungen.
- 📌 **Zwei volle Kopien des Zustands je Durchlauf der Miner-Schleife**
  (`dateien_nachholen`, für die Zuteilung der nächsten Epoche) sind
  durch einen Blick unter deren Epoche und Saat ersetzt.
- 📌 **Der Abzug** prüfte über SHA-256 der Bytes, was die alte Wurzel war;
  jetzt gelesen, gerechnet und auf dieselbe Form beim Zurückschreiben
  geprüft.
- 428 Tests grün, Clippy sauber.

### v0.86.0 (2026-10-29): Ein Mempool, der Andrang aushält

- ⚑ **Erst geprüft, dann im Mempool** (Skalierung, Festlegung des
  Projektinhabers vom 2026-10-29): Transaktionen aus dem Gossip kamen
  bisher ungeprüft in den Mempool, und ungültige verdrängten gültige.
  Jetzt sammelt der Knoten sie bis 20 ms oder 256 Stück und prüft sie als
  Stapel in einer Rechenaufgabe; die Hauptschleife wacht für das Ergebnis
  auf (`Weckruf::Geprueft`).
- ⚑ **Der Mempool** als eigene Struktur mit Zählern je Absender und für
  Neulinge (die Aufnahme zählte bisher jedes Mal über alle Wartenden),
  Bytes und Neulingsstand je Eintrag einmal bei der Aufnahme, 16 384 Plätze
  statt 4 096. **Verdrängt wird nach dem Preis, gewählt nach Eingang**
  (kritisch geprüft: Ein Trinkgeld gibt es nicht, eine Reihenfolge nach
  Gebot belohnte nur hohe Obergrenzen): Ist er voll, fallen die
  billigsten Enden der Nummernketten, die weniger bieten als die neue
  Transaktion, nie eine aus der Mitte. Test
  `ein_voller_mempool_verdraengt_das_billigste_ende`.
- **Gezählt statt je Zeile**: Transaktionen stehen bis 100 je Sekunde
  einzeln im Protokoll, darüber in der Sammelzeile `tx_zaehler`
  (`tx_aufgenommen` entfällt). Bei 2000/s schrieb jeder Knoten zuvor rund
  150 000 Zeilen in sieben Minuten.
- 428 Tests grün, Clippy sauber.

### v0.85.0 (2026-10-29): Gebündelte Annahme über die Relaisleitung

- ⚑ **`Relaisfrage::Transaktionen`** (SHARED_TYPES 0.58.0): Die
  Unterschriften werden als Stapel geprüft (`pruefe_alle`, gemessen rund
  90 statt 470 µs je Stück), jede gültige wird verbreitet, die Antwort
  nennt, wie viele der Mempool nahm. 📌 Einzeln (eine Verbindung und eine
  Einzelprüfung je Transaktion im Hauptfaden) war die Leitung der Engpass:
  Im Nachtlauf vom 2026-10-29 kam keine Laststufe über rund 350 je
  Sekunde; gemessen war die Leitung, nicht das Netz.
- 427 Tests grün, Clippy sauber.

### v0.84.0 (2026-10-29): Einsatz und Rückbuchung

- ⚑ **`--einsatz <betrag>`**: Ein Miner hinterlegt nach der Anmeldung
  selbst so viel Einsatz, sobald sein Guthaben ihn trägt (der Probehahn
  plant ihn ein). Bis hierher gab es im Betrieb keinen Weg dazu, nur in
  Tests, und ohne Einsatz schlachtet ein Schiedsurteil nichts
  (`gezielt19` und `gezielt21`: `NoStake`). Protokoll `einsatz_hinterlegt`.
  Der Stimmsatz des laufenden Knotens hängt nicht am Einsatz.
- ⚑ **Die Rückbuchung** (CONSENSUS 0.65.0): Am Wechsel werden die Anteile
  uneiniger Paare als Vorbehalt abgelegt, ein Urteil „Pod falsch“
  entscheidet ihn (auch wenn die Schlachtung mangels Einsatz scheitert),
  und freie Vorbehalte gehen in die Ausschüttung. `aufnahme` nennt
  `rueckbuchungen`.
- ⚠️ `zwei_knoten_ohne_angabe_finden_einander_im_lokalen_netz` (mDNS) fällt
  auf dieser Maschine gelegentlich, auch einzeln (einer von drei); die
  übrigen 426 Tests grün, Clippy sauber.

### v0.83.1 (2026-10-29): Spuren nach dem Wechsel werden angenommen

- 📌 **Fund 680, Folge**: Seit das Podwerk erst einreicht und dann die
  Spuren ablegt (COMPUTE_PIPELINE 0.56.0), kommen sie oft nach dem
  Wechsel an, und die Ablage scheiterte mit „diesen Pod kennt die
  Zuteilung nicht“ (`gezielt20`). `Kette::pod_der_kennung` sieht jetzt
  zuerst in der aufgehobenen Zuteilung der abgelaufenen Epoche nach, die
  bis zur Ziehung steht. Probe in `bezeugte_arbeit_erreicht_ein_konto`.

### v0.83.0 (2026-10-29): Uneinige Zwillinge werden genau geprüft

- ⚑ **Uneinige Paare am Wechsel** (Whitepaper 6.4, Festlegung des
  Projektinhabers vom 2026-10-29): Die Zwillingsabrechnung vermerkt Paare
  mit zwei verschiedenen Bündeln (`verschieden`); die Kette legt sie als
  `Uneinigkeit` ab. **`Anweisung::DifferenzMelden`** legt daraus die
  Prüfaufträge an (CONSENSUS 0.64.0).
- **Der Weg des Beweises**: Der Ortsdienst schickt ihn
  (`Relaisfrage::DifferenzMelden`, myl-pod 0.48.0); der Knoten reicht ihn
  an die Koordinatoren beider Pods (`Nachforderung::Differenz`, Marke 18),
  und jeder meldet ihn mit seinem Schlüssel; die Kette nimmt den ersten.
  Schweigt der eine Koordinator, meldet der andere. Protokoll
  `differenz_gemeldet`.
- ⚑ **Der Checker richtet sich nach den Aufträgen im Zustand**, nicht nach
  der letzten Ziehung (ein Differenzbeweis legt Aufträge auch ausserhalb
  an), fragt die Besetzung des Auftrags und prüft gegen die Wurzel des
  Auftrags.
- 427 Tests grün, Clippy sauber.

### v0.82.0 (2026-10-29): Die Selbstprobe und die Grössen je Epoche

- ⚑ **Die Selbstprobe** (Fund 677, Festlegung des Projektinhabers vom
  2026-10-29): Einmal je Epoche, in ihrer zweiten Hälfte (die Mitglieder
  messen am Anfang, der Shard hat einen Platz für Zeitproben), misst der
  Knoten seinen eigenen Shard mit einer Zeitprobe in der Grösse, die die
  Mitglieder stellen. Braucht er je Token mehr als das Anderthalbfache
  seiner Zusage (`frist::selbstprobe_zu_langsam`), reicht er für die
  nächste Epoche eine langsamere ein (`frist::angepasste_ebenenzeit`: die
  gemessene Zeit mit einem Viertel Luft); schneller wird sie nie von
  selbst. Protokoll `selbstprobe`, mit Warnung. Whitepaper: Zusage und
  Frist stehen dort nicht (Festlegung vom 2026-10-22); die Reserve (6.8)
  bleibt unberührt. Test
  `die_selbstprobe_verlangsamt_erst_ueber_dem_anderthalbfachen`.
- **Die Grössen je Epoche** (Fund 677, um das Wachstum von rund 2,3 MB je
  Epoche im Nachtlauf zu finden): `Kette::groessen` (Bytes des Zustands,
  den jeder Block ganz hasht, und die Einträge jeder Sammlung) und die
  eigenen Sammlungen des Knotens, als Protokollzeile `groessen`.
- Der Nachrechner prüft jetzt als Prefill (VERIFICATION 0.27.0).
- 427 Tests grün, Clippy sauber.

### v0.81.0 (2026-10-29): Die Schiedsrunde und das Ende des Schlachtens ohne Beweis

- ⛔️ **Fund 679: `SchuldspruchEinreichen` schlachtete ohne Beweis der
  falschen Rechnung.** Der Beleg war die Unterschrift des Beschuldigten
  über einen Übergang; er belegte, wen es trifft, und setzte voraus, dass
  falsch gerechnet wurde. Jeder, der mit einem Miner gerechnet hatte,
  besass eine solche Unterschrift und konnte einen Ehrlichen schlachten
  lassen (`tests/urteilsweg.rs` zeigte genau das als Erfolg). Die
  Anweisung bleibt in der Kodierung und wirkt nicht mehr; der Test belegt
  jetzt das Gegenteil.
- ⚑ **Geschlachtet wird über die Schiedsrunde** (Whitepaper 6.6,
  Festlegung des Projektinhabers vom 2026-10-29): Eine aufgedeckte
  Abweichung öffnet einen Streitfall (CONSENSUS 0.63.0). Jeder Validator
  im Stimmsatz holt beim Anfechter den Schiedsbeleg
  (`Nachforderung::Schiedsbeleg`, Marke 17: Verlauf mit Beweisen und die
  Eingänge der strittigen Layer), prüft ihn gegen die Wurzel auf der
  Kette, rechnet die Layer nach (`myl_verifier::schied_nachrechnen`) und
  stimmt ab. Ohne Beleg bis zur Hälfte des Fensters stimmt er gegen die
  Anfechtung. Die Kette entscheidet mit mehr als zwei Dritteln und bucht
  nach der Matrix (`schiedsurteil_buchen`): der Beschuldigte verliert 100 %
  seines Einsatzes, der Anfechter bekommt das Kopfgeld; oder der Anfechter
  verliert seine Kaution. Fenster eine Epoche (`SCHIED_FENSTER_BLOECKE`).
- Der Anfechter berechnet seinen Beleg gleich beim Nachrechnen und hält
  ihn bereit. Protokoll: `schiedsbeleg_angefragt`,
  `schiedsbeleg_eingegangen`, `schiedsstimme`, beim Erzeuger
  `streitfall_entschieden`.
- Damit ist auch die Lücke „Grenzen beim Beschuldigen nach dem laufenden
  Stand“ geschlossen: Der Beschuldigte kommt aus der Besetzung der
  gezogenen Epoche.
- ⚠️ Ein Beleg muss in eine Antwort passen (4 MiB): beim 0,6B-Modell rund
  tausend Positionen. Längere Sitzungen und grössere Modelle brauchen
  einen Beleg in Stücken.
- Test `ein_streitfall_schlachtet_den_beschuldigten_und_zahlt_dem_anfechter_kopfgeld`:
  Abweichung aufgedeckt, Streitfall gegen das Mitglied mit Layer 0, eine
  Stimme ausserhalb des Stimmsatzes zählt nicht, die berechtigte
  entscheidet, 100 % des Einsatzes geschlachtet, 30 % Kopfgeld beim
  Anfechter, der Folger auf derselben Wurzel. 426 Tests grün, Clippy
  sauber.

### v0.80.0 (2026-10-29): Zwei Checker, Festlegen vor Aufdecken, der Checker-Pool

- ⚑ **Die Checker stehen in der Kette** (Festlegung des Projektinhabers vom
  2026-10-29, Fragen 1, 2 und 4): Der Epochenwechsel legt die Kandidaten
  ab (`Kette::pruefkandidaten`: Miner ohne Pod, je Pod der Ersatz aus den
  übrigen Zwillingsgruppen), die Ziehung legt je Segment einen Prüfauftrag
  mit zwei Checkern an, Fenster je eine Viertelepoche
  (`PRUEF_FENSTER_BLOECKE`). `pruefer_der_stichprobe` kommt aus dem
  Zustand; die eigene Wahl im Knoten ist entfallen.
- **Der Ablauf im Knoten**: nachrechnen, den Befund samt Logits festlegen
  (frisches Salz), aufdecken, sobald die Kette es erlaubt, beides gebündelt.
  Protokoll: `pruefung_festgelegt`, `pruefung_aufgedeckt`,
  `pruefung_abgeschlossen` (beim Erzeuger jeder Auftrag, sonst die
  eigenen).
- **Der Checker-Pool zahlt am Wechsel** nach `pruefvolumen`
  (TOKENOMICS 0.24.0).
- Test `ein_checker_ohne_pod_legt_fest_deckt_auf_und_wird_bezahlt`: sieben
  Miner, einer ohne Pod; er legt fest, deckt auf, der Auftrag schliesst
  einig ab, und der Pool bezahlt ihn am nächsten Wechsel; ein Folger kommt
  auf dieselbe Wurzel. 425 Tests grün, Clippy sauber.
- ⚠️ Die Zustandswurzel ändert sich (CONSENSUS 0.62.0).

### v0.79.0 (2026-10-29): Der Checker aus der Bereitschaft rechnet nach

- ⚑ **Zuteilung des Checkers** (Whitepaper 6.8, Festlegung des
  Projektinhabers vom 2026-10-27): je Ziehung der Stichprobe ein Miner ohne
  Pod der gezogenen Epoche, darunter der Pod in Bereitschaft, über
  `SHA-256("myelith-pruefer" ‖ Epoche ‖ Pod ‖ Index)` modulo der geordneten
  Kandidaten (`pruefer_waehlen`, `Kette::pruefer_der_stichprobe`). Pod und
  Index sind schon die Ausgabe der Saat aus dem Zertifikat; es gibt keinen
  zweiten Spielraum. Test `der_pruefer_ist_ein_kandidat_und_fuer_alle_derselbe`.
- **Der Ablauf im Knoten**: Der zugeteilte Checker fragt die Mitglieder des
  Pods nach dem Verlauf (`Nachforderung::Verlauf`, angehängt, Marke 16),
  prüft die erste Antwort mit `verlauf_pruefen` gegen die Spurwurzel des
  Zertifikats, lädt das Netzmodell bei Bedarf einmal (eingeblendet, also
  mit den Shards geteilt) und rechnet in einer eigenen Rechenaufgabe nach
  (`myl_verifier::verlauf_nachrechnen`). Protokoll: `pruefer_zugeteilt`,
  `verlaufanfrage_eingegangen`, `verlauf_abgewiesen`,
  `stichprobe_nachgerechnet` mit Ergebnis, Position, Layer und dem Mitglied,
  dessen Bereich die Layer enthält.
- 📌 **Jeder Knoten merkt sich die Ziehung**, nicht nur der Erzeuger:
  `Kette::uebernimm` warf sie bisher weg, und im ersten gezielten Lauf
  wurde viermal gezogen und kein Checker erfuhr von seiner Zuteilung. Beide
  Wege gehen jetzt über `ziehung_merken` (dazu `ablaufende_zuteilung`,
  `zuteilung_aufheben`); `bezeugte_arbeit_erreicht_ein_konto` führt einen
  Folger mit, der dieselbe Ziehung, dieselben Checker und denselben Pod
  kennen muss. Die Spuranfragen verschickt weiter nur der Erzeuger.
- `stichprobe_gefragt` nennt die Checker der Ziehung (`pruefer`, als
  Netzadressen); leer heisst: kein Miner ohne Pod in der gezogenen Epoche.
- `ablage_pruefen` weist eine Ablage ab, deren Tokens nicht zu ihren
  Einträgen passen.
- Merkmal `pruefnetz` (reicht an `integer-llm-runtime` durch) für die
  Netzproben mit dem kleinen Modell.
- ⚠️ **Noch ohne Folgen auf der Kette**: Eine Abweichung steht nur im
  Protokoll; eingereicht wird nichts. Die Grenzen beim Beschuldigten kommen
  aus dem laufenden Stand, nicht aus der gezogenen Epoche; eine Sitzung über
  einen Epochenwechsel ergibt eine Lücke.
- 424 Tests grün (`zwei_knoten_ohne_angabe_finden_einander_im_lokalen_netz`
  fiel einmal unter Last und lief danach dreimal durch).

### v0.78.0 (2026-10-28): Der Probehahn trocknet nicht mehr aus

- 📌 **Fund 675: Die Probekonten werden am Epochenwechsel nachgefüllt.**
  Sie sind der Vorrat des Probehahns, und nichts füllte sie nach. Der
  Testverkehr zahlt seine Gebühren aus ihnen, rund einmal je Sekunde und
  Knoten; im Nachtlauf mit 30 Knoten auf zwölf Konten waren alle nach etwa
  40 Minuten leer. Danach hatte die Lastphase nichts mehr zum Ausstatten
  (ab 400/s null aufgenommen), und der späte Einsteiger fand 452 mal einen
  leeren Hahn und kam nie zur Zusage. Jetzt füllt `Kette::probepraegung`
  ein Probekonto unter der Hälfte wieder auf `PROBEGUTHABEN` auf, nur auf
  der Probekette (wo die Probeprägung nicht null ist). Erst unter der
  Hälfte, damit kleine Abgänge wie eine Hinterlegung in der Rechnung
  bleiben. Test `der_wechsel_fuellt_ein_leeres_probekonto_auf`, dazu die
  Gegenprobe im Testnetz.
- ⚠️ Die Zustandswurzel der Probekette ändert sich damit; eine Kette einer
  älteren Fassung lässt sich nicht weiterführen.

### v0.77.0 (2026-10-28): Stufe 1, vergütet wird nur, was zwei Pods gleich rechnen

- ⚑ **Die Kette vergütet Inferenz nach Zwillingspaaren** (Whitepaper 3.4,
  3.5.2 und 5.3; Festlegung des Projektinhabers vom 2026-10-28).
  `Kette::zwillinge_der_laufenden_epoche` bildet die Paare aus den Pods mit
  Schnitt (`myl_scheduler::zwillingspaare`, CONSENSUS 0.61.0). Am
  Epochenwechsel (`nach_zwillingen`): Haben beide ein gültig unterschriebenes
  Bündel mit derselben Ausgabenwurzel (nicht null) und derselben
  Segmentzahl (`zwillinge_einig`), bekommt jeder die Hälfte seiner vTFE
  (Redundanz-Normierung); uneinig oder ohne Bündel des Zwillings keiner
  (ein Fall für die Stichprobe, die weiter aus allen gültigen Bündeln
  zieht). ⚠️ Ein Pod ohne Zwilling (ein Netz mit einem Pod, oder ein
  übriger) wird wie bisher allein vergütet. Vorher bezahlte die Kette das
  unterschriebene Bündel eines Pods; ein Pod, in dem alle logen, wurde
  bezahlt.
- **Das Podbild der Relaisleitung nennt den Zwilling**; der Ortsdienst rechnet
  damit jeden Auftrag auch über ihn (COMPUTE_PIPELINE 0.54.0).
- **Zähler** `zwillinge_einig`, `zwillinge_uneinig` im Zustand, in der
  Zeile `aufnahme` und als `myelith_zwillinge_einig_total`,
  `myelith_zwillinge_uneinig_total`; dazu `credit_preis` und
  `myelith_credit_preis`.
- Probe `zwillinge_werden_nur_einig_vergutet` mit Gegenproben (andere
  Wurzel, andere Segmentzahl, Wurzel null, ein Bündel fehlt: keiner;
  keiner hat etwas: nichts gezählt; ohne Zwilling: voll).
- ⚑ **Die Reserve übernimmt eine ausgefallene Position** (Whitepaper 6.8,
  Festlegung des Projektinhabers vom 2026-10-28: der Weg ersetzt
  sofort). Neue Nachforderung `PositionUebernehmen` (Marke 14) mit Antwort
  `Nachlieferung::Uebernahme` (Marke 13), über die Relaisleitung
  (`Relaisfrage::Uebernahme`) an das Reservemitglied. Es prüft gegen die
  Kette (`shardfuehrung::uebernahme_pruefen`: laufende Epoche, Reserve
  dieses Pods, Position vorhanden, Zusage hält die Ebenen) und rechnet die
  Position bis zum Ende der Epoche (`uebernahme`, Protokollzeile
  `position_uebernommen`). Die Kette nimmt für eine Position die
  Unterschrift des Vertreters an (`unterzeichner_des_buendels` mit
  `PoIBundle.vertreter`: nur ein Reservemitglied dieses Pods, jede Position
  und jeder Vertreter höchstens einmal), lässt ihn für die erste Position
  einreichen und vergütet die Position an ihn. ⚠️ **Abweichung von der
  Festlegung:** vergütet wird je Bündel an den, der für die Position
  unterschreibt, nicht je Segment; dafür braucht es Unterschriften je
  Segment (mit dem Nachrechnen). Proben `die_reserve_vertritt_eine_position`
  und `nur_die_reserve_uebernimmt_eine_position` (je mit Gegenproben),
  Markenprobe erweitert.
- ⚑ **Die Stichprobe bekommt eine Spur** (Stufe 2, Whitepaper 3.5.2 und
  6.4). Jedes Mitglied hebt die Spuren des eigenen Pods auf (`spurablagen`,
  höchstens 16), abgelegt über die neue Nachforderung `SpurenAblegen`
  (Marke 15, Antwort `Nachlieferung::Abgelegt`, Marke 15) und
  `Relaisfrage::SpurenAblegen`. ⚑ Angenommen wird nur, was zum Knoten
  gehört (`shardfuehrung::ablage_pruefen`: Mitglied des Pods, Position oder
  Reserve, mit Einträgen, deren Zeugnisse die genannte Wurzel ergeben);
  sonst Protokollzeile `spurablage_abgewiesen`. Eine Spuranfrage beantwortet
  der Knoten aus der Ablage, deren Wurzel die des Bündels in der Kette ist
  (`stichprobe_wurzeln`, CONSENSUS 0.61.0), mit Zeugnis, Beweis und Spur
  (`Nachlieferung::Spur`, Marke 14). Der Erzeuger prüft die Lieferung mit
  `myl_types::lieferung_pruefen` und schreibt `spur_geprueft` mit dem
  Ergebnis (`traegt`, `ohne Wurzel` oder der Fehler). ⚠️ Nachgerechnet
  wird noch nicht; dafür fehlt die Eingabe des Segments. ⚠️ Wer ablegt, ist
  nicht unterschrieben: Ein Mitglied desselben Pods kann eine erfundene
  Ablage danebenlegen, zählt beim Antworten aber nicht, weil nur die Wurzel
  aus der Kette gilt. Probe `nur_ein_mitglied_legt_eine_stimmige_spur_ab`
  mit Gegenproben (kein Mitglied, falsche Wurzel, ein Eintrag fehlt, leer),
  Markenprobe erweitert.
- ⚑ **Zwillingsgruppen und Anlaufregel** (Whitepaper 3.4 und 3.5.2,
  Festlegung des Projektinhabers vom 2026-10-28). Die Kette vergütet nach
  `myl_scheduler::zwillingsgruppen` (CONSENSUS 0.61.0). ⚑ Ein übriger Pod
  steht in **Bereitschaft**: Sein Bündel wird weder vergütet noch
  zurückgehalten (Festlegung des Projektinhabers: statt einer
  Dreiergruppe; später Checker). ⚑ **Ein Pod allein** (gar kein Paar, also
  ein Netz mit einem Pod) wird nicht mehr sofort vergütet: Seine Gutschrift wartet bis nach der Streitfrist
  (`SPERRFRIST_EPOCHEN`) in `zurueckgehalten` und kommt dann in die
  Ausschüttung jener Epoche (`zurueckhalten_und_freigeben`), und jedes
  seiner Segmente wird gezogen, höchstens `VOLL_GEZOGEN_HOECHSTENS` = 64
  (`voll_ziehen`). Vorher wurde er voll und sofort bezahlt, ohne Vergleich;
  im Lauf saß der Fälscher einmal allein in einem Pod und wurde bezahlt.
  ⚠️ Abweichung vom Whitepaper, nur für den Anlauf eines kleinen Netzes:
  r = 1 mit voller Stufe 2. Bis zum Nachrechnen hält die Regel die Zahlung
  zurück und verlangt die Spuren mit Beweis. Die Zeile `aufnahme` trägt
  `zurueckgehalten`. Proben `zwillinge_werden_nur_einig_vergutet` (ein Pod
  allein: zurück; einer in Bereitschaft, der trotzdem einreicht: weder Lohn
  noch Rückhalt) und
  `ein_pod_allein_wird_zurueckgehalten_und_voll_gezogen` (Gegenproben: eine
  Epoche vor der Freigabe nichts, Nullen nicht gehalten, Deckel der
  Ziehung).
- ⚑ **Der Pod in Bereitschaft kommt nicht in die Zuteilung**
  (`zuteilung_der_laufenden_epoche`): Seine Miner stehen bei `ohne_pod`.
  So startet er keine Shards, wird von der Zeitprobe nicht gemessen (sonst
  sperrte sie ihn als Verweigerer) und reicht nichts ein, an jeder Stelle
  gleich. Die Paare der übrigen bleiben dieselben, weil die Paarbildung ihn
  nie wählte. Probe `die_zuteilung_aendert_sich_waehrend_ihrer_epoche_nicht`
  angepasst: achtzehn Miner ergeben zwei rechnende Pods und sechs in
  Bereitschaft. `bezeugte_arbeit_erreicht_ein_konto` folgt der
  Anlaufregel (ein Pod allein: zurückgehalten, voll gezogen).
- 📌 **Fund 674: Nicht erreicht ist keine Weigerung.** Ein Knoten hält
  höchstens 16 ausgehende Verbindungen (`myl_net::MAX_AUSGEHEND`); sind sie
  belegt, scheitert das Wählen zu einem Pod-Mitglied, mit dem er noch nicht
  verbunden ist („Failed to dial the requested peer“). Die Zeitprobe zählte
  das seit Fund 660 wie eine Abweisung: Im ersten Lauf mit 29 Knoten (vier
  Pods) bekamen fünf ehrliche Miner sieben Zeugnisse; mit 13 Knoten war
  jeder mit jedem verbunden, also fiel es nie auf. Jetzt fragt die Messung
  nach einem Wählfehler (`ist_waehlfehler`) in 4 bis 8 s neu, ohne zu
  zählen (`messung_unerreicht`, Protokollzeile `zeitprobe_unerreicht`).
  ⚠️ Restlücke: Wer sich für Messende unerreichbar macht, wird nicht
  gemessen; sein Pod erreicht ihn dann aber auch nicht, und er wird nicht
  vergütet. ⚑ **Abhilfe gebaut (N1):** `vorrang_pflegen` setzt je Epoche
  den Vorrang in den Verbindungsgrenzen (NETWORKING 0.22.0) für die
  Mitglieder des eigenen Pods, ein Torknoten mit Relaisleitung dazu für die
  aller Pods (Protokollzeile `vorrang`). Ein Wählfehler zählt weiter nicht
  als Weigerung; das bleibt, bis der Vorrang im Netz belegt ist.
  Probe `nicht_erreicht_ist_keine_weigerung` (zehn Wählfehler: kein
  Verdacht, die Messung bleibt; Gegenproben: Zeitüberschreitung und
  geschlossene Verbindung sind keine Wählfehler, eine Abweisung in
  derselben Lage endet im Verdacht; der Text von libp2p festgehalten).
- Die Proben der Abweisung (`abweisung_tests`) räumen ihren Ordner unter
  dem Zwischenordner nach dem Bestehen auf; bisher blieb je Lauf einer
  liegen.
- ⚠️ Zustand, Bündel und Podbild ändern ihr Format; eine Kette einer älteren
  Fassung lässt sich nicht weiterführen.
- `myl-node` 0.77.0. 420 Tests grün, Clippy sauber; mit den neuen Typen
  geprüft: `myl-types` 335, `myl-scheduler` 132, `myl-ledger` 118,
  `myl-consensus` 285, `myl-tokenomics` 243, `myl-net` 120, `myl-verifier`
  122, `myl-governance` 96, `myl-pod` 166, `myl-gateway` 55, `myl-client`
  208, `myl-testclient` 299, `myl-simulation` 6.

### v0.76.0 (2026-10-28): Eine Verweigerung der Zeitprobe zählt; die Messplanung im Protokoll

- 📌 **Fund 660 behoben: Wer jede Zeitprobe abwies, wurde nie gemessen.**
  Ein `Nichts` oder eine gescheiterte Anfrage warf die Messung samt ihrer
  beantworteten Proben weg, und bei der nächsten Aufnahme begann eine
  neue. ⚑ Festlegung des Projektinhabers vom 2026-10-28: Eine Abweisung
  durch einen Positionsinhaber zählt wie eine Überschreitung, mit
  denselben zwei Fenstern und derselben Mehrheit; nach einer Abweisung
  fragt der Messende mit Abstand erneut. Jetzt bleibt die Messung stehen,
  fragt nach 2 bis 4 s, danach nach 4 bis 8 s mit neuer Saat erneut
  (`frist::abstand_nach_abweisung`), und endet erst als Überschreitung,
  wenn mindestens vier Abweisungen in Folge zusammen länger dauern als
  dreimal so lange, wie alle Messenden des Pods je eine Probe brauchen
  (`frist::nach_abweisung`, `frist::abweisungsdauer`). Ohne beantwortete
  Probe zählt sie, als wäre die Probe in ihre Grenze gelaufen. Eine Antwort
  setzt die Folge zurück.
- ⚑ **Eine bestandene Probe beendet die Messung** (`frist::messung_fertig`):
  Hält die kürzeste Probe schon die Frist, können weitere sie nur
  verkürzen; das Urteil bleibt dasselbe, und der einzige Platz für
  Zeitproben des Gemessenen wird früher frei.
- **Warum diese Zahlen, simuliert statt geschätzt** (Probe
  `ehrliches_gedraenge_ist_keine_verweigerung`): Ein Ehrlicher weist ab,
  wenn sein Platz belegt ist, und zu Beginn des Fensters fragen alle
  zugleich. Mit vier Abweisungen ohne Mindestdauer endeten bei fünf
  Messenden rund 18 % der Runden mit einer falschen Überschreitung, bei
  sieben über 80 %; mit der einfachen Dauer bis zu 80 % (5 bis 23
  Messende); mit der dreifachen keine von 72 000 (4 bis 23 Messende,
  Startstreuung 2 s und 30 s, Weg 50 bis 600 ms). Gegenproben in der Probe:
  einfache Dauer und fünf Proben statt des frühen Endes werden rot; ein
  Verweigerer erreicht bei jedem Messenden die Überschreitung. Probe
  `eine_lange_verweigerung_ist_eine_ueberschreitung` mit Gegenproben (eine
  Abweisung zu wenig, eine Mikrosekunde zu kurz), Probe
  `eine_bestandene_probe_beendet_die_messung`.
- 📌 **Fund 670 (neu, beim Bau): Eine Messung über den Epochenwechsel wurde
  in der neuen Epoche bewertet**, mit deren Pod und Frist. Jetzt trägt
  jede Messung ihre Epoche und verfällt beim Wechsel
  (`fristmessung_verfallen`); mit gezählten Abweisungen wäre sonst eine
  Abweisung, die nur der Wechsel verursachte, als Verweigerung gezählt
  worden.
- **Die Messplanung im Protokoll** (Diagnose zu den Funden 664 und 667):
  `fristmessung_gestellt` (wer, Epoche, Höhe, Positionen, Zahl der
  Messenden), `zeitprobe_abgewiesen` (wie, Zahl in Folge, seit wann),
  `fristmessung_verloren`, `fristmessung_verfallen`; `fristmessung` trägt
  dazu Epoche, Höhe, Zahl der Proben und Abweisungen und wie die Messung
  endete (`beantwortet`, `grenze`, `verweigert`).
- **Die Verdrahtung im Knoten** hat eigene Proben gegen einen gestarteten
  Knoten mit Pod (`knoten::abweisung_tests`):
  `eine_lange_verweigerung_wird_im_knoten_zum_verdacht` (vier in Folge
  über die Dauer ergeben den Verdacht; zu kurz, eine zu wenig und ein
  `Nichts` während des Wartens nicht) und
  `eine_messung_aus_der_vorigen_epoche_verfaellt`. Gegenproben je Zeile:
  ohne den Aufruf von `messung_abgewiesen`, ohne die Prüfung der Epoche und
  ohne die Wartebedingung wird jeweils genau die passende Probe rot.
- 📌 **Fund 672 (Knotenteil): Der Testverkehr leerte die Probekonten.**
  Jeder Knoten verbrannte je Sekunde `1 000 + Zähler × 100` Kleinstbeträge,
  aufsummiert rund 50 · T² nach T Sekunden; ein Probekonto mit 10 MYL war
  nach rund 7,5 Minuten leer. Im kurzen Podlauf vom 2026-10-28 fehlten so
  rund 90 der 120 MYL der Probekonten, und zusammen mit dem Lastgeber
  (TESTCLIENT 0.56.0) fand der Probehahn kein Konto mehr: Der späte
  Einsteiger konnte sich nicht anmelden (451 Mal `probehahn_leer`). Jetzt
  verbrennt der Testverkehr 1; den Zustand bewegen Nummer und Gebühr. Auch
  so trägt ein Probekonto bei einer Gebühr von rund 1 200 je Sekunde nur
  rund 2,3 Stunden Testverkehr; danach scheitert er still, wie schon
  vorher.
- ⚑ **Der Credit-Preis folgt der Auslastung** (Whitepaper 5.4, Festlegung
  des Projektinhabers vom 2026-10-28). Am Epochenwechsel
  `P · exp(κ (u − 0,8))` mit κ = 1/6 (`CREDIT_PREIS_KAPPA`), aus derselben
  Auslastung wie die Trainingsabgabe, in Feinauflösung
  (`LedgerState::credit_preis_fein`, CONSENSUS 0.60.0); abgerechnet wird
  gerundet zur geraden Zahl, mindestens 1 (`credit_preis_abgerechnet`).
  Ohne Nachfrage fällt er je Epoche um ein Achtel, bei voller Auslastung
  steigt er um rund 3,4 %. Vorher stand er für immer auf dem Genesis-Wert;
  `update_price_mit_untergrenze` hatte keinen Aufrufer. Kritisch geprüft
  vor dem Bau: ein ganzzahliger Preis bliebe unter rund 15 stehen (daher
  Feinauflösung), null verweigerte jeden Burn (daher mindestens 1). ⚠️ Die
  Auslastung ist bestätigte Arbeit durch Kapazität und nie über 1;
  Nachfrage ohne Platz sieht der Preis nicht. Proben
  `der_credit_preis_folgt_der_auslastung`,
  `ein_kleiner_credit_preis_bleibt_beweglich` (Gegenprobe ganzzahlig: bleibt
  bei 4), `der_credit_preis_rundet_zur_geraden_zahl`,
  `der_epochenwechsel_schreibt_den_credit_preis_fort`; Gegenproben je Zeile
  (Fortschreibung, Mindestwert, Runden) beißen.
- `myl-node` 0.76.0. 416 Tests grün, Clippy sauber; mit dem neuen Ledger
  geprüft: `myl-ledger` 118, `myl-consensus` 285, `myl-tokenomics` 243,
  `myl-verifier` 122, `myl-governance` 96, `myl-pod` 165, `myl-client` 208,
  `myl-testclient` 299, `myl-simulation` 6.

### v0.75.0 (2026-10-28): Gebühren nach Prüfeinheiten, Validatorentopf, Zeitprobe mit Saat und Unterschrift

Festlegungen des Projektinhabers vom 2026-10-28:

- ⚑ **Gebühr = Grundpreis × Einheiten** (Bytes plus eine Prüfeinheit je
  Unterschrift, CONSENSUS 0.59.0). Ziel des Grundpreises 500 Transaktionen
  je Block (`GRUNDPREIS_ZIEL_EINHEITEN`, 600 000 Einheiten); der Erzeuger
  baut höchstens das Doppelte in einen Block
  (`BLOCK_EINHEITEN_HOECHSTENS`). Probe
  `ein_block_traegt_hoechstens_das_doppelte_ziel`, Gegenprobe ohne Grenze rot.
- ⚑ **Der Validatorentopf geht nach Stake mal Stimmen.** Die Kette zählt
  beim Anwenden eines Prüfpunktzertifikats jede Unterschrift; am
  Epochenwechsel wird der Topf an die Mitglieder des Stimmsatzes nach Stake
  mal Zahl ihrer Unterschriften verteilt, an die Adresse ihres Schlüssels.
  Ohne Stimmen oder ohne Stimmsatz bleibt er liegen, ebenso der Rest der
  Teilung. Wer Stake hat, aber nicht unterschreibt, bekommt nichts. Probe
  `der_topf_der_validatoren_geht_nach_stake_mal_stimmen` mit Gegenproben.
- 📌 **Fund 669: Die Zeitprobe hatte keine frische Eingabe.** Der Abdruck
  war für dieselbe Anfrage immer derselbe; ein Lügner hätte ihn einmal
  gerechnet und danach sofort geschickt. Jetzt trägt jede Probe eine
  frische Saat (`Nachforderung::ZeitprobeMitSaat`, angehängt,
  `frist::frische_saat`), und die Antwort ist mit dem Minerschlüssel über
  Saat, Positionen und Abdruck unterschrieben
  (`Nachlieferung::ZeitprobeUnterschrieben`, angehängt). Der Messende zählt
  nur eine Antwort, deren Unterschrift unter dem Schlüssel des Mitglieds in
  der Kette trägt; eine ohne oder mit falscher bleibt liegen, die Probe
  läuft in ihre Grenze. Ein falscher Abdruck ist damit ein unterschriebener
  Beleg (Grundlage für die Prüfung durch Checker). Probe
  `nur_die_unterschrift_ueber_die_eigene_saat_traegt`, Gegenproben je Teil
  der Nachricht und mit fremdem Schlüssel.
- Die Hinterlegung je Manifest ist als ruhend vermerkt (Fund 663): Sie
  greift erst mit der Speicherrolle.
- `myl-node` 0.75.0. 407 Tests grün, Clippy sauber.

### v0.74.0 (2026-10-28): Schneller unter Last; die Relaisleitung sagt, was abgewiesen ist

Aus dem Nachtlauf vom 2026-10-27 (Podlauf mit `--real`, Laststufen bis
1 600/s): bis 200/s alles aufgenommen, darüber ein Einbruch. Gemessen danach
an der Kette selbst:

- 📌 **Fund 668: Die Aufnahme in den Mempool war quadratisch.** `aufnehmen`
  zählte je neuer Transaktion den ganzen Mempool je Absender durch und
  rechnete dabei für jeden Eintrag die Adresse neu (SHA-256): 27 µs je
  Aufnahme bei 512 wartenden, 413 µs bei 4 096. Jetzt trägt jeder Eintrag
  seinen Absender (`Wartend`): 2 µs bei 4 096.
- ⚑ **Die Unterschriften eines Blocks als Stapel** (`pruefe_alle`, CONSENSUS
  0.58.0): Anwenden eines Blocks mit 4 096 Transaktionen 362 ms statt
  1 909 ms, für Erzeuger und Folger.
- 📌 **Die Relaisleitung meldet die Abweisung des Mempools.** Bis hierher
  antwortete sie einer Wallet „verbreitet“, auch wenn der Mempool des
  Erzeugers die Transaktion abwies (Nummer verbraucht, Mempool voll, Deckel
  je Absender); im Nachtlauf hielt das jede spätere Nummer eines Absenders
  auf. Jetzt `Fehler("vom Mempool abgewiesen …")`, und sie geht nicht
  hinaus. Probe in `TESTCLIENT` (`bezahlen`), Gegenprobe mit dem alten
  Verhalten rot.
- **Im Netz belegt** (kurzer Podlauf mit `--real`, Laststufen je 30 s,
  Lastgeber mit Nachfüllen): 200/s und 400/s ganz aufgenommen, 800/s und
  1 600/s je alles Gesendete (388/s und 369/s), kein Verlust; im Nachtlauf
  davor 131/s bei 400 und ein Einbruch auf 5/s. Die Grenze liegt jetzt in
  der Annahme über die Relaisleitung, die jede Unterschrift einzeln prüft.
- `myl-node` 0.74.0. 404 Tests grün, Clippy sauber.

### v0.73.0 (2026-10-27): Gebühren und Prüfpunkte von außen sichtbar

- Neue Metriken: `myelith_grundpreis_je_byte`, `myelith_gebuehren_epoche`,
  `myelith_gebuehren_validatoren`, `myelith_treasury_guthaben`,
  `myelith_pruefpunkt_bestaetigt`; Grundpreis, Validatorentopf und
  bestätigte Höhe auch in der Zeile `aufnahme`. Gelesen werden nur die fünf
  Zahlen, nicht der ganze Zustand.
- `/konto/<hex>` nennt `hinterlegt`: was die Adresse für Anmeldung und
  Sitzungen hinterlegt hat.
- 📌 **Probehahn: Ein Wiederholer beginnt beim nächsten Probekonto.** Trafen
  zwei Knoten dieselbe Nummer desselben Kontos, kam nur einer durch, und der
  andere traf beim nächsten Anlauf wieder dasselbe Konto; im kurzen Podlauf
  bis zu sechs Anläufe, im Netzlauf der Prüfsammlung waren nach 60 Höhen
  13 von 14 Minern angemeldet. Danach Zusagen bei Höhe 200 statt 399.
- 📌 **Fund 665: kein Probehahn, solange der Knoten aufholt.** Ein
  Einsteiger sah beim Aufholen einen alten Zustand (kein Guthaben, alte
  Nummern der Probekonten) und zapfte bei jeder Aufnahme, im kurzen Podlauf
  dreizehnmal, zwölfmal mit veralteten Nummern. Jetzt erst, wenn er nicht
  mehr als die Lückenfrist hinter der gehörten Höhe liegt.
- `myl-node` 0.73.0. 404 Tests grün, Clippy sauber.

### v0.72.0 (2026-10-27): Gebühren, Hinterlegungen, Probehahn

Festlegungen des Projektinhabers, Zahlen vorläufig (`netz::GEBUEHREN_VORLAEUFIG`).

- ⚑ **Die Gebühr**: Grundpreis je Byte mal Bytes der Transaktion. Geprüft
  vor der Nummer: Wer sie nicht decken kann oder weniger zugesagt hat
  (`max_gebuehr`), wartet und behält seine Nummer. Gezahlt wird auch, wenn
  die Anweisung danach scheitert; ihre Bytes stehen im Block. Ohne
  Trinkgeld und ohne Ausnahmen.
- ⚑ **Der Grundpreis** (`naechster_grundpreis`) wandert je Block um
  höchstens ein Achtel um das Ziel, einen halben Block
  (`GRUNDPREIS_ZIEL_BYTES`); über dem Ziel steigt er mindestens um eins,
  sonst bliebe er bei eins für immer; nie unter dem Boden des Netzes.
- ⚑ **Die Teilung** am Epochenwechsel: drei Dreizehntel an die Treasury,
  zehn in den Topf der Validatoren (`gebuehren_validatoren`). Ausgezahlt
  wird der Topf, sobald es eine Gewichtsquelle für Validatoren gibt; die
  Prägung lässt ihren Validatorenanteil aus demselben Grund aus.
- ⚑ **Ein neues Konto** kostet den Absender einmal den Aufschlag, an die
  Treasury: Konten werden nie gelöscht, die Nummer schützt vor
  Wiederholung.
- ⚑ **Hinterlegungen**: eine neue Anmeldung als Miner (zurück beim
  Abmelden; wer seine Angaben ändert, hinterlegt nicht noch einmal) und
  eine Sitzung (zurück, wenn sie aufgeräumt wird). Das Auszahlungskonto
  bleibt nach der Abmeldung eingetragen.
- ⚑ **Abgelaufene Sitzungen werden aufgeräumt** (Fund 662): Die Kette rief
  `sitzung_aufraeumen` nie, jede Sitzung blieb für immer im Zustand. Jetzt
  am Epochenwechsel, nach der Nachfrist.
- ⚠️ **Fund 663, offen**: Für Speichermanifeste gibt es keine Anweisung
  (`speicher_aufnehmen` hat ausserhalb der Ledgerproben keinen Aufrufer);
  die Hinterlegung dafür steht in den Zahlen und greift erst mit ihr.
- ⚑ **Der Probehahn** (`Netz::probehahn`, nur Testnetze): Ein Knoten, dessen
  Konto Hinterlegung und Gebühr nicht deckt, überweist sich vor der
  Anmeldung aus einem Probekonto (Zeile `probehahn`), danach füllt er ein
  Polster von einem MYL nach, wenn es unter die Hälfte fällt. Ebenso das
  bisherige Auszahlungskonto, das einen Wechsel unterschreibt.
- Die Kontoauskunft der Relaisleitung nennt Grundpreis, Aufschlag und ob das
  Konto schon besteht (für die Vorschau der Wallet).
- Neulinge ohne Guthaben kommen in keinen Block mehr; die Drossel im
  Mempool bleibt.
- Proben: `wer_die_gebuehr_nicht_zusagt_wartet`,
  `eine_gescheiterte_anweisung_zahlt_die_gebuehr`,
  `ein_neues_konto_kostet_einmal_den_aufschlag`,
  `die_anmeldung_hinterlegt_und_die_abmeldung_gibt_zurueck`,
  `eine_abgelaufene_sitzung_gibt_ihre_hinterlegung_zurueck`,
  `der_grundpreis_wandert_um_hoechstens_ein_achtel`,
  `die_gebuehren_teilen_sich_drei_zu_zehn`, je mit Gegenprobe; ohne
  Probehahn scheitert `auszahlung` an der Anmeldung.
- `myl-node` 0.72.0. 404 Tests grün, Clippy sauber.

### v0.71.0 (2026-10-27): Vertrauensfrist; wer doppelt unterschreibt, wird geschlachtet

- ⚑ **Vertrauensfrist** (CONSENSUS 0.56.0): Kommt ein Block, dessen Epoche
  mehr als 112 Epochen über dem zuletzt bestätigten eigenen Prüfpunkt liegt,
  hält der Knoten an (`vertrauensfrist_ueberschritten`) und braucht einen
  jüngeren Anker. Darüber könnte ihm jeder eine zweite Geschichte vorlegen,
  unterschrieben mit Schlüsseln, die nicht mehr haften; eine Prüfung ab
  Genesis hilft dagegen nicht, denn die Fälschung trägt gültige alte
  Unterschriften. Der Anker wandert mit, solange der Knoten folgt. ⚑ Nicht auf
  der Probekette, die ihren Satz ohnehin aus Block 1 lernt
  (`kette::vertrauen_traegt`).
- ⚑ **Doppelbelege werden gebucht** (`Kette::doppelbeleg_buchen`): Der Beleg
  trägt, die Tat liegt in der Sperrfrist, und derselbe Widerspruch ist noch
  nicht gebucht; dann schlachtet die Kette nach der Matrix (Validator,
  Doppelsignatur oder Zensur: 30, 65, 100 % gestaffelt) über
  `urteil_buchen_gestaffelt`, das Kopfgeld geht an den Melder, wer sich selbst
  meldet, wird abgewiesen. Ohne Einsatz bleibt der Beleg ohne Folge.
- **Knoten erkennen und melden**: eine zweite Prüfpunktstimme eines Wählers
  für dieselbe Höhe (`pruefpunktstimme_aufnehmen`) und einen zweiten Block
  desselben Erzeugers an einer Höhe, die die Kette schon hat
  (`doppelt_erzeugt_pruefen`); gemeldet je Widerspruch einmal über den
  Minerschlüssel (`doppelbeleg_erkannt`, Feld `belegart`; ein Feld `art`
  hätte die feste Spalte überschrieben, und das Protokoll weist es ab).
- Proben: `eine_doppelunterschrift_kostet_den_einsatz` (30 % beim ersten
  Mal, Kopfgeld; Gegenproben: derselbe Widerspruch, kein Einsatz,
  Selbstmeldung, Tat vor der Sperrfrist; ohne den Vermerk rot),
  `die_vertrauensfrist_traegt_bis_112_epochen` (mit einer Epoche zu viel
  rot), `ein_zweiter_block_derselben_hoehe_wird_als_doppelbeleg_erkannt`
  (der Block eines Fremden ist keiner; ohne die Erkennung rot).
- `myl-node` 0.71.0. 397 Tests grün, Clippy sauber.

### v0.70.0 (2026-10-27): Prüfpunkte, und die Saat kommt aus ihrem Zertifikat

- ⚑ **Prüfpunkte im Knoten** (CONSENSUS 0.55.0, Festlegungen des
  Projektinhabers): `Knoten::pruefpunkt_pflegen` stimmt bei jeder Aufnahme
  und nach jedem eigenen Block über den jüngsten unbestätigten Prüfpunkt ab,
  wenn der eigene Schlüssel im Stimmsatz steht, wiederholt die Stimme alle
  zehn Sekunden bis zur Bestätigung, sammelt die Stimmen der anderen
  (`pruefpunktstimme_aufnehmen`, nur tragende, nur über dem bestätigten
  Stand) und baut ab zwei Dritteln das Zertifikat. Der Erzeuger legt es in
  den nächsten Block. Protokollzeilen `pruefpunkt_gestimmt`,
  `pruefpunkt_zertifikat`, `pruefpunktstimme_abgelehnt`.
- Die Kette nimmt ein Zertifikat nur für einen Prüfpunkt nach dem
  bestätigten Stand, für den eigenen Block an dieser Höhe und mit mehr als
  zwei Dritteln des Satzes (`KettenFehler::PruefpunktTraegtNicht`, Marke
  `pruefpunkt-traegt-nicht`); Lücken sind erlaubt, denn ein späterer
  Prüfpunkt deckt die früheren mit.
- ⚑ **Die Ziehung der Stichprobe wartet auf das Zertifikat des
  Epochenwechsels**; die Saat kommt aus ihm (`stichprobe::saat_aus_zertifikat`,
  `stichprobe_aus_anteilen`). Der Rückfall auf den Blockhash (Fund 120,
  unbegrenzter Mahlraum) ist entfallen. Die Zuteilung der abgelaufenen Epoche
  wird bis zur Ziehung aufgehoben (vgl. Fund 658).
- 📌 Beim Bau gefunden: Ein Neuling aus einem Abzug hatte seinen Stimmsatz
  noch nicht gelernt und wies den ersten Block danach ab, sobald er ein
  Zertifikat trug; jetzt prüft eine lernende Kette gegen den Satz, den sie
  aus genau diesem Block lernt. Abzugstests und Netzlauf vorher rot.
- Proben: `ein_pruefpunkt_wird_bestaetigt` (Gegenproben: dasselbe noch
  einmal, ein anderer Block, ein Fremder, keine Prüfpunkthöhe, ein
  nachträglich eingesetztes Zertifikat), `die_saat_kommt_aus_dem_zertifikat`;
  in `bezeugte_arbeit_erreicht_ein_konto` zieht die Kette erst mit dem
  Zertifikat. Gegenprobe ohne Prüfung des Zertifikats rot.
- `myl-node` 0.70.0. 394 Tests grün, Clippy sauber; Netzlauf grün.

### v0.69.0 (2026-10-27): Stimmsatz ab Genesis, jeder Block unterschrieben

- ⚑ **Festlegung des Projektinhabers vom 2026-10-27:** Jede Kette hat ab
  Genesis einen Stimmsatz, und jeder Block braucht die Unterschrift eines
  Mitglieds unter dem Schlüssel, den der Satz für es führt. Unsignierte
  Blöcke gibt es nicht mehr (`Kette::erzeuger_traegt`).
- **Woher der Satz kommt:** aus der Stimmsatzdatei (`--stimmsatz`), jetzt für
  jeden Knoten, nicht nur für die, die mitstimmen; wer nicht darin steht,
  hört zu, statt abzubrechen. ⛔️ Ohne Datei startet ein Netz nicht, ausser
  der Probekette (`Netz::lernt_erzeuger`): Sie lernt ihren Erzeuger aus
  Block 1, als einziges Mitglied mit Gewicht eins, und verlangt ihn danach.
  Das ist Vertrauen beim ersten Block und so schwach wie die Probekette
  selbst, die keinen Anker hat.
- Ein Erzeuger ohne eigenen Schlüssel unterschreibt auf der Probekette mit
  dem Probeerzeuger (`kette::PROBEERZEUGER`, jeder kann ihn ableiten;
  Protokollzeile `erzeuger_probeschluessel`), auf jedem anderen Netz startet
  er nicht. Ein Erzeuger, dessen Schlüssel nicht im Satz steht, startet
  nicht. `Kette::probestand` unterschreibt mit dem Probeerzeuger.
- Die Prüfung im Hintergrund rechnet mit demselben Satz.
- Probe `nur_ein_belegter_erzeuger_kommt_durch` neu gefasst: unsigniert nie,
  der Erzeuger von Block 1 wird Mitglied und ein zweiter kommt nicht durch,
  ein Netz ohne Lernen nimmt ohne Satz nichts. Gegenprobe (die alte Regel
  „ohne Satz geht alles“) rot. Vier Tests, die einen Block verfälschen,
  unterschreiben ihn danach neu (`neu_unterschreiben`): Gefangen werden muss
  der falsche Block eines berechtigten Erzeugers, nicht erst die Unterschrift.
  Ebenso `tests/schuldspruch.rs`; in `tests/zwei_knoten.rs` ist der Knoten,
  der Blöcke baut, jetzt Erzeuger.
- 📌 Beim ersten Testlauf hielten Netzlauf und Abzugstests an: Der Erzeuger
  der Läufe hatte keinen Schlüssel und baute unsignierte Blöcke (106 statt
  rund 250 Byte); daraus der Probeerzeuger.
- `myl-node` 0.69.0. 395 Tests grün, Clippy sauber; Netzlauf
  grün (Lügner gemeldet bei Höhe 4 332).

### v0.68.0 (2026-10-27): Die Zeitprobe ohne Ping, nach der Zusage bemessen (Fund 646)

- ⚑ **Festlegung des Projektinhabers vom 2026-10-27:** Es wird nichts mehr
  abgezogen, was der Gemessene verlängern kann. Bestanden ist eine Messung,
  wenn die kürzeste von fünf Zeitproben ≤ k · Frist + Zugabe ist
  (`frist::gemessen_je_token`, `ZUGABE_US` = 2 s). Der Ping, der Wechsel aus
  0.67.0 und `fristmessung_verworfen` entfallen; eine Messung kann nicht mehr
  negativ werden. Die Zahl im Fristzeugnis ist (Probe − Zugabe) / k; die
  Kette hält sie gegen die Frist wie bisher.
- 📌 **Fund 646 geschlossen:** Wer seine Pongs zurückhielt, liess jede
  Messung verwerfen und wurde nie gemessen (Audit A28).
- ⚑ **Die Probe richtet sich nach der Zusage** (`frist::probe_positionen`,
  nachgeschärft beim Bau): k = 2 s · `FRIST_FAKTOR` / Frist, 64 bis 2 048
  Positionen. Mit fester Grösse fiel ein Lügner erst bei 31 ms je Token über
  der Frist auf, ein Shard rechnet aber 2 bis 8 ms. Jetzt fällt einer auf,
  sobald er mehr als rund das Dreifache seiner Zusage rechnet, an der
  Obergrenze ab rund 1 ms über der Frist; ein Ehrlicher zahlt je Probe rund
  2 s und hat für den Weg Zugabe plus Ziel.
- 📌 **Beim Bau gefunden: Wer langsam genug war, entkam.** Die grosse Probe
  des Lügners lief über die Zeitgrenze einer Anfrage (10 s), die Anfrage
  scheiterte, und die Messung wurde verworfen. Jetzt endet eine Probe nach
  `frist::grenze_der_probe` als Überschreitung, ob die Antwort noch kommt
  oder nicht (`zeitprobe_ueberschritten`); im Netzlauf vorher rot.
- ⚑ **Die Probe trägt ihre Grenze** (`Nachforderung::ZeitprobeMitGrenze`,
  angehängt, Marke 12; `frist::probe`): Der gemessene Knoten gibt sie an
  seinen Shard weiter (SHARED_TYPES 0.51.0), und der hört dort auf. Sonst
  rechnete der Shard eines Lügners seine grosse Probe rund 50 s zu Ende, und
  jeder andere Messende bekam „besetzt“; im Netzlauf kam keine Mehrheit
  zusammen. Die Antwort auf eine Zeitprobe steht jetzt in
  `Knoten::zeitprobe_beantworten`, für beide Formen.
- Die Zeitgrenze einer laufenden Messung steigt von 30 auf 120 s.
- ⚠️ **Offen (Fund 660):** Ein Mitglied, das jede Zeitprobe sofort mit
  `Nichts` beantwortet, wird nie gemessen. Zur Entscheidung.
- ⚠️ **Offen (Fund 661, beim Bau gefunden):** Der Abdruck, den eine
  Zeitprobe zurückgibt, wird nicht nachgerechnet; wer sofort mit einem
  beliebigen Abdruck antwortet, besteht. Zur Entscheidung.
- Proben: `der_luegner_bekommt_die_groessere_probe` (Gegenproben: feste 64
  Positionen und die alte Regel mit Ping lassen ihn durch),
  `ein_ehrlicher_besteht_mit_langem_weg`, `die_grenze_der_probe_ist_die_frist`,
  `die_kuerzeste_probe_traegt_einen_verlust`.
- `myl-node` 0.68.0. 395 Tests grün, Clippy sauber.

### v0.67.0 (2026-10-27): Die Stichprobe findet ihren Pod; Ping und Probe im Wechsel

- 📌 **Fund 658: Keine Stichprobe fand ihren Pod.** Gezogen wird beim
  Epochenwechsel, für die **abgelaufene** Epoche; `Kette::pod_der_kennung`
  kannte nur die Zuteilung der **laufenden** und gab für jede andere `None`.
  Jede Ziehung endete als `ohne_adresse` (im kurzen Podlauf: drei Ziehungen,
  null Anfragen), noch bevor Fund 656 zum Tragen kam. Jetzt hält die Kette
  in `baue_block` die Pods der Ziehung fest, aus der Zuteilung der
  ablaufenden Epoche, bevor der Wechsel sie ersetzt; `pod_der_kennung`
  findet sie für die Epoche der Ziehung. Probe in
  `bezeugte_arbeit_erreicht_ein_konto`, ohne die Korrektur rot.
- **Im Netz belegt** (kurzer Podlauf mit Tor, 2026-10-27): drei Ziehungen, 18
  Anfragen, keine ohne Adresse, alle 18 bei den Minern angekommen
  (`spuranfrage_eingegangen`); im Lauf davor drei Ziehungen, null Anfragen.
  Beantwortet wird noch nicht (Fund 656, NODE 0.66.0).
- 📌 **Fund 646, Teil (a): Ping und Zeitprobe im Wechsel**, je fünf
  (`frist::naechster_schritt`, `PINGS_JE_MESSUNG` gleich
  `PROBEN_JE_MESSUNG`). Bis hierher kamen drei Pings, dann fünf Proben; die
  Hälfte aller Messungen wurde verworfen (im langen Podlauf vom 2026-10-26/27
  1 591 von 3 188), weil der Weg über Sekunden um Hunderte Millisekunden
  schwankte und die Rechnung einer Probe bei rund 50 ms lag. Im kurzen
  Podlauf jetzt 37 % statt 45 bis 52 % in fünf Läufen davor. Probe
  `pings_und_proben_wechseln_sich_ab`, mit der alten Folge rot.
- ⚠️ **Offen aus Fund 646:** Ein Lügner, der seine Pongs länger zurückhält
  als seine Proben, lässt jede Messung verwerfen und wird nie gemessen. Das
  braucht eine Festlegung (die Frist mit fester Zugabe für den Weg statt
  eines abgezogenen Pings).
- `myl-node` 0.67.0. 393 Tests grün, Clippy sauber.

### v0.66.0 (2026-10-27): Die Stichprobe kommt an (Fund 656, der Transport)

- 📌 **Fund 656: Keine Spuranfrage kam je an.** `stichprobe_verschicken`
  kodierte die nackte `Spuranfrage`; der Empfänger las jede Anfrage als
  `Nachforderung`, das niedrigste Byte der Epoche wurde zur Marke, und die
  Anfrage war unlesbar (oder, je nach Epoche, etwas anderes). Die
  Protokollzeile `stichprobe_gefragt` zählte Anfragen, die niemand verstand.
  Gefunden beim Lesen, nicht im Lauf.
- Neu `Nachforderung::Spur` (angehängt, Marke 11). `stichprobe::anfragen_fuer`
  liefert jetzt die fertige Nachforderung statt der nackten Anfrage; der
  Aufrufer kann die Hülle nicht mehr vergessen.
- ⚑ **Beantwortet wird noch nicht.** Die Segmentzeugnisse eines Bündels
  hält nur der Koordinator, und die Eingabe eines Segments hebt seit E10
  niemand auf (Fund 118). Der Empfänger antwortet `Nichts` und schreibt
  `spuranfrage_eingegangen` (von, Epoche, Pod, Segment) ins Protokoll; damit
  ist im Netz sichtbar, dass die Anfragen ankommen. Wer antwortet und woher
  die Eingabe kommt, ist eine Entscheidung des Projektinhabers.
- Proben: `eine_spuranfrage_kommt_als_spuranfrage_an` (die nackte Anfrage
  geht für keine Epoche als Spuranfrage durch, die Marke steht hinten);
  `jede_ziehung_ergibt_fragen_an_alle_mitglieder` liest jede ausgehende
  Anfrage zurück. Gegenprobe: eine andere Nachforderung statt `Spur`, rot.
- `myl-node` 0.66.0. 392 Tests grün, Clippy sauber.

### v0.65.0 (2026-10-27): Der Übernehmer prüft den Erzeuger; der Stapel darf durch

- ⚑ **Die Unterschrift des Erzeugers beim Übernehmen** (CONSENSUS 0.54.0):
  `Kette::uebernimm` prüft vor jeder Rechnung, wer den Block erzeugt hat.
  Eine Unterschrift, die dasteht, muss tragen, immer (Fund 192). **Mit
  Stimmsatz** muss jeder Block unterschrieben sein, von einem Mitglied, unter
  genau dem Schlüssel, den der Satz für es führt. **Ohne Stimmsatz**
  (Probebetrieb mit einem Erzeuger) darf ein Block unsigniert sein. Neuer
  Fehler `ErzeugerUnbelegt`, Ablehnungsmarke `erzeuger-unbelegt`.
- Die Kette unterschreibt ihre Blöcke in `baue_block`, bevor sie geschrieben
  und verbreitet werden, wenn ein Erzeugerschlüssel gesetzt ist: beim
  Erzeuger aus `--konsensschluessel` (auch ohne Miner zu sein), im BFT mit dem
  Schlüssel der Runde.
- Probe `nur_ein_belegter_erzeuger_kommt_durch`: Mitglied angenommen;
  unsigniert, fremd und untergeschobener Schlüssel abgewiesen; ohne
  Stimmsatz unsigniert und fremd unterschrieben angenommen, eine Unterschrift,
  die nicht trägt, abgewiesen. Ohne die Prüfung rot.
- 📌 **Der Archivbeleg schickt die Bytes, die der Blockhash deckt**
  (`Block::hashbytes`, CONSENSUS 0.54.0), nicht die volle Kodierung. Die
  Kette prüft sie gegen die Historie der Hashes; mit der Unterschrift im
  Block trugen die vollen Bytes nicht mehr, und kein Knoten verdichtete
  (sechs rote Tests in `tests/verdichtung.rs`, jetzt grün). Der Test der
  Splitter liest die Blöcke jetzt und hasht wie jeder Block.
- `Nachlieferung::Abzug` trägt den Block in einer `Box` (Clippy:
  grosser Unterschied zwischen den Varianten, seit der Block die
  Unterschrift trägt); an der Kodierung ändert das nichts.
- Die Liste der weitergereichten Shardanfragen
  (`nachschub::SHARDANFRAGEN_ERLAUBT`) ist eine Aufzählung statt eines
  Bereichs und enthält Marke 11, `RechneStapel` (Fund 650, COMPUTE_PIPELINE);
  das Training (8 bis 10) bleibt gesperrt. Probe im TESTCLIENT
  (`shardmarken.rs`).
- `myl-node` 0.65.0. 391 Tests grün, Clippy sauber.

### v0.64.0 (2026-10-26): Zeitproben nach dem Anlauf und in zwei Fenstern (Fund 655); Überlaufprüfung im Freigabebau

- ⛔️📌 **Fund 655: Ein ehrlicher Miner wurde gesperrt.** Im langen
  Podlauf mit Tür und Störer zweimal derselbe: drei Messungen über seiner
  Frist (130 bis 394 ms bei 100 ms), alle in den ersten 25 s einer Epoche,
  14 bis 25 s nach dem Start seines Shards, der zugleich schon für die Tür
  rechnete; sonst lag er bei 2 bis 14 ms. Die Zeitprobe mass den Anlauf
  mit, und drei ehrliche Zeugen genügten. **Jetzt (Festlegung des
  Projektinhabers: Anlaufzeit und zwei Fenster):** Gemessen wird erst ab
  einem Viertel der Epoche (`frist::darf_messen`, in Blöcken). Eine
  Überschreitung ist nur ein Verdacht; ein Zeugnis gibt es erst, wenn eine
  zweite Messung mindestens ein Achtel Epoche später wieder darüber liegt,
  und bezeugt wird der kleinere Wert (`frist::urteil`). Liegt die zweite
  darunter, ist der Verdacht erledigt. Ein Lügner liegt immer darüber und
  wird weiter bezeugt, nur später in der Epoche. Die Kette ändert sich
  nicht; die Regel gilt für die Messenden. Die Zeile `fristmessung` nennt
  das Urteil. Probe `erst_nach_dem_anlauf_und_in_zwei_fenstern` mit
  Gegenprobe (der Lügner wird bezeugt). Der Beleg im Netz steht aus: der
  lange Podlauf ohne Sperre eines ehrlichen Miners.
- Überlaufprüfung im Freigabebau für die Protokollkisten (Festlegung des Projektinhabers): `[profile.release.package.<kiste>] overflow-checks = true` für jede Protokollkiste im Baum dieses Programms; die Rechenkerne (`integer-llm-*`) bleiben ohne. Bis hierher war sie nur im Testprofil an, und eine Rechnung im Konsenspfad wäre im ausgelieferten Programm an den Rändern still umgelaufen. Belegt am Knoten: `myl_ledger` wird mit `-C overflow-checks=on` übersetzt, `integer_llm_kernels` ohne. Alle 4 359 Tests liefen schon immer mit eingeschalteter Prüfung.
- `myl-node` 0.64.0.

### v0.63.0 (2026-10-26): Die Tür sieht eine Sitzung, sobald sie in der Kette steht, und wartet auf einen Pod über Knoten (Funde 647, 648, 650)

- 📌 **Fund 647: Die erste Anfrage nach einer Pause traf auf die Epoche vom
  Beginn des Wartens.** Die Türschleife las Epoche, Schlüsselwechsel und Uhr
  und wartete danach auf die nächste Verbindung, beliebig lange. Ein
  Sitzungskontrakt, der in einer späteren Epoche eröffnet wurde, galt für
  die Tür noch nicht (`jetzt < gueltig_ab`): 401, obwohl Vollmacht und
  Kontrakt stimmten. Gesehen im Torlauf über Docker, wo die erste Anfrage
  Epochen nach dem Start kam; der Test zu Fund 166 setzte die Epoche, bevor
  die Tür wartete, und sah es nicht. Jetzt nimmt die Schleife zuerst an
  (`Tuer::annehmen`, GATEWAY 0.9.0), wechselt dann den Sitzungsschlüssel
  und liest Epoche und Uhr; `tuer::eine_anfrage` und `eine_v1_anfrage`
  nehmen die angenommene Verbindung. Der Test
  `ein_kontrakt_der_erst_spaeter_gilt_kommt_erst_spaeter_durch` lässt die
  Kette jetzt wandern, während die Tür schon wartet; Gegenprobe mit dem
  alten Ablauf (lesen, dann warten): 403, rot.
- 📌 **Fund 648: Die Abschrift der Tür wurde nur bei der Aufnahme
  aufgefrischt**, im Vorgabefall alle dreissig Sekunden, obwohl die Doku
  des Feldes „bei jedem Block“ sagte. Wer eine Sitzung eröffnete und gleich
  fragte, bekam bis dahin 401; ebenso spät wirkte ein Widerruf. Jetzt zieht
  `abschrift_nachziehen` die Abschrift nach, sobald die Kette gewachsen ist.
  ⚠️ Das kopiert je Block alle Kontrakte; bei vielen Sitzungen gehört ein
  Abgleich nur der geänderten hin. Beleg im TESTCLIENT (`bezahlen`, mit der
  Abschrift des Knotens selbst und Aufnahme nach Vorgabe); Gegenprobe ohne
  das Nachziehen: rot.
- Der Rechenweg zur Ortsleitung nennt jetzt, wo er endet
  (`myl-node: Rechenweg in Epoche …: <Grund>`): Ankündigung, Gegenstelle,
  Pipeline-Stand, Kanal, Form, Leitung oder die Ablehnung des Shards. Die
  Tür meldet dem Klienten weiter nur 502.
- 📌 **Fund 650: Die Tür gab nach 45 s auf, während der Pod richtig
  rechnete.** Gemessen im Lauf über Docker (50 bis 200 ms je Richtung,
  1 bis 5 % Verlust): 0,5 bis 2,7 s je Runde zu einem Mitglied, rund 4 s je
  Token bei vier Positionen, 9 s Schlüsselaufbau. Die Frist der Ortsleitung
  (`FRIST`, 45 s) gilt dem Weg über das Netz und seiner Leerlauffrist; an
  der Tür wartet ein Klient auf derselben Maschine 600 s. Aufträge von der
  Tür bekommen jetzt `TUERFRIST` (540 s), Probe
  `die_tuerfrist_liegt_zwischen_netz_und_klient`. ⚠️ Die Tür bedient eine
  Anfrage nach der anderen; so lange steht sie für alle anderen. Und der
  Prefill geht Token für Token durch alle Positionen; dort liegt der
  grösste Hebel.
- Jede über das Netz weitergereichte Shardanfrage schreibt bei ihrer
  Antwort eine Zeile `shardrelais` (Mitglied, Dauer, Bytes, Fehler): Ein
  Token geht durch jede Position einmal, und hier steht, was eine Runde
  kostet.
- `myl-node` 0.63.0.

### v0.62.0 (2026-10-26): Auszahlungskonto über die Kette, Probeprägung für Testwallets (Fund 643)

- 📌 **Fund 643: `--konto` wurde gelesen und nie benutzt.** Die Hilfe
  versprach „Wohin die Erträge gehen“; im Betrieb trug kein Knoten je ein
  Auszahlungskonto ein, und ohne Eintrag gibt es keinen Anteil. Jetzt meldet
  sich ein Knoten mit `--konto` und `--konsensschluessel` als Miner an (wenn
  nicht schon über die Zusage) und trägt das Konto über die Kette ein.
  Die erste Eintragung unterschreibt der Miner, jede weitere das bisher
  eingetragene Konto: `--kontowechsel <schlüssel>` (neu). Ohne diesen
  Schlüssel bleibt das alte stehen, und die Zeile `auszahlungskonto` nennt
  beide. Test `das_konto_geht_ueber_die_kette_und_wechselt_nur_mit_dem_alten_schluessel`
  (Eintragung, Wechsel ohne Schlüssel bleibt, Wechsel mit Schlüssel);
  Gegenprobe ohne die Pflege: rot.
- ⚑ **Probeprägung** (Festlegung des Projektinhabers): An jedem
  Epochenwechsel bekommt das Auszahlungskonto jedes angemeldeten, in dieser
  Epoche nicht gesperrten Miners den Betrag des Netzes, auf der Probekette
  10 MYL, damit ein Testwallet beim Mining sichtbar wächst. Neben der
  Ausschüttung, nicht in ihr: ohne Burn, ohne Bündel, und fällt sie weg,
  ändert sich an der echten Rechnung nichts. ⛔️ Auf jedem anderen Netz null
  (`Netz::probepraegung`, Probe `nur_die_probekette_praegt_zur_probe`).
  Test `die_probekette_praegt_je_epoche_ins_auszahlungskonto` (eingetragen
  bekommt, gesperrt und ohne Eintrag nicht, das Testnetz prägt nichts);
  Gegenprobe ohne den Aufruf: rot. Die drei Proben der echten Ausschüttung
  ziehen den Probebetrag ab und prüfen den echten Teil wie zuvor.
- Aufnahme und Metriken nennen Guthaben und Eintrag des Auszahlungskontos
  (`myelith_auszahlung_guthaben`, `myelith_auszahlung_eingetragen`).
- ⚑ **Kontoabfrage** `/konto/<64 hex>` am Beobachtungsendpunkt: Höhe,
  Guthaben, Nonce, ob als Miner angemeldet, für wie viele Miner
  Auszahlungskonto, und ob die Adresse damit „bekannt“ ist. Der Dienst
  reicht die Anfrage über einen Kanal an die Schleife des Knotens, die aus
  dem Zustand antwortet; kopiert wird nichts. Der Client fragt damit, ob
  ein Wallet schon Spuren hat. ⚠️ Eine Auskunft, kein Beweis gegen die
  Zustandswurzel. Proben im Endpunkt (unbekannte Adresse 200, kaputte 404)
  und in `tests/auszahlung.rs`.
- ⚑ **Ein Pod über Knoten**: `--podrelais <host:port>` und
  `--podrelaisausweis <datei>` öffnen eine Relaisleitung für einen
  Koordinator auf derselben Maschine. Er fragt nach dem Podbild der Epoche
  (Pods, Mitglieder in Shardreihenfolge, Grenzen aus der Kette) und reicht
  Shardanfragen an Mitglieder; der Knoten schickt sie als
  `Nachforderung::Shard` über das Netz (mit Kennung zur Zuordnung), das
  Mitglied gibt die Bytes unverändert an seinen Shard und die Antwort
  zurück. Ist das Mitglied der Knoten selbst, geht die Anfrage direkt an
  den eigenen Shard. Weitergereicht werden nur die Marken von Rechnen,
  Zuschnitt, Schlüssel, Unterschreiben, Sitzung vergessen, Abdruck, Profil
  und gehaltenen Sitzungen (`SHARDANFRAGEN_ERLAUBT`); Training über fremde
  Knoten nicht. Eigene Plätze (`shard_plaetze`), eine Ablehnung kommt mit
  Grund zurück. Der Knoten rechnet dabei nichts und hängt nicht an
  `myl-pod`. Proben: Leitung nur mit Ausweis (mit Gegenprobe), der ganze
  Weg im TESTCLIENT (`pod_ueber_knoten`).
- ⚑ **Das Bündel in die Kette:** Über die Leitung gibt ein Koordinator ein
  unterschriebenes PoI-Bündel ab (`Relaisfrage::BuendelEinreichen`). Der
  Knoten prüft es wie das Einreichen (`Kette::buendel_pruefen`: Epoche,
  noch kein Bündel des Pods, Pod in der Zuteilung, Aggregat) und gibt es
  der ersten Position, denn nur sie darf einreichen
  (`Nachforderung::Buendel`); die prüft erneut, ob sie Koordinator ist, und
  reicht mit ihrem Konsensschlüssel ein. Ein gefälschtes Bündel kommt so
  gar nicht erst in die Kette.
- 📌 **Fund 645: Ein Bündel mussten auch die Reservemitglieder
  unterschreiben.** Prüfung beim Einreichen und Zuschreibung am
  Epochenwechsel nahmen `pod.mitglieder()`, also auch die Reserve; die hat
  keinen Shard, sieht die Arbeit nie und kann nicht nachrechnen, was sie
  unterschriebe. Ein echter Pod mit Reserve bekam so nie ein Bündel durch.
  Jetzt unterschreiben die Positionen (`unterzeichner_des_buendels`), an
  beiden Stellen dieselbe Menge. Gegenprobe mit der alten Menge: die Probe
  der bezeugten Arbeit rot. ⚠️ Trainingssegmente prüfen weiter gegen alle
  Mitglieder; dort ist zu klären, wer rechnet.
- Belegt im TESTCLIENT (`pod_ueber_knoten`): Bündel über den Torknoten an
  die erste Position eingereicht, mit einem Burn derselben Epoche wachsen
  die Konten der Positionen am Epochenwechsel um die Probeprägung und ihren
  Anteil an der Ausschüttung (der Kopf am meisten), die der Reserve nur um
  die Probeprägung; ein Bündel mit erhöhtem Anspruch wird am Aggregat
  abgewiesen.
- ⚑ **Ein Wallet bezahlt über die Leitung:** `Relaisfrage::Konto` nennt
  Nonce, Guthaben, Credits, Netzwert und das eigene Konto (den Betreiber
  einer Tür); `Relaisfrage::Transaktion` nimmt eine unterschriebene
  Transaktion, prüft Unterschrift und Netz und verbreitet sie. Eine
  verfälschte kommt nicht ins Netz (Probe im TESTCLIENT, `bezahlen`).
- Mit `--konsensschluessel` nennt der Knoten beim Start seinen Endpunkt
  (`myl-node: Endpunkt …`), den ein Ortsdienst als `--knoten` erwartet.
  Das Podbild nennt die Länge einer Epoche (`bloecke_je_epoche`), damit ein
  Koordinator sie nicht ein zweites Mal hinschreibt.
- Schlüsseldateien nehmen neben 32 auch 64 Bytes Ausgangsmaterial, also
  einen Seed nach BIP-39 aus einem Testwallet des Clients; daraus ergibt
  `key_gen` den Hauptschlüssel nach EIP-2333. So liest `--kontowechsel`
  auch diese Wallets. Probe `ein_seed_aus_64_bytes_ist_ein_schluessel`.
- `myl-node` 0.62.0.

### v0.61.0 (2026-10-25): Nachfrage bei Stille, die kürzeste von fünf Zeitproben (Funde 618, 639)

- ⚑ **Ein Knoten, der kein Gossip mehr hört, fragt selbst nach.** Bis
  hierher erfuhr er nur über Gossip, dass er zurücklag. Im Netzlauf hing so
  in rund einem von vier Läufen ein Knoten, meist einer, der nur über mDNS
  eingestiegen war: Der Erzeuger führte ihn unter der Gossip-Schwelle, er
  verpasste den letzten Schub, und weil danach kein Block mehr kam, stand er
  mit lebenden Verbindungen für immer (bei `m07` 1 392 Blöcke zurück).
  Jetzt fordert der Knoten ab der eigenen Höhe an, wenn sie
  `STILLE_NACHFRAGE` (10 s) stand und keine Nachforderung läuft, und fragt
  weiter, solange die Gegenstelle liefert. Eine Behauptung (Fund 634)
  entsteht dabei nicht; die Sperre für leere Antworten (Fund 626) und die
  Drossel (Fund 632) gelten wie sonst. Protokollzeile `stille_nachfrage`.
- Die Aufnahme nennt die schlecht bewerteten Gegenstellen mit Kennung
  (`schlecht_bewertete`). Ein Miner schreibt seine eigene Fristsperre ins
  Protokoll (`fristsperre`, einmal je Epoche): Von außen war nur zu sehen,
  dass gemeldet wurde, nicht, dass die Kette sperrte.
- Test `ohne_gossip_fragt_ein_knoten_bei_stille_selbst_nach`: Der Erzeuger
  baut 700 Blöcke, bevor der zweite Knoten kommt, danach keinen mehr.
  Gegenprobe mit abgeschalteter Nachfrage: rot, der zweite Knoten bleibt
  bei null.
- 📌 **Fund 639: Eine einzige Zeitprobe trug jeden Verlust des Netzes als
  Rechenzeit.** Im neuen Podlauf unter `tc netem` (50 bis 200 ms, bis 5 %
  Verlust) wurden zwei ehrliche Miner mit je einer Ebene (Frist 40 und
  80 ms) zwischen 1 und 770 ms gemessen, drei Zeugen lagen darüber, und die
  Kette sperrte sie; im Netzlauf im selben Prozess war das nicht zu sehen.
  Jetzt zählt die kürzeste von `PROBEN_JE_MESSUNG` (5) Proben, wie schon
  der kürzeste Ping: Verlust verlängert eine Probe nur, und unter seine
  echte Rechenzeit kommt auch ein Lügner damit nicht. Test
  `die_kuerzeste_probe_traegt_einen_verlust` mit den Zahlen aus dem Lauf.
- 📌 **Fund 638:** `tests/beendigungssignal.rs` und `tests/beobachtung.rs`
  räumen auch den Ordner des Schlüssels weg. Mit `TMPDIR` auf einen leeren
  Ordner geprüft: Die ganze Kiste hinterlässt nichts.
- Langer Podlauf mit dieser Fassung bestanden: 381 Epochen, kein ehrlicher
  Miner gesperrt, der Lügner ab der ersten Epoche nach seiner Messung ohne
  Shard, 77 Shard- und 55 Minerabstürze überstanden, eine Wurzel.
- `myl-node` 0.61.0.

### v0.60.1 (2026-10-24): `tokio` 1.54.1 wegen RUSTSEC-2026-0386

- Die Sperrdatei hebt `tokio` von 1.53.1 auf 1.54.1: Die sicheren Konstruktoren von `AsyncFd` verletzen die I/O-Sicherheit (RUSTSEC-2026-0386, `unsound`, neu seit dem 2026-10-23), und cargo-deny war damit rot. Der eigene Code nutzt `AsyncFd` nicht; geändert hat sich nur die Sperrdatei, der Vorrat trägt die neue Fassung. `myl-node` 0.60.1.

### v0.60.0 (2026-10-24): Wiederanlauf ab dem eigenen Abzug, schnelleres Nachladen, Fristen ab der Spitze, die Frist der Kopien, Drossel, Blockgrenze, gehörte Höhe, Neulinge und Empfängerbeweis (Funde 628 bis 635, J1)

Der volle Archivlauf bestand, aber zwei ehrliche Kopien verloren ihren Platz,
und Splitter meldeten Lücken in den eigenen Nummern, die keine waren. Alle
drei Ursachen wuchsen mit der Geschichte oder mit dem Rückstand, nicht mit
dem Fehlverhalten eines Knotens.

- ⚑ **Fund 629: Der Wiederanlauf setzt beim jüngsten eigenen Abzug an.**
  Bis hierher rechnete jeder Start die ganze Kettendatei ab der Basis nach,
  bei einer Kopie ab Genesis: 166 s für 349 646 Blöcke im Archivlauf. Der
  Knoten war so lange fort, holte danach weitere 40 s auf, und seine Belege
  zweier Epochen entstanden erst beim Nachverarbeiten, als die Epochen
  vorbei waren; er wurde ersetzt. Jetzt werden die Blöcke bis zum jüngsten
  Abzug nur auf Anschluss, Höhe und Epoche geprüft (`Kette::vorspulen`),
  der Abzug setzt den Zustand ein (`Kette::abzug_einsetzen`: sein Block muss
  der vorgespulte letzte sein, und lebt die Kette ab Genesis, muss der
  Historienbaum aus der Datei die Historie des Abzugs treffen), und erst die
  Blöcke danach gehen durch `uebernimm`. Scheitert der Einsatz (fremder
  Block, Datei endet davor, Anschluss bricht), wird ab der Basis
  nachgerechnet wie bisher. `kette_geladen` nennt dazu `ab_abzug`,
  `vorgespult` und gegebenenfalls `abzug_verworfen`.
  ⚑ **Was nicht mehr nachgerechnet wird**, sind die Übergänge bis zum
  Abzug: Der Knoten hat diese Blöcke selbst angewandt, bevor er sie schrieb,
  und den Abzug danach selbst abgelegt. Eine Einfuhr nach einem Totalausfall
  bringt keine Abzüge mit und wird weiter ab Genesis nachgerechnet.
- ⚑ **Fund 630: Das Nachladen der Geschichte holt acht Lieferungen
  zugleich**, zwei je Gegenstelle (`ARCHIV_ZUGLEICH`,
  `ARCHIV_JE_GEGENSTELLE`). Es teilte sich bis hierher die zwei Plätze der
  Hintergrundprüfung; bei 50 bis 200 ms Laufzeit je Seite und bis 5 %
  Verlust kam je Gegenstelle alle 3,6 s eine Lieferung zu 512 Blöcken,
  rund 226 Blöcke je Sekunde, und eine neue Kopie brauchte 509 s für
  115 200 Blöcke. Ihre Frist von acht Epochen plus zwei verfehlten sind im
  Testtakt von 25 ms rund 400 s; sie wurde ersetzt. Eine Lieferung wird der
  Anfrage mit derselben Anfangshöhe zugeordnet. Zwei je Gegenstelle bleiben
  in der Herleitung der Ströme je Verbindung (`myl-net`, sieben legitime),
  denn eine Gegenstelle, bei der eine Nachforderung oder die
  Hintergrundprüfung läuft, bekommt keine.
- ⚑ **Fund 628: Fristen eigener Transaktionen zählen ab der gehörten
  Spitze**, nicht ab der eigenen Höhe (`frist_bezug`, `netz_luecke`). Folger
  lagen bei 25 ms je Block meist 40 bis 220 Höhen hinter dem Erzeuger; ihre
  Transaktion stand längst im Block, und nach 64 eigenen Höhen meldeten sie
  eine Lücke, 25 Mal bei einem einzigen Splitter, und wiederholten die
  Pflicht mit einer neuen Nummer. Die Spitze zählt höchstens 1024 Höhen über
  der eigenen (`NETZ_SPITZE_HOECHSTENS`), denn sie kommt auch aus
  abgelehnten Blöcken: Eine erfundene verzögert die Heilung einer echten
  Lücke, verhindert sie nicht. Dasselbe gilt für die Wiederholfrist
  (`schon_gesendet`).
- ⚑ **Die Frist einer neuen Kopie ist eine knappe halbe Periode**
  (`myl-ledger` 0.26.0, 31 statt 8 Epochen). Der Knoten prüft beim
  Übersetzen, dass Frist, zwei verfehlte Epochen und noch einmal Frist in
  seine Periode von 64 Epochen passen (`archiv.rs`); mit 32 bricht der Bau
  ab, das ist geprüft.
- ⛔️ **Fund 633: Ein Block hatte keine Bytegrenze.** Jede Transaktion, die
  ihre Nummer verbrauchte, ging in den nächsten Block; Gossip nimmt Blöcke
  aber nur bis 2 MiB an. Rund achtzig Archivbelege zu je 27 KB von einem
  beliebigen Konto, ohne Gebühr, ergaben einen Block, den kein Folger je
  bekam, und die Kette stand für alle. Jetzt trägt ein Block höchstens
  `BLOCK_TXS_HOECHSTENS_BYTES` (die Hälfte der Gossip-Grenze); was nicht
  passt, wartet auf den nächsten, was allein grösser ist, fällt heraus,
  sonst stünde es für immer vorn. Dazu nimmt der Mempool je Absender
  höchstens `MEMPOOL_JE_ABSENDER` (64) auf, sonst füllte ein Konto alle
  4096 Plätze. Konsens unberührt: Der Erzeuger wählt nur aus, was er
  anwendet.
- ⚑ **Fund 632: Teure Anfragen ohne Drossel.** `Bloecke` (512 Blöcke von
  der Platte), `Archiv` (512 Blöcke und eine Gruppe für den Beweis) und
  `Teil` (für jede andere Gruppe 1024 Blöcke neu codiert) konnte jede
  Gegenstelle beliebig oft stellen, in der Ereignisschleife; eine Flut hielt
  den Konsens an (Klasse von Fund 609). Jetzt `drossel.rs`: je Art ein Eimer
  je Gegenstelle und einer für alle (Blöcke 32/s je Gegenstelle, 128/s
  gesamt; Archiv und Teil 8/s und 32/s), ganzzahlig in Tausendsteln, die
  Tabelle der Gegenstellen gedeckelt auf 1024, volle Eimer machen Platz.
  Darüber gibt es `Nichts`; `gedrosselt` steht in jeder Zustandsaufnahme.
  Dazu hält die Kette acht codierte Gruppen statt einer
  (`TEILGRUPPEN_BEHALTEN`), damit ehrliche Splitter einander nicht die
  Codierung wegnehmen.
- ⚑ **Fund 634: Eine erfundene Höhe hielt den Knoten für immer „nicht
  bereit“.** Die gehörte Höhe war eine Zahl, die nur wuchs, gespeist aus
  jedem abgelehnten Block, auch einem, der an die eigene Spitze anschliesst
  und nur eine falsche Höhe nennt; ein einziger solcher Block genügte, und
  der Knoten fragte dazu ohne Ende nach Blöcken, die es nicht gibt. Jetzt
  `gehoert.rs`: Die Höhe ist die Behauptung der Gegenstelle, die sie nannte;
  sie fällt, wenn diese ab einer behaupteten Höhe nichts liefert (danach
  zählen ihre Behauptungen fünf Minuten nicht), und mit ihrer Trennung.
  Gezählt werden nur noch Blöcke, die vorn nicht anschliessen, denn nur sie
  belegt oder widerlegt die Nachforderung.
- ⚑ **Fund 635: Neulinge ohne Grenze.** Eine Transaktion kostet nichts, und
  die Anmeldung als Miner auch nicht; mit frischen Schlüsseln liessen sich
  Mempool und Zustand ohne Grenze füllen. Jetzt kommen Absender ohne
  Guthaben, Einsatz und Anmeldung nur gedrosselt hinein: höchstens 32
  zugleich in den Mempool, höchstens 16 in einen Block. Ein neuer Knoten
  braucht eine Transaktion, die Anmeldung.
- ⚑ **J1: Die Abbuchung legt den Empfängerbeweis bei** (SHARED_TYPES
  0.49.0). Der Kontrakt trägt nur noch die Wurzel seiner Empfängerliste; der
  Knoten nimmt den Beweis für seine eigene Adresse aus der Vollmacht, die der
  Inhaber ausgestellt hat. Fehlt er, weist die Kette die Abbuchung ab, wie
  bisher bei einem Empfänger, der nicht auf der Liste steht.
- **Offen, mit Grund:** Ganz schliessen Fund 635 erst Gebühren (Richtung vom
  Projektinhaber festgelegt, ausgearbeitet in den offenen Entscheidungen).
- **Belege:** fünf neue Tests, je mit Gegenprobe:
  `wer_zurueckliegt_meldet_keine_falsche_luecke`,
  `eine_echte_luecke_wird_gemeldet` und
  `eine_erfundene_spitze_haelt_die_heilung_nicht_auf` (rot, wenn der Bezug
  die eigene Höhe ist, und rot ohne den Deckel);
  `der_wiederanlauf_setzt_beim_juengsten_abzug_an` (3700 Blöcke, Abzug bei
  3600, 100 übernommen, dieselbe Wurzel wie beim vollständigen Nachrechnen)
  und `ein_fremder_abzug_wird_verworfen` (rot ohne die Prüfung des Blocks
  und rot ohne die Prüfung des Dateiendes). Zu Fund 633
  `ein_block_bleibt_unter_seiner_bytegrenze`,
  `eine_uebergrosse_transaktion_haelt_den_block_nicht_auf`,
  `ein_absender_fuellt_den_mempool_nicht` (je rot ohne ihre Zeile); zu
  Fund 632 fünf Tests in `drossel.rs` (rot ohne den eigenen Eimer, ohne den
  für alle, mit zusammengelegten Arten und ohne das Aufräumen; der Test fürs
  Aufräumen kam dazu, weil die erste Gegenprobe dort nicht biss). Der Test
  zur Mempool-Grenze verteilt sich jetzt auf 64 Absender mit Guthaben. Zu
  Fund 634 vier Tests in `gehoert.rs` (je rot ohne Widerlegen, ohne Sperre,
  ohne Verfall bei Trennung, und wenn jedes Nichts widerlegte); zu Fund 635
  `neulinge_kommen_nur_gedrosselt_hinein` (rot ohne die Grenze im Mempool und
  ohne die im Block).
- **Gemessen auf echten Ketten:** Die Kettendatei von k11 aus dem vollen
  Archivlauf (367 363 Blöcke, Abzug bei 367 200) lädt in 1,3 s, 163 Blöcke
  nachgerechnet, auf die Endwurzel des Laufs `1bd4d53b08cab1ec`; vorher
  166 s. Die des kurzen Laufs (3797 Blöcke) mit Abzug in 36 ms, ohne die
  Abzüge vollständig in 258 ms, beide auf dieselbe Wurzel. Der kurze
  Archivlauf mit 0.60.0 bestand.
- **Im vollen Archivlauf** (drei Grenzen, Störer, zehn Abstürze): jeder
  Wiederanlauf ab dem eigenen Abzug, aufgeholt in 3,6 bis 15,5 s statt 18
  bis 208 s; keine ehrliche Kopie ersetzt; elf Knoten einig. Die
  Schlussphase war rot an einem Fehler des Laufskripts (TESTCLIENT 0.50.0,
  Fund 631), nicht des Knotens.

### v0.59.0 (2026-10-24): Mempool und eigene Nummern ohne Lücke (Fund 627)

Gefunden im vollen Archivlauf (zwölf ehrliche Knoten, sechs Sybil, Störer).
Nach der ersten Langzeitgrenze fielen die übernehmenden Knoten nach und nach
hinter den Erzeuger zurück; bei Höhe 175 138 des Erzeugers standen sie
zwischen 156 163 und 164 073, und der Lauf brach beim Aufholen nach einem
Absturz ab. Zugleich verloren ehrliche Archivkopien ihren Platz: 16 von 18
Minern standen am Ende unter `ersetzt`, die Kopien schrumpften von sieben auf
zwei. Eine Ursache mit drei Folgen:

- 📌 **Eine überholte Transaktion sperrte ihren Absender für immer.** Eine
  Kopie reicht Beleg (bis zu 27 KB) und Teilwurzel (wenige Bytes) im selben
  Augenblick ein, mit den Nummern n und n+1. Die kleine kommt beim Erzeuger
  zuerst an. Der Erzeuger legte den ganzen Mempool in den Block, n+1
  scheiterte dort an der Nummer und war verloren. Der Absender zählte weiter
  (`netz_nonce`), also galt keine seiner späteren Transaktionen mehr. Belegt
  im Protokoll von k6: der Beleg der Epoche 65 alle zwei Sekunden neu, die
  ganze Epoche lang, nie im Zustand.
- 📌 **Die Wiederholungen füllten die Mempools der übrigen Knoten.**
  `schon_gesendet` wartete acht Höhen, bei 25 ms je Block also nicht einmal
  bis zur nächsten Aufnahme. Ein Knoten, der keine Blöcke baut, nahm jede
  Transaktion auf und strich je Block per Bytevergleich, was der Block
  enthielt; eine, die nach ihrem Block ankam, blieb für immer liegen. Das
  Leck gab es schon vor dem Archiv, rund 50 je Minute; mit den Belegen lagen
  über 5000 im Mempool, und jeder Block serialisierte sie alle. Daran fielen
  die Knoten zurück.
- ⚑ **Erzeuger (`baue_block`):** In den Block kommt nur, was seine Nummer
  verbraucht hat (`anwenden` meldet das je Transaktion). Was an Unterschrift
  oder Nummer scheitert, hat den Zustand nicht angefasst, die Wurzel ist mit
  und ohne es dieselbe; der Konsens ändert sich nicht. Eine Transaktion mit
  späterer Nummer wartet im Mempool auf ihre Vorgängerin.
- ⚑ **Mempool:** `aufnehmen` lehnt ab, was unter der Nummer im Zustand liegt
  (sie wächst nur, also gilt so etwas nie mehr), und nimmt höchstens
  `MEMPOOL_HOECHSTENS` = 4096 auf. Nach jedem Block, gebaut oder übernommen,
  streicht `mempool_bereinigen` Verbrauchtes und alles, was länger als
  `WARTEN_HOECHSTENS_HOEHEN` = 64 Höhen wartet. Das ersetzt
  `streiche_verarbeitete` und seinen Bytevergleich.
- ⚑ **Absender (`knoten.rs`):** Steht die eigene Nummer im Zustand 64 Höhen
  still, während eigene Transaktionen ausstehen, zählt der Knoten ab der
  Nummer im Zustand neu (`netz_luecke_pruefen`, Zeile `netz_luecke` im
  Protokoll). Solange etwas aussteht, wartet ein neuer Versuch derselben Art
  64 statt 8 Höhen.
- 📌 **Ein Test hielt die alte Regel fest:**
  `eine_doppelt_eingereichte_transaktion_verschwindet_nur_einmal` verlangte,
  dass die zweite Kopie derselben Transaktion nach dem Block weiter wartet.
  Sie trägt dieselbe Nummer und hätte nie mehr gegolten; der Test heisst
  jetzt `…_faellt_mit_dem_block_ganz_heraus`.
- **Tests:** vier neue in `kette.rs` (überholende Transaktion wartet, der
  Block trägt nur Verbrauchtes und der Folger rechnet gleich, Mempool eines
  Folgers bleibt klein, Obergrenze). **Gegenprobe:** mit abgeschaltetem
  Filter im Block, ohne Nummernprüfung bei der Aufnahme und ohne Streichen
  nach Nummer werden die ersten drei rot. 361 Tests grün, Clippy mit
  `-D warnings` ohne Befund.

### v0.58.0 (2026-10-24): Archivknoten mit Beweis, Splittern und kalter Ausfuhr (Stufen A2 bis A9, Fund 626)

Festlegung des Projektinhabers vom 2026-10-23: Die Archivknoten sollen
„absolut bulletproof gegen Angriffe und Totalausfall“ sein, alle fünf
Schichten, Redundanz nach kritischer Prüfung. Gewählt: sieben über die Zonen
verteilte volle Kopien und Reed-Solomon-Splitter (32 aus 64) je Periode. Die
Regeln stehen im Konsens (SHARED_TYPES 0.48.0, CONSENSUS 0.51.0); hier, was
der Knoten damit tut.

- ⚑ **Historienwurzel im Zustand (A2):** `anwenden` hängt je Block den Hash
  des Vorgängers an (`LedgerState.historie`); Erzeuger und Übernehmer gehen
  denselben Weg. Neue Startwerte mit `-H1`, denn die Zustandswurzel ab
  Genesis ist eine andere. 📌 **Dabei gefunden:** Die Probe
  `eine_gefaelschte_unterschrift_bewegt_nichts` verglich die Wurzel vor und
  nach einem Block und setzte voraus, dass ein leerer Block den Zustand nicht
  bewegt; seit der Historie tut er das. Sie vergleicht jetzt mit einem
  Zwilling, der einen leeren Block baut.
- ⚑ **Die Rolle kommt aus dem Zustand (A3, A6):** `archiv.rs` rechnet nicht
  mehr selbst, sondern liest Kopie, Halter, Splitter oder „jeder behält“ aus
  `zustand.archiv`. Verdichtet wird nur, wer laut Zustand nicht hält. Bis
  zur ersten bestätigten Übergabe hält jeder.
- ⚑ **Nachladen mit Beweisen (A4, `archivabruf.rs`):** Eine Kopie mit Basis
  holt die Blöcke davor über `Nachforderung::Archiv { ab, bis, anzahl }`;
  jede Lieferung kommt mit einem MMR-Beweis für ihren letzten Block gegen
  die Historie der eigenen Basis, rückwärts legt jeder bewiesene Block seinen
  Vorgänger fest. Jede Lieferung wird für sich geprüft, Müll fällt bei der
  ersten auf, die Gegenstelle wird gesperrt; gefragt werden Halter und
  Kopien zuerst. Liefern kann jede Kette, die ab Genesis lebt: Sie führt
  einen Historienbaum mit (`Kette::archivlieferung`), nach dem Einfügen einer
  Geschichte wird er aus der Datei neu gebaut und gegen den Zustand
  geprüft. Das Nachladen beginnt an jeder Epochengrenze, sobald es nötig
  ist, nicht erst an der nächsten Langzeitgrenze: Eine Kopie, die mitten in
  der Periode nachrückt, wäre sonst wieder ersetzt, bevor sie anfängt.
- ⚑ **Belege (A5):** Eine Kopie belegt je Epoche selbst
  (`Anweisung::ArchivBelegen`, `Kette::archivbeleg`): die Blöcke ihrer
  Stichproben als Bytes und je ein Beweis gegen die Historienwurzel der
  Grenze. Ziehung, Abschluss je Epoche und Anweisung laufen in `anwenden`.
- ⚑ **Splitter (A7):** Kopien nennen die Teilwurzel (`ArchivTeilwurzel`),
  aus den Gruppenwurzeln aller fertigen Gruppen der Periode; Splitter holen
  ihren Teil jeder Gruppe (`Nachforderung::Teil`, `Kette::teilstueck`,
  codiert auf Anfrage aus 1024 Blöcken), prüfen ihn gegen die Teilwurzel,
  legen ihn ab (`teilablage.rs`, `<kette>.teile/`) und belegen je Epoche einen
  gezogenen (`ArchivTeilBelegen`). Teile früherer Abschnitte bleiben liegen.
- ⚑ **Kalte Ausfuhr und Einfuhr (A8, `archivausfuhr.rs`):** je Periode eine
  Datei und ein Verzeichnis mit Summen. `--archiv-ausfuhr <ordner>` schreibt
  jede fertige Periode, solange der Knoten die Kette ab Genesis hat;
  `myl-node archiv-ausfuhr <kette> <ordner>` und `myl-node archiv-einfuhr
  <ordner> <kette>` arbeiten am angehaltenen Knoten. Die Einfuhr prüft
  Summen, Höhen, Verkettung ab dem Startwert und die Anker des Netzes; in
  eine leere Kette, die der Start dann ab Genesis nachrechnet, oder vor eine
  verdichtete, geprüft gegen die Historie ihrer Basis.
- ⚑ **Stand je Epoche im Protokoll:** `archiv_stand` mit Rolle, Basis,
  Ziehung, Kopien, Vollständigen, Splittern, Haltern, Ersetzten und
  Teilwurzeln; dazu `archiv_beleg`, `archiv_teilwurzel`, `archiv_teilbeleg`,
  `archiv_teile_holen`/`_vollstaendig`, `archiv_geliefert`,
  `archiv_abgelehnt`, `archiv_ausfuhr`.
- ⚑ **Fund 626, Nachholen hing an einer Gegenstelle ohne Blöcke:** Eine
  Gegenstelle, die selbst zurücklag, antwortete sofort „nichts“, war damit
  als erste wieder frei und bekam jedes Mal den vordersten Bereich; die
  einzige, die ihn hatte, war mit späteren beschäftigt, die der volle
  Vorausspeicher verwarf. Gefunden im Archivlauf: Nach einem Totalausfall
  hatte nur ein Knoten die Kette, und zwei Einsteiger aus dem Abzug standen
  240 Runden lang auf derselben Höhe. Jetzt wird eine solche Gegenstelle für
  Bereiche ab dieser Höhe 30 s lang nicht gefragt (`LEER_SPERRE`). Gegenprobe:
  derselbe Lauf war vorher rot und ist jetzt grün.
- **Proben:** `tests/verdichtung.rs` belegt wie echte Kopien (jede Epoche,
  Schlüssel der Probekonten) und prüft dazu: eine Kopie lädt mit Beweisen
  nach und liefert danach selbst; Splitter holen, legen ab und belegen, aus
  beliebigen 32 der 64 Teile jeder Gruppe kommt die Geschichte mit derselben
  Historie zurück; eine kalte Ausfuhr kommt vor die verdichtete Kette, eine
  zu kurze wird abgewiesen. Dazu `archivabruf`, `archivausfuhr`,
  `teilablage` mit eigenen Proben. Gegenproben für jede Prüfung, alle rot.
  ⚠️ Die Proben mit Belegen brauchen je rund 100 s: Jeder Beweis liest die
  1024 Blöcke seiner Gruppe und hasht sie neu. Vorgemerkt: die Bytes aus der
  Datei hashen, ohne zu zerlegen und neu zu serialisieren.

### v0.57.0 (2026-10-23): Begrenzter Platz und Arbeitsspeicher, Verdichtung, ausgeloste Archivknoten (Funde 624, 625)

Aus dem ersten Dauerlauf (TESTCLIENT 0.48.0): Ein Knoten verlor Platz und
Arbeitsspeicher ohne Grenze. Festlegungen des Projektinhabers vom selben Tag:
den Arbeitsspeicher frei halten, so wenig Dateien wie möglich und so viele
wie nötig, ein Budget von „ein paar GB“, keine festen Archivknoten, aber
eine Handvoll ausgeloster, rotierender, damit auch ein Totalausfall aller
Knoten die Geschichte nicht kostet.

- ⚑ **Fund 625, Arbeitsspeicher:** Der Kettenspeicher führte zwei Verweise
  über jeden Block (`orte`, `nach_hoehe`), gemessen rund 45 Byte je Block
  (der Kommentar sagte acht), bei 1 s Blockzeit 1,4 GB im Jahr. Gefunden durch
  Messung von zwei Knoten über die Rückschleife mit und ohne Testverkehr: Der
  Testverkehr war unschuldig, nach dem Einschwingen wuchsen beide gleich um
  rund 45 Byte je Block. Jetzt ein **dünner Verweis**, eine Stütze je 1024
  Sätze (`STUETZABSTAND`); die Nachlieferung springt zur Stütze und liest
  vorwärts (`bloecke_ab`, Arbeit begrenzt durch Stützabstand und Spanne), der
  Neustart liest die Datei der Reihe nach. Probe: 5 000 Blöcke halten 5
  Stützen, jede Höhe wird gefunden.
- ⚑ **Fund 624, Betriebsprotokoll:** wuchs ohne Grenze (rund 740 Byte je
  Block, jede Gossip-Nachricht eine Zeile, je Start eine neue Datei, nie
  geräumt), bei geplanter Blockzeit 12 bis 23 GB im Jahr. Jetzt Rotation
  (`DATEI_HOECHSTENS` 16 MiB) und ein Deckel über alle Dateien des Knotens,
  auch früherer Starts (`--protokoll-mb`, Vorgabe 128); die älteste fällt
  zuerst. Eine neue Datei beginnt mit `fortsetzung` und dem Namen der
  vorigen, die Folge läuft weiter. 📌 **Dabei gefunden:** Die Probe war in der
  vollen Sammlung rot. Rotierte das Protokoll schneller als eine Millisekunde,
  bekam die neue Datei den Namen einer eben geräumten und wurde als Nächstes
  geräumt; jetzt liegt jeder neue Name streng über allen alten.
- ⚑ **Verdichtung nach Budget** (`--kette-mb`, Vorgabe 2048): An einer
  Langzeitgrenze, wenn die Kettendatei über dem Budget liegt, wird ein
  Langzeitabzug zur Basis, und die Datei behält nur die Blöcke danach. Gewählt
  wird der älteste, nach dem höchstens das halbe Budget liegt, **aber nie
  weniger als ab dem vorletzten Langzeitabzug**. Absturzfest in drei
  Schritten (neue Datei auf die Platte, Basis setzen, umbenennen); eine
  liegengebliebene `.neu` verwirft das Öffnen. Die eigene Basis gilt als
  bestätigt; Langzeitabzüge vor der Basis fallen weg. Ein Neustart rechnet ab
  der Basis nach statt ab Genesis.
- ⚑ **Archivknoten** (`src/archiv.rs`): je Periode (64 Epochen) die fünf
  registrierten Miner mit den kleinsten Losen
  `sha256("myl-archiv" ‖ Epochensaat ‖ Kennung)`, für jeden nachrechenbar.
  Wer in der laufenden oder vorigen Periode gezogen ist, verdichtet nicht;
  ohne registrierte Miner verdichtet niemand. Ein gezogener Knoten mit Basis
  holt die Blöcke ab Genesis über die Hintergrundprüfung, die sie dabei prüft
  und in `<kette>.archiv` aufbewahrt, und setzt sie danach vor seine Kette
  (`vorne_einfuegen`, erst umbenennen, dann Basis entfernen). Protokoll:
  `archiv`, `archiv_nachladen`, `archiv_vollstaendig`, `archiv_fehler`,
  `kette_verdichtet`. 📌 Entworfen war „jeder mit Wahrscheinlichkeit 5/N“;
  die Probe zeigte, dass dann etwa jede 150. Periode leer bliebe. Die fünf
  kleinsten Lose ergeben genau fünf.
- **Anker aus dem Quelltext** (`Netz::ist_anker`): Eine Basis genau dort
  braucht keine Hintergrundprüfung; sie verdient dasselbe Vertrauen wie
  Genesis.
- **Proben:** `tests/verdichtung.rs` an echten Langzeitgrenzen (345 600
  Blöcke in rund 3 s): ein nicht gezogener Knoten verdichtet an der zweiten
  und dritten Grenze und läuft aus der verdichteten Datei mit derselben
  Wurzel wieder an; ohne Miner verdichtet niemand; ein gezogener nicht; die
  Geschichte kommt zurück und ein Neustart ab Genesis trifft dieselbe Wurzel.
  Dazu Speicher (Verdichten, halbe Verdichtung), Protokoll (Deckel, frühere
  Starts, Namen), Auslosung (genau fünf in jeder von 200 Perioden, Reihenfolge
  egal). **Gegenproben**, je Behebung einzeln herausgenommen, alle rot:
  Rotation, steigende Namen, Stützabstand, Verdichtung, Archiv-Ausnahme, und
  in TESTCLIENT das Verbinden der Fortsetzungen.
- ⚠️ **Noch nicht im Netz belegt:** das Nachladen eines neu gezogenen
  Archivknotens über Gegenstellen. Die Bausteine sind geprüft
  (Hintergrundprüfung, Einfügen), der Weg über das Netz braucht einen Lauf
  mit registrierten Minern über mehrere Perioden.

### v0.56.1 (2026-10-23): Die Stakes der Stimmsatzdatei müssen zusammen in `u64` passen (Fund 619)

- ⚑ **Fund 619:** `Stimmsatzdatei::gesamtstake` rechnete die Summe in
  `u128` und schnitt sie mit `as u64` still ab. Jeder einzelne Stake
  passte beim Lesen, die Summe nicht zwingend. Zwölf Validatoren zu je
  `2^61` ergaben `1,5 · 2^64`, abgeschnitten `2^63`; jeder einzelne lag
  unter einem Drittel davon, also kam die Datei durch. Das `VotingSet`
  dazu sättigt sein Gesamtgewicht bei `u64::MAX`, und das Quorum lag bei
  zwei Dritteln davon statt der echten Summe: **weniger als zwei Drittel
  des wirklichen Gewichts hätten genügt.** Jetzt prüft `pruefe` die Summe
  vor der Drittelschranke und weist mit `GesamtstakeZuGross` ab;
  `gesamtstake` sättigt nur noch, statt umzulaufen.
- Test `eine_stakesumme_ueber_u64_wird_abgewiesen`, mit der Gegenrichtung
  (dieselbe Verteilung geviertelt geht durch, Gesamtgewicht stimmt).
  **Gegenprobe:** Prüfung abgeschaltet, der Test wird rot und zeigt die
  angenommene Datei.
- Hervorgegangen aus einem offenen Punkt des Audits („Genesis verteilt
  höchstens `u64::MAX`“). Der Ledger selbst braucht keine Zusicherung:
  `genesis_verteilung` nimmt die Gesamtmenge als `u64` und verteilt sie
  exakt, und `LedgerState::genesis` legt keine Konten an.

### v0.56.0 (2026-10-23): Sicherheitsaudit: Arbeit, die eine Anfrage überdauert, der Validatorschlüssel und das Nachholen (Funde 607, 609, 611, 612)

Aus dem Sicherheitsaudit vom 2026-10-23.

- ⚑ **Fund 609**, drei Wege, auf denen eine fremde Gegenstelle Arbeit
  auslöste, die ihre Anfrage überdauerte:
  1. **Zeitprobe:** jeder Gegenstelle beantwortet, je Probe ein Faden bis
     zu 120 s. Die Tür des Shards bedient nacheinander; eine Flut stand vor
     jedem echten Auftrag, der Miner verpasste seine Fristen, und **die
     ehrlichen Messenden unterschrieben echte Fristzeugnisse gegen ihn**.
     Jetzt nur für Mitglieder des eigenen Pods laut Kette
     (`frist::misst_mich`, `frist::messende`), eine zugleich.
  2. **Inferenzaufträge:** je Auftrag eine Aufgabe bis zur Frist des
     Ortsanschlusses (45 s), unbegrenzt viele, je bis zu 4 MiB. Jetzt
     höchstens `INFERENZ_IN_ARBEIT_HOECHSTENS` = 4, jeder weitere sofort
     abgelehnt; `Knoten::inferenzstand` zeigt bearbeitet und abgelehnt.
  3. **Zustandsabzug:** Jedes Stück einer anderen Höhe als der zuletzt
     gelesenen las die ganze Datei (bis 1 GiB), bildete ihre Summe und
     dekodierte den Zustand, in der Ereignisschleife; abwechselnd zwei
     Höhen angefragt hielt den Konsens an. Jetzt `Ablage::stueck_lesen`:
     Kopf, Block und genau das Stück, ungeprüft, denn der Abholer prüft
     gegen seinen Anker. Der Zwischenspeicher `abzug_zwischen` entfällt.
  Die Plätze für 1 und 2 sind ein `Platz`, der beim Freigeben zurückgeht,
  auch nach einer Panik.
  **Gegenproben:** `misst_mich`, das jedem antwortet, fällt am Fremden; ohne
  Grenze lehnt Alpha in 15 s keinen von zehn Aufträgen ab, über zwei echte
  Knoten mit schweigendem Shard (`eine_flut_von_inferenzauftraegen_...`);
  ein `Platz` ohne Rückgabe fällt in beiden Tests; der alte Leseweg liefert
  das erste Stück nicht, sobald ein Byte im letzten kippt.
- **Fund 611:** Der Knoten zieht je Start des Shards einen Ausweis für
  dessen Tür, legt ihn mit `0600` als `shardausweis` neben die Netzlast,
  gibt ihn mit `--ausweis` und räumt ihn mit dem Shard weg;
  `Shardfuehrung::tuer` liefert Adresse und Ausweis (statt `adresse`).
- **Fund 612:** Beim Nachholen von Modelldateien galt die Grösse, die die
  liefernde Gegenstelle mit jedem Stück neu ansagte, geprüft wurde erst am
  Ende; eine böswillige Quelle füllte die Platte. Jetzt gilt die Ansage des
  ersten Stücks, höchstens `MAX_DATEI_BYTES` = 8 GiB; eine masslose oder
  wechselnde Ansage ist eine falsche Lieferung. **Gegenprobe:** Ohne die
  Regel geht „ein Terabyte angesagt“ als `Weiter` durch.
- **Fund 607:** Der Validatorschlüssel wurde mit `fs::write` angelegt und
  danach eingeschränkt; jetzt über `myl_types::geheimdatei`.
- **Fund 599:** `ctutils` 0.4.5, `chacha20` 0.10.2 in der Sperrdatei.
- Nebenbei: drei Startmeldungen trugen eine Lücke aus rund zwanzig
  Leerzeichen (ein verlorenes `\` am Zeilenende).
- Belege: Clippy (`-D warnings`) und alle Tests grün (267 in der
  Bibliothek, dazu die Testdateien).

### v0.55.1 (2026-10-23): libp2p 0.57; Sicherheitsmeldungen in `hickory-proto`

- Die direkte Abhängigkeit `libp2p` auf 0.57 (nur `tokio`), passend zu
  `myl-net` 0.20.0; Sperrdatei nachgezogen. Anlass sind RUSTSEC-2026-0118
  und -0119 in `hickory-proto` 0.25.2 über `libp2p-mdns` 0.48; mit 0.57
  liegt `hickory-proto` 0.26.3 im Baum. Kein Code geändert.
- **Belege:** Clippy (`-D warnings`) und 327 Tests offline gegen den Vorrat
  grün; der Lauf mit getrennten Prozessen unter `tc netem` (`--kurz`)
  bestanden, Zahlen im Changelog von NETWORKING (0.20.0).

### v0.55.0 (2026-10-22): Der Zustandsabzug: Neulinge beginnen an einer Epochengrenze; Nachholen von mehreren Quellen

⚑ **Festlegung des Projektinhabers vom 2026-10-22**, nach einer Recherche im
Quelltext von vier Systemen: Anker im Quelltext des Netzes **und** vom
Betreiber, Prüfung im Ganzen gegen die Wurzel, Hintergrundprüfung als
Vorgabe an, mit Halt bei Abweichung.

- `abzug.rs` (neu): Ein Abzug ist der Block bei einer Epochengrenze und die
  Borsh-Form des Zustands danach. Mehr braucht die Anwendung der folgenden
  Blöcke nicht. Geglaubt wird nur ein **Anker** (Höhe und Blockhash), nie
  eine Gegenstelle: Der Block muss genau diesen Hash haben, die Bytes genau
  die Wurzel in seinem Kopf, und gelesen wird nur ein Zustand in
  kanonischer Form. `Zusammensetzen` nimmt Stücke nur in Folge, hält den
  Block beim ersten gegen den Anker und deckelt die angekündigte Größe
  (1 GiB), bevor Speicher belegt wird.
- **Ablage** neben der Kettendatei (`kette.dat.abzuege/`): An jeder
  Epochengrenze legt ein Knoten einen Abzug ab, beim Bauen wie beim
  Übernehmen. Er behält die zwei jüngsten, jeden 64. auf Dauer (Anker im
  Quelltext dürfen nur auf solche zeigen, eine Probe hält das fest) und
  seine **Basis**. Geschrieben über eine Zwischendatei, mit SHA-256 über die
  ganze Datei.
- **Holen und Liefern** über den Anfragekanal (`Nachforderung::Abzug`,
  `Nachlieferung::Abzug`, angehängt): Stücke bis 1 MiB, so viel weniger,
  dass Block und Rahmen in eine Antwort passen. Eine Gegenstelle, die falsch
  oder nichts liefert, wird für den Abzug gesperrt; sind alle gesperrt,
  beginnt es nach einer Minute neu. Solange ein Abzug geholt wird, holt der
  Knoten nicht von Genesis nach.
- **Start:** Ein Knoten ohne eigene Kette mit Anker (`--abzug
  <hoehe>:<hash>`, sonst `Netz::abzuege`, heute in beiden Netzen leer) holt
  den Abzug, setzt die Kette darauf (`Kette::auf_abzug_setzen`) und legt
  ihn als Basis ab; die Kettendatei hält danach nur die Blöcke nach H. Ein
  Neustart beginnt bei der Basis und spielt die Datei nach.
- **Hintergrundprüfung** (Vorgabe an, `--ohne-hintergrundpruefung`): Eine
  zweite Kette ab Genesis holt die Blöcke bis H und rechnet nach. Treffen
  Hash und Wurzel bei H, ist die Basis bestätigt (`abzug_bestaetigt`, auch
  auf der Platte); treffen sie nicht, **hält der Knoten an**
  (`abzug_widerlegt`, Rückgabewert 3): Weitermachen hieße, auf einem fremden
  Zustand zu rechnen und ihn anderen zu liefern.
- Das Protokoll meldet jeden eigenen Abzug mit vollem Anker
  (`abzug_angelegt`, `anker: "<hoehe>:<hash>"`); aus dieser Zeile entsteht
  ein Anker für andere.
- 📌 **Nachholen von bis zu vier Gegenstellen zugleich** (`NACHHOLER`), je
  Gegenstelle eine Nachforderung, über aufeinanderfolgende Bereiche zu 512
  Blöcken. Bis dahin lief eine zur Zeit, und über eine Leitung mit 200 ms und
  5 % Verlust dauerte eine Lieferung rund 6 s: Eine einzelne Verbindung
  bricht unter Verlust ein, mehrere addieren sich. Was vor seiner Zeit
  ankommt, nimmt der Vorausspeicher (jetzt 2 048 Blöcke, vier Lieferungen);
  Gegenstellen, die gerade für einen Abzug oder die Hintergrundprüfung
  gefragt sind, bleiben frei, denn die Antworten tragen keine Marke.
  `tests/nachholen.rs`: Delta holt 2 500 Blöcke bei Alpha und Beta zugleich
  nach und endet mit derselben Wurzel (Gegenprobe mit einer Nachforderung
  zur Zeit: rot). Im Lauf mit getrennten Prozessen bei 100 Blöcken je
  Sekunde: ein Neuling holt 8 019 Blöcke in 33 s nach (rund 243 je Sekunde);
  vorher kam er mit rund 75 je Sekunde nie an.
- 📌 **Die Bereiche beginnen beim kleinsten ungedeckten Block**
  (`nachschub::naechster_bereich`). Die erste Fassung plante hinter dem
  höchsten laufenden Bereich; ging die vorderste Lieferung verloren, schloss
  niemand mehr die Lücke davor, und ein Knoten blieb nach einem Absturz bei
  1 217 von 5 926 stehen, während alles Spätere im Vorausspeicher lag.
  Gefunden im Lauf mit getrennten Prozessen, vor jeder Auslieferung; Probe
  `der_naechste_bereich_schliesst_zuerst_die_vorderste_luecke`, Gegenprobe
  mit der alten Regel rot.
- **Die Hintergrundprüfung holt aus zwei Quellen zugleich**
  (`HINTERGRUND_ZUGLEICH`, die Hälfte von `NACHHOLER`, damit das Nachholen der
  eigenen Kette Gegenstellen behält), mit derselben Planung
  (`naechster_bereich`) und einem eigenen Vorausspeicher; je Anfrage eine
  Zeile `hintergrund_angefordert`. Im Lauf mit getrennten Prozessen bei 100
  Blöcken je Sekunde: dieselben 7 200 Blöcke in 55,2 s statt 144,3 s.
- `abzug_nichts` im Protokoll, wenn eine Gegenstelle den Abzug des Ankers
  nicht hat: Ein Anker auf einer gewöhnlichen Grenze ist nach zwei Epochen
  geräumt, und bis dahin zeigte das Protokoll nur wiederholte Anfragen.
- **Belege:** fünf Proben in `abzug.rs`, eine in `netz.rs`;
  `tests/abzug.rs`: (1) Beta mit Anker übernimmt bei 1 800, holt die Spitze
  ein, die Hintergrundprüfung bestätigt, nach einem Neustart dieselbe Höhe
  und Wurzel ohne Netz; Gamma mit falschem Anker übernimmt nichts und holt
  auch nicht von Genesis. (2) ⛔️ Delta mit dem Anker einer anderen Kette,
  deren frühe Blöcke niemand liefert, rechnet die frühen Blöcke der ersten
  nach und **hält an**. Gegenprobe ohne den Vergleich am Ziel: Delta hält
  nicht an, die Probe wird rot. Im Lauf mit getrennten Prozessen
  (TESTCLIENT): ein Neuling aus dem Abzug bei 1 800 (6 325 Bytes Zustand)
  an der Spitze und bestätigt in 34,8 s, am Ende eine Wurzel mit allen.
  `cargo test` rc=0, Clippy still.

### v0.54.0 (2026-10-22): Blocktakt, Vorausspeicher, Nonce des Testverkehrs; Funde 592 und 593

⚑ **Gefunden im ersten Lauf mit getrennten Prozessen unter echten
Netzbedingungen** (jeder Knoten in einem eigenen Netz-Namensraum, 50 bis
200 ms Laufzeit je Richtung, 1 bis 5 % Verlust, 20 Blöcke je Sekunde). Der
Lauf im selben Prozess hatte beides nicht zeigen können: keine Laufzeit,
also keine Vertauschung; und er prüfte die Wurzel mit Transaktionen, die er
selbst ab Nonce 0 schickte.

- 📌 **Fund 592: Ein Block, der zu früh kam, wurde verworfen.** Gossip
  liefert ohne Reihenfolge; ein Block über der nächsten erwarteten Höhe
  schloss nicht an und fiel weg, der Knoten forderte nach. Bis die
  Nachlieferung da war, war die Spitze weiter, und so blieb jeder
  Nichterzeuger dauerhaft zurück: **4 von 2 168 Blöcken kamen über Gossip**,
  alle übrigen über das Nachholen, der Rückstand im Betrieb lag bei 28 bis 52
  Blöcken. Neu: `voraus.rs`, der **Vorausspeicher**. Er hebt Blöcke über der
  nächsten Höhe auf (höchstens 4 096 Höhen voraus, 4 Kandidaten je Höhe,
  1 024 Blöcke und 32 MiB zusammen; voll weicht der fernste) und spielt sie
  ein, sobald die Kette anschliesst, über Gossip oder über eine
  Nachlieferung, mit derselben Prüfung wie jeden anderen Block. Danach: 783
  bis 1 044 Blöcke je Knoten über Gossip, 14 bis 37 nachgeholt, Rückstand 0
  bis 1 Block. Die Aufnahme meldet `voraus`, die Nachlieferung
  `aus_dem_voraus`.
- 📌 **Fund 593: Der Testverkehr bewegte den Zustand nie.** Seine
  Transaktionen trugen als Nonce den Zähler des Testverkehrs, und der steht
  beim ersten Senden schon bei 1; die Kette verlangt die Nonce streng ab 0.
  Jede wurde verworfen, über 1 342 Blöcke blieb die Wurzel dieselbe, und
  der Vergleich der Wurzeln, für den es den Testverkehr gibt, belegte
  nichts. Die Probe in `tests/neustart.rs` rief `sende_transaktion` mit
  Zähler 0 und sah es deshalb nicht. Jetzt kommt die Nonce aus dem Zustand
  und wird fortgezählt, solange Gesendetes unterwegs ist; kommt 32 Blöcke
  lang nichts davon an, beginnt sie wieder beim Zustand
  (`testverkehr_nonce`). Danach 137 verschiedene Wurzeln auf 1 115 Blöcken.

- `--blocktakt <ms>` (`KnotenKonfig::blocktakt_ms`): Mit `--erzeuger` baut
  der Knoten in diesem Takt, unabhängig vom Testverkehr. Bisher baute er
  nur im Takt des Testverkehrs, in ganzen Sekunden; bei 1 800 Blöcken je
  Epoche brauchte ein Lauf mit getrennten Prozessen so eine halbe Stunde je
  Epoche. Mit Blocktakt prüft der Testverkehr nur noch, dass die Höhe seit
  dem vorigen Mal gewachsen ist (`Probe::Blockkette`), und schickt daneben
  seine Proben.
- 📌 **Fällig ab dem geplanten Zeitpunkt, und ohne Nachschiessen.** Ein
  verspäteter Block verschiebt die folgenden nicht; hinkt der Erzeuger mehr
  als einen Takt hinterher (etwa zwischen zwei Scheiben eines Laufs), setzt
  er neu auf, statt die verpassten Blöcke in einem Schwall zu bauen. Die
  Gegenprobe ohne diese Zeile baute 76 statt höchstens 51 Blöcke in einer
  Sekunde.
- `KonfigFehler::BlocktaktOhneErzeuger` und `BlocktaktNull`: ein Takt ohne
  Erzeuger hat keinen Gegenstand, einer von null baute ohne Pause.
- „Erst bauen, wenn jemand zuhört“ steht jetzt an einer Stelle
  (`block_wenn_jemand_hoert`), für den Testverkehr und den Blocktakt.
- `--lokale-suche`: mDNS auch in einem Netz, das sie nicht vorgibt (die
  Probekette); Startwert und Podmodell bleiben die des Netzes.
- **Belege:** `der_blocktakt_baut_im_eigenen_takt` (`tests/zwei_knoten.rs`:
  höchstens 51 Blöcke in der Sekunde nach einer Pause, Beta holt auf, eine
  Wurzel; ohne Blocktakt Höhe null), `der_blocktakt_gehoert_zum_erzeuger`;
  vier Proben in `voraus.rs` (nur was voraus liegt, Deckel je Höhe, voll
  weicht der fernste, Räumen und Bytes); zwei für `testverkehr_nonce`. Der
  Lauf mit getrennten Prozessen (TESTCLIENT) ist grün, und seine Gegenprobe
  ohne das Aufheben wird rot (k1: 0 Blöcke über Gossip, 1 399 nachgeholt).
- `rust-version` auf 1.99 in `myl-node`; die Werkzeugkette steht einmal, in
  `rust-toolchain.toml` (1.99.0), mit der auch die CI baut. Nur das Manifest.

### v0.53.0 (2026-10-22): Der Einstieg ins Netz ohne Handangabe

- `netz.rs`: `Netz::einstieg` (Adressen langlebiger Knoten, die jeder Knoten
  dieses Netzes beim Start kennt; kein Server, nur eine erste Tür) und
  `Netz::lokale_suche` (mDNS). Probekette: leer, aus. Testnetz int4: an, die
  Liste vorerst leer, denn noch gibt es keinen langlebigen Knoten; außerhalb
  des lokalen Netzes braucht der Einstieg bis dahin eine Bootstrap-Angabe.
- `KnotenKonfig::einstiegsliste()`: eigene Bootstrap-Angaben, danach die
  Einstiegsliste des Netzes, ohne Doppelte; `netz()` reicht beides und die
  lokale Suche an `myl-net` (0.18.0).
- 📌 **Nachholen: ein Deckel in Bytes, und 512 statt 64 Blöcke je
  Lieferung** (`nachschub::in_die_antwort`, `passende_anzahl`). Die Grenze
  zählte Blöcke, ihre Herleitung sprach von Bytes: Ein echter Block darf so
  groß sein wie die ganze Antwort (4 MiB), 64 davon passten nicht hinein,
  und das Nachholen bliebe an der ersten vollen Strecke stehen. Jetzt geht
  in eine Antwort, was passt, mindestens ein Block; der Nachfragende setzt
  an der Höhe danach fort. `VERLAUFSFENSTER` steht fest bei 256 (es hing am
  Vierfachen der Lieferung und wäre sonst 2048 geworden).
- **Belege:** `tests/entdeckung.rs` +2 (ohne Angabe im lokalen Netz;
  Einstiegsliste ergänzt die eigenen Angaben); `eine_lieferung_passt_in_die_antwort`
  (neu); der Deckel jetzt mit Kettendatei geprüft, denn er liegt über dem
  Fenster. `cargo test` rc=0 (309). Im Netzlauf mit Neuling 51 s und 58 s
  statt 92 s und 99 s.

**Ältere Einträge** (v0.52.1 und davor, 65 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- NODE/README/README.md`.
