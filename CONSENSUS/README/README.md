# CONSENSUS: Abstimmung, Kette und Epochenplan (`myl-consensus`, `myl-ledger`, `myl-scheduler`)

> **Version:** 0.108.1 (`myl-consensus` 0.61.3, `myl-scheduler` 0.20.1,
> `myl-ledger` 0.76.1)
> **Datum:** 2026-12-09
> **Status:** In Gebrauch im Knoten: BFT mit Gewicht nach Einsatz,
> Rundenwechsel mit Sperre und Zertifikat, Beweis für Doppelsignaturen,
> ein Erzeugerplan je Slot, Prüfpunkte und Wechselbelege für die
> Finalität; der Ledger mit Konten, Einsätzen, Sitzungskontrakten,
> unterschriebenen Anweisungen (Fund 85) und einer Verstoßhistorie je Konto; der
> Epochenplan, der Miner zu Pods fügt; PoI-Bündel, Epochenabschluss und
> Verfügbarkeitsschicht. Festgelegt sind Blockzeit 6 s, Streitfrist
> 7 Tage und Reed-Solomon mit k = 8, m = 4.

Wer darf den nächsten Block schreiben, wann ist er endgültig, und was
steht danach in den Konten? Diese Komponente beantwortet das, unabhängig
davon, wie lange eine Inferenz dauert (Schicht L1).
Referenzimplementierung von Whitepaper Kap. 3.5 und Anhang A.2 und A.5.

| Wer | Was hier wichtig ist |
|---|---|
| **Nutzer** | Nichts zu tun: Was ein Wallet anzeigt, steht im Ledger. |
| **Betreiber** | Validatoren stimmen nach diesen Regeln ab. ⚠️ Der Konsensschlüssel haftet: Zwei Unterschriften für dieselbe Stelle sind ein Beweis, und er kostet Einsatz. |
| **Entwicklung** | Drei Kisten: `myl-consensus` (Abstimmung, Erzeugerplan, Prüfpunkte), `myl-ledger` (Zustand und Übergänge), `myl-scheduler` (Epochenplan, Pods). Verdrahtet werden sie im Knoten (NODE). |

## Aufgabe

Schicht L1: der Konsens, der unabhängig von der Inferenz-Latenz läuft
(Kap. 3.2). Zwei entkoppelte Prozesse (Kap. 3.5.2): schnelle
BFT-Blockproduktion (Prozess A) und epochenweise PoI-Abrechnung (Prozess B).
Dazu der deterministische Epochen-Scheduler (Anhang A.2), der ohne zentrale
Instanz aus dem Blockhash Miner-Zuteilung, Pod-Bildung und
Stichprobenlotterie ableitet.

## Abhängigkeiten

SHARED_TYPES, NETWORKING (Block-Gossip). Enthält selbst keine
Inferenz-Verifikation (siehe VERIFICATION) und keine Tokenomik-Berechnung im
Detail (siehe TOKENOMICS) — bildet aber deren gemeinsame Grundlage
(Ledger-Zustandsübergänge, Staking/Slashing-Buchhaltung).

## Struktur

```
CONSENSUS/
├── README/                   diese Kurzübersicht
└── myl-ledger/               L1-Ledger (Anhang A.5)
    ├── src/
    │   ├── lib.rs             Konsens-Grundregeln (reine Funktionen,
    │   │                      BTreeMap-Ordnung, Ganzzahligkeit,
    │   │                      Überlaufsicherheit)
    │   ├── state.rs           Kontenmodell (Balance/Stake/Credits),
    │   │                      State-Commitment (SHA-256 über Borsh)
    │   └── transitions.rs     burn→mint_credits, apply_verdict,
    │                          credit_spend (atomare Übergänge)
    └── tests/
        └── determinism.rs     Replay-Akzeptanztest: gleiche Folge ⇒
                               bitgleiches Commitment (zwei unabhängige
                               Läufe, inkl. 1.000-Übergangs-Folge)
```

`myl-consensus` (BFT) und `myl-scheduler` (Epochen-Zuteilung) liegen
daneben. Die BFT-Module im Überblick:

```
myl-consensus/src/
├── validator.rs        Registrierung, VRF-rotierende Komiteewahl,
│                       VotingSet (wer darf, mit welchem Schlüssel,
│                       mit welchem Gewicht)
├── bft.rs              eine Runde: Propose/Vote/Commit, signiert und
│                       stimmgewichtet
├── round_change.rs     mehrere Runden: Timeouts, Leaderwechsel,
│                       Sperre/Entsperrung, PolkaCertificate
├── poi.rs              PoI-Bündel-Einreichung (Prozess B):
│                       Signierbotschaft, Pod-Mitgliedschaft,
│                       Aggregat-Prüfung, Annahme-Registry
├── epoch_close.rs      Epochenabschluss: bestätigte Arbeit,
│                       Rückbuchung widerlegter Segmente,
│                       Streitfrist
├── da.rs               Datenverfügbarkeit: Fragment-Commitment,
│                       Aufbewahrung über die Streitfrist,
│                       definiertes Verhalten nach Ablauf
├── signing.rs          kanonische, domain-getrennte Signierbotschaften
├── voting_weight.rs    Stimmgewicht aus Stake und Arbeitshistorie
├── double_signing.rs   Erkennung + nachprüfbarer BLS-Beweis
└── block.rs            Blockinhalt nach Anhang A.5

myl-consensus/tests/
└── liveness.rs         Akzeptanz-Testmatrix Phase 3 über 21 Validatoren
```

## Changelog

### v0.108.1 (2026-12-09): `serde` 1.0.230 (`myl-consensus` 0.61.3, `myl-ledger` 0.76.1, `myl-scheduler` 0.20.1)

- `serde`, `serde_core` und `serde_derive` 1.0.230 statt 1.0.229: 1.0.229 ist auf crates.io zurückgezogen, und `cargo-deny` lehnt eine zurückgezogene Fassung ab. Nur die Sperrdatei, kein Code.

### v0.108.0 (2026-12-09): Der Stand der Preisbildung im Zustand (`myl-ledger` 0.76.0)

- ⚑ **`LedgerState::preisbildung`** (`Preisbildung`: geglättete Auslastung, Spitzenzuschlag, Untergrenze aus den Kosten), in der Wurzel bei den Einzelwerten. `credit_preis_fein` ist seitdem die Basis; der abgerechnete Preis ist `max(Basis, Untergrenze) · Zuschlag` (TOKENOMICS 0.30.0).
- Kommentare zu `OffeneStichprobe::ersatz` und `auftraege_anlegen`: ohne zweite Zwillingsgruppe ist der Ersatz die Reserve der übrigen Pods (NODE 0.165.0).

### v0.107.0 (2026-12-09): Ohne Einsatz kein Pod (`myl-ledger` 0.75.0)

- ⛔️ **`transitions::einsatzsperren_setzen`:** Am Wechsel in eine Epoche bekommt jeder angemeldete Miner unter dem Mindesteinsatz für diese Epoche eine Fristsperre; seine Zusage gilt nicht, und er kommt in keinen Pod. Gelesen wird der Spiegel `einsaetze` im kleinen Baum wie beim Stimmsatz, damit der Wechselblock keinen Kontozeugen braucht. 📌 Gefunden bei der Auswertung des Nachtlaufs `nacht-n2`: Nichts hielt einen Miner ohne Einsatz von einer Position fern, und ohne Einsatz trägt die Anreiz-Ungleichung (Whitepaper 5.5) nicht. Die 32 Buchungen mit `NoStake` dort sind dafür kein Beleg: Es sind überzählige Urteile über dieselbe Tat im selben Block, nachdem die ersten den Einsatz geleert hatten (nachgesehen in `kurz-n5`).
- ⚑ **Am Wechsel, nicht beim Lesen:** Die Zuteilung gilt die ganze Epoche; ein Urteil mitten in der Epoche mischt keine Pods neu. Wer nachlegt, ist am Wechsel danach wieder dabei.
- Probe `ohne_einsatz_gilt_die_zusage_in_der_neuen_epoche_nicht`.

### v0.106.2 (2026-12-09): Die erste Transaktion steht am Nonce-Boden (`myl-consensus` 0.61.2)

- ⛔️ **`Transaktion::ist_erste_des_kontos`:** die unteren 32 Bit der Nonce null. 📌 v0.106.1 nahm `nonce == 0`; ein Konto beginnt aber beim Nonce-Boden `Epoche · 2³²` (`AccountState::neu`), und nur Konten aus Epoche 0 haben dort 0. Jedes später entstandene Konto hätte seine Schlüssel nie abgelegt und immer voll senden müssen (gefunden im Vorlauf: das Konto des Gateways mit Nonce 5 · 2³²). `Transaktion::gekuerzt` und der Knoten (NODE 0.162.2) fragen beide diese eine Regel.
- Probe `beide_unterschriften_einer_transaktion_sind_pflicht`: ein Konto aus Epoche 5, erste mit, zweite ohne Schlüssel.

### v0.106.1 (2026-12-08): Die erste Transaktion behält beim Kürzen ihre Schlüssel (`myl-consensus` 0.61.1)

- ⛔️ **Neue Zeugenform `TxZeuge::GekuerztMitSchluessel`** (hinten angefügt): die beiden Schlüssel und der Zeugenhash. `Transaktion::gekuerzt` wählt sie für eine volle Transaktion mit Nonce 0, jede spätere verliert die Schlüssel wie bisher. 📌 Seit v0.106.0 legt die erste Transaktion eines Kontos seine Schlüssel in den Zustand; gekürzte Geschichte rechnete ohne sie zu einer anderen Zustandswurzel nach (Knotenprobe `eine_gekuerzte_datei_rechnet_zum_selben_stand_nach`: 50 von 3 700 Blöcken übernommen). Nur Nonce 0, damit die Archivform klein bleibt (sonst 2 730 statt rund 90 Byte je Überweisung); die Regel im Knoten ist daran gebunden (NODE 0.162.1).
- Die Kennung deckt in jeder Form denselben Kern: `TxZeuge::kern` (nur der Zeugenhash). Die Gebühr hängt weiter an der Form, in der gesendet wurde.
- `pruefe_alle_ausser_mit` prüft nur die ungekürzte Form ohne Schlüssel immer nach; eine gekürzte gilt beim Nachrechnen unter dem Anker über `schon`, wie bisher.
- Proben: `ein_gekuerzter_block_hat_denselben_hash` (Schlüssel bleiben, Kennung und Gebühr gleich, nicht prüfbar) und `beide_unterschriften_einer_transaktion_sind_pflicht` (Nonce 0 mit, Nonce 1 ohne Schlüssel).

### v0.106.0 (2026-12-08): Der Schlüssel einmal im Konto, die Saat ohne VRF, kein Notschalter (`myl-consensus` 0.61.0, `myl-ledger` 0.74.0, `myl-scheduler` 0.20.0)

Festlegungen des Projektinhabers vom 2026-12-08 (PQ-Härtung):

- ⚑ **9.4: Die beiden Schlüssel einmal im Konto.** ⛔️ Formatänderung des Konsenses.
  - `AccountState::schluessel: Option<Doppelschluessel>` (angehängt; Wurzel und Archivform ändern sich). Gesetzt von der ersten vollen Transaktion des Kontos, die ihre Nummer verbraucht. Ein leeres Konto fällt mit ihnen weg; danach sendet es wieder voll.
  - `TxZeuge::Bekannt { signatur, signatur_pq }` und `TxZeuge::BekanntGekuerzt` (angehängt): nur die beiden Unterschriften, 2 640 Byte weniger je Transaktion (rund 35 % von Bytes und Gebühr). Geprüft gegen die Schlüssel des Kontos: `Transaktion::pruefe_mit`, `pruefe_alle_mit`, `pruefe_alle_ausser_mit` nehmen sie über eine Nachschlagefunktion; `pruefe` und `pruefe_alle` bleiben für die volle Form. Fehler `SchluesselNichtImKonto`.
  - ⛔️ **Es gelten die Schlüssel zu Beginn des Blocks.** Eine volle Transaktion desselben Kontos weiter vorn im Block genügt nicht, sonst hinge die Gültigkeit an der Reihenfolge der Prüfung. Eine bekannte Transaktion wird beim Anwenden immer geprüft, auch wenn der Knoten sie im Mempool schon sah.
  - Der Zeugenhash der neuen Form bindet die Schlüssel nicht eigens: Die unterschriebenen Bytes tragen den Kennschlüssel, und die Adresse folgt aus ihm. Die gekürzte Form zählt bei der Gebühr, was die bekannte wog.
  - `Transaktion::signiere_bekannt_mit_grenze` für Wallets. Eine Anmeldung als Miner geht weiter voll.
  - Proben: `bekannt_gilt_nur_mit_den_schluesseln_des_kontos`, `der_stapel_traegt_volle_und_bekannte`, `eine_bekannte_wird_auch_im_mempool_fall_geprueft`, `bekannt_ist_kleiner_und_kuerzt_wie_die_volle`.
- ⛔️ **Die VRF-Saat entfernt** (`myl-scheduler`: `vrf_seed.rs` mit `derive_epoch_seed` und `verify_epoch_seed`). `seed_alpha` (die Kodierung von Saat und Epoche) lebt in `zonenzuteilung.rs` weiter. Probe `komitee_rotiert_mit_der_saat` (vorher nach der VRF benannt).
- ⛔️ **Kein Notschalter**: `validator::alle_bereit_fuer` und `noch_nicht_bereit` entfernt; sie prüften für einen Wechsel der Signaturstufe, die es nicht mehr gibt.

### v0.105.0 (2026-12-08): Toter Code im Ledger entfernt (`myl-ledger` 0.73.0)

- ⛔️ **`transitions::schuldspruch_einreichen` entfernt.** Seit Fund 679 (2026-10-29) wirkt die Anweisung `SchuldspruchEinreichen` nicht mehr (geschlachtet wird nur über eine entschiedene Schiedsrunde); die Funktion schlachtete ohne Beweis der falschen Rechnung und hatte keinen Aufrufer mehr. Die Anweisung bleibt in der Kodierung.
- `transitions::trainingssegmente_der_epoche` und `Sammlung::alle_als_geaendert` ohne Aufrufer entfernt.

### v0.104.0 (2026-12-08): Der Grundpreis zählt in Tausendsteln (`myl-consensus` 0.60.0, `myl-ledger` 0.72.0)

- ⚑ **`PREIS_TEILE` (1 000) und `gebuehr_fuer(preis_milli, einheiten)`**: Der Grundpreis zählt Tausendstel eines Kleinstbetrags je Gebühreneinheit, die Gebühr ist `⌈preis · einheiten / 1 000⌉`. Kette, Mempool, Wallets und Lastgeber rechnen über dieselbe Funktion.
- 📌 Befund aus den Podläufen `lang-d5` bis `lang-d5e`: Mit einem Boden von 1 je Einheit war der Boden zugleich die kleinste Stufe. Der Preis `boden · exp(überschuss / F)`, abgerundet, verliess ihn erst bei `ln 2 · F` (rund 150 volle Blöcke ohne Pause) und sprang dann aufs Doppelte; unter Last stieg er in keinem Lauf. Jetzt reagiert er auf ein Tausendstel von `F`.
- `LedgerState::grundpreis_je_byte` heisst `grundpreis_milli`. ⛔️ **Regel geändert:** Über dem Boden rechnet ein Knoten dieser Fassung eine andere Gebühr als einer davor; am Boden dieselbe. Ein gespeicherter Stand von 1 hebt der erste Block auf den Boden (1 000). Die Borsh-Form des Zustands ist unverändert.

### v0.103.0 (2026-12-07): Hashketten werden in Stufen abgerechnet und belegt, die Gebühr zählt die Strecke (`myl-consensus` 0.59.0, `myl-ledger` 0.71.0)

- ⚑ **Entscheidung des Projektinhabers vom 2026-12-07 (Entscheidung 7), als Hashkette, deren Glieder einzeln aufgedeckt werden:**
  - `Anweisung::KanalAbrechnen` und `Anweisung::FreigabeBelegen` tragen `von`, die Untergrenze des schon Gebuchten. Gültig bei `von ≤ gebucht < index`; die Kette prüft vom gespeicherten Glied aus, höchstens `ABRECHNUNG_SCHRITTE_HOECHSTENS` (4 096) Schritte.
  - Die Prüfeinheiten der Gebühr zählen `index − von` statt des absoluten Index. 📌 Befund: Eine späte Abrechnung eines langen Kanals kostete bis zum Sechzehnfachen dessen, was sie prüfen liess; bei 1 000 Kanälen passten rund neun Abrechnungen in einen Block.
  - `freigabe_belegen` prüfte bis dahin jede Belegung von der Wurzel aus (bis 65 536 Hashes, die jeder Validator nachrechnet). Jetzt speichert `Getrenntstand::belegt` das Glied mit (`(epoche, index, glied)`), und die nächste Belegung prüft von dort.
- ⛔️ **Format geändert:** die beiden Anweisungen (Feld `von` vor `index`) und der Zustand (`belegt`). Eine Kette aus einer älteren Fassung läuft nicht weiter; mit 0.101.0 und 0.102.0 ist das ohnehin so.
- Proben: `die_abrechnung_zahlt_nach_der_strecke` (gleiche Bytes, 16 Prüfeinheiten Unterschied), `freigaben_werden_in_stufen_belegt` (mehr als eine Stufe, `von` über dem Belegten und ein falsches Glied scheitern; zwei Stufen und die aus `hashkette::stufen` tragen), `von` über dem Abgerechneten scheitert beim Kanal.
- Folgeaufgabe bleibt: Abrechnungen je Gateway bündeln.

### v0.102.0 (2026-12-07): Blockzeit 6 s: 600 Blöcke je Epoche, ein Prüfpunkt alle 50 (`myl-consensus` 0.58.0)

