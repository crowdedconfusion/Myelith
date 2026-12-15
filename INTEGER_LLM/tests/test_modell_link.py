#!/usr/bin/env python3
"""
**Der Link auf Hugging Face im Bauskript** (`tools/modell_bauen.py`,
`repo_aus_link`).

Die Konsole (`/build artifact`) reicht den Link unveraendert durch; das
Bauskript ist die einzige Stelle, die ihn liest. Diese Probe haelt fest, was
als Modell gilt (mit und ohne Revision im Pfad) und was abgelehnt wird
(fremde Seite, Datensatz, Space, ein Pfad hinter dem Modell, der keine
Revision nennt).

    INTEGER_LLM/calibrate/.venv/bin/python3 INTEGER_LLM/tests/test_modell_link.py
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import modell_bauen as mb  # noqa: E402

GUT = {
    "https://huggingface.co/Qwen/Qwen3.8-Flash-Next": ("Qwen/Qwen3.8-Flash-Next", ""),
    "huggingface.co/Qwen/Qwen3-4B/tree/main": ("Qwen/Qwen3-4B", "main"),
    "https://hf.co/Qwen/Qwen3-0.6B/commit/c1899de289a0": ("Qwen/Qwen3-0.6B", "c1899de289a0"),
    "https://huggingface.co/Qwen/Qwen3-4B/blob/abc/config.json": ("Qwen/Qwen3-4B", "abc"),
    "https://huggingface.co/Qwen/Qwen3-4B?library=transformers": ("Qwen/Qwen3-4B", ""),
    "  https://www.huggingface.co/Qwen/Qwen3-4B/  ": ("Qwen/Qwen3-4B", ""),
    "Qwen/Qwen3-4B": ("Qwen/Qwen3-4B", ""),
    # ⚑ **Jeder Anbieter** (Festlegung des Projektinhabers, 2026-10-21):
    #   Gewichte anderer Organisationen sind lokal zugelassen.
    "https://huggingface.co/unsloth/Qwen3.8-27B": ("unsloth/Qwen3.8-27B", ""),
    "https://huggingface.co/mistralai/Mistral-Small-3.2-24B-Instruct-2506/tree/main": ("mistralai/Mistral-Small-3.2-24B-Instruct-2506", "main"),
}

# ⚑ **Projektmodell ist nur, was model_configs.py unter genau diesem
#   Repositorium fuehrt.** Alles andere wird privat gebaut, auch eine Kopie
#   eines Projektmodells bei einem anderen Anbieter; ins Netz kommt es nur
#   ueber die Netzliste.
PROJEKT = {
    "Qwen/Qwen3-0.6B": True,
    "unsloth/Qwen3.8-27B": False,
    "someone/Qwen3-0.6B": False,
}

SCHLECHT = [
    "https://github.com/Qwen/Qwen3",
    "https://huggingface.co/datasets/Salesforce/wikitext",
    "https://huggingface.co/spaces/a/b",
    "https://huggingface.co/Qwen",
    "https://huggingface.co/Qwen/Qwen3-4B/discussions",
    "",
]


def wiederaufnahme_pruefen() -> int:
    """Ein abgebrochener Bau setzt nur ueber seinem eigenen, kalibrierten und
    nirgends eingetragenen int8 fort (`modell_bauen.wiederaufnahme`)."""
    import json
    import os
    import tempfile
    from pathlib import Path
    fehler = 0
    alt = (mb.ARTEFAKTE, mb.KATALOG_LOKAL)
    with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR")) as d:
        mb.ARTEFAKTE = Path(d) / "artifacts"
        mb.KATALOG_LOKAL = Path(d) / "KATALOG.lokal.json"
        try:
            (mb.ARTEFAKTE / "probe-1b-int8").mkdir(parents=True)
            faelle = [("ohne theta_v", False)]
            ergebnis = [mb.wiederaufnahme("probe-1b-int4", "probe-1b-int8", True)]
            (mb.ARTEFAKTE / "probe-1b-int8" / "theta_v.json").write_text("{}")
            faelle.append(("kalibriert, Ziel fehlt", True))
            ergebnis.append(mb.wiederaufnahme("probe-1b-int4", "probe-1b-int8", True))
            (mb.ARTEFAKTE / "probe-1b-int4").mkdir()
            faelle.append(("Ziel schon da", False))
            ergebnis.append(mb.wiederaufnahme("probe-1b-int4", "probe-1b-int8", True))
            mb.KATALOG_LOKAL.write_text(json.dumps({"probe-1b-int8": {}}))
            faelle.append(("int8 eingetragen, ohne vier Bit", False))
            ergebnis.append(mb.wiederaufnahme("probe-1b-int8", "probe-1b-int8", False))
            (mb.ARTEFAKTE / "probe-1b-int4").rmdir()
            faelle.append(("int8 eingetragen, vier Bit fehlt", True))
            ergebnis.append(mb.wiederaufnahme("probe-1b-int4", "probe-1b-int8", True))
        finally:
            mb.ARTEFAKTE, mb.KATALOG_LOKAL = alt
    for (fall, soll), ist in zip(faelle, ergebnis, strict=True):
        if ist != soll:
            print(f"[modell_link] FEHLER: Wiederaufnahme {fall}: {ist}, erwartet {soll}")
            fehler += 1
    return fehler


def main() -> int:
    fehler = 0
    for link, soll in GUT.items():
        ist = mb.repo_aus_link(link)
        if ist != soll:
            print(f"[modell_link] FEHLER: {link!r} gab {ist}, erwartet {soll}")
            fehler += 1
    for repo, soll in PROJEKT.items():
        if bool(mb.projektschluessel(repo)) != soll:
            print(f"[modell_link] FEHLER: {repo} als Projektmodell {not soll}, erwartet {soll}")
            fehler += 1
    for link in SCHLECHT:
        try:
            mb.repo_aus_link(link)
            print(f"[modell_link] FEHLER: {link!r} wurde nicht abgelehnt")
            fehler += 1
        except SystemExit:
            pass
    fehler += wiederaufnahme_pruefen()
    if fehler:
        print(f"[modell_link] FEHLGESCHLAGEN ({fehler})")
        return 1
    print(f"[modell_link] ⚑ BESTANDEN ({len(GUT)} gelesen, {len(SCHLECHT)} abgelehnt)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
