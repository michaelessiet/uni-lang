//! `uni fmt`: the one canonical layout (SPEC.md section 19).
//!
//! The formatter works on tokens, so comments and the lines a program is broken into are
//! kept as written. Within a line it decides every space; each line is indented four spaces
//! per open block or bracket group; runs of blank lines become one, and blank lines just
//! inside a block are removed. The result is checked to have exactly the tokens of the
//! input, so formatting can never change what a program means.

use crate::diag::Diagnostic;
use crate::lexer::{self, Tok, Token};

struct Line {
    /// 0-based source line.
    src_line: usize,
    /// The source line its last token ends on; later than `src_line` after a multi-line string.
    end_line: usize,
    tokens: Vec<usize>,
}

pub fn format(src: &str) -> Result<String, Diagnostic> {
    let toks = lexer::lex_for_format(src)?;
    let line_of = line_index(src);
    let mut lines: Vec<Line> = vec![];
    for (i, t) in toks.iter().enumerate() {
        let l = line_of(t.span.lo as usize);
        let end = line_of(t.span.hi as usize);
        match lines.last_mut() {
            Some(last) if last.end_line == l => {
                last.tokens.push(i);
                last.end_line = end;
            }
            _ => lines.push(Line { src_line: l, end_line: end, tokens: vec![i] }),
        }
    }
    let text = |i: usize| -> &str { &src[toks[i].span.lo as usize..toks[i].span.hi as usize] };
    // Whether each token is inside `(` or `[` (innermost), where a line break goes on with the
    // expression: there `- 1` at the start of a line may be binary, elsewhere it is a new one.
    let mut in_parens = vec![false; toks.len()];
    let mut stack: Vec<bool> = vec![];
    for (i, t) in toks.iter().enumerate() {
        in_parens[i] = stack.last().copied().unwrap_or(false);
        if is_open(&t.tok) {
            stack.push(t.tok != Tok::LBrace);
        } else if is_close(&t.tok) {
            stack.pop();
        }
    }

    let mut out = String::new();
    // Indentation: one entry per level, holding how many brackets opened it that are still open
    // and the indentation of the line that opened it.
    let mut levels: Vec<Level> = vec![];
    // Whether each open `{` was written right after `.` (`import a.{x, y}`): no inner spaces.
    let mut tight_braces: Vec<bool> = vec![];
    let mut prev_line: Option<&Line> = None;
    let mut generic_depth;
    for line in &lines {
        let first = line.tokens[0];
        let ft = &toks[first].tok;
        // Blank lines: at most one, and none just inside a block.
        if let Some(p) = prev_line {
            let last = &toks[*p.tokens.last().unwrap()].tok;
            let gap = line.src_line > p.end_line + 1;
            let opens = matches!(last, Tok::LBrace | Tok::LParen | Tok::LBracket);
            let closes = matches!(ft, Tok::RBrace | Tok::RParen | Tok::RBracket);
            // A top-level declaration that ends with a block is always followed by a blank line.
            let after_item = levels.is_empty() && *last == Tok::RBrace && !closes && toks[p.tokens[0]].tok != Tok::Import;
            if (gap || after_item) && !opens && !closes {
                out.push('\n');
            }
        }
        // Closing brackets at the start of the line belong to the level they close: the line
        // goes back to the indentation of the line that opened it, even when the level stays
        // open for brackets after it (`}, each: (s) => print(s))`).
        let mut k = 0;
        let mut closed_to: Option<usize> = None;
        while k < line.tokens.len() && is_close(&toks[line.tokens[k]].tok) {
            closed_to = levels.last().map(|l| l.base);
            close_level(&mut levels);
            k += 1;
        }
        let mut indent = match (closed_to, levels.last()) {
            (Some(base), _) => base,
            (None, Some(l)) => l.base + 1,
            (None, None) => 0,
        };
        if let Some(p) = prev_line {
            let last = *p.tokens.last().unwrap();
            // A line that goes on from the one before, as after a trailing `+` or before `.map(...)`.
            let deref = last > 0 && toks[last].tok == Tok::Star && toks[last - 1].tok == Tok::Dot;
            let continues = (lexer::ends_incomplete(&toks[last].tok) && !deref) || lexer::starts_continuation(ft);
            if continues && !is_close(ft) {
                indent += 1;
            }
        }
        out.push_str(&"    ".repeat(indent));
        generic_depth = 0;
        // The tokens of the line, with the spaces between them.
        let mut opened = 0usize;
        // What a level the line opens is indented from: the line's indentation, or, when the
        // line closes the level it was indented by (wrapped arguments, then `) {`), that
        // level's own.
        let mut base = indent;
        for (n, &i) in line.tokens.iter().enumerate() {
            let t = &toks[i].tok;
            if n > 0 {
                let p = line.tokens[n - 1];
                // The first token of a line outside brackets starts an expression: what ends
                // the line before does not make a `-` after it binary.
                let starts = n == 1 && !in_parens[p] && !prev_line.map(|l| lexer::ends_incomplete(&toks[*l.tokens.last().unwrap()].tok)).unwrap_or(false);
                let pp = if p > 0 && !starts { Some(&toks[p - 1].tok) } else { None };
                if space_between(&toks, src, p, i, pp, generic_depth, &tight_braces) {
                    if matches!(t, Tok::Comment) {
                        // Keep the gap before a trailing comment, so aligned comments stay aligned.
                        let gap = (toks[i].span.lo - toks[p].span.hi) as usize;
                        out.push_str(&" ".repeat(gap.max(1)));
                    } else {
                        out.push(' ');
                    }
                }
            }
            // Generic angle brackets: `<` written right after a name opens one.
            match t {
                Tok::Lt if is_generic_open(&toks, src, i) => generic_depth += 1,
                Tok::Gt if generic_depth > 0 => generic_depth -= 1,
                _ => {}
            }
            if n >= k {
                if is_open(t) {
                    opened += 1;
                    if *t == Tok::LBrace {
                        tight_braces.push(i > 0 && toks[i - 1].tok == Tok::Dot);
                    }
                } else if is_close(t) {
                    if opened > 0 {
                        opened -= 1;
                    } else {
                        if let Some(l) = levels.last() {
                            base = base.min(l.base);
                        }
                        close_level(&mut levels);
                    }
                    if *t == Tok::RBrace {
                        tight_braces.pop();
                    }
                }
            } else if *t == Tok::RBrace {
                tight_braces.pop();
            }
            if matches!(t, Tok::Comment) {
                out.push_str(text(i).trim_end());
            } else {
                out.push_str(text(i));
            }
        }
        if opened > 0 {
            levels.push(Level { open: opened, base });
        }
        out.push('\n');
        prev_line = Some(line);
    }
    // The result must hold exactly the tokens of the input.
    let a = lexer::lex_for_format(&out).map_err(|_| internal(src))?;
    let same = a.len() == toks.len() && a.iter().zip(&toks).all(|(x, y)| std::mem::discriminant(&x.tok) == std::mem::discriminant(&y.tok) && out[x.span.lo as usize..x.span.hi as usize].trim_end() == src[y.span.lo as usize..y.span.hi as usize].trim_end());
    if !same {
        if std::env::var("UNI_FMT_DEBUG").is_ok() {
            for (x, y) in a.iter().zip(&toks) {
                let (ox, oy) = (&out[x.span.lo as usize..x.span.hi as usize], &src[y.span.lo as usize..y.span.hi as usize]);
                if std::mem::discriminant(&x.tok) != std::mem::discriminant(&y.tok) || ox.trim_end() != oy.trim_end() {
                    eprintln!("first difference: {:?} vs {:?} at {}", ox, oy, y.span.lo);
                    break;
                }
            }
            print!("{}", out);
        }
        return Err(internal(src));
    }
    Ok(out)
}

