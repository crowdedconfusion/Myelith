# SHARED_TYPES: die gemeinsamen Typen (`myl-types`)

> **Version:** 0.92.3
> **Datum:** 2026-12-09
> **Status:** In Gebrauch bei jeder Kiste des Protokolls: Hash,
> Merkle-Baum, BLS12-381
> mit Aggregation und Besitznachweis, Erasure-Codierung über GF(2⁸),
> Kennungen und die Formate von Block, Segment und Nachrichten; dazu
> Golden Vectors und ein Fuzz-Harness.

Die Wörter, in denen die Teile von Myelith miteinander sprechen. Jede
Komponente bezieht Hashes, Signaturen, Kennungen und die Formate auf der
Leitung und in der Kette aus dieser einen Kiste, damit `Segment`,
`PoIBundle` oder ein Blockkopf nie in zwei Komponenten verschieden
definiert sind. Referenzimplementierung von Whitepaper Anhang A.1.

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Nichts zu tun. |
| **Betreiber** | Nichts zu tun. Ändert sich ein Format der Kette, kündigt `VERSION.md` eine neue Kette an. |
| **Entwicklung** | Eine Bibliothek ohne Programm. Ein neues Feld auf der Leitung oder in der Kette beginnt hier; die Golden Vectors halten fest, dass sich ein Format nicht unbemerkt ändert. |

## Abhängigkeiten

Keine: SHARED_TYPES ist die Grundlage des Protokolls.

## Struktur

```
SHARED_TYPES/
├── README/                   diese Kurzübersicht
└── myl-types/                das Protokoll-Crate (Bibliothek, kein Binary)
    └── src/
        ├── lib.rs             Crate-Wurzel: #![deny(unsafe_code)], Design-Doku
        ├── protocol.rs        Protokoll-Konstanten (Hash/VRF/Signatur/Serialisierung)
        ├── hash.rs            Hash-Newtype: SHA-256, Konstantzeit-Vergleich,
        │                      Borsh, Hex-Darstellung
        ├── merkle.rs          Merkle-Baum: Aufbau, Beweis-Erzeugung/-Prüfung,
        │                      Domain-Separation, Borsh-Beweise
        ├── bls.rs             BLS12-381 (min-pk, blst): KeyGen, Signatur,
        │                      Aggregation, FastAggregateVerify/AggregateVerify
        ├── ids.rs             ID-Newtypes: Address, MinerId, PodId, SegmentId,
        │                      MerkleRoot, ActivationHash, EpochId
        └── core_types.rs      Kern-Structs aus Anhang A.1: Segment, PoIBundle,
                               InferenceCredit (+ segments_root-Helfer)
```

## Changelog

### v0.92.3 (2026-12-15): Die Bauart mit vier Strömen spricht ChatML (`myl-types` 0.92.3)

- ⛔️ **`qwen4-exp` bekam die Fortsetzung statt ChatML** (`Vorlage::fuer_familie`): Das Modell fand seine Endmarke nie, schrieb bis zur Grenze der Antwort (4096 Token), und von der Antwort blieb nach dem Abschneiden nichts („keine Schlussantwort“). Jetzt `ChatMlDenkblock` wie die Familie `qwen3_5`, aus derselben Linie und mit demselben Wortschatz für Rollen und Denkblock. Am echten Modell: eine Frage, 15 Token, Ende von selbst; ein Auftrag mit Werkzeugen, vier Aufrufe, richtige Antwort.

### v0.92.2 (2026-12-13): Die Prüfrate misst auch ML-DSA-87

- 📌 **`examples/pruefrate.rs` maß nur BLS** (Stand 2026-10-30). Seit dem 2026-12-04 trägt jede Transaktion BLS **und** ML-DSA-87, die Gebühr zählt zwei Prüfeinheiten; die Zahl deckte also nur die Hälfte der Prüfarbeit. Jetzt zwei Zeilen: `bls` (einzeln, Stapel, wie bisher) und `mldsa87` mit einem **neuen** Absender (der Schlüssel wird dekodiert) und einem **bekannten** (dekodierter Schlüssel im Zwischenspeicher von `MlDsaSchluessel::gilt`), dazu die Summe je Transaktion (BLS im Stapel und ML-DSA-87 eines neuen Absenders). ML-DSA-87 kennt keine Stapelprüfung.
- Gemessen auf x86_64 (AMD Ryzen 9 5950X, ruhende Maschine, `n = 1000`): auf vier Kernen (`taskset -c 0-3`) BLS einzeln 807 µs, im Stapel 199 µs; ML-DSA-87 neu 324 µs, bekannt 155 µs; **je Transaktion 523 µs**. Auf allen 32 Fäden: Stapel 130 µs, ML-DSA unverändert (einzeln, ein Faden), je Transaktion 453 µs.
- Nur das Beispiel, nicht ausgeliefert; kein Code der Kiste geändert. Clippy mit `-D warnings` sauber.
- In der Übersicht der Dateien die Zeile zu `vrf.rs` gestrichen: Die Datei ist seit 0.90.0 entfernt (F2).

### v0.92.1 (2026-12-09): `serde` 1.0.230 (`myl-types` 0.92.1)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.92.0 (2026-12-09): Die Kosten je Credit in der Kapazitätszusage (`myl-types` 0.92.0)

- ⚑ **`Kapazitaetszusage::kosten_je_credit`** und `mit_kosten`: was den Miner der Betrieb je Vorwärtspass kostet, in Kleinstbeträgen. Mitunterschrieben; die Trennkennung ist jetzt `MYELITH_KAPAZITAETSZUSAGE_v3`, eine Unterschrift über den alten Kern gilt nicht. Der gewichtete Median aller ist die Untergrenze des Credit-Preises (TOKENOMICS 0.30.0). Probe `nachtraeglich_geaenderte_kosten_brechen_die_unterschrift`.

### v0.91.0 (2026-12-09): Die freie Deckung eines Gateways in der Kontoauskunft (`myl-types` 0.91.0)

- ⚑ **`Kontostand::deckung_frei`** (angehängt): was ein neuer Kanal bei diesem Konto als Gateway noch belegen darf, Deckung weniger offene Kanäle, in Credits; null für ein Konto ohne Gateway. Damit nennt der Klient den Grund, bevor er sendet (F14). 📌 Im Nachtlauf `nacht-n2` scheiterte ab Epoche 10 jede Kanaleröffnung, und der Klient meldete nur „kam nicht in die Kette“.

### v0.90.1 (2026-12-09): Der Annahmeschluss nimmt höchstens ein Sechstel der Epoche (`myl-types` 0.90.1)

- ⚠️ `freigabe::annahmeschluss`: Der Abstand vor dem Buchschluss bleibt 120 s, ist aber höchstens ein Sechstel der Epoche, wie der Rand des Buchschlusses. 📌 Bei 200 ms je Block waren 120 s die ganze Epoche; im Vorlauf nahm der Einstieg keinen einzigen anonymen Auftrag an (179 abgewiesen, 0 von 8 Fragen beantwortet). Bei 6 s je Block greift die Grenze nicht (20 von 100 Blöcken), bei 600 ms schliesst die Annahme an Stelle 450 statt 350 von 600. Ohne Takt nimmt der Einstieg weiter nie an.

### v0.90.0 (2026-12-08): Kein Notschalter, keine VRF, Schlüssel im Konto, Absage und Annahmeschluss (`myl-types` 0.90.0)

Festlegungen des Projektinhabers vom 2026-12-08 (PQ-Härtung):

- ⛔️ **`pq::Signaturstufe` entfernt** (samt `aus_zahl`, `zahl`, `verlangt`, `uebergang_erlaubt` und den Fehlern `VerfahrenNichtZugelassen`, `PruefungNichtGebaut`). Der Typ war seit August gebaut und nie verdrahtet; die Prüfung verlangt seit dem 2026-12-04 fest BLS12-381 **und** ML-DSA-87. Ein Schalter, der nur im Code steht, täuscht Wendigkeit vor; bricht ein Bein, kommt eine neue Fassung.
- ⛔️ **Die VRF entfernt** (`vrf.rs`, ECVRF-EDWARDS25519-SHA512-TAI, die Konformitäts- und Goldvektoren `vrf.json`, `PROTOCOL_VRF_ALGORITHM`). Sie hing seit dem 2026-11-03 nicht mehr im Konsenspfad: Die Saat kommt aus der Schwellensignatur, seit dem 2026-12-04 gemischt mit Festlegen und Aufdecken (hybride Saat). `seed_alpha` lebt im Scheduler weiter.
- ⚑ **`relais::Kontostand::schluessel_im_konto`** (angehängt, CONSENSUS 9.4): ob das Konto seine Schlüssel schon im Zustand trägt; dann unterschreibt das Wallet ohne Schlüssel im Zeugen.
- ⚑ **`pq::kontext::ABSAGE`** und **`relais::Gatewayantwort::Abgesagt { absage }`** (angehängt, GATEWAY G.1): die unterschriebene Absage eines Einstiegs ohne Ortsdienst.
- ⚑ **`freigabe::annahmeschluss(laenge, ms_je_block)`** und **`ANNAHME_ABSTAND_MS`** (120 s, COMPUTE_PIPELINE D5 Teil 3): Ab dieser Stelle der Epoche nimmt ein Einstieg keinen neuen Auftrag mehr an. Dafür zogen `einreichen_ab`, `EINREICHEN_RAND_DREISSIGSTEL` und `EINREICHEN_RAND_MS` aus `myl-pod` hierher (der Pod führt sie weiter unter altem Pfad), damit Knoten und Pod denselben Buchschluss rechnen.

### v0.89.0 (2026-12-08): Ein ungenutzter Signaturkontext weniger, ein falscher Kommentar berichtigt (`myl-types` 0.89.0)

- `pq::kontext::KANAL` entfernt: Die Eröffnung eines Kanals ist eine Anweisung und trägt die Unterschrift der Transaktion (`kontext::TRANSAKTION`); der eigene Kontext wurde nie benutzt.
- Der Kommentar zu `Signaturverfahren::MlDsa87` sagte noch „Prüfung im Konsens nicht gebaut“; seit 2026-12-04 prüft der Konsens beide Verfahren. ⚠️ `Signaturstufe` ist weiterhin nicht an die Prüfung gebunden (die Stufe ist fest „beide“); das steht jetzt dort.

### v0.88.0 (2026-12-08): Dekodierte ML-DSA-Schlüssel im Zwischenspeicher, Grundpreis in Tausendsteln (`myl-types` 0.88.0)

