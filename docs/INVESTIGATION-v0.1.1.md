# v0.1.1 — Tool-calling diagnostic investigation (qwen2.5-coder:3b)

Date: 2026-12-31 · Ollama **0.40.26** · Model **qwen2.5-coder:3b** (`f72c60cabf62`, Q4_K_M, 3.1 B) · Linux x86_64, 100% CPU offload (`size_vram = 0`).

## TL;DR

The model **understood the tool and produced the correct function name and
arguments**, but serialized the call as **bare JSON inside
`message.content`** instead of Ollama's native `message.tool_calls` channel.
Ollama's tool-call parser therefore returned no `tool_calls`, and the
OpenAI-compatible `/v1/chat/completions` endpoint did the same. This is a
**model/template adherence limitation of this exact tag**, not an AgentFit
request bug and not primarily a prompt problem. AgentFit v0.1.1 now detects
this as the distinct `tool_call_in_content` category, captures the raw
evidence, and explains the context allocation.

## 1. Request verification

The request AgentFit sends matches the documented Ollama
[no-stream tools example](https://github.com/ollama/ollama/blob/main/docs/api.md)
shape exactly:

```jsonc
POST /api/chat
{
  "model": "qwen2.5-coder:3b",
  "messages": [{ "role": "user", "content": "Connectivity check: call the `agentfit_ping` ..." }],
  "tools": [{
    "type": "function",
    "function": {
      "name": "agentfit_ping",
      "description": "...",
      "parameters": { "type": "object",
        "properties": { "message": { "type": "string" } },
        "required": ["message"] }
    }
  }],
  "stream": false,
  "options": { "temperature": 0.0, "num_predict": 256 }
}
```

The tool definition uses the required `type/function/{name,description,parameters}`
envelope. No auth headers or secrets are involved.

## 2. Exact raw response (evidence)

`POST /api/chat` → HTTP 200, `done_reason: "stop"`, `eval_count: 20`:

```json
{
  "message": {
    "role": "assistant",
    "content": "{\"name\": \"agentfit_ping\", \"arguments\": {\"message\": \"agentfit-ok\"}}"
  },
  "done": true,
  "done_reason": "stop",
  "prompt_eval_count": 228,
  "eval_count": 20
}
```

`message.tool_calls` is **absent**. The same call against `/v1/chat/completions`
returns the JSON in `choices[0].message.content` with `finish_reason: "stop"`
(no `tool_calls`).

## 3. Was it the prompt? — variant matrix

All variants were run against the same live model. Every one returned the call
in `content` with **no native `tool_calls`**:

| Variant | User instruction | Content result | Native tool_calls |
| --- | --- | --- | --- |
| AgentFit exact | meta "call agentfit_ping exactly once … no prose" | clean `{"name":"agentfit_ping","arguments":{"message":"agentfit-ok"}}` | none |
| Ollama docs weather | "what is the weather in tokyo?" + `get_weather` | `{"name":"get_weather","arguments":{"city":"Tokyo"}}` | none |
| Simple ping | `Call the agentfit_ping tool with the message "agentfit-ok".` | nested schema-echo arguments | none |
| No-prohibition ping | same without "do not answer with prose" | nested schema-echo arguments | none |

Because even Ollama's own documented weather example fails the same way, the
AgentFit prompt is **not the root cause**. The explicit AgentFit wording
actually produced the cleanest arguments, so it was kept.

## 4. Root cause: template wrapper adherence

The model's Qwen2 template (from `/api/show`) instructs:

> For each function call, return a json object with function name and
> arguments within `<tool_call></tool_call>` with NO other text.

Ollama parses the `<tool_call>` wrapper into `message.tool_calls`. The 3 B
coder model instead emitted the inner JSON **without the required wrapper**, so
the server-side parser did not recognize a tool call. This is consistent with a
small/community tag whose instruction following for the exact tool protocol is
unreliable. The `/api/show` `capabilities: ["completion","tools","insert"]`
metadata only means the template advertises tools — it does **not** guarantee
reliable native tool calling.

## 5. Diagnostic changes (v0.1.1)

New failure taxonomy for the no-native-call family:

| `error_kind` | Meaning |
| --- | --- |
| `tool_call_in_content` | Call found in `message.content` (bare JSON, `<tool_call>` tags, fenced JSON, OpenAI envelope, or arguments-only), but not in native `tool_calls` |
| `model_declined` | Non-empty prose answer, no embedded call |
| `empty_response` | Empty content and no call |
| `truncated` | `done_reason == "length"` before a call was emitted |
| `wrong_function_name`, `bad_arguments`, `missing_required_arguments` | Native call present but invalid |
| `connect`, `timeout`, `http_status`, `api_error`, `decode` | Transport/server categories |

`ToolTestReport` additionally records `done_reason`, `completion_tokens`,
`message_content`, a structured `content_encoded_call` evidence object, and —
only with `--verbose` — redacted `raw_request` / `raw_response` bodies (capped).
A best-effort secret redactor scrubs `apiKey`/`Authorization`/`Bearer`/`sk-*`
patterns from verbose dumps. The native-Ollama vs OpenCode-runtime scope notice
is unchanged.

Live result after the change:

```text
Result: FAIL
Native tool_calls: false; name matches: true; arguments valid JSON: true; required args present: true
Classification: tool_call_in_content
Content-encoded call: DETECTED in message.content (format: bare_json)
```

Exit code remains `2` (the strict native contract failed), but the report now
distinguishes "model understood but used the wrong channel" from HTTP/timeout/
malformed-JSON failures.

## 6. Why only 4096 context (and is raising it safe?)

Facts from the live server:

- Native architecture window: **32768** (`qwen2.context_length`).
- Modelfile `parameters`/`num_ctx`: **not set**.
- Live allocation: **4096** (`/api/ps context_length`, `ollama ps` CONTEXT column).

Ollama allocates the KV cache for `num_ctx` at model load. With no Modelfile or
request override, the server default (historically **4096**) applies — the
observed `/api/ps` value confirms the effective allocation. The 32768 number is
the model maximum, not the allocation.

Architecture from `/api/show`: 36 layers, 16 heads, **2 KV heads** (GQA),
embedding 2048 → head dim 128. fp16 KV estimate:

```text
2 (K+V) × 36 layers × 2 KV heads × 128 head_dim × 2 bytes
= 36,864 bytes/token
4096 tokens  ≈ 151 MiB
32768 tokens ≈ 1.125 GiB
delta 28672  ≈ 0.98 GiB extra
```

Because `size_vram = 0` (100% CPU), the KV cache lives in system RAM. At the
time of the run ~6.45 GiB RAM was available, so AgentFit labels a raise to the
native window **probably safe on memory**, with an explicit CPU-latency caveat.
When a model has VRAM residency, free VRAM is not exposed by `/api/ps`, so the
assessment is **uncertain** and the user is told to verify with GPU tools.
AgentFit does **not** change `num_ctx`, environment variables or the OpenCode
config. The durable manual path is a custom Modelfile with
`PARAMETER num_ctx <n>` + `ollama create`, or per-request `options.num_ctx`.

## 7. Verification

- `cargo fmt --all -- --check`: clean
- `cargo clippy --all-targets -- -D warnings`: clean
- `cargo test`: **96 passed, 0 failed** (69 unit, 11 mock-HTTP, 9 engine/fix, 7 CLI)
- Live: `agentfit test qwen2.5-coder:3b --verbose` → `tool_call_in_content` with
  raw exchange; `agentfit doctor` → `OLLAMA_CONTEXT_ALLOCATION` info finding
  with the numbers above.
- No models downloaded; OpenCode config and Ollama environment untouched.

## 8. Reproduce

```bash
ollama serve                                   # already running here
ollama list                                    # qwen2.5-coder:3b present
cargo run -- test qwen2.5-coder:3b --verbose
cargo run -- doctor --config fixtures/opencode/minimal.json
# offline regression categories:
cargo test -p agentfit-core --test mock_ollama
```

## 9. Follow-ups (not in v0.1.1 scope)

- Optionally attempt a tolerant content-call bridge in a future **OpenCode
  adapter** diagnostic (the native probe must stay strict).
- Read GPU free memory (NVML) to turn the VRAM `uncertain` case into a numeric
  assessment.
- Track whether newer Ollama versions parse this tag's bare-JSON form.
