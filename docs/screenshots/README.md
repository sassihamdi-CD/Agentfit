# AgentFit terminal screenshots

These are deterministic captures of the **real Ratatui renderer** drawn into
Ratatui's `TestBackend` with the committed JSON fixtures — no live Ollama
server, TTY or real configuration is required. They are exact 132×44 (or
noted narrow) pane buffers with trailing spaces trimmed.

A separate real-terminal smoke (release binary under `tmux`, live local
Ollama) was also run for v0.2.1; those captures are intentionally kept out of
the repository because they contain the operator's real config path.

| File | Size | Screen |
| --- | --- | --- |
| `01-menu.txt` | 132×44 | Main menu, welcome/details panel, local-only badge |
| `02-dashboard.txt` | 132×44 | Assessment banner, severity cards, wrapped findings |
| `03-finding-detail.txt` | 132×44 | Title → what → why → action → severity/ID metadata |
| `04-models.txt` | 132×44 | Master–detail Ollama model/runtime inspector |
| `05-tool-test-success.txt` | 132×44 | Native tool-call **PASS** with evidence fields |
| `06-tool-test-failure.txt` | 132×44 | `tool_call_in_content` failure with category + detail |
| `07-report.txt` | 132×44 | Scrollable plain-language diagnostic report |
| `08-fix-preview.txt` | 132×44 | Wrapped metadata + exact diff (nothing applied) |
| `09-narrow-menu.txt` | 42×16 | Narrow menu: all 8 items + compact description |
| `10-narrow-dashboard.txt` | 44×22 | Narrow dashboard: banner/cards/list reflow |
| `11-narrow-finding.txt` | 44×24 | Narrow finding detail with wrapping |
| `12-narrow-report.txt` | 48×26 | Narrow report viewer |
| `13-ascii-fallback.txt` | 100×24 | Forced ASCII / no-color glyph set |

The repair preview is captured without confirming (`a` is never pressed), so
no configuration is modified.

## Real-terminal subset (`live/`)

`live/` contains four captures from the **release binary running in a real
`tmux` PTY against the developer's live local Ollama** (not TestBackend):
menu, live dashboard (6 real findings), a real finding detail, and the report.
The operator's home path was replaced with `/home/developer`; no API keys are
present (the core redacts them and the files were scanned). These are
evidence that the raw-mode event loop, worker thread and terminal restore
work end to end. The numbered TestBackend set above is the canonical,
reproducible coverage of every state (including tool-test failure and narrow
widths).

## Regenerate

The captures are produced by an ignored test that writes the files directly:

```bash
cd crates/agentfit
AGENTFIT_WRITE_SCREENSHOTS=1 \
  cargo test --bin agentfit generate_screenshots -- --ignored --nocapture
```

The generator forces the default Unicode theme for the canonical captures
even if the developer shell exports `NO_COLOR`/`TERM=dumb`; the ASCII
fallback screen (`13`) is forced separately. The on-screen colors and the
reversed selection bar are style attributes and do not appear in these
plain-text buffer dumps.

To run the interactive app yourself:

```bash
cargo run --release
```
