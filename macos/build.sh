#!/bin/bash
# Build PersonalIME.app from the Swift shell + the Rust core staticlib.
#
# Expects (CI prepares both, see .github/workflows/macos.yml):
#   ../target/universal/libime_ffi.a        universal Rust staticlib
#   Sources/Generated/ime_ffi.swift         UniFFI Swift bindings
#   Sources/ime_ffiFFI/ime_ffiFFI.h         UniFFI C header
#   Sources/ime_ffiFFI/module.modulemap     module map for the header
# The bindings committed in the repo are refreshed by CI before this
# script runs, so a plain local run also works after a cargo build.
set -euo pipefail
cd "$(dirname "$0")"

mkdir -p build
# SWIFT_TARGET allows cross-compiling (e.g. arm64 app from an Intel CI
# runner): SWIFT_TARGET=arm64-apple-macosx14.0
TARGET_FLAGS=()
if [ -n "${SWIFT_TARGET:-}" ]; then
  TARGET_FLAGS=(-target "$SWIFT_TARGET")
fi
swiftc -O -emit-executable -module-name PersonalIME "${TARGET_FLAGS[@]}" \
  -Xcc -fmodule-map-file="$PWD/Sources/ime_ffiFFI/module.modulemap" \
  -Xcc -I"$PWD/Sources/ime_ffiFFI" \
  -L "$PWD/../target/universal" -lime_ffi \
  -framework Cocoa -framework InputMethodKit -framework Carbon \
  -o build/PersonalIME \
  Sources/PersonalIME/main.swift \
  Sources/PersonalIME/PersonalImeController.swift \
  Sources/Generated/ime_ffi.swift

rm -rf build/PersonalIME.app
mkdir -p build/PersonalIME.app/Contents/MacOS build/PersonalIME.app/Contents/Resources
cp build/PersonalIME build/PersonalIME.app/Contents/MacOS/PersonalIME
cp Info.plist build/PersonalIME.app/Contents/Info.plist
codesign --force --sign - build/PersonalIME.app
echo "built: $PWD/build/PersonalIME.app"
