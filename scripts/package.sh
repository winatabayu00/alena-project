#!/bin/sh
# Assemble Alena.app and a .dmg with SHA-256. Ad-hoc signed unless ALENA_SIGN_ID names a
# Developer ID identity; notarization is not performed here.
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
# The CLI shares the app's name apart from case, so it lives outside MacOS/.
cp target/release/alena "$app/Contents/Resources/alena"
cp -R prompts "$app/Contents/Resources/prompts"
sed "s/__VERSION__/$version/g" apps/macos/Resources/Info.plist > "$app/Contents/Info.plist"
identity=${ALENA_SIGN_ID:--}
codesign --force --options runtime --sign "$identity" "$app/Contents/MacOS/alenad" "$app/Contents/Resources/alena"
codesign --force --options runtime --entitlements apps/macos/Resources/Alena.entitlements --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
dmg=$out/Alena-$version.dmg
hdiutil create -quiet -volname Alena -srcfolder "$app" -ov -format UDZO "$dmg"
(cd "$out" && shasum -a 256 "Alena-$version.dmg" > "Alena-$version.dmg.sha256")
echo "$dmg"
