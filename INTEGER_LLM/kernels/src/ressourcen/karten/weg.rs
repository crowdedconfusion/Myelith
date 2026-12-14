//! **Der Kartenweg: die Schnittstelle fuer die Laufzeit** (12.99i, Stufe 2b,
//! 2026-12-13).
//!
//! Die Laufzeit kennt das Modell und reiht je Token alle Kerne einer Ebene
//! auf einer Karte ein, ohne zwischendurch zu warten; erst am Ende wird
//! einmal abgeglichen. Dafuer gibt es hier Puffer auf der Karte, das
//! Einreihen der Kerne und die Auftragstabelle des Sammelkerns. Was jeder
//! Kern rechnet und an welcher Funktion der CPU er gemessen wird, steht in
//! `kerne.cu` und `kartenweg_proben.rs`.
//!
//! ⛔️ **Das Einreihen ist `unsafe`**: Ein Kern liest und schreibt, wohin seine
//! Adressen zeigen. Der Aufrufer verbuergt, dass sie in lebende Puffer
//! derselben Karte zeigen und gross genug sind ([`Wegpuffer::adresse`] prueft
//! den Versatz, nicht die Laenge, die ein Kern daraus liest).

use super::treiber;

pub use super::Sammelauftrag as Wegauftrag;

/// Die Kerne des Kartenwegs (dieselben wie in den Proben).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wegkern {
    Zustandsschritt,
    Rmsnorm,
    Residual,
    SiluProdukt,
    Tor,
    Faltung,
    ZustandVor,
    Umskalieren,
    Router,
    Mischen,
    Rope,
    Kopieren,
    Aufmerksamkeit,
    ResidualNorm,
    ZustandSpalten,
    ZustandAus,
    ZustandVorbereiten,
    AchtungVorbereiten,
    MischenTeil,
    Sammel,
    /// Der Kopf in 12 Bit (`myl_kopf12`).
    Kopf12,
}

impl Wegkern {
    fn allgemein(self) -> treiber::Allgemein {
        use treiber::Allgemein as A;
        match self {
            Wegkern::Zustandsschritt => A::Zustandsschritt,
            Wegkern::Rmsnorm => A::Rmsnorm,
            Wegkern::Residual => A::Residual,
            Wegkern::SiluProdukt => A::SiluProdukt,
            Wegkern::Tor => A::Tor,
            Wegkern::Faltung => A::Faltung,
            Wegkern::ZustandVor => A::ZustandVor,
            Wegkern::Umskalieren => A::Umskalieren,
            Wegkern::Router => A::Router,
            Wegkern::Mischen => A::Mischen,
            Wegkern::Rope => A::Rope,
            Wegkern::Kopieren => A::Kopieren,
            Wegkern::Aufmerksamkeit => A::Aufmerksamkeit,
            Wegkern::ResidualNorm => A::ResidualNorm,
            Wegkern::ZustandSpalten => A::ZustandSpalten,
            Wegkern::ZustandAus => A::ZustandAus,
            Wegkern::ZustandVorbereiten => A::ZustandVorbereiten,
            Wegkern::AchtungVorbereiten => A::AchtungVorbereiten,
            Wegkern::MischenTeil => A::MischenTeil,
            Wegkern::Sammel => A::Sammel,
            Wegkern::Kopf12 => A::Kopf12,
        }
    }
}

/// **Eine Karte des Kartenwegs.**
#[derive(Clone, Copy)]
pub struct Wegkarte {
    pub(super) karte: &'static treiber::Karte,
}

impl std::fmt::Debug for Wegkarte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wegkarte({})", self.karte.name)
    }
}

impl Wegkarte {
    /// Dieselbe Karte?
    pub fn gleich(&self, andere: &Wegkarte) -> bool {
        std::ptr::eq(self.karte, andere.karte)
    }

