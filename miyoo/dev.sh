#!/bin/sh
# Run a command in the build container. The repository is /w/src, miyoo/work is /w.
R=$(cd "$(dirname "$0")" && pwd); mkdir -p "$R/work"
docker image inspect reloaded-miyoo >/dev/null 2>&1 || docker build -q -t reloaded-miyoo "$R/docker" >&2 || exit 1
exec docker run --rm -v "$R/work":/w -v "$R/..":/w/src -e CARGO_BUILD_JOBS=${JOBS:-2} -e CARGO_PROFILE_RELEASE_LTO=off -e CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 -e CARGO_PROFILE_RELEASE_OPT_LEVEL=3 reloaded-miyoo "$@" </dev/null
