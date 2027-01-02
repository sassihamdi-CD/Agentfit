# AgentFit

<p align="center">
  <img src="docs/assets/agentfit-banner.jpg"
       alt="AgentFit — Local AI Coding Environment Doctor"
       width="100%">
</p>

<p align="center">
  <strong>Diagnose · Test · Inspect · Repair</strong>
  <br>
  Make your local AI coding environment reliable.
</p>

<p align="center">
  <a href="https://github.com/sassihamdi-CD/Agentfit/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/sassihamdi-CD/Agentfit/ci.yml?branch=master&style=flat-square&label=CI" alt="CI status">
  </a>
  <img src="https://img.shields.io/badge/Rust-1.85%2B-orange?style=flat-square" alt="Rust 1.85+">
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-blue?style=flat-square" alt="Linux, macOS and Windows">
  <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-lightgrey?style=flat-square" alt="MIT or Apache 2.0 license">
</p>

AgentFit is a **local AI coding environment doctor for Ollama and OpenCode**.

It detects configuration mismatches that can make local coding agents unreliable: incorrect context limits, unavailable models, runtime allocation differences and incompatible model settings.

It helps you understand what's wrong, test native model tool-calling, inspect the local runtime and review safe configuration repairs.

**Local-first by design.** No telemetry, no external LLM APIs, no configuration uploads and no automatic modifications.

## What AgentFit does

| Capability | What it does |
| --- | --- |
| **Diagnose** | Compare model context, Ollama runtime allocation and OpenCode configuration. Identify inconsistencies and missing settings. |
| **Test** | Probe whether an Ollama model produces a valid native tool call. |
| **Inspect** | Explore locally available models, model metadata and runtime context information. |
| **Repair** | Preview exact OpenCode configuration changes before applying them with confirmation, backup and validation. |

## See it in action

The following previews are rendered from the canonical Ratatui TestBackend captures using committed fixtures. They demonstrate the interface and example diagnostic states; they are not recordings of a live user environment.

<p align="center">
  <img src="docs/assets/tui-dashboard.png"
       alt="AgentFit diagnostic dashboard showing findings and severity summaries"
       width="100%">
</p>

<details>
  <summary><strong>Explore the model inspector, tool-call test and repair preview</strong></summary>

  **Model and runtime inspector**

  <img src="docs/assets/tui-models.png"
       alt="AgentFit model inspector showing native and running context"
       width="100%">

  **Native tool-call validation**

  <img src="docs/assets/tui-tool-test.png"
       alt="AgentFit native tool-call validation result"
       width="100%">

  **Safe repair preview**

  <img src="docs/assets/tui-fix-preview.png"
       alt="AgentFit exact configuration repair diff before applying changes"
       width="100%">

</details>

## Why context numbers disagree

Local AI environments can expose three different context values. Treating them as interchangeable can cause truncation, failed requests or unexpected model behavior.

| Number | Source | Meaning |
| --- | --- | --- |
| **Native context** | Ollama `/api/show` → `model_info.<arch>.context_length` | The model architecture's trained maximum. A hard ceiling. |
| **Allocated / running context** | Ollama `/api/ps` → `context_length`, when exposed, or Modelfile `num_ctx` | What Ollama actually allocates for the loaded model. |
| **OpenCode limit** | `limit.context`, `limit.input` and `limit.output` in `opencode.json(c)` | What OpenCode assumes the model can accept and generate. |

AgentFit does not treat the native context window as the running allocation. When the installed Ollama version does not expose the running value, AgentFit reports **unknown** rather than guessing.

## Installation

