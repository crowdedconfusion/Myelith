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
    /// Der Sammelkern im Stapel (`myl_mv_stapel`) und der Kachelkern
    /// (`myl_mm_stapel`).
    Stapel,
    StapelMm,
    StapelMm8,
    StapelMm4,
    StapelMm4p,
    /// Die Aufmerksamkeit in Kacheln (`myl_kachel_*`).
    KachelPunkte,
    KachelExp,
    KachelPv,
    KachelSumme,
    KachelPv4,
    TcPunkte,
    KachelNorm,
    TcPv,
    TcMm8,
    TcMm4,
    TcMm4p,
    TcQ,
    TcX,
    /// Die Aufmerksamkeit ueber die Positionen geteilt (`myl_achtung_*`).
    AchtungPunkte,
    AchtungExp,
    AchtungPv,
    AchtungSumme,
    /// Die Bauart mit vier Stroemen (`myl_strom_*`, `myl_zustand_aus_sig`).
    StromSilu,
    StromTor,
    StromEinspeisen,
    ZustandAusSig,
    /// Die Blockauswahl auf der Karte (`myl_index_*`, `myl_aufmerksamkeit_wahl`).
    IndexVorbereiten,
    IndexWertung,
    IndexWaehlen,
    IndexSammeln,
    AufmerksamkeitWahl,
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
            Wegkern::Stapel => A::Stapel,
            Wegkern::StapelMm => A::StapelMm,
            Wegkern::StapelMm8 => A::StapelMm8,
            Wegkern::StapelMm4 => A::StapelMm4,
            Wegkern::StapelMm4p => A::StapelMm4p,
            Wegkern::KachelPunkte => A::KachelPunkte,
            Wegkern::KachelExp => A::KachelExp,
            Wegkern::KachelPv => A::KachelPv,
            Wegkern::KachelSumme => A::KachelSumme,
            Wegkern::KachelPv4 => A::KachelPv4,
            Wegkern::TcPunkte => A::TcPunkte,
            Wegkern::KachelNorm => A::KachelNorm,
            Wegkern::TcPv => A::TcPv,
            Wegkern::TcMm8 => A::TcMm8,
            Wegkern::TcMm4 => A::TcMm4,
            Wegkern::TcMm4p => A::TcMm4p,
            Wegkern::TcQ => A::TcQ,
            Wegkern::TcX => A::TcX,
            Wegkern::AchtungPunkte => A::AchtungPunkte,
            Wegkern::AchtungExp => A::AchtungExp,
            Wegkern::AchtungPv => A::AchtungPv,
            Wegkern::AchtungSumme => A::AchtungSumme,
            Wegkern::StromSilu => A::StromSilu,
            Wegkern::StromTor => A::StromTor,
            Wegkern::StromEinspeisen => A::StromEinspeisen,
            Wegkern::ZustandAusSig => A::ZustandAusSig,
            Wegkern::IndexVorbereiten => A::IndexVorbereiten,
            Wegkern::IndexWertung => A::IndexWertung,
            Wegkern::IndexWaehlen => A::IndexWaehlen,
            Wegkern::IndexSammeln => A::IndexSammeln,
            Wegkern::AufmerksamkeitWahl => A::AufmerksamkeitWahl,
        }
    }
}

/// **Eine Karte des Kartenwegs.**
#[derive(Clone, Copy)]
pub struct Wegkarte {
    pub(super) karte: &'static treiber::Karte,
}

