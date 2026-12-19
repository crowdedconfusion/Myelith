//! Die Anbindung an Metal: Geraet, Shader, Puffer, Befehlspuffer.
//!
//! ⚑ **Ueber `objc2-metal`.** Die fruehere Kiste `metal` erklaert sich in
//! ihrem eigenen README fuer veraltet und verweist auf diese; auch
//! `candle-metal-kernels` haengt an ihr. Uebersetzt wird sie nur fuer
//! `target_os = "macos"` und nur hinter dem Feature `metal`.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLCreateSystemDefaultDevice, MTLDevice,
    MTLLanguageVersion, MTLLibrary, MTLResourceOptions, MTLSize,
};

/// Die Shaderquelle, im Baum als eigene Datei, damit sie lesbar bleibt
/// und der Gleitkomma-Audit sie findet.
const QUELLE: &str = include_str!("w8a16.metal");

/// Das Kachelmass des Produkts, wie im Shader.
const KACHEL_EINGABEN: usize = 16;
const KACHEL_ZEILEN: usize = 64;
const SIMD_GRUPPEN: usize = 4;

type Puffer = Retained<ProtocolObject<dyn MTLBuffer>>;

/// Ein Stapel fuer [`Kontext::rechnen_viele`].
pub(super) struct Job<'a> {
    pub xs: &'a [&'a [i16]],
    pub w: &'a [i8],
    pub spalten: usize,
    pub abstaende: &'a [i8],
}

/// Ein Stapel auf ternaeren Gewichten fuer [`Kontext::rechnen_ternaer`]:
/// Muster und Betraege wie in `crate::ternaer`.
pub(super) struct Ternaerjob<'a> {
    pub xs: &'a [&'a [i16]],
    pub muster: &'a [u8],
    pub betraege: &'a [i16],
    pub spalten: usize,
    pub abstaende: &'a [i8],
}

/// Ein Stapel auf Gewichten in vier Bit fuer [`Kontext::rechnen_vierbit`]:
/// Codes und Gitter wie in `crate::vierbit`.
pub(super) struct Vierbitjob<'a> {
    pub xs: &'a [&'a [i16]],
    pub codes: &'a [u8],
    pub gitter: &'a [u8],
    pub spalten: usize,
    pub abstaende: &'a [i8],
}

#[repr(C)]
struct Summenform {
    spalten: i32,
    eingaben: i32,
}

#[repr(C)]
struct Entpackform {
    zeilen: i32,
    spalten: i32,
}

#[repr(C)]
struct Gruppenform {
    zeilen: i32,
    spalten: i32,
    eingaben: i32,
    kacheln_x: i32,
    breite: i32,
}

/// Die grossen Arbeitspuffer des ternaeren Wegs, ueber die Aufrufe hinweg
/// behalten.
///
/// ⚑ **Warum behalten.** Eine Matrix des 27B entpackt in 89 MB, dazu rund
/// 100 MB Teilprodukte und Summen; je Aufruf neu belegt, liesse Metal jede
/// Seite erst nullen. Hier waechst jeder Puffer auf den groessten Bedarf und
/// bleibt. **Keiner wird vor dem Schreiben gelesen**: Der Shader entpackt
/// jede Zeile ganz, schreibt jedes Teilprodukt vor dem Lesen und setzt die
/// Summen bei der ersten Gruppe, statt zu addieren.
#[derive(Default)]
struct Vorrat {
    codes: Option<Puffer>,
    zwischen: Option<Puffer>,
    summen: Option<Puffer>,
    /// Die Summen der Eingaben je Gruppe, nur fuer vier Bit.
    xsummen: Option<Puffer>,
    /// ⚑ **Die vier Puffer der int8-Buendel** (2026-11-11). Bis dahin legte
    /// [`Kontext::rechnen_viele`] sie je Aufruf frisch an, und jede ihrer
    /// Seiten kostete beim ersten Zugriff der CPU einen Seitenfehler:
    /// abgetastet beim Encoder von whisper ein Viertel der Kernzeit allein
    /// im Lesen der Ausgabe. Jeder der vier wird vor dem Rechnen ganz
    /// beschrieben (Eingaben und Abstaende von der CPU, Teilprodukte und
    /// Ausgaben vom Shader), ein alter Inhalt bleibt also nie stehen.
    eingaben: Option<Puffer>,
    teile: Option<Puffer>,
    abstaende: Option<Puffer>,
    ausgaben: Option<Puffer>,
}

// SAFETY: Ein `MTLBuffer` darf von jedem Faden benutzt werden; nicht
// faedensicher ist allein der Zugriff auf seinen Inhalt. Der Vorrat liegt
// in der Sperre des Kontexts, und wer einen dieser Puffer liest oder
// beschreibt (die CPU oder ein Befehlspuffer), haelt sie fuer die ganze
// Dauer des Aufrufs.
unsafe impl Send for Vorrat {}

#[repr(C)]
struct Produktform {
    zeilen: i32,
    spalten: i32,
    eingaben: i32,
}

#[repr(C)]
struct Nachlaufform {
    zeilen: i32,
    stapel: i32,
}

struct Kontext {
    geraet: Retained<ProtocolObject<dyn MTLDevice>>,
    schlange: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    produkt: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    nachlauf: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    nachlauf_a8: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    entpacken: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gruppenprodukt: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    nachlauf_breit: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    entpacken_vierbit: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gruppensummen: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    gruppenprodukt_vierbit: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    /// ⚑ **Ein Befehlspuffer zur Zeit.** Die Puffer eines Aufrufs gehoeren
    /// ihm allein; die Sperre haelt zwei Aufrufer auseinander, die sonst
    /// dieselbe Schlange und dieselbe Speicherbandbreite teilten. Sie
    /// haelt zugleich die behaltenen Arbeitspuffer ([`Vorrat`]).
    sperre: Mutex<Vorrat>,
}

/// Warum es keinen Kontext gibt.
#[derive(Debug, Clone)]
pub(super) enum Ohne {
    /// Diese Maschine hat keine Metal-GPU.
    KeinGeraet,
    /// Es gibt eine GPU, aber der Aufbau ist gescheitert: Shader,
    /// Pipeline, Befehlsschlange.
    Aufbau(String),
    /// ⛔️ Es gibt eine GPU, und sie rechnet **anders** als die CPU.
    Selbstpruefung(String),
}

impl std::fmt::Display for Ohne {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ohne::KeinGeraet => write!(f, "keine Metal-GPU"),
            Ohne::Aufbau(grund) => write!(f, "Aufbau gescheitert: {grund}"),
            Ohne::Selbstpruefung(grund) => write!(f, "rechnet anders als die CPU: {grund}"),
        }
    }
}

/// Der Kontext, einmal je Prozess aufgebaut und geprueft.
///
/// ⚑ **Die drei Gruende bleiben getrennt.** Eine Maschine ohne GPU ist
/// kein Fehler; eine GPU, die anders rechnet, ist einer, und die
/// Pruefungen muessen das eine ueberspringen und am anderen scheitern.
fn zustand() -> &'static Result<Kontext, Ohne> {
    static K: OnceLock<Result<Kontext, Ohne>> = OnceLock::new();
    K.get_or_init(|| {
        let k = Kontext::neu().inspect_err(|grund| match grund {
            Ohne::KeinGeraet => {}
            anders => eprintln!("⚠️ Metal: {anders}; es rechnet die CPU"),
        })?;
        match k.selbstpruefung() {
            Ok(()) => Ok(k),
            Err(grund) => {
                eprintln!("⛔️ Metal: Selbstpruefung gescheitert ({grund}); es rechnet die CPU");
                Err(Ohne::Selbstpruefung(grund))
            }
        }
    })
}

fn kontext() -> Option<&'static Kontext> {
    zustand().as_ref().ok()
}

/// Fuer die Pruefungen: `Ok` mit GPU, `Err(KeinGeraet)` zum Ueberspringen,
/// jeder andere Fehler laesst sie scheitern.
#[cfg(test)]
pub(super) fn bereit() -> Result<(), Ohne> {
    zustand().as_ref().map(|_| ()).map_err(Clone::clone)
}

/// Rechnet ohne Schwelle und ohne Rueckfall, fuer die Pruefungen.
#[cfg(test)]
pub(super) fn direkt(
    xs: &[&[i16]],
    w: &[i8],
    in_features: usize,
    abstaende: &[i8],
) -> Option<Result<Vec<Vec<i16>>, String>> {
    kontext().map(|k| k.rechnen(xs, w, in_features, abstaende))
}

/// [`stapel_a8`] ohne Zaehler, fuer die Pruefungen.
#[cfg(test)]
pub(super) fn direkt_a8(
    xs: &[&[i8]],
    w: &[i8],
    in_features: usize,
    abstaende: &[i8],
) -> Option<Result<Vec<Vec<i16>>, String>> {
    kontext().map(|k| k.rechnen_a8(xs, w, in_features, abstaende))
}

