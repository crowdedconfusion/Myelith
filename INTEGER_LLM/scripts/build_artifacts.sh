#!/usr/bin/env bash
# Fuehrt Kalibrierung und Export in einem Lauf aus: models/ -> artifacts/.
# Voraussetzung: Quellmodell liegt bereits unter models/ (siehe fetch_model.sh).
# Artefakte landen unter artifacts/<modell>/ (calibrate/src/paths.py,
# ueberschreibbar per INTEGER_LLM_ARTIFACTS_DIR wie auf der Rust-Seite).

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
. "${REPO_ROOT}/scripts/nixos_bibliotheken.sh"  # unter NixOS: Bibliotheken von nix-ld fuer die pip-Raeder
cd "${REPO_ROOT}"

# ⛔️ **Erst den Interpreter suchen, dann rechnen.**
#
# 📌 Hier stand blankes `python3`. Auf einem frischen Klon ist das der
# Interpreter des Systems, und der hat kein `torch`: Der Lauf endete in
# einem nackten `ModuleNotFoundError`, aus dem niemand ablesen kann, dass
# eine Umgebung fehlt. **Eine Voraussetzung, die erst beim Absturz
# sichtbar wird, ist keine Voraussetzung, sondern eine Falle.**
PY_KANDIDATEN="${PYTHON:-} calibrate/.venv/bin/python3 python3"
PY=""
for K in ${PY_KANDIDATEN}; do
    if [ -n "${K}" ] && command -v "${K}" >/dev/null 2>&1 \
        && "${K}" -c "import torch, transformers" >/dev/null 2>&1; then
        PY="${K}"
        break
    fi
done

if [ -z "${PY}" ]; then
    cat >&2 <<'FEHLT'
[build_artifacts] FEHLER: kein Python mit torch und transformers gefunden.

Gesucht wurde in dieser Reihenfolge:
  $PYTHON, calibrate/.venv/bin/python3, python3

Die Umgebung entsteht so (sie braucht Netz und einige Gigabyte):
  cd INTEGER_LLM/calibrate
  uv venv --python 3.12 .venv
  uv pip install --python .venv/bin/python3 -r requirements.txt

⚑ Fuer den Artefaktbau ist das unvermeidlich: Die Gewichte kommen als
  Gleitkomma-Tensoren, und die liest das Oekosystem von torch. Der
  **Betrieb** der fertigen Artefakte braucht davon nichts.
FEHLT
    exit 1
fi

echo "[build_artifacts] Interpreter: ${PY}"

# ⚑ **Im Terminal wird gefragt, bevor ein Messobjekt ueberschrieben wird.**
#   Der Lauf rechnet eine Stunde; Skripte ohne Terminal (Bezug im Klienten)
#   haben das Modell ausdruecklich bestellt und werden nicht aufgehalten.
ZIEL="${INTEGER_LLM_ARTIFACTS_DIR:-artifacts}/${INTEGER_LLM_MODEL:-}"
if [ -t 0 ] && [ -n "${INTEGER_LLM_MODEL:-}" ] && [ -f "${ZIEL}/model_config.json" ]; then
    printf '[build_artifacts] %s liegt schon da und wird ueberschrieben. Weiter? [j/N] ' "${ZIEL}"
    read -r ANTWORT
    case "${ANTWORT}" in
        j|J) ;;
        *) echo "[build_artifacts] Nichts geaendert."; exit 1 ;;
    esac
fi

# ⚑ **Der WikiText-2-Testsplit gehoert zur Kalibrierung** (Fund 553): Die
#   Aktivierungsskalen entstehen aus ihm, und im Repositorium liegt er
#   nicht. Fehlt er, wird er geholt und gegen seine Pruefsumme geprueft;
#   ohne ihn bricht die Kalibrierung ab.
WIKITEXT="${REPO_ROOT}/../BENCHMARKS/Inferenz/datasets/wikitext2_test.txt"
if [ ! -f "${WIKITEXT}" ] && [ -z "${INTEGER_LLM_OHNE_WIKITEXT:-}" ]; then
    echo "[build_artifacts] WikiText-2-Testsplit fehlt, er wird geholt"
    "${PY}" "${REPO_ROOT}/../BENCHMARKS/Inferenz/wikitext_common.py"
fi
echo "[build_artifacts] Starte Kalibrierungs- und Export-Workflow ..."
"${PY}" -m calibrate.src.main

echo "[build_artifacts] Fertig. Artefakte liegen unter artifacts/ (siehe artifacts/README.md)."
