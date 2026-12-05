//! Die Kette auf der Platte: ein anhängendes Blockprotokoll.
//!
//! # Was gespeichert wird, und warum genau das
//!
//! **Nur die Blöcke.** Nicht der Zustand, nicht die Höhe, nicht der
//! letzte Hash. Diese drei sind aus den Blöcken **ableitbar**, und ein
//! abgeleiteter Wert, der zusätzlich gespeichert wird, ist eine zweite
//! Wahrheit: Sobald sie einmal auseinanderlaufen, glaubt der Knoten der
//! falschen.
//!
//! Genau das ist die Fehlerklasse, die dieses Projekt am häufigsten
//! gefunden hat (Fund 44 und die fünf stillen Prüfungen vom
//! 2026-08-25): ein Wert, einmal kopiert und danach nie wieder gegen
//! seine Quelle gehalten.
//!
//! **Der Wiederanlauf ist deshalb ein Nachrechnen, kein Einlesen.** Der
//! Knoten liest die Blöcke und reicht sie durch dieselbe
//! [`crate::kette::Kette::uebernimm`], durch die auch Gossip-Blöcke
//! gehen. Jede Zustandswurzel wird dabei neu gerechnet und geprüft. Ein
//! zweiter Codepfad, der beim Laden andere Regeln anwendete als beim
//! Empfangen, wäre eine Einladung.
//!
//! # Was **nicht** gespeichert wird
//!
//! **Der Mempool.** Wartende Transaktionen sind unbestätigt; sie kommen
//! nach einem Neustart ohnehin wieder über den Gossip. Sie aufzuheben
//! hieße, nach einem Tag Stillstand alte Transaktionen wieder
//! einzuspeisen, deren Absender längst andere geschickt hat.
//!
//! **Der Konsenszustand einer laufenden Runde.** Eine BFT-Runde ist an
//! die Uhr gebunden und an eine stimmberechtigte Menge; sie über einen
//! Neustart zu retten, hieße mit einer Frist weiterzumachen, die
//! inzwischen abgelaufen ist. Was ein neu gestarteter Knoten braucht,
//! ist der **Abgleich** mit dem Netz, nicht die Konserve seines eigenen
//! alten Zustands. Diesen Abgleich gibt es seit dem 2026-08-29: Ein
//! Commit-Zertifikat belegt eine Entscheidung unabhängig von der Runde,
//! in der der Empfänger steht (⚑ Fund 67, siehe
//! `myl_consensus::round_change::Commitzertifikat`).
//!
//! # Das Format
//!
//! ```text
//! Kopf:    "MYLKETTE" (8) | Fassung u16 | Startwert (32)
//! Satz:    Länge u32 | Borsh(Block) | Prüfsumme u32
//! ```
//!
//! Alles Little-Endian, wie im Rest des Protokolls.
//!
//! **Der Startwert im Kopf bindet die Datei an ihre Kette.** Eine Datei
//! aus einem anderen Netz wird abgewiesen, statt eine fremde Historie
//! als eigene auszugeben.
//!
//! # ⚑ Was die Prüfsumme leistet, und was nicht
//!
//! **Sie findet den Abbruch, sie schützt nicht vor Fälschung.** Vier
//! Bytes SHA-256 über den Satz erkennen einen halb geschriebenen Satz
//! nach einem Absturz. Wer die Datei bearbeiten kann, kann auch die
//! Prüfsumme neu rechnen.
//!
//! Das ist kein Mangel, sondern die richtige Arbeitsteilung: **Gegen
//! einen veränderten Block schützt die Kette selbst.** `uebernimm`
//! prüft Vorgänger-Hash und Zustandswurzel; ein manipulierter Block
//! fällt beim Wiederanlauf durch dieselbe Regel wie im Betrieb.
//!
//! # ⚑ Was `flush` zusichert, und was nicht
//!
//! Nach jedem Block wird geschrieben und geleert, aber **nicht
//! `fsync`**. Der Unterschied ist genau benannt:
//!
//! | Ereignis | Blockprotokoll überlebt? |
//! |---|---|
//! | `kill -9` des Prozesses | **ja**, die Bytes liegen im Seitencache |
//! | Absturz des Betriebssystems | vielleicht |
//! | Stromausfall | vielleicht |
//!
//! Der Chaos-Test, für den diese Datei entsteht, beendet Prozesse hart.
//! Dafür genügt `flush`, und ein `fsync` je Block kostete auf einer
//! rotierenden Platte mehr, als der Probelauf wert ist. **Für ein echtes
//! Netz ist das eine offene Entscheidung**, keine Empfehlung.
//!
//! # ⚑ Was im Speicher liegt: die Orte, nicht die Blöcke
//!
//! Bis zum 2026-09-02 las `oeffnen` die **ganze Datei** in den
//! Arbeitsspeicher und gab **alle Blöcke** als `Vec<Block>` zurück, also
//! zweimal dieselbe Kette: einmal roh, einmal dekodiert. Bei einer Datei
//! von zehn Gigabyte startete kein Knoten mehr, und das ist keine
//! ferne Größe: Ein Block darf bis zu [`MAX_SATZ_BYTES`] tragen.
//!
//! Jetzt hält der Speicher je Satz **acht Bytes**, nämlich seinen
//! Anfang in der Datei. Wer einen Block braucht, liest ihn. **Das ist
//! die Bauart, die sich in den grossen Ketten durchgesetzt hat:** Die
//! Blöcke liegen in Dateien oder einer Datenbank, im Arbeitsspeicher
//! steht nur der Index und ein kleiner Zwischenspeicher in der
//! Grössenordnung von ein paar hundert Sätzen.
//!
//! **Ein dünner Verweis statt zweier voller** (Fund 625, 2026-10-23).
//!
//! Bis dahin führte der Speicher zwei Verweise über **jeden** Satz: die
//! Orte in Dateireihenfolge und eine Tabelle nach Höhe. Gemessen kosteten
//! sie rund 45 Byte Arbeitsspeicher je Block, nicht acht, wie hier stand;
//! bei 1 s Blockzeit wären das 1,4 GB im Jahr, und der Knoten wuchs Block
//! für Block. Jetzt gibt es eine **Stütze je [`STUETZABSTAND`] Sätze**
//! (Höhe und Ort), rund 16 Byte je tausend Blöcke.
//!
//! | Weg | wie |
//! |---|---|
//! | Wiederanlauf | die Datei der Reihe nach, jeder Satz genau einmal |
//! | Nachlieferung | zur Stütze vor `ab` springen, vorwärts lesen bis `bis` |
//!
//! ⚑ **Der Wiederanlauf geht über die Datei, nicht über die Höhen**, und
//! das ist keine Kleinigkeit. Eine Datei mit doppelten oder springenden
//! Höhen fiele in einem Verweis nach Höhe zusammen, und der Wiederanlauf
//! spielte **weniger** Sätze ab, als die Datei enthält. Das wäre eine
//! Auswahl **vor** der Prüfung, also genau die Stelle, an der ein
//! manipulierter Verlauf durchkäme. So geht jeder Satz durch `uebernimm`,
//! in Dateireihenfolge.
//!
//! **Und die Nachlieferung darf ungenau sein**, weil ein falscher Block
//! nur an einen Fragenden geht, der ihn selbst über `uebernimm` prüft:
//! Vorgänger-Hash und Zustandswurzel entscheiden, nicht die Herkunft. Bei
//! doppelten Höhen gewinnt der spätere Satz.
//!
//! **Gelesen wird über einen zweiten Dateigriff.** Ein Griff für beides
//! hieße, dass jedes Lesen die Schreibstelle verschiebt, und ein
//! vergessenes Zurückspringen schriebe den nächsten Block **mitten in
//! die Kette**. Der Fehler wäre still und die Datei danach hin. Zwei
//! Griffe können das nicht.

