//! Minimal comment-preserving JSONC editor for the exact leaf edits AgentFit
//! performs.
//!
//! It parses JSONC into a byte-span tree (comments are treated as trivia),
//! locates an object path, and produces a single replacement that either
//! replaces an existing scalar value or inserts a new key chain. Edits are
//! computed against the current text, so callers apply proposals sequentially
//! and re-parse after each one.

/// A byte-range replacement in a source document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("JSONC parse error: {0}")]
    Parse(String),
    #[error("path traversed a non-object value at segment '{0}'")]
    NotObject(String),
    #[error("cannot insert into a non-object node")]
    InsertTargetNotObject,
    #[error("empty edit path")]
    EmptyPath,
}

#[derive(Debug)]
struct Node {
    start: usize,
    end: usize,
    kind: NodeKind,
}

#[derive(Debug)]
enum NodeKind {
    Object(Vec<Entry>),
    Array(#[allow(dead_code)] Vec<Node>),
    Scalar,
}

#[derive(Debug)]
struct Entry {
    key: String,
    value: Node,
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn parse_root(&mut self) -> Result<Node, EditError> {
        self.skip_trivia();
        let node = self.parse_value()?;
        self.skip_trivia();
        if self.pos != self.input.len() {
            return Err(EditError::Parse(format!(
                "unexpected trailing content at byte {}",
                self.pos
            )));
        }
        Ok(node)
    }

