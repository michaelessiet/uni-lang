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
    /// A warning (a `W` code): shown like an error, but the program still builds.
    pub warning: bool,
}

impl Diagnostic {
    pub fn new(code: &'static str, message: impl Into<String>, span: Span, label: impl Into<String>) -> Diagnostic {
        Diagnostic { code, message: message.into(), span, label: label.into(), related: vec![], fixes: vec![], warning: false }
    }
    pub fn warning(code: &'static str, message: impl Into<String>, span: Span, label: impl Into<String>) -> Diagnostic {
        Diagnostic { warning: true, ..Diagnostic::new(code, message, span, label) }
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
    let end_col = if end_line == line && src.file_index(span.hi) == src.file_index(span.lo) {
        end_col
    } else {
        src.line_text_at(span.lo).chars().count() + 1
    };
    (line, col, end_col.max(col))
}

/// The message as text, with colors when `p` has them: the error in red, the frame in blue.
pub fn render(src: &Source, d: &Diagnostic, p: &crate::ui::Paint) -> String {
    let mut out = String::new();
    let head = if d.warning { p.bold_yellow(&format!("warning[{}]", d.code)) } else { p.bold_red(&format!("error[{}]", d.code)) };
    out.push_str(&format!("{}{}\n", head, p.bold(&format!(": {}", d.message))));
    // Every span to show, by file and then in line order; the primary span's file first.
    // (global line, file, local line, col, end, marker, label)
    let mut marks: Vec<(usize, usize, usize, usize, usize, char, &str)> = vec![];
    let (pline, pcol, pend) = line_cols(src, d.span);
    let pfile = src.file_index(d.span.lo);
    marks.push((src.global_line(d.span.lo), pfile, pline, pcol, pend, '^', d.label.as_str()));
    for (span, note) in &d.related {
        let (l, c, e) = line_cols(src, *span);
        marks.push((src.global_line(span.lo), src.file_index(span.lo), l, c, e, '-', note.as_str()));
    }
    let mut files: Vec<usize> = vec![pfile];
    for m in &marks {
        if !files.contains(&m.1) {
            files.push(m.1);
        }
    }
    let width = marks.iter().map(|m| m.2.to_string().len()).max().unwrap_or(1);
    for (fi, file) in files.iter().enumerate() {
        let mut lines: Vec<(usize, usize)> = marks.iter().filter(|m| m.1 == *file).map(|m| (m.0, m.2)).collect();
        lines.sort();
        lines.dedup();
        let (first_line, first_col) = if fi == 0 {
            (pline, pcol)
        } else {
            let m = marks.iter().filter(|m| m.1 == *file).min_by_key(|m| m.0).unwrap();
            (m.2, m.3)
        };
        if fi > 0 {
            out.push_str(&format!("{}{}\n", " ".repeat(width + 2), p.blue("|")));
        }
        out.push_str(&format!("{}{} {}:{}:{}\n", " ".repeat(width + 1), p.blue("-->"), src.files[*file].path, first_line, first_col));
        out.push_str(&format!("{}{}\n", " ".repeat(width + 2), p.blue("|")));
        for (gline, line) in &lines {
            let text = src.global_line_text(*gline);
            // Not the room `uni dev` leaves after a function (`Source::pad_last_file`).
            out.push_str(&format!(" {} {}\n", p.blue(&format!("{:>width$} |", line, width = width)), text.trim_end_matches(' ')));
            for (_, _, _, col, end, ch, label) in marks.iter().filter(|m| m.0 == *gline) {
                let prefix: String = text
                    .chars()
                    .take(col - 1)
                    .map(|c| if c == '\t' { '\t' } else { ' ' })
                    .collect();
                let count = (end - col).max(1);
                // The primary span in red, related ones in blue.
                let mut mark = ch.to_string().repeat(count);
                if !label.is_empty() {
                    mark.push(' ');
                    mark.push_str(label);
                }
                let mark = match (*ch == '^', d.warning) {
                    (true, false) => p.bold_red(&mark),
                    (true, true) => p.bold_yellow(&mark),
                    _ => p.blue(&mark),
                };
                out.push_str(&format!(" {} {}{}\n", p.blue(&format!("{:>width$} |", "", width = width)), prefix, mark));
            }
        }
    }
    match d.fixes.len() {
        0 => {}
        1 => {
            let f = &d.fixes[0];
            let head = if f.safe { "fix" } else { "suggestion" };
            out.push_str(&format!("{}{}\n", p.bold_green(head), p.bold(&format!(": {}", f.description))));
        }
        _ => {
            out.push_str(&format!("{}\n", p.bold_green("suggestions (choose one):")));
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
    let file = json_string(src.path_of(d.span.lo));
    let file_of = |span: Span| json_string(src.path_of(span.lo));
    let (line, col, end_col) = line_cols(src, d.span);
    let related: Vec<String> = d
        .related
        .iter()
        .map(|(span, note)| {
            let (l, c, e) = line_cols(src, *span);
            format!(
                "{{\"file\":{},\"line\":{},\"col\":{},\"end_col\":{},\"note\":{}}}",
                file_of(*span),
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
                        file_of(e.span),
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
        "{{\"code\":{},\"severity\":{},\"message\":{},\"file\":{},\"span\":{{\"line\":{},\"col\":{},\"end_col\":{}}},\"label\":{},\"source_line\":{},\"related\":[{}],\"fixes\":[{}]}}",
        json_string(d.code),
        if d.warning { "\"warning\"" } else { "\"error\"" },
        json_string(&d.message),
        file,
        line,
        col,
        end_col,
        json_string(&d.label),
        json_string(src.line_text_at(d.span.lo)),
        related.join(","),
        fixes.join(",")
    )
}

/// Sorts diagnostics by position and removes exact duplicates, so output is deterministic.
pub fn normalize(diags: &mut Vec<Diagnostic>) {
    diags.sort_by(|a, b| (a.span.lo, a.code).cmp(&(b.span.lo, b.code)));
    diags.dedup_by(|a, b| a.span == b.span && a.code == b.code && a.message == b.message);
}

/// Edit distance, counting a swap of two neighbouring letters as one edit, used to suggest a
/// similar name.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}
