//! Syntax of other languages, met where the parser expected something else: the error says
//! how Uni writes the same thing. Looked at only once there is an error, so a program that
//! uses one of these words as a name is not affected.

use super::*;
use crate::diag::edit;

impl<'a> Parser<'a> {
    /// The `n`th token before the next one; the end of the file when there is none.
    fn before(&self, n: usize) -> (&Tok, Span) {
        match self.pos.checked_sub(n) {
            Some(i) => (&self.toks[i].tok, self.toks[i].span),
            None => (&Tok::Eof, Span::empty_at(self.lo as u32)),
        }
    }

    /// Whether the `n`th token before the next one is the first of its statement.
    fn starts_statement(&self, n: usize) -> bool {
        matches!(self.before(n + 1).0, Tok::Eof | Tok::Newline | Tok::LBrace | Tok::RBrace)
    }

    /// The error for what is next where `what` was expected, if another language's syntax
    /// explains it.
    pub(super) fn from_another_language(&self, what: &str) -> Option<Diagnostic> {
        fn word(t: &Tok) -> &str {
            if let Tok::Ident(w) = t { w } else { "" }
        }
        let error = |message: String, at: Span, label: &str| Diagnostic::new("E0001", message, at, label);
        let no = |thing: &str| format!("Uni has no `{}`", thing);
        let (next, at) = (self.peek(), self.span());
        let (prev, prev_at) = self.before(1);
        let (prev2, _) = self.before(2);

        if what.starts_with("a declaration") {
            let renamed = |ours: &str, message: String| Some(error(message, at, &format!("write `{}` here", ours)).suggestion(format!("change `{}` to `{}`", word(next), ours), vec![edit(at, ours)]));
            return match word(next) {
                w @ ("function" | "func" | "def" | "fun" | "proc") => renamed("fn", format!("{}: a function is declared with `fn`", no(w))),
                "class" => renamed("struct", format!("{}: a type with fields and methods is a `struct`", no("class"))),
                w @ ("trait" | "protocol") => renamed("interface", format!("{}: a set of methods that types share is an `interface`", no(w))),
                w @ ("let" | "val") => renamed("const", format!("{}: a top-level binding is a `const`", no(w))),
                "public" => renamed("pub", format!("{}: what other files may use is marked `pub`", no("public"))),
                "private" => Some(error(format!("{}: what is not marked `pub` is private", no("private")), at, "leave this out")),
                "impl" => Some(error(no("impl"), at, "methods are written inside the `struct`, which lists its interfaces: `struct Dot implements Shape { ... }`")),
                w @ ("use" | "using" | "include" | "require" | "from") => Some(error(no(w), at, "another file or module is read with `import name`, or `import name.{item}`")),
                _ if *next == Tok::LParen && *prev == Tok::Pub => Some(error("`pub` is written alone".into(), at, "leave this out")),
                _ => None,
            };
        }

        // Words before what could not be read.
        match word(prev) {
            w @ ("switch" | "case" | "when") if self.starts_statement(1) => return Some(error(no(w), prev_at, "write `match value { ... }`, with a `Pattern => ...` for each case")),
            w @ ("throw" | "raise") if self.starts_statement(1) => return Some(error(format!("{}: a function that can fail returns a `Result`", no(w)), prev_at, "write `return error(\"...\")`")),
            "try" => return Some(error(format!("{}: a function that can fail returns a `Result`", no("try")), prev_at, "write `?` after a call to pass its error on, or `match` on what it returns")),
            "new" if matches!(next, Tok::Ident(_)) => {
                return Some(error(no("new"), prev_at, "a value is made with `Type { field: value }`, or with a function of the type, as in `Type.new()`"));
            }
            "do" if self.starts_statement(1) && *next == Tok::LBrace => return Some(error(no("do"), prev_at, "write `while true { ... }`, with a `break` where it ends")),
            w @ ("elif" | "elsif" | "elseif") => return Some(else_if(w, prev_at)),
            w @ ("foreach" | "loop" | "repeat" | "until") if self.starts_statement(1) => return Some(error(no(w), prev_at, "loops are `for x in items { ... }` and `while condition { ... }`")),
            w @ ("lambda" | "function" | "func") => return Some(error(no(w), prev_at, "a closure is written `(x) => value`, or `(x) => { ... }`")),
            "not" => return Some(error(no("not"), prev_at, "write `!` before the condition, with parentheses around a comparison: `!(a == b)`")),
            w if !w.is_empty() && self.starts_statement(1) && matches!(next, Tok::Ident(_)) && *self.peek_at(1) == Tok::Eq => {
                return Some(error(
                    format!("a binding starts with `const`, or with `var` when it changes, not with `{}`", w),
                    prev_at,
                    &format!("write `const {} = ...`; a type goes after the name, as in `const n: i64 = 1`", word(next)),
                ));
            }
            _ => {}
        }

        // Words where an operator, a brace or the end of the line was expected.
        match word(next) {
            w @ ("and" | "or") => {
                let ours = if w == "and" { "&&" } else { "||" };
                return Some(error(no(w), at, &format!("write `{}` here", ours)).suggestion(format!("change `{}` to `{}`", w, ours), vec![edit(at, ours)]));
            }
            "is" => return Some(error(no("is"), at, "compare with `==`, as in `x == None`; `match` looks inside a value")),
            w @ ("elif" | "elsif" | "elseif") => return Some(else_if(w, at)),
            "of" if what == "`in`" => return Some(error("a `for` loop is written with `in`".into(), at, "write `in` here").suggestion("change `of` to `in`", vec![edit(at, "in")])),
            _ => {}
        }

        match (prev, next) {
            // Also apart, as `uni fmt` leaves them.
            (Tok::EqEq, Tok::Eq) | (Tok::Ne, Tok::Eq) => {
                let (theirs, ours) = if *prev == Tok::EqEq { ("===", "==") } else { ("!==", "!=") };
                let both = prev_at.to(at);
                Some(error(no(theirs), both, &format!("write `{}`", ours)).suggestion(format!("change `{}` to `{}`", theirs, ours), vec![edit(both, ours)]))
            }
            (Tok::Lt, Tok::Gt) => {
                let both = prev_at.to(at);
                Some(error(no("<>"), both, "write `!=`").suggestion("change `<>` to `!=`", vec![edit(both, "!=")]))
            }
            (_, Tok::Colon) if *self.peek_at(1) == Tok::Colon && self.adjacent(0) => {
                let both = at.to(self.toks[self.pos + 1].span);
                Some(error(no("::"), both, "write `.`").suggestion("change `::` to `.`", vec![edit(both, ".")]))
            }
            (Tok::Ident(name), Tok::Colon) if *self.peek_at(1) == Tok::Eq && self.adjacent(0) => {
                let both = at.to(self.toks[self.pos + 1].span);
                Some(error(no(":="), both, &format!("write `const {} = ...`, or `var` when it changes; `{} = ...` gives a variable a new value", name, name)))
            }
            (Tok::Ident(_), Tok::Colon) if what == "`{`" && matches!(prev2, Tok::Struct | Tok::Enum) => {
                Some(error("a type lists its interfaces after `implements`".into(), at, "write ` implements` here").suggestion("change `:` to ` implements`", vec![edit(at, " implements")]))
            }
            (Tok::Question, _) if self.colon_on_this_line() => Some(error(no("c ? a : b"), prev_at, "write `if c { a } else { b }`, which has a value")),
            (_, Tok::If) if matches!(what, "`)`" | "`]`" | "the end of the line") => Some(error("an `if` starts with its condition".into(), at, "write `if c { a } else { b }`, which has a value")),
            (_, Tok::In) if what == "`{`" => Some(error("`in` is only for `for` loops".into(), at, "a list, a map or a text says whether it holds a value with `.contains(value)`")),
            (Tok::Ident(some), Tok::LParen) if some == "Some" && what == "`=`" && matches!(prev2, Tok::Const | Tok::Var) => {
                let d = error("`if const` and `while const` take the value out of an optional by themselves".into(), prev_at, "write the name alone, as in `if const x = value`");
                Some(match (self.peek_at(1), self.peek_at(2)) {
                    (Tok::Ident(name), Tok::RParen) => d.suggestion(format!("change `Some({})` to `{}`", name, name), vec![edit(prev_at.to(self.toks[self.pos + 2].span), name.clone())]),
                    _ => d,
                })
            }
            (Tok::Eq | Tok::Return | Tok::LParen | Tok::Comma, Tok::LBrace) if what == "an expression" => {
                Some(error("a value cannot start with `{`".into(), at, "a map is made with `.new()`, as in `Map<String, i64>.new()`, and filled with `map[key] = value`; a struct's value starts with its type"))
            }
            (_, Tok::Pipe | Tok::OrOr) if what == "an expression" => Some(error("a closure's parameters go in parentheses".into(), at, "write `(x) => value`, or `(x) => { ... }`")),
            (_, Tok::Fn) if what == "an expression" && self.indent_of(self.pos).is_some() => {
                Some(error("a function cannot be declared inside another".into(), at, "move it out, or write a closure: `const name = (x) => value`"))
            }
            (_, Tok::Fn) if what == "an expression" => {
                Some(error("a function without a name is a closure".into(), at, "write `(x) => value`, or `(x) => { ... }`"))
            }
            (Tok::LParen, Tok::Var | Tok::Const) if what == "a name" && *prev2 == Tok::For => {
                Some(error("a `for` loop goes over a range or the items of a value".into(), at, "write `for i in 0..n { ... }`, or `for x in items { ... }`"))
            }
            // `Click(i64)` and `fn f(i64)`.
            (Tok::Ident(_), Tok::RParen | Tok::Comma) if what == "`:`" => Some(error("a type here needs a name before it".into(), prev_at, "write a name and the type, as in `value: i64`")),
            // `i64 x`.
            (Tok::Ident(ty), Tok::Ident(name)) if what == "`:`" && a_type(ty) && !a_type(name) => {
                let ours = format!("{}: {}", name, ty);
                Some(error("the name goes before the type".into(), prev_at.to(at), &format!("write `{}`", ours)).suggestion(format!("change it to `{}`", ours), vec![edit(prev_at.to(at), ours)]))
            }
            _ => None,
        }
    }

