# AgentFit v0.2.1 — Terminal UX & Visual Polish Report

Date: 2027-01-01 · Base: v0.2.0 (`326aee6`) · Scope: presentation, layout,
readability and test coverage only. The diagnostic engine, JSON schema, CLI
surface, exit codes and repair safety are unchanged.

## 1. What was asked and what changed

### 1.1 Terminal readability

- Primary text now uses the terminal's **default foreground**
  (`Color::Reset`) instead of a fixed grey, so it stays legible on both dark
  and light backgrounds.
- Secondary metadata uses the **`DIM` attribute** on the default foreground
  rather than dark-grey palette entries.
- Semantic colors are consistent: green = success/safe, yellow = warning,
  red = error/critical, cyan = information/brand. Colors are reserved for
  status; body text is default foreground.
- Selection is a **solid reversed + bold bar** (`REVERSED | BOLD`) with a
  `▸`/`>` marker, replacing the previous accent-bold row that could be low
  contrast. This is theme-independent because reverse swaps the terminal's
  own foreground/background.
- `NO_COLOR`, `AGENTFIT_NO_COLOR`, `TERM=dumb` and `AGENTFIT_ASCII` continue
  to remove color and switch glyphs to `[OK]/[!]/[X]/[i]` ASCII. Meaning is
  always carried by text labels, never by color alone.

### 1.2 Branding

- Every screen shares the same three-row header: spaced wordmark
  **`A G E N T F I T`**, right-aligned **`✓ LOCAL-ONLY`** badge and version,
  then the `LOCAL AI CODING ENVIRONMENT DOCTOR` tagline and a rule.
- The menu details panel opens with a short welcome line
  ("Understand your local AI setup."), a one-line product description, the
  selected item's description, last-diagnosis status and a local-only
  assurance. No oversized ASCII art was added.

### 1.3 Diagnostic report presentation

- Finding detail and the report/Markdown block model now use the required
  priority order:
  1. human-readable title,
  2. **What happened**,
  3. **Why it matters**,
  4. **Recommended action** (with a fallback when empty),
  5. severity + diagnostic ID + file location as dim secondary metadata.
- The terminal report remains a wrapped, scrollable block view with no raw
  JSON or Rust debug output; Markdown export uses the same reordered blocks.

### 1.4 Clipping and responsiveness

- Added a style-preserving `wrap_lines` helper and a single-line
  `fit_line` ellipsis helper; detail, OpenCode, tool-result, apply-result and
  export views now wrap without losing semantic color.
- Long file paths in the fix list and export dialog wrap; the export input
  scrolls horizontally and shows the full wrapped destination.
- The repair diff keeps exact alignment: metadata wraps, diff lines do not,
  and the view supports **vertical (↑↓/PgUp/PgDn) and horizontal (←→/h/l)**
  scrolling with clamped offsets.
- The model inspector is a wide master–detail layout (list + runtime pane)
  and a stacked layout under 92 columns.
- The menu uses a two-pane layout at ≥84 columns and a compact stacked
  layout below that keeps **all eight items visible down to 42×16**, with a
  short selected-item description strip.
- Dashboard finding rows wrap their titles and put the diagnostic ID on a
  dim second line; block titles were shortened because the footer already
  carries context-sensitive shortcuts, preventing border-title clipping.
- The About screen is scrollable.

### 1.5 Dashboard hierarchy

- A new assessment banner sits above the cards: one concise verdict
  (critical/high/warning/all-clear with counts), the single highest-priority
  problem title, and one explicit next action (open the finding, preview a
  fix, or read the report).
- Severity colors and glyphs are consistent between banner, cards and rows;
  the navigable findings list and all existing shortcuts are preserved.

### 1.6 Tool-test explanations

The result screen now always prints the exact machine category and safe
detail, and explains every classification the core can emit:

| Category | Meaning shown |
| --- | --- |
| `native_success` | Expected native `message.tool_calls` entry |
| `tool_call_in_content` | Call serialized as ordinary content, not the native channel |
| `model_declined` | Model answered with prose instead of calling |
| `empty_response` | Empty message, no call |
| `truncated` | Stopped at the token limit before emitting the call |
| `multiple_tool_calls` | More than the single expected call |
| `bad_arguments` | Arguments not valid JSON |
| `missing_required_arguments` | Right function, but a required argument is absent |
| `wrong_function_name` | Called a different function |
| `timeout` | Bounded request timed out (possible CPU model load) |
| `connect` | Could not reach Ollama at the configured address |
| `http_status` / `api_error` / `decode` | Server/protocol/decoding failure |

`connect`, `timeout`, `http_status`, `api_error` and `decode` additionally
show: **"This is a connectivity/server issue, not evidence of model
incompatibility."** The native-Ollama vs OpenCode end-to-end scope disclaimer
is retained verbatim in intent.

### 1.7 Toast overlap fix

