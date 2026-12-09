#!/usr/bin/env python3
"""Prueft `COMPLIANCE/kryptoinventar.json` gegen den Baum: jede Stelle mit
klassischer asymmetrischer Kryptografie steht im Inventar, und jeder Eintrag
hat noch eine Stelle.

Aufruf: `python3 COMPLIANCE/werkzeuge/kryptoinventar.py [--liste | --selbsttest]`

## ⚑ Warum eine Probe

Faellt ein Verfahren (Kurven, Pairings), muss feststehen, wo es steckt,
was es schuetzt, was es stuetzt und wo der Schalter liegt. Eine Liste von
Hand veraltet mit der naechsten Abhaengigkeit, die eine Kurve mitbringt.
Diese Probe sucht die Stellen im Baum und wird rot,
- wenn eine Datei ein klassisches Verfahren benutzt und kein Eintrag sie
  nennt (neue Stelle ohne Zweck, Stuetze und Kennzeichen);
- wenn ein Eintrag eine Datei nennt, die das Verfahren nicht mehr benutzt
  oder nicht mehr gibt (das Inventar luegt);
- wenn das Kennzeichen eines Eintrags (das Feld oder die Konstante, an der
  ein Wechsel des Verfahrens haengt) im Code nicht mehr steht.

## Was als Benutzung zaehlt

- Rust: ein Pfad in eine Kurvenbibliothek (`blst::`, `ed25519_dalek::`,
  `x25519_dalek::`, `curve25519_dalek::`, `k256::` ...) oder
  `libp2p::identity`, ausserhalb von Zeilenkommentaren;
- Manifeste: eine direkte Abhaengigkeit auf eine solche Bibliothek, dazu
  libp2p mit Noise oder QUIC;
- Skripte: Signieren oder Pruefen von Commits mit SSH-Schluesseln.

Erwaehnungen in Kommentaren und Dokumenten zaehlen nicht. Vorraete und
Fuzz-Kisten bleiben draussen; gesucht wird nur in Dateien, die git kennt.

## ⚠️ Was sie nicht leistet

Sie sieht nur, was durch diese Muster geht. Eine Kurve hinter einer
fremden Kiste, die keiner dieser Namen traegt, sieht `cargo deny` und
`NOTICES.md`, nicht sie.
"""

import json
import pathlib
import re
import subprocess
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[2]
INVENTAR = "COMPLIANCE/kryptoinventar.json"

KURVEN = r"blst|ed25519_dalek|x25519_dalek|curve25519_dalek|k256|p256|p384|rsa|secp256k1|schnorrkel|ed25519"
RUST = re.compile(rf"\b({KURVEN})::|\blibp2p::identity\b")
MANIFEST = re.compile(
    r"^\s*(blst|ed25519-dalek|x25519-dalek|curve25519-dalek|k256|p256|p384|rsa|secp256k1|schnorrkel|ed25519)\s*=",
    re.M)
LIBP2P = re.compile(r'^\s*libp2p\s*=.*"(noise|quic|tls)"', re.M)
SKRIPT = re.compile(r"verify-commit|commit\s+-S\b|ssh-keygen\s+-Y")
DRAUSSEN = ("SYSTEM/crates-vorrat/", "SYSTEM/werkzeug-vorrat/", "SYSTEM/crates-lager/")


def dateien(wurzel: pathlib.Path) -> list[str]:
    """Die versionierten Dateien; ohne git (Selbsttest) alle unter der Wurzel."""
    r = subprocess.run(["git", "ls-files"], cwd=wurzel, capture_output=True, text=True)
    if r.returncode == 0 and r.stdout.strip():
        return r.stdout.split()
    return [str(p.relative_to(wurzel)) for p in wurzel.rglob("*") if p.is_file()]


def benutzungen(wurzel: pathlib.Path) -> dict[str, set[str]]:
    """Datei -> die klassischen Verfahren, die sie benutzt."""
    treffer: dict[str, set[str]] = {}
    for f in dateien(wurzel):
        if f.startswith(DRAUSSEN) or "/fuzz/" in f:
            continue
        pfad = wurzel / f
        if f.endswith(".rs"):
            art = "rust"
        elif f.endswith("Cargo.toml"):
            art = "manifest"
        elif f.endswith((".sh", ".ps1")):
            art = "skript"
        else:
            continue
        try:
            text = pfad.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        gefunden: set[str] = set()
        if art == "rust":
            for zeile in text.splitlines():
                if zeile.lstrip().startswith("//"):
                    continue
                for m in RUST.finditer(zeile):
                    gefunden.add(m.group(1) or "libp2p::identity")
        elif art == "manifest":
            gefunden |= {m.group(1) for m in MANIFEST.finditer(text)}
            if LIBP2P.search(text):
                gefunden.add("libp2p-transport")
        else:
            for zeile in text.splitlines():
                if zeile.lstrip().startswith("#"):
                    continue
                if SKRIPT.search(zeile):
                    gefunden.add("git-ssh-signatur")
        if gefunden:
            treffer[f] = gefunden
    return treffer


