//! The parser: tokens to the syntax tree of `ast.rs`, following SPEC.md section 23.

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::lexer::{self, describe, RawPart, Tok, Token};
use crate::source::Span;

mod foreign;

type PResult<T> = Result<T, Diagnostic>;

pub struct Parser<'a> {
    src: &'a str,
    /// Where the file being parsed starts in `src`: documentation comments are not looked
    /// for before it.
    lo: usize,
    toks: Vec<Token>,
    pos: usize,
    no_struct: bool,
    /// The function about to be parsed is a method, whose name may be a keyword.
    member_fn: bool,
    /// Keep going after a syntax error: the error is recorded and parsing resumes at the
    /// next statement or item, so that the rest of the file is still understood.
    recover: bool,
    errors: Vec<Diagnostic>,
    /// While a `match` guard is parsed, the position of its arm's `=>`: a parenthesized
    /// expression before it is not a closure, as in `Some(n) if (n > 3) => ...`.
    arm_arrow: Option<usize>,
    /// The names C headers are imported as (`import c "sys/time.h"`, or its `as` name): a
    /// header's struct may have a lowercase name, as `c.timeval {}` (SPEC.md section 14).
    c_modules: Vec<String>,
}

/// Parses one file of a program, held at `src[lo..hi]`; spans are offsets into `src`. A
/// syntax error does not end it: every error is returned, with the
/// tree of everything that could be parsed. An editor's file is nearly always wrong
/// somewhere while it is typed, and the rest must still be checked.
pub fn parse_recovering(src: &str, lo: usize, hi: usize) -> (Program, Vec<Diagnostic>) {
    let mut errors = vec![];
    // The lexer stops at an error (an unfinished string, say). The line it is on is left
    // out and the rest is read again.
    let mut scratch: Option<String> = None;
    let lex_started = std::time::Instant::now();
    let toks = loop {
        match lexer::lex_range_recovering(scratch.as_deref().unwrap_or(src), lo, hi, false) {
            Ok((t, soft)) => {
                errors.extend(soft);
                break t;
            }
            Err(d) => {
                let text = scratch.get_or_insert_with(|| src.to_string());
                let at = (d.span.lo as usize).clamp(lo, hi.max(lo));
                let from = text[lo..at].rfind('\n').map(|i| lo + i + 1).unwrap_or(lo);
                let to = text[at..hi].find('\n').map(|i| at + i).unwrap_or(hi);
                let unchanged = text[from..to].trim().is_empty();
                // Characters of several bytes become as many spaces, so offsets stay put.
                let blank: String = " ".repeat(to - from);
                text.replace_range(from..to, &blank);
                errors.push(d);
                if unchanged || errors.len() > 50 {
                    break vec![Token { tok: Tok::Eof, span: Span::new(hi, hi) }];
                }
            }
        }
    };
    crate::timings::add("lex", lex_started.elapsed());
    let parse_started = std::time::Instant::now();
    let mut p = Parser { src, lo, toks, pos: 0, no_struct: false, member_fn: false, recover: true, errors: vec![], arm_arrow: None, c_modules: vec![] };
    let mut program = p.program().unwrap_or(Program { items: vec![], public: vec![], doc: None });
    program.doc = module_doc(src, lo, hi);
    errors.extend(p.errors);
    crate::diag::normalize(&mut errors);
    crate::timings::add("parse", parse_started.elapsed());
    (program, errors)
}

/// Whether `suffix` (`.copy()`, `?` or ` as i64`) written after the expression `text` would go
/// to the last part of it rather than to all of it, as in `a ?? b.copy()`, so that a suggestion
/// has to put `text` in parentheses first. An `if`, a `match` and a closure get them too, for
/// people reading: what follows a closing brace looks like a part of the last branch.
pub fn needs_parens(text: &str, suffix: &str) -> bool {
    let Ok(toks) = lexer::lex_range(text, 0, text.len(), true) else { return false };
    let mut p = Parser { src: text, lo: 0, toks, pos: 0, no_struct: false, member_fn: false, recover: false, errors: vec![], arm_arrow: None, c_modules: vec![] };
    match p.expr() {
        Ok(e) => match e.kind {
            ExprKind::Binary(..) | ExprKind::Range { .. } | ExprKind::If(_) | ExprKind::Match(_) | ExprKind::Closure { .. } | ExprKind::AsyncClosure(_) | ExprKind::Handle { .. } | ExprKind::Jump(_) => true,
            ExprKind::As(..) | ExprKind::Unary(..) | ExprKind::AddrOf(_) => !suffix.starts_with(" as "),
            // `await x?` is `(await x)?`, but `await x.copy()` awaits the copy.
            ExprKind::Await(_) => suffix.starts_with('.'),
            _ => false,
        },
        Err(_) => false,
    }
}

/// The text of a documentation line: `/// text` or `//! text` without the marker and the
/// one space after it. None for any other line, `////` included.
pub fn doc_line<'s>(line: &'s str, marker: &str) -> Option<&'s str> {
    let rest = line.trim_start().strip_prefix(marker)?;
    if rest.starts_with('/') {
        return None;
    }
    let rest = rest.trim_end_matches(['\r', '\n']);
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

/// The `//!` lines at the top of the file at `src[lo..hi]`, before anything but blank lines
/// and other comments.
fn module_doc(src: &str, lo: usize, hi: usize) -> Option<Doc> {
    let mut lines = vec![];
    let (mut first, mut last) = (None, lo);
    let mut at = lo;
    for line in src[lo..hi].split_inclusive('\n') {
        let t = line.trim();
        if let Some(text) = doc_line(line, "//!") {
            lines.push(text.to_string());
            first.get_or_insert(at + line.find("//!").unwrap_or(0));
            last = at + line.trim_end().len();
        } else if !(t.is_empty() || t.starts_with("//")) {
            break;
        }
        at += line.len();
    }
    let lo = first?;
    Some(Doc { text: lines.join("\n"), span: Span::new(lo, last) })
}

