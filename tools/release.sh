#!/bin/sh
# Builds the device programs for a release (with no path of this computer in them) and packs
# them. Publishes nothing: see tools/src/mkrelease.rs.
cd "$(dirname "$0")/.." || exit 1
RUSTFLAGS="-L $PWD/build/linklib --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup --remap-path-prefix=$PWD=/saran" \
	cargo zigbuild -q --release --target aarch64-unknown-linux-gnu.2.28 || exit 1
cargo run -q -p saranpod-tools --bin mkrelease
