#!/bin/sh
# Signs the app that packaging/mac.sh built, and makes dist/Clack.dmg and
# dist/Clack-mac.zip.
#
# With a Developer ID Application certificate, from MAC_CERT_P12 (base64) and
# MAC_CERT_PASSWORD or already in this Mac's keychain, it is signed with that.
# With NOTARY_KEY (the text of the .p8 file), NOTARY_KEY_ID and
# NOTARY_ISSUER_ID as well, Apple notarizes it, and it opens without a warning.
# With none of these it still works, but macOS warns about it.
set -eu
app=dist/image/Clack.app
dmg=dist/Clack.dmg
work=$(mktemp -d)
keychain=
old=
clean() {
  if [ -n "$keychain" ]; then
    eval "security list-keychains -d user -s $old"
    security delete-keychain "$keychain" || true
  fi
  rm -rf "$work"
}
trap clean EXIT

if [ -n "${MAC_CERT_P12:-}" ]; then
  # A keychain just for this, gone again at the end.
  password=$(uuidgen)
  old=$(security list-keychains -d user | tr '\n' ' ')
  keychain="$work/clack.keychain-db"
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings -lut 3600 "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  printf %s "$MAC_CERT_P12" | base64 --decode > "$work/cert.p12"
  security import "$work/cert.p12" -k "$keychain" -f pkcs12 -P "${MAC_CERT_PASSWORD:-}" -T /usr/bin/codesign
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
  eval "security list-keychains -d user -s \"$keychain\" $old"
fi
id=$(security find-identity -v -p codesigning ${keychain:+"$keychain"} |
  awk '/"Developer ID Application:/ { print $2; exit }')

if [ -n "$id" ]; then
  echo "Signing with a Developer ID"
  codesign --force --options runtime --timestamp --sign "$id" "$app"
elif [ -n "${MAC_CERT_P12:-}" ]; then
  echo "MAC_CERT_P12 holds no valid Developer ID Application certificate with its key" >&2
  exit 1
else
  # Apple Silicon won't run an app with no signature at all.
  echo "No Developer ID certificate, so macOS will warn about this one"
  codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
# What a Clack that updates itself fetches.
ditto -c -k --keepParent "$app" dist/Clack-mac.zip

ln -sfn /Applications dist/image/Applications
hdiutil create -volname Clack -srcfolder dist/image -format UDZO -ov "$dmg"
[ -n "$id" ] || exit 0
codesign --force --timestamp --sign "$id" "$dmg"

if [ -z "${NOTARY_KEY:-}" ]; then
  echo "Signed, but not notarized: there is no NOTARY_KEY"
  exit 0
fi
printf '%s\n' "$NOTARY_KEY" > "$work/key.p8"
set -- --key "$work/key.p8" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER_ID"
xcrun notarytool submit "$dmg" "$@" --wait --timeout 20m --output-format json > "$work/result.json" || true
cat "$work/result.json"
if [ "$(plutil -extract status raw -o - "$work/result.json")" != Accepted ]; then
  xcrun notarytool log "$(plutil -extract id raw -o - "$work/result.json")" "$@" || true
  exit 1
fi
xcrun stapler staple "$dmg"
spctl --assess --type open --context context:primary-signature --verbose "$dmg"
