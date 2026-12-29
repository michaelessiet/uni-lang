//! Source files, byte spans and line/column conversion.
//!
//! A program's files are held as one text, each starting on a new line, so a span is a plain
//! pair of offsets wherever it comes from; lookups find the file an offset belongs to.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
}

impl Span {
    pub fn new(lo: usize, hi: usize) -> Span {
        Span { lo: lo as u32, hi: hi as u32 }
    }
    pub fn to(self, other: Span) -> Span {
        Span { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }
    pub fn empty_at(offset: u32) -> Span {
        Span { lo: offset, hi: offset }
    }
}

pub struct SourceFile {
    pub path: String,
    /// Where the file's text starts in the combined text, and its length.
    pub base: usize,
    pub len: usize,
    /// The combined text's line index of the file's first line.
    first_line: usize,
    /// Under `uni dev`, spaces left after each function's body so that it can grow without
    /// moving what follows (`modules::DEV_ROOM`): where each run starts in the file's text,
    /// and how long it is. They are not in the file.
    pub pads: Vec<(usize, usize)>,
}

pub struct Source {
    /// The entry file's path.
    pub path: String,
    pub text: String,
    line_starts: Vec<usize>,
    pub files: Vec<SourceFile>,
}

impl Source {
    pub fn new(path: String, text: String) -> Source {
        let mut s = Source { path: path.clone(), text: String::new(), line_starts: vec![0], files: vec![] };
        s.add_file(path, &text);
        s
    }

