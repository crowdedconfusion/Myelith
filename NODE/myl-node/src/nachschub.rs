//! Blocknachforderung: wie ein Neuling aufholt.
//!
//! # Das Problem, das dieses Modul löst
//!
//! Die Kette hängt am Vorgänger-Hash. Ein Knoten, der Block 1 nie
//! gesehen hat, weist Block 2 zurück, weil dessen Vorgänger ihm
//! unbekannt ist, und danach jeden weiteren aus demselben Grund. **Ein
//! einziger verpasster Block hängt ihn für den ganzen Lauf ab.**
//!
//! Der erste Dreiknoten-Probelauf lief genau so ins Leere: Der Erzeuger
//! war vier Sekunden früher da, baute acht Blöcke, und die beiden
//! anderen wiesen alle acht mit „passt nicht an" zurück.
//!
//! # ⚑ Woran ein Knoten seine Lücke abzählt (Stand 2026-08-27)
//!
//! **Am Höhenfeld des Blockkopfs**, und das gibt es seit dem
//! 2026-08-27. Ein Knoten auf Höhe 0, der Höhe 8 empfängt, weiß damit
//! genau, dass ihm 1 bis 7 fehlen.
//!
//! Zwei frühere Fassungen dieses Absatzes standen daneben, und beide
//! Male aus demselben Grund: Der Protokolltyp trug **kein** Höhenfeld,
//! die Probekette schrieb ihre Höhe in `epoch`, und dieselbe Zahl
//! bedeutete je nach Leser eine Höhe oder eine Epoche. Die erste
//! Fassung schloss daraus, die Lücke sei nicht benennbar; die zweite
//! benannte sie richtig und über ein Feld, dessen Bedeutung eine andere
//! war. **Aufgelöst ist die Doppelbelegung jetzt:** `height` zählt
//! Blöcke, `epoch` folgt aus der Höhe, und die Nachforderung hängt an
//! `height`.
//!
//! # Die Regel, die dieses Modul nicht bricht
//!
//! **Nachgelieferte Blöcke gehen denselben Weg wie verbreitete.** Sie
//! landen in [`crate::kette::Kette::uebernimm`], mit derselben
//! Anschlussprüfung und derselben Nachrechnung der Zustandswurzel.
//!
//! Das ist keine Formsache. Wäre die Nachlieferung ein zweiter,
//! schwächerer Weg in die Kette, wäre sie das Loch: Wer einen Knoten
//! dazu bringt, einen Block **nachzufordern**, bekäme ihn hineingelegt,
//! ohne dass er nachrechnet. Der Nachschub ist ein Transportweg, kein
//! Vertrauensweg.

use borsh::{BorshDeserialize, BorshSerialize};
use myl_consensus::block::Block;

/// Höchstzahl Blöcke je Nachlieferung.
///
/// **Herleitung:** Ein Neuling gegenüber einer langen Kette darf nicht
/// alles auf einmal anfordern; er würde den Gegenüber zum Senden
/// beliebiger Datenmengen bewegen, und das wäre ein Verstärker. 64
/// Blöcke sind bei der Größe eines Probeblocks (unter 200 Bytes)
/// bequem unter der Anfragegrenze und holen eine übliche Lücke in einem
/// Zug.
///
/// Größere Rückstände holt der Knoten in mehreren Runden auf: Jede
/// gelungene Nachlieferung hebt seine Höhe, und die nächste Anfrage
/// beginnt dort.
///
/// 📌 **Seit dem 2026-10-22: 512 statt 64, und dazu ein Deckel in Bytes**
/// ([`in_die_antwort`]). Die Herleitung oben sprach von Bytes, die
/// Grenze zählte Blöcke: Ein echter Block darf so groß sein wie die ganze
/// Antwort, 64 davon passten nicht hinein, und das Nachholen bliebe an
/// der ersten vollen Strecke stehen. Mit dem Deckel in Bytes ist die Zahl
/// keine Schutzgrenze mehr, nur noch eine Obergrenze für leichte Blöcke;
/// im Netzlauf holte ein Neuling 3 860 Blöcke in Schritten von 64.
///
/// ⚑ **Was ein Knoten höchstens ausliefert** (und die Zweigsuche verlangt);
/// die Bytes deckelt [`LIEFERUNG_HOECHSTENS_BYTES`]. Was er je Anfrage
/// selbst verlangt, ist kleiner: [`BLOECKE_JE_ANFRAGE`].
pub const MAX_BLOECKE_JE_LIEFERUNG: u64 = 512;

/// ⚑ **So viele Blöcke verlangt das Nachholen je Anfrage, seit dem
/// 2026-12-04 16.** Ein leerer Block trägt jetzt die
/// Erzeugerunterschrift mit ML-DSA-87 (rund 7,4 KB); 512 davon sprengten den
/// Deckel einer Lieferung ([`LIEFERUNG_HOECHSTENS_BYTES`]), die Antwort brachte
/// nur einen Teil, und die bis zu [`crate::knoten::NACHHOLER`] parallelen
/// Anfragen holten Bereiche weit voraus, während vorn nur eine Gegenstelle
/// lieferte. 16 Blöcke (rund 118 KB) passen ganz hinein, und vier
/// Gegenstellen füllen lückenlos aufeinanderfolgende Bereiche: Über eine
/// Leitung mit 5 % Verlust begrenzt TCP jede Verbindung auf rund 20 KB/s, und
/// erst parallel holt ein Neuling schneller auf, als die Kette im Zeitraffer
/// wächst (Netzlauf in Docker, 2026-12-04; mit 64 Blöcken je Bereich riss
/// die Frist noch). 📌 Zuerst stand die 16 in [`MAX_BLOECKE_JE_LIEFERUNG`]
/// und deckelte damit auch, was ein Knoten ausliefert; die Zweigwahl holt
/// längere Spannen und fand keinen Zweig mehr (drei Proben der Kette).
pub const BLOECKE_JE_ANFRAGE: u64 = 16;

/// Was eine Lieferung an Bytes um ihre Blöcke herum braucht (Marke der
/// Antwort, Länge der Liste), großzügig gerundet.
const LIEFERUNG_RAHMEN_BYTES: usize = 64;

/// **Wie viele der Längen vorn in eine Antwort passen**: mindestens eine,
/// denn ein Block, der allein nicht passt, passt nie, und ohne ihn käme
/// der Nachfragende nicht weiter.
pub fn passende_anzahl(laengen: &[usize], grenze: usize) -> usize {
    let mut summe = LIEFERUNG_RAHMEN_BYTES;
    let mut n = 0;
    for l in laengen {
        summe = summe.saturating_add(*l);
        if summe > grenze && n > 0 {
            break;
        }
        n += 1;
    }
    n
}

/// ⚑ **So viele Bytes trägt eine Lieferung höchstens** (2026-12-04), weit
/// unter der Anfragegrenze: Sie muss auch über die schlechteste Leitung des
/// Netzlaufs (200 ms je Richtung, 5 % Verlust, gemessen rund 20 KB/s je
/// TCP-Verbindung, die sich die Lieferung mit dem Gossip teilt) in der
/// Antwortfrist ankommen. 📌 Seit ein leerer Block die Erzeugerunterschrift mit
/// ML-DSA-87 trägt (rund 7,4 KB statt unter 200 Byte), waren 512 Blöcke 3,8 MB;
/// über eine solche Leitung Minuten, länger als die Frist von 30 s, und ein
/// zurückgefallener Knoten holte nie mehr auf. Auch 512 KiB rissen sie noch.
/// 128 KiB brauchen dort rund sechs Sekunden.
pub const LIEFERUNG_HOECHSTENS_BYTES: usize = 128 * 1024;

const _: () = assert!(LIEFERUNG_HOECHSTENS_BYTES <= myl_types::protocol::MAX_ANFRAGE_BYTES);

/// **Kürzt eine Lieferung auf das, was in eine Antwort passt**
/// ([`LIEFERUNG_HOECHSTENS_BYTES`]). Der Nachfragende setzt an der Höhe
/// danach fort.
pub fn in_die_antwort(mut bloecke: Vec<Block>) -> Vec<Block> {
    let laengen: Vec<usize> = bloecke.iter().map(|b| borsh::to_vec(b).map(|v| v.len()).unwrap_or(usize::MAX)).collect();
    bloecke.truncate(passende_anzahl(&laengen, LIEFERUNG_HOECHSTENS_BYTES));
    bloecke
}

/// So viel Platz hält eine Archivlieferung für ihren Beweis frei: höchstens
/// 64 Geschwister und 64 Gipfel zu 32 Byte, dazu Längen und Zahlen,
/// aufgerundet.
pub const BEWEIS_HOECHSTENS_BYTES: usize = 8 * 1024;

/// Wie [`in_die_antwort`], mit `frei` Bytes Platz für etwas, das neben den
/// Blöcken mitgeht.
pub fn in_die_antwort_mit(mut bloecke: Vec<Block>, frei: usize) -> Vec<Block> {
    let laengen: Vec<usize> = bloecke.iter().map(|b| borsh::to_vec(b).map(|v| v.len()).unwrap_or(usize::MAX)).collect();
    bloecke.truncate(passende_anzahl(&laengen, LIEFERUNG_HOECHSTENS_BYTES.saturating_sub(frei)));
    bloecke
}

