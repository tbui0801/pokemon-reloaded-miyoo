# Builds for the device itself, whose glibc is 2.28: zig links against that version's symbols.
FROM reloaded-miyoo
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends python3-pip >/dev/null && pip install --break-system-packages -q ziglang==0.14.1 cargo-zigbuild && rm -rf /var/lib/apt/lists/*
