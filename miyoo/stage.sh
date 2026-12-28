#!/bin/sh
# Assemble what goes on the SD card in work/stage. The player's saves are never touched.
set -e
R=$(cd "$(dirname "$0")" && pwd); W="$R/work"; S="$W/stage/App/PokemonReloaded"; P="$W/stage/Roms/PORTS"
mkdir -p "$S/data/partidas" "$S/data/equipos" "$S/data/capturas" "$P/Shortcuts" "$P/Imgs"
cp "$W/dist/gm8emulator" "$S/reloaded"; cp "$R/app/config.json" "$R/app/launch.sh" "$R/app/README.txt" "$W/game/reloaded.pak" "$W/game/media.pak" "$S/"
cp "$R/../android/app/src/main/assets/soundfont.sf2" "$S/"; cp "$R/../LICENSE" "$S/LICENSE.txt"
# Everything the archive does not hold.
for e in gmspr gif png bmp wav mid mp3; do set -- "$@" --exclude="*.$e" --exclude="*.$(echo $e | tr a-z A-Z)"; done
rsync -a --exclude=/partidas --exclude=/equipos --exclude=/capturas --exclude='*.exe' --include='/char_custom/***' "$@" --prune-empty-dirs "$W/game/data/" "$S/data/"
# Game language: 0 Spanish, 1 English (default), 2 Portuguese.
printf ' %s' "${GAME_LANG:-1}" > "$S/data/text/config.ini"
cp "$R/app/PokemonReloaded.port" "$P/Shortcuts/Pokemon Reloaded.port"
# Optional artwork, not in the repository (test/art.py makes it from a picture of the title screen).
if [ -f "$R/app/icon.png" ]; then cp "$R/app/icon.png" "$S/"; fi
if [ -f "$R/app/boxart.png" ]; then cp "$R/app/boxart.png" "$P/Imgs/Pokemon Reloaded.png"; fi
echo "$(du -sh "$S" | cut -f1), $(find "$S" -type f | wc -l | tr -d ' ') files in $W/stage"
