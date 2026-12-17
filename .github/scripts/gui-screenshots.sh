#!/usr/bin/env bash
# Screenshots of kremvax-gui, so CI can show what the Mac build looks like
# to those of us without a Mac.
#
# Fills a local relay with the showcase sample, makes a reader identity
# that follows its groups and trusts two of its people, then captures the
# first-run screen and the main screen in the light and dark themes.
#
#   .github/scripts/gui-screenshots.sh OUT_DIR
#
# Run it from the top of the repository after building kremvax,
# kremvax-gui and the local-relay and sample-showcase examples (debug).
# CAPTURE is the command that saves the screen to the file named after
# it: macOS's screencapture unless set. PORT is the relay's port.

set -euo pipefail

out=$1
mkdir -p "$out"
bin=target/debug
capture=${CAPTURE:-screencapture -x}
port=${PORT:-7777}
relay=ws://127.0.0.1:$port
work=$(mktemp -d)
pids=()

cleanup() {
    # The odd expansion keeps macOS's bash 3.2 happy with an empty list.
    for pid in ${pids[@]+"${pids[@]}"}; do
        kill "$pid" 2>/dev/null || true
    done
    rm -rf "$work"
}
trap cleanup EXIT

# What the machine says about its displays and graphics, to explain a
# blank or missing window.
if command -v system_profiler >/dev/null; then
    system_profiler SPDisplaysDataType >"$out/displays.txt" 2>&1 || true
fi

"$bin/examples/local-relay" "$port" >"$out/relay.log" 2>&1 &
pids+=($!)
for _ in $(seq 50); do
    (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null && break
    sleep 0.2
done

"$bin/examples/sample-showcase" "$relay" | tee "$out/showcase.log"
trusted=$(grep -oE 'kremvax trust npub1[0-9a-z]+' "$out/showcase.log" | cut -d' ' -f3)

reader=$work/reader
k() { "$bin/kremvax" --home "$reader" "$@"; }
{
    k init --relay "$relay"
    k profile set --name reader
    for group in comp.lang.lisp comp.lang.scheme comp.lang.smalltalk \
        comp.lang.forth comp.lang.rust comp.os.plan9 comp.os.linux.misc \
        comp.emacs alt.folklore.computers sci.math rec.games.chess \
        nostr.apps.kremvax; do
        k subscribe "$group"
    done
    for key in $trusted; do
        k trust "$key"
    done
    k sync
} >"$out/reader.log" 2>&1

# Start the GUI, give it time to open and sync, capture the screen, and
# close it. Fails if the GUI quit on its own.
shot() {
    local name=$1 home=$2
    shift 2
    "$bin/kremvax-gui" --home "$home" "$@" >"$out/$name.log" 2>&1 &
    local pid=$!
    pids+=("$pid")
    sleep 12
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "kremvax-gui quit before the $name screenshot; see $name.log" >&2
        return 1
    fi
    $capture "$out/$name.png"
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    echo "Captured $name.png"
}

shot welcome "$work/new" --light
shot main-light "$reader" --light
shot main-dark "$reader" --dark
