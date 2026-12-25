//! **Die Anbindung an die Treiber**: CUDA ueber den Treiber und NVRTC,
//! ROCm ueber HIP und hiprtc, beide zur Laufzeit geladen ([`super::lader`]).
//!
//! # ⚑ Zwei Hersteller, eine Schnittstelle
//!
//! Beide Seiten brauchen dasselbe: eine Karte waehlen, Speicher belegen,
//! hin und her kopieren, eine Quelle uebersetzen, einen Kern starten,
//! warten. Die Funktionen heissen verschieden und haben fast dieselben
//! Signaturen. [`Karte`] verbirgt den Unterschied; alles darueber kennt nur
//! sie.
//!
//! # ⚑ Was hier nicht gebraucht wird
//!
//! Keine Laufzeitbibliothek (`libcudart`), keine Rechenbibliotheken
//! (cuBLAS, rocBLAS): Sie rechnen in Gleitkomma oder auf Tensor Cores, und
//! beides schliesst der Determinismus-Vertrag aus. Gebraucht werden nur der
//! Treiber und der Uebersetzer zur Laufzeit.
//!
//! # ⚠️ Ungeprueft ohne Hardware
//!
//! Auf der Entwicklungsmaschine gibt es keine dieser Karten. Die Signaturen
//! sind gegen die oeffentlichen Kopfdateien geschrieben; ob sie tragen, sagt
//! erst die Selbstpruefung auf einer Karte ([`super::Verbund`]). Scheitert
//! sie, rechnet die CPU.

use std::ffi::{c_char, c_int, c_uint, c_void};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use super::lader::{text, Bibliothek};

/// Die Quelle der Kerne, im Baum als eigene Datei, damit sie lesbar bleibt
/// und der Gleitkomma-Audit sie findet.
pub(super) const QUELLE: &str = include_str!("kerne.cu");

/// Das Kachelmass, wie in `kerne.cu`.
pub(super) const KACHEL_ZEILEN: usize = 64;
pub(super) const KACHEL_EINGABEN: usize = 16;
const FAEDEN_X: u32 = 16;
const FAEDEN_Y: u32 = 16;
/// Das Raster des Kopfs (`kerne.cu`, `KOPF_ZEILEN`, `KOPF_BAHNEN`).
pub(super) const KOPF_ZEILEN: usize = 8;
const KOPF_BAHNEN: u32 = 32;
/// Wie `MV_ZEILEN`, `MV_BAHNEN` und `MV_GRUPPE_Y` in `kerne.cu`: eine
/// Fadengruppe zu 32 x 8 Faeden deckt 32 Zeilen.
pub(super) const MV_ZEILEN: usize = 8;
/// **Zeilen je Fadengruppe des Sammelkerns**, wie `sammel_zeilen` in
/// `kerne.cu`: 2 x 8 Warps, je Warp 32 / L Zeilen zugleich, L Bahnen je Zeile
/// nach der Zahl der Woerter einer Zeile (`art` 0 int8, 1 ternaer, 2 vier Bit).
pub(super) fn sammel_zeilen(art: i32, spalten: usize) -> usize {
    // Spaltenteilung (Merkbit 0x1000): eine Zeile je Fadengruppe.
    if art & 0x1000 != 0 {
        return 1;
    }
    // Ohne Merkbits (0x100: Teilsummen).
    let bytes = match art & 0xff {
        0 => spalten,
        1 => spalten / 4,
        _ => spalten / 2,
    };
    let worte = bytes / 4;
    let bahnen = if worte >= 256 {
        32
    } else if worte >= 128 {
        16
    } else {
        8
    };
    sammel_je(art, worte) * SAMMEL_Y as usize * (32 / bahnen)
}

/// Zeilen je Warp im Sammelkern nacheinander: lange Zeilen eine (mehr
/// Fadengruppen, mehr Ladevorgaenge zugleich), kurze zwei. Dieselbe Regel
/// steht in `kerne.cu` (`sammel_je`).
fn sammel_je(art: i32, worte: usize) -> usize {
    // Lange Zeilen eine Zeile je Warp, sonst und bei einem Paar (Merkbit
    // 0x400) zwei (`sammel_je` in `kerne.cu`).
    if art & 0x400 == 0 && worte >= 512 {
        1
    } else {
        2
    }
}
const MV_BAHNEN: u32 = 32;
const MV_GRUPPE_Y: u32 = 8;
/// Warps je Fadengruppe des Sammelkerns (wie `SAMMEL_Y` in `kerne.cu`).
pub(super) const SAMMEL_Y: u32 = 4;

/// Wer die Karte gebaut hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hersteller {
    /// CUDA.
    Nvidia,
    /// ROCm, also HIP.
    Amd,
}

impl Hersteller {
    /// Der Name des Rechenwegs, wie ihn `rechenpfad` und `run.sh` kennen.
    pub fn rechenweg(self) -> &'static str {
        match self {
            Hersteller::Nvidia => "cuda",
            Hersteller::Amd => "rocm",
        }
    }
}

/// Eine Adresse im Speicher der Karte.
pub(super) type Zeiger = u64;

type Ergebnis = c_int;

/// Die Funktionen von CUDA (Treiber und NVRTC).
struct Cuda {
    init: unsafe extern "C" fn(c_uint) -> Ergebnis,
    anzahl: unsafe extern "C" fn(*mut c_int) -> Ergebnis,
    geraet: unsafe extern "C" fn(*mut c_int, c_int) -> Ergebnis,
    name: unsafe extern "C" fn(*mut c_char, c_int, c_int) -> Ergebnis,
    pci: unsafe extern "C" fn(*mut c_char, c_int, c_int) -> Ergebnis,
    merkmal: unsafe extern "C" fn(*mut c_int, c_int, c_int) -> Ergebnis,
    kontext_halten: unsafe extern "C" fn(*mut *mut c_void, c_int) -> Ergebnis,
    kontext_setzen: unsafe extern "C" fn(*mut c_void) -> Ergebnis,
    modul_laden: unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> Ergebnis,
    funktion: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *const c_char) -> Ergebnis,
    belegen: unsafe extern "C" fn(*mut u64, usize) -> Ergebnis,
    freigeben: unsafe extern "C" fn(u64) -> Ergebnis,
    hoch: unsafe extern "C" fn(u64, *const c_void, usize) -> Ergebnis,
    runter: unsafe extern "C" fn(*mut c_void, u64, usize) -> Ergebnis,
    starten: unsafe extern "C" fn(
        *mut c_void,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> Ergebnis,
    warten: unsafe extern "C" fn() -> Ergebnis,
    fehlertext: unsafe extern "C" fn(Ergebnis, *mut *const c_char) -> Ergebnis,
    speicher: unsafe extern "C" fn(*mut usize, *mut usize) -> Ergebnis,
    /// Ereignisse in den Stroemen (Kartenweg, 2026-12-13).
    ereignis_anlegen: Option<unsafe extern "C" fn(*mut *mut c_void, c_uint) -> Ergebnis>,
    ereignis_setzen: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> Ergebnis>,
    ereignis_loeschen: Option<unsafe extern "C" fn(*mut c_void) -> Ergebnis>,
    /// Der Wirt wartet auf ein Ereignis (Stromweg, 2026-12-15).
    ereignis_abwarten: Option<unsafe extern "C" fn(*mut c_void) -> Ergebnis>,
    /// Zwei Karten: Zugriff auf den Speicher der anderen und Warten auf ein
    /// Ereignis einer anderen Karte im eigenen Strom.
    fremdzugriff: Option<unsafe extern "C" fn(*mut c_void, c_uint) -> Ergebnis>,
    strom_wartet: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, c_uint) -> Ergebnis>,
    strom_anlegen: Option<unsafe extern "C" fn(*mut *mut c_void, c_uint) -> Ergebnis>,
    /// Festgehaltener Speicher des Wirts (schnelleres Herunterladen).
    wirt_belegen: Option<unsafe extern "C" fn(*mut *mut c_void, usize) -> Ergebnis>,
    wirt_freigeben: Option<unsafe extern "C" fn(*mut c_void) -> Ergebnis>,
    /// Hinauf im Strom, ohne den Wirt anzuhalten (aus festgehaltenem Speicher).
    hoch_async: Option<unsafe extern "C" fn(u64, *const c_void, usize, *mut c_void) -> Ergebnis>,
    /// Nullen auf der Karte (`cuMemsetD8_v2`), ohne einen Puffer voller
    /// Nullen hinaufzuladen.
    nullen: Option<unsafe extern "C" fn(u64, u8, usize) -> Ergebnis>,
    /// CUDA Graph: Aufnahme eines Stroms, Instanz, Start, Freigabe.
    aufnahme_beginnen: Option<unsafe extern "C" fn(*mut c_void, c_uint) -> Ergebnis>,
    aufnahme_beenden: Option<unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> Ergebnis>,
    graph_instanz: Option<unsafe extern "C" fn(*mut *mut c_void, *mut c_void, u64) -> Ergebnis>,
    graph_starten: Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> Ergebnis>,
    graph_instanz_frei: Option<unsafe extern "C" fn(*mut c_void) -> Ergebnis>,
    graph_frei: Option<unsafe extern "C" fn(*mut c_void) -> Ergebnis>,
    rtc: Rtc,
}

/// Die Funktionen von HIP und hiprtc.
struct Hip {
    init: unsafe extern "C" fn(c_uint) -> Ergebnis,
    anzahl: unsafe extern "C" fn(*mut c_int) -> Ergebnis,
    geraet_setzen: unsafe extern "C" fn(c_int) -> Ergebnis,
    name: unsafe extern "C" fn(*mut c_char, c_int, c_int) -> Ergebnis,
    pci: unsafe extern "C" fn(*mut c_char, c_int, c_int) -> Ergebnis,
    /// `hipGetDevicePropertiesR0600` oder aeltere Fassung, nur fuer den
    /// Architekturnamen, siehe [`hip_architektur`].
    eigenschaften: Option<unsafe extern "C" fn(*mut c_void, c_int) -> Ergebnis>,
    modul_laden: unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> Ergebnis,
    funktion: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *const c_char) -> Ergebnis,
    belegen: unsafe extern "C" fn(*mut *mut c_void, usize) -> Ergebnis,
    freigeben: unsafe extern "C" fn(*mut c_void) -> Ergebnis,
    hoch: unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> Ergebnis,
    runter: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> Ergebnis,
    starten: unsafe extern "C" fn(
        *mut c_void,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        c_uint,
        *mut c_void,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> Ergebnis,
    warten: unsafe extern "C" fn() -> Ergebnis,
    fehlertext: unsafe extern "C" fn(Ergebnis) -> *const c_char,
    speicher: unsafe extern "C" fn(*mut usize, *mut usize) -> Ergebnis,
    rtc: Rtc,
}

/// Der Uebersetzer zur Laufzeit; NVRTC und hiprtc haben dieselbe Form.
struct Rtc {
    anlegen: unsafe extern "C" fn(
        *mut *mut c_void,
        *const c_char,
        *const c_char,
        c_int,
        *const *const c_char,
        *const *const c_char,
    ) -> Ergebnis,
    uebersetzen: unsafe extern "C" fn(*mut c_void, c_int, *const *const c_char) -> Ergebnis,
    protokoll_groesse: unsafe extern "C" fn(*mut c_void, *mut usize) -> Ergebnis,
    protokoll: unsafe extern "C" fn(*mut c_void, *mut c_char) -> Ergebnis,
    /// Maschinencode (CUBIN bzw. Codeobjekt), falls vorhanden.
    code_groesse: Option<unsafe extern "C" fn(*mut c_void, *mut usize) -> Ergebnis>,
    code: Option<unsafe extern "C" fn(*mut c_void, *mut c_char) -> Ergebnis>,
    /// Nur NVRTC: PTX, der Rueckfall, wenn es kein CUBIN gibt.
    ptx_groesse: Option<unsafe extern "C" fn(*mut c_void, *mut usize) -> Ergebnis>,
    ptx: Option<unsafe extern "C" fn(*mut c_void, *mut c_char) -> Ergebnis>,
    loeschen: unsafe extern "C" fn(*mut *mut c_void) -> Ergebnis,
    fehlertext: unsafe extern "C" fn(Ergebnis) -> *const c_char,
    /// Nur fuer Meldungen.
    bibliothek: String,
}

/// Eine geladene Herstellerschnittstelle.
enum Schnittstelle {
    Cuda(Cuda),
    Hip(Hip),
    /// ⚑ Die nachgebildete Karte (`super::nachbaukarte`): Speicher im
    /// Hauptspeicher, Kerne auf der CPU. Nur ueber `MYL_GPU_NACHBAU`.
    Nachbau,
}

