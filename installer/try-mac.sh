#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Opens the built app on a Mac, takes a picture of the screen, and checks that it stays open.
cd "$(dirname "$0")/.."
mkdir -p target/try
log="$HOME/Library/Application Support/Timbrarian/startup.log"
open target/mac/Timbrarian.app
sleep 12
screencapture -x target/try/screen.png
pgrep -lf Timbrarian.app
running=$?
cat "$log" | tee target/try/startup.log
[ $running = 0 ] && grep -q "window opened" "$log"
