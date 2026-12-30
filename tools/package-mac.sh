#!/usr/bin/env bash
# Builds Seny UI.app for Apple silicon and Intel and packs it into
# dist/Seny-UI-<version>-mac.dmg. Runs on a Mac.
#   --debug   one chip, with extra checks, for the rehearsal; no disk image
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=12.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build="${CARGO_TARGET_DIR:-target}"
app="dist/mac/Seny UI.app"
rm -rf dist/mac
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/assets" "$app/Contents/Resources/docs"

if [ "${1:-}" = --debug ]; then
  cargo build --locked -p seny
  cp "$build/debug/Seny" "$app/Contents/MacOS/Seny"
else
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --locked --release -p seny --target "$t"
  done
  lipo -create -output "$app/Contents/MacOS/Seny" "$build"/{aarch64,x86_64}-apple-darwin/release/Seny
fi

res="$app/Contents/Resources"
sed "s/@VERSION@/$version/" package/mac/Info.plist > "$app/Contents/Info.plist"
cp package/mac/Seny.icns package/mac/star.pdf "$res/"
cp -R skins wallpapers "$res/"
cp -R assets/fonts "$res/fonts"
cp -R assets/licenses "$res/licenses"
cp LICENSE "$res/licenses/Seny UI.txt"
cp assets/demo-cover.png "$res/assets/"
cp docs/*.txt "$res/docs/"
python3 tools/crate_licenses.py aarch64-apple-darwin "$res/licenses/Rust packages.txt"

# Signed without a certificate: enough for the Mac to run it and to remember
# which permissions it was given.
codesign --force --sign - --identifier com.banglaitstudio.seny "$app"
codesign --verify --strict "$app"
[ "${1:-}" = --debug ] && exit 0

ln -s /Applications dist/mac/Applications
cp "package/mac/Read me first.txt" dist/mac/
out="dist/Seny-UI-$version-mac.dmg"
rm -f "$out"
# The disk image service of a busy machine sometimes needs a second try.
for try in 1 2 3; do
  hdiutil create -volname "Seny UI" -srcfolder dist/mac -format UDZO -ov "$out" && break
  [ "$try" = 3 ] && exit 1
  sleep 5
done
echo "$out"
