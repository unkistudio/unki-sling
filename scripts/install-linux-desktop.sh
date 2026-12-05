#!/bin/sh
# Install the Linux desktop entry and icons for a development build.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
APPS_DIR="$HOME/.local/share/applications"
ICONS_DIR="$HOME/.local/share/icons/hicolor"
BINARY=${1:-}

if [ -z "$BINARY" ]; then
  for candidate in "$ROOT/target/debug/unki-sling-app" "$ROOT/target/release/unki-sling-app"; do
    if [ -x "$candidate" ]; then
      BINARY=$candidate
      break
    fi
  done
fi
BINARY=${BINARY:-unki-sling-app}

mkdir -p "$APPS_DIR"
sed "s|^Exec=.*|Exec=$BINARY|" \
  "$ROOT/src-tauri/linux/unki-sling-app.desktop" \
  > "$APPS_DIR/unki-sling-app.desktop"

for pair in \
  16:16x16 24:24x24 32:32x32 48:48x48 64:64x64 \
  128:128x128 256:128x128@2x 512:icon; do
  size=${pair%%:*}
  file=${pair#*:}
  dir="$ICONS_DIR/${size}x${size}/apps"
  mkdir -p "$dir"
  cp "$ROOT/src-tauri/icons/$file.png" "$dir/unki-sling-app.png"
done

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$ICONS_DIR" >/dev/null 2>&1 || true
fi
if command -v kbuildsycoca6 >/dev/null 2>&1; then
  kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
fi

printf 'Installed %s and unki-sling-app icons\n' "$APPS_DIR/unki-sling-app.desktop"
