#!/bin/bash
# Build the universal macOS app bundle and DMG.  Usage: ./build-macos.sh   (needs the rustup targets aarch64-apple-darwin and x86_64-apple-darwin)
set -euo pipefail
cd "$(dirname "$0")"
VER=${EV_VERSION:-$(grep -m1 '^version' ev-app/Cargo.toml | cut -d'"' -f2)}
OUT=dist; APP=$OUT/SearchEverything.app
rm -rf "$OUT"; mkdir -p "$OUT"
for T in aarch64-apple-darwin x86_64-apple-darwin; do cargo build --release --target $T -p ev-app; done
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create target/aarch64-apple-darwin/release/EverythingRust target/x86_64-apple-darwin/release/EverythingRust -output "$APP/Contents/MacOS/EverythingRust"
cp -R macos/AppIcon.iconset "$OUT/AppIcon.iconset"
iconutil -c icns "$OUT/AppIcon.iconset" -o "$APP/Contents/Resources/AppIcon.icns"; rm -rf "$OUT/AppIcon.iconset"
cat > "$APP/Contents/Info.plist" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Search Everything</string>
<key>CFBundleDisplayName</key><string>Search Everything</string>
<key>CFBundleIdentifier</key><string>com.saleque.everythingrust</string>
<key>CFBundleExecutable</key><string>EverythingRust</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VER</string>
<key>CFBundleVersion</key><string>$VER</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSUIElement</key><false/>
<key>NSHumanReadableCopyright</key><string>Dr. Ahmed Mortuza Saleque</string>
<key>NSDesktopFolderUsageDescription</key><string>Search Everything lists file names in your Desktop folder so you can find them instantly.</string>
<key>NSDocumentsFolderUsageDescription</key><string>Search Everything lists file names in your Documents folder so you can find them instantly.</string>
<key>NSDownloadsFolderUsageDescription</key><string>Search Everything lists file names in your Downloads folder so you can find them instantly.</string>
<key>NSRemovableVolumesUsageDescription</key><string>Search Everything lists file names on external drives so you can find them instantly.</string>
</dict></plist>
PL
# ad-hoc signature (no Developer ID available): keeps Apple Silicon happy; replace with a Developer ID for distribution
codesign --force --deep --sign - "$APP"
# disk image: the app and a link to Applications
STAGE=$OUT/stage; mkdir -p "$STAGE"; ditto "$APP" "$STAGE/SearchEverything.app"; ln -s /Applications "$STAGE/Applications"
for i in 1 2 3; do hdiutil create -volname "Search Everything" -srcfolder "$STAGE" -format UDZO -ov "$OUT/SearchEverything.dmg" && break; sleep 5; done
rm -rf "$STAGE"; test -f "$OUT/SearchEverything.dmg"
echo "built $OUT/SearchEverything.dmg ($VER)"
