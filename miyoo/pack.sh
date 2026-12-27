#!/bin/sh
# Turn the original game in work/game into reloaded.pak (the program) and media.pak (its loose files).
R=$(cd "$(dirname "$0")" && pwd); G="$R/work/game"
set -- "$G"/*.exe
[ $# = 1 ] && [ -f "$1" ] && [ -d "$G/data" ] || { echo "Put the unzipped game in $G: one .exe and its data folder."; exit 1; }
"$R/dev.sh" cargo run -q --release -p packer -- "/w/game/$(basename "$1")" /w/game/reloaded.pak &&
"$R/dev.sh" cargo run -q --release -p packer -- media /w/game /w/game/media.pak
