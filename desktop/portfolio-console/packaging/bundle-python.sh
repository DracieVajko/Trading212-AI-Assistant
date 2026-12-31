#!/usr/bin/env bash
# Put a private Python 3.12 with the app's packages into DIR/python, so that
# users of the installers do not have to install Python themselves.
#
#   packaging/bundle-python.sh <rust-target> <app-folder>
#
# The runtime is python-build-standalone (astral-sh), a relocatable CPython.
# Version and checksums are pinned below; update all of them together.
set -euo pipefail

target=$1
app=$2
release=20261215
version=3.12.16
case $target in
  x86_64-pc-windows-msvc)    sum=b5bd28026facbca690b9bd546d98e638a1fa9351298de0896f0d31073c4e7a81 ;;
  x86_64-unknown-linux-gnu)  sum=bcf13b51a5db1de95ae4e72498c0d46f14dd79a7fee55b58cb7f4166687b9093 ;;
  aarch64-unknown-linux-gnu) sum=71bdb4f0109369e12e46517eaf12b0b665164afa7742845e7bca9344ae66e7ae ;;
  aarch64-apple-darwin)      sum=8f49cf65aeaf5f9e412ba809c8fd298bdd062e51995dcbe68fc566d70495ead4 ;;
  x86_64-apple-darwin)       sum=b97d29d167d50b9e266b853edfcf8a2ff7923fb063cdf72c7e8f62e4ea9fc2f6 ;;
  *) echo "no Python runtime pinned for $target" >&2; exit 1 ;;
esac

file="cpython-$version+$release-$target-install_only.tar.gz"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --proto '=https' --retry 3 -o "$work/$file" \
  "https://github.com/astral-sh/python-build-standalone/releases/download/$release/${file//+/%2B}"
if command -v sha256sum > /dev/null; then
  echo "$sum  $work/$file" | sha256sum -c -
else
  echo "$sum  $work/$file" | shasum -a 256 -c -
fi

rm -rf "$app/python"
tar -xzf "$work/$file" -C "$app"   # unpacks to ./python
if [ -x "$app/python/python.exe" ]; then py="$app/python/python.exe"; else py="$app/python/bin/python3"; fi
# -I: ignore the build machine's own packages (user site, PYTHONPATH), or pip
# treats them as installed and may even uninstall them there.
"$py" -I -m pip install --disable-pip-version-check --no-warn-script-location -r "$app/requirements.txt"
"$py" -I -c "import pandas, requests, yfinance; print('bundled Python ready')"
# Smaller download; the caches are rebuilt on first use.
find "$app/python" -name __pycache__ -type d -prune -exec rm -rf {} +
