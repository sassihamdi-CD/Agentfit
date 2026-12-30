//! Provider configuration, model identity and tool-declaration rules.

use serde_json::json;

use crate::diagnose::evidence::{find_installed, sent_model_name};
use crate::diagnose::limits::check_model_limits;
use crate::identity::{ollama_names_match, split_provider_model, suggest_names};
use crate::model::{ConfigTarget, Finding, Severity};
use crate::ollama::types::OllamaReport;
use crate::opencode::config::{OpenCodeAnalysis, ProviderInfo, ProviderRuntime};

/// Known built-in provider IDs whose availability AgentFit cannot verify
/// locally (cloud APIs and bundled runtimes).
const KNOWN_BUILTIN_PROVIDERS: &[&str] = &[
    "ollama",
    "lmstudio",
    "vllm",
    "openai",
    "anthropic",
    "google",
    "gemini",
    "azure",
    "amazon-bedrock",
    "bedrock",
    "vertex",
    "google-vertex",
    "openrouter",
    "xai",
    "groq",
    "mistral",
    "deepseek",
    "github-copilot",
    "copilot",
];

/// Validate provider blocks and every explicitly configured Ollama model.
pub fn check_providers(config: &OpenCodeAnalysis, ollama: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();

    for provider in &config.effective.providers {
        findings.extend(check_provider_endpoint(provider));

        if provider.runtime.talks_to_ollama() {
            findings.extend(check_ollama_provider(provider, ollama));
        }
    }

    findings.extend(check_default_model(config, ollama));
    findings
}

fn check_provider_endpoint(provider: &ProviderInfo) -> Vec<Finding> {
    let mut findings = Vec::new();

    if let Some(url) = &provider.base_url {
        if url::Url::parse(url).is_err() {
            findings.push(
                Finding::new(
                    "PROVIDER_BASEURL_INVALID",
                    Severity::High,
                    "Provider baseURL is not a valid URL",
                    format!(
                        "Provider '{}' has baseURL '{}', which cannot be parsed. OpenCode requests \
                         to this provider will fail.",
                        provider.id, url
                    ),
                )
                .with_target(ConfigTarget {
                    file: provider.source.file.clone(),
                    pointer: provider.source.pointer.clone(),
                    provider: Some(provider.id.clone()),
                    model: None,
                })
                .remediation_step(
                    "Fix the baseURL, e.g. http://127.0.0.1:11434/v1 for a local Ollama \
                     OpenAI-compatible endpoint.",
                ),
            );
        }
    }

    if provider.base_url_resolution == "unresolved" {
        findings.push(
            Finding::new(
                "PROVIDER_BASEURL_UNRESOLVED",
                Severity::Medium,
                "Provider baseURL contains an unresolved variable",
                format!(
                    "Provider '{}' baseURL uses a {{env:...}} or {{file:...}} reference that \
                     could not be resolved in AgentFit's environment. OpenCode may resolve it \
                     differently; verify the endpoint.",
                    provider.id
                ),
            )
            .with_target(ConfigTarget {
                file: provider.source.file.clone(),
                pointer: provider.source.pointer.clone(),
                provider: Some(provider.id.clone()),
                model: None,
            })
            .remediation_step(
                "Export the referenced environment variable before starting OpenCode, or replace \
                 the reference with a literal URL for local diagnostics.",
            ),
        );
    }

    if provider.runtime == ProviderRuntime::OllamaCompatible {
        findings.push(
            Finding::new(
                "OLLAMA_COMPAT_TRANSPORT",
                Severity::Info,
                "Ollama reached through an OpenAI-compatible provider",
                format!(
                    "Provider '{}' uses an OpenAI-compatible package/endpoint in front of Ollama \
                     ({}). AgentFit's `test` command probes Ollama's native /api/chat and does \
                     NOT exercise this compatibility adapter. Ensure the baseURL includes the \
                     /v1 suffix OpenCode expects.",
                    provider.id,
                    provider.base_url.as_deref().unwrap_or("<default>")
                ),
            )
            .with_target(ConfigTarget {
                file: provider.source.file.clone(),
                pointer: provider.source.pointer.clone(),
                provider: Some(provider.id.clone()),
                model: None,
            })
            .remediation_step(
                "If tool calls fail in OpenCode but `agentfit test <model>` passes, the issue is \
                 in the OpenAI-compatible adapter/model template, not Ollama itself.",
            ),
        );
    }

    findings
}

