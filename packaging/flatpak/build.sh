#!/usr/bin/env bash
# Pack kremvax-gui from a Linux archive into a Flatpak:
# OUT_DIR/kremvax-VERSION-linux-x86_64.flatpak.
#
#   packaging/linux/package.sh dist
#   packaging/flatpak/build.sh dist/kremvax-0.*-linux-x86_64.tar.gz OUT_DIR
#
# Run it from the top of the repository. It needs flatpak-builder, and the
# runtime and SDK named in the manifest:
#
#   flatpak install flathub org.freedesktop.{Platform,Sdk}//26.08

set -euo pipefail

archive=$1
out=$2
here=packaging/flatpak
id=io.github.dharmatech.kremvax

name=$(basename "$archive" .tar.gz)
version=${name#kremvax-}
version=${version%-linux-x86_64}
date=$(git log -1 --format=%cs)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/kremvax"

tar xzf "$archive" -C "$work/kremvax" --strip-components=1
cp "$here/$id.desktop" "$here/$id.svg" "$work/kremvax"
sed "s/@VERSION@/$version/g; s/@DATE@/$date/g" "$here/$id.metainfo.xml" \
    >"$work/kremvax/$id.metainfo.xml"
desktop-file-validate "$work/kremvax/$id.desktop"
appstreamcli validate --no-net "$work/kremvax/$id.metainfo.xml"

cp "$here/$id.yaml" "$work"
flatpak-builder --disable-rofiles-fuse --state-dir="$work/state" --repo="$work/repo" \
    "$work/build" "$work/$id.yaml"
# The bundle says where to get the runtime, so installing it works without
# setting up Flathub first.
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    "$work/repo" "$out/$name.flatpak" "$id" stable
echo "$out/$name.flatpak"
