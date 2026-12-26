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
install -Dm644 assets/icons/filetools.png \
    "$root/usr/share/icons/hicolor/256x256/apps/filetools.png"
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
Depends: $shlibs, poppler-utils, tesseract-ocr, tesseract-ocr-eng
Recommends: python3
Section: utils
Priority: optional
Description: Local tools for text files, notes, images and PDFs
 FileTools converts PDFs to Markdown, DOCX, text, SVG or images, runs OCR,
 converts and resizes images, cleans and re-encodes text, renames batches,
 writes checksums and finds duplicate files.
 .
 Everything runs on this computer. The optional MarkItDown and pdf2docx
 converters need uv or the matching Python packages installed separately.
EOF

mkdir -p dist
dpkg-deb --build --root-owner-group "$root" "$output"
dpkg-deb --info "$output"
sha256sum "$output"
