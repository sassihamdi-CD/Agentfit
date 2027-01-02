# AgentFit JSON report schema (doctor)

`agentfit doctor --json` prints one JSON object to stdout. The schema is
versioned by the top-level `schema_version` field.

## Stability policy

- `schema_version` follows semver-ish `MAJOR.MINOR.PATCH`; the current value is **`"1.0.0"`**.
- Within a major version, fields are **additive**: new optional fields, enum
  variants, or findings may appear. Consumers must ignore unknown fields.
- Removing or renaming a field, or changing a field's type, requires a major
  version bump.
- Finding `id` strings are stable rule identifiers. New IDs may be added.
- The text report is not covered by this stability policy; parse JSON for
  automation.

## Top-level shape

```jsonc
{
  "schema_version": "1.0.0",
  "agentfit_version": "0.1.0",
  "generated_at": "2026-12-30T22:52:35Z",   // RFC 3339 UTC, second precision
  "command": "doctor",
  "environment": { /* EnvironmentInfo */ },
  "opencode": { /* OpenCodeAnalysis */ },
  "ollama": { /* OllamaReport */ },
  "tool_test": null,                        // present only with --test-tools/--test-model
  "findings": [ /* Finding[] */ ],
  "notices": ["..."],
  "summary": { /* ReportSummary */ }
}
```

## `environment`

| Field | Type | Notes |
| --- | --- | --- |
| `os` | string | `std::env::consts::OS`, e.g. `linux` |
| `os_version` | string? | From `sysinfo`; may be absent |
| `arch` | string | e.g. `x86_64`, `aarch64` |
| `logical_cpu_cores` | integer | |
| `physical_cpu_cores` | integer? | |
| `total_memory_bytes` | integer | |
| `available_memory_bytes` | integer | |

## `opencode`

```text
OpenCodeAnalysis
├── installed: bool
├── binary_path: string?
├── version: string?                 # `opencode --version` output
├── config_dir: string
├── config_dir_exists: bool
├── files: ConfigFileReport[]
├── effective: EffectiveConfig
├── confidence: "high" | "medium" | "low"
├── limitations: string[]
└── parse_errors: ConfigParseError[]
```

`ConfigFileReport`:

| Field | Type | Notes |
| --- | --- | --- |
| `path` | string | Absolute or as-supplied path |
| `layer` | string enum | `system`, `global`, `opencode_env`, `project_direct`, `project_dot_opencode`, `explicit` |
| `precedence` | integer | Higher wins |
| `exists` | bool | |
| `format` | string | `json`, `jsonc`, `unknown` |
| `bytes` | integer | |
| `parsed` | bool | |
| `error` | object? | `{file, line, column, message}` |

`EffectiveConfig`:

- `default_model`: `{raw, provider?, model, variant?, source?}` where `source = {file, pointer}`.
- `compaction`: `{auto?, keep_tokens?, buffer_raw?, buffer_fraction?, source?}`.
  `buffer_fraction` is a fraction of the context window (`0.25` = 25%).
- `providers[]`:

```text
ProviderInfo
├── id: string
├── generation: "legacy" | "v2" | "mixed"
├── runtime: "ollama_builtin" | "ollama_compatible"
│            | "open_ai_compatible" | "builtin" | "other"
├── package: string?
├── base_url: string?                 // verbatim configured value (may end /v1)
├── base_url_resolution: "literal" | "env_substituted" | "unresolved" | "defaulted"
├── base_url_source: {file, pointer}?
├── source: {file, pointer}
└── models[]: ModelInfo
    ├── key, model_id?, name?
    ├── context_limit?, input_limit?, output_limit?   // u64 or null
    ├── tools_declared: bool?
    ├── tools_key: "capabilities.tools" | "tool_call" | "tools" | ...
    ├── source: {file, pointer}
    ├── leaf_sources: { context?: Source, input?: Source, output?: Source }
    └── unknown_keys: string[]
```

`Source` is `{ "file": string, "pointer": string }` with a JSON-pointer-like
path (`~`/`/` escaped).

## `ollama`

```text
OllamaReport
├── reachable: bool                  // any endpoint answered (incl. HTTP errors)
├── tags_available: bool             // GET /api/tags succeeded; identity checks require this
├── base_url: string                 // normalized native root, no /v1 suffix
├── version: string?
├── models[]: OllamaModelReport
│   ├── name, digest?, size_bytes?
│   ├── family?, parameter_size?, quantization?
│   ├── capabilities: string[]       // from /api/show, e.g. ["completion","tools"]
│   ├── native_context?              // model_info.*.context_length — architecture maximum
│   ├── modelfile_num_ctx?           // num_ctx in Modelfile/parameters
│   ├── details_available: bool
│   └── show_error?: string
├── running[]: OllamaRunningReport
│   ├── name, size_vram_bytes?, expires_at?
│   ├── allocated_context?           // /api/ps context_length — actual allocation
│   └── context_source: "api_ps_context_length" | "unavailable"
└── errors: string[]
```