    fn cur(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn advance_char(&mut self, c: char) {
        self.pos += c.len_utf8();
    }

    fn skip_trivia(&mut self) {
        loop {
            while let Some(c) = self.cur() {
                if c.is_whitespace() {
                    self.advance_char(c);
                } else {
                    break;
                }
            }
            if self.input[self.pos..].starts_with("//") {
                self.pos += 2;
                while let Some(c) = self.cur() {
                    if c == '\n' {
                        break;
                    }
                    self.advance_char(c);
                }
            } else if self.input[self.pos..].starts_with("/*") {
                self.pos += 2;
                while self.pos < self.input.len() && !self.input[self.pos..].starts_with("*/") {
                    let c = self.cur().unwrap_or(' ');
                    self.advance_char(c);
                }
                if self.input[self.pos..].starts_with("*/") {
                    self.pos += 2;
                }
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self) -> Result<Node, EditError> {
        self.skip_trivia();
        let start = self.pos;
        match self.cur() {
            Some('{') => self.parse_object(start),
            Some('[') => self.parse_array(start),
            Some('"') => {
                self.parse_string()?;
                let end = self.pos;
                Ok(Node {
                    start,
                    end,
                    kind: NodeKind::Scalar,
                })
            }
            Some(_) => {
                while let Some(c) = self.cur() {
                    if c.is_whitespace() || matches!(c, ',' | '}' | ']') {
                        break;
                    }
                    self.advance_char(c);
                }
                let end = self.pos;
                Ok(Node {
                    start,
                    end,
                    kind: NodeKind::Scalar,
                })
            }
            None => Err(EditError::Parse("unexpected end of input".to_string())),
        }
    }

    fn parse_object(&mut self, start: usize) -> Result<Node, EditError> {
        self.pos += 1; // consume '{'
        let mut entries = Vec::new();
        loop {
            self.skip_trivia();
            match self.cur() {
                Some('}') => {
                    self.pos += 1;
                    return Ok(Node {
                        start,
                        end: self.pos,
                        kind: NodeKind::Object(entries),
                    });
                }
                Some('"') => {
                    let key = self.parse_string()?;
                    self.skip_trivia();
                    if self.cur() != Some(':') {
                        return Err(EditError::Parse(format!(
                            "expected ':' at byte {}",
                            self.pos
                        )));
                    }
                    self.pos += 1;
                    let value = self.parse_value()?;
                    entries.push(Entry { key, value });
                    self.skip_trivia();
                    match self.cur() {
                        Some(',') => {
                            self.pos += 1;
                            continue;
                        }
                        Some('}') => {
                            self.pos += 1;
                            return Ok(Node {
                                start,
                                end: self.pos,
                                kind: NodeKind::Object(entries),
                            });
                        }
                        other => {
                            return Err(EditError::Parse(format!(
                                "expected ',' or '}}', found {other:?} at byte {}",
                                self.pos
                            )));
                        }
                    }
                }
                other => {
                    return Err(EditError::Parse(format!(
                        "expected string key or '}}', found {other:?} at byte {}",
                        self.pos
                    )));
                }
            }
        }
    }

    fn parse_array(&mut self, start: usize) -> Result<Node, EditError> {
        self.pos += 1; // consume '['
        let mut items = Vec::new();
        loop {
            self.skip_trivia();
            match self.cur() {
                Some(']') => {
                    self.pos += 1;
                    return Ok(Node {
                        start,
                        end: self.pos,
                        kind: NodeKind::Array(items),
                    });
                }
                Some(_) => {
                    items.push(self.parse_value()?);
                    self.skip_trivia();
                    match self.cur() {
                        Some(',') => {
                            self.pos += 1;
                            continue;
                        }
                        Some(']') => {
                            self.pos += 1;
                            return Ok(Node {
                                start,
                                end: self.pos,
                                kind: NodeKind::Array(items),
                            });
                        }
                        other => {
                            return Err(EditError::Parse(format!(
                                "expected ',' or ']', found {other:?}"
                            )));
                        }
                    }
                }
                None => return Err(EditError::Parse("unterminated array".to_string())),
            }
        }
    }

    /// Parse a JSON string at the current quote and return its decoded value.
    fn parse_string(&mut self) -> Result<String, EditError> {
        let quote = self
            .cur()
            .ok_or_else(|| EditError::Parse("expected string".into()))?;
        if quote != '"' {
            return Err(EditError::Parse("expected opening quote".into()));
        }
        self.pos += 1;
        let mut decoded = String::new();
        loop {
            let c = self
                .cur()
                .ok_or_else(|| EditError::Parse("unterminated string".into()))?;
            match c {
                '"' => {
                    self.pos += 1;
                    return Ok(decoded);
                }
                '\\' => {
                    self.pos += 1;
                    let esc = self
                        .cur()
                        .ok_or_else(|| EditError::Parse("bad escape".into()))?;
                    match esc {
                        '"' => decoded.push('"'),
                        '\\' => decoded.push('\\'),
                        '/' => decoded.push('/'),
                        'b' => decoded.push('\u{0008}'),
                        'f' => decoded.push('\u{000C}'),
                        'n' => decoded.push('\n'),
                        'r' => decoded.push('\r'),
                        't' => decoded.push('\t'),
                        'u' => {
                            // Keep unicode escapes verbatim-ish: decode the
                            // common BMP case; surrogate pairs handled simply.
                            let hex_start = self.pos + 1;
                            if hex_start + 4 <= self.input.len() {
                                let hex = &self.input[hex_start..hex_start + 4];
                                if let Ok(code) = u32::from_str_radix(hex, 16) {
                                    decoded.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                                    self.pos += 4;
                                }
                            }
                        }
                        other => decoded.push(other),
                    }
                    self.advance_char(esc);
                }
                _ => {
                    decoded.push(c);
                    self.advance_char(c);
                }
            }
        }
    }
}

/// Leading whitespace (spaces/tabs) on the line containing byte `pos`.
fn line_indent(input: &str, pos: usize) -> &str {
    let line_start = input[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let bytes = input.as_bytes();
    let mut end = line_start;
    while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
        end += 1;
    }
    &input[line_start..end]
}

/// Detect a single indentation unit from the document.
fn detect_unit(input: &str) -> &'static str {
    if input.contains('\t') {
        // Tabs may coexist with spaces; prefer tab if any indented line uses it.
        for line in input.lines() {
            if line.starts_with('\t') {
                return "\t";
            }
        }
    }
    let mut min_spaces: Option<usize> = None;
    for line in input.lines() {
        let count = line.chars().take_while(|c| *c == ' ').count();
        if count > 0 {
            min_spaces = Some(match min_spaces {
                Some(prev) => prev.min(count),
                None => count,
            });
        }
    }
    match min_spaces {
        Some(n) if n >= 4 => "    ",
        Some(_) => "  ",
        None => "  ",
    }
}

fn json_quote_key(key: &str) -> String {
    serde_json::to_string(key).unwrap_or_else(|_| format!("\"{key}\""))
}

/// Render a chain of new object keys ending in a leaf JSON value.
///
/// `base_indent` is the indentation of the first key. Every nested level adds
/// one indentation unit. The returned string contains no leading/trailing
/// newline; the first line starts with `base_indent`.
fn render_chain(chain: &[String], leaf_json: &str, base_indent: &str, unit: &str) -> String {
    let n = chain.len();
    let mut lines = Vec::new();
    for (i, key) in chain.iter().enumerate() {
        let indent = format!("{base_indent}{}", unit.repeat(i));
        if i == n - 1 {
            lines.push(format!("{indent}{}: {}", json_quote_key(key), leaf_json));
        } else {
            lines.push(format!("{indent}{}: {{", json_quote_key(key)));
        }
    }
    for i in (0..n - 1).rev() {
        let indent = format!("{base_indent}{}", unit.repeat(i));
        lines.push(format!("{indent}}}"));
    }
    lines.join("\n")
}

/// Build the edit that sets `path` (object keys from root) to `value_json`.
///
/// Missing intermediate objects are created. The root must be an object.
pub fn plan_leaf_edit(
    input: &str,
    path: &[String],
    value_json: &str,
) -> Result<TextEdit, EditError> {
    if path.is_empty() {
        return Err(EditError::EmptyPath);
    }
    let mut parser = Parser::new(input);
    let root = parser.parse_root()?;
    if !matches!(root.kind, NodeKind::Object(_)) {
        return Err(EditError::InsertTargetNotObject);
    }

    // Walk as far as the path already exists.
    let mut current = &root;
    let mut depth = 0;
    while depth < path.len() {
        let segment = &path[depth];
        match current {
            Node {
                kind: NodeKind::Object(entries),
                ..
            } => {
                if let Some(entry) = entries.iter().find(|e| &e.key == segment) {
                    if depth == path.len() - 1 {
                        // Replace the existing leaf value.
                        return Ok(TextEdit {
                            start: entry.value.start,
                            end: entry.value.end,
                            replacement: value_json.to_string(),
                        });
                    }
                    current = &entry.value;
                    depth += 1;
                } else {
                    // `segment` is missing: create the remaining chain in the
                    // current object.
                    let chain = &path[depth..];
                    return insert_chain_into_object(current, input, chain, value_json);
                }
            }
            _ => return Err(EditError::NotObject(segment.clone())),
        }
    }
    // Unreachable: loop returns on final segment.
    Err(EditError::EmptyPath)
}

fn insert_chain_into_object(
    obj: &Node,
    input: &str,
    chain: &[String],
    leaf_json: &str,
) -> Result<TextEdit, EditError> {
    let NodeKind::Object(entries) = &obj.kind else {
        return Err(EditError::InsertTargetNotObject);
    };

    let unit = detect_unit(input);

    if entries.is_empty() {
        // Insert right after the opening brace.
        let brace = obj.start; // points at '{'
        let own_indent = line_indent(input, brace).to_string();
        let base_indent = format!("{own_indent}{unit}");
        let rendered = render_chain(chain, leaf_json, &base_indent, unit);
        return Ok(TextEdit {
            start: brace + 1,
            end: brace + 1,
            replacement: format!("\n{rendered}\n{own_indent}"),
        });
    }

    let first_key_pos = entries[0].value.start; // value start is on key line; close enough for indent
    let base_indent = line_indent(input, first_key_pos).to_string();
    let last_value_end = entries.last().expect("non-empty").value.end;

    // Look at characters after the last value to find an existing comma.
    let mut scan = last_value_end;
    while scan < input.len() {
        let c = input[scan..].chars().next().unwrap();
        if c.is_whitespace() {
            scan += c.len_utf8();
        } else if input[scan..].starts_with("//") {
            while scan < input.len() && input.as_bytes()[scan] != b'\n' {
                scan += 1;
            }
        } else if input[scan..].starts_with("/*") {
            scan += 2;
            while scan < input.len() && !input[scan..].starts_with("*/") {
                scan += 1;
            }
            if scan < input.len() {
                scan += 2;
            }
        } else {
            break;
        }
    }

    let rendered = render_chain(chain, leaf_json, &base_indent, unit);

    if scan < input.len() && input.as_bytes()[scan] == b',' {
        // Comma already present (possibly trailing): insert after it.
        let insert_at = scan + 1;
        Ok(TextEdit {
            start: insert_at,
            end: insert_at,
            replacement: format!("\n{rendered}"),
        })
    } else {
        // No comma: add one immediately after the last value, then the entry.
        Ok(TextEdit {
            start: last_value_end,
            end: last_value_end,
            replacement: format!(",\n{rendered}"),
        })
    }
}

/// Apply a sequence of non-overlapping edits to the original text.
pub fn apply_edits(input: &str, edits: &[TextEdit]) -> String {
    let mut ordered: Vec<&TextEdit> = edits.iter().collect();
    ordered.sort_by_key(|e| std::cmp::Reverse(e.start));
    let mut out = input.to_string();
    for edit in ordered {
        out.replace_range(edit.start..edit.end, &edit.replacement);
    }
    out
}

/// Convenience: apply a single leaf edit and return the new text.
pub fn set_leaf(input: &str, path: &[String], value_json: &str) -> Result<String, EditError> {
    let edit = plan_leaf_edit(input, path, value_json)?;
    Ok(apply_edits(input, &[edit]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASIC: &str = r#"{
  "provider": {
    "ollama": {
      "models": {
        "m:7b": {
          "name": "M",
          "limit": {
            "context": 8192,
            "output": 2048
          }
        }
      }
    }
  }
}
"#;

    #[test]
    fn replaces_existing_scalar_preserving_everything_else() {
        let path = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m:7b".into(),
            "limit".into(),
            "context".into(),
        ];
        let out = set_leaf(BASIC, &path, "16384").unwrap();
        assert!(out.contains("\"context\": 16384"));
        assert!(out.contains("\"output\": 2048"));
        assert!(!out.contains("//"));
        // Re-parseable.
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }

    #[test]
    fn inserts_missing_input_into_existing_limit() {
        let path = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m:7b".into(),
            "limit".into(),
            "input".into(),
        ];
        let out = set_leaf(BASIC, &path, "6144").unwrap();
        assert!(out.contains("\"input\": 6144"));
        // Ordering: input inserted after output (last entry).
        let out_pos = out.find("\"output\"").unwrap();
        let in_pos = out.find("\"input\"").unwrap();
        assert!(out_pos < in_pos);
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }

    #[test]
    fn creates_missing_limit_object() {
        let src = r#"{
  "provider": {
    "ollama": {
      "models": {
        "m:7b": {
          "name": "M"
        }
      }
    }
  }
}
"#;
        let path = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m:7b".into(),
            "limit".into(),
            "context".into(),
        ];
        let out = set_leaf(src, &path, "8192").unwrap();
        assert!(out.contains("\"limit\": {"));
        assert!(out.contains("\"context\": 8192"));
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }

