#!/bin/bash
# SPDX-License-Identifier: MPL-2.0
set -euo pipefail
cd "$(dirname "$0")/.."
test "$(uname -s)" = Linux && test "$(uname -m)" = x86_64
root=$PWD
build="$root/.build/linux"
mkdir -p "$build"
export CARGO_TARGET_DIR="$build/target"
export CARGO_BUILD_JOBS=3 CMAKE_BUILD_PARALLEL_LEVEL=3
export RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$root=/source"
export CFLAGS="-ffile-prefix-map=$HOME=/build -ffile-prefix-map=$root=/source -g0"
export CXXFLAGS="$CFLAGS"
export PYTHONDONTWRITEBYTECODE=1
python3 tools/audit_public.py .
# Use Mesa software rendering in the disposable X11 test display.
test_display=(-a -s '-screen 0 1280x1024x24 +extension GLX')
LIBGL_ALWAYS_SOFTWARE=1 xvfb-run "${test_display[@]}" \
  python3 -m unittest discover -s tests -v 2>&1 | tee "$build/launcher-tests.log"
cd emulator
cargo +1.90.0 test --frozen --release --lib -- --test-threads=1 2>&1 | tee "$build/engine-tests.log"
cargo +1.90.0 build --frozen --release --bins
cd "$root"
LIBGL_ALWAYS_SOFTWARE=1 ALSOFT_DRIVERS=null xvfb-run "${test_display[@]}" \
  python3 tools/package_linux.py "$build"
