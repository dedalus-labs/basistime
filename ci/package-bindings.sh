#!/usr/bin/env bash
#===----------------------------------------------------------------------===#
# Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
# SPDX-License-Identifier: MIT
#===----------------------------------------------------------------------===#

# Build the C library, the Python wheel and the Node package for one target,
# each with a .sha256 beside it, into target/distrib. The release job attaches
# them to the GitHub release next to dist's CLI archive.
#
#   TARGET  The Rust target triple this runner builds natively, such as
#           x86_64-unknown-linux-gnu. A wrong triple names the archives wrongly.
set -euo pipefail

: "${TARGET:?set TARGET to the Rust target triple this runner builds}"

readonly OUT=target/distrib
# The C library's archive: static and shared libraries with the header.
readonly FFI=basistime-ffi-$TARGET

mkdir -p "$OUT/$FFI"
cargo build --release --locked -p basistime-ffi --target "$TARGET"
cp ffi/include/basistime.h "$OUT/$FFI/"
cp "target/$TARGET/release/libbasistime.a" "$OUT/$FFI/"
case $TARGET in
  *-apple-*) shared=libbasistime.dylib ;;
  *) shared=libbasistime.so ;;
esac
cp "target/$TARGET/release/$shared" "$OUT/$FFI/"
tar -C "$OUT" -cJf "$OUT/$FFI.tar.xz" "$FFI"

(cd python && uvx maturin@1.16.0 build --release --locked --target "$TARGET" -o "../$OUT")

(cd node && npm ci --no-audit --no-fund && npm run build -- --target "$TARGET" && npm pack --pack-destination .)
mv node/basistime-*.tgz "$OUT/basistime-node-$TARGET.tgz"

cd "$OUT"
for file in "$FFI.tar.xz" basistime-*.whl "basistime-node-$TARGET.tgz"; do
  shasum -a 256 "$file" > "$file.sha256"
done
