# AgentFit v0.1.2 — Correctness & Release Hardening Report

Date: 2026-12-31 · Scope: the five requested corrections only. No new product
features, runtime dependencies, dashboards, telemetry or cloud services.

Verification commands (all executed successfully on Linux x86_64, Rust 1.100.1):

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Result: **114 tests passed, 0 failed**; fmt clean; clippy clean.

---

## 1. Configuration precedence

### Issue

The README and the crate-level doc comment presented the order as
"system → global → direct → `.opencode`" inside a list labelled *lowest →
highest*, which contradicted the implementation (system is the highest
discovered layer). `OPENCODE_CONFIG` was also treated as an explicit-only
bypass identical to `--config`, which does not match OpenCode's own behavior.

### Evidence

- Current official docs
  (<https://opencode.ai/docs/config/#locations>): global → direct project
  files farthest→closest → `.opencode` files farthest→closest (every
  `.opencode` overrides every direct file) → system overrides all.
- Live `opencode debug config --standalone` (OpenCode v2.6.7) in a controlled
  temp tree returned source order:
  `global opencode.json`, `global dir`, `[OPENCODE_CONFIG explicit.json]`,
  `project opencode.json`. The binary's config loader places the explicit file
  between global and project.

### Correction

- Rewrote the README "Configuration discovery & precedence" section and the
  `paths.rs` module comment to the verified low→high order.
- Split AgentFit's own override (`--config` / `AGENTFIT_CONFIG`, explicit-only
  bypass) from OpenCode's `OPENCODE_CONFIG`, now modeled as a new
  `ConfigLayer::OpenCodeEnv` at precedence between global and project.
- Replaced fixed numeric bands (which could theoretically collide for very
  deep trees) with monotonic positions assigned in assembly order.
- Added a limitation note when `OPENCODE_CONFIG` is present: its rank is
  inferred from v2.6.7 source/debug ordering because the public docs omit it.
- Documented the `.json` vs `.jsonc` same-directory assumption (JSONC ordered
  after JSON and wins; OpenCode does not specify).

### Tests

- `full_precedence_layer_sequence_matches_documented_order` — seven-layer
  sequence and strictly increasing precedence; every direct file precedes
  every `.opencode` file; system last.
- `open_code_env_layer_sits_between_global_and_project`.
- `jsonc_outranks_json_when_both_exist_in_one_directory`.
- Pre-existing precedence/merge tests retained
  (`project_precedence_order_is_correct`,
  `higher_precedence_overrides_limit_and_source_moves`).

### Remaining limitation

Managed MDM sources (macOS managed preferences plist, Windows policy registry)
are still not read; OpenCode's merge library itself is not executed, so exotic
plugin/remote-config mutation remains out of scope.

---

## 2. Strict tool-call validation

### Issue

The validator used `tool_calls.first()`, silently ignoring any additional
calls, so a multi-call response (including one valid call plus an invalid
extra) was accepted on the strength of the first call.

### Correction

- The probe now requires **exactly one** native `message.tool_calls` entry.
  - 0 native calls → existing content/decline/empty/truncated classification.
  - 1 native call → existing name/argument validation.
  - ≥2 native calls → new `multiple_tool_calls` failure (the response is
    rejected even if the first call is valid).
- Added `native_tool_call_count` to the JSON report and the text renderer
  (`Native tool_calls: <bool> (count: N)`).
- Content-encoded-call classification is unchanged; the native Ollama probe
  remains explicitly distinct from OpenCode end-to-end compatibility.

### Tests

- `rejects_two_valid_native_calls`
- `rejects_valid_plus_invalid_native_calls` (correct first call +
  `delete_files` second call)
- `rejects_multiple_calls_even_when_one_is_malformed`
- `exactly_one_native_call_sets_count_one`

### Remaining limitation

The probe still sends one fixed prompt/tool and does not measure multi-turn
reliability; a model that passes once is not guaranteed stable.

---

## 3. Context estimate wording

### Issue

The `probably_safe` label could be read as a guarantee, and the report did not
clearly state that the native window is a ceiling rather than an automatically
achievable or optimal setting.

### Correction

- Added a required `estimate_disclaimer` string to every `ContextFacts` JSON
  object: the KV figure is an fp16 upper bound, the native window is a hard
  ceiling (not a recommendation), and "probably safe" refers only to rough
  memory headroom.
