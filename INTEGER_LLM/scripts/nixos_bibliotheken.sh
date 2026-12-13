# Wird von den Skripten mit der Kalibrier-Umgebung eingebunden (`.`), nicht
# allein aufgerufen.
#
# ⚑ **Unter NixOS finden die pip-Raeder ihre Systembibliotheken nicht**
# (2026-12-13, Miettag auf Entity). Das venv baut auf dem Python aus
# `nix develop` auf, einem Nix-Programm; es nutzt den Lader von nix-ld nicht,
# und torch und numpy finden `libstdc++.so.6` nicht. Die Bibliotheken von
# nix-ld stehen in `NIX_LD_LIBRARY_PATH`; mit ihnen im `LD_LIBRARY_PATH` laden
# alle Pakete.
#
# Ohne nix-ld (jedes andere System) ist die Variable leer und hier geschieht
# nichts. Vor dem Start des Prozesses noetig: Der Lader liest den Pfad nur
# beim Start.
if [ -n "${NIX_LD_LIBRARY_PATH:-}" ]; then
    case ":${LD_LIBRARY_PATH:-}:" in
        *":${NIX_LD_LIBRARY_PATH}:"*) ;;
        *) export LD_LIBRARY_PATH="${NIX_LD_LIBRARY_PATH}${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}" ;;
    esac
fi