- ⛔️ **Konsensvertrag geändert:** `BLOECKE_JE_EPOCHE` 1 800 → **600**, `BLOECKE_JE_PRUEFPUNKT` 150 → **50**. Eine Epoche bleibt eine Stunde, ein Prüfpunkt fünf Minuten, zwölf je Epoche.
- ⚑ **Entscheidung des Projektinhabers vom 2026-12-07** nach Abwägung der Sicherheit: Ein voller Block von 1 MB braucht weltweit rund 2,3 s bis zu allen Knoten; bei 2 s entstehen vor der Endgültigkeit regelmässig Gabeln (Podlauf `lang-s4g`), ein teuer zu prüfender Block drängt die Prüfung über den Slot, und eine Uhrabweichung von einer Sekunde ist ein halber Slot. Bei 6 s bleibt die Verbreitung unter der Hälfte des Slots. Die Endgültigkeit hängt an den Prüfpunkten, nicht an der Blockzeit.
- Die Fristen der Runden (`round_change`) folgen der Blockzeit: Vorschlag 3 000 ms, Stimme und Abschluss je 1 500 ms, Zuwachs 1 500 ms.
- Probe `die_quelle_ist_unterschrieben` rechnet mit `BLOECKE_JE_PRUEFPUNKT` statt mit festen Höhen.

### v0.101.0 (2026-12-07): Die Kette löst abgelaufene Kanäle selbst auf, die Deckung eines Gateways wird je Gateway gezählt, der Grundpreis hat einen Überschuss (`myl-ledger` 0.70.0)

- ⛔️ **Zustandsformat geändert:** `Getrenntstand::offen` und `LedgerState::grundpreis_ueberschuss` kommen dazu.
- **Lauf `lang-s4g`:** Ab Epoche 8 wies die Kette jeden neuen Kanal mit `GatewayUngedeckt` ab. Die Kanäle früherer Fragen waren abgelaufen, aber nie aufgelöst; ihr Rest band die Deckung des Gateways, bis die Sitzung nach 100 Epochen Nachfrist wegfiel. Gemessen: Epoche 8 deckte 5 531 Credits, offen waren rund 6 152.
- ⚑ **Die Kette löst einen Kanal selbst auf** (Entscheidung vom 2026-12-07), am Epochenwechsel in der ersten Epoche, in der er auflösbar ist: nach Laufzeit und Frist, oder nach dem Schliessen und der Frist. Der Rest geht an den Inhaber, das Budget des Kontrakts gibt ihn frei, die Sitzung bleibt.
  - Eingetragen in die vorhandenen Ablauffächer der Sitzungen, beim Eröffnen und beim ersten Schliessen; kein neuer Baum. Das Aufräumen unterscheidet am Kontrakt, ob die Sitzung fällig ist oder nur ihr Kanal.
  - Aufgelöste Kanäle zählen zur Grenze je Wechsel (`SITZUNGEN_JE_AUFRAEUMEN`); was darüber liegt, wartet auf den nächsten Wechsel.
  - `kanal_aufloesen` bleibt für den, der nicht warten will, und nutzt denselben Weg.
- ⚑ **Was je Gateway gesperrt ist, steht im Zustand** (`Getrenntstand::offen`), nachgeführt beim Eröffnen, Abrechnen, Auflösen, Wegfallen einer Sitzung und beim Rückfluss der Gegenrechnung. Die Prüfung der Deckung ging vorher über alle Sitzungen; `offen_bei` ist jetzt öffentlich.
- ⛔️ **Rückfluss der Gegenrechnung nur in den Kanal desselben Gateways.** War der alte Kanal aufgelöst und ein neuer zu einem anderen Gateway offen, landete der Rückfluss im neuen und band die Deckung eines Fremden; jetzt geht er dann an den Inhaber.
- ⚑ **`grundpreis_ueberschuss`:** der Stand, aus dem der Knoten den Grundpreis rechnet: was Blöcke über dem Ziel verbrauchten, abzüglich dessen, was sie darunter blieben (siehe NODE).
- Probe `die_kette_loest_abgelaufene_kanaele_auf`: Deckung erschöpft, Auflösung nach Laufzeit und nach dem Schliessen, der Zähler stimmt bei jedem Schritt mit der Summe über die Kanäle, kein Fach bleibt liegen.

### v0.100.2 (2026-12-07): Eine Freigabe zu belegen scheitert am schon Belegten vor den Unterschriften, die Archivform reserviert nicht mehr als die Eingabe trägt (`myl-ledger` 0.69.2, `myl-consensus` 0.57.1)

- **Durchsicht der Sicherheit:** `freigabe_belegen` prüfte zuerst beide Unterschriften der Freigabe und die Hashkette von Glied null bis `index` (bis 65 536 Schritte SHA3), auf jedem Validator, und erst danach, ob der Index schon belegt war.
- Ein schon belegter Index und einer über der Länge der Kette scheitern jetzt vorher. Das Ergebnis ist in jedem Fall `FreigabeUngueltig`; der Übergang ändert sich nicht.
- **Archivform:** `dekodieren` reservierte vorab Platz für so viele Blöcke, wie der Kopf ankündigt (bis 65 536), auch wenn nur wenige Bytes folgten. Jetzt höchstens so viele, wie Bytes übrig sind. Gelesen werden nur Teile, die gegen die Teilwurzel geprüft sind; der Fall ist also Vorsorge.
- ⚠️ **Offen:** Die Kette wird weiter von Glied null an geprüft. Das zuletzt belegte Glied im Zustand zu halten und von dort höchstens `ABRECHNUNG_SCHRITTE_HOECHSTENS` weit zu prüfen, ändert das Zustandsformat; es ist zu entscheiden.

### v0.100.1 (2026-12-07): Der Stand der Bindung sieht die Gateways vor der Gegenrechnung (`myl-ledger` 0.69.1)

- 📌 **Gefunden im Podlauf `kurz-s4`:** Der Stand zeigte 11 bis 27 % gedeckt, obwohl die getrennten Fragen bezahlt waren. Die Grundlage der Gateways für eine Epoche entsteht erst in der Gegenrechnung, im selben Wechsel wie die Abrechnung der Bindung. Abgelesen davor sah der Stand nur die Tür. Die Abrechnung selbst war richtig: Die Gegenrechnung läuft vor ihr (Fund 745).
- `bindungsstand` nimmt die Gegenrechnung jetzt vorweg, auf einer Kopie der Grundlage: je Gateway `min(b, v)`, je Pod im Verhältnis. Den Anteil je Pod rechnet `grundlage_aus`, dieselbe Funktion wie in der Gegenrechnung. Die Probe `der_stand_der_bindung_sieht_die_gateways_vor_der_gegenrechnung` zeigt denselben Stand vor und nach der Gegenrechnung und in der Abrechnung.

### v0.100.0 (2026-12-07): Der Stand der Bindung zum Ablesen (`myl-ledger` 0.69.0)

- `getrennt::bindungsstand`: je Epoche mit gebundener Arbeit, was beansprucht ist und was nach dem jetzigen Stand der Zahlungen gedeckt wäre. Ändert nichts am Zustand. Der Knoten schreibt den Stand in jede Aufnahme, damit ein Netzlauf die Bindung belegen kann.
- `bindung_abrechnen` und `bindungsstand` rechnen je Zwillingsgruppe mit derselben Funktion (`gruppen_bilanz`). Was die Abrechnung bisher selbst summierte, steht jetzt dort, unverändert.
- Belegt: `cargo test` von `myl-ledger` und `myl-consensus` rc=0, Clippy rc=0.

### v0.99.0 (2026-12-06): Gutgeschrieben wird, was bezahlt ist (`myl-ledger` 0.68.0)

- ⛔️ **Fund 745, Stufe 3:** Bis hierher schrieb die Kette einem Pod gut, was sein Bündel beanspruchte, ob jemand dafür bezahlt hatte oder nicht. Ein Pod mit Zwilling konnte so Füllarbeit einreichen und einen Anteil der Prägung ziehen, der ehrlich bezahlter Arbeit fehlte. Jetzt gilt:
  - `getrennt::binden` hält die Gutschrift eines Pods zurück, bis feststeht, was für ihn bezahlt wurde (`Getrenntstand::gebunden`, angehängt).
  - `getrennt::bindung_abrechnen` rechnet die Epoche beim Abschluss der nächsten ab, nach deren Gegenrechnung. Bezahlt ist je Pod die endgültig bestätigte Grundlage aller Gateways plus was Türen für ihn zahlten, je Credit eine Million vTFE-Einheiten. Beansprucht ist, was die Pods der Gruppe verdient hätten, ihre Vorbehalte eingeschlossen.
  - Je Zwillingsgruppe wird höchstens das Bezahlte gutgeschrieben: Übersteigt das Beanspruchte das Bezahlte, kürzt die Kette jede Gutschrift und jeden Vorbehalt der Gruppe im selben Verhältnis, nach unten gerundet. Was wegfällt, wird nicht geprägt.
  - Eine Gutschrift, die ihre Abrechnung verpasst hat, fällt weg.
- Proben: `die_gutschrift_folgt_der_zahlung_je_gruppe` (Tür, Gateway für den Zwilling, ein Pod ohne Zahlung, Vorbehalt im selben Verhältnis, nächste und verpasste Epoche) und als Gegenprobe `ohne_zahlung_keine_gutschrift`.

### v0.98.0 (2026-12-06): Zahlungen nur für den Pod, der rechnet; die Tür bucht auf Epoche, Pod und Sitzung (`myl-consensus` 0.57.0, `myl-ledger` 0.67.0)

- ⛔️ **Fund 746:** Eine Freigabe nannte einen Pod, den niemand prüfte. Der Pod der Ankündigung ist eine Kennung für den Umschlag; gerechnet wird über das Paar, das die Sitzung zugelost bekommt. Jetzt belegt `freigabe_belegen` nur eine Freigabe für den **kanonischen Pod** der Sitzung (`getrennt::kanonischer_pod`, `myl_types::relais::kanonischer_pod`).
- ⚑ **`Getrenntstand::paare`**: die Pods der laufenden und der vorigen Epoche für die Paarwahl, abgelegt einmal je Epoche (`paare_ablegen`). So prüft die Kette auch eine Zahlung, die erst nach dem Wechsel kommt.
- ⚑ **Fund 745, Stufe 1:** `getrennt::tuer_ausgeben` bucht wie `sitzung_ausgeben` und zählt den Betrag als bezahlt für Epoche und Pod (`Getrenntstand::tuer`). Bezahlt und bestätigt sind derselbe verbrannte Betrag: keine Gegenrechnung, kein Einsatz, keine Anmeldung als Gateway. Abgewiesen, bevor etwas gebucht wird:
  - ein anderer Pod als der kanonische;
  - eine Epoche ausser der laufenden und der vorigen;
  - MYL statt Credits.

  Der Vermerk fällt nach der vorigen Epoche weg. Die Gutschrift der Pods ändert sich damit noch nicht.
- Anweisung (angehängt): `SitzungAusgebenFuer { vorhaben, vollmacht, epoche, pod, sitzung }`.
- Proben:
  - `die_tuer_bucht_fuer_den_kanonischen_pod`;
  - Gegenprobe `die_tuer_bucht_nicht_fuer_einen_fremden_pod` (anderer Pod, Zwilling, Epoche ohne Paare, zu alt, aus der Zukunft, MYL, nicht der Agent);
  - `eine_freigabe_fuer_den_falschen_pod_wird_nicht_belegt`;
  - die bisherigen Proben mit kanonischen Nummern.

### v0.97.0 (2026-12-05): Kanäle, Freigaben und Gegenrechnung der Gateways (`myl-consensus` 0.56.0, `myl-ledger` 0.66.0)

- 📌 **Nachtrag (2026-12-06, Fund 739):** Ebenfalls in diesem Stand und bis dahin nicht beschrieben: `Anweisung::GatewayAnmelden` trägt neben den Schlüsseln die `netzadresse`, unter der Nutzer das Gateway im Netz erreichen; Nutzer finden es so über die Kette.

- ⚑ **`myl_ledger::getrennt`** (Konzept getrennte Kenntnis vom 2026-12-05, Auftrag des Projektinhabers): `gateway_anmelden` (beide Schlüssel, die Kennung muss passen); `kanal_eroeffnen` sperrt Credits gegen das Budget des Kontrakts, nur an ein gelistetes Gateway; `kanal_abrechnen` nimmt das höchste offengelegte Glied und zählt erst dann Nachfrage; `kanal_schliessen` und `kanal_aufloesen` nach zwei Epochen Frist, der Rest geht zurück; `freigabe_belegen` durch den Miner des Pods.
- ⚑ **Gegenrechnung** am Epochenwechsel: bestätigt gegen verbraucht je Gateway; mehr bestätigt als bezahlt kostet Einsatz zum Credit-Preis, mehr bezahlt als bestätigt geht anteilig an die Kanäle zurück. Überführte Pods fallen aus der Grundlage.
- ⚑ **Deckung** (Konzept 8.5): `deckung` = Einsatz durch Credit-Preis; ein Kanal wird nur eröffnet, wenn alle offenen Kanäle des Gateways darunter bleiben (`TransitionError::GatewayUngedeckt`).
- ⚑ **Der Topf der Gateways** (2 % der Prägung) wird zurückgehalten und nach der Streitfrist nach endgültig bestätigtem Verbrauch verteilt; ohne Grundlage wird er nicht geprägt.
- `Sitzung::kanal`, `AccountState::gateway`, `LedgerState::getrennt` im Kopf des Zustands. Anweisungen (angehängt): `GatewayAnmelden`, `KanalEroeffnen`, `KanalAbrechnen`, `KanalSchliessen`, `KanalAufloesen`, `FreigabeBelegen`, mit Gebühreneinheiten nach Kettenlänge.
- Proben: eröffnen, abrechnen, schliessen, auflösen; Gegenrechnung in beide Richtungen; Verteilung nach der Streitfrist; falsche Freigaben und Anmeldungen; Aufräumen gibt den Rest zurück; ungedeckter Kanal.

### v0.96.0 (2026-12-05): Das Gremium der Teilwurzel, Simulation mit gezieltem Angriff und mehreren Zonen (`myl-consensus` 0.55.1, `myl-ledger` 0.65.0)

- ⚑ **Die Teilwurzel setzt das Gremium aus Kopien und Splittern** (`teilwurzel_nennen`, `Archivstand::im_teilgremium`, `teilgremium`): Sie gilt, sobald mehr als zwei Drittel des Gremiums dieselbe samt Grösse nennen. 📌 Bis dahin genügten fünf der sieben Kopien; ein Angreifer mit 30 % der Miner stellt fünf davon in rund 3 % der Perioden und hätte dann eine Teilwurzel gesetzt, gegen die kein ehrlicher Splitter belegen kann. Über das ganze Gremium (bis 259) braucht er mehr als zwei Drittel. Erst damit lassen sich die Kopien später verringern; sie bleiben bei sieben. Probe: Fünf Kopien allein setzen sie nicht mehr, 53 von 80 nicht, 54 schon; wer nicht im Gremium ist, wird abgewiesen.
- **Simulation** (`tests/archiv_simulation.rs`): neu zwei und drei Zonen zugleich drei Tage weg, 30 % Böswillige mit zwei Zonen weg und ein gezielter Angriff (30 % verhalten sich ehrlich, dann verlassen alle ihre Halter des Abschnitts mit den meisten eigenen Teilen und ihre Kopien das Netz auf einmal, der Rest schweigt). Gemessen wird jetzt, wer erreichbar ist, nicht nur, wer angemeldet ist. Über ein Jahr in allen zehn Szenarien kein Abschnitt verloren; knappster Abstand lebender Teile zu `k`: 44 (Massenabgang), 45 (Böswillige und zwei Zonen), 62 (drei Zonen), 104 (zwei Zonen), 111 (gezielt, 80 Miner auf einmal ab).
- `myl-consensus`: Doku zu `Anweisung::ArchivTeilwurzel` (Gremium).

### v0.95.0 (2026-12-05): Zeugen getrennt, Archivform, Archivpflicht für alle Abschnitte (`myl-consensus` 0.55.0, `myl-ledger` 0.64.0)

- ⚑ **H7 (Festlegung des Projektinhabers):** Die Transaktion nennt in ihrer Kernform die **Adresse** des Absenders; BLS-Schlüssel, BLS-Unterschrift, ML-DSA-Schlüssel und ML-DSA-Unterschrift stehen im `TxZeuge` (voll oder gekürzt auf den Zeugenhash). `pruefe` hält die Adresse gegen beide Schlüssel; Blockhash und Kennung decken den Zeugen nur über seinen Hash. Eine gekürzte Überweisung wiegt 122 Byte (voll 7 421). Eine Anmeldung bleibt voll (sie legt beide Schlüssel im Zustand ab), die Gebühr zählt immer die volle Form. Der Kopf deckt das Zertifikat über `BlockHeader::kern`.
- ⚑ **9.2:** Die Erzeugerunterschrift trägt vom ML-DSA-Schlüssel nur den Fingerabdruck, der Prüfer reicht den Schlüssel aus dem Satz herein (`erzeuger_mit`); auf einem lernenden Netz führt sie ihn mit. Ein leerer Block mit Stimmsatz wiegt 4 919 statt 7 477 Byte. Gekürzt fällt die Erzeugerunterschrift ganz weg (📌 sie geht nicht in den Zustand ein; ein Block wiegt dann 114 Byte). Der Doppelbeleg eines Erzeugers trägt den Schlüssel. `Pruefpunktzertifikat::verify_bls` nur für gekürzte Blöcke unterhalb eines Ankers.
- ⚑ **Konzept Archiv B:** neu `archivform`: eine Gruppe von Blöcken kanonisch, dicht und verlustfrei für die Prüfung (Höhe, Epoche, Vorgänger folgen beim Lesen; Slot und Zeit als Differenzen; Absender und Unterzeichner über Verzeichnisse; was nicht passt, roh). Leerer Block 36 Byte, Überweisung 90 Byte. Lesen prüft, dass erneutes Kodieren dieselben Bytes ergibt.
- ⚑ **Konzept Archiv C2 und D (`myl-ledger`):** Vergangene Abschnitte bleiben mit ihren Splittern im Zustand (`Altabschnitt`); je Epoche acht Proben über alle (`altproben`, aus Epochensaat und Epoche, vorher unbekannt), belegt mit der neuen Anweisung `ArchivAltteilBelegen` (angehängt), Gutschrift aus der Treasury; wer zweimal fehlt, wird ersetzt (Verstoß), wer nicht mehr Miner ist, fällt bei der rotierenden Durchsicht heraus (vier Abschnitte je Epoche). Die Teilwurzel gilt mit der Grösse des Abschnitts (`ArchivTeilwurzel { wurzel, bytes }`); passt das Archiv nicht mehr in Berechtigte mal Budget (vorläufig 20 GiB), verfallen die ältesten Abschnitte, die Untergrenze rückt nach. Kopien bleiben über Perioden.
- Proben: gekürzter Block gleicher Hash (mit Zertifikat und Transaktionen), gekippte Unterschrift ändert ihn; gekürzte Transaktion gilt nie, auch im Stapel; ein Brecher von BLS bewegt unter der Adresse des Opfers nichts; Archivform hin und zurück, klein, roh wo nötig, jedes gekippte Byte und jedes Abschneiden; alte Abschnitte belegt, ersetzt, durchgesehen; Kapazität.

