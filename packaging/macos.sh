#!/usr/bin/env bash
# Package the macOS build as "DB Run.app" inside a .zip, ad-hoc signed.
# Usage: packaging/macos.sh <version> <platform-name> <output-dir>
set -euo pipefail

version="$1"; platform="$2"; out="$3"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
name="dbrun-${version}-${platform}"
stage="$(mktemp -d)/${name}"
app="${stage}/DB Run.app"
mkdir -p "${app}/Contents/MacOS" "${app}/Contents/Resources"
cp target/release/dbrun "${app}/Contents/MacOS/dbrun"

# Icon: build an .icns from the 512 px logo.
iconset="$(mktemp -d)/dbrun.iconset"
mkdir -p "$iconset"
for size in 16 32 64 128 256 512; do
  sips -z "$size" "$size" assets/logo-512.png --out "${iconset}/icon_${size}x${size}.png" >/dev/null
done
cp "${iconset}/icon_32x32.png" "${iconset}/icon_16x16@2x.png"
cp "${iconset}/icon_64x64.png" "${iconset}/icon_32x32@2x.png"
cp "${iconset}/icon_256x256.png" "${iconset}/icon_128x128@2x.png"
cp "${iconset}/icon_512x512.png" "${iconset}/icon_256x256@2x.png"
cp assets/logo-512.png "${iconset}/icon_512x512@2x.png"
rm -f "${iconset}/icon_64x64.png"
iconutil -c icns "$iconset" -o "${app}/Contents/Resources/dbrun.icns"

cat > "${app}/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>DB Run</string>
  <key>CFBundleDisplayName</key><string>DB Run</string>
  <key>CFBundleIdentifier</key><string>com.awandigitals.dbrun</string>
  <key>CFBundleExecutable</key><string>dbrun</string>
  <key>CFBundleIconFile</key><string>dbrun</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
</dict>
</plist>
PLIST

# Ad-hoc signature: Apple Silicon refuses to run unsigned bundles. It is not a Developer ID
# signature, so Gatekeeper still asks the user to confirm the first launch.
codesign --force --deep --sign - "$app"

cp LICENSE README.md README.id.md THIRD-PARTY-NOTICES.md SECURITY.md CHANGELOG.md "$stage/"
(cd "$(dirname "$stage")" && ditto -c -k --keepParent "$name" "${out}/${name}.zip")
ls -l "$out"
