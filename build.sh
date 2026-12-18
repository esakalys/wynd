#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --locked --release
app=build/Wynd.app
mkdir -p "$app/Contents/MacOS"
resources="$app/Contents/Resources"
setdir=build/Wynd.iconset
mkdir -p "$resources" "$setdir"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        suffix=""
        if [ "$scale" = 2 ]; then suffix="@2x"; fi
        sips -Z "$((size * scale))" assets/icon.png \
            --out "$setdir/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$setdir" -o "$resources/Wynd.icns"
cp target/release/wynd "$app/Contents/MacOS/Wynd"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Wynd</string>
<key>CFBundleExecutable</key><string>Wynd</string>
<key>CFBundleIconFile</key><string>Wynd.icns</string>
<key>CFBundleIdentifier</key><string>com.esakalys.wynd</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
PLIST
identity="${SIGN_IDENTITY:-}"
if [[ -z "$identity" ]]; then
    identity=$(security find-identity -v -p codesigning | awk '/"Apple Development:/ {print $2; exit}')
fi
codesign --force --sign "${identity:--}" "$app"
codesign --verify --strict "$app"
