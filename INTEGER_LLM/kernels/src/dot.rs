//! Skalarprodukt int8 × int16 — der Kern jeder linearen Schicht.
//!
//! ## Warum ausgerechnet hier
//!
//! Das Operationsprofil (`bin/op_profile.rs`, 2026-08-19) hat gemessen,
//! wohin die Zeit geht:
//!
//! | Operation | Anteil |
//! |---|---|
//! | `linear_w8a16` (Layer + LM-Head) | **99,4 %** |
//! | rmsnorm | 0,4 % |
//! | rope + softmax | 0,15 % |
//!
//! Bis dahin waren im SIMD-Backend Softmax, RoPE und Attention
//! vektorisiert — zusammen 0,15 % der Laufzeit. Das erklärt, warum der
//! Durchsatz-Benchmark für `--features cpu-simd` keinen Vorteil zeigte:
//! Es war die falsche Operation optimiert, und niemand hatte nachgesehen.
//!
//! ## Warum Vektorisierung hier die Bitgleichheit nicht gefährdet
//!
//! Das ist der Punkt, an dem die Kernthese des Projekts für uns
//! arbeitet. Die Akkumulation läuft in `i64` und ist **exakt** — bei
//! höchstens `127 × 32767 ≈ 4,2 · 10⁶` je Produkt und realistisch
//! einigen Tausend Summanden bleibt sie um zehn Größenordnungen unter
//! dem i64-Bereich. Exakte Ganzzahladdition ist assoziativ und
//! kommutativ, also liefert **jede** Summationsreihenfolge dasselbe
//! Ergebnis.
//!
//! Die vektorisierte Fassung summiert in anderer Reihenfolge (paarweise,
//! über Lanes) und ist deshalb **per Konstruktion** bitgleich, nicht
//! bloß „getestet gleich". Genau dieselbe Eigenschaft trägt den Konsens
//! über verschiedene Hardware (Whitepaper Kap. 6.2). Bei Gleitkomma wäre
//! dieselbe Umstellung unzulässig.
//!
//! Der Paritätstest existiert trotzdem — eine Herleitung ersetzt keine
//! Messung, sie macht sie nur erwartbar.
//!
//! ## AVX2 (2026-11-08, Fund A19)
//!
//! Lange bewusst ausgelassen, weil sich auf aarch64 nichts ausführen ließ.
//! ⚑ **Unter Rosetta in einem x86_64-Container läuft AVX2 tatsächlich**
//! (`is_x86_feature_detected!("avx2")` ist dort wahr; Paritätsproben und
//! Konformität liefen so). ⚠️ Das ist eine Vorprobe: Rosetta übersetzt nach
//! ARM. Der Beleg auf echtem x86_64 bleibt der Lauf auf der Mietmaschine,
//! denn ein Miner mit abweichendem Kernel wird beim Redundanzvergleich
//! geslasht, ohne etwas falsch gemacht zu haben.
//!
//! ## Fund 34 (2026-08-22): Diese Auslassung war zweimal beschrieben
//!
//! Dass es auf x86_64 keinen vektorisierten Pfad gibt, stand hier. Zwei
//! andere Stellen behaupteten das Gegenteil, weil sie die Bedingung
//! wiederholten statt sie zu lesen:
//!
//! - `rechenpfad::mit_rechenpfad` führte `cpu-simd` unter
//!   `any(x86_64, aarch64)` und meldete es damit auch dort, wo dieses
//!   Modul skalar rechnet.
//! - `myl-testclient::hardware::selected_backend` schrieb sogar
//!   `cpu-simd/avx2` ins Protokoll, sobald `is_x86_feature_detected!`
//!   AVX2 auf der **CPU** fand. Das ist eine Auskunft über den Prozessor,
//!   nicht über unseren Code.
//!
//! **Gemessen** (dieselbe Quelle, zwei Ziele, `--features cpu-simd`,
//! 20 000 Durchläufe über 4096 Elemente):
//!
//! | Ziel | `dot_scalar` | `dot_i8_i16` | Verhältnis |
//! |---|---|---|---|
//! | aarch64 (nativ) | 6,97 ms | 2,70 ms | **2,58×** |
//! | x86_64 (Rosetta) | 15,26 ms | 15,20 ms | **1,00×** |
//!
//! Auf x86_64 ist `dot_i8_i16` nicht ähnlich schnell wie `dot_scalar`,
//! es **ist** `dot_scalar`. Gemeldet wurde trotzdem ein zweiter
//! Rechenpfad.
//!
//! **Es ist Fund 33 eine Ebene tiefer.** Dort zertifizierte ein Prüflauf
//! ein Backend, das nur ein Etikett war; hier hätte ein Protokoll von
//! der Partnermaschine `x86_64-…-cpu-simd/avx2` getragen, während beide
//! Seiten denselben skalaren Code rechneten. Die Anleitung führt
//! „Referenz + AVX2" als lohnende Kombination, und ein Koordinator hätte
//! diesen Haken gesetzt, ohne dass je etwas anderes gelaufen wäre.
//!
//! **Konsequenz für den Bau:** Die Bedingung steht jetzt genau einmal,
//! am `cfg` von `mod gewaehlt`. Alle Auskünfte über sie lesen
//! [`VEKTORISIERT`].

/// Der gewählte Pfad, in beiden Fällen an einer Stelle: Konstante und
/// Aufruf stehen im selben Zweig und können deshalb nicht auseinander
/// laufen.
///
/// **Warum das so gebaut ist, siehe Fund 34 im Modulkopf.** Vorher stand
/// die Bedingung zweimal im Baum: hier und in `rechenpfad.rs`. Sie lief
/// auseinander, und `cpu-simd` galt auf x86_64 als eigener Rechenpfad,
/// während dieselbe Übersetzung skalar rechnete.
#[cfg(all(feature = "cpu-simd", target_arch = "aarch64"))]
mod gewaehlt {
    pub const VEKTORISIERT: bool = true;

    #[inline]
    pub fn laeuft() -> bool {
        true
    }

    // NEON ist auf aarch64 Teil der Basis-Architektur, keine
    // Laufzeit-Erkennung nötig.
    #[inline]
    pub fn dot(w: &[i8], x: &[i16]) -> i64 {
        unsafe { super::neon::dot_neon(w, x) }
    }

    /// int16 mal int16; siehe [`super::dot_i16_i16`].
    #[inline]
    pub fn dot16(a: &[i16], b: &[i16]) -> i64 {
        unsafe { super::neon::dot16_neon(a, b) }
    }

    /// Die Laengen hat [`super::ternaer_zeile`] geprueft.
    #[inline]
    pub fn ternaer(
        muster: &[u8],
        betraege: &[i16],
        _x: &[i16],
        hoch: &[i8],
        tief: &[u8],
        summen: &[i64],
    ) -> i64 {
        // ⚑ Mit `dotprod` die schnellere Fassung; beide rechnen dieselbe
        //   Zahl (`beide_vektorfassungen_sind_die_skalare`).
        if crate::ternaer::neon::mit_dot() {
            unsafe { crate::ternaer::neon::zeile_dot(muster, betraege, hoch, tief, summen) }
        } else {
            unsafe { crate::ternaer::neon::zeile(muster, betraege, hoch, tief, summen) }
        }
    }

