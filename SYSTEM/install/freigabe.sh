# Pruefung eines geholten Stands gegen die Freigabeschluessel, bevor er
# eingespielt wird. Eingebunden von den Installationsskripten fuer macOS,
# Linux und NixOS (`. freigabe.sh`), nicht fuer sich aufzurufen.
#
# ⚑ **Warum** (Sicherheitsaudit vom 2026-11-18): `--aktualisieren` bewegt den
# Klon auf den Stand von GitHub und baut ihn. Wer den Zugang zum
# Repositorium hat oder ihn uebernimmt, liefert damit Code an jede Maschine,
# die aktualisiert. `git` traegt nur die Unversehrtheit der Uebertragung,
# nicht die Herkunft. Die Herkunft traegt erst eine Signatur, und zwar die
# eines Schluessels, den nicht der Zugang zu GitHub hat.
#
# ⚑ **Geprueft wird die Spitze des neuen Stands** (`FETCH_HEAD`): Ihr Hash
# bindet den ganzen Baum und die ganze Geschichte darunter. Die Signatur
# muss von einem Schluessel aus `SYSTEM/install/freigabeschluessel` stammen,
# **und zwar aus dem bisherigen Stand** (`HEAD`), nie aus dem neuen: Sonst
# truege der neue Stand den Schluessel, mit dem er sich selbst beglaubigt.
# Ein Wechsel der Schluessel kommt deshalb nur mit einer Signatur eines
# bisherigen herein.
#
# ⚠️ **Solange die Liste keinen Schluessel enthaelt**, wird nicht geprueft,
# und das steht laut da. Das ist der Stand vor den Freigabeschluesseln; mit
# dem ersten eingetragenen Schluessel wird jede weitere Aktualisierung ohne
# gueltige Signatur abgewiesen.
#
# Das Format der Liste ist das von `ssh-keygen` (ALLOWED SIGNERS), eine
# Zeile je Schluessel:
#   myelith-freigabe namespaces="git" ssh-ed25519 AAAA...
# `git verify-commit` liest sie ueber `gpg.ssh.allowedSignersFile`.

FREIGABE_LISTE=SYSTEM/install/freigabeschluessel

# ⚑ **Die quantensichere Haelfte** (2026-12-04, nach der Warnung von NSA,
# CISA und ONCD vom 2026-12-02 vor Entdeckungen gegen eingesetzte
# Kryptografie, darunter EdDSA): Neben der Ed25519-Signatur des Commits
# verlangt der Stand zwei weitere Signaturen, ML-DSA-87 und
# SLH-DSA-SHAKE-256s, ueber den Commit und eine eigene Summe ueber den
# Inhalt (SHA-512 und SHA3-512, unabhaengig von SHA-1). **Alle drei sind
# Pflicht**: Eine Faelschung muss Kurve, Gitter und Hash zugleich brechen.
# Die Signaturen liegen im Tag `freigabe/<commit>`; geprueft wird mit
# `CLIENT/myl-freigabe`, gebaut aus dem **bisherigen** Stand, gegen die
# Liste des **bisherigen** Stands, aus demselben Grund wie oben.
#
# Solange diese Liste leer ist, wird nur Ed25519 geprueft, und das steht
# laut da. Mit dem ersten eingetragenen Satz wird jede weitere
# Aktualisierung ohne gueltige quantensichere Freigabe abgewiesen.
FREIGABE_LISTE_PQ=SYSTEM/install/freigabeschluessel-pq

# freigabe_pruefen <commit>: 0, wenn der Stand eingespielt werden darf.
freigabe_pruefen() {
  ziel=$1
  if [ "$(git rev-parse "$ziel" 2>/dev/null)" = "$(git rev-parse HEAD 2>/dev/null)" ]; then
    return 0
  fi
  freigabe_ed25519 "$ziel" || return 1
  freigabe_quantensicher "$ziel" || return 1
  return 0
}