    /// Appends a file; returns the range of its text in the combined text.
    pub fn add_file(&mut self, path: String, text: &str) -> (usize, usize) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
            self.line_starts.push(self.text.len());
        }
        let base = self.text.len();
        let first_line = self.line_starts.len() - 1;
        self.text.push_str(text);
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                self.line_starts.push(base + i + 1);
            }
        }
        self.files.push(SourceFile { path, base, len: text.len(), first_line, pads: vec![] });
        (base, base + text.len())
    }

    /// Leaves `room` spaces at each of the offsets `at`, in order, in the last file added:
    /// room for the function bodies that end there to grow (`uni dev`). The file's new end.
    pub fn pad_last_file(&mut self, at: &[usize], room: usize) -> usize {
        let i = self.files.len() - 1;
        let (lo, len) = (self.files[i].base, self.files[i].len);
        let tail = self.text.split_off(lo);
        let mut prev = 0;
        let mut pads = vec![];
        for &a in at {
            let a = a - lo;
            self.text.push_str(&tail[prev..a]);
            pads.push((self.text.len() - lo, room));
            self.text.extend(std::iter::repeat(' ').take(room));
            prev = a;
        }
        self.text.push_str(&tail[prev..]);
        self.line_starts.retain(|&s| s <= lo);
        for (k, b) in self.text[lo..].bytes().enumerate() {
            if b == b'\n' {
                self.line_starts.push(lo + k + 1);
            }
        }
        let f = &mut self.files[i];
        f.len = len + at.len() * room;
        f.pads = pads;
        lo + f.len
    }

    /// File `i`'s text as it is in the file: without the room `pad_last_file` left in it.
    pub fn file_text(&self, i: usize) -> String {
        let f = &self.files[i];
        let t = &self.text[f.base..f.base + f.len];
        let mut out = String::with_capacity(t.len());
        let mut prev = 0;
        for &(at, n) in &f.pads {
            out.push_str(&t[prev..at]);
            prev = at + n;
        }
        out.push_str(&t[prev..]);
        out
    }

    /// Leaves `room` spaces after the last file, so a longer version of it can take their
    /// place without moving the files after it (the language server keeps the parsed files
    /// that did not change, whose spans hold their offsets).
    pub fn leave_room(&mut self, room: usize) {
        self.text.extend(std::iter::repeat(' ').take(room));
    }

    /// The same files with file `i`'s text replaced by `text`, with the room in it at `pads`,
    /// which must fit in the room left after it (`leave_room`): every other file keeps its
    /// offsets. `None` if it does not fit.
    pub fn with_file_text(&self, i: usize, text: &str, pads: Vec<(usize, usize)>) -> Option<Source> {
        let f = &self.files[i];
        let end = self.files.get(i + 1).map(|g| g.base).unwrap_or(self.text.len());
        // The room is spaces, and a line break before the next file.
        let room = end - f.base;
        if text.len() + 1 > room || !self.text[..end].ends_with('\n') && i + 1 < self.files.len() {
            return None;
        }
        let mut out = String::with_capacity(self.text.len());
        out.push_str(&self.text[..f.base]);
        out.push_str(text);
        let fill = room - text.len();
        if i + 1 < self.files.len() {
            out.extend(std::iter::repeat(' ').take(fill - 1));
            out.push('\n');
        } else {
            out.extend(std::iter::repeat(' ').take(fill));
        }
        out.push_str(&self.text[end..]);
        // Only the lines of file `i` move.
        let before = self.line_starts.partition_point(|&s| s <= f.base);
        let after = self.line_starts.partition_point(|&s| s <= end);
        let mut line_starts = Vec::with_capacity(self.line_starts.len() + 64);
        line_starts.extend_from_slice(&self.line_starts[..before]);
        line_starts.extend(out.as_bytes()[f.base..end].iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(k, _)| f.base + k + 1).filter(|&s| s <= end && s > f.base));
        line_starts.extend_from_slice(&self.line_starts[after..]);
        let files = self
            .files
            .iter()
            .enumerate()
            .map(|(k, g)| SourceFile {
                path: g.path.clone(),
                base: g.base,
                len: if k == i { text.len() } else { g.len },
                first_line: line_starts.partition_point(|&s| s <= g.base) - 1,
                pads: if k == i { pads.clone() } else { g.pads.clone() },
            })
            .collect();
        Some(Source { path: self.path.clone(), text: out, line_starts, files })
    }

    /// The file an offset belongs to.
    pub fn file_index(&self, offset: u32) -> usize {
        // Files are in the order of their offsets.
        let o = offset as usize;
        self.files.partition_point(|f| f.base <= o).saturating_sub(1)
    }

    pub fn path_of(&self, offset: u32) -> &str {
        &self.files[self.file_index(offset)].path
    }

    /// The line of the combined text an offset is on, counted from 0.
    pub fn global_line(&self, offset: u32) -> usize {
        let offset = (offset as usize).min(self.text.len());
        match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    /// 1-based line within its file and 1-based column counted in characters.
    pub fn line_col(&self, offset: u32) -> (usize, usize) {
        let offset = (offset as usize).min(self.text.len());
        let line = self.global_line(offset as u32);
        let start = self.line_starts[line];
        let col = self.text[start..offset].chars().count() + 1;
        let f = &self.files[self.file_index(offset as u32)];
        (line - f.first_line + 1, col)
    }

    /// The text of a line of the combined text.
    pub fn global_line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line];
        let end = self.text[start..].find('\n').map(|i| start + i).unwrap_or(self.text.len());
        self.text[start..end].trim_end_matches('\r')
    }

    /// The text of the line `offset` is on.
    pub fn line_text_at(&self, offset: u32) -> &str {
        self.global_line_text(self.global_line(offset))
    }

    pub fn slice(&self, span: Span) -> &str {
        &self.text[span.lo as usize..span.hi as usize]
    }

    /// The expression at `span` with `suffix` written after it, and the edits that write it: in
    /// parentheses where the suffix would else go to the last part of the expression alone.
    pub fn with_suffix(&self, span: Span, suffix: &str) -> (String, Vec<crate::diag::Edit>) {
        let text = self.slice(span);
        let end = Span::empty_at(span.hi);
        if crate::parser::needs_parens(text, suffix) {
            return (format!("({}){}", text, suffix), vec![crate::diag::edit(Span::empty_at(span.lo), "("), crate::diag::edit(end, format!("){}", suffix))]);
        }
        (format!("{}{}", text, suffix), vec![crate::diag::edit(end, suffix)])
    }
}
