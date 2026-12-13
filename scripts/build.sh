#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
host=$(rustc -vV | awk '/^host:/ {print $2}')
if [[ ! -x bin/ffmpeg-$host || ! -f bin/FFmpeg-LICENSE.txt ]]; then
  scripts/ffmpeg.sh
fi
cargo build --locked --release --features custom-protocol
cargo tauri bundle --bundles app --features custom-protocol
app=target/release/bundle/macos/MakeLapse.app
codesign --force --sign - "$app/Contents/MacOS/ffmpeg"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