/// Die eine Schnittstelle aller nachgebildeten Karten.
static NACHBAU: Schnittstelle = Schnittstelle::Nachbau;

// SAFETY: Nur Funktionszeiger in Bibliotheken, die nie geschlossen werden.
unsafe impl Send for Schnittstelle {}
unsafe impl Sync for Schnittstelle {}

/// CUDA-Merkmale, wie in `cuda.h`.
const MERKMAL_MULTIPROZESSOREN: c_int = 16;
const MERKMAL_FAEHIGKEIT_HAUPT: c_int = 75;
const MERKMAL_FAEHIGKEIT_NEBEN: c_int = 76;

/// **Wo die Bibliotheken liegen koennen.** Erst eine ausdrueckliche
/// Angabe, dann die gewoehnlichen Namen, die der Lader des Systems sucht.
///
/// ⚑ **Keine festen Pfade.** ROCm liegt meist unter `$ROCM_PATH/lib`; der
/// Pfad kommt aus der Umgebung, die ROCm selbst setzt. NVRTC aus `pip`
/// (`nvidia-cuda-nvrtc-cu12`) liegt in einem Python-Verzeichnis; dafuer
/// gibt es `MYL_NVRTC`.
fn namen(umgebung: &str, unix: &[&str], windows: &[&str], rocm_lib: Option<&str>) -> Vec<String> {
    let mut n = Vec::new();
    if let Ok(p) = std::env::var(umgebung) {
        if !p.trim().is_empty() {
            n.push(p);
        }
    }
    if let (Some(datei), Ok(wurzel)) = (rocm_lib, std::env::var("ROCM_PATH")) {
        n.push(
            std::path::Path::new(&wurzel)
                .join("lib")
                .join(datei)
                .display()
                .to_string(),
        );
    }
    let liste = if cfg!(windows) { windows } else { unix };
    n.extend(liste.iter().map(|s| s.to_string()));
    n
}

/// Haelt eine Bibliothek fuer den ganzen Prozess offen.
fn behalten(b: Bibliothek) -> &'static Bibliothek {
    Box::leak(Box::new(b))
}

macro_rules! hole {
    ($b:expr, $name:literal) => {
        // SAFETY: Die Signatur des Feldes ist die aus der Kopfdatei des
        // Herstellers.
        unsafe { $b.symbol($name)? }
    };
}

macro_rules! vielleicht {
    ($b:expr, $name:literal) => {
        // SAFETY: wie `hole!`; fehlt das Symbol, gibt es den Weg nicht.
        unsafe { $b.symbol($name).ok() }
    };
}

fn cuda_laden() -> Result<Cuda, String> {
    let t = behalten(Bibliothek::oeffnen(&namen(
        "MYL_CUDA_TREIBER",
        &["libcuda.so.1", "libcuda.so"],
        &["nvcuda.dll"],
        None,
    ))?);
    let r = behalten(Bibliothek::oeffnen(&namen(
        "MYL_NVRTC",
        &[
            "libnvrtc.so",
            "libnvrtc.so.13",
            "libnvrtc.so.12",
            "libnvrtc.so.11.2",
        ],
        &[
            "nvrtc64_130_0.dll",
            "nvrtc64_120_0.dll",
            "nvrtc64_112_0.dll",
        ],
        None,
    ))?);
    Ok(Cuda {
        init: hole!(t, "cuInit"),
        anzahl: hole!(t, "cuDeviceGetCount"),
        geraet: hole!(t, "cuDeviceGet"),
        name: hole!(t, "cuDeviceGetName"),
        pci: hole!(t, "cuDeviceGetPCIBusId"),
        merkmal: hole!(t, "cuDeviceGetAttribute"),
        kontext_halten: hole!(t, "cuDevicePrimaryCtxRetain"),
        kontext_setzen: hole!(t, "cuCtxSetCurrent"),
        modul_laden: hole!(t, "cuModuleLoadData"),
        funktion: hole!(t, "cuModuleGetFunction"),
        belegen: hole!(t, "cuMemAlloc_v2"),
        freigeben: hole!(t, "cuMemFree_v2"),
        hoch: hole!(t, "cuMemcpyHtoD_v2"),
        runter: hole!(t, "cuMemcpyDtoH_v2"),
        starten: hole!(t, "cuLaunchKernel"),
        warten: hole!(t, "cuCtxSynchronize"),
        fehlertext: hole!(t, "cuGetErrorString"),
        speicher: hole!(t, "cuMemGetInfo_v2"),
        ereignis_anlegen: vielleicht!(t, "cuEventCreate"),
        ereignis_setzen: vielleicht!(t, "cuEventRecord"),
        ereignis_loeschen: vielleicht!(t, "cuEventDestroy_v2"),
        ereignis_abwarten: vielleicht!(t, "cuEventSynchronize"),
        fremdzugriff: vielleicht!(t, "cuCtxEnablePeerAccess"),
        strom_wartet: vielleicht!(t, "cuStreamWaitEvent"),
        strom_anlegen: vielleicht!(t, "cuStreamCreate"),
        wirt_belegen: vielleicht!(t, "cuMemAllocHost_v2"),
        wirt_freigeben: vielleicht!(t, "cuMemFreeHost"),
        hoch_async: vielleicht!(t, "cuMemcpyHtoDAsync_v2"),
        nullen: vielleicht!(t, "cuMemsetD8_v2"),
        aufnahme_beginnen: vielleicht!(t, "cuStreamBeginCapture_v2"),
        aufnahme_beenden: vielleicht!(t, "cuStreamEndCapture"),
        graph_instanz: vielleicht!(t, "cuGraphInstantiateWithFlags"),
        graph_starten: vielleicht!(t, "cuGraphLaunch"),
        graph_instanz_frei: vielleicht!(t, "cuGraphExecDestroy"),
        graph_frei: vielleicht!(t, "cuGraphDestroy"),
        rtc: Rtc {
            anlegen: hole!(r, "nvrtcCreateProgram"),
            uebersetzen: hole!(r, "nvrtcCompileProgram"),
            protokoll_groesse: hole!(r, "nvrtcGetProgramLogSize"),
            protokoll: hole!(r, "nvrtcGetProgramLog"),
            code_groesse: vielleicht!(r, "nvrtcGetCUBINSize"),
            code: vielleicht!(r, "nvrtcGetCUBIN"),
            ptx_groesse: vielleicht!(r, "nvrtcGetPTXSize"),
            ptx: vielleicht!(r, "nvrtcGetPTX"),
            loeschen: hole!(r, "nvrtcDestroyProgram"),
            fehlertext: hole!(r, "nvrtcGetErrorString"),
            bibliothek: r.name.clone(),
        },
    })
}

fn hip_laden() -> Result<Hip, String> {
    let t = behalten(Bibliothek::oeffnen(&namen(
        "MYL_HIP",
        &[
            "libamdhip64.so",
            "libamdhip64.so.7",
            "libamdhip64.so.6",
            "libamdhip64.so.5",
        ],
        &["amdhip64_7.dll", "amdhip64_6.dll", "amdhip64.dll"],
        Some("libamdhip64.so"),
    ))?);
    let r = behalten(Bibliothek::oeffnen(&namen(
        "MYL_HIPRTC",
        &[
            "libhiprtc.so",
            "libhiprtc.so.7",
            "libhiprtc.so.6",
            "libhiprtc.so.5",
        ],
        &[
            "hiprtc0700.dll",
            "hiprtc0602.dll",
            "hiprtc0601.dll",
            "hiprtc0600.dll",
            "hiprtc.dll",
        ],
        Some("libhiprtc.so"),
    ))?);
    // ⚑ ROCm 6 hat die Eigenschaften umbenannt; die alte Fassung ist die
    // Rueckfallstufe. Beide werden nur nach einem Namen durchsucht.
    let eigenschaften =
        vielleicht!(t, "hipGetDevicePropertiesR0600").or(vielleicht!(t, "hipGetDeviceProperties"));
    Ok(Hip {
        init: hole!(t, "hipInit"),
        anzahl: hole!(t, "hipGetDeviceCount"),
        geraet_setzen: hole!(t, "hipSetDevice"),
        name: hole!(t, "hipDeviceGetName"),
        pci: hole!(t, "hipDeviceGetPCIBusId"),
        eigenschaften,
        modul_laden: hole!(t, "hipModuleLoadData"),
        funktion: hole!(t, "hipModuleGetFunction"),
        belegen: hole!(t, "hipMalloc"),
        freigeben: hole!(t, "hipFree"),
        hoch: hole!(t, "hipMemcpyHtoD"),
        runter: hole!(t, "hipMemcpyDtoH"),
        starten: hole!(t, "hipModuleLaunchKernel"),
        warten: hole!(t, "hipDeviceSynchronize"),
        fehlertext: hole!(t, "hipGetErrorString"),
        speicher: hole!(t, "hipMemGetInfo"),
        rtc: Rtc {
            anlegen: hole!(r, "hiprtcCreateProgram"),
            uebersetzen: hole!(r, "hiprtcCompileProgram"),
            protokoll_groesse: hole!(r, "hiprtcGetProgramLogSize"),
            protokoll: hole!(r, "hiprtcGetProgramLog"),
            code_groesse: vielleicht!(r, "hiprtcGetCodeSize"),
            code: vielleicht!(r, "hiprtcGetCode"),
            ptx_groesse: None,
            ptx: None,
            loeschen: hole!(r, "hiprtcDestroyProgram"),
            fehlertext: hole!(r, "hiprtcGetErrorString"),
            bibliothek: r.name.clone(),
        },
    })
}

/// Die Schnittstelle eines Herstellers, einmal je Prozess geladen.
fn schnittstelle(h: Hersteller) -> Result<&'static Schnittstelle, String> {
    static CUDA: OnceLock<Result<Schnittstelle, String>> = OnceLock::new();
    static HIP: OnceLock<Result<Schnittstelle, String>> = OnceLock::new();
    let platz = match h {
        Hersteller::Nvidia => CUDA.get_or_init(|| cuda_laden().map(Schnittstelle::Cuda)),
        Hersteller::Amd => HIP.get_or_init(|| hip_laden().map(Schnittstelle::Hip)),
    };
    platz.as_ref().map_err(Clone::clone)
}

impl Schnittstelle {
    fn pruefen(&self, wo: &str, e: Ergebnis) -> Result<(), String> {
        if e == 0 {
            return Ok(());
        }
        // SAFETY: Beide Fehlertexte liefern statische Zeichenketten oder null.
        let t = unsafe {
            match self {
                Schnittstelle::Cuda(c) => {
                    let mut p: *const c_char = std::ptr::null();
                    (c.fehlertext)(e, &mut p);
                    text(p)
                }
                Schnittstelle::Hip(h) => text((h.fehlertext)(e)),
                Schnittstelle::Nachbau => "Nachbau".into(),
            }
        };
        Err(format!("{wo}: Fehler {e} ({t})"))
    }

    /// Der Uebersetzer; eine nachgebildete Karte hat keinen.
    fn rtc(&self) -> Option<&Rtc> {
        match self {
            Schnittstelle::Cuda(c) => Some(&c.rtc),
            Schnittstelle::Hip(h) => Some(&h.rtc),
            Schnittstelle::Nachbau => None,
        }
    }
}

/// Ein Kern auf einer Karte.
#[derive(Clone, Copy)]
pub(super) enum Kern {
    W8a16,
    Ternaer,
    Vierbit,
    /// Dieselben drei fuer genau eine Eingabe (`myl_mv8`, `myl_mv3`,
    /// `myl_mv4`), in Fadengruppen zu 32 Bahnen mal 8 Zeilen.
    Mv8,
    Mv3,
    Mv4,
}

