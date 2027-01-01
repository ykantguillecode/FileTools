#!/usr/bin/env bash
# Build an installable Debian package for FileTools.
set -euo pipefail

cd "$(dirname "$0")/.."

package="filetools"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
deb_version="${version/-/\~}"
arch="$(dpkg --print-architecture)"
root="target/deb-root"
output="dist/${package}_${deb_version}_${arch}.deb"

cargo build --release -p filetools

rm -rf "$root"
install -Dm755 target/release/filetools "$root/usr/bin/filetools"
install -Dm644 packaging/filetools.desktop \
    "$root/usr/share/applications/filetools.desktop"
install -Dm644 packaging/filetools-dolphin.desktop \
    "$root/usr/share/kio/servicemenus/filetools.desktop"
install -Dm644 packaging/filetools.nemo_action \
    "$root/usr/share/nemo/actions/filetools.nemo_action"
install -Dm644 packaging/filetools-nautilus.py \
    "$root/usr/share/nautilus-python/extensions/filetools.py"
install -Dm644 assets/icons/filetools.svg \
    "$root/usr/share/icons/hicolor/scalable/apps/filetools.svg"
for size in 48 128 256 512; do
    suffix="-$size"
    [ "$size" = 256 ] && suffix=""
    install -Dm644 "assets/icons/filetools$suffix.png" \
        "$root/usr/share/icons/hicolor/${size}x$size/apps/filetools.png"
done
install -Dm644 packaging/copyright "$root/usr/share/doc/filetools/copyright"
install -Dm644 assets/fonts/OFL-1.1.txt \
    "$root/usr/share/doc/filetools/Inter-OFL-1.1.txt"

# Library packages the binary actually links against on this release.
shlibs="$(
    ldd target/release/filetools |
        awk '/=> \// { print $3 }' |
        sort -u |
        while read -r library; do
            dpkg -S "$library" 2>/dev/null || true
        done |
        cut -d: -f1 |
        sort -u |
        paste -sd, -
)"
if [ -z "$shlibs" ]; then
    echo "could not resolve the binary's shared-library dependencies" >&2
    exit 1
fi

mkdir -p "$root/DEBIAN"
installed_size="$(du -sk "$root/usr" | cut -f1)"
cat > "$root/DEBIAN/control" <<EOF
Package: $package
Version: $deb_version
Architecture: $arch
Maintainer: ykantguillecode <guillermo.fernandez.283@gmail.com>
Installed-Size: $installed_size
Depends: $shlibs, libegl1, libxkbcommon-x11-0, curl, ffmpeg, poppler-utils, tesseract-ocr, tesseract-ocr-eng
Recommends: python3, python3-nautilus, yt-dlp
Section: utils
Priority: optional
Description: Local tools for documents, text, images, audio and video
 FileTools converts PDFs to Markdown, DOCX, text, SVG or images, runs OCR,
 converts and resizes images, converts audio and video, cleans and re-encodes
 text, renames batches, writes checksums, finds duplicate files, reads text off
 the screen, downloads files from web links and audio or video from YouTube.
 .
 Files are processed on this computer. Only the two download tools use the
 network; YouTube needs yt-dlp (or uv). The optional MarkItDown and pdf2docx
 converters need uv or the matching Python packages installed separately.
EOF

mkdir -p dist
dpkg-deb --build --root-owner-group "$root" "$output"
dpkg-deb --info "$output"
sha256sum "$output"
