#!/usr/bin/env python3
"""List the licenses of every crate built into kremvax and kremvax-gui, or
into the packages given.

Most of them ask that their copyright and license text go wherever the
program goes, so a download has to carry this list.

    packaging/third-party-licenses.py [--package NAME]... [TARGET] \
        > THIRD-PARTY-LICENSES.txt

Run it from the repository, after a build has fetched the crates. TARGET
is x86_64-unknown-linux-gnu unless given.
"""

import argparse
import json
import pathlib
import subprocess
import sys

LICENSE_FILES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")

parser = argparse.ArgumentParser(description="List the licenses of the crates built in.")
parser.add_argument("--package", action="append", metavar="NAME")
parser.add_argument("target", nargs="?", default="x86_64-unknown-linux-gnu")
args = parser.parse_args()
programs = set(args.package or ["kremvax-cli", "kremvax-gui"])

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", args.target]
    )
)
packages = {p["id"]: p for p in metadata["packages"]}
nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}

# Everything the programs depend on, leaving out what only tests and build
# scripts use.
shipped, todo = set(), [i for i, p in packages.items() if p["name"] in programs]
while todo:
    this = todo.pop()
    if this not in shipped:
        shipped.add(this)
        todo += [
            d["pkg"]
            for d in nodes[this]["deps"]
            if any(kind["kind"] is None for kind in d["dep_kinds"])
        ]
crates = sorted(
    (packages[i] for i in shipped if packages[i]["source"]),
    key=lambda p: (p["name"], p["version"]),
)
if not crates:
    sys.exit("third-party-licenses: found no crates")

# Many crates carry the same text, so each text is printed once.
texts: dict[str, list[str]] = {}
print("Kremvax is built with these Rust crates. Their license texts follow.\n")
for p in crates:
    name = f"{p['name']} {p['version']}"
    where = p["repository"] or f"https://crates.io/crates/{p['name']}"
    print(f"{name}: {p['license'] or 'see its license file'}, {where}")
    folder = pathlib.Path(p["manifest_path"]).parent
    files = {f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(LICENSE_FILES)}
    if p["license_file"]:
        files.add((folder / p["license_file"]).resolve())
    for f in sorted(files):
        texts.setdefault(f.read_text(errors="replace").strip(), []).append(name)

for text, names in texts.items():
    print(f"\n{'=' * 72}\n{', '.join(dict.fromkeys(names))}\n{'=' * 72}\n\n{text}")
