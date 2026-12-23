#!/usr/bin/env bash
# Builds the Plane VPN Fly Rust core (plane-vpn-core) as static libraries for
# iOS and copies them into ios/RustLibs/{iphoneos,iphonesimulator}.
#
# Requirements (macOS):
#   - Xcode command line tools
#   - Rust via https://rustup.rs
#   - rustup target add aarch64-apple-ios aarch64-apple-ios-sim
#     (optional, for Intel Mac simulators: rustup target add x86_64-apple-ios)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IOS_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
ROOT_DIR="$(cd "$IOS_DIR/.." && pwd)"
cd "$ROOT_DIR"

if ! command -v cargo >/dev/null 2>&1; then
  if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
  fi
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo was not found. Install Rust: https://rustup.rs" >&2
  exit 1
fi

if ! command -v rustup >/dev/null 2>&1; then
  echo "error: rustup was not found. Install Rust: https://rustup.rs" >&2
  exit 1
fi

ensure_target() {
  local target="$1"
  if ! rustup target list --installed | grep -qx "$target"; then
    echo "==> rustup target add $target"
    rustup target add "$target"
  fi
}

ensure_target aarch64-apple-ios
ensure_target aarch64-apple-ios-sim

LIB_NAME="libplane_vpn_core.a"
DEVICE_LIB="target/aarch64-apple-ios/release/$LIB_NAME"
SIM_DIR="target/aarch64-apple-ios-sim/release"
SIM_LIB="$SIM_DIR/$LIB_NAME"

echo "==> Building Rust core for device (aarch64-apple-ios, release)"
cargo build --release -p plane-vpn-core --target aarch64-apple-ios

echo "==> Building Rust core for simulator (aarch64-apple-ios-sim, release)"
cargo build --release -p plane-vpn-core --target aarch64-apple-ios-sim

mkdir -p "$IOS_DIR/RustLibs/iphoneos" "$IOS_DIR/RustLibs/iphonesimulator"

# Strip debug symbols to keep the IPA small (the library is an archive, so
# use the Apple archiver-aware strip through `xcrun strip`).
if command -v xcrun >/dev/null 2>&1; then
  cp "$DEVICE_LIB" "$IOS_DIR/RustLibs/iphoneos/$LIB_NAME"
  xcrun strip -S -x "$IOS_DIR/RustLibs/iphoneos/$LIB_NAME" || true
  cp "$SIM_LIB" "$IOS_DIR/RustLibs/iphonesimulator/$LIB_NAME"
  xcrun strip -S -x "$IOS_DIR/RustLibs/iphonesimulator/$LIB_NAME" || true
else
  cp "$DEVICE_LIB" "$IOS_DIR/RustLibs/iphoneos/$LIB_NAME"
  cp "$SIM_LIB" "$IOS_DIR/RustLibs/iphonesimulator/$LIB_NAME"
fi

# On Intel Macs, lipo both simulator slices into one universal library.
if rustup target list --installed | grep -qx "x86_64-apple-ios"; then
  echo "==> Building Rust core for Intel simulator (x86_64-apple-ios)"
  cargo build --release -p plane-vpn-core --target x86_64-apple-ios
  lipo -create \
    "$SIM_LIB" \
    "target/x86_64-apple-ios/release/$LIB_NAME" \
    -output "$IOS_DIR/RustLibs/iphonesimulator/$LIB_NAME"
fi

echo
echo "Built libraries:"
ls -lh "$IOS_DIR/RustLibs/iphoneos/$LIB_NAME" "$IOS_DIR/RustLibs/iphonesimulator/$LIB_NAME"
echo
echo "Next steps on a Mac:"
echo "  brew install xcodegen"
echo "  cd ios && xcodegen generate && open PlaneVPNFly.xcodeproj"
