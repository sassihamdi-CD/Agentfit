# Security & privacy

AgentFit is a local diagnostic tool. This document describes its data flows,
trust boundaries and safe-repair guarantees.

## Data flows

```text
┌──────────────┐   reads only    ┌─────────────────────┐
│ opencode     │ ──────────────▶ │      AgentFit        │
│ config files │                 │  (local process)     │
└──────────────┘                 │                      │
┌──────────────┐  HTTP (local)   │  - parses JSONC      │
│ Ollama API   │ ◀─────────────▶ │  - runs rules        │
│ 127.0.0.1    │  /api/* GET,    │  - renders report    │
│              │  /api/show,chat │  - plans/applies fix │
└──────────────┘                 └──────────┬───────────┘
                                            │ writes only OpenCode
                                            │ config (with backup)
                                            ▼
                                   opencode.json(c)
```

- The only network destination is the configured Ollama endpoint
  (default `http://127.0.0.1:11434`). No other hosts are contacted.
- There is **no telemetry, analytics, crash reporting, update check or LLM
  API call** in AgentFit.
- The optional tool probe sends one fixed, synthetic request to
  `/api/chat`. The offered function (`agentfit_ping`) performs no action;
  AgentFit never executes model-returned tool calls or shell commands.

## Secrets handling

OpenCode configs commonly contain provider API keys (for example
`provider.<id>.options.apiKey` or `providers.<id>.settings.apiKey`).

- AgentFit's typed config model extracts only provider id, package, base URL,
  model ids, limits, tool flags and compaction settings. **API keys are never
  read into report structures.**
- Raw file contents are retained in memory only for parsing and for producing
  repair diffs. They are not printed by `doctor`; the text/JSON reports contain
  no raw config dump.
- Repair diffs are generated only for the specific numeric leaf being changed
  and its surrounding lines. Review `agentfit fix --dry-run` before applying.
- A regression test
  (`api_keys_never_appear_in_json_report`) puts a known secret in a config and
  asserts it is absent from the serialized report.

Note: `fix` writes the **whole file** (with the surgical edit applied), so
pre-existing secrets remain in the file exactly as before. They are not
copied anywhere new, and backup files inherit the original permissions.

### Verbose output

`agentfit test --verbose` (and `doctor --verbose` with a tool probe) prints the
exact local request and raw model response after a best-effort redaction pass
covering JSON credential fields, `Authorization: Bearer`, URL userinfo, query
parameters, `KEY=value`/header assignments and `sk-*` tokens.

**Redaction is not complete or guaranteed.** It cannot understand every
credential format, and a model response may echo sensitive context. Treat
verbose output as potentially sensitive: **inspect it before sharing**, and
prefer the default non-verbose JSON/text reports for bug reports. The verbose
banner in the output repeats this warning.

## Safe configuration repair

`agentfit fix` is deliberately conservative:

1. **Dry-run by default.** Without `--apply`, nothing is written.
2. **Explicit approval.** `--apply` prints the plan and requires typing `yes`
   unless `--yes` is supplied (scripted approval).
3. **No rewrite of unparseable files.** Files that fail JSONC parsing are
   skipped and reported; AgentFit never reformats or reconstructs them.
4. **Timestamped backup.** Before writing, the file is copied to
   `<name>.bak-agentfit-YYYYMMDD-HHMMSS` (unique suffix on collision).
5. **Atomic replace.** Content is written to a sibling temp file, permissions
   are copied from the original on Unix, then the temp file is renamed over
   the target.
6. **Optimistic concurrency.** If the file changed between planning and
   applying, the apply is aborted for that file.
7. **Post-write validation.** The result is re-parsed and every target pointer
   is checked against the intended value. On failure, the backup is restored
   automatically.
8. **Symlink-safe replacement.** If the config path is a symlink, AgentFit
   resolves the canonical target and performs backup/temp/rename on the real
   file in its own directory; the symlink is never replaced by a regular file.
9. **Atomic same-directory rename.** The temp file is a unique sibling of the
   resolved target, so the rename is same-volume and atomic on Unix and
   Windows; a best-effort `fsync` precedes it.
10. **Rollback command** is printed for every successful apply:
    `cp '<backup>' '<resolved-file>'`.
11. **Scope limit.** Only numeric `limit.context`, `limit.input` and
    `limit.output` leaves on existing model entries are auto-edited. AgentFit
    does not rename models, create providers, change endpoints, or touch Ollama.

## Ollama side effects

- `doctor` issues read-only `GET` requests plus `POST /api/show` (metadata)
  and, only for `test`/`--test-tools`, one `POST /api/chat`.
- `/api/chat` may cause Ollama to **load the model into memory** (normal
  Ollama behavior). It does not modify models or settings.
- AgentFit never changes Ollama service configuration, Modelfiles,
  environment variables or `num_ctx`. Those changes are suggested as manual
  steps only.

## Reporting a vulnerability

This is a local developer tool. If you find a security issue (for example a
way for a malicious config or Ollama response to trigger code execution or
secret disclosure), please open a private security advisory or contact the
maintainers via the repository's security policy before public disclosure.