freigabe_ed25519() {
  ziel=$1
  liste="$(git rev-parse --absolute-git-dir)/myelith-freigabeschluessel"
  if ! git show "HEAD:$FREIGABE_LISTE" > "$liste" 2>/dev/null \
     || ! grep -q '^[^#[:space:]]' "$liste"; then
    rm -f "$liste"
    echo "   ⚠️ Im bisherigen Stand steht kein Freigabeschluessel." >&2
    echo "      Der neue Stand wird NICHT auf eine Signatur geprueft." >&2
    return 0
  fi
  if git -c gpg.ssh.allowedSignersFile="$liste" verify-commit "$ziel" >/dev/null 2>&1; then
    rm -f "$liste"
    echo "   Signatur des neuen Stands: gueltig (Freigabeschluessel)"
    return 0
  fi
  rm -f "$liste"
  echo "   ⛔️ Der neue Stand traegt keine gueltige Signatur eines Freigabeschluessels." >&2
  echo "      Nichts eingespielt. Pruefen: git verify-commit FETCH_HEAD" >&2
  return 1
}

freigabe_quantensicher() {
  ziel=$1
  liste="$(git rev-parse --absolute-git-dir)/myelith-freigabeschluessel-pq"
  if ! git show "HEAD:$FREIGABE_LISTE_PQ" > "$liste" 2>/dev/null \
     || ! grep -q '^[^#[:space:]]' "$liste"; then
    rm -f "$liste"
    echo "   ⚠️ Im bisherigen Stand steht kein quantensicherer Freigabeschluessel." >&2
    echo "      Geprueft wurde nur die Ed25519-Signatur." >&2
    return 0
  fi
  if ! commit=$(git rev-parse --verify --quiet "$ziel^{commit}"); then
    rm -f "$liste"
    echo "   ⛔️ $ziel ist kein Commit. Nichts eingespielt." >&2
    return 1
  fi
  # Der Tag reist nicht immer mit (nur, wenn sein Commit im selben Abruf
  # neu kam). Ausdruecklich holen, ohne FETCH_HEAD zu beruehren; fehlt er
  # auf dem Server, weist die Pruefung ab.
  if git remote get-url origin >/dev/null 2>&1; then
    git fetch --quiet --no-write-fetch-head origin \
      "+refs/tags/freigabe/$commit:refs/tags/freigabe/$commit" 2>/dev/null || true
  fi
  if ! pruefer=$(freigabe_pruefer); then
    rm -f "$liste"
    echo "   ⛔️ Der Pruefer der quantensicheren Freigabe liess sich nicht bauen." >&2
    echo "      Nichts eingespielt (ohne Pruefer keine Zustimmung)." >&2
    return 1
  fi
  if aus=$("$pruefer" pruefen "$liste" "$commit" 2>&1); then
    rm -f "$liste"
    echo "   Quantensichere Freigabe: ${aus#Freigabe gueltig: }"
    return 0
  fi
  rm -f "$liste"
  echo "   ⛔️ Der neue Stand traegt keine gueltige quantensichere Freigabe." >&2
  echo "      $aus" >&2
  echo "      Nichts eingespielt." >&2
  return 1
}

# Der Pruefer aus dem bisherigen Stand: gebaut aus dem Arbeitsbaum, mit der
# Sperrdatei dieses Stands. `MYL_FREIGABE_PRUEFER` nennt ein fertiges
# Programm (die Proben der Kiste setzen es auf das gerade gebaute).
freigabe_pruefer() {
  if [ -n "${MYL_FREIGABE_PRUEFER:-}" ]; then
    printf '%s\n' "$MYL_FREIGABE_PRUEFER"
    return 0
  fi
  wurzel=$(git rev-parse --show-toplevel 2>/dev/null) || return 1
  [ -f "$wurzel/CLIENT/myl-freigabe/Cargo.toml" ] || return 1
  # shellcheck disable=SC2086
  ( cd "$wurzel/CLIENT/myl-freigabe" && cargo build --release --quiet --locked ${CARGO_NETZ:-} ) >&2 || return 1
  programm="${CARGO_TARGET_DIR:-$wurzel/SYSTEM/full-build}/release/myl-freigabe"
  [ -x "$programm" ] || return 1
  printf '%s\n' "$programm"
}