/// Was ein Knoten nachfordern kann.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Nachforderung {
    /// Blöcke der Höhen `ab` bis einschließlich `bis`.
    Bloecke { ab: u64, bis: u64 },
    /// Ein Inferenzauftrag an den Pod dieses Knotens (GATEWAY Stufe 4).
    ///
    /// ⚑ **Dieselbe Schiene wie die Blocknachforderung, und das ist
    /// eine Entscheidung.** Ein eigenes Protokoll dafür hätte einen
    /// zweiten Codec, eine zweite Größengrenze und eine zweite Stelle,
    /// an der eine Zerlegung auf fremde Eingaben trifft. Die Schiene
    /// hier trägt Längenpräfix und Deckel bereits.
    ///
    /// **Additiv angehängt, nie eingefügt:** Die Reihenfolge der
    /// Varianten ist Protokollvertrag; ein Knoten alter Fassung liest
    /// die neue Marke nicht und antwortet mit `Nichts`, statt etwas
    /// Falsches zu verstehen.
    Inferenz(myl_types::inferenzauftrag::Inferenzauftrag),
    /// ⚑ **Eine Zeitprobe an den Shard dieses Knotens** (Stufe 4, Frist,
    /// 2026-10-22): Wer fragt, nimmt die Zeit. Angehängt wie alle folgenden.
    Zeitprobe {
        /// Wie viele Positionen.
        positionen: u32,
    },
    /// Nur der Weg, ohne Rechnung: Gegenstück der Zeitprobe.
    Ping,
    /// ⚑ **Ein Stück einer Datei des Netzmodells** (Stufe 4, P11).
    Datei {
        /// Der Name im Artefaktordner, wie das Manifest ihn nennt.
        name: String,
        /// Ab welchem Byte.
        ab: u64,
        /// Wie viele, höchstens `dateidienst::STUECK_BYTES`.
        laenge: u64,
    },
    /// ⚑ **Ein Fristzeugnis an ein Mitglied desselben Pods** (6.8).
    Fristzeugnis {
        /// Die Epoche.
        epoche: myl_types::ids::EpochId,
        /// Der Pod.
        pod: u32,
        /// Wer seine Frist überschritten haben soll.
        gemeldeter: myl_types::ids::MinerId,
        /// Die Messung des Zeugen.
        zeugnis: myl_types::fristmeldung::Fristzeugnis,
    },
    /// ⚑ **Ein Stück eines Zustandsabzugs** (2026-10-22): der Abzug bei
    /// `hoehe`, ab Byte `ab` seines Zustands. Angehängt.
    Abzug {
        /// Die Epochengrenze.
        hoehe: u64,
        /// Ab welchem Byte des Zustands.
        ab: u64,
    },
    /// ⚑ **Blöcke der Geschichte mit Beweis** (Archivknoten, Stufe A4): die
    /// Höhen `ab` bis `bis`, und für die letzte gelieferte ein Beweis gegen
    /// die Historie mit `anzahl` Blöcken. Angehängt.
    Archiv {
        /// Ab welcher Höhe.
        ab: u64,
        /// Bis zu welcher Höhe, einschliesslich.
        bis: u64,
        /// Die Länge der Historie, gegen die bewiesen wird: die Höhe der
        /// Basis des Fragenden.
        anzahl: u64,
    },
    /// ⚑ **Ein Teil für einen Splitter** (Stufe A7): Teil `teil` der Gruppe
    /// an Stelle `stelle` des Abschnitts der Grenze `grenze`. Angehängt.
    Teil {
        /// Die Grenze des Abschnitts.
        grenze: u64,
        /// Die Stelle der Gruppe im Abschnitt.
        stelle: u64,
        /// Welcher der 64 Teile.
        teil: u64,
    },
    /// ⚑ **Eine Anfrage an den Shard dieses Knotens, für einen Pod über
    /// Knoten** (2026-10-26): Ein Koordinator fragt die Shards
    /// der Pod-Mitglieder über deren Knoten; der Knoten reicht die Bytes
    /// unverändert an seinen Shard und die Antwort zurück. Die Bytes sind
    /// eine `myl_pod::shardweg::Shardanfrage` in Borsh; der Knoten liest
    /// nur ihre Marke (siehe [`SHARDANFRAGEN_ERLAUBT`]). Angehängt.
    Shard {
        /// Ordnet die Antwort der Anfrage zu, wenn mehrere unterwegs sind.
        kennung: u64,
        /// Die Anfrage an den Shard.
        anfrage: Vec<u8>,
    },
    /// ⚑ **Ein unterschriebenes PoI-Bündel für den Koordinator seines
    /// Pods** (2026-10-26): Der Torknoten, der den Pod gefahren hat, gibt es
    /// der ersten Position, denn nur sie darf es laut Kette einreichen.
    /// Angehängt.
    Buendel {
        /// Ordnet die Antwort zu.
        kennung: u64,
        /// Das Bündel in Borsh.
        buendel: Vec<u8>,
    },
    /// ⚑ **Eine Spuranfrage der Stichprobe** (2026-10-27, Fund 656): Bis
    /// hierher ging die nackte `Spuranfrage` hinaus, und der Empfänger las
    /// sie als Nachforderung; das niedrigste Byte der Epoche wurde zur
    /// Marke, die Anfrage war unlesbar, und die Prüfung per Stichprobe fand
    /// im Netz nicht statt. Jetzt ist sie eine Nachforderung wie jede. Wer
    /// sie beantworten kann, ist noch offen: Die Segmentzeugnisse hält nur
    /// der Koordinator. Bis dahin antwortet der Empfänger `Nichts` und
    /// schreibt es ins Protokoll. Angehängt.
    Spur(myl_types::Spuranfrage),
    /// ⚑ **Eine Zeitprobe mit Grenze** (2026-10-27, Fund 646): wie
    /// [`Nachforderung::Zeitprobe`], und nach `grenze_ms` hört der Shard auf.
    /// Wer so lange braucht, hat seine Frist überschritten; ohne Grenze
    /// rechnete der Shard eines Lügners seine grosse Probe zu Ende und war
    /// für jeden anderen Messenden besetzt. Angehängt.
    ZeitprobeMitGrenze {
        /// Wie viele Positionen.
        positionen: u32,
        /// Nach wie vielen Millisekunden der Shard aufhört.
        grenze_ms: u32,
    },
    /// ⚑ **Die Zeitprobe mit Saat** (2026-10-28, Fund 669): Die Saat des
    /// Messenden bestimmt die Eingabe des Shards, der Abdruck hängt an ihr;
    /// ohne sie wäre er für dieselbe Anfrage immer derselbe. Angehängt.
    ZeitprobeMitSaat {
        /// Wie viele Positionen.
        positionen: u32,
        /// Nach wie vielen Millisekunden der Shard aufhört.
        grenze_ms: u32,
        /// Frisch je Probe.
        saat: [u8; 32],
    },
    /// ⚑ **Übernimm diese Position** (Whitepaper 6.8, 2026-10-28): an ein
    /// Reservemitglied, dessen Pod einen Inhaber verloren hat. Es prüft
    /// gegen die Kette, ob es Reserve dieses Pods ist und die Ebenen hält,
    /// und startet dann den Shard der Position bis zum Ende der Epoche.
    /// Angehängt.
    PositionUebernehmen {
        /// Zur Zuordnung der Antwort über die Relaisleitung.
        kennung: u64,
        /// Die Epoche, für die es gilt.
        epoche: u64,
        /// Der Pod (Index in der Zuteilung).
        pod: u32,
        /// Die Position.
        position: u32,
    },
    /// ⚑ **Hebe die Spuren dieses Bündels auf** (Stufe 2, 2026-10-28): vom
    /// Ortsdienst beim Einreichen, damit dieser Knoten auf eine Spuranfrage
    /// antworten kann, nachdem sein Shard mit der Epoche endete. Angehängt.
    SpurenAblegen {
        /// Zur Zuordnung der Antwort über die Relaisleitung.
        kennung: u64,
        /// Die Ablage.
        ablage: myl_types::Spurablage,
    },
    /// ⚑ **Der Verlauf eines gezogenen Segments** (Stufe 2, Nachrechnen,
    /// 2026-10-29): an die Mitglieder des Pods, vom zugeteilten Checker.
    /// Die Antwort trägt alle Segmente derselben Sitzung bis zum gezogenen,
    /// mit Beweisen und Tokens ([`myl_types::Spurablage::verlauf`]).
    /// Angehängt.
    Verlauf(myl_types::Spuranfrage),
    /// ⚑ **Der Schiedsbeleg zu einem Streitfall** (T6d, 2026-10-29): an den
    /// Anfechter, vom Validator im Komitee. Angehängt.
    Schiedsbeleg(myl_types::Spuranfrage),
    /// ⚑ **Ein Differenzbeweis** (2026-10-29): an den Koordinator eines der
    /// beiden uneinigen Pods, der ihn meldet. Die Antwort ist `Nichts`.
    /// Angehängt.
    Differenz {
        epoche: u64,
        pod_a: myl_types::ids::PodId,
        pod_b: myl_types::ids::PodId,
        beweis: Box<myl_types::Differenzbeweis>,
    },
    /// ⚑ **Stücke der Zeugen von Blöcken** (zustandslose Validierung,
    /// 2026-10-29), je (Blockhash, Stück), höchstens
    /// [`ZEUGENSTUECKE_JE_ANFRAGE`]: an den Erzeuger oder wer den Block
    /// weiterreichte. Gebündelt, weil eine Verbindung nur
    /// `MAX_ANFRAGEN_ZUGLEICH` Anfragen zugleich trägt und ein aufholender
    /// Knoten viele Zeugen braucht. Die Antwort ist
    /// [`Nachlieferung::Zeugenstuecke`]. Angehängt.
    Zeugenstuecke(Vec<(myl_types::Hash, u16)>),
    /// ⚑ **Der jüngste verankerte leichte Abzug** (2026-10-29): Die Antwort
    /// ist [`Nachlieferung::LeichterAnker`] mit dem Prüfpunktzertifikat, das
    /// der Fragende gegen seinen Stimmsatz prüft. Angehängt.
    LeichterAnker,
    /// Ein Stück eines leichten Abzugs; die Antwort wie beim vollen
    /// ([`Nachlieferung::Abzug`]). Angehängt.
    LeichterAbzug { hoehe: u64, ab: u64 },
    /// ⚑ **Kontobeweise** für höchstens [`KONTOBEWEISE_JE_ANFRAGE`] Adressen,
    /// auf dem Stand des Gefragten; die Antwort ist
    /// [`Nachlieferung::Kontobeweise`]. Angehängt.
    Kontobeweise(Vec<myl_types::ids::Address>),
    /// ⚑ **Wechselbelege ab einer Epoche** (7.4, 2026-11-04): Damit prueft
    /// ein Knoten ohne Zustand einen Anker, dessen Epoche er noch nicht
    /// kennt. Die Antwort ist [`Nachlieferung::Wechselbelege`]. Angehängt.
    Wechselbelege { ab: u64 },
    /// ⚑ **Der jüngste verankerte volle Abzug** (Z7, 2026-11-05): wie
    /// [`Self::LeichterAnker`], für einen vollen Einsteiger. Die Antwort ist
    /// [`Nachlieferung::VollerAnker`] mit dem Zertifikat, das eine
    /// Epochengrenze mit vollem Abzug endgültig macht. Angehängt.
    VollerAnker,
    /// ⚑ **Ein Stück des Schiedsbelegs ab Byte `ab`** (T6, 2026-11-05):
    /// Ein Beleg wächst mit der Länge der Sitzung und passte ab rund
    /// tausend Positionen nicht mehr in eine Antwort; dann antwortete der
    /// Anfechter mit nichts, und das Komitee bekam keinen Beleg. Die Antwort
    /// ist [`Nachlieferung::SchiedsbelegTeil`]. Angehängt.
    SchiedsbelegTeil { anfrage: myl_types::Spuranfrage, ab: u32 },
    /// ⚑ **Ein Stück des Verlaufs ab Byte `ab`** (T6, 2026-11-05): wie
    /// [`Self::Verlauf`], in Stücken; derselbe Grund wie beim Schiedsbeleg
    /// (eine lange Sitzung passte nicht in eine Antwort, und der Prüfer
    /// bekam nichts zum Nachrechnen). Die Antwort ist
    /// [`Nachlieferung::VerlaufTeil`]. Angehängt.
    VerlaufTeil { anfrage: myl_types::Spuranfrage, ab: u32 },
    /// ⚑ **Ein Stück einer Spurablage** (T6, 2026-11-05), wie
    /// [`Self::SpurenAblegen`], wenn die ganze nicht in eine Anfrage passt:
    /// Grösse und Abdruck der ganzen Ablage, die Bytes ab `ab`. Die Antwort
    /// ist [`Nachlieferung::Abgelegt`], nach dem letzten Stück mit dem
    /// Ergebnis des Ablegens. Angehängt.
    SpurenAblegenTeil { kennung: u64, gesamt: u32, abdruck: myl_types::Hash, ab: u32, daten: Vec<u8> },
    /// ⚑ **Wechselbelege ab einer Epoche, gefaltet** (Sicherheitsaudit A44,
    /// 2026-11-15): wie [`Self::Wechselbelege`], die Antwort ist
    /// [`Nachlieferung::WechselbelegeKompakt`] ([`crate::belegfolge`]). Ein
    /// aelterer Knoten kennt die Marke nicht und antwortet mit `Nichts`; dann
    /// fragt der Einsteiger die alte. Angehängt.
    WechselbelegeKompakt { ab: u64 },
    /// ⚑ **Getrennte Kenntnis** (2026-12-05): ein anonymer Auftrag eines
    /// Gateways an den Pod dieses Knotens; die Antwort ist das erste Stück
    /// ([`Nachlieferung::Stueck`]) oder eine Ablehnung. Angehängt.
    AnonymStarten(Box<myl_types::freigabe::Anonymauftrag>),
    /// Das nächste Stück, die davor bezahlt. Angehängt.
    AnonymWeiter(myl_types::freigabe::Weiterauftrag),
    /// ⚑ **Ein Nutzer an ein Gateway** (Rolle `gateway`, 2026-12-05): eine
    /// Anfrage beginnen; die Antwort ist das erste Stück oder eine Ablehnung.
    /// Angehängt.
    GetrenntBeginnen(Box<myl_types::freigabe::Getrenntauftrag>),
    /// Ein Nutzer zahlt das gelesene Stück; die Antwort ist das nächste
    /// Stück oder, nach dem letzten, [`Nachlieferung::Bezahlt`]. Angehängt.
    GetrenntZahlen { anfrage: u64, index: u64, glied: myl_types::Hash },
    /// ⚑ An den Knoten eines Pods: die Punkte seines Shards für die laufende
    /// Epoche, unterschrieben mit der Kennung des Miners. Angehängt.
    PodAnkuendigung,
    /// Ein Nutzer an ein Gateway: die Ankündigung dieses Einstiegs, durch
    /// das Gateway geholt (der Nutzer spricht nie mit dem Pod). Angehängt.
    GetrenntAnkuendigung { einstieg: myl_types::ids::MinerId },
    /// ⚑ **Ein Nutzer holt nach** (Fund 734, 735): nach
    /// [`Nachlieferung::Laeuft`] oder einer verlorenen Antwort; das Gateway
    /// gibt das liegende Stück oder fragt den Pod mit [`Self::AnonymAbholen`].
    /// Nur vom Knoten, der die Anfrage begann. Angehängt.
    GetrenntAbholen { anfrage: u64 },
    /// ⚑ **Ein Gateway holt beim Pod nach**: das fertige Stück, sonst nach
    /// höchstens [`myl_types::freigabe::HALTEN_HOECHSTENS`] `Laeuft`. Nur
    /// von der Gegenstelle, die den Auftrag gab. Angehängt.
    AnonymAbholen { anfrage: u64 },
    /// ⚑ **Ein Wegweiser der Zweigsuche** (Podlauf `lang-s4c`, 2026-12-07):
    /// eigene Blockhashes je Höhe, von der Spitze abwärts, zuerst dicht,
    /// dann mit doppelter Schrittweite ([`wegweiser_hoehen`]); so reichen
    /// wenige Einträge über eine lange Kette. Die Gegenstelle antwortet
    /// mit [`Nachlieferung::Bloecke`] ab dem Block über dem höchsten
    /// Eintrag, der auch auf ihrer Kette liegt, sonst mit `Nichts`.
    /// Höchstens [`WEGWEISER_HOECHSTENS`] Einträge werden angesehen.
    ///
    /// 📌 Vorher holte die Suche ab 16 Höhen unter der eigenen Spitze
    /// **ganze Blöcke**, die der Knoten schon hatte. Unter der Flut der
    /// Schiedsrunde füllte ein Block allein eine Lieferung; die Suche
    /// brauchte rund 17 Runden zu 5 bis 8 s, eine zu lange warf alles weg,
    /// und das Gateway blieb über 3000 Blöcke auf einem eigenen Zweig.
    /// Angehängt.
    Wegweiser { hashes: Vec<(u64, myl_types::Hash)> },
    /// ⚑ **Fehlende Transaktionen eines Kompaktblocks** (NETWORKING 4.1,
    /// [`crate::kompakt`]): der Hash des Blocks und die Stellen, die dem
    /// Fragenden fehlen. Gefragt wird, wer den Kompaktblock weiterreichte;
    /// er hat ihn zusammengesetzt und haelt ihn. Angehaengt.
    KompaktTeile { block: myl_types::Hash, stellen: Vec<u32> },
    /// ⚑ **Eine zu grosse Antwort in Stücken** (CONSENSUS 9.1,
    /// [`crate::teilweise`]): das Stück ab Byte `von` der ganzen Antwort auf
    /// `frage`. Angehängt.
    Teilweise { frage: crate::teilweise::Teilfrage, von: u32 },
}