    /// **Ein Puffer von `bytes` Bytes** auf dieser Karte, mit Nullen.
    pub fn puffer(&self, bytes: usize) -> Result<Wegpuffer, String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        let n = bytes.max(8);
        let zeiger = self.karte.belegen(n)?;
        let p = Wegpuffer { karte: self.karte, zeiger, bytes: n };
        self.karte.hoch(zeiger, &vec![0u8; n])?;
        Ok(p)
    }

    /// Wartet, bis alles auf dieser Karte fertig ist.
    pub fn warten(&self) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.warten()
    }

    /// **Reiht einen Kern ein**, ohne zu warten: Adressen und Zahlen in der
    /// Reihenfolge seiner Signatur.
    ///
    /// # Safety
    ///
    /// Jede Adresse zeigt in einen lebenden Puffer dieser Karte, gross genug
    /// fuer das, was der Kern mit diesen Zahlen liest und schreibt.
    pub unsafe fn starten(
        &self,
        kern: Wegkern,
        adressen: &[u64],
        zahlen: &[i32],
        gitter: (u32, u32),
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.starten_allgemein(kern.allgemein(), adressen, zahlen, gitter, gruppe)
    }

    /// **Reiht den Sammelkern ein** ueber `anzahl` Auftraege bei `tabelle`
    /// mit zusammen `bloecke` Fadengruppen.
    ///
    /// # Safety
    ///
    /// Die Tabelle und jede Adresse darin zeigen in lebende Puffer dieser
    /// Karte, wie bei [`Wegkarte::starten`].
    pub unsafe fn sammel(&self, tabelle: u64, anzahl: usize, bloecke: usize) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.starten_sammel(tabelle, anzahl, bloecke)
    }

    /// Gibt ein Ereignis aus [`Wegkarte::ereignis_anlegen`] frei.
    pub fn ereignis_freigeben(&self, e: usize) {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if self.karte.aktivieren().is_ok() {
            self.karte.ereignis_freigeben(e);
        }
    }

    /// **Erlaubt Kernen dieser Karte den Speicher von `andere`** (ueber
    /// NVLink oder PCIe); danach duerfen Adressen der anderen Karte in Kernen
    /// dieser Karte stehen.
    pub fn fremdzugriff(&self, andere: &Wegkarte) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.fremdzugriff(andere.karte)
    }

    /// Ein wiederverwendbares Ereignis dieser Karte.
    pub fn ereignis_anlegen(&self) -> Result<usize, String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.ereignis_anlegen()
    }

    /// Setzt das Ereignis `e` (dieser Karte) in den Strom `strom` (0: der
    /// alte Standardstrom, sonst aus [`Wegkarte::strom`]).
    pub fn ereignis_setzen(&self, e: usize, strom: usize) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.ereignis_setzen(e, strom)
    }

    /// Der Strom `strom` dieser Karte wartet auf `e` (auch das einer anderen
    /// Karte), ohne den Wirt anzuhalten.
    pub fn warte_auf(&self, e: usize, strom: usize) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.warte_auf(e, strom)
    }

    /// **Der Strom `nr` (0 oder 1) dieser Karte**, nicht blockierend; fuer
    /// [`Wegkarte::starten_in`] und Ereignisse. Vor dem Lesen von Ergebnissen
    /// wartet der Aufrufer mit [`Wegkarte::warten`].
    pub fn strom(&self, nr: usize) -> Result<usize, String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.strom(nr)
    }

    /// Wie [`Wegkarte::starten`], im Strom `strom`.
    ///
    /// # Safety
    ///
    /// Wie [`Wegkarte::starten`].
    pub unsafe fn starten_in(
        &self,
        strom: usize,
        kern: Wegkern,
        adressen: &[u64],
        zahlen: &[i32],
        gitter: (u32, u32),
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.starten_allgemein_in(strom, kern.allgemein(), adressen, zahlen, gitter, gruppe)
    }

    /// Wie [`Wegkarte::sammel`], im Strom `strom`.
    ///
    /// # Safety
    ///
    /// Wie [`Wegkarte::sammel`].
    pub unsafe fn sammel_in(&self, strom: usize, tabelle: u64, anzahl: usize, bloecke: usize) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.starten_sammel_in(strom, tabelle, anzahl, bloecke)
    }

    /// Alle Karten, die rechnen duerfen.
    pub fn alle() -> Vec<Wegkarte> {
        super::verbund().karten.iter().filter(|k| k.darf_rechnen()).map(|karte| Wegkarte { karte }).collect()
    }

    /// Fadengruppen eines Auftrags im Sammelkern.
    ///
    /// Das up eines Paars (Merkbit 0x800) hat keine eigenen Gruppen; die des
    /// gate davor rechnen es mit (`sammel_gruppe` in `kerne.cu`).
    pub fn bloecke(zeilen: usize, art: i32, spalten: usize) -> usize {
        if art & 0x800 != 0 {
            return 0;
        }
        zeilen.div_ceil(treiber::sammel_zeilen(art, spalten))
    }
}

