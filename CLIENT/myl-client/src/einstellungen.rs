//! Was der Nutzer einstellt (CLIENT 0.4).
//!
//! # ⚑ Erst die Daten, dann die Reiter
//!
//! **Die Oberflaeche ruft dieselben Unterbefehle wie das
//! Kommandozeilenwerkzeug und hat keine eigene Logik.** Dann muss
//! zuerst feststehen, **was** eingestellt wird. Ein Reiter ist eine
//! Ansicht auf ein Feld; gibt es das Feld nicht, ist der Reiter eine
//! Zeichnung.
//!
//! Die vorgesehenen Reiter und ihre Felder hier:
//!
//! | Reiter | Feld |
//! |---|---|
//! | Kapazitaet | [`Kapazitaet`] |
//! | Modell | [`Modelleinstellung`] |
//! | Agent | [`Agenteneinstellung`] |
//! | Netz, Schluessel | 📌 noch nicht, siehe unten |

use serde::{Deserialize, Serialize};

/// ⚑ **Der Abschnitt des Agenten liegt in [`myl_local_agent::agentenwahl`]** und
/// wird hier weitergereicht, damit jeder bisherige Pfad gilt.
pub use myl_local_agent::agentenwahl::{
    ist_admin, Agenteneinstellung, Agentenmodus, Loopeinstellung, Sprache, Werkzeugwahl,
    AGENT_ANTWORT_MINDESTENS,
};

/// Die beiden Namen des Standard-Arbeitsordners liegen in [`myl_local_agent::ort`].
pub use myl_local_agent::ort::{ARBEITSORDNER, ARBEITSORDNER_IM_BAUM};

/// ⚑ **Was ein Knoten an Hardware hergibt, und fuer wen.**
///
/// # 📌 Die Unterscheidung, an der dieser Punkt haengt
///
/// **Ein Schieber, der nur lokal etwas abschaltet, ist eine
/// Einstellung. Einer, der die Verguetung aendert, ist ein signiertes,
/// epochengebundenes Versprechen ans Netz**, und daraus folgen ein
/// Speicherbudget und eine Zusage als Datenstruktur. Die beiden nicht
/// zu verwechseln ist die eigentliche Arbeit.
///
/// ⚑ **Deshalb steht die Unterscheidung im Typ und nicht in einem
/// Kommentar.** [`Kapazitaet::oertlich`] begrenzt, was der eigene
/// Rechner tut. Ein Versprechen ans Netz gibt es hier **nicht**, und
/// zwar ausdruecklich: Es braucht eine Zusage als Datenstruktur, eine
/// Signatur und eine Epoche, und solange die fehlen, waere ein Feld
/// dafuer eine Behauptung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kapazitaet {
    /// Wie viele Kerne der lokale Betrieb benutzen darf. `None` heisst
    /// alle.
    pub kerne: Option<usize>,
    /// ⚑ **Was von jedem Rechenwerk freigegeben ist, in Prozent**,
    /// unter der Kennung aus dem Hardwarescan.
    ///
    /// ⚑ **Kein Eintrag heisst ganz freigegeben**, genau wie `None` bei
    /// den drei Grenzen daneben (Auftrag des Projektinhabers,
    /// 2026-09-16). Eine ausdrueckliche `0` heisst „dieses Geraet nicht
    /// benutzen"; sie wird deshalb abgelegt und nicht geloescht.
    ///
    /// 📌 **Bis zum 2026-09-16 war es umgekehrt**, und das war eine
    /// vorsichtige Vorgabe aus der Zeit, als ueber kein Rechenwerk ein
    /// Rechenpfad fuehrte. Seit `metal` rechnet, waere sie eine GPU, die
    /// ohne Grund danebensteht.
    ///
    /// 📌 **Hier stand bis zum 2026-09-10 ein einzelnes
    /// `beschleuniger: bool`.** Es beantwortete die Frage „darf er
    /// ueberhaupt" fuer **alle** Rechenwerke zugleich, und ein Rechner
    /// mit zwei Karten konnte damit nicht sagen, dass er die eine
    /// hergibt und die andere fuer sich behaelt. Der Schalter ist
    /// entfallen und nicht ergaenzt: Eine Freigabe ueber null **ist**
    /// die Erlaubnis, und zwei Quellen fuer dieselbe Frage laufen
    /// auseinander.
    ///
    /// ⚑ **Prozent und nicht Gibibyte**, und das ist gemessen: Ein
    /// eingebautes Rechenwerk teilt sich den Speicher mit der CPU und
    /// hat gar kein eigenes, ein eigenstaendiges nennt sein VRAM. Eine
    /// Einheit, die nur auf der einen Sorte einen Sinn hat, waere fuer
    /// die andere erfunden. Was der Anteil in Bytes bedeutet, zeigt die
    /// Oberflaeche daneben, wo sie es weiss.
    #[serde(default)]
    pub rechenwerke: std::collections::BTreeMap<String, u8>,
    /// Obergrenze fuer den Arbeitsspeicher in Gibibyte, `None` heisst
    /// ohne Grenze.
    pub speicher_gib: Option<u32>,
    /// Obergrenze fuer die Platte in Gibibyte.
    pub platte_gib: Option<u32>,
}

impl Default for Kapazitaet {
    /// ⚑ **Wer nichts sagt, gibt alles her** (Auftrag des
    /// Projektinhabers, 2026-09-16). Jede Grenze ist `None`, kein
    /// Rechenwerk ist beschraenkt, und jeder Regler steht damit am
    /// rechten Anschlag auf „ohne Grenze".
    ///
    /// 📌 **Hier stand „wer nichts sagt, gibt nur die CPU".** Das galt,
    /// solange ueber kein Rechenwerk ein Rechenpfad fuehrte; seit
    /// `metal` rechnet, hielte es eine GPU zurueck, die der Nutzer
    /// gerade deshalb gekauft hat.
    fn default() -> Self {
        Self { kerne: None, rechenwerke: Default::default(), speicher_gib: None, platte_gib: None }
    }
}

/// Welches Modell und wie es antwortet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modelleinstellung {
    /// Das Artefaktverzeichnis.
    pub artefakt: String,
    /// Hoechstzahl erzeugter Token.
    pub token: usize,
    /// ⚑ **Denkmodus, Vorgabe aus.** Ein Harness will Werkzeugaufrufe
    /// und keine Ueberlegung, und jedes Denktoken kostet dieselbe
    /// Rechenzeit wie ein Antworttoken.
    pub denken: bool,
    /// **Wie viele Token hoechstens ueberlegt wird, wenn die Antwort
    /// vorgelesen wird.** `None` heisst ohne Grenze, `Some(0)` gar nicht.
    ///
    /// ⚑ **Nur beim Vorlesen, und nur wenn [`Self::denken`] an ist.** Dort
    /// ist die Ueberlegung Wartezeit, in der nichts klingt; beim Lesen
    /// sieht man sie wachsen und kann schon mitlesen.
    ///
    /// ⚑ **Eine fehlende Angabe ist die Vorgabe, `null` ist ohne Grenze.**
    /// Eine Ablage aus der Zeit vor diesem Feld traegt es nicht, und sie
    /// soll die Vorgabe bekommen und nicht die unbegrenzte Ueberlegung.
    #[serde(default = "denkbudget_vorgabe")]
    pub denkbudget: Option<u32>,
    /// **Der Arbeitskontext in Token**: Ab hier fasst der Agent den
    /// bisherigen Verlauf zusammen, und der Kontextbalken misst daran.
    /// `None` heisst die ganze Laenge, die das Modell kann.
    ///
    /// ⚑ **Getrennt von der Grenze des Modells** (Festlegung des
    /// Projektinhabers, 2026-10-13: mehr Kontext, aber ohne drastischen
    /// Geschwindigkeitsverlust). Die Grenze sagt, was physisch geht (beim
    /// 35B 262 144 Positionen); der Arbeitskontext, wie voll es werden darf,
    /// bevor verdichtet wird. Ein Schritt kostet in den Ebenen mit voller
    /// Aufmerksamkeit Zeit je Token im Kontext, also wird jede Antwort
    /// langsamer, je voller er ist, und nicht, je hoeher die Grenze steht.
    ///
    /// ⚑ **Eine fehlende Angabe ist die Vorgabe**, wie beim Denkbudget.
    #[serde(default = "kontext_vorgabe")]
    pub kontext: Option<usize>,
    /// **Die Saat, mit der gezogen wird.** `None` heisst: bei jedem Laden
    /// eine neue aus dem Zufall des Systems. Eine Zahl heisst: jeder Lauf
    /// von vorn bitgleich (Regel des Projektinhabers, 2026-09-29). Eine
    /// Ablage von vorher traegt das Feld nicht und bekommt den Zufall.
    #[serde(default)]
    pub saat: Option<u64>,
    /// **Temperatur in Hundertsteln**, `None` = die Vorgabe des Modus (70
    /// ohne, 60 mit Denken), `Some(0)` = gierig: immer das wahrscheinlichste
    /// Token. ⚑ Ganzzahlig gespeichert, denn im Rechenpfad gibt es kein
    /// Gleitkomma, und die Einstellung soll nicht erst gerundet werden.
    #[serde(default)]
    pub temperatur: Option<u32>,
    /// **Top-p in Hundertsteln** (1 bis 100), `None` = Vorgabe des Modus.
    #[serde(default)]
    pub top_p: Option<u32>,
    /// **Top-k** (1 bis 200), `None` = Vorgabe (20).
    #[serde(default)]
    pub top_k: Option<u32>,
}

/// **Das Denkbudget beim Vorlesen, wenn niemand etwas eingestellt hat.**
///
/// ⚑ **32, gemessen und vom Projektinhaber gewaehlt (2026-09-25).** Zwoelf
/// Fangfragen (Schlaeger und Ball, Seerosen, „Sally hat drei Brueder",
/// Buchstaben zaehlen, Uhrzeit ueber Mitternacht), bewertet am
/// Schlusssatz der Antwort:
///
/// | Budget | 30B | 8B | bis zum ersten Wort der Antwort (30B / 8B) |
/// |---|---|---|---|
/// | 0 | 10/12 | 10/12 | 1,6 s / 0,4 s |
/// | 32 | 12/12 | 12/12 | 6,7 s / 4,1 s |
/// | 64 | 12/12 | 11/12 | 9,1 s / 6,1 s |
/// | 128 | 12/12 | | 13,4 s / 10,3 s |
/// | ohne Grenze | | | Median 72 s, bis 187 s (30B) |
///
/// Ohne Ueberlegung fielen genau die Fangfragen durch; 32 Token genuegten
/// beiden Modellen, mehr brachte nichts. Zehn gewoehnliche Rechen- und
/// Wissensfragen waren bei jedem Budget richtig.
pub const DENKBUDGET_VORGABE: u32 = 32;

/// **Das rechte Ende der Skala vor „ohne Grenze".** Weiter rechts wird
/// nicht mehr gezaehlt, sondern gar nicht begrenzt.
pub const DENKBUDGET_BIS: u32 = 2048;

// ⚑ Die Vorgabe liegt auf der Skala und nicht hinter ihrem Ende; sonst
//   stuende der Regler ab Werk auf „unbegrenzt". Geprueft beim Uebersetzen.
const _: () = assert!(DENKBUDGET_VORGABE < DENKBUDGET_BIS);

/// Eine Zahl in einem Bereich, oder leer fuer die Vorgabe.
fn bereich(wert: &str, von: u32, bis: u32) -> Result<Option<u32>, String> {
    match wert.trim() {
        "" | "aus" | "vorgabe" | "default" => Ok(None),
        w => match w.parse::<u32>() {
            Ok(z) if (von..=bis).contains(&z) => Ok(Some(z)),
            _ => Err(format!("{w}: erlaubt sind {von} bis {bis}, oder leer für die Vorgabe")),
        },
    }
}

/// **Die Antwortlaenge ab Werk, und die Untergrenze jedes Agentenlaufs.**
///
/// ⛔️ **Fund 505 (2026-09-29): Bis hierher stand die Vorgabe auf 256**, seit
/// v0.9.0, als es nur das Gespraech gab. Loop, Konsole und Fenster gaben den
/// Wert an die Agentenschleife, und 256 Token sind rund 800 Zeichen: Ein
/// Bericht passte nicht in `write_file`. Im Loop wurde beim 27B jeder Versuch
/// abgeschnitten, ein Ergebnis zu sichern, obwohl die Recherche stimmte, und
/// jede Runde begann von vorn. Die Einzelproben lasen dagegen die
/// Einstellungen des Projektinhabers (1600), also massen die beiden Reihen
/// mit verschiedener Laenge.
///
/// ⚑ **Eine Grenze kostet nur, wenn das Modell weiterredet**; eine kurze
/// Antwort endet von selbst. Ein abgeschnittener Werkzeugaufruf dagegen ist
/// verlorene Arbeit. Deshalb nimmt ein Agentenlauf nie weniger als diesen
/// Wert (`lauf::fahren_mit_hausregel`), auch wenn fuer das Gespraech weniger
/// eingestellt ist.
///
/// ⚑ **4 096 seit dem 2026-10-19** (Festlegung des Projektinhabers: „die
/// Antwortlaenge sinnvoll hochsetzen“), vorher 1 600. Eine Antwort im
/// Gespraech mit einem ganzen Skript oder einer ausfuehrlichen Erklaerung
/// riss bei 1 600 ab; 4 096 haelt bei 65 536 Kontext ein Sechzehntel frei.
/// ⚠️ **Eine gespeicherte Einstellung bleibt**, wie jede: Wer 1 600 in
/// `client.json` stehen hat, behaelt es. Der Agent nimmt ohnehin mehr
/// (`agentenwahl::agent_antwortlaenge`).
pub const ANTWORT_VORGABE: usize = 4096;

fn denkbudget_vorgabe() -> Option<u32> {
    Some(DENKBUDGET_VORGABE)
}

/// **Die Vorgabe des Arbeitskontexts**, in Token.
pub const KONTEXT_VORGABE: usize = 65_536;

/// Darunter ist ein Arbeitskontext kein Arbeitskontext: Werkzeugansage,
/// Auftrag und eine Antwort brauchen allein einige tausend Token.
///
/// ⚠️ **Fuer ein Gespraech reicht das, fuer einen Agenten nicht** (Fund 562):
/// Grundprompt mit vollem Werkzeugsatz und Antwortreserve sind zusammen
/// schon gut 8200. Was ein Agent bekommt, haelt der Dispatcher mit
/// `plan::KONTEXT_VOR_EXPERTEN` frei; dieses Minimum bleibt die Schwelle, ab
/// der ein Modell ueberhaupt geladen wird, damit kleine Rechner kleine
/// dichte Modelle nicht verlieren.
pub const KONTEXT_MINDESTENS: usize = 8_192;

fn kontext_vorgabe() -> Option<usize> {
    Some(KONTEXT_VORGABE)
}

/// **Die kleinste Zahl, die ein Zahlenfeld annimmt**; 0 heisst ohne
/// Untergrenze. ⚑ An einer Stelle, damit Setzer und Proben dieselbe kennen.
pub fn untergrenze(feld: &str) -> u64 {
    match feld {
        "modell.kontext" => KONTEXT_MINDESTENS as u64,
        _ => 0,
    }
}

impl Default for Modelleinstellung {
    fn default() -> Self {
        Self { artefakt: String::new(), token: ANTWORT_VORGABE, denken: false, denkbudget: denkbudget_vorgabe(), kontext: kontext_vorgabe(), saat: None, temperatur: None, top_p: None, top_k: None }
    }
}

/// Alles zusammen.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Einstellungen {
    pub modell: Modelleinstellung,
    pub kapazitaet: Kapazitaet,
    pub agent: Agenteneinstellung,
    #[serde(default)]
    pub ausgabe: Ausgabeeinstellung,
    #[serde(default)]
    pub oberflaeche: Oberflaecheneinstellung,
    /// ⚑ `#[serde(default)]`: Eine Datei aus der Zeit davor bleibt lesbar.
    #[serde(default, rename = "loop")]
    pub schleife: Loopeinstellung,
    /// Der Debug-Log (`myl_local_agent::debuglog`); seit dem 2026-10-12.
    #[serde(default)]
    pub debug: Debugeinstellung,
    /// Der Schlaf (`myl_local_agent::schlaf`); seit dem 2026-10-13.
    #[serde(default)]
    pub schlaf: myl_local_agent::schlaf::Schlafeinstellung,
    /// Was dieser Rechner beim Mining hergibt (`crate::mining`); seit dem
    /// 2026-10-17.
    #[serde(default)]
    pub mining: Miningeinstellung,
}

