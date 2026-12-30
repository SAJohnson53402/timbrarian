#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Builds Timbrarian.app for Apple and Intel chips on a Mac, and a zip file of it.
set -e
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0
arm=aarch64-apple-darwin
intel=x86_64-apple-darwin
rustup target add $arm $intel
cargo build --release --locked --target $arm --target $intel
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/mac/Timbrarian.app
rm -rf target/mac
mkdir -p $app/Contents/MacOS $app/Contents/Resources
lipo -create -output $app/Contents/MacOS/timbrarian \
  target/$arm/release/timbrarian target/$intel/release/timbrarian
sed "s/VERSION/$version/" installer/Info.plist > $app/Contents/Info.plist
cp assets/icon.icns LICENSE $app/Contents/Resources/
python3 installer/notices.py $arm "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
plutil -lint $app/Contents/Info.plist
# Signed without an Apple developer account. Apple chips refuse programs with no signature at all.
codesign --force --sign - $app
codesign --verify --strict --verbose=2 $app
ditto -c -k --keepParent $app target/mac/Timbrarian-Mac-test-1.zip