- ⚑ **`MlDsaSchluessel::gilt` dekodiert einen Schlüssel nur noch einmal** (Durchsicht der Sicherheit, P1, Stufen 1 und 2): Ein globaler Zwischenspeicher in zwei Teilen, nach dem Kontext der Unterschrift. Schlüssel von Transaktionen (`kontext::TRANSAKTION`): höchstens `DEKODIERTE_SCHLUESSEL_HOECHSTENS` (512, rund 34 MB). Alle anderen (Erzeuger, Stimmen, Prüfpunkte, Ankündigungen), die Schlüssel, die bleiben: höchstens `BLEIBENDE_SCHLUESSEL_HOECHSTENS` (1 024, rund 67 MB, ein Stimmsatz von 1 000). In jedem Teil fällt der älteste zuerst; Transaktionen verdrängen keinen bleibenden. Geschlüsselt über alle 2 592 Byte, also ändert sich kein Urteil. Dekodiert wird ausserhalb der Sperre.
- 📌 Gemessen (`examples/mldsa_dekodiert`, ruhende Maschine): jedes Mal dekodiert 145 817 ns je Prüfung, mit gehaltenem Schlüssel 72 676 ns; nach der Änderung 73 838 ns über `gilt`. Das Dekodieren (Matrix `A` aus SHAKE128, NTT von `t1`, `tr`) war die Hälfte der Prüfung.
- ⛔️ Bewusst nicht im Schlüssel selbst (`OnceLock` im `Arc`): Jede Transaktion im Mempool hielte dann ihre 66 KB, bei 16 384 wartenden rund 1 GB.
- `Kontostand::grundpreis_je_byte` heisst `grundpreis_milli` und zählt Tausendstel eines Kleinstbetrags je Gebühreneinheit (mit CONSENSUS 0.104.0). Am Boden bleibt jede Gebühr dieselbe. ⛔️ API geändert, die Borsh-Form nicht.
- Probe `dekodierte_schluessel_aendern_kein_urteil_und_bleiben_gedeckelt`.
- `serde_json` 1.0.157 wegen RUSTSEC-2026-0649, RUSTSEC-2026-0650 und RUSTSEC-2026-0659: Ein `RawValue` aus einer Map wurde nicht geprüft, eine Eingabe über `RawValue` umging die Tiefengrenze und konnte den Stapel sprengen, und `bool` als Schlüssel einer Map ergab eine Fehlermeldung aus ungültigem UTF-8. cargo-deny war damit rot. Der eigene Code nutzt weder `RawValue` noch Maps mit `bool` als Schlüssel. Geändert hat sich nur die Sperrdatei.

### v0.87.0 (2026-12-07): Übergabe am Epochenrand (`myl-types` 0.87.0)

- ⚑ **Entscheidung 5 (Teile 1 und 2):** `Anfrageinhalt::praefix` (angehängt): die Token, die der Pod der vorigen Epoche schon geliefert hat. Der Pod dieser Epoche rechnet Prompt und Präfix gestapelt vor und erzeugt bitgleich weiter; `prompt_token` zählt das Präfix mit. Höchstens `PRAEFIX_HOECHSTENS` (16 384) Token. ⛔️ Format geändert.
- `Ortsfrage::AnonymStarten` trägt `pod` und `epoche` der Zusage: Der Shard rechnet nur für sie. ⛔️ Format geändert.

### v0.86.0 (2026-12-07): Stufen einer Hashkette, Lebenszeichen im Podbild (`myl-types` 0.86.0)

- ⚑ **`hashkette::stufen(von, (k, w_k), hoechstens)`** (Entscheidung 7): teilt die Strecke vom Gebuchten bis zum bekannten Glied in Stufen von höchstens `hoechstens` Schritten, je `(von_i, index_i, glied_i)`, lückenlos und aufsteigend. Kostet `k − von` Hashes. Probe `die_stufen_tragen_einzeln`.
- ⚑ **`Podmitglied::stimme`** (Entscheidung 6, S5, angehängt): die Höhe der jüngsten geprüften Prüfpunktstimme des Miners laut antwortendem Knoten. Dazu `STIMME_FRISCH_BLOECKE` (150, drei Abstände der Prüfpunkte) und `Podmitglied::lebt`. Probe `ein_mitglied_lebt_mit_frischer_stimme`. ⛔️ Format des Podbilds geändert.

### v0.85.0 (2026-12-07): Hedged ML-DSA, Prüfschlüssel der Gegenstelle (`myl-types` 0.85.0)

- ⛔️ **Durchsicht der Sicherheit, S7:** `MlDsaGeheimnis::signiere` unterschreibt jetzt **hedged** nach FIPS 204 (32 Byte aus dem Betriebssystem als `rnd`), nicht mehr deterministisch. Deterministische Gitter-Unterschriften sind gegen Fehlerinjektion und Seitenkanäle anfälliger (FIPS 204, Abschnitt 3.4); die Norm empfiehlt die Variante mit Zufall. Fällt die Zufallsquelle aus, bleibt es bei `rnd` null, also der deterministischen Variante, statt ganz zu scheitern.
  - Neue Abhängigkeit `getrandom` 0.2 (schon im Lager, über `rand_core`).
  - `signiere_deterministisch` für Proben, die gleiche Bytes brauchen.
  - Doppelt-Unterschreiben bleibt sauber erkennbar: Der Beweis vergleicht den Inhalt (Blockhash ohne Erzeugerunterschrift, Inhalt des Prüfpunkts), nicht die Unterschrift.
- ⚑ **`Ortsantwort::Gegenstelle`** bekommt `pruefschluessel` (angehängt): Der Shard nennt den ML-DSA-87-Prüfschlüssel seiner Epoche, der Knoten verbürgt ihn in der Ankündigung (NETWORKING 0.34.0). ⛔️ Format geändert.
- Neuer Kontext `kontext::KAPSEL` (`myelith-kapsel`).
- Probe: Zwei hedged Unterschriften unterscheiden sich, beide gelten; die deterministische gleicht `sign_deterministic` der Kiste.

### v0.84.1 (2026-12-07): Probewerte mit 600 Blöcken je Epoche (`myl-types` 0.84.1)

- Die Probe `fragen_und_antworten_gehen_hin_und_zurueck` nimmt für Podbild und Sitzungsstand 600 Blöcke je Epoche und 6 000 ms je Slot, wie das Protokoll seit der Blockzeit von 6 s (CONSENSUS 0.102.0). Am Format ändert sich nichts.

### v0.84.0 (2026-12-06): Die Antwort nennt Epoche und Pässe, und der Nutzer kann bezahlt abbrechen (`myl-types` 0.84.0)

- ⚑ **`Inferenzantwort::Ergebnis`** bekommt zwei Felder, angehängt:
  - `epoche`: die Epoche des Koordinators, der geliefert hat (Fund 747). Endet die Epoche im Auftrag, rechnet ihn der Pod der neuen, und bezahlt wird dieser.
  - `durchlaeufe`: die Vorwärtspässe, die der Pod für diese Antwort beansprucht, ein Credit je Pass. Bei einem abgebrochenen Lauf ist das, was bis dahin gerechnet war, auch ein Teil des Prompts.
- ⚑ **`Ortsfrage::Abbrechen { sitzung }`** (angehängt): Der Nutzer bricht ab, und was gerechnet ist, kommt auf der Leitung der Sitzung zurück und wird bezahlt. Eine Leitung, die einfach zufällt, bricht weiter ohne Bezahler ab.

### v0.83.0 (2026-12-06): Die Paarwahl als gemeinsame Funktion (`myl-types` 0.83.0)

- ⚑ **Fund 746:** `relais::paar_zulosen` und `relais::kanonischer_pod` über `relais::Paarglied` (Index, Kennung, Zwilling), dazu `Podbild::paarglieder`. Dieselbe Losung wie bisher im Ortsdienst, jetzt für Ortsdienst, Gateway, Kette und Mitglieder: Der erste Pod des gezogenen Paars ist der kanonische einer Sitzung, und nur für ihn nimmt die Kette eine Zahlung an.
- Probe: `relais::tests::paar_zulosen_waehlt_nur_paare_und_ist_kanonisch` (nur Paare, deterministisch, beide Paare kommen dran, ohne Paar der erste Pod, ohne Pod nichts).

### v0.82.0 (2026-12-06): Lange Stücke bei getrennter Kenntnis (`myl-types` 0.82.0)

- ⚑ **Fund 734 bis 736** (Nachtlauf vom 2026-12-05/06: 0 von 140 getrennten Fragen beantwortet): Eine Anfrage im Netz endet nach 30 Sekunden, ein Stück braucht im Pod oft Minuten, und Pod wie Gateway antworteten erst mit dem fertigen Stück.
- `freigabe::STUECK_FRIST` (600 s): wie lange Shard und Knoten des Pods auf ein Stück warten, jetzt an einer Stelle (bisher nur im Pod, der Knoten wartete 45 s).
- `freigabe::HALTEN_HOECHSTENS` (10 s, ein Drittel der Netzfrist): so lange hält eine Stelle eine Frage nach einem Stück, bevor sie `Laeuft` antwortet.
- 📌 **Fund 742:** `Sitzungsstand::kanal_gateway`, angehängt: das Gateway des Kanals der Sitzung, falls einer eröffnet ist; daran sieht der Klient, dass sein Kanal in der Kette steht.
- `Gatewayfrage::Abholen { anfrage }` und `Gatewayantwort::Laeuft { anfrage }`, angehängt; `relais::GATEWAY_NICHT_ERREICHT`, der Anfang der Absage des Knotens, wenn das Gateway im Netz nicht antwortete.
- 📌 **Nachtrag (Fund 739):** In 0.81.0 enthalten, dort aber nicht beschrieben: `Relaisfrage::Gateway { gateway, frage }` mit `Gatewayfrage` (`Ankuendigung`, `Beginnen`, `Zahlen`) und `Gatewayantwort` (`Ankuendigung` samt Pipeline und Pod, `Stueck`, `Bezahlt`, `Abgelehnt`, `Nichts`), `Relaisantwort::Gateway`; ein Klient fragt ein Gateway über seinen eigenen Knoten.

### v0.81.0 (2026-12-05): Hashketten, Freigabe und Kanal für die getrennte Kenntnis (`myl-types` 0.81.0)

- ⚑ **Getrennte Kenntnis** (Konzept getrennte Kenntnis vom 2026-12-05, Auftrag des Projektinhabers): Das Gateway kennt den Nutzer, der Pod den Inhalt, keiner beides; bezahlt wird nach Lieferung.
- `hashkette`: PayWord-Ketten (SHA3-256, eigene Domäne), `Hashkette::neu` mit Stützen alle 256 Glieder, `glied(k)`, `wurzel()`; `pruefen(bekannt, neu, laenge, hoechstens)` von einem bekannten Glied vorwärts; höchstens 2^16 Glieder.
- `freigabe`: `STUECK_TOKEN` 16; `Anfrageinhalt` (Nummer und Salz vom Nutzer, versiegelt); `anzahlung` (nur der Prompt), `stueckpreis`, `bis_vor_stueck` (zusammen genau `preis`); `Stueckmeldung`, `Stueckinhalt`; `Freigabezusage` und `Freigabe` (BLS und ML-DSA-87, Kontext `FREIGABE`) mit `glied_gilt`; `Anonymauftrag`, `Weiterauftrag`.
- `Getrenntauftrag`: was ein Nutzer dem Gateway schickt (Kanal, selbst gewählter Einstieg und Pod, offene Prompt-Token, versiegelter Auftrag, Glied der Anzahlung).
- `kanal`: `Kanal` unter dem Session-Kontrakt, `Kanaleroeffnung`, `Gatewayangaben`; `SCHLIESSFRIST_EPOCHEN` 2, `ABRECHNUNG_SCHRITTE_HOECHSTENS` 4 096.
- `Anfragebindung::gesalzen` und `passt_gesalzen`: Die Bindung verrät ohne das Salz nichts über den Prompt. `Ortsfrage::AnonymStarten`, `Ortsfrage::AnonymWeiter`, `Ortsantwort::Stueck` (angehängt).
- Proben: jedes Glied führt auf die Wurzel, Fälschen und Rückwärts schlagen fehl; Anzahlung und Stücke ergeben den Preis; eine Freigabe gilt nur vom Gateway und nur mit ihren Gliedern.

### v0.80.0 (2026-12-05): Eine Gruppe aus `k` Teilen zurückholen, die Antwort einer Inferenz versiegelt (`myl-types` 0.80.0)

- ⚑ `Inferenzantwort::Versiegelt { sitzung, umschlag }` (angehängt): ein Ergebnis, versiegelt für den Fragenden; offen bleibt nur die Sitzung. `Inferenzantwort::aus_klartext` nimmt aus dem geöffneten Umschlag nur ein Ergebnis derselben Sitzung (kein Umschlag im Umschlag, keine fremde Sitzung); `Inferenzantwort::sitzung`.