    fn colon_on_this_line(&self) -> bool {
        self.toks[self.pos..].iter().take_while(|t| !matches!(t.tok, Tok::Newline | Tok::Eof)).any(|t| t.tok == Tok::Colon)
    }

    /// The error for a declaration, `fn` say, that comes where the block opened at `open` goes
    /// on: a `}` is missing before it. None if the declaration is indented as the block's own
    /// statements are.
    pub(super) fn unclosed(&self, open: Span) -> Option<Diagnostic> {
        if !matches!(self.peek(), Tok::Fn | Tok::Struct | Tok::Enum | Tok::Interface | Tok::Import | Tok::Test | Tok::Type | Tok::Pub | Tok::Extern | Tok::Eof) {
            return None;
        }
        if !self.at(&Tok::Eof) && self.indent_of(self.pos)? > self.line_indent(open) {
            return None;
        }
        let found = describe(self.peek());
        let brace = self.unclosed_brace(open);
        Some(Diagnostic::new("E0001", format!("expected `}}`, found {}", found), self.span(), "expected `}` before this").related(brace, "this `{` is not closed"))
    }

    /// Whether the last error is `unclosed` for the token that is next.
    pub(super) fn unclosed_here(&self) -> bool {
        self.errors.last().is_some_and(|d| d.span == self.span() && d.label == "expected `}` before this")
    }