    #[test]
    fn preserves_comments() {
        let src = r#"{
  // top comment
  "provider": {
    "ollama": {
      "models": {
        "m": {
          "limit": {
            "context": 4096 // inline comment
          }
        }
      }
    }
  }
}
"#;
        let path = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m".into(),
            "limit".into(),
            "context".into(),
        ];
        let out = set_leaf(src, &path, "8192").unwrap();
        assert!(out.contains("// top comment"));
        assert!(out.contains("// inline comment"));
        assert!(out.contains("8192 // inline comment"));
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }

    #[test]
    fn handles_trailing_comma_object() {
        let src = "{\n  \"a\": 1,\n}\n";
        let path = vec!["b".into()];
        let out = set_leaf(src, &path, "2").unwrap();
        assert!(out.contains("\"b\": 2"));
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }

    #[test]
    fn handles_empty_object() {
        let src = "{\n  \"limit\": {}\n}\n";
        let path = vec!["limit".into(), "context".into()];
        let out = set_leaf(src, &path, "1024").unwrap();
        assert!(out.contains("\"context\": 1024"));
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }

    #[test]
    fn sequential_edits_to_same_file_compose() {
        let src = r#"{"provider":{"ollama":{"models":{"m":{"name":"M"}}}}}"#;
        let p1 = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m".into(),
            "limit".into(),
            "context".into(),
        ];
        let p2 = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m".into(),
            "limit".into(),
            "input".into(),
        ];
        let p3 = vec![
            "provider".into(),
            "ollama".into(),
            "models".into(),
            "m".into(),
            "limit".into(),
            "output".into(),
        ];
        let mut current = src.to_string();
        for (p, v) in [(&p1, "8192"), (&p2, "6144"), (&p3, "2048")] {
            let edit = plan_leaf_edit(&current, p, v).unwrap();
            current = apply_edits(&current, &[edit]);
        }
        let value = crate::opencode::jsonc::parse_jsonc(&current).unwrap();
        assert_eq!(
            value["provider"]["ollama"]["models"]["m"]["limit"]["context"],
            8192
        );
        assert_eq!(
            value["provider"]["ollama"]["models"]["m"]["limit"]["input"],
            6144
        );
        assert_eq!(
            value["provider"]["ollama"]["models"]["m"]["limit"]["output"],
            2048
        );
    }

    #[test]
    fn tab_indented_file() {
        let src = "{\n\t\"provider\": {\n\t\t\"ollama\": {}\n\t}\n}\n";
        let path = vec!["provider".into(), "ollama".into(), "x".into()];
        let out = set_leaf(src, &path, "1").unwrap();
        // ollama key is at 2 tabs, so its child is at 3 tabs.
        assert!(out.contains("\n\t\t\t\"x\": 1"), "output was:\n{out}");
        crate::opencode::jsonc::parse_jsonc(&out).unwrap();
    }
}