/// So viele Einträge eines [`Nachforderung::Wegweiser`] sieht eine
/// Gegenstelle höchstens an: Jeder kann einen Lesezugriff auf die
/// Kettendatei kosten. Dicht 16, danach doppelte Schritte, reicht über
/// 2^40 Blöcke.
pub const WEGWEISER_HOECHSTENS: usize = 64;

/// So viele Höhen unter der Spitze nennt ein Wegweiser einzeln.
pub const WEGWEISER_DICHT: u64 = 16;

/// ⚑ **Die Höhen eines Wegweisers**: `spitze` und die [`WEGWEISER_DICHT`] darunter einzeln, danach mit
/// doppelter Schrittweite, zuletzt `boden`; streng fallend, nie unter
/// `boden`, höchstens [`WEGWEISER_HOECHSTENS`].
pub fn wegweiser_hoehen(spitze: u64, boden: u64) -> Vec<u64> {
    let mut hoehen = Vec::new();
    if spitze < boden {
        return hoehen;
    }
    let (mut h, mut schritt) = (spitze, 1u64);
    while h > boden && hoehen.len() + 1 < WEGWEISER_HOECHSTENS {
        hoehen.push(h);
        if hoehen.len() as u64 > WEGWEISER_DICHT {
            schritt = schritt.saturating_mul(2);
        }
        h = h.saturating_sub(schritt).max(boden);
    }
    hoehen.push(boden);
    hoehen
}

