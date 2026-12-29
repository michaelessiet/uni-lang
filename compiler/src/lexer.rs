//! The lexer: source text to tokens, including the newline rules of SPEC.md section 3.

use crate::diag::Diagnostic;
use crate::source::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct FmtSpec {
    pub left: bool,
    pub zero: bool,
    pub width: Option<u32>,
    pub precision: Option<u32>,
    pub hex: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RawPart {
    Lit(String),
    /// Byte range of the interpolated expression, and its format spec.
    Expr { lo: usize, hi: usize, spec: Option<FmtSpec> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(String),
    Float(String),
    Str(Vec<RawPart>),
    CStr(String),
    Char(u32),
    // keywords
    Any, As, Assert, Async, Await, Break, Const, Continue, Defer, Else, Enum, Extern, False, Fn, For, If,
    Implements, Import, In, Interface, Match, Mut, Null, Own, Pub, Return, SelfKw, Shared, Struct, Test, True,
    Type, Unsafe, Var, Void, Weak, While,
    // punctuation
    LParen, RParen, LBracket, RBracket, LBrace, RBrace, Comma, Dot, DotDot, DotDotEq, Colon, Semi, At,
    Plus, Minus, Star, Slash, Percent, PlusPct, MinusPct, StarPct,
    Eq, EqEq, Ne, Lt, Le, Shl, Gt, FatArrow, Bang, Question, QQ, AndAnd, OrOr, Amp, Pipe, Caret, Tilde,
    PlusEq, MinusEq, StarEq, SlashEq, PercentEq, AmpEq, PipeEq, CaretEq, ShlEq,
    Newline,
    /// `// ...`, kept only when lexing for the formatter.
    Comment,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

fn keyword(s: &str) -> Option<Tok> {
    Some(match s {
        "any" => Tok::Any,
        "as" => Tok::As,
        "assert" => Tok::Assert,
        "async" => Tok::Async,
        "await" => Tok::Await,
        "break" => Tok::Break,
        "const" => Tok::Const,
        "continue" => Tok::Continue,
        "defer" => Tok::Defer,
        "else" => Tok::Else,
        "enum" => Tok::Enum,
        "extern" => Tok::Extern,
        "false" => Tok::False,
        "fn" => Tok::Fn,
        "for" => Tok::For,
        "if" => Tok::If,
        "implements" => Tok::Implements,
        "import" => Tok::Import,
        "in" => Tok::In,
        "interface" => Tok::Interface,
        "match" => Tok::Match,
        "mut" => Tok::Mut,
        "null" => Tok::Null,
        "own" => Tok::Own,
        // `export` is another spelling of `pub`.
        "pub" | "export" => Tok::Pub,
        "return" => Tok::Return,
        "self" => Tok::SelfKw,
        "shared" => Tok::Shared,
        "struct" => Tok::Struct,
        "test" => Tok::Test,
        "true" => Tok::True,
        "type" => Tok::Type,
        "unsafe" => Tok::Unsafe,
        "var" => Tok::Var,
        "void" => Tok::Void,
        "weak" => Tok::Weak,
        "while" => Tok::While,
        _ => return None,
    })
}

pub fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident(s) => format!("`{}`", s),
        Tok::Int(s) | Tok::Float(s) => format!("`{}`", s),
        Tok::Str(_) => "a string".into(),
        Tok::CStr(_) => "a C string".into(),
        Tok::Char(_) => "a character".into(),
        Tok::Newline => "the end of the line".into(),
        Tok::Comment => "a comment".into(),
        Tok::Eof => "the end of the file".into(),
        other => format!("`{}`", token_text(other)),
    }
}

pub fn token_text(t: &Tok) -> &'static str {
    match t {
        Tok::Any => "any",
        Tok::As => "as",
        Tok::Assert => "assert",
        Tok::Async => "async",
        Tok::Await => "await",
        Tok::Break => "break",
        Tok::Const => "const",
        Tok::Continue => "continue",
        Tok::Defer => "defer",
        Tok::Else => "else",
        Tok::Enum => "enum",
        Tok::Extern => "extern",
        Tok::False => "false",
        Tok::Fn => "fn",
        Tok::For => "for",
        Tok::If => "if",
        Tok::Implements => "implements",
        Tok::Import => "import",
        Tok::In => "in",
        Tok::Interface => "interface",
        Tok::Match => "match",
        Tok::Mut => "mut",
        Tok::Null => "null",
        Tok::Own => "own",
        Tok::Pub => "pub",
        Tok::Return => "return",
        Tok::SelfKw => "self",
        Tok::Shared => "shared",
        Tok::Struct => "struct",
        Tok::Test => "test",
        Tok::True => "true",
        Tok::Type => "type",
        Tok::Unsafe => "unsafe",
        Tok::Var => "var",
        Tok::Void => "void",
        Tok::Weak => "weak",
        Tok::While => "while",
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::LBracket => "[",
        Tok::RBracket => "]",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        Tok::Comma => ",",
        Tok::Dot => ".",
        Tok::DotDot => "..",
        Tok::DotDotEq => "..=",
        Tok::Colon => ":",
        Tok::Semi => ";",
        Tok::At => "@",
        Tok::Plus => "+",
        Tok::Minus => "-",
        Tok::Star => "*",
        Tok::Slash => "/",
        Tok::Percent => "%",
        Tok::PlusPct => "+%",
        Tok::MinusPct => "-%",
        Tok::StarPct => "*%",
        Tok::Eq => "=",
        Tok::EqEq => "==",
        Tok::Ne => "!=",
        Tok::Lt => "<",
        Tok::Le => "<=",
        Tok::Shl => "<<",
        Tok::Gt => ">",
        Tok::FatArrow => "=>",
        Tok::Bang => "!",
        Tok::Question => "?",
        Tok::QQ => "??",
        Tok::AndAnd => "&&",
        Tok::OrOr => "||",
        Tok::Amp => "&",
        Tok::Pipe => "|",
        Tok::Caret => "^",
        Tok::Tilde => "~",
        Tok::PlusEq => "+=",
        Tok::MinusEq => "-=",
        Tok::StarEq => "*=",
        Tok::SlashEq => "/=",
        Tok::PercentEq => "%=",
        Tok::AmpEq => "&=",
        Tok::PipeEq => "|=",
        Tok::CaretEq => "^=",
        Tok::ShlEq => "<<=",
        _ => "?",
    }
}