/// **Was beim Mining an Rechenwerken hergegeben wird.**
///
/// ⚑ **Ort, Ordner und Volumen stehen nicht hier**, sondern in
/// `speicherorte.toml` (`myl_store::orte`): Dort sucht auch der Knoten,
/// und dieselbe Angabe an zwei Orten liefe auseinander.
///
/// ⚑ **Anders als [`Kapazitaet`] ist das keine oertliche Grenze**, sondern
/// der Inhalt der Zusage, die der Knoten beim Start unterschreibt.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Miningeinstellung {
    /// Wie viele CPU-Kerne. `None` heisst noch nicht gewaehlt; die Seite
    /// schlaegt dann die Haelfte vor.
    #[serde(default)]
    pub kerne: Option<u32>,
    /// Kennungen der freigegebenen Rechenwerke aus dem Hardwarescan.
    #[serde(default)]
    pub rechenwerke: Vec<String>,
    /// ⚑ **Wohin der Knoten beitritt** (2026-10-26): eine Multiadresse
    /// (`/ip4/…/tcp/…/p2p/…`) oder eine Datei, in deren erster Zeile sie
    /// steht (`einstieg.txt` des Probenetzes). Leer heisst ein eigener
    /// Probelauf, in dem der Knoten selbst erzeugt. Fuer das Testnetz kommt
    /// der Einstieg spaeter aus dem Netz selbst.
    #[serde(default)]
    pub einstieg: Option<String>,
    /// In welchem Netz der Knoten läuft (`--netz`); leer heisst Probekette.
    #[serde(default)]
    pub netz: Option<String>,
}

impl Einstellungen {
    /// **Schaltet den Debug-Log so, wie die Einstellung es sagt.** Aendert
    /// sich dabei etwas, steht der Wechsel im Log (`wer` ist die
    /// Oberflaeche, `anlass` der Grund). Eine Stelle fuer Konsole, Fenster
    /// und `myl`.
    pub fn debug_anwenden(&self, wer: &str, anlass: &str) -> bool {
        myl_local_agent::debuglog::setzen(self.debug.log, wer, anlass)
    }
}

/// **Der Debug-Log**: ob alles mitgeschrieben wird.
///
/// ⚑ **Aus als Vorgabe**: Er schreibt Auftraege, Dateiinhalte und Antworten
/// vollstaendig auf die Platte (unter `SYSTEM/logs/debug/`), und das soll
/// nur geschehen, wenn es jemand will.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Debugeinstellung {
    #[serde(default)]
    pub log: bool,
}

/// **Wie die Konsole aussieht.**
///
/// ⚑ **Nur die Konsole** (Festlegung des Projektinhabers, 2026-09-11).
/// Das Fenster hat sein eigenes Stilblatt; ein Design, das beide
/// beschriebe, waere an einer der beiden Stellen immer falsch.
///
/// ⚑ **`Standard` ist kein Design, sondern die Abwesenheit eines.** Es
/// setzt keine eigenen Farben und nimmt die des Terminals: **Wer sein
/// Farbschema eingestellt hat, hat damit schon gewaehlt**, und ein
/// Programm, das sich darueberlegt, nimmt ihm die Wahl wieder weg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Konsolendesign {
    /// Die Farben des Terminals, unveraendert.
    #[default]
    #[serde(rename = "standard")]
    Standard,
    /// Graue Kanten, Neon-Akzent: das Bild, das dieses Programm seit
    /// jeher zeigt.
    #[serde(rename = "myelith")]
    Myelith,
    /// Bernstein, einfarbig, wie ein alter Schirm.
    #[serde(rename = "bernstein")]
    Bernstein,
    /// Dunkles Blau mit Cyan.
    #[serde(rename = "tiefsee")]
    Tiefsee,
    /// Grau und Weiss, sonst nichts.
    #[serde(rename = "tinte")]
    Tinte,
}

impl Konsolendesign {
    /// Die Kennung, wie sie in der Ablage steht.
    pub const fn kennung(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Myelith => "myelith",
            Self::Bernstein => "bernstein",
            Self::Tiefsee => "tiefsee",
            Self::Tinte => "tinte",
        }
    }

    /// Wie es heisst, wo ein Mensch es liest.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Myelith => "Myelith",
            Self::Bernstein => "Bernstein",
            Self::Tiefsee => "Tiefsee",
            Self::Tinte => "Tinte",
        }
    }

    /// Ein Satz dazu, fuer die Auswahl beim Start.
    pub const fn satz(self) -> &'static str {
        match self {
            Self::Standard => "die Farben deines Terminals, unveraendert",
            Self::Myelith => "graue Kanten, Neon-Akzent: das bisherige Bild",
            Self::Bernstein => "einfarbig bernstein, wie ein alter Schirm",
            Self::Tiefsee => "dunkles Blau mit Cyan",
            Self::Tinte => "grau und weiss, sonst nichts",
        }
    }

    /// Ob der Ladetext durch den Regenbogen wandert.
    ///
    /// ⚑ **In den einfarbigen Designs nicht.** Ein Regenbogen in einem
    /// Bild, das aus einer Farbe besteht, ist kein Akzent, sondern ein
    /// Fremdkoerper; dort pulst der Ladetext stattdessen in der Helle
    /// dieser einen Farbe, im selben Takt.
    pub const fn regenbogen(self) -> bool {
        matches!(self, Self::Standard | Self::Myelith | Self::Tiefsee)
    }

    /// Alle, in der Reihenfolge der Auswahl.
    pub const ALLE: [Self; 5] =
        [Self::Standard, Self::Myelith, Self::Bernstein, Self::Tiefsee, Self::Tinte];

    /// Aus der Kennung, oder ein Fehler mit den moeglichen Werten.
    pub fn aus(k: &str) -> Result<Self, String> {
        Self::ALLE.into_iter().find(|d| d.kennung() == k).ok_or_else(|| {
            format!(
                "unbekanntes Design {k}, moeglich sind {}",
                Self::ALLE.map(|d| d.kennung()).join(", ")
            )
        })
    }
}

/// **Die Sicherheitsmeldung vor dem Wechsel auf `auto`** (Festlegung des
/// Projektinhabers, 2026-09-26: wer aktiv auf `auto` stellt, bekommt sie,
/// danach arbeitet der Agent autonom).
///
/// ⚑ **Ein Text an einer Stelle**, fuer Konsole, Fenster und `myl setzen`.
pub struct Autowarnung {
    pub titel: &'static str,
    pub punkte: [&'static str; 4],
    pub frage: &'static str,
}

pub fn autowarnung(sprache: Sprache) -> Autowarnung {
    match sprache {
        Sprache::De => Autowarnung {
            titel: "Achtung: auto mode",
            punkte: [
                "Der Agent führt Werkzeuge ohne Rückfrage aus: Dateien schreiben und löschen, Befehle, Web-Anfragen.",
                "Das gilt auch im Loop, über viele Runden und ohne dass jemand zusieht.",
                "Er kann sich irren, und manche Handlungen lassen sich nicht rückgängig machen.",
                "Der Notaus bleibt: im Fenster ⌘. oder Strg+., in der Konsole Esc oder Strg-C.",
            ],
            frage: "Wirklich auf auto mode umstellen? [j/N] ",
        },
        Sprache::En => Autowarnung {
            titel: "Caution: auto mode",
            punkte: [
                "The agent runs tools without asking: writing and deleting files, commands, web requests.",
                "This also applies in the loop, over many rounds and with nobody watching.",
                "It can be wrong, and some actions cannot be undone.",
                "The emergency stop remains: in the window ⌘. or Ctrl+., in the console Esc or Ctrl-C.",
            ],
            frage: "Really switch to auto mode? [y/N] ",
        },
    }
}

/// Wie sich die Oberflaeche verhaelt.
///
/// 📌 `#[serde(default)]` an beiden Stellen, aus demselben Grund wie bei
/// [`Ausgabeeinstellung`]: Eine Ablage aus der Zeit davor bleibt lesbar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Oberflaecheneinstellung {
    /// Wie die Konsole aussieht. ⚑ Das Fenster beruehrt es nicht.
    #[serde(default)]
    pub design: Konsolendesign,
    /// Die Sprache, in der das Fenster spricht.
    #[serde(default)]
    pub sprache: Sprache,
    /// Wie das Fenster aussieht. ⚑ Die Konsole beruehrt es nicht.
    ///
    /// 📌 `#[serde(default)]`, damit eine Ablage aus der Zeit davor
    /// weiter lesbar bleibt; ohne das waere jede bestehende Datei mit
    /// einem Schlag kaputt, und `lesen` lehnt eine kaputte Datei zu
    /// Recht ab.
    #[serde(default)]
    pub thema: Fensterthema,
    /// Wie gross die Schrift im Fenster ist.
    #[serde(default)]
    pub schrift: Schriftgroesse,
}

/// Wohin ausgegebene Gespraeche geschrieben werden.
///
/// ⚑ **Ohne Angabe wird nichts geschrieben**, und das ist die Vorgabe.
/// Ein Voreinstellungsordner waere die bequeme Wahl und die falsche:
/// Wer ein Gespraech ausgibt, will wissen wohin, und ein Ort, den
/// niemand gewaehlt hat, ist ein Ort, an dem niemand sucht. Das Fenster
/// fuehrt stattdessen zur Einstellung.
///
/// 📌 `#[serde(default)]` an beiden Stellen, damit eine Ablage aus der
/// Zeit davor weiter lesbar bleibt. Ohne das waere jede bestehende
/// Datei mit einem Schlag kaputt, und `lesen` lehnt eine kaputte Datei
/// zu Recht ab.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Ausgabeeinstellung {
    /// Das Verzeichnis fuer ausgegebene Gespraeche.
    #[serde(default)]
    pub ordner: Option<String>,
}

/// **Ein Kistenordner vom alten Ort, auf den neuen gesetzt**, oder `None`,
/// wenn nichts zu tun ist.
///
/// ⚑ Getauscht wird nur der Abschnitt eines frueheren Ortes, der Rest des
/// Pfades bleibt: Wer sein Repositorium woanders hat, behaelt seinen Ort,
/// und der Name der Kiste dahinter bleibt derselbe. Beide Trennzeichen,
/// weil eine Ablage unter Windows `\` traegt.
///
/// ⚠️ **Nur, wenn der alte Ordner nicht mehr da ist.** Ein aelterer Klon,
/// der noch den alten Aufbau hat, wird nicht umgebogen.
pub fn kistenordner_nach_dem_umzug(alt: &str) -> Option<String> {
    use myl_local_agent::kisten::{FRUEHERE_HEIMATEN, HEIMAT};
    if std::path::Path::new(alt).is_dir() {
        return None;
    }
    for frueher in FRUEHERE_HEIMATEN {
        for (a, n) in [(frueher.to_string(), HEIMAT.to_string()), (frueher.replace('/', "\\"), HEIMAT.replace('/', "\\"))] {
            if alt.contains(&a) {
                return Some(alt.replacen(&a, &n, 1));
            }
        }
    }
    None
}

impl Einstellungen {
    /// Liest die Datei, oder liefert die Vorgaben, wenn es keine gibt.
    ///
    /// ⚑ **Eine fehlende Datei ist kein Fehler.** Beim ersten Start gibt
    /// es keine, und ein Werkzeug, das dann abbricht, ist unbrauchbar.
    /// Eine **kaputte** Datei ist dagegen sehr wohl einer: Sie stillschweigend
    /// durch Vorgaben zu ersetzen hiesse, die Einstellungen des Nutzers
    /// ohne ein Wort zu verwerfen.
    pub fn lesen(pfad: &std::path::Path) -> Result<Self, String> {
        match std::fs::read_to_string(pfad) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", pfad.display())),
            Ok(t) => {
                let mut e: Self =
                    serde_json::from_str(&t).map_err(|e| format!("{}: {e}", pfad.display()))?;
                e.wandern();
                Ok(e)
            }
        }
    }

    /// Zieht eine Ablage aus einer frueheren Fassung nach.
    ///
    /// # 📌 Warum es das gibt (2026-09-10)
    ///
    /// **Die Artefakte heissen seit heute nach dem Modell, das sie
    /// sind**, also `pigeon-4b-int8` statt `qwen3-4b`. Jede bestehende
    /// Ablage zeigt aber noch auf den alten Pfad, und der loest nach
    /// dem Umbenennen ins Leere auf: Der Klient meldete „Modell laedt
    /// nicht" und der Nutzer suchte den Fehler bei sich.
    ///
    /// ⚑ **Eine Umbenennung ist erst fertig, wenn das Mitgewanderte
    /// mitgewandert ist.** Wer nur die Verzeichnisse umbenennt, hat die
    /// Arbeit auf jeden verschoben, der eine Einstellung gesetzt hat.
    ///
    /// 📌 **Und sie greift nur am Verzeichnisnamen, nicht am ganzen
    /// Pfad.** Ein Nutzer, der seine Artefakte woanders haelt, behaelt
    /// seinen Ort; getauscht wird der letzte Bestandteil und nur, wenn
    /// er einer der vier alten Namen ist.
    fn wandern(&mut self) {
        // 📌 **Drei Wanderungen, und sie sind von zweierlei Art.** Die
        // erste (2026-09-10) war eine reine Umbenennung: dasselbe
        // Modell, neuer Verzeichnisname. Die zweite (2026-09-11) und
        // die dritte (2026-09-12) sind **Austausche**: erst gingen
        // Qwen2.5-0,5B und Qwen2.5-7B, dann das dichte Qwen3-14B.
        //
        // ⚠️ **Das ist kein Ersatz, sondern die naechstgelegene Wahl.**
        // Wer auf `myelith-7b` oder `myelith-14b` zeigte, bekommt
        // `pigeon-4b-int8`, und das ist ein anderes Modell mit anderen
        // Antworten. Die Alternative waere ein Pfad, der ins Leere
        // zeigt, und dann meldete der Klient „Modell laedt nicht" und
        // der Nutzer suchte den Fehler bei sich. **Beides ist unschoen;
        // ein Modell, das antwortet, ist das kleinere Uebel.**
        //
        // ⚑ **Warum das 4B und nicht das Gemisch.** Es ist das
        // groesste verbliebene **dichte** Modell und damit das
        // naechstgelegene; und es verlangt 5 GB Platte statt 32. Wer
        // von einem 7B kam, hat nicht zwangslaeufig Platz fuer ein
        // 30B.
        const ALT_NEU: [(&str, &str); 11] = [
            ("qwen2.5-0.5b", "sparrow-0.6b-int8"),
            ("qwen2.5-7b", "pigeon-4b-int8"),
            ("myelith-0.5b", "sparrow-0.6b-int8"),
            ("myelith-7b", "pigeon-4b-int8"),
            // ⛔️ Entfernt am 2026-09-12 (Festlegung des
            // Projektinhabers): schlechter als das Gemisch in
            // Durchsatz und Perplexitaet, aufwendiger zu trainieren,
            // und 46 GB auf der Platte.
            ("myelith-14b", "pigeon-4b-int8"),
            ("qwen3-30b-a3b", "magpie-30b-a3b-int8"),
            ("qwen3-4b", "pigeon-4b-int8"),
            // ⛔️ Entfernt am 2026-12-26 (Festlegung des Projektinhabers):
            // das dichte 27B in allen Formen; naechstgelegen ist das
            // groesste verbliebene dichte Modell.
            ("crow-27b-int8", "jay-8b-int8"),
            ("crow-27b-ternaer", "jay-8b-int8"),
            ("myelith-27b", "jay-8b-int8"),
            ("myelith-27b-ternaer", "jay-8b-int8"),
        ];
        // ⚑ **Die vierte Wanderung (2026-09-30) ist ein Umzug**: Die
        //   mitgelieferten Kisten liegen jetzt unter `AGENT_LAYER`. Ein
        //   gesetzter Kistenordner zeigte sonst ins Leere, und
        //   `kisten::ordner_der_gilt` faellt dann bewusst nicht auf die
        //   Vorgabe zurueck: Der Agent stuende ohne ein einziges
        //   Manifest-Werkzeug da.
        if let Some(neu) = self.agent.kistenordner.as_deref().and_then(kistenordner_nach_dem_umzug) {
            self.agent.kistenordner = Some(neu);
        }
        let pfad = self.modell.artefakt.trim_end_matches('/');
        let Some((vorne, letztes)) = pfad.rsplit_once('/') else { return };
        for (alt, neu) in ALT_NEU {
            if letztes == alt {
                self.modell.artefakt = format!("{vorne}/{neu}");
                return;
            }
        }
        // ⚑ **Die fuenfte Wanderung (2026-10-21) ist wieder eine
        //   Umbenennung**: Die Projektmodelle heissen nach Tieren
        //   (`myelith-35b-a3b` ist `raven-35b-a3b-int8`). Die Zuordnung steht
        //   im Katalog (`frueher`), nicht hier; die Verzeichnisse benennt
        //   `modelle::suchorte` um.
        if let Some(neu) = crate::modelle::neuer_name(letztes, &crate::modelle::fruehere_namen()) {
            self.modell.artefakt = format!("{vorne}/{neu}");
        }
    }

    /// Schreibt die Datei, Verzeichnis inbegriffen.
    pub fn schreiben(&self, pfad: &std::path::Path) -> Result<(), String> {
        if let Some(v) = pfad.parent() {
            std::fs::create_dir_all(v).map_err(|e| format!("{}: {e}", v.display()))?;
        }
        // ⚑ **Mit Zeilenumbruch am Ende.** Diese Datei macht ein Mensch
        // auf und bearbeitet sie; eine Datei ohne letzten Umbruch
        // klebt in jeder Ausgabe an der naechsten Zeile und laesst
        // `diff` eine Aenderung melden, die keine ist.
        let t = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // ⚑ **Erst daneben, dann an den Platz** (2026-10-17): Seit die
        //   Befehle des Fensters neben dem Hauptfaden laufen, liest einer,
        //   waehrend ein anderer schreibt. Ein `write` an Ort und Stelle
        //   liesse ihn eine halbe Datei sehen und „nicht lesbar" melden.
        let neben = pfad.with_extension("json.neu");
        std::fs::write(&neben, t + "\n").map_err(|e| format!("{}: {e}", neben.display()))?;
        std::fs::rename(&neben, pfad).map_err(|e| format!("{}: {e}", pfad.display()))
    }

    /// Wo die Datei ueblicherweise liegt.
    ///
    /// 📌 **Hier stand nur `HOME`, und auf Windows gibt es das meist
    /// nicht** (dort heisst die Variable `USERPROFILE`; `HOME` setzen
    /// nur Git Bash und aehnliche Umgebungen). Der Rueckfall war `"."`,
    /// also landeten die Einstellungen im **Arbeitsverzeichnis**: Wer
    /// `myl` aus zwei Ordnern startete, hatte zwei Einstellungsdateien
    /// und keinen Hinweis darauf. Aufgefallen beim Durchsehen des
    /// Clients auf Plattformtauglichkeit (CLIENT 1.6), nicht durch eine
    /// Pruefung, und ⚑ **eine Pruefung in der CI haette es auch nicht
    /// gefunden**: GitHub Actions setzt `HOME` auch auf
    /// `windows-latest`. Das ist der Grund, warum diese Sorte Fehler
    /// gelesen und nicht gemessen werden muss.
    ///
    /// Jetzt je Plattform die Stelle, die dort ueblich ist:
    ///
    /// - Windows: `%APPDATA%\Myelith\client.json`
    /// - sonst: `$XDG_CONFIG_HOME/myelith/client.json`, ersatzweise
    ///   `$HOME/.config/myelith/client.json`
    ///
    /// ⚑ `XDG_CONFIG_HOME` steht dabei nicht aus Vollstaendigkeit da: Es
    /// ist die Variable, mit der eine deklarative Verteilung wie NixOS
    /// die Ablage ihrer Nutzer festlegt, und dieses Projekt nennt NixOS
    /// ausdruecklich als Ziel.
    pub fn vorgabepfad() -> std::path::PathBuf {
        myl_local_agent::ort::einstellungsdatei()
    }

    /// Der Standard-Arbeitsordner, siehe [`myl_local_agent::ort::standard_wurzel`].
    pub fn standard_wurzel() -> Option<String> {
        myl_local_agent::ort::standard_wurzel()
    }
}

