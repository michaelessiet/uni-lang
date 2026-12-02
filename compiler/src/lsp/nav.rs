//! The language server's answers about how a program fits together: type definitions,
//! implementations, highlights, call hierarchy, selection ranges, code lenses, semantic
//! tokens for part of a file or as a change, and formatting part of a file.

use super::*;
use crate::lexer::Tok;

/// A function, method or test of the program, as the call hierarchy shows it.
struct Callable {
    name: String,
    kind: i64,
    /// The name where it is declared, as the index has it.
    decl: Span,
    /// From the start of the declaration to the end of the body.
    full: Span,
    body: Span,
}

fn callables(a: &Analysis) -> Vec<Callable> {
    let mut out = vec![];
    let func = |d: &ast::FnDecl, owner: Option<&str>, out: &mut Vec<Callable>| {
        if d.is_extern {
            return;
        }
        let name = match owner {
            Some(o) => format!("{}.{}", o, d.name.name),
            None => d.name.name.clone(),
        };
        let lo = d.span.lo.min(d.name.span.lo);
        out.push(Callable { name, kind: if owner.is_some() { 6 } else { 12 }, decl: d.name.span, full: Span { lo, hi: d.body.span.hi.max(d.name.span.hi) }, body: d.body.span });
    };
    for m in &a.mods {
        for item in &m.ast.items {
            match item {
                ast::Item::Fn(d) => func(d, None, &mut out),
                ast::Item::Struct(s) => s.methods.iter().for_each(|d| func(d, Some(&s.name.name), &mut out)),
                ast::Item::Enum(e) => e.methods.iter().for_each(|d| func(d, Some(&e.name.name), &mut out)),
                ast::Item::Test(t) => out.push(Callable { name: format!("test \"{}\"", t.name), kind: 12, decl: t.span, full: Span { lo: t.span.lo, hi: t.body.span.hi.max(t.span.hi) }, body: t.body.span }),
                _ => {}
            }
        }
    }
    out
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.lo <= inner.lo && inner.hi <= outer.hi
}

impl Server {
    pub(super) fn type_definition(&mut self, params: &Json) -> Json {
        let Some((a, _, offset)) = self.at(params) else { return Json::Null };
        let Some(u) = a.index.at(offset) else { return Json::Null };
        // A type's own name leads to itself.
        let target = if matches!(u.kind, Kind::Struct | Kind::Enum | Kind::Interface | Kind::TypeParameter) { Some(u.decl) } else { a.index.type_decl(u.decl) };
        target.and_then(|t| a.location(t)).unwrap_or(Json::Null)
    }

    /// From an interface to the types that implement it, from an interface's method to the
    /// methods that implement it; and back, from a type or method to what it implements.
    pub(super) fn implementation(&mut self, params: &Json) -> Json {
        let Some((a, _, offset)) = self.at(params) else { return Json::Null };
        // An interface's methods are not names the index knows: they are found by place.
        let key = match a.index.at(offset) {
            Some(u) => u.decl,
            None => match a.index.impls.iter().find(|(k, _)| k.lo <= offset && offset <= k.hi) {
                Some((k, _)) => *k,
                None => return Json::Null,
            },
        };
        let mut found: Vec<Span> = a.index.impls.iter().filter(|(k, _)| *k == key).map(|(_, v)| *v).collect();
        if found.is_empty() {
            found = a.index.impls.iter().filter(|(_, v)| *v == key).map(|(k, _)| *k).collect();
        }
        found.sort_by_key(|s| s.lo);
        found.dedup();
        found.into_iter().filter_map(|s| a.location(s)).collect::<Vec<_>>().into()
    }

    pub(super) fn document_highlight(&mut self, params: &Json) -> Json {
        let Some((a, f, offset)) = self.at(params) else { return Json::Null };
        let Some(u) = a.index.at(offset) else { return Json::Arr(vec![]) };
        a.index
            .references(u.decl)
            .into_iter()
            .filter(|s| a.src.file_index(s.lo) == f)
            // The declaration is where the name gets its value: a write; the rest are reads.
            .map(|s| obj([("range", a.range(s)), ("kind", (if s == u.decl { 3i64 } else { 2i64 }).into())]))
            .collect::<Vec<_>>()
            .into()
    }

