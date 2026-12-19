#!/bin/sh
# Installs the latest Turlupin release:
#   curl -fsSL https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh | sh
# Or a local build: ./bundle.sh && ./install.sh --app dist/Turlupin.app
# curl sets no quarantine flag, so macOS opens the app without a Gatekeeper block.
set -eu
# Apple's tools only: a Homebrew xattr or shasum earlier in PATH takes other options.
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH

REPO="kernoeb/turlupin"
APP_NAME="Turlupin.app"
# Apple silicon or Intel. uname -m says x86_64 in a terminal that runs under Rosetta.
if [ "$(sysctl -n hw.optional.arm64 2> /dev/null)" = 1 ]; then
    APP_ZIP="Turlupin-macos-arm64.zip"
else
    APP_ZIP="Turlupin-macos-x86_64.zip"
fi
BUNDLE_ID="io.github.kernoeb.turlupin"
EXTENSION_ID="bkmddcldgfomfnmlcokhaldehgkohcfi"
CONFIG="$HOME/.config/turlupin.toml"

die() { echo "turlupin: $*" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] || die "Turlupin runs on macOS only"

local_app=""
case "${1:-}" in
    "") ;;
    --app) [ -n "${2:-}" ] || die "--app needs a path"; local_app="$2" ;;
    *) die "unknown option $1 (usage: install.sh [--app <path to Turlupin.app>])" ;;
esac

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

if [ -n "$local_app" ]; then
    [ -d "$local_app" ] || die "$local_app not found"
    app_src="$local_app"
    example="$(dirname "$0")/example.toml"
else
    # TURLUPIN_VERSION=v0.2.0 installs that tag instead of the latest one.
    if [ -n "${TURLUPIN_VERSION:-}" ]; then
        base="https://github.com/$REPO/releases/download/$TURLUPIN_VERSION"
    else
        base="https://github.com/$REPO/releases/latest/download"
    fi
    fetch() {
        curl -fsSL --proto '=https' --tlsv1.2 -o "$tmp/$1" "$base/$1" || die "could not download $base/$1"
    }
    fetch SHA256SUMS
    # Releases before 0.1.1 have one zip for both types of Mac.
    grep -q "  $APP_ZIP\$" "$tmp/SHA256SUMS" || APP_ZIP="Turlupin-macos.zip"
    for f in "$APP_ZIP" example.toml; do
        fetch "$f"
        grep "  $f\$" "$tmp/SHA256SUMS" >> "$tmp/wanted" || die "$f is missing from SHA256SUMS"
    done
    (cd "$tmp" && shasum -a 256 -c -s wanted) || die "checksum mismatch, nothing was installed"
    ditto -x -k "$tmp/$APP_ZIP" "$tmp/app"
    app_src="$tmp/app/$APP_NAME"
    example="$tmp/example.toml"
fi

# Keep an existing install where it is: two copies would confuse macOS.
if [ -d "$HOME/Applications/$APP_NAME" ]; then
    apps="$HOME/Applications"
elif [ -d "/Applications/$APP_NAME" ] || [ -w /Applications ]; then
    apps="/Applications"
else
    apps="$HOME/Applications"
fi
dest="$apps/$APP_NAME"

# A running copy keeps the old binary, so quit it and wait until it is gone.
osascript -e "quit app id \"$BUNDLE_ID\"" > /dev/null 2>&1 || true
i=0
while pgrep -x turlupin > /dev/null && [ "$i" -lt 50 ]; do
    sleep 0.1
    i=$((i + 1))
done

mkdir -p "$apps"
# Copy first, then swap: a failed copy must not leave the default browser missing.
new="$apps/.$APP_NAME.new"
rm -rf "$new"
ditto "$app_src" "$new"
# A zip downloaded in a browser is quarantined, and macOS would block the app.
xattr -dr com.apple.quarantine "$new" 2> /dev/null || true
rm -rf "$dest"
mv "$new" "$dest"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$dest"
echo "installed $dest"

# Lets the browser extension start Turlupin, in each Chromium browser installed.
for data in BraveSoftware/Brave-Browser BraveSoftware/Brave-Origin BraveSoftware/Brave-Browser-Nightly \
    Google/Chrome "Google/Chrome Beta" "Google/Chrome Canary" Chromium "Microsoft Edge" Vivaldi \
    WaveboxApp net.imput.helium Comet Yandex/YandexBrowser com.operasoftware.Opera \
    com.operasoftware.OperaGX EcosiaBrowser; do
    dir="$HOME/Library/Application Support/$data"
    [ -d "$dir" ] || continue
    mkdir -p "$dir/NativeMessagingHosts"
    cat > "$dir/NativeMessagingHosts/$BUNDLE_ID.json" <<JSON
{
  "name": "$BUNDLE_ID",
  "description": "Turlupin",
  "path": "$dest/Contents/MacOS/turlupin",
  "type": "stdio",
  "allowed_origins": ["chrome-extension://$EXTENSION_ID/"]
}
JSON
done

if [ ! -f "$CONFIG" ]; then
    mkdir -p "$(dirname "$CONFIG")"
    cp "$example" "$CONFIG"
    echo "wrote $CONFIG: edit it to set your profiles"
fi
echo "next: in System Settings > Desktop & Dock, set Default web browser to Turlupin"
echo "for links clicked inside the browser, load this folder as an unpacked extension in each profile:"
echo "  $dest/Contents/Resources/extension"