/// Die Kerne der Stufe 2b, gestartet ueber `Karte::starten_allgemein`; die
/// Nummer ist ihr Platz in [`Allgemein::ALLE`] (und die Fallnummer des
/// C++-Nachbaus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Allgemein {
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
    Kopf12,
    /// Der Sammelkern im Stapel (`myl_mv_stapel`, gebuendelter Vorlauf).
    Stapel,
    /// Der Kachelkern des Stapels (`myl_mm_stapel`).
    StapelMm,
    /// Die Huellen `<kern>_z`: je Token (`blockIdx.z`) die Argumente des
    /// Einzelstarts aus einer Tabelle (gebuendelter Vorlauf).
    RmsnormZ,
    SiluProduktZ,
    TorZ,
    UmskalierenZ,
    RouterZ,
    AufmerksamkeitZ,
    ResidualNormZ,
    ZustandAusZ,
    AchtungVorbereitenZ,
    /// Die Kerne der Zustandsschicht fuer eine Folge von Token in einem
    /// Start (`<kern>_folge`).
    ZustandSpaltenFolge,
    ZustandVorbereitenFolge,
    /// Die Aufmerksamkeit ueber die Positionen geteilt, in vier Starts.
    AchtungPunkte,
    AchtungExp,
    AchtungPv,
    AchtungSumme,
    AchtungPunkteZ,
    AchtungExpZ,
    AchtungPvZ,
    AchtungSummeZ,
    /// Der Kachelkern je Fall: int8, vier Bit, vier Bit als Paar.
    StapelMm8,
    StapelMm4,
    StapelMm4p,
    /// Die Aufmerksamkeit in Kacheln (`myl_kachel_*`).
    KachelPunkte,
    KachelExp,
    KachelPv,
    KachelSumme,
    /// P mal V in Kacheln mit `dp4a` (hoechstens 14 Bit).
    KachelPv4,
    /// Probe des Bausteins der Tensor Cores (`myl_mma_s8`).
    MmaProbe,
    /// Die Punkte in Kacheln auf den Tensor Cores (`myl_tc_punkte`).
    TcPunkte,
    /// Die Wahrscheinlichkeiten in Kacheln und P mal V auf den Tensor Cores.
    KachelNorm,
    TcPv,
    /// Die Matrizen des Stapels auf den Tensor Cores.
    TcMm8,
    TcMm4,
    TcMm4p,
    /// Die Abfragen zerlegt in die Hilfe (`myl_tc_q`).
    TcQ,
    /// Die Eingaben der Matrizen zerlegt (`myl_tc_x`).
    TcX,
    /// Das Fenster der Faltung nach einer Folge (`myl_fenster_nachziehen`).
    FensterNachziehen,
    /// Die Bauart mit vier Stroemen (Stromweg): SiLU im Torblock, das Mischen
    /// ueber die Stroeme, das Einspeisen (`myl_strom_*`).
    StromSilu,
    StromTor,
    StromEinspeisen,
    /// Der Ausgang der Zustandsschicht mit Sigmoid-Tor (`myl_zustand_aus_sig`).
    ZustandAusSig,
    /// Die Blockauswahl auf der Karte (`myl_index_*`) und die Aufmerksamkeit
    /// ueber ihre Positionen (`myl_aufmerksamkeit_wahl`).
    IndexVorbereiten,
    IndexWertung,
    IndexWaehlen,
    IndexSammeln,
    AufmerksamkeitWahl,
    MischenTeilZ,
    StromSiluZ,
    StromTorZ,
    StromEinspeisenZ,
    MischenZ,
    ZustandAusSigZ,
    /// Die Aufmerksamkeit mit Auswahl ueber die Positionen geteilt, n und
    /// Quelle aus der Position auf der Karte (`myl_achtung_*_w`).
    AchtungPunkteW,
    AchtungExpW,
    AchtungPvW,
    AchtungSummeW,
    /// Die N-Gramm-Ebene auf der Karte (`myl_ngramm_tor`, `myl_ngramm_faltung`).
    NgrammTor,
    NgrammFaltung,
    /// Blockauswahl und Aufmerksamkeit im gebuendelten Vorlauf: das
    /// Vorbereiten ueber ein Stueck aufeinanderfolgender Positionen, der Ring
    /// danach, die Huellen in z.
    IndexVorbereitenStueck,
    IndexRingStueck,
    IndexWertungZ,
    IndexWaehlenZ,
    AchtungPunkteWZ,
    AchtungExpWZ,
    AchtungPvWZ,
    AchtungSummeWZ,
    /// Die N-Gramm-Ebene im gebuendelten Vorlauf: das Tor in z, die Faltung
    /// als Folge.
    NgrammTorZ,
    NgrammFaltungFolge,
    /// Die Wertung fuer ein Stueck Token auf den Tensor Cores.
    IndexWertungTc,
    /// Rueckweg einer Matrix fuer das Training: `dL/dx` und `dL/dW`.
    RueckGx,
    RueckGw,
    /// Dieselben gekachelt, `dL/dx` in 64 Bit (wenn die Schranke es erlaubt).
    RueckGxK,
    RueckGwK,
    /// Der Kern der Aufmerksamkeit rueckwaerts: je Abfrage, je Schluessel.
    AchtungRueckA,
    AchtungRueckB,
    /// Der Kern der Aufmerksamkeit vorwaerts mit Spur (Training).
    AchtungVor,
    /// Die gekachelten Rueckwegkerne fuer viele Auftraege (Gitter z).
    RueckGxKViele,
    RueckGwKViele,
    /// int8 auf den Tensor Cores in Kacheln (`myl_tc_mm8k`).
    TcMm8K,
    /// Vier Bit auf den Tensor Cores in Kacheln (`myl_tc_mm4k`).
    TcMm4K,
    /// Das Paar auf den Tensor Cores in Kacheln (`myl_tc_mm4pk`).
    TcMm4pK,
    /// Der Zustandsschritt mit 4 Warps je Block (`myl_zustand_spalten_schmal`).
    ZustandSpaltenSchmal,
    /// Die Teilsummen der Karten zusammen als int16 (`myl_teilsummen_aus`,
    /// Stromweg mit Teilung je Ebene).
    TeilsummenAus,
    /// Rueckweg der Rekurrenz eines Zustandskopfes je Paar aus Folge und Kopf.
    ZustandRueck,
}

/// Ein Start einer Folge: Kern, Gitter, Fadengruppe ([`Allgemein::folge_starts`]).
pub(super) type Folgestart = (Allgemein, (u32, u32), (u32, u32));

impl Allgemein {
    pub(super) const ALLE: [Allgemein; 107] = [
        Allgemein::Zustandsschritt,
        Allgemein::Rmsnorm,
        Allgemein::Residual,
        Allgemein::SiluProdukt,
        Allgemein::Tor,
        Allgemein::Faltung,
        Allgemein::ZustandVor,
        Allgemein::Umskalieren,
        Allgemein::Router,
        Allgemein::Mischen,
        Allgemein::Rope,
        Allgemein::Kopieren,
        Allgemein::Aufmerksamkeit,
        Allgemein::ResidualNorm,
        Allgemein::ZustandSpalten,
        Allgemein::ZustandAus,
        Allgemein::ZustandVorbereiten,
        Allgemein::AchtungVorbereiten,
        Allgemein::MischenTeil,
        Allgemein::Sammel,
        Allgemein::Kopf12,
        Allgemein::Stapel,
        Allgemein::StapelMm,
        Allgemein::RmsnormZ,
        Allgemein::SiluProduktZ,
        Allgemein::TorZ,
        Allgemein::UmskalierenZ,
        Allgemein::RouterZ,
        Allgemein::AufmerksamkeitZ,
        Allgemein::ResidualNormZ,
        Allgemein::ZustandAusZ,
        Allgemein::AchtungVorbereitenZ,
        Allgemein::ZustandSpaltenFolge,
        Allgemein::ZustandVorbereitenFolge,
        Allgemein::AchtungPunkte,
        Allgemein::AchtungExp,
        Allgemein::AchtungPv,
        Allgemein::AchtungSumme,
        Allgemein::AchtungPunkteZ,
        Allgemein::AchtungExpZ,
        Allgemein::AchtungPvZ,
        Allgemein::AchtungSummeZ,
        Allgemein::StapelMm8,
        Allgemein::StapelMm4,
        Allgemein::StapelMm4p,
        Allgemein::KachelPunkte,
        Allgemein::KachelExp,
        Allgemein::KachelPv,
        Allgemein::KachelSumme,
        Allgemein::KachelPv4,
        Allgemein::MmaProbe,
        Allgemein::TcPunkte,
        Allgemein::KachelNorm,
        Allgemein::TcPv,
        Allgemein::TcMm8,
        Allgemein::TcMm4,
        Allgemein::TcMm4p,
        Allgemein::TcQ,
        Allgemein::TcX,
        Allgemein::FensterNachziehen,
        Allgemein::StromSilu,
        Allgemein::StromTor,
        Allgemein::StromEinspeisen,
        Allgemein::ZustandAusSig,
        Allgemein::IndexVorbereiten,
        Allgemein::IndexWertung,
        Allgemein::IndexWaehlen,
        Allgemein::IndexSammeln,
        Allgemein::AufmerksamkeitWahl,
        Allgemein::MischenTeilZ,
        Allgemein::StromSiluZ,
        Allgemein::StromTorZ,
        Allgemein::StromEinspeisenZ,
        Allgemein::MischenZ,
        Allgemein::ZustandAusSigZ,
        Allgemein::AchtungPunkteW,
        Allgemein::AchtungExpW,
        Allgemein::AchtungPvW,
        Allgemein::AchtungSummeW,
        Allgemein::NgrammTor,
        Allgemein::NgrammFaltung,
        Allgemein::IndexVorbereitenStueck,
        Allgemein::IndexRingStueck,
        Allgemein::IndexWertungZ,
        Allgemein::IndexWaehlenZ,
        Allgemein::AchtungPunkteWZ,
        Allgemein::AchtungExpWZ,
        Allgemein::AchtungPvWZ,
        Allgemein::AchtungSummeWZ,
        Allgemein::NgrammTorZ,
        Allgemein::NgrammFaltungFolge,
        Allgemein::IndexWertungTc,
        Allgemein::RueckGx,
        Allgemein::RueckGw,
        Allgemein::ZustandRueck,
        Allgemein::RueckGxK,
        Allgemein::RueckGwK,
        Allgemein::AchtungRueckA,
        Allgemein::AchtungRueckB,
        Allgemein::AchtungVor,
        Allgemein::RueckGxKViele,
        Allgemein::RueckGwKViele,
        Allgemein::TcMm8K,
        Allgemein::TcMm4K,
        Allgemein::TcMm4pK,
        Allgemein::ZustandSpaltenSchmal,
        Allgemein::TeilsummenAus,
    ];

