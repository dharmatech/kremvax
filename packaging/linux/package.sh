#!/usr/bin/env bash
# Pack the release builds of kremvax and kremvax-gui into a download:
# OUT_DIR/kremvax-VERSION-linux-x86_64.tar.gz.
#
#   cargo build --release --locked -p kremvax-cli -p kremvax-gui
#   packaging/linux/package.sh OUT_DIR
#
# Run it from the top of the repository. It fails if a program needs a
# newer glibc than GLIBC_MAX, 2.35 unless set: programs run on the glibc
# they were built with and later ones, so build on the oldest system to be
# supported, Ubuntu 22.04.

set -euo pipefail

out=$1
bin=${CARGO_TARGET_DIR:-target}/release
glibc_max=${GLIBC_MAX:-2.35}

for program in kremvax kremvax-gui; do
    needs=$(objdump -T "$bin/$program" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
    needs=${needs#GLIBC_}
    if [ "$(printf '%s\n' "$needs" "$glibc_max" | sort -V | tail -1)" != "$glibc_max" ]; then
        echo "package.sh: $program needs glibc $needs, but should run on $glibc_max" >&2
        exit 1
    fi
    echo "$program needs glibc $needs"
done

version=$("$bin/kremvax" version | cut -d' ' -f2)
name=kremvax-$version-linux-x86_64
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/$name"

install -m755 "$bin/kremvax" "$bin/kremvax-gui" "$work/$name"
install -m644 LICENSE-MIT LICENSE-APACHE crates/kremvax-gui/assets/fonts/OFL.txt "$work/$name"
sed "s/@VERSION@/$version/" packaging/linux/README.txt >"$work/$name/README.txt"
packaging/third-party-licenses.py >"$work/$name/THIRD-PARTY-LICENSES.txt"

# The same input gives the same archive: fixed order, dates, owner and
# permissions.
tar --create --directory "$work" --sort=name --owner=0 --group=0 --numeric-owner \
    --mode=u+rwX,go+rX,go-w \
    --mtime="@$(git log -1 --format=%ct)" "$name" | gzip -9n >"$out/$name.tar.gz"
echo "$out/$name.tar.gz"
