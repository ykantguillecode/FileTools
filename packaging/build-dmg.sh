#!/usr/bin/env bash
# .dmg universal en dist/. Solo en macOS.
set -euo pipefail

cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/dmg/FileTools.app

for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked -p filetools --target "$target"
done

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/icon.iconset" dist
lipo -create -output "$app/Contents/MacOS/filetools" \
    target/{aarch64,x86_64}-apple-darwin/release/filetools

for size in 16 32 128 256 512; do
    sips -z $size $size assets/icons/filetools-512.png --out "$work/icon.iconset/icon_${size}x$size.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$app/Contents/Resources/filetools.icns"
cp LICENSE assets/fonts/OFL-1.1.txt "$app/Contents/Resources/"
# Acción rápida de Finder; va dentro de la app, antes de firmar.
cp -R "packaging/Convert with FileTools.workflow" "$app/Contents/Resources/"
plutil -lint "$app/Contents/Resources/Convert with FileTools.workflow/Contents/"{Info.plist,document.wflow}

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>FileTools</string>
    <key>CFBundleIdentifier</key><string>io.github.ykantguillecode.filetools</string>
    <key>CFBundleExecutable</key><string>filetools</string>
    <key>CFBundleIconFile</key><string>filetools</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${version%%-*}</string>
    <key>CFBundleVersion</key><string>${version%%-*}</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# shortcut: firma ad hoc sin notarizar; firmar de verdad si hay cuenta de Apple Developer.
codesign --force --deep --sign - "$app"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -volname FileTools -srcfolder "$work/dmg" -ov -format UDZO "dist/FileTools-$version-universal.dmg"
