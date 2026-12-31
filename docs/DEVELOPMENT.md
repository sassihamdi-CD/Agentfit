# Development report — AgentFit v0.1

Status: **feature-complete for the v0.1 definition of done.** The workspace
compiles, all automated tests pass, `fmt`/`clippy` are clean, and the CLI was
run against both a fixture mock Ollama and the developer's real OpenCode
config with Ollama stopped.

- Toolchain: Rust **1.100.1**, edition **2024**, `rust-version = 1.85`
- Platform validated: Linux x86_64 (Ubuntu 24.04 kernel line)
- Crates: `agentfit-core` (library, ~7.6k lines incl. tests) and `agentfit` (thin Clap CLI)
- Third-party crates: `tokio`, `clap`, `reqwest` (rustls), `serde`, `serde_json`,
  `sysinfo`, `thiserror`, `strsim`, `chrono`; dev-only `tempfile`.

---

## 1. What was implemented (by requested phase)

### Phase 1 — Environment detection ✅

- OS (`std::env::consts::OS` + `sysinfo::System::os_version`), architecture,
  logical/physical cores, total/available memory.
- Ollama availability + version via `GET /api/version`; client normalizes
  native roots, `/v1` and `/api` suffixes, `host:port`, `:port` (`OLLAMA_HOST`).
- OpenCode binary discovery on `PATH` + `~/.opencode/bin` + `~/.local/bin`,
  version probe (`opencode --version`, 8 s timeout), config directory
  resolution (`XDG_CONFIG_HOME`, `OPENCODE_CONFIG_DIR`).
- Model inventory: `/api/tags`, running `/api/ps`, per-model `/api/show`.
- **Context separation:** native window from
  `model_info.<arch>.context_length`; Modelfile `num_ctx` from
  `modelfile`/`parameters`; actual allocation from `/api/ps context_length`
  when exposed. These are stored and rendered as distinct fields.

### Phase 2 — Configuration analysis ✅

- JSONC parser (comments + trailing commas) with position-preserving
  stripping so serde line/column errors map to the original file.
- Config discovery implementing the documented precedence: system → global →
  farthest→closest direct project configs → `.opencode` configs → explicit.
- Deep merge with source attribution: every extracted value records the exact
  file + JSON-pointer-like path that defines it.
- Dual schema support: legacy `provider/npm/options` and current
  `providers/package/settings`, including model `tool_call`, de-facto `tools`,
  and `capabilities.tools`.
- Compared fields: model identity (`modelID`/`id`/map key),
  `limit.context/input/output`, compaction `auto/keep.tokens/buffer`,
  provider base URL/package/runtime.
- Confidence levels + explicit limitations for parse errors, mixed
  generations, `.json`+`.jsonc` collisions, explicit-only runs and unresolved
  `{env:}`/`{file:}` substitutions. Unknown values are reported as unknown,
  never invented.
- Rules: context exceeds running/native/Modelfile, under-utilization, missing
  context/input/output limits, input+output>context, output≥context, wrong
  model identifiers with similarity suggestions, unavailable models,
  missing/unknown providers, invalid/unresolved base URLs, compaction
  keep-too-large/invalid-buffer/disabled/defaults, tool-key/support mismatches,
  coarse memory hint.

### Phase 3 — Safe tool-calling diagnostic ✅

- `agentfit test <model>` sends one fixed synthetic `agentfit_ping` tool with
  a required `message` argument to native `/api/chat` (`stream:false`,
  temperature 0, bounded `num_predict`).
- Validates: call produced, exact function name, arguments present and valid
  JSON (object or JSON-encoded string), required args present.
- Classifies `connect` / `timeout` / `http_status` / `api_error` / `decode` /
  `no_tool_call` / `wrong_function_name` / `bad_arguments` /
  `missing_required_arguments`, with duration and `/api/show` capabilities.
- Nothing is executed. Every report carries the scope notice that this tests
  Ollama native capability, **not** the OpenCode runtime adapter.
- `doctor --test-tools [--test-model M]` runs the same probe and folds the
  result into findings.

### Phase 4 — Actionable report ✅

- `agentfit doctor` text report: environment, OpenCode files/effective config,
  a dedicated **Context comparison** table (OC ctx/in/out vs native/Modelfile/
  running + verdict), Ollama inventory, findings with severity/evidence/
  numbered remediation/safe-fix hints, notices, summary and next step.
- `agentfit doctor --json` emits the documented stable schema
  (`schema_version 1.0.0`); see [`JSON_SCHEMA.md`](JSON_SCHEMA.md).
- Exit-code policy: `0` clean, `2` high/critical findings or failed probe,
  `1` fatal error.

### Phase 5 — Safe repair ✅