Transient messages previously painted over the bottom list row without
clearing it. They now render in a dedicated one-row reversed bar reserved by
the top-level layout, so list/report content is never garbled.

## 2. Architecture preserved

- All changes are inside the `agentfit` binary crate's `src/tui/`
  presentation layer plus test fixtures. `agentfit-core` was **not modified**
  in v0.2.1.
- The TUI still calls the existing core operations
  (`run_doctor_with_progress`, the tool probe, and the backup/validate/
  rollback fix engine). No diagnostic rule, context math or repair safety was
  duplicated or weakened.
- No new third-party dependencies were added in this release. The TUI stack
  remains `ratatui 0.29` + `crossterm 0.28` (introduced in v0.2.0).

## 3. Screens and validation artifacts

Thirteen deterministic captures are in `docs/screenshots/` (see its
`README.md` for the index and regeneration command):

1. main menu (132×44), 2. dashboard, 3. finding detail, 4. model inspector,
5. tool-test success, 6. tool-test content-JSON failure, 7. report viewer,
8. fix diff preview, 9. narrow menu 42×16, 10. narrow dashboard 44×22,
11. narrow finding 44×24, 12. narrow report 48×26, 13. ASCII fallback.

They are produced by the ignored `generate_screenshots` test from committed
fixtures (`testdata/sample-report.json`, `tool-success.json`,
`tool-content-call.json`, `tool-timeout.json`) using the real renderer and
`TestBackend` — no real Ollama or operator config.

## 4. Actual test results

Commands run on Linux x86_64:

```text
cargo fmt --all -- --check                                   PASS
cargo clippy --workspace --all-targets -- -D warnings       PASS (no warnings)
cargo test --workspace
  tui unit ................... 21 passed (1 ignored screenshot generator)
  CLI integration ............  8 passed
  agentfit-core unit ......... 86 passed
  doctor/fix integration ..... 10 passed
  mock Ollama integration .... 11 passed
  TOTAL ...................... 136 passed, 0 failed
```

New/updated TUI coverage: horizontal diff-scroll key clamping, tool-result
success/content/timeout rendering, and the finding-detail
title→what→why→action→metadata ordering assertion.

**Real PTY smoke (release binary, tmux 132×44, live local Ollama):**
menu → Enter diagnosis → live dashboard (6 real findings, correct top issue)
→ Enter finding (wrapped what/why/action + real location) → Esc → `r` report
→ Esc Esc → `q`; the process printed `EXIT_CODE=0`, no panic text appeared,
and the terminal/alternate screen were restored. Four sanitized live captures
(menu/dashboard/finding/report) are committed under `docs/screenshots/live/`
with the home path replaced by `/home/developer`; the full unsanitized
captures stayed in `/tmp`. The canonical numbered set uses only fixtures and
random temp paths.

## 5. Cross-platform notes

- Only cross-platform APIs are used (`crossterm`, `ratatui`, `std`).
- Terminal restore still runs on normal exit, returned error and panic;
  Ctrl+C is handled globally.
- Color/glyph degradation is environment-driven and text labels carry meaning.
- Verified on Linux x86_64 only. Windows/macOS compile paths use the same
  APIs but were not executed here.

## 6. Remaining limitations

- Diff view scrolls horizontally by line offset; there is no synchronized
  side-by-side diff or word-wrap toggle for diff lines (wrapping would break
  exact alignment, so it is intentionally not done).
- The Markdown export uses a text path prompt with horizontal scrolling, not
  a native file picker.
- The TUI uses default/environment config discovery; custom `--config`,
  `--ollama-url` and `--json` remain CLI-only.
- Very short terminals (< ~12 rows) still compress the menu description
  strip; all eight menu entries remain reachable by scrolling the list.
- Context-memory advice remains heuristic (see `LIMITATIONS.md`).
- Screenshot `.txt` dumps do not encode color or reverse-video attributes;
  those were validated by code inspection and the live PTY run rather than
  the text captures.

## 7. Exact commands

```bash
cd ~/Desktop/agentfit

cargo run --release                 # interactive TUI on a real terminal
agentfit                            # installed binary, same behavior

agentfit doctor [--json]            # unchanged CLI
agentfit test MODEL
agentfit fix --dry-run | --apply

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Regenerate the committed deterministic screenshots:
cd crates/agentfit
AGENTFIT_WRITE_SCREENSHOTS=1 \
  cargo test --bin agentfit generate_screenshots -- --ignored --nocapture
```

Non-TTY bare `agentfit` still prints help and exits `0`. The CLI exit-code
contract is unchanged and matches the README table: `0` no high/critical
findings / probe passed / fix OK, `1` fatal usage/runtime error or failed
apply, `2` doctor found high/critical findings or the tool probe failed
(verified: the offline high-finding JSON run exits `2`, and bare non-TTY
invocation exits `0`).