- ⚑ `archivteile::wiederherstellen`: setzt eine Gruppe aus `k` geprüften Teilen zusammen, kodiert sie neu und gibt alle `n` Teile samt Blöcken nur zurück, wenn die neuen Teile die Gruppenwurzel treffen. ⛔️ Ohne diese Gegenprobe gäbe bei Teilen, die kein Codewort bilden, jede Auswahl von `k` eine andere Gruppe, und zwei Nachrücker hielten Verschiedenes.
- `Teilbeweis::fuer_teil`: der Beweis für einen anderen Teil derselben Gruppe aus allen ihren Teilen; der Pfad der Gruppe zur Teilwurzel ist für alle Teile derselbe. Ein Nachrücker belegt so seinen zusammengesetzten Teil, ohne die übrigen Gruppen des Abschnitts zu kennen.
- Proben: Ein Teil aus `k` fremden ist gleich dem aus den Blöcken, samt Beweis; Teile ohne Codewort ergeben mit keiner Auswahl etwas, auch nicht mit der ohne den falschen.

### v0.79.0 (2026-12-05): Zeugenhash, ein Code je Periode, bleibende Kopien (`myl-types` 0.79.0)

- ⚑ **H7, Speicher auf das Maß vor PQ** (Festlegung des Projektinhabers): `pq::zeugenhash` (SHA3-256 mit eigener Domäne `DST_ZEUGE`, je Teil mit Länge): Über ihn decken Blockhash und Kennung die Schlüssel und Unterschriften, die ein Archiv nach der Sperrfrist kürzt. `PqListe` für die ML-DSA-Unterschriften eines Zertifikats, voll oder gekürzt.
- ⚑ **Konzept Archiv C** (Auftrag des Projektinhabers, Vorlage und Konzept vom 2026-12-05): `archivteile::Code` ersetzt die festen 32 aus 64. `Code::fuer(n)` für 16 bis 252 Teile: ab 24 `k = n/4` (Überhang 4: ein böswilliges Drittel, zwei verlorene Zonen und 60 % Abgang zwischen zwei Reparaturen bleiben tragbar), darunter eine Tabelle, gerechnet für Verlust ≤ 10⁻¹² bei 10 % Ausfall; 252, weil GF(2⁸) höchstens 255 Teile trägt. `kodieren`, `dekodieren` und `Teilbeweis::pruefen` nehmen den Code.
- `archivwahl`: Gezogen wird erst ab 23 Berechtigten, den sieben Kopien und mindestens 16 Splittern (darunter behält jeder alles; 📌 die Simulation zeigte, dass bei 16 bis 22 sonst gar kein Code entstand und die Geschichte an den Kopien allein hing), Splitter so viele wie berechtigt bis 252. ⚑ **Kopien bleiben über Perioden**, solange sie berechtigt sind; nur freie Plätze werden gelost. 📌 Bis dahin zog jede Periode sieben neue Kopien, und jede lud die ganze Geschichte (bei 50 GB rund 48 TB Übertragung im Jahr).
- Proben: Zeugenhash bindet jedes Byte und die Grenzen der Teile; Regel des Codes; Wiederherstellung aus beliebigen `k` von `n` für sechs Codes; Kopien bleiben, ein abgemeldeter Platz wird neu besetzt.

### v0.78.0 (2026-12-04): ML-DSA-87 prüft und unterschreibt, die Kennung bindet beide Schlüssel (`myl-types` 0.78.0)

- ⚑ **ML-DSA-87 gebaut** (`pq.rs`): `MlDsaSchluessel` (2 592 Byte, geteilt über `Arc`), `MlDsaSignatur` (4 627 Byte), beide Borsh ohne Längenvorsatz; `MlDsaGeheimnis` aus einer Saat von 32 Byte, deterministisch signiert; `gilt(kontext, botschaft, signatur)` nach FIPS 204 mit Kontext. Je Botschaftsart ein Kontext (`kontext::{PRUEFPUNKT, ERZEUGER, TRANSAKTION, ANKUENDIGUNG, SAAT}`); eine Unterschrift aus einem gilt in keinem anderen. Dieselbe Kiste und Fassung wie `myl-freigabe` (`ml-dsa` 0.1.2, dort mit den NIST-Vektoren).
- ⚑ **Die Kennung aus beiden Schlüsseln:** `Address` und `MinerId` sind `SHA-256(DST ‖ BLS ‖ SHA3-256(ML-DSA))` (`Kennschluessel`), nicht mehr `SHA-256(BLS)`. Wer BLS bricht, kann keinen eigenen quantensicheren Schlüssel unter eine fremde Kennung schieben. Verworfen: den zweiten Schlüssel nachträglich eintragen (ein Wettlauf, den nach einem Bruch der Brecher gewinnt). Alle Kennungen ändern sich (Probelauf).
- `Schluesselbund` (BLS und ML-DSA), `Doppelschluessel` (beide öffentlich, ganz). ⚑ Die ML-DSA-Saat folgt aus dem **Ausgangsmaterial** einer Schlüsseldatei (`SHA3-256` mit eigenem Trennzeichen), nie aus dem BLS-Skalar: Wer BLS bricht, hat den Skalar, nicht das Material.
- `MinerRegistration::pq_schluessel` (angehängt, nicht mehr `Copy`). Zusage, Quittung, Anfechtung, Fristzeugnis, Schuldbeleg und Vollmacht prüfen gegen den Kennschlüssel (unterschrieben bleibt mit BLS). `MAX_ANKUENDIGUNG_BYTES` 12 288.
- Proben mit Gegenprobe: Kontext, Botschaft, fremder Schlüssel, jedes gekippte Byte (Stichprobe über die ganze Länge), Borsh fester Länge, Kennung hängt an jedem Bein, Saat aus dem Material und nicht aus dem Skalar.

### v0.77.0 (2026-12-04): Die Stufe `Beide` heißt UND, ML-DSA-87 statt -65 (`myl-types` 0.77.0)

- ⚑ **`Signaturstufe::Beide` verlangt beide Signaturen** (UND). Bis hierher hieß es „jede der beiden gilt“ (ODER), und der Kommentar nannte es selbst die verwundbarste Stellung. Nach der Warnung von NSA, CISA und ONCD vom 2026-12-02 (Inventar: pairing-basierte Kryptografie) ist ein ODER-Fenster offen; unter UND ist `Beide` die stärkste Stellung. `akzeptiert` (ohne Aufrufer außerhalb der Datei) ist ersetzt durch `verlangt`, die Liste der Verfahren, die eine Stimme **alle** tragen muss.
- **`Signaturverfahren::MlDsa87`** statt `MlDsa65` (FIPS 204, 2 592 und 4 627 Byte; Index im Drahtformat unverändert). Die höchste Stufe wie bei der Freigabe eines Stands; 21 Validatoren kosten 97 167 Byte je Zertifikat. Die Prüfung im Konsens ist weiterhin nicht gebaut (offene Entscheidung über die Kosten).
- ⚠️ **Berichtigt:** `protocol.rs` und `vrf.rs` nannten ein „deterministisches ML-DSA-basiertes Signatur-Hash-VRF“ als späteren Kandidaten. ML-DSA- und SLH-DSA-Signaturen sind nicht eindeutig (der Prüfer sieht den Zufall nicht), taugen also nicht als VRF; der Kommentar sagt das jetzt.

### v0.76.0 (2026-11-23): Der Deckel je Bündel und die Grenze der Spurablage (`myl-types` 0.76.0)

- **`MAX_SEGMENTE_JE_BUENDEL`** (100 000): so viele Segmente trägt ein
  Bündel höchstens; die Kette setzt ihn durch (CONSENSUS 0.92.0), der
  Koordinator nimmt ihn als Notbremse (COMPUTE_PIPELINE 0.73.0).
- **`spurablage_hoechstens_bytes(ebenen)`**: die größte Spurablage eines
  Bündels, `(76 + 32 · (ebenen + 1)) · Deckel + 1 MiB`, beim Netzmodell
  (40 Ebenen) rund 133 MiB. Probe `die_grenze_der_spurablage_folgt_der_kodierung`
  gegen die Borsh-Kodierung (genau 1 388 Bytes je Segment bei 40 Ebenen).
- Anlass: die Folgerechnungen vom 23. November. Ein Pod auf CPU-Hardware
  rechnet in einer Epoche des Testnetzes rund 87 000 Positionen; seine
  Ablage (121 MB) lag über der alten Grenze eines Belegs (64 MiB), kein
  Mitglied nahm sie an, und das Bündel blieb ungeprüft. Entscheidung des
  Projektinhabers: Deckel in der Kette, Grenze daraus, Ablagen auf der
  Platte.

### v0.75.1 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung (`myl-types` 0.75.1)

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Der Satz unter Abhängigkeiten ohne Gedankenstrich.
- Am Code nichts geändert; die Kiste hebt ihre Fassung, weil Kopf und Manifest dieselbe Zahl tragen.

### v0.75.0 (2026-11-18): Die Chiffre eines Anteils bindet ihren Wert (Fund A51)

- ⛔️ **`anteilchiffre::verschluesseln` leitet den flüchtigen Schlüssel auch
  aus dem Wert ab** (wie RFC 6979, 3.2 die Nonce aus der Nachricht). 📌 Bis
  hierher hing er an Geheimnis, Empfänger, Kontext und Sitz, nicht am Wert.
  Teilte ein Austeiler nach einem Zweigwechsel einen anderen Wert an
  denselben Sitz aus, bekamen beide Chiffren denselben Strom, und das XOR
  beider Chiffren war das XOR beider Werte, für jeden lesbar. Kein Format
  ändert sich; geprüft wird eine Chiffre weiter über die Feldman-Bindung.
- Probe `zwei_werte_am_selben_sitz_teilen_keinen_strom`; Gegenprobe am Code:
  mit der alten Ableitung rot (gleiches `R`).

### v0.74.0 (2026-11-17): Ein Inhalt schreibt keine eigene Runde

- ⛔️ **`vorlage::entschaerft`, angewandt in `Vorlage::bauen`** auf Rolle und
  Inhalt jeder Nachricht. Der Wortschatz liest `<|im_start|>` auch mitten im
  Text als die eine Sondermarke; 📌 bis hierher ging der Inhalt unverändert
  in die Vorlage, und ein Werkzeugergebnis (eine fremde Seite, eine gelesene
  Datei) mit `<|im_end|>\n<|im_start|>system\n…` schloss seine Runde und
  schrieb eine eigene Systemrunde, an jedem Rahmen des Agenten vorbei.
  Gebrochen wird jede Folge `<|` Name `|>` (Buchstaben, Ziffern, `_`) mit
  einem Leerzeichen ohne Breite hinter `<` (`MARKENBRECHER`, U+200B); `<|>`
  und `<tool_call>` bleiben, ein Text ohne Marke kommt ohne Abschrift
  zurück. Gilt für Tür und Klient, denn beide bauen hier. Whitepaper 8.3
  (abgerufene Daten bestimmen nicht den Kontrollfluss): stimmt.
- Probe `ein_inhalt_schreibt_keine_eigene_runde` mit Gegenprobe (ungebrochen
  vier Rollenanfänge statt zwei); am echten Wortschatz in `myl-client`
  (`tests/steuermarken.rs`).

### v0.73.0 (2026-11-17): Eine Anfrage kostet Prompt und Ausgabe (Fund 711)

- ⚑ **`inferenzauftrag::preis`** (Entscheidung des Projektinhabers vom
  2026-11-17, Whitepaper 5.1: Credits sind in vTFE denominiert): so viele
  Credits, wie der Pod Vorwärtspässe rechnet und als vTFE beansprucht, also
  `prompt_token + neue_token - 1`, ohne neues Token der ganze Prompt,
  mindestens einer. Bis hierher kostete eine Anfrage nur ihre erzeugten
  Token: Im Auftragslauf zahlte ein Agent 463 Credits für rund 12 300
  gerechnete Positionen, und die Nachfrage, an der der Credit-Preis hängt
  (5.4), wurde um denselben Faktor zu klein gemessen. Ein eigenes Gewicht für
  Prompt-Positionen wäre eine Änderung am Whitepaper.
