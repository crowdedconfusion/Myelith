# Rechenkarten erkennen und die passenden Merkmale je Kiste waehlen.
# Eingebunden von `installieren-linux.sh` und `installieren-nixos.sh`
# (`. karten-merkmale.sh`), nicht allein aufzurufen.
#
# ⚑ **Ohne Karte wie bisher.** Erkannt wird eine Karte von NVIDIA
# (`nvidia-smi -L` nennt eine) oder von AMD (`/dev/kfd` und `rocminfo`
# laeuft). Dann baut jede Kiste, die das Merkmal `cuda` bzw. `rocm` kennt,
# mit ihm; eine Liste von Kisten gibt es hier nicht, gefragt wird die
# `Cargo.toml` selbst.
#
# ⚑ **Der Bau braucht dafuer nichts vom Hersteller**: Treiber und
# Uebersetzer laedt das Programm erst zur Laufzeit. Fehlen sie dann, oder
# besteht die Karte ihre Selbstpruefung nicht, rechnet es auf der CPU
# weiter, bitgleich. Die Karte ist eine Beschleunigung, nie eine
# Voraussetzung.
#
# `--ohne-karten` am Installationsskript schaltet die Erkennung ab.

# Setzt KARTEN auf die erkannten Merkmale (leer, `cuda`, `rocm` oder beide).
karten_erkennen() {
  KARTEN=""
  if command -v nvidia-smi >/dev/null 2>&1 && nvidia-smi -L 2>/dev/null | grep -q "^GPU"; then
    KARTEN="cuda"
  fi
  if [ -e /dev/kfd ] && command -v rocminfo >/dev/null 2>&1 && rocminfo >/dev/null 2>&1; then
    KARTEN="${KARTEN:+$KARTEN }rocm"
  fi
}

# Die Merkmale fuer die Kiste im Verzeichnis $1 als `--features a,b`, oder
# nichts, wenn sie keines der erkannten kennt.
kiste_merkmale() {
  _merkmale=""
  for _m in $KARTEN; do
    if grep -q "^$_m *=" "$1/Cargo.toml" 2>/dev/null; then
      _merkmale="${_merkmale:+$_merkmale,}$_m"
    fi
  done
  [ -n "$_merkmale" ] && printf -- "--features %s" "$_merkmale"
  return 0
}
