#!/bin/sh
# Build dist/Turlupin.app for this Mac, or with --arch arm64 or --arch x86_64 for
# Apple silicon or Intel.
# VERSION sets the app's version (default 0.1.0). Needs Rust and Bun.
set -e
cd "$(dirname "$0")"
app=dist/Turlupin.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
case "${1:-} ${2:-}" in
  "--arch arm64") target=aarch64-apple-darwin ;;
  "--arch x86_64") target=x86_64-apple-darwin ;;
  " ") target="" ;;
  *) echo "usage: bundle.sh [--arch arm64|x86_64]" >&2; exit 1 ;;
esac
if [ -n "$target" ]; then
  cargo build --release --target "$target"
  cp "target/$target/release/turlupin" "$app/Contents/MacOS/"
else
  cargo build --release
  cp target/release/turlupin "$app/Contents/MacOS/"
fi
cp bundle/Info.plist "$app/Contents/"
plutil -replace CFBundleShortVersionString -string "${VERSION:-0.1.0}" "$app/Contents/Info.plist"
plutil -replace CFBundleVersion -string "${VERSION:-0.1.0}" "$app/Contents/Info.plist"
cp assets/AppIcon.icns "$app/Contents/Resources/"
# The extension ships built, without its TypeScript sources.
bun run build:extension
mkdir -p "$app/Contents/Resources/extension"
cp extension/manifest.json extension/options.html extension/background.js extension/options.js \
  "$app/Contents/Resources/extension/"
cp -R extension/icons "$app/Contents/Resources/extension/"
codesign --force --sign - "$app"
