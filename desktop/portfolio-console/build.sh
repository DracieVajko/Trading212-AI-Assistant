#!/usr/bin/env sh
# Build Portfolio Console (release) and copy the binary to dist/.
set -eu
cd "$(dirname "$0")"
# Keep local folder and user names out of the program file.
RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$(pwd)=app"
export RUSTFLAGS
cargo build --release -p console-app
mkdir -p dist
cp target/release/console-app dist/portfolio-console
echo "Built: $(pwd)/dist/portfolio-console"