- Changed text labels to "heuristic: likely RAM headroom, NOT a guarantee" and
  the KV line to "fp16 upper bound"; assessment reasons now say "Heuristic
  memory estimate".
- Calculation itself is unchanged (same layer/head-dimension formula and
  thresholds).

### Tests

- `disclaimer_frames_estimate_as_heuristic_not_guarantee` asserts the words
  `heuristic`, `not a guarantee`, `ceiling`, and that reasons contain
  `heuristic` but not `guaranteed safe`.

### Remaining limitation

Free VRAM is not exposed by `/api/ps`, so GPU-offloaded models remain
`uncertain`; KV quantization and runtime memory overhead are not modeled.

---

## 4. Repair safety (atomic replacement / symlinks)

### Issue

`agentfit fix` wrote a fixed-name temp sibling and renamed over the config
path. If the config path was a symlink (dotfiles repo), `rename(tmp, symlink)`
replaces the **symlink itself** with a regular file and leaves the linked target
unmodified — silently breaking the user's setup. The fixed temp name could also
collide between concurrent runs.

### Correction

- New `resolve_write_target`: symlink paths are canonicalized to the real
  regular-file target; backup, temp file, permission copy, rename, validation
  and rollback all operate on that target. The original symlink is preserved.
- `AppliedFile.resolved_file` records the target when resolution occurred;
  rollback commands target the real file.
- Temp names are now unique:
  `.<name>.agentfit-tmp-<pid>-<nanos>`.
- Temp file is `sync_all`'d before rename; parent directory fsync is attempted
  best-effort after rename.
- Same-directory temp guarantees same-volume atomic rename on Unix
  (`rename(2)`) and Windows replace-existing move semantics.
- Backup → confirm → validate → auto-rollback behavior is unchanged.

### Tests

- Unit: `regular_file_resolves_to_itself`,
  `symlink_resolves_to_target_not_link_path` (Unix),
  `temp_path_is_sibling_and_unique`.
- End-to-end (Unix): `fix_preserves_symlink_and_writes_real_target` — applies a
  real plan through a symlink, asserts the link survives with the same target,
  bytes land in the real file, backup is beside the real file, and rollback
  restores content through the link.

### Remaining limitation

Windows symlink behavior was reviewed by API semantics but not executed on a
Windows runner; the symlink-specific test is `#[cfg(unix)]`. Directory fsync is
best-effort and ignored on platforms/filesystems that reject it.

---

## 5. Verbose security / redaction

### Issue

The redactor covered JSON fields, Bearer tokens and `sk-*` keys but missed URL
userinfo, query parameters and raw header/env assignments. The "best-effort"
nature was documented but not surfaced at the point of use.

### Correction

- Added redaction for:
  - `scheme://user:pass@host` userinfo (user-only form too),
  - query parameters (`?api_key=…`, `&token=…`),
  - assignment/header forms (`API_KEY=…`, `x-api-key: …`, `secret: …`),
  with word-boundary handling so `monkey=banana` is not treated as a key.
- Added `VERBOSE_WARNING`, printed in the report's raw-exchange section, and
  strengthened `SECURITY.md` / `LIMITATIONS.md`: redaction is not complete,
  model output may echo secrets, inspect before sharing.

### Tests

- `redacts_url_userinfo_password`, `redacts_url_userinfo_token_only`,
  `redacts_query_api_key`, `redacts_env_style_assignment`,
  `redacts_header_style_assignment`,
  `does_not_match_key_inside_other_word`, plus the pre-existing JSON/Bearer/sk
  tests.

### Remaining limitation

This is pattern-based scrubbing, not a certified DLP/secret scanner; unusual
credential formats or secrets embedded in model prose can still pass through.

---

## Files changed

`paths.rs`, `config.rs`, `engine.rs`, `toolcall.rs`, `types.rs`,
`context.rs`, `redact.rs`, `fix/apply.rs`, `report/text.rs`,
`diagnose/system.rs`, CLI `main.rs`, integration tests, `README.md`,
`CHANGELOG.md`, `docs/{LIMITATIONS,SECURITY,JSON_SCHEMA,RELEASE-v0.1.2}.md`,
and the version bump. No new third-party dependencies were added.
