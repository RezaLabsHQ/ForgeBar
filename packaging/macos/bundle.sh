#!/bin/sh
# Wrap a build in ForgeBar.app under dist/: bundle.sh [PROGRAM]
# The signature is ad-hoc: it lets the app run, but does not name a known developer.
set -eu
cd "$(dirname "$0")/../.."
program=${1:-target/release/forgebar}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
version=${version%%-*}
app=dist/ForgeBar.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
cp "$program" "$app/MacOS/forgebar"
cp assets/logo/forgebar.icns "$app/Resources/"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>ForgeBar</string>
<key>CFBundleIdentifier</key><string>com.rezalabshq.forgebar</string>
<key>CFBundleExecutable</key><string>forgebar</string>
<key>CFBundleIconFile</key><string>forgebar</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppleEventsUsageDescription</key><string>ForgeBar pastes text into the app you were using, moves windows where you tell it to and runs power commands you choose.</string>
</dict></plist>
PLIST
if [ -f dist/THIRD-PARTY-LICENSES.txt ]; then cp dist/LICENSE.txt dist/THIRD-PARTY-LICENSES.txt "$app/Resources/"; fi
# The hardened runtime stops other programs from loading code into ForgeBar and borrowing
# the access people gave it. The one exception lets it ask System Events for things.
codesign --force --options runtime --entitlements packaging/macos/entitlements.plist --sign - dist/ForgeBar.app
echo "dist/ForgeBar.app"
