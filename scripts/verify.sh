#!/bin/bash
# Package verification is intentionally local. No network service or visible
# window is started. CUPS only gets queried when explicitly selected.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target"
cargo fmt --all -- --check
rustfmt --edition 2024 --check src/help/topics/pack.rs
cargo clippy --all-targets --locked -- -D warnings
if [[ "${CHECK_CUPS:-0}" = 1 ]]; then
  cargo test --all-targets --locked -- --include-ignored
else
  cargo test --all-targets --locked
fi
archive="${WIN31_ARCHIVE:-$HOME/Downloads/Win31-source/WIN31.7z}"
if [[ -f "$archive" || -n "${WIN31_ARCHIVE:-}" ]]; then
  python3 scripts/verify-source.py "$archive"
else
  echo 'Source audit skipped. Set WIN31_ARCHIVE to the path of WIN31.7z.'
fi
python3 scripts/compare.py
scripts/build-app.sh
check=$(mktemp -d "$PWD/target/package.XXXXXX")
trap 'rm -rf "$check"' EXIT
ditto -x -k dist/PlausibleOS-arm64.zip "$check"
app="$check/PlausibleOS.app"
exe="$app/Contents/MacOS/PlausibleOS"
codesign --verify --strict --deep --verbose=2 "$app"
test "$(lipo -archs "$exe")" = arm64
cmp "$exe" dist/PlausibleOS.app/Contents/MacOS/PlausibleOS
(
  cd "$check"
  "$exe" --metal-test
  "$exe" --host-test
)
# Verify the actual packaged renderer against the frames just checked
# pixel-by-pixel by cargo test. The two Rust PNG encoders are identical.
while read -r view name frame; do
  "$exe" --snapshot "$view" "dist/$name.png"
  if [[ "$frame" != - ]]; then
    cmp "dist/$name.png" "target/screens/$frame.png"
  fi
done <<'VIEWS'
desktop Desktop stockvga
accessories Accessories stockacc
help Help stockhelpcontents
notepad Notepad stocknp
calc Calc stockcalculator
write Write stockwm
paint Paint stockpaint
scientific Scientific -
about About -
janus Janus -
VIEWS
(cd dist && shasum -a 256 PlausibleOS-arm64.zip > SHA256SUMS && shasum -a 256 -c SHA256SUMS)
