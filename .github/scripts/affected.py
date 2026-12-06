# Copyright 2026 Ductile AI, Inc
# SPDX-License-Identifier: Apache-2.0
"""The workspace packages a change to some crates can break: those crates and every package that depends on them,
directly or through another. Reads `cargo metadata --format-version 1 --no-deps` on standard input; takes the
changed directories under crates/ as arguments; prints `-p <package>` for each, ready for cargo.

    cargo metadata --format-version 1 --no-deps --locked | python3 .github/scripts/affected.py openduct-raft

With --libs first, only the packages among them that have a library: doc tests are a library's, and
`cargo test --doc -p openduct` refuses a package that is programs only. Prints nothing when none has one.

With --part "<--exclude a --exclude b ...>" "<targets>" first (ci.yml's unit tests, one part of the workspace each):
the affected packages that part holds, and of the targets only those kinds one of them has - cargo refuses --lib
when no package named has a library. With no directories, the whole part. Prints nothing when the
change reaches nothing of the part.
"""

import json
import sys
from pathlib import Path

args = sys.argv[1:]
libs_only = args[:1] == ["--libs"]
if libs_only:
    args = args[1:]
part = None
if args[:1] == ["--part"]:
    part, targets, args = args[1].split(), args[2].split(), args[3:]
meta = json.load(sys.stdin)
root = Path(meta["workspace_root"])
by_dir = {}
users = {}  # package -> the workspace packages that depend on it
names = {p["name"] for p in meta["packages"]}
has_lib = {p["name"] for p in meta["packages"] if any("lib" in t["kind"] or "proc-macro" in t["kind"] for t in p["targets"])}
for p in meta["packages"]:
    by_dir[str(Path(p["manifest_path"]).parent.relative_to(root))] = p["name"]
    for d in p["dependencies"]:
        if d["name"] in names and d.get("path"):
            users.setdefault(d["name"], set()).add(p["name"])

kinds = {p["name"]: {k for t in p["targets"] for k in t["kind"]} for p in meta["packages"]}


def part_args(packages):
    """The cargo arguments that test these packages of the part with its targets; nothing when there is nothing."""
    chosen = [t for t in targets if (t == "--lib" and any(kinds[n] & {"lib", "proc-macro"} for n in packages))
              or (t == "--bins" and any("bin" in kinds[n] for n in packages))]
    return " ".join([f"-p {n}" for n in sorted(packages)] + chosen) if packages and chosen else ""


todo = []
for d in args:
    name = by_dir.get(f"crates/{d}")
    if name is None:
        # A directory under crates/ that is no package (a new one not yet in the workspace, or a removed one):
        # nothing here can say what it reaches, so everything is tested.
        todo = None
        break
    todo.append(name)
if part is not None:
    excluded = {w for w in part if w != "--exclude"}
    held = names - excluded
    if not args or todo is None:
        print(part_args(held))
        sys.exit(0)
if todo is None:
    print("--workspace")
    sys.exit(0)

seen = set()
while todo:
    n = todo.pop()
    if n not in seen:
        seen.add(n)
        todo.extend(users.get(n, ()))
if part is not None:
    print(part_args(seen & held))
    sys.exit(0)
if libs_only:
    seen &= has_lib
print(" ".join(f"-p {n}" for n in sorted(seen)))
