#!/bin/bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"; cd "$ROOT"
APP="$ROOT/dist/PlusTune.app"
W="$(mktemp -d)"; trap 'rm -rf "$W"' EXIT
cat > "$W/mock-pros" <<'PY'
#!/usr/bin/env python3
import csv, os, sys
from pathlib import Path
if sys.argv[1:]!=["terminal","--no-banner","--backend","solo","v5"] or not os.isatty(0):
    raise SystemExit("Incorrect arguments or not attached via an official-style terminal")
rows=list(csv.DictReader(Path(os.environ["PLUSTUNE_QA_FIXTURE"]).open()))
print("PT1,BEGIN,%d"%len(rows))
for i,r in enumerate(rows):print("PT1,%d,%d,%s,%s"%(i,round(float(r["time"])*1000),r["position"],r["output"]))
print("PT1,END,%d"%len(rows),flush=True)
PY
chmod +x "$W/mock-pros"; mkdir "$W/export"
swiftc app/Sources/PlusTune/{Models,ResponseChart,Store,WireCapture}.swift scripts/qa-workflow.swift -o "$W/verify-app"
# Exercise the packaged capture helper, not just the source file. The wrapper resolves Resources first.
mkdir -p "$W/QAHarness.app/Contents/MacOS" "$W/QAHarness.app/Contents/Resources"
cp "$W/verify-app" "$W/QAHarness.app/Contents/MacOS/PlusTune"
cp "$APP/Contents/Info.plist" "$W/QAHarness.app/Contents/Info.plist"
cp "$APP/Contents/Resources/plus-capture" "$W/QAHarness.app/Contents/Resources/plus-capture"
export PLUSTUNE_ENGINE="$APP/Contents/Resources/plus-tune"
export PLUSTUNE_QA_FIXTURE="$APP/Contents/Resources/bridge/synthetic-step.csv"
"$W/QAHarness.app/Contents/MacOS/PlusTune" "$W/mock-pros" "$W/export"
# Optional on a VEX developer's Mac: compile every real Swift-emitted snippet for the ARM target.
if [[ -n "${PLUSLIB_INCLUDE:-}" && -n "${VEX_CXX:-}" ]]; then
    for f in "$W/export/"*.cpp; do
        "$VEX_CXX" -std=gnu++23 -mcpu=cortex-a9 -mthumb -fsyntax-only "-I$PLUSLIB_INCLUDE" "$f"
    done
    echo 'All nine gain exports passed the PlusLib ARM compiler.'
fi
