#!/bin/zsh
# Builds the ffmpeg bundled in the macOS app: LGPL, decoders and the
# AVFoundation camera in, rawvideo out, no Homebrew libraries linked, so it
# runs on a bare Mac. Intel down to macOS 10.13, Apple Silicon from 11.0.
# Needs Xcode command line tools and nasm (brew install nasm).
# Writes src-tauri/binaries/ffmpeg-<target triple>, as Tauri's externalBin expects.
set -euo pipefail
VERSION=9.1
SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
ROOT=${0:A:h:h}
WORK=$ROOT/target/ffmpeg
DEST=$ROOT/src-tauri/binaries
mkdir -p $WORK $DEST

TARBALL=$WORK/ffmpeg-$VERSION.tar.xz
[[ -f $TARBALL ]] || curl -sSfL -o $TARBALL https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz
echo "$SHA256  $TARBALL" | shasum -a 256 -c -
SRC=$WORK/ffmpeg-$VERSION
[[ -d $SRC ]] || tar -xf $TARBALL -C $WORK

build() {
  local arch=$1 minos=$2 b=$WORK/build-$1
  rm -rf $b && mkdir -p $b && cd $b
  local cross=()
  [[ $arch != $(uname -m) ]] && cross=(--enable-cross-compile)
  PKG_CONFIG_LIBDIR=/nonexistent $SRC/configure \
    --arch=$arch --target-os=darwin $cross \
    --cc="xcrun clang -arch $arch" --cxx="xcrun clang++ -arch $arch" \
    --extra-cflags="-mmacosx-version-min=$minos" --extra-ldflags="-arch $arch -mmacosx-version-min=$minos" \
    --x86asmexe=nasm \
    --disable-autodetect --enable-avfoundation --enable-zlib \
    --disable-gpl --disable-nonfree --enable-static --disable-shared \
    --disable-doc --disable-debug --disable-ffplay --disable-ffprobe --disable-network \
    --disable-encoders --enable-encoder=rawvideo,wrapped_avframe \
    --disable-muxers --enable-muxer=rawvideo,null \
    --disable-devices --enable-indev=avfoundation \
    --disable-protocols --enable-protocol=file,pipe \
    > configure.log
  make -j$(sysctl -n hw.ncpu) ffmpeg > make.log 2>&1
  strip -x ffmpeg
}

build x86_64 10.13 & intel=$!
build arm64 11.0 & arm=$!
wait $intel; wait $arm  # each, so a failed build stops the script

cp $WORK/build-x86_64/ffmpeg $DEST/ffmpeg-x86_64-apple-darwin
cp $WORK/build-arm64/ffmpeg $DEST/ffmpeg-aarch64-apple-darwin
lipo -create -output $DEST/ffmpeg-universal-apple-darwin $DEST/ffmpeg-{x86_64,aarch64}-apple-darwin
for f in $DEST/ffmpeg-*; do
  for a in $(lipo -archs $f); do
    echo "${f:t} $a: $(otool -arch $a -L $f | tail -n +2 | grep -cv -e /System/ -e /usr/lib/) non-system libs"
  done
done
