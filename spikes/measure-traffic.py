#!/usr/bin/env python3
"""How much a program on this computer sends and receives, minute by minute.

usage: measure-traffic.py [--minutes N] PROGRAM...

    measure-traffic.py --minutes 10 Amethyst kremvax-gui

PROGRAM is the name of a program's file, or part of it. It may start before
or after this does. Ctrl-C stops early and still prints the result.

It reads the counters Linux keeps for each connection, with `ss`, four times
a second. It contacts nobody, and sees how much is sent, never what. What a
connection sends in its last quarter of a second can be missed.

"Sends" are packets with something in them. A small question to a relay is
one, so they say roughly how many questions a program asks.
"""

import os
import re
import subprocess
import sys
import time

EVERY = 0.25
FIELDS = ("bytes_sent", "bytes_received", "data_segs_out", "data_segs_in")


def program(pid, cache={}):
    """The name of the file a process runs."""
    if pid not in cache:
        try:
            cache[pid] = os.path.basename(os.readlink(f"/proc/{pid}/exe"))
        except OSError:
            cache[pid] = ""
    return cache[pid]


def connections(wanted):
    """The open connections of the wanted programs, with their counters."""
    out = subprocess.run(["ss", "-tinpHO"], capture_output=True, text=True).stdout
    found = {}
    for line in out.splitlines():
        parts = line.split()
        owner = re.search(r"pid=(\d+)", line)
        if len(parts) < 5 or not owner:
            continue
        name = program(owner[1])
        if not any(w.lower() in name.lower() for w in wanted):
            continue
        counts = [re.search(rf"\b{f}:(\d+)", line) for f in FIELDS]
        found[(name, owner[1], parts[3], parts[4])] = [
            int(c[1]) if c else 0 for c in counts
        ]
    return found


def kb(n):
    return f"{n / 1000:,.1f}"


def main():
    args = sys.argv[1:]
    minutes = 10.0
    if args[:1] == ["--minutes"] and len(args) > 1:
        minutes, args = float(args[1]), args[2:]
    if not args or args[0].startswith("-"):
        print(__doc__.strip())
        return 0 if args[:1] in (["-h"], ["--help"]) else 2

    start = time.time()
    # What was sent before this started doesn't count.
    before = connections(args)
    last = dict(before)
    seen = {key: [start, start] for key in before}
    per_minute = {}
    most_open = {}
    print(f"Measuring {', '.join(args)} for {minutes:g} minutes. Ctrl-C stops early.")
    try:
        while time.time() - start < minutes * 60:
            time.sleep(EVERY)
            now = time.time()
            minute = int((now - start) // 60)
            open_now = connections(args)
            for key, counts in open_now.items():
                old = last.get(key, [0] * 4)
                if counts[0] < old[0]:
                    old = [0] * 4  # Another connection from the same port.
                row = per_minute.setdefault((key[0], minute), [0, 0, 0, 0, 0])
                for i in range(4):
                    row[i] += counts[i] - old[i]
                row[4] += key not in seen
                seen.setdefault(key, [now, now])[1] = now
                last[key] = counts
            for name in {key[0] for key in open_now}:
                n = sum(key[0] == name for key in open_now)
                most_open[name, minute] = max(most_open.get((name, minute), 0), n)
    except KeyboardInterrupt:
        print()
    lasted = time.time() - start

    names = sorted({name for name, _ in per_minute})
    if not names:
        print("None of these programs had a connection open.")
        return 1
    for name in names:
        rows = {m: r for (n, m), r in per_minute.items() if n == name}
        print(f"\n{name}")
        print("  minute   KB up  KB down   sends  new connections  open at most")
        for m in range(max(rows) + 1):
            r = rows.get(m, [0] * 5)
            print(
                f"  {m + 1:>6} {kb(r[0]):>7} {kb(r[1]):>8} {r[2]:>7} {r[4]:>16}"
                f" {most_open.get((name, m), 0):>13}"
            )
        total = [sum(r[i] for r in rows.values()) for i in range(5)]
        print(
            f"  {'all':>6} {kb(total[0]):>7} {kb(total[1]):>8} {total[2]:>7}"
            f" {total[4]:>16}"
        )

        print("  the busiest connections, by address:")
        print("       KB up  KB down   sends   open for  still open  address")
        mine = [key for key in last if key[0] == name]

        def spent(key):
            old = before.get(key, [0] * 4)
            return [a - b if a >= b else a for a, b in zip(last[key], old)]

        for key in sorted(mine, key=lambda k: -sum(spent(k)[:2]))[:25]:
            c, (first, end) = spent(key), seen[key]
            still = start + lasted - end < 2
            print(
                f"     {kb(c[0]):>7} {kb(c[1]):>8} {c[2]:>7} {end - first:>8.0f} s"
                f" {'yes' if still else 'no':>11}  {key[3]}"
            )
    print(f"\nMeasured for {lasted / 60:.1f} minutes.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
