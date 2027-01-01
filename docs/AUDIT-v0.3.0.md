# AgentFit v0.3.0 — Repository audit report

Date: 2027-01-01 · Baseline: v0.2.1 · Audit target: v0.3.0 release
(commit hashes in this report refer to the pre-scrub local history; the
public v0.3.0 branch was history-scrubbed, so hashes differ while file trees
are unchanged.)
Auditor: release engineer / maintainer (first-party audit; an independent
review is still welcome)

Scope: every Rust module in `agentfit-core` and the `agentfit` binary/TUI,
build/release files, scripts, fixtures, tests, documentation and Git history.
Method: source review of trust boundaries and filesystem/network/process
handling, dependency audit, history secret scan, and the full automated test
suite. This report records real findings with file evidence; it does not
invent stylistic issues.

## Summary

The codebase is small, modular and unusually safety-conscious for a developer
tool: all diagnostic logic is isolated in `agentfit-core`, the repair path
already implemented symlink resolution, sibling-temp atomic rename,
permission preservation, post-write validation and rollback, and the TUI
delegates to the same engine. No `unsafe`, no external network destinations
beyond the configured local Ollama endpoint, and no shell command
construction were found.

The audit found **no Critical or High code-execution/data-exfiltration
vulnerability**. Two Medium issues (Git-history key prefix; export overwrite)
and several Low/process items were identified; the actionable code issues are
**fixed in v0.3.0** and covered by regression tests. Remaining items are
documented accepted risks or release-process follow-ups.

## Findings

| ID | Severity | Area | Summary | Disposition |
| --- | --- | --- | --- | --- |
| A-01 | Medium | Git history | Real provider-key **prefix** present in an early redaction test | Scrubbed for public history; key rotation recommended |
| A-02 | Medium | TUI safety | Markdown export overwrote an existing path without confirmation | **Fixed** — existence check + overwrite modal + tests |
| A-03 | Low | Filesystem | Unbounded `read_to_string` of config candidates / apply re-read | **Fixed** — bounded reader (16 MiB) + tests |
| A-04 | Low | Concurrency | Apply uses compare-then-write, not an advisory lock | Guard + new regression test; residual window documented |
| A-05 | Low | Supply chain | Transitive advisory *warnings* (`paste`, `lru`, `chrono`) | Accepted with rationale; `cargo audit`/`deny` in CI |
| A-06 | Medium (process) | Release eng. | Baseline CI was Linux-only; no release automation | **Addressed** — OS test matrix + tag release workflow + installers |
| A-07 | Low | Docs/community | Missing ARCHITECTURE/CONTRIBUTING/INSTALL/templates | **Addressed** in v0.3.0 |
| A-08 | Info | Panic surface | Many `unwrap/expect` occurrences | Reviewed: tests or internally-validated values; TUI panic hook restores terminal |
| A-09 | Info | Process spawn | `opencode --version` probe | Safe: resolved path, no shell, 8 s timeout |
| A-10 | Info | Network egress | Only configured Ollama endpoint contacted | Verified by source scan |
| A-11 | Low | File ownership | Repair preserves mode but not owner when run as root | Documented limitation |
| A-12 | Info | Redaction | Best-effort secret redaction on verbose output | Already documented with explicit warning |

### A-01 — Provider key prefix in Git history (Medium)

Evidence:

```text
$ git log --all -p | grep 'sk-apx…'      # prefix fragment in an early test
crates/agentfit-core/src/redact.rs
$ git log --oneline -S'<prefix-fragment>'
<early v0.1.x commit>  introduced the redaction fixture
<security commit>      replaced it with a fake sample
```

The **full** key was checked by its complete value and is **not** present in
any historical blob (0 matches). The committed string was a ~39-character
prefix fragment of the real key, used as a redaction fixture before being
replaced with `sk-test-FAKE…` in `65b093a`. The current `HEAD` tree contains
no real key or prefix; this report deliberately records only a masked
`sk-apx…` marker.

Action for the public release:

1. The maintainer should **rotate/revoke that provider key** regardless of the
   scrub, because the prefix existed in a local Git database.
2. Public `master` history is rewritten to replace the prefix with a fake
   token; a pre-scrub bundle is kept outside the repository. After scrub,
   `git log -p` is re-scanned and the working tree is re-tested.
3. `.gitignore` already excludes `.env*`; no real `opencode.json` is tracked
   (only `fixtures/`).

### A-02 — Export could overwrite an existing file (Medium, fixed)

Before v0.3.0, `tui/report.rs::export_markdown` called `std::fs::write(path, …)`
directly and the TUI returned to the report immediately after Enter. A
mistyped or reused path could therefore replace an unrelated file with no
warning.

Fix:

