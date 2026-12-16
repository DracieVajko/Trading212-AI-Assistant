#!/usr/bin/env bash
# Invest Connector Initialization Script
# Run this after building to set up configuration, directories, and API keys
# Works on Linux and macOS

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
BIN_DIR="$PROJECT_ROOT/target/release"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

log_info() { echo -e "${BLUE}ℹ  $1${NC}"; }
log_success() { echo -e "${GREEN} $1${NC}"; }
log_warn() { echo -e "${YELLOW}  $1${NC}"; }
log_error() { echo -e "${RED} $1${NC}"; }

# Detect OS
OS="$(uname -s)"
case "$OS" in
    Linux*)     PLATFORM="linux";;
    Darwin*)    PLATFORM="macos";;
    *)          PLATFORM="unknown";;
esac

# Config directory
if [[ "$PLATFORM" == "macos" ]]; then
    CONFIG_DIR="$HOME/Library/Application Support/invest-connector"
elif [[ "$PLATFORM" == "linux" ]]; then
    CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/invest-connector"
else
    CONFIG_DIR="$HOME/.invest-connector"
fi

DATA_DIR="${INVEST_DATA_DIR:-$HOME/.invest-connector}"

echo " Invest Connector Initialization"
echo "=================================="
echo "Platform: $PLATFORM"
echo "Config dir: $CONFIG_DIR"
echo "Data dir: $DATA_DIR"
echo ""

# Check binary exists
INVEST_BIN="$BIN_DIR/invest"
if [[ ! -f "$INVEST_BIN" ]]; then
    log_error "Binary not found at $INVEST_BIN"
    log_info "Run ./build.sh first"
    exit 1
fi

# Create directories
log_info "Creating directories..."
mkdir -p "$CONFIG_DIR"
mkdir -p "$DATA_DIR/reports"
mkdir -p "$DATA_DIR/backup"
mkdir -p "$DATA_DIR/cache"
log_success "Directories created"

# Generate config.yaml if not exists
CONFIG_FILE="$CONFIG_DIR/config.yaml"
if [[ ! -f "$CONFIG_FILE" ]]; then
    log_info "Generating config.yaml..."
    cp "$PROJECT_ROOT/config.example.yaml" "$CONFIG_FILE"
    
    # Update paths in config
    sed -i.bak "s|~/\.invest-connector|$DATA_DIR|g" "$CONFIG_FILE"
    sed -i.bak "s|~/\.config/invest-connector|$CONFIG_DIR|g" "$CONFIG_FILE"
    rm -f "$CONFIG_FILE.bak"
    log_success "Config created at $CONFIG_FILE"
else
    log_warn "Config already exists at $CONFIG_FILE"
fi

# Generate API keys for internal use (not broker keys)
log_info "Generating internal API keys..."
INTERNAL_KEY_FILE="$CONFIG_DIR/internal_keys.json"
if [[ ! -f "$INTERNAL_KEY_FILE" ]]; then
    cat > "$INTERNAL_KEY_FILE" <<EOF
{
  "engine_api_key": "$(openssl rand -hex 32)",
  "mcp_api_key": "$(openssl rand -hex 32)",
  "webhook_secret": "$(openssl rand -hex 32)",
  "created_at": "$(date -u +"%Y-%m-%dT%H:%M:%SZ")"
}
EOF
    chmod 600 "$INTERNAL_KEY_FILE"
    log_success "Internal keys generated"
else
    log_warn "Internal keys already exist"
fi

# Store broker API keys in system keyring
log_info "Setting up system keyring for broker API keys..."
case "$PLATFORM" in
    macos)
        # macOS Keychain
        if command -v security &> /dev/null; then
            log_info "macOS Keychain available for secure key storage"
            log_info "Keys will be stored when you configure brokers via settings or CLI"
        fi
        ;;
    linux)
        # Linux Secret Service (gnome-keyring, kwallet)
        if command -v secret-tool &> /dev/null; then
            log_info "Linux Secret Service available for secure key storage"
        elif command -v gnome-keyring-daemon &> /dev/null; then
            log_info "GNOME Keyring available"
        else
            log_warn "No secret service found. Keys will be stored in config (less secure)"
            log_info "Install gnome-keyring or kwallet for secure storage"
        fi
        ;;
esac

# Test engine
log_info "Testing engine..."
if "$INVEST_BIN" --config "$CONFIG_FILE" health; then
    log_success "Engine health check passed"
else
    log_warn "Engine health check failed (may need broker config)"
fi

# Create desktop entry (Linux) or launch agent (macOS) for scheduled runs
if [[ "$PLATFORM" == "linux" ]]; then
    DESKTOP_DIR="$HOME/.local/share/applications"
    mkdir -p "$DESKTOP_DIR"
    cat > "$DESKTOP_DIR/invest-connector.desktop" <<EOF
[Desktop Entry]
Name=Invest Connector
Comment=Investment analysis engine
Exec=$INVEST_BIN --config $CONFIG_FILE analyze
Icon=invest-connector
Terminal=true
Type=Application
Categories=Office;Finance;
EOF
    log_success "Desktop entry created"
fi

if [[ "$PLATFORM" == "macos" ]]; then
    LAUNCH_AGENTS_DIR="$HOME/Library/LaunchAgents"
    mkdir -p "$LAUNCH_AGENTS_DIR"
    cat > "$LAUNCH_AGENTS_DIR/com.dracievajko.invest-connector.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.dracievajko.invest-connector</string>
    <key>ProgramArguments</key>
    <array>
        <string>$INVEST_BIN</string>
        <string>--config</string>
        <string>$CONFIG_FILE</string>
        <string>analyze</string>
    </array>
    <key>StartCalendarInterval</key>
    <array>
        <dict><key>Hour</key><integer>6</integer><key>Minute</key><integer>0</integer></dict>
        <dict><key>Hour</key><integer>12</integer><key>Minute</key><integer>0</integer></dict>
        <dict><key>Hour</key><integer>18</integer><key>Minute</key><integer>0</integer></dict>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>StandardOutPath</key>
    <string>$DATA_DIR/logs/launchd.out</string>
    <key>StandardErrorPath</key>
    <string>$DATA_DIR/logs/launchd.err</string>
</dict>
</plist>
EOF
    mkdir -p "$DATA_DIR/logs"
    log_success "Launch agent created (run 'launchctl load $LAUNCH_AGENTS_DIR/com.dracievajko.invest-connector.plist' to enable)"
fi

echo ""
echo " Initialization Complete!"
echo "=========================="
echo ""
echo " Config: $CONFIG_FILE"
echo " Data: $DATA_DIR"
echo " Internal keys: $INTERNAL_KEY_FILE"
echo ""
echo "Next steps:"
echo "  1. Configure brokers: $INVEST_BIN --config $CONFIG_FILE config"
echo "  2. Or use Cindy plugin settings UI"
echo "  3. Run analysis: $INVEST_BIN --config $CONFIG_FILE analyze"
echo "  4. Start MCP server: $BIN_DIR/invest-mcp"
echo ""
echo "For scheduled runs (3x daily at 6:00, 12:00, 18:00):"
if [[ "$PLATFORM" == "linux" ]]; then
    echo "  systemctl --user enable invest-connector.timer"
elif [[ "$PLATFORM" == "macos" ]]; then
    echo "  launchctl load $LAUNCH_AGENTS_DIR/com.dracievajko.invest-connector.plist"
fi
echo ""