#!/usr/bin/env bash
# Build a Universal (Apple Silicon + Intel) macOS .app bundle and .dmg for littera.
# Run on macOS with Rust targets `aarch64-apple-darwin` and `x86_64-apple-darwin` installed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
APP_NAME="Littera.app"
DMG_NAME="littera-${VERSION}-universal-apple-darwin.dmg"

echo "==> Building aarch64-apple-darwin (release)"
cargo build --release --bin littera --target aarch64-apple-darwin

echo "==> Building x86_64-apple-darwin (release)"
cargo build --release --bin littera --target x86_64-apple-darwin

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

APP_DIR="$STAGE/$APP_NAME"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

echo "==> Creating universal binary via lipo"
lipo -create \
  "target/aarch64-apple-darwin/release/littera" \
  "target/x86_64-apple-darwin/release/littera" \
  -output "$APP_DIR/Contents/MacOS/littera"
chmod +x "$APP_DIR/Contents/MacOS/littera"
lipo -info "$APP_DIR/Contents/MacOS/littera"

echo "==> Generating Littera.icns"
if [[ -f "docs/icon.png" ]] && command -v sips >/dev/null && command -v iconutil >/dev/null; then
  ICONSET="$STAGE/Littera.iconset"
  mkdir -p "$ICONSET"
  for sz in 16 32 128 256 512; do
    sips -z "$sz" "$sz" "docs/icon.png" --out "$ICONSET/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" "docs/icon.png" --out "$ICONSET/icon_${sz}x${sz}@2x.png" >/dev/null
  done
  iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/Littera.icns"
fi

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Littera</string>
  <key>CFBundleExecutable</key>
  <string>littera</string>
  <key>CFBundleIconFile</key>
  <string>Littera</string>
  <key>CFBundleIdentifier</key>
  <string>com.softgrama.littera</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Littera</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key>
  <true/>
</dict>
</plist>
EOF

cp LICENSE "$APP_DIR/Contents/Resources/LICENSE"
cp crates/littera-config/examples/config.toml "$APP_DIR/Contents/Resources/config.toml.example"
if [[ -d "contrib/shell-integration" ]]; then
  cp -r contrib/shell-integration "$APP_DIR/Contents/Resources/shell-integration"
fi

echo "==> Ad-hoc signing $APP_NAME"
codesign --force --deep --sign - "$APP_DIR"

echo "==> Packaging dist/$DMG_NAME"
DMG_ROOT="$STAGE/dmg"
mkdir -p "$DMG_ROOT" dist
cp -R "$APP_DIR" "$DMG_ROOT/$APP_NAME"
ln -s /Applications "$DMG_ROOT/Applications"

rm -f "dist/$DMG_NAME"
hdiutil create \
  -volname "Littera ${VERSION}" \
  -srcfolder "$DMG_ROOT" \
  -ov -format UDZO \
  "dist/$DMG_NAME"

ls -lh "dist/$DMG_NAME"