def pruefen(wurzel: pathlib.Path) -> list[str]:
    """Die Befunde; leer heisst gruen."""
    try:
        inventar = json.loads((wurzel / INVENTAR).read_text(encoding="utf-8"))
    except (OSError, ValueError) as e:
        return [f"{INVENTAR} nicht lesbar: {e}"]
    befunde = []
    gedeckt: dict[str, set[str]] = {}
    pflicht = ("name", "dateien", "verfahren", "wozu", "stuetze", "kennzeichen", "bei_bruch")
    for s in inventar.get("stellen", []):
        fehlt = [k for k in pflicht if not s.get(k)]
        if fehlt:
            befunde.append(f"Eintrag {s.get('name', '?')}: ohne {', '.join(fehlt)}")
            continue
        for d in s["dateien"]:
            gedeckt.setdefault(d, set()).update(s["verfahren"])
        k = s["kennzeichen"]
        try:
            text = (wurzel / k["datei"]).read_text(encoding="utf-8")
        except OSError:
            befunde.append(f"Eintrag {s['name']}: Kennzeichen in {k['datei']}, die Datei fehlt")
            continue
        if k["muster"] not in text:
            befunde.append(f"Eintrag {s['name']}: Kennzeichen `{k['muster']}` steht nicht mehr in {k['datei']}")
    treffer = benutzungen(wurzel)
    for f, verfahren in sorted(treffer.items()):
        offen = verfahren - gedeckt.get(f, set())
        if offen:
            befunde.append(f"neue Stelle ohne Eintrag: {f} benutzt {', '.join(sorted(offen))}")
    for f, verfahren in sorted(gedeckt.items()):
        if f not in treffer:
            befunde.append(f"Eintrag ohne Stelle: {f} benutzt keines von {', '.join(sorted(verfahren))} (mehr)")
    return befunde


def liste(wurzel: pathlib.Path) -> None:
    inventar = json.loads((wurzel / INVENTAR).read_text(encoding="utf-8"))
    for s in inventar["stellen"]:
        print(f"## {s['name']}\n  Verfahren: {', '.join(s['verfahren'])}\n  Wozu: {s['wozu']}\n"
              f"  Stuetze: {s['stuetze']}\n  Kennzeichen: {s['kennzeichen']['datei']} ({s['kennzeichen']['muster']})\n"
              f"  Bei Bruch: {s['bei_bruch']}\n  Dateien: {', '.join(s['dateien'])}\n")


def selbsttest() -> int:
    """Die Gegenproben: Jede Regel muss an einem kleinen Baum beissen."""
    eintrag = {"name": "Probe", "dateien": ["a/src/lib.rs"], "verfahren": ["blst"], "wozu": "w",
               "stuetze": "s", "kennzeichen": {"datei": "a/src/lib.rs", "muster": "VERFAHREN"}, "bei_bruch": "b"}

    def baum(dateien_: dict[str, str], stellen: list[dict]) -> list[str]:
        with tempfile.TemporaryDirectory() as d:
            w = pathlib.Path(d)
            for name, text in {**dateien_, INVENTAR: json.dumps({"stellen": stellen})}.items():
                (w / name).parent.mkdir(parents=True, exist_ok=True)
                (w / name).write_text(text, encoding="utf-8")
            return pruefen(w)

    gut = {"a/src/lib.rs": "const VERFAHREN: u8 = 1;\nuse blst::min_pk::PublicKey;\n"}
    faelle = [
        ("ein gedeckter Baum ist gruen", baum(gut, [eintrag]), False),
        ("eine neue Datei mit einer Kurve ist rot",
         baum({**gut, "b/src/x.rs": "use ed25519_dalek::SigningKey;\n"}, [eintrag]), True),
        ("ein neues Verfahren in einer bekannten Datei ist rot",
         baum({"a/src/lib.rs": gut["a/src/lib.rs"] + "use x25519_dalek::PublicKey;\n"}, [eintrag]), True),
        ("ein Eintrag ohne Stelle ist rot", baum({"a/src/lib.rs": "const VERFAHREN: u8 = 1;\n"}, [eintrag]), True),
        ("ein verschwundenes Kennzeichen ist rot", baum({"a/src/lib.rs": "use blst::min_pk::PublicKey;\n"}, [eintrag]), True),
        ("ein Kommentar zaehlt nicht",
         baum({**gut, "b/src/x.rs": "// frueher ed25519_dalek::SigningKey\n"}, [eintrag]), False),
        ("eine neue Abhaengigkeit im Manifest ist rot",
         baum({**gut, "b/Cargo.toml": "[dependencies]\nk256 = \"0.13\"\n"}, [eintrag]), True),
        ("ein Skript, das Commits mit SSH prueft, ist rot",
         baum({**gut, "s/x.sh": "git verify-commit HEAD\n"}, [eintrag]), True),
        ("ein Eintrag ohne Stuetze ist rot", baum(gut, [{**eintrag, "stuetze": ""}]), True),
    ]
    falsch = [name for name, befunde, rot in faelle if bool(befunde) != rot]
    for name in falsch:
        print(f"[kryptoinventar] Selbsttest FEHLGESCHLAGEN: {name}")
    if falsch:
        return 1
    print(f"[kryptoinventar] Selbsttest PASSED: {len(faelle)} Faelle, jede Regel beisst")
    return 0


def main() -> int:
    if "--selbsttest" in sys.argv:
        return selbsttest()
    if "--liste" in sys.argv:
        liste(REPO)
        return 0
    befunde = pruefen(REPO)
    if befunde:
        for b in befunde:
            print(f"[kryptoinventar] {b}")
        print(f"[kryptoinventar] FEHLGESCHLAGEN: {len(befunde)} Befund(e); jede Stelle mit Kurven oder Pairings "
              f"braucht einen Eintrag in {INVENTAR} (Zweck, Stuetze, Kennzeichen, was bei einem Bruch geschieht)")
        return 1
    n = len(json.loads((REPO / INVENTAR).read_text(encoding="utf-8"))["stellen"])
    print(f"[kryptoinventar] PASSED: {len(benutzungen(REPO))} Dateien mit klassischer Kryptografie, alle in {n} Eintraegen")
    return 0


if __name__ == "__main__":
    sys.exit(main())