    /// Der Name in `kerne.cu`.
    pub(super) fn name(self) -> &'static std::ffi::CStr {
        match self {
            Allgemein::Zustandsschritt => c"myl_zustand_schritt",
            Allgemein::Rmsnorm => c"myl_rmsnorm",
            Allgemein::Residual => c"myl_residual",
            Allgemein::SiluProdukt => c"myl_silu_produkt",
            Allgemein::Tor => c"myl_tor",
            Allgemein::Faltung => c"myl_faltung",
            Allgemein::ZustandVor => c"myl_zustand_vor",
            Allgemein::Umskalieren => c"myl_umskalieren",
            Allgemein::Router => c"myl_router",
            Allgemein::Mischen => c"myl_mischen",
            Allgemein::Rope => c"myl_rope",
            Allgemein::Kopieren => c"myl_kopieren",
            Allgemein::Aufmerksamkeit => c"myl_aufmerksamkeit",
            Allgemein::ResidualNorm => c"myl_residual_norm",
            Allgemein::ZustandSpalten => c"myl_zustand_spalten",
            Allgemein::ZustandAus => c"myl_zustand_aus",
            Allgemein::ZustandVorbereiten => c"myl_zustand_vorbereiten",
            Allgemein::AchtungVorbereiten => c"myl_achtung_vorbereiten",
            Allgemein::MischenTeil => c"myl_mischen_teil",
            Allgemein::Sammel => c"myl_mv_sammel",
            Allgemein::Kopf12 => c"myl_kopf12",
            Allgemein::Stapel => c"myl_mv_stapel",
            Allgemein::StapelMm => c"myl_mm_stapel",
            Allgemein::RmsnormZ => c"myl_rmsnorm_z",
            Allgemein::SiluProduktZ => c"myl_silu_produkt_z",
            Allgemein::TorZ => c"myl_tor_z",
            Allgemein::UmskalierenZ => c"myl_umskalieren_z",
            Allgemein::RouterZ => c"myl_router_z",
            Allgemein::AufmerksamkeitZ => c"myl_aufmerksamkeit_z",
            Allgemein::ResidualNormZ => c"myl_residual_norm_z",
            Allgemein::ZustandAusZ => c"myl_zustand_aus_z",
            Allgemein::AchtungVorbereitenZ => c"myl_achtung_vorbereiten_z",
            Allgemein::ZustandSpaltenFolge => c"myl_zustand_spalten_folge",
            Allgemein::ZustandVorbereitenFolge => c"myl_zustand_vorbereiten_folge",
            Allgemein::AchtungPunkte => c"myl_achtung_punkte",
            Allgemein::AchtungExp => c"myl_achtung_exp",
            Allgemein::AchtungPv => c"myl_achtung_pv",
            Allgemein::AchtungSumme => c"myl_achtung_summe",
            Allgemein::AchtungPunkteZ => c"myl_achtung_punkte_z",
            Allgemein::AchtungExpZ => c"myl_achtung_exp_z",
            Allgemein::AchtungPvZ => c"myl_achtung_pv_z",
            Allgemein::AchtungSummeZ => c"myl_achtung_summe_z",
            Allgemein::StapelMm8 => c"myl_mm_stapel8",
            Allgemein::StapelMm4 => c"myl_mm_stapel4",
            Allgemein::StapelMm4p => c"myl_mm_stapel4p",
            Allgemein::KachelPunkte => c"myl_kachel_punkte",
            Allgemein::KachelExp => c"myl_kachel_exp",
            Allgemein::KachelPv => c"myl_kachel_pv",
            Allgemein::KachelSumme => c"myl_kachel_summe",
            Allgemein::KachelPv4 => c"myl_kachel_pv4",
            Allgemein::MmaProbe => c"myl_mma_probe",
            Allgemein::TcPunkte => c"myl_tc_punkte",
            Allgemein::KachelNorm => c"myl_kachel_norm",
            Allgemein::TcPv => c"myl_tc_pv",
            Allgemein::TcMm8 => c"myl_tc_mm8",
            Allgemein::TcMm4 => c"myl_tc_mm4",
            Allgemein::TcMm4p => c"myl_tc_mm4p",
            Allgemein::TcQ => c"myl_tc_q",
            Allgemein::TcX => c"myl_tc_x",
            Allgemein::FensterNachziehen => c"myl_fenster_nachziehen",
            Allgemein::StromSilu => c"myl_strom_silu",
            Allgemein::StromTor => c"myl_strom_tor",
            Allgemein::StromEinspeisen => c"myl_strom_einspeisen",
            Allgemein::ZustandAusSig => c"myl_zustand_aus_sig",
            Allgemein::IndexVorbereiten => c"myl_index_vorbereiten",
            Allgemein::IndexWertung => c"myl_index_wertung",
            Allgemein::IndexWaehlen => c"myl_index_waehlen",
            Allgemein::IndexSammeln => c"myl_index_sammeln",
            Allgemein::AufmerksamkeitWahl => c"myl_aufmerksamkeit_wahl",
            Allgemein::MischenTeilZ => c"myl_mischen_teil_z",
            Allgemein::StromSiluZ => c"myl_strom_silu_z",
            Allgemein::StromTorZ => c"myl_strom_tor_z",
            Allgemein::StromEinspeisenZ => c"myl_strom_einspeisen_z",
            Allgemein::MischenZ => c"myl_mischen_z",
            Allgemein::ZustandAusSigZ => c"myl_zustand_aus_sig_z",
            Allgemein::AchtungPunkteW => c"myl_achtung_punkte_w",
            Allgemein::AchtungExpW => c"myl_achtung_exp_w",
            Allgemein::AchtungPvW => c"myl_achtung_pv_w",
            Allgemein::AchtungSummeW => c"myl_achtung_summe_w",
            Allgemein::NgrammTor => c"myl_ngramm_tor",
            Allgemein::NgrammFaltung => c"myl_ngramm_faltung",
            Allgemein::IndexVorbereitenStueck => c"myl_index_vorbereiten_stueck",
            Allgemein::IndexRingStueck => c"myl_index_ring_stueck",
            Allgemein::IndexWertungZ => c"myl_index_wertung_z",
            Allgemein::IndexWaehlenZ => c"myl_index_waehlen_z",
            Allgemein::AchtungPunkteWZ => c"myl_achtung_punkte_w_z",
            Allgemein::AchtungExpWZ => c"myl_achtung_exp_w_z",
            Allgemein::AchtungPvWZ => c"myl_achtung_pv_w_z",
            Allgemein::AchtungSummeWZ => c"myl_achtung_summe_w_z",
            Allgemein::NgrammTorZ => c"myl_ngramm_tor_z",
            Allgemein::NgrammFaltungFolge => c"myl_ngramm_faltung_folge",
            Allgemein::IndexWertungTc => c"myl_index_wertung_tc",
            Allgemein::RueckGx => c"myl_rueck_gx",
            Allgemein::RueckGw => c"myl_rueck_gw",
            Allgemein::RueckGxK => c"myl_rueck_gx_k",
            Allgemein::RueckGwK => c"myl_rueck_gw_k",
            Allgemein::AchtungRueckA => c"myl_achtung_rueck_a",
            Allgemein::AchtungRueckB => c"myl_achtung_rueck_b",
            Allgemein::AchtungVor => c"myl_achtung_vor",
            Allgemein::RueckGxKViele => c"myl_rueck_gx_k_viele",
            Allgemein::RueckGwKViele => c"myl_rueck_gw_k_viele",
            Allgemein::TcMm8K => c"myl_tc_mm8k",
            Allgemein::TcMm4K => c"myl_tc_mm4k",
            Allgemein::TcMm4pK => c"myl_tc_mm4pk",
            Allgemein::TeilsummenAus => c"myl_teilsummen_aus",
            Allgemein::ZustandSpaltenSchmal => c"myl_zustand_spalten_schmal",
            Allgemein::ZustandRueck => c"myl_zustand_rueck",
        }
    }

    /// Die Huelle `<kern>_z` dieses Kerns, wenn es sie gibt.
    pub(super) fn z(self) -> Option<Allgemein> {
        Some(match self {
            Allgemein::Rmsnorm => Allgemein::RmsnormZ,
            Allgemein::SiluProdukt => Allgemein::SiluProduktZ,
            Allgemein::Tor => Allgemein::TorZ,
            Allgemein::Umskalieren => Allgemein::UmskalierenZ,
            Allgemein::Router => Allgemein::RouterZ,
            Allgemein::Aufmerksamkeit => Allgemein::AufmerksamkeitZ,
            Allgemein::ResidualNorm => Allgemein::ResidualNormZ,
            Allgemein::ZustandAus => Allgemein::ZustandAusZ,
            Allgemein::AchtungVorbereiten => Allgemein::AchtungVorbereitenZ,
            Allgemein::AchtungPunkte => Allgemein::AchtungPunkteZ,
            Allgemein::AchtungExp => Allgemein::AchtungExpZ,
            Allgemein::AchtungPv => Allgemein::AchtungPvZ,
            Allgemein::AchtungSumme => Allgemein::AchtungSummeZ,
            Allgemein::MischenTeil => Allgemein::MischenTeilZ,
            Allgemein::StromSilu => Allgemein::StromSiluZ,
            Allgemein::StromTor => Allgemein::StromTorZ,
            Allgemein::StromEinspeisen => Allgemein::StromEinspeisenZ,
            Allgemein::Mischen => Allgemein::MischenZ,
            Allgemein::ZustandAusSig => Allgemein::ZustandAusSigZ,
            Allgemein::IndexWertung => Allgemein::IndexWertungZ,
            Allgemein::IndexWaehlen => Allgemein::IndexWaehlenZ,
            Allgemein::AchtungPunkteW => Allgemein::AchtungPunkteWZ,
            Allgemein::AchtungExpW => Allgemein::AchtungExpWZ,
            Allgemein::AchtungPvW => Allgemein::AchtungPvWZ,
            Allgemein::AchtungSummeW => Allgemein::AchtungSummeWZ,
            Allgemein::NgrammTor => Allgemein::NgrammTorZ,
            _ => return None,
        })
    }

    /// Der Kern fuer eine Folge von Token (`<kern>_folge`), wenn es ihn gibt.
    pub(super) fn folge(self) -> Option<Allgemein> {
        Some(match self {
            Allgemein::ZustandSpalten => Allgemein::ZustandSpaltenFolge,
            Allgemein::ZustandVorbereiten => Allgemein::ZustandVorbereitenFolge,
            Allgemein::NgrammFaltung => Allgemein::NgrammFaltungFolge,
            _ => return None,
        })
    }

    /// Die Starts einer Folge von `token` Token aus Gitter und Fadengruppe
    /// des Einzelstarts (jeder mit den Argumenten Tafel, Zeile, Token):
    /// der Zustandsschritt mit 4 statt 16 Warps je Block
    /// (`ZS_FOLGE_WARPS` in `kerne.cu`), also viermal so vielen Bloecken;
    /// die Vorbereitung alle Token zugleich (`blockIdx.y`), danach das
    /// Fenster der Faltung.
    pub(super) fn folge_starts(
        self,
        gitter: (u32, u32),
        gruppe: (u32, u32),
        token: u32,
    ) -> Vec<Folgestart> {
        match (self, gruppe) {
            (Allgemein::ZustandSpaltenFolge, (32, 16)) => {
                vec![(self, (gitter.0, gitter.1 * 4), (32, 4))]
            }
            (Allgemein::ZustandVorbereitenFolge, _) => {
                vec![
                    (self, (gitter.0, token.max(1)), gruppe),
                    (Allgemein::FensterNachziehen, (gitter.0, 1), gruppe),
                ]
            }
            _ => vec![(self, gitter, gruppe)],
        }
    }

    pub(super) fn nummer(self) -> usize {
        Allgemein::ALLE
            .iter()
            .position(|a| *a == self)
            .expect("jeder Kern steht in ALLE")
    }
}

impl Kern {
    /// Der Kachelkern mit demselben Format und derselben Zeilenformel.
    pub(super) fn grund(self) -> Kern {
        match self {
            Kern::W8a16 | Kern::Mv8 => Kern::W8a16,
            Kern::Ternaer | Kern::Mv3 => Kern::Ternaer,
            Kern::Vierbit | Kern::Mv4 => Kern::Vierbit,
        }
    }

    /// Ein Kern fuer genau eine Eingabe.
    pub(super) fn vektor(self) -> bool {
        matches!(self, Kern::Mv8 | Kern::Mv3 | Kern::Mv4)
    }
}

/// Ein behaltener Puffer auf der Karte.
#[derive(Default)]
pub(super) struct Puffer {
    zeiger: Zeiger,
    groesse: usize,
}

/// Die Arbeitspuffer einer Karte, ueber die Aufrufe hinweg behalten.
///
/// ⚑ **Warum behalten**: Belegen auf der Karte kostet je Aufruf
/// Verwaltung, und eine Vorbereitung ruft je Ebene viele Male. Jeder Puffer
/// waechst auf den groessten Bedarf und bleibt. **Keiner wird vor dem
/// Schreiben gelesen**: Jeder Aufruf laedt Gewichte, Eingaben und Abstaende
/// neu hoch, und der Kern schreibt jede Ausgabe, die zurueckkommt.
#[derive(Default)]
pub(super) struct Vorrat {
    pub gewichte: Puffer,
    pub betraege: Puffer,
    pub eingaben: Puffer,
    pub abstaende: Puffer,
    pub ausgaben: Puffer,
}

/// **Eine Karte**, bereit zum Rechnen.
pub(super) struct Karte {
    pub hersteller: Hersteller,
    pub nummer: i32,
    pub name: String,
    /// Die PCI-Adresse, vereinheitlicht ([`super::pci_normal`]): der Schluessel,
    /// unter dem der Client eine Karte freigibt oder abschaltet.
    pub pci: String,
    /// Wofuer uebersetzt wurde (`sm_90`, `gfx942:…`), fuer Meldungen.
    pub architektur: String,
    /// Der Anteil an der Arbeit, ganzzahlig. Siehe `verteiler`.
    pub gewicht: u32,
    /// Freier und ganzer Speicher beim Aufbau, in Byte.
    pub speicher: (usize, usize),
    api: &'static Schnittstelle,
    /// Der Hauptkontext (nur CUDA), als Zahl gehalten.
    kontext: usize,
    w8a16: usize,
    ternaer: usize,
    vierbit: usize,
    kopf: usize,
    mv: [usize; 3],
    sammel: usize,
    /// Zwei nicht blockierende Stroeme (`Karte::strom`).
    stroeme: std::sync::OnceLock<[usize; 2]>,
    /// Festgehaltener Zwischenpuffer im Wirt: Adresse und Groesse
    /// (`Karte::runter_ueber_puffer`); lebt so lange wie der Prozess.
    zwischen: std::sync::Mutex<(usize, usize)>,
    /// Die Griffe der Kerne aus [`Allgemein::ALLE`], in dieser Reihenfolge.
    allgemein: Vec<usize>,
    /// ⚑ **Ein Aufruf zur Zeit je Karte.** Haelt die Puffer.
    pub sperre: Mutex<Vorrat>,
    /// Gerechnete Teile und Zeilen, ohne die Selbstpruefung.
    pub teile: AtomicUsize,
    pub zeilen: AtomicUsize,
    /// Mitten im Lauf ausgefallen; danach rechnet sie nicht mehr mit.
    pub ausgefallen: AtomicBool,
}