use std::collections::BTreeMap;

/// Alle so viele Sätze eine Stütze im Verweis (Fund 625).
pub const STUETZABSTAND: u64 = 1024;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use myl_consensus::block::Block;
use myl_types::hash::Hash;

/// Kennung am Dateianfang. Steht im Klartext, damit jemand, der die
/// Datei findet, weiß, was er gefunden hat.
pub const MAGIE: &[u8; 8] = b"MYLKETTE";

/// Fassung des Dateiformats.
///
/// Wird hochgezählt, sobald sich die Kodierung ändert. Eine Datei mit
/// unbekannter Fassung wird **abgewiesen**, nicht geraten.
pub const FASSUNG: u16 = 2;
// ⚑ Von 1 auf 2 am 2026-08-27: Der Blockkopf trägt seither ein
// **Höhenfeld**, und damit ändert sich die Borsh-Kodierung jedes Satzes.
// Eine Datei der alten Fassung würde beim Lesen nicht scheitern, sondern
// **falsch geparst** — die Höhe des einen Blocks wäre die Epoche des
// anderen. Genau dafür steht die Zahl im Kopf: Ein Wiederanlauf gegen
// ein altes Protokoll bricht mit einer Meldung ab, statt eine Kette zu
// erfinden.

/// Länge des Kopfes: Magie (8) + Fassung (2) + Startwert (32).
pub const KOPF_BYTES: u64 = 8 + 2 + 32;

/// Obergrenze für einen einzelnen Satz.
///
/// Hergeleitet aus dem Größenlimit des Block-Topics
/// (`myl_net::validation::MAX_BLOCKS_BYTES`, 2 MiB), plus Luft. Ein
/// Längenkopf, der darüber liegt, ist Datenmüll und wird nicht als
/// Anforderung an den Speicher gelesen: Sonst könnte ein einziges
/// gekipptes Bit den Knoten dazu bringen, vier Gigabyte anzufordern.
pub const MAX_SATZ_BYTES: u32 = 4 * 1024 * 1024;

/// Was beim Umgang mit dem Blockprotokoll schiefgehen kann.
#[derive(Debug)]
pub enum SpeicherFehler {
    /// Die Datei ließ sich nicht öffnen, lesen oder schreiben.
    Datei { pfad: PathBuf, grund: String },
    /// Die Datei beginnt nicht mit [`MAGIE`].
    KeineKettendatei { pfad: PathBuf },
    /// Die Fassung ist unbekannt.
    FremdeFassung { pfad: PathBuf, gefunden: u16 },
    /// Der Startwert im Kopf gehört zu einer anderen Kette.
    FremdeKette {
        pfad: PathBuf,
        erwartet: Hash,
        gefunden: Hash,
    },
    /// Ein Block ließ sich nicht als Block lesen.
    UnlesbarerSatz { pfad: PathBuf, nummer: u64 },
    /// Ein Satz, der beim Öffnen noch las, liest sich jetzt nicht mehr.
    ///
    /// ⚑ **Anderer Fall als [`SpeicherFehler::UnlesbarerSatz`].** Der
    /// steht für eine Datei, die von Anfang an nicht stimmte. Dieser
    /// hier steht für eine, die stimmte und es nicht mehr tut: Die
    /// Platte hat gekippt, oder jemand hat die Datei unter dem
    /// laufenden Knoten bearbeitet. Deshalb nennt er den **Ort in
    /// Bytes** und nicht die Satznummer: Der Ort ist es, an dem
    /// nachzusehen ist.
    SatzNichtLesbar { pfad: PathBuf, ort: u64 },
}

impl std::fmt::Display for SpeicherFehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Datei { pfad, grund } => write!(f, "Kettendatei {}: {grund}", pfad.display()),
            Self::KeineKettendatei { pfad } => write!(
                f,
                "{} beginnt nicht mit {:?} und ist keine Kettendatei",
                pfad.display(),
                std::str::from_utf8(MAGIE).unwrap_or("MYLKETTE")
            ),
            Self::FremdeFassung { pfad, gefunden } => write!(
                f,
                "{} trägt Formatfassung {gefunden}, dieser Knoten kennt {FASSUNG}. \
                 Eine unbekannte Fassung wird abgewiesen und nicht geraten",
                pfad.display()
            ),
            Self::FremdeKette {
                pfad,
                erwartet,
                gefunden,
            } => write!(
                f,
                "{} gehört zu einer anderen Kette: Startwert {gefunden:?}, erwartet \
                 {erwartet:?}. Eine fremde Historie als eigene auszugeben wäre \
                 schlimmer als ein leerer Start",
                pfad.display()
            ),
            Self::UnlesbarerSatz { pfad, nummer } => write!(
                f,
                "{}: Satz {nummer} hat eine gültige Prüfsumme, liest sich aber nicht \
                 als Block. Das ist kein Abbruch, sondern ein Formatfehler",
                pfad.display()
            ),
            Self::SatzNichtLesbar { pfad, ort } => write!(
                f,
                "{}: der Satz bei Byte {ort} las sich beim Öffnen und jetzt nicht mehr. \
                 Die Datei hat sich unter dem laufenden Knoten geändert",
                pfad.display()
            ),
        }
    }
}

impl std::error::Error for SpeicherFehler {}

/// Was beim Öffnen aus der Datei kam.
#[derive(Debug)]
pub struct Wiederanlauf {
    /// Wie viele vollständige Sätze die Datei führt.
    ///
    /// ⚑ **Die Blöcke selbst stehen hier nicht mehr** (Fund 124). Sie
    /// kamen bis zum 2026-09-02 als `Vec<Block>` zurück, und damit lag
    /// die ganze Kette im Arbeitsspeicher, bevor der Knoten den ersten
    /// Block geprüft hatte. Wer sie braucht, holt sie über
    /// [`Kettenspeicher::fuer_jeden_satz`], einen nach dem anderen.
    pub anzahl: u64,
    /// Wie viele Bytes am Ende verworfen wurden, weil ein Satz
    /// abbrach.
    ///
    /// **Gehört ins Protokoll.** Null heißt sauber beendet; ein Wert
    /// größer null heißt, der Knoten wurde mitten im Schreiben
    /// abgeräumt, und genau das will der Chaos-Test wissen.
    pub abgeschnitten: u64,
    /// Ob die Datei neu angelegt wurde.
    pub neu: bool,
}

/// Wo eine Verdichtung ihre neue Datei schreibt.
fn verdichtungspfad(pfad: &Path) -> PathBuf {
    let mut n = pfad.as_os_str().to_owned();
    n.push(".neu");
    PathBuf::from(n)
}

