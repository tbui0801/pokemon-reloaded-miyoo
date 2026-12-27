#!/bin/sh
# Pokemon Reloaded (The Last Beta 1.9.3.2) for the Miyoo Mini Plus on Onion.
# Saves are in data/partidas. The log of the last run is log.txt, the one before log-old.txt.
DIR=$(cd "$(dirname "$0")" && pwd)
cd "$DIR" || exit 1
mkdir -p data/partidas data/equipos data/capturas
export HOME="$DIR"
# Sound goes through the OS's audioserver when there is one.
unset LD_PRELOAD
if pgrep audioserver > /dev/null 2>&1; then
    for P in /mnt/SDCARD/miyoo/lib/libpadsp.so /customer/lib/libpadsp.so; do
        if [ -f "$P" ]; then export LD_PRELOAD="$P"; break; fi
    done
fi
export SDL_AUDIODRIVER=dsp
export LD_LIBRARY_PATH="/mnt/SDCARD/miyoo/lib:/customer/lib:/config/lib:$LD_LIBRARY_PATH"
export OPENGMK_SOUNDFONT="$DIR/soundfont.sf2"
# While the port is new: timings and buttons in the log.
export MIYOO_STATS=1 RELOADED_KEYLOG=1 RUST_BACKTRACE=1
# Picture upside down? Uncomment:
# export RELOADED_ROTATE=0

# Both cores at full clock while the game runs.
GOV=/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor
OLD_GOV=$(cat $GOV 2>/dev/null)
{ echo performance > $GOV; } 2>/dev/null
C=/sys/devices/system/cpu/cpu1/online
[ -f "$C" ] && [ "$(cat "$C" 2>/dev/null)" = 0 ] && { echo 1 > "$C"; } 2>/dev/null

[ -f log.txt ] && mv -f log.txt log-old.txt
{ date; cat /sys/devices/system/cpu/online; free; } > log.txt 2>&1
./reloaded reloaded.pak >> log.txt 2>&1
echo "exit code $?" >> log.txt
[ -n "$OLD_GOV" ] && { echo "$OLD_GOV" > $GOV; } 2>/dev/null
sync
