#!/bin/bash
# Build ThermalPrint.app as one universal app (Apple Silicon and Intel), with PDFium
# bundled, and package it in a disk image. Run on a Mac with Xcode's command line tools
# and Rust's aarch64-apple-darwin and x86_64-apple-darwin targets installed.
#
# Without signing settings the app is ad-hoc signed: it opens after the person allows it
# once in System Settings → Privacy & Security ("Open Anyway"). To sign and notarize with
# an Apple Developer ID instead, set these (see packaging/macos/README.md):
#   MACOS_SIGNING_IDENTITY  e.g. "Developer ID Application: Name (TEAMID)", in the keychain
#   APPLE_ID, APPLE_TEAM_ID, APPLE_APP_PASSWORD  for notarization (optional)
set -euo pipefail

cd "$(dirname "$0")/../.."
VERSION=$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml | head -n 1)
OUT=${OUT:-target/macos}
APP="$OUT/ThermalPrint.app"
DMG="$OUT/ThermalPrint-$VERSION-macOS-universal.dmg"
PDFIUM_VERSION=8125
PDFIUM_SHA256_arm64=4939bd935ac83ddc09a3a4f038bc43a19cea1660316a3667f26cb07a070e139d
PDFIUM_SHA256_x64=8a5193535b80c7215d8932f6647ae5097465b6dba2811602c21e120c2af112b0
export MACOSX_DEPLOYMENT_TARGET=11.0

if [ -z "${SKIP_CARGO_BUILD:-}" ]; then
    cargo build --release --locked --bin thermalprint --target aarch64-apple-darwin
    cargo build --release --locked --bin thermalprint --target x86_64-apple-darwin
fi

rm -rf "$APP" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
lipo -create -output "$APP/Contents/MacOS/thermalprint" \
    target/aarch64-apple-darwin/release/thermalprint \
    target/x86_64-apple-darwin/release/thermalprint

# The manual pages for `thermalprint` in Terminal and its MCP server.
mkdir -p "$APP/Contents/Resources/man/man1"
cp data/man/thermalprint.1 data/man/thermalprint-mcp.1 "$APP/Contents/Resources/man/man1/"

# PDFium renders imported PDFs. One universal library from the two official builds.
PDFIUM_DIR="$OUT/pdfium"
for arch in arm64 x64; do
    mkdir -p "$PDFIUM_DIR/$arch"
    archive="$PDFIUM_DIR/pdfium-mac-$arch.tgz"
    if [ ! -f "$archive" ]; then
        curl -fsSL -o "$archive" \
            "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/$PDFIUM_VERSION/pdfium-mac-$arch.tgz"
    fi
    expected_var="PDFIUM_SHA256_$arch"
    echo "${!expected_var}  $archive" | shasum -a 256 -c -
    tar -xzf "$archive" -C "$PDFIUM_DIR/$arch" lib/libpdfium.dylib LICENSE licenses
done
lipo -create -output "$APP/Contents/Frameworks/libpdfium.dylib" \
    "$PDFIUM_DIR/arm64/lib/libpdfium.dylib" "$PDFIUM_DIR/x64/lib/libpdfium.dylib"
install_name_tool -id @rpath/libpdfium.dylib "$APP/Contents/Frameworks/libpdfium.dylib"

# The app and document icon, from the 1024 px master.
ICONSET="$OUT/ThermalPrint.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" packaging/macos/icon-1024.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" packaging/macos/icon-1024.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/ThermalPrint.icns"

sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist.in > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

LICENSES="$APP/Contents/Resources/licenses"
mkdir -p "$LICENSES/pdfium"
cp LICENSE "$LICENSES/ThermalPrint.txt"
cp assets/fonts/LICENSE.txt "$LICENSES/FONT-LICENSE-DejaVu.txt"
cp assets/fonts/LICENSE-Noto.txt "$LICENSES/FONT-LICENSE-Noto.txt"
cp assets/fonts/LICENSE-VarelaRound.txt "$LICENSES/FONT-LICENSE-VarelaRound.txt"
cp assets/ai/LICENSE-lobe-icons "$LICENSES/LICENSE-lobe-icons.txt"
cp assets/ai/LICENSE-devicon "$LICENSES/LICENSE-devicon.txt"
cp assets/ai/LICENSE-service-logos "$LICENSES/LICENSE-service-logos.txt"
cp "$PDFIUM_DIR/arm64/LICENSE" "$LICENSES/pdfium/LICENSE"
cp -R "$PDFIUM_DIR/arm64/licenses/." "$LICENSES/pdfium/"

# Apple Silicon runs only signed code. The library is signed first, then the app around it.
if [ -n "${MACOS_SIGNING_IDENTITY:-}" ]; then
    codesign --force --timestamp --options runtime --sign "$MACOS_SIGNING_IDENTITY" \
        "$APP/Contents/Frameworks/libpdfium.dylib"
    # The hardened runtime blocks the microphone unless the app asks for it (voice typing).
    codesign --force --timestamp --options runtime --entitlements packaging/macos/entitlements.plist \
        --sign "$MACOS_SIGNING_IDENTITY" "$APP"
else
    codesign --force --deep --sign - "$APP"
fi
codesign --verify --deep --strict --verbose=2 "$APP"

# A disk image with the app and a shortcut to Applications, to drag it across.
STAGING="$OUT/dmg"
rm -rf "$STAGING"
mkdir -p "$STAGING"
cp -R "$APP" "$STAGING/"
ln -s /Applications "$STAGING/Applications"
# hdiutil's own size estimate can come out too small for the app and fail with "No space
# left on device", so give it the app's size plus room to spare.
SIZE_MB=$(( $(du -sm "$STAGING" | cut -f1) * 13 / 10 + 50 ))
hdiutil create -volname "ThermalPrint $VERSION" -srcfolder "$STAGING" -fs HFS+ -size "${SIZE_MB}m" \
    -ov -format UDZO "$DMG"
rm -rf "$STAGING"

if [ -n "${MACOS_SIGNING_IDENTITY:-}" ]; then
    codesign --force --timestamp --sign "$MACOS_SIGNING_IDENTITY" "$DMG"
    if [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ]; then
        xcrun notarytool submit "$DMG" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
            --password "$APPLE_APP_PASSWORD" --wait
        xcrun stapler staple "$DMG"
    fi
fi

echo "Built $DMG"