    fn call_item(a: &Analysis, c: &Callable) -> Option<Json> {
        let uri = a.uri(a.src.file_index(c.decl.lo))?;
        let detail = a.index.at(c.decl.lo).filter(|u| u.span == c.decl).map(|u| u.hover.clone()).unwrap_or_default();
        Some(obj([("name", c.name.as_str().into()), ("kind", c.kind.into()), ("detail", detail.into()), ("uri", uri.into()), ("range", a.range(c.full)), ("selectionRange", a.range(c.decl))]))
    }

    /// The function a position or call hierarchy item names, by its declaration.
    fn callable_at(&mut self, params: &Json) -> Option<(Rc<Analysis>, Span)> {
        let (a, _, offset) = self.at(params)?;
        let u = a.index.at(offset)?;
        if !matches!(u.kind, Kind::Function | Kind::Method) {
            return None;
        }
        let decl = u.decl;
        Some((a, decl))
    }

    /// The item of a call hierarchy request, as a position in its file.
    fn item_position(params: &Json) -> Json {
        let item = params.get("item");
        obj([("textDocument", obj([("uri", item.get("uri").clone())])), ("position", item.get("selectionRange").get("start").clone())])
    }

    pub(super) fn prepare_call_hierarchy(&mut self, params: &Json) -> Json {
        let Some((a, decl)) = self.callable_at(params) else { return Json::Null };
        let all = callables(&a);
        match all.iter().find(|c| c.decl == decl).and_then(|c| Self::call_item(&a, c)) {
            Some(item) => vec![item].into(),
            None => Json::Null,
        }
    }

    pub(super) fn incoming_calls(&mut self, params: &Json) -> Json {
        let Some((a, decl)) = self.callable_at(&Self::item_position(params)) else { return Json::Null };
        let all = callables(&a);
        // Each use of the function, by the innermost function it is written in.
        let mut by_caller: Vec<(usize, Vec<Span>)> = vec![];
        for r in a.index.references(decl) {
            if r == decl {
                continue;
            }
            let Some((ci, _)) = all.iter().enumerate().filter(|(_, c)| contains(c.body, r)).min_by_key(|(_, c)| c.body.hi - c.body.lo) else { continue };
            match by_caller.iter_mut().find(|(c, _)| *c == ci) {
                Some((_, v)) => v.push(r),
                None => by_caller.push((ci, vec![r])),
            }
        }
        by_caller
            .into_iter()
            .filter_map(|(ci, spans)| Some(obj([("from", Self::call_item(&a, &all[ci])?), ("fromRanges", spans.into_iter().map(|s| a.range(s)).collect::<Vec<_>>().into())])))
            .collect::<Vec<_>>()
            .into()
    }

    pub(super) fn outgoing_calls(&mut self, params: &Json) -> Json {
        let Some((a, decl)) = self.callable_at(&Self::item_position(params)) else { return Json::Null };
        let all = callables(&a);
        let Some(me) = all.iter().find(|c| c.decl == decl) else { return Json::Arr(vec![]) };
        let mut by_callee: Vec<(Span, Vec<Span>)> = vec![];
        for u in &a.index.uses {
            if u.span == u.decl || !matches!(u.kind, Kind::Function | Kind::Method) || !contains(me.body, u.span) {
                continue;
            }
            // A use inside a function nested in this one belongs to that function.
            if all.iter().any(|c| c.decl != me.decl && contains(me.body, c.body) && contains(c.body, u.span)) {
                continue;
            }
            match by_callee.iter_mut().find(|(d, _)| *d == u.decl) {
                Some((_, v)) => v.push(u.span),
                None => by_callee.push((u.decl, vec![u.span])),
            }
        }
        by_callee
            .into_iter()
            .filter_map(|(d, spans)| {
                let callee = all.iter().find(|c| c.decl == d)?;
                Some(obj([("to", Self::call_item(&a, callee)?), ("fromRanges", spans.into_iter().map(|s| a.range(s)).collect::<Vec<_>>().into())]))
            })
            .collect::<Vec<_>>()
            .into()
    }

