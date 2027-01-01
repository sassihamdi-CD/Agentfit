#!/usr/bin/env bash
# Fail when a Linux GNU binary requires a GLIBC newer than the declared floor.
# Usage: scripts/check-glibc-baseline.sh <binary> [maximum-version]
set -euo pipefail

BIN="${1:?usage: check-glibc-baseline.sh <binary> [maximum-version]}"
MAX_GLIBC="${2:-2.35}"

if [[ ! -f "$BIN" ]]; then
  printf 'glibc-check: ERROR: binary not found: %s\n' "$BIN" >&2
  exit 2
fi
if ! command -v readelf >/dev/null 2>&1; then
  printf 'glibc-check: ERROR: readelf is required (install binutils)\n' >&2
  exit 2
fi

REQUIRED_GLIBC="$(readelf --version-info "$BIN" \
  | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' \
  | cut -d_ -f2 \
  | sort -Vu \
  | tail -n1 || true)"

if [[ -z "$REQUIRED_GLIBC" ]]; then
  printf 'glibc-check: ERROR: no versioned GLIBC requirements found in %s\n' "$BIN" >&2
  exit 1
fi

HIGHEST="$(printf '%s\n%s\n' "$REQUIRED_GLIBC" "$MAX_GLIBC" | sort -V | tail -n1)"
if [[ "$HIGHEST" != "$MAX_GLIBC" ]]; then
  printf 'glibc-check: FAIL: binary requires GLIBC_%s; supported maximum is %s\n' \
    "$REQUIRED_GLIBC" "$MAX_GLIBC" >&2
  exit 1
fi

printf 'glibc-check: PASS: highest required GLIBC_%s (maximum %s)\n' \
  "$REQUIRED_GLIBC" "$MAX_GLIBC"
