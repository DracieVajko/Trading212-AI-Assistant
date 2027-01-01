#!/usr/bin/env bash
# Build "Portfolio Console.app" inside a .dmg from the staged app folder (the
# same one that goes into the tar.gz, plus python/ from bundle-python.sh).
#
#   packaging/macos/build-dmg.sh <app-folder> <version> <out-file.dmg>
#
# macOS only (sips, iconutil, codesign, hdiutil). The bundle is signed ad hoc,
# not notarized: on first start use right click > Open.
set -euo pipefail
app=$1
version=$2
out=$3
here=$(cd "$(dirname "$0")" && pwd)
icon="$here/../../assets/icon.png"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
bundle="$work/dmg/Portfolio Console.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"

# Icon: every size iconutil expects, from icon.png (256 px; bigger sizes are upscaled).
set_dir="$work/AppIcon.iconset"
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
  sips -z $size $size "$icon" --out "$set_dir/icon_${size}x${size}.png" > /dev/null
  double=$((size * 2))
  sips -z $double $double "$icon" --out "$set_dir/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$set_dir" -o "$bundle/Contents/Resources/AppIcon.icns"

cp -R "$app" "$bundle/Contents/Resources/PortfolioAI"
install -m 755 "$here/../portfolio-console-launch.sh" "$bundle/Contents/MacOS/portfolio-console"
# Agent CLI: "/Applications/Portfolio Console.app/Contents/MacOS/portfolio-ai".
install -m 755 "$here/../portfolio-console-launch.sh" "$bundle/Contents/MacOS/portfolio-ai"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$bundle/Contents/Info.plist"
plutil -lint "$bundle/Contents/Info.plist"

codesign --force --deep --sign - "$bundle"
codesign --verify --deep --strict "$bundle"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -volname "Portfolio Console" -srcfolder "$work/dmg" -ov -format UDZO "$out"