### v0.94.0 (2026-12-04): Prüfpunkte, Erzeuger und Transaktionen mit BLS und ML-DSA-87, hybride Saat (`myl-consensus` 0.54.0, `myl-ledger` 0.63.0, `myl-scheduler` 0.19.3)

- ⚑ **C1, Endgültigkeit:** `Pruefpunktstimme::signatur_pq`, `Pruefpunktzertifikat::signaturen_pq` (je Unterzeichner eine, in dessen Folge; 21 Unterzeichner rund 97 KB je Prüfpunkt, rund 650 Byte je Block). `traegt` und `verify` prüfen beide Beine gegen die Schlüssel des Satzes (`VotingMember::pq_schluessel`, Pflicht). Ein Bruch von BLS kostet damit keine Endgültigkeit.
- ⚑ **C2, Erzeuger:** `Erzeugerunterschrift` trägt beide Schlüssel und beide Unterschriften; die Kennung folgt aus beiden. `Block::unterschreiben(&Schluesselbund)`.
- ⚑ **C3, Konten:** `Transaktion::absender_pq` und `signatur_pq`; die unterschriebenen Bytes nennen den Fingerabdruck. Stapelprüfung: BLS als Stapel, ML-DSA je Stück. Die Gebühr zählt zwei Prüfeinheiten.
- **Doppelbelege** nur mit beiden gültigen Beinen; `schuldiger()` gibt den Kennschlüssel. Zeugenköpfe tragen den Kennschlüssel, unterschrieben nur mit BLS (sie schützen die Lebendigkeit, nicht die Sicherheit).
- **Stimmsatz mit beiden Schlüsseln** (`Satz = Vec<(MinerId, Doppelschluessel, u64)>`): Die Bindung an die kommenden Sätze deckt die quantensicheren Schlüssel mit. `miner_anmelden(.., Doppelschluessel, ..)`: Die Kennung muss aus beiden folgen; der zweite kommt aus der Transaktion selbst, die mit ihm unterschrieben ist (damit ist auch die PeerId der Anmeldung quantensicher unterschrieben). `ValidatorRegistry::pq_schluessel_eintragen`; ohne ML-DSA-Schlüssel kein Mitglied eines `VotingSet`.
- ⚑ **E8b, hybride Saat:** `Anweisung::{SaatFestlegen, SaatAufdecken}` (angehängt), `Saatrunde::{festlegungen, aufdeckungen, mischung}`; Festlegen im ersten, Aufdecken im letzten Drittel der Vorepoche, `mischung_abschliessen` am Wechsel (Säumige ruhen wie nach Inaktivität), `hybride_saat(β, Mischung)` für Zuteilung, Stichprobe und Erzeugerplan. Fällt BLS, bleibt die Saat unvorhersagbar, solange ein ehrliches Mitglied aufdeckt.
- Proben mit Gegenprobe je Bein (gültiges BLS mit falschem, fremdem oder gekipptem ML-DSA und umgekehrt), Zertifikat mit fehlender, kurzer, vertauschter Liste; Saat: Fenster, Mitgliedschaft, doppelte, falsche, fremde Werte, Säumige. Neu `tests/simulation_pq.rs` (siehe NODE).
- ⚠️ Weicht vom Whitepaper ab (3.5.2, 4.3, A.1, A.2, A.5); vom Projektinhaber am 2026-12-04 freigegeben, die Änderungen sind für die nächste Fassung gesammelt.

### v0.93.0 (2026-12-04): Schon `Beide` verlangt jeden Validator (`myl-consensus` 0.53.0)

- `alle_bereit_fuer` verlangt seit dieser Fassung auch für `Signaturstufe::Beide`, dass **alle** Validatoren einen quantensicheren Schlüssel veröffentlicht haben: Die Stufe heißt jetzt UND (SHARED_TYPES 0.77.0), und wer keinen zweiten Schlüssel hat, könnte ab dann nicht mehr gültig stimmen. Probe `nur_die_klassische_stufe_verlangt_keine_bereitschaft` mit Gegenprobe (einer ohne Schlüssel hält auch `Beide` auf). Proben auf ML-DSA-87 umgestellt.
- ⚠️ **Befund (5.1):** `alle_bereit_fuer` hat außerhalb der Proben keinen Aufrufer; die Governance verweist auf sie, ruft sie aber nicht. Gebaut wird der Aufruf mit der Doppelprüfung (offene Entscheidung über die Konsenssignaturen); bis dahin kann die Stufe ohnehin nicht geschaltet werden, ohne dass die Kette anhält.

### v0.92.0 (2026-11-23): Ein Bündel trägt höchstens 100 000 Segmente (`myl-ledger` 0.62.0)

- ⚑ **Neue Gültigkeitsregel** (Entscheidung des Projektinhabers vom
  2026-11-23): `buendel_einreichen` weist ein Bündel mit mehr als
  `myl_types::MAX_SEGMENTE_JE_BUENDEL` Segmenten ab
  (`TransitionError::ZuVieleSegmente`), vor der Signaturprüfung. Ohne sie
  konnte ein Pod sein Bündel so groß machen, dass seine Spurablage bei
  keinem Mitglied ankam und kein Prüfer der Stufe 2 nachrechnen konnte.
- Vor dem Start des Testnetzes, also ohne Bruch einer laufenden Kette.
  ⚠️ Je Pod und Epoche wird damit höchstens so viel Arbeit vergütet (bei
  Epochen zu einer Stunde rund 28 Positionen je Sekunde); die Kapazität
  eines Pods wird nach dem Miettag gesetzt.
- Probe: in `die_liste_der_sitzungen_muss_gelten_und_unterschrieben_sein`
  (Deckel plus eins abgewiesen, genau der Deckel angenommen).

### v0.91.1 (2026-11-18): Der Kopf für Nutzer, Betreiber und Entwicklung

- **Der Kopf ist für Nutzer, Betreiber und Entwicklung geschrieben:** ein Absatz in
  einfachen Worten, eine Tabelle, was wer hier findet, und ein Stand, der nennt,
  was heute in Gebrauch ist und was offen ist. Punktnummern des Plans und
  gezählte Tests fallen aus dem Kopf; sie alterten schneller als der Text.
- Der alte Stand erzählte die Phasen vom August; der neue nennt, was der Knoten heute davon nutzt, samt Erzeugerplan, Prüfpunkten und Wechselbelegen.
- Am Code nichts geändert.

### v0.91.0 (2026-11-18): Ein Polynom je Runde, nicht je Epoche (Fund A51, `myl-ledger` 0.61.0)

- ⛔️ **`saat::ableitungskontext` und `saat::rundenabdruck`.** Ein Austeiler
  leitete sein Polynom aus Netz, Epoche und eigener Kennung ab; wem welche
  Sitznummer gehört, stand nicht darin. 📌 Nach einem Zweigwechsel teilte ein
  ehrlicher Knoten dasselbe Polynom noch einmal aus, an die Nummern des
  anderen Zweigs. Lässt ein Erzeuger auf einem Zweig die
  Schlüsseleintragung eines Mitglieds weg, rutschen alle Nummern dahinter,
  und ein Angreifer sammelt auf beiden Zweigen Werte an verschiedenen
  Nummern desselben Polynoms. Mit einem Viertel des Einsatzes (statt der
  Hälfte) bildet er so das Geheimnis jedes ehrlichen Austeilers und kennt
  jede künftige Saat. Jetzt bindet die Ableitung den Abdruck der Runde
  (Mitglieder mit Gewicht, Schlüssel und Nummern, Gesamtgewicht, Schwelle,
  Sitze): Eine andere Runde ergibt ein unabhängiges Polynom, dieselbe nach
  einem Neustart dasselbe. Kenntnisnachweis und Chiffren bleiben am
  öffentlichen Kontext, die Kette prüft unverändert.
- Probe `zwei_zweige_geben_keine_punkte_dazu` mit Gegenprobe im selben Test
  (mit dem alten Kontext rechnet der Angreifer das Geheimnis aus).
  Whitepaper: Die Saat aus dem Stimmsatz ist eine Ergänzung (Fund vom
  2026-11-03); die Abhilfe ändert an ihrer Zusage nichts.

### v0.90.0 (2026-11-17): Das Prüfvolumen ist durch das Bündel gedeckelt (`myl-ledger` 0.60.0)

- ⚑ **Ein Checker bekommt höchstens so viele Positionen gutgeschrieben, wie
  das Bündel Segmente hat** (`faellige_abschliessen`). `positionen` gibt der
  Checker selbst an, und der Checker-Pool zahlt nach Volumen (Anhang B.3);
  📌 bis hierher galt jede Zahl, und ein Checker allein (nur ein Kandidat)
  oder zwei, die sich absprechen, nahmen so den anderen ihren Anteil. Ein
  Verlauf ist nie länger als das Bündel. Eine Regel im Zustandsübergang,
  vor dem Genesis; Pflichtaufträge verlangten schon genau die Zahl ihrer
  Sitzung. Probe `das_volumen_ist_durch_das_buendel_gedeckelt` (`u32::MAX`
  wird zehn; Gegenprobe: sieben bleibt sieben).

### v0.89.0 (2026-11-16): Pflichtaufträge für Sitzungen, die dem Zwilling fehlen (Fund 706, `myl-ledger` 0.59.0, `myl-consensus` 0.52.1)

- ⚑ **Festlegung des Projektinhabers vom 2026-11-16** (Whitepaper 6.4):
  Stufe 1 rechnet je Sitzung ab. Was beide Zwillinge gleich bezeugen, wird
  vergütet; was abweicht, wird über den Differenzbeweis angefochten; was
  einem fehlt, bekommt einen Pflichtauftrag der Stufe 2 und wird bezahlt,
  wenn die Nachrechnung es bestätigt. ⚑ Abweichung vom Whitepaper: Stufe 2
  zieht Fehlendes immer, nicht nur per Los. Die Abrechnung selbst steht im
  Knoten (NODE 0.130.0), hier stehen ihre Bausteine im Zustand.
- ⚑ **Neue Konsensregel in `buendel_einreichen`:** Die Liste der Sitzungen
  eines Bündels (SHARED_TYPES 0.72.0) muss gelten, sonst
  `TransitionError::SitzungslisteUngueltig`, geprüft vor der Signatur. Eine
  leere Liste gilt; ein solches Bündel wird wie zuvor als Ganzes verglichen.
  Die Liste ist mitunterschrieben: Wer sie nach dem Unterschreiben ändert
  oder streicht, scheitert am Aggregat.
- **`OffeneStichprobe.pflicht`**: je Pflichtauftrag Pod, Stelle im Bündel,
  Sitzung und Zahl ihrer Segmente. `auftraege_anlegen` trägt daraus
  **`Pruefauftrag.gebunden`** ein. Die Kette kennt die Folge unter
  `segments_root` nicht; deshalb nimmt ein Checker nur einen Verlauf an, der
  genau diese Sitzung in dieser Länge ist (`Pruefauftrag::bindung_traegt`).
  Passt die Stelle nicht zur Sitzung, bleibt der Auftrag unvollständig.
- **`Vorbehalt.pflicht`**: der Vorbehalt einer Sitzung, die dem Zwilling
  fehlt, mit der Stelle seines Auftrags. `faellige_abschliessen` gibt ihn
  nur frei, wenn der Auftrag einig schließt, kein Checker eine Abweichung
  aufdeckt und jeder so viele Positionen nachgerechnet hat, wie die Sitzung
  Segmente hat. Uneinig, unvollständig oder mit Abweichung bleibt er zurück
  und verfällt mit der Sperrfrist. Ein Urteil gegen den Zwilling gibt ihn
  nicht frei (der Zwilling hat die Sitzung gar nicht bezeugt); ein Urteil
  gegen den Pod selbst lässt alle seine Vorbehalte der Epoche verfallen.
- **`PFLICHTAUFTRAEGE_JE_PAAR` = 4**: so viele Sitzungen je Paar und Epoche
  werden höchstens nachgerechnet, die größten zuerst, abwechselnd je Seite;
  was darüber hinaus fehlt, bleibt unvergütet. Die Grenze hält die Prüflast
  fest, die ein Paar auslösen kann, wie `DIFFERENZEN_JE_GRUPPE` es für
  Differenzbeweise tut.
- ⚠️ **Der Zustand ändert seine Form:** `Pruefauftrag`, `Vorbehalt` und
  `OffeneStichprobe` tragen je ein angehängtes Feld. Ein gespeicherter
  Zustand der vorigen Fassung mit offenen Aufträgen oder Vorbehalten lässt
  sich mit dieser nicht weiterlesen.
- ⚠️ **Was bleibt:** Ohne Checker entsteht kein Auftrag (ein Netz aus einem
  einzigen Paar ohne Miner außerhalb der Pods), und der Vorbehalt verfällt.
  Bleiben die Checker eines Pflichtauftrags aus, trägt der ehrliche Pod den
  Ausfall dieser Sitzung.
- Proben `die_liste_der_sitzungen_muss_gelten_und_unterschrieben_sein`
  (falsche Summe, nicht aufsteigend, leere Sitzung, nach dem Unterschreiben
  verschoben oder gestrichen) und
  `ein_pflichtauftrag_gibt_nur_einig_und_ganz_den_vorbehalt_frei`
  (Gegenproben: nicht die ganze Sitzung, einer deckt nicht auf, beide decken
  eine Abweichung auf; die Bindung an Sitzung und Länge). `myl-consensus`
  zieht nur das neue Feld in seinen Bündeln nach.

### v0.88.0 (2026-11-15): Die Anmeldung verlangt eine Netzadresse, die ein Schlüssel ist (Fund 701, `myl-ledger` 0.58.0)

- ⚑ **Neue Konsensregel in `miner_anmelden`:** Ist die Netzadresse kein
  Ed25519-Punkt (`PeerIdBytes::ist_ed25519_punkt`, SHARED_TYPES 0.69.0),
  wird die Anmeldung mit `TransitionError::NetzadresseKeinPunkt`
  abgewiesen, bei der ersten wie bei einer Neuanmeldung, und der Zustand
  bleibt unverändert. Bisher nahm die Kette rund die Hälfte aller Folgen
  von 32 Bytes an, aus denen der Knoten keine `PeerId` machen konnte: Der
  Miner stand dann in Register, Pods und Stimmsatz und war für niemanden
  erreichbar. Geprüft nach den billigeren Schritten (Unterzeichner,
  Schlüssel zur Kennung).
- ⚠️ Eine Kette, die eine solche Anmeldung schon enthält, lässt sich mit
  dieser Fassung nicht weiterrechnen; auf der Probekette baut kein Knoten
  so eine Adresse (er trägt seine eigene ein).
- Probe `eine_netzadresse_ohne_punkt_wird_abgewiesen`; Gegenprobe: ohne die
  Prüfzeile rot. 160 Proben grün.
- **Die Anmeldung ist ihr eigener Besitznachweis**, jetzt im Kommentar von
  `miner_anmelden` begründet: Unterzeichner, Kennung und Schlüssel hängen
  über SHA-256 am selben BLS-Schlüssel, also ist die Transaktion mit ihm
  unterschrieben, und unter einem Rogue Key kann niemand unterschreiben. Das
  trägt, solange jede Unterschriftsart ihr eigenes Präfix hat.

### v0.87.1 (2026-11-14): Ohne fremde Projekte als Vorbild (`myl-ledger` 0.57.1)

- Die festen Fristen eines Prüfauftrags (`pruefung.rs`, Modulkopf und Feld `frist`) und zwei Einträge dieses Changelogs (Wurzel v3, Schiedsrunde) nannten fremde Projekte als Vorbild; die Aussage steht jetzt für sich. Kein Verhalten geändert.

### v0.87.0 (2026-11-08): Was ein Konto verbrannt hat (`myl-ledger` 0.57.0)

- ⚑ `AccountState::burn_stand` (angehängt, ändert die Kontobytes und damit die
  Zustandswurzel), `verbrannt_in`, `burn_vermerken`: je Konto nur der letzte
  Stand, von der nächsten Epoche überschrieben, also ohne Aufräumen und für
  Zeugen geeignet.

### v0.86.2 (2026-11-08): Kommentare

- Kommentare und Changelog nennen keine fremden Projekte mehr. Kein Code.

### v0.86.1 (2026-11-08): Der Zonenhebel über die Zwillinge, gemessen (`myl-scheduler` 0.19.2)

- ⚑ **Neuer Test `zonenzuteilung::tests::der_zonenhebel_ueber_die_zwillinge`**
  gegen die echte Zuteilung und `redundancy::zwillingspaare`: 60 ehrliche
  Miner in drei Zonen, ein Angreifer mit 24 Kennungen, 300 Epochen. Ein
  Zwillingspaar ganz beim Angreifer (alle Positionen beider Pods):
  gleichmässig verteilt nie, mit dem Zonenhebel (die Hälfte in einer
  leeren Zone) in 11 Epochen (3,7 %). Beide Zwillinge an der ersten
  Position beim Angreifer, genug für eine Kollusion an dieser Position:
  ohne Hebel in 133, mit in 173. Gegen eine Kollusion an einer Position
  schützt der Vergleich der Zwillinge also nie; die Abwehr ist die
  Stichprobe mit Nachrechnen und Schlachten.
