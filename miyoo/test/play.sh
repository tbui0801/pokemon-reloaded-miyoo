#!/bin/sh
# Play the staged app under qemu with the device's own libraries and a stand-in SDL.
# SYSROOT: folder with the device's lib/ (glibc 2.28). SECS, EVERY (ms per picture), KEYS=ms:sym[:hold],...
# NAME (output in work/run/NAME, with its own copy of the app and saves), FRESH=1 to reset it, QENV (more docker options)
T=$(cd "$(dirname "$0")" && pwd); W="$T/../work"; O=run/${NAME:-play}; L=fakesdl/libSDL-1.2.so.0
[ -d "$SYSROOT/lib" ] || { echo "Set SYSROOT to a folder with the device's lib/."; exit 1; }
mkdir -p "$W/$O"; rm -f "$W/$O"/*.ppm "$W/$O/sound.raw"
[ "$T/$L" -nt "$T/fakesdl/sdl.c" ] || docker run --rm -v "$T":/t -w /t/fakesdl reloaded-device python3 -m ziglang cc -target arm-linux-gnueabihf.2.28 -mcpu=cortex_a7 -w -O2 -shared -fPIC sdl.c -o libSDL-1.2.so.0 -lpthread || exit 1
[ -n "$FRESH" ] && rm -rf "$W/$O/app"; [ -d "$W/$O/app" ] || cp -R "$W/stage/App/PokemonReloaded" "$W/$O/app"; cp "$W/dist/gm8emulator" "$W/$O/app/reloaded"
docker run --rm -v "$W":/w -v "$T":/t:ro -v "$SYSROOT":/sysroot:ro -w "/w/$O/app" $QENV -e RUST_BACKTRACE=1 -e MIYOO_STATS=1 -e OPENGMK_SOUNDFONT=soundfont.sf2 -e FAKE_OUT="/w/$O" -e FAKE_EVERY=${EVERY:-2000} -e FAKE_KEYS="$KEYS" reloaded-miyoo \
  timeout ${SECS:-50} qemu-arm -cpu cortex-a7 -L /sysroot -E LD_LIBRARY_PATH=/t/fakesdl:/sysroot/lib ./reloaded reloaded.pak > "$W/$O/log.txt" 2>&1 </dev/null
echo "exit code $? (124: still running when time was up), output in work/$O"