/// So gross ist ein Stück des Schiedsbelegs höchstens, unter der Grenze einer
/// Antwort mit Platz für den Rahmen.
pub const SCHIEDSBELEG_STUECK_BYTES: usize = 3 * 1024 * 1024;

/// So gross darf ein ganzer Schiedsbeleg höchstens werden: Das Komitee hält
/// ihn bis zum letzten Stück im Speicher, und ein Anfechter darf es nicht
/// mit einer erfundenen Grösse belegen.
pub const SCHIEDSBELEG_HOECHSTENS_BYTES: usize = 64 * 1024 * 1024;

/// Ein Stück aus den Bytes eines Belegs: Grösse, Abdruck und die Bytes ab
/// `ab`, höchstens [`SCHIEDSBELEG_STUECK_BYTES`].
pub fn belegstueck(bytes: &[u8], ab: u32) -> (u32, myl_types::Hash, Vec<u8>) {
    let von = (ab as usize).min(bytes.len());
    let bis = (von + SCHIEDSBELEG_STUECK_BYTES).min(bytes.len());
    (bytes.len() as u32, myl_types::Hash::sha256(bytes), bytes[von..bis].to_vec())
}

/// Was nach einem Stück folgt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stueckfolge {
    /// Das nächste ab dieser Stelle anfragen.
    Weiter(u32),
    /// Vollständig, und der Abdruck stimmt.
    Fertig(Vec<u8>),
    /// Passt nicht (Grösse, Abdruck, Lücke, zu gross); verwerfen.
    Verworfen,
}

/// ⚑ **Ein Beleg, der in Stücken kommt** (T6, 2026-11-05): lückenlos, alle
/// Stücke mit demselben Abdruck und derselben Grösse wie das erste, keines
/// über [`SCHIEDSBELEG_STUECK_BYTES`], das Ganze höchstens
/// [`SCHIEDSBELEG_HOECHSTENS_BYTES`]; am Ende muss der Abdruck stimmen.
#[derive(Debug, Clone)]
pub struct Belegstuecke {
    abdruck: myl_types::Hash,
    gesamt: u32,
    bytes: Vec<u8>,
}

impl Belegstuecke {
    /// Beginnt mit dem Abdruck und der Grösse des ersten Stücks.
    pub fn neu(abdruck: myl_types::Hash, gesamt: u32) -> Option<Self> {
        (gesamt > 0 && gesamt as usize <= SCHIEDSBELEG_HOECHSTENS_BYTES).then(|| Self { abdruck, gesamt, bytes: Vec::new() })
    }

    /// Wie viele Bytes schon da sind.
    pub fn stand(&self) -> usize {
        self.bytes.len()
    }

    /// Hängt ein Stück an.
    pub fn anhaengen(&mut self, abdruck: &myl_types::Hash, gesamt: u32, ab: u32, daten: &[u8]) -> Stueckfolge {
        let passt = *abdruck == self.abdruck
            && gesamt == self.gesamt
            && ab as usize == self.bytes.len()
            && !daten.is_empty()
            && daten.len() <= SCHIEDSBELEG_STUECK_BYTES
            && self.bytes.len() + daten.len() <= gesamt as usize;
        if !passt {
            return Stueckfolge::Verworfen;
        }
        self.bytes.extend_from_slice(daten);
        if self.bytes.len() < gesamt as usize {
            return Stueckfolge::Weiter(self.bytes.len() as u32);
        }
        if myl_types::Hash::sha256(&self.bytes) != self.abdruck {
            return Stueckfolge::Verworfen;
        }
        Stueckfolge::Fertig(std::mem::take(&mut self.bytes))
    }
}

/// Höchstens so viele Adressen nennt eine [`Nachforderung::Kontobeweise`].
pub const KONTOBEWEISE_JE_ANFRAGE: usize = 8;

/// Höchstens so viele Stücke nennt eine [`Nachforderung::Zeugenstuecke`].
pub const ZEUGENSTUECKE_JE_ANFRAGE: usize = 128;

/// ⚑ **Welche Shardanfragen ein Knoten weiterreicht**: die Marken (erstes
/// Byte in Borsh) von `Rechne`, `Zuschnitt`, `Schluessel`, `Unterschreibe`,
/// `SitzungVergessen`, `DekodierDigest`, `Profil` und `GehalteneSitzungen`.
/// Das Training über fremde Knoten ist nicht freigegeben. Die Reihenfolge
/// der Varianten ist Protokollvertrag in `myl-pod` (dort angehängt, nie
/// eingefügt); eine Probe im TESTCLIENT hält beide zusammen.
///
/// Seit dem 2026-10-27 auch Marke 11, `RechneStapel`: der Prefill eines
/// Prompts in einer Runde je Shard (Fund 650). 8 bis 10 (Training) bleiben
/// gesperrt.
///
/// ⛔️ **Fund 744 (2026-12-06): Marke 3 nicht mehr, dafür 12.** `Unterschreibe`
/// trug eine fertige Botschaft als Bytes, und der Shard unterschrieb sie mit
/// dem Konsensschlüssel dieses Miners, für jeden, der fragte. Marke 12
/// (`UnterschreibeBuendel`) trägt das Bündel als Struktur; der Shard baut
/// die Botschaft selbst.
///
/// ⚑ **Seit dem 2026-12-07 auch 13 und 14** (Stufe 4): `Abschliessen` (eine
/// gelieferte Sitzung ins Buch des Shards) und `Buch` (die erste Position
/// liefert ihr Buch, daraus baut jeder Ortsdienst dasselbe Bündel).
pub const SHARDANFRAGEN_ERLAUBT: &[u8] = &[0, 1, 2, 4, 5, 6, 7, 11, 12, 13, 14];

/// ⚑ **Lost die Kette jede dieser Sitzungen einem meiner Paare zu?**
/// (Fund 746) `epochen`: je Epoche ihre Paarglieder und meine Pods darin.
/// Eine Sitzung gilt, wenn das gezogene Paar einer Epoche einen meiner Pods
/// enthält, als ersten Pod oder als Zwilling.
pub fn sitzungen_meiner_paare(epochen: &[(&Vec<myl_types::relais::Paarglied>, &Vec<u32>)], sitzungen: &[u64]) -> bool {
    sitzungen.iter().all(|&s| {
        epochen.iter().any(|(paare, meine)| {
            myl_types::relais::paar_zulosen(paare, s)
                .is_some_and(|(p, zw)| meine.contains(&p.pod_index) || zw.is_some_and(|zw| meine.contains(&zw.pod_index)))
        })
    })
}

/// Höchstens so viele Nachrichten liest [`sitzungen_der_rechenfrage`] aus
/// einem Stapel; der Shard nimmt nicht mehr an.
pub const STAPEL_HOECHSTENS: usize = 64;

/// ⚑ **Die Sitzungen einer Rechenfrage** (Fund 746), aus den Bytes gelesen,
/// ohne `myl-pod` zu kennen: Marke 0 (`Rechne`, eine Nachricht) und Marke 11
/// (`RechneStapel`, eine Folge). Für jede andere Marke eine leere Liste.
/// `None`, wenn die Bytes nicht die Form haben: Was sich nicht lesen lässt,
/// wird nicht weitergereicht.
///
/// Eine Nachricht in Borsh: Magie (8), Segment (32), **Sitzung (8)**,
/// sendender Shard, Position und Merkmale (je 8), Spur (Länge u32, je 32),
/// Unterschrift (96), Nutzlast (Länge u32, je 2). Die Form ist Vertrag in
/// `myl-pod`; eine Probe im TESTCLIENT hält beide zusammen.
pub fn sitzungen_der_rechenfrage(anfrage: &[u8]) -> Option<Vec<u64>> {
    fn u32_bei(b: &[u8], i: usize) -> Option<usize> {
        Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
    }
    // Liest eine Nachricht ab `i`; gibt ihre Sitzung und das Ende.
    fn nachricht(b: &[u8], i: usize) -> Option<(u64, usize)> {
        let sitzung = u64::from_le_bytes(b.get(i + 40..i + 48)?.try_into().ok()?);
        let mut j = i.checked_add(72)?;
        j = j.checked_add(4)?.checked_add(u32_bei(b, j)?.checked_mul(32)?)?;
        j = j.checked_add(96)?;
        j = j.checked_add(4)?.checked_add(u32_bei(b, j)?.checked_mul(2)?)?;
        (j <= b.len()).then_some((sitzung, j))
    }
    match anfrage.first()? {
        0 => {
            let (s, ende) = nachricht(anfrage, 1)?;
            (ende == anfrage.len()).then(|| vec![s])
        }
        11 => {
            let n = u32_bei(anfrage, 1)?;
            if n > STAPEL_HOECHSTENS {
                return None;
            }
            let mut i = 5;
            let mut aus = Vec::with_capacity(n);
            for _ in 0..n {
                let (s, ende) = nachricht(anfrage, i)?;
                aus.push(s);
                i = ende;
            }
            (i == anfrage.len()).then_some(aus)
        }
        _ => Some(Vec::new()),
    }
}