- 📌 **Die naheliegende Abhilfe ist gemessen schlechter:** Paaren in einer
  Reihenfolge aus der Saat ergab schlimmstenfalls 100 bis 151 ganze Paare
  in 300 Epochen, weil sich dann die ganz eigenen Pods des Angreifers
  miteinander paaren. Die Paarung vorwärts nach Pod-Index bleibt.
  Keine Änderung am Verfahren.

### v0.86.0 (2026-11-05): Nach dem Ruhen eine wachsende Wartezeit (`myl-ledger` 0.56.0)

- ⚑ **`stimmsatz::wartezeit`** (CONSENSUS 7.9): Wer wegen Inaktivität ruht
  und sich neu anmeldet, ist erst nach einer Wartezeit wieder Kandidat:
  nach der ersten Ruhe eine Epoche, dann zwei, vier und so fort,
  höchstens die Sperrfrist (`Mitwirkung::ruhepausen`, `wieder_ab`). Ohne
  sie konnte mehr als ein Drittel die Finalität blockieren, ruhen, sich
  neu anmelden und wieder blockieren. Kein Abzug am Einsatz: Im Netzlauf
  kehrte die Finalität nach einem Ausfall von 12 der 28 Miner über das
  Ruhen von selbst zurück. Test `die_wartezeit_waechst`.

### v0.85.1 (2026-11-05): Wer doppelt unterschreibt, kommt nie zurück (`myl-ledger` 0.55.0)

- ⛔️ **`stimmsatz::Mitwirkung::getilgt`**: Nach einem Doppelbeleg
  (`stimmsatz::ausschliessen`) ruht ein Miner für immer; `wieder_bereit`
  (die Neuanmeldung) hebt das nicht auf. 📌 Gefunden im Netzlauf mit einem
  Doppelerzeuger: Bis hierher brachte eine Neuanmeldung auch einen
  Doppelsigner zurück.

### v0.85.0 (2026-11-05): Die Frist bis zum Ruhen als Regel, die Saat der Pod-Bildung (`myl-ledger` 0.54.0, `myl-scheduler` 0.19.1)

- ⚑ **`stimmsatz::Regeln::ausschluss_punkte`**: Ab so vielen Punkten ruht
  ein Mitglied, bisher fest `AUSSCHLUSS_PUNKTE` (96, also 24 verfehlte
  Epochen). Der Knoten setzt den Wert je Netz; nur die Probekette kürzt ihn,
  damit ein Lauf messen kann, ob die Finalität nach einem Ausfall von mehr
  als einem Drittel ohne Abzug am Einsatz von selbst zurückkehrt.
- **Zonenzuteilung:** Die Saat heisst jetzt so (`epochensaat` statt
  `vorheriger_blockhash`), und der Modulkopf sagt, woher sie kommt: seit
  dem 2026-11-03 aus `β`, nur in der Startphase vor der ersten verteilten
  Schlüsselerzeugung aus dem letzten Blockhash. Die offene Frage, welche
  Saat die Pod-Bildung bestimmt (VRF oder Blockhash), ist damit
  entschieden. `vrf_seed` sagt, dass der Knoten nur noch `seed_alpha`
  daraus nimmt.

### v0.84.0 (2026-11-04): Der Erzeugerplan nach Slots (`myl-consensus` 0.52.0, `myl-ledger` 0.53.0)

Der Erzeuger rotiert: Je Slot ist aus der Saat der Epoche ein Mitglied
gezogen, gewichtet nach Einsatz. Seit die Prüfpunkte aller die Sicherheit
tragen, muss der Erzeuger die Kette nur lebendig halten; ein fester
Erzeuger konnte allein zensieren und hielt die Kette an, wenn er ausfiel.

- ⚑ **`erzeugerplan`**: `ziehen(saat, slot, satz)` zieht aus
  `H(MYELITH_ERZEUGERPLAN_v1 ‖ saat ‖ slot)` ein Mitglied in der Ordnung
  der Kennungen, nach Gewicht, rein ganzzahlig; `saat_aus_beta` mit eigener
  Domäne, `naechster_slot`, `slot_bei`, `slotbeginn`. Gezogen wird je Slot,
  nicht je Höhe: Sonst wählte ein Erzeuger durch Bauen oder Auslassen, wer
  nach ihm dran ist.
- ⚑ **Slots nach der Uhr, nicht Versuche je Höhe.** Ein Versuch ohne Zeit
  liesse jedes Mitglied sofort beliebig viele gültige Blöcke bauen (es
  sucht je Höhe den Versuch, in dem es gezogen ist), und ein längerer Zweig
  überholte die ehrliche Kette und spulte die Epochen vor. Ein Slot ist ein
  Zeitabschnitt ab der Unix-Zeit; ein Zweig wächst höchstens um einen
  Block je Slot seiner Erzeuger. Die Kette
  rechnet weiter nie mit der Uhr.
- ⚑ **`BlockHeader::slot`**, angehängt.
- ⚑ **Doppelt erzeugt heisst: derselbe Slot.** `Doppelbeleg::Erzeuger`
  verlangt dieselbe Höhe und denselben Slot. Nach einem Zweigwechsel baut
  ein ehrlicher Erzeuger an derselben Höhe womöglich noch einmal, aber nie
  im selben Slot.
- ⚑ **`LedgerState::erzeugersaat`** (die Saat des Plans der laufenden
  Epoche, gesetzt am Wechsel aus `β` der Vorepoche, sonst die alte weiter)
  und **`LedgerState::letzter_slot`**, beide im Kopf und in der Wurzel.
- Tests: gezogen nach Gewicht über 6 000 Slots, Slot und Saat ziehen neu,
  ein Mitglied ohne Gewicht nie; der Beleg nur im selben Slot.

### v0.83.0 (2026-11-04): Rückwege für das Zurückrollen (`myl-ledger` 0.52.0)

- ⚑ **Ein angewandter Block lässt sich zurücknehmen**:
  `LedgerState::sicherung_behalten` schliesst wie `sicherung_verwerfen` ab,
  hebt aber die Kopie des Kopfs und je Sammlung das Journal (alter Wert je
  zuerst berührtem Schlüssel) als `Rueckweg` auf;
  `LedgerState::zuruecknehmen` spielt ihn zurück, bei mehreren Blöcken der
  jüngste zuerst. Danach stehen Inhalt und Wurzel wie vor dem Block, und
  alles Berührte gilt als geändert (der Baum folgt). Klein gegen den
  Zustand: Der Kopf hält von der Historie nur die Gipfel, ein Journal nur,
  was der Block berührte.
- `Sammlung::journal_nehmen` und `Sammlung::rueckweg_gehen` dafür.
- Test: zwei Blöcke, auch mit einem Schlüssel, den beide berühren,
  rückwärts zurückgenommen, in Inhalt und Wurzel wie davor.

### v0.82.0 (2026-11-04): Die Quelle jeder Prüfpunktstimme, Rechtfertigung und Endgültigkeit (`myl-consensus` 0.51.0, `myl-ledger` 0.51.0)

Vorbereitung auf einen rotierenden Erzeuger: Sobald Zweige möglich sind,
reicht eine Stimme, die nur Höhe und Block nennt, nicht mehr für haftbare
Endgültigkeit. Wer an 150 für einen Zweig und an 300 für einen anderen,
vor 150 abzweigenden stimmt, hinterließe keinen Beleg.

- ⚑ **Jede Stimme nennt ihre Quelle** (`pruefpunkt::Quelle`, Feld `quelle`
  in `Pruefpunktstimme` und `Pruefpunktzertifikat`, Trennzeichen
  `MYELITH_PRUEFPUNKT_v3`): den jüngsten gerechtfertigten Prüfpunkt, Genesis
  als Höhe null mit Hash null. Die Quelle liegt vor dem Ziel und ist
  Genesis oder ein Prüfpunkt; Stimmen mit verschiedenen Quellen ergeben
  kein Zertifikat.
- ⚑ **Rechtfertigen und endgültig machen sind zwei Stufen**: Ein
  Zertifikat rechtfertigt sein Ziel; endgültig wird seine Quelle, wenn das
  Ziel der direkt folgende Prüfpunkt ist
  (`Pruefpunktzertifikat::schliesst_ab`). 📌 Mit nur einer Stufe könnte ein
  ehrlicher Knoten, der ein Zertifikat nicht gesehen hat, auf einen
  längeren Zweig wechseln und dort mit derselben Quelle stimmen, und zwei
  Geschichten wären endgültig, ohne dass jemand eine Regel brach. Preis:
  ein Prüfpunkt Verzug bis zur Endgültigkeit, keine Nachricht mehr.
- ⚑ **Widersprüche** (`pruefpunkt::widersprechen`): zwei Stimmen desselben
  Wählers für dieselbe Höhe mit anderem Block, anderer Bindung oder anderer
  Quelle, oder eine Stimme, die eine andere umschließt (`q1 < q2 < z2 <
  z1`). Beide sind ein `Doppelbeleg::Pruefpunkt`; die Art im Vermerk ist 1
  für dieselbe Höhe und 2 für das Umschließen, die Höhe beim Umschließen das
  spätere Ziel.
- **Zustand** (`myl-ledger`): `pruefpunkt_gerechtfertigt` (Höhe und Block
  des jüngsten getragenen Zertifikats) und `pruefpunkt_quellen` (je
  Prüfpunkt der laufenden und der vorigen Epoche die Quelle, die beim
  Anwenden seines Blocks gerechtfertigt war; jede Stimme für ihn nennt genau
  sie). `pruefpunkt_bestaetigt` ist jetzt der jüngste endgültige Prüfpunkt.
  Beide Felder gehen in die Zustandswurzel.
- Tests: Quelle unterschrieben und in der Form geprüft, Abschluss nur über
  den direkten Nachfolger, beide Widersprüche und was keiner ist, Beleg
  über eine umschließende Stimme und über eine andere Quelle.

### v0.81.0 (2026-11-04): Die Bindung an die kommenden Sätze (`myl-consensus` 0.50.0, `myl-ledger` 0.50.0)

Im langen Netzlauf vom 2026-11-03 schrumpfte der Stimmsatz aus dem Zustand
von acht auf drei Mitglieder: Abstimmen durften nur die Mitglieder des
Satzes von außen, alle anderen fielen wegen Inaktivität heraus. Ab jetzt
trägt der Satz aus dem Zustand die Finalität (im Knoten), und dafür muss
ein Neuling ihm folgen können, ohne den Zustand zu haben.

- ⚑ **Jede Prüfpunktstimme unterschreibt eine Bindung** (`bindung` in
  `Pruefpunktstimme` und `Pruefpunktzertifikat`, Trennzeichen
  `MYELITH_PRUEFPUNKT_v2`): den Hash der Sätze für `e + 1` und `e + 2`, wie
  der Zustand sie nach dem Block führt (`myl_ledger::stimmsatz::bindung`).
  Ein Zertifikat des Satzes von `e` bestätigt damit, wer danach trägt.
  Stimmen mit verschiedenen Bindungen ergeben kein Zertifikat.
- ⚑ **Ein Widerspruch in der Bindung ist ein Doppelbeleg**: zwei Stimmen
  derselben Höhe für denselben Block mit verschiedenen Bindungen. Sonst
  könnten zwei Zertifikate zwei verschiedene kommende Sätze bestätigen.
- 📌 **Nicht im Blockkopf:** Der Blockhash deckt alle Transaktionen; ein
  Beleg über ein Kopffeld hätte den ganzen Block tragen müssen. Die
  Bindung in der Stimme macht einen Beleg zu Zertifikat und zwei Sätzen,
  einige KB je Epoche.
- Tests: Die Bindung ist unterschrieben, eine andere trägt nicht, Stimmen
  verschiedener Bindungen ergeben kein Zertifikat, ein Doppelbeleg über
  die Bindung trägt.

### v0.80.0 (2026-11-03): Die Saat aus dem Stimmsatz (`myl-consensus` 0.49.0, `myl-ledger` 0.49.0)

Entscheidung des Projektinhabers nach scharfer Prüfung. Die Saat der
Stichprobe kam aus einem Prüfpunktzertifikat (die Unterzeichnermenge wählt,
wer es zusammenstellt), die Epochensaat aus dem letzten Blockhash (den
wählt sein Erzeuger). Bei 2 % Stichprobe kommen 300 gefälschte Segmente
mit einer festen Saat zu 0,23 % durch, mit 2¹⁰ probierten zu 91 %.

- ⚑ **`myl_ledger::saat`**: je Zielepoche `e` eine Runde aus dem Satz von
  `e`, angelegt am Wechsel nach `e − 1`; Sitze nur für Mitglieder mit
  eingetragenem Verschlüsselungsschlüssel. In `e − 1` nach Dritteln:
  Austeilen, Beschweren, Offenlegen, je bei der Aufnahme geprüft.
  Abschluss am Wechsel nach `e`: qualifiziert, wer ausgeteilt und jede
  Beschwerde beantwortet hat; ⛔️ mehr als ein Drittel des Gewichts, sonst
  gilt der alte Schlüssel weiter. Anteile in `e` und `e + 1`, ab der Schwelle
  steht `β_e`.
- Drei neue Register im kleinen Baum: `verschluesselung` (19),
  `saatrunden` (20), `austeilungen` (21).
- **Fünf Anweisungen, angehängt**: `SaatschluesselEintragen`,
  `SaatAusteilen`, `SaatBeschweren`, `SaatOffenlegen`, `SaatAnteile`.
- ⚑ **Die Gebühr zählt die Prüfungen mit**: je Bindungspunkt und
  Kenntnisnachweis, je Anteil, je Offenlegung eine Prüfeinheit; sonst wäre
  eine Paarungsprüfung zum Preis von Bytes zu haben.
- 8 neue Ledger-Tests (eine Runde bis `β`, Fenster, Schweigen auf eine
  Beschwerde, beantwortete Beschwerde, Rückfall auf den alten Schlüssel,
  falsche Anteile, Mitglieder ohne Schlüssel, Phasen).

### v0.79.0 (2026-11-03): Stimmen als Transaktion, Teilnahme nach Punkten, Korrelationsstrafe (`myl-consensus` 0.48.0, `myl-ledger` 0.48.0)

Nach einer Angriffsprüfung auf Wunsch des Projektinhabers („alles umsetzen,
was einer kritischen Prüfung und dem Ausschluss besserer Alternativen
standhält“).

- ⛔️ **Eine Prüfpunktstimme als Transaktion** (`Anweisung::PruefpunktBezeugen`,
  angehängt): Ein Mitglied des Stimmsatzes bezeugt einen Prüfpunkt mit dem
  Hash, den die Kette dort hat; die Unterschrift der Transaktion ist seine.
  Gezählt wie eine Unterschrift im Zertifikat, je Prüfpunkt einmal, in der
  laufenden und der vorigen Epoche. 📌 Ohne sie gibt es beim Ausfall von
  mehr als einem Drittel kein Zertifikat und damit für niemanden einen
  Beleg; die Inaktivitätsregel hätte dann den ganzen Satz hinausgeworfen.
  Zugleich entscheidet der Erzeuger nicht mehr allein, wessen Unterschrift
  zählt (Topfanteil, Teilnahme): Stimmen werden
  einzeln verbucht. Der Hash bindet die Stimme an den Zweig, sonst nähme
  ein Mitglied an zwei Zweigen zugleich teil.
- ⚑ **Teilnahme nach Punkten**: Erfüllt ist eine
  Epoche, wer mindestens halb so viele Prüfpunkte gestimmt hat wie das
  beste Mitglied; sonst 4 Punkte, sonst einer zurück; ab 96 ruht er bis zur
  Neuanmeldung, die die Punkte löscht. Geurteilt wird über die vorvorige
  Epoche (eine Epoche Nachfrist); ohne jede Stimme im Satz gar nicht.
  📌 Vorher hielt eine Stimme je 23 Epochen ein Mitglied im Satz. Neu im
  Ledger: `stimme_vermerken`, `stimme_vermerkt`, `ausschliessen`,
  `gesamtgewicht`; `Mitwirkung` führt `punkte` und je Prüfpunkt ein Bit statt
  der letzten aktiven Epoche; `fortschreiben` nimmt keine Unterschriften mehr.
  ⚠️ Ein Abzug am Einsatz für Inaktivität wartet auf den wechselnden
  Erzeuger: Ein fester könnte Stimmtransaktionen zensieren.
- ⛔️ **Doppelsignaturen, Buchführung für die Korrelation:** `doppelbelege`
  führt je Widerspruch `Doppelbuchung` (Epoche, Schlachtmasse davor,
  genommen); neu `einsatz_verbrennen` und `kuendigungen_festhalten` (wer
  geschlachtet wurde, haftet mit seiner Kündigung bis zum Ende der
  Sperrfrist für eine spätere Korrelationsstrafe).
- Die Hashes der Prüfpunkte der laufenden und der vorigen Epoche stehen im
  Zustand (`pruefpunkt_hashes`, höchstens 24).
- ⛔️ **`timestamp_ms` ist unverbindlich** und gehört nie in den Rechenpfad.
  📌 Geprüft und verworfen: eine Untergrenze am Vorgänger schützte nichts
  (jeder spätere Wert bliebe frei), eine Obergrenze hinge an der Uhr des
  Prüfenden.
- Drei neue Tests im Ledger, darunter gegen das Selten-Stimmen und gegen den
  Ausschluss des ganzen Satzes ohne jede Stimme.

### v0.78.0 (2026-11-03): Wechselgrenze, Arbeitsschwelle, Startphase, Inaktivität (`myl-ledger` 0.47.0)

7.8, nach einer Angriffsprüfung des Projektinhabers („sind alle relevanten
Angriffsvektoren geschlossen?“) und seiner Entscheidung für die Empfehlungen.

