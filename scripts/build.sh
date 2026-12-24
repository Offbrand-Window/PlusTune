#!/bin/bash
# Build on a Mac with Xcode (or compatible command-line tools) and Cargo.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
OUT="$ROOT/dist"
cd "$ROOT"; mkdir -p "$OUT"
STAGE="$(mktemp -d "$OUT/.package.XXXXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --locked --release --manifest-path "$ROOT/engine/Cargo.toml"
swift build --package-path "$ROOT/app" -c release
SWIFT_BIN="$(swift build --package-path "$ROOT/app" -c release --show-bin-path)"
APP="$STAGE/PlusTune.app"; RES="$APP/Contents/Resources"; MAC="$APP/Contents/MacOS"
mkdir -p "$MAC" "$RES"
install -m 755 "$SWIFT_BIN/PlusTune" "$MAC/PlusTune"
install -m 755 "$ROOT/engine/target/release/plus-tune" "$RES/plus-tune"
install -m 755 "$ROOT/bridge/plus-capture" "$RES/plus-capture"
install -m 644 "$ROOT/bridge/synthetic-step.csv" "$RES/sample-step.csv"
if [[ -f "$ROOT/THIRD_PARTY_NOTICES.md" ]]; then
    install -m 644 "$ROOT/THIRD_PARTY_NOTICES.md" "$RES/THIRD_PARTY_NOTICES.md"
fi
mkdir -p "$RES/bridge"
rsync -a --exclude='__pycache__' --exclude='.DS_Store' "$ROOT/bridge/" "$RES/bridge/"
swift "$ROOT/scripts/make-icon.swift" "$STAGE/AppIcon.iconset"
iconutil -c icns "$STAGE/AppIcon.iconset" -o "$RES/AppIcon.icns"
cat >"$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>PlusTune</string>
<key>CFBundleDisplayName</key><string>PlusTune</string>
<key>CFBundleIdentifier</key><string>io.pluslib.PlusTune</string>
<key>CFBundleExecutable</key><string>PlusTune</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSPrincipalClass</key><string>NSApplication</string>
</dict></plist>
PLIST
plutil -lint "$APP/Contents/Info.plist"
codesign --force --sign - --timestamp=none "$RES/plus-tune"
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --deep --strict --verbose=1 "$APP"
ARCH="$(uname -m)"; /usr/bin/ditto -c -k --norsrc --keepParent "$APP" "$STAGE/PlusTune-macOS-$ARCH.zip"
mkdir -p "$STAGE/PlusTune-Source"
# Explicit top-level inventory and exclusions keep build caches and local state out of the deliverable.
for F in README.md THIRD_PARTY_NOTICES.md .gitignore app bridge docs engine scripts; do
    [[ -e "$ROOT/$F" ]] || continue
    rsync -a --exclude=.build --exclude=target --exclude='__pycache__' --exclude='*.pyc' --exclude='.swiftpm' --exclude=.DS_Store --exclude=xcuserdata --exclude='.git' --exclude='*.o' --exclude='*.dSYM' "$ROOT/$F" "$STAGE/PlusTune-Source/"
done
/usr/bin/ditto -c -k --norsrc --keepParent "$STAGE/PlusTune-Source" "$STAGE/PlusTune-Source.zip"
# Only replace files in the build-generated dist directory after successful signing and packaging.
if [[ -e "$OUT/PlusTune.app" ]]; then mv "$OUT/PlusTune.app" "$STAGE/previous.app"; fi
mv "$APP" "$OUT/PlusTune.app"
mv -f "$STAGE/PlusTune-macOS-$ARCH.zip" "$OUT/"; mv -f "$STAGE/PlusTune-Source.zip" "$OUT/"
(cd "$OUT" && shasum -a 256 "PlusTune-macOS-$ARCH.zip" "PlusTune-Source.zip" >SHA256SUMS.txt)
printf 'Built %s\n' "$OUT/PlusTune.app" "$OUT/PlusTune-macOS-$ARCH.zip" "$OUT/PlusTune-Source.zip"