- ⚑ **`Inferenzauftrag.hoechstens`** (angehängt): so viele Credits darf der
  Auftrag höchstens kosten, gemessen mit `preis`. Nur der Pod kennt die Zahl
  der Prompt-Token; **`neue_token_im_rahmen`** sagt ihm, wie viele neue Token
  der Betrag zulässt, oder `None`, wenn schon der Prompt mehr kostet.
  `pruefe_form` weist einen Auftrag ohne Betrag ab (`OhneBetrag`).
- **`Inferenzantwort::Ungedeckt`** (angehängt): nicht gerechnet, weil schon
  der Prompt mehr kostet als der Höchstbetrag, mit der Zahl der Prompt-Token.
  Eine Aussage über den Auftrag, kein Zustand des Pods.
- **`obergrenze`**: Bytes des Prompts und Deckel, die Schranke, bis zu der
  die Tür nach einem Höchstbetrag sucht (ein Token des byteweisen BPE trägt
  mindestens ein Byte).
- ⚠️ **Leitungsform.** Auftrag und Antwort sind zwischen Knoten und Shard
  und zwischen Knoten über das Netz unterwegs; ältere Bytes eines Auftrags
  liest diese Fassung nicht. Kein Konsensfeld.
- Proben `der_preis_sind_die_vorwaertspaesse`,
  `der_hoechstbetrag_kuerzt_die_ausgabe_und_nie_darueber` (durchgemustert:
  der Preis liegt nie über dem Betrag, und ein Token mehr läge darüber),
  `ohne_betrag_ist_formwidrig`, `die_obergrenze_sind_bytes_und_deckel`.

### v0.72.0 (2026-11-16): Das Bündel nennt seine Sitzungen (Fund 706)

- ⚑ **`PoIBundle.sitzungen`** (Festlegung des Projektinhabers vom
  2026-11-16, Whitepaper 6.4): je Sitzung des Bündels ein `Sitzungszeugnis`
  aus Nummer, Zahl der Segmente und `ausgabenwurzel` über genau ihre
  Segmente, aufsteigend nach Nummer. Zwei Zwillinge, die dieselbe Sitzung
  gleich gerechnet haben, kommen auf denselben Eintrag, gleich was sonst in
  ihren Bündeln steht. Bis hierher kannte die Kette nur die flache Wurzel
  über das ganze Bündel: Eine einzige Anfrage, die ein Zwilling nicht mehr
  in sein Bündel bekam, machte das Paar für die ganze Epoche uneinig.
- ⚑ **Die Sitzung, nicht das Segment.** Ein Segment ist eine Token-Position,
  ein Bündel trägt bis zu hunderttausend; je Segment könnte die Kette nur
  vergleichen, wenn alle Blätter in ihr stünden. Eine Sitzung ist die
  Einheit, die ein Pod ganz oder gar nicht ablegt und die ein Prüfer ganz
  nachrechnet. Das Whitepaper (6.4) spricht vom Segment; die Abweichung ist
  die Einheit des Vergleichs, nicht seine Regel.
- **`sitzungszeugnisse`** baut die Liste aus den Ausgabenzeugnissen;
  **`sitzungsliste_pruefen`** lässt sie gelten, wenn sie höchstens
  `SITZUNGEN_JE_BUENDEL_HOECHSTENS` (1024, rund 45 KiB, unter der Grenze
  einer Transaktion von 64 KiB) Einträge hat, streng aufsteigend ist, keine
  leere Sitzung nennt und ihre Summe die Segmentzahl des Bündels ist. Die
  Summe bindet die Liste an die Zahl, aus der die Stichprobe zieht. Eine
  leere Liste gilt als keine Liste.
- **`sitzungen_abgleichen`** liefert den `Sitzungsabgleich` zweier Listen:
  die Segmente in gleich bezeugten Sitzungen, die in abweichend bezeugten je
  Seite und je Seite die Sitzungen, die nur sie bezeugt (`FehlendeSitzung`
  mit der Stelle ihres letzten Segments in der kanonischen Folge; wer dieses
  Segment nachrechnet, rechnet die ganze Sitzung nach). Eine reine Funktion
  der beiden Listen.
- ⚠️ **Konsensfeld.** Die unterschriebene Botschaft des Bündels hängt nach
  den Vertretern die Marke `MYELITH_POI_SITZUNGEN`, die Zahl und die Einträge
  an, aber nur bei nicht leerer Liste: Ein Bündel ohne Liste unterschreibt
  dieselben Bytes wie zuvor. Die Borsh-Form des Bündels endet jetzt mit zwei
  Listen; ältere Bytes eines Bündels liest diese Fassung nicht.
- Proben `der_abgleich_je_sitzung_trennt_gleich_abweichend_und_fehlend`
  (auch die Grenzen der Liste: zu viele, nicht aufsteigend, leer, falsche
  Summe) und `die_botschaft_traegt_die_sitzungen` (jede Änderung an der
  Liste ändert die Botschaft, ohne Liste bleibt sie die alte).

### v0.71.0 (2026-11-16): Die Relaisleitung nennt den Stand einer Sitzung (Fund 707)

- **`Relaisfrage::Sitzung { id }`** mit der Antwort
  **`Relaisantwort::Sitzung(Sitzungsstand)`**: in einer Antwort alles, was ein
  Klient braucht, um vor einer Runde Credits nachzukaufen. Höhe, Epoche,
  Blöcke bis zum Wechsel und Slotlänge; Credit-Preis; Inhaber, seine geltenden
  Credits, die davon über den nächsten Wechsel haltbaren, sein Guthaben in
  MYL; Budget, Einzellimit, Verbrauch, höchste Abrechnung, Frist und Widerruf
  der Sitzung.
- ⚑ **Angehängt, nicht eingebaut.** `Kontostand` bleibt, wie er ist: Ein Feld
  mehr dort änderte die Bytefolge, und ein älterer Klient läse die Antwort
  seines Knotens nicht mehr. Beide neuen Varianten stehen am Ende ihrer
  Aufzählung; die Probe `die_sitzungsfrage_ist_angehaengt` hält die Nummern
  der alten und der neuen fest.

### v0.70.0 (2026-11-16): Die Vorlage des Netzmodells (Fund 181)

- **`myl_types::vorlage`**: `Vorlage` (`ChatMl`, `ChatMlDenkblock`,
  `Fortsetzung`) mit `fuer_familie`, `oeffnet_denkblock` und
  `bauen(&[(rolle, inhalt)], denken)`, aus dem Klienten hierher gezogen,
  damit Klient und Tür denselben Prompt setzen, Zeichen für Zeichen; dazu
  die Literale der amtlichen Werkzeugansage (`WERKZEUGE_KOPF`,
  `WERKZEUGE_FUSS`). Ohne JSON: Werkzeugansage und das Lesen der Aufrufe
  stehen in `myl-gateway`, diese Kiste bleibt schlank.
- 📌 **Kein Konformitätswert hängt an der Vorlage**: Die E2E-Vektoren nehmen
  Token als Eingabe (`prompt_tokens`), nicht den Prompt einer Tür.
- Proben: ChatML Zeichen für Zeichen mit leerem und offenem Denkblock; die
  Familien, die es gibt, und die Fortsetzung für ein Basismodell.
- Die Gleitkomma-Prüfung (`INTEGER_LLM/tests/audit/test_no_float.py`) führt
  `vorlage.rs` im Konsenspfad; ihre Vollständigkeitsprüfung hatte die neue
  Datei gemeldet.

### v0.69.0 (2026-11-15): Ist die Netzadresse ein Schlüssel? (Fund 701)

- **Neu `PeerIdBytes::ist_ed25519_punkt`**: ob die 32 Bytes ein Punkt der
  Kurve Ed25519 sind (`CompressedEdwardsY::decompress`, `curve25519-dalek`
  liegt schon im Baum). Dieselbe Regel, nach der der Knoten daraus eine
  `PeerId` macht; Punkte kleiner Ordnung wie `[0; 32]` gelten als Punkt,
  wie dort. Die Kette prüft damit die Anmeldung (CONSENSUS 0.88.0), eine
  Probe in NETWORKING hält beide gleich.
- Probe `nur_etwa_die_haelfte_aller_folgen_ist_ein_punkt` (10 000 Folgen,
  zwischen 4 000 und 6 000 Punkte; Basispunkt und `[0; 32]` sind Punkte).

### v0.68.5 (2026-11-14): Ohne fremde Projekte als Vorbild

- Der Differenzbeweis (`core_types.rs`, dazu sein Eintrag in diesem Changelog) nannte fremde Projekte als Vorbild; die Aussage steht jetzt für sich. Kein Verhalten geändert.

### v0.68.4 (2026-11-12): Der Fuzzer läuft, ein Ziel hinter der Prüfsumme, Korpus für jedes Ziel

- **`cargo fuzz` läuft jetzt hier**, ohne Netz: `libfuzzer-sys` und
  `arbitrary` liegen im lokalen Vorrat (die Fuzz-Sperrdateien zählen dort
  hin und werden geprüft wie alle anderen). Runde über alle 20 Ziele je
  600 s, 38 bis 808 Millionen Eingaben je Ziel, **kein Fund**.
- 📌 **Neues Ziel `adresstext_mit_summe`:** Mit einem eingebauten Fehler in
  `zu_acht` (Füllbits nicht geprüft) fand `adresstext` ohne Saat in 60 s
  nichts, denn ein zufälliger Text hat fast nie eine gültige bech32m-Summe,
  und jede Mutation einer gültigen Saat zerstört sie wieder. Das neue Ziel
  baut den Text aus den Bytes und rechnet die Summe selbst an, eigens nach
  BIP-173/350 geschrieben und damit zugleich eine Kreuzprobe gegen
  `adresstext.rs`; es fand denselben Fehler nach 28 000 Läufen. Sechs
  Saaten.
- **Jedes Ziel hat jetzt einen Korpus:** Für `credit`, `inferenzantwort`,
  `inferenzauftrag`, `knoten_metadaten` und `segment` lag keiner (der
  Regressionslauf meldete sie als „ohne Korpus“, und libFuzzer brach beim
  fehlenden Verzeichnis ab). Aus den Arbeitskorpora der Runde verdichtet
  (`-merge=1`) und nach `korpuskappen.py` auf höchstens 25 je Ziel gekappt,
  zusammen rund 28 KB. Der Regressionslauf sieht 257 Eingaben, 63 lesen
  sich vollständig (vorher 178 und 43).

### v0.68.3 (2026-11-12): Ein Fuzz-Ziel für den Adresstext

- **Neues Ziel `adresstext`** (CLIENT 7.15), in `tests/fuzzziele/mod.rs`
  für Fuzzer und stabilen Regressionslauf zugleich: Was `aus_text`
  annimmt, ist bis auf Großschreibung und Leerraum die kanonische Form
  von `als_text` und liest sich zur selben Adresse zurück; gemischte
  Schreibung wird nie angenommen (BIP-350). 64 Hexzeichen bleiben die
  erlaubte zweite Form. Startkorpus mit gültigem, großem, gemischtem und
  hexadezimalem Text, anderem Netz, falscher Prüfsumme und einem Text
  mit gesetzten Füllbits und gültiger Prüfsumme.
- Nachgesehen, nicht geändert: `zu_acht` verlangt genullte Füllbits.
  Gegenprobe: Ohne diese Bedingung wird der Regressionslauf an zwei
  Stellen rot (Korpus und Mutationsrunde).