- ⛔️ **Wechselgrenze ein Vierundsechzigstel** des alten Gewichts je
  Epoche statt eines Drittels, mindestens ein Mindesteinsatz. 📌 Ein Drittel
  ist nur die Obergrenze, unter der ein Lichtclient einen Wechsel prüfen
  kann: Bei einer Stunde je Epoche hielte ein Angreifer mit gut doppeltem
  ehrlichem Einsatz nach 2 Stunden mehr als ein Drittel, nach 4 Stunden mehr
  als zwei Drittel. Jetzt rund 27 und 71 Stunden. Die Untergrenze ist klein
  gewählt, sonst wäre ein kleines Netz schnell übernommen.
- ⛔️ **Startphase**: Bis das Ziel erstmals tragfähig ist (`tragfaehig`:
  mindestens vier Mitglieder, keines mit einem Drittel, das Mindestgewicht)
  wird kein Satz geführt; dann gilt es ganz, wie eine Genesis, und es geht
  nie zurück. 📌 Mit der Grenze ab dem ersten, winzigen Satz hätten früh
  eingetragene Scheinidentitäten den Satz lange beherrscht.
- ⚑ **Arbeitsschwelle** (Entscheidung A3, jetzt im Satz): Die abgeklungene
  bezeugte Arbeit muss einen Bruchteil des **nach Einsatz gewichteten**
  Medians der Kandidaten erreichen. 📌 Ein Median über Köpfe liesse sich
  mit Scheinidentitäten ohne Arbeit auf null drücken. Abklingen um ein
  Vierundzwanzigstel je Epoche.
- ⚑ **Inaktivität**: Wer 24 Epochen in keinem
  Prüfpunktzertifikat unterschrieben hat, fällt aus dem nächsten Satz und
  ruht bis zur Neuanmeldung; gezählt ab seinem Eintritt. Ohne diese Regel
  stünde die Finalität für immer, sobald ein Drittel ausfällt. ⚠️ Eine
  Strafe am Einsatz wegen Inaktivität fehlt.
- Neues Register 18 `mitwirkung` (abgeklungene Arbeit, letzte Unterschrift,
  ruhend) im kleinen Baum; `fortschreiben` nimmt die Regeln, die Arbeit und
  die Unterschriften der Epoche und behält den Satz der Vorepoche (ein
  Zertifikat des letzten Prüfpunkts einer Epoche kommt erst in der nächsten
  an). `MinerAnmelden` hebt das Ruhen auf. Fünf Tests.
- ⚠️ **Vor dem Umschalten (Schritt 2) offen:** eine Nachfrist für
  Nachzügler im Zertifikat (sonst stünden die Langsamsten nie darin und
  fielen als inaktiv heraus), Rollentrennung Erzeuger und Finalität,
  Wechselbelege für Neulinge (7.3 und 7.4) und die Haftung über Höhen (eine
  Stimme bindet die Kette der Prüfpunkte).

### v0.77.0 (2026-11-02): Der Stimmsatz aus dem Zustand, Schritt 1 (`myl-ledger` 0.46.0)

7.8, entschieden mit dem Projektinhaber nach kritischer Prüfung.

- ⚑ **`stimmsatz`** (neues Modul): Über die Prüfpunkte stimmen **alle**
  eingetragenen Miner mit mindestens dem Mindesteinsatz, Gewicht der
  Einsatz (A3); geprüft gegen die 21 mit dem meisten
  Einsatz (feste Elite) und eine Auslosung nach Einsatz (bei 21 Sitzen und
  20 % Angreifer in 4 von 100 Epochen gebrochen, sicher erst bei rund 512
  Sitzen und mit Restrisiko). Für sehr viele Validatoren ändert sich nur der
  Transport der Stimmen (Aggregationsstufen), nicht die Regel.
- ⚑ **Vorlauf zwei Epochen**: Der Satz für `e + 2` wird am Ende von `e`
  bestimmt.
- ⚑ **Wechselgrenze**: Zuwächse zusammen höchstens ein Drittel des alten
  Gewichts je Wechsel, darüber alle anteilig gekürzt (keine Reihenfolge, die
  Grosse bevorzugt); Abgänge sofort.
- **Zwei neue Register im kleinen Baum:** 16 `stimmsaetze` (die Sätze der
  kommenden Epochen), 17 `einsaetze` (der Einsatz je Konto, gespiegelt beim
  Hinterlegen, Kündigen und Schlachten). So berührt der Wechselblock keinen
  Zeugen, auch bei sehr vielen Minern.
- ⚠️ Neue Zustandswurzel: Konsensänderung, nur zusammen mit allen Knoten.
- **Schritt 1:** bestimmt und geführt, wirkt noch nicht; das Umschalten
  braucht eine Regel für den Erzeuger (7.7).
- Tests `der_wechsel_ist_begrenzt_und_anteilig`,
  `fortschreiben_legt_den_satz_fuer_uebernaechste_epoche_ab`.

### v0.76.1 (2026-10-31): Eine Regel für den Beschuldigten (`myl-ledger` 0.45.1)

- ⚑ **`pruefung::beschuldigter`**: wen eine Abweichung an einer Layer
  trifft, aus der Besetzung der gezogenen Epoche (hinter dem letzten Bereich
  das Mitglied mit dem letzten, der Kopf). Die Schiedsrunde nutzt sie wie
  bisher, jetzt auch das Protokoll des Checkers (NODE 0.99.3): eine Regel an
  einer Stelle.
- Test `der_beschuldigte_folgt_dem_layerbereich`.

### v0.76.0 (2026-10-30): Durchsicht des Zustands auf unbegrenzte Einträge (`myl-ledger` 0.45.0)

Nach dem Fund bei den Credits (v0.75.0) jedes Feld von `LedgerState` und
seinen Sammlungen durchgesehen: Ist es begrenzt, und wodurch? Begrenzt durch
Fristen, Fenster, Ablauf oder Leeren je Epoche sind die übrigen; zwei waren
es nicht, beide im kleinen Register, das jeder zustandslose Knoten ganz hält.

- ⛔️ **Künftige Zusagen höchstens `ZUSAGE_VORLAUF_EPOCHEN` (8) voraus.**
  Von den geltenden blieb je Miner nur die jüngste, die künftigen waren
  unbegrenzt: Je Gebühr liess sich eine weitere für jetzt+1, +2 … stapeln.
  Der Knoten sagt für die nächste Epoche zu; je Miner bleiben höchstens neun.
- ⛔️ **`doppelbelege_aufraeumen` am Epochenwechsel.** Jeder gebuchte
  Widerspruch blieb für immer; gebraucht wird er nur gegen doppeltes
  Schlachten innerhalb der Sperrfrist. Fällt, wenn `gebucht + SPERRFRIST <
  jetzt` (dann liegt auch die Tat davor, und ein neuer Beleg würde ohnehin
  abgewiesen).
- ⚠️ `speicher_aufnehmen` hat noch keinen Aufrufer ausserhalb der Tests;
  wer es verdrahtet, braucht eine Grenze oder eine Bezahlung.
- Tests `doppelbelege_fallen_nach_der_sperrfrist`, Vorlauf in
  `eine_zusage_gilt_ab_ihrer_epoche_unter_dem_registrierten_schluessel`.

### v0.75.0 (2026-10-30): Credits je Verfall zusammengelegt (`myl-ledger` 0.44.0)

📌 Fund aus dem langen Podlauf `nacht-bereit`, aus der Klasse von Fund 144:
Jeder Kauf von Credits (`burn_to_credits`) hängte an `AccountState.credits`
einen Eintrag an; zusammengelegt wurde nie, Verfallenes nur beim Ausgeben
entsorgt. Der Testverkehr verbrennt laufend, und so wuchs der Zustand von
32 KB auf 2,6 MB in anderthalb Stunden, bei gleichbleibender Zahl von Konten.
Jeder Zeuge, der ein solches Konto berührte, trug die ganze Liste: Median
526 KB je Block statt unter 1 KB, und die zustandslosen Knoten kamen nicht
mehr nach (siehe NODE 0.98.1).

- ⛔️ **Ein Eintrag je Verfalls-Epoche**, und ein Kauf entsorgt Verfallenes
  (in einem Übergang, nie beim Lesen, wie bei `gekuendigt`). Den Verfall
  legt der Knoten fest (Epoche plus eins), nicht der Käufer; je Konto
  bleiben damit höchstens zwei Einträge.
- Ein Überlauf beim Zusammenlegen wird vor jeder Änderung abgelehnt.
- ⚠️ Die Zustandswurzel ändert sich für Konten mit mehreren Käufen
  derselben Epoche: Konsensänderung, nur zusammen mit allen Knoten.
- Test `credits_bleiben_begrenzt` (tausend Käufe ergeben einen Eintrag,
  Verfallenes fällt, Überlauf ändert nichts).

### v0.74.0 (2026-10-30): Der Zeugensammler für mehrere Lieferanten (`myl-consensus` 0.47.0)

Seit auch volle Knoten Zeugen liefern (NODE 0.98.0), kann ein Block mehrere
Köpfe haben.

- ⛔️ **Je Unterzeichner ein Kopf, auch für einen bekannten Block**: Bisher
  galt die Grenze nur, solange der Block unbekannt war; danach hätte einer
  beliebig viele Köpfe zum echten Blockhash unterschreiben und den echten
  aus der Bytegrenze drängen können.
- ⚑ **`fehlende` über alle Köpfe des Blocks**: Nur die Lücken des ersten
  Kopfes zu fragen hiesse, dass ein anderer nie fertig wird, wenn der erste
  Unterzeichner schweigt.
- `aufnehmen` gibt den Unterzeichner mit heraus: Der Knoten sperrt ihn, wenn
  sein Zeuge nicht trägt.
- Test `der_sammler_ist_begrenzt` erweitert (ein Kopf je Unterzeichner beim
  bekannten Block, Lücken zweier Köpfe).

### v0.73.0 (2026-10-30): Der grosse Baum auf der Platte (`myl-ledger` 0.43.0)

- ⚑ **`LedgerState::baum_auslagern(pfad)`** (SHARED_TYPES 0.62.0): Der grosse
  Baum lagert in Seiten aus; ein Neubau (erster Bau, Sicherheitsnetz)
  lagert wieder dorthin aus. `baum_groessen` für Angaben.
- ⛔️ **Eine Kopie vergisst die Ablage**: Öffnete ein Neubau der Kopie
  dieselbe Datei, leerte er die Seiten des Originals.
- 📌 **`grosswurzel_fest` ohne Kopie**: Die Kopie eines ausgelagerten Baums
  lädt ihn ganz, und das liefe an jedem Prüfpunkt (leichter Abzug).
- Test `ausgelagert_ist_derselbe_zustand` (20 Blöcke: Wurzel, Zeuge und
  Kontobeweise ausgelagert wie im Speicher).

### v0.72.0 (2026-10-30): Vorgemerkte Auszahlungen (`myl-ledger` 0.42.0)

- ⚑ **`auszahlungen_offen`** (klein, Nummer 15 im Zustandsbaum): je Konto,
  was aus Ausschüttungen zusteht und noch nicht gebucht ist.
  `auszahlung_vormerken` fasst je Konto zusammen; **`auszahlungen_buchen`**
  bucht höchstens `AUSZAHLUNGEN_JE_BLOCK` (4096, die Partitionsgrösse von
  SIMD-0118), nach Adresse. Im kleinen Baum, weil der Plan mit den Minern
  wächst wie ihr Register: So berührt der Wechselblock keinen Zeugen, und
  jeder Block höchstens 4096 Konten aus Ausschüttungen.
- Test `vorgemerkte_auszahlungen_werden_begrenzt_gebucht`.

### v0.71.0 (2026-10-29): Das Aufräumen der Sitzungen ist begrenzt (`myl-ledger` 0.41.0)

- ⛔️ **`SITZUNGEN_JE_AUFRAEUMEN` = 10 000** je Epochenwechsel; der Rest rückt
  in das Fach der nächsten Epoche. Ohne Grenze könnte jemand viele
  Sitzungen mit derselben Ablaufepoche eröffnen und den Zeugen des
  Wechselblocks über die Grenze der Zeugenstücke (48 MiB) treiben;
  zustandslose Knoten blieben dort hängen. Eine abgelaufene Sitzung gibt
  nichts mehr aus, sie fällt nur später weg. `sitzung_aufraeumen_hoechstens`
  für Tests.
- ⚑ **Die Zeugengrösse in der Gebühr, kritisch geprüft: keine eigene
  Gebühr.** Jede Anweisung berührt höchstens eine kleine feste Zahl grosser
  Einträge (Absender, Empfänger, Sitzung samt Fach und Hinterlegung); die
  Anweisungen mit Listen berühren nur Kopf und Register. Der Zeuge wächst
  also mit der Zahl der Transaktionen, und die ist über Bytes und
  Prüfeinheit bepreist; der Fall aus der Analyse von Dedaub (billige
  Transaktion, grosser Zeuge) besteht nicht. Offen bleibt die Ausschüttung
  am Epochenwechsel bei sehr vielen Minern (siehe NODE).
- Test `das_aufraeumen_ist_begrenzt`; 136 Tests grün, Clippy sauber.

### v0.70.0 (2026-10-29): Die leichte Form und Kontobeweise (`myl-ledger` 0.40.0)

- ⚑ **`LedgerState::leicht_bytes` und `aus_leicht`**: der Zustand ohne die
  grossen Sammlungen, dahinter die Wurzel des grossen Baums; daraus ein
  zustandsloser Stand mit derselben Zustandswurzel. ⛔️ `aus_leicht` weist
  ab, wenn in einer grossen Sammlung etwas steht (die grosse Wurzel deckte
  es nicht, und so kämen ungeprüfte Konten hinein), und was nicht kanonisch
  ist.
- ⚑ **`Kontobeweis`**, `kontobeweise` (nur ein voller Stand) und
  `kontobeweis_traegt` (gegen die gehaltene grosse Wurzel): ein Konto oder
  sein Fehlen, belegt durch den Pfad im grossen Baum.
- Test `die_leichte_form_und_kontobeweise` (dieselbe Wurzel, danach mit
  Zeugen weiter; geschmuggeltes Konto, Anhängsel, gefälschtes Guthaben und
  behauptetes Fehlen werden abgewiesen); 135 Tests grün, Clippy sauber.

### v0.69.0 (2026-10-29): Zeugen auf dem Draht, keine Hintertür in der Sammlung (`myl-consensus` 0.46.0, `myl-ledger` 0.39.0)

- ⚑ **`zeuge`** (neues Modul in `myl-consensus`): Der Zeuge eines Blocks geht
  in **Stücken** von höchstens 1 MiB, höchstens 48. Der Erzeuger
  unterschreibt einen **`Zeugenkopf`** (Höhe, Blockhash, Hashes aller
  Stücke, `DST_ZEUGENKOPF`); jedes **`Zeugenstueck`** trägt ihn und ist für
  sich prüfbar (`passt`, `traegt`). Die Sicherheit hängt nicht daran (ein
  Zeuge belegt sich über die Wurzel vor dem Block), wohl aber die
  Lebendigkeit: Ohne Unterschrift könnte jeder einem Block ein falsches
  Stück voranschicken oder das Netz der Zustandslosen fluten.
- ⚑ **`Zeugensammler`**, begrenzt: Bytes insgesamt (das älteste Unfertige
  fällt), Köpfe je Höhe (`KOEPFE_JE_HOEHE` = 4) und je Höhe und
  Unterzeichner einer. **`erwarten(hoehe, blockhash)`**: Ist der Block
  bekannt, gilt dort nur noch sein Kopf, und der bekommt immer Platz; wer
  vorher Köpfe mit Unsinn unterschrieb, verdrängt den echten nicht.
  `fehlende` für die Nachforderung.
- ⛔️ **`Sammlung` ohne `Deref`**: Darüber war jede `BTreeMap`-Methode
  erreichbar, die die Sammlung nicht selbst hat (`get_key_value`,
  `first_key_value` …), und ein solcher Lesezugriff ginge still an
  Aufzeichnung und Abdeckung vorbei; ein Prüfer rechnete dann mit einem
  Wert, den kein Zeuge belegt. Jetzt muss jeder Zugriff durch die
  Sammlung; **`als_map`** gibt die ganze `BTreeMap` nur ausdrücklich und
  zählt als Zugriff auf das Ganze; `s[&k]` liest über `get`.
- ⛔️ **Stille Zugriffe nur in der Kiste** (`wert_still`, `enthaelt_still`,
  `alle`): Sie zählen nicht als Zugriff und gehören nicht in den
  Blockpfad. Für den zustandslosen Knoten gibt es
  **`LedgerState::konten_still`** (nicht im Blockpfad).
- Tests `zerlegt_geprueft_zusammengesetzt`, `der_sammler_ist_begrenzt`;
  Konsens 288, Ledger 134 Tests grün, Clippy sauber.

### v0.68.0 (2026-10-29): Zustandslos prüfen, leere Konten fallen weg (`myl-ledger` 0.38.0)

- ⚑ **Zwei Bäume, Wurzel v3** (zustandslose Validierung, Festlegung des
  Projektinhabers vom 2026-10-29): `SHA-256("myelith-zustand-v3" ‖ SHA-256(Kopf) ‖ kleine Wurzel
  ‖ grosse Wurzel)`. Der **grosse** Baum trägt, was mit den Teilnehmern
  wächst (`GROSSE_SAMMLUNGEN`: Konten, Sitzungen, Speicher,
  Hinterlegungen, Ablauffächer); der **kleine** die Register, die mit den
  Minern wachsen. Ein prüfender Knoten hält den kleinen ganz, vom grossen
  nur die Wurzel.