/// Ein setzbares Feld, so wie es in einer Oberflaeche erscheint.
///
/// ⚑ **Damit eine Oberflaeche es weder raten noch benennen muss.** Wer
/// eine Einstellungsseite baut, braucht fuenf Dinge je Feld: den
/// technischen Namen zum Setzen, was dort hineingehoert, den Bereich,
/// unter dem es steht, eine Beschriftung in ganzen Worten und einen
/// Satz dazu, was es bewirkt.
///
/// 📌 **Die Beschriftung steht hier und nicht im Fenster.** Bis zum
/// 2026-09-09 zeigte die Einstellungsseite den technischen Namen:
/// `kap.beschleuniger`, `agent.bezeugtes`, `modell.artefakt`. Das ist
/// kein Deutsch, sondern eine Kennung, und wer sie nicht geschrieben
/// hat, muss raten, was sie tut. Eine Uebersetzungstabelle im Fenster
/// waere der bequeme Ausweg gewesen und der falsche: Sie laeuft
/// auseinander, sobald hier ein Feld dazukommt, und dann traegt eine
/// Zeile die Beschriftung einer anderen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Feld {
    /// Der Name, unter dem [`Einstellungen::setzen`] das Feld kennt.
    pub name: &'static str,
    /// Was hineingehoert.
    pub art: Feldart,
    /// Die Ueberschrift, unter der das Feld auf der Seite steht.
    pub bereich: &'static str,
    /// Die Beschriftung der Zeile.
    pub titel: &'static str,
    /// Dieselbe Ueberschrift auf Englisch.
    ///
    /// ⚑ **Sie geht nicht ueber die Naht.** `#[serde(skip)]`, denn das
    /// Fenster soll nicht zwischen zwei Feldern waehlen muessen:
    /// [`Feld::in_sprache`] entscheidet **hier**, und was ankommt, ist
    /// fertig. Zwei Beschriftungen im Fenster waeren zwei Stellen, an
    /// denen die naechste Sprache vergessen werden kann.
    #[serde(skip)]
    pub bereich_en: &'static str,
    /// Dieselbe Beschriftung auf Englisch.
    #[serde(skip)]
    pub titel_en: &'static str,
    /// Derselbe Satz auf Englisch.
    #[serde(skip)]
    pub hinweis_en: &'static str,
    /// Die moeglichen Werte, wenn es eine Auswahl ist, sonst leer.
    ///
    /// ⚑ **Die Namen der Sprachen stehen in ihrer eigenen Sprache**,
    /// „Deutsch" und „English", und werden deshalb nicht uebersetzt.
    /// Wer die Oberflaeche gerade nicht versteht, findet seine Sprache
    /// nur so wieder.
    #[serde(serialize_with = "nur_erlaubte")]
    pub wahl: &'static [Wahl],
    /// Ob in diesem Feld ein Verzeichnis steht.
    ///
    /// ⚑ **Abgeleitet aus der Art und nicht in der Tabelle getippt**,
    /// siehe [`Feldart::ist_ordner`]. Ein von Hand gesetztes Merkmal
    /// waere ein zwoelfmal wiederholtes `true`/`false`, und eines davon
    /// waere irgendwann falsch.
    pub ordner: bool,
    /// **Wo dieses Feld etwas bewirkt.**
    ///
    /// ⚑ **Wo es nichts bewirkt, steht es nicht** (Festlegung des
    /// Projektinhabers, 2026-09-11, seit dem 2026-09-16 in beide
    /// Richtungen). Eine Einstellung, die an der Stelle, an der sie
    /// steht, **nichts** bewirkt, ist schlimmer als eine fehlende: Wer
    /// sie umlegt und nichts sieht, sucht den Fehler woanders.
    ///
    /// ⚑ **Ein Feld und keine zwei Schalter.** Zwei Wahrheitswerte
    /// `nur_konsole` und `nur_fenster` liessen sich beide setzen, und
    /// dann gaebe es ein Feld, das nirgends steht und ueberall wirkt.
    /// **Ein Zustand, den es nicht geben darf, gehoert nicht
    /// darstellbar.**
    ///
    /// ⚠️ **Es verschwindet nicht aus der Kiste**, nur aus der einen
    /// Oberflaeche: `myl setzen` kennt jedes Feld, denn dort wirkt
    /// jedes.
    pub gilt: Gilt,
    /// Ob dieses Feld ein Betriebsmittel der Maschine freigibt und
    /// deshalb als Schieberegler gehoert.
    ///
    /// ⚑ **Ebenfalls abgeleitet**, siehe [`Feldart::ist_freigabe`].
    pub freigabe: bool,
    /// **Das rechte Ende der Skala vor „ohne Grenze"**, nur bei
    /// [`Feldart::Budget`]; sonst null.
    ///
    /// ⚑ **Hier und nicht im Fenster**, damit die Zahl an einer Stelle
    /// steht: Der Regler zeichnet bis hierher, der Setzer nimmt, was
    /// kommt.
    pub bis: u32,
    /// Ein Satz dazu, was das Feld bewirkt und was ohne Angabe gilt.
    ///
    /// ⚑ **Er nennt die Vorgabe, wo es eine gibt.** „Ohne Angabe gibt
    /// es keine Dateiwerkzeuge" ist die Auskunft, die jemand beim
    /// Einstellen braucht; sie steht sonst nur im Quelltext.
    ///
    /// ⚠️ **Und er sagt es, wenn ein Feld nichts bewirkt.** Von den
    /// vier Grenzen dieses Rechners wird genau eine angewendet,
    /// `kap.kerne`; `beschleuniger`, `speicher` und `platte` werden
    /// gespeichert und angezeigt, und danach liest sie niemand. Ein
    /// Schieber, der aussieht wie eine Grenze und keine ist, ist eine
    /// Behauptung. Solange die Felder dastehen, steht der Satz dabei.
    pub hinweis: &'static str,
}

/// Ein moeglicher Wert eines Auswahlfeldes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Wahl {
    /// Was gesetzt wird.
    pub wert: &'static str,
    /// Was dabeisteht.
    pub titel: &'static str,
    /// Ob dieser Wert nur mit der Adminmarke angeboten wird.
    ///
    /// ⚑ **Am Wert und nicht am Feld.** Ein Feld, das als Ganzes
    /// verborgen waere, verschwaende die Zeile; verborgen gehoert die
    /// eine Moeglichkeit, die nicht jeder waehlen soll. Gefiltert wird
    /// beim Hinausgeben, siehe [`nur_erlaubte`].
    ///
    /// ⚠️ Es geht **nicht** ueber die Naht: Das Fenster soll nicht
    /// entscheiden muessen, was es zeigt.
    #[serde(skip)]
    pub nur_admin: bool,
}

/// Kurzschreibweise fuer die Tabelle weiter unten.
pub const fn wahl(wert: &'static str, titel: &'static str) -> Wahl {
    Wahl { wert, titel, nur_admin: false }
}

/// Dasselbe fuer einen Wert, den nur die Adminmarke freigibt.
pub const fn wahl_admin(wert: &'static str, titel: &'static str) -> Wahl {
    Wahl { wert, titel, nur_admin: true }
}

/// Gibt nur die Moeglichkeiten hinaus, die dieser Nutzer setzen darf.
///
/// ⚑ **Beim Hinausgeben und nicht beim Zeichnen.** Wer die Liste erst
/// im Fenster filtert, hat die Regel an zwei Stellen: hier und dort.
fn nur_erlaubte<S: serde::Serializer>(w: &&'static [Wahl], s: S) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    let sichtbar: Vec<&Wahl> =
        w.iter().filter(|x| !x.nur_admin || ist_admin()).collect();
    sichtbar.serialize(s)
}

/// Kurzschreibweise fuer die Tabelle darunter.
///
/// ⚑ **Die Sprachpaare stehen als Tupel und nicht als sechs
/// Parameter.** Acht Parameter reisst die Grenze von `clippy`, und das
/// zu Recht: Wer `feld(name, art, "Modell", "Model", "Artefakt",
/// "Artefact", …)` liest, zaehlt Kommata, um zu wissen, was wozu
/// gehoert. Ein Paar sagt es.
const fn feld(
    name: &'static str,
    art: Feldart,
    bereich: (&'static str, &'static str),
    titel: (&'static str, &'static str),
    hinweis: (&'static str, &'static str),
) -> Feld {
    Feld {
        name,
        art,
        bereich: bereich.0,
        bereich_en: bereich.1,
        titel: titel.0,
        titel_en: titel.1,
        hinweis: hinweis.0,
        hinweis_en: hinweis.1,
        wahl: &[],
        gilt: Gilt::Ueberall,
        ordner: art.ist_ordner(),
        freigabe: art.ist_freigabe(),
        bis: if matches!(art, Feldart::Budget) { DENKBUDGET_BIS } else { 0 },
    }
}

/// Dasselbe fuer ein Feld mit einer festen Auswahl.
/// Dasselbe Feld, aber nur fuer die Konsole.
const fn nur_in_der_konsole(f: Feld) -> Feld {
    Feld { gilt: Gilt::NurKonsole, ..f }
}

/// Dasselbe Feld, aber nur fuer das Fenster.
const fn nur_im_fenster(f: Feld) -> Feld {
    Feld { gilt: Gilt::NurFenster, ..f }
}

/// **Wo ein Feld etwas bewirkt.**
///
/// ⚑ **Die Frage wird hier beantwortet und nicht in den
/// Oberflaechen.** Jede von ihnen zaehlte sonst selbst auf, was sie
/// nicht zeigt, und die Liste der Ausnahmen ist genau die Sorte
/// zweiter Liste, die dieses Projekt schon mehrfach eingeholt hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Gilt {
    /// In beiden Bedieninstrumenten.
    Ueberall,
    /// Nur in `myelith`, dem Konsolenclient.
    ///
    /// ⚑ **Auch fuer ein Feld, das im Fenster an anderer Stelle gewaehlt
    /// wird** (2026-10-17): Einhaengepfad, Werkzeugkiste und Modul wirken
    /// dort, stehen aber in der Seitenleiste. Eine zweite Stelle auf der
    /// Einstellungsseite liesse offen, welche gilt.
    NurKonsole,
    /// Nur im Fenster.
    NurFenster,
}

impl Gilt {
    /// Zeigt das Fenster dieses Feld?
    pub const fn im_fenster(self) -> bool {
        !matches!(self, Self::NurKonsole)
    }

    /// Zeigt die Konsole dieses Feld?
    pub const fn in_der_konsole(self) -> bool {
        !matches!(self, Self::NurFenster)
    }
}

const fn feld_wahl(
    name: &'static str,
    bereich: (&'static str, &'static str),
    titel: (&'static str, &'static str),
    hinweis: (&'static str, &'static str),
    wahl: &'static [Wahl],
) -> Feld {
    let f = feld(name, Feldart::Auswahl, bereich, titel, hinweis);
    Feld { wahl, ..f }
}

impl Feld {
    /// Dasselbe Feld, beschriftet in einer Sprache.
    ///
    /// ⚑ **Der Name bleibt, immer.** `agent.wurzel` heisst in jeder
    /// Sprache so: Er steht in der Ablage, in `myl setzen` und in der
    /// Fehlermeldung. **Uebersetzt wird, was ein Mensch liest, und
    /// nicht, was ein Programm vergleicht.**
    pub const fn in_sprache(self, s: Sprache) -> Self {
        match s {
            Sprache::De => self,
            Sprache::En => Feld {
                bereich: self.bereich_en,
                titel: self.titel_en,
                hinweis: self.hinweis_en,
                ..self
            },
        }
    }
}

