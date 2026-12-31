#!/usr/bin/env bash
# Build a .deb from the staged app folder (the same one that goes into the
# tar.gz, plus python/ from bundle-python.sh).
#
#   packaging/linux/build-deb.sh <app-folder> <version> <out-dir>
#
# Needs dpkg-deb and ImageMagick (convert) for the icon sizes.
set -euo pipefail
app=$1
version=$2
out=$3
here=$(cd "$(dirname "$0")" && pwd)
icon="$here/../../assets/icon.png"
case "$(uname -m)" in
  x86_64) arch=amd64 ;;
  aarch64|arm64) arch=arm64 ;;
  *) echo "unsupported machine $(uname -m)" >&2; exit 1 ;;
esac

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
mkdir -p "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/portfolio-console" "$root/usr/share/applications"
cp -R "$app" "$root/usr/share/portfolio-console/PortfolioAI"
install -m 755 "$here/../portfolio-console-launch.sh" "$root/usr/bin/portfolio-console"
# Agent CLI on PATH: /usr/bin/portfolio-ai (see AGENTS.md).
install -m 755 "$here/../portfolio-console-launch.sh" "$root/usr/bin/portfolio-ai"
install -m 644 "$here/portfolio-console.desktop" "$root/usr/share/applications/"
for size in 16 32 48 64 128 256; do
  dir="$root/usr/share/icons/hicolor/${size}x${size}/apps"
  mkdir -p "$dir"
  convert "$icon" -resize "${size}x${size}" "$dir/portfolio-console.png"
done
installed=$(du -sk "$root/usr" | cut -f1)
cat > "$root/DEBIAN/control" <<CONTROL
Package: portfolio-console
Version: $version
Architecture: $arch
Maintainer: DracieVajko <noreply@github.com>
Installed-Size: $installed
Depends: libc6, libgl1, libxkbcommon0, curl
Section: misc
Priority: optional
Homepage: https://github.com/DracieVajko/Trading212-AI-Assistant
Description: Portfolio Console
 Desktop app for the portfolio assistant. Includes its own Python runtime.
 Settings, keys and reports are kept in ~/.local/share/portfolio-console.
CONTROL
mkdir -p "$out"
dpkg-deb --root-owner-group --build "$root" "$out/portfolio-console_${version}_${arch}.deb"