/// **W8A8 auf der GPU** (siehe [`Kontext::rechnen_a8`]), oder `None`: Dann
/// rechnet die CPU dieselbe Zahl.
pub(super) fn stapel_a8(
    xs: &[&[i8]],
    w: &[i8],
    in_features: usize,
    abstaende: &[i8],
) -> Option<Vec<Vec<i16>>> {
    let k = kontext()?;
    match k.rechnen_a8(xs, w, in_features, abstaende) {
        Ok(aus) => {
            super::GERECHNET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(aus)
        }
        Err(grund) => {
            eprintln!("⚠️ Metal: {grund}; dieses W8A8-Buendel rechnet die CPU");
            None
        }
    }
}

pub(super) fn grund() -> Option<String> {
    zustand().as_ref().err().map(|o| o.to_string())
}

pub(super) fn verfuegbar() -> bool {
    kontext().is_some()
}

pub(super) fn stapel_viele(jobs: &[Job<'_>]) -> Option<Vec<Vec<Vec<i16>>>> {
    let k = kontext()?;
    match k.rechnen_viele(jobs) {
        Ok(aus) => {
            super::GERECHNET.fetch_add(jobs.len(), std::sync::atomic::Ordering::Relaxed);
            Some(aus)
        }
        Err(grund) => {
            eprintln!("⚠️ Metal: {grund}; diese Buendelung rechnet die CPU");
            None
        }
    }
}

pub(super) fn stapel_ternaer(job: &Ternaerjob<'_>) -> Option<Vec<Vec<i16>>> {
    let k = kontext()?;
    match k.rechnen_ternaer(job) {
        Ok(aus) => {
            super::GERECHNET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(aus)
        }
        Err(grund) => {
            eprintln!("⚠️ Metal: {grund}; diese Buendelung rechnet die CPU");
            None
        }
    }
}

pub(super) fn stapel_vierbit(jobs: &[Vierbitjob<'_>]) -> Option<Vec<Vec<Vec<i16>>>> {
    let k = kontext()?;
    match k.rechnen_vierbit(jobs) {
        Ok(aus) => {
            super::GERECHNET.fetch_add(jobs.len(), std::sync::atomic::Ordering::Relaxed);
            Some(aus)
        }
        Err(grund) => {
            eprintln!("⚠️ Metal: {grund}; diese Buendelung rechnet die CPU");
            None
        }
    }
}

/// Rechnet ohne Schwelle und ohne Rueckfall, fuer die Pruefungen.
#[cfg(test)]
pub(super) fn direkt_vierbit(
    jobs: &[Vierbitjob<'_>],
) -> Option<Result<Vec<Vec<Vec<i16>>>, String>> {
    kontext().map(|k| k.rechnen_vierbit(jobs))
}

/// Rechnet ohne Schwelle und ohne Rueckfall, fuer die Pruefungen.
#[cfg(test)]
pub(super) fn direkt_ternaer(job: &Ternaerjob<'_>) -> Option<Result<Vec<Vec<i16>>, String>> {
    kontext().map(|k| k.rechnen_ternaer(job))
}

pub(super) fn stapel(
    xs: &[&[i16]],
    w: &[i8],
    in_features: usize,
    abstaende: &[i8],
) -> Option<Vec<Vec<i16>>> {
    let k = kontext()?;
    match k.rechnen(xs, w, in_features, abstaende) {
        Ok(aus) => {
            super::GERECHNET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(aus)
        }
        Err(grund) => {
            eprintln!("⚠️ Metal: {grund}; diese Buendelung rechnet die CPU");
            None
        }
    }
}

impl Kontext {
    fn neu() -> Result<Self, Ohne> {
        let geraet = MTLCreateSystemDefaultDevice().ok_or(Ohne::KeinGeraet)?;
        Self::aufbauen(geraet).map_err(Ohne::Aufbau)
    }

    fn aufbauen(geraet: Retained<ProtocolObject<dyn MTLDevice>>) -> Result<Self, String> {
        let optionen = MTLCompileOptions::new();
        // ⚑ **Shadersprache 4.0**, sonst kennt der Uebersetzer weder
        // `metal_tensor` noch `matmul2d`.
        optionen.setLanguageVersion(MTLLanguageVersion::Version4_0);
        let bibliothek = geraet
            .newLibraryWithSource_options_error(&NSString::from_str(QUELLE), Some(&optionen))
            .map_err(|e| format!("Shader nicht uebersetzbar: {}", e.localizedDescription()))?;
        let pipeline = |name: &str| {
            let funktion = bibliothek
                .newFunctionWithName(&NSString::from_str(name))
                .ok_or_else(|| format!("Shaderfunktion {name} fehlt"))?;
            geraet
                .newComputePipelineStateWithFunction_error(&funktion)
                .map_err(|e| format!("Pipeline {name}: {}", e.localizedDescription()))
        };
        let produkt = pipeline("produkt")?;
        let nachlauf = pipeline("nachlauf")?;
        let nachlauf_a8 = pipeline("nachlauf_a8")?;
        let entpacken = pipeline("entpacken")?;
        let gruppenprodukt = pipeline("gruppenprodukt")?;
        let nachlauf_breit = pipeline("nachlauf_breit")?;
        let entpacken_vierbit = pipeline("entpacken_vierbit")?;
        let gruppensummen = pipeline("gruppensummen")?;
        let gruppenprodukt_vierbit = pipeline("gruppenprodukt_vierbit")?;
        let schlange = geraet.newCommandQueue().ok_or("keine Befehlsschlange")?;
        Ok(Kontext {
            geraet,
            schlange,
            produkt,
            nachlauf,
            nachlauf_a8,
            entpacken,
            gruppenprodukt,
            nachlauf_breit,
            entpacken_vierbit,
            gruppensummen,
            gruppenprodukt_vierbit,
            sperre: Mutex::new(Vorrat::default()),
        })
    }

    fn neuer_puffer(&self, bytes: usize) -> Result<Puffer, String> {
        self.geraet
            .newBufferWithLength_options(bytes.max(1), MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| format!("kein Puffer ueber {bytes} Byte"))
    }

    /// Die Gewichte als Puffer, **ohne Kopie**, wo es geht.
    ///
    /// ⚑ **Seitenweise gerundet.** Metal verlangt fuer einen Puffer ueber
    /// fremdem Speicher Seitengrenzen. Die Gewichte beginnen selten an
    /// einer; der Puffer umfasst deshalb die Seiten, in denen sie liegen,
    /// und der Shader liest ab dem Versatz. Diese Seiten gehoeren ganz zur
    /// Abbildung oder zum Heap, in dem die Gewichte liegen, denn eine
    /// Seite ist die kleinste Einheit, in der Speicher vergeben wird.
    ///
    /// ⚑ **Kein Zwischenspeicher je Adresse.** Der Puffer lebt genau so
    /// lange wie dieser Aufruf und damit kuerzer als die Ausleihe der
    /// Gewichte. Ein Speicher je Adresse haette nach dem Freigeben eines
    /// Vektors an derselben Stelle andere Zahlen gefunden.
    fn gewichtspuffer(&self, w: &[i8]) -> Result<(Puffer, usize), String> {
        // SAFETY: `i8` und `u8` haben dieselbe Groesse und Ausrichtung.
        self.fremdpuffer(unsafe { std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len()) })
    }

    /// Wie [`Self::gewichtspuffer`], fuer beliebige Bytes (die Muster und
    /// die Betraege ternaerer Gewichte).
    fn fremdpuffer(&self, w: &[u8]) -> Result<(Puffer, usize), String> {
        let seite = seitengroesse();
        let anfang = w.as_ptr() as usize;
        let basis = anfang & !(seite - 1);
        let ende = (anfang + w.len()).div_ceil(seite) * seite;
        if let Some(zeiger) = NonNull::new(basis as *mut c_void) {
            // SAFETY: `basis..ende` umfasst genau die Seiten, in denen `w`
            // liegt; sie sind lesbar, solange `w` ausgeliehen ist, und der
            // Puffer wird vor dem Ende dieser Ausleihe freigegeben. Der
            // Shader schreibt nicht in Puffer 0.
            let puffer = unsafe {
                self.geraet
                    .newBufferWithBytesNoCopy_length_options_deallocator(
                        zeiger,
                        ende - basis,
                        MTLResourceOptions::StorageModeShared,
                        None,
                    )
            };
            if let Some(p) = puffer {
                return Ok((p, anfang - basis));
            }
        }
        // Rueckfall: kopieren. Gleiche Zahlen, mehr Speicher.
        let p = self.neuer_puffer(w.len())?;
        // SAFETY: `p` ist frisch, mindestens `w.len()` Byte gross und
        // gehoert nur diesem Aufruf.
        unsafe {
            std::ptr::copy_nonoverlapping(w.as_ptr(), p.contents().as_ptr() as *mut u8, w.len());
        }
        Ok((p, 0))
    }

    /// Ein behaltener Arbeitspuffer mit mindestens `bytes` Byte.
    fn arbeitspuffer(&self, platz: &mut Option<Puffer>, bytes: usize) -> Result<Puffer, String> {
        match platz {
            Some(p) if p.length() >= bytes => Ok(p.clone()),
            _ => {
                let neu = self.neuer_puffer(bytes)?;
                *platz = Some(neu.clone());
                Ok(neu)
            }
        }
    }

    /// **Ein Stapel auf ternaeren Gewichten**: entpacken, je Gruppe
    /// multiplizieren und mit dem Betrag gewichten, umskalieren. Die
    /// Schritte stehen im Shader; die Eingaben sind zerlegt wie beim
    /// int8-Weg (`mod.rs`).
    fn rechnen_ternaer(&self, job: &Ternaerjob<'_>) -> Result<Vec<Vec<i16>>, String> {
        let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
        if zeilen == 0 || stapel == 0 {
            return Ok(vec![Vec::new(); stapel]);
        }
        let gruppen = spalten / 128;
        if spalten == 0 || spalten % 128 != 0 {
            return Err(format!("{spalten} Spalten sind kein Vielfaches von 128"));
        }
        if job.muster.len() != zeilen * spalten / 4 || job.betraege.len() != zeilen * gruppen {
            return Err(format!(
                "{} Musterbytes und {} Betraege passen nicht zu {zeilen} x {spalten}",
                job.muster.len(),
                job.betraege.len()
            ));
        }
        for x in job.xs {
            if x.len() != spalten {
                return Err(format!("Eingabe mit {} statt {spalten} Elementen", x.len()));
            }
        }
        let eingaben = 2 * stapel + 1;
        let (kacheln_x, kacheln_y) = (
            zeilen.div_ceil(KACHEL_ZEILEN),
            eingaben.div_ceil(KACHEL_EINGABEN),
        );
        let zu_gross = |n: usize| n > i32::MAX as usize;
        if zu_gross(eingaben * spalten) || zu_gross(eingaben * zeilen) || zu_gross(zeilen * spalten)
        {
            return Err(format!(
                "{zeilen} x {spalten} bei {stapel} Eingaben sprengt die Indizes des Shaders"
            ));
        }

        let mut vorrat = self.sperre.lock().unwrap_or_else(|e| e.into_inner());
        let (muster, muster_versatz) = self.fremdpuffer(job.muster)?;
        // SAFETY: `i16` als Bytes gelesen; die Laenge ist die des Ausschnitts.
        let (betraege, betraege_versatz) = self.fremdpuffer(unsafe {
            std::slice::from_raw_parts(job.betraege.as_ptr() as *const u8, job.betraege.len() * 2)
        })?;
        let codes = self.arbeitspuffer(&mut vorrat.codes, zeilen * spalten)?;
        let zwischen = self.arbeitspuffer(
            &mut vorrat.zwischen,
            kacheln_x * kacheln_y * KACHEL_ZEILEN * KACHEL_EINGABEN * 4,
        )?;
        let summen = self.arbeitspuffer(&mut vorrat.summen, eingaben * zeilen * 8)?;
        let x = self.neuer_puffer(eingaben * spalten)?;
        let abst = self.neuer_puffer(zeilen)?;
        let aus = self.neuer_puffer(stapel * zeilen * 2)?;

        // SAFETY: `x` und `abst` sind frisch und gehoeren nur diesem Aufruf;
        // geschrieben werden genau `eingaben * spalten` und `zeilen` Byte.
        unsafe {
            let ziel = std::slice::from_raw_parts_mut(
                x.contents().as_ptr() as *mut i8,
                eingaben * spalten,
            );
            let (hoch, rest) = ziel.split_at_mut(stapel * spalten);
            let (niedrig, einsen) = rest.split_at_mut(stapel * spalten);
            for (b, eingabe) in job.xs.iter().enumerate() {
                let h = &mut hoch[b * spalten..(b + 1) * spalten];
                let l = &mut niedrig[b * spalten..(b + 1) * spalten];
                for ((h, l), &wert) in h.iter_mut().zip(l.iter_mut()).zip(eingabe.iter()) {
                    (*h, *l) = super::zerlegen(wert);
                }
            }
            einsen.fill(1);
            std::ptr::copy_nonoverlapping(
                job.abstaende.as_ptr(),
                abst.contents().as_ptr() as *mut i8,
                zeilen,
            );
        }

        let puffer = self.schlange.commandBuffer().ok_or("kein Befehlspuffer")?;
        let kodierer = puffer.computeCommandEncoder().ok_or("kein Kodierer")?;
        let breite = self.gruppenprodukt.threadExecutionWidth() * SIMD_GRUPPEN;
        let entpackform = Entpackform {
            zeilen: zeilen as i32,
            spalten: spalten as i32,
        };
        let gruppenform = Gruppenform {
            zeilen: zeilen as i32,
            spalten: spalten as i32,
            eingaben: eingaben as i32,
            kacheln_x: kacheln_x as i32,
            breite: breite as i32,
        };
        let nachlaufform = Nachlaufform {
            zeilen: zeilen as i32,
            stapel: stapel as i32,
        };
        // SAFETY: Die Indizes entsprechen den `[[buffer(n)]]` des Shaders, die
        // Versaetze liegen innerhalb der Puffer, und `setBytes` kopiert die
        // Formen. Der Shader schreibt weder in die Muster noch in die
        // Betraege.
        unsafe {
            kodierer.setComputePipelineState(&self.entpacken);
            kodierer.setBuffer_offset_atIndex(Some(&muster), muster_versatz, 0);
            kodierer.setBuffer_offset_atIndex(Some(&codes), 0, 1);
            kodierer.setBytes_length_atIndex(
                NonNull::from(&entpackform).cast(),
                std::mem::size_of::<Entpackform>(),
                2,
            );
            kodierer.dispatchThreads_threadsPerThreadgroup(
                MTLSize {
                    width: spalten / 4,
                    height: zeilen,
                    depth: 1,
                },
                MTLSize {
                    width: 32,
                    height: 8.min(zeilen),
                    depth: 1,
                },
            );

            kodierer.setComputePipelineState(&self.gruppenprodukt);
            kodierer.setBuffer_offset_atIndex(Some(&codes), 0, 0);
            kodierer.setBuffer_offset_atIndex(Some(&x), 0, 1);
            kodierer.setBuffer_offset_atIndex(Some(&zwischen), 0, 2);
            kodierer.setBytes_length_atIndex(
                NonNull::from(&gruppenform).cast(),
                std::mem::size_of::<Gruppenform>(),
                3,
            );
            kodierer.setBuffer_offset_atIndex(Some(&betraege), betraege_versatz, 4);
            kodierer.setBuffer_offset_atIndex(Some(&summen), 0, 5);
            kodierer.dispatchThreadgroups_threadsPerThreadgroup(
                MTLSize {
                    width: kacheln_x,
                    height: kacheln_y,
                    depth: 1,
                },
                MTLSize {
                    width: breite,
                    height: 1,
                    depth: 1,
                },
            );

            kodierer.setComputePipelineState(&self.nachlauf_breit);
            kodierer.setBuffer_offset_atIndex(Some(&summen), 0, 0);
            kodierer.setBuffer_offset_atIndex(Some(&abst), 0, 1);
            kodierer.setBuffer_offset_atIndex(Some(&aus), 0, 2);
            kodierer.setBytes_length_atIndex(
                NonNull::from(&nachlaufform).cast(),
                std::mem::size_of::<Nachlaufform>(),
                3,
            );
            kodierer.dispatchThreads_threadsPerThreadgroup(
                MTLSize {
                    width: zeilen,
                    height: stapel,
                    depth: 1,
                },
                MTLSize {
                    width: 32.min(zeilen),
                    height: 8.min(stapel),
                    depth: 1,
                },
            );
        }
        kodierer.endEncoding();
        puffer.commit();
        puffer.waitUntilCompleted();
        if let Some(fehler) = puffer.error() {
            return Err(format!(
                "Befehlspuffer gescheitert: {}",
                fehler.localizedDescription()
            ));
        }
        // SAFETY: Der Befehlspuffer ist fertig; `aus` haelt `stapel * zeilen`
        // int16.
        let werte = unsafe {
            std::slice::from_raw_parts(aus.contents().as_ptr() as *const i16, stapel * zeilen)
        };
        Ok(werte.chunks_exact(zeilen).map(|z| z.to_vec()).collect())
    }

    /// **Stapel auf Gewichten in vier Bit, alle in einem Befehlspuffer**:
    /// je Auftrag entpacken, Gruppensummen der Eingaben, je Gruppe
    /// multiplizieren und mit Schritt und Versatz gewichten, umskalieren.
    /// Die Schritte stehen im Shader; die Eingaben sind zerlegt wie beim
    /// int8-Weg (`mod.rs`).
    ///
    /// ⚑ **Die Arbeitspuffer teilen sich alle Auftraege nacheinander.** Ein
    /// Kodierer rechnet seine Auftraege der Reihe nach (wie schon Entpacken
    /// und Gruppenprodukt beim ternaeren Weg); jeder Auftrag liest die
    /// entpackten Codes, Summen und Teilprodukte erst, nachdem er sie selbst
    /// geschrieben hat. So waechst der Speicher mit der groessten Matrix und
    /// nicht mit der Zahl der Experten. Eingaben, Abstaende und Ausgaben
    /// liegen dagegen je Auftrag in einem eigenen Abschnitt.
    fn rechnen_vierbit(&self, jobs: &[Vierbitjob<'_>]) -> Result<Vec<Vec<Vec<i16>>>, String> {
        struct Lage {
            x: usize,
            a: usize,
            o: usize,
        }
        let zu_gross = |n: usize| n > i32::MAX as usize;
        let mut lagen = Vec::with_capacity(jobs.len());
        let (mut gx, mut ga, mut go) = (0usize, 0usize, 0usize);
        let (mut max_codes, mut max_zwischen, mut max_summen, mut max_xsummen) =
            (0usize, 0usize, 0usize, 0usize);
        for job in jobs {
            let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
            if spalten == 0 || spalten % 128 != 0 {
                return Err(format!("{spalten} Spalten sind kein Vielfaches von 128"));
            }
            let gruppen = spalten / 128;
            if job.codes.len() != zeilen * spalten / 2 || job.gitter.len() != zeilen * gruppen * 2 {
                return Err(format!(
                    "{} Codebytes und {} Gitterbytes passen nicht zu {zeilen} x {spalten}",
                    job.codes.len(),
                    job.gitter.len()
                ));
            }
            for x in job.xs {
                if x.len() != spalten {
                    return Err(format!("Eingabe mit {} statt {spalten} Elementen", x.len()));
                }
            }
            let eingaben = 2 * stapel + 1;
            if zu_gross(eingaben * spalten)
                || zu_gross(eingaben * zeilen)
                || zu_gross(zeilen * spalten)
            {
                return Err(format!(
                    "{zeilen} x {spalten} bei {stapel} Eingaben sprengt die Indizes des Shaders"
                ));
            }
            let (kacheln_x, kacheln_y) = (
                zeilen.div_ceil(KACHEL_ZEILEN),
                eingaben.div_ceil(KACHEL_EINGABEN),
            );
            lagen.push(Lage {
                x: gx,
                a: ga,
                o: go,
            });
            gx += eingaben * spalten;
            ga += zeilen;
            go += stapel * zeilen * 2;
            max_codes = max_codes.max(zeilen * spalten);
            max_zwischen =
                max_zwischen.max(kacheln_x * kacheln_y * KACHEL_ZEILEN * KACHEL_EINGABEN * 4);
            max_summen = max_summen.max(eingaben * zeilen * 8);
            max_xsummen = max_xsummen.max(eingaben * gruppen * 4);
        }
        let leer = |job: &Vierbitjob<'_>| job.abstaende.is_empty() || job.xs.is_empty();

        let mut vorrat = self.sperre.lock().unwrap_or_else(|e| e.into_inner());
        let gewichte: Vec<((Puffer, usize), (Puffer, usize))> = jobs
            .iter()
            .map(|j| Ok((self.fremdpuffer(j.codes)?, self.fremdpuffer(j.gitter)?)))
            .collect::<Result<_, String>>()?;
        let codes = self.arbeitspuffer(&mut vorrat.codes, max_codes)?;
        let zwischen = self.arbeitspuffer(&mut vorrat.zwischen, max_zwischen)?;
        let summen = self.arbeitspuffer(&mut vorrat.summen, max_summen)?;
        let xsummen = self.arbeitspuffer(&mut vorrat.xsummen, max_xsummen)?;
        let x = self.neuer_puffer(gx)?;
        let abst = self.neuer_puffer(ga)?;
        let aus = self.neuer_puffer(go)?;

        // SAFETY: `x` und `abst` sind frisch und gehoeren nur diesem Aufruf;
        // jeder Auftrag schreibt nur in seinen Abschnitt, und die Abschnitte
        // liegen nach Konstruktion hintereinander. Die GPU rechnet erst nach
        // `commit`.
        unsafe {
            for (job, lage) in jobs.iter().zip(&lagen) {
                let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
                let ziel = std::slice::from_raw_parts_mut(
                    (x.contents().as_ptr() as *mut i8).add(lage.x),
                    (2 * stapel + 1) * spalten,
                );
                let (hoch, rest) = ziel.split_at_mut(stapel * spalten);
                let (niedrig, einsen) = rest.split_at_mut(stapel * spalten);
                for (b, eingabe) in job.xs.iter().enumerate() {
                    let h = &mut hoch[b * spalten..(b + 1) * spalten];
                    let l = &mut niedrig[b * spalten..(b + 1) * spalten];
                    for ((h, l), &wert) in h.iter_mut().zip(l.iter_mut()).zip(eingabe.iter()) {
                        (*h, *l) = super::zerlegen(wert);
                    }
                }
                einsen.fill(1);
                std::ptr::copy_nonoverlapping(
                    job.abstaende.as_ptr(),
                    (abst.contents().as_ptr() as *mut i8).add(lage.a),
                    zeilen,
                );
            }
        }

        let puffer = self.schlange.commandBuffer().ok_or("kein Befehlspuffer")?;
        let kodierer = puffer.computeCommandEncoder().ok_or("kein Kodierer")?;
        let breite = self.gruppenprodukt_vierbit.threadExecutionWidth() * SIMD_GRUPPEN;
        for ((job, lage), ((cw, cv), (gw, gv))) in jobs.iter().zip(&lagen).zip(&gewichte) {
            if leer(job) {
                continue;
            }
            let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
            let (eingaben, gruppen) = (2 * stapel + 1, spalten / 128);
            let kacheln_x = zeilen.div_ceil(KACHEL_ZEILEN);
            let entpackform = Entpackform {
                zeilen: zeilen as i32,
                spalten: spalten as i32,
            };
            let summenform = Summenform {
                spalten: spalten as i32,
                eingaben: eingaben as i32,
            };
            let gruppenform = Gruppenform {
                zeilen: zeilen as i32,
                spalten: spalten as i32,
                eingaben: eingaben as i32,
                kacheln_x: kacheln_x as i32,
                breite: breite as i32,
            };
            let nachlaufform = Nachlaufform {
                zeilen: zeilen as i32,
                stapel: stapel as i32,
            };
            // SAFETY: Die Indizes entsprechen den `[[buffer(n)]]` des Shaders,
            // die Versaetze liegen innerhalb der Puffer, und `setBytes`
            // kopiert die Formen. Der Shader schreibt weder in die Codes
            // noch in die Gitter.
            unsafe {
                kodierer.setComputePipelineState(&self.entpacken_vierbit);
                kodierer.setBuffer_offset_atIndex(Some(cw), *cv, 0);
                kodierer.setBuffer_offset_atIndex(Some(&codes), 0, 1);
                kodierer.setBytes_length_atIndex(
                    NonNull::from(&entpackform).cast(),
                    std::mem::size_of::<Entpackform>(),
                    2,
                );
                kodierer.dispatchThreads_threadsPerThreadgroup(
                    MTLSize {
                        width: spalten / 2,
                        height: zeilen,
                        depth: 1,
                    },
                    MTLSize {
                        width: 32,
                        height: 8.min(zeilen),
                        depth: 1,
                    },
                );

                kodierer.setComputePipelineState(&self.gruppensummen);
                kodierer.setBuffer_offset_atIndex(Some(&x), lage.x, 0);
                kodierer.setBuffer_offset_atIndex(Some(&xsummen), 0, 1);
                kodierer.setBytes_length_atIndex(
                    NonNull::from(&summenform).cast(),
                    std::mem::size_of::<Summenform>(),
                    2,
                );
                kodierer.dispatchThreads_threadsPerThreadgroup(
                    MTLSize {
                        width: gruppen,
                        height: eingaben,
                        depth: 1,
                    },
                    MTLSize {
                        width: 8.min(gruppen),
                        height: 32.min(eingaben),
                        depth: 1,
                    },
                );

                kodierer.setComputePipelineState(&self.gruppenprodukt_vierbit);
                kodierer.setBuffer_offset_atIndex(Some(&codes), 0, 0);
                kodierer.setBuffer_offset_atIndex(Some(&x), lage.x, 1);
                kodierer.setBuffer_offset_atIndex(Some(&zwischen), 0, 2);
                kodierer.setBytes_length_atIndex(
                    NonNull::from(&gruppenform).cast(),
                    std::mem::size_of::<Gruppenform>(),
                    3,
                );
                kodierer.setBuffer_offset_atIndex(Some(gw), *gv, 4);
                kodierer.setBuffer_offset_atIndex(Some(&summen), 0, 5);
                kodierer.setBuffer_offset_atIndex(Some(&xsummen), 0, 6);
                kodierer.dispatchThreadgroups_threadsPerThreadgroup(
                    MTLSize {
                        width: kacheln_x,
                        height: eingaben.div_ceil(KACHEL_EINGABEN),
                        depth: 1,
                    },
                    MTLSize {
                        width: breite,
                        height: 1,
                        depth: 1,
                    },
                );

                kodierer.setComputePipelineState(&self.nachlauf_breit);
                kodierer.setBuffer_offset_atIndex(Some(&summen), 0, 0);
                kodierer.setBuffer_offset_atIndex(Some(&abst), lage.a, 1);
                kodierer.setBuffer_offset_atIndex(Some(&aus), lage.o, 2);
                kodierer.setBytes_length_atIndex(
                    NonNull::from(&nachlaufform).cast(),
                    std::mem::size_of::<Nachlaufform>(),
                    3,
                );
                kodierer.dispatchThreads_threadsPerThreadgroup(
                    MTLSize {
                        width: zeilen,
                        height: stapel,
                        depth: 1,
                    },
                    MTLSize {
                        width: 32.min(zeilen),
                        height: 8.min(stapel),
                        depth: 1,
                    },
                );
            }
        }
        kodierer.endEncoding();
        puffer.commit();
        puffer.waitUntilCompleted();
        if let Some(fehler) = puffer.error() {
            return Err(format!(
                "Befehlspuffer gescheitert: {}",
                fehler.localizedDescription()
            ));
        }
        Ok(jobs
            .iter()
            .zip(&lagen)
            .map(|(job, lage)| {
                let (zeilen, stapel) = (job.abstaende.len(), job.xs.len());
                if zeilen == 0 {
                    return vec![Vec::new(); stapel];
                }
                // SAFETY: Der Befehlspuffer ist fertig; der Abschnitt haelt
                // `stapel * zeilen` int16 dieses Auftrags.
                let werte = unsafe {
                    std::slice::from_raw_parts(
                        (aus.contents().as_ptr() as *const i16).add(lage.o / 2),
                        stapel * zeilen,
                    )
                };
                werte.chunks_exact(zeilen).map(|z| z.to_vec()).collect()
            })
            .collect())
    }

    fn rechnen(
        &self,
        xs: &[&[i16]],
        w: &[i8],
        in_features: usize,
        abstaende: &[i8],
    ) -> Result<Vec<Vec<i16>>, String> {
        let mut aus = self.rechnen_viele(&[Job {
            xs,
            w,
            spalten: in_features,
            abstaende,
        }])?;
        Ok(aus.pop().unwrap_or_default())
    }

    /// **W8A8**: Eingaben schon in int8, also eine Zeile von X je Eingabe und
    /// ein einziges `matmul2d`, ohne die Zerlegung in zwei Stellen und ohne
    /// die Zeile der Zeilensummen; danach nur Umskalieren und Klemmen
    /// (`nachlauf_a8`). Die Puffer kommen aus demselben Vorrat wie bei
    /// [`Self::rechnen_viele`].
    ///
    /// ⚑ **int32 genuegt je Produkt** wie dort: `|w|, |x| ≤ 128`, also
    /// `|W·x| ≤ spalten · 16 384`, unter `2³¹` bis zur
    /// `HOECHSTE_SPALTENZAHL`.
    fn rechnen_a8(
        &self,
        xs: &[&[i8]],
        w: &[i8],
        spalten: usize,
        abstaende: &[i8],
    ) -> Result<Vec<Vec<i16>>, String> {
        let (zeilen, stapel) = (abstaende.len(), xs.len());
        if zeilen == 0 || stapel == 0 {
            return Ok(vec![Vec::new(); stapel]);
        }
        let zu_gross = |n: usize| n > i32::MAX as usize;
        if zu_gross(stapel * spalten) || zu_gross(stapel * zeilen * 4) || zu_gross(zeilen * spalten)
        {
            return Err(format!(
                "{zeilen} x {spalten} bei {stapel} Eingaben sprengt die Indizes des Shaders"
            ));
        }
        if xs.iter().any(|x| x.len() != spalten) || w.len() != zeilen * spalten {
            return Err("Eingaben oder Gewichte passen nicht zur Form".into());
        }
        let mut vorrat = self.sperre.lock().unwrap_or_else(|e| e.into_inner());
        let (gew, versatz) = self.gewichtspuffer(w)?;
        let x = self.arbeitspuffer(&mut vorrat.eingaben, stapel * spalten)?;
        let c = self.arbeitspuffer(&mut vorrat.teile, stapel * zeilen * 4)?;
        let abst = self.arbeitspuffer(&mut vorrat.abstaende, zeilen)?;
        let aus = self.arbeitspuffer(&mut vorrat.ausgaben, stapel * zeilen * 2)?;
        // SAFETY: Die Puffer gehoeren fuer die Dauer der Sperre nur diesem
        // Aufruf und sind gross genug; die GPU rechnet erst nach `commit`.
        unsafe {
            let ziel =
                std::slice::from_raw_parts_mut(x.contents().as_ptr() as *mut i8, stapel * spalten);
            for (b, eingabe) in xs.iter().enumerate() {
                ziel[b * spalten..(b + 1) * spalten].copy_from_slice(eingabe);
            }
            std::ptr::copy_nonoverlapping(
                abstaende.as_ptr(),
                abst.contents().as_ptr() as *mut i8,
                zeilen,
            );
        }
        let puffer = self.schlange.commandBuffer().ok_or("kein Befehlspuffer")?;
        let kodierer = puffer.computeCommandEncoder().ok_or("kein Kodierer")?;
        let breite = self.produkt.threadExecutionWidth() * SIMD_GRUPPEN;
        kodierer.setComputePipelineState(&self.produkt);
        let form = Produktform {
            zeilen: zeilen as i32,
            spalten: spalten as i32,
            eingaben: stapel as i32,
        };
        // SAFETY: Die Indizes entsprechen den `[[buffer(n)]]` des Shaders,
        // die Versaetze liegen in den Puffern, `setBytes` kopiert die Form.
        unsafe {
            kodierer.setBuffer_offset_atIndex(Some(&gew), versatz, 0);
            kodierer.setBuffer_offset_atIndex(Some(&x), 0, 1);
            kodierer.setBuffer_offset_atIndex(Some(&c), 0, 2);
            kodierer.setBytes_length_atIndex(
                NonNull::from(&form).cast(),
                std::mem::size_of::<Produktform>(),
                3,
            );
        }
        kodierer.dispatchThreadgroups_threadsPerThreadgroup(
            MTLSize {
                width: zeilen.div_ceil(KACHEL_ZEILEN),
                height: stapel.div_ceil(KACHEL_EINGABEN),
                depth: 1,
            },
            MTLSize {
                width: breite,
                height: 1,
                depth: 1,
            },
        );
        kodierer.setComputePipelineState(&self.nachlauf_a8);
        let nform = Nachlaufform {
            zeilen: zeilen as i32,
            stapel: stapel as i32,
        };
        // SAFETY: wie oben.
        unsafe {
            kodierer.setBuffer_offset_atIndex(Some(&c), 0, 0);
            kodierer.setBuffer_offset_atIndex(Some(&abst), 0, 1);
            kodierer.setBuffer_offset_atIndex(Some(&aus), 0, 2);
            kodierer.setBytes_length_atIndex(
                NonNull::from(&nform).cast(),
                std::mem::size_of::<Nachlaufform>(),
                3,
            );
        }
        kodierer.dispatchThreads_threadsPerThreadgroup(
            MTLSize {
                width: zeilen,
                height: stapel,
                depth: 1,
            },
            MTLSize {
                width: 32.min(zeilen),
                height: 8.min(stapel),
                depth: 1,
            },
        );
        kodierer.endEncoding();
        puffer.commit();
        puffer.waitUntilCompleted();
        if let Some(fehler) = puffer.error() {
            return Err(format!(
                "Befehlspuffer gescheitert: {}",
                fehler.localizedDescription()
            ));
        }
        // SAFETY: Der Befehlspuffer ist fertig; `aus` haelt `stapel * zeilen` int16.
        let werte = unsafe {
            std::slice::from_raw_parts(aus.contents().as_ptr() as *const i16, stapel * zeilen)
        };
        Ok(werte.chunks_exact(zeilen).map(|z| z.to_vec()).collect())
    }

    /// **Viele Stapel in einem Befehlspuffer.**
    ///
    /// ⚑ **Warum** (2026-09-14): Ein Befehlspuffer kostet 0,2 bis 0,3 ms fest,
    /// gleich wie klein die Matrix ist. Eine Gemischebene des 30B rechnet in
    /// der Vorbereitung 384 Expertenmatrizen; einzeln wären das rund 100 ms
    /// Verwaltung je Ebene. Hier teilen sich alle Aufträge je einen Puffer
    /// für Eingaben, Teilprodukte, Abstände und Ausgaben und liegen darin
    /// hintereinander; jeder Auftrag sieht über den Versatz nur seinen Teil.
    fn rechnen_viele(&self, jobs: &[Job<'_>]) -> Result<Vec<Vec<Vec<i16>>>, String> {
        struct Lage {
            x: usize,
            c: usize,
            a: usize,
            o: usize,
        }
        let zu_gross = |n: usize| n > i32::MAX as usize;
        let mut lagen = Vec::with_capacity(jobs.len());
        let (mut gx, mut gc, mut ga, mut go) = (0usize, 0usize, 0usize, 0usize);
        for job in jobs {
            let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
            let eingaben = 2 * stapel + 1;
            if zu_gross(eingaben * spalten)
                || zu_gross(eingaben * zeilen)
                || zu_gross(zeilen * spalten)
            {
                return Err(format!(
                    "{zeilen} x {spalten} bei {stapel} Eingaben sprengt die Indizes des Shaders"
                ));
            }
            for x in job.xs {
                if x.len() != spalten {
                    return Err(format!("Eingabe mit {} statt {spalten} Elementen", x.len()));
                }
            }
            lagen.push(Lage {
                x: gx,
                c: gc,
                a: ga,
                o: go,
            });
            gx += eingaben * spalten;
            gc += eingaben * zeilen * 4;
            ga += zeilen;
            go += stapel * zeilen * 2;
        }
        let leer = |job: &Job<'_>| job.abstaende.is_empty() || job.xs.is_empty();

        let mut vorrat = self.sperre.lock().unwrap_or_else(|e| e.into_inner());

        let gewichte: Vec<(Puffer, usize)> = jobs
            .iter()
            .map(|j| self.gewichtspuffer(j.w))
            .collect::<Result<_, _>>()?;
        let x = self.arbeitspuffer(&mut vorrat.eingaben, gx)?;
        let c = self.arbeitspuffer(&mut vorrat.teile, gc)?;
        let abst = self.arbeitspuffer(&mut vorrat.abstaende, ga)?;
        let aus = self.arbeitspuffer(&mut vorrat.ausgaben, go)?;

        // SAFETY: Alle Puffer sind frisch und gehoeren nur diesem Aufruf; jeder
        // Auftrag schreibt nur in seinen Abschnitt `lage.x .. lage.x + (2b+1)
        // * spalten` und `lage.a .. lage.a + zeilen`, und die Abschnitte
        // liegen nach Konstruktion hintereinander. Die GPU rechnet erst nach
        // `commit`.
        unsafe {
            for (job, lage) in jobs.iter().zip(&lagen) {
                let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
                let ziel = std::slice::from_raw_parts_mut(
                    (x.contents().as_ptr() as *mut i8).add(lage.x),
                    (2 * stapel + 1) * spalten,
                );
                let (hoch, rest) = ziel.split_at_mut(stapel * spalten);
                let (niedrig, einsen) = rest.split_at_mut(stapel * spalten);
                for (b, eingabe) in job.xs.iter().enumerate() {
                    let h = &mut hoch[b * spalten..(b + 1) * spalten];
                    let l = &mut niedrig[b * spalten..(b + 1) * spalten];
                    for ((h, l), &wert) in h.iter_mut().zip(l.iter_mut()).zip(eingabe.iter()) {
                        (*h, *l) = super::zerlegen(wert);
                    }
                }
                einsen.fill(1);
                std::ptr::copy_nonoverlapping(
                    job.abstaende.as_ptr(),
                    (abst.contents().as_ptr() as *mut i8).add(lage.a),
                    zeilen,
                );
            }
        }

        let puffer = self.schlange.commandBuffer().ok_or("kein Befehlspuffer")?;
        let kodierer = puffer.computeCommandEncoder().ok_or("kein Kodierer")?;
        let breite = self.produkt.threadExecutionWidth() * SIMD_GRUPPEN;

        kodierer.setComputePipelineState(&self.produkt);
        for ((job, lage), (gew, versatz)) in jobs.iter().zip(&lagen).zip(&gewichte) {
            if leer(job) {
                continue;
            }
            let (zeilen, stapel, spalten) = (job.abstaende.len(), job.xs.len(), job.spalten);
            let eingaben = 2 * stapel + 1;
            let form = Produktform {
                zeilen: zeilen as i32,
                spalten: spalten as i32,
                eingaben: eingaben as i32,
            };
            // SAFETY: Die Indizes entsprechen den `[[buffer(n)]]` des Shaders,
            // die Versaetze liegen innerhalb der Puffer, und `setBytes`
            // kopiert die Form.
            unsafe {
                kodierer.setBuffer_offset_atIndex(Some(gew), *versatz, 0);
                kodierer.setBuffer_offset_atIndex(Some(&x), lage.x, 1);
                kodierer.setBuffer_offset_atIndex(Some(&c), lage.c, 2);
                kodierer.setBytes_length_atIndex(
                    NonNull::from(&form).cast(),
                    std::mem::size_of::<Produktform>(),
                    3,
                );
            }
            kodierer.dispatchThreadgroups_threadsPerThreadgroup(
                MTLSize {
                    width: zeilen.div_ceil(KACHEL_ZEILEN),
                    height: eingaben.div_ceil(KACHEL_EINGABEN),
                    depth: 1,
                },
                MTLSize {
                    width: breite,
                    height: 1,
                    depth: 1,
                },
            );
        }

        kodierer.setComputePipelineState(&self.nachlauf);
        for (job, lage) in jobs.iter().zip(&lagen) {
            if leer(job) {
                continue;
            }
            let (zeilen, stapel) = (job.abstaende.len(), job.xs.len());
            let form = Nachlaufform {
                zeilen: zeilen as i32,
                stapel: stapel as i32,
            };
            // SAFETY: wie oben.
            unsafe {
                kodierer.setBuffer_offset_atIndex(Some(&c), lage.c, 0);
                kodierer.setBuffer_offset_atIndex(Some(&abst), lage.a, 1);
                kodierer.setBuffer_offset_atIndex(Some(&aus), lage.o, 2);
                kodierer.setBytes_length_atIndex(
                    NonNull::from(&form).cast(),
                    std::mem::size_of::<Nachlaufform>(),
                    3,
                );
            }
            kodierer.dispatchThreads_threadsPerThreadgroup(
                MTLSize {
                    width: zeilen,
                    height: stapel,
                    depth: 1,
                },
                MTLSize {
                    width: 32.min(zeilen),
                    height: 8.min(stapel),
                    depth: 1,
                },
            );
        }
        kodierer.endEncoding();
        puffer.commit();
        puffer.waitUntilCompleted();
        if let Some(fehler) = puffer.error() {
            return Err(format!(
                "Befehlspuffer gescheitert: {}",
                fehler.localizedDescription()
            ));
        }

        Ok(jobs
            .iter()
            .zip(&lagen)
            .map(|(job, lage)| {
                let (zeilen, stapel) = (job.abstaende.len(), job.xs.len());
                if zeilen == 0 {
                    return vec![Vec::new(); stapel];
                }
                // SAFETY: Der Befehlspuffer ist fertig; der Abschnitt haelt
                // `stapel * zeilen` int16 dieses Auftrags.
                let werte = unsafe {
                    std::slice::from_raw_parts(
                        (aus.contents().as_ptr() as *const i16).add(lage.o / 2),
                        stapel * zeilen,
                    )
                };
                werte.chunks_exact(zeilen).map(|z| z.to_vec()).collect()
            })
            .collect())
    }

    /// **Rechnet die GPU dasselbe wie die CPU?** Einmal je Prozess, bevor
    /// sie zum ersten Mal rechnen darf.
    ///
    /// ⚑ **Weil `matmul2d` geschlossen ist** und ein Systemupdate seine
    /// Rechnung aendern kann. Ein Knoten, der danach anders rechnete,
    /// merkte es sonst erst an einem verlorenen Streit.
    ///
    /// Geprueft wird, was eine unauffaellige Messung nicht trifft:
    ///
    /// - **Die groessten Betraege beider Stellen.** Gewichte −128 und
    ///   127, Eingaben −32 768 und 32 767, 9 728 Spalten: Die
    ///   Teilprodukte erreichen 159 Millionen und liegen damit weit ueber
    ///   `2²⁴`, ab wo eine Rechnung in einfacher Gleitkommagenauigkeit
    ///   runden wuerde.
    /// - **Kachelraender** in beiden Richtungen: Zeilen und Eingaben, die
    ///   keine Vielfachen des Kachelmasses sind.
    /// - **Alle drei Faelle der Umskalierung**: Rechtsshift, kein Shift,
    ///   Linksshift.
    fn selbstpruefung(&self) -> Result<(), String> {
        let mut saat = 0x9e37_79b9_7f4a_7c15u64;
        let mut zufall = move || {
            saat ^= saat << 13;
            saat ^= saat >> 7;
            saat ^= saat << 17;
            saat
        };
        struct Fall {
            name: &'static str,
            zeilen: usize,
            spalten: usize,
            stapel: usize,
        }
        let faelle = [
            Fall {
                name: "Extremwerte",
                zeilen: 67,
                spalten: 9_728,
                stapel: 17,
            },
            Fall {
                name: "Zufall",
                zeilen: 130,
                spalten: 1_003,
                stapel: 33,
            },
            Fall {
                name: "klein",
                zeilen: 3,
                spalten: 5,
                stapel: 2,
            },
        ];
        for fall in &faelle {
            let (zeilen, spalten, stapel) = (fall.zeilen, fall.spalten, fall.stapel);
            let w: Vec<i8> = (0..zeilen * spalten)
                .map(|i| match fall.name {
                    "Extremwerte" => {
                        if (i / spalten) % 2 == 0 {
                            -128
                        } else {
                            127
                        }
                    }
                    _ => zufall() as i8,
                })
                .collect();
            let eingaben: Vec<Vec<i16>> = (0..stapel)
                .map(|b| {
                    (0..spalten)
                        .map(|_| match fall.name {
                            "Extremwerte" => {
                                if b % 2 == 0 {
                                    i16::MIN
                                } else {
                                    i16::MAX
                                }
                            }
                            _ => zufall() as i16,
                        })
                        .collect()
                })
                .collect();
            let xs: Vec<&[i16]> = eingaben.iter().map(|e| e.as_slice()).collect();
            // Abstaende 20, 14, 0, -1 der Reihe nach: Rechtsshift, kein
            // Shift, Linksshift.
            let w_shifts: Vec<u8> = (0..zeilen).map(|z| [9u8, 3, 0, 0][z % 4]).collect();
            let ziele: Vec<u8> = (0..zeilen).map(|z| [0u8, 0, 11, 12][z % 4]).collect();
            let act = 11u8;
            let abstaende: Vec<i8> = (0..zeilen)
                .map(|z| (w_shifts[z] + act) as i8 - ziele[z] as i8)
                .collect();

            let gpu = self.rechnen(&xs, &w, spalten, &abstaende)?;
            let cpu =
                crate::linear::linear_w8a16_pc_stapel_cpu(&xs, &w, spalten, &w_shifts, act, &ziele);
            if gpu != cpu {
                let (b, z) = gpu
                    .iter()
                    .zip(cpu.iter())
                    .enumerate()
                    .find_map(|(b, (g, c))| {
                        g.iter().zip(c).position(|(g, c)| g != c).map(|z| (b, z))
                    })
                    .unwrap_or((0, 0));
                return Err(format!(
                    "{}: {zeilen} x {spalten} bei {stapel} Eingaben weicht ab, zuerst Eingabe {b}, Zeile {z}: GPU {} gegen CPU {}",
                    fall.name, gpu[b][z], cpu[b][z]
                ));
            }
        }

        // ⚑ **W8A8 gegen die CPU**: die Raender beider Seiten (-128, 127),
        // Kachelraender, alle Faelle der Umskalierung; der kleine Fall laeuft
        // zweimal, damit auch die wiederverwendeten Puffer geprueft sind.
        for (nummer, &(zeilen, spalten, stapel)) in [
            (67usize, 9_728usize, 17usize),
            (130, 1_003, 33),
            (3, 5, 2),
            (3, 5, 2),
        ]
        .iter()
        .enumerate()
        {
            let w: Vec<i8> = (0..zeilen * spalten)
                .map(|i| {
                    if nummer == 0 {
                        if (i / spalten) % 2 == 0 {
                            -128
                        } else {
                            127
                        }
                    } else {
                        zufall() as i8
                    }
                })
                .collect();
            let eingaben: Vec<Vec<i8>> = (0..stapel)
                .map(|b| {
                    (0..spalten)
                        .map(|_| {
                            if nummer == 0 {
                                if b % 2 == 0 {
                                    -128
                                } else {
                                    127
                                }
                            } else {
                                zufall() as i8
                            }
                        })
                        .collect()
                })
                .collect();
            let xs: Vec<&[i8]> = eingaben.iter().map(|e| e.as_slice()).collect();
            let w_shifts: Vec<u8> = (0..zeilen).map(|z| [9u8, 3, 0, 0][z % 4]).collect();
            let ziele: Vec<u8> = (0..zeilen).map(|z| [0u8, 0, 11, 12][z % 4]).collect();
            let act = 11u8;
            let abstaende: Vec<i8> = (0..zeilen)
                .map(|z| (w_shifts[z] + act) as i8 - ziele[z] as i8)
                .collect();
            let gpu = self.rechnen_a8(&xs, &w, spalten, &abstaende)?;
            let cpu =
                crate::linear::linear_w8a8_pc_stapel_cpu(&xs, &w, spalten, &w_shifts, act, &ziele);
            if gpu != cpu {
                return Err(format!(
                    "W8A8: {zeilen} x {spalten} bei {stapel} Eingaben weicht ab"
                ));
            }
            if nummer == 1
                && gpu
                    .iter()
                    .flatten()
                    .all(|v| *v == 0 || v.unsigned_abs() >= 32_767)
            {
                return Err("W8A8: die Selbstpruefung rechnet nur Nullen oder Saettigung".into());
            }
        }

        // ⚑ **Ternaere Gewichte gegen den ternaeren Kern der CPU**: Raender
        // in Zeilen und Eingaben, der groesste Betrag, der Code 3 (+2) und
        // die Raender des Wertebereichs der Eingaben; der dritte Fall laeuft
        // zweimal, damit auch die wiederverwendeten Arbeitspuffer geprueft
        // sind.
        for (nummer, &(zeilen, spalten, stapel)) in [
            (67usize, 1_280usize, 17usize),
            (130, 384, 33),
            (3, 128, 2),
            (3, 128, 2),
        ]
        .iter()
        .enumerate()
        {
            let gruppen = spalten / 128;
            let muster: Vec<u8> = (0..zeilen * spalten / 4)
                .map(|i| {
                    let r = zufall();
                    // Meist die drei ternaeren Codes, gelegentlich Code 3.
                    (0..4).fold(0u8, |b, s| {
                        let code = if nummer == 0 && i % 97 == 0 {
                            3
                        } else {
                            ((r >> (8 * s)) % 3) as u8
                        };
                        b | (code << (2 * s))
                    })
                })
                .collect();
            let betraege: Vec<i16> = (0..zeilen * gruppen)
                .map(|i| {
                    if nummer == 0 && i % 5 == 0 {
                        i16::MAX
                    } else {
                        (zufall() % 16_384) as i16
                    }
                })
                .collect();
            let eingaben: Vec<Vec<i16>> = (0..stapel)
                .map(|b| {
                    (0..spalten)
                        .map(|i| match (nummer, (b + i) % 7) {
                            (0, 0) => i16::MIN,
                            (0, 1) => i16::MAX,
                            _ => zufall() as i16,
                        })
                        .collect()
                })
                .collect();
            let xs: Vec<&[i16]> = eingaben.iter().map(|e| e.as_slice()).collect();
            let w_shifts: Vec<u8> = (0..zeilen).map(|z| [20u8, 14, 9, 9][z % 4]).collect();
            let ziele: Vec<u8> = (0..zeilen).map(|z| [0u8, 3, 20, 21][z % 4]).collect();
            let act = 11u8;
            let abstaende: Vec<i8> = (0..zeilen)
                .map(|z| (w_shifts[z] + act) as i8 - ziele[z] as i8)
                .collect();
            let job = Ternaerjob {
                xs: &xs,
                muster: &muster,
                betraege: &betraege,
                spalten,
                abstaende: &abstaende,
            };
            let gpu = self.rechnen_ternaer(&job)?;
            let matrix = crate::ternaer::Ternaermatrix::neu(&muster, &betraege, zeilen, spalten)?;
            let cpu = crate::linear::linear_matrix_pc_stapel_cpu(
                &xs,
                matrix.into(),
                spalten,
                &w_shifts,
                act,
                &ziele,
            );
            if gpu != cpu {
                let (b, z) = gpu
                    .iter()
                    .zip(cpu.iter())
                    .enumerate()
                    .find_map(|(b, (g, c))| {
                        g.iter().zip(c).position(|(g, c)| g != c).map(|z| (b, z))
                    })
                    .unwrap_or((0, 0));
                return Err(format!(
                    "ternaer: {zeilen} x {spalten} bei {stapel} Eingaben weicht ab, zuerst Eingabe {b}, Zeile {z}: GPU {} gegen CPU {}",
                    gpu[b][z], cpu[b][z]
                ));
            }
            if nummer == 0
                && !cpu
                    .iter()
                    .flatten()
                    .any(|&v| v != 0 && v != i16::MAX && v != i16::MIN)
            {
                return Err(
                    "ternaer: die Selbstpruefung rechnet nur Nullen oder Saettigung".into(),
                );
            }
        }

        // ⚑ **Vier Bit gegen den Vierbitkern der CPU**: Code 15, Schritt 255
        // mit Versatz -128 (Werte weit ausserhalb von int8, im Format
        // erlaubt), Schritt 0, die Raender des Wertebereichs der Eingaben und
        // Kachelraender; alle Faelle zuerst je allein, dann zusammen in einem
        // Befehlspuffer, damit die geteilten Arbeitspuffer und die Abschnitte
        // je Auftrag geprueft sind.
        type Vierbitfall = (Vec<u8>, Vec<u8>, Vec<Vec<i16>>, Vec<u8>, Vec<u8>, usize);
        let vierbitfaelle: Vec<Vierbitfall> = [
            (67usize, 1_280usize, 17usize),
            (130, 384, 33),
            (3, 128, 2),
            (200, 256, 1),
        ]
        .iter()
        .enumerate()
        .map(|(nummer, &(zeilen, spalten, stapel))| {
            let gruppen = spalten / 128;
            let codes: Vec<u8> = (0..zeilen * spalten / 2)
                .map(|i| {
                    if nummer == 0 && i % 89 == 0 {
                        0xFF
                    } else {
                        zufall() as u8
                    }
                })
                .collect();
            let gitter: Vec<u8> = (0..zeilen * gruppen)
                .flat_map(|g| match (nummer, g % 7, g % 11) {
                    (0, 0, _) => [255u8, 0x80],
                    (0, _, 0) => [0u8, zufall() as u8],
                    _ => {
                        let r = zufall();
                        [r as u8, (r >> 8) as u8]
                    }
                })
                .collect();
            let eingaben: Vec<Vec<i16>> = (0..stapel)
                .map(|b| {
                    (0..spalten)
                        .map(|i| match (nummer, (b + i) % 7) {
                            (0, 0) => i16::MIN,
                            (0, 1) => i16::MAX,
                            _ => zufall() as i16,
                        })
                        .collect()
                })
                .collect();
            let w_shifts: Vec<u8> = (0..zeilen).map(|z| [20u8, 14, 9, 9][z % 4]).collect();
            let ziele: Vec<u8> = (0..zeilen).map(|z| [0u8, 3, 20, 21][z % 4]).collect();
            (codes, gitter, eingaben, w_shifts, ziele, spalten)
        })
        .collect();
        let act = 11u8;
        let scheiben: Vec<Vec<&[i16]>> = vierbitfaelle
            .iter()
            .map(|(_, _, e, _, _, _)| e.iter().map(|v| v.as_slice()).collect())
            .collect();
        let abstaende: Vec<Vec<i8>> = vierbitfaelle
            .iter()
            .map(|(_, _, _, w, z, _)| {
                (0..w.len())
                    .map(|r| (w[r] + act) as i8 - z[r] as i8)
                    .collect()
            })
            .collect();
        let vierbitjobs: Vec<Vierbitjob<'_>> = vierbitfaelle
            .iter()
            .zip(&scheiben)
            .zip(&abstaende)
            .map(|(((codes, gitter, _, _, _, spalten), xs), ab)| Vierbitjob {
                xs,
                codes,
                gitter,
                spalten: *spalten,
                abstaende: ab,
            })
            .collect();
        let mut erwartet = Vec::new();
        for (i, ((codes, gitter, _, w_shifts, ziele, spalten), job)) in
            vierbitfaelle.iter().zip(&vierbitjobs).enumerate()
        {
            let zeilen = w_shifts.len();
            let matrix = crate::vierbit::Vierbitmatrix::neu(codes, gitter, zeilen, *spalten)?;
            let cpu = crate::linear::linear_matrix_pc_stapel_cpu(
                job.xs,
                matrix.into(),
                *spalten,
                w_shifts,
                act,
                ziele,
            );
            let gpu = self
                .rechnen_vierbit(std::slice::from_ref(job))?
                .pop()
                .unwrap_or_default();
            if gpu != cpu {
                let (b, z) = gpu
                    .iter()
                    .zip(cpu.iter())
                    .enumerate()
                    .find_map(|(b, (g, c))| {
                        g.iter().zip(c).position(|(g, c)| g != c).map(|z| (b, z))
                    })
                    .unwrap_or((0, 0));
                return Err(format!(
                    "vierbit: {zeilen} x {spalten} bei {} Eingaben weicht ab, zuerst Eingabe {b}, Zeile {z}: GPU {} gegen CPU {}",
                    job.xs.len(),
                    gpu.get(b).and_then(|g| g.get(z)).copied().unwrap_or_default(),
                    cpu[b][z]
                ));
            }
            if i == 0
                && !cpu
                    .iter()
                    .flatten()
                    .any(|&v| v != 0 && v != i16::MAX && v != i16::MIN)
            {
                return Err(
                    "vierbit: die Selbstpruefung rechnet nur Nullen oder Saettigung".into(),
                );
            }
            erwartet.push(cpu);
        }
        if self.rechnen_vierbit(&vierbitjobs)? != erwartet {
            return Err(
                "vierbit: mehrere Auftraege in einem Befehlspuffer weichen von den einzelnen ab"
                    .into(),
            );
        }

        // ⚑ **Und mehrere Auftraege in einem Befehlspuffer**, mit
        // verschiedenen Formen, damit ein falscher Versatz auffaellt.
        let formen = [
            (40usize, 257usize, 3usize),
            (7, 64, 19),
            (130, 33, 1),
            (1, 1, 5),
        ];
        // Je Auftrag: Gewichte, Eingaben, Abstaende.
        type Pruefauftrag = (Vec<i8>, Vec<Vec<i16>>, Vec<i8>);
        let daten: Vec<Pruefauftrag> = formen
            .iter()
            .map(|&(zeilen, spalten, stapel)| {
                let w: Vec<i8> = (0..zeilen * spalten).map(|_| zufall() as i8).collect();
                let e: Vec<Vec<i16>> = (0..stapel)
                    .map(|_| (0..spalten).map(|_| zufall() as i16).collect())
                    .collect();
                let a: Vec<i8> = (0..zeilen).map(|z| [20i8, 14, 0, -1][z % 4]).collect();
                (w, e, a)
            })
            .collect();
        let scheiben: Vec<Vec<&[i16]>> = daten
            .iter()
            .map(|(_, e, _)| e.iter().map(|v| v.as_slice()).collect())
            .collect();
        let jobs: Vec<Job<'_>> = daten
            .iter()
            .zip(&scheiben)
            .zip(&formen)
            .map(|(((w, _, a), xs), &(_, spalten, _))| Job {
                xs,
                w,
                spalten,
                abstaende: a,
            })
            .collect();
        let gpu = self.rechnen_viele(&jobs)?;
        for (i, job) in jobs.iter().enumerate() {
            let einzeln = self.rechnen(job.xs, job.w, job.spalten, job.abstaende)?;
            if gpu[i] != einzeln {
                return Err(format!(
                    "Auftrag {i} im gemeinsamen Befehlspuffer weicht vom einzelnen ab"
                ));
            }
        }
        Ok(())
    }
}

/// Die Seitengroesse dieser Maschine.
fn seitengroesse() -> usize {
    extern "C" {
        static vm_page_size: usize;
    }
    // SAFETY: `vm_page_size` ist eine unveraenderliche Variable der
    // Systembibliothek, gesetzt vor `main`.
    unsafe { vm_page_size }
}