/// A line ending with one of these continues on the next line.
fn continues_line(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Plus
            | Tok::Minus
            | Tok::Star
            | Tok::Slash
            | Tok::Percent
            | Tok::PlusPct
            | Tok::MinusPct
            | Tok::StarPct
            | Tok::Eq
            | Tok::EqEq
            | Tok::Ne
            | Tok::Lt
            | Tok::Le
            | Tok::Shl
            | Tok::FatArrow
            | Tok::QQ
            | Tok::AndAnd
            | Tok::OrOr
            | Tok::Amp
            | Tok::Pipe
            | Tok::Caret
            | Tok::PlusEq
            | Tok::MinusEq
            | Tok::StarEq
            | Tok::SlashEq
            | Tok::PercentEq
            | Tok::AmpEq
            | Tok::PipeEq
            | Tok::CaretEq
            | Tok::ShlEq
            | Tok::Comma
            | Tok::Dot
            | Tok::DotDot
            | Tok::DotDotEq
            | Tok::Colon
            | Tok::As
    )
}

/// A line starting with one of these continues the previous line.
fn continues_previous(t: &Tok) -> bool {
    matches!(t, Tok::Dot | Tok::QQ | Tok::AndAnd | Tok::OrOr)
}

pub struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    end: usize,
    brackets: Vec<char>,
    tokens: Vec<Token>,
    comments: bool,
    /// Errors after which lexing went on: the layout of a multi-line string.
    soft: Vec<Diagnostic>,
}

