//! Diagnostics: the error format of SPEC.md section 18, as text and as JSON.

use crate::source::{Source, Span};

#[derive(Clone, Debug)]
pub struct Edit {
    pub span: Span,
    pub replace: String,
}

#[derive(Clone, Debug)]
pub struct Fix {
    pub description: String,
    pub safe: bool,
    pub edits: Vec<Edit>,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    pub label: String,
    pub related: Vec<(Span, String)>,
    pub fixes: Vec<Fix>,
}

impl Diagnostic {
    pub fn new(code: &'static str, message: impl Into<String>, span: Span, label: impl Into<String>) -> Diagnostic {
        Diagnostic { code, message: message.into(), span, label: label.into(), related: vec![], fixes: vec![] }
    }
    pub fn related(mut self, span: Span, note: impl Into<String>) -> Diagnostic {
        self.related.push((span, note.into()));
        self
    }
    pub fn fix(mut self, description: impl Into<String>, edits: Vec<Edit>) -> Diagnostic {
        self.fixes.push(Fix { description: description.into(), safe: true, edits });
        self
    }
    pub fn suggestion(mut self, description: impl Into<String>, edits: Vec<Edit>) -> Diagnostic {
        self.fixes.push(Fix { description: description.into(), safe: false, edits });
        self
    }
}

pub fn edit(span: Span, replace: impl Into<String>) -> Edit {
    Edit { span, replace: replace.into() }
}

/// Line, start column and exclusive end column of a span, clamped to its first line.
fn line_cols(src: &Source, span: Span) -> (usize, usize, usize) {
    let (line, col) = src.line_col(span.lo);
    let (end_line, end_col) = src.line_col(span.hi);
    let end_col = if end_line == line {
        end_col
    } else {
        src.line_text(line).chars().count() + 1
    };
    (line, col, end_col.max(col))
}

pub fn render_text(src: &Source, d: &Diagnostic) -> String {
    let mut out = String::new();
    out.push_str(&format!("error[{}]: {}\n", d.code, d.message));
    let (pline, pcol, pend) = line_cols(src, d.span);

    // Every span to show, in line order; the primary span first on a shared line.
    let mut marks: Vec<(usize, usize, usize, char, &str)> = vec![(pline, pcol, pend, '^', d.label.as_str())];
    for (span, note) in &d.related {
        let (l, c, e) = line_cols(src, *span);
        marks.push((l, c, e, '-', note.as_str()));
    }
    let mut lines: Vec<usize> = marks.iter().map(|m| m.0).collect();
    lines.sort();
    lines.dedup();
    let width = lines.iter().map(|l| l.to_string().len()).max().unwrap_or(1);

    out.push_str(&format!("{}--> {}:{}:{}\n", " ".repeat(width + 1), src.path, pline, pcol));
    out.push_str(&format!("{}|\n", " ".repeat(width + 2)));
    for line in &lines {
        let text = src.line_text(*line);
        out.push_str(&format!(" {:>width$} | {}\n", line, text, width = width));
        for (_, col, end, ch, label) in marks.iter().filter(|m| m.0 == *line) {
            let prefix: String = text
                .chars()
                .take(col - 1)
                .map(|c| if c == '\t' { '\t' } else { ' ' })
                .collect();
            let count = (end - col).max(1);
            let mut marker = format!(" {:>width$} | {}{}", "", prefix, ch.to_string().repeat(count), width = width);
            if !label.is_empty() {
                marker.push(' ');
                marker.push_str(label);
            }
            out.push_str(&marker);
            out.push('\n');
        }
    }
    match d.fixes.len() {
        0 => {}
        1 => {
            let f = &d.fixes[0];
            let head = if f.safe { "fix" } else { "suggestion" };
            out.push_str(&format!("{}: {}\n", head, f.description));
        }
        _ => {
            out.push_str("suggestions (choose one):\n");
            for (i, f) in d.fixes.iter().enumerate() {
                out.push_str(&format!("  {}. {}\n", i + 1, f.description));
            }
        }
    }
    out
}

pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn render_json(src: &Source, d: &Diagnostic) -> String {
    let file = json_string(&src.path);
    let (line, col, end_col) = line_cols(src, d.span);
    let related: Vec<String> = d
        .related
        .iter()
        .map(|(span, note)| {
            let (l, c, e) = line_cols(src, *span);
            format!(
                "{{\"file\":{},\"line\":{},\"col\":{},\"end_col\":{},\"note\":{}}}",
                file,
                l,
                c,
                e,
                json_string(note)
            )
        })
        .collect();
    let fixes: Vec<String> = d
        .fixes
        .iter()
        .map(|f| {
            let edits: Vec<String> = f
                .edits
                .iter()
                .map(|e| {
                    let (l, c, ec) = line_cols(src, e.span);
                    format!(
                        "{{\"file\":{},\"line\":{},\"col\":{},\"end_col\":{},\"replace\":{}}}",
                        file,
                        l,
                        c,
                        ec,
                        json_string(&e.replace)
                    )
                })
                .collect();
            format!(
                "{{\"description\":{},\"confidence\":{},\"edits\":[{}]}}",
                json_string(&f.description),
                if f.safe { "\"safe\"" } else { "\"suggestion\"" },
                edits.join(",")
            )
        })
        .collect();
    format!(
        "{{\"code\":{},\"severity\":\"error\",\"message\":{},\"file\":{},\"span\":{{\"line\":{},\"col\":{},\"end_col\":{}}},\"label\":{},\"source_line\":{},\"related\":[{}],\"fixes\":[{}]}}",
        json_string(d.code),
        json_string(&d.message),
        file,
        line,
        col,
        end_col,
        json_string(&d.label),
        json_string(src.line_text(line)),
        related.join(","),
        fixes.join(",")
    )
}

/// Sorts diagnostics by position and removes exact duplicates, so output is deterministic.
pub fn normalize(diags: &mut Vec<Diagnostic>) {
    diags.sort_by(|a, b| (a.span.lo, a.code).cmp(&(b.span.lo, b.code)));
    diags.dedup_by(|a, b| a.span == b.span && a.code == b.code && a.message == b.message);
}

/// Levenshtein distance, used to suggest a similar name.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}