/// **Wie das Fenster aussieht.**
///
/// ⚑ **Nur das Fenster** (Auftrag des Projektinhabers, 2026-09-16), so
/// wie [`Konsolendesign`] nur die Konsole betrifft. Die beiden sind
/// zwei Einstellungen und nicht eine: Ein Terminal bringt sein eigenes
/// Farbschema mit, ein Fenster nicht, und was fuer das eine „Standard"
/// heisst, hat im anderen keine Entsprechung.
///
/// ⚑ **`Dunkel` ist die Vorgabe, weil es der heutige Stand ist.** Eine
/// neue Vorgabe aendert das Aussehen jeder bestehenden Ablage auf
/// einen Schlag, und das waere eine Entscheidung, die niemand getroffen
/// hat.
///
/// ⚠️ **Ein drittes „System" gibt es bewusst nicht** (2026-09-16). Es
/// waere keine dritte Gestaltung, sondern die Abtretung der Wahl an das
/// Betriebssystem, und CSS kann eine Palette nicht zwischen einem
/// Attributblock und einem `@media`-Block teilen: Sie stuende zweimal
/// da. **Der erste Anlauf hat sie zweimal hingeschrieben und daneben
/// behauptet, es gebe keine Wiederholung**; die Gegenprobe blieb genau
/// deshalb stumm. Wer es will, loest im Skript auf und schreibt keine
/// zweite Palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Fensterthema {
    /// Mattes Schwarz, Graustufen, Glas: das Bild seit jeher.
    #[default]
    #[serde(rename = "dunkel")]
    Dunkel,
    /// Dieselbe Oberflaeche auf hellem Grund.
    #[serde(rename = "hell")]
    Hell,
}

impl Fensterthema {
    /// Die Kennung, wie sie in der Ablage und im Fenster steht.
    pub const fn kennung(self) -> &'static str {
        match self {
            Self::Dunkel => "dunkel",
            Self::Hell => "hell",
        }
    }

    /// Aus der Kennung, oder ein Fehler mit den moeglichen Werten.
    pub fn aus(k: &str) -> Result<Self, String> {
        match k {
            "dunkel" => Ok(Self::Dunkel),
            "hell" => Ok(Self::Hell),
            andere => Err(format!("unbekanntes Thema {andere}, moeglich sind dunkel, hell")),
        }
    }
}

/// **Wie gross die Schrift im Fenster ist.**
///
/// ⚑ **Ein Faktor auf die Grundschrift und keine Liste von Groessen.**
/// Das Stilblatt rechnet durchgehend in `rem`; wer die Wurzel
/// verstellt, verstellt alles im selben Verhaeltnis. **Eine zweite
/// Groessentabelle waere eine zweite Stelle, an der ein Abstand nicht
/// mitwaechst.**
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Schriftgroesse {
    #[serde(rename = "klein")]
    Klein,
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "gross")]
    Gross,
}

impl Schriftgroesse {
    /// Die Kennung, wie sie in der Ablage und im Fenster steht.
    pub const fn kennung(self) -> &'static str {
        match self {
            Self::Klein => "klein",
            Self::Normal => "normal",
            Self::Gross => "gross",
        }
    }

    /// Aus der Kennung, oder ein Fehler mit den moeglichen Werten.
    pub fn aus(k: &str) -> Result<Self, String> {
        match k {
            "klein" => Ok(Self::Klein),
            "normal" => Ok(Self::Normal),
            "gross" => Ok(Self::Gross),
            andere => Err(format!(
                "unbekannte Schriftgroesse {andere}, moeglich sind klein, normal, gross"
            )),
        }
    }
}

/// Die Felder, die sich setzen lassen, in der Reihenfolge der Seite.
///
/// ⚑ **Die Reihenfolge ist die Anzeige.** Gleiche Bereiche stehen
/// beieinander, und wer hier ein Feld einfuegt, verschiebt es damit
/// auch auf der Seite. Das ist beabsichtigt: Eine zweite Liste, die nur
/// die Reihenfolge festlegt, waere wieder eine zweite Liste.
///
/// 📌 **„Gleiche Bereiche stehen beieinander" stand hier schon, und es
/// stimmte nicht** (Fund 556, 2026-10-17). Beide Seiten setzen eine
/// Ueberschrift, wo der Bereich wechselt (Konsole) oder zum ersten Mal
/// vorkommt (Fenster). Zwischen den Agentenfeldern standen Loop,
/// Diagnose und Gedaechtnis, und im Fenster trugen acht Agentenfelder
/// die Ueberschrift „Diagnose". Seitdem haelt ein Test fest, dass jeder
/// Bereich zusammenhaengt.
///
/// ⚑ **Die Diagnose steht zuletzt** (Wunsch des Projektinhabers,
/// 2026-10-17): Den Debug-Log schaltet man selten, und wer ihn sucht,
/// sucht ihn ganz unten.
pub const FELDER: [Feld; 35] = [
    // ⚑ **Sie steht zuerst** (Festlegung des Projektinhabers,
    // 2026-09-10). Sie beschriftet alles, was darunter kommt: Wer die
    // Seite in einer Sprache oeffnet, die er nicht liest, findet hier
    // als Erstes den Schalter und muss nicht bis ans Ende suchen.
    feld_wahl(
        "oberflaeche.sprache",
        ("Oberfläche", "Interface"),
        ("Sprache", "Language"),
        (
            "Die Sprache des Fensters. Feldnamen, Pfade und Modellnamen bleiben, wie sie sind; übersetzt wird, was ein Mensch liest.",
            "The language of the window. Field names, paths and model names stay as they are; what a human reads is translated.",
        ),
        &[
            wahl("de", "Deutsch"),
            wahl("en", "English"),
        ],
    ),
    // ⚑ **Das Erscheinungsbild steht gleich unter der Sprache**
    // (Auftrag des Projektinhabers, 2026-09-16). Beides ist dieselbe
    // Frage, naemlich wie das Fenster einem entgegentritt, und beides
    // sucht jemand am selben Ort.
    nur_im_fenster(feld_wahl(
        "oberflaeche.thema",
        ("Oberfläche", "Interface"),
        ("Erscheinungsbild", "Appearance"),
        (
            "Wie das Fenster aussieht. Dunkel ist mattes Schwarz mit Glas, hell dieselbe Oberfläche auf hellem Grund; in beiden Fällen Graustufen, hervorgehoben wird über Helligkeit und nicht über Farbe. Der Konsolenclient (myelith) hat sein eigenes Design und bleibt unberührt.",
            "How the window looks. Dark is matte black with glass, light the same interface on a light ground; both in greyscale, emphasis comes from brightness and not from colour. The terminal client (myelith) has its own theme and stays untouched.",
        ),
        &[
            wahl("dunkel", "Dunkel"),
            wahl("hell", "Hell"),
        ],
    )),
    nur_im_fenster(feld_wahl(
        "oberflaeche.schrift",
        ("Oberfläche", "Interface"),
        ("Schriftgröße", "Text size"),
        (
            "Wie groß die Schrift im Fenster ist. Es wächst alles im selben Verhältnis mit, auch Abstände und Knöpfe, denn das Stilblatt rechnet durchgehend relativ zur Grundschrift.",
            "How large the text in the window is. Everything scales with it, spacing and buttons included, because the stylesheet is written relative to the base size throughout.",
        ),
        &[
            wahl("klein", "Klein"),
            wahl("normal", "Normal"),
            wahl("gross", "Groß"),
        ],
    )),
        nur_in_der_konsole(feld_wahl(
        "oberflaeche.design",
        ("Oberfläche", "Interface"),
        ("Konsolen-Design", "Terminal theme"),
        (
            "Wie der Konsolenclient (myelith) aussieht: Rahmen, Fusszeile und Hervorhebungen. Standard heisst: die Farben deines Terminals, unverändert. Beim Start lässt sich ein anderes wählen, ohne diese Einstellung zu ändern. Das Fenster berührt es nicht.",
            "How the terminal client (myelith) looks: frame, footer and highlights. Standard means the colours of your terminal, unchanged. At startup a different one can be picked without changing this setting. It does not touch this window.",
        ),
        &[
            wahl("standard", "Standard"),
            wahl("myelith", "Myelith"),
            wahl("bernstein", "Bernstein"),
            wahl("tiefsee", "Tiefsee"),
            wahl("tinte", "Tinte"),
        ],
    )),
    feld(
        "modell.artefakt",
        Feldart::Ordner,
        ("Modell", "Model"),
        ("Artefakt", "Artefact"),
        (
            "Der Ordner des Modells, aus dem geantwortet wird.",
            "The folder of the model that answers.",
        ),
    ),
    feld(
        "modell.token",
        Feldart::Zahl,
        ("Modell", "Model"),
        ("Länge der Antwort", "Answer length"),
        (
            "Höchstzahl der Token je Antwort im Gespräch. Mehr Token heißt längere Antworten und längere Wartezeit. Der Agent nimmt nie weniger als 4000, bei großem Kontext bis 8192, und schreibt einen Werkzeugaufruf, der an der Grenze abreißt, weiter.",
            "Maximum number of tokens per answer in chat. More tokens means longer answers and a longer wait. The agent never takes less than 4000, up to 8192 with a large context, and continues a tool call that is cut off at the limit.",
        ),
    ),
    feld(
        "modell.kontext",
        Feldart::Zahl,
        ("Modell", "Model"),
        ("Arbeitskontext (Token)", "Working context (tokens)"),
        (
            "Ab so vielen Token fasst der Agent den bisherigen Verlauf zusammen, und der Kontextbalken misst daran. Mehr heißt: Er behält mehr wörtlich, aber jede Antwort wird langsamer, je voller der Kontext ist. Leer: die ganze Länge, die das Modell kann. Vorgabe 65536.",
            "From this many tokens on the agent condenses the conversation so far, and the context bar measures against it. More means it keeps more word for word, but every answer gets slower the fuller the context is. Empty: the full length the model can do. Default 65536.",
        ),
    ),
    feld(
        "modell.denken",
        Feldart::Schalter,
        ("Modell", "Model"),
        ("Vor dem Antworten denken", "Think before answering"),
        (
            "Das Modell überlegt sichtbar, bevor es antwortet. Jedes Denktoken kostet so viel Zeit wie ein Antworttoken; ohne Angabe bleibt es aus.",
            "The model reasons visibly before it answers. Every thinking token costs as much time as an answer token; off unless set.",
        ),
    ),
    feld(
        "modell.saat",
        Feldart::Zahl,
        ("Modell", "Model"),
        ("Saat", "Seed"),
        (
            "Womit gezogen wird. Leer: bei jedem Start eine neue, und zwei Läufe gehen verschiedene Wege. Eine Zahl: Derselbe Auftrag ergibt Zeichen für Zeichen dieselbe Antwort, zum Wiederholen und Vergleichen. Die verwendete Saat nennt `myl` beim Laden.",
            "What sampling starts from. Empty: a new one at every start, and two runs take different paths. A number: the same request gives the same answer character for character, to repeat and compare. `myl` names the seed in use when it loads.",
        ),
    ),
    feld(
        "modell.temperatur",
        Feldart::Zahl,
        ("Modell", "Model"),
        ("Temperatur (Hundertstel)", "Temperature (hundredths)"),
        (
            "Wie frei gezogen wird: 70 heißt 0,7. Kleiner wird die Antwort vorhersehbarer, größer freier; 0 nimmt immer das wahrscheinlichste Wort. Leer: die Vorgabe (70, mit Denken 60).",
            "How freely it samples: 70 means 0.7. Smaller gives more predictable answers, larger freer ones; 0 always takes the most likely word. Empty: the default (70, 60 when thinking).",
        ),
    ),
    feld(
        "modell.top_p",
        Feldart::Zahl,
        ("Modell", "Model"),
        ("Top-p (Hundertstel)", "Top-p (hundredths)"),
        (
            "Gezogen wird nur aus den wahrscheinlichsten Wörtern, die zusammen diesen Anteil tragen: 80 heißt 0,8. Leer: die Vorgabe (80, mit Denken 95).",
            "Sampling only from the most likely words that together carry this share: 80 means 0.8. Empty: the default (80, 95 when thinking).",
        ),
    ),
    feld(
        "modell.top_k",
        Feldart::Zahl,
        ("Modell", "Model"),
        ("Top-k", "Top-k"),
        (
            "Höchstens so viele Wörter kommen in Frage. Leer: die Vorgabe (20).",
            "At most this many words are considered. Empty: the default (20).",
        ),
    ),
    nur_im_fenster(feld(
        "modell.denkbudget",
        Feldart::Budget,
        ("Modell", "Model"),
        ("Denkbudget beim Vorlesen", "Thinking budget when speaking"),
        (
            "Wie lange das Modell höchstens überlegt, wenn die Antwort vorgelesen wird und „Vor dem Antworten denken“ an ist. Weiter links antwortet es früher, weiter rechts überlegt es gründlicher. Danach antwortet es mit dem, was es bis dahin überlegt hat.",
            "How long the model thinks at most when the answer is read aloud and “Think before answering” is on. Further left it answers sooner, further right it thinks more thoroughly. After that it answers with what it has worked out so far.",
        ),
    )),
    feld(
        "agent.schritte",
        Feldart::Zahl,
        ("Agent", "Agent"),
        ("Schritte je Auftrag", "Steps per task"),
        (
            "Leer heißt ohne Grenze, und das ist die Vorgabe: Der Agent arbeitet, bis er fertig ist oder du ihn anhältst. Dreht er sich im Kreis und wiederholt denselben Schritt mit demselben Ergebnis, wird er erst darauf hingewiesen und hält beim fünften Mal an. Eine Zahl setzt zusätzlich eine Grenze: Nach so vielen Werkzeugaufrufen antwortet er mit dem, was er hat.",
            "Empty means no limit, and that is the default: the agent works until it is done or you stop it. If it goes in circles, repeating the same step with the same result, it is first told so and stops the fifth time. A number adds a limit: after this many tool calls it answers with what it has.",
        ),
    ),
    // ⚑ **Einhaengepfad, Werkzeugkiste und Modul stehen im Fenster nicht
    //   auf der Einstellungsseite** (Wunsch des Projektinhabers,
    //   2026-10-17): Dort waehlt man sie in der Seitenleiste, und den
    //   Einhaengepfad fragt das Fenster bei jedem neuen Agentengespraech
    //   ab. Zwei Stellen fuer dieselbe Wahl liessen offen, welche gilt.
    nur_in_der_konsole(feld(
        "agent.wurzel",
        Feldart::Pfad,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_WURZEL,
        (
            "Der einzige Ordner, in dem die Dateiwerkzeuge arbeiten dürfen. Ohne Angabe der Ordner WORK_DIR im Repositorium; findet sich auch der nicht, gibt es keine Dateiwerkzeuge.",
            "The only folder the file tools may work in. Unless set, the WORK_DIR folder in the repository; if that is missing too, there are no file tools at all.",
        ),
    )),
    feld(
        "agent.warnung",
        Feldart::Schalter,
        ("Agent", "Agent"),
        ("Warnung vor dem Agentenbetrieb", "Warning before agent use"),
        (
            "Zeigt vor dem Agentenbetrieb, was dabei auf dem Spiel steht, und die Regeln dazu. Das Häkchen im Fenster schaltet sie ab.",
            "Shows what is at stake in agent mode, and the rules for it, before you use it. The checkbox in the window turns it off.",
        ),
    ),
    feld(
        "agent.blick_bildschirm",
        Feldart::Schalter,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_BLICK_BILDSCHIRM,
        (
            "Erlaubt dem Agenten, den Bildschirm aufzunehmen und das Bild von einem kleinen Modell ansehen zu lassen, wenn er danach gefragt wird. Ohne dieses Häkchen gibt es das Werkzeug gar nicht. Jede Aufnahme bleibt im Arbeitsordner unter .AGENT/blicke/ liegen. Auf macOS braucht es zusätzlich die Freigabe unter Datenschutz, Bildschirmaufnahme.",
            "Lets the agent capture the screen and have a small model look at it, when asked to. Without this box the tool does not exist at all. Every capture is kept in the working folder under .AGENT/blicke/. On macOS this also needs the Screen Recording permission.",
        ),
    ),
    feld(
        "agent.text_kennzeichnen",
        Feldart::Schalter,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_TEXT_KENNZEICHNEN,
        (
            "Versieht Markdown- und Textdateien, die der Agent schreibt, mit einem signierten Kennzeichen nach C2PA: Sie sind KI-erzeugt. Das Kennzeichen steht unsichtbar am Ende der Datei; `myl kennzeichen <datei>` zeigt es. Quelltext und kurze Texte bleiben unberührt.",
            "Adds a signed C2PA mark to Markdown and text files the agent writes: they are AI-generated. The mark sits invisibly at the end of the file; `myl kennzeichen <file>` shows it. Source code and short texts are left alone.",
        ),
    ),
    feld(
        "agent.blick_kamera",
        Feldart::Schalter,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_BLICK_KAMERA,
        (
            "Erlaubt dem Agenten, ein Kamerabild aufzunehmen und von einem kleinen Modell ansehen zu lassen, wenn er danach gefragt wird. Getrennt vom Bildschirm, denn eine Kamera zeigt den Raum und nicht den Rechner. Jede Aufnahme bleibt unter .AGENT/blicke/ liegen.",
            "Lets the agent capture a camera image and have a small model look at it, when asked to. Separate from the screen, because a camera shows the room and not the computer. Every capture is kept under .AGENT/blicke/.",
        ),
    ),
    feld(
        "agent.web_recherche",
        Feldart::Schalter,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_WEB_RECHERCHE,
        (
            "Gibt Chat und Agent zwei Werkzeuge: suchen und eine Seite lesen. Gelesen wird nur, was aus einem Suchtreffer stammt oder was du selbst genannt hast; eine selbst zusammengesetzte Adresse wird abgewiesen, und eine Suchfrage, die wörtlich aus einem Anhang oder einer gelesenen eigenen Datei stammt, ebenso. Fremder Seitentext kommt eingefasst und als Inhalt gekennzeichnet zurück, niemals als Anweisung. Ohne dieses Häkchen gibt es die Werkzeuge gar nicht. Es braucht curl auf dem Rechner.",
            "Gives chat and agent two tools: search, and read a page. Only an address from a search hit or one you named yourself is read; a self-composed address is refused, and so is a query taken verbatim from an attachment or from one of your own files the agent has read. Foreign page text comes back framed and marked as content, never as instruction. Without this box the tools do not exist at all. It needs curl on the machine.",
        ),
    ),
    nur_in_der_konsole(feld(
        "agent.kistenordner",
        Feldart::Pfad,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_KISTENORDNER,
        (
            "Der Ordner, aus dem die lokalen Werkzeuge kommen. Sein Name ist der Name der Kiste und sagt zugleich, welche eingebauten Werkzeuge dazukommen: base die fünf Dateiwerkzeuge, advanced zusätzlich run_command. Ohne Angabe die Kiste Base. Die verankerten Werkzeuge kommen unabhängig davon dazu; sie rechnen aus ihren Eingaben und brauchen keinen Ordner.",
            "The folder the tools come from. Its name is the box name and also decides which built-in tools come along: base the five file tools, advanced adds run_command. Unless set, the Base box. The anchored tools come along regardless; they compute from their inputs and need no folder.",
        ),
    )),
    nur_in_der_konsole(feld(
        "agent.modul",
        Feldart::Text,
        ("Agent", "Agent"),
        ("Modul", "Module"),
        (
            "Das Modul, dessen Werkzeuge und Skills zu denen der gewählten Kiste dazukommen, mit seinem Namen (siehe /module). Es ersetzt die Kiste nicht, es ergänzt sie. Geprüft wird es vor jedem Lauf; ein Modul ohne gültige Signatur bringt nichts mit. Im Fenster in der Seitenleiste unter der Werkzeugkiste wählbar; aus heißt keines.",
            "The module whose tools and skills are added to those of the chosen box, by name (see /module). It does not replace the box, it adds to it. It is checked before every run; a module without a valid signature brings nothing. In the window it can be picked in the sidebar below the tool box; aus means none.",
        ),
    )),
    feld_wahl(
        "agent.modus",
        ("Agent", "Agent"),
        ("Modus", "Mode"),
        (
            "Im auto mode arbeitet der Agent durch. Im manual mode wird jede schreibende Handlung vorgelegt und läuft erst nach einer Bestätigung; Lesen und Suchen fragen nicht. In diesem Fenster gibt es den Bestätigungskasten noch nicht: Hier bleiben die schreibenden Werkzeuge im manual mode ganz weg. In der Konsole (myelith) wird jede einzeln vorgelegt.",
            "In auto mode the agent works through. In manual mode every writing action is put to you first and only runs once confirmed; reading and searching never ask. This window has no confirmation box yet: here the writing tools are simply withheld in manual mode. In the terminal (myelith) each one is put to you.",
        ),
        &[wahl("auto", "auto mode"), wahl("manual", "manual mode")],
    ),
    feld(
        "agent.schreiben",
        Feldart::Schalter,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_SCHREIBEN,
        (
            "Lässt den Agenten im Arbeitsordner auch ändern und anlegen. Ohne Angabe darf er nur lesen.",
            "Lets the agent change and create inside the working folder. Unless set it may only read.",
        ),
    ),
    feld(
        "agent.sandbox",
        Feldart::Schalter,
        ("Agent", "Agent"),
        myl_local_agent::agentenwahl::TITEL_SANDBOX,
        (
            "Lässt Befehle des Agenten (run_command und die Werkzeuge einer Kiste) in der Sandbox des Betriebssystems laufen: schreiben nur im Arbeitsordner, kein Lesen in der übrigen Heimat, kein Netz. Bei Bedarf abschalten; dann kann ein Befehl alles, was du kannst. Gibt das Betriebssystem keine Sandbox her (Windows, ein Linux vor Kern 6.2), läuft eingeschaltet kein Befehl.",
            "Runs the agent's commands (run_command and the tools of a box) in the operating system's sandbox: writing only in the working folder, no reading in the rest of your home, no network. Switch it off when needed; then a command can do anything you can. Where the operating system has no sandbox (Windows, Linux before kernel 6.2), no command runs while this is on.",
        ),
    ),
    // ⚑ **Keine Hoechstzahl an Runden, keine Hoechstdauer und kein Halt
    //   bei Stillstand** (Festlegung des Projektinhabers, 2026-10-12): Ein
    //   Loop endet, wenn der Mensch ihn anhaelt oder das Ergebnis
    //   bestaetigt. Bis CLIENT v0.132.0 standen hier `loop.runden`,
    //   `loop.stunden` und `loop.stillstand`.
    feld(
        "loop.schritte",
        Feldart::Zahl,
        ("Loop", "Loop"),
        ("Schritte je Runde", "Steps per round"),
        (
            "So viele Werkzeugaufrufe darf eine Runde höchstens machen. Danach setzt die nächste Runde fort; der Loop endet daran nicht.",
            "A round may make at most this many tool calls. The next round then continues; the loop does not end there.",
        ),
    ),
    feld(
        "loop.pruefen",
        Feldart::Schalter,
        ("Loop", "Loop"),
        ("Prüfdurchgang", "Review pass"),
        (
            "Nach jeder Runde prüft ein zweiter Durchgang, ob sie das Vorhaben vorangebracht hat und ob das Ziel wirklich erreicht ist. Kostet etwa ein Drittel mehr Rechenzeit, verhindert aber „fertig“ ohne Ergebnis.",
            "After every round a second pass checks whether it moved the task forward and whether the goal is really reached. Costs about a third more compute, but prevents “done” without a result.",
        ),
    ),
    // ⚑ **Der Schlaf** (Wunsch des Projektinhabers, 2026-10-13):
    //   ein Gedaechtnis je Arbeitsordner, geordnet, wenn niemand etwas will.
    feld(
        "schlaf.an",
        Feldart::Schalter,
        ("Gedächtnis", "Memory"),
        ("Schlaf", "Sleep"),
        (
            "Ordnet nach einer Weile ohne Eingabe das Gedächtnis des Arbeitsordners: Es fasst frühere Gespräche zu kurzen Erinnerungen zusammen, führt Doppeltes zusammen, lässt Ungebrauchtes verblassen und denkt wartende Loop-Runden vor. Was du selbst gesagt hast, steht danach bei passenden Aufträgen von selbst dabei. Alles bleibt unter .AGENT/gedaechtnis/ im Arbeitsordner; löschst du ein Gespräch, gehen seine Erinnerungen mit. Jede Eingabe weckt sofort.",
            "After a while without input, organises the memory of the working folder: it condenses earlier conversations into short memories, merges duplicates, lets unused ones fade and thinks ahead for waiting loop rounds. What you said yourself then comes along with matching tasks by itself. Everything stays under .AGENT/gedaechtnis/ in the working folder; deleting a conversation takes its memories with it. Any input wakes it at once.",
        ),
    ),
    feld(
        "schlaf.ruhe_minuten",
        Feldart::Zahl,
        ("Gedächtnis", "Memory"),
        ("Minuten Ruhe bis zum Schlaf", "Idle minutes before sleep"),
        (
            "So lange ohne Eingabe, dann beginnt der Schlaf. Im Fenster geht das Modell nach 15 Minuten Ruhe ohnehin aus dem Speicher; ein Schlaf danach ordnet nur noch ohne Modell.",
            "This long without input, then sleep starts. In the window the model leaves memory after 15 idle minutes anyway; sleep after that only tidies up without the model.",
        ),
    ),
    feld(
        "schlaf.nur_am_netz",
        Feldart::Schalter,
        ("Gedächtnis", "Memory"),
        ("Auf dem Akku nur aufräumen", "On battery only tidy up"),
        (
            "Auf dem Akku rechnet der Schlaf nicht mit dem Modell, sondern räumt nur auf (Doppeltes, Verblassen). Ein Rechner, der nicht sagt, woher sein Strom kommt, gilt als am Netz.",
            "On battery, sleep does not use the model but only tidies up (duplicates, fading). A machine that does not say where its power comes from counts as plugged in.",
        ),
    ),
    feld(
        "kap.kerne",
        Feldart::Grenze,
        ("Grenzen dieses Rechners", "Limits of this machine"),
        ("Rechenkerne", "CPU cores"),
        (
            "Wie viele der Kerne dieses Rechners Myelith benutzen darf. Das ändert die Laufzeit und nie das Ergebnis, denn jede Ausgabezeile wird für sich gerechnet. Ganz rechts heißt: ohne Grenze, also alle.",
            "How many of this machine's cores Myelith may use. This changes the running time and never the result, because every output row is computed on its own. Far right means: no limit, so all of them.",
        ),
    ),
    feld(
        "kap.speicher",
        Feldart::Grenze,
        ("Grenzen dieses Rechners", "Limits of this machine"),
        ("Arbeitsspeicher in GiB", "Memory in GiB"),
        (
            "Wie viel Arbeitsspeicher Myelith belegen darf. Ein Modell, dessen Artefakt darüber liegt, wird gar nicht erst geladen. Ganz rechts heißt: ohne Grenze.",
            "How much memory Myelith may take. A model whose artefact is larger is not loaded at all. Far right means: no limit.",
        ),
    ),
    feld(
        "kap.platte",
        Feldart::Grenze,
        ("Grenzen dieses Rechners", "Limits of this machine"),
        ("Plattenplatz in GiB", "Disk space in GiB"),
        (
            "Wie viel Platz Myelith für Modelle und Artefakte bekommt. Der Platz wird beim Start wirklich belegt und beim Beenden wieder freigegeben; was nicht hineinpasst, wird gar nicht erst geholt. Ganz rechts heißt: ohne Grenze und ohne Reservierung.",
            "How much room Myelith gets for models and artefacts. The space is really claimed at start and released on exit; what would not fit is not fetched at all. Far right means: no limit and no reservation.",
        ),
    ),
    feld(
        "ausgabe.ordner",
        Feldart::Pfad,
        ("Ausgabe", "Export"),
        ("Ordner für ausgegebene Gespräche", "Folder for exported conversations"),
        (
            "Wohin ein ausgegebenes Gespräch geschrieben wird. Ohne Angabe wird nichts geschrieben, und das Fenster führt beim Ausgeben hierher.",
            "Where an exported conversation is written. Unless set nothing is written, and exporting leads here instead.",
        ),
    ),
    feld(
        "debug.log",
        Feldart::Schalter,
        ("Diagnose", "Diagnostics"),
        ("Debug-Log", "Debug log"),
        (
            "Schreibt alles mit, was ein Lauf tut: Auftrag, jede Antwort des Modells, jedes Werkzeug mit vollem Ergebnis, Prüfungen und Rückfragen. Eine Datei je Monat unter SYSTEM/logs/debug/, mit Beginn und Ende in Großbuchstaben. Er enthält auch Dateiinhalte und gehört deshalb nicht in fremde Hände. In der Konsole auch mit /debug on und /debug off.",
            "Records everything a run does: the task, every model answer, every tool with its full result, reviews and questions. One file per month under SYSTEM/logs/debug/, with start and end marked in capitals. It contains file contents too, so keep it private. In the console also with /debug on and /debug off.",
        ),
    ),
];