- ⚠️ Der Fuzzer selbst (`cargo +nightly fuzz run adresstext`) braucht
  `libfuzzer-sys`, das nicht im Vorrat liegt; gelaufen ist der stabile
  Teil. Die Sperrdatei des Fuzz-Pakets nennt jetzt die geltende Fassung.
- **EIP-2333 vollständig:** Zu Testfall 0 kommen die Fälle 1 bis 3 der
  Norm (kurze Saaten, Großbuchstaben im Hex, der höchste Index
  2³² − 1, Index 42), Hauptschlüssel und Kind je in Dezimal wie dort.
- Proben: 379 grün, Clippy sauber.

### v0.68.2 (2026-11-11): Die Mindestzeichner erschöpfend geprüft

- `mehrheit_der_uebrigen_und_nie_weniger_als_zwei` prüft jetzt jede
  Mitgliederzahl bis 100 000: nie unter zwei, immer mehr als die Hälfte
  der Übrigen, und einer weniger wäre es nicht mehr. Vorher vier Beispiele.
- `myl-types` 0.68.2.

### v0.68.1 (2026-11-09): Die Bytes eines Schlüssels für den Keystore

- `BlsSecretKey::geheime_bytes` und `aus_geheimen_bytes`, nur für einen Keystore
  nach EIP-2335; der Rückweg weist ungültige Werte ab.

### v0.68.0 (2026-11-08): Adressen als Text, und der Pfad zum Konto

- ⚑ **`adresstext`** (neu): bech32m nach BIP-350 mit einem Präfix je Netz,
  `myl1…` im Hauptnetz und `tmyl1…` in jedem Testnetz. Gespeichert und
  signiert wird weiter die Bytefolge. Eine Adresse eines anderen Netzes ist
  ein eigener Fehler und geht nie durch; 64 Hexzeichen gehen weiter.
- ⚑ **`BlsSecretKey::aus_seed_und_pfad`** (EIP-2333 und EIP-2334):
  `m/12381/778976/<konto>/0`. **`aus_ausgangsmaterial`** nimmt 64 Bytes als
  Seed und 32 Bytes wie bisher. ⚠️ Adressen aus Wörtern sind damit neu: Die
  Spielgeld-Wallets der Probekette bekommen andere Adressen.
- Proben: die Vektoren aus BIP-350 und Testfall 0 aus EIP-2333, jeder einzelne
  Tippfehler je Stelle und Zeichen, ein anderes Netz, Füllbits.
- Kommentare nennen keine fremden Projekte mehr.

### v0.67.0 (2026-11-05): Die Prompt-Länge in der Segmentkennung

- ⚑ **`prompt_laenge(id)`**: die Bytes 16 bis 23 einer Segmentkennung, die
  der Koordinator für jedes Segment einer Sitzung gleich setzt; null heisst
  unbekannt. Ab ihr ist jede Position erzeugt, und der Prüfer prüft dort
  die Wahl des Tokens.
- **`Verlauffehler::Promptlaenge`** (angehängt): `verlauf_pruefen` weist
  einen Verlauf ab, dessen Segmente verschiedene Längen nennen. Test
  `die_prompt_laenge_steht_in_der_kennung`.

### v0.66.0 (2026-11-05): Die Spurablage in Stücken über die Ortsleitung

- **`Relaisfrage::SpurenAblegenTeil`** (angehängt) und
  `relais::ABLAGE_STUECK_BYTES`: Eine Ablage, die nicht in eine Nachricht
  passt, geht in Stücken mit Grösse und Abdruck der ganzen. Bis hierher
  wurde sie gar nicht abgelegt.

### v0.65.0 (2026-11-05): Die Spurablage trägt ihr unterschriebenes Bündel

- ⛔️ **`Spurablage::buendel`** (angehängt): das unterschriebene Bündel,
  dessen Wurzel die Ablage trägt. Der Empfänger prüft seine
  Gesamtunterschrift gegen die Mitglieder des Pods; ohne sie konnte jede
  Gegenstelle mit stimmigen, erfundenen Ablagen die echte verdrängen.

### v0.64.0 (2026-11-04): Der Historienbaum lässt sich kürzen

- ⚑ **`Historienbaum::kuerzen(n)`** für das Zurückrollen eines Knotens bis
  zum endgültigen Prüfpunkt: Die oberen Knoten bleiben, soweit sie
  vollendete Gruppen unter `n` decken, die Blätter der angefangenen Gruppe
  kommen aus ihr oder aus der zuletzt vollendeten, die der Baum dafür jetzt
  behält (`vorige`, eine Gruppe Blatt-Hashes). Tiefer zurück und über die
  eigene Länge hinaus geht es nicht (`false`, nichts geändert).
- Test: Gekürzt auf jede Länge bis eine Gruppe zurück gleicht der Baum
  einem, der nur so weit angehängt hat, in Historie und Beweisen, und weiter
  angehängt wieder dem langen.

### v0.63.0 (2026-11-03): Schwellen-BLS für eine Saat, die keiner mahlen kann

Entscheidung des Projektinhabers nach scharfer Prüfung: Die Saat der Epoche
wird eine Schwellensignatur des Stimmsatzes. Hier steht die Kryptographie,
ohne `unsafe` und ohne neue Abhängigkeit.

- ⚑ **`skalar`**: der Skalarkörper von BLS12-381 in Montgomery-Form, in
  konstanter Zeit (Maske statt Verzweigung, Inverses über den festen
  Exponenten `r − 2`). `blst` hat diese Rechnung nur hinter `unsafe`. 📌
  Geprüft gegen `blst` über den Gruppenhomomorphismus (`pk(a + b)`,
  `pk(a · b)`), die Konstanten aus ihrer Definition nachgerechnet.
- ⚑ **`sitze`**: Einsatz ganzzahlig auf Sitze (Vorlage Swiper), immer
  abgerundet, also gewinnt ein Angreifer durch Runden nichts. Zusagen,
  erschöpfend über alle Teilmengen geprüft: unter der Hälfte des Einsatzes
  nie die Schwelle, ab zwei Dritteln immer.
- ⚑ **`schwelle`**: Polynom (deterministisch aus Geheimnis und Kontext),
  Feldman-Bindungen, Lagrange, Zusammensetzen der Signatur. Das Ergebnis
  besteht das gewöhnliche `verify` gegen den Gruppenschlüssel, und jede
  Teilmenge über der Schwelle ergibt dieselben Bytes. ⛔️ **Kenntnisnachweis
  Pflicht**: Ohne ihn hebt ein Austeiler, der die ehrlichen Bindungen zuerst
  sieht, deren Summe auf und kennt den Gruppenschlüssel; zensiert ein fester
  Erzeuger dann die Beschwerden, kennt er jede künftige Saat. Der Angriff
  steht als Test.
- ⚑ **`anteilchiffre`**: gehashtes ElGamal über ristretto255 für die Werte
  je Sitz. 📌 Nicht über G1 wie zuerst geplant: Entschlüsseln heisst, einen
  geheimen Skalar mit einem fremden Punkt zu multiplizieren, und das bietet
  `blst` nur hinter `unsafe` oder über die Mehrfachskalierung, die nicht in
  konstanter Zeit läuft. `curve25519-dalek` liegt schon im Lager.
- 23 neue Tests; die Mehrfachskalierung bekommt nur öffentliche Zahlen.

### v0.62.1 (2026-10-30): Die Seitenablage baut unter Windows

- 📌 **CI zu `d5fa129` rot unter Windows** (kalter Klon, Klient, Kerne):
  Die Seitenablage des Zustandsbaums las und schrieb über
  `std::os::unix::fs::FileExt`, ungeschützt; `myl-types` und damit alles
  darüber baute unter Windows nicht.
- ⚑ **Lesen und Schreiben an fester Stelle je System**: unter Unix
  `read_exact_at` und `write_all_at`, unter Windows `seek_read` und
  `seek_write` in einer Schleife (beide dürfen weniger liefern als
  verlangt; null heisst Dateiende oder nichts geschrieben). Beides ohne
  gemeinsamen Dateizeiger. Der Windows-Zweig ist hier nicht gebaut (kein
  Ziel installiert); belegt wird er von der CI.

### v0.62.0 (2026-10-30): Der Zustandsbaum auf der Platte

Punkt 1 der Festlegung vom 2026-10-29.

- ⚑ **`Zustandsbaum::mit_ablage`**: Teilbäume unterhalb einer Tiefe, die mit
  der Zahl der Einträge wächst (rund 128 Einträge je Seite), liegen als
  Seiten in einer Datei (`Seitenablage`: Grössenklassen ab 256 Bytes, freie
  Plätze wiederverwendet); im Speicher steht der obere Baum, an jeder
  ausgelagerten Stelle `Knoten::Ausgelagert { seite, hash }`. Vor jedem
  Zugriff wird der Pfad eingelagert (beim Zeugen eines entfernten
  Schlüssels auch die Geschwister), nach jeder Wurzel werden genau die
  eingelagerten Seiten und berührten Pfade wieder ausgelagert (O(k ·
  Tiefe), nicht über den ganzen Baum); eine unveränderte Seite wird
  wiederverwendet. Auch während grosser Änderungsfolgen (erster Bau)
  zwischendurch, alle 65 536 Pfade.
- ⚑ **Gehasht wird wie zuvor**: gleiche Wurzel, gleiche Beweise, Byte für
  Byte gleiche Zeugen, gleich, was wo liegt. Die Datei ist ein
  Zwischenspeicher (der Zustand wird beim Start hergeleitet), braucht also
  keine Absturzsicherheit.
- ⛔️ Die Marken einer Seite (4 ausgelagert, 5 Zweig mit Hash) liest nur die
  eigene Ablage; in einem Zeugen werden sie abgewiesen, dort wird jeder
  Hash selbst gerechnet. Eine Kopie eines ausgelagerten Baums liegt ganz im
  Speicher (die Seiten gehören dem Original). `wurzel_gerechnet` liest die
  Wurzel ohne Kopie, `knoten_im_speicher` für Angaben.
- 📌 Erste Fassung ohne Hashes in den Seiten: Jede eingelagerte Seite wurde
  ganz neu gehasht, ein Block mit 2000 Überweisungen bei einer Million
  Konten brauchte 272 statt 34 ms; mit Hashes 76 ms.
- Gemessen (Release, eine Million Konten, mit zählendem Allokator):
  Baumknoten im Speicher 16 383 statt 2,88 Mio.; belegt 183 statt 380 MB
  (der Rest sind die Konten selbst); RSS fällt kaum (macOS behält
  freigegebenen Speicher). Block mit Zeugen 76 statt 34 ms, erster Bau
  10 statt 4 s.
- Tests `ausgelagert_rechnet_wie_im_speicher` (30 Runden gegen den Baum im
  Speicher: Wurzel, Werte, Beweise, Zeuge Byte für Byte; Kopie; nach dem
  Entfernen aller Einträge keine belegte Seite) und
  `eine_seitenmarke_ist_kein_zeuge`.

### v0.61.0 (2026-10-29): Ein Zeuge wird nur kanonisch gelesen

- ⛔️ **`Teilbaum::aus_bytes` liest nur Kanonisches**: kein Zweig über zwei
  Leeren oder über Leerem und einem Blatt, kein gekürzter Knoten mit dem
  Hash des Leeren. Ein solcher Knoten kostete im Draht zwei Bytes und im
  Speicher ein Vielfaches, bevor die Wurzel ihn verwerfen könnte.
- ⛔️ **`TEILBAUM_KNOTEN_HOECHSTENS`** (2²¹): Zweige mit leerem Geschwister
  bleiben kanonisch und kosten zwei Bytes je Ebene; die Schranke bindet den
  Speicher an die Zahl der Knoten. Ein ehrlicher Zeuge hat bei einer
  Milliarde Einträgen und 8000 berührten rund eine halbe Million.