fn internal(_src: &str) -> Diagnostic {
    Diagnostic::new("E0001", "the formatter could not keep this file's meaning; it was left unchanged (a formatter bug)", crate::source::Span::default(), "")
}

fn line_index(src: &str) -> impl Fn(usize) -> usize + '_ {
    let mut starts = vec![0];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    move |off: usize| match starts.binary_search(&off) {
        Ok(i) => i,
        Err(i) => i - 1,
    }
}

/// A level of indentation: the brackets a line opened that are still open, and that line's
/// indentation, which what is inside goes one past.
struct Level {
    open: usize,
    base: usize,
}

fn close_level(levels: &mut Vec<Level>) {
    if let Some(top) = levels.last_mut() {
        top.open -= 1;
        if top.open == 0 {
            levels.pop();
        }
    }
}

fn is_open(t: &Tok) -> bool {
    matches!(t, Tok::LParen | Tok::LBracket | Tok::LBrace)
}

fn is_close(t: &Tok) -> bool {
    matches!(t, Tok::RParen | Tok::RBracket | Tok::RBrace)
}

/// A token after which an operator is binary: the end of a value.
fn ends_value(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Ident(_) | Tok::Int(_) | Tok::Float(_) | Tok::Str(_) | Tok::CStr(_) | Tok::Char(_) | Tok::True | Tok::False | Tok::Null | Tok::SelfKw | Tok::RParen | Tok::RBracket | Tok::Question
    )
}

/// `<` written right after a name, as in `List<i64>` or `largest<T>(...)`.
fn is_generic_open(toks: &[Token], _src: &str, i: usize) -> bool {
    i > 0 && matches!(toks[i - 1].tok, Tok::Ident(_)) && toks[i - 1].span.hi == toks[i].span.lo
}

