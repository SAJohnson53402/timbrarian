#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Writes THIRD-PARTY-NOTICES.txt: the licenses of everything that is built into timbrarian.exe.

Run it again after a change to the dependencies.
"""

import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-gnu"
NAMES = re.compile(r"^(licen[sc]e|copying|copyright|notice|unlicense|ofl|ufl)", re.I)

meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET], cwd=ROOT
    )
)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Build tools and test helpers are not part of the program.
found, todo = set(), [meta["resolve"]["root"]]
while todo:
    here = todo.pop()
    if here not in found:
        found.add(here)
        todo += [d["pkg"] for d in nodes[here]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
found.remove(meta["resolve"]["root"])

texts, missing, listed = {}, [], []
for package in sorted((packages[i] for i in found), key=lambda p: (p["name"], p["version"])):
    name = f"{package['name']} {package['version']}"
    listed.append(f"{name}: {package['license']}")
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [
        f for f in sorted(folder.rglob("*"))
        if f.is_file() and NAMES.match(f.name) and f.suffix.lower() in ("", ".txt", ".md", ".mit", ".apache", ".zlib")
        or f.is_file() and f.parent.name == "fonts" and f.suffix == ".txt"
        or f.is_file() and re.search(r"-(MIT|APACHE|ZLIB|APACHE-2\.0)$", f.name)
    ]
    for file in dict.fromkeys(files):
        text = file.read_text("utf-8", "replace").replace("\r\n", "\n").strip()
        # The Apache license is the same everywhere, apart from spacing and its example at the end.
        key = "apache" if "Apache License" in text[:400] and len(text) > 8000 else " ".join(text.split())
        texts.setdefault(key, (text, []))[1].append(name)
    if not files:
        missing.append(f"{name}: {package['license']}, by {', '.join(package['authors']) or 'its authors'}, {package['repository']}")

line = "=" * 78
out = [
    "Timbrarian is free software under the GNU General Public License, version 3 (see LICENSE).",
    "It is built with the software listed here, which has its own licenses. Where a license offers a",
    "choice, Timbrarian uses the choice that is compatible with the GNU GPL version 3.",
    "",
    "The Rust standard library (MIT OR Apache-2.0, The Rust Project Contributors) and the MinGW-w64 and",
    "GCC runtime libraries (public domain, ZPL-2.1 and similar, and GPL-3.0 with the GCC Runtime Library",
    "Exception) are built in too. The installer is made with NSIS (zlib/libpng license).",
    "",
    "The fonts in epaint_default_fonts are separate works under their own licenses.",
    "",
    *listed,
]
if missing:
    out += ["", "These packages came without a license file. The license texts below apply to them too:", "", *missing]
for text, names in texts.values():
    out += ["", line, "For " + ", ".join(dict.fromkeys(names)), line, "", text]
(ROOT / "THIRD-PARTY-NOTICES.txt").write_text("\n".join(out) + "\n", "utf-8")
print(f"{len(found)} packages, {len(texts)} texts, {len(missing)} without a file")
