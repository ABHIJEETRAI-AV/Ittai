#!/usr/bin/env bash
# Build an installable .deb for the current host architecture.
# Usage: scripts/build-deb.sh [output-dir]
# Set SKIP_BUILD=1 to reuse target/release/ittai.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
if [ -z "$VERSION" ]; then
  echo "build-deb: cannot read workspace version from Cargo.toml" >&2
  exit 1
fi

ARCH="$(dpkg --print-architecture)"
OUT_DIR="${1:-$ROOT/dist}"
PKG_NAME="ittai"
BIN="$ROOT/target/release/ittai"
MAINTAINER="Abhijeet Rai <codewithlucifero@gmail.com>"
HOMEPAGE="https://github.com/ABHIJEETRAI-AV/Ittai"

if [ "${SKIP_BUILD:-0}" != "1" ]; then
  cargo build --release -p ittai
fi
if [ ! -x "$BIN" ]; then
  echo "build-deb: missing $BIN (run cargo build --release -p ittai)" >&2
  exit 1
fi

STAGE_ROOT="$ROOT/target/deb"
PKG="$STAGE_ROOT/${PKG_NAME}_${VERSION}_${ARCH}"
rm -rf "$PKG"
mkdir -p "$PKG/DEBIAN" "$OUT_DIR"

install -Dm755 "$BIN" "$PKG/usr/bin/ittai"
install -Dm644 packaging/io.github.abhijeet-rai.Ittai.desktop \
  "$PKG/usr/share/applications/io.github.abhijeet-rai.Ittai.desktop"
install -Dm644 packaging/io.github.abhijeet-rai.Ittai.Host.service \
  "$PKG/usr/share/dbus-1/services/io.github.abhijeet-rai.Ittai.Host.service"

mkdir -p "$PKG/usr/share/icons"
cp -r assets/icons/hicolor "$PKG/usr/share/icons/hicolor"

DOC_DIR="$PKG/usr/share/doc/ittai"
mkdir -p "$DOC_DIR/licenses"
install -Dm644 LICENSE-MIT "$DOC_DIR/licenses/LICENSE-MIT"
install -Dm644 LICENSE-APACHE "$DOC_DIR/licenses/LICENSE-APACHE"
install -Dm644 assets/licenses/BricolageGrotesque-OFL.txt \
  "$DOC_DIR/licenses/BricolageGrotesque-OFL.txt"
install -Dm644 assets/licenses/Phosphor-MIT.txt \
  "$DOC_DIR/licenses/Phosphor-MIT.txt"
install -Dm644 assets/licenses/Lucide-ISC.txt \
  "$DOC_DIR/licenses/Lucide-ISC.txt"
cat > "$DOC_DIR/copyright" <<EOF
ittai $VERSION

Copyright 2026 Abhijeet Rai
Source: $HOMEPAGE

The ittai source code is licensed under MIT OR Apache-2.0.
See licenses/LICENSE-MIT and licenses/LICENSE-APACHE.

Bundled Bricolage Grotesque font is licensed under SIL OFL 1.1.
See licenses/BricolageGrotesque-OFL.txt.

Bundled Phosphor icons are licensed under MIT.
See licenses/Phosphor-MIT.txt.

Earlier Lucide icon assets are licensed under ISC.
See licenses/Lucide-ISC.txt.
EOF

# Compute shared-library dependencies from the built binary on this host.
SHLIBS="$(cd "$STAGE_ROOT" && mkdir -p debian && cat > debian/control <<EOF
Source: $PKG_NAME
Section: utils
Priority: optional
Maintainer: $MAINTAINER
Standards-Version: 4.6.2

Package: $PKG_NAME
Architecture: any
Depends: \${shlibs:Depends}
Description: placeholder
EOF
dpkg-shlibdeps -O "$PKG/usr/bin/ittai" 2>/dev/null | sed -n 's/^shlibs:Depends=//p'
rm -rf debian)"

if [ -z "$SHLIBS" ]; then
  echo "build-deb: dpkg-shlibdeps produced no dependency list" >&2
  exit 1
fi

INSTALLED_SIZE="$(du -sk "$PKG/usr" | awk '{print $1}')"
cat > "$PKG/DEBIAN/control" <<EOF
Package: $PKG_NAME
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Depends: $SHLIBS
Recommends: xdg-desktop-portal, wl-clipboard | xclip | xsel
Installed-Size: $INSTALLED_SIZE
Maintainer: $MAINTAINER
Homepage: $HOMEPAGE
Description: Lightweight, private, offline-first productivity toolkit
 ittai is a native GTK4/libadwaita toolbox with 17 built-in tools,
 a search launcher, a dashboard, and no accounts, telemetry or network
 requirement. It includes a calculator, quick notes, pomodoro, text tools,
 unit converter, world clock, file tools, color picker, emoji picker,
 QR studio and system monitor.
EOF

chmod 0644 "$PKG/DEBIAN/control"
mkdir -p "$PKG/DEBIAN"
(cd "$PKG" && find usr -type d -exec chmod 0755 {} +)
DEB="$OUT_DIR/${PKG_NAME}_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$PKG" "$DEB" >/dev/null
echo "$DEB"
