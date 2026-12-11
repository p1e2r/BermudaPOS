#!/usr/bin/env bash
# Wraps target/release/kasir into "BermudaPOS.app" with the icon, then zips it.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP="dist/BermudaPOS.app"
rm -rf "$APP" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/kasir "$APP/Contents/MacOS/BermudaPOS"
cp assets/icon/icon.icns "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>BermudaPOS</string>
  <key>CFBundleDisplayName</key><string>BermudaPOS</string>
  <key>CFBundleIdentifier</key><string>io.github.p1e2r.bermudapos</string>
  <key>CFBundleExecutable</key><string>BermudaPOS</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --deep -s - "$APP" 2>/dev/null || true
(cd dist && ditto -c -k --keepParent "BermudaPOS.app" "BermudaPOS-macOS.zip")
echo "Built dist/BermudaPOS-macOS.zip"