// SAFETY: Kontext und Funktionen sind Griffe des Treibers, die von jedem
// Faden aus benutzt werden duerfen, sobald der Kontext dort gesetzt ist
// (`aktivieren`). Die Puffer liegen in der Sperre.
unsafe impl Send for Karte {}
unsafe impl Sync for Karte {}

impl Karte {
    /// Ob die Karte gerade rechnen darf: Hersteller an, Karte an, nicht
    /// ausgefallen.
    /// Ob dies eine nachgebildete Karte ist (`MYL_GPU_NACHBAU`).
    pub fn nachgebildet(&self) -> bool {
        matches!(self.api, Schnittstelle::Nachbau)
    }

    pub fn darf_rechnen(&self) -> bool {
        super::hersteller_an(self.hersteller)
            && super::karte_an(&self.pci)
            && !self.ausgefallen.load(Ordering::Relaxed)
    }

    /// **Freier und ganzer Speicher jetzt** (`speicher` ist der Stand bei
    /// der Erkennung). Gelingt die Abfrage nicht (etwa im Nachbau), der
    /// Stand bei der Erkennung.
    pub fn speicher_jetzt(&self) -> (usize, usize) {
        let _sperre = self.sperre.lock().unwrap_or_else(|e| e.into_inner());
        if self.aktivieren().is_err() {
            return self.speicher;
        }
        let (mut frei, mut ganz) = (0usize, 0usize);
        // SAFETY: lokale Zielvariablen; die Karte ist eben gesetzt.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.speicher)(&mut frei, &mut ganz),
                Schnittstelle::Hip(h) => (h.speicher)(&mut frei, &mut ganz),
                Schnittstelle::Nachbau => 1,
            }
        };
        if e == 0 {
            (frei, ganz)
        } else {
            self.speicher
        }
    }

    /// **Setzt die Karte fuer diesen Faden.** Vor jedem Aufruf, denn CUDA
    /// und HIP merken sich die Karte je Faden.
    pub fn aktivieren(&self) -> Result<(), String> {
        // SAFETY: Kontext aus `cuDevicePrimaryCtxRetain` bzw. eine gueltige
        // Kartennummer.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.kontext_setzen)(self.kontext as *mut c_void),
                Schnittstelle::Hip(h) => (h.geraet_setzen)(self.nummer),
                Schnittstelle::Nachbau => 0,
            }
        };
        self.api.pruefen("Karte setzen", e)
    }

    /// Sorgt dafuer, dass `platz` mindestens `bytes` fasst.
    pub fn mindestens(&self, platz: &mut Puffer, bytes: usize) -> Result<Zeiger, String> {
        let bytes = bytes.max(1);
        if platz.groesse >= bytes {
            return Ok(platz.zeiger);
        }
        if platz.groesse > 0 {
            self.freigeben(platz.zeiger);
            *platz = Puffer::default();
        }
        let z = self.belegen(bytes)?;
        *platz = Puffer {
            zeiger: z,
            groesse: bytes,
        };
        Ok(z)
    }

    pub(super) fn belegen(&self, bytes: usize) -> Result<Zeiger, String> {
        // SAFETY: Die Zielvariable lebt ueber den Aufruf hinaus.
        unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => {
                    let mut z: u64 = 0;
                    self.api
                        .pruefen(&format!("{bytes} Byte belegen"), (c.belegen)(&mut z, bytes))?;
                    Ok(z)
                }
                Schnittstelle::Hip(h) => {
                    let mut z: *mut c_void = std::ptr::null_mut();
                    self.api
                        .pruefen(&format!("{bytes} Byte belegen"), (h.belegen)(&mut z, bytes))?;
                    Ok(z as u64)
                }
                Schnittstelle::Nachbau => super::nachbaukarte::belegen(bytes),
            }
        }
    }

    pub(super) fn freigeben(&self, z: Zeiger) {
        // SAFETY: `z` stammt aus `belegen` und wird danach nicht mehr benutzt.
        // Ein Fehler beim Freigeben laesst nur Speicher liegen.
        unsafe {
            let _ = match self.api {
                Schnittstelle::Cuda(c) => (c.freigeben)(z),
                Schnittstelle::Hip(h) => (h.freigeben)(z as *mut c_void),
                Schnittstelle::Nachbau => {
                    super::nachbaukarte::freigeben(z);
                    0
                }
            };
        }
    }

    /// **Setzt `bytes` Byte ab `ziel` auf null.**
    ///
    /// ⚑ **Auf der Karte, wo der Treiber es kann** (2026-12-18): Vorher
    ///   gingen die Nullen als Puffer aus nicht festgehaltenem Speicher
    ///   hinauf. Der gebuendelte Vorlauf legt seine Stapelpuffer je Aufruf
    ///   an, und der Client ruft ihn je Fenster zu 512 Token: Das Hinauf der
    ///   Nullen kostete beim 35B mit vier Stroemen rund 66 ms je Fenster,
    ///   die Karte stand still. Wie das Hinauf laeuft das Nullen im alten
    ///   Standardstrom, der Aufrufer wartet danach auf ihn wie zuvor.
    ///   Ohne die Funktion (AMD, nachgebildet) bleibt es beim Hinauf.
    pub fn nullen(&self, ziel: Zeiger, bytes: usize) -> Result<(), String> {
        if bytes == 0 {
            return Ok(());
        }
        if let Schnittstelle::Cuda(c) = self.api {
            if let Some(f) = c.nullen {
                // SAFETY: `ziel` fasst mindestens `bytes` Byte (vom Aufrufer
                // eben so belegt); der Wert ist ein einzelnes Byte.
                let e = unsafe { f(ziel, 0, bytes) };
                return self.api.pruefen("nullen", e);
            }
        }
        self.hoch(ziel, &vec![0u8; bytes])
    }

    /// Kopiert `daten` an die Adresse `ziel` auf der Karte.
    pub fn hoch(&self, ziel: Zeiger, daten: &[u8]) -> Result<(), String> {
        if daten.is_empty() {
            return Ok(());
        }
        // SAFETY: `ziel` fasst mindestens `daten.len()` Byte (der Aufrufer
        // hat ihn mit `mindestens` darauf gebracht); die Kopie ist fertig,
        // wenn der Aufruf zurueckkehrt.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => {
                    (c.hoch)(ziel, daten.as_ptr() as *const c_void, daten.len())
                }
                Schnittstelle::Hip(h) => (h.hoch)(
                    ziel as *mut c_void,
                    daten.as_ptr() as *const c_void,
                    daten.len(),
                ),
                Schnittstelle::Nachbau => return super::nachbaukarte::hoch(ziel, daten),
            }
        };
        self.api.pruefen("hochladen", e)
    }

    /// **Beginnt die Aufnahme des Stroms `strom`** (CUDA Graph, Modus
    /// „entspannt“): Was danach in ihn und die an ihn gebundenen Stroeme
    /// eingereiht wird, laeuft nicht, sondern wird aufgezeichnet. `false`
    /// ohne die Funktionen im Treiber (AMD, nachgebildet).
    pub(super) fn aufnahme_beginnen(&self, strom: usize) -> Result<bool, String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Ok(false);
        };
        let (Some(beginnen), Some(_), Some(_), Some(_), Some(_), Some(_)) = (
            c.aufnahme_beginnen,
            c.aufnahme_beenden,
            c.graph_instanz,
            c.graph_starten,
            c.graph_instanz_frei,
            c.graph_frei,
        ) else {
            return Ok(false);
        };
        // SAFETY: `strom` ist ein Strom dieser Karte (`strom`); 2 = entspannt.
        self.api.pruefen("Aufnahme beginnen", unsafe {
            beginnen(strom as *mut c_void, 2)
        })?;
        Ok(true)
    }

    /// **Beendet die Aufnahme** und gibt (Graph, Instanz) zurueck.
    pub(super) fn aufnahme_beenden(&self, strom: usize) -> Result<(usize, usize), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("ohne Aufnahme".into());
        };
        let (Some(beenden), Some(instanz), Some(frei)) =
            (c.aufnahme_beenden, c.graph_instanz, c.graph_frei)
        else {
            return Err("ohne Aufnahme".into());
        };
        let mut g: *mut c_void = std::ptr::null_mut();
        // SAFETY: Zeiger auf eine lokale Variable; der Strom nimmt auf.
        self.api.pruefen("Aufnahme beenden", unsafe {
            beenden(strom as *mut c_void, &mut g)
        })?;
        let mut e: *mut c_void = std::ptr::null_mut();
        // SAFETY: `g` ist der eben aufgenommene Graph.
        if let Err(f) = self
            .api
            .pruefen("Graph instanziieren", unsafe { instanz(&mut e, g, 0) })
        {
            // SAFETY: `g` gehoert niemandem sonst.
            unsafe { frei(g) };
            return Err(f);
        }
        Ok((g as usize, e as usize))
    }

    /// Startet die Instanz `instanz` im Strom `strom`.
    pub(super) fn graph_starten(&self, instanz: usize, strom: usize) -> Result<(), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("ohne Graph".into());
        };
        let f = c.graph_starten.ok_or("ohne Graph")?;
        // SAFETY: `instanz` stammt aus `aufnahme_beenden` und lebt.
        self.api.pruefen("Graph starten", unsafe {
            f(instanz as *mut c_void, strom as *mut c_void)
        })
    }

    pub(super) fn graph_freigeben(&self, graph: usize, instanz: usize) {
        if let Schnittstelle::Cuda(c) = self.api {
            // SAFETY: beide stammen aus `aufnahme_beenden` und werden nicht
            // mehr benutzt.
            unsafe {
                if let Some(f) = c.graph_instanz_frei {
                    f(instanz as *mut c_void);
                }
                if let Some(f) = c.graph_frei {
                    f(graph as *mut c_void);
                }
            }
        }
    }

    /// **Belegt `n` Byte festgehaltenen Speicher des Wirts**; `None` ohne die
    /// Funktion im Treiber (AMD, nachgebildet). Freigeben mit
    /// [`Karte::wirt_frei`].
    pub(super) fn wirt_neu(&self, n: usize) -> Option<usize> {
        let Schnittstelle::Cuda(c) = self.api else {
            return None;
        };
        let (belegen, _) = c.wirt_belegen.zip(c.wirt_freigeben)?;
        c.hoch_async?;
        let mut p: *mut c_void = std::ptr::null_mut();
        // SAFETY: Zeiger auf eine lokale Variable; der Treiber belegt.
        (unsafe { belegen(&mut p, n.max(1)) } == 0 && !p.is_null()).then_some(p as usize)
    }

    pub(super) fn wirt_frei(&self, p: usize) {
        if let Schnittstelle::Cuda(c) = self.api {
            if let Some(freigeben) = c.wirt_freigeben {
                // SAFETY: `p` stammt aus `wirt_neu` und wird nicht mehr benutzt.
                unsafe { freigeben(p as *mut c_void) };
            }
        }
    }

    /// **Kopiert `n` Byte ab `quelle` (festgehalten) im Strom `strom`** an
    /// `ziel`, ohne den Wirt anzuhalten.
    ///
    /// # Safety
    ///
    /// `quelle` liegt in einem Puffer aus [`Karte::wirt_neu`] und bleibt
    /// unveraendert, bis der Strom die Kopie ausgefuehrt hat; `ziel` fasst `n`
    /// Byte.
    pub(super) unsafe fn hoch_im_strom(
        &self,
        strom: usize,
        ziel: Zeiger,
        quelle: *const u8,
        n: usize,
    ) -> Result<(), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("kein Hinauf im Strom".into());
        };
        let f = c.hoch_async.ok_or("kein Hinauf im Strom")?;
        // SAFETY: vom Aufrufer verbuergt.
        let e = unsafe { f(ziel, quelle as *const c_void, n, strom as *mut c_void) };
        self.api.pruefen("hochladen im Strom", e)
    }

    /// Kopiert von der Adresse `quelle` auf der Karte nach `ziel`.
    /// **Laedt `n` Byte ab `quelle` herunter und gibt sie `f`** (2026-12-14):
    /// ueber einen festgehaltenen Zwischenpuffer (`cuMemAllocHost`), den die
    /// Karte per DMA direkt beschreibt; aus gewoehnlichem Speicher war das
    /// Herunterladen der Logits rund doppelt so langsam. Ohne die Funktion
    /// im Treiber (oder bei AMD, oder nachgebildet) wie `runter`. Der
    /// Aufrufer hat die Karte aktiviert und haelt ihre Sperre.
    pub(super) fn runter_ueber_puffer<R>(
        &self,
        quelle: Zeiger,
        n: usize,
        f: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, String> {
        let gepinnt = match self.api {
            Schnittstelle::Cuda(c) if n > 0 => c.wirt_belegen.zip(c.wirt_freigeben),
            _ => None,
        };
        let Some((belegen, freigeben)) = gepinnt else {
            let mut v = vec![0u8; n];
            self.runter(&mut v, quelle)?;
            return Ok(f(&v));
        };
        let mut z = self.zwischen.lock().unwrap_or_else(|e| e.into_inner());
        if z.1 < n {
            if z.0 != 0 {
                // SAFETY: eben noch unser Puffer, niemand liest ihn mehr.
                unsafe { freigeben(z.0 as *mut c_void) };
                *z = (0, 0);
            }
            let mut p: *mut c_void = std::ptr::null_mut();
            // SAFETY: Zeiger auf eine lokale Variable; der Treiber belegt.
            if unsafe { belegen(&mut p, n) } != 0 || p.is_null() {
                drop(z);
                let mut v = vec![0u8; n];
                self.runter(&mut v, quelle)?;
                return Ok(f(&v));
            }
            *z = (p as usize, n);
        }
        // SAFETY: `z.0` ist ein festgehaltener Puffer von mindestens `n` Byte,
        // nur unter dieser Sperre benutzt.
        let puffer = unsafe { std::slice::from_raw_parts_mut(z.0 as *mut u8, n) };
        self.runter(puffer, quelle)?;
        Ok(f(puffer))
    }

    pub fn runter(&self, ziel: &mut [u8], quelle: Zeiger) -> Result<(), String> {
        if ziel.is_empty() {
            return Ok(());
        }
        // SAFETY: wie `hoch`, in die andere Richtung.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => {
                    (c.runter)(ziel.as_mut_ptr() as *mut c_void, quelle, ziel.len())
                }
                Schnittstelle::Hip(h) => (h.runter)(
                    ziel.as_mut_ptr() as *mut c_void,
                    quelle as *mut c_void,
                    ziel.len(),
                ),
                Schnittstelle::Nachbau => return super::nachbaukarte::runter(ziel, quelle),
            }
        };
        self.api.pruefen("herunterladen", e)
    }

    /// **Startet einen Kern** ueber `zeilen` x `stapel`, in Fadengruppen zu
    /// 16 x 16 wie in `kerne.cu`.
    ///
    /// Die Argumente in der Reihenfolge des Kerns: `myl_w8a16(w, x,
    /// abstaende, aus, zeilen, spalten, stapel)`, `myl_ternaer(muster,
    /// betraege, x, abstaende, aus, zeilen, spalten, stapel)` bzw.
    /// `myl_vierbit(codes, gitter, x, abstaende, aus, zeilen, spalten, stapel)`.
    pub fn starten(
        &self,
        kern: Kern,
        zeiger: &[Zeiger],
        zeilen: usize,
        spalten: usize,
        stapel: usize,
    ) -> Result<(), String> {
        if kern.vektor() && stapel != 1 {
            return Err(format!(
                "ein Vektorkern rechnet genau eine Eingabe, nicht {stapel}"
            ));
        }
        let (gitter_x, gitter_y, fx, fy) = if kern.vektor() {
            (
                zeilen.div_ceil(MV_ZEILEN),
                1,
                MV_BAHNEN,
                MV_GRUPPE_Y as c_uint,
            )
        } else {
            (
                zeilen.div_ceil(KACHEL_ZEILEN),
                stapel.div_ceil(KACHEL_EINGABEN),
                FAEDEN_X,
                FAEDEN_Y,
            )
        };
        if gitter_x == 0 || gitter_y == 0 {
            return Ok(());
        }
        if self.nachgebildet() {
            return super::nachbaukarte::starten(kern, zeiger, zeilen, spalten, stapel);
        }
        let ganz = |n: usize| i32::try_from(n).map_err(|_| format!("{n} passt nicht in int32"));
        let (z, s, b) = (ganz(zeilen)?, ganz(spalten)?, ganz(stapel)?);
        let mut werte: Vec<u64> = zeiger.to_vec();
        let mut zahlen: [i32; 3] = [z, s, b];
        let mut argumente: Vec<*mut c_void> = Vec::with_capacity(werte.len() + 3);
        for w in werte.iter_mut() {
            argumente.push(w as *mut u64 as *mut c_void);
        }
        for n in zahlen.iter_mut() {
            argumente.push(n as *mut i32 as *mut c_void);
        }
        let f = match kern {
            Kern::W8a16 => self.w8a16,
            Kern::Ternaer => self.ternaer,
            Kern::Vierbit => self.vierbit,
            Kern::Mv8 => self.mv[0],
            Kern::Mv3 => self.mv[1],
            Kern::Mv4 => self.mv[2],
        } as *mut c_void;
        // SAFETY: `argumente` zeigt auf Werte, die bis nach dem Aufruf leben,
        // in der Reihenfolge und Groesse der Kernsignatur (Adressen 8 Byte,
        // Zahlen int32). Der Treiber kopiert sie beim Start.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.starten)(
                    f,
                    gitter_x as c_uint,
                    gitter_y as c_uint,
                    1,
                    fx,
                    fy,
                    1,
                    0,
                    std::ptr::null_mut(),
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Hip(h) => (h.starten)(
                    f,
                    gitter_x as c_uint,
                    gitter_y as c_uint,
                    1,
                    fx,
                    fy,
                    1,
                    0,
                    std::ptr::null_mut(),
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Nachbau => 0,
            }
        };
        self.api.pruefen("Kern starten", e)
    }

    /// **Startet den Kopf** `myl_kopf(w, x, abstaende, aus, zeilen, spalten,
    /// zusatz)`: je Fadengruppe 8 Zeilen zu 32 Bahnen (`kerne.cu`,
    /// `KOPF_ZEILEN`, `KOPF_BAHNEN`).
    pub fn starten_kopf(
        &self,
        zeiger: [Zeiger; 4],
        zeilen: usize,
        spalten: usize,
        zusatz: i32,
    ) -> Result<(), String> {
        self.starten_kopf_in(0, zeiger, zeilen, spalten, zusatz)
    }

    /// Wie [`Karte::starten_kopf`], im Strom `strom`.
    pub(super) fn starten_kopf_in(
        &self,
        strom: usize,
        zeiger: [Zeiger; 4],
        zeilen: usize,
        spalten: usize,
        zusatz: i32,
    ) -> Result<(), String> {
        let gitter_x = zeilen.div_ceil(KOPF_ZEILEN);
        if gitter_x == 0 {
            return Ok(());
        }
        if self.nachgebildet() {
            return super::nachbaukarte::kopf_starten(zeiger, zeilen, spalten, zusatz);
        }
        let ganz = |n: usize| i32::try_from(n).map_err(|_| format!("{n} passt nicht in int32"));
        let mut werte: Vec<u64> = zeiger.to_vec();
        let mut zahlen: [i32; 3] = [ganz(zeilen)?, ganz(spalten)?, zusatz];
        let mut argumente: Vec<*mut c_void> = Vec::with_capacity(7);
        for w in werte.iter_mut() {
            argumente.push(w as *mut u64 as *mut c_void);
        }
        for n in zahlen.iter_mut() {
            argumente.push(n as *mut i32 as *mut c_void);
        }
        let f = self.kopf as *mut c_void;
        // SAFETY: wie in `starten`; Reihenfolge und Groesse der Signatur von
        // `myl_kopf` (vier Adressen, drei int32).
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.starten)(
                    f,
                    gitter_x as c_uint,
                    1,
                    1,
                    KOPF_BAHNEN,
                    KOPF_ZEILEN as c_uint,
                    1,
                    0,
                    strom as *mut c_void,
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Hip(h) => (h.starten)(
                    f,
                    gitter_x as c_uint,
                    1,
                    1,
                    KOPF_BAHNEN,
                    KOPF_ZEILEN as c_uint,
                    1,
                    0,
                    strom as *mut c_void,
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Nachbau => 0,
            }
        };
        self.api.pruefen("Kopf starten", e)
    }

    /// **Startet einen Kern mit Adressen und int32-Zahlen**, in dieser
    /// Reihenfolge wie in seiner Signatur, ueber `gitter` Fadengruppen zu
    /// `gruppe` Faeden (je x und y). Fuer die Kerne der Stufe 2b; nachgebildet
    /// rechnet die CPU mit ihren eigenen Kernen
    /// (`nachbaukarte::allgemein_starten`).
    pub(super) fn starten_allgemein(
        &self,
        kern: Allgemein,
        zeiger: &[Zeiger],
        zahlen: &[i32],
        gitter: (u32, u32),
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        self.starten_allgemein_in(0, kern, zeiger, zahlen, gitter, gruppe)
    }

    /// Wie [`Karte::starten_allgemein`], im Strom `strom` (0: der alte
    /// Standardstrom; sonst aus [`Karte::strom`]).
    pub(super) fn starten_allgemein_in(
        &self,
        strom: usize,
        kern: Allgemein,
        zeiger: &[Zeiger],
        zahlen: &[i32],
        gitter: (u32, u32),
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        self.starten_allgemein_z_in(strom, kern, zeiger, zahlen, (gitter.0, gitter.1, 1), gruppe)
    }

    /// Wie [`Karte::starten_allgemein_in`], mit einem Gitter in drei
    /// Dimensionen.
    pub(super) fn starten_allgemein_z_in(
        &self,
        strom: usize,
        kern: Allgemein,
        zeiger: &[Zeiger],
        zahlen: &[i32],
        gitter: (u32, u32, u32),
        gruppe: (u32, u32),
    ) -> Result<(), String> {
        if gitter.0 == 0 || gitter.1 == 0 || gitter.2 == 0 {
            return Ok(());
        }
        if self.nachgebildet() && gitter.2 != 1 {
            return Err("die nachgebildete Karte kennt kein Gitter in z".into());
        }
        if self.nachgebildet() {
            return super::nachbaukarte::allgemein_starten(
                kern,
                zeiger,
                zahlen,
                (gitter.0, gitter.1),
                gruppe,
            );
        }
        let mut werte: Vec<u64> = zeiger.to_vec();
        let mut ganze: Vec<i32> = zahlen.to_vec();
        let mut argumente: Vec<*mut c_void> = Vec::with_capacity(werte.len() + ganze.len());
        for w in werte.iter_mut() {
            argumente.push(w as *mut u64 as *mut c_void);
        }
        for n in ganze.iter_mut() {
            argumente.push(n as *mut i32 as *mut c_void);
        }
        let f = *self
            .allgemein
            .get(kern.nummer())
            .ok_or("Kern nicht geladen")? as *mut c_void;
        // SAFETY: wie in `starten`; der Aufrufer gibt Adressen und Zahlen in
        // der Reihenfolge und Groesse der Kernsignatur.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.starten)(
                    f,
                    gitter.0,
                    gitter.1,
                    gitter.2,
                    gruppe.0,
                    gruppe.1,
                    1,
                    0,
                    strom as *mut c_void,
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Hip(h) => (h.starten)(
                    f,
                    gitter.0,
                    gitter.1,
                    gitter.2,
                    gruppe.0,
                    gruppe.1,
                    1,
                    0,
                    strom as *mut c_void,
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Nachbau => 0,
            }
        };
        self.api.pruefen("Kern starten", e)
    }

    /// **Startet den Sammelkern** `myl_mv_sammel(auftraege, anzahl)` ueber
    /// `bloecke` Fadengruppen zu 32 x 8: `tabelle` zeigt auf `anzahl`
    /// Auftraege ([`super::Sammelauftrag`]) auf dieser Karte.
    pub fn starten_sammel(
        &self,
        tabelle: Zeiger,
        anzahl: usize,
        bloecke: usize,
    ) -> Result<(), String> {
        self.starten_sammel_in(0, tabelle, anzahl, bloecke)
    }

    /// Wie [`Karte::starten_sammel`], im Strom `strom`.
    pub(super) fn starten_sammel_in(
        &self,
        strom: usize,
        tabelle: Zeiger,
        anzahl: usize,
        bloecke: usize,
    ) -> Result<(), String> {
        if anzahl == 0 || bloecke == 0 {
            return Ok(());
        }
        if self.nachgebildet() {
            return super::nachbaukarte::sammel_starten(tabelle, anzahl);
        }
        let mut t = tabelle;
        let mut n = i32::try_from(anzahl).map_err(|_| format!("{anzahl} passt nicht in int32"))?;
        let mut gesamt =
            i32::try_from(bloecke).map_err(|_| format!("{bloecke} Fadengruppen sind zu viele"))?;
        let mut argumente: [*mut c_void; 3] = [
            &mut t as *mut u64 as *mut c_void,
            &mut n as *mut i32 as *mut c_void,
            &mut gesamt as *mut i32 as *mut c_void,
        ];
        let f = self.sammel as *mut c_void;
        let gitter = c_uint::try_from(bloecke)
            .map_err(|_| format!("{bloecke} Fadengruppen sind zu viele"))?;
        // SAFETY: wie in `starten`; Reihenfolge und Groesse der Signatur von
        // `myl_mv_sammel` (eine Adresse, ein int32).
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.starten)(
                    f,
                    gitter,
                    1,
                    1,
                    MV_BAHNEN,
                    SAMMEL_Y as c_uint,
                    1,
                    0,
                    strom as *mut c_void,
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Hip(h) => (h.starten)(
                    f,
                    gitter,
                    1,
                    1,
                    MV_BAHNEN,
                    SAMMEL_Y as c_uint,
                    1,
                    0,
                    strom as *mut c_void,
                    argumente.as_mut_ptr(),
                    std::ptr::null_mut(),
                ),
                Schnittstelle::Nachbau => 0,
            }
        };
        self.api.pruefen("Sammelkern starten", e)
    }

    /// **Erlaubt Kernen dieser Karte den Speicher von `andere`** (NVLink
    /// oder PCIe); ohne Treiberweg ein Fehler.
    pub(super) fn fremdzugriff(&self, andere: &Karte) -> Result<(), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("nur CUDA".into());
        };
        let f = c.fremdzugriff.ok_or("ohne cuCtxEnablePeerAccess")?;
        // SAFETY: `andere.kontext` ist der Hauptkontext der anderen Karte; der
        // eigene ist aktiv (der Aufrufer hat `aktivieren` gerufen).
        let e = unsafe { f(andere.kontext as *mut c_void, 0) };
        // 704: schon erlaubt.
        if e == 704 {
            return Ok(());
        }
        self.api.pruefen("Fremdzugriff", e)
    }

    /// **Der Strom `nr` (0 oder 1) dieser Karte**, nicht blockierend (er
    /// wartet nicht auf den alten Standardstrom und der nicht auf ihn),
    /// beim ersten Gebrauch angelegt. Der Aufrufer hat die Karte aktiviert.
    pub(super) fn strom(&self, nr: usize) -> Result<usize, String> {
        if let Some(s) = self.stroeme.get() {
            return s.get(nr).copied().ok_or_else(|| format!("kein Strom {nr}"));
        }
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("nur CUDA".into());
        };
        let anlegen = c.strom_anlegen.ok_or("ohne cuStreamCreate")?;
        let mut neu = [0usize; 2];
        for s in neu.iter_mut() {
            let mut p: *mut c_void = std::ptr::null_mut();
            // SAFETY: Zeiger auf eine lokale Variable; 1 = nicht blockierend.
            self.api
                .pruefen("Strom anlegen", unsafe { anlegen(&mut p, 1) })?;
            *s = p as usize;
        }
        let s = self.stroeme.get_or_init(|| neu);
        s.get(nr).copied().ok_or_else(|| format!("kein Strom {nr}"))
    }

    /// Ein Ereignis ohne Zeitmessung, wiederverwendbar.
    pub(super) fn ereignis_anlegen(&self) -> Result<usize, String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("nur CUDA".into());
        };
        let anlegen = c.ereignis_anlegen.ok_or("ohne Ereignisse")?;
        let mut e: *mut c_void = std::ptr::null_mut();
        // SAFETY: Zeiger auf eine lokale Variable; 2 = ohne Zeitmessung.
        self.api
            .pruefen("Ereignis anlegen", unsafe { anlegen(&mut e, 2) })?;
        Ok(e as usize)
    }

    /// Setzt `e` in den Strom `strom` dieser Karte.
    pub(super) fn ereignis_setzen(&self, e: usize, strom: usize) -> Result<(), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("nur CUDA".into());
        };
        let setzen = c.ereignis_setzen.ok_or("ohne Ereignisse")?;
        // SAFETY: `e` stammt aus `ereignis_anlegen`; der Strom aus `strom` oder null.
        self.api.pruefen("Ereignis setzen", unsafe {
            setzen(e as *mut c_void, strom as *mut c_void)
        })
    }

    /// **Der Wirt wartet, bis `e` erreicht ist** (nicht die ganze Karte).
    pub(super) fn ereignis_abwarten(&self, e: usize) -> Result<(), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("nur CUDA".into());
        };
        let f = c.ereignis_abwarten.ok_or("ohne cuEventSynchronize")?;
        // SAFETY: `e` stammt aus `ereignis_anlegen`.
        self.api
            .pruefen("Ereignis abwarten", unsafe { f(e as *mut c_void) })
    }

    /// **Der Strom dieser Karte wartet auf `e`** (ein Ereignis, auch einer
    /// anderen Karte), ohne dass der Wirt wartet.
    pub(super) fn warte_auf(&self, e: usize, strom: usize) -> Result<(), String> {
        let Schnittstelle::Cuda(c) = self.api else {
            return Err("nur CUDA".into());
        };
        let f = c.strom_wartet.ok_or("ohne cuStreamWaitEvent")?;
        // SAFETY: `e` stammt aus `ereignis_anlegen`; der Strom aus `strom` oder null.
        self.api.pruefen("auf Ereignis warten", unsafe {
            f(strom as *mut c_void, e as *mut c_void, 0)
        })
    }

    /// Gibt ein Ereignis aus [`Karte::ereignis_anlegen`] frei; danach wird
    /// es nicht mehr benutzt.
    pub(super) fn ereignis_freigeben(&self, e: usize) {
        if let Schnittstelle::Cuda(c) = self.api {
            if let Some(loeschen) = c.ereignis_loeschen {
                // SAFETY: `e` stammt aus `ereignis_anlegen` und ist noch nicht
                // freigegeben.
                unsafe { loeschen(e as *mut c_void) };
            }
        }
    }

    /// **Wartet nur auf den alten Standardstrom** (Strom 0), mit einem
    /// Ereignis darin; ohne Ereignisse (AMD, nachgebildet) auf die ganze Karte.
    ///
    /// ⚑ Nicht `warten`: Das wartet auf den ganzen Kontext und bricht eine
    /// Aufnahme ab, die ein anderer Faden gerade in einem Strom der Wege
    /// macht (gesehen: Fehler 901 und ein Haengen in den Tests). Die Stroeme
    /// der Wege sind nicht blockierend; der Standardstrom wartet nicht auf sie.
    pub(super) fn standardstrom_abwarten(&self) -> Result<(), String> {
        let mit_ereignis = matches!(self.api, Schnittstelle::Cuda(c) if c.ereignis_anlegen.is_some() && c.ereignis_setzen.is_some() && c.ereignis_abwarten.is_some());
        if !mit_ereignis {
            return self.warten();
        }
        let e = self.ereignis_anlegen()?;
        let r = self
            .ereignis_setzen(e, 0)
            .and_then(|()| self.ereignis_abwarten(e));
        self.ereignis_freigeben(e);
        r
    }

    /// Wartet, bis alles auf dieser Karte fertig ist.
    pub fn warten(&self) -> Result<(), String> {
        // SAFETY: ohne Argumente.
        let e = unsafe {
            match self.api {
                Schnittstelle::Cuda(c) => (c.warten)(),
                Schnittstelle::Hip(h) => (h.warten)(),
                Schnittstelle::Nachbau => 0,
            }
        };
        self.api.pruefen("warten", e)
    }
}

