#!/usr/bin/env bash
# Runs the drawing tests in a few ways on a computer without a graphics card, and says which ones
# crash. Windows draws with its own software there, called WARP. Microsoft also gives out newer
# versions of it, which programs use when it's in the folder they're in.
set -u
WARP=1.0.20

programs=$(cargo test --release --workspace --no-run 2>&1 | tr '\\' '/' | sed -nE 's/.*Executable tests\/(pictures|effects)\.rs \((.*\/render\/.*)\)$/\2/p')
[ -n "$programs" ] || { echo "The drawing tests weren't found."; exit 1; }

try() {
  for program in $programs; do
    for n in 1 2 3; do
      name="$1, $(basename "$program" | cut -d- -f1), $2 at a time, try $n"
      if RUST_TEST_THREADS=$2 "$program" > drawing.log 2>&1; then
        echo "WORKS  $name"
      else
        echo "FAILS  $name (code $?)"
        tail -n 12 drawing.log | sed 's/^/         /'
      fi
    done
  done
}

try "the usual WARP" 1
try "the usual WARP" 4

if [ "${OS:-}" = Windows_NT ]; then
  curl -L --fail --retry 3 -o warp.zip "https://www.nuget.org/api/v2/package/Microsoft.Direct3D.WARP/$WARP" || exit 1
  7z e -y warp.zip -owarp build/native/bin/x64/d3d10warp.dll > /dev/null || exit 1
  for program in $programs; do cp warp/d3d10warp.dll "$(dirname "$program")/"; done
  try "WARP $WARP" 1
  try "WARP $WARP" 4
  # The rest of the tests use what testers would have.
  for program in $programs; do rm "$(dirname "$program")/d3d10warp.dll"; done
fi
rm -rf warp warp.zip drawing.log
