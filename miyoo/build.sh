#!/bin/sh
# Everything: pack the game, build the engine, assemble the SD card folders.
cd "$(dirname "$0")" && ./pack.sh && ./device.sh && ./stage.sh