/// Der Steckbrief einer Karte ([`Wegkarte::steckbrief`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Steckbrief {
    pub nummer: i32,
    pub name: String,
    pub pci: String,
    pub architektur: String,
    /// Speicher der Karte in Byte: ganz (beim Oeffnen gemessen) und frei
    /// (jetzt gemessen; ⚠️ nimmt die Sperre der Karte, also nicht unter ihr
    /// aufrufen).
    pub speicher_ganz: usize,
    pub speicher_frei: usize,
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

    /// Der Wirt wartet, bis `e` erreicht ist (nicht die ganze Karte).
    pub fn ereignis_abwarten(&self, e: usize) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.ereignis_abwarten(e)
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

    /// **Startet einen Stapelkern**: `kern` ist [`Wegkern::Stapel`]
    /// (`myl_mv_stapel`, je Fadengruppe `je_gruppe` Token) oder
    /// [`Wegkern::StapelMm`] (`myl_mm_stapel`, Kacheln zu
    /// [`Wegkarte::MM_TOKEN`] Token); `tabelle` mit `anzahl` Auftraegen und
    /// `bloecke` Fadengruppen in x, je Auftrag in `listen` Anfang und Zahl
    /// seiner Token in `xs` und `auss`, `gruppen_y` Gruppen in y.
    ///
    /// # Safety
    ///
    /// Wie [`Wegkarte::sammel`]; dazu zeigt jede Adresse in `xs` und `auss`
    /// auf eine Eingabe und ein Ziel passender Groesse.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn stapel_in(
        &self,
        strom: usize,
        kern: Wegkern,
        (tabelle, listen, xs, auss): (u64, u64, u64, u64),
        anzahl: usize,
        bloecke: usize,
        je_gruppe: usize,
        gruppen_y: usize,
    ) -> Result<(), String> {
        let ganz = |v: usize| i32::try_from(v).map_err(|_| format!("{v} passt nicht in int32"));
        let y = u32::try_from(gruppen_y).map_err(|_| "zu viele Gruppen in y".to_string())?;
        let (zahlen, gruppe) = match kern {
            Wegkern::Stapel => (vec![ganz(anzahl)?, ganz(bloecke)?, ganz(je_gruppe)?], (32, treiber::SAMMEL_Y)),
            Wegkern::StapelMm | Wegkern::StapelMm8 | Wegkern::StapelMm4 | Wegkern::StapelMm4p => (vec![ganz(anzahl)?, ganz(bloecke)?], (128, 1)),
            Wegkern::TcMm8 | Wegkern::TcMm4 | Wegkern::TcMm4p => (vec![ganz(anzahl)?, ganz(bloecke)?], (256, 1)),
            _ => return Err("kein Stapelkern".into()),
        };
        // SAFETY: vom Aufrufer verbuergt (siehe oben).
        unsafe { self.starten_in(strom, kern, &[tabelle, listen, xs, auss], &zahlen, (ganz(bloecke)? as u32, y), gruppe) }
    }

    /// Wie [`Wegkarte::starten_in`], mit einem Gitter in drei Dimensionen.
    ///
    /// # Safety
    ///
    /// Wie [`Wegkarte::starten_in`].
    pub unsafe fn starten_3d_in(
        &self,
        strom: usize,
        kern: Wegkern,
        adressen: &[u64],
        zahlen: &[i32],
        gitter: (u32, u32, u32),
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.starten_allgemein_z_in(strom, kern.allgemein(), adressen, zahlen, gitter, gruppe)
    }

    /// **Startet die Huelle `<kern>_z`** fuer `token` Token: `tafel` haelt je
    /// Token eine Zeile von `zeile` Werten, die Adressen und Zahlen des
    /// Einzelstarts dieses Tokens (Zahlen mit Vorzeichen auf 64 Bit
    /// erweitert); Gitter und Fadengruppe wie beim Einzelstart.
    ///
    /// # Safety
    ///
    /// Wie [`Wegkarte::starten_in`] fuer jede Zeile.
    pub unsafe fn starten_z_in(
        &self,
        strom: usize,
        kern: Wegkern,
        (tafel, zeile): (u64, usize),
        gitter: (u32, u32),
        token: usize,
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        let z = kern.allgemein().z().ok_or_else(|| format!("{kern:?} hat keine Huelle in z"))?;
        let zeile = i32::try_from(zeile).map_err(|_| "zu lange Zeile".to_string())?;
        let token = u32::try_from(token).map_err(|_| "zu viele Token".to_string())?;
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.starten_allgemein_z_in(strom, z, &[tafel], &[zeile], (gitter.0, gitter.1, token), gruppe)
    }

    /// **Startet den Kern fuer eine Folge** (`<kern>_folge`) ueber `token`
    /// Token der Reihe nach: `tafel` wie bei [`Wegkarte::starten_z_in`],
    /// Gitter und Fadengruppe wie beim Einzelstart.
    ///
    /// # Safety
    ///
    /// Wie [`Wegkarte::starten_in`] fuer jede Zeile.
    pub unsafe fn starten_folge_in(
        &self,
        strom: usize,
        kern: Wegkern,
        (tafel, zeile): (u64, usize),
        gitter: (u32, u32),
        token: usize,
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        let f = kern.allgemein().folge().ok_or_else(|| format!("{kern:?} hat keinen Kern fuer eine Folge"))?;
        let zeile = i32::try_from(zeile).map_err(|_| "zu lange Zeile".to_string())?;
        let token = i32::try_from(token).map_err(|_| "zu viele Token".to_string())?;
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        for (k, gitter, gruppe) in f.folge_starts(gitter, gruppe, token as u32) {
            self.karte.starten_allgemein_in(strom, k, &[tafel], &[zeile, token], gitter, gruppe)?;
        }
        Ok(())
    }

    /// Hat `kern` einen Kern fuer eine Folge?
    pub fn hat_folge(kern: Wegkern) -> bool {
        kern.allgemein().folge().is_some()
    }

    /// **Festgehaltener Speicher des Wirts** fuer [`Wegpuffer::hoch_im_strom`];
    /// `None`, wenn der Treiber das nicht kann (dann synchron hinauf).
    pub fn wirtspuffer(&self, bytes: usize) -> Option<Wirtspuffer> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren().ok()?;
        let zeiger = self.karte.wirt_neu(bytes)?;
        Some(Wirtspuffer { karte: self.karte, zeiger, bytes })
    }

    /// **Beginnt die Aufnahme** des Stroms `strom` (CUDA Graph); `false`,
    /// wenn der Treiber das nicht kann. Beenden mit
    /// [`Wegkarte::aufnahme_beenden`], im selben Strom.
    pub fn aufnahme_beginnen(&self, strom: usize) -> Result<bool, String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.aufnahme_beginnen(strom)
    }

    pub fn aufnahme_beenden(&self, strom: usize) -> Result<Weggraph, String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        let (graph, instanz) = self.karte.aufnahme_beenden(strom)?;
        Ok(Weggraph { karte: self.karte, graph, instanz })
    }

    /// Hat `kern` eine Huelle in z?
    pub fn hat_z(kern: Wegkern) -> bool {
        kern.allgemein().z().is_some()
    }

    /// **Was die Karte ist** (Ressourcenverteiler, 2026-12-14): Nummer,
    /// Name, PCI-Adresse, Architektur, Speicher ganz und frei beim Oeffnen.
    pub fn steckbrief(&self) -> Steckbrief {
        Steckbrief {
            nummer: self.karte.nummer,
            name: self.karte.name.clone(),
            pci: self.karte.pci.clone(),
            architektur: self.karte.architektur.clone(),
            speicher_ganz: self.karte.speicher.1,
            speicher_frei: self.karte.speicher_jetzt().0,
        }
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

    /// Zeilen und Token je Fadengruppe des Kachelkerns (`MM_ZEILEN`,
    /// `MM_TOKEN` in `kerne.cu`).
    pub const MM_ZEILEN: usize = 64;
    pub const MM_TOKEN: usize = 16;

    /// Zeilen und Token je Fadengruppe der Matrizen auf den Tensor Cores
    /// (`TCM_ZEILEN`, `TCM_TOKEN` in `kerne.cu`).
    pub const TC_ZEILEN: usize = 128;
    pub const TC_TOKEN: usize = 32;

    /// Fadengruppen eines Auftrags auf den Tensor Cores (`myl_tc_mm*`); das
    /// up eines Paars hat keine.
    pub fn tc_bloecke(zeilen: usize, art: i32) -> usize {
        if art & 0x800 != 0 {
            return 0;
        }
        zeilen.div_ceil(Self::TC_ZEILEN)
    }

    /// Fadengruppen eines Auftrags im Kachelkern (`myl_mm_stapel`); das up
    /// eines Paars hat keine.
    pub fn mm_bloecke(zeilen: usize, art: i32) -> usize {
        if art & 0x800 != 0 {
            return 0;
        }
        zeilen.div_ceil(Self::MM_ZEILEN)
    }
}