/// Was auf eine Nachforderung zurückkommt.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Nachlieferung {
    /// Die angeforderten Blöcke, aufsteigend nach Höhe.
    Bloecke(Vec<Block>),
    /// Die Antwort auf einen Inferenzauftrag.
    Inferenz(myl_types::inferenzauftrag::Inferenzantwort),
    /// Nichts vorhanden. **Eine Antwort, kein Schweigen:** Der
    /// Fragende soll den Unterschied zwischen „habe ich nicht" und
    /// „habe nicht geantwortet" kennen, sonst wartet er auf eine
    /// Zeitüberschreitung, die nichts bedeutet.
    Nichts,
    /// Die Zeitprobe ist gerechnet: der Abdruck des letzten Ergebnisses.
    Zeitprobe([u8; 32]),
    /// Die Antwort auf einen Ping.
    Pong,
    /// Ein Stück einer Datei und die Größe der ganzen.
    Datei {
        /// Der Name.
        name: String,
        /// Ab welchem Byte.
        ab: u64,
        /// Die Bytes.
        daten: Vec<u8>,
        /// Wie groß die ganze Datei ist.
        groesse: u64,
    },
    /// Ein Fristzeugnis ist angekommen.
    Vermerkt,
    /// Ein Stück eines Zustandsabzugs: der Block bei H mit jedem Stück (der
    /// Fragende hält ihn beim ersten gegen seinen Anker), die Stelle, die
    /// Bytes und die Größe des ganzen Zustands.
    Abzug {
        /// Der Block bei H. In einer `Box`, seit der Block die Unterschrift
        /// seines Erzeugers trägt; an der Kodierung ändert das nichts.
        block: Box<Block>,
        /// Ab welchem Byte.
        ab: u64,
        /// Die Bytes, höchstens `abzug::STUECK_BYTES`.
        daten: Vec<u8>,
        /// Wie groß der ganze Zustand ist.
        groesse: u64,
    },
    /// Blöcke der Geschichte, aufsteigend ab der erfragten Höhe, und der
    /// Beweis für den letzten.
    Archiv {
        /// Die Blöcke.
        bloecke: Vec<Block>,
        /// Der Beweis.
        beweis: myl_types::historie::Beweis,
    },
    /// Ein Teil und seine Pfade zur Teilwurzel.
    Teil {
        /// Die Grenze des Abschnitts.
        grenze: u64,
        /// Der Teil.
        stueck: Vec<u8>,
        /// Der Beweis.
        beweis: myl_types::archivteile::Teilbeweis,
    },
    /// Die Antwort des Shards auf [`Nachforderung::Shard`], unverändert,
    /// oder der Grund, aus dem der Knoten nicht weitergereicht hat.
    Shard {
        /// Dieselbe Kennung wie in der Anfrage.
        kennung: u64,
        /// Die Antwort des Shards in Borsh; leer bei `fehler`.
        antwort: Vec<u8>,
        /// Warum nicht weitergereicht wurde (kein Shard, kein Platz, nicht
        /// erlaubt, keine Antwort).
        fehler: Option<String>,
    },
    /// Die Antwort auf [`Nachforderung::Buendel`]: eingereicht, oder warum
    /// nicht.
    Buendel {
        /// Dieselbe Kennung wie in der Anfrage.
        kennung: u64,
        /// Warum nicht eingereicht wurde; `None` heißt eingereicht.
        fehler: Option<String>,
    },
    /// ⚑ **Die Zeitprobe, unterschrieben** (2026-10-28, Festlegung des
    /// Projektinhabers zu Fund 661): der Abdruck und die Unterschrift des
    /// Mitglieds über Saat, Positionen und Abdruck
    /// (`myl_types::zeitprobe::antwortnachricht`), mit seinem Minerschlüssel.
    /// Ein falscher Abdruck ist damit ein Beleg. Angehängt.
    ZeitprobeUnterschrieben {
        /// Der Abdruck des letzten Ergebnisses.
        abdruck: [u8; 32],
        /// Die Unterschrift des Mitglieds.
        signatur: myl_types::bls::BlsSignature,
    },
    /// Die Antwort auf [`Nachforderung::PositionUebernehmen`]: übernommen,
    /// oder warum nicht. Angehängt.
    Uebernahme {
        /// Die Kennung der Anfrage.
        kennung: u64,
        /// `None`: übernommen.
        fehler: Option<String>,
    },
    /// ⚑ **Eine Spur mit Beweis** (Stufe 2): die Antwort auf
    /// [`Nachforderung::Spur`]. Angehängt.
    Spur(myl_types::Spurantwort),
    /// Die Antwort auf [`Nachforderung::SpurenAblegen`]. Angehängt.
    Abgelegt {
        /// Die Kennung der Anfrage.
        kennung: u64,
        /// Warum nicht abgelegt; `None` heisst abgelegt.
        fehler: Option<String>,
    },
    /// Die Antwort auf [`Nachforderung::Verlauf`]: die Segmente der Sitzung
    /// bis zum gezogenen, nach Position. Angehängt.
    Verlauf(Vec<myl_types::Spurantwort>),
    /// Die Antwort auf [`Nachforderung::Schiedsbeleg`]: der Verlauf, den der
    /// Anfechter nachgerechnet hat (mit Beweisen gegen die Wurzel auf der
    /// Kette), und die Eingänge der strittigen Layer für die Positionen bis
    /// zur strittigen; leer, wenn er keinen hat. Angehängt.
    Schiedsbeleg {
        verlauf: Vec<myl_types::Spurantwort>,
        eingaenge: Vec<Vec<i16>>,
    },
    /// Die Antwort auf [`Nachforderung::Zeugenstuecke`]: die vorhandenen, so
    /// viele, wie in eine Antwort passen. Angehängt.
    Zeugenstuecke(Vec<myl_consensus::zeuge::Zeugenstueck>),
    /// Die Antwort auf [`Nachforderung::LeichterAnker`] (`None`: keiner).
    /// Angehängt.
    ///
    /// ⚑ **Die neuen Nachforderungen antworten nie mit `Nichts`**
    /// (2026-10-29): Antworten tragen keine Kennung, und ein `Nichts` wird
    /// der laufenden Nachforderung an dieselbe Gegenstelle zugeschrieben
    /// (Blöcke, Abzug). 📌 Beim Bau gefunden: Ein voller Knoten ohne Zeugen
    /// antwortete auf Zeugenstücke mit `Nichts`, und der Zustandslose hielt
    /// ihn darauf für leer an Blöcken und an Abzügen.
    LeichterAnker(Option<Box<myl_consensus::pruefpunkt::Pruefpunktzertifikat>>),
    /// Die Antwort auf [`Nachforderung::Kontobeweise`]: die Höhe, auf der sie
    /// gelten, und die Beweise. Angehängt.
    Kontobeweise { hoehe: u64, beweise: Vec<myl_ledger::state::Kontobeweis> },
    /// Die Antwort auf [`Nachforderung::Wechselbelege`]: aufsteigend, so
    /// viele, wie in eine Antwort passen; leer, wenn keine. Angehängt.
    Wechselbelege(Vec<crate::wechsel::Wechselbeleg>),
    /// Die Antwort auf [`Nachforderung::VollerAnker`] (`None`: keiner).
    /// Angehängt.
    VollerAnker(Option<Box<myl_consensus::pruefpunkt::Pruefpunktzertifikat>>),
    /// Die Antwort auf [`Nachforderung::SchiedsbelegTeil`]: wofür, die
    /// Grösse und der Abdruck des ganzen Belegs (Borsh von Verlauf und
    /// Eingängen) und die Bytes ab `ab`; leer, wenn es keinen gibt. Angehängt.
    SchiedsbelegTeil { anfrage: myl_types::Spuranfrage, gesamt: u32, abdruck: myl_types::Hash, ab: u32, daten: Vec<u8> },
    /// Die Antwort auf [`Nachforderung::VerlaufTeil`], wie beim Schiedsbeleg
    /// (Borsh der Antworten). Angehängt.
    VerlaufTeil { anfrage: myl_types::Spuranfrage, gesamt: u32, abdruck: myl_types::Hash, ab: u32, daten: Vec<u8> },
    /// Die Antwort auf [`Nachforderung::WechselbelegeKompakt`]: aufsteigend,
    /// so viele, wie gefaltet in eine Antwort passen und der Empfaenger
    /// entfalten darf; leer, wenn keine. Angehängt.
    WechselbelegeKompakt(crate::belegfolge::Belegfolge),
    /// ⚑ Ein Stück einer anonymen Antwort (getrennte Kenntnis). Angehängt.
    Stueck(myl_types::freigabe::Stueckmeldung),
    /// Das Gateway hat die letzte Zahlung einer Anfrage angenommen. Angehängt.
    Bezahlt { anfrage: u64 },
    /// Die Antwort auf [`Nachforderung::PodAnkuendigung`] und
    /// [`Nachforderung::GetrenntAnkuendigung`]: eine `Epochenankuendigung`
    /// (Borsh); geprüft wird beim Nutzer. Angehängt.
    PodAnkuendigung { ankuendigung: Vec<u8>, pipeline: myl_types::Hash, pod: myl_types::ids::PodId },
    /// ⚑ **Noch kein Stück** (Fund 734, 735): Die Anfrage lebt, der Fragende
    /// holt mit [`Nachforderung::GetrenntAbholen`] oder
    /// [`Nachforderung::AnonymAbholen`] nach. Angehängt.
    Laeuft { anfrage: u64 },
    /// Die Antwort auf [`Nachforderung::KompaktTeile`]: die Transaktionen
    /// an den erbetenen Stellen, soweit bekannt und soweit sie in eine
    /// Antwort passen; leer, wenn der Block nicht bekannt ist. Angehaengt.
    KompaktTeile { block: myl_types::Hash, txs: Vec<(u32, myl_consensus::block::Transaktion)> },
    /// ⚑ **Die Antwort auf [`Nachforderung::PodAnkuendigung`] ohne
    /// Ankündigung** (GATEWAY G.1, 2026-12-08): eine
    /// `myl_siegel::absage::Einstiegsabsage` (Borsh), unterschrieben mit
    /// beiden Konsensschlüsseln; geprüft wird beim Nutzer. Angehängt.
    EinstiegAbgesagt { absage: Vec<u8> },
    /// ⚑ **Ein Stück einer zu grossen Antwort** (CONSENSUS 9.1): Frage,
    /// Länge und Abdruck der ganzen Antwort (Borsh einer `Nachlieferung`)
    /// und die Bytes ab `von`. Kommt auch statt der gewöhnlichen Antwort auf
    /// Belege und Anker, wenn die nicht in eine passt. Angehängt.
    Teilweise { frage: crate::teilweise::Teilfrage, gesamt: u32, abdruck: myl_types::Hash, von: u32, daten: Vec<u8> },
}

