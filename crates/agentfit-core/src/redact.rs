//! Best-effort secret redaction for verbose raw request/response dumps.
//!
//! AgentFit's own probe request contains no credentials, but a verbose dump
//! may still pass through user-configured URLs or echoed headers, so raw
//! payloads are scrubbed before display/storage. This is defense-in-depth, not
//! a substitute for the typed report model (which never reads apiKey fields).

const REDACTED: &str = "***REDACTED***";

/// Redact common credential patterns from arbitrary text.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();

    // JSON-ish "key": "value" pairs for sensitive key names.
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
        "secret",
        "password",
    ] {
        out = redact_json_value(&out, key);
    }

    // Authorization: Bearer <token> (header-style, case-insensitive scheme).
    out = redact_bearer(&out);

    // Bare provider keys such as sk-... / sk-ant-... .
    out = redact_prefixed_token(&out, "sk-");

    out
}

fn redact_json_value(text: &str, key: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    let needle = format!("\"{key}\"");
    while let Some(idx) = rest.find(&needle) {
        result.push_str(&rest[..idx]);
        let after_key = &rest[idx + needle.len()..];
        // Find the colon, then the opening quote of the value.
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
        // Find the closing quote, respecting backslash escapes.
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
            // Unterminated; keep remainder and stop.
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
        // Preserve the prefix, redact the secret body.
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
}
