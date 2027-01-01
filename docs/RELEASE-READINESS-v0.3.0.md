# AgentFit v0.3.0 — Release readiness report

Date: 2027-01-01 · Prepared on Linux x86_64 (Rust 1.100.1) · Baseline v0.2.1

> Note: the public v0.3.0 branch history was scrubbed of an old key-prefix
> fixture, so commit hashes in earlier reports differ from the final branch;
> file trees and test results are unchanged.

This report records what was actually run for the v0.3.0 public-release
hardening. Commands and outputs are not estimated; items that could **not** be
executed in this environment are marked as such rather than claimed as
verified.

## 1. Final quality gates (actual results)

```text
cargo fmt --all -- --check
  → FMT PASS

cargo clippy --workspace --all-targets -- -D warnings
  → Finished, no warnings/errors

cargo test --workspace
  agentfit (bin) unit/TUI ... 28 passed; 0 failed; 1 ignored
  tests/cli.rs ..............  8 passed; 0 failed
  agentfit-core unit ........ 92 passed; 0 failed
  doctor_and_fix.rs ......... 10 passed; 0 failed
  mock_ollama.rs ............ 11 passed; 0 failed
  ─────────────────────────────────────────────
  TOTAL ..................... 149 passed; 0 failed (1 ignored screenshot generator)

cargo audit
  → exit 0; 247 crates scanned; no vulnerabilities.
    Four accepted warnings are pinned in .cargo/audit.toml / deny.toml.

cargo deny check
  → advisories ok, bans ok, licenses ok, sources ok
```

The ignored test is the deterministic screenshot generator; it was run
explicitly with `AGENTFIT_WRITE_SCREENSHOTS=1` and produced 15 `.txt` captures.

## 2. Real-terminal verification

- Release binary `target/release/agentfit` (`agentfit 0.3.0`, ~11 MB) driven
  under `tmux` 132×44 against the live local Ollama (4 models, OpenCode
  v2.6.7):
  - **No input:** Welcome → automatic nine-stage discovery → Dashboard with
    6 real findings and the integrations strip; `Esc`/`q` path exits `0`.
  - Finding detail, report viewer and menu captured to
    `docs/screenshots/live/` (home path sanitized; secret-scanned).
- **Packaged artifact test:** `scripts/package-release.sh` produced
  `dist/agentfit-0.3.0-x86_64-unknown-linux-gnu.tar.gz` (3.9 MB). It was
  extracted to a clean directory and the **extracted** binary was run:
  - `--version` → `agentfit 0.3.0`
  - piped no-args → help, exit `0`
  - `doctor --json` → schema `1.0.0`, version `0.3.0`, 3 findings (offline URL)
  - PTY dashboard smoke from the extracted binary → dashboard rendered, no panic

## Post-review compatibility finding (2027-01-01)

An independent runtime check of the uploaded Linux x86_64 release artifact
found that it requires GLIBC symbols through 2.39. The artifact therefore
**does not run on Ubuntu 22.04** (GLIBC 2.35); a container smoke test failed
with missing `GLIBC_2.38` and `GLIBC_2.39` symbols. The original host smoke test
only established compatibility with the maintainer's Ubuntu 24.04 system.

The follow-up release candidate changes Linux release builds to native Ubuntu
22.04 x86_64 and ARM64 hosted runners and adds an explicit `readelf` gate with
a GLIBC 2.35 maximum. The ARM64 hosted runner is intended for the public GitHub
repository. These candidate workflow changes are **not validated until the
public GitHub Actions run succeeds**.

The previous `macos-14` and `macos-13` runner labels are also replaced in the
candidate workflows with currently documented `macos-15` and
`macos-15-intel` labels. See the current
[GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners).

## 3. Platform / distribution matrix

| Target | CI workflow | Maintainer hands-on | Release artifact |
| --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | yes (test) | **Yes** (build, tests, PTY, packaged archive) | tar.gz |
| `aarch64-unknown-linux-gnu` | release via `cross` (original workflow; now superseded by the post-review candidate) | No | tar.gz (CI-built) |
| `x86_64-pc-windows-msvc` | yes (native runner test) | No | zip (CI-built) |
| `aarch64-apple-darwin` | yes (macOS 14 runner test) | No | tar.gz (CI-built) |
| `x86_64-apple-darwin` | yes (macOS 13 runner test) | No | tar.gz (CI-built) |