**Do not equate `native_context` with `allocated_context`.**

## `findings[]`

```jsonc
{
  "id": "CTX_EXCEEDS_RUNNING",       // stable rule id
  "severity": "high",                // critical|high|medium|low|info
  "title": "...",
  "message": "...",
  "remediation": ["step 1", "step 2"],
  "evidence": { },                   // arbitrary rule-specific object, optional
  "target": {                        // optional precise config location
    "file": "...",
    "pointer": "/provider/ollama/models/.../limit/context",
    "provider": "ollama",
    "model": "..."
  },
  "fixes": [ FixProposal ]           // optional safe edits
}
```

`FixProposal`:

| Field | Type | Notes |
| --- | --- | --- |
| `rule_id` | string | Finding that produced it |
| `file` | string | Target config file |
| `path` | string[] | Object-key path from config root |
| `field` | `"context"` \| `"input"` \| `"output"` | |
| `value` | integer | Proposed value |
| `basis` | string enum | `running_context`, `modelfile_num_ctx`, `native_context`, `derived_from_limits` |
| `caveat` | string? | e.g. Ollama-side action still required |

## `summary`

```json
{
  "critical": 0,
  "high": 1,
  "medium": 1,
  "low": 3,
  "info": 1,
  "fixable_findings": 2,
  "status": "problems"
}
```

`status` is `"ok"` (no medium+), `"warnings"` (medium/low only), or
`"problems"` (any high/critical).

## `ollama.models[].context` (v0.1.1+)

Evidence-based context allocation facts: `native_context`,
`modelfile_num_ctx`, `running_context`, `ollama_default_num_ctx`,
`allocation_source` (`modelfile_num_ctx` |
`ollama_default_confirmed_by_ps` | `running_only` | `unknown`),
`kv_bytes_per_token_fp16`, `kv_bytes_native_fp16`,
`kv_bytes_running_fp16`, `extra_kv_bytes_to_native_fp16`, `memory`
(`model_size_bytes`, `size_vram_bytes`, system RAM, `fully_cpu`),
`increase_assessment` (`probably_safe` | `uncertain` |
`memory_constrained` | `not_applicable`), `increase_reasons[]`,
`estimate_disclaimer` (always-present heuristic/non-guarantee caveat),
`recommended_action`.

## `tool_test`

Present when the probe runs. See the example
[`examples/test-tool.json`](examples/test-tool.json). Key fields: `ok`,
`outcome` (`"pass"` / `"fail"` / `"inconclusive"`),
`tool_call_produced` (true only for exactly one valid native call),
`native_tool_call_count` (0/1/N raw `message.tool_calls` length),
`name_matches`, `arguments_valid_json`, `required_arguments_present`,
`missing_arguments[]`, `timed_out`, `done_reason`, `completion_tokens`,
`max_tokens` (effective `options.num_predict`, default 1024),
`think_mode` (`"off"` / `"on"` / `"auto"`),
`message_content`, `content_encoded_call` (`detected`, `format`, `name`,
`arguments`, ...), `raw_request`/`raw_response` (verbose only, redacted),
`duration_ms`, `scope_notice`.

`outcome` is the explicit tri-state verdict. It is `inconclusive` exactly
when the probe was cut off by the token limit without a complete valid native
call (`error_kind = "truncated"`, `done_reason = "length"`). A complete valid
native call still yields `pass`. Consumers reading older JSON without
`outcome` can recompute it as: `ok ? "pass" : error_kind == "truncated" ?
"inconclusive" : "fail"`. The standalone `agentfit test` command exits `0`
for pass, `3` for inconclusive, and `2` for fail.

The probe requires **exactly one** native call. `error_kind` values:
transport — `connect`, `timeout`, `http_status`, `api_error`, `decode`;
native-call validation — `multiple_tool_calls` (two or more native calls,
including valid-plus-invalid combinations), `wrong_function_name`,
`bad_arguments`, `missing_required_arguments`; no-native-call —
`tool_call_in_content`, `model_declined`, `empty_response`, `truncated`.
`truncated` is preserved as the stable category for inconclusive results.

## Example: minimal consumption with `jq`

```bash
agentfit doctor --json \
  | jq -r '.findings[] | select(.severity=="high") | "\(.id): \(.title)"'
```