### Linux / macOS (recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.sh | bash
```

Installs to `~/.local/bin` (no `sudo`), verifies the release checksum, and
supports `AGENTFIT_VERSION` / `AGENTFIT_INSTALL_DIR`.

### Windows (PowerShell)

```powershell
powershell -ExecutionPolicy Bypass -c "iwr https://raw.githubusercontent.com/sassihamdi-CD/Agentfit/master/scripts/install.ps1 -useb | iex"
```

### Prebuilt binaries

Download a checksum-verified archive from the
[Releases page](https://github.com/sassihamdi-CD/Agentfit/releases) for Linux
x86_64/ARM64, Windows x86_64, macOS Apple Silicon or Intel. See
[`docs/INSTALL.md`](docs/INSTALL.md) for manual verification, uninstall and
update steps, and the current platform-verification matrix.

### From source

Requirements: Rust stable ≥ 1.85 (edition 2024).

```bash
git clone https://github.com/sassihamdi-CD/Agentfit.git
cd agentfit
cargo install --path crates/agentfit --locked
# or: cargo build --release && install -m 0755 target/release/agentfit ~/.local/bin/
```

### Verify

```bash
agentfit --version
agentfit            # interactive TUI on a real terminal
agentfit doctor     # scriptable text diagnosis
```

AgentFit works best with a running Ollama (`ollama serve`) and an OpenCode
configuration under `~/.config/opencode/opencode.json(c)`, but it also runs
with Ollama or OpenCode absent — those integrations are reported as missing
rather than assumed.

---

## Quick start

```bash
# 1. Full diagnosis of the current machine/config
agentfit doctor

# 2. Machine-readable report for scripts/CI
agentfit doctor --json | jq '.summary, [.findings[].id]'

# 3. Verify a model can actually emit a valid tool call
agentfit test qwen2.5-coder:7b-instruct

# 4. Review proposed repairs without writing anything
agentfit fix --dry-run

# 5. Apply after reviewing: prints the plan, asks for "yes",
#    creates a timestamped backup, validates the result
agentfit fix --apply
```

Point AgentFit at a non-default Ollama or config:

```bash
agentfit doctor --ollama-url http://127.0.0.1:11434
agentfit doctor --config ./opencode.jsonc
# Environment fallbacks: AGENTFIT_OLLAMA_URL, OLLAMA_HOST,
# AGENTFIT_CONFIG, OPENCODE_CONFIG, OPENCODE_CONFIG_DIR
```

---

## Interactive terminal app

Running `agentfit` with no subcommand on a real terminal launches the
Ratatui interface. On first launch it shows a branded welcome and starts a
**read-only** environment check automatically, then opens the dashboard — no
commands to memorize and nothing is changed:

```text
 A G E N T F I T                              ✓ LOCAL-ONLY   v0.3.1
  LOCAL AI CODING ENVIRONMENT DOCTOR
