#!/usr/bin/env bash
# Konformitäts-Prüflauf: validiert alle Golden Vectors gegen ein Backend.
#
# Usage:
#   ./run.sh [backend]
#
# backend = Cargo-Feature des zu zertifizierenden Backends:
#           "reference" (default, goldener Standard), "cpu-simd",
#           "metal", "cuda", "rocm".
#
# "metal" rechnet die gebuendelten Matrizen der Vorbereitung auf der GPU
# und alles andere ueber cpu-simd. Der Lauf erzwingt die GPU fuer jede
# Buendelung (MYL_METAL_AB=1) und wird abgelehnt, wenn sie dabei nicht
# gerechnet hat: Sonst bestaende die CPU unter dem Namen der GPU.
#
# "cuda" und "rocm" rechnen dieselben Buendel auf Karten von NVIDIA bzw.
# AMD (kernels/src/ressourcen/beschleunigt/), auf allen Karten, die ihre Selbstpruefung
# bestehen. Der Lauf erzwingt die Karten (MYL_GPU_AB=1) und wird
# abgelehnt, wenn sie dabei nicht gerechnet haben.
#
# Nicht jedes davon laeuft ueberall. Der Pruefstand lehnt ein Backend ab
# (Exit 2), das auf DIESER Uebersetzung keinen eigenen Rechenpfad hat:
#   - "cuda"/"rocm" auf jeder Maschine ohne gepruefte Karte (Fund 33)
#   - "cpu-simd" auf jedem Ziel ausser aarch64, weil kernels/src/dot.rs
#     bisher nur eine NEON-Fassung hat (Fund 34)
# Massgeblich ist kernels/src/rechenpfad.rs, nicht diese Liste.
#
# Bis 2026-08-19 wurde der Parameter nur ausgegeben und dann ignoriert:
# beide cargo-Aufrufe standen fest auf `--features reference`. Damit
# konnte der Prüflauf ausschliesslich sich selbst zertifizieren — genau
# das, wofuer er nicht da ist. Ein fremdes Backend gilt als konform, wenn
# es alle Vektoren bitgleich reproduziert; dafuer muss es auch laufen.
#
# Exit 0 = alle Vektoren bestanden, Exit 1 = mindestens einer fehlgeschlagen.

# ⚑ **Auch mit `sh` aufgerufen läuft es unter bash.** Auf Debian und Ubuntu ist
#   `sh` die dash und kennt `pipefail` nicht; auf dem Mac fiel das nie auf
#   (`karten-pruefen.sh` ruft dieses Skript mit `sh`).
if [ -z "${BASH_VERSION:-}" ]; then
    exec bash "$0" "$@"
fi

set -euo pipefail

BACKEND="${1:-reference}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
VECTORS_DIR="${SCRIPT_DIR}/vectors"
PROJECT_ROOT="${SCRIPT_DIR}/.."
KERNELS_DIR="${PROJECT_ROOT}/kernels"
RUNTIME_DIR="${PROJECT_ROOT}/runtime"
ARTIFACT_DIR="${PROJECT_ROOT}/artifacts/sparrow-0.6b-int8"

TOTAL=0
PASSED=0
FAILED=0

if [ "${BACKEND}" = "metal" ]; then
    export MYL_METAL_AB=1
fi
if [ "${BACKEND}" = "cuda" ] || [ "${BACKEND}" = "rocm" ]; then
    export MYL_GPU_AB=1
fi

echo "=== Konformitäts-Prüflauf ==="
echo "Backend: ${BACKEND}"
echo "Vektoren: ${VECTORS_DIR}"
echo ""

