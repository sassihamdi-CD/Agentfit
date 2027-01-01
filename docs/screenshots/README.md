# AgentFit terminal screenshots

These are deterministic captures of the **real Ratatui renderer** drawn into
Ratatui's `TestBackend` with the committed JSON fixtures — no live Ollama
server, TTY or real configuration is required. They are exact 132×44 (or noted
narrow) pane buffers with trailing spaces trimmed.

A separate real-terminal smoke (release binary under `tmux`, live local
Ollama) is run for each release; sanitized captures live in `live/`.

| File | Size | Screen |
| --- | --- | --- |
| `00-welcome.txt` | 132×44 | First-launch branded welcome (auto read-only check) |
| `01-menu.txt` | 132×44 | Main menu with details panel and local-only badge |
| `02-dashboard.txt` | 132×44 | Verdict banner, integrations strip, cards, findings |
| `03-finding-detail.txt` | 132×44 | Title → what → why → action → severity/ID metadata |
| `04-models.txt` | 132×44 | Master–detail Ollama model/runtime inspector |
| `05-tool-test-success.txt` | 132×44 | Native tool-call **PASS** with evidence fields |
| `06-tool-test-failure.txt` | 132×44 | `tool_call_in_content` failure with category + detail |
| `07-report.txt` | 132×44 | Scrollable plain-language diagnostic report |
| `08-fix-preview.txt` | 132×44 | Wrapped metadata + exact diff (nothing applied) |
| `08b-export-confirm.txt` | 132×44 | Overwrite confirmation for an existing export path |
| `09-narrow-menu.txt` | 42×16 | Narrow menu: all 8 items + compact description |
| `10-narrow-dashboard.txt` | 44×22 | Narrow dashboard: banner/cards/list reflow |
| `11-narrow-finding.txt` | 44×24 | Narrow finding detail with wrapping |
| `12-narrow-report.txt` | 48×26 | Narrow report viewer |
| `13-ascii-fallback.txt` | 100×24 | Forced ASCII / no-color glyph set |

The `live/` subdirectory contains four sanitized captures from the **release
binary in a real `tmux` PTY against live local Ollama** (first-launch
auto-discovery, dashboard, finding, report). They are supplementary evidence;
the numbered set above is the reproducible canonical set.

The repair preview is captured without confirming (`a` is never pressed), so
no configuration is modified.

## Regenerate

The captures are produced by an ignored test that writes the files directly:

```bash
cd crates/agentfit
AGENTFIT_WRITE_SCREENSHOTS=1 \
  cargo test --bin agentfit generate_screenshots -- --ignored --nocapture
```

The generator forces the default Unicode theme for the canonical captures
even when the developer shell exports `NO_COLOR`/`TERM=dumb`; the ASCII
fallback screen (`13`) is forced separately. On-screen colors and the
reversed selection bar are style attributes and do not appear in these
plain-text buffer dumps.

To run the interactive app yourself:

```bash
cargo run --release
```