fn check_ollama_provider(provider: &ProviderInfo, ollama: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();

    for model in &provider.models {
        let sent = sent_model_name(model);
        let installed = find_installed(ollama, sent);

        if !ollama.tags_available {
            // Tag inventory unavailable (server down or /api/tags failed):
            // an empty match is NOT proof the model is absent. Run only
            // configuration-internal checks.
            findings.extend(check_model_limits(&provider.id, model, ollama));
            findings.extend(check_tools_key(provider, model));
            continue;
        }

        if installed.is_none() {
            let available: Vec<String> = ollama.models.iter().map(|m| m.name.clone()).collect();
            let suggestions = suggest_names(sent, &available, 3);

            let mut f = Finding::new(
                "MODEL_NOT_INSTALLED",
                Severity::High,
                "Configured Ollama model is not available locally",
                format!(
                    "Provider '{}' model key '{}' sends '{}' to Ollama, but no installed model \
                     matches. OpenCode will report the model as unavailable or requests will 404.",
                    provider.id, model.key, sent
                ),
            )
            .with_evidence(json!({
                "configured_key": model.key,
                "sent_name": sent,
                "installed_models": available,
                "suggestions": suggestions.iter().map(|(n, s)| json!({"name": n, "score": (s*100.0).round()/100.0})).collect::<Vec<_>>(),
            }))
            .with_target(ConfigTarget {
                file: model.source.file.clone(),
                pointer: model.source.pointer.clone(),
                provider: Some(provider.id.clone()),
                model: Some(model.key.clone()),
            });

            if !suggestions.is_empty() {
                let names: Vec<&str> = suggestions.iter().map(|(n, _)| n.as_str()).collect();
                f = f.remediation_step(format!(
                    "Did you mean one of: {}? Correct the model key/modelID, or",
                    names.join(", ")
                ));
            }
            f = f
                .remediation_step(format!(
                    "install it with `ollama pull {sent}` (if the tag is correct), or"
                ))
                .remediation_step(
                    "fix the provider model key / modelID to exactly match `ollama list` output.",
                );
            findings.push(f);
            // Without an installed model there is no reliable context evidence;
            // still run the purely config-internal limit checks and the
            // schema-key check (which does not need Ollama metadata).
            findings.extend(check_model_limits(&provider.id, model, ollama));
            findings.extend(check_tools_key(provider, model));
        } else {
            findings.extend(check_model_limits(&provider.id, model, ollama));
            findings.extend(check_tool_declaration(provider, model, ollama));
        }
    }

    findings
}

/// Flag the de-facto `tools` key, which current OpenCode schemas do not list
/// for custom provider models. Independent of Ollama reachability.
fn check_tools_key(
    provider: &ProviderInfo,
    model: &crate::opencode::config::ModelInfo,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    if model.tools_key.as_deref() == Some("tools") {
        findings.push(
            Finding::new(
                "TOOLS_KEY_UNRECOGNIZED",
                Severity::Low,
                "Model uses the unrecognized `tools` key",
                format!(
                    "Model '{}' sets `tools`, which is not a recognized field in current \
                     OpenCode provider model configuration. The legacy field is `tool_call`; the \
                     current schema uses `capabilities.tools`. The setting may be silently ignored.",
                    model.key
                ),
            )
            .with_target(ConfigTarget {
                file: model.source.file.clone(),
                pointer: model.source.pointer.clone(),
                provider: Some(provider.id.clone()),
                model: Some(model.key.clone()),
            })
            .remediation_step(
                "Replace `tools: true` with `tool_call: true` (legacy provider shape) or \
                 `capabilities: { \"tools\": true }` (current providers shape), then verify with \
                 `agentfit test`.",
            ),
        );
    }
    findings
}