/// **Alle Karten eines Herstellers**, aufgebaut und uebersetzt, aber noch
/// nicht geprueft. Dazu die Gruende fuer jede Karte, die fehlt.
///
/// `Err` heisst: Der Hersteller ist auf dieser Maschine nicht da (keine
/// Bibliothek, kein Treiber, keine Karte).
pub(super) fn karten(h: Hersteller) -> Result<(Vec<Karte>, Vec<String>), String> {
    let api = schnittstelle(h)?;
    let mut karten = Vec::new();
    let mut gruende = Vec::new();
    // SAFETY: Initialisierung ohne Zeiger, Anzahl in eine lokale Variable.
    let anzahl = unsafe {
        let mut n: c_int = 0;
        match api {
            Schnittstelle::Cuda(c) => {
                api.pruefen("cuInit", (c.init)(0))?;
                api.pruefen("Karten zaehlen", (c.anzahl)(&mut n))?;
            }
            Schnittstelle::Hip(hip) => {
                api.pruefen("hipInit", (hip.init)(0))?;
                api.pruefen("Karten zaehlen", (hip.anzahl)(&mut n))?;
            }
            Schnittstelle::Nachbau => {}
        }
        n
    };
    if anzahl <= 0 {
        return Err("der Treiber meldet keine Karte".into());
    }
    let mut uebersetzt: Vec<(String, Vec<u8>)> = Vec::new();
    for nummer in 0..anzahl {
        match karte_aufbauen(h, api, nummer, &mut uebersetzt) {
            Ok(k) => karten.push(k),
            Err(grund) => gruende.push(format!("{} Karte {nummer}: {grund}", h.rechenweg())),
        }
    }
    Ok((karten, gruende))
}