- `agentfit fix --dry-run` (default) groups proposals by file, replays them
  through a comment-preserving span editor, validates the result parses, and
  prints per-leaf old→new values, basis, caveats and a line-level unified diff.
- `agentfit fix --apply` shows the plan, requires `yes`/`--yes`, re-reads for
  concurrent modification, creates a timestamped backup, writes via temp file
  + rename with permission preservation, re-parses and verifies every target
  value, auto-restores the backup on validation failure, and prints rollback.
- Only numeric `limit.context/input/output` leaves on existing models are
  edited. Ollama settings are never changed.

---

## 2. Module map

```text
crates/agentfit-core/src/
├── lib.rs                 crate root + re-exports
├── model.rs               stable report/finding/fix schema
├── engine.rs              doctor/test orchestration + endpoint selection
├── env_detect.rs          OS/CPU/memory
├── identity.rs            provider/model refs, tag defaulting, fuzzy suggestions
├── ollama/
│   ├── client.rs          reqwest client, URL normalization, error kinds
│   ├── types.rs           wire + report types
│   └── inventory.rs       /api/tags,/api/ps,/api/show merge + ctx extraction
├── opencode/
│   ├── jsonc.rs           comment/trailing-comma stripping + parse errors
│   ├── paths.rs           install detection + documented precedence walk
│   └── config.rs          load, deep merge, dual-generation extraction, sources
├── diagnose/
│   ├── mod.rs             rule runner, sort/dedupe
│   ├── evidence.rs        joins OC models ↔ Ollama inventory, fix targets
│   ├── limits.rs          context/input/output rules + fix proposals
│   ├── provider.rs        provider/model identity + tool declaration rules
│   ├── system.rs          install/connectivity/memory/compaction/tool finding
│   └── toolcall.rs        synthetic probe + response validation
├── fix/
│   ├── edit.rs            byte-span JSONC parser + surgical leaf editor
│   ├── diff.rs            LCS unified diff
│   ├── plan.rs            proposals → validated per-file plan
│   └── apply.rs           backup/atomic write/verify/rollback
├── report/
│   ├── text.rs            human report + fix/test renderers
│   └── json.rs            JSON renderers
└── testing.rs             localhost mock Ollama server (test support)

crates/agentfit/src/main.rs  Clap CLI (doctor/test/fix), prompts, exit codes
fixtures/
├── ollama/                version/tags/ps/show/chat JSON fixtures
└── opencode/              legacy mismatch/healthy, v2, broken, minimal, unknown
scripts/mock_ollama.py       stdlib mock server for manual demos
docs/examples/               real captured output from the compiled binary
```

---

## 3. Test results

Command: `cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test`

```text
unit tests (agentfit-core):             51 passed; 0 failed
tests/mock_ollama.rs:                    7 passed; 0 failed
tests/doctor_and_fix.rs:                 9 passed; 0 failed
tests/cli.rs:                            6 passed; 0 failed
agentfit CLI unit target:                0 tests
TOTAL                                   73 passed; 0 failed
clippy --all-targets -D warnings:        clean (0 warnings)
cargo fmt --check:                       clean
```

Coverage highlights:

- JSONC: comments, block comments, comment-like text in strings, escaped
  quotes, trailing commas, line/column preservation.
- Precedence: global < farthest direct < closest direct < `.opencode` < system;
  explicit short-circuit; JSON+JSONC discovery.
- Config: legacy and v2 shapes, override source moves to the winning file,
  buffer parsing, env substitution.
- Context extraction: architecture-prefixed native key, fallbacks, zero
  handling, Modelfile/parameters `num_ctx` forms.
- Identity: `:latest` defaulting, case, same-repo/different-tag suggestions,
  typo suggestions, no false suggestions for unrelated names.
- Editor: replace scalar, insert into existing object, create missing
  `limit`, preserve comments, trailing commas, empty objects, tab indentation,
  sequential multi-edit composition.
- Tool probe: valid object args, JSON-string args, wrong name, missing arg,
  no tool call, malformed JSON, timeout classification.
- Mock HTTP: real reqwest ↔ localhost server for all endpoints.
- End-to-end: mismatch finding set, healthy has no high, v2 parse, broken
  JSONC reported, minimal built-in discovery, secret non-leakage, full
  plan→apply→verify→re-diagnose→rollback, broken-file refusal.
- CLI subprocess: help, JSON doctor + exit 2, healthy text + exit 0,
  test pass/fail + exit codes, dry-run no-write, apply backup, unreachable
  server exit 2 **without** a false "model not installed".

### Running the demo without Ollama or models

```bash
python3 scripts/mock_ollama.py --port 11500 &
cargo run -- doctor --config fixtures/opencode/legacy-mismatch.jsonc \
  --ollama-url http://127.0.0.1:11500
```