- ⚑ **Der Zeuge eines Blocks** (`Zeuge`): je grosser Sammlung die
  berührten Einträge mit ihrem Wert davor und der Teilbaum über ihre Pfade
  (SHARED_TYPES 0.60.0). Der Erzeuger: `aufzeichnen_beginnen`, anwenden,
  `zeuge_nehmen`, dann erst `wurzel` (der grosse Baum steht beim Zeugen
  noch auf dem Stand davor). Der Prüfer: `zeuge_einsetzen` (Wurzel davor
  und jeder Eintrag gegen den Teilbaum), anwenden, `wurzel`,
  `zeuge_eingehalten`, `zeuge_abschliessen`; `zustandslos` macht aus einem
  vollen Stand den eines Prüfers mit derselben Wurzel. `Zeugenfehler`:
  unlesbar, fremde Wurzel, Eintrag falsch, unvollständig, nicht voll.
- ⚑ **`Sammlung` zeichnet auf und hält teilweise**: Eigene Lesemethoden
  (`get`, `contains_key`, `iter`, `len` …) gehen denen der `BTreeMap` vor.
  Beim Erzeuger merkt sich jeder Zugriff den Wert davor, gelesen wie
  geändert, auch fehlende; beim Prüfer ist ein Zugriff ausserhalb des
  Zeugen ein **Fehlgriff**, und was über die ganze Sammlung läuft, ist in
  beiden Lagen einer (es lässt sich nicht bezeugen). `anzahl`, `alle`,
  `enthaelt_still`, `wert_still` zählen nicht als Zugriff (für Baum und
  Angaben über den Knoten).
- ⚑ **Ablauffächer der Sitzungen** (`sitzungsablauf`,
  `sitzungsablauf_bis`): Beim Eröffnen kommt eine Sitzung in das Fach der
  Epoche, in der sie wegfällt; `sitzung_aufraeumen` liest nur die fälligen
  Fächer und liefert die weggefallenen. 📌 Bis hierher ein `retain` über
  alle Sitzungen je Epochenwechsel, und die Kette suchte danach über alle
  Hinterlegungen; bei einer Milliarde Teilnehmern ein Durchlauf über den
  ganzen Bestand, und kein Zeuge könnte ihn belegen.
- ⚑ **Nonce-Boden und leere Konten** (kritisch geprüft statt eines Ablaufs
  ungenutzter Konten): Ein Konto, das in Epoche E entsteht, beginnt mit
  der Nonce E·2³² (`AccountState::neu`); `leere_konten_entfernen` nimmt je
  Block die leeren unter den geänderten heraus, O(geändert). Ein
  Staubkonto bläht den Zustand so nicht auf, und eine alte Transaktion
  greift an derselben Adresse nicht wieder. Ein Ablauf mit Wiederbelebung
  über einen Beweis (Stellar, EIP-7736) ist zurückgestellt: Er braucht
  Archivknoten mit allen abgelaufenen Einträgen, und Konten mit Guthaben
  dürfen ohnehin nicht verfallen.
- Gemessen (Release, eine Million Konten, Block mit 2000 Überweisungen,
  200 an neue Konten): ohne Zeugen 22 ms, mit Zeugen 32 ms, **Prüfer ohne
  Konten 29 ms**; Zeuge 1,7 MB (Teilbaum 1,4 MB, rund 4000 Konten).
- Tests `ein_pruefer_ohne_grosse_sammlungen_rechnet_denselben_block`
  (Überweisungen, neues Konto, geleertes Konto fällt weg, Sitzung auf und
  zu; Gegenproben: Zeuge nach dem Block, fehlendes Konto, gefälschtes
  Guthaben), `aufzeichnung_und_teilweise_haltung`,
  `leere_konten_fallen_weg_und_der_nonce_boden_schuetzt`; Ledger 134 Tests
  grün, Clippy sauber; Konsens, Tokenomics, Governance, Verifier,
  Simulation, Testclient grün.

### v0.67.0 (2026-10-29): Jede Unterschrift einmal (`myl-consensus` 0.45.0)

- **`pruefe_alle_ausser`**: wie `pruefe_alle`, ohne die Transaktionen, die
  dieser Knoten schon geprüft hat; das Ergebnis ist dasselbe, die Prüfung
  hängt nur an den Bytes. **`Transaktion::kennung`**: SHA-256 über die
  Bytes samt Unterschrift. 📌 Seit der Prüfung vor dem Mempool prüfte jeder
  Knoten jede Transaktion zweimal; im Durchsatzlauf mit 14 Knoten auf
  einem Rechner sank die Decke von rund 1750 auf rund 1040 je Sekunde.
- Test `schon_gepruefte_werden_uebersprungen`.

### v0.66.0 (2026-10-29): Die Zustandswurzel aus dem Baum (`myl-ledger` 0.37.0)

- ⚑ **Die Zustandswurzel** (Skalierung, Festlegung des Projektinhabers vom
  2026-10-29): `SHA-256("myelith-zustand-v2" ‖ SHA-256(Kopf) ‖ Baumwurzel)`.
  Der Kopf sind die Einzelwerte (erschöpfend zerlegt: Ein neues Feld baut
  nicht, bis es zugeordnet ist); die 14 Sammlungen, die mit Teilnehmern und
  Nutzung wachsen, stehen im Zustandsbaum (SHARED_TYPES 0.59.0).
  📌 Bis hierher SHA-256 über den ganzen Zustand je Block: bei einer
  Million Konten 127 ms, länger als ein Blocktakt.
- ⚑ **`Sammlung`**: eine `BTreeMap`, die geänderte Schlüssel merkt und auf
  Wunsch ein Journal der alten Werte führt; gelesen wird über `Deref`,
  geändert nur über ihre Methoden (`retain` nur lesend, `veraendern` für
  Code, der eine `BTreeMap` will, `nehmen` statt `std::mem::take`).
- **`LedgerState::wurzel`** schreibt den Baum mit dem Geänderten fort,
  **`commitment`** rechnet alles neu (für Tests und seltene Prüfungen),
  beide gleich. **`sichern` / `zuruecksetzen` / `sicherung_verwerfen`**
  statt einer Kopie des ganzen Zustands; **`als_epoche`** für Ableitungen
  unter anderer Epoche ohne Kopie.
- ⚑ **Das Sicherheitsnetz**: Stimmt die Zahl der Einträge im Baum nicht mit
  den Sammlungen, ging eine Änderung am Merken vorbei; dann wird neu
  gebaut (die Wurzel bleibt richtig), in Tests schlägt es laut an.
  📌 Beim Einbau so gefunden: zwei `std::mem::take` am Epochenwechsel.
- Gemessen (Release, eine Million Konten, 2000 Änderungen je Block): 12,5 ms
  je Block statt 157 ms (Wurzel und Kopie); einmaliger Aufbau 3,8 s.
- ⚠️ Die Zustandswurzel ändert sich; eine Kette einer älteren Fassung lässt
  sich nicht weiterführen.
- Tests `die_fortgeschriebene_wurzel_ist_die_neu_gerechnete`,
  `zuruecksetzen_stellt_inhalt_und_wurzel_wieder_her`,
  `das_journal_spielt_alles_zurueck`, `kodiert_wie_eine_btreemap`,
  `veraendern_und_nehmen_werden_gemerkt`; 131 Tests grün.

### v0.65.0 (2026-10-29): Die Rückbuchung (`myl-ledger` 0.36.0)

- ⚑ **`Vorbehalt`** (Whitepaper 6.4: „Rückbuchung der vTFE-Gutschrift“,
  Festlegung des Projektinhabers vom 2026-10-29): Was die Pods einer
  uneinigen Gruppe verdient hätten (je Paar halbiert wie bei einer
  einigen), bleibt zurückgehalten. `vorbehalt_entscheiden`: Wird ein Pod
  überführt, verfällt sein Vorbehalt und der seines Zwillings wird frei;
  `vorbehalte_faellig` zahlt freie am nächsten Wechsel aus und lässt
  unfreie nach der Streitfrist verfallen. So bekommt ein ehrlicher Pod
  seinen Lohn, sobald der andere überführt ist, und hat Grund, den
  Differenzbeweis zu melden. Neu im Zustand (angehängt): `vorbehalte`,
  `rueckbuchungen`.
- 📌 **Kein zweiter Auftrag für dasselbe Segment**: In `gezielt22` traf ein
  Differenzbeweis ein schon gezogenes Segment; der zweite Auftrag bekam nie
  eine Festlegung (sie ging an den ersten) und schloss unvollständig.
  `auftraege_anlegen` überspringt jetzt ein Segment mit offenem Auftrag;
  die Checker wären dieselben.
- Test `der_ehrliche_zwilling_bekommt_seinen_lohn_nach_dem_urteil`, Probe
  im Test des Differenzbeweises; 117 Tests grün.

### v0.64.0 (2026-10-29): Uneinige Zwillinge werden genau geprüft (`myl-ledger` 0.35.0, `myl-consensus` 0.44.0)

- ⚑ **`Uneinigkeit`** (Whitepaper 6.4: eine Abweichung in Stufe 1 „wirkt
  über Slashing“; wer falsch rechnete, entscheidet Stufe 2): Am Wechsel
  legt die Kette jedes Paar ab, das zwei Bündel mit verschiedener
  Ausgabenwurzel einreichte, mit Wurzeln, Kandidaten, Ersatz und
  Besetzung, eine Epoche lang. **`differenz_melden`**: Ein
  Differenzbeweis, der gegen beide Bündel trägt, legt für genau das
  abweichende Segment in beiden Pods einen Prüfauftrag an; höchstens
  `DIFFERENZEN_JE_GRUPPE` (4) je Paar, jedes Segment einmal.
- ⚑ **Warum nicht das ganze Paar ziehen** (kritisch geprüft, Festlegung
  des Projektinhabers vom 2026-10-29): Mit der Obergrenze für volles
  Ziehen könnte das eine falsche Segment unentdeckt bleiben, und ein Pod
  könnte seinen ehrlichen Zwilling mit einem einzigen falschen Segment um
  die Vergütung bringen, ohne sicher gefunden zu werden. Der
  Differenzbeweis findet die Stelle immer und belastet die Prüfer nur mit
  ihr.
- **`Anweisung::DifferenzMelden`** (angehängt). Neu im Zustand
  (angehängt): `uneinigkeiten`.
- Test `ein_differenzbeweis_legt_je_pod_einen_auftrag_an`.

### v0.63.0 (2026-10-29): Die Schiedsrunde (`myl-ledger` 0.34.0, `myl-consensus` 0.43.0)

- ⚑ **`Streitfall`** (Whitepaper 6.6, Festlegung des Projektinhabers vom
  2026-10-29): `faellige_abschliessen` öffnet je Auftrag mit aufgedeckter
  Abweichung einen Streitfall mit der frühesten behaupteten Stelle, dem
  Anfechter und dem **Beschuldigten aus der Besetzung der gezogenen
  Epoche** (`OffeneStichprobe::besetzung`, `Pruefauftrag::besetzung`, je
  Position Miner und Layerbereich). Wurzel und Segmentzahl des Bündels
  stehen im Auftrag und im Fall, damit der Verlauf auch nach weiteren
  Ziehungen geprüft werden kann.
- **`schiedsstimme`** (einmal je Validator, bis zur Frist; ob er im
  Stimmsatz steht, sagt die Kette) und **`streitfaelle_entscheiden`**:
  mehr als zwei Drittel des Gewichts für eine Seite entscheiden
  (`PodFalsch`, `AnfechtungFalsch`), ohne Mehrheit bis zur Frist verfällt
  der Fall. Das Fenster ist fest, gleich wer wann einreicht.
- **`Anweisung::SchiedsstimmeAbgeben`** (angehängt).
- Neu im Zustand (angehängt): `streitfaelle`; `Besetzung` als Typname.
- Tests: `das_komitee_entscheidet_mit_mehr_als_zwei_dritteln_oder_der_fall_verfaellt`,
  der Streitfall im Test der einzelnen Abweichung (Beschuldigter aus dem
  Layerbereich).

### v0.62.0 (2026-10-29): Prüfaufträge mit Festlegen vor Aufdecken (`myl-ledger` 0.33.0, `myl-consensus` 0.42.0)

- ⚑ **`myl_ledger::pruefung`** (Whitepaper 3.3, 6.8 (b), Anhang B.3;
  Festlegung des Projektinhabers vom 2026-10-29):
  - `OffeneStichprobe` hält jetzt, wer prüfen darf: `pruefkandidaten` (die
    Miner ohne Pod, darunter die des Pods in Bereitschaft) und je Pod
    `ersatz` (die Mitglieder der übrigen Zwillingsgruppen, genommen nur
    ohne Kandidaten).
  - `auftraege_anlegen`: je Ziehung ein `Pruefauftrag` mit bis zu zwei
    Checkern (`pruefer_waehlen`, geordnet nach `SHA-256("myelith-pruefer" ‖
    Epoche ‖ Pod ‖ Index ‖ Kennung)`) und zwei festen Fristen in Blöcken.
  - `festlegen` bis zur ersten Frist; `aufdecken` erst, wenn alle
    festgelegt haben oder die erste Frist vorbei ist, bis zur zweiten, und
    nur, was zur eigenen `festlegung` passt (Hash über Befund, Salz und
    Kennung). Der `Pruefbefund` trägt den Hash der Logits an der letzten
    Position, den keine Spur enthält.
  - `faellige_abschliessen`: alle gleich aufgedeckt heisst einig, das
    geprüfte Volumen (Positionen) geht auf `LedgerState::pruefvolumen`;
    verschieden oder unvollständig zahlt niemanden. **Jede aufgedeckte
    Abweichung** steht im Abschluss, auch wenn der zweite Checker
    schweigt: Ein ehrlicher Checker genügt.
  - Neu im Zustand (angehängt): `pruefauftraege`, `pruefvolumen`.
- **`Anweisung::PruefungFestlegen` und `PruefungAufdecken`** (angehängt),
  gebündelt bis `PRUEFUNGEN_JE_TX` (64) je Transaktion: Ein Pod allein wird
  voll gezogen, und eine Transaktion je Ziehung sprengte die Grenze je
  Absender im Mempool (so im ersten Test geschehen).
- ⚠️ Die Zustandswurzel ändert sich; eine Kette einer älteren Fassung lässt
  sich nicht weiterführen.
- Tests: `die_wahl_ist_fest_und_ohne_doppelte`,
  `ohne_kandidaten_kommt_der_ersatz_aus_der_anderen_gruppe`,
  `festlegen_dann_aufdecken_und_einig_gibt_volumen`,
  `eine_abweichung_allein_wird_ein_streitfall_aber_nicht_bezahlt`,
  `verschiedene_befunde_ohne_abweichung_sind_uneinig`.

### v0.61.0 (2026-10-28): Zwillingspaare (`myl-scheduler` 0.19.0, `myl-ledger` 0.32.0, `myl-consensus` 0.41.1)

- ⚑ **`myl-scheduler::zwillingspaare`** (Whitepaper 3.4 und 4.4): je zwei
  Pods, die jedes Segment beide rechnen, disjunkt, in der Folge der
  Indizes, mit Vorzug für eine andere bestimmte Zone; ein übriger Pod hat
  keinen Zwilling. Kette und Ortsdienst bilden die Paare aus derselben
  Zuteilung. Probe mit Gegenprobe (wer ein Mitglied teilt, wird kein
  Zwilling).
- **`LedgerState.zwillinge_einig` und `zwillinge_uneinig`** (angehängt):
  gezählt am Epochenwechsel (NODE 0.77.0). ⚠️ Das Format des Zustands
  ändert sich.
- **`LedgerState.stichprobe_wurzeln` und `OffeneStichprobe.wurzeln`**
  (angehängt; Stufe 2): je bezeugtem Bündel der gezogenen Epoche Pod,
  `segments_root` und Segmentzahl. Dagegen prüft ein Knoten eine gelieferte
  Spur (NODE 0.77.0).
- ⚑ **`myl-scheduler::zwillingsgruppen` und `bereitschaft`** (Festlegung
  des Projektinhabers vom 2026-10-28): die Paare; ein übriger Pod bildet
  keine Gruppe, sondern steht in **Bereitschaft** (rechnet nicht, wird nicht
  vergütet, später Checker), bis genug Miner für ein weiteres Paar da sind.
  So bleibt r = 2 (Whitepaper 3.4) ohne Mehrarbeit; eine Dreiergruppe hätte
  dieselbe Arbeit dreimal gerechnet. Welche Miner die Bereitschaft trifft,
  mischt die Epochensaat mit der Podbildung jede Epoche neu. Nur ohne
  jedes Paar (ein Netz mit einem Pod) ist jeder Pod eine Gruppe für sich
  (Anlaufregel). Probe `ein_uebriger_pod_steht_in_bereitschaft` mit
  Gegenproben (zwei, die ein Mitglied teilen: jeder allein, keiner in
  Bereitschaft; leer).
- **`LedgerState.zurueckgehalten`** (angehängt): je Miner die vTFE eines
  Pods, der allein rechnete, mit der Epoche der Freigabe (nach der
  Streitfrist); **`OffeneStichprobe.voll`** (angehängt): die Pods, deren
  Segmente alle gezogen werden (Anlaufregel, NODE 0.77.0).
- `myl-consensus`: Die Bündel der Proben tragen das neue Feld; kein
  anderes Verhalten.
- `myl-scheduler` 0.19.0 (132 Tests), `myl-ledger` 0.32.0 (118),
  `myl-consensus` 0.41.1 (285), grün, Clippy sauber.

### v0.60.0 (2026-10-28): Der Credit-Preis in Feinauflösung (`myl-ledger` 0.31.0)

- ⚑ **`LedgerState::credit_preis_fein`** (neu, am Ende des Zustands):
  der Credit-Preis als Festkomma mit 32 Nachkommabits, zu Genesis aus
  `credit_price`. Die Kette schreibt ihn seit NODE 0.76.0 je Epoche nach der
  Auslastung fort (Whitepaper 5.4, Festlegung des Projektinhabers vom
  2026-10-28: κ = 1/6, Ziel 0,8, Untergrenze der Kleinstbetrag);
  `credit_price` ist sein gerundeter Wert, mindestens 1. 📌 Ohne die
  Nachkommastellen bliebe ein kleiner ganzzahliger Preis stehen: Ein
  Schritt von 3,4 % rundet unter rund 15 Kleinstbeträgen auf null, einer
  von 12,5 % unter rund 4. ⚠️ Der Zustand ändert damit sein Format; eine
  Kette einer älteren Fassung lässt sich nicht weiterführen.