fn karte_aufbauen(
    h: Hersteller,
    api: &'static Schnittstelle,
    nummer: i32,
    uebersetzt: &mut Vec<(String, Vec<u8>)>,
) -> Result<Karte, String> {
    let mut name = [0 as c_char; 256];
    let mut pci = [0 as c_char; 64];
    let (kontext, architektur, gewicht) = match api {
        Schnittstelle::Cuda(c) => {
            // SAFETY: lokale Zielvariablen, gueltige Nummer aus der Zaehlung.
            unsafe {
                let mut g: c_int = 0;
                api.pruefen("Karte holen", (c.geraet)(&mut g, nummer))?;
                api.pruefen("Name", (c.name)(name.as_mut_ptr(), name.len() as c_int, g))?;
                api.pruefen(
                    "PCI-Adresse",
                    (c.pci)(pci.as_mut_ptr(), pci.len() as c_int, g),
                )?;
                let (mut haupt, mut neben, mut sm) = (0, 0, 0);
                api.pruefen(
                    "Faehigkeit",
                    (c.merkmal)(&mut haupt, MERKMAL_FAEHIGKEIT_HAUPT, g),
                )?;
                api.pruefen(
                    "Faehigkeit",
                    (c.merkmal)(&mut neben, MERKMAL_FAEHIGKEIT_NEBEN, g),
                )?;
                api.pruefen(
                    "Multiprozessoren",
                    (c.merkmal)(&mut sm, MERKMAL_MULTIPROZESSOREN, g),
                )?;
                let mut k: *mut c_void = std::ptr::null_mut();
                api.pruefen("Kontext", (c.kontext_halten)(&mut k, g))?;
                api.pruefen("Kontext setzen", (c.kontext_setzen)(k))?;
                (k as usize, format!("{haupt}{neben}"), sm.max(1) as u32)
            }
        }
        Schnittstelle::Nachbau => {
            return Err("eine nachgebildete Karte wird nicht aufgebaut".into())
        }
        Schnittstelle::Hip(hip) => {
            // SAFETY: wie oben.
            unsafe {
                api.pruefen("Karte setzen", (hip.geraet_setzen)(nummer))?;
                api.pruefen(
                    "Name",
                    (hip.name)(name.as_mut_ptr(), name.len() as c_int, nummer),
                )?;
                api.pruefen(
                    "PCI-Adresse",
                    (hip.pci)(pci.as_mut_ptr(), pci.len() as c_int, nummer),
                )?;
            }
            (0, hip_architektur(hip, nummer), 1)
        }
    };
    // SAFETY: `name` und `pci` sind nullterminiert (vorbelegt mit Nullen,
    // der Treiber schreibt hoechstens einen Platz weniger).
    let name = unsafe { text(name.as_ptr()) };
    let pci = super::pci_normal(&unsafe { text(pci.as_ptr()) });
    let code = match uebersetzt.iter().find(|(a, _)| *a == architektur) {
        Some((_, c)) => c.clone(),
        None => {
            let c = uebersetzen(api, h, &architektur)?;
            uebersetzt.push((architektur.clone(), c.clone()));
            c
        }
    };
    let (w8a16, ternaer, vierbit, kopf, mv, sammel, allgemein) = laden(api, &code)?;
    let speicher = {
        let (mut frei, mut ganz) = (0usize, 0usize);
        // SAFETY: lokale Zielvariablen; die Karte ist gesetzt.
        let e = unsafe {
            match api {
                Schnittstelle::Cuda(c) => (c.speicher)(&mut frei, &mut ganz),
                Schnittstelle::Hip(hip) => (hip.speicher)(&mut frei, &mut ganz),
                Schnittstelle::Nachbau => 1,
            }
        };
        if e == 0 {
            (frei, ganz)
        } else {
            (0, 0)
        }
    };
    Ok(Karte {
        hersteller: h,
        nummer,
        name,
        pci,
        architektur: match h {
            Hersteller::Nvidia => format!("sm_{architektur}"),
            Hersteller::Amd => architektur,
        },
        gewicht,
        speicher,
        api,
        kontext,
        w8a16,
        ternaer,
        vierbit,
        kopf,
        mv,
        sammel,
        stroeme: std::sync::OnceLock::new(),
        zwischen: std::sync::Mutex::new((0, 0)),
        allgemein,
        sperre: Mutex::new(Vorrat::default()),
        teile: AtomicUsize::new(0),
        zeilen: AtomicUsize::new(0),
        ausgefallen: AtomicBool::new(false),
    })
}