    /// Eine Zeile mal mehreren Eingaben; die Laengen hat
    /// [`super::ternaer_zeile_viele`] geprueft.
    #[inline]
    pub fn ternaer_viele(
        muster: &[u8],
        betraege: &[i16],
        e: &[crate::ternaer::Eingabe<'_>],
        aus: &mut [i64],
    ) -> bool {
        // ⚑ Nur mit `dotprod` gibt es eine eigene Fassung; sonst rechnet
        //   der Aufrufer Eingabe fuer Eingabe.
        if crate::ternaer::neon::mit_dot() {
            unsafe { crate::ternaer::neon::zeile_dot_viele(muster, betraege, e, aus) };
            true
        } else {
            false
        }
    }

    /// Hat diese Maschine `i8mm` (fuer `usdot`) und `dotprod`?
    #[inline]
    pub fn int8_zerlegt() -> bool {
        super::zerlegt::verfuegbar()
    }

    /// Die Laengen sind gleich (`super::int8_zeile`).
    #[inline]
    pub fn int8_zeile(w: &[i8], hoch: &[i8], tief: &[u8]) -> Option<i64> {
        // SAFETY: `verfuegbar` ist geprueft (`super::int8_zerlegt_laeuft`),
        // und alle drei Ausschnitte haben dieselbe Laenge.
        (super::zerlegt::verfuegbar() && w.len() == hoch.len() && w.len() == tief.len())
            .then(|| unsafe { super::zerlegt::zeile(w, hoch, tief) })
    }

    /// Die Laengen hat `super::int8_zeile_viele` geprueft.
    #[inline]
    pub fn int8_zeile_viele(w: &[i8], e: &[crate::ternaer::Eingabe<'_>], aus: &mut [i64]) -> bool {
        if !super::zerlegt::verfuegbar() {
            return false;
        }
        // SAFETY: wie oben; jede Eingabe hat die Laenge der Zeile.
        unsafe { super::zerlegt::zeile_viele(w, e, aus) };
        true
    }

    /// Die Laengen hat [`super::vierbit_zeile`] geprueft.
    #[inline]
    pub fn vierbit(
        codes: &[u8],
        gitter: &[u8],
        _x: &[i16],
        hoch: &[i8],
        tief: &[u8],
        summen: &[i64],
    ) -> i64 {
        // ⚑ Dieselbe Wahl wie beim ternaeren Kern; beide Fassungen rechnen
        //   dieselbe Zahl (`beide_vektorfassungen_sind_die_skalare` in `vierbit`).
        if crate::ternaer::neon::mit_dot() {
            unsafe { crate::vierbit::neon::zeile_dot(codes, gitter, hoch, tief, summen) }
        } else {
            unsafe { crate::vierbit::neon::zeile(codes, gitter, hoch, tief, summen) }
        }
    }

    /// Eine Zeile mal mehreren Eingaben; die Laengen hat
    /// [`super::vierbit_zeile_viele`] geprueft.
    #[inline]
    pub fn vierbit_viele(
        codes: &[u8],
        gitter: &[u8],
        e: &[crate::ternaer::Eingabe<'_>],
        aus: &mut [i64],
    ) -> bool {
        if crate::ternaer::neon::mit_dot() {
            unsafe { crate::vierbit::neon::zeile_dot_viele(codes, gitter, e, aus) };
            true
        } else {
            false
        }
    }
}

/// ⚑ **x86_64 mit `cpu-simd`**: AVX2 zur Laufzeit erkannt, sonst skalar
/// ([`laeuft_vektorisiert`] sagt, was auf dieser Maschine gilt).
#[cfg(all(feature = "cpu-simd", target_arch = "x86_64"))]
mod gewaehlt {
    pub const VEKTORISIERT: bool = true;

    #[inline]
    pub fn laeuft() -> bool {
        std::is_x86_feature_detected!("avx2")
    }

    /// Einen zerlegten int8-Kern gibt es hier nicht.
    #[inline]
    pub fn int8_zerlegt() -> bool {
        false
    }
    #[inline]
    pub fn int8_zeile(_w: &[i8], _hoch: &[i8], _tief: &[u8]) -> Option<i64> {
        None
    }
    /// ⚑ Mit AVX2 (2026-12-25): je 16 Werte die Zeile einmal verbreitert und
    ///   mit bis zu acht Eingaben multipliziert ([`super::avx2::int8_viele`]).
    #[inline]
    pub fn int8_zeile_viele(
        w: &[i8],
        e: &[crate::ternaer::Eingabe<'_>],
        aus: &mut [i64],
    ) -> bool {
        if !laeuft() {
            return false;
        }
        // SAFETY: AVX2 ist erkannt; jede Eingabe hat die Laenge der Zeile
        // (`super::int8_zeile_viele`).
        unsafe { super::avx2::int8_viele(w, e, aus) };
        true
    }

    /// int16 mal int16 bleibt hier skalar: `_mm256_madd_epi16` summiert
    /// zwei Produkte in i32, und zweimal (-32768)² ist 2^31, ein Überlauf.
    #[inline]
    pub fn dot16(a: &[i16], b: &[i16]) -> i64 {
        super::dot16_skalar(a, b)
    }

    #[inline]
    pub fn dot(w: &[i8], x: &[i16]) -> i64 {
        if laeuft() {
            // SAFETY: AVX2 ist eben erkannt worden.
            unsafe { super::avx2::dot_avx2(w, x) }
        } else {
            super::dot_scalar(w, x)
        }
    }

    /// Einen ternaeren Vektorkern gibt es hier nicht.
    #[inline]
    pub fn ternaer(
        muster: &[u8],
        betraege: &[i16],
        x: &[i16],
        _hoch: &[i8],
        _tief: &[u8],
        _summen: &[i64],
    ) -> i64 {
        crate::ternaer::zeile_skalar(muster, betraege, x)
    }
    #[inline]
    pub fn ternaer_viele(
        _muster: &[u8],
        _betraege: &[i16],
        _e: &[crate::ternaer::Eingabe<'_>],
        _aus: &mut [i64],
    ) -> bool {
        false
    }

    /// ⚑ Mit AVX2 die AVX2-Fassung ([`crate::vierbit::avx2`], mit den Summen
    /// der vorbereiteten Eingabe), sonst die SSE2-Fassung, die ohne Zerlegung
    /// der Eingabe auskommt ([`crate::vierbit::sse2`]); dieselbe Zahl.
    #[inline]
    pub fn vierbit(
        codes: &[u8],
        gitter: &[u8],
        x: &[i16],
        _hoch: &[i8],
        _tief: &[u8],
        summen: &[i64],
    ) -> i64 {
        if laeuft() {
            // SAFETY: AVX2 ist erkannt; die Laengen hat `super::vierbit_zeile`
            // geprueft (je Gruppe 64 Codebytes, zwei Gitterbytes, 128 Werte
            // und eine Summe).
            return unsafe { crate::vierbit::avx2::zeile(codes, gitter, x, summen) };
        }
        // SAFETY: Die Laengen hat `super::vierbit_zeile` geprueft: je
        // Gruppe 64 Codebytes, zwei Gitterbytes und 128 Werte von `x`.
        unsafe { crate::vierbit::sse2::zeile(codes, gitter, x) }
    }

    /// Eine Zeile mal mehreren Eingaben mit AVX2; die Laengen hat
    /// [`super::vierbit_zeile_viele`] geprueft.
    #[inline]
    pub fn vierbit_viele(
        codes: &[u8],
        gitter: &[u8],
        e: &[crate::ternaer::Eingabe<'_>],
        aus: &mut [i64],
    ) -> bool {
        if !laeuft() {
            return false;
        }
        // SAFETY: AVX2 ist erkannt, jede Eingabe ist vorbereitet und lang genug.
        unsafe { crate::vierbit::avx2::zeile_viele(codes, gitter, e, aus) };
        true
    }
}

#[cfg(not(all(
    feature = "cpu-simd",
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
mod gewaehlt {
    pub const VEKTORISIERT: bool = false;

    /// Einen zerlegten int8-Kern gibt es hier nicht.
    #[inline]
    pub fn int8_zerlegt() -> bool {
        false
    }
    #[inline]
    pub fn int8_zeile(_w: &[i8], _hoch: &[i8], _tief: &[u8]) -> Option<i64> {
        None
    }
    #[inline]
    pub fn int8_zeile_viele(
        _w: &[i8],
        _e: &[crate::ternaer::Eingabe<'_>],
        _aus: &mut [i64],
    ) -> bool {
        false
    }

    #[inline]
    pub fn laeuft() -> bool {
        false
    }

    #[inline]
    pub fn dot(w: &[i8], x: &[i16]) -> i64 {
        super::dot_scalar(w, x)
    }

    #[inline]
    pub fn dot16(a: &[i16], b: &[i16]) -> i64 {
        super::dot16_skalar(a, b)
    }

    #[inline]
    pub fn ternaer(
        muster: &[u8],
        betraege: &[i16],
        x: &[i16],
        _hoch: &[i8],
        _tief: &[u8],
        _summen: &[i64],
    ) -> i64 {
        crate::ternaer::zeile_skalar(muster, betraege, x)
    }
    /// Ohne vektorisierte Fassung gibt es auch keine gemeinsame.
    #[inline]
    pub fn ternaer_viele(
        _muster: &[u8],
        _betraege: &[i16],
        _e: &[crate::ternaer::Eingabe<'_>],
        _aus: &mut [i64],
    ) -> bool {
        false
    }

    #[inline]
    pub fn vierbit(
        codes: &[u8],
        gitter: &[u8],
        x: &[i16],
        _hoch: &[i8],
        _tief: &[u8],
        _summen: &[i64],
    ) -> i64 {
        crate::vierbit::zeile_skalar(codes, gitter, x)
    }

    #[inline]
    pub fn vierbit_viele(
        _codes: &[u8],
        _gitter: &[u8],
        _e: &[crate::ternaer::Eingabe<'_>],
        _aus: &mut [i64],
    ) -> bool {
        false
    }
}

/// Läuft auf **dieser** Übersetzung eine vektorisierte Fassung von
/// [`dot_i8_i16`]?
///
/// **Die einzige Quelle für diese Aussage im ganzen Baum.**
/// `rechenpfad::mit_rechenpfad` und der Testclient lesen sie hier aus,
/// statt die Bedingung zu wiederholen. Wer einen AVX2-Pfad hinzufügt,
/// ändert den `cfg` an `mod gewaehlt` und ist damit überall fertig.
pub use gewaehlt::VEKTORISIERT;

/// Rechnet die vektorisierte Fassung auf **dieser Maschine**? Auf x86_64
/// hängt das an AVX2; [`VEKTORISIERT`] sagt nur, dass sie übersetzt ist.
/// ⚑ Wer meldet, was gerechnet wird, fragt hier: Ein x86_64 ohne AVX2 rechnet
/// skalar und darf nicht unter dem Namen `cpu-simd` laufen (Fund 34).
pub fn laeuft_vektorisiert() -> bool {
    gewaehlt::laeuft()
}

/// Skalarprodukt zweier gleich langer Folgen: `Σ w[i] · x[i]`.
///
/// Akkumuliert exakt in `i64`. Ob eine vektorisierte Fassung läuft, sagt
/// [`VEKTORISIERT`]; das Ergebnis ist in beiden Fällen dasselbe (siehe
/// Modulkopf).
///
/// Verarbeitet werden `min(w.len(), x.len())` Elemente — dieselbe
/// Semantik wie das `zip` der Skalarfassung, damit der Austausch nichts
/// an den Aufrufstellen ändert.
#[inline]
pub fn dot_i8_i16(w: &[i8], x: &[i16]) -> i64 {
    // ⚑ Auf einer Uebersetzung ohne vektorisierte Fassung ist die
    // Bedingung eine Konstante und faellt weg.
    if VEKTORISIERT && SKALAR_ERZWUNGEN.load(Ordering::Relaxed) {
        SKALAR_GERECHNET.fetch_add(1, Ordering::Relaxed);
        return dot_scalar(w, x);
    }
    gewaehlt::dot(w, x)
}

/// **int16 mal int16**, exakt in `i64` (2026-11-15): der LM-Kopf mit
/// `i16`-Gewichten und das Skalarprodukt der Aufmerksamkeit
/// ([`crate::attention::dot_int`]). Dieselbe Weiche und derselbe Schalter
/// wie [`dot_i8_i16`]; verarbeitet werden `min(a.len(), b.len())` Elemente.
///
/// ⚑ **Warum eine eigene Fassung:** Der Übersetzer machte aus der Schleife
/// je 16 Produkte vier `smull` und acht `saddw` (i32 nach i64 einzeln);
/// mit `sadalp` (paarweise in i64 aufsummieren) sind es vier. Gemessen
/// lohnt das dort, wo das Rechenwerk begrenzt: im gestapelten Kopf.
#[inline]
pub fn dot_i16_i16(a: &[i16], b: &[i16]) -> i64 {
    if VEKTORISIERT && SKALAR_ERZWUNGEN.load(Ordering::Relaxed) {
        SKALAR_GERECHNET.fetch_add(1, Ordering::Relaxed);
        return dot16_skalar(a, b);
    }
    gewaehlt::dot16(a, b)
}

/// Die Skalarfassung von [`dot_i16_i16`], wortgleich dem früheren
/// `attention::dot_int`.
#[inline]
pub fn dot16_skalar(a: &[i16], b: &[i16]) -> i64 {
    let mut acc: i64 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        acc += (*x as i64) * (*y as i64);
    }
    acc
}

/// **int8 mal int8**, exakt in `i64` (W8A8, [`crate::linear::linear_w8a8_pc_stapel`]).
///
/// Je 4096 Elemente in `i32` gesammelt (`4096 · 128 · 128 = 2²⁶`, exakt),
/// dann in `i64`; die Reihenfolge aendert die Zahl nicht, denn ganze Zahlen
/// summieren sich assoziativ. Verarbeitet werden `min(w.len(), x.len())`
/// Elemente, wie bei [`dot_i8_i16`].
#[inline]
pub fn dot_i8_i8(w: &[i8], x: &[i8]) -> i64 {
    w.chunks(4096)
        .zip(x.chunks(4096))
        .map(|(a, b)| {
            i64::from(
                a.iter()
                    .zip(b)
                    .map(|(p, q)| i32::from(*p) * i32::from(*q))
                    .sum::<i32>(),
            )
        })
        .sum()
}

/// **Rechnet auf dieser Maschine der zerlegte int8-Kern?** Dann bereitet
/// [`crate::linear::Gewichtsmatrix::eingabe`] auch fuer int8-Gewichte die
/// Zerlegung `x = 256 · hoch + tief` vor ([`crate::ternaer::Eingabe`]), und
/// [`int8_zeile`] rechnet mit `sdot` und `usdot` statt mit `vmlal`.
///
/// ⚑ **Warum (2026-11-18, INT8-Kerne mit den Punktproduktbefehlen der CPU, Teil ARM):** Der alte Kern
/// braucht je 16 Produkte zwei Erweiterungen und vier `vmlal`; der zerlegte
/// zwei Befehle (`sdot` fuer `w · hoch`, `usdot` fuer `w · tief`). Die
/// Zerlegung entsteht einmal je Eingabe und gilt fuer alle Zeilen der Matrix.
/// `usdot` gehoert zur Erweiterung `i8mm` (Apple ab M2, Neoverse ab V1);
/// ohne sie bleibt der alte Kern.
///
/// **Exaktheit:** `x = 256 · (x >> 8) + (x & 0xFF)` fuer jedes `i16`, also
/// `Σ w·x = 256 · Σ w·hoch + Σ w·tief`, in ganzen Zahlen und damit in jeder
/// Reihenfolge dieselbe Zahl (Modulkopf). Probe
/// `der_zerlegte_kern_ist_die_skalare_formel`.
pub fn int8_zerlegt_laeuft() -> bool {
    VEKTORISIERT && !SKALAR_ERZWUNGEN.load(Ordering::Relaxed) && gewaehlt::int8_zerlegt()
}

/// Eine int8-Zeile mal einer zerlegten Eingabe; dieselbe Zahl wie
/// [`dot_i8_i16`] mit `e.x()`. Ist die Eingabe nicht zerlegt oder rechnet
/// der zerlegte Kern hier nicht, rechnet [`dot_i8_i16`].
#[inline]
pub fn int8_zeile(w: &[i8], e: &crate::ternaer::Eingabe<'_>) -> i64 {
    let n = w.len().min(e.x().len());
    if e.laengen_passen(n, 0) && int8_zerlegt_laeuft() {
        let (hoch, tief, _) = e.teile(n, 0);
        if let Some(s) = gewaehlt::int8_zeile(&w[..n], hoch, tief) {
            return s;
        }
    }
    dot_i8_i16(w, e.x())
}

/// Dieselbe int8-Zeile mal mehreren Eingaben: `aus[k]` ist genau
/// [`int8_zeile`] fuer `e[k]`. Die Zeile wird je 16 Werte einmal geladen und
/// fuer bis zu vier Eingaben zugleich gerechnet.
pub fn int8_zeile_viele(w: &[i8], e: &[crate::ternaer::Eingabe<'_>], aus: &mut [i64]) {
    assert_eq!(
        e.len(),
        aus.len(),
        "int8_zeile_viele: {} Eingaben, {} Ausgaben",
        e.len(),
        aus.len()
    );
    let n = w.len();
    // ⚑ Die Zerlegung der Eingabe braucht nur der zerlegte Kern (ARM); der
    //   AVX2-Kern liest `x` selbst (2026-12-25).
    let gemeinsam = VEKTORISIERT
        && !SKALAR_ERZWUNGEN.load(Ordering::Relaxed)
        && e.iter()
            .all(|ein| ein.x().len() == n && (!gewaehlt::int8_zerlegt() || ein.laengen_passen(n, 0)));
    if gemeinsam && gewaehlt::int8_zeile_viele(w, e, aus) {
        return;
    }
    for (ein, ziel) in e.iter().zip(aus.iter_mut()) {
        *ziel = int8_zeile(w, ein);
    }
}

/// Eine Zeile einer ternaeren Matrix mal `x`, siehe [`crate::ternaer`].
///
/// ⚑ **Dieselbe Weiche wie [`dot_i8_i16`]**: vektorisiert, wo
/// [`VEKTORISIERT`] gilt, skalar, wenn [`skalar_erzwingen`] steht, und in
/// beiden Faellen dieselbe Zahl. Die Bedingung steht weiter nur am `cfg`
/// von `mod gewaehlt` (Fund 34).
///
/// `hoch`, `tief` und `summen` sind die Vorbereitung von `x` aus
/// [`crate::ternaer::Eingabe`]; die vektorisierte Fassung rechnet mit
/// ihnen, die skalare mit `x`.
///
/// ⚠️ **Die Laengen werden hier geprueft**, weil die vektorisierte
/// Fassung ohne Grenzpruefung liest: `muster` 32 Byte, `x`, `hoch` und
/// `tief` je 128 Werte und `summen` einen Wert je Betrag. Wenige
/// Vergleiche je Zeile.
#[inline]
pub fn ternaer_zeile(
    muster: &[u8],
    betraege: &[i16],
    x: &[i16],
    hoch: &[i8],
    tief: &[u8],
    summen: &[i64],
) -> i64 {
    assert_eq!(
        muster.len(),
        betraege.len() * crate::ternaer::BYTES_JE_GRUPPE,
        "ternaer_zeile: {} Musterbytes zu {} Betraegen",
        muster.len(),
        betraege.len()
    );
    assert_eq!(
        x.len(),
        betraege.len() * crate::ternaer::GRUPPE,
        "ternaer_zeile: {} Eingaben zu {} Betraegen",
        x.len(),
        betraege.len()
    );
    if VEKTORISIERT && SKALAR_ERZWUNGEN.load(Ordering::Relaxed) {
        SKALAR_GERECHNET.fetch_add(1, Ordering::Relaxed);
        return crate::ternaer::zeile_skalar(muster, betraege, x);
    }
    if VEKTORISIERT {
        assert!(
            hoch.len() == x.len() && tief.len() == x.len() && summen.len() == betraege.len(),
            "ternaer_zeile: die Eingabe ist nicht vorbereitet ({} / {} / {} zu {})",
            hoch.len(),
            tief.len(),
            summen.len(),
            x.len()
        );
    }
    gewaehlt::ternaer(muster, betraege, x, hoch, tief, summen)
}

/// Eine Zeile einer ternaeren Matrix mal **mehreren** Eingaben: `aus[k]`
/// ist genau [`ternaer_zeile`] fuer die Eingabe `k`.
///
/// ⚑ **Dieselbe Weiche wie dort.** Gibt es fuer diese Uebersetzung und
/// diese Maschine eine gemeinsame Fassung, entpackt sie die Codes einmal
/// fuer alle Eingaben; sonst, und immer wenn [`skalar_erzwingen`] steht,
/// laeuft Eingabe fuer Eingabe der einzelne Weg. In jedem Fall dieselben
/// Zahlen (`die_gemeinsame_fassung_ist_die_einzelne` in `ternaer`).
///
/// ⚠️ **Die Laengen werden hier geprueft**, fuer jede Eingabe, aus
/// demselben Grund wie in [`ternaer_zeile`].
#[inline]
pub fn ternaer_zeile_viele(
    muster: &[u8],
    betraege: &[i16],
    e: &[crate::ternaer::Eingabe<'_>],
    aus: &mut [i64],
) {
    assert_eq!(
        e.len(),
        aus.len(),
        "ternaer_zeile_viele: {} Eingaben, {} Ausgaben",
        e.len(),
        aus.len()
    );
    let n = betraege.len() * crate::ternaer::GRUPPE;
    let gemeinsam = VEKTORISIERT
        && !SKALAR_ERZWUNGEN.load(Ordering::Relaxed)
        && muster.len() == betraege.len() * crate::ternaer::BYTES_JE_GRUPPE
        && e.iter().all(|ein| ein.laengen_passen(n, betraege.len()));
    if gemeinsam && gewaehlt::ternaer_viele(muster, betraege, e, aus) {
        return;
    }
    for (ein, ziel) in e.iter().zip(aus.iter_mut()) {
        let (hoch, tief, summen) = ein.teile(n, betraege.len());
        *ziel = ternaer_zeile(muster, betraege, &ein.x()[..n], hoch, tief, summen);
    }
}

/// Eine Zeile einer Vierbitmatrix mal `x`, siehe [`crate::vierbit`].
///
/// ⚑ **Dieselbe Weiche wie [`ternaer_zeile`]**, und dieselbe Vorbereitung
/// von `x`: vektorisiert, wo [`VEKTORISIERT`] gilt, skalar, wenn
/// [`skalar_erzwingen`] steht, und in beiden Faellen dieselbe Zahl.
///
/// ⚠️ **Die Laengen werden hier geprueft**, weil die vektorisierte Fassung
/// ohne Grenzpruefung liest: je Gruppe 64 Codebytes, zwei Gitterbytes, 128
/// Werte in `x`, `hoch` und `tief` und eine Summe.
#[inline]
pub fn vierbit_zeile(
    codes: &[u8],
    gitter: &[u8],
    x: &[i16],
    hoch: &[i8],
    tief: &[u8],
    summen: &[i64],
) -> i64 {
    let gruppen = gitter.len() / crate::vierbit::GITTER_JE_GRUPPE;
    assert!(
        gitter
            .len()
            .is_multiple_of(crate::vierbit::GITTER_JE_GRUPPE)
            && codes.len() == gruppen * crate::vierbit::BYTES_JE_GRUPPE,
        "vierbit_zeile: {} Codebytes zu {} Gitterbytes",
        codes.len(),
        gitter.len()
    );
    assert_eq!(
        x.len(),
        gruppen * crate::vierbit::GRUPPE,
        "vierbit_zeile: {} Eingaben zu {gruppen} Gruppen",
        x.len()
    );
    if VEKTORISIERT && SKALAR_ERZWUNGEN.load(Ordering::Relaxed) {
        SKALAR_GERECHNET.fetch_add(1, Ordering::Relaxed);
        return crate::vierbit::zeile_skalar(codes, gitter, x);
    }
    if VEKTORISIERT {
        assert!(
            hoch.len() == x.len() && tief.len() == x.len() && summen.len() == gruppen,
            "vierbit_zeile: die Eingabe ist nicht vorbereitet ({} / {} / {} zu {})",
            hoch.len(),
            tief.len(),
            summen.len(),
            x.len()
        );
    }
    gewaehlt::vierbit(codes, gitter, x, hoch, tief, summen)
}

/// Eine Zeile einer Vierbitmatrix mal **mehreren** Eingaben: `aus[k]` ist
/// genau [`vierbit_zeile`] fuer die Eingabe `k`; dieselbe Weiche wie
/// [`ternaer_zeile_viele`].
#[inline]
pub fn vierbit_zeile_viele(
    codes: &[u8],
    gitter: &[u8],
    e: &[crate::ternaer::Eingabe<'_>],
    aus: &mut [i64],
) {
    assert_eq!(
        e.len(),
        aus.len(),
        "vierbit_zeile_viele: {} Eingaben, {} Ausgaben",
        e.len(),
        aus.len()
    );
    let gruppen = gitter.len() / crate::vierbit::GITTER_JE_GRUPPE;
    let n = gruppen * crate::vierbit::GRUPPE;
    let gemeinsam = VEKTORISIERT
        && !SKALAR_ERZWUNGEN.load(Ordering::Relaxed)
        && gitter
            .len()
            .is_multiple_of(crate::vierbit::GITTER_JE_GRUPPE)
        && codes.len() == gruppen * crate::vierbit::BYTES_JE_GRUPPE
        && e.iter().all(|ein| ein.laengen_passen(n, gruppen));
    if gemeinsam && gewaehlt::vierbit_viele(codes, gitter, e, aus) {
        return;
    }
    for (ein, ziel) in e.iter().zip(aus.iter_mut()) {
        let (hoch, tief, summen) = ein.teile(n, gruppen);
        *ziel = vierbit_zeile(codes, gitter, &ein.x()[..n], hoch, tief, summen);
    }
}

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static SKALAR_ERZWUNGEN: AtomicBool = AtomicBool::new(false);
static SKALAR_GERECHNET: AtomicU64 = AtomicU64::new(0);

/// **Erzwingt die skalare Referenzfassung**, auch wo eine vektorisierte
/// uebersetzt ist. Gilt fuer den ganzen Prozess.
///
/// # ⚑ Warum es diesen Schalter gibt (2026-09-14)
///
/// Der Testclient soll die Bitgleichheit ueber **alle** Rechenwege einer
/// Maschine in einem Lauf pruefen: skalar, vektorisiert, auf einem Kern,
/// auf allen, auf der GPU. Bis hierher entschied der Rechenweg sich
/// ausschliesslich beim Uebersetzen, und ein Vergleich brauchte zwei
/// Bauten und zwei Laeufe.
///
/// ⚑ **Er aendert keine Zahl**, und genau das pruefen die Laeufe, die ihn
/// benutzen: Beide Fassungen rechnen exakt in i64 (Modulkopf).
///
/// ⚠️ **Kosten im Normalbetrieb:** ein Atomlesen je Skalarprodukt, also
/// je Matrixzeile. Gemessen am 2026-09-14 (4B, `cpu-simd`, Decode ueber
/// 64 Token, beide Dateien im Wechsel A B B A A B): 15,28 gegen 15,35
/// Token/s, also 0,5 % innerhalb einer Streuung von 2 %. 📌 Eine erste
/// Reihe, in der die neue Datei jedes Mal als zweite lief, zeigte 2 %:
/// Die Maschine wurde waehrend der Reihe waermer. Der Zaehler laeuft nur,
/// solange der Schalter steht.
pub fn skalar_erzwingen(an: bool) {
    SKALAR_ERZWUNGEN.store(an, Ordering::Relaxed);
}

/// Steht der Schalter aus [`skalar_erzwingen`]?
pub fn skalar_erzwungen() -> bool {
    SKALAR_ERZWUNGEN.load(Ordering::Relaxed)
}

/// **Wie viele Skalarprodukte erzwungen skalar liefen**, seit der Prozess
/// laeuft.
///
/// 📌 **Der Beleg und keine Behauptung** (Lehre aus Fund 33): Ein Lauf,
/// der sich `reference` nennt, zeigt damit, dass er den Schalter auch
/// benutzt hat. Auf einer Uebersetzung ohne vektorisierte Fassung bleibt
/// er bei null, denn dort ist jeder Weg ohnehin der skalare.
pub fn erzwungen_skalar_gerechnet() -> u64 {
    SKALAR_GERECHNET.load(Ordering::Relaxed)
}

/// Skalare Referenzfassung — der numerische Vertrag.
#[inline]
pub fn dot_scalar(w: &[i8], x: &[i16]) -> i64 {
    let mut acc: i64 = 0;
    for (a, b) in w.iter().zip(x.iter()) {
        acc += (*a as i64) * (*b as i64);
    }
    acc
}

#[cfg(all(feature = "cpu-simd", target_arch = "x86_64"))]
mod avx2 {
    use std::arch::x86_64::*;

    /// Sechzehn Produkte je Durchlauf: `w` auf i16 verbreitert,
    /// `vpmaddwd` bildet je zwei Produkte als i32.
    ///
    /// **Exaktheit:** Ein Paar ist höchstens `2 · 128 · 32768 ≈ 8,4 Mio`;
    /// `vpmaddwd` läuft nur bei `-32768 · -32768` zweimal über, und `w`
    /// kommt verbreitert aus i8. Die i32-Lanes werden alle
    /// `BLOECKE_JE_LEERUNG` Durchläufe nach i64 geleert: 128 · 8,4 Mio
    /// ≈ 1,07e9, unter `i32::MAX`.
    ///
    /// **Sicherheit:** Gelesen wird nur innerhalb von `w[..n]` und `x[..n]`;
    /// ein Sechzehnerblock beginnt nur, wenn er ganz hineinpasst.
    ///
    /// # Safety
    /// Der Prozessor muss AVX2 können.
    #[target_feature(enable = "avx2")]
    pub unsafe fn dot_avx2(w: &[i8], x: &[i16]) -> i64 {
        const BLOECKE_JE_LEERUNG: usize = 128;
        let n = w.len().min(x.len());
        let mut gesamt: i64 = 0;
        let mut i = 0usize;
        while i + 16 <= n {
            let mut summe = _mm256_setzero_si256();
            let mut bloecke = 0usize;
            while i + 16 <= n && bloecke < BLOECKE_JE_LEERUNG {
                let breit = _mm256_cvtepi8_epi16(_mm_loadu_si128(w.as_ptr().add(i).cast()));
                let werte = _mm256_loadu_si256(x.as_ptr().add(i).cast());
                summe = _mm256_add_epi32(summe, _mm256_madd_epi16(breit, werte));
                i += 16;
                bloecke += 1;
            }
            gesamt += summe_i32(summe);
        }
        while i < n {
            gesamt += (*w.get_unchecked(i) as i64) * (*x.get_unchecked(i) as i64);
            i += 1;
        }
        gesamt
    }

    /// **Eine Zeile mal mehreren Eingaben** (2026-12-25): je 16 Werte `w`
    /// einmal auf i16 verbreitert und mit `K` Eingaben multipliziert, sonst
    /// genau [`dot_avx2`] (dieselben Grenzen, dieselbe Leerung nach i64).
    ///
    /// # Safety
    /// AVX2; jede Eingabe hat mindestens `w.len()` Werte.
    #[target_feature(enable = "avx2")]
    unsafe fn int8_k<const K: usize>(w: &[i8], xs: [*const i16; K]) -> [i64; K] {
        const BLOECKE_JE_LEERUNG: usize = 128;
        let n = w.len();
        let mut gesamt = [0i64; K];
        let mut i = 0usize;
        while i + 16 <= n {
            let mut s = [_mm256_setzero_si256(); K];
            let mut bloecke = 0usize;
            while i + 16 <= n && bloecke < BLOECKE_JE_LEERUNG {
                let breit = _mm256_cvtepi8_epi16(_mm_loadu_si128(w.as_ptr().add(i).cast()));
                for k in 0..K {
                    s[k] = _mm256_add_epi32(s[k], _mm256_madd_epi16(breit, _mm256_loadu_si256(xs[k].add(i).cast())));
                }
                i += 16;
                bloecke += 1;
            }
            for k in 0..K {
                gesamt[k] += summe_i32(s[k]);
            }
        }
        while i < n {
            let wi = *w.get_unchecked(i) as i64;
            for k in 0..K {
                gesamt[k] += wi * (*xs[k].add(i) as i64);
            }
            i += 1;
        }
        gesamt
    }

    /// `aus[k] = sum_i w_i * e[k].x()[i]`, je acht Eingaben zusammen.
    ///
    /// # Safety
    /// AVX2; jede Eingabe hat mindestens `w.len()` Werte, `aus` so viele
    /// Plaetze wie `e`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn int8_viele(w: &[i8], e: &[crate::ternaer::Eingabe<'_>], aus: &mut [i64]) {
        let mut k = 0usize;
        while k + 8 <= e.len() {
            let xs: [*const i16; 8] = std::array::from_fn(|j| e[k + j].x().as_ptr());
            aus[k..k + 8].copy_from_slice(&int8_k::<8>(w, xs));
            k += 8;
        }
        while k + 4 <= e.len() {
            let xs: [*const i16; 4] = std::array::from_fn(|j| e[k + j].x().as_ptr());
            aus[k..k + 4].copy_from_slice(&int8_k::<4>(w, xs));
            k += 4;
        }
        while k < e.len() {
            aus[k] = dot_avx2(w, e[k].x());
            k += 1;
        }
    }

    /// Die acht i32-Lanes verlustfrei nach i64 summiert.
    #[target_feature(enable = "avx2")]
    unsafe fn summe_i32(v: __m256i) -> i64 {
        let mut lanes = [0i32; 8];
        _mm256_storeu_si256(lanes.as_mut_ptr().cast(), v);
        lanes.iter().map(|&l| l as i64).sum()
    }
}

/// **Der zerlegte int8-Kern** (`sdot` und `usdot`), siehe
/// [`int8_zerlegt_laeuft`].
///
/// **Grenzen der Akkumulatoren:** Je 16 Werte bekommt jede Spur vier
/// Produkte, hoechstens `4 · 128 · 128 = 65 536` (hoch) und
/// `4 · 255 · 128 = 130 560` (tief). Nach [`zerlegt::BLOCK`] Werten (256
/// Schritte) sind das hoechstens 33,4 Mio je Spur, weit unter `i32::MAX`;
/// dann wird nach `i64` ausgeraeumt, und erst dort mit 256 malgenommen.
#[cfg(all(feature = "cpu-simd", target_arch = "aarch64"))]
mod zerlegt {
    use std::arch::aarch64::*;

    /// Werte je Block, nach dem die `i32`-Spuren nach `i64` gehen.
    pub const BLOCK: usize = 4096;

    /// `i8mm` und `dotprod` auf dieser Maschine; die Standardbibliothek
    /// fragt einmal und merkt es sich.
    #[inline]
    pub fn verfuegbar() -> bool {
        std::arch::is_aarch64_feature_detected!("i8mm")
            && std::arch::is_aarch64_feature_detected!("dotprod")
    }

    #[inline]
    #[target_feature(enable = "dotprod")]
    unsafe fn sdot(acc: int32x4_t, a: int8x16_t, b: int8x16_t) -> int32x4_t {
        let mut r = acc;
        std::arch::asm!(
            "sdot {r:v}.4s, {a:v}.16b, {b:v}.16b",
            r = inout(vreg) r,
            a = in(vreg) a,
            b = in(vreg) b,
            options(pure, nomem, nostack, preserves_flags)
        );
        r
    }

    /// `usdot`: vorzeichenlos (`a`) mal vorzeichenbehaftet (`b`).
    #[inline]
    #[target_feature(enable = "i8mm")]
    unsafe fn usdot(acc: int32x4_t, a: uint8x16_t, b: int8x16_t) -> int32x4_t {
        let mut r = acc;
        std::arch::asm!(
            "usdot {r:v}.4s, {a:v}.16b, {b:v}.16b",
            r = inout(vreg) r,
            a = in(vreg) a,
            b = in(vreg) b,
            options(pure, nomem, nostack, preserves_flags)
        );
        r
    }

    #[inline]
    unsafe fn summe(v: int32x4_t) -> i64 {
        vaddvq_s64(vpaddlq_s32(v))
    }

    /// `Σ w·x` mit `x = 256·hoch + tief`.
    ///
    /// # Safety
    /// `verfuegbar()` ist wahr, und `w`, `hoch`, `tief` haben dieselbe Laenge.
    #[target_feature(enable = "dotprod,i8mm")]
    pub unsafe fn zeile(w: &[i8], hoch: &[i8], tief: &[u8]) -> i64 {
        let n = w.len();
        let (pw, ph, pt) = (w.as_ptr(), hoch.as_ptr(), tief.as_ptr());
        let (mut h_ges, mut t_ges) = (0i64, 0i64);
        let mut i = 0usize;
        while i + 16 <= n {
            let ende = (i + BLOCK).min(n);
            // Zwei Ketten je Teil, damit keine Runde auf die vorige wartet.
            let (mut h0, mut h1, mut t0, mut t1) = (
                vdupq_n_s32(0),
                vdupq_n_s32(0),
                vdupq_n_s32(0),
                vdupq_n_s32(0),
            );
            while i + 32 <= ende {
                let w0 = vld1q_s8(pw.add(i));
                let w1 = vld1q_s8(pw.add(i + 16));
                h0 = sdot(h0, w0, vld1q_s8(ph.add(i)));
                h1 = sdot(h1, w1, vld1q_s8(ph.add(i + 16)));
                t0 = usdot(t0, vld1q_u8(pt.add(i)), w0);
                t1 = usdot(t1, vld1q_u8(pt.add(i + 16)), w1);
                i += 32;
            }
            while i + 16 <= ende {
                let w0 = vld1q_s8(pw.add(i));
                h0 = sdot(h0, w0, vld1q_s8(ph.add(i)));
                t0 = usdot(t0, vld1q_u8(pt.add(i)), w0);
                i += 16;
            }
            h_ges += summe(h0) + summe(h1);
            t_ges += summe(t0) + summe(t1);
        }
        let mut s = 256 * h_ges + t_ges;
        while i < n {
            let x = 256 * i64::from(*ph.add(i)) + i64::from(*pt.add(i));
            s += i64::from(*pw.add(i)) * x;
            i += 1;
        }
        s
    }

    /// Eine Zeile mal bis zu vier Eingaben je Durchgang: Die Zeile wird je 16
    /// Werte einmal geladen.
    ///
    /// # Safety
    /// `verfuegbar()` ist wahr, jede Eingabe ist zerlegt und so lang wie `w`,
    /// `aus` so lang wie `e`.
    #[target_feature(enable = "dotprod,i8mm")]
    pub unsafe fn zeile_viele(w: &[i8], e: &[crate::ternaer::Eingabe<'_>], aus: &mut [i64]) {
        let n = w.len();
        let pw = w.as_ptr();
        let mut k = 0usize;
        while k < e.len() {
            let breite = (e.len() - k).min(4);
            if breite < 4 {
                for j in k..e.len() {
                    let (hoch, tief, _) = e[j].teile(n, 0);
                    aus[j] = zeile(w, hoch, tief);
                }
                return;
            }
            let t: [(*const i8, *const u8); 4] = std::array::from_fn(|j| {
                let (hoch, tief, _) = e[k + j].teile(n, 0);
                (hoch.as_ptr(), tief.as_ptr())
            });
            let mut h_ges = [0i64; 4];
            let mut t_ges = [0i64; 4];
            let mut i = 0usize;
            while i + 16 <= n {
                let ende = (i + BLOCK).min(n);
                let mut h = [vdupq_n_s32(0); 4];
                let mut u = [vdupq_n_s32(0); 4];
                while i + 16 <= ende {
                    let w0 = vld1q_s8(pw.add(i));
                    h[0] = sdot(h[0], w0, vld1q_s8(t[0].0.add(i)));
                    u[0] = usdot(u[0], vld1q_u8(t[0].1.add(i)), w0);
                    h[1] = sdot(h[1], w0, vld1q_s8(t[1].0.add(i)));
                    u[1] = usdot(u[1], vld1q_u8(t[1].1.add(i)), w0);
                    h[2] = sdot(h[2], w0, vld1q_s8(t[2].0.add(i)));
                    u[2] = usdot(u[2], vld1q_u8(t[2].1.add(i)), w0);
                    h[3] = sdot(h[3], w0, vld1q_s8(t[3].0.add(i)));
                    u[3] = usdot(u[3], vld1q_u8(t[3].1.add(i)), w0);
                    i += 16;
                }
                for j in 0..4 {
                    h_ges[j] += summe(h[j]);
                    t_ges[j] += summe(u[j]);
                }
            }
            for j in 0..4 {
                let mut s = 256 * h_ges[j] + t_ges[j];
                let mut r = i;
                while r < n {
                    let x = 256 * i64::from(*t[j].0.add(r)) + i64::from(*t[j].1.add(r));
                    s += i64::from(*pw.add(r)) * x;
                    r += 1;
                }
                aus[k + j] = s;
            }
            k += 4;
        }
    }
}

#[cfg(all(feature = "cpu-simd", target_arch = "aarch64"))]
mod neon {
    use std::arch::aarch64::*;

    /// **int16 mal int16 nach i64**, sechzehn Produkte je Durchlauf auf vier
    /// unabhängigen i64-Akkumulatoren (2026-11-15).
    ///
    /// **Exaktheit:** `vmull_s16` bildet das volle Produkt in i32 (höchstens
    /// (-32768)² = 2^30, passt), `vpadalq_s32` addiert je zwei davon als i64
    /// auf den Akkumulator; nichts wird in i32 summiert, also kann nichts
    /// überlaufen, und die Reihenfolge ändert bei ganzen Zahlen nichts.
    ///
    /// **Vier Ketten**, aus derselben Lehre wie [`dot_neon`]: Eine einzige
    /// `vpadalq`-Kette wartet in jeder Runde auf die vorige.
    ///
    /// **Sicherheit:** gelesen wird nur innerhalb von `a[..n]` und `b[..n]`,
    /// `n = min(len)`; der Rest unter sechzehn läuft skalar.
    #[inline]
    pub unsafe fn dot16_neon(a: &[i16], b: &[i16]) -> i64 {
        let n = a.len().min(b.len());
        let (pa, pb) = (a.as_ptr(), b.as_ptr());
        let mut s0 = vdupq_n_s64(0);
        let mut s1 = vdupq_n_s64(0);
        let mut s2 = vdupq_n_s64(0);
        let mut s3 = vdupq_n_s64(0);
        let mut i = 0usize;
        while i + 16 <= n {
            let x0 = vld1q_s16(pa.add(i));
            let y0 = vld1q_s16(pb.add(i));
            let x1 = vld1q_s16(pa.add(i + 8));
            let y1 = vld1q_s16(pb.add(i + 8));
            s0 = vpadalq_s32(s0, vmull_s16(vget_low_s16(x0), vget_low_s16(y0)));
            s1 = vpadalq_s32(s1, vmull_high_s16(x0, y0));
            s2 = vpadalq_s32(s2, vmull_s16(vget_low_s16(x1), vget_low_s16(y1)));
            s3 = vpadalq_s32(s3, vmull_high_s16(x1, y1));
            i += 16;
        }
        let mut gesamt = vaddvq_s64(vaddq_s64(vaddq_s64(s0, s1), vaddq_s64(s2, s3)));
        while i < n {
            gesamt += (*pa.add(i) as i64) * (*pb.add(i) as i64);
            i += 1;
        }
        gesamt
    }

    /// Sechzehn Produkte je Durchlauf auf vier unabhängigen
    /// i32-Akkumulatoren.
    ///
    /// **Warum vier und nicht einer:** Die erste Fassung akkumulierte mit
    /// `vpadalq_s32` in einen einzigen i64-Vektor und war **langsamer als
    /// die Skalarfassung** (12,4 gegen 18,9 tok/s). Ursache war nicht der
    /// Rechenaufwand, sondern die serielle Abhängigkeitskette: Jede
    /// Iteration wartete auf die vorige, sodass die Latenz der
    /// Akkumulation die Laufzeit bestimmte statt des Durchsatzes der
    /// Multiplikation. Mit vier unabhängigen Ketten liegen die
    /// Multiplikationen überlappend in der Pipeline.
    ///
    /// **Sicherheit:** Es werden ausschließlich Elemente innerhalb von
    /// `w[..n]` und `x[..n]` gelesen, mit `n = min(len)`; die Schleife
    /// bricht ab, bevor ein Sechzehnerblock über das Ende ragen würde,
    /// der Rest läuft skalar.
    ///
    /// **Exaktheit:** `vmlal_s16` addiert das volle 32-Bit-Produkt (kein
    /// Sättigen) auf den Akkumulator. Die i32-Akkumulatoren werden alle
    /// `BLOCK` Elemente nach i64 ausgeräumt, bevor sie überlaufen können —
    /// die Grenze ist unten hergeleitet.
    #[inline]
    pub unsafe fn dot_neon(w: &[i8], x: &[i16]) -> i64 {
        let n = w.len().min(x.len());
        // Vier unabhaengige i32-Akkumulatoren. Ein einziger haette eine
        // serielle Abhaengigkeitskette ueber die ganze Schleife — die
        // Latenz der Akkumulation, nicht der Durchsatz der Multiplikation,
        // bestimmt dann die Laufzeit.
        let mut a0 = vdupq_n_s32(0);
        let mut a1 = vdupq_n_s32(0);
        let mut a2 = vdupq_n_s32(0);
        let mut a3 = vdupq_n_s32(0);
        let mut gesamt: i64 = 0;
        let mut i = 0usize;

        // Nach je `BLOCK` Elementen werden die i32-Akkumulatoren nach i64
        // ausgeraeumt. Grenze: je Lane hoechstens `BLOCK/4` Produkte a
        // 4,2 Mio — bei BLOCK = 1024 sind das 256 * 4,2e6 = 1,07e9 und
        // damit sicher unter i32::MAX (2,15e9).
        const BLOCK: usize = 1024;

        while i + 16 <= n {
            let block_ende = (i + BLOCK).min(n);
            while i + 16 <= block_ende {
                let w0 = vmovl_s8(vld1_s8(w.as_ptr().add(i)));
                let x0 = vld1q_s16(x.as_ptr().add(i));
                let w1 = vmovl_s8(vld1_s8(w.as_ptr().add(i + 8)));
                let x1 = vld1q_s16(x.as_ptr().add(i + 8));

                a0 = vmlal_s16(a0, vget_low_s16(w0), vget_low_s16(x0));
                a1 = vmlal_s16(a1, vget_high_s16(w0), vget_high_s16(x0));
                a2 = vmlal_s16(a2, vget_low_s16(w1), vget_low_s16(x1));
                a3 = vmlal_s16(a3, vget_high_s16(w1), vget_high_s16(x1));
                i += 16;
            }
            gesamt += summe_i32x4(a0) + summe_i32x4(a1) + summe_i32x4(a2) + summe_i32x4(a3);
            a0 = vdupq_n_s32(0);
            a1 = vdupq_n_s32(0);
            a2 = vdupq_n_s32(0);
            a3 = vdupq_n_s32(0);
        }
        gesamt += summe_i32x4(a0) + summe_i32x4(a1) + summe_i32x4(a2) + summe_i32x4(a3);

        while i < n {
            gesamt += (*w.get_unchecked(i) as i64) * (*x.get_unchecked(i) as i64);
            i += 1;
        }
        gesamt
    }

    /// Horizontale Summe eines i32-Vektors, verlustfrei nach i64.
    #[inline]
    unsafe fn summe_i32x4(v: int32x4_t) -> i64 {
        let breit = vpaddlq_s32(v); // i32x4 -> i64x2, paarweise
        vgetq_lane_s64(breit, 0) + vgetq_lane_s64(breit, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Der Schalter nimmt die skalare Fassung und aendert keine Zahl.**
    ///
    /// Auf einer vektorisierenden Uebersetzung belegt der Zaehler, dass
    /// wirklich skalar gerechnet wurde; sonst ist jeder Weg ohnehin der
    /// skalare, und der Zaehler bleibt stehen.
    #[test]
    fn der_schalter_erzwingt_die_skalare_fassung_und_aendert_keine_zahl() {
        let w: Vec<i8> = (0..2049).map(|i| ((i * 37) % 255) as u8 as i8).collect();
        let x: Vec<i16> = (0..2049)
            .map(|i| ((i * 7919) % 65536) as u16 as i16)
            .collect();
        let gewaehlt = dot_i8_i16(&w, &x);

        let vorher = erzwungen_skalar_gerechnet();
        skalar_erzwingen(true);
        let erzwungen = dot_i8_i16(&w, &x);
        let stand = skalar_erzwungen();
        skalar_erzwingen(false);

        assert!(stand, "der Schalter stand nicht");
        assert_eq!(erzwungen, gewaehlt);
        assert_eq!(erzwungen, dot_scalar(&w, &x));
        if VEKTORISIERT {
            assert!(
                erzwungen_skalar_gerechnet() > vorher,
                "der Schalter hat nicht gegriffen"
            );
        }
    }

    /// ⚑ **Der zerlegte int8-Kern ist die skalare Formel** (2026-11-18): ueber
    /// Laengen um die Grenzen von 16, 32 und `BLOCK`, die Raender von `i8`
    /// und `i16` (auch -32768 und Werte mit tiefem Byte 0x80 bis 0xFF), eine
    /// und viele Eingaben. Laeuft der Kern hier, wird belegt, dass er lief.
    #[test]
    fn der_zerlegte_kern_ist_die_skalare_formel() {
        let mut z = 0x9E37_79B9_7F4A_7C15u64;
        let mut naechste = move || {
            z ^= z << 13;
            z ^= z >> 7;
            z ^= z << 17;
            z
        };
        let raender: [i16; 8] = [i16::MIN, i16::MAX, -1, 0, 255, 256, -256, 128];
        let mut lief = false;
        for n in [
            0usize, 1, 15, 16, 17, 31, 32, 33, 100, 4095, 4096, 4097, 8200, 17408,
        ] {
            let w: Vec<i8> = (0..n)
                .map(|i| {
                    if i % 97 == 0 {
                        i8::MIN
                    } else {
                        naechste() as i8
                    }
                })
                .collect();
            let xs: Vec<Vec<i16>> = (0..9)
                .map(|k| {
                    (0..n)
                        .map(|i| {
                            if (i + k) % 13 == 0 {
                                raender[(i + k) % 8]
                            } else {
                                naechste() as i16
                            }
                        })
                        .collect()
                })
                .collect();
            let e: Vec<crate::ternaer::Eingabe<'_>> =
                xs.iter().map(|x| crate::ternaer::Eingabe::neu(x)).collect();
            for (x, ein) in xs.iter().zip(&e) {
                let soll = dot_scalar(&w, x);
                assert_eq!(int8_zeile(&w, ein), soll, "eine Eingabe, n = {n}");
                if let Some(v) = gewaehlt::int8_zeile(&w, ein.teile(n, 0).0, ein.teile(n, 0).1) {
                    assert_eq!(v, soll, "Kern direkt, n = {n}");
                    lief = true;
                }
            }
            for viele in 0..=9 {
                let mut aus = vec![0i64; viele];
                int8_zeile_viele(&w, &e[..viele], &mut aus);
                for (k, a) in aus.iter().enumerate() {
                    assert_eq!(
                        *a,
                        dot_scalar(&w, &xs[k]),
                        "{viele} Eingaben, Nummer {k}, n = {n}"
                    );
                }
            }
        }
        if VEKTORISIERT && cfg!(target_os = "macos") && gewaehlt::int8_zerlegt() {
            assert!(
                lief,
                "der zerlegte Kern lief nicht, obwohl er verfuegbar ist"
            );
        }
    }

    /// Baumreduktion, wie eine GPU sie ausfuehrt: Nachbarn paarweise
    /// addieren, bis einer uebrig ist.
    fn dot_baum(w: &[i8], x: &[i16]) -> i64 {
        let mut stufe: Vec<i64> = w
            .iter()
            .zip(x.iter())
            .map(|(a, b)| (*a as i64) * (*b as i64))
            .collect();
        while stufe.len() > 1 {
            stufe = stufe.chunks(2).map(|p| p.iter().sum()).collect();
        }
        stufe.first().copied().unwrap_or(0)
    }

    /// **Der Determinismus-Vertrag der kuenftigen GPU-Kernel, als Test.**
    ///
    /// Die Stubs in `backends/cuda.rs` und `rocm.rs` schrieben bis
    /// 2026-08-22 eine feste Summationsreihenfolge und ein Verbot von
    /// Warp-Shuffles vor. Beides ist unnoetig: Die Akkumulation laeuft
    /// exakt in i64 ohne Ueberlauf, ganzzahlige Addition ist dann
    /// assoziativ und kommutativ, und **jede** Reduktionsreihenfolge
    /// liefert dasselbe Ergebnis.
    ///
    /// Das ist keine Feinheit, sondern der Unterschied zwischen einem
    /// GPU-Kernel, der parallel reduzieren darf, und einem, der es aus
    /// einem Missverstaendnis heraus nicht tut.
    ///
    /// Faellt dieser Test, gilt der Vertrag in den Stub-Koepfen nicht
    /// mehr, und ein GPU-Kernel braeuchte wieder eine vorgeschriebene
    /// Reihenfolge.
    #[test]
    fn jede_reduktionsreihenfolge_liefert_dasselbe() {
        // Laengen bis ueber die groesste Reduktion des Projekts hinaus
        // (7B: intermediate_size 18944).
        for n in [1usize, 2, 3, 7, 64, 255, 896, 4864, 18944, 20000] {
            let w: Vec<i8> = (0..n)
                .map(|i| (((i * 37) % 255) as i8).wrapping_sub(127))
                .collect();
            let x: Vec<i16> = (0..n)
                .map(|i| (((i * 8191) % 65535) as i32 - 32767) as i16)
                .collect();

            let vorwaerts = dot_scalar(&w, &x);

            // Rueckwaerts.
            let rw: Vec<i8> = w.iter().rev().copied().collect();
            let rx: Vec<i16> = x.iter().rev().copied().collect();
            assert_eq!(
                dot_scalar(&rw, &rx),
                vorwaerts,
                "n={n}: rueckwaerts weicht ab"
            );

            // Baumreduktion, wie auf einer GPU.
            assert_eq!(
                dot_baum(&w, &x),
                vorwaerts,
                "n={n}: Baumreduktion weicht ab"
            );

            // Blockweise Teilsummen, wie bei Shared-Memory-Reduktion,
            // fuer mehrere Blockgroessen.
            for block in [32usize, 64, 256, 1024] {
                let summe: i64 = w
                    .chunks(block)
                    .zip(x.chunks(block))
                    .map(|(bw, bx)| dot_scalar(bw, bx))
                    .sum();
                assert_eq!(summe, vorwaerts, "n={n}, Block {block}: weicht ab");
            }
        }
    }

    /// **Die Bedingung, an der die Assoziativitaet haengt:** Die Summe
    /// darf i64 nicht ausschoepfen. Der Test rechnet den schlimmsten Fall
    /// aus, nicht einen zufaelligen.
    ///
    /// Wird die Aktivierung eines Tages breiter als i16 oder das Gewicht
    /// breiter als i8, faellt dieser Test, und der Determinismus-Vertrag
    /// der GPU-Kernel gehoert neu gerechnet.
    #[test]
    fn die_akkumulation_kann_nicht_ueberlaufen() {
        // Groesste Betraege der beteiligten Typen.
        let groesstes_produkt = (i8::MIN as i64).abs() * (i16::MIN as i64).abs();
        assert_eq!(groesstes_produkt, 128 * 32768);

        // Groesste Reduktionslaenge des Projekts, mit Reserve.
        let laengste_reduktion: i64 = 1 << 16; // 65 536, gegen 18 944 bei 7B
        let schlimmster_fall = groesstes_produkt * laengste_reduktion;

        assert!(
            schlimmster_fall < i64::MAX / 1000,
            "Sicherheitsabstand zu i64 ist auf {} geschrumpft",
            i64::MAX / schlimmster_fall
        );

        // Und der Vollstaendigkeit halber: Auch der Extremfall rechnet
        // sich ohne Saettigung, statt nur rechnerisch zu passen.
        let n = 4096;
        let w = vec![i8::MIN; n];
        let x = vec![i16::MIN; n];
        assert_eq!(dot_scalar(&w, &x), (n as i64) * groesstes_produkt);
    }

    /// Deterministischer PRNG — die Testsuite soll ohne
    /// Zufalls-Abhängigkeit reproduzierbar sein.
    struct Xorshift(u64);
    impl Xorshift {
        fn next(&mut self) -> u64 {
            let mut v = self.0;
            v ^= v << 13;
            v ^= v >> 7;
            v ^= v << 17;
            self.0 = v;
            v
        }
    }

    fn paar(n: usize, seed: u64) -> (Vec<i8>, Vec<i16>) {
        let mut r = Xorshift(seed);
        let w = (0..n).map(|_| (r.next() % 256) as i8).collect();
        let x = (0..n).map(|_| (r.next() % 65536) as i16).collect();
        (w, x)
    }

    #[test]
    fn dot_stimmt_mit_der_handrechnung() {
        assert_eq!(dot_i8_i16(&[1, 2, 3], &[10, 20, 30]), 10 + 40 + 90);
        assert_eq!(dot_i8_i16(&[-1, 2], &[100, -50]), -100 - 100);
        assert_eq!(dot_i8_i16(&[], &[]), 0);
    }

    /// Die tragende Eigenschaft: Skalar und vektorisiert müssen
    /// **bitgleich** sein. Bei aktivem `cpu-simd` auf aarch64 vergleicht
    /// dieser Test zwei verschiedene Implementierungen, sonst eine mit
    /// sich selbst — beides ist richtig, nur unterschiedlich scharf.
    #[test]
    fn vektorisiert_ist_bitgleich_zur_skalarfassung() {
        // Längen um die Vektorbreite herum, damit der skalare Rest
        // jedes Mal eine andere Größe hat.
        for n in [0usize, 1, 3, 7, 8, 9, 15, 16, 17, 31, 64, 127, 896, 4864] {
            for seed in [1u64, 0xdead_beef, 42] {
                let (w, x) = paar(n, seed);
                assert_eq!(
                    dot_i8_i16(&w, &x),
                    dot_scalar(&w, &x),
                    "n={} seed={}",
                    n,
                    seed
                );
            }
        }
    }

    /// ⚑ **Der ungünstigste Fall über die Leerung hinaus**: Alle Paare am
    /// Rand mit gleichem Vorzeichen, länger als `128 · 16` Elemente; ein
    /// zu spätes Leeren der i32-Lanes liefe hier über.
    #[test]
    fn der_rand_ueberlebt_jede_leerung() {
        for n in [2047usize, 2048, 2049, 4096, 8192, 65536] {
            for (a, b) in [
                (i8::MIN, i16::MIN),
                (i8::MIN, i16::MAX),
                (i8::MAX, i16::MIN),
                (i8::MAX, i16::MAX),
            ] {
                let (w, x) = (vec![a; n], vec![b; n]);
                assert_eq!(dot_i8_i16(&w, &x), dot_scalar(&w, &x), "n={n} a={a} b={b}");
            }
        }
    }

    /// ⚑ **int16 mal int16: vektorisiert ist skalar** (2026-11-15), für
    /// jede Länge von 0 bis 80 (jeder Rest neben den Sechzehnerblöcken) und
    /// für typische Breiten, mit Zufallswerten über den ganzen i16-Bereich.
    #[test]
    fn dot16_ist_bitgleich_zur_skalarfassung() {
        let lang = [127usize, 128, 129, 896, 1024, 2048, 4096];
        for n in (0usize..=80).chain(lang) {
            for seed in [1u64, 0xdead_beef, 42, 7] {
                let mut r = Xorshift(seed ^ n as u64);
                let a: Vec<i16> = (0..n).map(|_| (r.next() % 65536) as i16).collect();
                let b: Vec<i16> = (0..n).map(|_| (r.next() % 65536) as i16).collect();
                assert_eq!(
                    dot_i16_i16(&a, &b),
                    dot16_skalar(&a, &b),
                    "n={n} seed={seed}"
                );
            }
        }
    }

    /// ⚑ **Die Ränder, länger als jede i32-Summe trüge**: (-32768)² = 2^30,
    /// zwei davon sind schon 2^31. Gegenprobe im Test: Die Summe liegt weit
    /// über `i32::MAX`, ein Zwischenergebnis in i32 fiele also auf.
    #[test]
    fn dot16_uebersteht_die_raender() {
        for n in [1usize, 2, 15, 16, 17, 4096, 65536] {
            for (x, y) in [
                (i16::MIN, i16::MIN),
                (i16::MIN, i16::MAX),
                (i16::MAX, i16::MAX),
                (i16::MAX, i16::MIN),
            ] {
                let (a, b) = (vec![x; n], vec![y; n]);
                let erwartet = n as i64 * i64::from(x) * i64::from(y);
                assert_eq!(dot_i16_i16(&a, &b), erwartet, "n={n} x={x} y={y}");
                assert_eq!(dot16_skalar(&a, &b), erwartet);
            }
        }
        assert!(65536 * (1i64 << 30) > i64::from(i32::MAX));
    }

    /// Wie das `zip` der Skalarfassung: die kürzere Länge zählt.
    #[test]
    fn dot16_ungleiche_laengen_wie_zip() {
        let a: Vec<i16> = (0..40).map(|i| i * 300 - 6000).collect();
        let b: Vec<i16> = (0..23).map(|i| 1000 - i * 77).collect();
        assert_eq!(dot_i16_i16(&a, &b), dot16_skalar(&a, &b));
        assert_eq!(dot_i16_i16(&b, &a), dot16_skalar(&a[..23], &b));
    }

    /// Wer meldet, fragt die Maschine; bei NEON und AVX2 stimmt beides.
    #[test]
    fn die_maschine_und_die_uebersetzung_passen() {
        assert!(
            !laeuft_vektorisiert() || VEKTORISIERT,
            "es läuft etwas, das nicht übersetzt ist"
        );
        if cfg!(all(feature = "cpu-simd", target_arch = "aarch64")) {
            assert!(laeuft_vektorisiert());
        }
    }

    #[test]
    fn extremwerte_ueberlaufen_nicht() {
        // Der ungünstigste Fall: alle Produkte maximal und gleiches
        // Vorzeichen.
        let n = 4864;
        let w = vec![i8::MAX; n];
        let x = vec![i16::MAX; n];
        let erwartet = (i8::MAX as i64) * (i16::MAX as i64) * n as i64;
        assert_eq!(dot_i8_i16(&w, &x), erwartet);

        let w_min = vec![i8::MIN; n];
        assert_eq!(
            dot_i8_i16(&w_min, &x),
            (i8::MIN as i64) * (i16::MAX as i64) * n as i64
        );
    }

    #[test]
    fn ungleiche_laengen_verhalten_sich_wie_zip() {
        let w = [1i8, 2, 3, 4, 5];
        let x = [10i16, 20, 30];
        assert_eq!(dot_i8_i16(&w, &x), 10 + 40 + 90);
        assert_eq!(dot_i8_i16(&w[..2], &x), 10 + 40);
    }

    /// ⚑ **Der gebuendelte AVX2-Kern ist die skalare Summe**, fuer jede Zahl
    /// von Eingaben (acht, vier, einzeln), Laengen mit Rest und die Raender
    /// von i8 und i16 (2026-12-25).
    #[cfg(all(feature = "cpu-simd", target_arch = "x86_64"))]
    #[test]
    fn der_gebuendelte_avx2_kern_ist_die_skalare_summe() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        for n in [1usize, 15, 16, 17, 100, 2048, 4096 + 7] {
            let mut w: Vec<i8> = (0..n).map(|i| ((i * 37 + 11) % 256) as u8 as i8).collect();
            w[0] = i8::MIN;
            let xs: Vec<Vec<i16>> = (0..19)
                .map(|k| match k {
                    0 => vec![i16::MIN; n],
                    1 => vec![i16::MAX; n],
                    _ => (0..n).map(|i| ((i * 7919 + k * 104729) % 65536) as u16 as i16).collect(),
                })
                .collect();
            for anzahl in [1usize, 3, 4, 5, 8, 9, 12, 19] {
                let es: Vec<crate::ternaer::Eingabe<'_>> = xs[..anzahl].iter().map(|x| crate::ternaer::Eingabe::roh(x)).collect();
                let mut aus = vec![0i64; anzahl];
                int8_zeile_viele(&w, &es, &mut aus);
                for (k, x) in xs[..anzahl].iter().enumerate() {
                    assert_eq!(aus[k], dot_scalar(&w, x), "n {n}, {anzahl} Eingaben, Eingabe {k}");
                }
            }
        }
    }
}