# ── Hat das Backend überhaupt einen Rechenpfad? ────────────────────
#
# FUND (2026-08-22): `run.sh cuda` meldete auf einem Mac ohne NVIDIA-
# Hardware 30/30 bestanden. Die Features in kernels/Cargo.toml sind alle
# leer und schalten nur, ob backends/cuda.rs uebersetzt wird; der
# Rechenpfad kennt keine cuda-Weiche, und golden_runner verwarf den
# Backend-Namen. Der Prueflauf zertifizierte also die Referenz unter
# fremdem Namen.
#
# Das ist derselbe Fehler, den der Kopf dieser Datei fuer behoben
# erklaert. Die damalige Behebung reichte den Parameter in den
# cargo-Aufruf; da er die Rechnung nie erreichte, blieb die
# Selbstzertifizierung und trug nur ein besseres Etikett.
#
# Deshalb EINE Probe vorweg, mit sichtbarer Fehlerausgabe. Im Prueflauf
# darunter geht stderr nach /dev/null, damit die Vektorliste lesbar
# bleibt; die Ablehnung waere dort unsichtbar und der Lauf endete mit
# 0/30 ohne Begruendung.
PROBE="${VECTORS_DIR}/op"
PROBE=$(ls "${PROBE}"/*.golden.json 2>/dev/null | head -1)
if [ -n "${PROBE}" ]; then
    if ! cargo run --manifest-path "${KERNELS_DIR}/Cargo.toml" \
            --bin golden_runner --no-default-features --features "${BACKEND}" --quiet -- \
            "${PROBE}" "${BACKEND}" >/dev/null; then
        echo ""
        echo "=== Prueflauf abgelehnt ==="
        exit 2
    fi
fi

# ── Op-Level: golden_runner (kernels-Crate) ────────────────────────
echo "--- Op-Level ---"
if [ -d "${VECTORS_DIR}/op" ]; then
    for f in "${VECTORS_DIR}/op"/*.golden.json; do
        [ -f "$f" ] || continue
        TOTAL=$((TOTAL + 1))
        NAME=$(basename "$f" .golden.json)
        if cargo run --manifest-path "${KERNELS_DIR}/Cargo.toml" \
                --bin golden_runner --no-default-features --features "${BACKEND}" --quiet -- \
                "$f" "$BACKEND" 2>/dev/null | grep -q "^PASS:"; then
            PASSED=$((PASSED + 1))
            echo "  PASS: ${NAME}"
        else
            FAILED=$((FAILED + 1))
            echo "  FAIL: ${NAME}"
        fi
    done
fi

# ── Trainings-Level: derselbe Starter, anderer Pruefer ─────────────
#
# Fuenf Kerne, die bis zum 2026-09-04 kein Vektor deckte. Drei der acht
# Rueckwaertskerne rechneten falsch, und der Prueflauf, der 33 von 33
# meldete, hat keinen von ihnen je gerechnet.
echo ""
echo "--- Trainings-Level ---"
if [ -d "${VECTORS_DIR}/training" ]; then
    for f in "${VECTORS_DIR}/training"/*.golden.json; do
        [ -f "$f" ] || continue
        TOTAL=$((TOTAL + 1))
        NAME=$(basename "$f" .golden.json)
        if cargo run --manifest-path "${KERNELS_DIR}/Cargo.toml" \
                --bin golden_runner --no-default-features --features "${BACKEND}" --quiet -- \
                "$f" "$BACKEND" 2>/dev/null | grep -q "^PASS:"; then
            PASSED=$((PASSED + 1))
            echo "  PASS: ${NAME}"
        else
            FAILED=$((FAILED + 1))
            echo "  FAIL: ${NAME}"
        fi
    done
fi

# ── MoE: der Routingpfad (Fund 180) ────────────────────────────────
#
# route_top_k und mische_experten waren bis zum 2026-09-05 nirgends
# gegen ein festes Soll geprueft. Das ist der Pfad, der entscheidet,
# WELCHE Experten rechnen; zwei Knoten, die verschieden routen, rechnen
# verschiedene Netze.
echo ""
echo "--- MoE-Level ---"
if [ -d "${VECTORS_DIR}/moe" ]; then
    for f in "${VECTORS_DIR}/moe"/*.golden.json; do
        [ -f "$f" ] || continue
        TOTAL=$((TOTAL + 1))
        NAME=$(basename "$f" .golden.json)
        if cargo run --manifest-path "${KERNELS_DIR}/Cargo.toml" \
                --bin golden_runner --no-default-features --features "${BACKEND}" --quiet -- \
                "$f" "$BACKEND" 2>/dev/null | grep -q "^PASS:"; then
            PASSED=$((PASSED + 1))
            echo "  PASS: ${NAME}"
        else
            FAILED=$((FAILED + 1))
            echo "  FAIL: ${NAME}"
        fi
    done
fi

# ── Ternaer-Level: derselbe Starter, anderer Pruefer ───────────────
#
# Der ternaere Kern, die Hadamard-Drehung, das Packen und die Ableitung
# eines ternaeren Gewichts aus dem Master. Bis zum 2026-10-05 lokal
# bitgleich gemessen, aber gegen kein festes Soll; die Sollwerte rechnet
# eine getrennte Umsetzung (`ternaer_erzeugen.py`).
#
# Anders als die Gruppen davor bricht ein FEHLENDES Verzeichnis den Lauf:
# Ein stilles Ueberspringen saehe aus wie ein bestandener Lauf mit
# weniger Vektoren.
echo ""
echo "--- Ternaer-Level ---"
if [ ! -d "${VECTORS_DIR}/ternaer" ]; then
    echo "  FEHLER: ${VECTORS_DIR}/ternaer fehlt"
    exit 2
fi
for f in "${VECTORS_DIR}/ternaer"/*.golden.json; do
    [ -f "$f" ] || continue
    TOTAL=$((TOTAL + 1))
    NAME=$(basename "$f" .golden.json)
    if cargo run --manifest-path "${KERNELS_DIR}/Cargo.toml" \
            --bin golden_runner --no-default-features --features "${BACKEND}" --quiet -- \
            "$f" "$BACKEND" 2>/dev/null | grep -q "^PASS:"; then
        PASSED=$((PASSED + 1))
        echo "  PASS: ${NAME}"
    else
        FAILED=$((FAILED + 1))
        echo "  FAIL: ${NAME}"
    fi
done

# ── Vierbit-Level: derselbe Starter, anderer Pruefer ──────────────
#
# Das Vierbitformat der Experten (seit dem 2026-10-16): die lineare Schicht
# ueber gepackten Gewichten und das Packen, gegen Sollwerte aus einer
# getrennten Umsetzung (`vierbit_erzeugen.py`). Ein fehlendes Verzeichnis
# bricht den Lauf, wie beim ternaeren.
echo ""
echo "--- Vierbit-Level ---"
if [ ! -d "${VECTORS_DIR}/vierbit" ]; then
    echo "  FEHLER: ${VECTORS_DIR}/vierbit fehlt"
    exit 2
fi
# ⚑ `linear_vierbit` rechnet auch als Buendel ueber die Weiche der
# Rechenwerke. Mit "metal", "cuda" oder "rocm" muss dabei das Rechenwerk
# gerechnet haben, sonst zaehlt der Vektor als FAIL (Fund 33).
for f in "${VECTORS_DIR}/vierbit"/*.golden.json; do
    [ -f "$f" ] || continue
    TOTAL=$((TOTAL + 1))
    NAME=$(basename "$f" .golden.json)
    AUSGABE=$(cargo run --manifest-path "${KERNELS_DIR}/Cargo.toml" \
            --bin golden_runner --no-default-features --features "${BACKEND}" --quiet -- \
            "$f" "$BACKEND" 2>/dev/null)
    GERECHNET=1
    if [ "${NAME}" = "linear_vierbit" ]; then
        case "${BACKEND}" in
            metal) GERECHNET=$(printf '%s\n' "$AUSGABE" | sed -n 's/^metal_buendel_auf_der_gpu \([0-9][0-9]*\)$/\1/p') ;;
            cuda|rocm) GERECHNET=$(printf '%s\n' "$AUSGABE" | sed -n 's/^karten_buendel_auf_der_gpu \([0-9][0-9]*\)$/\1/p') ;;
        esac
    fi
    if printf '%s\n' "$AUSGABE" | grep -q "^PASS:" && [ -n "${GERECHNET}" ] && [ "${GERECHNET}" -gt 0 ]; then
        PASSED=$((PASSED + 1))
        echo "  PASS: ${NAME}"
    elif printf '%s\n' "$AUSGABE" | grep -q "^PASS:"; then
        FAILED=$((FAILED + 1))
        echo "  FAIL: ${NAME} (das Rechenwerk ${BACKEND} hat nicht gerechnet)"
    else
        FAILED=$((FAILED + 1))
        echo "  FAIL: ${NAME}"
    fi
done

# ── Layer + E2E: golden_model Batch-Modus (runtime-Crate) ──────────
echo ""
echo "--- Layer + E2E ---"
if [ -d "${ARTIFACT_DIR}" ]; then
    TOTAL_BEFORE=$TOTAL
    PASSED_BEFORE=$PASSED

    OUTPUT=$(cargo run --manifest-path "${RUNTIME_DIR}/Cargo.toml" \
        --bin golden_model --no-default-features --features "${BACKEND}" --quiet -- \
        "$ARTIFACT_DIR" --batch "$VECTORS_DIR" 2>/dev/null) || true

    while IFS= read -r line; do
        case "$line" in
            *"PASS:"*)
                TOTAL=$((TOTAL + 1))
                PASSED=$((PASSED + 1))
                echo "  ${line}"
                ;;
            *"FAIL:"*)
                TOTAL=$((TOTAL + 1))
                FAILED=$((FAILED + 1))
                echo "  ${line}"
                ;;
        esac
    done <<< "$OUTPUT"

    # ⚑ Metal: Hat die GPU gerechnet? Die E2E-Vektoren mit mehr als einem
    # Prompt-Token laufen durch die gebuendelte Vorbereitung, und dort
    # muss die GPU mindestens einmal gerechnet haben.
    if [ "${BACKEND}" = "metal" ]; then
        GPU=$(printf '%s\n' "$OUTPUT" | sed -n 's/^metal_buendel_auf_der_gpu \([0-9][0-9]*\)$/\1/p')
        echo "  Metal: ${GPU:-keine Angabe} Buendelungen auf der GPU"
        if [ -z "${GPU}" ] || [ "${GPU}" -eq 0 ]; then
            echo ""
            echo "=== Prueflauf abgelehnt: die GPU hat nicht gerechnet ==="
            exit 2
        fi
    fi
    # ⚑ Dasselbe fuer die Steckkarten.
    if [ "${BACKEND}" = "cuda" ] || [ "${BACKEND}" = "rocm" ]; then
        KARTE=$(printf '%s\n' "$OUTPUT" | sed -n 's/^karten_buendel_auf_der_gpu \([0-9][0-9]*\)$/\1/p')
        echo "  ${BACKEND}: ${KARTE:-keine Angabe} Buendelungen auf den Karten"
        if [ -z "${KARTE}" ] || [ "${KARTE}" -eq 0 ]; then
            echo ""
            echo "=== Prueflauf abgelehnt: keine Karte hat gerechnet ==="
            exit 2
        fi
    fi
else
    echo "  SKIP: Artefakte nicht vorhanden (${ARTIFACT_DIR})"
    echo "  Layer/E2E-Vektoren benötigen kalibrierte Modell-Artefakte."
fi

# ── Zusammenfassung ────────────────────────────────────────────────
echo ""
echo "=== Ergebnis: ${PASSED}/${TOTAL} bestanden, ${FAILED} fehlgeschlagen ==="

if [ "$FAILED" -gt 0 ]; then
    exit 1
fi
exit 0