    /// Of the braces from `open` on that the tokens so far opened, the one whose `}` is
    /// missing: a `}` that starts a line closes what was opened on a line indented as far, so
    /// one further to the left has passed over a brace. Without a sign of that, `open` itself.
    fn unclosed_brace(&self, open: Span) -> Span {
        let from = self.toks[..self.pos].iter().rposition(|t| t.span == open).unwrap_or(self.pos);
        let mut braces: Vec<Span> = vec![];
        for (i, t) in self.toks[from..self.pos].iter().enumerate() {
            match t.tok {
                Tok::LBrace => braces.push(t.span),
                Tok::RBrace => {
                    if let (Some(&top), Some(at)) = (braces.last(), self.indent_of(from + i)) {
                        if at < self.line_indent(top) {
                            return top;
                        }
                    }
                    braces.pop();
                }
                _ => {}
            }
        }
        open
    }

    /// How far the line that holds `at` is indented.
    fn line_indent(&self, at: Span) -> usize {
        let line = self.src[..at.lo as usize].rfind('\n').map(|n| n + 1).unwrap_or(0);
        self.src[line..].chars().take_while(|c| *c == ' ' || *c == '\t').count()
    }
}

/// Whether a name is one that types have.
fn a_type(name: &str) -> bool {
    is_type_name(name) || matches!(name, "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32" | "f64" | "bool" | "char" | "str" | "int" | "float" | "string")
}

fn else_if(theirs: &str, at: Span) -> Diagnostic {
    Diagnostic::new("E0001", format!("Uni has no `{}`", theirs), at, "write `else if`, on the line of the `}` before it").suggestion(format!("change `{}` to `else if`", theirs), vec![edit(at, "else if")])
}