/// Every token of `src` with comments, and without newline tokens: for the formatter, which
/// takes the text of each token from its span.
pub fn lex_for_format(src: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut lx = Lexer { src, pos: 0, end: src.len(), brackets: vec![], tokens: vec![], comments: true, soft: vec![] };
    // A badly laid out multi-line string is still one token, kept as written. One that never
    // ends takes the rest of the file, which formatting would change each time.
    lx.run()?;
    if let Some(d) = lx.soft.iter().find(|d| d.message.starts_with("unterminated")) {
        return Err(d.clone());
    }
    Ok(lx.tokens.into_iter().filter(|t| t.tok != Tok::Newline).collect())
}

/// Whether a line ending in `t` goes on to the next line (a comma only inside brackets).
pub fn ends_incomplete(t: &Tok) -> bool {
    continues_line(t) && *t != Tok::Comma
}

pub fn starts_continuation(t: &Tok) -> bool {
    continues_previous(t)
}

/// Lexes `src[lo..hi]`. Inside an interpolation newlines are never significant.
pub fn lex_range(src: &str, lo: usize, hi: usize, nested: bool) -> Result<Vec<Token>, Diagnostic> {
    let (toks, soft) = lex_range_recovering(src, lo, hi, nested)?;
    match soft.into_iter().next() {
        Some(d) => Err(d),
        None => Ok(toks),
    }
}

/// Like `lex_range`, but the errors after which the tokens still make sense are returned
/// beside them.
pub fn lex_range_recovering(src: &str, lo: usize, hi: usize, nested: bool) -> Result<(Vec<Token>, Vec<Diagnostic>), Diagnostic> {
    let mut lx = Lexer { src, pos: lo, end: hi, brackets: if nested { vec!['('] } else { vec![] }, tokens: vec![], comments: false, soft: vec![] };
    lx.run()?;
    Ok((cleanup_newlines(lx.tokens, hi), lx.soft))
}

