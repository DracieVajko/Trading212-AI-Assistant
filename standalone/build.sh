#!/usr/bin/env bash
# Build script for Invest Connector
# Works on Linux and macOS

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$SCRIPT_DIR"

echo " Building Invest Connector..."
echo "Project: $PROJECT_ROOT"

# Check Rust installation
if ! command -v cargo &> /dev/null; then
    echo " Rust not found. Install from https://rustup.rs/"
    exit 1
fi

echo " Rust: $(rustc --version)"
echo " Cargo: $(cargo --version)"

# Build all crates in release mode
cd "$PROJECT_ROOT"

echo ""
echo " Building invest-core..."
cargo build --release -p invest-core

echo ""
echo " Building invest-cli..."
cargo build --release -p invest-cli

echo ""
echo " Building invest-mcp..."
cargo build --release -p invest-mcp

echo ""
echo " Build complete!"
echo ""
echo "Binaries:"
ls -la target/release/invest* 2>/dev/null || true

echo ""
echo " Next steps:"
echo "  1. Run initialization: ./target/release/invest init"
echo "  2. Configure brokers in settings or via CLI"
echo "  3. Run analysis: ./target/release/invest analyze"
echo "  4. Or start MCP server: ./target/release/invest-mcp"