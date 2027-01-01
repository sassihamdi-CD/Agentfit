# AgentFit architecture

AgentFit is a local diagnostic tool for an Ollama + OpenCode coding setup. It is
delivered as one Rust binary with an optional terminal UI, but all diagnostic
logic lives in a separate library crate so the CLI, the TUI and tests share one
implementation.

```text
agentfit/
├─ Cargo.toml                 # virtual workspace, shared version + deps
├─ crates/
│  ├─ agentfit-core/          # all diagnostic + repair logic (no TUI)
│  │  └─ src/
│  │     ├─ engine.rs         # orchestrates a diagnosis; public run_doctor*
│  │     ├─ progress.rs       # Stage enum + Progress sink (UI progress events)
│  │     ├─ model.rs          # DoctorReport / Finding / Severity / schema
│  │     ├─ redact.rs         # best-effort secret redaction for verbose dumps
│  │     ├─ fsutil.rs         # bounded file reads
│  │     ├─ env_detect.rs     # OS / hardware / memory facts
│  │     ├─ identity.rs       # stable finding IDs / rule metadata
│  │     ├─ ollama/           # HTTP client, /api types, inventory + tool probe
│  │     ├─ opencode/         # path discovery, JSONC parser, config merge
│  │     ├─ diagnose/         # individual rules (context, provider, toolcall…)
│  │     ├─ fix/              # plan, comment-preserving editor, diff, apply
│  │     └─ report/           # stable JSON + plain-text report renderers
│  └─ agentfit/               # the `agentfit` binary
│     ├─ src/main.rs          # clap CLI, exit codes, non-TTY help fallback
│     └─ src/tui/             # Ratatui app (presentation + orchestration only)
│        ├─ mod.rs            # terminal lifecycle, panic hook, action execution
│        ├─ app.rs            # App state, Screen enum, pure key state machine
│        ├─ worker.rs         # background std-thread workers + mpsc messages
│        ├─ render.rs         # menu, welcome, dashboard, finding, report, modals
│        ├─ render_flows.rs    # models, tool test, opencode, fixes, diff, result
│        ├─ report.rs         # plain-language block model + Markdown export
│        ├─ widgets.rs        # header/footer, wrapping, scroll view, modals
│        ├─ theme.rs          # palette + Unicode/ASCII symbol sets
│        └─ tests.rs          # deterministic TestBackend state/render tests
├─ fixtures/                  # committed Ollama/OpenCode fixtures for tests
├─ docs/                      # user docs, reports, screenshots, JSON schema
└─ scripts/                   # installers + release packaging
```

## Crate responsibilities

### `agentfit-core`

The only place that knows *how to diagnose or repair*. It:

- discovers OpenCode configuration layers and merges them deterministically;
- talks to Ollama's local HTTP API with bounded timeouts;
- compares a model's native context window, the Modelfile `num_ctx`, the live
  `/api/ps` allocation and OpenCode's configured limits;
- runs a harmless synthetic tool-call probe and classifies the result;
- produces a stable, versioned JSON report (`schema_version = "1.0.0"`);
- builds safe numeric repair plans and applies them with backup, atomic
  replace, post-write validation and rollback.

It has **no terminal dependency** and performs **no telemetry or external
network access**. The only subprocess it starts is `<opencode> --version`,
using a resolved executable path (never a shell).

### `agentfit` (binary)

- `main.rs` parses the CLI (`doctor`, `test`, `fix`), maps results to exit
  codes, and decides whether to launch the TUI.
- `tui/` is a thin presentation layer. It calls the same `agentfit_core`
  functions as the CLI and contains **no diagnostic rules, context math or
  repair logic**.

## Data flow

### CLI

```text
clap args ─▶ DoctorRequest::from_env + overrides
          ─▶ run_doctor(req)            (agentfit-core)
          ─▶ text or JSON renderer
          ─▶ exit code 0 / 1 / 2
```

### TUI

```text
key event ─▶ App::handle_key() ─▶ (state mutation, Action)
                                      │
                                      ▼
                         mod::execute_action()
                                      │
                    worker::spawn_* (std thread + current-thread Tokio)
                                      │  calls agentfit_core
                                      ▼
                         mpsc WorkerMsg ─▶ App::handle_worker()
                                      │
                                      ▼
                         render::draw() (Ratatui, immediate mode)
```

The key state machine in `app.rs` is pure: it performs no IO and returns an
`Action` for the event loop to execute. This is what makes navigation,
selection, scrolling and confirmation flows unit-testable with a
`TestBackend`.

## Key invariants

1. **Read-only by default.** Discovery, `doctor`, `test`, the TUI dashboard and
   report never modify configuration. Only `fix --apply` (CLI) or an explicit
   `y` confirmation in the TUI writes.
2. **Safe writes.** Every repair:
   - re-reads the file and aborts if it changed since the plan was built;
   - resolves symlinks to the real target (the link itself is never replaced);
   - writes a timestamped backup next to the target;
   - writes a same-directory temp file and atomically renames it;
   - preserves Unix permission bits;
   - re-parses and verifies every planned value after the rename;
   - restores from the backup automatically if validation fails.
3. **Bounded reads.** Configuration files larger than 16 MiB are refused
   (`fsutil::MAX_CONFIG_BYTES`) before being fully loaded.
4. **Bounded network.** Every Ollama request carries a timeout; connection and
   total-request timeouts are separate. Failures are classified
   (`connect`, `timeout`, `http_status`, `api_error`, `decode`) and reported as
   infrastructure problems rather than model incompatibility.
5. **Terminal always restored.** Raw mode and the alternate screen are torn
   down on normal exit, returned error and panic; Ctrl+C is handled globally.
6. **Non-TTY safety.** Bare `agentfit` with piped stdin/stdout prints help and
   exits `0`; it never enters raw mode.
7. **Stable report schema.** JSON output is governed by
   `docs/JSON_SCHEMA.md`; additive changes only within `1.x`.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | No high/critical findings, probe passed, or fix completed/dry-run OK |
| `1` | Fatal usage/runtime error, or failed fix application |
| `2` | Doctor found high/critical findings, or the tool probe failed |

## Testing strategy

- **Core unit tests** live next to modules (parser, editor, redaction,
  classification, apply safety).
- **Integration tests** use a mock Ollama server and committed fixtures
  (`tests/mock_ollama.rs`, `tests/doctor_and_fix.rs`, `tests/cli.rs`).
- **TUI tests** use Ratatui's `TestBackend` with deterministic JSON fixtures;
  no real Ollama or TTY is required.
- An ignored test (`generate_screenshots`) renders the committed `.txt`
  screenshots into `docs/screenshots/`.

See `CONTRIBUTING.md` for the exact commands and release process.
