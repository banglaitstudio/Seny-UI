#!/usr/bin/env bash
# Builds Seny.exe and packs everything people need into dist/Seny-UI-<version>.zip
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build="${CARGO_TARGET_DIR:-target}/$target/release"

cargo build --locked --release -p seny --target "$target"

out="dist/Seny UI"
rm -rf dist
mkdir -p "$out/app/assets" "$out/app/docs"
cp "$build/Seny.exe" "$out/app/"
cp -r skins wallpapers "$out/app/"
cp -r assets/fonts "$out/app/fonts"
cp -r assets/licenses "$out/app/licenses"
cp LICENSE "$out/app/licenses/Seny UI.txt"
cp assets/demo-cover.png "$out/app/assets/"
cp docs/*.txt "$out/app/docs/"
cp package/install.bat package/uninstall.bat package/README.txt "$out/"
python3 tools/crate_licenses.py "$target" "$out/app/licenses/Rust packages.txt"

# Notepad and cmd want Windows line endings.
find "$out" -type f \( -name '*.bat' -o -name '*.txt' -o -name '*.toml' \) -exec sed -i 's/\r$//; s/$/\r/' {} +

(cd dist && zip -q -r -X "Seny-UI-$version.zip" "Seny UI")
echo "dist/Seny-UI-$version.zip"
