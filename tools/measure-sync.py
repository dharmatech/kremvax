#!/usr/bin/env python3
"""What syncs and scans take, for so many groups, posts and people.

usage: measure-sync.py [--groups N] [--posts N] [--people N] [--trusted N]
                       [--trust N] [--away DAYS] [--age DAYS] [--scan]
                       [--whole] [--check] [--fast]
       measure-sync.py --all [--jobs N] | --largest

It starts a khatru relay on this computer, fills it with made-up posts, makes
a throwaway identity that follows every group, and prints what
`kremvax sync --traffic` counts for its first sync and for a quiet one, with
nothing new, which is a short check. Everything is in a temporary folder,
deleted at the end.

  --trusted N   the identity trusts N people
  --trust N     and each of them trusts N others (10)
  --away DAYS   also a sync after so many days without one
  --age DAYS    the newest post is so many days old. They span 25 days
  --scan        also `browse --scan`, by an identity new to the relay, twice
  --whole       also a quiet sync that asks about everything in full, as each
                one did up to alpha.27, and one does each day since
  --check       count it a second time from outside, with relay-proxy.py, and
                stop if the two differ
  --fast        don't let the system hold small messages back (TCP_NODELAY).
                It holds back each question for about 40 ms on a relay on this
                computer. What is asked is the same, and only the time changes
  --all         every case of the tables in docs/design/relay-traffic.md,
                as JSON lines, 4 at a time or as many as --jobs says: a
                minute or two
  --largest     the two it leaves out, 1,000 groups with 3,000 and 10,000
                posts: about ten minutes, nearly all of it Kremvax's own
                work

First build what it runs:

    cargo build --release -p kremvax-cli
    cargo build --release -p kremvax-relays --example fill-relay
    (cd tools/khatru-relay && go build)
"""

import argparse
import concurrent.futures
import json
import os
import pathlib
import signal
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
KREMVAX = ROOT / "target/release/kremvax"
FILL = ROOT / "target/release/examples/fill-relay"
RELAY = ROOT / "tools/khatru-relay/khatru-relay"
PROXY = ROOT / "tools/relay-proxy.py"

NODELAY = """
#define _GNU_SOURCE
#include <dlfcn.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
int connect(int fd, const struct sockaddr *a, socklen_t n) {
    int (*real)(int, const struct sockaddr *, socklen_t) = dlsym(RTLD_NEXT, "connect");
    int one = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
    return real(fd, a, n);
}
"""

# relay-proxy.py's names for the questions, and Kremvax's.
NAMES = {
    "short check": "short_check",
    "new threads": "threads",
    "new replies": "replies",
    "likes": "likes",
    "deletions": "deletions",
    "replies to me": "replies_to_you",
    "posts in my threads": "replies_to_you",
    "profiles": "profiles",
    "trust lists": "trust_lists",
    "posts by id": "posts_by_id",
    "under a name": "under_name",
    "every group": "every_group",
}


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_for(port):
    for _ in range(200):
        try:
            socket.create_connection(("127.0.0.1", port), 1).close()
            return
        except OSError:
            time.sleep(0.05)
    raise SystemExit(f"nothing answers on port {port}")


