#!/bin/bash
# Build hslint with Profile-Guided Optimization (PGO).
#
# Usage: scripts/build-pgo.sh [TRAINING_PATHS...]
#
# Requires the `llvm-tools` rustup component (`rustup component add llvm-tools`).
# Trains the instrumented binary on the given Haskell directories/files (or on
# this repository's `tests/` directory if none are given), merges the profile
# data with `llvm-profdata`, and writes the PGO-optimized binary to
# `target/release/hslint`.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

run_tool() {
  if command -v "$1" >/dev/null 2>&1; then
    "$@"
  elif command -v mise >/dev/null 2>&1; then
    mise exec -- "$@"
  else
    echo "error: '$1' not found on PATH (install Rust 1.100.1+ via rustup or mise)" >&2
    exit 1
  fi
}

SYSROOT=$(run_tool rustc --print sysroot)
PROFDATA=$(find "$SYSROOT" -name 'llvm-profdata' 2>/dev/null | head -1 || true)
if [ -z "$PROFDATA" ]; then
  echo "llvm-profdata not found in $SYSROOT; installing llvm-tools component..." >&2
  run_tool rustup component add llvm-tools
  PROFDATA=$(find "$SYSROOT" -name 'llvm-profdata' | head -1)
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/hslint-pgo.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/prof"

echo "1/3 Building instrumented binary..." >&2
RUSTFLAGS="-Cprofile-generate=$WORK/prof" \
  run_tool cargo build --release --target-dir="$WORK/inst-target"

INST="$WORK/inst-target/release/hslint"
export LLVM_PROFILE_FILE="$WORK/prof/hslint-%p-%m.profraw"

echo "2/3 Collecting profile data..." >&2
if [ "$#" -eq 0 ]; then
  "$INST" tests/hints/inputs --json > /dev/null 2>&1 || true
  "$INST" tests/parse_errors/inputs --json > /dev/null 2>&1 || true
  "$INST" tests/ghc_versions/inputs --json > /dev/null 2>&1 || true
  "$INST" tests/ghc_versions/inputs --json --ghc-version=9.14 > /dev/null 2>&1 || true
else
  for target in "$@"; do
    "$INST" "$target" --json > /dev/null 2>&1 || true
    "$INST" "$target" > /dev/null 2>&1 || true
  done
fi
unset LLVM_PROFILE_FILE

"$PROFDATA" merge -o "$WORK/merged.profdata" "$WORK/prof"/*.profraw

echo "3/3 Building PGO-optimized binary into target/release/hslint..." >&2
RUSTFLAGS="-Cprofile-use=$WORK/merged.profdata" \
  run_tool cargo build --release

echo "Done: $ROOT/target/release/hslint" >&2