/// Ein anhängendes Blockprotokoll auf der Platte.
#[derive(Debug)]
pub struct Kettenspeicher {
    pfad: PathBuf,
    /// Der Startwert der Kette, für den Kopf einer verdichteten Datei.
    startwert: Hash,
    /// Der Griff zum Anhängen. Steht immer am Ende der Datei.
    datei: File,
    /// Der Griff zum Lesen. Springt frei umher und stört das Anhängen
    /// deshalb nicht (siehe Modulkopf).
    ///
    /// ⚑ **Gepuffert, und gesprungen wird nur, wenn es sein muss**
    /// (2026-11-11): Ungepuffert kostete jeder Satz drei `read` und ein
    /// `lseek`, gemessen die Hälfte der Zeit von `bloecke_ab` in der Probe
    /// mit Archivbelegen. Ein Sprung verwirft den Puffer; deshalb springt
    /// [`Self::satz_und_naechster`] nur, wenn der Satz nicht der nächste
    /// ist, und nach dem Kürzen immer (siehe [`Self::leser_ort`]).
    leser: BufReader<File>,
    /// Wo der Lesegriff steht; [`NIRGENDS`] erzwingt den nächsten Sprung.
    /// ⚠️ Nach [`Self::kuerzen_nach`] stehen hinter dem Schnitt neue Bytes,
    /// und ein Puffer mit den alten wäre falsch.
    leser_ort: u64,
    /// Höhe und Ort jedes [`STUETZABSTAND`]-ten Satzes, in
    /// Dateireihenfolge (siehe Modulkopf).
    stuetzen: Vec<(u64, u64)>,
    /// Die kleinste Höhe der Datei.
    kleinste: Option<u64>,
    /// Die Länge der Datei, also der Anfang des nächsten Satzes.
    laenge: u64,
    geschrieben: u64,
}

/// Kein gültiger Ort: Der nächste Lesezugriff springt.
const NIRGENDS: u64 = u64::MAX;

