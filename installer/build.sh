#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Builds the app and its installer on Linux. Needs mingw-w64, the Rust target and NSIS.
set -e
cd "$(dirname "$0")/.."
cargo build --release --target x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
root=$(pwd)
out="$root/target/Timbrarian-Setup-$version.exe"
installer/notices.py
cd installer
makensis -V2 -INPUTCHARSET UTF8 "-DVERSION=$version" \
  "-DEXE=$root/target/x86_64-pc-windows-gnu/release/timbrarian.exe" "-DOUT=$out" timbrarian.nsi
echo "$out"
