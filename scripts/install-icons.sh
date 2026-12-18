#!/usr/bin/env bash
# Install ittai icons and desktop entry into the user's XDG data directories.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
ICONS="$DATA_HOME/icons"
APPS="$DATA_HOME/applications"

mkdir -p "$ICONS" "$APPS"
cp -r "$ROOT/assets/icons/hicolor/." "$ICONS/hicolor/"
cp "$ROOT/packaging/io.github.abhijeet-rai.Ittai.desktop" "$APPS/"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$ICONS/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APPS" >/dev/null 2>&1 || true
fi

echo "Installed icons into $ICONS/hicolor"
echo "Installed desktop entry into $APPS"