/// **Nachgebildete Karten** (`MYL_GPU_NACHBAU`), numeriert ab null, mit
/// der Adresse `nachbau:N`. Siehe `super::nachbaukarte`.
pub(super) fn nachbaukarten(anzahl: usize, h: Hersteller) -> Vec<Karte> {
    (0..anzahl)
        .map(|i| Karte {
            hersteller: h,
            nummer: i as i32,
            name: format!("Nachbau {i}"),
            pci: format!("nachbau:{i}"),
            architektur: "nachbau".into(),
            gewicht: 1,
            speicher: (0, 0),
            api: &NACHBAU,
            kontext: 0,
            w8a16: 0,
            ternaer: 0,
            vierbit: 0,
            kopf: 0,
            mv: [0; 3],
            sammel: 0,
            stroeme: std::sync::OnceLock::new(),
            zwischen: std::sync::Mutex::new((0, 0)),
            allgemein: Vec::new(),
            sperre: Mutex::new(Vorrat::default()),
            teile: AtomicUsize::new(0),
            zeilen: AtomicUsize::new(0),
            ausgefallen: AtomicBool::new(false),
        })
        .collect()
}

/// **Der Architekturname einer AMD-Karte** (`gfx942:sramecc+:xnack-`).
///
/// ⚑ **Gesucht statt gelesen.** Die Eigenschaften sind eine Struktur,
/// deren Aufbau sich zwischen ROCm-Fassungen aendert; ein fester Versatz
/// waere eine Wette auf eine Fassung. Der Name steht darin als
/// Zeichenkette mit `gfx` vorn, und genau danach wird gesucht. Der Puffer
/// ist weit groesser als jede bekannte Fassung der Struktur.
///
/// ⚠️ Findet sich nichts, bleibt die Angabe leer, und hiprtc uebersetzt
/// fuer die gesetzte Karte. `MYL_HIP_ARCH` geht beidem vor.
fn hip_architektur(hip: &Hip, nummer: i32) -> String {
    if let Ok(a) = std::env::var("MYL_HIP_ARCH") {
        if !a.trim().is_empty() {
            return a.trim().to_string();
        }
    }
    let Some(eigenschaften) = hip.eigenschaften else {
        return String::new();
    };
    let mut puffer = vec![0u8; 64 * 1024];
    // SAFETY: Der Puffer ist groesser als jede Fassung der Struktur.
    if unsafe { eigenschaften(puffer.as_mut_ptr() as *mut c_void, nummer) } != 0 {
        return String::new();
    }
    architektur_suchen(&puffer)
}

/// Sucht `gfx` gefolgt von Ziffern oder Kleinbuchstaben, bis zur Null.
pub(super) fn architektur_suchen(puffer: &[u8]) -> String {
    let mut i = 0;
    while i + 4 <= puffer.len() {
        if &puffer[i..i + 3] == b"gfx" && puffer[i + 3].is_ascii_alphanumeric() {
            let ende = puffer[i..]
                .iter()
                .position(|&b| b == 0)
                .map(|p| i + p)
                .unwrap_or(puffer.len());
            let kandidat = &puffer[i..ende];
            if kandidat
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b == b':' || b == b'+' || b == b'-')
            {
                return String::from_utf8_lossy(kandidat).into_owned();
            }
        }
        i += 1;
    }
    String::new()
}

/// **Uebersetzt die Kerne** fuer eine Architektur und gibt den Code zurueck,
/// den der Treiber laedt.
fn uebersetzen(api: &Schnittstelle, h: Hersteller, architektur: &str) -> Result<Vec<u8>, String> {
    let rtc = api.rtc().ok_or("ohne Uebersetzer")?;
    let quelle = std::ffi::CString::new(QUELLE).expect("kerne.cu ohne Nullbyte");
    let dateiname = c"kerne.cu";
    let rtc_pruefen = |wo: &str, e: Ergebnis| -> Result<(), String> {
        if e == 0 {
            Ok(())
        } else {
            // SAFETY: statische Zeichenkette oder null.
            Err(format!("{wo} ({}): {}", rtc.bibliothek, unsafe {
                text((rtc.fehlertext)(e))
            }))
        }
    };
    // ⚑ **Erst Maschinencode, dann PTX.** CUBIN fuer `sm_XY` laeuft auf
    // jedem Treiber, der die Karte kennt; PTX braucht einen Treiber, der
    // die PTX-Fassung des Uebersetzers versteht, und ist deshalb nur der
    // Rueckfall.
    let versuche: Vec<(Vec<String>, bool)> = match h {
        Hersteller::Nvidia => vec![
            (
                vec![
                    format!("--gpu-architecture=sm_{architektur}"),
                    "--device-int128".to_string(),
                ],
                true,
            ),
            (
                vec![
                    format!("--gpu-architecture=compute_{architektur}"),
                    "--device-int128".to_string(),
                ],
                false,
            ),
        ],
        Hersteller::Amd if architektur.is_empty() => vec![(Vec::new(), true)],
        Hersteller::Amd => vec![(vec![format!("--offload-arch={architektur}")], true)],
    };
    let mut gruende = Vec::new();
    for (optionen, maschinencode) in versuche {
        if maschinencode && (rtc.code_groesse.is_none() || rtc.code.is_none()) {
            gruende.push("kein Maschinencode in dieser Fassung".to_string());
            continue;
        }
        if !maschinencode && (rtc.ptx_groesse.is_none() || rtc.ptx.is_none()) {
            continue;
        }
        let c_opt: Vec<std::ffi::CString> = optionen
            .iter()
            .map(|o| std::ffi::CString::new(o.as_str()).expect("Option ohne Nullbyte"))
            .collect();
        let zeiger: Vec<*const c_char> = c_opt.iter().map(|o| o.as_ptr()).collect();
        let mut programm: *mut c_void = std::ptr::null_mut();
        // SAFETY: Quelle und Name sind nullterminiert und leben ueber den
        // Aufruf; keine Kopfdateien.
        rtc_pruefen("Programm anlegen", unsafe {
            (rtc.anlegen)(
                &mut programm,
                quelle.as_ptr(),
                dateiname.as_ptr(),
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        })?;
        // SAFETY: `programm` ist frisch angelegt; die Optionen leben bis hier.
        let e = unsafe { (rtc.uebersetzen)(programm, zeiger.len() as c_int, zeiger.as_ptr()) };
        let ergebnis = if e != 0 {
            Err(format!(
                "{}: {}",
                optionen.join(" "),
                protokoll(rtc, programm)
            ))
        } else {
            let (groesse, holen) = if maschinencode {
                (
                    rtc.code_groesse.expect("geprueft"),
                    rtc.code.expect("geprueft"),
                )
            } else {
                (
                    rtc.ptx_groesse.expect("geprueft"),
                    rtc.ptx.expect("geprueft"),
                )
            };
            let mut n = 0usize;
            // SAFETY: Groesse in eine lokale Variable, dann genau so viele
            // Byte in einen Puffer dieser Groesse.
            unsafe {
                rtc_pruefen("Codegroesse", groesse(programm, &mut n)).and_then(|_| {
                    let mut code = vec![0u8; n];
                    rtc_pruefen(
                        "Code holen",
                        holen(programm, code.as_mut_ptr() as *mut c_char),
                    )
                    .map(|_| code)
                })
            }
        };
        // SAFETY: Das Programm wird danach nicht mehr benutzt.
        unsafe {
            (rtc.loeschen)(&mut programm);
        }
        match ergebnis {
            Ok(mut code) => {
                // PTX ist Text und muss nullterminiert beim Treiber ankommen.
                if !maschinencode && code.last() != Some(&0) {
                    code.push(0);
                }
                return Ok(code);
            }
            Err(g) => gruende.push(g),
        }
    }
    Err(format!("Kerne nicht uebersetzbar: {}", gruende.join("; ")))
}

fn protokoll(rtc: &Rtc, programm: *mut c_void) -> String {
    let mut n = 0usize;
    // SAFETY: wie beim Code: erst die Groesse, dann ein Puffer genau dieser
    // Groesse.
    unsafe {
        if (rtc.protokoll_groesse)(programm, &mut n) != 0 || n == 0 {
            return "ohne Protokoll".into();
        }
        let mut t = vec![0u8; n];
        if (rtc.protokoll)(programm, t.as_mut_ptr() as *mut c_char) != 0 {
            return "ohne Protokoll".into();
        }
        let t = String::from_utf8_lossy(&t)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        // Die ersten Zeilen genuegen; ein Protokoll kann lang sein.
        t.lines().take(20).collect::<Vec<_>>().join("\n")
    }
}

/// Laedt den Code als Modul auf der gesetzten Karte und holt die drei Kerne.
/// Die Griffe der Kerne: Kacheln (int8, ternaer, vier Bit), Kopf, Vektoren,
/// Sammelkern, Zustandsschritt.
type Griffe = (usize, usize, usize, usize, [usize; 3], usize, Vec<usize>);

fn laden(api: &Schnittstelle, code: &[u8]) -> Result<Griffe, String> {
    let mut modul: *mut c_void = std::ptr::null_mut();
    let (laden, funktion) = match api {
        Schnittstelle::Cuda(c) => (c.modul_laden, c.funktion),
        Schnittstelle::Hip(h) => (h.modul_laden, h.funktion),
        Schnittstelle::Nachbau => return Err("eine nachgebildete Karte laedt kein Modul".into()),
    };
    // SAFETY: `code` ist ein vollstaendiges Modul aus dem Uebersetzer; das
    // Modul bleibt geladen, solange der Prozess lebt.
    api.pruefen("Modul laden", unsafe {
        laden(&mut modul, code.as_ptr() as *const c_void)
    })?;
    let holen = |name: &std::ffi::CStr| -> Result<usize, String> {
        let mut f: *mut c_void = std::ptr::null_mut();
        // SAFETY: Modul eben geladen, Name nullterminiert.
        api.pruefen(&format!("Kern {name:?}"), unsafe {
            funktion(&mut f, modul, name.as_ptr())
        })?;
        Ok(f as usize)
    };
    let mv = [holen(c"myl_mv8")?, holen(c"myl_mv3")?, holen(c"myl_mv4")?];
    Ok((
        holen(c"myl_w8a16")?,
        holen(c"myl_ternaer")?,
        holen(c"myl_vierbit")?,
        holen(c"myl_kopf")?,
        mv,
        holen(c"myl_mv_sammel")?,
        Allgemein::ALLE
            .iter()
            .map(|a| holen(a.name()))
            .collect::<Result<Vec<_>, _>>()?,
    ))
}

#[cfg(test)]
mod proben {
    use super::*;

    /// ⚑ **Der Architekturname wird gefunden**, wo immer er in der Struktur
    /// steht, und der Kartenname davor stoert nicht.
    #[test]
    fn die_architektur_wird_gesucht() {
        let mut p = vec![0u8; 2048];
        p[..19].copy_from_slice(b"AMD Instinct MI300X");
        p[1100..1122].copy_from_slice(b"gfx942:sramecc+:xnack-");
        assert_eq!(architektur_suchen(&p), "gfx942:sramecc+:xnack-");
        assert_eq!(architektur_suchen(&[0u8; 64]), "");
        // Ein Name, der nur `gfx` enthaelt und dann Unsinn, zaehlt nicht.
        let mut q = vec![0u8; 64];
        q[..6].copy_from_slice(b"gfx $x");
        assert_eq!(architektur_suchen(&q), "");
    }

    /// ⚑ **Eine ausdrueckliche Angabe geht vor**, dann die Liste.
    #[test]
    fn die_namen_beginnen_mit_der_angabe() {
        let n = namen("MYL_GIBT_ES_NICHT_PROBE", &["a.so"], &["a.dll"], None);
        assert_eq!(n.len(), 1);
        assert!(n[0] == "a.so" || n[0] == "a.dll");
    }
}
