#!/usr/bin/env bash
# Package a built AgentFit binary into a versioned release archive.
#
# Required environment:
#   VERSION  Cargo version without the leading "v" (e.g. 0.3.0)
#   TARGET   Rust target triple (e.g. x86_64-unknown-linux-gnu)
#
# Optional:
#   BIN      Explicit path to the built binary. Defaults to
#            target/$TARGET/release/agentfit, falling back to
#            target/release/agentfit for a host build without --target.
#
# Output: dist/agentfit-$VERSION-$TARGET.tar.gz
set -euo pipefail

: "${VERSION:?VERSION is required (e.g. 0.3.0)}"
: "${TARGET:?TARGET is required (Rust target triple)}"

BIN_NAME="agentfit"
if [[ "$TARGET" == *windows* ]]; then
  BIN_NAME="agentfit.exe"
fi

BIN="${BIN:-target/${TARGET}/release/${BIN_NAME}}"
if [[ ! -f "$BIN" && -f "target/release/${BIN_NAME}" ]]; then
  # Host build performed without --target puts the binary here.
  BIN="target/release/${BIN_NAME}"
fi
if [[ ! -f "$BIN" ]]; then
  echo "error: built binary not found at $BIN" >&2
  exit 1
fi

STAGE="dist/agentfit-${VERSION}-${TARGET}"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$BIN" "$STAGE/${BIN_NAME}"
cp LICENSE-MIT LICENSE-APACHE README.md CHANGELOG.md "$STAGE/"
if [[ -f docs/INSTALL.md ]]; then
  cp docs/INSTALL.md "$STAGE/INSTALL.md"
fi
if [[ -f docs/SECURITY.md ]]; then
  mkdir -p "$STAGE/docs"
  cp docs/SECURITY.md "$STAGE/docs/SECURITY.md"
fi

mkdir -p dist
ARCHIVE="dist/agentfit-${VERSION}-${TARGET}.tar.gz"
tar -C dist -czf "$ARCHIVE" "agentfit-${VERSION}-${TARGET}"
echo "packaged $ARCHIVE"