/// Prüfsumme eines Satzes: die ersten vier Bytes von SHA-256.
///
/// Siehe Modulkopf: ein Abbruchdetektor, kein Fälschungsschutz.
fn pruefsumme(bytes: &[u8]) -> u32 {
    let h = Hash::sha256(bytes);
    let b = h.as_bytes();
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

impl Kettenspeicher {
    /// Öffnet die Datei, legt sie an, falls sie fehlt, und liest sie.
    ///
    /// `startwert` ist der Hash, bei dem die Kette dieses Knotens
    /// beginnt. Er bindet die Datei an ihre Kette.
    ///
    /// **Ein abgebrochener letzter Satz ist kein Fehler.** Er wird
    /// verworfen und die Datei auf die letzte vollständige Länge
    /// gekürzt. Genau so sieht eine Datei nach `kill -9` aus, und ein
    /// Knoten, der daran scheiterte, wäre nach jedem Absturz tot.
    pub fn oeffnen(pfad: &Path, startwert: Hash) -> Result<(Self, Wiederanlauf), SpeicherFehler> {
        let fehler = |e: std::io::Error| SpeicherFehler::Datei {
            pfad: pfad.to_path_buf(),
            grund: e.to_string(),
        };
        // ⚑ Eine liegengebliebene Verdichtung zählt nicht (siehe
        //   [`Self::verdichten_vorbereiten`]): Sie ist entweder halb
        //   geschrieben, oder die Basis ist schon gesetzt und die alte
        //   Datei trägt alles, was danach kommt.
        let _ = std::fs::remove_file(verdichtungspfad(pfad));
        if let Some(ordner) = pfad.parent() {
            if !ordner.as_os_str().is_empty() {
                std::fs::create_dir_all(ordner).map_err(fehler)?;
            }
        }
        let neu = !pfad.exists() || std::fs::metadata(pfad).map(|m| m.len()).unwrap_or(0) == 0;
        let mut datei = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(pfad)
            .map_err(fehler)?;

        if neu {
            datei.set_len(0).map_err(fehler)?;
            datei.seek(SeekFrom::Start(0)).map_err(fehler)?;
            datei.write_all(MAGIE).map_err(fehler)?;
            datei.write_all(&FASSUNG.to_le_bytes()).map_err(fehler)?;
            datei.write_all(startwert.as_bytes()).map_err(fehler)?;
            datei.flush().map_err(fehler)?;
            let leser = BufReader::new(File::open(pfad).map_err(fehler)?);
            return Ok((
                Self {
                    pfad: pfad.to_path_buf(),
                    startwert,
                    datei,
                    leser,
                    leser_ort: NIRGENDS,
                    stuetzen: Vec::new(),
                    kleinste: None,
                    laenge: KOPF_BYTES,
                    geschrieben: 0,
                },
                Wiederanlauf {
                    anzahl: 0,
                    abgeschnitten: 0,
                    neu: true,
                },
            ));
        }

        // ⚑ **Satzweise lesen, nicht die Datei am Stück** (Fund 124).
        // `read_to_end` legte die ganze Kette in den Arbeitsspeicher,
        // und `borsh::from_slice` legte sie ein zweites Mal daneben.
        // Hier steht immer nur **ein** Satz im Speicher, und was bleibt,
        // sind seine acht Bytes Ort.
        let dateilaenge = datei.metadata().map_err(fehler)?.len();
        let mut leser = BufReader::new(File::open(pfad).map_err(fehler)?);

        let mut kopf = [0u8; KOPF_BYTES as usize];
        leser.read_exact(&mut kopf).map_err(|_| SpeicherFehler::KeineKettendatei {
            pfad: pfad.to_path_buf(),
        })?;
        if &kopf[..8] != MAGIE {
            return Err(SpeicherFehler::KeineKettendatei {
                pfad: pfad.to_path_buf(),
            });
        }
        let fassung = u16::from_le_bytes([kopf[8], kopf[9]]);
        if fassung != FASSUNG {
            return Err(SpeicherFehler::FremdeFassung {
                pfad: pfad.to_path_buf(),
                gefunden: fassung,
            });
        }
        let mut roh = [0u8; 32];
        roh.copy_from_slice(&kopf[10..42]);
        let gefunden = Hash::from_bytes(roh);
        if gefunden != startwert {
            return Err(SpeicherFehler::FremdeKette {
                pfad: pfad.to_path_buf(),
                erwartet: startwert,
                gefunden,
            });
        }

        // Sätze lesen, bis einer abbricht.
        let mut stuetzen: Vec<(u64, u64)> = Vec::new();
        let mut kleinste: Option<u64> = None;
        let mut pos = KOPF_BYTES;
        let mut gueltig_bis = pos;
        let mut nummer = 0u64;
        let mut laengenkopf = [0u8; 4];
        let mut pruefkopf = [0u8; 4];
        loop {
            if leser.read_exact(&mut laengenkopf).is_err() {
                break;
            }
            let laenge = u32::from_le_bytes(laengenkopf);
            // Ein unsinniger Längenkopf ist ein Abbruch, keine
            // Speicheranforderung.
            if laenge == 0 || laenge > MAX_SATZ_BYTES {
                break;
            }
            let mut nutz = vec![0u8; laenge as usize];
            if leser.read_exact(&mut nutz).is_err() {
                break;
            }
            if leser.read_exact(&mut pruefkopf).is_err() {
                break;
            }
            if pruefsumme(&nutz) != u32::from_le_bytes(pruefkopf) {
                break;
            }
            let block: Block =
                borsh::from_slice(&nutz).map_err(|_| SpeicherFehler::UnlesbarerSatz {
                    pfad: pfad.to_path_buf(),
                    nummer,
                })?;
            if nummer.is_multiple_of(STUETZABSTAND) {
                stuetzen.push((block.header.height, pos));
            }
            kleinste = Some(kleinste.map_or(block.header.height, |k: u64| k.min(block.header.height)));
            nummer += 1;
            pos += 4 + laenge as u64 + 4;
            gueltig_bis = pos;
        }

        let abgeschnitten = dateilaenge.saturating_sub(gueltig_bis);
        if abgeschnitten > 0 {
            // Der Rest ist ein abgebrochener Satz. Kürzen, damit der
            // nächste Block sauber anhängt.
            datei.set_len(gueltig_bis).map_err(fehler)?;
        }
        datei.seek(SeekFrom::End(0)).map_err(fehler)?;
        // Erst **nach** dem Kürzen öffnen: Ein Lesegriff auf die
        // ungekürzte Datei wäre gleich wieder falsch.
        let lesegriff = BufReader::new(File::open(pfad).map_err(fehler)?);

        let anzahl = nummer;
        Ok((
            Self {
                pfad: pfad.to_path_buf(),
                startwert,
                datei,
                leser: lesegriff,
                leser_ort: NIRGENDS,
                stuetzen,
                kleinste,
                laenge: gueltig_bis,
                geschrieben: anzahl,
            },
            Wiederanlauf {
                anzahl,
                abgeschnitten,
                neu: false,
            },
        ))
    }

    /// Hängt einen Block an.
    pub fn anhaengen(&mut self, block: &Block) -> Result<(), SpeicherFehler> {
        let fehler = |e: std::io::Error| SpeicherFehler::Datei {
            pfad: self.pfad.clone(),
            grund: e.to_string(),
        };
        let nutz = borsh::to_vec(block).map_err(|e| SpeicherFehler::Datei {
            pfad: self.pfad.clone(),
            grund: e.to_string(),
        })?;
        // In einem Stück schreiben: Zwei write_all-Aufrufe könnten
        // zwischen Länge und Nutzlast unterbrochen werden, und dann
        // stünde ein Längenkopf ohne Inhalt da. Der Leser käme damit
        // zurecht, aber ein Satz, der gar nicht erst halb entsteht, ist
        // besser als einer, der sauber verworfen wird.
        let mut satz = Vec::with_capacity(nutz.len() + 8);
        satz.extend_from_slice(&(nutz.len() as u32).to_le_bytes());
        satz.extend_from_slice(&nutz);
        satz.extend_from_slice(&pruefsumme(&nutz).to_le_bytes());
        // ⚑ **Nach einem Schreibfehler wird die Länge nachgeschlagen,
        // nicht fortgeschrieben.** `write_all` kann mitten im Satz
        // scheitern, und dann stehen schon Bytes in der Datei. Wer
        // `self.laenge` unverändert ließe, verwiese den nächsten Satz
        // auf eine Stelle **vor** diesen Bytes, und der Verweis zeigte
        // ins Leere. Die Datei selbst weiß es besser.
        if let Err(e) = self.datei.write_all(&satz) {
            if let Ok(m) = self.datei.metadata() {
                self.laenge = m.len();
            }
            return Err(fehler(e));
        }
        self.datei.flush().map_err(fehler)?;
        // Der Verweis wird **nach** dem gelungenen Schreiben gesetzt.
        // Andersherum zeigte er nach einem Schreibfehler auf eine
        // Stelle, an der nichts steht.
        if self.geschrieben.is_multiple_of(STUETZABSTAND) {
            self.stuetzen.push((block.header.height, self.laenge));
        }
        self.kleinste = Some(self.kleinste.map_or(block.header.height, |k| k.min(block.header.height)));
        self.laenge += satz.len() as u64;
        self.geschrieben += 1;
        Ok(())
    }

    /// Liest den Satz, der bei `ort` anfängt, und nennt den Ort des
    /// folgenden.
    ///
    /// Geht über den **Lesegriff**, verschiebt die Schreibstelle also
    /// nicht (siehe Modulkopf).
    fn satz_und_naechster(&mut self, ort: u64) -> Result<(Block, u64), SpeicherFehler> {
        let ergebnis = self.satz_lesen(ort);
        self.leser_ort = match &ergebnis {
            Ok((_, naechster)) => *naechster,
            Err(_) => NIRGENDS,
        };
        ergebnis
    }

    fn satz_lesen(&mut self, ort: u64) -> Result<(Block, u64), SpeicherFehler> {
        let unlesbar = || SpeicherFehler::SatzNichtLesbar {
            pfad: self.pfad.clone(),
            ort,
        };
        if self.leser_ort != ort {
            self.leser
                .seek(SeekFrom::Start(ort))
                .map_err(|_| unlesbar())?;
        }
        let mut laengenkopf = [0u8; 4];
        self.leser
            .read_exact(&mut laengenkopf)
            .map_err(|_| unlesbar())?;
        let laenge = u32::from_le_bytes(laengenkopf);
        // Dieselbe Schranke wie beim Öffnen: Ein gekipptes Bit im
        // Längenkopf darf keine Speicheranforderung werden.
        if laenge == 0 || laenge > MAX_SATZ_BYTES {
            return Err(unlesbar());
        }
        let mut nutz = vec![0u8; laenge as usize];
        self.leser.read_exact(&mut nutz).map_err(|_| unlesbar())?;
        let mut pruefkopf = [0u8; 4];
        self.leser
            .read_exact(&mut pruefkopf)
            .map_err(|_| unlesbar())?;
        if pruefsumme(&nutz) != u32::from_le_bytes(pruefkopf) {
            return Err(unlesbar());
        }
        let block = borsh::from_slice(&nutz).map_err(|_| unlesbar())?;
        Ok((block, ort + 4 + u64::from(laenge) + 4))
    }

    /// Reicht jeden Satz **in Dateireihenfolge** einmal an `f`.
    ///
    /// ⚑ **Der Weg des Wiederanlaufs.** Nicht über die Höhen, sondern
    /// über die Orte: Eine Datei mit doppelten Höhen soll nicht
    /// stillschweigend weniger Sätze abspielen, als sie enthält. Was
    /// nicht anschließt, weist `uebernimm` ab, und das ist die Stelle,
    /// an der das entschieden gehört.
    ///
    /// Immer nur **ein** Block liegt dabei im Arbeitsspeicher.
    pub fn fuer_jeden_satz(
        &mut self,
        mut f: impl FnMut(Block),
    ) -> Result<(), SpeicherFehler> {
        let mut ort = KOPF_BYTES;
        while ort < self.laenge {
            let (block, naechster) = self.satz_und_naechster(ort)?;
            f(block);
            ort = naechster;
        }
        Ok(())
    }

    /// Alle Sätze auf einmal, **nur für Tests und Werkzeuge**.
    ///
    /// ⚑ **Nicht im Betrieb benutzen.** Genau diese Form, die ganze
    /// Kette in einem `Vec<Block>`, war Fund 124. Sie steht hier, weil
    /// ein Test die Datei als Ganzes prüfen darf: Er weiß, wie groß sie
    /// ist, weil er sie selbst geschrieben hat. Der Knoten weiß es
    /// nicht und nimmt [`Kettenspeicher::fuer_jeden_satz`].
    #[doc(hidden)]
    pub fn alle_saetze(&mut self) -> Result<Vec<Block>, SpeicherFehler> {
        let mut alle = Vec::new();
        self.fuer_jeden_satz(|b| alle.push(b))?;
        Ok(alle)
    }

    /// Der Block einer Höhe, falls die Datei ihn führt.
    ///
    /// `Ok(None)` heißt „nicht in dieser Datei". Ein `Err` heißt, der
    /// Satz steht da und ließ sich nicht lesen, und **das ist ein
    /// Unterschied**: Der erste Fall ist ein Nachzügler, der zu weit
    /// zurückfragt, der zweite eine beschädigte Platte.
    pub fn block_bei(&mut self, hoehe: u64) -> Result<Option<Block>, SpeicherFehler> {
        Ok(self.bloecke_ab(hoehe, hoehe)?.pop())
    }

    /// Die kleinste Höhe, die die Datei führt.
    pub fn kleinste_hoehe(&self) -> Option<u64> {
        self.kleinste
    }

    /// **Die Blöcke der Höhen `ab` bis einschließlich `bis`**, die die Datei
    /// führt, nach Höhe; bei doppelten Höhen der spätere Satz.
    ///
    /// Gelesen wird ab der letzten Stütze vor `ab`, vorwärts.
    ///
    /// ⚑ **Die Arbeit ist begrenzt durch den Stützabstand und die Spanne**,
    /// nicht durch die Datei: Höchstens `2·STUETZABSTAND + (bis − ab + 1)`
    /// Sätze werden gelesen. `ab` und `bis` kommen von einer Gegenstelle,
    /// und `Bloecke { ab: 0, bis: u64::MAX }` darf einen Knoten nicht für
    /// immer beschäftigen; die Spanne deckelt ohnehin schon
    /// [`crate::kette::Kette::bloecke_von_bis`].
    pub fn bloecke_ab(&mut self, ab: u64, bis: u64) -> Result<Vec<Block>, SpeicherFehler> {
        if ab > bis || self.stuetzen.is_empty() {
            return Ok(Vec::new());
        }
        let i = self.stuetzen.partition_point(|&(h, _)| h <= ab);
        let mut ort = if i == 0 { KOPF_BYTES } else { self.stuetzen[i - 1].1 };
        let grenze = 2 * STUETZABSTAND + (bis - ab).min(STUETZABSTAND * 64) + 1;
        let mut gefunden: BTreeMap<u64, Block> = BTreeMap::new();
        let mut gelesen = 0u64;
        while ort < self.laenge && gelesen < grenze {
            let (block, naechster) = self.satz_und_naechster(ort)?;
            let h = block.header.height;
            if h > bis && !gefunden.is_empty() {
                break;
            }
            if (ab..=bis).contains(&h) {
                gefunden.insert(h, block);
            }
            ort = naechster;
            gelesen += 1;
        }
        Ok(gefunden.into_values().collect())
    }

    /// ⚑ **Kürzt die Datei hinter dem Satz der Höhe `hoehe`** (Zurückrollen
    /// bis zum endgültigen Prüfpunkt, 2026-11-04): Alle Sätze ab dem ersten,
    /// dessen Höhe darüber liegt, fallen weg, damit ein Wiederanlauf den
    /// neuen Zweig nachspielt und nicht den verlassenen. Gelesen wird ab der
    /// letzten Stütze an oder unter `hoehe`. Gibt die Zahl der entfernten
    /// Sätze zurück.
    pub fn kuerzen_nach(&mut self, hoehe: u64) -> Result<u64, SpeicherFehler> {
        let fehler = |e: std::io::Error, pfad: &Path| SpeicherFehler::Datei { pfad: pfad.to_path_buf(), grund: e.to_string() };
        let i = self.stuetzen.partition_point(|&(h, _)| h <= hoehe);
        let (mut ort, mut nummer) = if i == 0 { (KOPF_BYTES, 0) } else { (self.stuetzen[i - 1].1, (i as u64 - 1) * STUETZABSTAND) };
        while ort < self.laenge {
            let (block, naechster) = self.satz_und_naechster(ort)?;
            if block.header.height > hoehe {
                break;
            }
            ort = naechster;
            nummer += 1;
        }
        if ort >= self.laenge {
            return Ok(0);
        }
        let entfernt = self.geschrieben.saturating_sub(nummer);
        self.datei.set_len(ort).map_err(|e| fehler(e, &self.pfad))?;
        self.datei.seek(SeekFrom::End(0)).map_err(|e| fehler(e, &self.pfad))?;
        self.datei.flush().map_err(|e| fehler(e, &self.pfad))?;
        self.stuetzen.retain(|&(_, o)| o < ort);
        self.laenge = ort;
        self.geschrieben = nummer;
        self.leser_ort = NIRGENDS;
        Ok(entfernt)
    }

    /// Die Länge der Datei in Bytes.
    pub fn laenge(&self) -> u64 {
        self.laenge
    }

    /// Wie viele Bytes nach der Höhe `hoehe` ungefähr folgen: ab der ersten
    /// Stütze über ihr. Unterschätzt um höchstens einen Stützabstand.
    pub fn bytes_nach(&self, hoehe: u64) -> u64 {
        let i = self.stuetzen.partition_point(|&(h, _)| h <= hoehe);
        self.stuetzen.get(i).map_or(0, |&(_, ort)| self.laenge.saturating_sub(ort))
    }

    /// **Verdichten, erster Schritt**: Kopf und alle Sätze über `nach` in
    /// eine neue Datei neben der Kette, auf die Platte gezwungen. Die Kette
    /// selbst bleibt unberührt.
    ///
    /// ⚑ **Die Reihenfolge ist die Absturzsicherung** (Fund 624/625,
    /// 2026-10-23): erst diese Datei, dann setzt der Aufrufer die Basis,
    /// dann [`Self::verdichten_abschliessen`]. Stirbt der Knoten dazwischen,
    /// hat er die alte Datei und die neue Basis; er lädt den Abzug, weist
    /// die Sätze davor beim Nachspielen ab und lebt weiter. Andersherum
    /// begänne die Datei hinter einer Basis, an die nichts anschließt.
    pub fn verdichten_vorbereiten(&mut self, nach: u64) -> Result<u64, SpeicherFehler> {
        let ziel = verdichtungspfad(&self.pfad);
        let fehler = |e: std::io::Error| SpeicherFehler::Datei {
            pfad: ziel.clone(),
            grund: e.to_string(),
        };
        let mut aus = std::io::BufWriter::new(File::create(&ziel).map_err(fehler)?);
        aus.write_all(MAGIE).map_err(fehler)?;
        aus.write_all(&FASSUNG.to_le_bytes()).map_err(fehler)?;
        aus.write_all(self.startwert.as_bytes()).map_err(fehler)?;
        let mut ort = KOPF_BYTES;
        let mut behalten = 0u64;
        while ort < self.laenge {
            let (block, naechster) = self.satz_und_naechster(ort)?;
            if block.header.height > nach {
                let nutz = borsh::to_vec(&block).map_err(|e| SpeicherFehler::Datei {
                    pfad: ziel.clone(),
                    grund: e.to_string(),
                })?;
                aus.write_all(&(nutz.len() as u32).to_le_bytes()).map_err(fehler)?;
                aus.write_all(&nutz).map_err(fehler)?;
                aus.write_all(&pruefsumme(&nutz).to_le_bytes()).map_err(fehler)?;
                behalten += 1;
            }
            ort = naechster;
        }
        let datei = aus.into_inner().map_err(|e| fehler(e.into_error()))?;
        datei.sync_all().map_err(fehler)?;
        Ok(behalten)
    }

    /// ⚑ **Kürzen, erster Schritt** (2026-12-04, H7): alle Sätze in eine neue
    /// Datei neben der Kette, die bis einschließlich `bis` in gekürzter Form
    /// ([`myl_consensus::block::Block::gekuerzt_mit`]); `anker(h)` sagt, ob
    /// das Zertifikat für den Prüfpunkt `h` ganz bleibt. Gibt die Zahl der
    /// Sätze zurück, die sich änderten; bei 0 bleibt alles, wie es ist, und
    /// die neue Datei ist schon wieder weg. Sonst schliesst
    /// [`Self::verdichten_abschliessen`] ab. Derselbe Hash je Block, also
    /// dieselbe Kette; ein Absturz dazwischen lässt die alte Datei.
    pub fn kuerzen_vorbereiten(&mut self, bis: u64, anker: impl Fn(u64) -> bool) -> Result<u64, SpeicherFehler> {
        let ziel = verdichtungspfad(&self.pfad);
        let fehler = |e: std::io::Error| SpeicherFehler::Datei {
            pfad: ziel.clone(),
            grund: e.to_string(),
        };
        let mut aus = std::io::BufWriter::new(File::create(&ziel).map_err(fehler)?);
        aus.write_all(MAGIE).map_err(fehler)?;
        aus.write_all(&FASSUNG.to_le_bytes()).map_err(fehler)?;
        aus.write_all(self.startwert.as_bytes()).map_err(fehler)?;
        let mut ort = KOPF_BYTES;
        let mut geaendert = 0u64;
        while ort < self.laenge {
            let (block, naechster) = self.satz_und_naechster(ort)?;
            // ⚑ Block 1 bleibt voll: Ein Netz, das seinen Erzeuger lernt,
            //   lernt ihn samt ML-DSA-Schlüssel aus ihm.
            let block = if block.header.height <= bis && block.header.height > 1 {
                let voll = block.header.pruefpunkt.as_ref().is_some_and(|z| anker(z.hoehe));
                let kurz = block.gekuerzt_mit(voll);
                if kurz != block {
                    geaendert += 1;
                }
                kurz
            } else {
                block
            };
            let nutz = borsh::to_vec(&block).map_err(|e| SpeicherFehler::Datei {
                pfad: ziel.clone(),
                grund: e.to_string(),
            })?;
            aus.write_all(&(nutz.len() as u32).to_le_bytes()).map_err(fehler)?;
            aus.write_all(&nutz).map_err(fehler)?;
            aus.write_all(&pruefsumme(&nutz).to_le_bytes()).map_err(fehler)?;
            ort = naechster;
        }
        let datei = aus.into_inner().map_err(|e| fehler(e.into_error()))?;
        datei.sync_all().map_err(fehler)?;
        if geaendert == 0 {
            let _ = std::fs::remove_file(&ziel);
        }
        Ok(geaendert)
    }

    /// **Verdichten, letzter Schritt**: die neue Datei an die Stelle der
    /// alten, und der Speicher öffnet sie neu.
    pub fn verdichten_abschliessen(&mut self) -> Result<(), SpeicherFehler> {
        let neu = verdichtungspfad(&self.pfad);
        std::fs::rename(&neu, &self.pfad).map_err(|e| SpeicherFehler::Datei {
            pfad: self.pfad.clone(),
            grund: e.to_string(),
        })?;
        let (frisch, _) = Self::oeffnen(&self.pfad, self.startwert)?;
        *self = frisch;
        Ok(())
    }

    /// **Die Geschichte vor die Kette setzen**: alle Sätze von `archiv`,
    /// dann die eigenen, in eine neue Datei, die an die Stelle der alten
    /// tritt. Gibt die Zahl der eingefügten Sätze zurück.
    ///
    /// ⚑ Für einen Archivknoten, der seine Kette früher verdichtet hat und
    /// die Blöcke ab Genesis geprüft zurückgeholt hat
    /// ([`crate::archiv`]). **Geprüft wird vorher**, hier wird nur
    /// zusammengelegt. Der Aufrufer entfernt die Basis **danach**: Stirbt
    /// der Knoten dazwischen, hat er die vollständige Datei und die alte
    /// Basis, lädt den Abzug und weist die Sätze davor beim Nachspielen ab.
    pub fn vorne_einfuegen(&mut self, archiv: &Path) -> Result<u64, SpeicherFehler> {
        let ziel = verdichtungspfad(&self.pfad);
        let fehler = |e: std::io::Error| SpeicherFehler::Datei {
            pfad: ziel.clone(),
            grund: e.to_string(),
        };
        let (mut vorne, _) = Self::oeffnen(archiv, self.startwert)?;
        let mut aus = std::io::BufWriter::new(File::create(&ziel).map_err(fehler)?);
        aus.write_all(MAGIE).map_err(fehler)?;
        aus.write_all(&FASSUNG.to_le_bytes()).map_err(fehler)?;
        aus.write_all(self.startwert.as_bytes()).map_err(fehler)?;
        let mut eingefuegt = 0u64;
        let schreiben = |block: &Block, aus: &mut std::io::BufWriter<File>| -> Result<(), SpeicherFehler> {
            let nutz = borsh::to_vec(block).map_err(|e| SpeicherFehler::Datei { pfad: ziel.clone(), grund: e.to_string() })?;
            aus.write_all(&(nutz.len() as u32).to_le_bytes())
                .and_then(|()| aus.write_all(&nutz))
                .and_then(|()| aus.write_all(&pruefsumme(&nutz).to_le_bytes()))
                .map_err(|e| SpeicherFehler::Datei { pfad: ziel.clone(), grund: e.to_string() })
        };
        let mut ergebnis = Ok(());
        vorne.fuer_jeden_satz(|b| {
            if ergebnis.is_ok() {
                ergebnis = schreiben(&b, &mut aus);
                eingefuegt += 1;
            }
        })?;
        ergebnis?;
        let mut ergebnis = Ok(());
        self.fuer_jeden_satz(|b| {
            if ergebnis.is_ok() {
                ergebnis = schreiben(&b, &mut aus);
            }
        })?;
        ergebnis?;
        let datei = aus.into_inner().map_err(|e| fehler(e.into_error()))?;
        datei.sync_all().map_err(fehler)?;
        drop(vorne);
        self.verdichten_abschliessen()?;
        let _ = std::fs::remove_file(archiv);
        Ok(eingefuegt)
    }

    /// Wie viele Stützen der Verweis hält; für die Probe von Fund 625.
    #[doc(hidden)]
    pub fn stuetzen(&self) -> usize {
        self.stuetzen.len()
    }

    /// Wie viele Blöcke die Datei führt.
    pub fn bloecke(&self) -> u64 {
        self.geschrieben
    }

    /// Der Pfad, fürs Protokoll.
    pub fn pfad(&self) -> &Path {
        &self.pfad
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myl_consensus::block::{Anweisung, BlockHeader, Transaktion};

    fn tempdir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "myl-speicher-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("Testverzeichnis");
        p
    }

    fn startwert() -> Hash {
        crate::kette::Kette::startwert()
    }

    fn block(hoehe: u64) -> Block {
        let mut b = Block::new(BlockHeader {
            height: hoehe,
            epoch: myl_consensus::block::epoche_fuer_hoehe(hoehe),
            prev_block_hash: Hash::sha256(&hoehe.to_le_bytes()),
            timestamp_ms: 1_700_000_000_000 + hoehe,
            state_root: Hash::sha256(b"zustand"),
            pruefpunkt: None,
            slot: 0,
        });
        b.txs.push(
            Transaktion::signiere(
                &crate::kette::Kette::startwert(),
                &myl_types::pq::Schluesselbund::probe(hoehe as u8),
                0,
                Anweisung::Burn { betrag: 1_000 + hoehe },
            )
            .expect("signieren"),
        );
        b
    }

    #[test]
    fn eine_neue_datei_bekommt_einen_kopf_und_bleibt_leer() {
        let d = tempdir("neu");
        let p = d.join("kette.log");
        let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
        assert!(w.neu);
        assert_eq!(w.anzahl, 0);
        assert!(s.alle_saetze().unwrap().is_empty());
        assert_eq!(w.abgeschnitten, 0);
        assert_eq!(s.bloecke(), 0);
        assert_eq!(std::fs::metadata(&p).unwrap().len(), KOPF_BYTES);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn was_geschrieben_wurde_kommt_zurueck() {
        let d = tempdir("rundreise");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
            for h in 1..=5 {
                s.anhaengen(&block(h)).expect("anhängen");
            }
            assert_eq!(s.bloecke(), 5);
        }
        let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("wieder öffnen");
        assert!(!w.neu);
        assert_eq!(w.abgeschnitten, 0);
        assert_eq!(s.bloecke(), 5);
        assert_eq!(w.anzahl, 5);
        let gelesen = s.alle_saetze().expect("zurücklesen");
        assert_eq!(gelesen.len(), 5);
        for (i, b) in gelesen.iter().enumerate() {
            assert_eq!(*b, block(i as u64 + 1), "Block {i} kam verändert zurück");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// ⚑ **Kürzen und neu anhängen** (Zurückrollen, 2026-11-04): über eine
    /// Stütze hinweg gekürzt, ein anderer Zweig angehängt; nach dem
    /// Wiederöffnen stehen genau die Sätze bis zum Schnitt und der neue
    /// Zweig da, Stützen und Zählung stimmen.
    #[test]
    fn kuerzen_und_einen_anderen_zweig_anhaengen() {
        let d = tempdir("kuerzen");
        let p = d.join("kette.log");
        let anders = |h: u64| {
            let mut b = block(h);
            b.header.timestamp_ms += 1;
            b
        };
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
            for h in 1..=1100 {
                s.anhaengen(&block(h)).expect("anhängen");
            }
            assert_eq!(s.kuerzen_nach(1100).expect("nichts"), 0, "nichts hinter der Spitze");
            assert_eq!(s.kuerzen_nach(1000).expect("kürzen"), 100);
            assert_eq!(s.bloecke(), 1000);
            assert_eq!(s.stuetzen(), 1, "die Stütze bei Satz 1024 ist weg");
            for h in 1001..=1050 {
                s.anhaengen(&anders(h)).expect("anhängen");
            }
            assert_eq!(s.block_bei(1001).expect("lesen"), Some(anders(1001)));
        }
        let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("wieder öffnen");
        assert_eq!((w.anzahl, w.abgeschnitten), (1050, 0));
        assert_eq!(s.stuetzen(), 2);
        let alle = s.alle_saetze().expect("lesen");
        assert_eq!(alle.len(), 1050);
        assert_eq!(alle[999], block(1000));
        assert_eq!(alle[1000], anders(1001));
        assert_eq!(alle[1049], anders(1050));
        std::fs::remove_dir_all(&d).ok();
    }

    /// ⚑ **Fund 625: Der Verweis wächst nicht mit der Kette.** 5 000 Blöcke
    /// halten fünf Stützen, nicht 10 000 Einträge; trotzdem findet die
    /// Nachlieferung jede Höhe, am Anfang, an einer Stütze, dazwischen und
    /// am Ende, auch nach dem Wiederöffnen.
    #[test]
    fn der_verweis_waechst_nicht_mit_der_kette() {
        let d = tempdir("stuetzen");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
            for h in 1..=5000 {
                s.anhaengen(&block(h)).expect("anhängen");
            }
            assert_eq!(s.stuetzen(), 5);
        }
        let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).expect("wieder öffnen");
        assert_eq!(s.stuetzen(), 5);
        assert_eq!(s.kleinste_hoehe(), Some(1));
        for h in [1u64, 2, 1024, 1025, 1026, 3333, 4096, 4097, 5000] {
            assert_eq!(s.block_bei(h).expect("lesen"), Some(block(h)), "Höhe {h}");
        }
        assert_eq!(s.block_bei(5001).expect("lesen"), None);
        let spanne = s.bloecke_ab(1020, 1030).expect("lesen");
        assert_eq!(spanne, (1020..=1030).map(block).collect::<Vec<_>>());
        // Eine Spanne von aussen über die ganze Zahl: begrenzt, nicht ewig.
        assert!(s.bloecke_ab(0, u64::MAX).expect("lesen").len() <= 5000);
        std::fs::remove_dir_all(&d).ok();
    }

    /// ⚑ **Verdichten behält genau, was über der Basis liegt**, die Datei
    /// schrumpft, lässt sich weiter beschreiben und wieder öffnen.
    #[test]
    fn verdichten_behaelt_genau_was_ueber_der_basis_liegt() {
        let d = tempdir("verdichten");
        let p = d.join("kette.log");
        let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
        for h in 1..=3000 {
            s.anhaengen(&block(h)).expect("anhängen");
        }
        let vorher = s.laenge();
        assert!(s.bytes_nach(2000) < vorher / 2, "bytes_nach schätzt falsch");
        assert_eq!(s.verdichten_vorbereiten(2000).expect("vorbereiten"), 1000);
        // Bis zum Abschluss bleibt die alte Datei unberührt.
        assert_eq!(s.laenge(), vorher);
        s.verdichten_abschliessen().expect("abschliessen");
        assert!(s.laenge() < vorher / 2);
        assert_eq!(s.bloecke(), 1000);
        assert_eq!(s.kleinste_hoehe(), Some(2001));
        assert_eq!(s.block_bei(2000).expect("lesen"), None);
        assert_eq!(s.block_bei(2001).expect("lesen"), Some(block(2001)));
        s.anhaengen(&block(3001)).expect("weiter anhängen");
        drop(s);
        let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("wieder öffnen");
        assert_eq!(w.anzahl, 1001);
        let alle = s.alle_saetze().expect("lesen");
        assert_eq!(alle, (2001..=3001).map(block).collect::<Vec<_>>());
        std::fs::remove_dir_all(&d).ok();
    }

    /// Eine Verdichtung, die nicht abgeschlossen wurde, zählt nicht: Beim
    /// Öffnen verschwindet ihre Datei, und die alte gilt unverändert.
    #[test]
    fn eine_halbe_verdichtung_zaehlt_nicht() {
        let d = tempdir("halbverdichtet");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
            for h in 1..=50 {
                s.anhaengen(&block(h)).expect("anhängen");
            }
            s.verdichten_vorbereiten(25).expect("vorbereiten");
        }
        assert!(verdichtungspfad(&p).exists());
        let (s, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("wieder öffnen");
        assert!(!verdichtungspfad(&p).exists(), "die halbe Verdichtung blieb liegen");
        assert_eq!(w.anzahl, 50);
        assert_eq!(s.kleinste_hoehe(), Some(1));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn nach_dem_wiederoeffnen_laesst_sich_weiter_anhaengen() {
        // Ohne das stünde der zweite Lauf eines Knotens vor einer Datei,
        // die er lesen, aber nicht fortschreiben kann.
        let d = tempdir("fortsetzen");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            s.anhaengen(&block(1)).unwrap();
        }
        {
            let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            assert_eq!(w.anzahl, 1);
            s.anhaengen(&block(2)).unwrap();
            assert_eq!(s.bloecke(), 2);
            // Ein Block, der eben erst angehängt wurde, muss über den
            // Lesegriff schon sichtbar sein: Sonst hätte der
            // Zwischenspeicher in der Kette eine Lücke, die niemand
            // füllt.
            assert_eq!(s.block_bei(2).unwrap(), Some(block(2)));
        }
        let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
        assert_eq!(w.anzahl, 2);
        assert_eq!(s.alle_saetze().unwrap()[1], block(2));
        std::fs::remove_dir_all(&d).ok();
    }

    /// ⚑ **Der Fall, für den diese Datei gebaut ist: `kill -9` mitten im
    /// Schreiben.**
    ///
    /// Nachgestellt, indem hinter einen vollständigen Satz die Hälfte
    /// eines weiteren geschrieben wird. Erwartung: die vollständigen
    /// Sätze kommen zurück, der Rest wird verworfen und die Datei
    /// gekürzt.
    #[test]
    fn ein_abgebrochener_satz_wird_verworfen_und_gekuerzt() {
        let d = tempdir("abbruch");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            s.anhaengen(&block(1)).unwrap();
            s.anhaengen(&block(2)).unwrap();
        }
        let vorher = std::fs::metadata(&p).unwrap().len();

        // Einen halben dritten Satz anhängen.
        let nutz = borsh::to_vec(&block(3)).unwrap();
        let mut halb = Vec::new();
        halb.extend_from_slice(&(nutz.len() as u32).to_le_bytes());
        halb.extend_from_slice(&nutz[..nutz.len() / 2]);
        let angehaengt = halb.len() as u64;
        {
            let mut f = OpenOptions::new().append(true).open(&p).unwrap();
            f.write_all(&halb).unwrap();
        }
        assert_eq!(std::fs::metadata(&p).unwrap().len(), vorher + angehaengt);

        let (s, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen nach Abbruch");
        assert_eq!(w.anzahl, 2, "die vollständigen Sätze müssen bleiben");
        assert_eq!(w.abgeschnitten, angehaengt);
        assert_eq!(s.bloecke(), 2);
        assert_eq!(
            std::fs::metadata(&p).unwrap().len(),
            vorher,
            "die Datei wurde nicht auf die letzte vollständige Länge gekürzt"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn nach_dem_kuerzen_haengt_der_naechste_block_sauber_an() {
        // Der eigentliche Zweck des Kürzens. Ohne es stünde der neue
        // Satz hinter Datenmüll und wäre beim nächsten Lesen unerreichbar.
        let d = tempdir("nach-abbruch");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            s.anhaengen(&block(1)).unwrap();
        }
        {
            let mut f = OpenOptions::new().append(true).open(&p).unwrap();
            f.write_all(&[0xFF, 0x00, 0x00, 0x00, 0xAB]).unwrap();
        }
        {
            let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            assert!(w.abgeschnitten > 0);
            s.anhaengen(&block(2)).unwrap();
        }
        let (mut s, w) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
        assert_eq!(w.anzahl, 2);
        assert_eq!(s.alle_saetze().unwrap()[1], block(2));
        assert_eq!(w.abgeschnitten, 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn eine_verstuemmelte_pruefsumme_beendet_das_lesen() {
        let d = tempdir("pruefsumme");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            s.anhaengen(&block(1)).unwrap();
            s.anhaengen(&block(2)).unwrap();
        }
        // Ein Byte im **ersten** Satz kippen.
        let mut inhalt = std::fs::read(&p).unwrap();
        let ziel = KOPF_BYTES as usize + 8;
        inhalt[ziel] ^= 0xFF;
        std::fs::write(&p, &inhalt).unwrap();

        let (_, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
        assert_eq!(
            w.anzahl, 0,
            "ein verstümmelter erster Satz darf nichts durchlassen"
        );
        assert!(w.abgeschnitten > 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn ein_unsinniger_laengenkopf_fordert_keinen_speicher_an() {
        // Ein gekipptes Bit im Längenkopf darf den Knoten nicht dazu
        // bringen, Gigabyte anzufordern.
        let d = tempdir("laenge");
        let p = d.join("kette.log");
        {
            let (_, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
        }
        {
            let mut f = OpenOptions::new().append(true).open(&p).unwrap();
            f.write_all(&u32::MAX.to_le_bytes()).unwrap();
        }
        let (_, w) = Kettenspeicher::oeffnen(&p, startwert()).expect("öffnen");
        assert_eq!(w.anzahl, 0);
        assert_eq!(w.abgeschnitten, 4);
        std::fs::remove_dir_all(&d).ok();
    }

    // ── Bindung an die eigene Kette ─────────────────────────────────

    #[test]
    fn eine_datei_aus_einer_anderen_kette_wird_abgewiesen() {
        // Eine fremde Historie als eigene auszugeben wäre schlimmer als
        // ein leerer Start.
        let d = tempdir("fremd");
        let p = d.join("kette.log");
        {
            let (mut s, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
            s.anhaengen(&block(1)).unwrap();
        }
        let anderer = Hash::sha256(b"ein anderes netz");
        match Kettenspeicher::oeffnen(&p, anderer) {
            Err(SpeicherFehler::FremdeKette { gefunden, .. }) => {
                assert_eq!(gefunden, startwert());
            }
            andere => panic!("erwartet FremdeKette, bekommen {andere:?}"),
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn eine_fremde_datei_wird_nicht_als_kette_gelesen() {
        let d = tempdir("keine");
        let p = d.join("kette.log");
        std::fs::write(&p, b"das hier ist irgendetwas anderes").unwrap();
        assert!(matches!(
            Kettenspeicher::oeffnen(&p, startwert()),
            Err(SpeicherFehler::KeineKettendatei { .. })
        ));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn eine_fremde_fassung_wird_abgewiesen_und_nicht_geraten() {
        let d = tempdir("fassung");
        let p = d.join("kette.log");
        {
            let (_, _) = Kettenspeicher::oeffnen(&p, startwert()).unwrap();
        }
        let mut inhalt = std::fs::read(&p).unwrap();
        inhalt[8] = 99;
        std::fs::write(&p, &inhalt).unwrap();
        match Kettenspeicher::oeffnen(&p, startwert()) {
            Err(SpeicherFehler::FremdeFassung { gefunden, .. }) => assert_eq!(gefunden, 99),
            andere => panic!("erwartet FremdeFassung, bekommen {andere:?}"),
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn die_pruefsumme_findet_jede_einzelne_bitkippung_im_satz() {
        // Vier Bytes fangen nicht alles, aber sie sollen jede
        // Einzelkippung finden. Gemessen statt behauptet.
        let nutz = borsh::to_vec(&block(7)).unwrap();
        let gut = pruefsumme(&nutz);
        let mut verfehlt = 0usize;
        let mut versuche = 0usize;
        for i in 0..nutz.len() {
            for bit in 0..8u32 {
                let mut kaputt = nutz.clone();
                kaputt[i] ^= 1 << bit;
                versuche += 1;
                if pruefsumme(&kaputt) == gut {
                    verfehlt += 1;
                }
            }
        }
        println!("[Messung] {versuche} Bitkippungen, {verfehlt} unentdeckt");
        assert_eq!(verfehlt, 0, "eine Einzelkippung kam durch");
    }
}