/// **Ein Puffer auf einer Karte**, freigegeben beim Verwerfen.
pub struct Wegpuffer {
    karte: &'static treiber::Karte,
    zeiger: treiber::Zeiger,
    bytes: usize,
}

/// **Ein aufgenommener Ablauf** (CUDA Graph), freigegeben beim Verwerfen.
pub struct Weggraph {
    karte: &'static treiber::Karte,
    graph: usize,
    instanz: usize,
}

impl std::fmt::Debug for Weggraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Weggraph({})", self.karte.name)
    }
}

impl Weggraph {
    /// Startet den Ablauf im Strom `strom`.
    pub fn starten(&self, strom: usize) -> Result<(), String> {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        self.karte.graph_starten(self.instanz, strom)
    }
}

impl Drop for Weggraph {
    fn drop(&mut self) {
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if self.karte.aktivieren().is_ok() {
            self.karte.graph_freigeben(self.graph, self.instanz);
        }
    }
}

/// **Festgehaltener Speicher des Wirts** fuer das Hinauf im Strom
/// ([`Wegpuffer::hoch_im_strom`]), freigegeben beim Verwerfen.
pub struct Wirtspuffer {
    karte: &'static treiber::Karte,
    zeiger: usize,
    bytes: usize,
}

impl std::fmt::Debug for Wirtspuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Wirtspuffer({} Byte)", self.bytes)
    }
}

