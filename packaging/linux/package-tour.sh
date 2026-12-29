#!/usr/bin/env bash
# Pack the release builds of the tour's three programs into a download:
# OUT_DIR/kremvax-tour-VERSION-linux-x86_64.tar.gz.
#
#   cargo build --release --locked -p kremvax-client \
#       --example local-relay --example sample-showcase --example sample-bad-actors
#   packaging/linux/package-tour.sh OUT_DIR
#
# Build them in a command of their own, as above: built along with kremvax
# and kremvax-gui, they turn on test features in those two.
#
# Run it from the top of the repository. Like package.sh, it fails if a
# program needs a newer glibc than GLIBC_MAX, 2.35 unless set.

set -euo pipefail

out=$1
bin=${CARGO_TARGET_DIR:-target}/release/examples
glibc_max=${GLIBC_MAX:-2.35}
programs=(local-relay sample-showcase sample-bad-actors)

for program in "${programs[@]}"; do
    needs=$(objdump -T "$bin/$program" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
    needs=${needs#GLIBC_}
    if [ "$(printf '%s\n' "$needs" "$glibc_max" | sort -V | tail -1)" != "$glibc_max" ]; then
        echo "package-tour.sh: $program needs glibc $needs, but should run on $glibc_max" >&2
        exit 1
    fi
    echo "$program needs glibc $needs"
done

version=$(cargo pkgid -p kremvax-client)
version=${version##*[@#]}
name=kremvax-tour-$version-linux-x86_64
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/$name"

install -m755 "${programs[@]/#/$bin/}" "$work/$name"
install -m644 LICENSE-MIT LICENSE-APACHE "$work/$name"
sed "s/@VERSION@/$version/" packaging/linux/README-tour.txt >"$work/$name/README.txt"
packaging/third-party-licenses.py --package kremvax-client \
    >"$work/$name/THIRD-PARTY-LICENSES.txt"

# The same input gives the same archive, as in package.sh.
tar --create --directory "$work" --sort=name --owner=0 --group=0 --numeric-owner \
    --mode=u+rwX,go+rX,go-w \
    --mtime="@$(git log -1 --format=%ct)" "$name" | gzip -9n >"$out/$name.tar.gz"
echo "$out/$name.tar.gz"
