#!/bin/zsh
# Build the release binary and wrap it into "dist/FW Deck.app".
set -e
cd "$(dirname "$0")/.."
# rustup installs cargo here, and not every shell has it on PATH.
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release --manifest-path src-tauri/Cargo.toml
version=$(grep -m1 '^version' src-tauri/Cargo.toml | cut -d'"' -f2)

app="dist/FW Deck.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" src-tauri/target/icon.iconset
# Move a fresh copy into place so a running app is not overwritten mid-use.
cp src-tauri/target/release/fwdeck src-tauri/target/fwdeck.new
mv -f src-tauri/target/fwdeck.new "$app/Contents/MacOS/fwdeck"

for size in 16 32 128 256; do
  sips -z $size $size src-tauri/icons/icon.png --out src-tauri/target/icon.iconset/icon_${size}x${size}.png >/dev/null
  double=$((size * 2))
  sips -z $double $double src-tauri/icons/icon.png --out src-tauri/target/icon.iconset/icon_${size}x${size}@2x.png >/dev/null
done
iconutil -c icns src-tauri/target/icon.iconset -o "$app/Contents/Resources/icon.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>FW Deck</string>
  <key>CFBundleDisplayName</key><string>FW Deck</string>
  <key>CFBundleIdentifier</key><string>vn.fwdeck.desktop</string>
  <key>CFBundleExecutable</key><string>fwdeck</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
  <key>NSLocalNetworkUsageDescription</key><string>Find and update firmware on devices in the local network.</string>
  <key>NSBluetoothAlwaysUsageDescription</key><string>Update firmware on devices over Bluetooth LE.</string>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "Built: $app"