- `myl-ledger` 0.31.0. 118 Tests grün, Clippy sauber; abhängige Kisten
  gegen die neue Fassung geprüft (siehe NODE 0.76.0).

### v0.59.0 (2026-10-28): Die Gebühr zählt auch die Prüfung; Stimmen der Validatoren (`myl-consensus` 0.41.0, `myl-ledger` 0.30.0)

- ⚑ **Gebühreneinheiten statt Bytes** (Festlegung des Projektinhabers vom
  2026-10-28): `block::PRUEFEINHEIT` (1 000) und
  `Transaktion::gebuehreneinheiten`, die Bytes und eine Prüfeinheit je
  Unterschrift. Gemessen kostet die Prüfung einer Unterschrift so viel wie
  rund tausend Bytes; eine Gebühr nur nach Bytes bepreiste das Teuerste an
  einer Transaktion nicht. Der Grundpreis bewegt sich weiter um ein Achtel.
- `myl-ledger` Zustand `pruefpunkt_stimmen`: die Unterschriften je
  Validator in den Prüfpunktzertifikaten der laufenden Epoche, Grundlage
  der Auszahlung des Validatorentopfs (NODE 0.75.0).
- ⚠️ Der Zustand hat ein Feld mehr; eine Kette einer älteren Fassung lässt
  sich nicht weiterführen.
- 285 Tests in `myl-consensus`, 118 in `myl-ledger` grün, Clippy sauber.

### v0.58.0 (2026-10-28): Alle Unterschriften eines Blocks auf einmal (`myl-consensus` 0.40.0)

- ⚑ `block::pruefe_alle`: prüft die Unterschriften vieler Transaktionen
  erst als Stapel (`myl_types::bls::verify_batch`); trägt er, gelten alle
  als geprüft, sonst jede einzeln mit genau dem Ergebnis von `pruefe`. Das
  Ergebnis ist dasselbe wie einzeln, bis auf eine Fehlerwahrscheinlichkeit
  von 2⁻⁶⁴ je Stapel. Ein
  Block mit falschen Unterschriften kostet so viel wie bisher.
- Anlass: Ein Block mit 4 096 Transaktionen brauchte beim Anwenden 1 909 ms,
  fast nur für die Unterschriften; mit `pruefe_alle` 362 ms (NODE 0.74.0).
- Probe `pruefe_alle_gibt_dasselbe_wie_einzeln` (alle gültig, eine
  verfälscht, fremdes Netz, eine einzelne).
- 285 Tests in `myl-consensus`, `myl-ledger` 118 unverändert grün, Clippy sauber.

### v0.57.0 (2026-10-27): Gebühren (`myl-consensus` 0.39.0, `myl-ledger` 0.29.0)

- ⚑ **`Transaktion::max_gebuehr`** (Festlegung des Projektinhabers):
  höchstens so viel Gebühr zahlt der Absender; unterschrieben wie alles
  andere (`transaktionsbytes` nimmt das Feld auf). `signiere` sagt ohne
  Grenze zu (`u64::MAX`), `signiere_mit_grenze` mit.
  `Transaktion::gebuehrenbytes` zählt die kodierte Transaktion.
  ⚠️ Ändert die Kodierung jeder Transaktion; alte Ketten sind nicht lesbar.
- `myl-ledger`: Der Zustand führt `grundpreis_je_byte`, `gebuehren_epoche`
  (die Gebühren der laufenden Epoche), `gebuehren_validatoren` (der Topf
  der Validatoren, bis es eine Gewichtsquelle für sie gibt) und
  `hinterlegungen` (je Art und Kennung wer wie viel hinterlegt hat). Die
  Regeln dazu stehen im Knoten (NODE 0.72.0).
- Fuzz-Korpus: zwei Transaktionen mit dem neuen Feld
  (`korpussaat::transaktionen_fuer_den_fuzzer`, über
  `KORPUS_TRANSAKTION_NACH`); die älteren Saaten lesen sich nicht mehr
  vollständig und bleiben als Regression liegen.
- 284 Tests in `myl-consensus`, 118 in `myl-ledger` grün, Clippy sauber.

### v0.56.0 (2026-10-27): Vertrauensfrist und Doppelbelege (`myl-consensus` 0.38.0, `myl-ledger` 0.28.0)

- ⚑ **Die Vertrauensfrist** (Festlegung des Projektinhabers):
  `einsatz::VERTRAUENSFRIST_EPOCHEN = SPERRFRIST_EPOCHEN * 2 / 3`, also 112
  Epochen; 56 bleiben als Rand, in dem ein Beleg für eine Doppelunterschrift
  noch in einen Block kommt. Abgeleitet, damit sie mit der Sperrfrist wandert.
  Wer sie anwendet, steht im Knoten (NODE 0.71.0).
- ⚑ **Doppelbelege** (`double_signing::Doppelbeleg`): zwei Blöcke derselben
  Höhe vom selben Erzeuger (`Belegblock`: Kopf, Rumpf als rohe Bytes,
  Unterschrift) oder zwei Prüfpunktstimmen eines Wählers für dieselbe Höhe.
  `Doppelbeleg::schuldiger` prüft ohne weiteren Zustand: derselbe Schlüssel,
  dieselbe Höhe, verschiedene Werte, beide Unterschriften tragen; bei
  Prüfpunktstimmen folgt die Kennung aus dem Schlüssel. 📌 **Rohe Bytes statt
  eines Blocks**: Ein Beleg mit Blöcken wäre ein rekursiver Typ (Block,
  Transaktion, Beleg, Block), und beliebig tief verschachtelte Belege liessen
  beim Lesen den Stack wachsen. Dafür `Block::rumpfbytes`,
  `Block::hash_aus_teilen`, `block::erzeugernachricht_zum_hash`.
  Blöcke und Stimmen stehen im Beleg in einer `Box`, ebenso der Beleg in
  der Anweisung (Clippy: grosser Unterschied zwischen den Varianten); an der
  Kodierung ändert das nichts.
- Neu angehängt `Anweisung::DoppelbelegEinreichen`; `DoubleSignError` um
  `VerschiedeneTaeter` und `VerschiedeneHoehen` erweitert.
- `myl-ledger`: Der Zustand führt `doppelbelege` (je Schuldiger, Art, Höhe
  die Epoche der Buchung), damit derselbe Widerspruch nur einmal schlachtet;
  Einträge fallen nach der Sperrfrist weg.
- Proben: `zwei_bloecke_derselben_hoehe_belegen_den_erzeuger`,
  `zwei_pruefpunktstimmen_belegen_den_waehler` (Gegenproben: andere Höhe,
  anderer Täter, derselbe Wert, gefälschte Unterschrift, veränderter Rumpf),
  `der_beleg_ueberlebt_borsh`, `die_vertrauensfrist_liegt_mit_rand_unter_der_sperrfrist`.
- 283 Tests in `myl-consensus`, 118 in `myl-ledger` grün, Clippy sauber.

### v0.55.0 (2026-10-27): Prüfpunkte, Stufe 1 der Endgültigkeit (`myl-consensus` 0.37.0, `myl-ledger` 0.27.0)

- ⚑ **Festlegungen des Projektinhabers vom 2026-10-27:** Ziel ist das
  Whitepaper (Kap. 3.5.2: BFT je Block, Erzeuger rotiert
  per VRF). **Stufe 1 sind Prüfpunkte** alle 150 Blöcke
  (`pruefpunkt::BLOECKE_JE_PRUEFPUNKT`, teilt die Epoche), und zwar über
  **Prüfpunktstimmen statt Runden**: Jedes
  Mitglied unterschreibt (Höhe, Blockhash) des Blocks, den es hat
  (`Pruefpunktstimme`, eigenes Trennzeichen `MYELITH_PRUEFPUNKT_v1`); ab mehr
  als zwei Dritteln des Gewichts entsteht ein `Pruefpunktzertifikat`.
  Geprüft mit demselben Kern wie die Zertifikate der Runden
  (`round_change::pruefe_aggregat`, jetzt `pub(crate)`). Zwei Zertifikate für
  dieselbe Höhe brauchen ein Drittel Doppelstimmen; deren Schlachtung folgt.
- ⚑ **Kopffeld `pruefpunkt: Option<Pruefpunktzertifikat>` ersetzt
  `saatquelle`** (rohe Bytes eines Commitzertifikats mit Blockhash als
  Rückfall). Formatwechsel: Blöcke und Kettendateien des alten Formats sind
  nicht mehr lesbar. Neu angehängt `Konsensnachricht::Pruefpunktstimme`.
- `myl-ledger`: Der Zustand führt `pruefpunkt_bestaetigt` (bis wohin die
  Kette bestätigt ist) und `stichproben_offen` (`OffeneStichprobe`): Beim
  Epochenwechsel werden nur noch die Anteile der bezeugten Bündel
  aufgehoben; gezogen wird mit dem Zertifikat des Wechsels (NODE 0.70.0).
  Im Zustand, damit auch ein Knoten aus einem Abzug dasselbe nächste
  Zertifikat annimmt.
- Proben in `pruefpunkt.rs`: drei von vier tragen, zwei nicht; andere Höhe,
  keine Prüfpunkthöhe, ein Fremder, ein Commit der Runden als Stimme, zwei
  Blöcke in einem Zertifikat: alle abgewiesen. Die Fuzz-Saaten des Blocks
  sind im neuen Format neu geschrieben (eine ohne, eine mit Zertifikat);
  373 000 Mutationen kanonisch.
- 280 Tests in `myl-consensus`, 117 in `myl-ledger` grün, Clippy sauber.

### v0.54.1 (2026-10-27): Der Auszahlungseintrag überlebt die Abmeldung, mit Probe (`myl-ledger` 0.26.2)

- ⛔️ **Festgehalten, nicht geändert** (Festlegung des Projektinhabers vom
  2026-10-27): `miner_abmelden` lässt das Auszahlungskonto stehen. Würde es
  mit der Anmeldung gelöscht, könnte ein Dieb mit dem heissen Schlüssel
  abmelden, sich mit derselben Kennung neu anmelden und als „erste
  Eintragung“ sein Konto setzen. Wer bestohlen wurde, meldet sich mit einem
  neuen Konsensschlüssel an. Ein Wechsel des Auszahlungskontos mit Frist
  wurde verworfen: Widersprechen dürfte dasselbe Konto, das gestohlen ist.
- Probe `abmelden_und_neu_anmelden_leitet_den_ertrag_nicht_um`; Gegenprobe
  (Eintrag beim Abmelden gelöscht) rot.
- `myl-ledger` 0.26.2. 117 Tests grün, Clippy sauber.

### v0.54.0 (2026-10-27): Der Block trägt die Unterschrift seines Erzeugers (`myl-consensus` 0.36.0)

- ⚑ **`Block::unterschrift: Option<Erzeugerunterschrift>`**, angehängt:
  öffentlicher Schlüssel und BLS-Unterschrift über
  `DST_BLOCK_ERZEUGER ‖ Blockhash` (neues Präfix
  `MYELITH_BLOCK_ERZEUGER_v1`). Der Schlüssel kommt mit und keine Kennung,
  denn aus einem Hash folgt kein Schlüssel; die Kennung folgt aus ihm.
- **Der Blockhash deckt die Unterschrift nicht** und ist damit bytegleich zu
  vorher; bestehende Hashes und Ketten bleiben gültig, und keine
  Unterschrift verändert, welcher Block gemeint ist.
  `Block::erzeuger()` sagt `Ok(None)` (unsigniert), `Ok(Some(kennung))`
  (trägt) oder `Err` (steht da und trägt nicht).
- Probe `die_unterschrift_des_erzeugers_traegt_und_bindet_den_block`: trägt,
  Hash unverändert, Borsh rundweg; Gegenproben: ein veränderter Block und ein
  untergeschobener Schlüssel tragen nicht. Zwei Saaten im neuen Format für
  das Fuzz-Ziel `block`. Die Prüfung beim Übernehmen steht im Knoten
  (NODE 0.65.0).
- `tests/fuzzkorpus.rs`: die Mutationsprobe auf stable wie in `myl-types`
  (`mutationen_der_saat_bleiben_kanonisch`): 373 000 Mutationen über die
  sechs Ziele, 9 759 lesbar, alle kanonisch, Block und Transaktion im neuen
  Format eingeschlossen. Kein Fund. 276 Tests grün.
- **Im Netz belegt** (kurzer Podlauf mit Tor, 2026-10-27): Der Erzeuger
  unterschreibt jeden Block; die Kettendatei eines Miners wuchs um 144 Byte
  je Block (Schlüssel 48, Unterschrift 96), und kein Knoten lehnte einen
  Block wegen des Erzeugers ab. Eine Wurzel bei Höhe 12 637.
- 📌 **`Block::hashbytes()`**: die Bytes, die der Blockhash deckt (der Block
  ohne die Unterschrift). Wer Blockbytes weitergibt, die gegen den Hash
  geprüft werden, gibt diese. Bis zum neuen Feld waren sie gleich der vollen
  Kodierung, und der Archivbeleg verliess sich still darauf
  (`myl_ledger::archiv::archiv_belegen` hasht rohe Bytes); mit dem Feld trug
  er nicht mehr, und kein Knoten verdichtete. Gefunden an den
  Verdichtungstests des Knotens, behoben dort (NODE 0.65.0).
- ⚠️ Das Blockformat hat ein Byte mehr; Kettendateien im alten Format liest
  ein neuer Knoten nicht mehr (vor dem Genesis-Block gewollt einfach).
- `myl-consensus` 0.36.0.

### v0.53.0 (2026-10-26): Zwei Quoren schneiden sich, auch an den Rändern von `u64` (Fund 652; `myl-consensus` 0.35.0)

- 📌 **Fund 652: Ein Gesamtgewicht über `u64` brach den Quorumsschnitt.**
  `VotingSet` summierte die Gewichte in u128 und sättigte auf `u64::MAX`;
  Quorumsschwelle und Stimmenzählung sättigen ebenfalls. Lag die wahre
  Summe darüber, gab es zwei Quoren ohne einen gemeinsamen Teilnehmer,
  also zwei bestätigte Blöcke derselben Höhe. Im Betrieb begrenzt die
  Geldmenge den Stake (das Gewicht ist heute der Stake), aber geprüft war
  diese Schranke nirgends. Jetzt ergibt eine solche Summe eine Menge ohne
  Gewicht: Kein Quorum ist erreichbar, der Konsens steht, statt sich zu
  widersprechen (Sicherheit vor Lebendigkeit). An beiden Konstruktoren,
  `for_producers` und `from_members`; die Schnittstelle bleibt.
- ⚑ **`tests/quorumschnitt.rs`** (neu): der Quorumsschnitt als
  Eigenschaftstest über den echten Code, die offene Frage aus dem
  Auditzuschnitt („schneiden sich zwei Quoren wirklich in mehr als einem
  Drittel, auch bei ungleichen Gewichten und Rundungen?“). 3 000 zufällige
  Gewichtsvektoren, je 40 Reihenfolgen mit den beiden Quoren kleinsten
  Schnitts: Dreimal der Schnitt liegt immer über der wahren Summe; wer die
  Drittelschranke erreicht, hält mehr als ein Drittel. Dazu 500 Fälle mit
  Gewichten nahe `u64::MAX`: Niemand erreicht ein Quorum. Gegenprobe mit
  dem sättigenden Verhalten: rot (Riesenfall 0, Schnitt 0).
- `myl-consensus` 0.35.0.

### v0.52.1 (2026-10-26): Eine Sitzung hält ihren Kontrakt über jede Folge (`myl-ledger` 0.26.1)

- ⚑ **Invariante 6 in `tests/invarianten.rs`**:
  `eine_sitzung_haelt_ihren_kontrakt_ueber_jede_folge`. 60 Keime zu je 300
  zufälligen Schritten unter einem Sitzungskontrakt: Beträge bis zum
  Doppelten des Einzellimits, wiederholte und übersprungene Nummern, ein
  Fremder als Handelnder, Widerrufe vom Fremden und vom Inhaber. Nach jedem
  Schritt: Verbrauch nie über dem Budget; eine angenommene Abbuchung nie
  über dem Einzellimit, nie nach dem Widerruf, nie mit verbrauchter Nummer,
  mit genau ihrem Abzug; eine abgelehnte lässt den Zustand bitgleich. Der
  Lauf zählt mit, dass gebucht wird und das Budget an seinen Rand kommt.
  Gegenprobe ohne die Budgetprüfung in `pruefe`: rot (Keim 4, Schritt 53,
  Verbrauch 527 bei Budget 500). Bisher standen diese Grenzen nur an
  getippten Beispielen; die Tür verlässt sich auf sie (Angriffsklassen A17
  und A19 in `SIMULATION/Sicherheitsaudit.md`).
- `myl-ledger` 0.26.1.

### v0.52.0 (2026-10-24): Eine knappe halbe Periode zum Nachladen (`myl-ledger` 0.26.0, Fund 628)

⛔️ **Konsensänderung der Regel, nicht des Formats:** Wann eine Kopie
verstößt, hängt an der Frist. Knoten mit 0.25.0 und 0.26.0 liefen beim
ersten Verstoß auseinander; die Probenetze werden gemeinsam gehoben, ein
Produktivnetz bräuchte eine Aktivierungshöhe.

