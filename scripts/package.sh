#!/bin/sh
# Assemble Alena.app and a .dmg with SHA-256. Signed with ALENA_SIGN_ID, else the local
# "Alena Local" certificate if the keychain has it, else ad-hoc. An ad-hoc signature changes
# every build, so Keychain asks for permission again. Notarization is not performed here.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
scripts/build.sh release
out=${ALENA_OUT:-dist}
app=$out/Alena.app
rm -rf "$app" "$out"/Alena-*.dmg
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$(swift build --package-path apps/macos -c release --show-bin-path)/Alena" "$app/Contents/MacOS/Alena"
cp target/release/alenad "$app/Contents/MacOS/alenad"
# alenad starts it from its own folder.
cp target/release/alena-voice-worker "$app/Contents/MacOS/alena-voice-worker"
# The CLI shares the app's name apart from case, so it lives outside MacOS/.
cp target/release/alena "$app/Contents/Resources/alena"
cp -R prompts "$app/Contents/Resources/prompts"
cp Cargo.lock "$app/Contents/Resources/Cargo.lock"
cargo metadata --format-version 1 --locked | python3 -I scripts/third-party.py > "$app/Contents/Resources/THIRD_PARTY.md"
sed "s/__VERSION__/$version/g" apps/macos/Resources/Info.plist > "$app/Contents/Info.plist"
identity=${ALENA_SIGN_ID:-}
if [ -z "$identity" ]; then
  identity=-
  if security find-identity -p codesigning | grep -q '"Alena Local"'; then identity="Alena Local"; fi
fi
# Fixed identifiers: the Keychain permission is bound to identifier + certificate.
codesign --force --options runtime --identifier app.alena.alenad --sign "$identity" "$app/Contents/MacOS/alenad"
codesign --force --options runtime --identifier app.alena.voice-worker --sign "$identity" "$app/Contents/MacOS/alena-voice-worker"
codesign --force --options runtime --identifier app.alena.cli --sign "$identity" "$app/Contents/Resources/alena"
codesign --force --options runtime --entitlements apps/macos/Resources/Alena.entitlements --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
dmg=$out/Alena-$version.dmg
hdiutil create -quiet -volname Alena -srcfolder "$app" -ov -format UDZO "$dmg"
(cd "$out" && shasum -a 256 "Alena-$version.dmg" > "Alena-$version.dmg.sha256")
echo "$dmg"
