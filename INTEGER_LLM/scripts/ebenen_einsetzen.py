#!/usr/bin/env python3
"""Setzt die Ebenen A bis B eines Spenderartefakts in ein Basisartefakt ein.

    python3 INTEGER_LLM/scripts/ebenen_einsetzen.py <basis> <spender> <ziel> --ebenen A-B

Das Ziel ist die Basis, nur die Tensoren der Ebenen A bis B (Namen
`model_layers_<i>_...`) kommen mit Manifesteintrag und Dateien vom Spender.
Alle Gewichtsdateien werden als Hardlinks uebernommen (das Ziel belegt kaum
Platz), die Dateien ausserhalb des Manifests (Konfiguration, Tafeln,
Wortschatz) von der Basis. `weights_manifest.json` und der `weights_hash` in
`theta_v.json` werden neu geschrieben, wie es `stand_ins_artefakt` tut.

⚑ Wozu: Nach einem Training ueber die oberen Ebenen muss die Kette in zwei
Stufen nur diese Ebenen neu rastern (`build_vierbit.sh` mit `VIERBIT_EBENEN`);
die uebrigen Ebenen sind dieselben wie im vorhandenen Vierbitartefakt. Die
Kalibrierung einer Ebene haengt nur an ihren Eingaben, und die kommen aus den
unveraenderten Ebenen darunter.

Kein Rechenpfad: Es werden nur Dateien verknuepft und Manifeste verbunden.
"""

import argparse
import hashlib
import json
import os
import re
import sys
from pathlib import Path

EBENE = re.compile(r"^model_layers_(\d+)_")


def verknuepfen(quelle: Path, ziel: Path) -> None:
    if ziel.exists():
        ziel.unlink()
    os.link(quelle, ziel)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("basis", type=Path)
    ap.add_argument("spender", type=Path)
    ap.add_argument("ziel", type=Path)
    ap.add_argument("--ebenen", required=True, help="A-B, beide eingeschlossen")
    ap.add_argument("--nur-experten", type=Path, help="Expertenkarte (expertenkarte.py): aus den Ebenen A-B nur die dort ausgewaehlten Experten")
    a = ap.parse_args()
    m = re.fullmatch(r"(\d+)-(\d+)", a.ebenen)
    if not m or int(m[1]) > int(m[2]):
        print(f"--ebenen {a.ebenen}: erwartet A-B mit A <= B", file=sys.stderr)
        return 2
    von, bis = int(m[1]), int(m[2])
    if a.ziel.exists():
        print(f"{a.ziel} gibt es schon", file=sys.stderr)
        return 1
    basis = json.loads((a.basis / "weights_manifest.json").read_text())
    spender = json.loads((a.spender / "weights_manifest.json").read_text())
    auswahl = None
    if a.nur_experten:
        karte = json.loads(a.nur_experten.read_text())
        auswahl = {int(e): set(v["auswahl"]) for e, v in karte["ebenen"].items()}
    EXPERTE = re.compile(r"^model_layers_(\d+)_mlp_experts_(\d+)_")

    def im_bereich(name: str) -> bool:
        e = EBENE.match(name)
        if not (bool(e) and von <= int(e[1]) <= bis):
            return False
        if auswahl is None:
            return True
        # ⚑ Expertengenau (Expertentraining): nur die ausgewaehlten Experten
        #   vom Spender, alles andere der Ebene von der Basis.
        x = EXPERTE.match(name)
        return bool(x) and int(x[2]) in auswahl.get(int(x[1]), set())
    fehlend = sorted(n for n in basis if im_bereich(n) and n not in spender)
    neu = sorted(n for n in spender if im_bereich(n) and n not in basis)
    if fehlend or neu:
        print(f"die Tensoren der Ebenen {von}-{bis} passen nicht zusammen: dem Spender fehlen {fehlend[:3]}, "
              f"die Basis kennt nicht {neu[:3]}", file=sys.stderr)
        return 1
    a.ziel.mkdir(parents=True)
    dateifelder = ("file", "shifts_file", "codes_file", "gitter_file")
    manifest = {}
    aus_spender = 0
    for name, eintrag in basis.items():
        herkunft, e = (a.spender, spender[name]) if im_bereich(name) else (a.basis, eintrag)
        aus_spender += herkunft is a.spender
        manifest[name] = e
    # Jede Datei, auf die ein Eintrag zeigt, von ihrer Herkunft verknuepfen;
    # Vierbitdateien (`.codes.bin`, `.gitter.bin`) haengen am Stamm der Datei.
    verknuepft = set()
    for name, e in manifest.items():
        herkunft = a.spender if im_bereich(name) else a.basis
        dateien = [e[f] for f in dateifelder if isinstance(e.get(f), str)]
        for d in list(dateien):
            for endung in (".codes.bin", ".gitter.bin"):
                stamm = d[: -len(".bin")] if d.endswith(".bin") else d
                if (herkunft / (stamm + endung)).exists():
                    dateien.append(stamm + endung)
        for d in dateien:
            if d not in verknuepft:
                verknuepfen(herkunft / d, a.ziel / d)
                verknuepft.add(d)
    # Die uebrigen Dateien der Basis (Konfiguration, Tafeln, Wortschatz, nicht
    # gelistete Gewichtsdateien wie die Tafeln der Drehung).
    for d in os.listdir(a.basis):
        if d in verknuepft or d in ("weights_manifest.json", "theta_v.json") or (a.basis / d).is_dir():
            continue
        if im_bereich(d) and (a.spender / d).exists():
            verknuepfen(a.spender / d, a.ziel / d)
        else:
            verknuepfen(a.basis / d, a.ziel / d)
    roh = json.dumps(manifest, indent=1, sort_keys=True).encode()
    (a.ziel / "weights_manifest.json").write_bytes(roh)
    theta = json.loads((a.basis / "theta_v.json").read_text())
    theta["weights_hash"] = hashlib.sha256(roh).hexdigest()
    (a.ziel / "theta_v.json").write_text(json.dumps(theta, indent=1, sort_keys=True))
    print(f"[ebenen_einsetzen] {aus_spender} Tensoren der Ebenen {von}-{bis} vom Spender, "
          f"{len(manifest) - aus_spender} von der Basis -> {a.ziel}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