    /// For each position, the ranges an editor grows a selection through: the word, the
    /// inside of each bracket around it and the brackets with it, the statement, the
    /// construct a block belongs to (`fn f() { ... }`), and the whole file.
    pub(super) fn selection_ranges(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let file = &a.src.files[f];
        let (base, end) = (file.base, file.base + file.len);
        let toks = crate::lexer::lex_range(&a.src.text, base, end, false).unwrap_or_default();
        let text = &a.src.text;
        // Matching brackets, by token index.
        let mut pairs: Vec<(usize, usize)> = vec![];
        let mut stack: Vec<usize> = vec![];
        for (i, t) in toks.iter().enumerate() {
            match t.tok {
                Tok::LParen | Tok::LBracket | Tok::LBrace => stack.push(i),
                Tok::RParen | Tok::RBracket | Tok::RBrace => {
                    if let Some(o) = stack.pop() {
                        pairs.push((o, i));
                    }
                }
                _ => {}
            }
        }
        let line_start = |o: usize| text[base..o].rfind('\n').map(|i| base + i + 1).unwrap_or(base);
        let first_on_line = |o: usize| {
            let s = line_start(o);
            s + text[s..o].len() - text[s..o].trim_start().len()
        };
        let mut out = vec![];
        for p in params.get("positions").items() {
            let offset = a.offset(f, p.get("line").int().unwrap_or(0).max(0) as usize, p.get("character").int().unwrap_or(0).max(0) as usize) as usize;
            let mut spans: Vec<(usize, usize)> = vec![];
            if let Some(t) = toks.iter().find(|t| t.span.lo as usize <= offset && offset <= t.span.hi as usize && !matches!(t.tok, Tok::Newline)) {
                spans.push((t.span.lo as usize, t.span.hi as usize));
            }
            // The statement around the position: from the first token of its line to the
            // end of its last, within the innermost block.
            let block = pairs.iter().filter(|(o, c)| toks[*o].tok == Tok::LBrace && toks[*o].span.hi as usize <= offset && offset <= toks[*c].span.lo as usize).min_by_key(|(o, c)| c - o);
            let (lo_i, hi_i) = block.map(|(o, c)| (*o + 1, *c)).unwrap_or((0, toks.len()));
            let mut stmt: Option<(usize, usize)> = None;
            let mut start = lo_i;
            let mut i = lo_i;
            while i < hi_i {
                if let Some((_, c)) = pairs.iter().find(|(o, _)| *o == i) {
                    i = *c + 1;
                    continue;
                }
                if toks[i].tok == Tok::Newline || i + 1 == hi_i {
                    let last = if toks[i].tok == Tok::Newline { i } else { i + 1 };
                    if last > start {
                        let (s, e) = (toks[start].span.lo as usize, toks[last - 1].span.hi as usize);
                        if s <= offset && offset <= e {
                            stmt = Some((s, e));
                            break;
                        }
                    }
                    start = i + 1;
                }
                i += 1;
            }
            for (o, c) in &pairs {
                let (ol, ch) = (toks[*o].span.lo as usize, toks[*c].span.hi as usize);
                if ol < offset && offset < ch {
                    let inner = &text[toks[*o].span.hi as usize..toks[*c].span.lo as usize];
                    let lead = inner.len() - inner.trim_start().len();
                    let s = toks[*o].span.hi as usize + lead;
                    let e = s + inner.trim().len();
                    if s <= offset && offset <= e && e > s {
                        spans.push((s, e));
                    }
                    spans.push((ol, ch));
                    // A block with what it belongs to: `fn f() { ... }`, `if x { ... }`.
                    if toks[*o].tok == Tok::LBrace {
                        spans.push((first_on_line(ol), ch));
                    }
                }
            }
            if let Some(s) = stmt {
                spans.push(s);
            }
            spans.push((base, end));
            spans.sort_by_key(|(s, e)| (e - s, usize::MAX - s));
            let mut chain: Vec<(usize, usize)> = vec![];
            for s in spans {
                match chain.last() {
                    Some(last) if !(s.0 <= last.0 && last.1 <= s.1) || *last == s => {}
                    _ => chain.push(s),
                }
            }
            let mut node = Json::Null;
            for (s, e) in chain.into_iter().rev() {
                let range = a.range(Span::new(s, e));
                node = if node.is_null() { obj([("range", range)]) } else { obj([("range", range), ("parent", node)]) };
            }
            out.push(if node.is_null() { obj([("range", a.range(Span::new(offset, offset)))]) } else { node });
        }
        out.into()
    }

