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
        self.files.push(SourceFile { path, base, len: text.len(), first_line });
        (base, base + text.len())
    }

    /// Leaves `room` spaces after the last file, so a longer version of it can take their
    /// place without moving the files after it (the language server keeps the parsed files
    /// that did not change, whose spans hold their offsets).
    pub fn leave_room(&mut self, room: usize) {
        self.text.extend(std::iter::repeat(' ').take(room));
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
}
