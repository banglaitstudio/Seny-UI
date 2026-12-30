#!/usr/bin/env bash
# Draws every picture in README.md. Needs ffmpeg, ImageMagick and: pip install fonttools
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
img=docs/images
run() { cargo run -q --release -p seny-core --example "$@"; }
jpg() { convert "$1" -resize "$2" -sampling-factor 1x1 -strip -interlace Plane -quality "${4:-88}" "$3"; }

python3 tools/readme_badges.py
ffmpeg -v error -y -i wallpapers/Aurora.mp4 -frames:v 1 "$tmp/aurora.png"
AURORA="$tmp/aurora.png" run readme -- "$tmp"
run screens -- "$tmp/aurora.png" "$tmp/s" 1.5 "wallpapers/First Light.jpg" wallpapers/Dune.jpg "wallpapers/Seny Night.jpg" > /dev/null

convert "$tmp/banner.png" -resize 1920x -strip "$img/banner.png"
jpg "$tmp/social.png" 1280x "$img/social-preview.jpg" 92
jpg "$tmp/desktop.png" 2000x "$img/desktop.jpg"
jpg "$tmp/widgets.png" 1800x "$img/widgets.jpg"
for n in bar bubbles invisible mini-dark mini-light; do jpg "$tmp/style-$n.png" 1500x "$img/style-$n.jpg"; done
jpg "$tmp/s/wallpaper.png" 1280x "$img/panel-wallpaper.jpg"
jpg "$tmp/s/taskbar2.png" 1280x "$img/panel-taskbar.jpg"
jpg "$tmp/s/edit.png" 1280x "$img/panel-widget.jpg"
jpg "$tmp/s/bar-default.png" 1280x "$img/panel-quick.jpg"
convert "$tmp/hello-clock.png" -strip "$img/hello-clock.png"
ffmpeg -v error -y -framerate 30 -i "$tmp/film/%04d.png" -c:v libwebp_anim -lossless 0 -q:v 78 -loop 0 "$img/taskbar.webp"
ls -la "$img" | awk '{print $5, $9}'