    /// "Run test" and "Debug test" above each test, "Run" and "Debug" above `main`. The
    /// commands are the editor's: the VS Code extension has them, and editors/README.md says
    /// how other editors can.
    pub(super) fn code_lenses(&mut self, params: &Json) -> Json {
        let Some(uri) = params.get("textDocument").get("uri").str().map(|s| s.to_string()) else { return Json::Null };
        let Some(path) = uri_to_path(&uri) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let in_file = |s: Span| a.src.file_index(s.lo) == f;
        let lens = |span: Span, title: &str, command: &str, args: Vec<Json>| obj([("range", a.range(span)), ("command", obj([("title", title.into()), ("command", command.into()), ("arguments", args.into())]))]);
        let mut out = vec![];
        for m in &a.mods {
            for item in &m.ast.items {
                match item {
                    ast::Item::Test(t) if in_file(t.span) => {
                        let args = vec![Json::from(uri.as_str()), Json::from(t.name.as_str())];
                        out.push(lens(t.span, "Run test", "uni.runTest", args.clone()));
                        out.push(lens(t.span, "Debug test", "uni.debugTest", args));
                    }
                    ast::Item::Fn(d) if d.name.name == "main" && in_file(d.name.span) => {
                        out.push(lens(d.name.span, "Run", "uni.run", vec![uri.as_str().into()]));
                        out.push(lens(d.name.span, "Debug", "uni.debug", vec![uri.as_str().into()]));
                    }
                    _ => {}
                }
            }
        }
        out.into()
    }

    /// The semantic tokens of a file, encoded as LSP wants them, from `lo` to `hi` only when
    /// a range is asked for.
    pub(super) fn token_data(a: &Analysis, f: usize, range: Option<(u32, u32)>) -> Vec<i64> {
        let file = &a.src.files[f];
        let (lo, hi) = range.unwrap_or((file.base as u32, (file.base + file.len) as u32));
        let mut data = vec![];
        let (mut pl, mut pc, mut last_end) = (0usize, 0usize, lo);
        for u in a.index.uses.iter().filter(|u| u.span.lo >= lo && u.span.hi <= hi) {
            if u.span.lo < last_end || u.span.hi <= u.span.lo {
                continue;
            }
            let (_, line, col) = a.position(u.span.lo);
            let len = a.src.text[u.span.lo as usize..u.span.hi as usize].encode_utf16().count();
            let mut mods = 0;
            if u.span == u.decl {
                mods |= 1;
            }
            if u.kind == Kind::Constant || (matches!(u.kind, Kind::Variable | Kind::Parameter) && !u.mutable) {
                mods |= 2;
            }
            data.extend([(line - pl) as i64, (if line == pl { col - pc } else { col }) as i64, len as i64, token_type(u.kind) as i64, mods]);
            pl = line;
            pc = col;
            last_end = u.span.hi;
        }
        data
    }