/// ⚑ **Der nächste Bereich beim Nachholen von mehreren Quellen** (2026-10-22).
///
/// Ab dem kleinsten Block über `eigene`, den weder ein laufender Bereich
/// (`laufend`, je `(ab, bis)`) noch der Vorausspeicher (`im_voraus`) deckt;
/// höchstens [`BLOECKE_JE_ANFRAGE`] lang, nicht über `ziel` und nicht in
/// den nächsten laufenden Bereich hinein. `None`, wenn bis `ziel` alles gedeckt
/// ist.
///
/// 📌 Die erste Fassung begann hinter dem höchsten laufenden Bereich. Ging
/// die vorderste Lieferung verloren, schloss niemand mehr die Lücke davor,
/// und die Kette rückte nie vor, obwohl alles Spätere ankam.
pub fn naechster_bereich(eigene: u64, laufend: &[(u64, u64)], im_voraus: impl Fn(u64) -> bool, ziel: u64) -> Option<(u64, u64)> {
    let mut ab = eigene + 1;
    loop {
        if let Some(&(_, bis)) = laufend.iter().find(|(a, b)| *a <= ab && ab <= *b) {
            ab = bis + 1;
        } else if ab <= ziel && im_voraus(ab) {
            ab += 1;
        } else {
            break;
        }
    }
    if ab > ziel {
        return None;
    }
    let bis = ziel.min(ab + BLOECKE_JE_ANFRAGE - 1);
    let bis = laufend.iter().filter(|(a, _)| *a > ab).map(|(a, _)| a - 1).min().unwrap_or(bis).min(bis);
    Some((ab, bis))
}

/// **Die Namen der Varianten von [`Nachforderung`], in der Reihenfolge, in
/// der Borsh sie als erstes Byte schreibt** (Mitschrift am Stau, Simulation
/// vom 2026-11-20). ⚠️ Eine neue Variante wird angehängt (Drahtformat), und
/// ihr Name hier ebenso; `die_arten_stehen_in_der_reihenfolge_der_varianten`
/// prüft Stichproben.
pub const ARTEN: [&str; 29] = [
    "Bloecke", "Inferenz", "Zeitprobe", "Ping", "Datei", "Fristzeugnis", "Abzug", "Archiv", "Teil", "Shard", "Buendel", "Spur",
    "ZeitprobeMitGrenze", "ZeitprobeMitSaat", "PositionUebernehmen", "SpurenAblegen", "Verlauf", "Schiedsbeleg", "Differenz",
    "Zeugenstuecke", "LeichterAnker", "LeichterAbzug", "Kontobeweise", "Wechselbelege", "VollerAnker", "SchiedsbelegTeil",
    "VerlaufTeil", "SpurenAblegenTeil", "WechselbelegeKompakt",
];

/// Der Name zum ersten Byte einer Anfrage, oder `andere` für alles, was keine
/// [`Nachforderung`] ist.
pub fn art_der_anfrage(erstes_byte: u8) -> &'static str {
    ARTEN.get(usize::from(erstes_byte)).copied().unwrap_or("andere")
}

impl Nachforderung {
    /// Der Bereich, den ein Knoten auf Höhe `eigene` anfordern sollte,
    /// wenn er von Höhe `fremde` gehört hat.
    ///
    /// `None`, wenn nichts fehlt. Der Bereich ist auf
    /// [`BLOECKE_JE_ANFRAGE`] gedeckelt.
    pub fn fuer_rueckstand(eigene: u64, fremde: u64) -> Option<Nachforderung> {
        if fremde <= eigene {
            return None;
        }
        let ab = eigene + 1;
        let bis = fremde.min(ab + BLOECKE_JE_ANFRAGE - 1);
        Some(Nachforderung::Bloecke { ab, bis })
    }

    /// Als Bytes für den Anfragekanal.
    pub fn als_bytes(&self) -> Option<Vec<u8>> {
        borsh::to_vec(self).ok()
    }

    /// Aus Bytes zurück. `None` bei allem, was nicht passt, einschließlich
    /// Anhängseln.
    pub fn aus_bytes(daten: &[u8]) -> Option<Nachforderung> {
        let mut rest = daten;
        match Nachforderung::deserialize(&mut rest) {
            Ok(n) if rest.is_empty() => Some(n),
            _ => None,
        }
    }
}

impl Nachlieferung {
    pub fn als_bytes(&self) -> Option<Vec<u8>> {
        borsh::to_vec(self).ok()
    }

    pub fn aus_bytes(daten: &[u8]) -> Option<Nachlieferung> {
        let mut rest = daten;
        match Nachlieferung::deserialize(&mut rest) {
            Ok(n) if rest.is_empty() => Some(n),
            _ => None,
        }
    }
}

#[cfg(test)]
mod arten_tests {
    /// ⚑ **Nur Sitzungen meiner Paare** (Fund 746): zwei Paare, ich bin im
    /// ersten (als Zwilling); Sitzungen des anderen Paars gelten nur über
    /// die vorige Epoche, in der ich dort stand. Ohne eigenen Pod nichts.
    #[test]
    fn nur_sitzungen_meiner_paare() {
        use myl_types::relais::Paarglied;
        let g = |i: u32, zw: u32| Paarglied { pod_index: i, kennung: myl_types::pod_kennung(5, i), zwilling: Some(zw) };
        let paare = vec![g(0, 1), g(1, 0), g(2, 3), g(3, 2)];
        let (ich, vorher, keiner) = (vec![1u32], vec![3u32], Vec::<u32>::new());
        let erstes = |s: &u64| myl_types::relais::paar_zulosen(&paare, *s).is_some_and(|(p, _)| p.pod_index == 0);
        let mein: Vec<u64> = (0..100).filter(erstes).take(3).collect();
        let fremd: Vec<u64> = (0..100).filter(|s| !erstes(s)).take(3).collect();
        assert!(super::sitzungen_meiner_paare(&[(&paare, &ich)], &mein));
        assert!(!super::sitzungen_meiner_paare(&[(&paare, &ich)], &fremd), "das andere Paar");
        assert!(!super::sitzungen_meiner_paare(&[(&paare, &ich)], &[mein[0], fremd[0]]), "ein Stapel mit einer fremden Sitzung");
        assert!(super::sitzungen_meiner_paare(&[(&paare, &ich), (&paare, &vorher)], &[mein[0], fremd[0]]), "über die vorige Epoche");
        assert!(!super::sitzungen_meiner_paare(&[(&paare, &keiner)], &mein), "ohne eigenen Pod");
        assert!(super::sitzungen_meiner_paare(&[], &[]), "keine Sitzung, nichts zu prüfen");
    }

    use super::*;

    /// Stichproben über die ganze Liste: Stimmt das erste Byte mit dem Namen,
    /// ist die Reihenfolge nicht verrutscht.
    #[test]
    fn die_arten_stehen_in_der_reihenfolge_der_varianten() {
        let proben = [
            (Nachforderung::Bloecke { ab: 0, bis: 0 }, "Bloecke"),
            (Nachforderung::Ping, "Ping"),
            (Nachforderung::Zeugenstuecke(Vec::new()), "Zeugenstuecke"),
            (Nachforderung::LeichterAnker, "LeichterAnker"),
            (Nachforderung::LeichterAbzug { hoehe: 0, ab: 0 }, "LeichterAbzug"),
            (Nachforderung::Kontobeweise(Vec::new()), "Kontobeweise"),
            (Nachforderung::Wechselbelege { ab: 0 }, "Wechselbelege"),
            (Nachforderung::VollerAnker, "VollerAnker"),
            (Nachforderung::WechselbelegeKompakt { ab: 0 }, "WechselbelegeKompakt"),
        ];
        for (n, name) in proben {
            let b = n.als_bytes().expect("kodiert");
            assert_eq!(art_der_anfrage(b[0]), name);
        }
        assert_eq!(art_der_anfrage(200), "andere");
    }