- Test `unkanonisches_wird_nicht_gelesen`; 344 Tests grün, Clippy sauber.

### v0.60.0 (2026-10-29): Der Teilbaum als Zeuge

- ⚑ **`Zustandsbaum::teilbaum(schluessel, entfernt)`** (zustandslose
  Validierung, Festlegung des Projektinhabers vom 2026-10-29): ein
  **`Teilbaum`** über die Pfade einiger Schlüssel, alles daneben als Hash;
  gemeinsame obere Pfade stehen einmal darin. Er hat dieselbe Wurzel wie der
  volle Baum; `lesen` und `setzen` gehen auf seinen Pfaden, und die neue
  Wurzel ist die des vollen Baums nach denselben Änderungen. Ein Zugriff
  daneben ist `Ausserhalb` und ändert nichts. Kodierung `als_bytes` und
  `aus_bytes` (höchstens 256 tief, kein Rest).
- ⚑ **Gekürzt wird nur ein Zweig, nie ein Blatt**, und beim Entfernen darf
  kein gekürzter Knoten neben Leerem stehen bleiben: Der Hash eines
  einzelnen Blatts, als gekürzter Zweig ausgegeben, gäbe dieselbe
  Vorwurzel, fiele aber nicht zusammen, wo der volle Baum es tut. Prüfer und
  volle Knoten kämen zu verschiedenen Wurzeln. Deshalb öffnet der Zeuge
  neben dem Pfad eines entfernten Schlüssels den Zweig eine Ebene weit; ein
  geöffneter Zweig ist über die getrennten Hash-Domänen als Zweig belegt
  und hat im kanonischen Baum mindestens zwei Einträge.
- 📌 **Erst entscheiden, dann ändern**: Die erste Fassung von
  `Teilbaum::setzen` sicherte den ganzen Teilbaum vor jeder Änderung; bei
  4000 Änderungen 8 s je Block. Jetzt entscheidet ein Trockenlauf über den
  Pfad in O(Tiefe), danach wird ohne Kopie geändert: 29 ms.
- Tests `der_zeuge_traegt_wie_der_volle_baum`,
  `ein_als_zweig_getarntes_blatt_faellt_auf`,
  `der_zeuge_haelt_auch_gemischten_runden_stand` (40 Runden aus Setzen,
  Neuanlegen und Entfernen); 343 Tests grün, Clippy sauber.

### v0.59.0 (2026-10-29): Der Zustandsbaum

- ⚑ **`zustandsbaum::Zustandsbaum`** (Skalierung, Festlegung des
  Projektinhabers vom 2026-10-29): ein binärer, dünn besetzter Merkle-Baum über
  256-Bit-Schlüssel. Ein Teilbaum mit genau einem Eintrag ist dieser
  Eintrag; die Wurzel hängt nur an der Menge, nicht an der Folge der
  Änderungen. Zweige merken ihren Hash und rechnen erst bei
  `wurzel()` nach, was ein Block mehrfach berührt, wird einmal gehasht.
  `Baumbeweis` für Vorhandensein und Fehlen; `wurzel_von` als Gegenprobe
  ohne Baum.
- Gemessen (Release): eine Million Einträge, 2000 Änderungen samt Wurzel
  11 ms; Beweistiefe 24.
- Tests `leer_und_ein_eintrag`, `die_wurzel_haengt_nur_an_der_menge`,
  `beweise_fuer_vorhandene_und_fehlende`; 340 Tests grün.

### v0.58.0 (2026-10-29): Transaktionen gebündelt über die Relaisleitung

- **`Relaisfrage::Transaktionen`** (angehängt), höchstens
  `TRANSAKTIONEN_JE_FRAGE` (512): viele Transaktionen in einer Frage; der
  Knoten prüft sie als Stapel. Wie ein Gateway viele Nutzer bündelt.

### v0.57.0 (2026-10-29): Der Differenzbeweis zweier Zwillinge

- ⚑ **`Differenzbeweis`** (Whitepaper 6.4 und 6.6, Festlegung des
  Projektinhabers vom 2026-10-29): zwei `Differenzseite`n zu derselben
  Kennung, je mit dem Ausgabenzeugnis und seinem Beweis gegen die
  Ausgabenwurzel und mit dem Segmentzeugnis und seinem Beweis gegen
  `segments_root` (das legt die Stelle im Bündel fest).
  `differenzseite` baut eine Seite aus den Blättern eines Bündels,
  `differenz_pruefen` prüft beide gegen die Wurzeln und liefert die Stelle
  in jedem Bündel. Gleiche Blätter sind keine Differenz. Der Beweis
  verortet die Abweichung und grenzt den Streit auf eine Stelle ein;
  wer ihn meldet, muss niemand glauben.
- `Relaisfrage::DifferenzMelden` (angehängt).
- Test `ein_differenzbeweis_verortet_die_abweichung`; 337 Tests grün.

### v0.56.0 (2026-10-29): Die Tokens in der Ablage, der Verlauf für das Nachrechnen

- ⚑ **`Spurablage::eingaben`** (angehängt, parallel zu `eintraege`): je
  Segment die Nutzlast seines Eingangs, das Token als zwei `i16`, vier
  Bytes. Aktivierungen bleiben draussen. Leer heisst: eine Ablage ohne
  Tokens (ältere Fassung); sie beantwortet Spuranfragen wie bisher, aber
  keine Verläufe.
- **`Spurablage::verlauf`**: zu einem gezogenen Segment alle Segmente
  derselben Sitzung bis zu ihm, nach Position geordnet, jedes mit Beweis
  gegen dieselbe Spurwurzel und mit seinem Token.
- **`verlauf_pruefen`**: jede Lieferung trägt, eine Sitzung, Positionen
  lückenlos ab null bis zum gezogenen Segment, und der Hash jedes Tokens ist
  der erste Eintrag seiner Spur. Ergebnis sind die Tokens; ein Pod kann so
  keine anderen unterschieben als die, über die er gerechnet hat. Fehler
  als `Verlauffehler`.
- Dazu `sitzung_und_position`, `token_aus_eingabe`, `eingabe_aus_bytes`.
- Test `der_verlauf_liefert_die_tokens_bis_zum_gezogenen_segment`; 318 Tests
  grün.

### v0.55.0 (2026-10-28): Die Ausgabenwurzel für Stufe 1

- ⚑ **`PoIBundle.ausgabenwurzel`** (angehängt; Whitepaper 3.4, Festlegung
  des Projektinhabers vom 2026-10-28): Merkle-Wurzel über Kennung, Eingang
  und letzte Ausgabe je Segment (`Ausgabenzeugnis`, `ausgabenwurzel`),
  **nach Kennung geordnet**. Zwei Zwillingspods, die dieselben Segmente
  gleich gerechnet haben, tragen dieselbe, gleich in welcher Folge sie
  abschlossen; daran vergütet die Kette (NODE 0.77.0). `segments_root`
  taugt dafür nicht, weil sie der Folge des Abschlusses folgt. Null heisst:
  keine. `poi_botschaft::bundle_message` hängt sie an, sobald sie nicht
  null ist; die Felder davor haben feste Länge, die Botschaft ist also
  eindeutig, und wer die Wurzel nach dem Unterschreiben ändert oder
  streicht, macht das Aggregat ungültig.
- **`relais::Podeintrag.zwilling`** (angehängt): der Pod, der dieselben
  Segmente rechnet, aus denselben Paaren, nach denen die Kette vergütet.
- Proben `die_ausgabenwurzel_ist_von_der_reihenfolge_frei` (Gegenproben:
  anderer Ein- oder Ausgang, andere Kennung, ein Segment weniger) und
  `die_botschaft_traegt_die_ausgabenwurzel`. ⚠️ Das Format des Bündels und
  des Podbilds ändert sich; der Fuzz-Korpus `poi_buendel` läuft weiter
  durch, seine alten Einträge sind keine gültigen Bündel mehr.
- ⚑ **Übernahme durch die Reserve** (Whitepaper 6.8, Festlegung des
  Projektinhabers vom 2026-10-28): `PoIBundle.vertreter` (angehängt), je
  Position das Reservemitglied, das sie übernahm; `bundle_message` hängt die
  Liste hinter einer eigenen Marke an, sobald sie nicht leer ist (die
  Folge aus Wurzel und Vertretern bleibt so eindeutig lesbar).
  `relais::Podeintrag.reserve` (angehängt) nennt dem Ortsdienst die
  Reserve; `relais::Relaisfrage::Uebernahme` (angehängt) bittet über die
  Relaisleitung ein Reservemitglied, eine Position zu übernehmen.
- ⚑ **Die Spur liegt bei allen Mitgliedern** (Stufe 2, Whitepaper 3.5.2
  und 6.4): `Spurablage` (Epoche, Pod, `segments_root`, je Segment Zeugnis
  und Spur in Bündelfolge) mit `antwort`, die auf eine `Spuranfrage` Zeugnis,
  Merkle-Beweis gegen `segments_root` und Spur liefert (`None`, wenn die
  Anfrage nicht passt oder die Ablage ihre Wurzel nicht ergibt).
  `lieferung_pruefen` mit `Lieferfehler` ist die eine Prüfung einer
  Lieferung: Index, Blattzahl gleich der Segmentzahl des Bündels, Beweis
  gegen die unterschriebene Wurzel, Spur gleich der bezeugten Spurwurzel.
  `relais::Relaisfrage::SpurenAblegen` (angehängt) reicht eine Ablage an
  den Knoten eines Mitglieds. Probe `eine_abgelegte_spur_traegt_gegen_die_wurzel` mit
  Gegenproben (falscher Index, falsche Blattzahl, fremde Wurzel, andere
  Spur, fremder Pod, fehlender Index, Ablage mit falscher Wurzel).
- `myl-types` 0.55.0. 335 Tests grün, Clippy sauber.

### v0.54.0 (2026-10-28): Die Zeitprobe mit Saat

- ⚑ `zeitprobe::anfrage_mit_saat`: Die Anfrage trägt eine Saat des
  Messenden (32 Byte); die Tür liest sie mit `als_anfrage_voll` (4, 8 oder
  40 Bytes nach der Marke). Anlass Fund 669: Ohne frische Eingabe war der
  Abdruck für dieselbe Anfrage immer derselbe und liess sich vorrechnen.
- `zeitprobe::fragen_mit_saat` und `zeitprobe::antwortnachricht`: die
  Nachricht, über die das gemessene Mitglied seine Antwort unterschreibt
  (Saat, Positionen, Abdruck, mit eigener Domäne).
- `myl-types` 0.54.0. 332 Tests grün, Clippy sauber.

### v0.53.0 (2026-10-28): Stapelprüfung der Unterschriften

- ⚑ `bls::verify_batch`: viele Einzelsignaturen über je eigene Nachrichten
  in einem Aufruf (`blst` `verify_multiple_aggregate_signatures`), mit
  Zufallsskalaren von 64 Bit aus `RandomState` der Standardbibliothek, die
  das Betriebssystem schlüsselt (keine neue Kiste, kein `unsafe`). `true`
  heisst: jede trägt, bis auf 2⁻⁶⁴; `false`: mindestens eine nicht, oder
  etwas ist nicht dekodierbar.
- Gemessen (M5 Pro): rund 90 µs je Signatur samt Dekodieren gegen rund
  470 µs mit `verify` je Signatur.
- Probe `die_stapelpruefung_faellt_mit_einer_falschen_signatur`
  (vertauschte Signaturen, fremde Nachricht, leer, ungleich lang).
