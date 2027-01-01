#!/usr/bin/env bash
# .deb, .rpm y .AppImage en dist/; los dos últimos salen del contenido del .deb.
# Necesita lo de build-deb.sh, rpmbuild y la variable APPIMAGETOOL.
set -euo pipefail

cd "$(dirname "$0")/.."
root=$PWD
: "${APPIMAGETOOL:?ruta a appimagetool}"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
packaging/build-deb.sh

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -a target/deb-root "$work/AppDir"
rm -rf "$work/AppDir/DEBIAN"

cat > "$work/filetools.spec" <<SPEC
Name: filetools
Version: ${version/-/\~}
Release: 1
Summary: Local tools for documents, text, images, audio and video
License: GPL-3.0-or-later
URL: https://github.com/ykantguillecode/FileTools
# Programas externos: la app dice cuál falta.
Recommends: /usr/bin/ffmpeg poppler-utils tesseract yt-dlp curl nautilus-python

%global debug_package %{nil}
%global __os_install_post %{nil}

%description
Desktop app to convert and process documents, images, audio, video and text locally.

%install
cp -a $work/AppDir/. %{buildroot}/

%files
/usr/bin/filetools
/usr/share/applications/filetools.desktop
/usr/share/kio/servicemenus/filetools.desktop
/usr/share/nemo/actions/filetools.nemo_action
/usr/share/nautilus-python/extensions/filetools.py
/usr/share/icons/hicolor/*/apps/filetools.*
/usr/share/doc/filetools
SPEC
rpmbuild -bb --define "_topdir $work/rpm" --define "_rpmdir $root/dist" \
    --define "_rpmfilename %{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}.rpm" "$work/filetools.spec"

# shortcut: el AppImage no incluye bibliotecas (usa las del sistema); linuxdeploy si falla en alguna distro.
# El AppImage tampoco instala entradas de menú contextual: solo el .deb y el .rpm.
ln -s usr/bin/filetools "$work/AppDir/AppRun"
cp packaging/filetools.desktop assets/icons/filetools.png "$work/AppDir/"
ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run "$work/AppDir" "dist/FileTools-$version-x86_64.AppImage"
ls -l dist
