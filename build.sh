#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --locked --release
app=build/Wynd.app
mkdir -p "$app/Contents/MacOS"
cp target/release/wynd "$app/Contents/MacOS/Wynd"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Wynd</string>
<key>CFBundleExecutable</key><string>Wynd</string>
<key>CFBundleIdentifier</key><string>com.esakalys.wynd</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
codesign --force --sign "${SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"
