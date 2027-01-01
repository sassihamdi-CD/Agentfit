#!/usr/bin/env bash
# AgentFit installer for Linux and macOS.
#
# Downloads the prebuilt archive for the current OS/architecture from GitHub
# Releases, verifies its SHA-256 checksum, and installs the single binary into
# a user-writable directory (default ~/.local/bin). No sudo required.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.sh | bash
#
# Environment overrides:
#   AGENTFIT_REPO         GitHub owner/repo (default sassihamdi-CD/Agentfit)
#   AGENTFIT_VERSION      Version tag without 'v', e.g. 0.3.0 (default: latest)
#   AGENTFIT_INSTALL_DIR  Destination directory (default ~/.local/bin)
set -euo pipefail

REPO="${AGENTFIT_REPO:-sassihamdi-CD/Agentfit}"
INSTALL_DIR="${AGENTFIT_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${AGENTFIT_VERSION:-}"

say() { printf 'agentfit-install: %s\n' "$*"; }
die() { printf 'agentfit-install: ERROR: %s\n' "$*" >&2; exit 1; }

command -v curl >/dev/null 2>&1 || die "curl is required"
command -v tar  >/dev/null 2>&1 || die "tar is required"

# --- Detect OS / architecture ---------------------------------------------
os="$(uname -s)"
case "$os" in
  Linux)  target_os="unknown-linux-gnu" ;;
  Darwin) target_os="apple-darwin" ;;
  *) die "unsupported operating system: $os (use a manual build)" ;;
esac

arch="$(uname -m)"
case "$arch" in
  x86_64|amd64)  target_arch="x86_64" ;;
  aarch64|arm64) target_arch="aarch64" ;;
  *) die "unsupported architecture: $arch" ;;
esac

# macOS Intel runners use x86_64-apple-darwin; Apple Silicon uses aarch64.
TARGET="${target_arch}-${target_os}"

# --- Resolve version -------------------------------------------------------
if [[ -z "$VERSION" ]]; then
  say "resolving latest release…"
  VERSION="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
    | sed -n 's/.*"tag_name": *"v\([^"]*\)".*/\1/p' | head -n1)"
  [[ -n "$VERSION" ]] || die "could not determine latest version; set AGENTFIT_VERSION"
fi
TAG="v${VERSION}"

ARCHIVE="agentfit-${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

say "downloading $ARCHIVE"
curl -fSL --retry 3 -o "$TMP_DIR/$ARCHIVE" "$BASE_URL/$ARCHIVE"

say "verifying checksum"
curl -fsSL --retry 3 -o "$TMP_DIR/SHA256SUMS" "$BASE_URL/SHA256SUMS"
( cd "$TMP_DIR" && grep "  $ARCHIVE\$" SHA256SUMS > "$ARCHIVE.sha256" \
    || die "no checksum entry for $ARCHIVE" )
if command -v sha256sum >/dev/null 2>&1; then
  ( cd "$TMP_DIR" && sha256sum -c "$ARCHIVE.sha256" )
elif command -v shasum >/dev/null 2>&1; then
  expected="$(awk '{print $1}' "$TMP_DIR/$ARCHIVE.sha256")"
  actual="$(shasum -a 256 "$TMP_DIR/$ARCHIVE" | awk '{print $1}')"
  [[ "$expected" == "$actual" ]] || die "checksum mismatch"
else
  die "neither sha256sum nor shasum available to verify download"
fi

say "extracting"
tar -xzf "$TMP_DIR/$ARCHIVE" -C "$TMP_DIR"
BIN_SRC="$TMP_DIR/agentfit-${VERSION}-${TARGET}/agentfit"
[[ -f "$BIN_SRC" ]] || die "binary missing from archive"

mkdir -p "$INSTALL_DIR"
install -m 0755 "$BIN_SRC" "$INSTALL_DIR/agentfit"
say "installed agentfit $VERSION to $INSTALL_DIR/agentfit"

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) say "add $INSTALL_DIR to your PATH, e.g.:"
     say "  echo 'export PATH=\"$INSTALL_DIR:\$PATH\"' >> ~/.bashrc   # or ~/.zshrc" ;;
esac

"$INSTALL_DIR/agentfit" --version || true
say "run 'agentfit' in a terminal to start the interactive app."