/// **Ein Puffer auf einer Karte**, freigegeben beim Verwerfen.
pub struct Wegpuffer {
    karte: &'static treiber::Karte,
    zeiger: treiber::Zeiger,
    bytes: usize,
}

impl std::fmt::Debug for Wegpuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wegpuffer({} Byte)", self.bytes)
    }
}

impl Wegpuffer {
    /// Die Adresse `versatz` Bytes hinter dem Anfang.
    ///
    /// # Panics
    ///
    /// Wenn der Versatz hinter dem Puffer liegt.
    pub fn adresse(&self, versatz: usize) -> u64 {
        assert!(versatz <= self.bytes, "Versatz {versatz} hinter {} Byte", self.bytes);
        self.zeiger + versatz as u64
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Kopiert `daten` ab `versatz` hinauf (wartet, bis die Karte davor fertig ist).
    pub fn hoch(&self, versatz: usize, daten: &[u8]) -> Result<(), String> {
        if versatz + daten.len() > self.bytes {
            return Err(format!("{} Byte ab {versatz} passen nicht in {}", daten.len(), self.bytes));
        }
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.hoch(self.zeiger + versatz as u64, daten)
    }

    /// Kopiert ab `versatz` herunter (wartet, bis die Karte davor fertig ist).
    pub fn runter(&self, versatz: usize, ziel: &mut [u8]) -> Result<(), String> {
        if versatz + ziel.len() > self.bytes {
            return Err(format!("{} Byte ab {versatz} liegen nicht in {}", ziel.len(), self.bytes));
        }
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.runter(ziel, self.zeiger + versatz as u64)
    }
}

impl Drop for Wegpuffer {
    fn drop(&mut self) {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if self.karte.aktivieren().is_ok() {
            self.karte.freigeben(self.zeiger);
        }
    }
}

impl super::Dauermatrix {
    /// **Die Vorlage eines Auftrags** fuer den Sammelkern: Art, Gewichte,
    /// Hilfe und Masse; Eingabe, Abstaende, Ausgabe und erste Fadengruppe
    /// setzt der Aufrufer.
    pub fn wegauftrag(&self) -> Wegauftrag {
        let (art, w, hilf) = match self.art {
            super::Dauerart::Int8 { w } => (0, w, 0),
            super::Dauerart::Ternaer { muster, betraege } => (1, muster, betraege),
            super::Dauerart::Vierbit { codes, gitter } => (2, codes, gitter),
        };
        Wegauftrag {
            w,
            hilf,
            x: 0,
            abstaende: 0,
            aus: 0,
            zeilen: self.zeilen as i32,
            spalten: self.spalten as i32,
            art,
            block0: 0,
        }
    }

    /// Die Karte, auf der die Matrix liegt.
    pub fn wegkarte(&self) -> Wegkarte {
        Wegkarte { karte: self.karte }
    }
}