- ⚑ **`FRIST_VOLLSTAENDIG_EPOCHEN` von 8 auf 31**: so lange hat eine neue
  Kopie für die erste Belegung, bevor verfehlte Epochen zählen. 31 ist das
  Größte, bei dem auch die Nachrückerin einer Kopie, die nie belegt, noch in
  derselben Periode von 64 Epochen fertig wird (31 + 2 + 31). Bei 2 s je
  Block sind das 31 Stunden statt acht.
  📌 Im vollen Archivlauf (NODE 0.59.0) wurde eine ehrliche Kopie ersetzt,
  die lud: 115 200 Blöcke in 509 s, die Frist samt zwei verfehlten Epochen
  waren im Testtakt rund 400 s. Was nachzuladen ist, wächst mit der
  Geschichte, die Frist wuchs nicht mit.
  ⚑ **Erwogen und verworfen: die Kopien eine Periode im Voraus ziehen.** Für
  die Nachrückerin gälte dieselbe Bedingung, das Fenster rückte nur eine
  Periode früher; gewonnen wären belegte Kopien schon zum Dienstbeginn, und
  diese Zwischenzeit decken die Halter. Bezahlt würde mit einem zweiten Satz
  Kopien im Zustand, einer neuen Rolle und Kopien, die eine Periode länger
  bekannt und angreifbar sind.
  ⚠️ **Die Grenze ist verschoben, nicht aufgehoben:** Eine volle Kopie holt
  die ganze Geschichte. Die Frist trägt, solange ein Knoten sie in 31
  Epochen laden kann; auf lange Sicht muss die Haltbarkeit der alten
  Perioden bei den Splittern liegen.
- **J1 (SHARED_TYPES 0.49.0):** Die Ledger-Proben bauen ihre Vorhaben mit
  Empfängerbeweis; die Ausgabe selbst prüft über `myl_types::sitzung::pruefe`
  und brauchte keine Änderung.
- **`FRIST_TEILE_EPOCHEN` = 8**, eigens für die Splitter: Sie holen nur ihre
  Teile der Gruppen einer Periode, das wächst nicht mit der Geschichte. Bis
  hierher teilten sie die Frist der Kopien.
- **Belege:** neu `eine_kopie_hat_zum_nachladen_eine_knappe_halbe_periode`
  (Vollständigkeit erst nach dreissig Epochen: kein Verstoß, kein
  Nachrücker; rot mit Frist 8). Der Splittertest lässt die Teilwurzel jetzt
  in Epoche 64 gelten statt in Epoche 0, wo jede Frist schon verstrichen
  war; erst damit wird er rot, wenn Splitter die Frist der Kopien bekommen.
  📌 Die erste Fassung des neuen Tests leitete seinen späten Beleg aus der
  Frist ab und wanderte mit ihr; die Gegenprobe blieb grün, jetzt steht die
  Zahl fest.

### v0.51.0 (2026-10-24): Die Archivpflicht im Konsens (`myl-consensus` 0.34.0, `myl-ledger` 0.25.0)

⛔️ **Konsensänderung**, zweimal: Der Zustand trägt die Historienwurzel und
den Stand der Archivpflicht; die Probenetze haben dafür neue Startwerte
(`-H1`, NODE 0.58.0). Für ein Produktivnetz bräuchte es eine
Aktivierungshöhe.

- ⚑ **`LedgerState.historie`** (Stufe A2): der Merkle Mountain Range über
  alle Blockhashes (SHARED_TYPES 0.48.0), fortgeschrieben beim Anwenden jedes
  Blocks mit dem Hash seines Vorgängers.
- ⚑ **`myl-ledger::archiv`** (Stufen A5 bis A7), `LedgerState.archiv`:
  - **Ziehung an der Langzeitgrenze** (`grenze_ziehen`): Kopien und Splitter
    aus `myl-types::archivwahl`, dazu die Historienwurzel der Grenze, gegen
    die belegt wird, und der Abschnitt der Splitter.
  - **Beleg** (`archiv_belegen`, `Anweisung::ArchivBelegen`): die Blöcke der
    Stichproben **als Bytes** (der Blockhash ist ihr Hash, wer nur Hashes
    aufhebt, kann nicht belegen) und je ein Beweis. Die erste Belegung einer
    Kopie prüft die Vollständigkeit mit 32 Stichproben über alle Höhen,
    danach 4 je Epoche.
  - **Abschluss je Epoche** (`epoche_abschliessen`): Gutschrift **umgebucht**
    aus dem Treasury-Eingang der Epoche (5 % für Kopien, 2 % für Splitter),
    die Geldmenge folgt weiter allein der Prägeformel. Zwei Epochen in Folge
    ohne Beleg nach der Frist (acht Epochen zum Nachladen) sind ein Verstoß:
    ein Zehntel des haftenden Einsatzes an die Treasury, Vermerk in der
    Verstoßhistorie, das nächste Los rückt nach, eine fehlende Zone zuerst;
    gibt es keinen Freien, ein Splitter, der dann beides hält. ⚑ **Der
    Verstoß wird festgestellt, nicht gemeldet:** Eine Meldung, die jemand
    einreichen muss, bliebe aus, wenn niemand es tut.
  - **Übergabe nach Beweis** (Stufe A6): Die Kopien einer Periode werden an
    der nächsten Grenze Halter, sobald mindestens fünf ihre Vollständigkeit
    belegt haben; sonst halten die alten weiter, ohne Frist. Vor der ersten
    Ziehung und nach einer Periode ohne Ziehung hält jeder.
  - **Splitter** (Stufe A7): Kopien nennen die Teilwurzel
    (`ArchivTeilwurzel`), sie gilt bei fünf gleichen Stimmen; Splitter
    belegen je Epoche einen gezogenen Teil (`ArchivTeilBelegen`). Ein
    Splitter wird nicht ersetzt, sein Index ist sein Teil; die Codierung
    verträgt 32 fehlende. Die Teilwurzeln aller Abschnitte bleiben im
    Zustand, für die Wiederherstellung aus Teilen.
  - ⚠️ **Was Stichproben nicht ausschliessen:** Wer die gezogenen Blöcke erst
    nach dem Ziehen bei anderen holt, besteht ebenfalls. Dagegen stehen die
    übrigen Kopien, die Halter und die Splitter.
- **Neue Fehler:** `NichtArchivkopie`, `ArchivBereitsBelegt`,
  `ArchivbelegUngueltig`.
- **Proben:** fünf im Ledger (Belegen und Übergabe, ohne Übergabe halten
  alle, falsche Belege, Verfehlen und Belohnen, Splitter samt Teilwurzel);
  Gegenproben je Prüfung rot. 📌 **Eine davon war zuerst grün:** Der Fall
  „fremder Teil“ trug auch den falschen Index und fiel schon daran; die
  Pfadprüfung des Teils hatte keinen eigenen Fall. Jetzt einer mit richtigem
  Beweis und anderem Inhalt.

### v0.50.1 (2026-10-22): Eine Werkzeugkette für alle Kisten (`myl-consensus` 0.33.1, `myl-scheduler` 0.18.1, `myl-ledger` 0.24.1)

- `rust-version` auf 1.99 in `myl-consensus`, `myl-scheduler`, `myl-ledger`; die Werkzeugkette steht jetzt einmal,
  in `rust-toolchain.toml` (1.99.0), und die CI baut mit genau ihr statt mit
  einem wechselnden `stable` und zwei Mindestfassungen (1.85 und 1.88).
  Nur das Manifest, kein Code.
- **Belege:** `cargo metadata --locked --offline` gegen den Vorrat in jeder
  Kiste; die Wache der CI hält Fassung und Werkzeugkette zusammen.

### v0.50.0 (2026-10-22): Kein Pod ohne Zusage, Nachziehen, Teilablage, Frist

Stufe 4 des Dispatchers, abgeschlossen. ⚑ **Festlegungen des
Projektinhabers vom selben Tag:** kein Pod ohne Zusage; eine Fristmeldung
wirkt erst mit den eigenen Messungen einer Mehrheit der übrigen Mitglieder.

- `myl-scheduler` 0.18.0:
  - `zuteilung_der_epoche_mit_zusagen` (neu): Miner ohne Zusage für das
    Podmodell stehen in `Zuteilung::ohne_zusage`; jeder Pod wird geprüft,
    und ist er nicht machbar, weicht das schwächste Mitglied
    (`schwaechstes`) und er zieht aus derselben Folge nach
    (`assign_pods_geprueft`, ohne Einwand bitgleich wie bisher).
  - `bereiche_des_pods` nimmt das Podmodell und kennt keinen gleichen
    Rückfall mehr: Eine Position ohne Zusage macht den Pod nicht machbar.
  - Teilablage (P10): `Mitglied::gehalten`; mit gehaltenen Bereichen
    verteilt `verteilen_mit_teilablage` (Intervalle von vorn,
    Binärsuche über die Zeit), ohne sie das Wasserfüllen wie bisher.
  - `reserve_traegt` prüft jeden Bereich samt gehaltenem Teil.
- `myl-ledger` 0.24.0: `LedgerState::{podmodell, fristsperren}`;
  `zusage_einreichen` prüft gegen das Podmodell (ohne Podmodell gilt nur
  reiner Speicher); `geltende_zusage` beachtet die Fristsperre;
  `modellzusage_der_epoche`; `fristverstoss_einreichen` mit `Fristkontext`:
  Mehrheit der übrigen über der Frist, dann gilt die Zusage in der nächsten
  Epoche nicht, und das Konto bekommt einen Verstoß.
- `myl-consensus` 0.33.0: `Anweisung::FristverstossEinreichen`, angehängt.
- ⚠️ **Ein bekannter Hebel, benannt:** Eine Zusage wirkt auf die
  Pod-Bildung einer Epoche, deren Saat schon feststeht; wer sie ändert,
  ändert, wer in die Mischung kommt. Das ist dasselbe Ein-Bit-Gewicht je
  Miner, das die Abmeldung heute schon hat.
- **Belege:** Teilablage gezielt und über 2000 Zufallspods, das schwächste
  Mitglied, die Pod-Bildung über 20 Saaten mit Gegenprobe, Zusage gegen
  das Podmodell und Fristmeldung im Ledger; `cargo test` rc=0 in allen
  drei Kisten.

### v0.49.0 (2026-10-22): Die Zusage auf der Kette und der Schnitt eines Pods

Stufe 4 des Dispatchers, Pakete P4 und P5. Die Zusage mit ihren Modellen
(`myl-types` 0.45.0) war bisher eine Datei neben dem Knoten; die Kette
kannte sie nicht und konnte deshalb nicht danach schneiden.

- **`myl-consensus` 0.32.0:** neue Anweisung `ZusageEinreichen { zusage }`,
  hinten angehängt, damit die Kennungen der übrigen bleiben.
- **`myl-ledger` 0.23.0:** `State::zusagen` je Miner (Genesis leer).
  `zusage_einreichen` prüft, dass der Halter der Unterzeichner ist und
  registriert, und prüft die Unterschrift mit dem **registrierten**
  Schlüssel. Eine Zusage für dieselbe Epoche ersetzt die vorige; behalten
  werden die kommenden und die jüngste geltende. `geltende_zusage(state,
  miner, epoche)` liest sie. Neuer Fehler `ZusageUngueltig`, hinten
  angehängt.
- **`myl-scheduler` 0.17.0:**
  - `verteilen_geordnet` hält die Reihenfolge der Positionen und gibt den
    Kopf der letzten. In der Kette hängen Besetzung, Übernahme und
    Bündelprüfung an der Position; die Verteilung darf sie nicht umstellen.
  - `bereiche_des_pods` ergibt einen `Podschnitt`: `Gleich` (der Schnitt
    von heute), `Verteilt` oder `NichtMachbar`, mit `grenzen()` je
    Position. Gleich bleibt er, solange kein Netzmodell feststeht, ein
    Mitglied keine Zusage für das Modell hat oder ein Mitglied nur einen
    Teil hält (Weg a ist noch nicht verteilt). Nicht machbar ist ein Pod,
    wenn keine Reserve den größten Bereich trägt (Festlegung E4).
  - ⚑ **`lohnt_umplanen` ist entfernt, P6 entfällt.** Die Pod-Bildung
    mischt die Miner jede Epoche neu, ein Pod besteht also nie über eine
    Epochengrenze; eine Schwelle gegen das Wandern der Bereiche hätte
    nichts, woran sie sich halten könnte. Der Modulkopf sagt das.
- **Belege:** neue Proben `eine_zusage_gilt_ab_ihrer_epoche_unter_dem_registrierten_schluessel`
  (Ledger) und `der_schnitt_eines_pods_der_kette` (Scheduler); `cargo test`
  rc=0 in allen drei Kisten (272, 107 und 127 Tests).

### v0.48.0 (2026-10-21): `myl-scheduler` 0.16.0, die Ebenenverteilung und ihre Simulation

Stufe 4 des Dispatchers, vorgezogen und geplant auf Bitte des Projektinhabers (2026-10-21): Ein Pod verteilt seine Ebenen nach Kapazität und gemessener Ebenenzeit seiner Mitglieder statt gleich. Hier P3 (Funktion) und P9a (Simulation). Noch nicht angeschlossen:
Zusage, Pod-Bildung und Umplanen (P4 bis P6) folgen mit dem Drahtformat.

- **`ebenenverteilung::verteilen`** (Konsensbaustein, rein und ganzzahlig):
  machbar nur bei genug Kapazität; der Kopf geht an das schnellste
  Mitglied, das ihn trägt; Wasserfüllen über eine Zeitschranke T per
  Binärsuche, der Rest an die Schnellsten, Gleichstand nach Kennung; die
  Saat mischt die übrigen Bereiche, der Kopf zuletzt. Dazu `engpass_us`,
  `lohnt_umplanen` (`4·neu ≤ 3·alt`) und `reserve_traegt` (Festlegung E4).
- ⚑ **Platz und Zeit des Kopfs getrennt** (`kopf_platz`, `kopf_zeit`):
  beim Bau gefunden, gemessen am Raven Platz 4, Zeit 1.
- **Simulation** (`examples/ebenenverteilung_simulation.rs`, 5000 Pods je
  Lage, k = 4, 40 Ebenen, Knoten 8 bis 64 GiB): Der gleiche Schnitt ist bei
  rund der Hälfte der Pods nicht machbar, die Verteilung bei 99 bis
  100 %. Die Zeit verkürzt die Engpasszeit gegen die Verteilung nur nach
  Kapazität um 3,8 % (fast gleiche Knoten), 30,0 % (zwei Klassen) und
  52,1 % (weit gestreut). Umplanen bei ±5 % Rauschen: 0 Wechsel in 25 000
  Epochen.
- **Belege:** neun Proben, darunter Eigenschaften über 2000 Zufallspods
  (lückenlos, in der Kapazität, Summe gleich, schneller nie weniger;
  mindestens 400 machbar) und eine Gegenprobe mit eingebautem Fehler, die
  drei Proben rot macht. `cargo test` (127) und Clippy rc=0;
  `fassungsprobe` grün.

### v0.47.1 – 2026-10-21 (`myl-scheduler` 0.15.1: der Modulkopf nennt die Zonen)

Der Kopf von `myl-scheduler/src/lib.rs` nannte als dritten Schritt noch
„Geo-Clustering unter Latenz-Constraint (konsumiert LatencyGraph aus
NETWORKING)“. Seit dem 2026-09-01 bilden Zonen aus der Registrierung die
Cluster (`zonenzuteilung`), und `myl-types` 0.44.0 hat `LatencyGraph`
entfernt. Nur der Kommentar; kein Code geändert.

**Belege:** `cargo test` rc=0, Clippy mit `-D warnings` still;
`myl-consensus` und `myl-ledger` mit `cargo check --all-targets` rc=0.

### v0.47.0 – 2026-09-06 (der Schuldspruch bringt seinen Beleg mit)

`Anweisung::SchuldspruchEinreichen` und
`transitions::schuldspruch_einreichen`.

⚑ **`apply_verdict` hat damit seinen ersten Aufrufer**, und zwar einen
mit Nachweis. Der Beleg ist die **eigene Unterschrift des
Beschuldigten** über den strittigen Übergang, in der Rolle Shard; wer
sie nicht hat, kann niemanden benennen.

**Zwei Prüfungen, und die zweite ist die unauffälligere:** Der Beleg
muss tragen, **und** die aus seinem Schlüssel abgeleitete Kennung muss
das beschuldigte Konto sein. Ohne die zweite wäre ein echter Beleg eine
Waffe gegen Dritte.

### v0.46.0 – 2026-09-06 (das Trainingspaar sagt, was es an Unabhängigkeit hergibt)

`Trainingsplan` trägt jetzt `zonendivers`, und `paare_bilden` sucht
zuerst einen Partner in einer **anderen** Zone.

⚑ **Der Fund kam aus der verzahnten Simulation, nicht aus dem Code.**
Die Inferenz hat für ihre Redundanzpaare seit jeher eine
Zonenpräferenz und meldet in `Redundanzzuteilung::zonendivers`, wenn es
keine gab. **Das Training hatte beides nicht:** Gepaart wurde nach
Podnummer, und niemand erfuhr, ob die beiden Pods überhaupt getrennt
stehen. Ein falsches Δm verdirbt nicht eine Antwort, sondern das
Modell; die Unabhängigkeit ist dort also nicht weniger wert.

⚑ **Erzwungen wird sie trotzdem nicht, und das ist eine Entscheidung.**
Seit die Zonenreste in einen Sammeltopf gehen, sind Pods in einem dünn
besetzten Netz **zonengemischt**, und ein gemischter Pod ist
unbestimmt. Zwölf Miner auf drei Zonen ergeben zwei Pods, beide
gemischt: Es **gibt** kein diverses Paar. Wer hier auf Diversität
besteht, trainiert nie. Das Feld sagt deshalb, welcher Fall eintrat,
statt den einen zu erzwingen oder den anderen zu verschweigen.

**Zwei neue Tests in `shard_assignment`** halten die Kehrseite des
Sammeltopfs fest: Bei fünf Pods tragen die drei zonenreinen die
Diversität allein; kommen alle Pods aus dem Topf, fällt sie, und
`assign_redundant_pods` meldet es.

### v0.45.0 – 2026-09-06 (der Trainingsplan kennt die Tokenzahl)

Der Probekorpus im Scheduler-Test trägt `tokens_je_segment`, wie der
Anker es seit heute verlangt.

**Ältere Einträge** (v0.44.0 und davor, 36 Stück) stehen in der Git-Geschichte dieser Datei: `git log -p -- CONSENSUS/README/README.md`.
