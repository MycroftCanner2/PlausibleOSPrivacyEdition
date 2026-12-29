#!/bin/bash
# Build the same benchmark against the application before the SRCCOPY change.
set -euo pipefail
cd "$(dirname "$0")/.."
revision=2acbf6b4f3a7835cb8f5a12a29cfcfaf3764c080
directory="$PWD/target/posbench"
mkdir -p "$directory"
if [[ -e "$directory/previous" ]]; then
  echo "Control directory already exists at $directory/previous" >&2
  exit 1
fi
scratch=$(mktemp -d "$directory/source.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
git archive "$revision" | tar -x -C "$scratch"
cp examples/benchmark.rs "$scratch/examples/"
cp -R examples/benchmark "$scratch/examples/"
cargo build --locked --release --example benchmark --manifest-path "$scratch/Cargo.toml" \
  --target-dir "$directory/control-build"
mkdir "$directory/previous"
cp "$directory/control-build/release/examples/benchmark" "$directory/previous/benchmark"
printf '%s\n' "$revision" >"$directory/previous/revision"
