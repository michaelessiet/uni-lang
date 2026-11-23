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
}

/// Every token of `src` with comments, and without newline tokens: for the formatter, which
/// takes the text of each token from its span.
pub fn lex_for_format(src: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut lx = Lexer { src, pos: 0, end: src.len(), brackets: vec![], tokens: vec![], comments: true };
    lx.run()?;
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
    let mut lx = Lexer { src, pos: lo, end: hi, brackets: if nested { vec!['('] } else { vec![] }, tokens: vec![], comments: false };
    lx.run()?;
    Ok(cleanup_newlines(lx.tokens, hi))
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
                    if word == "c" && self.peek() == Some('"') {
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
            other => {
                return Err(self.err(lo, self.pos, &format!("unexpected character `{}`", other), "not part of Uni's syntax"));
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
                Some('{') => {
                    if !lit.is_empty() {
                        parts.push(RawPart::Lit(std::mem::take(&mut lit)));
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
                            Some('"') => {
                                // A string inside the interpolation.
                                loop {
                                    match self.bump() {
                                        None | Some('\n') => {
                                            return Err(self.err(p, self.pos, "unterminated string", "the string starts here and has no closing `\"`"));
                                        }
                                        Some('\\') => {
                                            self.bump();
                                        }
                                        Some('"') => break,
                                        _ => {}
                                    }
                                }
                            }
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
                }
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