fn check_tool_declaration(
    provider: &ProviderInfo,
    model: &crate::opencode::config::ModelInfo,
    ollama: &OllamaReport,
) -> Vec<Finding> {
    // Schema-key warning applies regardless of Ollama metadata.
    let mut findings = check_tools_key(provider, model);
    let sent = sent_model_name(model);
    let Some(installed) = find_installed(ollama, sent) else {
        return findings;
    };
    let supports_tools = installed
        .capabilities
        .iter()
        .any(|c| c == "tools" || c == "tool_use");

    if let Some(declared) = model.tools_declared {
        if declared && !supports_tools && !installed.capabilities.is_empty() {
            findings.push(
                Finding::new(
                    "TOOLS_UNSUPPORTED_BY_OLLAMA",
                    Severity::Medium,
                    "Tools enabled in OpenCode but Ollama metadata lacks tool support",
                    format!(
                        "OpenCode declares tool support for '{}', but /api/show capabilities are \
                         {:?} (no `tools`). Tool calls may fail or be emitted as plain text. \
                         Capability metadata depends on the model template and Ollama version.",
                        sent, installed.capabilities
                    ),
                )
                .with_evidence(json!({ "capabilities": installed.capabilities }))
                .with_target(ConfigTarget {
                    file: model.source.file.clone(),
                    pointer: model.source.pointer.clone(),
                    provider: Some(provider.id.clone()),
                    model: Some(model.key.clone()),
                })
                .remediation_step(
                    "Run `agentfit test <model>` to verify actual tool calling, and use a model \
                     whose Ollama template supports tools (e.g. a tool-tuned tag).",
                ),
            );
        } else if !declared && supports_tools {
            findings.push(
                Finding::new(
                    "TOOLS_DISABLED_IN_CONFIG",
                    Severity::Info,
                    "Ollama model supports tools but OpenCode config disables them",
                    format!(
                        "Ollama reports `tools` capability for '{sent}', but OpenCode model \
                         '{}' sets tool support to false.",
                        model.key
                    ),
                )
                .with_target(ConfigTarget {
                    file: model.source.file.clone(),
                    pointer: model.source.pointer.clone(),
                    provider: Some(provider.id.clone()),
                    model: Some(model.key.clone()),
                })
                .remediation_step(
                    "Remove the explicit disable or set tool_call/capabilities.tools to true if \
                     agent tool use is intended.",
                ),
            );
        }
    }

    findings
}

