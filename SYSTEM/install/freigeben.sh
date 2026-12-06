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
# Eingabe) und die des PQ-Satzes (bis zu drei Versuche). Bricht vor dem Push
# ab, wenn eine Pruefung scheitert; dann steht der Commit lokal.
#
# Wiederaufnahme: Derselbe Aufruf mit derselben Titeldatei macht dort weiter,
# wo er stand. Traegt HEAD schon diesen Titel und ist noch nicht auf
# origin/main, wird nicht neu committet; steht der Tag schon, wird er nur
# geprueft.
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

# Steht der Commit schon (etwa nach einer falschen Passphrase fuer den
# PQ-Satz), nicht noch einmal: `git commit` faende nichts und braeche ab.
if [ "$(git log -1 --format=%B HEAD)" = "$(cat "$titel")" ] \
  && ! git merge-base --is-ancestor HEAD origin/main 2>/dev/null; then
  echo "Commit $(git rev-parse --short HEAD) mit diesem Titel steht schon lokal; weiter mit der Signatur."
  if [ -n "$(git status --porcelain)" ]; then
    echo "Hinweis: Aenderungen im Arbeitsbaum gehoeren nicht zu dieser Freigabe." >&2
  fi
else
  git add -A
  git commit -S -F "$titel"
fi
git -c gpg.ssh.allowedSignersFile=SYSTEM/install/freigabeschluessel verify-commit HEAD

tag="freigabe/$(git rev-parse HEAD)"
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "Tag $tag steht schon; er wird geprueft."
else
  # Der Tag entsteht erst nach gelungener Signatur; ein Fehlversuch
  # hinterlaesst nichts.
  versuch=1
  until "$pruefer" signieren "$geheim"; do
    if [ "$versuch" -ge 3 ]; then
      echo "Drei Versuche gescheitert; der Commit steht lokal. Derselbe Aufruf macht hier weiter." >&2
      exit 1
    fi
    versuch=$((versuch + 1))
    echo "Noch einmal (Versuch $versuch von 3)." >&2
  done
fi
"$pruefer" pruefen SYSTEM/install/freigabeschluessel-pq HEAD || {
  echo "Der Tag besteht die Pruefung nicht. Entfernen mit: git tag -d $tag" >&2; exit 1; }
git push --atomic origin main "refs/tags/$tag"
echo "Freigegeben: $(git rev-parse --short HEAD)"
