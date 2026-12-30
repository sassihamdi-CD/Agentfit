//! Minimal line-based unified diff used in dry-run previews.
//!
//! Configuration files are small, so a straightforward LCS table is fine.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Equal,
    Delete,
    Insert,
}

#[derive(Debug, Clone)]
struct DiffLine<'a> {
    op: Op,
    old_no: Option<usize>,
    new_no: Option<usize>,
    text: &'a str,
}

/// Produce a unified diff. Returns an empty string when inputs are identical.
pub fn unified_diff(old: &str, new: &str, context: usize) -> String {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    if old_lines == new_lines {
        return String::new();
    }

    let ops = lcs_ops(&old_lines, &new_lines);
    let mut lines: Vec<DiffLine> = Vec::with_capacity(ops.len());
    let (mut old_no, mut new_no) = (1usize, 1usize);
    for (op, oi, ni) in ops {
        match op {
            Op::Equal => {
                lines.push(DiffLine {
                    op,
                    old_no: Some(old_no),
                    new_no: Some(new_no),
                    text: old_lines[oi],
                });
                old_no += 1;
                new_no += 1;
            }
            Op::Delete => {
                lines.push(DiffLine {
                    op,
                    old_no: Some(old_no),
                    new_no: None,
                    text: old_lines[oi],
                });
                old_no += 1;
            }
            Op::Insert => {
                lines.push(DiffLine {
                    op,
                    old_no: None,
                    new_no: Some(new_no),
                    text: new_lines[ni],
                });
                new_no += 1;
            }
        }
    }

    // Find indices of changed lines.
    let changed: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.op != Op::Equal)
        .map(|(i, _)| i)
        .collect();
    if changed.is_empty() {
        return String::new();
    }

    // Build hunk ranges [start, end) over `lines`, merging nearby changes.
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    let mut start = changed[0].saturating_sub(context);
    let mut end = (changed[0] + context + 1).min(lines.len());
    for &idx in &changed[1..] {
        let h_start = idx.saturating_sub(context);
        let h_end = (idx + context + 1).min(lines.len());
        if h_start <= end {
            end = h_end;
        } else {
            hunks.push((start, end));
            start = h_start;
            end = h_end;
        }
    }
    hunks.push((start, end));

    let mut out = String::new();
    for (hstart, hend) in hunks {
        let hunk_lines = &lines[hstart..hend];
        let old_start = hunk_lines.iter().find_map(|l| l.old_no).unwrap_or(0);
        let new_start = hunk_lines.iter().find_map(|l| l.new_no).unwrap_or(0);
        let old_count = hunk_lines.iter().filter(|l| l.old_no.is_some()).count();
        let new_count = hunk_lines.iter().filter(|l| l.new_no.is_some()).count();
        out.push_str(&format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
        ));
        for line in hunk_lines {
            let prefix = match line.op {
                Op::Equal => ' ',
                Op::Delete => '-',
                Op::Insert => '+',
            };
            out.push(prefix);
            out.push_str(line.text);
            out.push('\n');
        }
    }
    out
}

/// Compute the LCS operation sequence. Each item is (op, old_index, new_index).
fn lcs_ops<'a>(old: &'a [&str], new: &'a [&str]) -> Vec<(Op, usize, usize)> {
    let n = old.len();
    let m = new.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old[i] == new[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut ops = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] {
            ops.push((Op::Equal, i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push((Op::Delete, i, j));
            i += 1;
        } else {
            ops.push((Op::Insert, i, j));
            j += 1;
        }
    }
    while i < n {
        ops.push((Op::Delete, i, j));
        i += 1;
    }
    while j < m {
        ops.push((Op::Insert, i, j));
        j += 1;
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_for_identical() {
        assert_eq!(unified_diff("a\n", "a\n", 3), "");
    }

    #[test]
    fn shows_replacement_with_context() {
        let old = "{\n  \"a\": 1,\n  \"b\": 2\n}\n";
        let new = "{\n  \"a\": 1,\n  \"b\": 3\n}\n";
        let diff = unified_diff(old, new, 1);
        assert!(diff.contains("-  \"b\": 2"));
        assert!(diff.contains("+  \"b\": 3"));
        assert!(diff.contains("@@"));
    }

    #[test]
    fn shows_insertion() {
        let old = "{\n  \"a\": 1\n}\n";
        let new = "{\n  \"a\": 1,\n  \"b\": 2\n}\n";
        let diff = unified_diff(old, new, 0);
        assert!(diff.contains("+  \"b\": 2"));
        assert!(diff.contains("-  \"a\": 1") || diff.contains("+  \"a\": 1,"));
    }
}
