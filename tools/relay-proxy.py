#!/usr/bin/env python3
"""Count what a client asks a relay on this computer, and what comes back.

usage: relay-proxy.py [--json] LISTEN_PORT RELAY_PORT

Stands between a client and a relay, both on this computer. Point the client
at ws://127.0.0.1:LISTEN_PORT. Ctrl-C prints what went by since the start, or
since Enter was last pressed: press it before the sync you want to measure.
With --json, it prints exact numbers for a program, such as measure-sync.py.

    cargo run -p kremvax-client --example local-relay -- 7777
    cargo run -p kremvax-relays --example fill-relay -- ws://127.0.0.1:7777 1000
    tools/relay-proxy.py 7778 7777
    kremvax --home /tmp/k init --relay ws://127.0.0.1:7778
"""

import asyncio
import collections
import json
import signal
import sys
import time

TAGS = {"#I": "new threads", "#E": "new replies", "#p": "replies to me",
        "#P": "posts in my threads", "#t": "under a name", "#K": "every group"}
KINDS = {0: "profiles", 5: "deletions", 7: "likes", 30000: "trust lists"}
AS_JSON = "--json" in sys.argv
seen = []


def frames(buffer, part, take):
    """Take whole messages out of a stream of WebSocket frames."""
    while len(buffer) >= 2:
        size, at = buffer[1] & 127, 2
        if size > 125:
            wide = 2 if size == 126 else 8
            if len(buffer) < 2 + wide:
                return
            size, at = int.from_bytes(buffer[2 : 2 + wide], "big"), 2 + wide
        mask = bytes(buffer[at : at + 4]) if buffer[1] & 128 else None
        at += 4 if mask is not None else 0
        if len(buffer) < at + size:
            return
        first, data = buffer[0], bytes(buffer[at : at + size])
        del buffer[: at + size]
        if mask:
            data = bytes(c ^ mask[i % 4] for i, c in enumerate(data))
        if first & 15 in (0, 1):  # Text, or more of one.
            part += data
            if first & 128:
                take(bytes(part))
                part.clear()


def what(question):
    """Which kind of question a filter is.

    Those of a short check have the same kinds and tags as others. But they
    alone ask both from a time on and up to one that is ahead of now.
    """
    if "since" in question and question.get("until", 0) > time.time():
        return "short check"
    kind = question.get("kinds", [None])[0]
    if kind in KINDS:
        return KINDS[kind]
    if "ids" in question:
        return "posts by id"
    return next((TAGS[k] for k in question if k in TAGS), "other")


async def pipe(reader, writer, way):
    buffer, part, head = bytearray(), bytearray(), True

    def take(message):
        try:
            m = json.loads(message)
        except ValueError:
            return
        asked = [what(f) for f in m[2:]] if m[0] == "REQ" else []
        seen.append((way, len(message), m[0], asked))

    try:
        while data := await reader.read(65536):
            writer.write(data)
            await writer.drain()
            buffer += data
            if head and b"\r\n\r\n" in buffer:
                del buffer[: buffer.index(b"\r\n\r\n") + 4]
                head = False
            if not head:
                frames(buffer, part, take)
    except OSError:
        pass
    finally:
        writer.close()


def report():
    up = [m for m in seen if m[0] == "up"]
    down = [m for m in seen if m[0] == "down"]
    count = collections.Counter(m[2] for m in seen)
    if AS_JSON:
        asked = collections.Counter(name for m in up for name in m[3])
        print(json.dumps({
            "connections": count["CONNECT"],
            "questions": count["REQ"],
            "items": sum(m[2] == "EVENT" for m in down),
            "sent": sum(m[2] == "EVENT" for m in up),
            "bytes_up": sum(m[1] for m in up),
            "bytes_down": sum(m[1] for m in down),
            "messages_down": len(down),
            "asked": asked,
        }), flush=True)
        return
    print(f"\n{count['CONNECT']} connections, {count['REQ']} questions,"
          f" {sum(m[1] for m in up) / 1000:.1f} KB up,"
          f" {sum(m[1] for m in down) / 1000:.1f} KB down,"
          f" {sum(m[2] == 'EVENT' for m in down)} items sent back")
    parts, size = collections.Counter(), collections.Counter()
    for _, length, _, asked in up:
        for name in asked:
            parts[name] += 1
            size[name] += length / len(asked)
    for name, n in parts.most_common():
        print(f"  {n:>4} x {name:<20} {size[name] / 1000:>8.1f} KB up")


async def main():
    ports = [a for a in sys.argv[1:] if a != "--json"]
    if len(ports) != 2:
        sys.exit(__doc__.strip())
    listen, relay = map(int, ports)

    async def client(reader, writer):
        seen.append(("", 0, "CONNECT", []))
        r, w = await asyncio.open_connection("127.0.0.1", relay)
        await asyncio.gather(pipe(reader, w, "up"), pipe(r, writer, "down"))

    done = asyncio.Event()
    loop = asyncio.get_running_loop()
    for s in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(s, done.set)

    def enter():
        if sys.stdin.readline():
            report()
            seen.clear()
        else:
            loop.remove_reader(sys.stdin)

    if sys.stdin.isatty():
        loop.add_reader(sys.stdin, enter)
    await asyncio.start_server(client, "127.0.0.1", listen)
    if not AS_JSON:
        print(f"Counting between ws://127.0.0.1:{listen} and port {relay}.")
    await done.wait()
    report()


asyncio.run(main())
