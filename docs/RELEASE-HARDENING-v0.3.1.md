# AgentFit v0.3.1 — Distribution hardening candidate

Date: 2027-01-01 · Based on v0.3.0 source

## Motivation

The v0.3.0 Linux x86_64 archive was independently tested in an Ubuntu 22.04
container and failed because it required GLIBC 2.38 and 2.39. Its highest
required symbol was GLIBC 2.39. This report records the focused follow-up
changes prepared for v0.3.1.

## Changes prepared

- Linux release builds now use native Ubuntu 22.04 x86_64 and ARM64 runners.
- A release gate inspects the ELF version requirements and rejects GLIBC
  requirements newer than 2.35.
- macOS CI/release labels were updated to `macos-15` and `macos-15-intel`;
  Windows uses `windows-2025`.
- The release workflow is read-only by default; only the final GitHub Release
  job receives `contents: write`.
- Linux/macOS pinned-version installation documentation now passes overrides
  to the installer process, not to `curl`.
- PowerShell PATH handling now supports null/empty user PATH values, expands
  environment variables, normalizes full path entries, and compares complete
  entries case-insensitively. A focused offline PowerShell test script covers
  null, empty, equivalent/case-insensitive, prefix-collision, append, and
  environment-variable cases; it is wired into the Windows CI job but has not
  yet executed in this sandbox.
- Stale release-report references and the stale README terminal version were
  corrected. Workspace package version is 0.3.1.

## Local checks performed in the review sandbox

- `bash -n` passed for `install.sh`, `package-release.sh`, and
  `check-glibc-baseline.sh`.
- Both GitHub Actions workflow YAML files parsed successfully.
- The new GLIBC gate correctly rejected the uploaded v0.3.0 binary at GLIBC
  2.39 when the maximum was set to 2.35.

## Checks still required on a real build runner

This review sandbox has no Rust toolchain or PowerShell runtime. Therefore it
could not execute Cargo formatting, Clippy, workspace tests, or PowerShell
syntax/runtime tests. The v0.3.1 candidate has not been built against Ubuntu
22.04 and the new Linux binaries have not yet been inspected.

Before tagging v0.3.1, the maintainer must run the full Rust quality gates,
run Windows installer tests (especially null/empty and existing PATH cases),
run the public GitHub Actions matrix, and test all generated artifacts.
The Ubuntu 22.04 ARM64 runner is available for public repositories; the
release workflow should be triggered only after the repository is public.

No repository was pushed, no tag was created, and no GitHub Release was
published as part of this candidate preparation.