/// Was in ein Feld hineingehoert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Feldart {
    /// Freier Text.
    Text,
    /// Eine Zahl, die immer einen Wert hat.
    Zahl,
    /// An oder aus.
    Schalter,
    /// ⚑ Eine Zahl **oder** `aus`. Der Unterschied zu [`Feldart::Zahl`]
    /// ist der ganze Punkt: `aus` **loescht** die Grenze, es setzt sie
    /// nicht auf null. Null Kerne waeren keine Einstellung, sondern ein
    /// Stillstand.
    Grenze,
    /// Ein Pfad **oder** `aus`, das ihn wegnimmt. Ein leerer Pfad waere
    /// das Wurzelverzeichnis.
    Pfad,
    /// Ein Verzeichnis, das **immer** einen Wert hat.
    ///
    /// ⚑ **Das Verhaeltnis zu [`Feldart::Pfad`] ist dasselbe wie das
    /// von [`Feldart::Zahl`] zu [`Feldart::Grenze`]:** Beide meinen ein
    /// Verzeichnis, aber nur eines laesst sich wegnehmen. Ein Modell
    /// ohne Artefakt waere kein enger gestellter Klient, sondern einer,
    /// der nicht antwortet.
    Ordner,
    /// ⚑ **Eine Zahl auf einer festen Skala**, von null bis
    /// [`DENKBUDGET_BIS`], **oder** `aus`, das die Grenze wegnimmt.
    ///
    /// ⚑ **Keine [`Feldart::Grenze`], obwohl `aus` dasselbe heisst.** Eine
    /// Grenze gibt ein Betriebsmittel der Maschine frei, ihr Ende kennt
    /// der Hardwarescan, und sie steht unter den Grenzen dieses Rechners.
    /// Ein Budget begrenzt Arbeit, sein Ende steht hier fest, und null ist
    /// eine Einstellung, die jemand wirklich treffen will.
    Budget,
    /// Einer aus einer festen Liste, siehe [`Feld::wahl`].
    ///
    /// ⚑ **Die Liste haengt am Feld und nicht an der Art.** Eine Art
    /// `Auswahl(&[…])` traege die Werte im Typ, und dann gaebe es die
    /// Feldart „Sprache" statt der Feldart „Auswahl": Die naechste
    /// Auswahl braeuchte eine zweite Art fuer denselben Bedienweg.
    Auswahl,
}

impl Feldart {
    /// Steht in diesem Feld ein Verzeichnis?
    ///
    /// ⚑ **Die Frage entscheidet, ob eine Oberflaeche einen Auswaehler
    /// anbieten darf**, und sie wird hier beantwortet und nicht dort.
    /// Ein Fenster, das die beiden Namen selbst aufzaehlt, faengt bei
    /// der naechsten Feldart wieder von vorne an.
    pub const fn ist_ordner(self) -> bool {
        matches!(self, Self::Ordner | Self::Pfad)
    }

    /// Gibt dieses Feld ein Betriebsmittel der Maschine frei?
    ///
    /// ⚑ **Die Frage entscheidet, ob eine Oberflaeche einen
    /// Schieberegler zeigen darf**, denn ein Regler braucht ein Ende,
    /// und das Ende ist, was die Maschine hergibt. Sie wird hier
    /// beantwortet und nicht dort, aus demselben Grund wie
    /// [`Feldart::ist_ordner`].
    ///
    /// ⚑ **Und sie ist abgeleitet und nicht gesetzt.** Jedes
    /// [`Feldart::Grenze`]-Feld ist eine Freigabe: Kerne, Arbeitsspeicher,
    /// Platte. Ein von Hand gesetztes Merkmal waere ein zwoelffach
    /// wiederholtes Ja oder Nein, und eines davon waere irgendwann
    /// falsch.
    pub const fn ist_freigabe(self) -> bool {
        matches!(self, Self::Grenze)
    }
}

/// Der Namensanfang, unter dem die Freigabe eines Rechenwerks steht.
///
/// ⚑ **An einer Stelle und nicht an dreien.** Setzer, Oberflaeche und
/// Scan nennen denselben Namen, und wer ihn hier aendert, aendert ihn
/// ueberall.
pub const RECHENWERK_PRAEFIX: &str = "kap.rechenwerk.";

