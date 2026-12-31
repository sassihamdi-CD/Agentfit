//! Best-effort secret redaction for verbose raw request/response dumps.
//!
//! AgentFit's own probe request contains no credentials, but verbose output can
//! still echo user-configured URLs, headers or model output. This module scrubs
//! common credential shapes before display/storage. It is **not** a complete
//! secret scanner: callers must still inspect verbose output before sharing.

const REDACTED: &str = "***REDACTED***";

/// Warning shown whenever raw payloads are emitted.
pub const VERBOSE_WARNING: &str = "Verbose output contains the exact local request/response. \
     Redaction is best-effort and NOT guaranteed to remove every secret; inspect the full output \
     before sharing it.";

/// Redact common credential patterns from arbitrary text.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();
    out = redact_json_values(&out);
    out = redact_bearer(&out);
    out = redact_url_userinfo(&out);
    out = redact_assignments(&out);
    out = redact_prefixed_token(&out, "sk-");
    out
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Redact `"sensitiveKey": "value"` JSON pairs.
fn redact_json_values(text: &str) -> String {
    let mut result = text.to_string();
    for key in [
        "apiKey",
        "api_key",
        "apikey",
        "authorization",
        "Authorization",
        "x-api-key",
        "token",
        "access_token",
        "refresh_token",
        "id_token",
        "auth_token",
        "secret",
        "password",
        "passwd",
    ] {
        result = redact_json_value(&result, key);
    }
    result
}

fn redact_json_value(text: &str, key: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    let needle = format!("\"{key}\"");
    while let Some(idx) = rest.find(&needle) {
        result.push_str(&rest[..idx]);
        let after_key = &rest[idx + needle.len()..];
        let Some(colon) = after_key.find(':') else {
            result.push_str(&rest[idx..idx + needle.len()]);
            rest = after_key;
            continue;
        };
        result.push_str(&rest[idx..idx + needle.len()]);
        result.push_str(&after_key[..=colon]);
        let after_colon = &after_key[colon + 1..];
        let value_start = after_colon.find('"');
        let Some(vs) = value_start else {
            rest = after_colon;
            continue;
        };
        result.push_str(&after_colon[..vs]);
        let bytes = after_colon.as_bytes();
        let mut end = vs + 1;
        while end < bytes.len() {
            if bytes[end] == b'\\' {
                end += 2;
                continue;
            }
            if bytes[end] == b'"' {
                break;
            }
            end += 1;
        }
        if end >= bytes.len() {
            result.push_str(&after_colon[vs..]);
            return result;
        }
        result.push('"');
        result.push_str(REDACTED);
        result.push('"');
        rest = &after_colon[end + 1..];
    }
    result.push_str(rest);
    result
}

/// Redact `Authorization: Bearer <token>` / `bearer <token>`.
fn redact_bearer(text: &str) -> String {
    let mut rebuilt = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.to_ascii_lowercase().find("bearer ") {
        let scheme_end = pos + "bearer ".len();
        rebuilt.push_str(&rest[..scheme_end]);
        let after = &rest[scheme_end..];
        let token_end = after
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .unwrap_or(after.len());
        rebuilt.push_str(REDACTED);
        rest = &after[token_end..];
    }
    rebuilt.push_str(rest);
    rebuilt
}

/// Redact `scheme://user:password@host` userinfo (including user-only form).
fn redact_url_userinfo(text: &str) -> String {
    let mut out = text.to_string();
    let mut search = 0;
    while let Some(rel) = out[search..].find("://") {
        let scheme_end = search + rel + 3;
        let after_scheme = &out[scheme_end..];
        let at = after_scheme.find('@');
        let slash = after_scheme.find('/');
        let replace_end = match (at, slash) {
            (Some(a), Some(s)) if a < s => Some(scheme_end + a),
            (Some(a), None) => Some(scheme_end + a),
            _ => None,
        };
        match replace_end {
            Some(end) => {
                out.replace_range(scheme_end..end, REDACTED);
                // Continue after the (unchanged) '@' and replacement.
                search = scheme_end + REDACTED.len() + 1;
            }
            None => search = scheme_end,
        }
    }
    out
}

/// Sensitive assignment/header/query parameter names (lowercase).
const SENSITIVE_KEYS: &[&str] = &[
    "proxy-authorization",
    "x-api-key",
    "authorization",
    "access_token",
    "refresh_token",
    "id_token",
    "auth_token",
    "api_key",
    "apikey",
    "api-key",
    "password",
    "passwd",
    "secret",
    "token",
    "pwd",
    "key",
];