/// Resolve the top-level default model against providers and Ollama.
fn check_default_model(config: &OpenCodeAnalysis, ollama: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();
    let Some(default) = &config.effective.default_model else {
        findings.push(
            Finding::new(
                "DEFAULT_MODEL_UNSET",
                Severity::Info,
                "No default model set in configuration",
                "The top-level `model` field is absent. OpenCode will use the last selected \
                 model or its own default; AgentFit cannot tie context checks to a default."
                    .to_string(),
            )
            .remediation_step(
                "Set `model` to `provider/model`, e.g. `ollama/qwen2.5-coder:7b-instruct`.",
            ),
        );
        return findings;
    };

    let Some(provider_id) = default.provider.clone() else {
        findings.push(
            Finding::new(
                "DEFAULT_MODEL_NO_PROVIDER",
                Severity::Medium,
                "Default model reference has no provider prefix",
                format!(
                    "`model` is '{}' without a `provider/` prefix. OpenCode requires the \
                     provider/model format (or the object form with providerID).",
                    default.raw
                ),
            )
            .remediation_step("Use the form `provider/model`, for example `ollama/model:tag`."),
        );
        return findings;
    };

    let provider = config
        .effective
        .providers
        .iter()
        .find(|p| p.id == provider_id);

    let model_name = &default.model;

    // Is this default already covered by an explicit provider model entry?
    if let Some(p) = provider {
        let covered = p.models.iter().any(|m| {
            m.key == *model_name
                || m.model_id.as_deref() == Some(model_name.as_str())
                || ollama_names_match(sent_model_name(m), model_name)
        });
        if covered {
            return findings; // identity + limits already emitted.
        }

        if p.runtime.talks_to_ollama() {
            // Default points at an Ollama backend but isn't explicitly listed.
            let installed = find_installed(ollama, model_name);
            if installed.is_none() && ollama.tags_available {
                let available: Vec<String> = ollama.models.iter().map(|m| m.name.clone()).collect();
                let suggestions = suggest_names(model_name, &available, 3);
                let mut f = Finding::new(
                    "DEFAULT_MODEL_NOT_INSTALLED",
                    Severity::High,
                    "Default model is not available on the Ollama server",
                    format!(
                        "Default model '{}/{}' does not match any installed Ollama model.",
                        provider_id, model_name
                    ),
                )
                .with_evidence(json!({
                    "reference": default.raw,
                    "installed_models": available,
                    "suggestions": suggestions,
                }))
                .remediation_step(format!(
                    "Install it with `ollama pull {model_name}`, select an installed model in \
                     OpenCode, or correct the `model` setting."
                ));
                if !suggestions.is_empty() {
                    f = f.remediation_step(format!(
                        "Closest installed: {}",
                        suggestions
                            .iter()
                            .map(|(n, _)| n.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                findings.push(f);
            } else if installed.is_some() && p.runtime == ProviderRuntime::OllamaCompatible {
                findings.push(
                    Finding::new(
                        "MODEL_NOT_DECLARED_IN_PROVIDER",
                        Severity::Medium,
                        "Default model is not declared under the custom provider",
                        format!(
                            "The default uses custom OpenAI-compatible provider '{}' with model \
                             '{}', but that model is not listed in the provider's `models` map. \
                             Unlike the built-in Ollama provider, a generic compatible provider \
                             may not discover models automatically.",
                            provider_id, model_name
                        ),
                    )
                    .remediation_step(
                        "Add the model under provider.models with explicit limit.context/output, \
                         or configure provider discovery.",
                    ),
                );
            }
            // Built-in Ollama provider + installed model: auto-discovery handles it.
            return findings;
        }

        // Non-Ollama provider explicitly configured: nothing local to verify.
        return findings;
    }

    // Provider id not present in config.
    if provider_id.eq_ignore_ascii_case("ollama") {
        // Built-in provider exists even without a config block.
        if ollama.tags_available && find_installed(ollama, model_name).is_none() {
            let available: Vec<String> = ollama.models.iter().map(|m| m.name.clone()).collect();
            let suggestions = suggest_names(model_name, &available, 3);
            findings.push(
                Finding::new(
                    "DEFAULT_OLLAMA_MODEL_NOT_INSTALLED",
                    Severity::High,
                    "Default Ollama model is not installed",
                    format!(
                        "OpenCode's default model is '{}', but Ollama has no matching installed \
                         model.",
                        default.raw
                    ),
                )
                .with_evidence(json!({ "installed_models": available, "suggestions": suggestions }))
                .remediation_step(format!("Run `ollama pull {model_name}` or change `model`.")),
            );
        }
        return findings;
    }

    if KNOWN_BUILTIN_PROVIDERS.contains(&provider_id.to_ascii_lowercase().as_str()) {
        // Built-in cloud/runtime provider without explicit config: expected.
        return findings;
    }

    findings.push(
        Finding::new(
            "PROVIDER_NOT_CONFIGURED",
            Severity::High,
            "Default model references an unknown provider",
            format!(
                "Default model '{}' uses provider '{}', which has no `provider`/`providers` \
                 entry and is not a known built-in provider. OpenCode cannot route requests to it.",
                default.raw, provider_id
            ),
        )
        .remediation_step(format!(
            "Add a '{}' provider block (package/settings/models) or fix the provider prefix in \
             `model`.",
            provider_id
        )),
    );

    findings
}

/// Re-export for callers that only need reference splitting.
pub fn split_reference(reference: &str) -> (Option<&str>, &str) {
    split_provider_model(reference)
}