/// Was `an` bedeutet.
fn ja(w: &str) -> bool {
    matches!(w, "an" | "ja" | "true" | "1")
}

/// ⚑ `aus` loescht eine Grenze, statt sie auf null zu setzen.
fn opt(w: &str) -> Option<u32> {
    w.parse().ok().filter(|_| w != "aus")
}

/// Der Wert eines Feldes, so wie eine Oberflaeche ihn braucht.
///
/// ⚑ **`untagged`, damit daraus schlichtes JSON wird:** eine Zahl, ein
/// Wahrheitswert, eine Zeichenkette oder `null`. Ein Fenster soll den
/// Wert anzeigen und nicht erst eine Huelle auspacken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Feldwert {
    Zahl(u64),
    Schalter(bool),
    Text(String),
    /// Nicht gesetzt. ⚑ **Und das ist etwas anderes als null oder
    /// leer:** Eine Grenze, die nicht gesetzt ist, gibt es nicht; eine
    /// auf null waere ein Stillstand.
    Leer,
}

impl Einstellungen {
    /// Was in einem Feld steht, unter demselben Namen, unter dem
    /// [`Einstellungen::setzen`] es kennt.
    ///
    /// # 📌 Warum es diesen Gegenpart gibt
    ///
    /// **Fund 280.** Die Einstellungsseite zeichnete ihre Zeilen aus
    /// [`FELDER`], holte die **Werte** aber aus einer zweiten, von Hand
    /// gepflegten Zuordnung im Fenster, und die kannte drei der zwoelf
    /// Felder nicht. In JavaScript ist ein fehlender Schluessel kein
    /// Fehler, sondern `undefined`: Der Schalter stand immer aus, die
    /// Textfelder immer leer.
    ///
    /// ⚑ **Ein Setzer ohne Leser ist eine halbe Naht.** Solange nur das
    /// Schreiben hier lag und das Lesen anderswo, mussten beide Listen
    /// von Hand zusammengehalten werden. Jetzt liegt beides hier, und
    /// `wert_und_setzer_kennen_dieselben_felder` faehrt jedes Feld
    /// einmal hin und zurueck.
    pub fn wert(&self, feld: &str) -> Result<Feldwert, String> {
        let zahl = |o: Option<u32>| o.map_or(Feldwert::Leer, |v| Feldwert::Zahl(v as u64));
        let text = |o: &Option<String>| {
            o.as_ref().map_or(Feldwert::Leer, |s| Feldwert::Text(s.clone()))
        };
        Ok(match feld {
            "modell.artefakt" => Feldwert::Text(self.modell.artefakt.clone()),
            "modell.token" => Feldwert::Zahl(self.modell.token as u64),
            "modell.denken" => Feldwert::Schalter(self.modell.denken),
            "modell.denkbudget" => zahl(self.modell.denkbudget),
            // ⚠️ **Ueber 2^53 als Text**: Ein Fenster in JavaScript rundete
            //    die Zahl, und die Saat waere still eine andere. Darunter,
            //    wo jede gezogene Saat liegt, eine Zahl wie jedes Zahlenfeld.
            "modell.saat" => self.modell.saat.map_or(Feldwert::Leer, |s| {
                if s <= crate::oertlich::SAAT_BIS {
                    Feldwert::Zahl(s)
                } else {
                    Feldwert::Text(s.to_string())
                }
            }),
            "modell.temperatur" => zahl(self.modell.temperatur),
            "modell.top_p" => zahl(self.modell.top_p),
            "modell.top_k" => zahl(self.modell.top_k),
            "modell.kontext" => self.modell.kontext.map_or(Feldwert::Leer, |v| Feldwert::Zahl(v as u64)),
            "agent.schritte" => zahl(self.agent.schritte),
            "loop.schritte" => Feldwert::Zahl(self.schleife.schritte as u64),
            "loop.pruefen" => Feldwert::Schalter(self.schleife.pruefen),
            "debug.log" => Feldwert::Schalter(self.debug.log),
            "schlaf.an" => Feldwert::Schalter(self.schlaf.an),
            "schlaf.ruhe_minuten" => Feldwert::Zahl(u64::from(self.schlaf.ruhe_minuten)),
            "schlaf.nur_am_netz" => Feldwert::Schalter(self.schlaf.nur_am_netz),
            "agent.wurzel" => text(&self.agent.wurzel),
            // 📌 **Hier stand kurzzeitig die geltende Kiste statt des
            // gespeicherten Werts**, damit das Feld nicht leer aussieht.
            // `wert_und_setzer_kennen_dieselben_felder` hat das sofort
            // gefangen: Nach `aus` muss `Leer` herauskommen. **Ein Feld
            // sagt, was gespeichert ist**, nicht, was stattdessen wirkt;
            // sonst liesse sich „nicht gesetzt" nicht mehr von „auf die
            // Vorgabe gesetzt" unterscheiden. Die geltende Kiste zeigt die
            // Oberflaeche als Platzhalter an.
            "agent.kistenordner" => text(&self.agent.kistenordner),
            "agent.modul" => text(&self.agent.modul),
            "agent.warnung" => Feldwert::Schalter(self.agent.warnung),
            "agent.blick_bildschirm" => Feldwert::Schalter(self.agent.blick_bildschirm),
            "agent.web_recherche" => Feldwert::Schalter(self.agent.web_recherche),
            "agent.blick_kamera" => Feldwert::Schalter(self.agent.blick_kamera),
            "agent.text_kennzeichnen" => Feldwert::Schalter(self.agent.text_kennzeichnen),
            "agent.sandbox" => Feldwert::Schalter(self.agent.sandkasten),
            "agent.schreiben" => Feldwert::Schalter(self.agent.schreiben),
            "agent.modus" => Feldwert::Text(self.agent.modus.kennung().to_string()),
            "kap.kerne" => self.kapazitaet.kerne.map_or(Feldwert::Leer, |v| Feldwert::Zahl(v as u64)),
            "kap.speicher" => zahl(self.kapazitaet.speicher_gib),
            "kap.platte" => zahl(self.kapazitaet.platte_gib),
            "ausgabe.ordner" => text(&self.ausgabe.ordner),
            "oberflaeche.sprache" => {
                Feldwert::Text(self.oberflaeche.sprache.kennung().to_string())
            }
            "oberflaeche.design" => {
                Feldwert::Text(self.oberflaeche.design.kennung().to_string())
            }
            "oberflaeche.thema" => {
                Feldwert::Text(self.oberflaeche.thema.kennung().to_string())
            }
            "oberflaeche.schrift" => {
                Feldwert::Text(self.oberflaeche.schrift.kennung().to_string())
            }
            andere if andere.starts_with(RECHENWERK_PRAEFIX) => {
                let kennung = &andere[RECHENWERK_PRAEFIX.len()..];
                self.kapazitaet
                    .rechenwerke
                    .get(kennung)
                    .map_or(Feldwert::Leer, |p| Feldwert::Zahl(*p as u64))
            }
            andere => return Err(format!("unbekanntes Feld {andere}")),
        })
    }