fn cleanup_newlines(tokens: Vec<Token>, end: usize) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let n = tokens.len();
    for i in 0..n {
        let t = &tokens[i];
        if t.tok == Tok::Newline {
            let prev = out.last();
            // `p.*` ends an expression even though `*` is also an operator.
            let deref = out.len() >= 2 && out[out.len() - 1].tok == Tok::Star && out[out.len() - 2].tok == Tok::Dot;
            if prev.is_none() || prev.map(|p| p.tok == Tok::Newline || (continues_line(&p.tok) && !deref)).unwrap_or(false) {
                continue;
            }
            // Look past further newlines for a token that continues this line.
            let mut j = i + 1;
            while j < n && tokens[j].tok == Tok::Newline {
                j += 1;
            }
            if j < n && continues_previous(&tokens[j].tok) {
                continue;
            }
        }
        out.push(t.clone());
    }
    out.push(Token { tok: Tok::Eof, span: Span::new(end, end) });
    out
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}
fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl<'a> Lexer<'a> {
    fn next_line_starts_statement(&self) -> bool {
        let rest = self.src[self.pos..self.end].trim_start_matches([' ', '\t']);
        let word: &str = &rest[..rest.find(|c: char| !is_ident_char(c)).unwrap_or(rest.len())];
        let after = rest[word.len()..].trim_start_matches(' ');
        matches!(word, "pub" | "export" | "fn" | "struct" | "enum" | "import" | "test" | "interface" | "const" | "var" | "return" | "for" | "while" | "break" | "continue" | "defer")
            && !after.starts_with(':')
            && !(word == "fn" && after.starts_with('('))
    }

    fn peek(&self) -> Option<char> {
        if self.pos >= self.end {
            None
        } else {
            self.src[self.pos..self.end].chars().next()
        }
    }
    fn peek_at(&self, n: usize) -> Option<char> {
        if self.pos >= self.end {
            return None;
        }
        self.src[self.pos..self.end].chars().nth(n)
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }
    fn push(&mut self, tok: Tok, lo: usize) {
        self.tokens.push(Token { tok, span: Span::new(lo, self.pos) });
    }
    fn err(&self, lo: usize, hi: usize, msg: &str, label: &str) -> Diagnostic {
        Diagnostic::new("E0001", msg, Span::new(lo, hi), label)
    }

    fn run(&mut self) -> Result<(), Diagnostic> {
        while let Some(c) = self.peek() {
            let lo = self.pos;
            match c {
                '\n' => {
                    self.bump();
                    // A line that starts a declaration or a statement cannot be inside
                    // parentheses: one was left open by mistake. Forgetting it here keeps
                    // the mistake to its own line instead of joining up the rest of the file.
                    if matches!(self.brackets.last(), Some('(') | Some('[')) && self.next_line_starts_statement() {
                        while matches!(self.brackets.last(), Some('(') | Some('[')) {
                            self.brackets.pop();
                        }
                    }
                    let significant = !matches!(self.brackets.last(), Some('(') | Some('['));
                    if significant {
                        self.push(Tok::Newline, lo);
                    }
                }
                ' ' | '\t' | '\r' => {
                    self.bump();
                }
                '/' if self.peek_at(1) == Some('/') => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.bump();
                    }
                    if self.comments {
                        self.push(Tok::Comment, lo);
                    }
                }
                '"' if self.src[self.pos..self.end].starts_with("\"\"\"") => {
                    self.pos += 3;
                    let parts = self.multiline_string(lo)?;
                    self.push(Tok::Str(parts), lo);
                }
                '"' => {
                    self.bump();
                    let parts = self.string(lo)?;
                    self.push(Tok::Str(parts), lo);
                }
                '\'' => {
                    self.bump();
                    let c = match self.bump() {
                        Some('\\') => self.escape(lo)?,
                        Some('\'') | Some('\n') | None => {
                            return Err(self.err(lo, self.pos, "empty character literal", "a character is needed here"))
                        }
                        Some(c) => c as u32,
                    };
                    if self.peek() != Some('\'') {
                        // `'abc'`: text in the quotes of another language.
                        let rest: String = self.src[self.pos..].chars().take_while(|c| *c != '\n').collect();
                        if let Some(n) = rest.find('\'').filter(|_| !rest.starts_with(' ')) {
                            let hi = self.pos + n + 1;
                            let d = self.err(lo, hi, "a character literal holds one character", "text goes in double quotes");
                            let inner = &self.src[lo + 1..hi - 1];
                            if inner.contains(['"', '{', '}']) {
                                return Err(d);
                            }
                            return Err(d.suggestion("change the quotes to `\"`", vec![crate::diag::edit(Span::new(lo, hi), format!("\"{}\"", inner))]));
                        }
                        return Err(self.err(lo, self.pos, "unterminated character literal", "expected `'` here"));
                    }
                    self.bump();
                    self.push(Tok::Char(c), lo);
                }
                c if c.is_ascii_digit() => self.number(lo)?,
                c if is_ident_start(c) => {
                    while let Some(c) = self.peek() {
                        if !is_ident_char(c) {
                            break;
                        }
                        self.bump();
                    }
                    let word = &self.src[lo..self.pos];
                    if word == "c" && self.src[self.pos..self.end].starts_with("\"\"\"") {
                        let d = self.err(lo, self.pos + 3, "a C string cannot span several lines", "write `c\"...\"` on one line, with `\\n` for each line break");
                        self.soft.push(d);
                        self.pos += 3;
                        self.multiline_string(lo)?;
                        self.push(Tok::CStr(String::new()), lo);
                    } else if word == "c" && self.peek() == Some('"') {
                        self.bump();
                        let parts = self.string(lo)?;
                        let mut text = String::new();
                        for p in parts {
                            match p {
                                RawPart::Lit(s) => text.push_str(&s),
                                RawPart::Expr { .. } => {
                                    return Err(self.err(lo, self.pos, "a C string cannot contain interpolation", "write `\\{` for a literal brace"))
                                }
                            }
                        }
                        self.push(Tok::CStr(text), lo);
                    } else if let Some(k) = keyword(word) {
                        self.push(k, lo);
                    } else {
                        self.push(Tok::Ident(word.to_string()), lo);
                    }
                }
                _ => self.punct(lo)?,
            }
        }
        Ok(())
    }

    fn punct(&mut self, lo: usize) -> Result<(), Diagnostic> {
        let c = self.bump().unwrap();
        let n = self.peek();
        let n2 = self.peek_at(1);
        let two = |lx: &mut Self, t: Tok| {
            lx.bump();
            t
        };
        let tok = match c {
            '(' => {
                self.brackets.push('(');
                Tok::LParen
            }
            ')' => {
                self.brackets.pop();
                Tok::RParen
            }
            '[' => {
                self.brackets.push('[');
                Tok::LBracket
            }
            ']' => {
                self.brackets.pop();
                Tok::RBracket
            }
            '{' => {
                self.brackets.push('{');
                Tok::LBrace
            }
            '}' => {
                self.brackets.pop();
                Tok::RBrace
            }
            ',' => Tok::Comma,
            ':' => Tok::Colon,
            ';' => Tok::Semi,
            '@' => Tok::At,
            '~' => Tok::Tilde,
            '.' => {
                if n == Some('.') {
                    self.bump();
                    if self.peek() == Some('=') {
                        self.bump();
                        Tok::DotDotEq
                    } else {
                        Tok::DotDot
                    }
                } else {
                    Tok::Dot
                }
            }
            '+' => match n {
                Some('%') => two(self, Tok::PlusPct),
                Some('=') => two(self, Tok::PlusEq),
                _ => Tok::Plus,
            },
            '-' => match n {
                Some('%') => two(self, Tok::MinusPct),
                Some('=') => two(self, Tok::MinusEq),
                _ => Tok::Minus,
            },
            '*' => match n {
                Some('%') => two(self, Tok::StarPct),
                Some('=') => two(self, Tok::StarEq),
                _ => Tok::Star,
            },
            '/' => match n {
                Some('=') => two(self, Tok::SlashEq),
                _ => Tok::Slash,
            },
            '%' => match n {
                Some('=') => two(self, Tok::PercentEq),
                _ => Tok::Percent,
            },
            '=' => match n {
                Some('=') => two(self, Tok::EqEq),
                Some('>') => two(self, Tok::FatArrow),
                _ => Tok::Eq,
            },
            '!' => match n {
                Some('=') => two(self, Tok::Ne),
                _ => Tok::Bang,
            },
            '<' => match (n, n2) {
                (Some('<'), Some('=')) => {
                    self.bump();
                    self.bump();
                    Tok::ShlEq
                }
                (Some('<'), _) => two(self, Tok::Shl),
                (Some('='), _) => two(self, Tok::Le),
                _ => Tok::Lt,
            },
            // `>=`, `>>` and `>>=` are put together by the parser, so that `List<List<i64>>` works.
            '>' => Tok::Gt,
            '?' => match n {
                Some('?') => two(self, Tok::QQ),
                _ => Tok::Question,
            },
            '&' => match n {
                Some('&') => two(self, Tok::AndAnd),
                Some('=') => two(self, Tok::AmpEq),
                _ => Tok::Amp,
            },
            '|' => match n {
                Some('|') => two(self, Tok::OrOr),
                Some('=') => two(self, Tok::PipeEq),
                _ => Tok::Pipe,
            },
            '^' => match n {
                Some('=') => two(self, Tok::CaretEq),
                _ => Tok::Caret,
            },
            // Names are ASCII (SPEC.md section 3): other letters belong in strings and comments.
            other if other.is_alphanumeric() => {
                return Err(self.err(lo, self.pos, &format!("unexpected character `{}`", other), "names are made of ASCII letters, digits and `_`"));
            }
            other => {
                let label = match other {
                    '#' => "not part of Uni's syntax; a comment starts with `//`",
                    '`' => "not part of Uni's syntax; text goes in double quotes, with `{name}` for a value",
                    _ => "not part of Uni's syntax",
                };
                return Err(self.err(lo, self.pos, &format!("unexpected character `{}`", other), label));
            }
        };
        self.push(tok, lo);
        Ok(())
    }

    fn number(&mut self, lo: usize) -> Result<(), Diagnostic> {
        let after_dot = self.tokens.last().map(|t| t.tok == Tok::Dot).unwrap_or(false);
        let radix = if self.peek() == Some('0') {
            match self.peek_at(1) {
                Some('x') | Some('X') => 16,
                Some('b') | Some('B') => 2,
                Some('o') | Some('O') => 8,
                _ => 10,
            }
        } else {
            10
        };
        if radix != 10 {
            self.bump();
            self.bump();
            while let Some(c) = self.peek() {
                if c.is_digit(radix) || c == '_' {
                    self.bump();
                } else {
                    break;
                }
            }
            let text = self.src[lo..self.pos].to_string();
            self.push(Tok::Int(text), lo);
            return Ok(());
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '_' {
                self.bump();
            } else {
                break;
            }
        }
        let mut is_float = false;
        if !after_dot && self.peek() == Some('.') && self.peek_at(1).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            is_float = true;
            self.bump();
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() || c == '_' {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        if !after_dot && matches!(self.peek(), Some('e') | Some('E')) {
            let sign = matches!(self.peek_at(1), Some('+') | Some('-'));
            let digit_at = if sign { 2 } else { 1 };
            if self.peek_at(digit_at).map(|c| c.is_ascii_digit()).unwrap_or(false) {
                is_float = true;
                for _ in 0..digit_at {
                    self.bump();
                }
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() {
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }
        let text = self.src[lo..self.pos].to_string();
        self.push(if is_float { Tok::Float(text) } else { Tok::Int(text) }, lo);
        Ok(())
    }

    fn escape(&mut self, lo: usize) -> Result<u32, Diagnostic> {
        let at = self.pos;
        Ok(match self.bump() {
            Some('n') => '\n' as u32,
            Some('t') => '\t' as u32,
            Some('r') => '\r' as u32,
            Some('0') => 0,
            Some('\\') => '\\' as u32,
            Some('"') => '"' as u32,
            Some('\'') => '\'' as u32,
            Some('{') => '{' as u32,
            Some('}') => '}' as u32,
            Some('u') if self.peek() == Some('{') => {
                self.bump();
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c == '}' {
                        break;
                    }
                    self.bump();
                }
                let hex = &self.src[start..self.pos];
                self.bump();
                match u32::from_str_radix(hex, 16).ok().filter(|v| char::from_u32(*v).is_some()) {
                    Some(v) => v,
                    None => return Err(self.err(at - 1, self.pos, "invalid Unicode escape", "not a Unicode scalar value")),
                }
            }
            _ => {
                let _ = lo;
                return Err(self.err(at - 1, self.pos, "unknown escape sequence", "valid escapes are \\n \\t \\r \\0 \\\\ \\\" \\' \\{ \\} \\u{...}"));
            }
        })
    }

    /// Lexes the rest of a string literal after the opening quote.
    fn string(&mut self, lo: usize) -> Result<Vec<RawPart>, Diagnostic> {
        let mut parts = vec![];
        let mut lit = String::new();
        loop {
            let at = self.pos;
            match self.bump() {
                None | Some('\n') => {
                    return Err(self.err(lo, at, "unterminated string", "the string starts here and has no closing `\"`"));
                }
                Some('"') => break,
                Some('\\') => {
                    let v = self.escape(lo)?;
                    lit.push(char::from_u32(v).unwrap());
                }
                Some('{') => self.interpolation(at, &mut parts, &mut lit)?,
                Some('}') => {
                    return Err(self.err(at, at + 1, "unmatched `}` in a string", "write `\\}` for a literal brace"));
                }
                Some(c) => lit.push(c),
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(RawPart::Lit(lit));
        }
        Ok(parts)
    }

    /// Lexes a `"""` string after its opening quotes. The text starts on the next line and
    /// ends at the line before the closing `"""`, which goes on a line of its own; the
    /// indentation of that line is removed from every line of the text.
    ///
    /// Mistakes in its layout are kept in `soft` and the string still ends where it seems to,
    /// so that its lines are not read as code.
    fn multiline_string(&mut self, lo: usize) -> Result<Vec<RawPart>, Diagnostic> {
        let rest = self.src[self.pos..self.end].trim_start_matches([' ', '\t', '\r']);
        let eol = rest.find('\n').unwrap_or(rest.len());
        if eol > 0 {
            let at = self.end - rest.len();
            let d = self.err(lo, at + eol, "the text of a multi-line string starts on the line after `\"\"\"`", "nothing else may follow `\"\"\"` on this line");
            self.soft.push(d);
        }
        let body = (self.end - rest.len() + eol + 1).min(self.end);
        // The first pass finds the closing line and its indentation, the second removes it.
        self.pos = body;
        let (_, indent) = self.multiline_body(lo, None)?;
        self.pos = body;
        self.multiline_body(lo, Some(&indent)).map(|(parts, _)| parts)
    }

    fn multiline_body(&mut self, lo: usize, indent: Option<&str>) -> Result<(Vec<RawPart>, String), Diagnostic> {
        let mut parts = vec![];
        let mut lit = String::new();
        let mut line_start = true;
        // Whether this is the second pass, which reports what is wrong.
        let report = indent.is_some();
        let found = loop {
            if line_start {
                line_start = false;
                let ls = self.pos;
                let text = &self.src[ls..self.end];
                let ws = text.len() - text.trim_start_matches([' ', '\t']).len();
                if text[ws..].starts_with("\"\"\"") {
                    // The line break before the closing line is not part of the text.
                    if lit.ends_with('\n') {
                        lit.pop();
                    }
                    self.pos = ls + ws + 3;
                    break text[..ws].to_string();
                }
                if let Some(ind) = indent {
                    let blank = text[ws..].starts_with('\n') || text[ws..].starts_with("\r\n");
                    if text[..ws].starts_with(ind) {
                        self.pos = ls + ind.len();
                    } else if blank {
                        self.pos = ls + ws;
                    } else {
                        let d = self.err(ls, ls + ws, "this line of a multi-line string is indented less than its closing `\"\"\"`", "every line starts with the indentation of the closing `\"\"\"`");
                        self.soft.push(d);
                        self.pos = ls + ws;
                    }
                }
            }
            let at = self.pos;
            match self.bump() {
                None => {
                    if report {
                        let d = self.err(lo, lo + 3, "unterminated multi-line string", "the string starts here and has no closing `\"\"\"`");
                        self.soft.push(d);
                    }
                    break String::new();
                }
                Some('\r') if self.peek() == Some('\n') => {}
                Some('\n') => {
                    lit.push('\n');
                    line_start = true;
                }
                Some('"') if self.src[at..self.end].starts_with("\"\"\"") => {
                    if report {
                        let d = self.err(at, at + 3, "the closing `\"\"\"` of a multi-line string goes on a line of its own", "start a new line before it, or write `\\\"\"\"` for three quotes in the text");
                        self.soft.push(d);
                    }
                    self.pos = at + 3;
                    break String::new();
                }
                Some('\\') => {
                    let v = self.escape(lo)?;
                    lit.push(char::from_u32(v).unwrap());
                }
                Some('{') => self.interpolation(at, &mut parts, &mut lit)?,
                Some('}') => {
                    return Err(self.err(at, at + 1, "unmatched `}` in a string", "write `\\}` for a literal brace"));
                }
                Some(c) => lit.push(c),
            }
        };
        if !lit.is_empty() || parts.is_empty() {
            parts.push(RawPart::Lit(lit));
        }
        Ok((parts, found))
    }

    /// Skips a string inside an interpolation, after its `"` at `at`.
    fn skip_inner_string(&mut self, at: usize) -> Result<(), Diagnostic> {
        loop {
            match self.bump() {
                None | Some('\n') => {
                    return Err(self.err(at, self.pos, "unterminated string", "the string starts here and has no closing `\"`"));
                }
                Some('\\') => {
                    self.bump();
                }
                Some('"') => return Ok(()),
                Some('{') => {
                    // An interpolation of the inner string: up to its matching `}`.
                    let mut braces = 0;
                    loop {
                        let p = self.pos;
                        match self.bump() {
                            None | Some('\n') => return Err(self.err(at, p, "unterminated interpolation", "expected `}` to close this `{`")),
                            Some('}') if braces == 0 => break,
                            Some('{') => braces += 1,
                            Some('}') => braces -= 1,
                            Some('"') => self.skip_inner_string(p)?,
                            Some('\'') => self.skip_inner_char(),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Skips a character literal inside an interpolation, after its `'`. A malformed one is
    /// reported when the expression itself is read.
    fn skip_inner_char(&mut self) {
        loop {
            match self.peek() {
                None | Some('\n') => return,
                Some('\\') => {
                    self.bump();
                    self.bump();
                }
                Some('\'') => {
                    self.bump();
                    return;
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// An interpolation `{expr}` or `{expr:spec}`, after its `{` at `at`.
    fn interpolation(&mut self, at: usize, parts: &mut Vec<RawPart>, lit: &mut String) -> Result<(), Diagnostic> {
        if !lit.is_empty() {
            parts.push(RawPart::Lit(std::mem::take(lit)));
        }
        let start = self.pos;
        let mut depth = 0i32;
        let mut braces = 0i32;
        let mut last_colon: Option<usize> = None;
        loop {
            let p = self.pos;
            match self.bump() {
                None | Some('\n') => {
                    return Err(self.err(at, p, "unterminated interpolation", "expected `}` to close this `{`"));
                }
                // Braces inside the expression pair up: `{if a { "x" } else { "y" }}`.
                Some('}') if braces == 0 => break,
                Some('{') => braces += 1,
                Some('}') => braces -= 1,
                Some('(') | Some('[') => depth += 1,
                Some(')') | Some(']') => depth -= 1,
                Some(':') if depth == 0 && braces == 0 => last_colon = Some(p),
                // A string inside the interpolation, which may have interpolations of its own.
                Some('"') => self.skip_inner_string(p)?,
                // A character, which may be a brace or a quote: `{c == '}'}`.
                Some('\'') => self.skip_inner_char(),
                _ => {}
            }
        }
        let close = self.pos - 1;
        let mut hi = close;
        let mut spec = None;
        if let Some(c) = last_colon {
            if let Some(s) = parse_spec(&self.src[c + 1..close]) {
                spec = Some(s);
                hi = c;
            }
        }
        if self.src[start..hi].trim().is_empty() {
            return Err(self.err(at, close + 1, "empty interpolation", "write an expression between `{` and `}`, or `\\{` for a brace"));
        }
        parts.push(RawPart::Expr { lo: start, hi, spec });
        Ok(())
    }
}

/// Format specs: `.N`, `N`, `<N`, `>N`, `0N`, `x`, and combinations such as `<8.2`.
pub fn parse_spec(s: &str) -> Option<FmtSpec> {
    let mut spec = FmtSpec { left: false, zero: false, width: None, precision: None, hex: false };
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    let mut explicit_right = false;
    if b[i] == b'<' {
        spec.left = true;
        i += 1;
    } else if b[i] == b'>' {
        // Right alignment is the default; `>` says so out loud.
        explicit_right = true;
        i += 1;
    } else if b[i] == b'0' && b.len() > 1 && b[1].is_ascii_digit() {
        spec.zero = true;
        i += 1;
    }
    let ws = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > ws {
        spec.width = s[ws..i].parse().ok();
    } else if spec.left || explicit_right {
        return None;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let ps = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == ps {
            return None;
        }
        spec.precision = s[ps..i].parse().ok();
    }
    if i < b.len() && b[i] == b'x' {
        spec.hex = true;
        i += 1;
    }
    if i != b.len() {
        return None;
    }
    Some(spec)
}