    pub(super) fn semantic_tokens(&mut self, params: &Json, method: &str) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let ints = |v: &[i64]| Json::from(v.iter().map(|n| Json::from(*n)).collect::<Vec<_>>());
        if method == "textDocument/semanticTokens/range" {
            let r = params.get("range");
            let pos = |p: &Json| a.offset(f, p.get("line").int().unwrap_or(0).max(0) as usize, p.get("character").int().unwrap_or(0).max(0) as usize);
            let data = Self::token_data(&a, f, Some((pos(r.get("start")), pos(r.get("end")))));
            return obj([("data", ints(&data))]);
        }
        let data = Self::token_data(&a, f, None);
        self.token_results += 1;
        let id = self.token_results.to_string();
        let before = self.tokens.insert(path, (id.clone(), data.clone()));
        // A change from the tokens sent before: one edit, from the first number that differs
        // to the last.
        if method == "textDocument/semanticTokens/full/delta" {
            if let Some((old_id, old)) = before.filter(|(old_id, _)| Some(old_id.as_str()) == params.get("previousResultId").str()) {
                let _ = old_id;
                let start = old.iter().zip(&data).take_while(|(a, b)| a == b).count();
                let end = old[start..].iter().rev().zip(data[start..].iter().rev()).take_while(|(a, b)| a == b).count();
                let edits: Vec<Json> = if start == old.len() && start == data.len() {
                    vec![]
                } else {
                    vec![obj([("start", start.into()), ("deleteCount", (old.len() - start - end).into()), ("data", ints(&data[start..data.len() - end]))])]
                };
                return obj([("resultId", id.into()), ("edits", edits.into())]);
            }
        }
        obj([("resultId", id.into()), ("data", ints(&data))])
    }

    /// Formatting part of a file: the lines the range touches, as `uni fmt` lays out the whole
    /// file. The formatter keeps every token and the line it is on, so each line of the input
    /// is one line of the output; the edit is checked to give the same file as formatting
    /// everything once the rest is formatted too, and nothing is changed when it would not.
    pub(super) fn range_formatting(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some(text) = self.docs.get(&path).cloned().or_else(|| std::fs::read_to_string(&path).ok()) else { return Json::Null };
        let Ok(new) = crate::fmt::format(&text) else { return Json::Arr(vec![]) };
        if new == text {
            return Json::Arr(vec![]);
        }
        let (Ok(old_toks), Ok(new_toks)) = (crate::lexer::lex_for_format(&text), crate::lexer::lex_for_format(&new)) else { return Json::Arr(vec![]) };
        let same = old_toks.len() == new_toks.len() && old_toks.iter().zip(&new_toks).all(|(a, b)| a.tok == b.tok);
        if !same {
            return Json::Arr(vec![]);
        }
        let line_starts = |t: &str| -> Vec<usize> { std::iter::once(0).chain(t.match_indices('\n').map(|(i, _)| i + 1)).collect() };
        let (old_lines, new_lines) = (line_starts(&text), line_starts(&new));
        let line_of = |starts: &[usize], o: usize| starts.partition_point(|s| *s <= o) - 1;
        // The range, as byte offsets in the text (UTF-16 columns are counted per line).
        let offset_at = |p: &Json| -> usize {
            let line = p.get("line").int().unwrap_or(0).max(0) as usize;
            let Some(&s) = old_lines.get(line) else { return text.len() };
            let e = old_lines.get(line + 1).copied().unwrap_or(text.len());
            let mut units = 0;
            for (i, c) in text[s..e].char_indices() {
                if units >= p.get("character").int().unwrap_or(0).max(0) as usize {
                    return s + i;
                }
                units += c.len_utf16();
            }
            e
        };
        let r = params.get("range");
        let (lo, hi) = (offset_at(r.get("start")), offset_at(r.get("end")));
        let Some(mut i) = old_toks.iter().position(|t| t.span.hi as usize > lo || (lo == hi && t.span.lo as usize >= lo)) else { return Json::Arr(vec![]) };
        let Some(mut j) = old_toks.iter().rposition(|t| (t.span.lo as usize) < hi.max(lo + 1)) else { return Json::Arr(vec![]) };
        if j < i {
            j = i;
        }
        // Whole lines: the first token of the first line, the last of the last.
        let first_line = line_of(&old_lines, old_toks[i].span.lo as usize);
        while i > 0 && line_of(&old_lines, old_toks[i - 1].span.hi as usize) >= first_line {
            i -= 1;
        }
        let last_line = line_of(&old_lines, old_toks[j].span.hi as usize);
        while j + 1 < old_toks.len() && line_of(&old_lines, old_toks[j + 1].span.lo as usize) <= last_line {
            j += 1;
        }
        let line_end = |t: &str, starts: &[usize], o: usize| starts.get(line_of(starts, o) + 1).map(|s| s - 1).unwrap_or(t.len());
        let old_lo = old_lines[line_of(&old_lines, old_toks[i].span.lo as usize)];
        let old_hi = line_end(&text, &old_lines, old_toks[j].span.hi as usize);
        let new_lo = new_lines[line_of(&new_lines, new_toks[i].span.lo as usize)];
        let new_hi = line_end(&new, &new_lines, new_toks[j].span.hi as usize);
        let replacement = &new[new_lo..new_hi];
        if &text[old_lo..old_hi] == replacement {
            return Json::Arr(vec![]);
        }
        let mut result = text.clone();
        result.replace_range(old_lo..old_hi, replacement);
        if crate::fmt::format(&result).ok().as_deref() != Some(new.as_str()) {
            return Json::Arr(vec![]);
        }
        let pos = |o: usize| {
            let l = line_of(&old_lines, o);
            obj([("line", l.into()), ("character", text[old_lines[l]..o].encode_utf16().count().into())])
        };
        vec![obj([("range", obj([("start", pos(old_lo)), ("end", pos(old_hi))])), ("newText", replacement.into())])].into()
    }
}
