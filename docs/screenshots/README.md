# AgentFit terminal screenshots

These are real captures of the interactive TUI (not mockups), taken with
`tmux capture-pane` from the release binary running against a local Ollama
server. Home-directory paths were replaced with `/home/developer` for
portability; no API keys or tokens are present.

| File | Screen |
| --- | --- |
| `01-menu.txt` | Main menu with status/details panel |
| `02-dashboard.txt` | Diagnosis summary cards + findings list |
| `03-report.txt` | Scrollable plain-English diagnostic report |
| `04-fixes.txt` | Safe repair recommendation list |
| `05-fix-preview.txt` | Exact unified-diff preview (nothing applied) |
| `06-models.txt` | Installed/running Ollama models + context |
| `07-test-result.txt` | Native tool-call probe result |

The `.txt` files are the exact 132×44 pane contents (trailing whitespace
trimmed). To reproduce interactively:

```bash
cargo build --release
./target/release/agentfit
```

The repair preview was captured without confirming (`a` then `n` / Esc), so no
configuration was modified while taking screenshots.
