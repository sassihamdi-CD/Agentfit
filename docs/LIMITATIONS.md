# Known limitations (v0.1)

AgentFit deliberately stays small. These are the current boundaries — reported
here rather than hidden.

## Context detection

- **Native vs allocated vs configured** are distinct. Native context comes
  from `/api/show` `model_info.*.context_length`; the actual runtime
  allocation comes from `/api/ps` `context_length` **only on Ollama versions
  that expose it**. On older versions AgentFit falls back to the Modelfile
  `num_ctx` and labels the source accordingly; it never guesses the running
  value.
- Per-request `options.num_ctx` overrides are not visible after the fact. If
  OpenCode or another client loads a model with a one-off `num_ctx`, `/api/ps`
  is the best available evidence.
- AgentFit does not inspect GPU VRAM. The memory rule compares model file size
  to total system RAM only and is explicitly a coarse hint, not a feasibility
  verdict.

## OpenCode configuration

- Precedence implements the documented file order, verified against the live
  OpenCode v2.6.7 `opencode debug config` source list:
  **global → `OPENCODE_CONFIG` file → direct project configs (farthest→closest)
  → `.opencode` configs (farthest→closest) → system**. Every `.opencode` file
  outranks every direct file, and system managed config outranks project
  files. Managed MDM sources (macOS preferences plist, Windows registry policy)
  are **not** read.
- The `OPENCODE_CONFIG` rank is **not stated in the official docs**; AgentFit
  places it between global and project based on the v2.6.7 debug source order
  and reports a limitation when it is present. AgentFit's own `--config` /
  `AGENTFIT_CONFIG` is an explicit-only bypass and is **not** an OpenCode layer.
- When both `opencode.json` and `opencode.jsonc` exist in one directory,
  OpenCode does not document the winner; AgentFit merges both with `.jsonc`
  ordered after `.json` (JSONC wins) and emits a limitation.
- Variable substitution is handled for `{env:VAR}` inside `baseURL`.
  `{file:...}` substitutions and `OPENCODE_CONFIG_CONTENT` are not resolved;
  unresolved references are reported as a limitation.
- AgentFit parses JSONC (comments + trailing commas) with its own
  position-preserving stripper. It does not execute OpenCode's config loader,
  so exotic runtime behavior (plugins that mutate config, remote config) is
  out of scope.
- The schema knowledge is based on the OpenCode configuration schema and
  `opencode debug config` output from **OpenCode v2.6.x (December 2026)**.
  OpenCode evolves; unknown-key warnings are heuristic and may need updating
  for newer schema generations.
- The de-facto model `tools: true` key is flagged because the current schema
  lists `tool_call` (legacy) / `capabilities.tools` (current) and the installed
  OpenCode was observed dropping `tools`. Older OpenCode versions may have
  accepted it.

## Tool-calling test

- `agentfit test` exercises **Ollama's native `/api/chat` API only**. It does
  not start OpenCode, does not use the OpenAI-compatible `/v1/chat/completions`
  adapter, and does not validate OpenCode's prompt templating or agent loop.
  - Passing means the Ollama model/tag emits a well-formed **native** tool call.
  - Failing does not prove OpenCode itself is broken; it localizes the problem
    to the model/template/Ollama layer.
- Tool capability metadata (`/api/show` `capabilities`) is server-reported and
  can lag template reality; the live probe is the stronger signal. **A `tools`
  capability does not guarantee reliable agentic tool calling.** On
  qwen2.5-coder:3b (Ollama 0.40.26) the model emits the call as bare JSON in
  `message.content` instead of the `<tool_call>` wrapper / native
  `tool_calls`; AgentFit reports this as `tool_call_in_content`. See
  [`INVESTIGATION-v0.1.1.md`](INVESTIGATION-v0.1.1.md).
- The probe uses a fixed harmless function and a short prompt; it does not
  measure reliability across many turns.
- `--verbose` includes redacted raw request/response bodies. Redaction is
  **best-effort, not a complete secret scanner**; model output or echoed
  configuration could still contain sensitive text, so inspect verbose output
  before sharing it. The probe request itself contains no credentials.
- The synthetic probe accepts **exactly one** native `tool_calls` entry. Zero
  calls (including content-encoded calls) and two-or-more calls are both
  failures; multiple calls are reported as `multiple_tool_calls` even if one
  call is valid.

## Context allocation estimates

- KV-cache memory is an **fp16 upper-bound estimate** derived from
  `model_info` layer/head dimensions; real usage may be lower with KV
  quantization and varies by runtime.
- Free **VRAM** is not exposed by `/api/ps`; GPU-offloaded models therefore get
  an `uncertain` increase assessment even when system RAM is plentiful.
- AgentFit never changes `num_ctx`, Ollama environment variables or OpenCode
  config; increase instructions are manual.

## Repairs (`fix`)

- Auto-fixes are limited to numeric `limit.context`, `limit.input` and
  `limit.output` leaves on model entries that already exist in a config file.
- AgentFit will **not** automatically:
  - rename a wrong model tag/id (suggestions are printed instead),
  - create missing provider blocks or model entries,
  - change `compaction` values,
  - edit Ollama/Modelfile/service settings,
  - edit files that fail JSONC parsing.
- The comment-preserving editor handles the exact object-key paths AgentFit
  generates and preserves unrelated bytes/comments. It is not a general-purpose
  JSONC formatter; indentation of inserted blocks follows the file's detected
  unit (spaces/tabs).
- Fixes are derived from observed evidence. When only the native window is
  known (no running/Modelfile value), the proposed context carries an explicit
  caveat that Ollama's `num_ctx` must also be raised.
- **Atomic replacement:** the temp file is created in the target's own
  directory (same volume) and renamed over the original. This is atomic on
  Unix (`rename(2)`) and uses replace-existing move semantics on Windows
  (`MoveFileExW`). Cross-filesystem replacement is avoided by construction.
- **Symlinks:** if the config path is a symlink (common with dotfiles repos),
  AgentFit resolves it and writes/backs up the **real target**; the symlink
  itself is never replaced. The backup is created next to the real target and
  the printed rollback restores that target.
- Durability (`fsync` of the temp file and parent directory) is best-effort;
  the atomicity guarantee comes from same-directory rename.

## Providers & platforms

- Cloud providers (OpenAI, Anthropic, etc.) are parsed and displayed but their
  endpoints are never contacted; their limits come only from local config.
- Cross-platform code paths exist for Windows/macOS (config/system directories,
  executable names), but v0.1 was built and validated on **Linux x86_64**.
- AgentFit does not read OpenCode session databases, logs, MCP state or
  `AGENTS.md` instructions.

## What AgentFit will never do

- Fabricate hardware or model capabilities.
- Recommend a different model without evidence from the local inventory.
- Upload configuration, prompts or telemetry.
- Execute model-returned tool calls or system commands.