    /// Der Wegweiser: dicht an der Spitze, dann doppelte Schritte, streng
    /// fallend, mit dem Boden zuletzt und nie mehr als erlaubt.
    #[test]
    fn der_wegweiser_ist_dicht_an_der_spitze_und_endet_am_boden() {
        let h = wegweiser_hoehen(20_000, 19_000);
        assert_eq!(&h[..17], &(19_984..=20_000).rev().collect::<Vec<_>>()[..], "die Spitze und 16 darunter einzeln");
        assert_eq!(h[17], 19_982, "danach der doppelte Schritt");
        assert_eq!(*h.last().unwrap(), 19_000, "zuletzt der Boden");
        assert!(h.windows(2).all(|w| w[0] > w[1]), "streng fallend");
        assert!(h.len() <= WEGWEISER_HOECHSTENS);
        let weit = wegweiser_hoehen(u64::MAX / 2, 0);
        assert!(weit.len() <= WEGWEISER_HOECHSTENS && *weit.last().unwrap() == 0, "auch über eine sehr lange Kette");
        assert_eq!(wegweiser_hoehen(7, 7), vec![7], "Spitze am Boden");
        assert_eq!(wegweiser_hoehen(3, 0), vec![3, 2, 1, 0]);
        assert!(wegweiser_hoehen(3, 5).is_empty());
        let w = Nachforderung::Wegweiser { hashes: vec![(5, myl_types::Hash::sha256(b"x"))] };
        assert_eq!(Nachforderung::aus_bytes(&w.als_bytes().unwrap()), Some(w), "über den Draht und zurück");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn eine_lieferung_passt_in_die_antwort() {
        assert_eq!(super::passende_anzahl(&[100; 10], 1_000), 9, "64 Rahmen und neun Blöcke zu 100");
        assert_eq!(super::passende_anzahl(&[2_000], 1_000), 1, "ein zu großer Block geht allein");
        assert_eq!(super::passende_anzahl(&[400, 400, 400], 1_000), 2);
        assert_eq!(super::passende_anzahl(&[], 1_000), 0);
    }

    use super::*;

    #[test]
    fn wer_nichts_verpasst_hat_fordert_nichts() {
        assert_eq!(Nachforderung::fuer_rueckstand(8, 8), None);
        assert_eq!(Nachforderung::fuer_rueckstand(9, 8), None, "voraus, nicht zurück");
    }

    #[test]
    fn ein_neuling_fordert_ab_eins() {
        assert_eq!(
            Nachforderung::fuer_rueckstand(0, 5),
            Some(Nachforderung::Bloecke { ab: 1, bis: 5 })
        );
    }

    #[test]
    fn eine_luecke_in_der_mitte_beginnt_beim_naechsten() {
        assert_eq!(
            Nachforderung::fuer_rueckstand(3, 7),
            Some(Nachforderung::Bloecke { ab: 4, bis: 7 })
        );
    }

    #[test]
    fn ein_grosser_rueckstand_wird_gedeckelt() {
        // Sonst brächte ein Neuling den Gegenüber dazu, beliebige
        // Datenmengen zu senden: wenig Aufwand beim Fragenden, viel
        // beim Antwortenden.
        let n = Nachforderung::fuer_rueckstand(0, 10_000).unwrap();
        let Nachforderung::Bloecke { ab, bis } = n else {
            panic!("fuer_rueckstand baut nur Blockanfragen");
        };
        assert_eq!(ab, 1);
        assert_eq!(bis, BLOECKE_JE_ANFRAGE);
        assert_eq!(bis - ab + 1, BLOECKE_JE_ANFRAGE);
    }

    #[test]
    fn mehrere_runden_holen_auch_grosse_rueckstaende_auf() {
        // Jede gelungene Lieferung hebt die Höhe, die nächste Anfrage
        // beginnt dort. Nach genug Runden ist die Lücke zu.
        let ziel = 1_200u64;
        let mut hoehe = 0u64;
        let mut runden = 0;
        while let Some(Nachforderung::Bloecke { bis, .. }) =
            Nachforderung::fuer_rueckstand(hoehe, ziel)
        {
            hoehe = bis;
            runden += 1;
            assert!(runden < 100, "kommt nicht voran");
        }
        assert_eq!(hoehe, ziel);
        assert_eq!(runden, 75, "1200 Blöcke in Schritten von 16: 75 Runden");
    }

    #[test]
    fn nachforderung_ueberlebt_den_weg() {
        let n = Nachforderung::Bloecke { ab: 4, bis: 9 };
        let bytes = n.als_bytes().unwrap();
        assert_eq!(Nachforderung::aus_bytes(&bytes), Some(n));
    }

    #[test]
    fn ein_anhaengsel_macht_die_nachforderung_ungueltig() {
        // Zwei Anfragen mit gleichem Inhalt und verschiedenem Anhang
        // wären zwei Anfragen. Das ist ein Kanal, kein Zufall.
        let mut bytes = Nachforderung::Bloecke { ab: 1, bis: 2 }.als_bytes().unwrap();
        bytes.push(0);
        assert_eq!(Nachforderung::aus_bytes(&bytes), None);
    }

    #[test]
    fn unsinn_wird_abgelehnt() {
        assert_eq!(Nachforderung::aus_bytes(&[0xFF; 3]), None);
        assert_eq!(Nachforderung::aus_bytes(&[]), None);
        assert_eq!(Nachlieferung::aus_bytes(&[0xAB; 9]), None);
    }

    /// ⚑ **Die neuen Marken stehen hinten** (2026-10-22): Die alten
    /// behalten ihre Nummern, und ein alter Knoten liest eine neue als
    /// unbekannt statt als etwas anderes.
    /// ⚑ **Fund 656:** Eine Spuranfrage kommt als Spuranfrage an. Gegenprobe:
    /// die nackte Anfrage, wie sie bis zum 2026-10-27 hinausging, liest der
    /// Empfänger nie als solche, für keine Epoche.
    #[test]
    fn eine_spuranfrage_kommt_als_spuranfrage_an() {
        for epoche in [0u64, 1, 6, 13, 14, 255, 256, 1_000_000] {
            let anfrage = myl_types::Spuranfrage {
                epoche: myl_types::ids::EpochId(epoche),
                pod: myl_types::ids::PodId::new([3; 32]),
                segment: 7,
            };
            let n = Nachforderung::Spur(anfrage);
            assert_eq!(Nachforderung::aus_bytes(&n.als_bytes().unwrap()), Some(n));
            let nackt = borsh::to_vec(&anfrage).unwrap();
            assert!(
                !matches!(Nachforderung::aus_bytes(&nackt), Some(Nachforderung::Spur(_))),
                "Epoche {epoche}: die nackte Anfrage darf nicht als Spuranfrage durchgehen"
            );
        }
        assert_eq!(
            Nachforderung::Spur(myl_types::Spuranfrage {
                epoche: myl_types::ids::EpochId(1),
                pod: myl_types::ids::PodId::new([0; 32]),
                segment: 0,
            })
            .als_bytes()
            .unwrap()[0],
            11,
            "angehängt: die Marke hinter dem Bündel"
        );
    }

    /// ⚑ Die gefalteten Wechselbelege (A44) haben die naechsten freien
    /// Marken, und eine Antwort kommt so an, wie sie hinausging.
    #[test]
    fn die_gefalteten_wechselbelege_stehen_hinten() {
        let n = Nachforderung::WechselbelegeKompakt { ab: 7 };
        let b = n.als_bytes().unwrap();
        assert_eq!(Nachforderung::aus_bytes(&b), Some(n));
        let marke_alt = Nachforderung::SpurenAblegenTeil { kennung: 1, gesamt: 0, abdruck: myl_types::Hash::sha256(b""), ab: 0, daten: vec![] }
            .als_bytes()
            .unwrap()[0];
        assert_eq!(b[0], marke_alt + 1, "hinter der bisher letzten Marke");
        let l = Nachlieferung::WechselbelegeKompakt(crate::belegfolge::Belegfolge::default());
        let lb = l.als_bytes().unwrap();
        assert_eq!(Nachlieferung::aus_bytes(&lb), Some(l));
        let marke_alt = Nachlieferung::VerlaufTeil {
            anfrage: myl_types::Spuranfrage { epoche: myl_types::ids::EpochId(0), pod: myl_types::ids::PodId::new([0; 32]), segment: 0 },
            gesamt: 0,
            abdruck: myl_types::Hash::sha256(b""),
            ab: 0,
            daten: vec![],
        }
        .als_bytes()
        .unwrap()[0];
        assert_eq!(lb[0], marke_alt + 1);
    }

    #[test]
    fn die_neuen_marken_stehen_hinten() {
        assert_eq!(Nachforderung::Bloecke { ab: 1, bis: 2 }.als_bytes().unwrap()[0], 0);
        assert_eq!(Nachforderung::Zeitprobe { positionen: 4 }.als_bytes().unwrap()[0], 2);
        assert_eq!(Nachforderung::Ping.als_bytes().unwrap()[0], 3);
        assert_eq!(Nachforderung::ZeitprobeMitGrenze { positionen: 64, grenze_ms: 1 }.als_bytes().unwrap()[0], 12);
        assert_eq!(Nachlieferung::Nichts.als_bytes().unwrap()[0], 2);
        assert_eq!(Nachlieferung::Pong.als_bytes().unwrap()[0], 4);
        let mit_saat = Nachforderung::ZeitprobeMitSaat { positionen: 64, grenze_ms: 1, saat: [7; 32] };
        assert_eq!(mit_saat.als_bytes().unwrap()[0], 13);
        assert_eq!(Nachforderung::aus_bytes(&mit_saat.als_bytes().unwrap()), Some(mit_saat));
        let k = crate::schluessel::Konsensschluessel::probe("alpha").expect("Schlüssel");
        let u = Nachlieferung::ZeitprobeUnterschrieben { abdruck: [5; 32], signatur: k.signiere(b"x").expect("signieren") };
        assert_eq!(u.als_bytes().unwrap()[0], 12);
        assert_eq!(Nachlieferung::aus_bytes(&u.als_bytes().unwrap()), Some(u));
        let ab = Nachforderung::SpurenAblegen {
            kennung: 4,
            ablage: myl_types::Spurablage {
                epoche: myl_types::ids::EpochId(1),
                pod: myl_types::ids::PodId::new([2; 32]),
                segments_root: myl_types::ids::MerkleRoot::new([3; 32]),
                eintraege: Vec::new(),
                eingaben: Vec::new(),
                buendel: None,
            },
        };
        assert_eq!(ab.als_bytes().unwrap()[0], 15);
        assert_eq!(Nachforderung::aus_bytes(&ab.als_bytes().unwrap()), Some(ab));
        assert_eq!(Nachlieferung::Abgelegt { kennung: 4, fehler: None }.als_bytes().unwrap()[0], 15);
        let v = Nachforderung::Verlauf(myl_types::Spuranfrage {
            epoche: myl_types::ids::EpochId(1),
            pod: myl_types::ids::PodId::new([2; 32]),
            segment: 3,
        });
        assert_eq!(v.als_bytes().unwrap()[0], 16, "angehängt");
        assert_eq!(Nachforderung::aus_bytes(&v.als_bytes().unwrap()), Some(v));
        assert_eq!(Nachlieferung::Verlauf(Vec::new()).als_bytes().unwrap()[0], 16, "angehängt");
        let sb = Nachforderung::Schiedsbeleg(myl_types::Spuranfrage {
            epoche: myl_types::ids::EpochId(1),
            pod: myl_types::ids::PodId::new([2; 32]),
            segment: 3,
        });
        assert_eq!(sb.als_bytes().unwrap()[0], 17, "angehängt");
        assert_eq!(Nachforderung::aus_bytes(&sb.als_bytes().unwrap()), Some(sb));
        let sl = Nachlieferung::Schiedsbeleg { verlauf: Vec::new(), eingaenge: vec![vec![1, -2]] };
        assert_eq!(sl.als_bytes().unwrap()[0], 17, "angehängt");
        let id = myl_types::ids::SegmentId::new([1; 32]);
        let seite = myl_types::Differenzseite {
            ausgabe: myl_types::Ausgabenzeugnis { id, eingang: [0; 32], ausgang: [0; 32] },
            ausgabenbeweis: myl_types::merkle::MerkleProof { leaf_index: 0, leaf_count: 1, siblings: Vec::new() },
            segment: myl_types::Segmentzeugnis { id, spurwurzel: myl_types::ids::MerkleRoot::new([0; 32]) },
            segmentbeweis: myl_types::merkle::MerkleProof { leaf_index: 0, leaf_count: 1, siblings: Vec::new() },
        };
        let d = Nachforderung::Differenz {
            epoche: 1,
            pod_a: myl_types::ids::PodId::new([2; 32]),
            pod_b: myl_types::ids::PodId::new([3; 32]),
            beweis: Box::new(myl_types::Differenzbeweis { a: seite.clone(), b: seite }),
        };
        assert_eq!(d.als_bytes().unwrap()[0], 18, "angehängt");
        assert_eq!(Nachforderung::aus_bytes(&d.als_bytes().unwrap()), Some(d));
        let ue = Nachforderung::PositionUebernehmen { kennung: 1, epoche: 2, pod: 3, position: 1 };
        assert_eq!(ue.als_bytes().unwrap()[0], 14);
        assert_eq!(Nachforderung::aus_bytes(&ue.als_bytes().unwrap()), Some(ue));
        let a = Nachlieferung::Uebernahme { kennung: 1, fehler: Some("nein".into()) };
        assert_eq!(a.als_bytes().unwrap()[0], 13);
        assert_eq!(Nachlieferung::aus_bytes(&a.als_bytes().unwrap()), Some(a));
        let d = Nachlieferung::Datei { name: "a.bin".into(), ab: 3, daten: vec![1, 2], groesse: 5 };
        assert_eq!(Nachlieferung::aus_bytes(&d.als_bytes().unwrap()), Some(d));
    }

    #[test]
    fn eine_leere_lieferung_ist_eine_antwort() {
        // „Habe ich nicht" muss sich von „habe nicht geantwortet"
        // unterscheiden lassen, sonst wartet der Fragende auf eine
        // Zeitüberschreitung, die nichts bedeutet.
        let bytes = Nachlieferung::Nichts.als_bytes().unwrap();
        assert_eq!(Nachlieferung::aus_bytes(&bytes), Some(Nachlieferung::Nichts));
    }

    /// Der nächste Bereich beginnt beim kleinsten ungedeckten Block, auch
    /// wenn die vorderste Lieferung verloren ging und spätere noch laufen.
    #[test]
    fn der_naechste_bereich_schliesst_zuerst_die_vorderste_luecke() {
        let nichts = |_: u64| false;
        assert_eq!(naechster_bereich(100, &[], nichts, 2_000), Some((101, 116)));
        assert_eq!(naechster_bereich(100, &[(101, 116)], nichts, 2_000), Some((117, 132)));
        // Die vorderste (101..116) ging verloren, 117..132 läuft noch.
        assert_eq!(naechster_bereich(100, &[(117, 132)], nichts, 2_000), Some((101, 116)));
        // Nicht in den nächsten laufenden hinein.
        assert_eq!(naechster_bereich(100, &[(111, 400)], nichts, 2_000), Some((101, 110)));
        // Was im Vorausspeicher liegt, ist gedeckt.
        assert_eq!(naechster_bereich(100, &[], |h| (101..=150).contains(&h), 2_000), Some((151, 166)));
        assert_eq!(naechster_bereich(100, &[(101, 200)], nichts, 200), None, "alles gedeckt");
        assert_eq!(naechster_bereich(200, &[], nichts, 200), None, "nichts fehlt");
    }


    /// ⚑ **Ein Beleg in Stücken** (T6, 2026-11-05): über drei Stücke
    /// vollständig und gleich; eine Lücke, ein anderer Abdruck, ein
    /// erfundener Abdruck am Ende und eine Grösse über der Grenze nicht.
    #[test]
    fn ein_beleg_in_stuecken() {
        let bytes: Vec<u8> = (0..(2 * SCHIEDSBELEG_STUECK_BYTES + 17)).map(|i| (i % 251) as u8).collect();
        let (gesamt, abdruck, erstes) = belegstueck(&bytes, 0);
        let mut b = Belegstuecke::neu(abdruck, gesamt).expect("Grösse");
        let mut ab = 0u32;
        let mut stueck = erstes;
        let fertig = loop {
            match b.anhaengen(&abdruck, gesamt, ab, &stueck) {
                Stueckfolge::Weiter(n) => {
                    ab = n;
                    stueck = belegstueck(&bytes, ab).2;
                }
                Stueckfolge::Fertig(v) => break v,
                Stueckfolge::Verworfen => panic!("verworfen"),
            }
        };
        assert_eq!(fertig, bytes);
        let mut l = Belegstuecke::neu(abdruck, gesamt).expect("Grösse");
        assert_eq!(l.anhaengen(&abdruck, gesamt, 5, &bytes[5..10]), Stueckfolge::Verworfen, "eine Lücke");
        let anders = myl_types::Hash::sha256(b"anders");
        let mut a = Belegstuecke::neu(abdruck, gesamt).expect("Grösse");
        assert_eq!(a.anhaengen(&anders, gesamt, 0, &bytes[..10]), Stueckfolge::Verworfen, "ein anderer Abdruck");
        let mut f = Belegstuecke::neu(anders, 4).expect("Grösse");
        assert_eq!(f.anhaengen(&anders, 4, 0, &[1, 2, 3, 4]), Stueckfolge::Verworfen, "der Abdruck stimmt am Ende nicht");
        assert!(Belegstuecke::neu(abdruck, (SCHIEDSBELEG_HOECHSTENS_BYTES + 1) as u32).is_none(), "zu gross");
        assert!(Belegstuecke::neu(abdruck, 0).is_none(), "leer");
    }
}