- New `export_report(report, path, overwrite)` returns
  `ExportOutcome::AlreadyExists` without writing.
- The event loop opens an `ExportConfirm` modal; only `y/Enter` calls the
  confirmed overwrite path.
- Tests: `export_refuses_existing_file_until_overwrite_approved`,
  `export_creates_new_file_without_confirmation`, and the
  `export_overwrite_confirmation_flow` state test.

### A-03 — Unbounded configuration reads (Low, fixed)

`opencode/config.rs::load_files` and `fix/apply.rs` used
`std::fs::read_to_string` on discovered paths. Configs are normally kilobytes,
but a swapped-in huge file could cause large allocations. Added
`fsutil::read_to_string_bounded` with a 16 MiB ceiling and a regular-file
check, used on both read paths. Unit tests cover normal, oversized, missing,
directory and symlink cases.

### A-04 — Concurrent modification window (Low, accepted + tested)

`apply_plan` re-reads the target and compares it to `file_plan.original`
before backup/write, which catches edits between planning and apply. There is
no advisory lock, so a writer modifying the file during the short
backup→rename window remains last-writer-wins. This is acceptable for a
single-user local developer tool; a lock file would add stale-lock and
cross-platform complexity disproportionate to the risk. The existing guard
now has an explicit regression test
(`refuses_to_apply_when_file_changed_after_plan`) proving the file is
untouched and no backup is created when the guard trips.

### A-05 — Dependency advisories (Low, accepted)

`cargo audit` (247 crates) reported **no vulnerabilities**, only warnings:

- `RUSTSEC-2024-0436` `paste` unmaintained — transitive proc-macro via
  `ratatui 0.29`; build-time only.
- `RUSTSEC-2026-0002` / `RUSTSEC-2026-0253` `lru 0.12.5` unsound warnings —
  transitive via `ratatui 0.29`; AgentFit does not call the affected
  `IterMut`/`pop` paths directly.
- `RUSTSEC-2026-0543` `chrono` maintenance notice — local timestamp formatting
  only.

No fixed upgrade is available without moving ratatui. The IDs are pinned with
rationale in `deny.toml` and `.cargo/audit.toml`; `cargo deny check` passes
(licenses/bans/sources/advisories). Revisit on the next ratatui upgrade.

### A-06 — Release/CI coverage (Medium process gap, addressed)

The v0.2.1 workflow ran fmt/clippy/test on Ubuntu only and had no release
automation. v0.3.0 adds:

- `ci.yml`: lint job; native test matrix on Ubuntu, Windows, macOS 14 (arm64)
  and macOS 13 (Intel); security job running `cargo audit` + `cargo deny`.
- `release.yml`: tag-driven matrix for the five targets, archives,
  `SHA256SUMS`, changelog-derived release notes and a GitHub Release.
- `scripts/install.sh` / `install.ps1` with checksum verification.

**Caveat:** these workflows were authored and YAML/shell-syntax checked
locally, but GitHub Actions was not executed from this environment. The first
tagged run is the real cross-platform verification; maintainers should not
announce support for a target whose CI/release job is red.

### A-08/A-09/A-10 — Panic surface, subprocess, network (Info, sound)

- No `unsafe` in either crate.
- Non-test `unwrap/expect` occurrences were spot-audited; they are largely in
  tests or on values already validated by parsing/discovery. The TUI installs
  a panic hook that disables raw mode and leaves the alternate screen.
- The only subprocess is `tokio::process::Command::new(<resolved opencode>)
  .arg("--version")` with an 8 s timeout; the path comes from PATH/known
  locations and no shell is used.
- Source scan found no hard-coded external hosts other than documentation
  URLs and test/example strings; HTTP calls are built from the normalized
  Ollama base URL (default loopback).

## Filesystem safety review (repair path)

The repair implementation (`crates/agentfit-core/src/fix/apply.rs`) was
reviewed line by line:

1. Re-read + equality guard before any mutation.
2. Symlink canonicalization so the link itself is never replaced.
3. Timestamped, collision-safe backup next to the real target.
4. Unique dotfile temp in the same directory (same-volume atomic rename).
5. Unix mode preservation onto the temp file before rename.
6. Best-effort file and directory `fsync`.
7. Post-rename JSONC parse + every pointer/value verification.
8. Automatic backup restore on validation failure.
9. Printed manual rollback command.

Residual: ownership is not explicitly restored (relevant only when run as
root over another user's file), and the advisory-lock window noted in A-04.

## Commands run during the audit

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo audit
cargo deny check
git log --all -p | grep <secret patterns>
```

Actual results are recorded in
[`RELEASE-READINESS-v0.3.0.md`](RELEASE-READINESS-v0.3.0.md).
