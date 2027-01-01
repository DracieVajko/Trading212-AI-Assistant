#!/bin/sh
# Starts Portfolio Console from a system-wide package (.deb or .app).
#
# The package folder is read-only, but the app keeps its settings, keys,
# reports and history next to its program files and updates itself in place.
# So the first start copies the program into a folder of the user, and a newer
# package version is copied over it later. Files of the user are never in the
# package, so they are kept. A newer version installed by the in-app updater
# is not downgraded.
set -eu

# Installed twice: as portfolio-console (the app) and portfolio-ai (the agent
# CLI, console-cli). Both run the copy in the user's folder.
case "$(basename "$0")" in
  portfolio-ai) bin=portfolio-ai ;;
  *) bin=portfolio-console ;;
esac

here=$(cd "$(dirname "$0")" && pwd)
src=${PORTFOLIO_CONSOLE_PACKAGE:-"$here/../share/portfolio-console/PortfolioAI"}
[ -d "$src" ] || src="$here/../Resources/PortfolioAI"   # macOS .app
case "$(uname -s)" in
  Darwin) dest="$HOME/Library/Application Support/Portfolio Console" ;;
  *) dest="${XDG_DATA_HOME:-$HOME/.local/share}/portfolio-console" ;;
esac

have=$(cat "$dest/RELEASE_VERSION" 2>/dev/null || echo 0)
want=$(cat "$src/RELEASE_VERSION")
newest=$(printf '%s\n%s\n' "$have" "$want" | sort -V | tail -1)
if [ ! -x "$dest/portfolio-console" ] || { [ "$have" != "$want" ] && [ "$newest" = "$want" ]; }; then
  mkdir -p "$dest"
  cp -R "$src/." "$dest/"
fi
exec "$dest/$bin" --repo "$dest" "$@"
