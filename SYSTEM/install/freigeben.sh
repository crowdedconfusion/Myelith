#!/bin/sh
# Eine Freigabe in einem Zug: Commit mit Ed25519-Signatur, Pruefung gegen
# die Liste der Freigabeschluessel, ML-DSA-87 und SLH-DSA im Tag
# `freigabe/<commit>`, Pruefung des Tags, dann Commit und Tag zusammen auf
# `main` (atomar: beides oder nichts).
#
#   sh SYSTEM/install/freigeben.sh <titeldatei>
#
# Einmal je Klon einrichten (der Pfad steht nicht hier, sondern im Klon):
#
#   git config myelith.pqgeheimdatei <pfad zur PQ-Geheimdatei>
#   git config user.signingkey <pfad zum oeffentlichen Ed25519-Schluessel>
#
# Fragt zweimal: die Passphrase des Ed25519-Schluessels (ssh-agent oder
# Eingabe) und die des PQ-Satzes. Bricht vor dem Push ab, wenn eine Pruefung
# scheitert; dann steht der Commit lokal und kann neu signiert werden.
set -eu

titel=${1:-}
if [ -z "$titel" ] || [ ! -f "$titel" ]; then
  echo "Aufruf: sh SYSTEM/install/freigeben.sh <titeldatei>" >&2; exit 2
fi
titel=$(cd "$(dirname "$titel")" && pwd)/$(basename "$titel")

wurzel=$(git rev-parse --show-toplevel)
cd "$wurzel"

[ "$(git rev-parse --abbrev-ref HEAD)" = "main" ] || { echo "Nicht auf main; nichts getan." >&2; exit 1; }
geheim=$(git config --get myelith.pqgeheimdatei) || {
  echo "Es fehlt: git config myelith.pqgeheimdatei <pfad zur PQ-Geheimdatei>" >&2; exit 1; }
[ -f "$geheim" ] || { echo "$geheim fehlt (Laufwerk eingehaengt?); nichts getan." >&2; exit 1; }

# Der Pruefer, falls noch nicht gebaut.
pruefer="${CARGO_TARGET_DIR:-$wurzel/SYSTEM/full-build}/release/myl-freigabe"
if [ ! -x "$pruefer" ]; then
  (cd CLIENT/myl-freigabe && cargo build --release --quiet --locked --offline)
fi

git add -A
git commit -S -F "$titel"
git -c gpg.ssh.allowedSignersFile=SYSTEM/install/freigabeschluessel verify-commit HEAD
"$pruefer" signieren "$geheim"
"$pruefer" pruefen SYSTEM/install/freigabeschluessel-pq HEAD
git push --atomic origin main "refs/tags/freigabe/$(git rev-parse HEAD)"
echo "Freigegeben: $(git rev-parse --short HEAD)"