/// Redact `NAME=value`, `NAME: value` and `?name=value` style secrets.
///
/// Values terminate at whitespace, quotes, `&`, `,`, `;`, `}` or `]`.
fn redact_assignments(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut ranges: Vec<(usize, usize)> = Vec::new();

    for key in SENSITIVE_KEYS {
        let mut search_from = 0;
        while let Some(rel) = lower[search_from..].find(key) {
            let start = search_from + rel;
            let key_end = start + key.len();

            let boundary_before = start == 0 || !is_word_char(bytes[start - 1] as char);
            let boundary_after = key_end >= bytes.len() || !is_word_char(bytes[key_end] as char);

            // Locate the separator (= or :) after optional whitespace.
            let mut sep_pos = key_end;
            while sep_pos < bytes.len() && (bytes[sep_pos] as char).is_whitespace() {
                sep_pos += 1;
            }
            let has_sep =
                sep_pos < bytes.len() && (bytes[sep_pos] == b'=' || bytes[sep_pos] == b':');

            if boundary_before && boundary_after && has_sep {
                let mut value_start = sep_pos + 1;
                while value_start < bytes.len() && (bytes[value_start] as char).is_whitespace() {
                    value_start += 1;
                }
                let quote: Option<char> = if value_start < bytes.len()
                    && (bytes[value_start] == b'"' || bytes[value_start] == b'\'')
                {
                    let q = bytes[value_start] as char;
                    value_start += 1;
                    Some(q)
                } else {
                    None
                };

                let mut value_end = value_start;
                while value_end < bytes.len() {
                    let c = bytes[value_end] as char;
                    if let Some(q) = quote {
                        if c == q {
                            break;
                        }
                        if c == '\\' {
                            value_end += 2;
                            continue;
                        }
                    } else if c.is_whitespace()
                        || matches!(c, '&' | ',' | ';' | '}' | ']' | '"' | '\'')
                    {
                        break;
                    }
                    value_end += 1;
                }
                if value_end > value_start {
                    ranges.push((value_start, value_end));
                }
            }
            search_from = key_end;
        }
    }

    // Apply from the end so earlier byte offsets stay valid.
    ranges.sort_by_key(|r| std::cmp::Reverse(r.0));
    ranges.dedup_by(|a, b| a.0 == b.0);
    let mut out = text.to_string();
    for (start, end) in ranges {
        if end <= out.len() && start < end {
            out.replace_range(start..end, REDACTED);
        }
    }
    out
}

/// Redact bare provider keys such as `sk-...`.
fn redact_prefixed_token(text: &str, prefix: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(prefix) {
        result.push_str(&rest[..start]);
        let after = &rest[start..];
        let token_len = after
            .char_indices()
            .skip(prefix.len())
            .find(|(_, c)| !c.is_ascii_alphanumeric() && *c != '-' && *c != '_' && *c != '.')
            .map(|(i, _)| i)
            .unwrap_or(after.len());
        result.push_str(prefix);
        result.push_str(REDACTED);
        rest = &after[token_len..];
    }
    result.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_json_api_key() {
        let input = r#"{"apiKey": "sk-abcd1234", "baseURL": "http://x"}"#;
        let out = redact_secrets(input);
        assert!(!out.contains("sk-abcd1234"));
        assert!(out.contains(REDACTED));
        assert!(out.contains("baseURL"));
    }

    #[test]
    fn redacts_authorization_header() {
        let out = redact_secrets("Authorization: Bearer abc.def-ghi_jkl");
        assert!(!out.contains("abc.def-ghi_jkl"));
        assert!(out.contains(REDACTED));
    }

    #[test]
    fn redacts_bare_sk_token() {
        // Deliberately fake sample — never use a real credential in tests.
        let out = redact_secrets("key is sk-test-FAKE0123456789abcdefFAKE now");
        assert!(!out.contains("FAKE0123456789abcdefFAKE"));
        assert!(out.contains("sk-"));
    }

    #[test]
    fn leaves_normal_text_alone() {
        let input = r#"{"message": "agentfit-ok", "n": 42}"#;
        assert_eq!(redact_secrets(input), input);
    }

    #[test]
    fn redacts_url_userinfo_password() {
        let out = redact_secrets("https://alice:hunter2@ollama.example/v1/chat");
        assert!(!out.contains("hunter2"));
        assert!(!out.contains("alice"));
        assert!(out.contains("ollama.example/v1/chat"));
        assert!(out.contains(REDACTED));
    }

    #[test]
    fn redacts_url_userinfo_token_only() {
        let out = redact_secrets("http://ghp_deadbeef@127.0.0.1:11434");
        assert!(!out.contains("ghp_deadbeef"));
        assert!(out.contains("127.0.0.1:11434"));
    }

    #[test]
    fn redacts_query_api_key() {
        let out = redact_secrets("https://gw.example/v1?api_key=supersecret&model=x");
        assert!(!out.contains("supersecret"));
        assert!(out.contains("model=x"));
    }

    #[test]
    fn redacts_env_style_assignment() {
        let out = redact_secrets("API_KEY=sk-env-secret\nOTHER=keep");
        assert!(!out.contains("sk-env-secret"));
        assert!(out.contains("OTHER=keep"));
    }

    #[test]
    fn redacts_header_style_assignment() {
        let out = redact_secrets("x-api-key: abc123def456");
        assert!(!out.contains("abc123def456"));
    }

    #[test]
    fn does_not_match_key_inside_other_word() {
        // "monkey" contains "key" but must not be treated as a secret key.
        let input = "the monkey=banana fact";
        let out = redact_secrets(input);
        assert!(out.contains("monkey=banana"));
    }
}