┌ Menu ──────────────────────────────┐ ┌ Details ───────────────────────────┐
│▸ Run full diagnosis                │ │ Understand your local AI setup.     │
│  Test model tool-calling           │ │ Detect problems · verify tool       │
│  Inspect Ollama models and runtime │ │ calling · fix configuration safely. │
│  …                                 │ │ …                                   │
└────────────────────────────────────┘ └─────────────────────────────────────┘
```

- **↑/↓ or j/k** move, **Enter** selects, **Esc** goes back, **q** backs out /
  quits, **Ctrl+C** always restores the terminal and exits. Selected rows use
  a solid reversed bar, so the cursor is unmistakable on any color theme.
- The header carries the spaced **AGENTFIT** wordmark, the product tagline and
  a **local-only** privacy badge on every screen; the footer shows only the
  shortcuts relevant to the current screen.
- The diagnosis screen shows the nine real engine stages with a spinner and
  detail line (no fake percentages). Work runs on background worker threads,
  so keyboard input stays responsive.
- The dashboard leads with a one-line overall verdict, the single top problem
  and the next action, then critical/high/warning/fixable cards and a
  navigable findings list. Each finding is ordered **title → what happened →
  why it matters → recommended action**, with severity and diagnostic ID
  shown as secondary metadata.
- **Review report** is a scrollable, human-readable report (no raw JSON);
  press **e** to export a Markdown report to a path you confirm.
- **Models** is a master–detail inspector (name/size/native ctx/running ctx
  plus a runtime detail pane); **Enter/t** runs the native tool-call probe
  and explains every outcome — native success, call encoded in ordinary
  content, decline, empty, truncation, malformed arguments, wrong name,
  timeout, connection and HTTP/server errors — with the exact category and
  safe error detail. Connectivity/server failures are labelled as
  infrastructure issues, not model incompatibility.
- **Fixes** lists recommendations with wrapped file paths, previews the exact
  diff with **↑/↓ vertical and ←/→ horizontal scrolling**, then requires
  **y** confirmation before the existing backup → validate → rollback engine
  applies anything.
- Long text and paths wrap; narrow terminals reflow to stacked layouts (the
  menu keeps all eight items visible down to 42 columns). Transient messages
  appear in a dedicated toast bar instead of overlaying lists.

The UI is presentation/orchestration only — it calls the same
`agentfit-core` functions as the CLI and contains no duplicate diagnostic
logic. Fifteen deterministic screen captures (welcome, wide, narrow,
success/failure, overwrite prompt and ASCII fallback) plus sanitized real-PTY
captures are in [`docs/screenshots/`](docs/screenshots/).

## Documentation

- [`ARCHITECTURE.md`](ARCHITECTURE.md) — crate/module map, data flow and safety invariants.
- [`docs/INSTALL.md`](docs/INSTALL.md) — installers, binaries, checksum verification, update/uninstall.
- [`docs/JSON_SCHEMA.md`](docs/JSON_SCHEMA.md) — stable `doctor --json` schema.
- [`docs/SECURITY.md`](docs/SECURITY.md) — threat model, redaction limits, repair safety.
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — development, tests and PR process.
- [`docs/AUDIT-v0.3.0.md`](docs/AUDIT-v0.3.0.md) — the v0.3.1 repository audit.
- [`docs/RELEASE-READINESS-v0.3.0.md`](docs/RELEASE-READINESS-v0.3.0.md) — verification results and release steps.
- [`docs/RELEASE-HARDENING-v0.3.1.md`](docs/RELEASE-HARDENING-v0.3.1.md) — follow-up Linux compatibility and installer hardening notes.
- [`CHANGELOG.md`](CHANGELOG.md) — release history.

**No-color / minimal terminals:** set `NO_COLOR` (or `AGENTFIT_NO_COLOR`) to
remove color and `AGENTFIT_ASCII=1` for ASCII-only glyphs. Primary text uses
the terminal's default foreground and secondary text uses dim, so it stays
readable on both dark and light backgrounds; the interface adapts to narrow
widths and terminal resize.

**Non-interactive safety:** if stdin or stdout is piped (CI, scripts), bare
`agentfit` prints standard help and exits `0` instead of entering raw mode or
the alternate screen. All subcommands remain fully scriptable.

---

## Commands

### `agentfit doctor`

Runs all five diagnostic phases:

1. **Environment** — OS, architecture, logical/physical cores, total/available memory (`sysinfo`).
2. **Ollama** — version (`/api/version`), installed models (`/api/tags`), running models (`/api/ps`), per-model metadata (`/api/show`).
3. **OpenCode** — installation/version, config discovery and precedence, JSONC parsing, effective provider/model/limit/compaction config.
4. **Analysis** — context mismatches, missing input/output limits, wrong model identifiers, unavailable models, provider problems, compaction consistency, memory hints.
5. **Report** — text or stable JSON with severity, evidence and precise remediation.

Add `--test-tools` to also run the synthetic tool probe against the default
Ollama-routed model, or `--test-model <model>` to choose one.

### `agentfit test <model>`

Sends a tiny, **harmless, synthetic** function definition (`agentfit_ping`) to
Ollama's native `POST /api/chat` and verifies:

- a tool call was produced,
- the function name is exactly `agentfit_ping`,
- the arguments are valid JSON,
- the required `message` argument exists.

It never executes the function or any system command. It tests **direct Ollama
capability only** — not the OpenCode provider adapter or end-to-end agent
runtime compatibility. This boundary is printed in every test report.

Probe generation is configurable:

```bash
agentfit test qwen3:4b --max-tokens 1024 --think off
```

| Option | Default | Effect |
| --- | --- | --- |
| `--max-tokens N` | `1024` | Sets Ollama `options.num_predict`; must be a positive integer |
| `--think off\|on\|auto` | `off` | `off` sends `"think": false`, `on` sends `"think": true`, `auto` omits the field |

The probe always uses `temperature: 0` and `stream: false`, and the synthetic
tool definition/required argument are unchanged.

Results are reported as three states:

- **PASS** — exactly one valid native `message.tool_calls` entry with the
  expected name, valid JSON arguments and all required arguments.
- **FAIL** — a definitive problem (content-encoded call, decline, empty
  response, malformed arguments, wrong name, multiple calls, transport error).
- **INCONCLUSIVE** — the response was cut off by the token limit
  (`done_reason = "length"`) before a complete valid native call was produced.
  This is **not** evidence that the model lacks tool-calling support; re-run
  with a larger `--max-tokens` (and `--think off` for thinking-capable models).
  The stable `error_kind` remains `"truncated"` for tooling compatibility.

`--verbose` adds the redacted exact request and raw model response. Failures
are classified by cause: transport/HTTP/timeout, malformed arguments, wrong
function name, `model_declined` (prose answer), `empty_response`, `truncated`,
or **`tool_call_in_content`** — the model understood the tool but serialized
the call into `message.content` instead of the native `tool_calls` channel (a
template-adherence problem seen on small tags such as qwen2.5-coder:3b).
Ordinary prose, JSON embedded in `message.content`, or XML-looking tool calls
never count as a native success. Metadata `tools` support alone is never
treated as proof of reliable agentic tool calling. See
[`docs/INVESTIGATION-v0.1.1.md`](docs/INVESTIGATION-v0.1.1.md).

`doctor` also explains each model's context allocation: native window vs
Modelfile `num_ctx` vs the live `/api/ps` allocation, an fp16 KV-cache memory
estimate, and whether raising the context looks probably-safe, uncertain or
memory-constrained. AgentFit never changes `num_ctx` or Ollama settings.

### `agentfit fix`

- `--dry-run` (also the default when no mode flag is given): computes the exact
  leaf edits and a unified diff, writes nothing.
- `--apply`: shows the same plan, asks for explicit `yes` confirmation
  (or use `--yes` in scripts), then:
  1. re-reads the file and aborts if it changed since planning,
  2. writes a timestamped backup (`opencode.json.bak-agentfit-YYYYMMDD-HHMMSS`),
  3. writes atomically via a sibling temp file + rename, preserving permissions,
  4. re-parses JSONC and verifies every target value,
  5. automatically restores the backup if validation fails,
  6. prints the exact rollback command.

AgentFit only edits OpenCode config files. It **never** modifies Ollama
service settings; Ollama-side changes (e.g. raising `num_ctx`) are printed as
instructions.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | No high/critical findings (doctor), probe **PASS** (test), fix completed/dry-run OK |
| `1` | Fatal usage/runtime error or failed fix application |
| `2` | Doctor found high/critical findings, or the tool probe **FAIL**ed |
| `3` | Tool probe was **INCONCLUSIVE** (generation truncated before a complete valid call) |

---

## Configuration discovery & precedence

For normal discovery AgentFit uses the same order as the
[official OpenCode docs](https://opencode.ai/docs/config/#locations)
(low → high). The numeric ranks below are AgentFit's internal merge positions
(the actual implementation assigns monotonic positions in this exact order):

1. **Global** user config — `~/.config/opencode/opencode.json(c)`
   (honors `XDG_CONFIG_HOME` / `OPENCODE_CONFIG_DIR`).
2. **`OPENCODE_CONFIG` file** — OpenCode's own env var, loaded as an extra
   layer **between global and project** (verified against OpenCode v2.6.7
   `opencode debug config` source order). Its precedence is **not documented
   by OpenCode**, so AgentFit labels this a best-effort rank and reports a
   limitation when it is present.
3. **Direct project** configs `opencode.json(c)`, merged from the **farthest
   ancestor to the current directory** (closest wins).
4. **`.opencode/` project** configs `.opencode/opencode.json(c)`, in the same
   farthest→closest order. **Every `.opencode` file overrides every direct
   file**, matching the documented two-pass merge.
5. **System managed** config — `/etc/opencode/opencode.json(c)` on Linux
   (platform equivalents on macOS/Windows); highest of the discovered layers.

Two AgentFit-specific overrides are **not** part of OpenCode's own precedence:

- `--config <file>` and `AGENTFIT_CONFIG=<file>` run **explicit-only**: that one
  file is analyzed and all discovery (including `OPENCODE_CONFIG`) is bypassed.
- `OPENCODE_CONFIG` itself is layered as described above; it does **not**
  short-circuit discovery.

Both `opencode.json` and `opencode.jsonc` are read. When both exist in the same
directory OpenCode's docs do not state which wins; AgentFit merges both with
`opencode.jsonc` ordered after `opencode.json` (so the JSONC value wins) and
emits a limitation. JSONC comments and trailing commas are supported while
preserving line/column error positions. Deep merge matches OpenCode's
"non-conflicting settings are preserved" behavior. Managed MDM sources (macOS
preferences plist, Windows policy registry) are not read by AgentFit.

AgentFit understands both config generations seen in the wild:

- **Legacy:** top-level `provider`, `npm`, `options.baseURL`, model `tool_call`/de-facto `tools`.
- **Current:** top-level `providers`, `package`, `settings.baseURL`, model `capabilities.tools`, and `limit.{context,input,output}`.

When the effective configuration cannot be determined confidently (parse
errors, mixed generations, ambiguous `.json` + `.jsonc`, unresolved variable
substitution), AgentFit reports the limitation and lowers confidence rather
than inventing a value.

---

## JSON output

`agentfit doctor --json` emits the stable schema `schema_version: "1.0.0"`.
See **[`docs/JSON_SCHEMA.md`](docs/JSON_SCHEMA.md)** for the documented
structure and stability policy. Example:
[`docs/examples/doctor-mismatch.json`](docs/examples/doctor-mismatch.json).

---

## Example reports

Generated from the committed fixtures against the included mock Ollama server
(no real models required):

- [`docs/examples/doctor-mismatch.txt`](docs/examples/doctor-mismatch.txt) — multiple context/identity/config problems
- [`docs/examples/doctor-mismatch.json`](docs/examples/doctor-mismatch.json) — same report as JSON
- [`docs/examples/doctor-healthy.txt`](docs/examples/doctor-healthy.txt) — aligned configuration
- [`docs/examples/doctor-v2.txt`](docs/examples/doctor-v2.txt) — current `providers` schema
- [`docs/examples/doctor-ollama-down.txt`](docs/examples/doctor-ollama-down.txt) — server unreachable (no false "model missing")
- [`docs/examples/test-tool.txt`](docs/examples/test-tool.txt) / [`.json`](docs/examples/test-tool.json) — tool probe
- [`docs/examples/fix-dry-run.txt`](docs/examples/fix-dry-run.txt) — exact diff preview
- [`docs/examples/fix-apply.txt`](docs/examples/fix-apply.txt) — backup + apply + rollback instructions

Try them live:

```bash
python3 scripts/mock_ollama.py --port 11500 &
agentfit doctor --config fixtures/opencode/legacy-mismatch.jsonc \
  --ollama-url http://127.0.0.1:11500
