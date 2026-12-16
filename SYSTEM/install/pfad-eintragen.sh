# Den Ordner der Programme in den Suchpfad der Shells eintragen.
# Eingebunden von `installieren-linux.sh` und `installieren-nixos.sh`
# (`. pfad-eintragen.sh`), nicht allein aufzurufen.
#
# ⚑ **Eingetragen statt nur genannt** (Wunsch des Projektinhabers,
# 2026-12-15): Vorher stand am Ende nur ein Hinweis, und `myelith` war in
# einem neuen Terminal nicht zu finden, bis jemand die Zeile selbst
# eintrug. Jetzt kommt eine Zeile in `~/.profile` und `~/.bashrc` (und in
# `~/.zshrc`, wenn es sie gibt), einmal, erkennbar an der Marke; eine
# zweite Installation findet die Marke und schreibt nichts mehr.
#
# ⚑ **Nur im eigenen Heimordner, nie systemweit.** Die Installation ruft
# kein sudo und fasst keine Systemkonfiguration an. Wer den Ordner fuer
# alle Nutzer will, setzt das selbst (unter NixOS
# `environment.localBinInPath = true;`); das Skript nennt die Zeile.
#
# `--ohne-pfad` am Installationsskript schaltet den Eintrag ab.

PFAD_MARKE="# Myelith: die Programme unter ~/.local/bin im Suchpfad"

# Traegt den Ordner $1 ein und meldet, wo.
pfad_eintragen() {
  _bin=$1
  _zeile="case \":\$PATH:\" in *\":$_bin:\"*) ;; *) export PATH=\"$_bin:\$PATH\" ;; esac"
  _neu=""
  for _datei in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.zshrc"; do
    # Eine zsh-Datei nur, wenn es sie schon gibt (wer zsh nicht nutzt,
    # bekommt keine).
    if [ "$_datei" = "$HOME/.zshrc" ] && [ ! -e "$_datei" ]; then
      continue
    fi
    if [ -e "$_datei" ] && grep -qF "$PFAD_MARKE" "$_datei"; then
      continue
    fi
    if printf '\n%s\n%s\n' "$PFAD_MARKE" "$_zeile" >> "$_datei"; then
      _neu="${_neu:+$_neu, }$_datei"
    fi
  done
  if [ -n "$_neu" ]; then
    echo "   Suchpfad: $_bin eingetragen in $_neu (gilt in jedem neuen Terminal)"
  else
    echo "   Suchpfad: $_bin steht schon in den Startdateien der Shell"
  fi
}
