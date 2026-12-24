#!/bin/bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"; cd "$ROOT"
APP="$ROOT/dist/PlusTune.app"; test -x "$APP/Contents/MacOS/PlusTune"
plutil -lint "$APP/Contents/Info.plist"
codesign --verify --deep --strict --verbose=1 "$APP"
cargo test --locked --manifest-path "$ROOT/engine/Cargo.toml"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
clang++ -std=c++17 -Wall -Wextra -pedantic engine/cpp/simulation.cpp engine/cpp/tests/test_sim.cpp -Iengine/cpp -o "$TMP/sim-test"
"$TMP/sim-test"
PYTHONDONTWRITEBYTECODE=1 python3 bridge/test_capture.py
PYTHONDONTWRITEBYTECODE=1 python3 scripts/qa_engine.py "$APP"
"$APP/Contents/MacOS/PlusTune" --verify-workbench
"$ROOT/scripts/verify-workflow.sh"
(cd dist && shasum -a 256 -c SHA256SUMS.txt)
echo 'Bundle, native engine, protocols, constraints and archive hashes verified.'
