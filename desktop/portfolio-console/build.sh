#!/usr/bin/env sh
# Build Portfolio Console (release) and copy the binary to dist/.
set -eu
cd "$(dirname "$0")"
cargo build --release -p console-app
mkdir -p dist
cp target/release/console-app dist/portfolio-console
echo "Built: $(pwd)/dist/portfolio-console"
