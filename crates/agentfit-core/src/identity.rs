//! Model-reference parsing and Ollama model-name identity rules.
//!
//! OpenCode references models as `provider/model` where the model part may
//! itself contain `/` (e.g. `apinex/free/glm-5.3-flash`). Ollama tags use
//! `name:tag`, and an omitted tag implies `:latest`.

use strsim::jaro_winkler;

/// Split an OpenCode `provider/model` reference at the FIRST slash.
pub fn split_provider_model(reference: &str) -> (Option<&str>, &str) {
    match reference.split_once('/') {
        Some((provider, model)) => (Some(provider), model),
        None => (None, reference),
    }
}

/// Normalize an Ollama model name for comparison: trim, lowercase, and add
/// the implicit `:latest` tag when no tag is present.
pub fn normalize_ollama_name(name: &str) -> String {
    let trimmed = name.trim().to_lowercase();
    // Strip a digest suffix if present (name@sha256:...).
    let without_digest = trimmed.split('@').next().unwrap_or(&trimmed);
    if without_digest.contains(':') {
        without_digest.to_string()
    } else {
        format!("{without_digest}:latest")
    }
}

/// Compare two Ollama model names using tag-defaulting rules.
pub fn ollama_names_match(a: &str, b: &str) -> bool {
    normalize_ollama_name(a) == normalize_ollama_name(b)
}

/// Repository portion before the tag (`gpt-oss:20b` -> `gpt-oss`).
pub fn ollama_repo(name: &str) -> &str {
    let no_digest = name.split('@').next().unwrap_or(name);
    no_digest.split(':').next().unwrap_or(no_digest)
}

/// Tag portion after the colon, or `latest`.
pub fn ollama_tag(name: &str) -> &str {
    let no_digest = name.split('@').next().unwrap_or(name);
    no_digest.split(':').nth(1).unwrap_or("latest")
}

/// Score how plausibly `wanted` was meant to be `candidate`.
///
/// Combines whole-string similarity with a strong bonus when the repository
/// matches but the tag differs (the common `gpt-oss:20b-8k` vs `gpt-oss:20b`
/// mistake).
pub fn name_similarity(wanted: &str, candidate: &str) -> f64 {
    let w = normalize_ollama_name(wanted);
    let c = normalize_ollama_name(candidate);
    if w == c {
        return 1.0;
    }
    let whole = jaro_winkler(&w, &c);
    let repo_w = ollama_repo(&w);
    let repo_c = ollama_repo(&c);
    if repo_w == repo_c {
        // Same repository, different tag: very likely a tag typo.
        let tag_sim = jaro_winkler(ollama_tag(&w), ollama_tag(&c));
        return (0.75 + 0.2 * tag_sim).max(whole);
    }
    whole
}

/// Return up to `limit` installed names plausibly matching `wanted`, best
/// first. Only scores at or above `threshold` are returned.
pub fn suggest_names(wanted: &str, available: &[String], limit: usize) -> Vec<(String, f64)> {
    let mut scored: Vec<(String, f64)> = available
        .iter()
        .map(|name| (name.clone(), name_similarity(wanted, name)))
        .filter(|(_, score)| *score >= 0.72)
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(limit);
    scored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_first_slash_only() {
        assert_eq!(
            split_provider_model("ollama/gpt-oss:20b"),
            (Some("ollama"), "gpt-oss:20b")
        );
        assert_eq!(
            split_provider_model("apinex/free/glm-5.3"),
            (Some("apinex"), "free/glm-5.3")
        );
        assert_eq!(split_provider_model("bare-model"), (None, "bare-model"));
    }

    #[test]
    fn tag_defaulting_equivalence() {
        assert!(ollama_names_match("llama3", "llama3:latest"));
        assert!(ollama_names_match("Llama3:8B", "llama3:8b"));
        assert!(!ollama_names_match("llama3:8b", "llama3:70b"));
    }

    #[test]
    fn suggests_same_repo_different_tag() {
        let installed = vec!["gpt-oss:20b".to_string(), "llama3:8b".to_string()];
        let suggestions = suggest_names("gpt-oss:20b-8k", &installed, 3);
        assert_eq!(suggestions[0].0, "gpt-oss:20b");
        assert!(suggestions[0].1 > 0.9);
    }

    #[test]
    fn suggests_close_typo() {
        let installed = vec!["qwen2.5-coder:7b-instruct".to_string()];
        let suggestions = suggest_names("qwen2.5-coder:7b-instruc", &installed, 3);
        assert_eq!(suggestions[0].0, "qwen2.5-coder:7b-instruct");
    }

    #[test]
    fn no_suggestion_for_unrelated_names() {
        let installed = vec!["llama3:8b".to_string()];
        assert!(suggest_names("completely-different-xyz:999b", &installed, 3).is_empty());
    }
}