The CI/release workflows were validated for YAML/shell syntax locally but
**GitHub Actions was not executed from this environment**. Therefore the
non-Linux artifacts are *configured and expected*, not personally verified by
the maintainer. The release workflow only creates the GitHub Release after
all five build jobs succeed; the maintainer should still smoke-test at least
one Windows and one macOS archive (or wait for CI test-matrix evidence) before
announcing broad support.

### Follow-up v0.3.1 candidate matrix

The candidate workflows now use the following native runner labels. This is a
configuration change only; all five jobs still require a successful public
GitHub Actions run before platform support is announced.

| Target | Candidate runner | Build method |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | native |
| `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | native (public repositories) |
| `x86_64-pc-windows-msvc` | `windows-2025` | native |
| `aarch64-apple-darwin` | `macos-15` | native Apple Silicon |
| `x86_64-apple-darwin` | `macos-15-intel` | native Intel |

The Linux release jobs additionally run `scripts/check-glibc-baseline.sh`
against the built executable and reject any required GLIBC symbol newer than
2.35 before packaging.

## 4. Security work performed

- Full source audit → [`AUDIT-v0.3.0.md`](AUDIT-v0.3.0.md).
- Fixed: export silent-overwrite (now confirmed), unbounded config reads
  (16 MiB cap), missing stale-plan regression test.
- Verified: no `unsafe`, no external hosts except configured Ollama, no shell
  injection in the version probe, symlink-safe atomic repair with rollback.
- Git history secret scan: full key absent; a key **prefix** in an old test
  was scrubbed from the public history; key rotation recommended.
- Dependency policy (`deny.toml`) and audit config added; third-party license
  inventory in `THIRD_PARTY_LICENSES.md` (all permissive).

## 5. What changed for users

- Bare `agentfit` now performs the read-only check automatically behind a
  Welcome screen; the menu remains available via Esc.
- Dashboard adds an integrations line and keeps the verdict/top-action banner.
- Exporting to an existing file asks before overwriting.
- No CLI flags, JSON fields, exit codes or repair semantics changed.

## 6. Remaining limitations

- Only Linux x86_64 is hands-on verified; other platforms rely on CI.
- Repair concurrency is compare-then-write, not file-locked (documented).
- Redaction is best-effort; verbose output must still be reviewed before
  sharing.
- Diff view has no horizontal word-wrap toggle (horizontal scroll instead).
- TUI uses default/environment config discovery; custom `--config` /
  `--ollama-url` / `--json` remain CLI-only.
- Context-memory advice remains heuristic (`docs/LIMITATIONS.md`).
- Install scripts download from `github.com/AdriForge/agentfit`; if the
  canonical GitHub owner differs, update `REPO` defaults in
  `scripts/install.sh`, `scripts/install.ps1`, the README and issue-template
  links before release.

## 7. Exact release instructions (maintainer)

1. Ensure `master` is clean and the version is `0.3.0` in `Cargo.toml`
   (workspace package + `agentfit-core` version requirement) and
   `Cargo.lock`.
2. Run the gates locally:

   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo audit && cargo deny check
   ```

3. Commit the release and create an annotated tag:

   ```bash
   git add -A
   git commit -m "v0.3.0: public release readiness"
   git tag -a v0.3.0 -m "AgentFit v0.3.0"
   ```

4. **History scrub (already performed for the 0.3.0 branch):** the key-prefix
   fixture was rewritten to the standard fake token across all commits,
   `refs/original` and reflogs were expired, and the objects were
   garbage-collected. A pre-scrub bundle is held **off-repository** by the
   maintainer and must never be pushed. Before the first public push, re-run
   `git log --all -p | grep <prefix>` to confirm zero matches. If a fresh
   squashed public history is preferred instead, create an orphan branch from
   the current tree and push that as `master`.
5. Push and let CI pass:

   ```bash
   git push origin master
   git push origin v0.3.0
   ```

   The `Release` workflow builds the five archives, generates `SHA256SUMS`,
   extracts the `0.3.0` CHANGELOG section and creates the GitHub Release.
6. After the workflow finishes, download `SHA256SUMS` and one archive per
   available platform; verify checksums and run `agentfit --version` plus a
   non-TTY `agentfit doctor` on at least Windows and macOS if possible.
7. Publish/announce only after the release assets and checksums are present.
   If a target fails, fix forward with `v0.3.1` rather than replacing a
   published tag.
8. Rotate the provider key whose prefix appeared in early history.

### Local archive (already produced for review)

```bash
VERSION=0.3.0 TARGET=x86_64-unknown-linux-gnu scripts/package-release.sh
# dist/agentfit-0.3.0-x86_64-unknown-linux-gnu.tar.gz
```

A source review archive is produced separately with `git archive`.
