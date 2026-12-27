#!/bin/sh
# Optimised build for the device (glibc 2.28, Cortex-A7): work/dist/gm8emulator, log in work/device.log
R=$(cd "$(dirname "$0")" && pwd); W="$R/work"; mkdir -p "$W/dist"
docker image inspect reloaded-miyoo >/dev/null 2>&1 || docker build -q -t reloaded-miyoo "$R/docker" || exit 1
docker image inspect reloaded-device >/dev/null 2>&1 || docker build -q -t reloaded-device -f "$R/docker/device.Dockerfile" "$R/docker" || exit 1
docker run --rm -v "$W":/w -v "$R/..":/w/src -e CARGO_TARGET_DIR=/w/target-device -e CARGO_BUILD_JOBS=${JOBS:-2} \
  -e CARGO_PROFILE_RELEASE_LTO=thin -e CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4 -e CARGO_PROFILE_RELEASE_OPT_LEVEL=3 \
  -e RUSTFLAGS="-C target-cpu=cortex-a7 -C target-feature=+neon" \
  reloaded-device env -u CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER cargo zigbuild --release --target armv7-unknown-linux-gnueabihf.2.28 -p gm8emulator --bin gm8emulator > "$W/device.log" 2>&1 </dev/null; rc=$?
grep -E '^error|Finished' -A9 "$W/device.log" | cut -c1-220 | head -60
[ $rc = 0 ] || exit $rc
cp "$W/target-device/armv7-unknown-linux-gnueabihf/release/gm8emulator" "$W/dist/gm8emulator"
# The device has glibc 2.28: anything newer would not start there.
new=$(docker run --rm -v "$W":/w reloaded-device arm-linux-gnueabihf-objdump -T /w/dist/gm8emulator | grep -oE 'GLIBC_2\.[0-9]+' | sort -uV | awk -F. '$2>28')
[ -z "$new" ] || { echo "NEEDS NEWER GLIBC:" $new; exit 1; }
