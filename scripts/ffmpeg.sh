#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p bin
cd bin
version=8.0.1
if [[ ! -f ffmpeg.tar.xz ]]; then
  curl -fL --retry 3 "https://ffmpeg.org/releases/ffmpeg-$version.tar.xz" -o ffmpeg.tar.xz
fi
echo '05ee0b03119b45c0bdb4df654b96802e909e0a752f72e4fe3794f487229e5a41  ffmpeg.tar.xz' | shasum -a 256 -c -
tar xf ffmpeg.tar.xz
cd "ffmpeg-$version"
./configure --disable-everything --disable-autodetect --disable-doc --disable-debug \
  --disable-ffplay --disable-ffprobe --disable-network --enable-videotoolbox \
  --enable-protocol=file,pipe --enable-demuxer=rawvideo --enable-decoder=rawvideo \
  --enable-filter=scale,format --enable-encoder=hevc_videotoolbox --enable-muxer=mov
make -j8 ffmpeg
cp ffmpeg "../ffmpeg-$(rustc -vV | awk '/^host:/ {print $2}')"
cp COPYING.LGPLv2.1 ../FFmpeg-LICENSE.txt
