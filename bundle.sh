#!/bin/sh
# Build dist/Turlupin.app. With --universal, the app runs on Apple silicon and Intel.
# VERSION sets the app's version (default 0.1.0). Needs Rust and Bun.
set -e
cd "$(dirname "$0")"
app=dist/Turlupin.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
if [ "$1" = --universal ]; then
  cargo build --release --target aarch64-apple-darwin --target x86_64-apple-darwin
  lipo -create -output "$app/Contents/MacOS/turlupin" \
    target/aarch64-apple-darwin/release/turlupin target/x86_64-apple-darwin/release/turlupin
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