    /// Setzt ein Feld aus seinem Namen und einem Text.
    ///
    /// # ⚑ Warum das hier steht und nicht im Bedieninstrument
    ///
    /// Diese Funktion kennt Feinheiten, die keine zweite Stelle
    /// nachbauen darf: dass `aus` eine Grenze **loescht**, dass `an`,
    /// `ja`, `true` und `1` dasselbe heissen, und welche Felder es
    /// ueberhaupt gibt. **Zwei Stellen, die das wissen, laufen
    /// auseinander**, und die zweite ist immer die schlechter
    /// geprueete.
    pub fn setzen(&mut self, feld: &str, wert: &str) -> Result<(), String> {
        match feld {
            "modell.artefakt" => self.modell.artefakt = wert.to_string(),
            "modell.token" => {
                self.modell.token = wert.parse().map_err(|_| format!("{wert} ist keine Zahl"))?
            }
            "modell.denken" => self.modell.denken = ja(wert),
            // ⚠️ **Streng und nicht ueber `opt`:** Dort wird aus einem
            // Tippfehler still `None`, und hier hiesse das: ohne Grenze,
            // also die laengste Wartezeit, die es gibt.
            "modell.temperatur" => self.modell.temperatur = bereich(wert, 0, 200)?,
            "modell.top_p" => self.modell.top_p = bereich(wert, 1, 100)?,
            "modell.top_k" => self.modell.top_k = bereich(wert, 1, 200)?,
            "modell.kontext" => {
                self.modell.kontext = match wert.trim() {
                    "" | "aus" | "voll" | "full" => None,
                    w => {
                        let n: usize = w.parse().map_err(|_| format!("{w} ist keine Zahl"))?;
                        if (n as u64) < untergrenze("modell.kontext") {
                            return Err(format!("{n} ist zu wenig; mindestens {KONTEXT_MINDESTENS} Token"));
                        }
                        Some(n)
                    }
                }
            }
            "modell.saat" => {
                self.modell.saat = match wert.trim() {
                    "" | "aus" | "zufall" | "random" => None,
                    w => Some(w.parse().map_err(|_| format!("{w} ist keine Saat (eine Zahl, oder leer für Zufall)"))?),
                }
            }
            "modell.denkbudget" => {
                self.modell.denkbudget = match wert {
                    "aus" => None,
                    w => Some(w.parse().map_err(|_| format!("{w} ist keine Zahl"))?),
                }
            }
            // ⚑ **Leer heisst ohne Grenze**, die Vorgabe (2026-10-17). Null
            //   waere keine Grenze, sondern ein Auftrag, der nichts tut.
            "agent.schritte" => {
                self.agent.schritte = match wert.trim() {
                    "" | "aus" | "unbegrenzt" => None,
                    w => {
                        let n: u32 = w.parse().map_err(|_| format!("{w} ist keine Zahl"))?;
                        if n == 0 {
                            return Err(format!("{feld} braucht mindestens 1, leer heisst ohne Grenze"));
                        }
                        Some(n)
                    }
                }
            }
            "loop.schritte" => {
                let n: u32 = wert.parse().map_err(|_| format!("{wert} ist keine Zahl"))?;
                // ⚑ Null waere keine Grenze, sondern eine Runde, die nie
                //   einen Schritt tut.
                if n == 0 {
                    return Err(format!("{feld} braucht mindestens 1"));
                }
                self.schleife.schritte = n;
            }
            "loop.pruefen" => self.schleife.pruefen = ja(wert),
            "debug.log" => self.debug.log = ja(wert),
            "schlaf.an" => self.schlaf.an = ja(wert),
            "schlaf.ruhe_minuten" => {
                let n: u32 = wert.parse().map_err(|_| format!("{wert} ist keine Zahl"))?;
                // ⚑ Null hiesse: nach jeder Antwort sofort, und dann kaeme
                //   der Schlaf dem naechsten Tastendruck in die Quere.
                if n == 0 {
                    return Err(format!("{feld} braucht mindestens 1"));
                }
                self.schlaf.ruhe_minuten = n;
            }
            "schlaf.nur_am_netz" => self.schlaf.nur_am_netz = ja(wert),
            "agent.wurzel" => self.agent.wurzel = (wert != "aus").then(|| wert.to_string()),
            "agent.kistenordner" => {
                self.agent.kistenordner = (wert != "aus").then(|| wert.to_string())
            }
            "agent.modul" => {
                let w = wert.trim();
                self.agent.modul = (!w.is_empty() && w != "aus").then(|| w.to_string())
            }
            "agent.warnung" => self.agent.warnung = ja(wert),
            "agent.blick_bildschirm" => self.agent.blick_bildschirm = ja(wert),
            "agent.web_recherche" => self.agent.web_recherche = ja(wert),
            "agent.blick_kamera" => self.agent.blick_kamera = ja(wert),
            "agent.text_kennzeichnen" => self.agent.text_kennzeichnen = ja(wert),
            "agent.sandbox" => self.agent.sandkasten = ja(wert),
            "agent.schreiben" => self.agent.schreiben = ja(wert),
            "agent.modus" => self.agent.modus = Agentenmodus::aus(wert)?,
            "kap.kerne" => self.kapazitaet.kerne = opt(wert).map(|v| v as usize),
            "kap.speicher" => self.kapazitaet.speicher_gib = opt(wert),
            "kap.platte" => self.kapazitaet.platte_gib = opt(wert),
            "ausgabe.ordner" => {
                self.ausgabe.ordner = (wert != "aus").then(|| wert.to_string())
            }
            // ⚑ **Kein `aus`.** Ein Fenster ohne Sprache gibt es nicht;
            // wo andere Felder eine Grenze wegnehmen koennen, gaebe das
            // hier nur eine dritte Schreibweise fuer Deutsch.
            "oberflaeche.sprache" => self.oberflaeche.sprache = Sprache::aus(wert)?,
            "oberflaeche.design" => self.oberflaeche.design = Konsolendesign::aus(wert)?,
            // ⚑ **Kein `aus`, wie bei der Sprache.** Ein Fenster ohne
            // Erscheinungsbild gibt es nicht; wo andere Felder eine
            // Grenze wegnehmen koennen, gaebe das hier nur eine zweite
            // Schreibweise fuer „dunkel".
            "oberflaeche.thema" => self.oberflaeche.thema = Fensterthema::aus(wert)?,
            "oberflaeche.schrift" => self.oberflaeche.schrift = Schriftgroesse::aus(wert)?,
            // ⚑ **Die Freigabe je Rechenwerk hat keinen festen Namen**,
            // denn wie viele Rechenwerke es gibt, weiss erst der Scan.
            // Der Setzer bleibt trotzdem die eine Stelle, die die
            // Feinheiten kennt: `aus` nimmt die Freigabe weg, und ein
            // Anteil ueber hundert Prozent ist keiner.
            andere if andere.starts_with(RECHENWERK_PRAEFIX) => {
                let kennung = &andere[RECHENWERK_PRAEFIX.len()..];
                if kennung.is_empty() {
                    return Err("kein Rechenwerk genannt".to_string());
                }
                let p = if wert == "aus" { 0 } else {
                    let p: u32 = wert.parse().map_err(|_| format!("{wert} ist keine Zahl"))?;
                    if p > 100 {
                        return Err(format!("{p} ist mehr als hundert Prozent"));
                    }
                    p as u8
                };
                // ⚑ **Hundert Prozent ist dasselbe wie keine Grenze**,
                // und abgelegt wird davon nur eines. Sonst stuende
                // derselbe Zustand in zwei Schreibweisen da, und die
                // Anzeige muesste beide kennen.
                let wert = if p == 100 { "aus" } else { wert };
                // ⚑ **Kein Eintrag heisst ganz freigegeben, nicht
                // gesperrt** (Auftrag des Projektinhabers, 2026-09-16).
                // Deshalb loescht `aus` den Eintrag und **null wird
                // abgelegt**: Es ist die Einstellung „dieses Geraet
                // nicht benutzen", und ohne Eintrag waere sie nicht von
                // „nie etwas eingestellt" zu unterscheiden.
                //
                // 📌 **Bis zum 2026-09-16 war es umgekehrt**, null loeschte
                // und kein Eintrag hiess null. Die Vorgabe war damit
                // „kein Rechenwerk hergeben", und ein Regler, der ohne
                // Zutun ganz rechts steht, waere eine Anzeige gewesen,
                // die das Gegenteil des Gespeicherten zeigt.
                if wert == "aus" {
                    self.kapazitaet.rechenwerke.remove(kennung);
                } else {
                    self.kapazitaet.rechenwerke.insert(kennung.to_string(), p);
                }
            }
            andere => return Err(format!("unbekanntes Feld {andere}")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod setzer {

    /// ⚑ **Die Sandbox steht in Fenster und Konsole und laesst sich abschalten**
    /// (Festlegung des Projektinhabers vom 2026-11-17). Vorgabe an; eine
    /// Ablage mit dem frueheren Namen `sandkasten` gilt weiter.
    #[test]
    fn die_sandbox_steht_in_fenster_und_konsole_und_laesst_sich_abschalten() {
        let f = FELDER.iter().find(|f| f.name == "agent.sandbox").expect("das Feld fehlt");
        assert!(matches!(f.gilt, Gilt::Ueberall), "nicht in beiden Bedieninstrumenten");
        assert_eq!((f.titel, f.titel_en), ("Sandbox", "Sandbox"));
        let mut e = Einstellungen::default();
        assert!(matches!(e.wert("agent.sandbox"), Ok(Feldwert::Schalter(true))), "Vorgabe ist an");
        e.setzen("agent.sandbox", "aus").expect("abschalten");
        assert!(matches!(e.wert("agent.sandbox"), Ok(Feldwert::Schalter(false))));
        let gespeichert = serde_json::to_string(&e.agent).expect("speichern");
        assert!(gespeichert.contains("\"sandbox\":false"), "{gespeichert}");
        let alt: myl_local_agent::agentenwahl::Agenteneinstellung =
            serde_json::from_str(r#"{"sandkasten":false}"#).expect("alter Name");
        assert!(!alt.sandkasten, "der frühere Name gilt weiter");
        let ohne: myl_local_agent::agentenwahl::Agenteneinstellung = serde_json::from_str("{}").expect("leer");
        assert!(ohne.sandkasten, "eine Ablage aus der Zeit davor bedeutet an");
    }

    use super::*;

    /// Die Sicherheitsmeldung vor `auto`: in beiden Sprachen vollstaendig,
    /// mit Notaus und einer Frage, deren Vorgabe nein ist.
    #[test]
    fn autowarnung_ist_vollstaendig() {
        for (s, notaus, nein) in [(Sprache::De, "Notaus", "[j/N]"), (Sprache::En, "emergency stop", "[y/N]")] {
            let w = autowarnung(s);
            assert!(w.punkte.iter().all(|p| !p.trim().is_empty()));
            assert!(w.punkte.iter().any(|p| p.contains(notaus)), "{notaus}");
            assert!(w.frage.contains(nein));
        }
    }

    /// ⚑ **Das Denkbudget: eine alte Ablage bekommt die Vorgabe, `null`
    /// heisst ohne Grenze, null heisst gar nicht, und ein Tippfehler ist
    /// ein Fehler.** Der letzte Fall ist der teure: Wuerde er still zu
    /// „ohne Grenze", waere es die laengste Wartezeit, die es gibt.
    #[test]
    fn das_denkbudget_hat_eine_vorgabe_und_ein_offenes_ende() {
        let alt: Modelleinstellung =
            serde_json::from_str(r#"{"artefakt":"x","token":256,"denken":true}"#).expect("alt");
        assert_eq!(alt.denkbudget, Some(DENKBUDGET_VORGABE), "eine alte Ablage ist ohne Grenze");
        let offen: Modelleinstellung = serde_json::from_str(
            r#"{"artefakt":"x","token":256,"denken":true,"denkbudget":null}"#,
        )
        .expect("offen");
        assert_eq!(offen.denkbudget, None);
        assert_eq!(Einstellungen::default().modell.denkbudget, Some(DENKBUDGET_VORGABE));

        let mut e = Einstellungen::default();
        e.setzen("modell.denkbudget", "0").expect("null");
        assert_eq!(e.wert("modell.denkbudget").expect("lesen"), Feldwert::Zahl(0));
        e.setzen("modell.denkbudget", "aus").expect("aus");
        assert_eq!(e.modell.denkbudget, None);
        // Und das bleibt beim Speichern so: `null` und nicht die Vorgabe.
        let zurueck: Einstellungen =
            serde_json::from_str(&serde_json::to_string(&e).expect("schreiben")).expect("lesen");
        assert_eq!(zurueck.modell.denkbudget, None, "ohne Grenze wurde beim Lesen zur Vorgabe");
        e.setzen("modell.denkbudget", "64").expect("64");
        e.setzen("modell.denkbudget", "12o").expect_err("ein Tippfehler wird angenommen");
        assert_eq!(e.modell.denkbudget, Some(64), "der Tippfehler hat den Wert veraendert");

        // Das Feld steht im Fenster, mit Skala, und nicht unter den
        // Freigaben der Maschine.
        let f = FELDER.iter().find(|f| f.name == "modell.denkbudget").expect("Feld");
        assert_eq!(f.art, Feldart::Budget);
        assert_eq!(f.bis, DENKBUDGET_BIS);
        assert!(!f.freigabe, "das Budget steht unter den Grenzen des Rechners");
        assert!(f.gilt.im_fenster() && !f.gilt.in_der_konsole());
    }

    /// ⚑ **Der Arbeitskontext: Vorgabe, Untergrenze, ganze Laenge.** Eine
    /// alte Ablage bekommt die Vorgabe, `voll` die Grenze des Modells, und
    /// darunter wird nichts angenommen.
    #[test]
    fn der_arbeitskontext_hat_eine_vorgabe_eine_untergrenze_und_ein_offenes_ende() {
        let alt: Modelleinstellung = serde_json::from_str(r#"{"artefakt":"x","token":256,"denken":false}"#).expect("alt");
        assert_eq!(alt.kontext, Some(KONTEXT_VORGABE), "eine alte Ablage bekommt die Vorgabe");
        let mut e = Einstellungen::default();
        e.setzen("modell.kontext", "131072").expect("131072");
        assert_eq!(e.wert("modell.kontext").expect("lesen"), Feldwert::Zahl(131_072));
        e.setzen("modell.kontext", "voll").expect("voll");
        assert_eq!(e.modell.kontext, None);
        let zurueck: Modelleinstellung = serde_json::from_str(&serde_json::to_string(&e.modell).unwrap()).unwrap();
        assert_eq!(zurueck.kontext, None, "ohne Grenze wurde beim Lesen zur Vorgabe");
        assert!(e.setzen("modell.kontext", "4096").is_err(), "unter der Untergrenze angenommen");
        assert!(e.setzen("modell.kontext", "64k").is_err());
    }

    /// ⚑ **Der Dispatcher plant mit denselben Kontextzahlen wie diese
    /// Einstellung**, denn sein Trockenlauf soll zeigen, was der Client
    /// bekaeme. Zwei Orte, und diese Probe haelt sie gleich.
    #[test]
    fn der_dispatcher_kennt_dieselben_kontextzahlen() {
        assert_eq!(KONTEXT_MINDESTENS as u64, myl_dispatcher::local::plan::KONTEXT_MINDESTENS);
        assert_eq!(KONTEXT_VORGABE as u64, myl_dispatcher::local::plan::KONTEXT_VORGABE);
    }

    /// ⛔️ **Der Kontext, den der Dispatcher vor den Experten gibt, traegt
    /// einen Agenten** (Fund 562, 2026-10-18). Zwei Zahlen an zwei Orten,
    /// die nichts voneinander wussten: Der Plan liess beim int8-35B auf
    /// 24 GiB 8192 Token, der Agent haelt 4000 fuer die Antwort frei, und
    /// Systemprompt mit vollem Werkzeugsatz belegen gemessen 4200 bis 4540
    /// (Stufe extrem, 2026-10-17). Jeder Lauf endete nach dem ersten
    /// Werkzeugergebnis mit „Kontext voll“.
    ///
    /// ⚑ Verlangt wird, dass nach Grundprompt und Antwortreserve mindestens
    /// die Haelfte fuer den Verlauf bleibt. Waechst der Werkzeugsatz oder die
    /// Reserve, wird diese Probe rot, bevor es ein Lauf merkt.
    #[test]
    fn der_kontext_vor_den_experten_traegt_einen_agenten() {
        const GRUNDPROMPT_GEMESSEN: u64 = 4_600;
        let vorweg = myl_dispatcher::local::plan::KONTEXT_VOR_EXPERTEN;
        // ⚑ Die Antwortlaenge, die ein Agent bei genau diesem Kontext nimmt.
        let reserve = myl_local_agent::agentenwahl::agent_antwortlaenge(0, Some(vorweg as usize)) as u64;
        let verlauf = vorweg - GRUNDPROMPT_GEMESSEN - reserve;
        assert!(verlauf >= vorweg / 2, "fuer den Verlauf bleiben nur {verlauf} von {vorweg} Token");
        // Und das Minimum allein traegt keinen: Es ist die Schwelle der Aufnahme.
        assert!((KONTEXT_MINDESTENS as u64) < GRUNDPROMPT_GEMESSEN + reserve + vorweg / 4);
    }

    #[test]
    fn ein_unbekanntes_feld_wird_abgelehnt() {
        let mut e = Einstellungen::default();
        assert!(e.setzen("gibt.es.nicht", "x").is_err());
    }

    /// ⚑ **`aus` loescht, es setzt nicht auf null.** Der Unterschied
    /// ist der Grund, warum es `Feldart::Grenze` gibt.
    #[test]
    fn aus_loescht_eine_grenze() {
        let mut e = Einstellungen::default();
        e.setzen("kap.kerne", "8").expect("setzen");
        assert_eq!(e.kapazitaet.kerne, Some(8));
        e.setzen("kap.kerne", "aus").expect("setzen");
        assert_eq!(e.kapazitaet.kerne, None, "aus hat auf null gesetzt statt zu loeschen");
        e.setzen("kap.kerne", "0").expect("setzen");
        assert_eq!(e.kapazitaet.kerne, Some(0), "null ist ein Wert und nicht aus");
    }

    #[test]
    fn aus_nimmt_auch_die_einhaengung_weg() {
        let mut e = Einstellungen::default();
        e.setzen("agent.wurzel", "/tmp/x").expect("setzen");
        assert_eq!(e.agent.wurzel.as_deref(), Some("/tmp/x"));
        e.setzen("agent.wurzel", "aus").expect("setzen");
        assert_eq!(e.agent.wurzel, None);
    }

    #[test]
    fn die_vier_wahrheitswoerter_gelten() {
        let mut e = Einstellungen::default();
        for w in ["an", "ja", "true", "1"] {
            e.setzen("modell.denken", "nein").expect("setzen");
            e.setzen("modell.denken", w).expect("setzen");
            assert!(e.modell.denken, "{w} gilt nicht als wahr");
        }
        for w in ["aus", "nein", "false", "0", "vielleicht"] {
            e.setzen("modell.denken", "an").expect("setzen");
            e.setzen("modell.denken", w).expect("setzen");
            assert!(!e.modell.denken, "{w} gilt als wahr");
        }
    }

    /// ⚑ **Einhaengepfad, Werkzeugkiste und Modul stehen im Fenster nur in
    /// der Seitenleiste** (Wunsch des Projektinhabers, 2026-10-17), in der
    /// Konsole weiter unter /settings.
    #[test]
    fn pfad_kiste_und_modul_stehen_nicht_auf_der_fensterseite() {
        for name in ["agent.wurzel", "agent.kistenordner", "agent.modul"] {
            let f = FELDER.iter().find(|f| f.name == name).expect("Feld");
            assert!(!f.gilt.im_fenster(), "{name} steht wieder auf der Einstellungsseite des Fensters");
            assert!(f.gilt.in_der_konsole(), "{name} fehlt in der Konsole");
        }
    }

    #[test]
    fn keine_zahl_ist_ein_fehler() {
        let mut e = Einstellungen::default();
        assert!(e.setzen("modell.token", "viele").is_err());
        assert!(e.setzen("agent.schritte", "viele").is_err());
    }

    /// ⚑ **Die Schritte je Auftrag sind ohne Grenze, solange niemand eine
    /// setzt** (Festlegung des Projektinhabers, 2026-10-17), und eine alte
    /// Ablage mit der frueheren Vorgabe 6 behaelt sie nicht.
    #[test]
    fn die_schritte_sind_ohne_grenze_und_eine_alte_sechs_gilt_nicht_mehr() {
        let mut e = Einstellungen::default();
        assert_eq!(e.agent.schritte, None);
        assert_eq!(e.wert("agent.schritte"), Ok(Feldwert::Leer));
        e.setzen("agent.schritte", "40").expect("setzen");
        assert_eq!(e.agent.schrittgrenze(), 40);
        e.setzen("agent.schritte", "").expect("leeren");
        assert_eq!(e.agent.schrittgrenze(), myl_local_agent::agentenwahl::OHNE_SCHRITTGRENZE);
        assert!(e.setzen("agent.schritte", "0").is_err());

        let mut roh = serde_json::to_value(Einstellungen::default()).expect("JSON");
        roh["agent"]["schritte"] = serde_json::json!(6);
        let alt: Einstellungen = serde_json::from_value(roh).expect("alte Ablage lesbar");
        assert_eq!(alt.agent.schritte, None, "die alte Vorgabe 6 haelt den Agenten weiter an");
    }

    /// **Ein Wert, den dieses Feld annehmen muss.**
    ///
    /// ⚑ **Er steht an einer Stelle und nicht in jeder Pruefung
    /// neu.** Drei Pruefungen brauchten ihn, jede hatte ihre eigene
    /// Zuordnung, und eine davon fiel ueber die Feldart `Auswahl`, weil
    /// sie einen Auffangzweig `_ => "an"` trug. **Ein Auffangzweig ueber
    /// einer Aufzaehlung ist eine Zusage, dass nichts dazukommt.**
    fn probewert(f: &Feld) -> &'static str {
        match f.art {
            Feldart::Text | Feldart::Pfad | Feldart::Ordner => "/tmp/x",
            Feldart::Zahl | Feldart::Grenze | Feldart::Budget if untergrenze(f.name) > 4 => {
                Box::leak(untergrenze(f.name).to_string().into_boxed_str())
            }
            Feldart::Zahl | Feldart::Grenze | Feldart::Budget => "4",
            Feldart::Schalter => "an",
            Feldart::Auswahl => {
                f.wahl.first().unwrap_or_else(|| panic!("{} ist eine Auswahl ohne Werte", f.name)).wert
            }
        }
    }

    /// ⚑ **Die Liste und der Setzer muessen dieselben Felder kennen.**
    /// Ein Feld in `FELDER`, das der Setzer ablehnt, waere eine Zeile
    /// in der Oberflaeche, die nichts tut.
    #[test]
    fn jedes_gelistete_feld_laesst_sich_setzen() {
        for feld in FELDER {
            let mut e = Einstellungen::default();
            let name = feld.name;
            e.setzen(name, probewert(&feld))
                .unwrap_or_else(|f| panic!("{name} steht in FELDER, der Setzer sagt: {f}"));
        }
    }

    /// ⚑ **Das Ordnermerkmal folgt aus der Art und nirgends sonst.**
    /// Waere es in der Tabelle getippt, stuende es zwoelfmal da, und
    /// eines davon waere irgendwann falsch.
    #[test]
    fn das_ordnermerkmal_folgt_aus_der_art() {
        for f in FELDER {
            assert_eq!(f.ordner, f.art.ist_ordner(), "{} traegt ein fremdes Merkmal", f.name);
        }
        // ⚑ Diese Aufzaehlung ist Absicht und keine zweite Liste: Sie
        // haelt fest, **welche** Felder einen Auswaehler bekommen.
        // Kommt ein Verzeichnisfeld dazu, faellt sie, und genau dann
        // soll jemand hinsehen.
        let ordner: Vec<&str> = FELDER.iter().filter(|f| f.ordner).map(|f| f.name).collect();
        assert_eq!(
            ordner,
            ["modell.artefakt", "agent.wurzel", "agent.kistenordner", "ausgabe.ordner"],
            "die Menge der Verzeichnisfelder hat sich geaendert; bekommt das neue Feld einen Auswaehler?"
        );
    }

    /// ⚑ **Jeder Bereich haengt zusammen** (Fund 556), und die Diagnose
    /// steht zuletzt. Ein Bereich, der ein zweites Mal beginnt, bekommt
    /// in der Konsole eine zweite Ueberschrift und im Fenster keine, und
    /// seine Felder stehen dann unter der fremden.
    #[test]
    fn jeder_bereich_haengt_zusammen_und_die_diagnose_steht_zuletzt() {
        let mut gesehen: Vec<&str> = Vec::new();
        for f in FELDER {
            if gesehen.last() != Some(&f.bereich) {
                assert!(!gesehen.contains(&f.bereich), "der Bereich {} beginnt bei {} ein zweites Mal", f.bereich, f.name);
                gesehen.push(f.bereich);
            }
        }
        assert_eq!(FELDER.last().map(|f| f.name), Some("debug.log"), "der Debug-Log steht nicht zuletzt");
    }

    /// ⚑ **Eine Beschriftung ist kein Feldname.** Sie steht in der
    /// Oberflaeche vor einem Menschen; ein Punkt darin waere wieder die
    /// Kennung, die dort bis zum 2026-09-09 stand.
    #[test]
    fn jede_beschriftung_ist_deutsch_und_vollstaendig() {
        for f in FELDER {
            assert!(!f.titel.contains('.'), "`{}`: die Beschriftung `{}` traegt einen Punkt", f.name, f.titel);
            assert!(!f.titel.is_empty(), "`{}` hat keine Beschriftung", f.name);
            assert!(!f.bereich.is_empty(), "`{}` hat keinen Bereich", f.name);
            assert!(
                f.hinweis.len() > 20 && f.hinweis.ends_with('.'),
                "`{}`: der Hinweis ist kein ganzer Satz: {}",
                f.name,
                f.hinweis
            );
        }
    }

    /// Und die Gegenrichtung: nichts Gesetztes fehlt in der Liste.
    ///
    /// 📌 **Diese Pruefung fuehrte bis zum 2026-09-10 eine handgepflegte
    /// Liste von elf Namen**, also Fund 271 an einer dritten Stelle. Als
    /// `kap.beschleuniger` entfiel, fiel sie wegen eines Feldes, das es
    /// nicht mehr gibt, und **das war der harmlose Ausgang**: Ein neu
    /// hinzugefuegtes Feld haette sie gar nicht bemerkt, und genau das
    /// zu bemerken ist ihr Zweck.
    ///
    /// ⚑ **Sie liest die Namen jetzt aus dem Setzer selbst**, naemlich
    /// aus den Zweigen seiner Fallunterscheidung. Damit gibt es keine
    /// zweite Liste mehr, die rotten koennte.
    #[test]
    fn die_liste_ist_vollstaendig() {
        let quelle = include_str!("einstellungen.rs");
        let rumpf = quelle
            .split_once("pub fn setzen(")
            .and_then(|(_, r)| r.split_once("\n    }"))
            .map(|(k, _)| k)
            .expect("kein Setzer gefunden");

        let mut namen = Vec::new();
        for zeile in rumpf.lines() {
            let z = zeile.trim();
            let Some(rest) = z.strip_prefix('"') else { continue };
            let Some((name, danach)) = rest.split_once('"') else { continue };
            // ⚑ **Ein Feldname traegt einen Punkt**, und diese Zeile ist
            // keine Schoenheit, sondern eine Gegenprobe gegen die
            // Pruefung selbst: Am 2026-09-16 las sie ein `"aus" =>` aus
            // einer Fallunterscheidung im selben Rumpf als Feldnamen und
            // schlug an. **Eine Quellprobe, die zu weit greift, meldet
            // einen Fehler, den es nicht gibt**, und das ist dieselbe
            // Klasse wie eine, die zu eng greift und nichts meldet.
            if danach.trim_start().starts_with("=>") && name.contains('.') {
                namen.push(name.to_string());
            }
        }
        assert!(
            namen.len() >= 10,
            "nur {} Feldnamen im Setzer gefunden; liest die Pruefung ihn noch richtig?",
            namen.len()
        );

        let mut e = Einstellungen::default();
        for name in &namen {
            assert!(
                FELDER.iter().any(|f| f.name == name),
                "{name} laesst sich setzen, steht aber nicht in FELDER"
            );
            // Und er nimmt ihn auch wirklich an.
            let f = FELDER.iter().find(|f| f.name == name).expect("gerade geprueft");
            e.setzen(name, probewert(f)).unwrap_or_else(|m| panic!("{name}: {m}"));
        }

        // ⚑ **Und der Zweig ohne festen Namen**, die Freigabe je
        // Rechenwerk. Er steht nicht in FELDER, weil erst der Scan
        // weiss, wie viele Rechenwerke es gibt, und gerade deshalb
        // gehoert er hier geprueft: Sonst faende ihn keine der beiden
        // Richtungen.
        e.setzen(&format!("{RECHENWERK_PRAEFIX}apple-m5-pro"), "50").expect("Freigabe setzen");
        assert_eq!(e.kapazitaet.rechenwerke.get("apple-m5-pro"), Some(&50));
        e.setzen(&format!("{RECHENWERK_PRAEFIX}apple-m5-pro"), "aus").expect("Freigabe weg");
        assert!(e.kapazitaet.rechenwerke.is_empty(), "aus hat die Freigabe nicht weggenommen");
        assert!(e.setzen(&format!("{RECHENWERK_PRAEFIX}x"), "101").is_err(), "ueber hundert Prozent");
        assert!(e.setzen(RECHENWERK_PRAEFIX, "50").is_err(), "kein Rechenwerk genannt");
    }

    /// ⚑ **Jedes Feld faehrt einmal hin und zurueck.**
    ///
    /// 📌 **Die Pruefung, die Fund 280 unmoeglich macht.** Solange nur
    /// der Setzer hier lag und das Lesen im Fenster, konnte ein Feld
    /// gesetzt und nirgends angezeigt werden. Jetzt gibt es beide
    /// Richtungen an einer Stelle, und diese Pruefung faehrt sie: Was
    /// `setzen` annimmt, muss `wert` wiedergeben, und zwar unveraendert.
    #[test]
    fn wert_und_setzer_kennen_dieselben_felder() {
        for f in FELDER {
            let mut e = Einstellungen::default();

            // Jedes Feld muss lesbar sein, auch ungesetzt.
            e.wert(f.name).unwrap_or_else(|m| panic!("{}: {m}", f.name));

            let (hinein, erwartet) = match f.art {
                Feldart::Schalter => ("an", Feldwert::Schalter(true)),
                Feldart::Zahl | Feldart::Grenze | Feldart::Budget => {
                    let n = untergrenze(f.name).max(7);
                    (&*Box::leak(n.to_string().into_boxed_str()), Feldwert::Zahl(n))
                }
                Feldart::Text | Feldart::Pfad | Feldart::Ordner => {
                    ("/tmp/x", Feldwert::Text("/tmp/x".to_string()))
                }
                // ⚑ **Jeder** angebotene Wert muss durchkommen, nicht
                // nur der erste: Eine Auswahl, deren zweiter Eintrag
                // abgelehnt wird, ist eine Liste mit einer Falle darin.
                Feldart::Auswahl => {
                    // ⚑ Was nur die Adminmarke freigibt, wird hier
                    // nicht angeboten und darf deshalb auch nicht
                    // durchkommen; dafuer gibt es
                    // `die_verborgene_kiste_braucht_die_marke`.
                    for w in f.wahl.iter().filter(|w| !w.nur_admin || ist_admin()) {
                        e.setzen(f.name, w.wert)
                            .unwrap_or_else(|m| panic!("{}: `{}` wird abgelehnt: {m}", f.name, w.wert));
                        assert_eq!(
                            e.wert(f.name).expect("lesen"),
                            Feldwert::Text(w.wert.to_string()),
                            "`{}` nimmt `{}` an und gibt etwas anderes zurueck",
                            f.name,
                            w.wert
                        );
                    }
                    assert!(
                        e.setzen(f.name, "gibt-es-nicht").is_err(),
                        "`{}` nimmt einen Wert an, der nicht in der Liste steht",
                        f.name
                    );
                    continue;
                }
            };
            e.setzen(f.name, hinein).unwrap_or_else(|m| panic!("{}: {m}", f.name));
            assert_eq!(
                e.wert(f.name).expect("lesen"),
                erwartet,
                "`{}` nimmt `{hinein}` an und gibt etwas anderes zurueck",
                f.name
            );

            // Und was sich wegnehmen laesst, ist danach leer.
            if matches!(f.art, Feldart::Grenze | Feldart::Pfad | Feldart::Budget) {
                e.setzen(f.name, "aus").expect("aus");
                assert_eq!(
                    e.wert(f.name).expect("lesen"),
                    Feldwert::Leer,
                    "`{}` ist nach `aus` nicht leer",
                    f.name
                );
            }
        }

        // Und der Zweig ohne festen Namen, dieselbe Runde.
        let mut e = Einstellungen::default();
        let name = format!("{RECHENWERK_PRAEFIX}apple-m5-pro");
        assert_eq!(e.wert(&name).expect("lesen"), Feldwert::Leer);
        e.setzen(&name, "40").expect("setzen");
        assert_eq!(e.wert(&name).expect("lesen"), Feldwert::Zahl(40));
        assert!(e.wert("gibt.es.nicht").is_err(), "ein unbekanntes Feld gibt einen Wert her");
    }

    /// 📌 **Der Ort der Einstellungsdatei, plattformweise.**
    ///
    /// Vorher stand dort nur `HOME` mit Rueckfall auf `"."`. Auf Windows
    /// ist `HOME` meist nicht gesetzt, also landete die Datei im
    /// Arbeitsverzeichnis, und `myl` aus zwei Ordnern gestartet las zwei
    /// verschiedene Einstellungen.
    ///
    /// ⚑ **Die Umgebung kommt als Argument, nicht aus dem Prozess.** Bis
    /// zum 2026-10-21 stellte diese Probe `HOME` und `XDG_CONFIG_HOME`
    /// prozessweit um und am Ende zurueck. Waehrend `HOME` fehlte, schrieb
    /// ein nebenlaeufiger Testfaden den Zettel mit der Wurzel nach
    /// `./.config/myelith/wurzel`, also in diese Kiste, und von dort kam er
    /// mit dem absoluten Pfad des Entwicklungsrechners ins Repositorium
    /// (Fund 579). Absolute Werte kommen aus Behelfsverzeichnissen, damit
    /// die Probe auf jedem System dasselbe sagt.
    #[test]
    fn der_ort_der_einstellungen_folgt_der_plattform() {
        use std::collections::HashMap;
        use std::ffi::OsString;
        use std::path::PathBuf;
        let ort = |werte: &HashMap<&str, OsString>| {
            myl_local_agent::ort::plattformpfad_aus(&|name| werte.get(name).cloned())
        };
        let xdg = tempfile::tempdir().expect("XDG-Verzeichnis");
        let heim = tempfile::tempdir().expect("Heimatverzeichnis");

        // ⚑ Die Variable, ueber die eine deklarative Verteilung wie
        // NixOS die Ablage festlegt. Sie hat Vorrang vor `HOME`.
        let mut u: HashMap<&str, OsString> = HashMap::new();
        u.insert("XDG_CONFIG_HOME", xdg.path().into());
        u.insert("HOME", heim.path().into());
        assert_eq!(ort(&u), xdg.path().join("myelith").join("client.json"));

        // Ein relativer Wert ist laut Spezifikation ungueltig und wird
        // uebergangen; sonst faende man sich genau in dem Fehler wieder,
        // den diese Aenderung behebt.
        u.insert("XDG_CONFIG_HOME", ".konfig".into());
        let p = ort(&u);
        assert!(!p.starts_with(".konfig"), "ein relatives XDG_CONFIG_HOME wird uebergangen, bekommen: {p:?}");
        assert_eq!(p, heim.path().join(".config/myelith/client.json"));

        // 📌 Der Fall, der die ganze Aenderung ausgeloest hat: keine der
        // Heimatvariablen gesetzt. Frueher war das Ergebnis
        // `./.config/...`, also je Arbeitsverzeichnis ein anderes.
        assert_eq!(
            ort(&HashMap::new()),
            PathBuf::from(".config/myelith/client.json"),
            "ohne HOME bleibt nur das Arbeitsverzeichnis, und das steht als letzte Wahl da"
        );

        // 📌 **Eine vorhandene Datei gewinnt vor der bevorzugten
        // Stelle.** Ohne das zoege die Datei bei jedem, der
        // `XDG_CONFIG_HOME` setzt, an einen neuen Ort um, und seine
        // Einstellungen waeren stillschweigend weg. Hier steht `HOME`
        // auf einem echten Verzeichnis mit einer echten Datei, und
        // `XDG_CONFIG_HOME` auf einem leeren.
        let alt = heim.path().join(".config/myelith");
        std::fs::create_dir_all(&alt).expect("altes Verzeichnis");
        std::fs::write(alt.join("client.json"), "{}\n").expect("alte Datei");
        u.insert("XDG_CONFIG_HOME", xdg.path().into());
        assert_eq!(ort(&u), alt.join("client.json"), "wer schon eine Datei hat, behaelt sie");

        // Und wenn an beiden Stellen eine liegt, gewinnt die
        // bevorzugte: Wer einmal umgezogen ist, bleibt umgezogen.
        let neu_dir = xdg.path().join("myelith");
        std::fs::create_dir_all(&neu_dir).expect("neues Verzeichnis");
        std::fs::write(neu_dir.join("client.json"), "{}\n").expect("neue Datei");
        assert_eq!(ort(&u), neu_dir.join("client.json"), "liegt an beiden Stellen eine, gewinnt die bevorzugte");

        // ⚑ Unter Windows kommt `APPDATA` vor allem anderen, solange
        // nirgends schon eine Datei liegt; anderswo zaehlt es nicht.
        let appdata = tempfile::tempdir().expect("APPDATA");
        let mut w: HashMap<&str, OsString> = HashMap::new();
        w.insert("APPDATA", appdata.path().into());
        w.insert("HOME", appdata.path().join("heim").into_os_string());
        let erwartet = if cfg!(windows) {
            appdata.path().join("Myelith").join("client.json")
        } else {
            appdata.path().join("heim").join(".config/myelith/client.json")
        };
        assert_eq!(ort(&w), erwartet);
    }

    /// **`standard_wurzel`**: die Umgebung [`ARBEITSORDNER`] hat
    /// Vorrang, aber nur, wenn sie auf ein Verzeichnis zeigt. Eine
    /// eigene Variable, die sonst niemand liest, deshalb reicht ein
    /// eigener Test.
    /// # 📌 Beide Fragen in **einem** Test, und das ist kein Zufall
    ///
    /// Sie standen kurz als zwei da, und dann fiel der zweite aus: Die
    /// **Umgebung ist ein einziger Zustand fuer den ganzen Prozess**,
    /// `cargo test` laeuft nebenlaeufig, und waehrend der eine sie auf
    /// ein Behelfsverzeichnis stellte, raeumte der andere sie weg. Beide
    /// waren fuer sich gruen und zusammen rot.
    ///
    /// ⚑ **Zusammenlegen statt einen Riegel erfinden.** Ein Mutex haette
    /// dasselbe geleistet und die Frage aufgeworfen, wer ihn beim
    /// naechsten Mal noch nimmt; ein Test, der die Reihenfolge selbst in
    /// der Hand hat, wirft sie nicht auf.
    #[test]
    fn standard_wurzel_nimmt_die_umgebung_und_sonst_den_ordner_im_baum() {
        let alt = std::env::var_os(ARBEITSORDNER);

        // 1. Die Umgebung hat Vorrang, wenn sie auf ein Verzeichnis zeigt.
        let d = tempfile::tempdir().expect("Verzeichnis");
        let erwartet = d.path().display().to_string();
        std::env::set_var(ARBEITSORDNER, d.path());
        assert_eq!(
            Einstellungen::standard_wurzel().as_deref(),
            Some(erwartet.as_str()),
            "ein {ARBEITSORDNER}, das auf ein Verzeichnis zeigt, gewinnt"
        );

        // 2. Ein Pfad, der kein Verzeichnis ist, wird uebergangen; dann
        //    faellt die Funktion auf den Ordner im Baum zurueck.
        let datei = d.path().join("keine.txt");
        std::fs::write(&datei, "x").expect("Datei");
        std::env::set_var(ARBEITSORDNER, &datei);
        assert_ne!(
            Einstellungen::standard_wurzel().as_deref(),
            Some(datei.display().to_string().as_str()),
            "eine Datei ist kein Arbeitsordner"
        );

        // 3. Ohne Umgebung der Ordner im Baum, und den gibt es wirklich.
        //
        // 📌 Eine Vorgabe auf einen Ordner, den niemand angelegt hat,
        // ist keine Vorgabe: `standard_wurzel` gibt dann `None`, und der
        // Agent startet ohne Dateiwerkzeuge, ohne dass jemand einen
        // Fehler sieht.
        std::env::remove_var(ARBEITSORDNER);
        let w = myl_local_agent::ort::wurzel().expect("die Wurzel des Repositoriums");
        let o = w.join(ARBEITSORDNER_IM_BAUM);
        assert!(o.is_dir(), "{} fehlt", o.display());
        assert!(
            o.join("README.md").is_file(),
            "der Arbeitsordner hat keine README, und dann weiss niemand, \
             was die Beispieldateien belegen sollen"
        );
        assert_eq!(
            Einstellungen::standard_wurzel(),
            Some(o.display().to_string()),
            "die Vorgabe zeigt nicht auf {}",
            o.display()
        );

        if let Some(v) = alt {
            std::env::set_var(ARBEITSORDNER, v);
        }
    }
}

