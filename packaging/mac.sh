#!/bin/sh
# Builds dist/Clack.dmg: one app for both Apple Silicon and Intel Macs.
# Run on a Mac, from the top of the repository.
set -eu
export MACOSX_DEPLOYMENT_TARGET=11.0
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin

app=dist/image/Clack.app
rm -rf dist
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist/Clack.iconset
lipo -create -output "$app/Contents/MacOS/clack" \
  target/aarch64-apple-darwin/release/clack target/x86_64-apple-darwin/release/clack
cp packaging/Info.plist "$app/Contents/"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon.png --out "dist/Clack.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/icon.png --out "dist/Clack.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns dist/Clack.iconset -o "$app/Contents/Resources/Clack.icns"

# Not an Apple developer signature, but Apple Silicon won't run without one.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications dist/image/Applications
hdiutil create -volname Clack -srcfolder dist/image -format UDZO -ov dist/Clack.dmg