/// Whether one space goes between tokens `p` and `i` (`p` directly before `i`).
fn space_between(toks: &[Token], src: &str, p: usize, i: usize, pp: Option<&Tok>, generic_depth: usize, tight: &[bool]) -> bool {
    let a = &toks[p].tok;
    let b = &toks[i].tok;
    // `>=` is `>` and `=` side by side, so generic arguments can close with `>`.
    if *a == Tok::Gt && *b == Tok::Eq && toks[p].span.hi == toks[i].span.lo {
        return false;
    }
    // Likewise `>>` is two `>` side by side; outside type arguments it is a shift.
    if *a == Tok::Gt && *b == Tok::Gt && toks[p].span.hi == toks[i].span.lo && generic_depth == 0 {
        return false;
    }
    // After `.`, a keyword is a name: `items.iter().any(f)`.
    // So is the name of a method: `fn any(self)`.
    let a_is_name = matches!(pp, Some(Tok::Dot | Tok::Fn)) && lexer::token_text(a).chars().all(|c| c.is_ascii_lowercase()) && !lexer::token_text(a).is_empty();
    // Whether `a`, an operator that can be prefix, is used as one here.
    // `p.*` ends a value too: the operator after it is binary, as in `p.* - 1`.
    let after_deref = matches!(pp, Some(Tok::Star)) && p >= 2 && toks[p - 2].tok == Tok::Dot;
    let prefix_a = matches!(a, Tok::Minus | Tok::Bang | Tok::Amp | Tok::Star | Tok::Tilde) && !pp.map(ends_value).unwrap_or(false) && !after_deref && !(matches!(a, Tok::Star) && matches!(pp, Some(Tok::Dot)));
    if matches!(b, Tok::Comment) {
        return true;
    }
    match (a, b) {
        // No space after these.
        (Tok::LParen | Tok::LBracket | Tok::Dot | Tok::At, _) => return false,
        (Tok::LBrace, Tok::RBrace) => return false,
        (Tok::LBrace, _) => return !tight.last().copied().unwrap_or(false),
        (_, Tok::RBrace) => return !tight.last().copied().unwrap_or(false),
        // No space before these.
        (_, Tok::RParen | Tok::RBracket | Tok::Comma | Tok::Dot | Tok::Colon | Tok::Semi) => return false,
        (Tok::DotDot | Tok::DotDotEq, _) | (_, Tok::DotDot | Tok::DotDotEq) => return false,
        // `x?` and `x!`
        (_, Tok::Question) if ends_value(a) || matches!(a, Tok::Gt | Tok::RBrace | Tok::Void) => return false,
        (_, Tok::Bang) if ends_value(a) => return false,
        (Tok::Star, _) if matches!(pp, Some(Tok::Dot)) => return true,
        _ => {}
    }
    if prefix_a {
        return false;
    }
    // Generic angle brackets.
    if *b == Tok::Lt && is_generic_open(toks, src, i) {
        return false;
    }
    if *a == Tok::Lt && generic_depth > 0 && is_generic_after(toks, p) {
        return false;
    }
    if *b == Tok::Gt && generic_depth > 0 {
        return false;
    }
    if *a == Tok::Gt && generic_depth_before(toks, src, p) {
        // `List<i64>.new()`, `largest<T>(x)`, `Stack<T> {`
        return !matches!(b, Tok::LParen | Tok::Dot | Tok::Question | Tok::Gt | Tok::RParen | Tok::Comma | Tok::RBracket);
    }
    match b {
        // A call or an index right after a value; `fn(...)` in a type; an attribute's
        // arguments, whose name may be a keyword (`@export("name")`).
        Tok::LParen | Tok::LBracket => return !(ends_value(a) || a_is_name || matches!(a, Tok::Fn) || matches!(pp, Some(Tok::At))),
        _ => {}
    }
    true
}

fn is_generic_after(toks: &[Token], p: usize) -> bool {
    p > 0 && matches!(toks[p - 1].tok, Tok::Ident(_)) && toks[p - 1].span.hi == toks[p].span.lo
}

/// Whether the `>` at `p` closes generic arguments: there is an unmatched generic `<` before it.
fn generic_depth_before(toks: &[Token], src: &str, p: usize) -> bool {
    let mut depth = 0i32;
    let mut i = p;
    while i > 0 {
        i -= 1;
        match toks[i].tok {
            Tok::Gt => depth += 1,
            Tok::Lt if is_generic_open(toks, src, i) => {
                if depth == 0 {
                    return true;
                }
                depth -= 1;
            }
            Tok::Lt | Tok::LBrace | Tok::RBrace | Tok::Eq | Tok::AndAnd | Tok::OrOr => return false,
            _ => {}
        }
    }
    false
}
