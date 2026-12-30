#!/bin/sh
# Builds Clack.app, for both Apple Silicon and Intel Macs. packaging/sign.sh
# then makes dist/Clack.dmg from it. Run both on a Mac, from the top of the
# repository.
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
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon.png --out "dist/Clack.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/icon.png --out "dist/Clack.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns dist/Clack.iconset -o "$app/Contents/Resources/Clack.icns"