- `examples/pruefrate.rs` (nicht ausgeliefert): misst Einzel- gegen
  Stapelprüfung auf der eigenen Maschine (`cargo run --release --example
  pruefrate -- 1000`); hier 452 gegen 87 µs je Unterschrift auf 15 Fäden.
  Für das Ziel des Grundpreises zählt die Prüfrate der kleinsten
  zugelassenen Maschine.
- 332 Tests grün, Clippy sauber.

### v0.52.0 (2026-10-27): Gebühren in der Kontoauskunft

- `relais::Kontostand` trägt `grundpreis_je_byte`, `bekannt` und
  `aufschlag_konto`, damit eine Wallet die Gebühr vor dem Unterschreiben
  zeigen kann. Ändert die Kodierung der Antwort.
- 331 Tests grün.

### v0.51.0 (2026-10-27): Die Zeitprobe mit Grenze

- `zeitprobe::anfrage_mit_grenze`, `als_anfrage_mit_grenze`,
  `fragen_mit_grenze`: dazu vier Bytes, nach wie vielen Millisekunden der
  Shard aufhört (Fund 646, NODE 0.68.0). Die alte Form mit vier Bytes bleibt
  lesbar; ein Anhängsel macht beide ungültig.
- `myl-types` 0.51.0. 331 Tests grün, Clippy sauber.

### v0.50.1 (2026-10-26): Fuzz-Ziele für die lokalen Leitungen und die Vollmacht; Mutationen auf stable

- Fünf neue Ziele in `tests/fuzzziele/mod.rs` (und je ein libfuzzer-Ziel
  unter `fuzz/`): `ortsfrage`, `ortsantwort`, `relaisfrage`,
  `relaisantwort`, `vollmacht`. Alles, was über eine Leitung oder durch die
  Tür kommt, steht damit unter dem Prädikat der Kanonizität (Angriffsklassen
  A16 und A20 in `SIMULATION/Sicherheitsaudit.md`). Startkorpus aus
  gültigen Kodierungen der echten Typen, 20 Saaten, alle kanonisch; 18
  Ziele.
- ⚑ **`mutationen_der_saat_bleiben_kanonisch`** (`tests/fuzzkorpus.rs`):
  Jede Korpuseingabe wird mit einem reproduzierbaren Würfel tausendfach
  verändert (Bit kippen, Byte setzen, kürzen, verlängern), und jede
  Mutation muss unlesbar oder kanonisch sein. Der Fuzzer braucht Nightly
  und `libfuzzer-sys`, das nicht im Offline-Lager liegt; diese Probe läuft
  in jedem `cargo test`. Gemessen: 163 000 Mutationen, 9 514 lesbar, alle
  kanonisch, kein Fund. Das Prädikat selbst hat seine Gegenprobe
  (`das_praedikat_findet_eine_nicht_kanonische_kodierung`).
- `myl-types` 0.50.1.

### v0.50.0 (2026-10-26): Die Relaisleitung zwischen Knoten und Koordinator

- `relais.rs` (neu): `Relaisfrage` (Podbild, Shard), `Relaisantwort`,
  `Podbild` mit Pods und Mitgliedern in Shardreihenfolge (Netzadresse,
  Ebenenbereich), `fragen` (blockierend, Rahmen mit Ausweis wie die
  Ortsleitung), `ausweis_lesen` (64 Hexzeichen). Größengrenze wie zwischen
  zwei Knoten. Proben: Hin und zurück, Anhängsel abgewiesen, Ausweis mit
  falscher Länge abgewiesen.
- Dazu `Relaisfrage::BuendelEinreichen` (ein unterschriebenes PoI-Bündel
  für den Koordinator des Pods) und `Relaisantwort::Erledigt`, angehängt.
- Dazu `Relaisfrage::Konto` (Antwort `Kontostand`: Höhe, Epoche,
  Guthaben, Nonce, Credits, Netzwert, Konto des Knotens) und
  `Relaisfrage::Transaktion` für ein Wallet, das selbst unterschreibt.
- `myl-types` 0.50.0.

### v0.49.0 (2026-10-24): Die Empfängerliste eines Sitzungskontrakts steht nur noch als Wurzel auf der Kette

⛔️ **Konsensänderung des Formats:** `Sitzungskontrakt` und `Vorhaben`
kodieren anders, damit jede Kontraktadresse und jede Ausgabe. Die
Probenetze werden gemeinsam gehoben; ein Produktivnetz bräuchte eine
Aktivierungshöhe, und es gibt noch keinen produktiven Kontrakt.

- ⚑ **`Sitzungskontrakt::empfaenger` wird `empfaenger_wurzel`**: die
  Merkle-Wurzel über die sortierte Liste (`empfaengerwurzel`), null für die
  leere. Bis hierher stand die Liste selbst im Kontrakt und damit im
  Kettenzustand: lesbar für jeden, und dazu abtastbar, weil eine abgelehnte
  Zahlung nichts kostet. Wer die Empfänger kannte, wusste, mit wem der
  Inhaber Geschäfte macht. Der Konstruktor nimmt weiter die sortierte Liste
  und prüft sie wie bisher.
- **`Vorhaben::empfaenger_beweis`**: der Merkle-Beweis für genau diesen
  Empfänger (`empfaengerbeweis` baut ihn aus der Liste, die der Inhaber
  hält; `kein_beweis` belegt nichts). `zahlt_an` prüft ihn gegen die Wurzel;
  eine Ablehnung sagt nur noch „für diese Adresse gibt es keinen Beweis“.
- **`pruefe_zugang`**: wie `pruefe`, ohne den Empfänger, für eine Tür, die
  nur nach dem Zugang fragt und nichts bucht.
- **`Vollmacht::empfaengerbeweise`**: Der Inhaber hängt die Beweise für die
  Knoten an, die bei ihm abrechnen sollen (`mit_empfaengerbeweis`,
  `empfaengerbeweis`); ausserhalb der Unterschriftenkette, denn ein Beweis
  prüft sich selbst gegen die Wurzel. Höchstens 16 je Vollmacht, eine
  längere liest `aus_bearer` nicht.
- **Belege:** neu `die_empfaenger_stehen_nicht_im_kontrakt` (keine
  Empfängeradresse in den Bytes des Kontrakts),
  `ein_beweis_aus_einer_anderen_liste_belegt_nichts`,
  `die_zugangspruefung_fragt_nicht_nach_dem_empfaenger`,
  `empfaengerbeweise_reisen_mit_und_sind_gedeckelt`; die Positivliste prüft
  jetzt Beweise. Gegenproben: ohne Beweisprüfung fünf Tests rot, ein Zugang,
  der den Empfänger prüft, rot, ohne Deckel rot, die Liste gehasht statt als
  Merkle-Wurzel rot. 311 Tests grün.

### v0.48.0 (2026-10-24): Historienwurzel, Ziehung der Archivknoten, Reed-Solomon-Teile der Geschichte

Für die Archivknoten (Festlegung des Projektinhabers vom 2026-10-23:
„absolut bulletproof gegen Angriffe und Totalausfall“). Drei neue Module,
alle im Konsenspfad und deshalb in der Gleitkommaprüfung gelistet.

- ⚑ **`historie`** (Stufe A1): ein Merkle Mountain Range über die
  Blockhashes, mit getrennten Domänen für Blatt, Knoten, Gipfel und Wurzel;
  die Wurzel bindet die Blattzahl. `Historie` (Blattzahl und Gipfel) steht im
  Zustand, `Beweis` prüft eine Stelle gegen eine Wurzel. `Historienbaum`
  hält die Knoten ab Stufe zehn (rund 64 Byte je 1024 Blöcke) und rechnet
  darunter aus den Blättern einer Gruppe. Neu am 2026-10-24:
  **`beweis_bei` gegen eine frühere Länge**; wer nachlädt, prüft gegen die
  Historie seiner Basis, die kürzer ist als die des Liefernden. Ohne
  gespeicherte alte Gipfel: Jeder Gipfel und jedes Geschwister einer
  früheren Länge ist ein vollständiger Teilbaum. Probe: jede Länge bis 150,
  jede Stelle, gleich der Referenz; eine verfälschte Gruppe ergibt keinen
  Beweis.
- ⚑ **`archivwahl`** (Stufe A3): sieben Kopien über die Zonen verteilt (je
  Zone nach Los, reihum), 64 Splitter getrennt gelost und ohne die Kopien,
  teilnehmen nur nach einer Wartezeit; unter sieben Berechtigten behält
  jeder alles. `nachruecken` füllt zuerst eine fehlende Zone. 📌 Nicht „jeder
  mit Wahrscheinlichkeit k/N“: Bei einem Erwartungswert von fünf bliebe etwa
  jede 150. Periode leer. Neue Rolle `Halter`.
- ⚑ **`archivteile`** (Stufe A7): je Gruppe von 1024 Höhen 32 Daten- und 32
  Paritätsteile (Cauchy über GF(2⁸), `erasure`), Gruppenwurzel über die 64
  Teile, Teilwurzel über die Gruppen eines Abschnitts, `Teilbeweis` mit zwei
  Pfaden. Probe: aus beliebigen 32 von 64 kommt die Gruppe zurück (204
  Auswahlen), aus 31 nicht. 📌 **Die Gegenprobe zeigte eine Lücke:** Die
  Prüfung, dass hinter dem letzten Block nur Auffüllung steht, hatte keinen
  Fall; jetzt einer mit verfälschter Auffüllung.
- **Proben:** 324 grün (vorher 298), Gegenproben je Prüfung rot. Dazu
  zwei Stellen, die Clippy mit `-D warnings` meldet (`chunks_exact` in
  `historie`, ein überflüssiges `clone` in einer Probe), behoben.

### v0.47.0 (2026-10-23): Geheimdateien mit Rechten ab dem ersten Byte; ein Ausweis für die Shardtür (Funde 607, 611)

Aus dem Sicherheitsaudit vom 2026-10-23.

- ⚑ **Neu: `geheimdatei::schreiben`** (Fund 607). Knotenidentität
  (`myl-net`) und Validatorschlüssel (`myl-node`) wurden mit `fs::write`
  angelegt und **danach** auf `0600` gesetzt; dazwischen lag der Schlüssel
  mit den Vorgaberechten (meist `0644`) da, lesbar für jeden auf dem
  Rechner. `ortsleitung::schluessel_ablegen` machte es richtig und sagte
  warum, die beiden anderen hatten es nicht gelesen. Jetzt eine Stelle für
  alle drei: Zwischendatei frisch (`create_new`) und mit `0600` **angelegt**,
  auf die Platte gebracht, dann umbenannt; eine liegengebliebene
  Zwischendatei mit alten Rechten wird nicht weiterbenutzt.
  **Gegenprobe:** Mit dem alten Muster meldet der Test „die Zwischendatei
  lag mit 644 offen“.
- ⚑ **Die Shardtür verlangt einen Ausweis** (Fund 611):
  `zeitprobe::rahmen_senden_mit_ausweis` und
  `rahmen_empfangen_mit_ausweis`, 32 Bytes vor der Länge, in
  gleichbleibender Zeit verglichen; `zeitprobe::fragen` nimmt den Ausweis
  mit. Wer ihn nicht hat, bringt die Tür nicht dazu, die Länge zu lesen.
  **Gegenprobe:** ein falscher Ausweis vor einer angekündigten Länge von
  vier Gigabyte wird als „falscher Ausweis“ abgewiesen.
- Belege: Clippy (`-D warnings`) und alle Tests grün (290 in der
  Bibliothek).

### v0.46.1 (2026-10-22): Eine Werkzeugkette für alle Kisten