---

## 4. Real-machine validation

The CLI was additionally run against this developer's actual
`~/.config/opencode/opencode.json` (a legacy `provider` config with
`apinex`, `ollama` and `magnitude` providers) while the Ollama service was
stopped:

- The real file parsed successfully (7,411 bytes, JSON, confidence high).
- The default model `apinex/free/glm-5.3-flash` and all provider/model entries
  were extracted; the Ollama entry `gpt-oss:20b-8k` with
  `limit.context=8192/output=2048` and the unrecognized `tools: true` key were
  correctly identified.
- With `/api/tags` unavailable, AgentFit emitted `OLLAMA_UNREACHABLE` and
  configuration-only findings (missing input, small-context heuristic,
  `tools` key, compatibility transport) but **not** a false
  `MODEL_NOT_INSTALLED`. This gating was added after the first real run
  exposed the false positive and is covered by a regression test.
- Secret scan: the configured `apiKey` string appears **0 times** in the
  rendered report.

---

## 5. Notable design decisions

1. **Evidence hierarchy for fixes.** Proposed context uses the actual running
   allocation first, then Modelfile `num_ctx`, then the native window with an
   explicit caveat. Input is derived from the *proposed corrected* context so
   applying all fixes together cannot create `input + output > context`.
2. **No fabricated certainty.** Missing `/api/ps context_length` is reported
   as unknown; unreachable tags disable identity rules instead of implying
   models are absent.
3. **Surgical edits over re-serialization.** A span editor preserves comments
   and unrelated formatting; the file is never round-tripped through
   `serde_json::to_string_pretty`.
4. **Two config generations.** Rather than assuming the current schema, the
   analyzer reads both `provider` and `providers` and records which one each
   model came from.
5. **Library + thin CLI.** All behavior is testable without spawning the
   binary; the CLI only handles Clap, prompts, exit codes and rendering.

## 6. Remaining issues / possible v0.2 work

- Validate on macOS and Windows (code paths exist; CI runners needed).
- Read managed config sources (MDM plist / Windows policy) and
  `OPENCODE_CONFIG_CONTENT`.
- Optional `opencode debug config` cross-check to confirm effective values
  against OpenCode's own resolved view.
- Richer fix coverage: compaction values, model-id renames behind an explicit
  `--allow-rename`, provider-block scaffolding.
- Watch mode / continuous monitoring and SARIF output are intentionally not
  in v0.1.
- The largest modules (`opencode/config.rs`, `fix/edit.rs`,
  `report/text.rs`) are cohesive but could be split further if rule count
  grows.
- No signed release binaries or package-manager distribution yet.

## 7. Reproduction commands

```bash
cd agentfit
cargo build --release
cargo test
python3 scripts/mock_ollama.py --port 11500 &
./target/release/agentfit doctor \
  --config fixtures/opencode/legacy-mismatch.jsonc \
  --ollama-url http://127.0.0.1:11500
```

---

## 8. v0.1.1 — tool-calling investigation update

Focused follow-up after a real `qwen2.5-coder:3b` probe failed. Full write-up:
[`INVESTIGATION-v0.1.1.md`](INVESTIGATION-v0.1.1.md).

Changes (no scope expansion beyond tool diagnostics + context explanation):

- **Root cause found empirically:** the model returns the call as bare JSON in
  `message.content`; Ollama only maps `<tool_call>`-wrapped calls to native
  `message.tool_calls`. Reproduced with Ollama's own documented weather
  example, ruling out the AgentFit prompt.
- New `tool_call_in_content` classification plus `model_declined`,
  `empty_response`, `truncated`; transport/HTTP/timeout categories unchanged.
- `ToolTestReport` gains `done_reason`, `completion_tokens`,
  `message_content`, `content_encoded_call`, and verbose-only redacted
  `raw_request`/`raw_response`; new `redact` module.
- New `diagnose/context.rs`: native vs Modelfile `num_ctx` vs live `/api/ps`
  allocation, fp16 KV-cache estimate from architecture fields, RAM/VRAM
  safety assessment, and the `OLLAMA_CONTEXT_ALLOCATION` info finding.
- Mock server + fixtures extended for every new category; Python demo mock
  gained matching scenarios.

Test totals for v0.1.1: **96 passing** (69 unit, 11 mock-HTTP, 9 engine/fix,
7 CLI), `cargo fmt --check` and `cargo clippy --all-targets -D warnings` clean.
Live verification against the installed qwen2.5-coder:3b produced the expected
`tool_call_in_content` diagnosis and the 4096-vs-32768 context explanation;
no models downloaded and no OpenCode/Ollama settings changed.
