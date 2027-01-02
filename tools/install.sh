#!/usr/bin/env bash
# Install kremvax, kremvax-relays and kremvax-gui from this checkout, over
# the ones installed before. They go where `cargo install` puts programs,
# usually ~/.cargo/bin.
#
#   tools/install.sh
#
# Run it from any folder. It installs the code as it is now, with changes
# that aren't committed. It stops at the first program that fails; those
# before it are installed.

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Name the Rust version that rust-toolchain.toml pins. `cargo install` would
# use it anyway, but warn that it isn't the default one.
cargo=(cargo)
if command -v rustup >/dev/null; then
    toolchain=$(rustup show active-toolchain | cut -d' ' -f1)
    cargo=(cargo "+$toolchain")
fi

# The graphical client last: it takes longest, and needs more libraries.
for folder in crates/kremvax-cli spikes/relays crates/kremvax-gui; do
    if ! "${cargo[@]}" install --locked --path "$folder"; then
        echo "install.sh: couldn't install $folder" >&2
        exit 1
    fi
done

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
commit=$(git rev-parse --short HEAD)
changes=
if [ -n "$(git status --porcelain)" ]; then
    changes=", with changes that aren't committed"
fi
echo
echo "Installed kremvax, kremvax-relays and kremvax-gui $version ($commit$changes)."
echo "If Kremvax's window is open, close it and open it again."