```

---

## Privacy & security

- 100% local diagnostics. The only network calls are to the Ollama endpoint you configure (default `http://127.0.0.1:11434`).
- No telemetry, no analytics, no external LLM/API calls.
- Raw configuration files are **never** serialized into reports; only the specific non-secret fields AgentFit needs are emitted. `apiKey` values are not read into the report model.
- The tool probe executes nothing on your machine.
- Fixes require an explicit apply + confirmation, keep backups, and validate the result.

See [`docs/SECURITY.md`](docs/SECURITY.md) for the full threat model and
secret-handling details.

---

## Known limitations

See [`docs/LIMITATIONS.md`](docs/LIMITATIONS.md). Highlights:

- AgentFit diagnoses OpenCode **configuration**, not OpenCode runtime logs or provider adapter bugs.
- Actual running context depends on Ollama exposing `context_length` in `/api/ps`; otherwise only Modelfile `num_ctx` evidence is available.
- Cloud providers (Anthropic/OpenAI/…) are parsed but not remotely verified.
- Auto-fixes are intentionally limited to numeric `limit.*` fields on existing model entries; model renames and provider-block creation remain manual.

---

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The workspace has two crates:

- `crates/agentfit-core` — all logic (detection, Ollama client, config parsing, rules, fixes, rendering).
- `crates/agentfit` — the thin Clap CLI.

Tests include 50+ unit tests (JSONC, merging, context extraction, identity
matching, the comment-preserving editor, diffing, tool-call validation),
mock-HTTP tests against a localhost Ollama fixture server, end-to-end engine
tests, and CLI subprocess tests. No test downloads a model.

The development log with the full feature/test status is in
[`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md).

## License

AgentFit is dual-licensed under either:

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT license ([`LICENSE-MIT`](LICENSE-MIT))

You may choose either license at your option.