impl Wirtspuffer {
    /// Schreibt `daten` ab `versatz`.
    ///
    /// # Safety
    ///
    /// Keine Kopie im Strom liest diesen Bereich noch (sie ist ausgefuehrt,
    /// etwa weil die Karte seitdem gewartet hat).
    pub unsafe fn schreiben(&mut self, versatz: usize, daten: &[u8]) -> Result<(), String> {
        if versatz + daten.len() > self.bytes {
            return Err(format!("{} Byte ab {versatz} passen nicht in {}", daten.len(), self.bytes));
        }
        // SAFETY: Der Bereich liegt im belegten Puffer (oben geprueft), und
        // laut Aufrufer liest ihn gerade keine Kopie.
        unsafe { std::ptr::copy_nonoverlapping(daten.as_ptr(), (self.zeiger + versatz) as *mut u8, daten.len()) };
        Ok(())
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

impl Drop for Wirtspuffer {
    fn drop(&mut self) {
        self.karte.wirt_frei(self.zeiger);
    }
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

    /// **Kopiert `n` Byte ab `w_versatz` des Wirtspuffers `w` im Strom
    /// `strom` an `versatz`**, ohne den Wirt anzuhalten; die Kopie reiht sich
    /// zwischen die Kerne dieses Stroms.
    ///
    /// # Safety
    ///
    /// Der Bereich des Wirtspuffers bleibt unveraendert, bis der Strom die
    /// Kopie ausgefuehrt hat, und `w` lebt so lange.
    pub unsafe fn hoch_im_strom(&self, strom: usize, versatz: usize, w: &Wirtspuffer, w_versatz: usize, n: usize) -> Result<(), String> {
        if versatz + n > self.bytes || w_versatz + n > w.bytes {
            return Err(format!("{n} Byte passen nicht ({versatz} in {}, {w_versatz} in {})", self.bytes, w.bytes));
        }
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        // SAFETY: Bereiche oben geprueft; das Uebrige verbuergt der Aufrufer.
        unsafe { self.karte.hoch_im_strom(strom, self.zeiger + versatz as u64, (w.zeiger + w_versatz) as *const u8, n) }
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

    /// **Legt andere Gewichte derselben Form in diesen Platz** (Tausch der
    /// Experten im Betrieb): dieselbe Art, dieselben Masse und Byte, sonst ein
    /// Fehler und nichts geschrieben. Wartet, bis die Kopie auf der Karte
    /// ist.
    ///
    /// ⚠️ Der Aufrufer verbuergt, dass gerade kein Kern diesen Platz liest.
    pub fn ueberschreiben(&self, w: super::Gewichte<'_>, zeilen: usize, spalten: usize) -> Result<(), String> {
        if zeilen != self.zeilen || spalten != self.spalten {
            return Err(format!("{zeilen} x {spalten} passt nicht in {} x {}", self.zeilen, self.spalten));
        }
        let teile: Vec<(super::treiber::Zeiger, &[u8])> = match (&self.art, w) {
            (super::Dauerart::Int8 { w: z }, super::Gewichte::Int8(g)) => vec![(*z, super::bytes_i8(g))],
            (super::Dauerart::Vierbit { codes, gitter }, super::Gewichte::Vierbit { codes: c, gitter: g }) => vec![(*codes, c), (*gitter, g)],
            _ => return Err("die Art der Gewichte passt nicht zum Platz".into()),
        };
        let bytes: usize = teile.iter().map(|(_, d)| d.len()).sum();
        if bytes != self.bytes {
            return Err(format!("{bytes} Byte passen nicht in {}", self.bytes));
        }
        let _sperre = self.karte.sperre.lock().unwrap_or_else(|e| e.into_inner());
        self.karte.aktivieren()?;
        for (z, d) in teile {
            self.karte.hoch(z, d)?;
        }
        Ok(())
    }
}