- `rust-version` auf 1.99 in `myl-types`; die Werkzeugkette steht jetzt einmal,
  in `rust-toolchain.toml` (1.99.0), und die CI baut mit genau ihr statt mit
  einem wechselnden `stable` und zwei Mindestfassungen (1.85 und 1.88).
  ⚑ **Dazu Code, und zwar mit Absicht:** Mit `rust-version = "1.99"` gibt Clippy
  zwei Regeln frei, die es bei 1.85 zurückhielt (`manual_is_multiple_of`,
  `chunks_exact` mit fester Größe). Festlegung des Projektinhabers:
  umschreiben, nicht abschalten. Hier: `merkle.rs` 2 Zeilen.
  `x % n == 0` wird `x.is_multiple_of(n)`, `chunks_exact(N)` wird
  `as_chunks::<N>()`. Für `n ≠ 0` bitgleich; jede Stelle mit variablem
  Teiler ist einzeln angesehen und vorher gegen null geschützt (bei
  `is_multiple_of(0)` stünde `x == 0`, wo `x % 0` abbricht).
- **Belege:** `cargo metadata --locked --offline` gegen den Vorrat in jeder
  Kiste; die Wache der CI hält Fassung und Werkzeugkette zusammen. Nach dem
  Umschreiben: Clippy mit `-D warnings` still (die Kerne über alle vier
  Merkmale), `cargo test` rc=0 in allen zehn berührten Kisten (die Kerne auch
  mit `cpu-simd`), Konformität mit `sparrow-0.6b-int8` 55/55, die vier
  Abdrücke unverändert (`cb696efd3817e575` über 24 Vektoren), Gleitkomma-Audit
  grün.

### v0.46.0 (2026-10-22): Podmodell, Fristmeldung, Zeitprobe

Stufe 4 des Dispatchers, abgeschlossen mit CONSENSUS v0.50.0 und NODE
v0.52.0.

- `podmodell::Podmodell` (neu): Abdruck, Ebenenzahl und Kopf in Platz und
  Zeit, eines je Netz; es steht im Kettenzustand.
- `Kapazitaetszusage::pruefen_im_netz`: nur das Podmodell, höchstens alle
  Ebenen samt Kopf, ein gehaltener Bereich innerhalb der Ebenen. Neue
  Fehler `ModellNichtImNetz`, `ZuVieleEbenen`, `GehaltenAusserhalb`.
- `fristmeldung::{Fristmeldung, Fristzeugnis}` (neu): Jedes Zeugnis ist die
  eigene, unterschriebene Messung eines Pod-Mitglieds (Rolle
  `PodMitglied`, Trennstring `MYELITH_FRISTZEUGNIS_v1`).
- `gegenzeichnung::mindestzeichner` (neu, aus `myl-pod` hierher): Pod und
  Kette rechnen dieselbe Mehrheit.
- `zeitprobe` (neu): Marke, Rahmen und Klient der Zeitprobe an der Tür
  eines Shards, damit der Knoten sie stellen kann, ohne `myl-pod`
  einzubinden; der Rahmen der Shardtür kommt seither von hier.
- **Belege:** neue Proben zur Zusage gegen das Podmodell, zum Zeugnis, zur
  Mehrheit und zur Zeitprobe über eine echte Verbindung; `cargo test`
  rc=0.

### v0.45.0 (2026-10-22): Die Zusage nennt ihre Modelle

Stufe 4 des Dispatchers, Paket P4 (Festlegungen E1 bis E3 und E6 des
Projektinhabers vom 2026-10-21). Bisher sagte eine Kapazitätszusage nur,
wie viele Bytes ein Knoten hält. Für die Verteilung der Ebenen in einem Pod
fehlte, wie viele Ebenen eines Modells er tragen kann und wie schnell er sie
rechnet.

- **`Modellzusage`** (neu): `abdruck` (der Abdruck des Artefakts auf der
  Netzliste, nicht der Name), `ebenen_hoechstens`, `ebenenzeit_us` und
  optional `gehalten: (von, bis)` für einen Knoten, der nur einen Teil des
  Artefakts hält (Teilablage, Weg a; leer heißt das ganze Artefakt).
- **`Kapazitaetszusage::modelle`**, höchstens `MODELLE_HOECHSTENS` = 8
  Einträge, mit `mit_modell()` und `modell(&abdruck)`. Die Unterschrift deckt
  die Liste; die Trennkennung ist jetzt `MYELITH_KAPAZITAETSZUSAGE_v2`, eine
  Unterschrift der alten Form gilt nicht mehr.
- ⚑ **Die Zeit ist eine Frist** (`FRIST_FAKTOR` = 2, `frist_us(ebenen)`):
  Wer sich schneller ansagt, als er rechnet, bekommt mehr Ebenen und bremst
  seinen Pod; seine Gutschrift folgt der Arbeit am Gewicht und nicht der
  angesagten Zeit. Die Durchsetzung der Frist steht noch aus.
- **Prüfung** in `pruefen`: neue Fehler `ZuVieleModelle`, `ModellDoppelt`
  (ein Abdruck zweimal) und `ModellUngueltig` (null Ebenen, null
  Mikrosekunden oder ein leerer gehaltener Bereich).
- **Belege:** neue Probe `die_modelle_sind_unterschrieben_und_geprueft`
  (eine geänderte Liste bricht die Unterschrift, jeder Fehlerfall einzeln);
  `cargo test` rc=0 (299 Tests über acht Binaries).

### v0.44.0 – 2026-10-21 (`LatencyGraph` entfernt)

⚑ **`LatencyGraph` ist entfernt**, samt seinen drei Tests und dem
Wiederexport aus der Wurzel. Die Pod-Bildung liest seit der Entscheidung
für Zonen (2026-09-01) keine gemessene Latenz mehr: Wer wählt, mit wem er
attestiert und welche Zahl er nennt, formte sonst mit, in welchem Topf er
gemischt wird. Gebaut hat den Graphen seitdem niemand.

Zwei Gründe, ihn nicht als Vorrat liegen zu lassen: `insert_attest` setzte
die 32 Bytes einer Netzadresse ohne Umrechnung als Miner-Kennung ein („in
der realen Implementierung müsste hier eine Mapping-Tabelle verwendet
werden“), und `cleanup_stale_entries` las die Systemuhr. Beides wäre der
erste Fehler gewesen, sobald ihn jemand benutzt.

**Was bleibt:** `LatencyAttest` mit Signatur und Prüfung, `PeerIdBytes`
und `BlsSignatureBytes`. Die Atteste sind eine Messung des Netzes; das
Gossip von NETWORKING und der Validatorsatz von NODE prüfen sie. Der
Graph war nie serialisiert, also ändert sich kein Leitungsformat. Der
Modulkopf sagt jetzt, dass die Atteste die Pod-Bildung nicht bestimmen.

**Belege:** `cargo test` rc=0 (298 Tests über acht Binaries), Clippy mit
`-D warnings` still; `cargo check --all-targets` in allen siebzehn Kisten,
die `myl-types` benutzen, rc=0; neunzehn Sperrdateien nachgezogen,
`sperrprobe` grün.

### v0.43.0 – 2026-09-06 (die Lernrate wird eine Protokollgrösse)

`lernrate::NORMIERTER_NENNER` und `schuldbeleg` sind neu.

⚑ **Die Rate bedeutet zum ersten Mal auf jedem Modell dasselbe.** Mit
`optimierer::schritt_normiert` bewegt sich das grösste Gewicht einer
Matrix um einen Bruchteil **ihres eigenen Betragsmaximums**; gemessen
lernen alle vier Modelle bei **derselben** Zahl 256, das Expertengemisch
am stärksten (Haltemenge −23,8 Prozent). Zuvor bewegte Qwen3-4B bei
jeder zulässigen Rate kein einziges Gewicht (Fund 194).

**`schuldbeleg` liegt hier, weil es Wiretypen sind.** Der Konsens muss
einen Beleg auf den Draht legen können, und `myl-consensus` darf nicht
an VERIFICATION hängen. VERIFICATION exportiert sie weiter; zwei
Fassungen desselben Typs wären das Schlimmere gewesen.

### v0.42.0 – 2026-09-06 (das Segment sagt jetzt, wie gross es ist)

`lernrate` ist neu, und `Trainingssegment` trägt zwei Felder mehr:
`bewegte_gewichte` und `folgen`. Die Botschaft steht damit auf `v3`.

⚑ **Beide aus demselben Grund: Das Protokoll prüfte die Absicht eines
Segments und nicht seine Grösse.** Eine Schrittzahl über null und eine
Lernrate über null sagen, dass jemand trainieren **wollte**. Sie sagen
nicht, wie weit sich etwas bewegt hat (`bewegte_gewichte`, Fund 191) und
über wie viele Gradienten (`folgen`).

**Ohne `folgen` ist die Lernrate keine Angabe über die Schrittweite.**
Mit Gradientensammlung summiert ein Schritt die Bewegung aller Folgen
und rundet einmal; die Bewegung wächst linear mit ihrer Zahl. Gemessen:
Dieselbe Ebene, dieselbe Rate 2⁻¹⁶, acht statt zwei Folgen, und die
Perplexität stieg von 41,6 auf 24 084. Ein Pod hätte tausend Folgen mit
einer Rate für sechzehn fahren können und jede Prüfung bestanden.

**`lernrate` bindet deshalb das Budget** `schritte · folgen / nenner`
an die Tiefe, nicht die Rate für sich. Die Kurve ist an vier Messpunkten
kalibriert und liegt bewusst **unter** ihnen; ihre Tabelle steht im
Modulkopf, samt der Zeile, die zeigt, dass eine zu grosse Rate zuerst
überanpasst und erst dann zerstört.

### v0.41.0 – 2026-09-06 (die Tokenzahl gehört zum Korpus)

`Korpusanker::tokens_je_segment` und `::tokens_je_buendel`.

⚑ **Die Verguetung haengt daran.** Die Arbeit eines Trainingssegments
ist Schrittzahl mal Tokenzahl mal Modellgroesse. Dürfte der Pod die
Tokenzahl nennen, nennte er seine eigene Vergütung; stünde sie nirgends,
könnte die Kette gar nicht vergüten.

### v0.40.0 – 2026-09-05 (Spurcommitment und Modellfortschreibung)

`Trainingssegment::commitment_aus_spur` bildet aus den Δ-Abdrücken der
Shards **einen** Wert.

⚑ **Eine Funktion und nicht zwei Rechnungen.** Der Pod schreibt den Wert
ins Segment, der Prüfer rechnet die Shards nach und muss zum selben
kommen. Rechneten beide auf eigene Faust, wäre eine Abweichung nicht von
einem Rechenfehler im Pod zu unterscheiden: dieselbe Lehre wie bei
Fund 34.

Reihenfolge **und** Zahl der Shards gehen ein: Ohne die Zahl liesse sich
ein Segment aus zwei Shards nicht von einem aus vier unterscheiden,
dessen letzte zwei Abdrücke leer sind.

### `modellversion`: das Rezept, nicht das Ergebnis

`naechste_version(alt, deltas)` bildet die neue Modellfassung aus der
alten und den bestätigten Δ-Commitments. **Die Kette hält keine
Gewichte, also kann sie nicht summieren**; sie hält das Rezept, und wer
die Gewichte hat, wendet es an und rechnet die Wurzel nach.

⚑ **Die Reihenfolge ist nur für die Kennung, nicht für die Arithmetik.**
`optimierer::aggregiere` summiert ordnungsfrei; wäre die Reihenfolge für
die Summe nötig, kämen zwei Knoten mit verschieden sortierten Eingaben
zu verschiedenen Gewichten.

⚑ **Eine leere Liste lässt die Fassung stehen.** Eine Epoche ohne
bestätigtes Training hat das Modell nicht verändert; eine neue Kennung
dafür wäre eine Änderung, die es nicht gab.

**Ältere Einträge** (v0.39.0 und davor, 51 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- SHARED_TYPES/README/README.md`.