class Case:
    """A relay, and identities that use it."""

    def __init__(self, folder, options):
        self.dir = pathlib.Path(folder)
        self.o = options
        self.relay_port = free_port()
        self.port = free_port() if options.check else self.relay_port
        self.end = int(time.time()) - options.age * 24 * 60 * 60
        self.env = dict(os.environ)
        self.env.pop("KREMVAX_HOME", None)
        self.relay = subprocess.Popen(
            [RELAY, "-addr", f"127.0.0.1:{self.relay_port}", "-path", self.dir / "db"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        wait_for(self.relay_port)
        if options.fast:
            (self.dir / "nodelay.c").write_text(NODELAY)
            made = self.dir / "nodelay.so"
            source = self.dir / "nodelay.c"
            subprocess.run(["cc", "-shared", "-fPIC", "-o", made, source], check=True)
            self.env["LD_PRELOAD"] = str(made)

    def close(self):
        self.relay.terminate()
        self.relay.wait()

    def fill(self, *more):
        o = self.o
        url = f"ws://127.0.0.1:{self.relay_port}"
        args = ["--groups", o.groups, "--people", o.people, "--trust", o.trust]
        args += ["--end", self.end, *more]
        out = subprocess.run(
            [FILL, url, str(o.posts), *map(str, args)],
            capture_output=True, text=True, check=True,
        )
        return json.loads(out.stdout)

    def kremvax(self, home, *args):
        out = subprocess.run(
            [KREMVAX, "--home", self.dir / home, "--json", *args],
            capture_output=True, text=True, env=self.env,
        )
        answer = json.loads(out.stdout)
        if out.returncode:
            raise SystemExit(f"kremvax {' '.join(args)}: {answer}")
        return answer

    def person(self, home):
        """A new identity that uses this relay and no other."""
        url = f"ws://127.0.0.1:{self.port}"
        self.kremvax(home, "init", "--relay", url)
        relays = self.kremvax(home, "relays")["relays"]
        assert [r.rstrip("/") for r in relays] == [url], relays

    def days_pass(self, home, days):
        """As if it were so many days later for what was asked when: the posts
        of these days have their own dates, and the clock is what it is."""
        state = sqlite3.connect(next((self.dir / home).rglob("state.db")))
        back = days * 24 * 60 * 60
        with state:
            state.execute("UPDATE asked SET at = at - ?, tried = tried - ?", (back, back))
            state.execute("UPDATE subscriptions SET subscribed_at = subscribed_at - ?", (back,))
        state.close()

    def counted(self, home, *args):
        """Run a command with --traffic, and with --check count along."""
        proxy = None
        if self.o.check:
            proxy = subprocess.Popen(
                [sys.executable, PROXY, "--json", str(self.port), str(self.relay_port)],
                stdout=subprocess.PIPE, stdin=subprocess.DEVNULL, text=True,
            )
            # Not with a connection, which it would count.
            time.sleep(0.5)
        try:
            answer = self.kremvax(home, *args, "--traffic")
        finally:
            if proxy:
                time.sleep(0.2)
                proxy.send_signal(signal.SIGINT)
                outside = json.loads(proxy.communicate()[0])
        report = answer.get("scan") or answer
        relay = report["relays"][0]
        if relay["problems"]:
            raise SystemExit(f"problems: {relay['problems']}")
        traffic = relay["traffic"]
        traffic["took_ms"] = report["took_ms"]
        traffic["connecting_ms"] = report["connecting_ms"]
        if proxy:
            compare(traffic, outside)
        return traffic


def compare(traffic, outside):
    """Stop unless relay-proxy.py counted the same."""
    asked = {}
    for name, n in outside["asked"].items():
        asked[NAMES[name]] = asked.get(NAMES[name], 0) + n
    ours = {a["kind"]: a["questions"] for a in traffic["asked"]}
    same = [(ours, asked), (traffic["sent"]["items"], outside["sent"])]
    same += [(traffic[f], outside[f]) for f in ("connections", "questions", "items")]
    # khatru ends each message with a line break, which nostr-sdk leaves out.
    breaks = outside["messages_down"]
    same += [(traffic["bytes_down"] + breaks, outside["bytes_down"])]
    # Whether the last "that's all", 44 bytes, gets out before Kremvax hangs
    # up is a matter of luck.
    late = abs(traffic["bytes_up"] - outside["bytes_up"])
    if any(a != b for a, b in same) or late > 44:
        raise SystemExit(f"counted differently:\n{traffic}\n{outside}")
    print(
        f"counted twice: {outside['questions']} questions,"
        f" {outside['items']} items, {outside['bytes_up']} bytes up"
        f" (ours {traffic['bytes_up']}), {outside['bytes_down']} down",
        file=sys.stderr,
    )


def measure(o):
    """Yield (what, traffic) for one case."""
    with tempfile.TemporaryDirectory(prefix="measure-sync-") as folder:
        case = Case(folder, o)
        try:
            made = case.fill(*(["--before", o.away] if o.away else []))
            if o.scan:
                case.person("scanner")
                for what in ("first scan", "second scan"):
                    yield what, case.counted("scanner", "browse", "--scan")
            if not o.sync:
                return
            case.person("reader")
            for group in made["groups"]:
                case.kremvax("reader", "subscribe", group)
            for person in made["people"][: o.trusted]:
                case.kremvax("reader", "trust", person)
            yield "first sync", case.counted("reader", "sync")
            if o.away:
                case.fill("--after", o.away)
                case.days_pass("reader", o.away)
                yield f"sync after {o.away} days", case.counted("reader", "sync")
            yield "quiet sync", case.counted("reader", "sync")
            if o.whole:
                yield "quiet whole sync", case.counted("reader", "sync", "--whole")
        finally:
            case.close()


def options(**changes):
    o = dict(groups=7, posts=1000, people=20, trusted=0, trust=10, away=0, age=0,
             scan=False, sync=True, whole=False, check=False, fast=False)
    o.update(changes)
    o["people"] = max(o["people"], o["trusted"])
    return argparse.Namespace(**o)


# Kremvax's own work grows with groups times posts. Cases with more than this
# take many minutes.
LARGEST = 1_000_000


def largest_cases():
    for posts in (3000, 10000):
        yield options(groups=1000, posts=posts, fast=True)


def every_case():
    for posts in (64, 1000, 3000, 10000):
        for groups in (7, 100, 1000):
            if groups * posts <= LARGEST:
                yield options(groups=groups, posts=posts, fast=True)
    for trusted in (10, 100, 1000):
        yield options(trusted=trusted, fast=True)
    for days in (1, 7, 20):
        yield options(posts=3000, away=days, fast=True)
    for groups in (7, 100, 1000):
        for posts in (1000, 10000):
            yield options(groups=groups, posts=posts, scan=True, sync=False, fast=True)


def run_all(cases, jobs):
    def one(o):
        started = time.time()
        rows = []
        for what, traffic in measure(o):
            case = {k: v for k, v in vars(o).items() if k not in ("check", "sync", "whole")}
            rows.append({"what": what, **case, **traffic})
        return rows, time.time() - started

    # The longest first, so that none is left over at the end.
    cases = sorted(cases, key=lambda o: -o.groups * o.posts)
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        for done in concurrent.futures.as_completed([pool.submit(one, o) for o in cases]):
            rows, took = done.result()
            for row in rows:
                print(json.dumps(row), flush=True)
            print(f"{rows[0]['groups']} groups, {rows[0]['posts']} posts: {took:.0f} s",
                  file=sys.stderr)


def show(what, t):
    print(f"\n{what}: {t['questions']} questions, {t['bytes_up'] / 1000:,.1f} KB up,"
          f" {t['bytes_down'] / 1000:,.1f} KB down, {t['items']} items sent back,"
          f" {t['new']} of them new, {t['took_ms'] / 1000:.1f} s"
          f" ({t['waited_ms'] / 1000:.1f} s waiting)")
    for a in t["asked"]:
        print(f"  {a['questions']:>5} x {a['kind']:<15}{a['bytes_up'] / 1000:>10,.1f} KB up"
              f" {a['bytes_down'] / 1000:>10,.1f} KB down {a['items']:>6} items")


def main():
    parser = argparse.ArgumentParser(usage=__doc__.strip())
    for name, value in [("groups", 7), ("posts", 1000), ("people", 20), ("trusted", 0),
                        ("trust", 10), ("away", 0), ("age", 0), ("jobs", 4)]:
        parser.add_argument(f"--{name}", type=int, default=value)
    for name in ("scan", "whole", "check", "fast", "all", "largest"):
        parser.add_argument(f"--{name}", action="store_true")
    args = vars(parser.parse_args())
    jobs, every, largest = (args.pop(name) for name in ("jobs", "all", "largest"))
    if every or largest:
        return run_all(every_case() if every else largest_cases(), jobs)
    for what, traffic in measure(options(**args)):
        show(what, traffic)


if __name__ == "__main__":
    main()
