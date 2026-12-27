FROM rust:1.99-bookworm
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends gcc-arm-linux-gnueabihf g++-arm-linux-gnueabihf libc6-dev-armhf-cross qemu-user cmake libasound2-dev libclang-dev >/dev/null && rm -rf /var/lib/apt/lists/*
RUN rustup toolchain install 1.99.0 --profile minimal -t armv7-unknown-linux-gnueabihf
ENV CARGO_HOME=/w/.cargo-home CARGO_TARGET_DIR=/w/target CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=arm-linux-gnueabihf-gcc
WORKDIR /w/src/src/OpenGMK
