#!/usr/bin/env bash
# Installa Pescatore per Linux per l'utente corrente (niente sudo):
# programma in ~/.local/bin, lanciatore e icona in ~/.local/share.
set -euo pipefail
cd "$(dirname "$0")"

ID=io.github.andreae75.Pescatore
DATI="${XDG_DATA_HOME:-$HOME/.local/share}"

cargo install --force --path gtk --root "$HOME/.local"
install -Dm644 "data/$ID.desktop" "$DATI/applications/$ID.desktop"
install -Dm644 data/icons/pescatore.svg "$DATI/icons/hicolor/scalable/apps/$ID.svg"
update-desktop-database "$DATI/applications" 2>/dev/null || true
gtk-update-icon-cache -f -t "$DATI/icons/hicolor" 2>/dev/null || true
echo "Pescatore installato in $HOME/.local/bin/pescatore"