fn is_type_name(s: &str) -> bool {
    s.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn prev_span(&self) -> Span {
        if self.pos == 0 {
            self.toks[0].span
        } else {
            self.toks[self.pos - 1].span
        }
    }
    fn advance(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn at(&self, t: &Tok) -> bool {
        self.peek() == t
    }
    fn eat(&mut self, t: &Tok) -> bool {
        if self.at(t) {
            self.advance();
            true
        } else {
            false
        }
    }
    /// Two tokens that touch, such as `>` `=` forming `>=`.
    fn adjacent(&self, n: usize) -> bool {
        let a = self.toks[(self.pos + n).min(self.toks.len() - 1)].span;
        let b = self.toks[(self.pos + n + 1).min(self.toks.len() - 1)].span;
        a.hi == b.lo
    }
    fn at_ge(&self) -> bool {
        self.at(&Tok::Gt) && *self.peek_at(1) == Tok::Eq && self.adjacent(0)
    }
    fn at_shr(&self) -> bool {
        self.at(&Tok::Gt) && *self.peek_at(1) == Tok::Gt && self.adjacent(0)
    }
    fn at_shr_eq(&self) -> bool {
        self.at_shr() && *self.peek_at(2) == Tok::Eq && self.adjacent(1)
    }

    fn error_expected(&self, what: &str) -> Diagnostic {
        if let Some(d) = self.from_another_language(what) {
            return d;
        }
        // `export` is `pub` to the parser; the message names what was written.
        let sp = self.span();
        let found = if self.at(&Tok::Pub) && self.src.get(sp.lo as usize..sp.hi as usize) == Some("export") { "`export`".to_string() } else { describe(self.peek()) };
        // A keyword where a name goes: say that it is one, which "expected a name, found `own`"
        // left to be guessed.
        if what == "a name" && self.at_keyword_name() && !self.at(&Tok::Pub) {
            let text = lexer::token_text(self.peek()).to_string();
            return Diagnostic::new("E0001", format!("expected {}, found the keyword `{}`", what, text), self.span(), format!("`{}` is a keyword, so it cannot be a name", text));
        }
        Diagnostic::new("E0001", format!("expected {}, found {}", what, found), self.span(), format!("expected {} here", what))
    }
    fn expect(&mut self, t: Tok) -> PResult<Span> {
        if self.at(&t) {
            Ok(self.advance().span)
        } else {
            Err(self.error_expected(&format!("`{}`", lexer::token_text(&t))))
        }
    }
    fn ident(&mut self) -> PResult<Ident> {
        match self.peek().clone() {
            Tok::Ident(name) => {
                let span = self.advance().span;
                Ok(Ident { name, span })
            }
            _ => Err(self.error_expected("a name")),
        }
    }
    /// The name of a method or field: a keyword is allowed, since it is always written
    /// after a dot or before a colon (`routes.any(...)`, `token.type`).
    fn member_name(&mut self) -> PResult<Ident> {
        if self.at_keyword_name() {
            let text = lexer::token_text(self.peek()).to_string();
            let span = self.advance().span;
            return Ok(Ident { name: text, span });
        }
        self.ident()
    }
    fn at_keyword_name(&self) -> bool {
        let text = lexer::token_text(self.peek());
        !matches!(self.peek(), Tok::Ident(_) | Tok::SelfKw | Tok::True | Tok::False | Tok::Null | Tok::Newline | Tok::Eof) && !text.is_empty() && text.chars().all(|c| c.is_ascii_lowercase())
    }
    /// Whether a field starts here: a name, or a keyword used as one, then `:`.
    fn at_member_colon(&self) -> bool {
        (matches!(self.peek(), Tok::Ident(_)) || self.at_keyword_name()) && matches!(self.peek_at(1), Tok::Colon)
    }
    /// Whether `pub` is followed by a field: a name, or a keyword used as one, then `:`.
    fn at_pub_field(&mut self) -> bool {
        self.pos += 1;
        let field = self.at_member_colon();
        self.pos -= 1;
        field
    }
    fn skip_newlines(&mut self) {
        while self.at(&Tok::Newline) {
            self.advance();
        }
    }
    fn end_of_statement(&mut self) -> PResult<()> {
        match self.peek() {
            Tok::Newline => {
                self.skip_newlines();
                Ok(())
            }
            Tok::RBrace | Tok::Eof => Ok(()),
            _ if self.unclosed_here() => Ok(()),
            Tok::Semi => Err(Diagnostic::new(
                "E0001",
                "Uni statements end at a newline, not `;`",
                self.span(),
                "remove this `;`",
            )
            .fix("remove the `;`", vec![crate::diag::edit(self.span(), "")])),
            _ => Err(self.error_expected("the end of the line")),
        }
    }

    // ---------- items ----------

    fn program(&mut self) -> PResult<Program> {
        let mut items = vec![];
        let mut public = vec![];
        self.skip_newlines();
        while !self.at(&Tok::Eof) {
            let start = self.pos;
            match self.item().and_then(|i| self.end_of_statement().map(|_| i)) {
                Ok((item, is_pub)) => {
                    items.push(item);
                    public.push(is_pub);
                }
                Err(d) if self.recover => {
                    self.errors.push(d);
                    self.skip_to_item(start);
                }
                Err(d) => return Err(d),
            }
        }
        Ok(Program { items, public, doc: None })
    }

    /// Whether the token at `i` is the first thing on its line, with no indentation.
    fn at_line_start(&self, i: usize) -> bool {
        let lo = self.toks[i].span.lo as usize;
        lo == 0 || self.src.as_bytes()[lo - 1] == b'\n'
    }

    fn starts_item(t: &Tok) -> bool {
        matches!(t, Tok::Fn | Tok::Struct | Tok::Enum | Tok::Const | Tok::Test | Tok::Import | Tok::Interface | Tok::Type | Tok::Pub | Tok::At | Tok::Async | Tok::Extern | Tok::Unsafe)
    }

    /// After an error in an item that began at `start`: on to the next item, which is the
    /// next declaration written at the start of a line.
    fn skip_to_item(&mut self, start: usize) {
        if self.pos == start && !self.at(&Tok::Eof) {
            self.pos += 1;
        }
        while !self.at(&Tok::Eof) && !(Self::starts_item(self.peek()) && self.at_line_start(self.pos)) {
            self.pos += 1;
        }
    }

    /// How far the token at `i` is from the start of its line, if it is the first on it.
    fn indent_of(&self, i: usize) -> Option<usize> {
        let lo = self.toks[i].span.lo as usize;
        let line = self.src[..lo].rfind('\n').map(|n| n + 1).unwrap_or(0);
        if self.src[line..lo].chars().all(|c| c == ' ' || c == '\t') { Some(lo - line) } else { None }
    }

    /// After an error in a member of a struct or enum that began at `start`: on to the next
    /// line indented as that member was, which is the next member or the closing brace.
    /// False if the type's body ended without one (a declaration follows at the margin).
    fn skip_to_member(&mut self, start: usize) -> bool {
        self.member_fn = false;
        let col = self.indent_of(start).unwrap_or(4);
        if self.pos == start && !self.at(&Tok::Eof) {
            self.pos += 1;
        }
        loop {
            if self.at(&Tok::Eof) {
                return false;
            }
            if let Some(c) = self.indent_of(self.pos).filter(|_| !self.at(&Tok::Newline)) {
                if c == col && !self.at(&Tok::RBrace) && self.pos > start {
                    return true;
                }
                if c < col {
                    // The brace that closes the type, or something else at the margin.
                    return self.at(&Tok::RBrace);
                }
            }
            self.pos += 1;
        }
    }

    /// After an error in a statement that began at `start`: on to the next line of the
    /// same block, or to the brace that closes it.
    fn skip_to_statement(&mut self, start: usize) {
        // An error inside the parentheses of `for (var i = 0; ...) {`, which end before the body.
        let mut depth = (self.toks[start].tok == Tok::For && self.toks.get(start + 1).is_some_and(|t| t.tok == Tok::LParen) && self.pos > start + 1) as i32;
        let mut moved = self.pos > start;
        loop {
            match self.peek() {
                Tok::Eof => return,
                // A declaration at the start of a line: the block was never closed.
                t if Self::starts_item(t) && self.at_line_start(self.pos) && moved => return,
                Tok::Newline if depth <= 0 && moved => {
                    self.skip_newlines();
                    return;
                }
                Tok::RBrace if depth <= 0 => {
                    if moved {
                        return;
                    }
                }
                Tok::LBrace | Tok::LParen | Tok::LBracket => depth += 1,
                Tok::RBrace | Tok::RParen | Tok::RBracket => depth -= 1,
                _ => {}
            }
            self.pos += 1;
            moved = true;
        }
    }

    /// The `///` lines right above the token at `self.pos`, which must be the first on its
    /// line. A blank line or another comment between them and the declaration ends them.
    fn doc_here(&self) -> Option<Doc> {
        let at = self.toks[self.pos].span.lo as usize;
        if at < self.lo || at > self.src.len() {
            return None;
        }
        let start = self.src[self.lo..at].rfind('\n').map(|n| self.lo + n + 1).unwrap_or(self.lo);
        if !self.src[start..at].trim().is_empty() {
            return None;
        }
        let mut lines = vec![];
        let mut end = start;
        let mut lo = None;
        while end > self.lo {
            let line_start = self.src[self.lo..end - 1].rfind('\n').map(|n| self.lo + n + 1).unwrap_or(self.lo);
            let line = &self.src[line_start..end - 1];
            let Some(text) = doc_line(line, "///") else { break };
            lines.push(text.to_string());
            lo = Some(line_start + line.find("///").unwrap_or(0));
            end = line_start;
        }
        let lo = lo?;
        lines.reverse();
        let hi = start.saturating_sub(1).max(lo);
        Some(Doc { text: lines.join("\n"), span: Span::new(lo, hi) })
    }

    /// `@name` or `@name(argument)` attributes, each followed by any line breaks.
    fn attrs(&mut self) -> PResult<Vec<Attr>> {
        let mut attrs = vec![];
        while self.at(&Tok::At) {
            let at = self.advance().span;
            // `@export`: `export` is a keyword elsewhere (another spelling of `pub`).
            let name = if self.at(&Tok::Pub) && self.src.get(self.span().lo as usize..self.span().hi as usize) == Some("export") {
                Ident { name: "export".into(), span: self.advance().span }
            } else {
                self.ident()?
            };
            let mut arg = None;
            let mut span = at.to(name.span);
            let mut args = None;
            if self.at(&Tok::LParen) && self.span().lo == name.span.hi {
                self.advance();
                let lo = self.span().lo as usize;
                let mut toks = vec![];
                while !self.at(&Tok::RParen) && !self.at(&Tok::Newline) && !self.at(&Tok::Eof) {
                    toks.push(self.advance());
                }
                let hi = self.span().lo as usize;
                arg = Some(self.src[lo..hi].trim().to_string());
                args = attr_args(&toks);
                span = at.to(self.expect(Tok::RParen)?);
            }
            attrs.push(Attr { name: name.name, span, arg, args });
            self.skip_newlines();
        }
        Ok(attrs)
    }

    fn item(&mut self) -> PResult<(Item, bool)> {
        let doc = self.doc_here();
        let attrs = self.attrs()?;
        let is_pub = self.eat(&Tok::Pub);
        let attrs = if is_pub && attrs.is_empty() { self.attrs()? } else { attrs };
        let mut item = self.item_body(attrs)?;
        item.set_doc(doc);
        Ok((item, is_pub))
    }

    fn item_body(&mut self, attrs: Vec<Attr>) -> PResult<Item> {
        match self.peek().clone() {
            Tok::Fn | Tok::Unsafe | Tok::Async => Ok(Item::Fn(self.fn_decl(attrs)?)),
            Tok::Struct => Ok(Item::Struct(StructDecl { attrs, ..self.struct_decl()? })),
            Tok::Enum => Ok(Item::Enum(EnumDecl { attrs, ..self.enum_decl()? })),
            Tok::Const => {
                self.advance();
                let name = self.ident()?;
                let ty = if self.eat(&Tok::Colon) { Some(self.ty()?) } else { None };
                self.expect(Tok::Eq)?;
                let value = self.expr()?;
                Ok(Item::Const(ConstDecl { attrs, name, ty, value, doc: None }))
            }
            Tok::Test => {
                let lo = self.advance().span;
                let name = match self.peek().clone() {
                    Tok::Str(parts) => {
                        if parts.iter().any(|p| !matches!(p, RawPart::Lit(_))) {
                            return Err(Diagnostic::new(
                                "E0001",
                                "a test's name cannot contain `{...}`".to_string(),
                                self.span(),
                                "a test's name is fixed text; write `\\{` for a brace",
                            ));
                        }
                        self.advance();
                        let mut s = String::new();
                        for p in parts {
                            if let RawPart::Lit(l) = p {
                                s.push_str(&l);
                            }
                        }
                        s
                    }
                    _ => return Err(self.error_expected("the test's name as a string")),
                };
                let body = self.block()?;
                Ok(Item::Test(TestDecl { name, span: lo.to(self.prev_span()), body, attrs }))
            }
            Tok::Import => {
                let lo = self.advance().span;
                let mut c_header = None;
                let mut link = None;
                let mut names = None;
                let mut path = vec![];
                // `import pkg json.parser`: `pkg` followed by a name (not a dot) means a dependency.
                let package = matches!(self.peek(), Tok::Ident(n) if n == "pkg") && matches!(self.peek_at(1), Tok::Ident(_));
                if package {
                    self.advance();
                }
                if matches!(self.peek(), Tok::Ident(n) if n == "c") && matches!(self.peek_at(1), Tok::Str(_)) {
                    self.advance();
                    if let Tok::Str(parts) = self.advance().tok {
                        let mut s = String::new();
                        for p in parts {
                            if let RawPart::Lit(l) = p {
                                s.push_str(&l);
                            }
                        }
                        c_header = Some(s);
                    }
                    if matches!(self.peek(), Tok::Ident(n) if n == "link") {
                        self.advance();
                        match self.advance().tok {
                            Tok::Str(parts) => {
                                let mut s = String::new();
                                for p in parts {
                                    if let RawPart::Lit(l) = p {
                                        s.push_str(&l);
                                    }
                                }
                                link = Some(s);
                            }
                            _ => return Err(Diagnostic::new("E0001", "`link` needs a library name in quotes", self.prev_span(), "as in `link \"m\"`")),
                        }
                    }
                } else {
                    path.push(self.ident()?);
                    while self.eat(&Tok::Dot) {
                        if self.eat(&Tok::LBrace) {
                            // `import a.b.{x, y as z}`
                            let mut list = vec![];
                            loop {
                                self.skip_newlines();
                                if self.at(&Tok::RBrace) {
                                    break;
                                }
                                let n = self.ident()?;
                                let a = if self.eat(&Tok::As) { Some(self.ident()?) } else { None };
                                list.push((n, a));
                                self.skip_newlines();
                                if !self.eat(&Tok::Comma) {
                                    break;
                                }
                            }
                            self.skip_newlines();
                            self.expect(Tok::RBrace)?;
                            names = Some(list);
                            break;
                        }
                        path.push(self.ident()?);
                    }
                }
                let alias = if names.is_none() && self.eat(&Tok::As) { Some(self.ident()?) } else { None };
                if c_header.is_some() {
                    self.c_modules.push(alias.as_ref().map_or("c".to_string(), |a| a.name.clone()));
                }
                Ok(Item::Import(ImportDecl { attrs, path, alias, c_header, link, names, package, span: lo.to(self.prev_span()) }))
            }
            Tok::Interface => {
                self.advance();
                let name = self.ident()?;
                let generics = self.generics()?;
                self.expect(Tok::LBrace)?;
                let mut methods = vec![];
                loop {
                    self.skip_newlines();
                    if self.eat(&Tok::RBrace) {
                        break;
                    }
                    let doc = self.doc_here();
                    let attrs = self.attrs()?;
                    self.member_fn = true;
                    let mut m = self.fn_decl_body(attrs, false)?;
                    m.doc = doc;
                    methods.push(m);
                    if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                        self.end_of_statement()?;
                    }
                }
                Ok(Item::Interface(InterfaceDecl { attrs, name, generics, methods, doc: None }))
            }
            Tok::Type => {
                self.advance();
                let name = self.ident()?;
                let generics = self.generics()?;
                self.expect(Tok::Eq)?;
                let ty = self.ty()?;
                Ok(Item::Alias(AliasDecl { attrs, name, generics, ty, doc: None }))
            }
            Tok::Extern if matches!(self.peek_at(1), Tok::Ident(n) if n == "objc") && matches!(self.peek_at(2), Tok::Ident(n) if n == "class") => {
                let lo = self.advance().span;
                Ok(Item::Struct(StructDecl { attrs, ..self.objc_class(lo, true)? }))
            }
            Tok::Ident(n) if n == "objc" && matches!(self.peek_at(1), Tok::Ident(n) if n == "class") => {
                let lo = self.span();
                Ok(Item::Struct(StructDecl { attrs, ..self.objc_class(lo, false)? }))
            }
            Tok::Extern if self.peek_at(1) == &Tok::Struct => {
                self.advance();
                Ok(Item::Struct(StructDecl { attrs, is_extern: true, ..self.struct_decl()? }))
            }
            Tok::Extern => {
                let lo = self.advance().span;
                let mut f = self.fn_decl_body(attrs, false)?;
                f.is_extern = true;
                f.span = lo.to(f.span);
                Ok(Item::Fn(f))
            }
            // There are no mutable globals (SPEC.md section 5).
            Tok::Var => {
                let at = self.span();
                Err(Diagnostic::new("E0001", "a top-level binding cannot be `var`: there are no mutable globals", at, "only `const` is allowed here")
                    .suggestion("make it a constant: change `var` to `const`", vec![crate::diag::edit(at, "const")]))
            }
            _ => Err(self.error_expected("a declaration (`fn`, `struct`, `enum`, `const`, `import` or `test`)")),
        }
    }


    fn generics(&mut self) -> PResult<Vec<Generic>> {
        let mut out = vec![];
        if self.eat(&Tok::Lt) {
            loop {
                let name = self.ident()?;
                let mut bounds = vec![];
                if self.eat(&Tok::Colon) {
                    bounds.push(self.ty()?);
                    while self.eat(&Tok::Plus) {
                        bounds.push(self.ty()?);
                    }
                }
                out.push(Generic { name, bounds });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::Gt)?;
        }
        Ok(out)
    }

    fn fn_decl(&mut self, attrs: Vec<Attr>) -> PResult<FnDecl> {
        self.fn_decl_body(attrs, true)
    }

    /// A function, or with `body` false an interface method signature.
    fn fn_decl_body(&mut self, attrs: Vec<Attr>, with_body: bool) -> PResult<FnDecl> {
        let lo = self.span();
        let is_unsafe = self.eat(&Tok::Unsafe);
        let is_async = self.eat(&Tok::Async);
        self.expect(Tok::Fn)?;
        let name = if std::mem::take(&mut self.member_fn) { self.member_name()? } else { self.ident()? };
        let generics = self.generics()?;
        self.expect(Tok::LParen)?;
        let mut params = vec![];
        while !self.at(&Tok::RParen) {
            params.push(self.param()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen)?;
        let mut ret = None;
        let mut ret_ref = None;
        let mut ret_mut = false;
// `-> T`, as other languages write what a function returns.
        if self.at(&Tok::Minus) && *self.peek_at(1) == Tok::Gt && self.adjacent(0) {
            let at = self.span().to(self.toks[(self.pos + 1).min(self.toks.len() - 1)].span);
            return Err(Diagnostic::new("E0001", "a function's return type is written after `:`, not `->`", at, "write `:` here, as in `fn f(a: i64): i64`").fix("change `->` to `:`", vec![crate::diag::edit(at, ":")]));
        }
                if self.eat(&Tok::Colon) {
            if self.at(&Tok::Amp) {
                let s = self.advance().span;
                ret_mut = self.eat(&Tok::Mut);
                ret_ref = Some(s);
            }
            ret = Some(self.ty()?);
        }
        let body = if with_body { self.block()? } else { Block { stmts: vec![], span: self.prev_span() } };
        Ok(FnDecl { name, attrs, generics, params, ret, ret_ref, ret_mut, body, is_unsafe, is_async, is_extern: false, public: false, span: lo.to(self.prev_span()), doc: None })
    }

    fn param(&mut self) -> PResult<Param> {
        let lo = self.span();
        let mode = if self.eat(&Tok::Mut) {
            ParamMode::Mut
        } else if self.eat(&Tok::Own) {
            ParamMode::Own
        } else {
            ParamMode::Read
        };
        if self.at(&Tok::SelfKw) {
            let span = self.advance().span;
            return Ok(Param {
                mode,
                name: Ident { name: "self".into(), span },
                ty: None,
                default: None,
                span: lo.to(span),
                is_self: true,
            });
        }
        let name = self.ident()?;
        let span = lo.to(name.span);
        self.expect(Tok::Colon)?;
        let ty = self.ty()?;
        let default = if self.eat(&Tok::Eq) { Some(self.expr()?) } else { None };
        Ok(Param { mode, name, ty: Some(ty), default, span, is_self: false })
    }

    fn implements(&mut self) -> PResult<Vec<TypeExpr>> {
        let mut out = vec![];
        if self.eat(&Tok::Implements) {
            out.push(self.ty()?);
            while self.eat(&Tok::Comma) {
                out.push(self.ty()?);
            }
        }
        Ok(out)
    }

    fn field(&mut self) -> PResult<Field> {
        let name = self.member_name()?;
        self.expect(Tok::Colon)?;
        let ty = self.ty()?;
        let default = if self.eat(&Tok::Eq) { Some(self.expr()?) } else { None };
        Ok(Field { name, ty, default, public: false, doc: None, attrs: vec![] })
    }

    /// `objc class Name: Super, Protocol { ... }`, after `extern` if there is one: a struct
    /// whose methods of an `extern` class have no bodies.
    fn objc_class(&mut self, lo: Span, is_extern: bool) -> PResult<StructDecl> {
        self.advance(); // objc
        self.advance(); // class
        let name = self.ident()?;
        let span = lo.to(name.span);
        let mut supers = vec![];
        if self.eat(&Tok::Colon) {
            supers.push(self.ty()?);
            while self.eat(&Tok::Comma) {
                supers.push(self.ty()?);
            }
        }
        let mut s = self.struct_members(name, vec![], vec![], is_extern)?;
        s.objc = Some(ObjcClass { supers, is_extern, span });
        Ok(s)
    }

    fn struct_decl(&mut self) -> PResult<StructDecl> {
        self.expect(Tok::Struct)?;
        let name = self.ident()?;
        let generics = self.generics()?;
        let implements = self.implements()?;
        self.struct_members(name, generics, implements, false)
    }

    /// The braces of a struct; with `signatures`, methods are declared without bodies.
    fn struct_members(&mut self, name: Ident, generics: Vec<Generic>, implements: Vec<TypeExpr>, signatures: bool) -> PResult<StructDecl> {
        self.expect(Tok::LBrace)?;
        let mut fields = vec![];
        let mut methods = vec![];
        loop {
            self.skip_newlines();
            if self.eat(&Tok::RBrace) {
                break;
            }
            let start = self.pos;
            let doc = self.doc_here();
            let member = (|| -> PResult<()> {
                let attrs = self.attrs()?;
                // `pub name: T` is a public field; `pub: T` a field named `pub`.
                let public_field = self.at(&Tok::Pub) && !self.at_member_colon() && self.at_pub_field();
                if matches!(self.peek(), Tok::At | Tok::Fn | Tok::Unsafe | Tok::Async | Tok::Pub) && !self.at_member_colon() && !public_field {
                    let public = self.eat(&Tok::Pub);
                    let attrs = if public && attrs.is_empty() { self.attrs()? } else { attrs };
                    self.member_fn = true;
                    let mut f = self.fn_decl_body(attrs, !signatures)?;
                    f.public = public;
                    f.doc = doc.clone();
                    methods.push(f);
                    if !self.at(&Tok::RBrace) {
                        self.end_of_statement()?;
                    }
                } else {
                    let public = self.eat(&Tok::Pub);
                    let mut f = self.field()?;
                    f.public = public;
                    f.doc = doc.clone();
                    f.attrs = attrs;
                    fields.push(f);
                    if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                        self.end_of_statement()?;
                    }
                }
                Ok(())
            })();
            match member {
                Ok(()) => {}
                Err(d) if self.recover => {
                    self.errors.push(d);
                    if !self.skip_to_member(start) {
                        break;
                    }
                }
                Err(d) => return Err(d),
            }
        }
        Ok(StructDecl { attrs: vec![], name, generics, implements, fields, methods, doc: None, is_extern: false, objc: None })
    }

    fn enum_decl(&mut self) -> PResult<EnumDecl> {
        self.expect(Tok::Enum)?;
        let name = self.ident()?;
        let generics = self.generics()?;
        let implements = self.implements()?;
        self.expect(Tok::LBrace)?;
        let mut variants = vec![];
        let mut methods = vec![];
        loop {
            self.skip_newlines();
            if self.eat(&Tok::RBrace) {
                break;
            }
            let start = self.pos;
            let doc = self.doc_here();
            let member = (|| -> PResult<()> {
                let attrs = self.attrs()?;
                if matches!(self.peek(), Tok::At | Tok::Fn | Tok::Unsafe | Tok::Async | Tok::Pub) && !self.at_member_colon() {
                    let public = self.eat(&Tok::Pub);
                    let attrs = if public && attrs.is_empty() { self.attrs()? } else { attrs };
                    self.member_fn = true;
                    let mut f = self.fn_decl(attrs)?;
                    f.public = public;
                    f.doc = doc.clone();
                    methods.push(f);
                    if !self.at(&Tok::RBrace) {
                        self.end_of_statement()?;
                    }
                    return Ok(());
                }
                let vname = self.ident()?;
                let mut fields = vec![];
                if self.eat(&Tok::LParen) {
                    while !self.at(&Tok::RParen) {
                        fields.push(self.field()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(Tok::RParen)?;
                }
                variants.push(Variant { attrs, name: vname, fields, doc: doc.clone() });
                if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                    self.end_of_statement()?;
                }
                Ok(())
            })();
            match member {
                Ok(()) => {}
                Err(d) if self.recover => {
                    self.errors.push(d);
                    if !self.skip_to_member(start) {
                        break;
                    }
                }
                Err(d) => return Err(d),
            }
        }
        Ok(EnumDecl { attrs: vec![], name, generics, implements, variants, methods, doc: None })
    }

    // ---------- types ----------

    pub fn ty(&mut self) -> PResult<TypeExpr> {
        let lo = self.span();
        let mut t = self.ty_atom()?;
        while self.at(&Tok::Question) {
            self.advance();
            t = TypeExpr::Optional(Box::new(t), lo.to(self.prev_span()));
        }
        Ok(t)
    }

    /// A type without a trailing `?`: `weak Folder?` is an optional weak handle.
    fn ty_atom(&mut self) -> PResult<TypeExpr> {
        let lo = self.span();
        let t = match self.peek().clone() {
            Tok::LBracket => {
                self.advance();
                let elem = self.ty()?;
                if self.eat(&Tok::Semi) {
                    let n = self.expr()?;
                    self.expect(Tok::RBracket)?;
                    TypeExpr::Array(Box::new(elem), Box::new(n), lo.to(self.prev_span()))
                } else {
                    self.expect(Tok::RBracket)?;
                    TypeExpr::Slice(Box::new(elem), lo.to(self.prev_span()))
                }
            }
            Tok::LParen => {
                self.advance();
                let mut elems = vec![];
                while !self.at(&Tok::RParen) {
                    elems.push(self.ty()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen)?;
                if elems.len() < 2 {
                    return Err(Diagnostic::new("E0001", "a tuple type needs at least two elements", lo.to(self.prev_span()), "here"));
                }
                TypeExpr::Tuple(elems, lo.to(self.prev_span()))
            }
            Tok::Void => {
                self.advance();
                TypeExpr::Void(lo)
            }
            Tok::Fn | Tok::Extern => {
                let c = self.eat(&Tok::Extern);
                self.expect(Tok::Fn)?;
                self.expect(Tok::LParen)?;
                let mut params = vec![];
                let mut modes = vec![];
                while !self.at(&Tok::RParen) {
                    // `fn(mut S, own T)`: a function value may change or take its argument.
                    let mode_span = self.span();
                    let mode = if self.eat(&Tok::Mut) {
                        ParamMode::Mut
                    } else if self.eat(&Tok::Own) {
                        ParamMode::Own
                    } else {
                        ParamMode::Read
                    };
                    if c && mode != ParamMode::Read {
                        return Err(Diagnostic::new("E0001", "an `extern fn` type takes its parameters by value, so they cannot be `mut` or `own`", mode_span, "remove this"));
                    }
                    params.push(self.ty()?);
                    modes.push(mode);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen)?;
                let ret = if self.eat(&Tok::Colon) { Some(Box::new(self.ty()?)) } else { None };
                if c {
                    TypeExpr::CFn(params, ret, lo.to(self.prev_span()))
                } else {
                    TypeExpr::Fn(params, ret, lo.to(self.prev_span()), modes)
                }
            }
            Tok::Star => {
                self.advance();
                let inner = self.ty_atom()?;
                TypeExpr::Ptr(Box::new(inner), lo.to(self.prev_span()))
            }
            Tok::Shared | Tok::Weak => {
                let weak = self.at(&Tok::Weak);
                self.advance();
                let mutable = self.eat(&Tok::Mut);
                let inner = self.ty_atom()?;
                TypeExpr::Handle { weak, mutable, inner: Box::new(inner), span: lo.to(self.prev_span()) }
            }
            Tok::Any => {
                self.advance();
                let mut name = self.ident()?;
                // `any shapes.Shape`: an interface from another module, kept as one dotted name.
                if self.eat(&Tok::Dot) {
                    let item = self.ident()?;
                    name = Ident { name: format!("{}.{}", name.name, item.name), span: name.span.to(item.span) };
                }
                TypeExpr::Any(name, lo.to(self.prev_span()))
            }
            Tok::Ident(_) => {
                let name = self.ident()?;
                if self.at(&Tok::Dot) {
                    self.advance();
                    let item = self.ident()?;
                    let mut args = vec![];
                    if self.at(&Tok::Lt) {
                        self.advance();
                        loop {
                            args.push(self.ty()?);
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                        self.expect(Tok::Gt)?;
                    }
                    return Ok(TypeExpr::Qualified(name, item, args, lo.to(self.prev_span())));
                }
                let mut args = vec![];
                if self.at(&Tok::Lt) {
                    self.advance();
                    loop {
                        args.push(self.ty()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(Tok::Gt)?;
                }
                TypeExpr::Named { name, args, span: lo.to(self.prev_span()) }
            }
            _ => return Err(self.error_expected("a type")),
        };
        Ok(t)
    }

    /// Tries to read `<T, U>` as type arguments in an expression. Restores the position on failure.
    fn try_type_args(&mut self) -> Option<Vec<TypeExpr>> {
        if !self.at(&Tok::Lt) {
            return None;
        }
        let save = self.pos;
        self.advance();
        let mut args = vec![];
        let ok = loop {
            match self.ty() {
                Ok(t) => args.push(t),
                Err(_) => break false,
            }
            if self.eat(&Tok::Comma) {
                continue;
            }
            break self.eat(&Tok::Gt);
        };
        if ok && matches!(self.peek(), Tok::LParen | Tok::Dot | Tok::LBrace) {
            Some(args)
        } else {
            self.pos = save;
            None
        }
    }

    // ---------- statements ----------

    pub fn block(&mut self) -> PResult<Block> {
        let lo = self.expect(Tok::LBrace)?;
        let saved = self.no_struct;
        self.no_struct = false;
        let mut stmts = vec![];
        loop {
            self.skip_newlines();
            if self.at(&Tok::RBrace) {
                break;
            }
            if let Some(d) = self.unclosed(lo) {
                if !self.recover {
                    return Err(d);
                }
                // Said once, for the innermost block; the ones around it end here too.
                if !self.unclosed_here() {
                    self.errors.push(d);
                }
                self.no_struct = saved;
                return Ok(Block { stmts, span: lo.to(self.prev_span()) });
            }
            let start = self.pos;
            match self.stmt().and_then(|s| self.end_of_statement().map(|_| s)) {
                Ok(s) => stmts.push(s),
                Err(d) if self.recover => {
                    self.errors.push(d);
                    self.skip_to_statement(start);
                    if Self::starts_item(self.peek()) && self.at_line_start(self.pos) {
                        self.no_struct = saved;
                        return Ok(Block { stmts, span: lo.to(self.prev_span()) });
                    }
                }
                Err(d) => return Err(d),
            }
        }
        let hi = self.expect(Tok::RBrace)?;
        self.no_struct = saved;
        Ok(Block { stmts, span: lo.to(hi) })
    }

    fn binding(&mut self) -> PResult<Binding> {
        match self.peek().clone() {
            Tok::Ident(n) if n == "_" => Ok(Binding::Discard(self.advance().span)),
            Tok::Ident(_) => Ok(Binding::Name(self.ident()?)),
            Tok::LParen => {
                let lo = self.advance().span;
                let mut items = vec![];
                while !self.at(&Tok::RParen) {
                    items.push(self.binding()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                let hi = self.expect(Tok::RParen)?;
                Ok(Binding::Tuple(items, lo.to(hi)))
            }
            _ => Err(self.error_expected("a name")),
        }
    }

    fn header_expr(&mut self) -> PResult<Expr> {
        let saved = self.no_struct;
        self.no_struct = true;
        let e = self.expr();
        self.no_struct = saved;
        e
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let lo = self.span();
        // `let x = ...` from other languages (SPEC.md section 5: `let` does not exist).
        if matches!(self.peek(), Tok::Ident(w) if w == "let") && matches!(self.peek_at(1), Tok::Ident(_)) {
            let at = self.span();
            return Err(Diagnostic::new("E0001", "Uni has no `let`: a binding is `const`, or `var` when it changes", at, "write `const` or `var` here")
                .suggestion("write `const`", vec![crate::diag::edit(at, "const")])
                .suggestion("write `var`", vec![crate::diag::edit(at, "var")]));
        }
        if matches!(self.peek(), Tok::Ident(w) if w == "select") && matches!(self.peek_at(1), Tok::LBrace) {
            return self.select_stmt();
        }
        match self.peek().clone() {
            Tok::Const | Tok::Var => {
                let is_var = self.at(&Tok::Var);
                let kw = self.advance().span;
                let binding = self.binding()?;
                let ty = if self.eat(&Tok::Colon) { Some(self.ty()?) } else { None };
                self.expect(Tok::Eq)?;
                let value = self.expr()?;
                Ok(Stmt::Let { kw, is_var, binding, ty, value })
            }
            Tok::Mut => {
                let kw = self.advance().span;
                let name = self.ident()?;
                let ty = if self.eat(&Tok::Colon) { Some(self.ty()?) } else { None };
                self.expect(Tok::Eq)?;
                let value = self.expr()?;
                Ok(Stmt::MutLet { kw, name, ty, value })
            }
            Tok::While => {
                self.advance();
                // `while const x = next() { ... }` is `while true { if const x = next() { ... } else { break } }`.
                if self.at(&Tok::Const) {
                    let kw = self.advance().span;
                    let binding = self.binding()?;
                    self.expect(Tok::Eq)?;
                    let value = self.header_expr()?;
                    let body = self.block()?;
                    let span = lo.to(self.prev_span());
                    let stop = Block { stmts: vec![Stmt::Break(kw)], span: kw };
                    let test = IfExpr { cond: Cond::Let { binding, value, kw }, then: body, else_: Some(Else::Block(stop)), span };
                    let step = Stmt::Expr(Expr { kind: ExprKind::If(Box::new(test)), span });
                    return Ok(Stmt::While { cond: Expr { kind: ExprKind::Bool(true), span: kw }, body: Block { stmts: vec![step], span } });
                }
                let cond = self.header_expr()?;
                let body = self.block()?;
                Ok(Stmt::While { cond, body })
            }
            Tok::For => {
                self.advance();
                let is_mut = self.eat(&Tok::Mut);
                let first = self.binding()?;
                let second = if self.eat(&Tok::Comma) { Some(self.binding()?) } else { None };
                self.expect(Tok::In)?;
                let iter = self.header_expr()?;
                let body = self.block()?;
                Ok(Stmt::For { is_mut, first, second, iter, body, span: lo.to(self.prev_span()) })
            }
            Tok::Return | Tok::Break | Tok::Continue => self.jump(),
            Tok::Assert => {
                self.advance();
                let cond = self.expr()?;
                Ok(Stmt::Assert { cond, span: lo.to(self.prev_span()) })
            }
            Tok::Defer => {
                self.advance();
                let expr = self.expr()?;
                Ok(Stmt::Defer { expr, span: lo.to(self.prev_span()) })
            }
            Tok::Unsafe => {
                self.advance();
                let body = self.block()?;
                Ok(Stmt::Unsafe { body })
            }
            _ => {
                let target = self.expr()?;
                self.assignment(target)
            }
        }
    }

    /// An expression statement, or an assignment when an assignment operator follows `target`.
    fn assignment(&mut self, target: Expr) -> PResult<Stmt> {
        let op = match self.peek() {
            Tok::Eq => Some(None),
            Tok::PlusEq => Some(Some(BinOp::Add)),
            Tok::MinusEq => Some(Some(BinOp::Sub)),
            Tok::StarEq => Some(Some(BinOp::Mul)),
            Tok::SlashEq => Some(Some(BinOp::Div)),
            Tok::PercentEq => Some(Some(BinOp::Rem)),
            Tok::AmpEq => Some(Some(BinOp::BitAnd)),
            Tok::PipeEq => Some(Some(BinOp::BitOr)),
            Tok::CaretEq => Some(Some(BinOp::BitXor)),
            Tok::ShlEq => Some(Some(BinOp::Shl)),
            _ if self.at_shr_eq() => Some(Some(BinOp::Shr)),
            _ => None,
        };
        if let Some(op) = op {
            let op_lo = self.span();
            if op == Some(BinOp::Shr) {
                self.advance();
                self.advance();
            }
            self.advance();
            let op_span = op_lo.to(self.prev_span());
            let value = self.expr()?;
            return Ok(Stmt::Assign { target, op, op_span, value });
        }
        Ok(Stmt::Expr(target))
    }

    /// `return [value]`, `break` or `continue`: a statement, the right side of `??`, or the
    /// body of a `match` arm.
    fn jump(&mut self) -> PResult<Stmt> {
        let lo = self.span();
        match self.peek() {
            Tok::Break => Ok(Stmt::Break(self.advance().span)),
            Tok::Continue => Ok(Stmt::Continue(self.advance().span)),
            _ => {
                self.expect(Tok::Return)?;
                let value = if matches!(self.peek(), Tok::Newline | Tok::RBrace | Tok::Eof | Tok::Comma | Tok::RParen | Tok::RBracket) { None } else { Some(self.expr()?) };
                Ok(Stmt::Return { value, span: lo.to(self.prev_span()) })
            }
        }
    }

    fn if_expr(&mut self) -> PResult<IfExpr> {
        let lo = self.expect(Tok::If)?;
        let cond = if self.at(&Tok::Const) {
            let kw = self.advance().span;
            let binding = self.binding()?;
            self.expect(Tok::Eq)?;
            let value = self.header_expr()?;
            Cond::Let { binding, value, kw }
        } else {
            Cond::Expr(self.header_expr()?)
        };
        let then = self.block()?;
        // `else` may start the next line.
        let save = self.pos;
        self.skip_newlines();
        let else_ = if self.eat(&Tok::Else) {
            if self.at(&Tok::If) {
                Some(Else::If(Box::new(self.if_expr()?)))
            } else {
                Some(Else::Block(self.block()?))
            }
        } else {
            self.pos = save;
            None
        };
        Ok(IfExpr { cond, then, else_, span: lo.to(self.prev_span()) })
    }

    fn match_expr(&mut self) -> PResult<MatchExpr> {
        let lo = self.expect(Tok::Match)?;
        let scrutinee = self.header_expr()?;
        let head = lo.to(scrutinee.span);
        self.expect(Tok::LBrace)?;
        let saved = self.no_struct;
        self.no_struct = false;
        let mut arms = vec![];
        loop {
            self.skip_newlines();
            if self.at(&Tok::RBrace) {
                break;
            }
            let alo = self.span();
            let mut pats = vec![self.pattern()?];
            while self.eat(&Tok::Pipe) {
                pats.push(self.pattern()?);
            }
            let guard = if self.eat(&Tok::If) {
                let saved = self.arm_arrow;
                self.arm_arrow = self.arrow_ahead();
                let g = self.expr();
                self.arm_arrow = saved;
                Some(g?)
            } else {
                None
            };
            self.expect(Tok::FatArrow)?;
            let body = self.arm_body()?;
            arms.push(Arm { pats, guard, body, span: alo.to(self.prev_span()) });
            if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                self.end_of_statement()?;
            }
        }
        self.expect(Tok::RBrace)?;
        self.no_struct = saved;
        Ok(MatchExpr { scrutinee, arms, head })
    }

    /// What follows the `=>` of a `match` or `select` arm.
    fn arm_body(&mut self) -> PResult<ArmBody> {
        if self.at(&Tok::LBrace) {
            return Ok(ArmBody::Block(self.block()?));
        }
        // `None => return 0` and `Some(x) => total += x` are statements in a block of their own.
        let lo = self.span();
        let s = if matches!(self.peek(), Tok::Return | Tok::Break | Tok::Continue) {
            self.jump()?
        } else {
            let e = self.expr()?;
            self.assignment(e)?
        };
        Ok(match s {
            Stmt::Expr(e) => ArmBody::Expr(e),
            s => ArmBody::Block(Block { stmts: vec![s], span: lo.to(self.prev_span()) }),
        })
    }

    /// `select { [const x =] wait => body ... }`. `select` is a keyword only here, at the start
    /// of a statement and before `{`, where a name could not stand, so it stays a name elsewhere.
    fn select_stmt(&mut self) -> PResult<Stmt> {
        let lo = self.advance().span;
        self.expect(Tok::LBrace)?;
        let saved = self.no_struct;
        self.no_struct = false;
        let mut arms = vec![];
        loop {
            self.skip_newlines();
            if self.at(&Tok::RBrace) {
                break;
            }
            let binding = if self.at(&Tok::Const) {
                let kw = self.advance().span;
                let b = self.binding()?;
                self.expect(Tok::Eq)?;
                Some((kw, b))
            } else if matches!(self.peek(), Tok::Ident(n) if n == "_") && matches!(self.peek_at(1), Tok::Eq) {
                let s = self.advance().span;
                self.advance();
                Some((s, Binding::Discard(s)))
            } else {
                None
            };
            let saved_arrow = self.arm_arrow;
            self.arm_arrow = self.arrow_ahead();
            let wait = self.expr();
            self.arm_arrow = saved_arrow;
            let wait = wait?;
            self.expect(Tok::FatArrow)?;
            let body = self.arm_body()?;
            arms.push(SelectArm { binding, wait, body });
            if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                self.end_of_statement()?;
            }
        }
        self.expect(Tok::RBrace)?;
        self.no_struct = saved;
        Ok(Stmt::Select { arms, span: lo.to(self.prev_span()) })
    }

    fn pattern(&mut self) -> PResult<Pattern> {
        let lo = self.span();
        match self.peek().clone() {
            Tok::Ident(n) if n == "_" => Ok(Pattern::Wild(self.advance().span)),
            Tok::Ident(n) if is_type_name(&n) => {
                let name = self.ident()?;
                // `Shape.Circle(r)`: the type is known in a pattern (SPEC.md section 9.2).
                if self.at(&Tok::Dot) && matches!(self.peek_at(1), Tok::Ident(v) if is_type_name(v)) {
                    let dot = self.span();
                    return Err(Diagnostic::new("E0001", "a pattern names a variant without its type", name.span.to(dot), "write the variant's name alone")
                        .fix(format!("remove `{}.`", name.name), vec![crate::diag::edit(name.span.to(dot), "")]));
                }
                let args = if self.eat(&Tok::LParen) {
                    let mut args = vec![];
                    while !self.at(&Tok::RParen) {
                        args.push(self.pattern()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(Tok::RParen)?;
                    Some(args)
                } else {
                    None
                };
                Ok(Pattern::Variant { name, args, span: lo.to(self.prev_span()) })
            }
            Tok::Ident(_) => Ok(Pattern::Bind(self.ident()?)),
            Tok::Mut => {
                self.advance();
                Ok(Pattern::MutBind(self.ident()?))
            }
            Tok::Minus => {
                self.advance();
                match self.peek().clone() {
                    Tok::Int(text) => {
                        self.advance();
                        Ok(Pattern::Int { text, neg: true, span: lo.to(self.prev_span()) })
                    }
                    _ => Err(self.error_expected("a number")),
                }
            }
            Tok::Int(text) => {
                self.advance();
                Ok(Pattern::Int { text, neg: false, span: lo })
            }
            Tok::Char(c) => {
                self.advance();
                Ok(Pattern::Char(c, lo))
            }
            Tok::True | Tok::False => {
                let v = self.at(&Tok::True);
                self.advance();
                Ok(Pattern::Bool(v, lo))
            }
            Tok::Str(parts) => {
                self.advance();
                let mut s = String::new();
                for p in parts {
                    match p {
                        RawPart::Lit(l) => s.push_str(&l),
                        RawPart::Expr { .. } => {
                            return Err(Diagnostic::new("E0001", "a pattern cannot contain interpolation", lo, "use a plain string here"))
                        }
                    }
                }
                Ok(Pattern::Str(s, lo))
            }
            Tok::LParen => {
                self.advance();
                let mut items = vec![];
                while !self.at(&Tok::RParen) {
                    items.push(self.pattern()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen)?;
                if items.len() == 1 {
                    return Ok(items.pop().unwrap());
                }
                Ok(Pattern::Tuple(items, lo.to(self.prev_span())))
            }
            _ => Err(self.error_expected("a pattern")),
        }
    }

    // ---------- expressions ----------

    pub fn expr(&mut self) -> PResult<Expr> {
        let l = self.or()?;
        if self.at(&Tok::QQ) {
            self.advance();
            // `opt ?? return 0`: the right side may leave instead of giving a value.
            let r = if matches!(self.peek(), Tok::Return | Tok::Break | Tok::Continue) {
                let lo = self.span();
                let s = self.jump()?;
                Expr { kind: ExprKind::Jump(Box::new(s)), span: lo.to(self.prev_span()) }
            } else {
                // `??` groups to the right: `a ?? b ?? c` is `a ?? (b ?? c)` (SPEC.md section 6).
                self.expr()?
            };
            return Ok(bin(BinOp::Coalesce, l, r));
        }
        Ok(l)
    }

    fn or(&mut self) -> PResult<Expr> {
        let mut l = self.and()?;
        while self.eat(&Tok::OrOr) {
            let r = self.and()?;
            l = bin(BinOp::Or, l, r);
        }
        Ok(l)
    }

    fn and(&mut self) -> PResult<Expr> {
        let mut l = self.cmp()?;
        while self.eat(&Tok::AndAnd) {
            let r = self.cmp()?;
            l = bin(BinOp::And, l, r);
        }
        Ok(l)
    }

    fn cmp_op(&self) -> Option<(BinOp, usize)> {
        Some(match self.peek() {
            Tok::EqEq => (BinOp::Eq, 1),
            Tok::Ne => (BinOp::Ne, 1),
            Tok::Lt => (BinOp::Lt, 1),
            Tok::Le => (BinOp::Le, 1),
            Tok::Gt if self.at_ge() => (BinOp::Ge, 2),
            Tok::Gt if !self.at_shr() => (BinOp::Gt, 1),
            _ => return None,
        })
    }

    fn cmp(&mut self) -> PResult<Expr> {
        let l = self.range()?;
        if let Some((op, n)) = self.cmp_op() {
            for _ in 0..n {
                self.advance();
            }
            let r = self.range()?;
            if self.cmp_op().is_some() {
                return Err(Diagnostic::new(
                    "E0001",
                    "comparisons cannot be chained",
                    self.span(),
                    "a second comparison here",
                ));
            }
            return Ok(bin(op, l, r));
        }
        Ok(l)
    }

    fn range(&mut self) -> PResult<Expr> {
        let l = self.bitor()?;
        if self.at(&Tok::DotDot) || self.at(&Tok::DotDotEq) {
            let inclusive = self.at(&Tok::DotDotEq);
            self.advance();
            let r = self.bitor()?;
            let span = l.span.to(r.span);
            return Ok(Expr { kind: ExprKind::Range { lo: Box::new(l), hi: Box::new(r), inclusive }, span });
        }
        Ok(l)
    }

    fn bitor(&mut self) -> PResult<Expr> {
        let mut l = self.bitxor()?;
        while self.eat(&Tok::Pipe) {
            let r = self.bitxor()?;
            l = bin(BinOp::BitOr, l, r);
        }
        Ok(l)
    }

    fn bitxor(&mut self) -> PResult<Expr> {
        let mut l = self.bitand()?;
        while self.eat(&Tok::Caret) {
            let r = self.bitand()?;
            l = bin(BinOp::BitXor, l, r);
        }
        Ok(l)
    }

    fn bitand(&mut self) -> PResult<Expr> {
        let mut l = self.shift()?;
        while self.eat(&Tok::Amp) {
            let r = self.shift()?;
            l = bin(BinOp::BitAnd, l, r);
        }
        Ok(l)
    }

    fn shift(&mut self) -> PResult<Expr> {
        let mut l = self.add()?;
        loop {
            if self.at(&Tok::Shl) {
                self.advance();
                let r = self.add()?;
                l = bin(BinOp::Shl, l, r);
            } else if self.at_shr() && !self.at_shr_eq() {
                self.advance();
                self.advance();
                let r = self.add()?;
                l = bin(BinOp::Shr, l, r);
            } else {
                return Ok(l);
            }
        }
    }

    fn add(&mut self) -> PResult<Expr> {
        let mut l = self.mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                Tok::PlusPct => BinOp::AddWrap,
                Tok::MinusPct => BinOp::SubWrap,
                _ => return Ok(l),
            };
            self.advance();
            let r = self.mul()?;
            l = bin(op, l, r);
        }
    }

    fn mul(&mut self) -> PResult<Expr> {
        let mut l = self.cast()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Rem,
                Tok::StarPct => BinOp::MulWrap,
                _ => return Ok(l),
            };
            self.advance();
            let r = self.cast()?;
            l = bin(op, l, r);
        }
    }

    fn cast(&mut self) -> PResult<Expr> {
        let mut e = self.unary()?;
        while self.eat(&Tok::As) {
            let t = self.ty()?;
            let span = e.span.to(t.span());
            e = Expr { kind: ExprKind::As(Box::new(e), t), span };
        }
        Ok(e)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let lo = self.span();
        let op = match self.peek() {
            // `a--b` subtracts `-b`; with nothing after them, the signs are another language's.
            Tok::Minus if self.at_second_sign() && (self.line_ends_here() || matches!(self.peek_at(1), Tok::RParen | Tok::RBracket | Tok::Comma)) => return Err(self.no_steps()),
            Tok::Minus => UnOp::Neg,
            Tok::Bang => UnOp::Not,
            Tok::Tilde => UnOp::BitNot,
            Tok::Amp => {
                self.advance();
                let e = self.unary()?;
                let span = lo.to(e.span);
                return Ok(Expr { kind: ExprKind::AddrOf(Box::new(e)), span });
            }
            _ => return self.postfix(),
        };
        self.advance();
        let e = self.unary()?;
        let span = lo.to(e.span);
        Ok(Expr { kind: ExprKind::Unary(op, Box::new(e)), span })
    }

    fn call_args(&mut self) -> PResult<Vec<Arg>> {
        let saved = self.no_struct;
        self.no_struct = false;
        let mut args = vec![];
        while !self.at(&Tok::RParen) {
            let name = if self.at_member_colon() {
                let n = self.member_name()?;
                self.advance();
                Some(n)
            } else {
                None
            };
            let mut_span = if self.at(&Tok::Mut) { Some(self.advance().span) } else { None };
            let value = self.expr()?;
            args.push(Arg { name, mut_span, value });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen)?;
        self.no_struct = saved;
        Ok(args)
    }

    fn postfix(&mut self) -> PResult<Expr> {
        // `await x?` is `(await x)?`: the operand stops before `?` and `!`.
        if self.at(&Tok::Await) {
            let lo = self.advance().span;
            let first = self.primary()?;
            let operand = self.postfix_ops(first, true)?;
            let span = lo.to(operand.span);
            let e = Expr { kind: ExprKind::Await(Box::new(operand)), span };
            return self.postfix_ops(e, false);
        }
        let e = self.primary()?;
        self.postfix_ops(e, false)
    }

    fn postfix_ops(&mut self, mut e: Expr, stop_at_try: bool) -> PResult<Expr> {
        loop {
            if stop_at_try && matches!(self.peek(), Tok::Question | Tok::Bang) {
                return Ok(e);
            }
            match self.peek().clone() {
                Tok::LParen => {
                    self.advance();
                    let mut args = self.call_args()?;
                    // A block right after the arguments is a closure passed last: `repeat(3) { ... }`.
                    if self.at(&Tok::LBrace) && !self.no_struct {
                        let block = self.block()?;
                        let bspan = block.span;
                        let value = Expr { kind: ExprKind::Closure { params: vec![], body: Box::new(ClosureBody::Block(block)), trailing: true }, span: bspan };
                        args.push(Arg { name: None, mut_span: None, value });
                    }
                    let span = e.span.to(self.prev_span());
                    e = Expr { kind: ExprKind::Call { callee: Box::new(e), args }, span };
                }
                Tok::LBracket => {
                    self.advance();
                    let saved = self.no_struct;
                    self.no_struct = false;
                    let idx = self.expr()?;
                    self.no_struct = saved;
                    self.expect(Tok::RBracket)?;
                    let span = e.span.to(self.prev_span());
                    e = Expr { kind: ExprKind::Index(Box::new(e), Box::new(idx)), span };
                }
                Tok::Dot => {
                    self.advance();
                    match self.peek().clone() {
                        Tok::Int(text) => {
                            let s = self.advance().span;
                            let n: u32 = text.parse().map_err(|_| Diagnostic::new("E0001", "invalid tuple field", s, "expected a field number"))?;
                            let span = e.span.to(s);
                            e = Expr { kind: ExprKind::TupleField(Box::new(e), n, s), span };
                        }
                        Tok::Star => {
                            let s = self.advance().span;
                            let span = e.span.to(s);
                            e = Expr { kind: ExprKind::Deref(Box::new(e)), span };
                        }
                        // After a dot a keyword is just a name, as in `items.iter().any(f)`.
                        ref t if lexer::token_text(t).chars().all(|c| c.is_ascii_lowercase()) && *t != Tok::Newline => {
                            let text = lexer::token_text(t).to_string();
                            let s = self.advance().span;
                            let name = Ident { name: text, span: s };
                            let span = e.span.to(name.span);
                            e = Expr { kind: ExprKind::Field(Box::new(e), name), span };
                        }
                        // `value.` with the name still to be typed: the value is kept, so an
                        // editor can say what may follow.
                        _ if self.recover && !matches!(self.peek(), Tok::Ident(_)) => {
                            let at = self.prev_span();
                            self.errors.push(self.error_expected("a name"));
                            let name = Ident { name: String::new(), span: Span::empty_at(at.hi) };
                            let span = e.span.to(at);
                            e = Expr { kind: ExprKind::Field(Box::new(e), name), span };
                        }
                        _ => {
                            let name = self.ident()?;
                            let span = e.span.to(name.span);
                            e = Expr { kind: ExprKind::Field(Box::new(e), name), span };
                        }
                    }
                    // `arena.alloc<Token>(n)` and `shapes.Stack<i64>.new()`: names with type arguments.
                    if let ExprKind::Field(..) = &e.kind {
                        if self.at(&Tok::Lt) {
                            if let Some(args) = self.try_type_args() {
                                let ExprKind::Field(b, name) = e.kind else { unreachable!() };
                                let span = b.span.to(self.prev_span());
                                e = Expr { kind: ExprKind::GenericField(b, name, args), span };
                            }
                        }
                        // `shapes.Circle { radius: 1.0 }`: a struct from another module.
                        let typeish = match &e.kind {
                            ExprKind::Field(b, n) | ExprKind::GenericField(b, n, _) => match &b.kind {
                                ExprKind::Name(m) => is_type_name(&n.name) || self.c_modules.contains(&m.name),
                                _ => false,
                            },
                            _ => false,
                        };
                        if typeish && self.at(&Tok::LBrace) && !self.no_struct {
                            e = self.struct_lit(e)?;
                        }
                    }
                }
                Tok::Question => {
                    let s = self.advance().span;
                    let span = e.span.to(s);
                    e = Expr { kind: ExprKind::Try(Box::new(e)), span };
                }
                Tok::Bang => {
                    let s = self.advance().span;
                    let span = e.span.to(s);
                    e = Expr { kind: ExprKind::Unwrap(Box::new(e)), span };
                }
                _ => return Ok(e),
            }
        }
    }

    /// The position of the first `=>` ahead outside brackets: the arrow of a `match` arm whose
    /// guard starts here.
    fn arrow_ahead(&self) -> Option<usize> {
        let mut depth = 0;
        for i in self.pos..self.toks.len() {
            match self.toks[i].tok {
                Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBracket | Tok::RBrace => {
                    if depth == 0 {
                        return None;
                    }
                    depth -= 1;
                }
                Tok::FatArrow if depth == 0 => return Some(i),
                Tok::Eof => return None,
                _ => {}
            }
        }
        None
    }

    fn is_closure_ahead(&self) -> bool {
        // `(` ... `)` `=>`, unless that `=>` is the arrow of the arm whose guard this is.
        let mut depth = 0;
        let mut i = self.pos;
        while i < self.toks.len() {
            match self.toks[i].tok {
                Tok::LParen => depth += 1,
                Tok::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1 < self.toks.len() && self.toks[i + 1].tok == Tok::FatArrow && self.arm_arrow != Some(i + 1);
                    }
                }
                Tok::Eof | Tok::Newline => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn closure(&mut self) -> PResult<Expr> {
        let lo = self.expect(Tok::LParen)?;
        let mut params = vec![];
        while !self.at(&Tok::RParen) {
            // `(mut s) => ...` and `(own x) => ...`, written as at call sites.
            let (mode, mode_span) = if self.at(&Tok::Mut) {
                (ParamMode::Mut, Some(self.advance().span))
            } else if self.at(&Tok::Own) {
                (ParamMode::Own, Some(self.advance().span))
            } else {
                (ParamMode::Read, None)
            };
            let name = self.ident()?;
            let ty = if self.eat(&Tok::Colon) { Some(self.ty()?) } else { None };
            params.push(ClosureParam { mode, mode_span, name, ty });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen)?;
        self.expect(Tok::FatArrow)?;
        let saved = self.no_struct;
        self.no_struct = false;
        let body = if self.at(&Tok::LBrace) {
            ClosureBody::Block(self.block()?)
        } else {
            // `(mut app) => app.count += 1`: an assignment is a body, as in a `match` arm,
            // a statement in a block of its own.
            let blo = self.span();
            let e = self.expr()?;
            match self.assignment(e)? {
                Stmt::Expr(e) => ClosureBody::Expr(e),
                st => ClosureBody::Block(Block { stmts: vec![st], span: blo.to(self.prev_span()) }),
            }
        };
        self.no_struct = saved;
        Ok(Expr { kind: ExprKind::Closure { params, body: Box::new(body), trailing: false }, span: lo.to(self.prev_span()) })
    }

    fn primary(&mut self) -> PResult<Expr> {
        let lo = self.span();
        let t = self.peek().clone();
        let kind = match t {
            Tok::Int(text) => {
                self.advance();
                ExprKind::Int(text)
            }
            Tok::Float(text) => {
                self.advance();
                ExprKind::Float(text)
            }
            Tok::Char(c) => {
                self.advance();
                ExprKind::Char(c)
            }
            Tok::True | Tok::False => {
                self.advance();
                ExprKind::Bool(t == Tok::True)
            }
            Tok::Str(parts) => {
                self.advance();
                let mut out = vec![];
                for p in parts {
                    match p {
                        RawPart::Lit(s) => out.push(StrPart::Lit(s)),
                        RawPart::Expr { lo, hi, spec } => {
                            let toks = lexer::lex_range(self.src, lo, hi, true)?;
                            let mut sub = Parser { src: self.src, lo: 0, toks, pos: 0, no_struct: false, member_fn: false, recover: false, errors: vec![], arm_arrow: None, c_modules: self.c_modules.clone() };
                            let e = sub.expr()?;
                            if !sub.at(&Tok::Eof) {
                                return Err(sub.error_expected("`}` to end the interpolation"));
                            }
                            out.push(StrPart::Expr(e, spec));
                        }
                    }
                }
                ExprKind::Str(out)
            }
            Tok::CStr(text) => {
                let text = text.clone();
                self.advance();
                ExprKind::CStr(text)
            }
            Tok::Null => {
                self.advance();
                ExprKind::Null
            }
            Tok::Shared | Tok::Weak => {
                let weak = self.at(&Tok::Weak);
                self.advance();
                let mutable = self.eat(&Tok::Mut);
                if weak && mutable {
                    return Err(Diagnostic::new("E0001", "write `weak handle`; whether it is `mut` comes from the handle", self.prev_span(), "remove `mut`"));
                }
                let value = self.unary()?;
                let span = lo.to(value.span);
                return Ok(Expr { kind: ExprKind::Handle { weak, mutable, value: Box::new(value) }, span });
            }
            Tok::SelfKw => {
                self.advance();
                ExprKind::Name(Ident { name: "self".into(), span: lo })
            }
            Tok::Ident(_) => {
                let name = self.ident()?;
                if let Some(args) = self.try_type_args() {
                    let span = lo.to(self.prev_span());
                    let e = Expr { kind: ExprKind::TypePath { name, args }, span };
                    if self.at(&Tok::LBrace) && !self.no_struct {
                        return self.struct_lit(e);
                    }
                    return Ok(e);
                }
                let e = Expr { kind: ExprKind::Name(name.clone()), span: name.span };
                if is_type_name(&name.name) && self.at(&Tok::LBrace) && !self.no_struct {
                    return self.struct_lit(e);
                }
                // `if Point { x: 1 } == p {`: in a header, `{` opens the body (SPEC.md section 7).
                if is_type_name(&name.name) && self.at(&Tok::LBrace) && self.no_struct && matches!(self.peek_at(1), Tok::Ident(_)) && matches!(self.peek_at(2), Tok::Colon) {
                    let mut depth = 0;
                    let mut close = None;
                    for t in &self.toks[self.pos..] {
                        match t.tok {
                            Tok::LBrace => depth += 1,
                            Tok::RBrace => {
                                depth -= 1;
                                if depth == 0 {
                                    close = Some(t.span);
                                    break;
                                }
                            }
                            Tok::Eof => break,
                            _ => {}
                        }
                    }
                    let mut d = Diagnostic::new("E0001", "a struct literal in the header of `if`, `while`, `for` or `match` goes in parentheses", lo.to(self.span()), "here `{` would open the body");
                    if let Some(close) = close {
                        d = d.fix("put the literal in parentheses", vec![crate::diag::edit(Span::new(lo.lo as usize, lo.lo as usize), "("), crate::diag::edit(Span::new(close.hi as usize, close.hi as usize), ")")]);
                    }
                    return Err(d);
                }
                return Ok(e);
            }
            // `async (req) => { ... }`
            Tok::Async if matches!(self.peek_at(1), Tok::LParen) => {
                let lo = self.advance().span;
                if !self.is_closure_ahead() {
                    return Err(Diagnostic::new("E0001", "expected a closure after `async`", self.span(), "write `async (params) => body`"));
                }
                let c = self.closure()?;
                let span = lo.to(c.span);
                return Ok(Expr { kind: ExprKind::AsyncClosure(Box::new(c)), span });
            }
            Tok::LParen => {
                if self.is_closure_ahead() {
                    return self.closure();
                }
                self.advance();
                let saved = self.no_struct;
                self.no_struct = false;
                let first = self.expr()?;
                let kind = if self.eat(&Tok::Comma) {
                    let mut items = vec![first];
                    while !self.at(&Tok::RParen) {
                        items.push(self.expr()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    ExprKind::Tuple(items)
                } else {
                    ExprKind::Paren(Box::new(first))
                };
                self.no_struct = saved;
                self.expect(Tok::RParen)?;
                kind
            }
            Tok::LBracket => {
                self.advance();
                let saved = self.no_struct;
                self.no_struct = false;
                let mut items = vec![];
                while !self.at(&Tok::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.no_struct = saved;
                self.expect(Tok::RBracket)?;
                ExprKind::List(items)
            }
            Tok::If => {
                let i = self.if_expr()?;
                ExprKind::If(Box::new(i))
            }
            Tok::Match => {
                let m = self.match_expr()?;
                ExprKind::Match(Box::new(m))
            }
            Tok::Plus if self.at_second_sign() => return Err(self.no_steps()),
            _ => return Err(self.error_expected("an expression")),
        };
        Ok(Expr { kind, span: lo.to(self.prev_span()) })
    }

    /// Whether the next token is the second sign of `++` or `--`.
    fn at_second_sign(&self) -> bool {
        self.pos > 0 && self.toks[self.pos - 1].tok == *self.peek() && self.toks[self.pos - 1].span.hi == self.span().lo
    }

    /// Whether nothing comes after the next token, an operator, on its line. The line break is
    /// no token, since a line that ends with an operator goes on.
    fn line_ends_here(&self) -> bool {
        let next = &self.toks[(self.pos + 1).min(self.toks.len() - 1)];
        matches!(next.tok, Tok::RBrace | Tok::Eof) || self.src[self.span().hi as usize..next.span.lo as usize].contains('\n')
    }

    /// The error for `x++` and `x--` from other languages (SPEC.md section 6: there is no `++`).
    fn no_steps(&self) -> Diagnostic {
        let op = if self.at(&Tok::Plus) { "+" } else { "-" };
        let both = self.toks[self.pos - 1].span.to(self.span());
        let what = format!("Uni has no `{}{}`", op, op);
        // Inside an expression, as in `print(n++)`, an assignment would be no better.
        if !self.steps_alone() {
            return Diagnostic::new("E0001", what, both, format!("change the variable in a statement of its own, with `{}= 1`", op));
        }
        Diagnostic::new("E0001", what, both, format!("write ` {}= 1`", op)).fix(format!("write ` {}= 1`", op), vec![crate::diag::edit(both, format!(" {}= 1", op))])
    }

    /// Whether the `++` or `--` whose second sign is the next token comes after a variable, a
    /// field or an element, with nothing else in its statement: `n++` on a line of its own.
    fn steps_alone(&self) -> bool {
        if !self.line_ends_here() {
            return false;
        }
        let mut depth = 0;
        for t in self.toks[..self.pos - 1].iter().rev() {
            match t.tok {
                Tok::RBracket => depth += 1,
                Tok::LBracket if depth > 0 => depth -= 1,
                _ if depth > 0 => {}
                Tok::Ident(_) | Tok::Dot | Tok::Int(_) => {}
                Tok::Newline | Tok::LBrace => return true,
                _ => return false,
            }
        }
        false
    }

    fn struct_lit(&mut self, ty: Expr) -> PResult<Expr> {
        let lo = ty.span;
        self.expect(Tok::LBrace)?;
        let mut fields = vec![];
        loop {
            self.skip_newlines();
            if self.at(&Tok::RBrace) {
                break;
            }
            if fields.is_empty() && !self.at_member_colon() {
                return self.collection_lit(ty);
            }
            let name = self.member_name()?;
            self.expect(Tok::Colon)?;
            let value = self.expr()?;
            fields.push((name, value));
            if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                self.end_of_statement()?;
            }
        }
        let hi = self.expect(Tok::RBrace)?;
        Ok(Expr { kind: ExprKind::StructLit { ty: Box::new(ty), fields }, span: lo.to(hi) })
    }

    /// The entries of a map or set literal, after its `{`.
    fn collection_lit(&mut self, ty: Expr) -> PResult<Expr> {
        let lo = ty.span;
        let mut entries = vec![];
        loop {
            self.skip_newlines();
            if self.at(&Tok::RBrace) {
                break;
            }
            let key = self.expr()?;
            let value = if self.eat(&Tok::Colon) { Some(self.expr()?) } else { None };
            entries.push((key, value));
            // Entries are separated by a comma or a newline (SPEC.md section 3).
            if !self.eat(&Tok::Comma) && !self.at(&Tok::RBrace) {
                self.end_of_statement()?;
            }
        }
        let hi = self.expect(Tok::RBrace)?;
        Ok(Expr { kind: ExprKind::CollectionLit { ty: Box::new(ty), entries }, span: lo.to(hi) })
    }
}

fn bin(op: BinOp, l: Expr, r: Expr) -> Expr {
    let span = l.span.to(r.span);
    Expr { kind: ExprKind::Binary(op, Box::new(l), Box::new(r)), span }
}

/// The arguments of an attribute, `"text"`, `10` or `name: "text"` separated by commas; None
/// when the tokens are anything else.
fn attr_args(toks: &[crate::lexer::Token]) -> Option<Vec<AttrArg>> {
    let mut out = vec![];
    for group in toks.split(|t| t.tok == Tok::Comma) {
        let (name, rest) = match group {
            [n, c, rest @ ..] if c.tok == Tok::Colon => match &n.tok {
                Tok::Ident(id) => (Some(Ident { name: id.clone(), span: n.span }), rest),
                _ => return None,
            },
            _ => (None, group),
        };
        let [v] = rest else {
            // A comma at the end leaves an empty group.
            if group.is_empty() {
                continue;
            }
            return None;
        };
        let value = match &v.tok {
            Tok::Int(t) | Tok::Float(t) => AttrValue::Number(t.clone()),
            Tok::Str(parts) => {
                let mut text = String::new();
                let mut fixed = true;
                for p in parts {
                    match p {
                        RawPart::Lit(l) => text.push_str(l),
                        RawPart::Expr { .. } => fixed = false,
                    }
                }
                AttrValue::Str(text, fixed)
            }
            _ => return None,
        };
        let lo = name.as_ref().map(|n| n.span).unwrap_or(v.span);
        out.push(AttrArg { name, value, span: lo.to(v.span) });
    }
    Some(out)
}
