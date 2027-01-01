//! JSONC support for OpenCode configuration files.
//!
//! OpenCode accepts JSON with `//` and `/* ... */` comments and trailing
//! commas. We strip those constructs while preserving every newline and
//! replacing removed characters with spaces, so serde's line/column error
//! positions still point at the original file.

use serde_json::Value;

/// Error returned when JSONC content cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsoncError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for JsoncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "JSON parse error at line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for JsoncError {}

impl From<serde_json::Error> for JsoncError {
    fn from(err: serde_json::Error) -> Self {
        // serde's Display already includes `at line X column Y`; keep the
        // structured fields and a cleaned message.
        let message = err.to_string();
        let message = message
            .split(" at line ")
            .next()
            .unwrap_or(&message)
            .to_string();
        JsoncError {
            line: err.line(),
            column: err.column(),
            message,
        }
    }
}

/// Parse JSONC text into a [`Value`].
pub fn parse_jsonc(input: &str) -> Result<Value, JsoncError> {
    let cleaned = strip_jsonc(input);
    let value = serde_json::from_str(&cleaned)?;
    Ok(value)
}

/// Strip comments and trailing commas from JSONC, preserving layout.
///
/// The returned string has the same number of lines as the input and
/// (except for the leading BOM, which is replaced by a space) the same
/// character columns.
pub fn strip_jsonc(input: &str) -> String {
    let no_comments = strip_comments(input);
    remove_trailing_commas(&no_comments)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Normal,
    String,
    LineComment,
    BlockComment,
}

fn strip_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut state = State::Normal;

    // Replace a leading UTF-8 BOM with a space to keep columns aligned.
    if input.starts_with('\u{FEFF}') {
        out.push(' ');
        chars.next();
    }

    while let Some(c) = chars.next() {
        match state {
            State::Normal => match c {
                '"' => {
                    state = State::String;
                    out.push(c);
                }
                '/' => match chars.peek() {
                    Some('/') => {
                        chars.next();
                        state = State::LineComment;
                        out.push(' ');
                        out.push(' ');
                    }
                    Some('*') => {
                        chars.next();
                        state = State::BlockComment;
                        out.push(' ');
                        out.push(' ');
                    }
                    _ => out.push(c),
                },
                _ => out.push(c),
            },
            State::String => match c {
                '\\' => {
                    out.push(c);
                    if let Some(next) = chars.next() {
                        out.push(next);
                    }
                }
                '"' => {
                    state = State::Normal;
                    out.push(c);
                }
                _ => out.push(c),
            },
            State::LineComment => {
                if c == '\n' {
                    state = State::Normal;
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            State::BlockComment => {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    state = State::Normal;
                    out.push(' ');
                    out.push(' ');
                } else if c == '\n' {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
        }
    }
    out
}

/// Replace commas immediately before `}` or `]` (only whitespace between)
/// with spaces. String contents are ignored.
fn remove_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out: Vec<char> = chars.clone();
    let mut in_string = false;
    let mut escaped = false;

    for i in 0..chars.len() {
        let c = chars[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            ',' => {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                    out[i] = ' ';
                }
            }
            _ => {}
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_json() {
        let v = parse_jsonc(r#"{"a": 1, "b": [true, null]}"#).unwrap();
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"][0], true);
    }

    #[test]
    fn strips_line_and_block_comments() {
        let src = r#"{
            // line comment
            "a": 1, /* block */ "b": 2
        }"#;
        let v = parse_jsonc(src).unwrap();
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"], 2);
    }

    #[test]
    fn keeps_comment_like_text_inside_strings() {
        let src = r#"{"url": "https://example.com", "note": "a // b /* c */"}"#;
        let v = parse_jsonc(src).unwrap();
        assert_eq!(v["url"], "https://example.com");
        assert_eq!(v["note"], "a // b /* c */");
    }

    #[test]
    fn handles_escaped_quotes_in_strings() {
        let src = r#"{"s": "a \"//not a comment\" end"}"#;
        let v = parse_jsonc(src).unwrap();
        assert_eq!(v["s"], "a \"//not a comment\" end");
    }

    #[test]
    fn accepts_trailing_commas() {
        let src = r#"{"a": 1, "b": [1, 2,], "c": {"x": 1,},}"#;
        let v = parse_jsonc(src).unwrap();
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"][1], 2);
        assert_eq!(v["c"]["x"], 1);
    }

    #[test]
    fn preserves_line_count_for_errors() {
        let src = "{\n// comment\n  \"a\":\n}\n";
        let cleaned = strip_jsonc(src);
        assert_eq!(cleaned.lines().count(), src.lines().count());
        let err = parse_jsonc(src).unwrap_err();
        // The missing value is on line 3; serde reports the EOF/error nearby.
        assert!(err.line >= 3, "error line was {}", err.line);
    }

    #[test]
    fn reports_syntax_error_position() {
        let src = "{\n  \"a\": ,\n}\n";
        let err = parse_jsonc(src).unwrap_err();
        // The missing value is detected when the closing brace on line 3 is
        // reached; serde reports that position.
        assert_eq!(err.line, 3);
        assert!(err.column > 0);
    }

    #[test]
    fn block_comment_newlines_preserved() {
        let src = "{\n/* multi\nline\ncomment */\n\"a\": 1\n}";
        let cleaned = strip_jsonc(src);
        assert_eq!(cleaned.matches('\n').count(), src.matches('\n').count());
        assert!(parse_jsonc(src).is_ok());
    }
}
