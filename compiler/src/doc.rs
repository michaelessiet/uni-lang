//! `uni doc`: HTML documentation for the public items of a package, a file or the standard
//! library, from their `///` and `//!` comments.
//!
//! Each module is a page with its items' signatures, in which the types the documentation
//! covers are links, and their comments rendered from Markdown. A search box reads an index
//! written beside the pages. Nothing is loaded from elsewhere, so the pages work offline and
//! straight from the disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast::{self, Item};
use crate::json::{obj, Json};
use crate::ui;

pub fn cmd_doc(args: &[String]) -> i32 {
    let mut out = PathBuf::from("doc");
    let mut std_lib = false;
    let mut json = false;
    let mut paths = vec![];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" => {
                i += 1;
                match args.get(i) {
                    Some(d) => out = PathBuf::from(d),
                    None => {
                        ui::error("`-o` needs a folder: uni doc [PATH] -o DIR");
                        return 2;
                    }
                }
            }
            "--std" => std_lib = true,
            "--format" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("html") => json = false,
                    Some("json") => json = true,
                    _ => {
                        ui::error("`--format` takes `html` or `json`: uni doc [PATH] --format json");
                        return 2;
                    }
                }
            }
            a if a.starts_with('-') => {
                ui::error(&format!("unknown option `{}` for `uni doc`; it takes `-o DIR`, `--std` and `--format html|json`", a));
                return 2;
            }
            a => paths.push(a.to_string()),
        }
        i += 1;
    }
    let (title, modules) = if std_lib {
        let mods: Vec<Module> = crate::modules::std_sources().into_iter().map(|(n, t)| Module::new(n.to_string(), format!("<std>/{}.uni", n), t.to_string())).collect();
        ("Uni standard library".to_string(), mods)
    } else {
        if paths.len() > 1 {
            ui::error("`uni doc` takes one file or folder: uni doc [PATH] [-o DIR]");
            return 2;
        }
        let path = paths.pop().unwrap_or_else(|| ".".into());
        let mut mods = vec![];
        for (file, root) in crate::uni_files(&[path.clone()]) {
            let text = match std::fs::read_to_string(&file) {
                Ok(t) => t,
                Err(e) => {
                    ui::error(&format!("cannot read {}: {}", file, e));
                    return 2;
                }
            };
            let project = crate::modules::project_root(Path::new(&file), root.as_deref());
            let name = module_name(Path::new(&file), &project).unwrap_or_else(|| Path::new(&file).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
            mods.push(Module::new(name, file, text));
        }
        let dir = Path::new(&path).canonicalize().ok();
        let title = dir.as_deref().filter(|d| d.is_dir()).and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).or_else(|| mods.first().map(|m| m.name.clone())).unwrap_or_else(|| "docs".into());
        (title, mods)
    };
    let modules: Vec<Module> = modules.into_iter().filter(|m| m.ast.doc.is_some() || m.items().next().is_some()).collect();
    if json {
        return match write_json(&title, &modules, &out) {
            Ok(n) => {
                ui::done(&format!("Documented {} in {}", ui::plural(modules.len(), "module"), out.join("docs.json").display()));
                let _ = n;
                0
            }
            Err(e) => {
                ui::error(&format!("cannot write {}: {}", out.display(), e));
                2
            }
        };
    }
    match write_docs(&title, &modules, &out) {
        Ok(n) => {
            ui::done(&format!("Documented {} in {} ({})", ui::plural(modules.len(), "module"), out.display(), ui::plural(n, "page")));
            0
        }
        Err(e) => {
            ui::error(&format!("cannot write {}: {}", out.display(), e));
            2
        }
    }
}

/// The name a file is imported by: its path from the package root, with dots.
fn module_name(file: &Path, root: &Path) -> Option<String> {
    let file = file.canonicalize().ok()?;
    let rel = file.strip_prefix(root.canonicalize().ok()?).ok()?.with_extension("");
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    Some(parts.join(".")).filter(|s| !s.is_empty())
}

struct Module {
    name: String,
    path: String,
    text: String,
    ast: ast::Program,
}

impl Module {
    fn new(name: String, path: String, text: String) -> Module {
        let (ast, _) = crate::parser::parse_recovering(&text, 0, text.len());
        Module { name, path, text, ast }
    }

    /// The public items, in the order they are written.
    fn items(&self) -> impl Iterator<Item = &Item> {
        self.ast.items.iter().zip(&self.ast.public).filter(|(i, p)| **p && !matches!(i, Item::Test(_) | Item::Import(_))).map(|(i, _)| i)
    }

    fn page(&self) -> String {
        format!("{}.html", self.name)
    }

    fn slice(&self, span: crate::source::Span) -> &str {
        self.text.get(span.lo as usize..span.hi as usize).unwrap_or("")
    }

    fn ty(&self, t: &ast::TypeExpr) -> String {
        self.slice(t.span()).to_string()
    }

    fn generics(&self, gs: &[ast::Generic]) -> String {
        if gs.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = gs
            .iter()
            .map(|g| {
                if g.bounds.is_empty() {
                    g.name.name.clone()
                } else {
                    format!("{}: {}", g.name.name, g.bounds.iter().map(|b| self.ty(b)).collect::<Vec<_>>().join(" + "))
                }
            })
            .collect();
        format!("<{}>", parts.join(", "))
    }

    fn fn_sig(&self, f: &ast::FnDecl, public: bool) -> String {
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| {
                let mode = match p.mode {
                    ast::ParamMode::Read => "",
                    ast::ParamMode::Mut => "mut ",
                    ast::ParamMode::Own => "own ",
                };
                if p.is_self {
                    return format!("{}self", mode);
                }
                let mut s = format!("{}{}: {}", mode, p.name.name, p.ty.as_ref().map(|t| self.ty(t)).unwrap_or_default());
                if let Some(d) = &p.default {
                    s.push_str(&format!(" = {}", self.slice(d.span)));
                }
                s
            })
            .collect();
        let ret = match &f.ret {
            Some(t) => format!(": {}{}{}", if f.ret_ref.is_some() { "&" } else { "" }, if f.ret_mut { "mut " } else { "" }, self.ty(t)),
            None => String::new(),
        };
        let attrs: String = f.attrs.iter().map(|a| format!("@{}\n", a.name)).collect();
        format!(
            "{}{}{}{}{}fn {}{}({}){}",
            attrs,
            if public { "pub " } else { "" },
            if f.is_extern { "extern " } else { "" },
            if f.is_unsafe { "unsafe " } else { "" },
            if f.is_async { "async " } else { "" },
            f.name.name,
            self.generics(&f.generics),
            params.join(", "),
            ret
        )
    }

    fn implements(&self, ts: &[ast::TypeExpr]) -> String {
        if ts.is_empty() {
            String::new()
        } else {
            format!(" implements {}", ts.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", "))
        }
    }

    fn field_sig(&self, f: &ast::Field, show_pub: bool) -> String {
        let mut s = format!("{}{}: {}", if show_pub && f.public { "pub " } else { "" }, f.name.name, self.ty(&f.ty));
        if let Some(d) = &f.default {
            s.push_str(&format!(" = {}", self.slice(d.span)));
        }
        s
    }
}

/// Where an item is documented: its page and anchor, and what kind of thing it is.
#[derive(Clone)]
struct Target {
    page: String,
    anchor: String,
    module: String,
}

/// Every documented name, to link signatures and code in the text to.
struct Links {
    by_name: HashMap<String, Vec<Target>>,
}

impl Links {
    fn new(mods: &[Module]) -> Links {
        let mut by_name: HashMap<String, Vec<Target>> = HashMap::new();
        let mut add = |key: String, m: &Module, anchor: String| {
            by_name.entry(key).or_default().push(Target { page: m.page(), anchor, module: m.name.clone() });
        };
        for m in mods {
            add(m.name.clone(), m, String::new());
            for item in m.items() {
                let (name, anchor) = item_anchor(item);
                add(name.clone(), m, anchor.clone());
                add(format!("{}.{}", m.name, name), m, anchor);
                for (member, anchor) in member_anchors(item) {
                    add(format!("{}.{}", name, member), m, anchor.clone());
                    add(format!("{}.{}.{}", m.name, name, member), m, anchor);
                }
            }
        }
        Links { by_name }
    }

    /// The link for a name, preferring the module being written.
    fn find(&self, name: &str, here: &str) -> Option<String> {
        let ts = self.by_name.get(name)?;
        let t = ts.iter().find(|t| t.module == here).or_else(|| ts.first())?;
        Some(if t.anchor.is_empty() { t.page.clone() } else { format!("{}#{}", t.page, t.anchor) })
    }

    /// A signature as HTML, with the types in it that are documented as links; `own` is the
    /// name it declares, which is not linked to itself.
    fn signature(&self, sig: &str, here: &str, own: &str) -> String {
        let mut out = String::new();
        let mut word = String::new();
        let flush = |word: &mut String, out: &mut String| {
            if word.is_empty() {
                return;
            }
            let is_type = word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && word != own;
            let href = self.find(word, here).filter(|h| is_type && ["struct.", "enum.", "interface.", "type."].iter().any(|k| h.contains(&format!("#{}", k))));
            match href {
                Some(href) => out.push_str(&format!("<a href=\"{}\">{}</a>", escape(&href), escape(word))),
                None if KEYWORDS.contains(&word.as_str()) => out.push_str(&format!("<span class=\"kw\">{}</span>", word)),
                None => out.push_str(&escape(word)),
            }
            word.clear();
        };
        for c in sig.chars() {
            if c.is_alphanumeric() || c == '_' {
                word.push(c);
            } else {
                flush(&mut word, &mut out);
                out.push_str(&escape(&c.to_string()));
            }
        }
        flush(&mut word, &mut out);
        out
    }
}

const KEYWORDS: &[&str] = &["pub", "fn", "struct", "enum", "interface", "type", "const", "implements", "mut", "own", "self", "async", "unsafe", "extern", "shared", "weak", "any"];

fn item_anchor(item: &Item) -> (String, String) {
    match item {
        Item::Fn(f) => (f.name.name.clone(), format!("fn.{}", f.name.name)),
        Item::Struct(s) => (s.name.name.clone(), format!("struct.{}", s.name.name)),
        Item::Enum(e) => (e.name.name.clone(), format!("enum.{}", e.name.name)),
        Item::Interface(i) => (i.name.name.clone(), format!("interface.{}", i.name.name)),
        Item::Const(c) => (c.name.name.clone(), format!("const.{}", c.name.name)),
        Item::Alias(a) => (a.name.name.clone(), format!("type.{}", a.name.name)),
        Item::Test(_) | Item::Import(_) => (String::new(), String::new()),
    }
}

/// The public members of a type, with their anchors.
fn member_anchors(item: &Item) -> Vec<(String, String)> {
    let mut out = vec![];
    match item {
        Item::Struct(s) => {
            for f in s.fields.iter().filter(|f| f.public) {
                out.push((f.name.name.clone(), format!("{}.{}", s.name.name, f.name.name)));
            }
            for m in s.methods.iter().filter(|m| m.public) {
                out.push((m.name.name.clone(), format!("{}.{}", s.name.name, m.name.name)));
            }
        }
        Item::Enum(e) => {
            for v in &e.variants {
                out.push((v.name.name.clone(), format!("{}.{}", e.name.name, v.name.name)));
            }
            for m in e.methods.iter().filter(|m| m.public) {
                out.push((m.name.name.clone(), format!("{}.{}", e.name.name, m.name.name)));
            }
        }
        Item::Interface(i) => {
            for m in &i.methods {
                out.push((m.name.name.clone(), format!("{}.{}", i.name.name, m.name.name)));
            }
        }
        _ => {}
    }
    // A name declared twice (`from`) is documented under the first.
    let mut seen = std::collections::HashSet::new();
    out.retain(|(n, _)| seen.insert(n.clone()));
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

// ---------- Markdown ----------

/// Markdown to HTML: headings, paragraphs, lists, block quotes, fenced code, and inline
/// code, links, emphasis and strong emphasis. `shift` lowers headings (`#` becomes
/// `h{1 + shift}`). Code spans naming a documented item become links to it.
pub fn markdown(text: &str, shift: usize, links: &dyn Fn(&str) -> Option<String>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut i = 0;
    let mut para: Vec<&str> = vec![];
    let flush = |para: &mut Vec<&str>, out: &mut String| {
        if !para.is_empty() {
            out.push_str(&format!("<p>{}</p>\n", inline(&para.join("\n"), links)));
            para.clear();
        }
    };
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        let indent = line.len() - t.len();
        if t.is_empty() {
            flush(&mut para, &mut out);
            i += 1;
            continue;
        }
        if let Some(info) = t.strip_prefix("```").or_else(|| t.strip_prefix("~~~")) {
            flush(&mut para, &mut out);
            let fence = &t[..3];
            let lang = info.trim().split([',', ' ']).next().unwrap_or("").to_string();
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                code.push(lines[i].get(indent.min(lines[i].len() - lines[i].trim_start().len())..).unwrap_or(""));
                i += 1;
            }
            i += 1;
            let body = code.join("\n");
            let html = if lang == "uni" || lang.is_empty() { highlight(&body) } else { escape(&body) };
            let class = if lang.is_empty() { String::new() } else { format!(" class=\"language-{}\"", escape(&lang)) };
            out.push_str(&format!("<pre><code{}>{}</code></pre>\n", class, html));
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            flush(&mut para, &mut out);
            let level = (hashes + shift).min(6);
            out.push_str(&format!("<h{}>{}</h{}>\n", level, inline(t[hashes..].trim(), links), level));
            i += 1;
            continue;
        }
        if t.starts_with("> ") || t == ">" {
            flush(&mut para, &mut out);
            let mut quoted = vec![];
            while i < lines.len() && (lines[i].trim_start().starts_with("> ") || lines[i].trim() == ">") {
                quoted.push(lines[i].trim_start().trim_start_matches('>').strip_prefix(' ').unwrap_or("").to_string());
                i += 1;
            }
            out.push_str(&format!("<blockquote>\n{}</blockquote>\n", markdown(&quoted.join("\n"), shift, links)));
            continue;
        }
        if let Some(ordered) = list_marker(t) {
            flush(&mut para, &mut out);
            let tag = if ordered { "ol" } else { "ul" };
            out.push_str(&format!("<{}>\n", tag));
            while i < lines.len() {
                let lt = lines[i].trim_start();
                let Some(o) = list_marker(lt) else { break };
                if o != ordered {
                    break;
                }
                let start = lt.find(' ').map(|n| n + 1).unwrap_or(lt.len());
                let mut item = vec![lt[start..].to_string()];
                i += 1;
                // Lines indented under the item belong to it, blank lines between them too.
                while i < lines.len() {
                    let next = lines[i];
                    let nt = next.trim_start();
                    let ni = next.len() - nt.len();
                    if nt.is_empty() {
                        if i + 1 < lines.len() && lines[i + 1].len() - lines[i + 1].trim_start().len() > indent && !lines[i + 1].trim().is_empty() {
                            item.push(String::new());
                            i += 1;
                            continue;
                        }
                        break;
                    }
                    if ni <= indent && (list_marker(nt).is_some() || ni < 2) {
                        break;
                    }
                    item.push(next.get((indent + 2).min(ni)..).unwrap_or(nt).to_string());
                    i += 1;
                }
                let body = item.join("\n");
                let inner = if body.contains("\n\n") || item.iter().skip(1).any(|l| list_marker(l.trim_start()).is_some() || l.trim_start().starts_with("```")) {
                    markdown(&body, shift, links)
                } else {
                    inline(&body, links)
                };
                out.push_str(&format!("<li>{}</li>\n", inner.trim_end()));
            }
            out.push_str(&format!("</{}>\n", tag));
            continue;
        }
        para.push(t);
        i += 1;
    }
    flush(&mut para, &mut out);
    out
}

/// Whether a line starts a list item: Some(true) for `1.`, Some(false) for `-`, `*`, `+`.
fn list_marker(t: &str) -> Option<bool> {
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        return Some(false);
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 10 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") ")) {
        return Some(true);
    }
    None
}

/// Inline Markdown: `code`, [text](url), **strong**, *emphasis* and _emphasis_.
fn inline(text: &str, links: &dyn Fn(&str) -> Option<String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let rest = |i: usize| chars[i..].iter().collect::<String>();
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            out.push_str(&escape(&chars[i + 1].to_string()));
            i += 2;
            continue;
        }
        if c == '`' {
            let ticks = chars[i..].iter().take_while(|c| **c == '`').count();
            let fence: String = "`".repeat(ticks);
            let after = rest(i + ticks);
            if let Some(end) = after.find(&fence) {
                let code: String = after[..end].trim().to_string();
                let html = format!("<code>{}</code>", escape(&code));
                match links(&code) {
                    Some(href) => out.push_str(&format!("<a href=\"{}\">{}</a>", escape(&href), html)),
                    None => out.push_str(&html),
                }
                i += ticks + after[..end].chars().count() + ticks;
                continue;
            }
        }
        if c == '[' {
            let after = rest(i + 1);
            if let Some(close) = find_close(&after) {
                let label = &after[..close];
                let tail = &after[close + 1..];
                if let Some(t) = tail.strip_prefix('(') {
                    if let Some(end) = t.find(')') {
                        let url = t[..end].trim();
                        let href = links(url).unwrap_or_else(|| url.to_string());
                        out.push_str(&format!("<a href=\"{}\">{}</a>", escape(&href), inline(label, &|_| None)));
                        i += 1 + label.chars().count() + 2 + t[..end].chars().count() + 1;
                        continue;
                    }
                }
            }
        }
        if (c == '*' || c == '_') && i + 1 < chars.len() {
            let double = chars[i + 1] == c;
            let marker: String = if double { format!("{}{}", c, c) } else { c.to_string() };
            let open_ok = !chars.get(i + marker.len()).is_some_and(|n| n.is_whitespace()) && (c == '*' || i == 0 || !chars[i - 1].is_alphanumeric());
            let after = rest(i + marker.len());
            if open_ok {
                if let Some(end) = after.find(&marker) {
                    let inner = &after[..end];
                    let close_ok = !inner.is_empty() && !inner.ends_with(char::is_whitespace) && (c == '*' || !after[end + marker.len()..].starts_with(char::is_alphanumeric));
                    if close_ok {
                        let tag = if double { "strong" } else { "em" };
                        out.push_str(&format!("<{}>{}</{}>", tag, inline(inner, links), tag));
                        i += marker.len() * 2 + inner.chars().count();
                        continue;
                    }
                }
            }
        }
        out.push_str(&escape(&c.to_string()));
        i += 1;
    }
    out
}

/// The `]` that closes a link's text, skipping nested brackets.
fn find_close(s: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' if depth == 0 => return Some(i),
            ']' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Uni code as HTML, with keywords, strings, numbers and comments marked.
fn highlight(code: &str) -> String {
    const KW: &[&str] = &[
        "any", "as", "assert", "async", "await", "break", "const", "continue", "defer", "else", "enum", "export", "extern", "false", "fn", "for", "if", "implements", "import", "in", "interface", "match", "mut", "null", "own", "pub", "return", "self", "shared", "struct", "test", "true", "type", "unsafe", "var", "void", "weak",
        "while",
    ];
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            let end = chars[i..].iter().position(|c| *c == '\n').map(|n| i + n).unwrap_or(chars.len());
            out.push_str(&format!("<span class=\"cm\">{}</span>", escape(&chars[i..end].iter().collect::<String>())));
            i = end;
        } else if c == '"' || c == '\'' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != c && chars[j] != '\n' {
                if chars[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(chars.len());
            out.push_str(&format!("<span class=\"st\">{}</span>", escape(&chars[i..end].iter().collect::<String>())));
            i = end;
        } else if c.is_alphabetic() || c == '_' {
            let end = chars[i..].iter().position(|c| !(c.is_alphanumeric() || *c == '_')).map(|n| i + n).unwrap_or(chars.len());
            let w: String = chars[i..end].iter().collect();
            if KW.contains(&w.as_str()) {
                out.push_str(&format!("<span class=\"kw\">{}</span>", w));
            } else if w.starts_with(|c: char| c.is_ascii_uppercase()) {
                out.push_str(&format!("<span class=\"ty\">{}</span>", w));
            } else {
                out.push_str(&w);
            }
            i = end;
        } else if c.is_ascii_digit() {
            let end = chars[i..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == '_' || *c == '.')).map(|n| i + n).unwrap_or(chars.len());
            out.push_str(&format!("<span class=\"nu\">{}</span>", escape(&chars[i..end].iter().collect::<String>())));
            i = end;
        } else {
            out.push_str(&escape(&c.to_string()));
            i += 1;
        }
    }
    out
}

/// The first paragraph of a comment as plain text, for lists and the search index.
/// What `@deprecated` and `@experimental` say about an item, shown under its signature.
fn notice(attrs: &[ast::Attr], links: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    for a in attrs {
        match a.name.as_str() {
            "deprecated" => out.push_str(&format!("<p class=\"note\"><strong>Deprecated:</strong> {}</p>\n", inline(a.str_arg(0).unwrap_or(""), links))),
            "experimental" => out.push_str("<p class=\"note\"><strong>Experimental:</strong> may change in a minor release.</p>\n"),
            _ => {}
        }
    }
    out
}

fn summary(doc: Option<&ast::Doc>) -> String {
    let Some(d) = doc else { return String::new() };
    let mut words = vec![];
    for line in d.text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("```") || t.starts_with('#') {
            if words.is_empty() && t.starts_with('#') {
                continue;
            }
            break;
        }
        words.push(t);
    }
    let text = words.join(" ");
    let mut plain = String::new();
    let mut in_link_url = false;
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        match c {
            '`' | '*' => {}
            '_' if i == 0 || !chars[i - 1].is_alphanumeric() || !chars.get(i + 1).is_some_and(|n| n.is_alphanumeric()) => {}
            '[' => {}
            ']' if chars.get(i + 1) == Some(&'(') => in_link_url = true,
            ']' => {}
            ')' if in_link_url => in_link_url = false,
            _ if in_link_url => {}
            c => plain.push(*c),
        }
    }
    plain.replace("((", "(")
}

// ---------- pages ----------

const STYLE: &str = r#":root { --bg: #ffffff; --fg: #1d1d1f; --dim: #6b6b73; --line: #e3e3e8; --code: #f5f5f7; --link: #0b62c4; --kw: #8a3ffc; --st: #1a7f37; --nu: #b35900; --ty: #0b62c4; --cm: #6b6b73; }
@media (prefers-color-scheme: dark) { :root { --bg: #17171a; --fg: #e8e8ed; --dim: #9a9aa3; --line: #2e2e33; --code: #222226; --link: #6cb0ff; --kw: #c79bff; --st: #7ee0a0; --nu: #ffb86b; --ty: #6cb0ff; --cm: #8a8a93; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg); font: 16px/1.55 -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; }
a { color: var(--link); text-decoration: none; }
a:hover { text-decoration: underline; }
header { border-bottom: 1px solid var(--line); padding: 12px 16px; display: flex; gap: 16px; align-items: center; flex-wrap: wrap; }
header .title { font-weight: 600; color: var(--fg); }
#search { flex: 1; min-width: 180px; max-width: 420px; padding: 6px 10px; border: 1px solid var(--line); border-radius: 6px; background: var(--code); color: var(--fg); font: inherit; }
#results { list-style: none; margin: 0; padding: 0; position: absolute; top: 52px; left: 16px; right: 16px; max-width: 640px; background: var(--bg); border: 1px solid var(--line); border-radius: 6px; max-height: 60vh; overflow: auto; z-index: 2; }
#results:empty { display: none; }
#results li { padding: 6px 10px; border-bottom: 1px solid var(--line); }
#results li span { color: var(--dim); font-size: 14px; margin-left: 8px; }
.layout { display: flex; max-width: 1100px; margin: 0 auto; }
nav { width: 220px; flex-shrink: 0; padding: 16px; border-right: 1px solid var(--line); font-size: 14px; }
nav ul { list-style: none; margin: 0 0 16px; padding: 0; }
nav h3 { font-size: 12px; text-transform: uppercase; letter-spacing: .05em; color: var(--dim); margin: 16px 0 6px; }
main { flex: 1; min-width: 0; padding: 16px 24px 48px; }
h1 { font-size: 28px; margin: 8px 0 16px; }
h2 { font-size: 21px; margin: 32px 0 12px; border-bottom: 1px solid var(--line); padding-bottom: 4px; }
code, pre { font: 14px/1.5 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
code { background: var(--code); padding: 1px 4px; border-radius: 4px; }
pre { background: var(--code); padding: 12px; border-radius: 6px; overflow-x: auto; }
pre code { background: none; padding: 0; }
.item { margin: 0 0 28px; }
.item > pre.sig { margin: 0 0 8px; border-left: 3px solid var(--link); }
.members { margin-left: 20px; }
.members .item { margin-bottom: 16px; }
.doc > :first-child { margin-top: 0; }
.note { margin: 0 0 8px; padding: 4px 10px; border-left: 3px solid #d29922; background: var(--code); }
.kw { color: var(--kw); } .st { color: var(--st); } .nu { color: var(--nu); } .ty { color: var(--ty); } .cm { color: var(--cm); font-style: italic; }
.summary { color: var(--dim); }
table { border-collapse: collapse; width: 100%; }
td { padding: 6px 8px; border-bottom: 1px solid var(--line); vertical-align: top; }
td:first-child { white-space: nowrap; }
blockquote { margin: 0; padding-left: 12px; border-left: 3px solid var(--line); color: var(--dim); }
@media (max-width: 720px) { nav { display: none; } main { padding: 16px; } }
"#;

const SEARCH_JS: &str = r#"(function () {
  var box = document.getElementById("search"), list = document.getElementById("results");
  if (!box || typeof UNI_SEARCH === "undefined") return;
  box.addEventListener("input", function () {
    var q = box.value.trim().toLowerCase(), html = "", n = 0;
    if (q) for (var i = 0; i < UNI_SEARCH.length && n < 50; i++) {
      var e = UNI_SEARCH[i];
      if (e.n.toLowerCase().indexOf(q) < 0) continue;
      n++;
      html += '<li><a href="' + e.u + '">' + e.n.replace(/</g, "&lt;") + '</a><span>' + e.k + (e.d ? " · " + e.d.replace(/</g, "&lt;") : "") + "</span></li>";
    }
    list.innerHTML = html;
  });
  box.addEventListener("keydown", function (ev) {
    var first = list.querySelector("a");
    if (ev.key === "Enter" && first) location.href = first.getAttribute("href");
    if (ev.key === "Escape") { box.value = ""; list.innerHTML = ""; }
  });
})();
"#;

fn page(title: &str, site: &str, nav: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{} - {}</title>\n<link rel=\"stylesheet\" href=\"style.css\">\n</head>\n<body>\n<header><a class=\"title\" href=\"index.html\">{}</a><input id=\"search\" type=\"search\" placeholder=\"Search\" autocomplete=\"off\" aria-label=\"Search the documentation\"><ul id=\"results\"></ul></header>\n<div class=\"layout\">\n<nav>\n{}</nav>\n<main>\n{}</main>\n</div>\n<script src=\"search-index.js\"></script>\n<script src=\"search.js\"></script>\n</body>\n</html>\n",
        escape(title),
        escape(site),
        escape(site),
        nav,
        body
    )
}


/// A member of a documented item: its name, signature, comment, kind and attributes.
type Member<'a> = (String, String, Option<&'a ast::Doc>, &'static str, &'a [ast::Attr]);

/// What `uni doc` shows of a public item: its kind, its signature and its members.
fn describe<'a>(m: &Module, item: &'a Item) -> Option<(&'static str, String, Vec<Member<'a>>)> {
    let (kind, sig) = match item {
        Item::Fn(f) => ("function", m.fn_sig(f, true)),
        Item::Struct(s) => ("struct", format!("pub {}struct {}{}{}", if s.is_extern { "extern " } else { "" }, s.name.name, m.generics(&s.generics), m.implements(&s.implements))),
        Item::Enum(e) => ("enum", format!("pub enum {}{}{}", e.name.name, m.generics(&e.generics), m.implements(&e.implements))),
        Item::Interface(i) => ("interface", format!("pub interface {}{}", i.name.name, m.generics(&i.generics))),
        Item::Alias(a) => ("type", format!("pub type {}{} = {}", a.name.name, m.generics(&a.generics), m.ty(&a.ty))),
        Item::Const(c) => {
            let value = m.slice(c.value.span);
            let value = if value.len() <= 60 && !value.contains('\n') { format!(" = {}", value) } else { String::new() };
            ("constant", format!("pub const {}{}{}", c.name.name, c.ty.as_ref().map(|t| format!(": {}", m.ty(t))).unwrap_or_default(), value))
        }
        Item::Test(_) | Item::Import(_) => return None,
    };
    // Members: fields, variants and methods.
    let mut members: Vec<Member> = vec![];
    match item {
        Item::Struct(s) => {
            for f in s.fields.iter().filter(|f| f.public) {
                members.push((f.name.name.clone(), m.field_sig(f, true), f.doc.as_ref(), "field", &f.attrs));
            }
            for f in s.methods.iter().filter(|f| f.public) {
                members.push((f.name.name.clone(), m.fn_sig(f, true), f.doc.as_ref(), "method", &f.attrs));
            }
        }
        Item::Enum(e) => {
            for v in &e.variants {
                let sig = if v.fields.is_empty() { v.name.name.clone() } else { format!("{}({})", v.name.name, v.fields.iter().map(|f| m.field_sig(f, false)).collect::<Vec<_>>().join(", ")) };
                members.push((v.name.name.clone(), sig, v.doc.as_ref(), "variant", &v.attrs));
            }
            for f in e.methods.iter().filter(|f| f.public) {
                members.push((f.name.name.clone(), m.fn_sig(f, true), f.doc.as_ref(), "method", &f.attrs));
            }
        }
        Item::Interface(i) => {
            for f in &i.methods {
                members.push((f.name.name.clone(), m.fn_sig(f, false), f.doc.as_ref(), "method", &f.attrs));
            }
        }
        _ => {}
    }
    Some((kind, sig, members))
}

/// The comment and markings of one item or member, as JSON fields: `doc` is the comment's
/// Markdown as written, `deprecated` the reason given, `experimental` whether it is marked.
fn json_notes(doc: Option<&ast::Doc>, attrs: &[ast::Attr]) -> Vec<(&'static str, Json)> {
    let mut fields: Vec<(&'static str, Json)> = vec![("doc", doc.map(|d| d.text.as_str()).unwrap_or("").into())];
    for a in attrs {
        match a.name.as_str() {
            "deprecated" => fields.push(("deprecated", a.str_arg(0).unwrap_or("").into())),
            "experimental" => fields.push(("experimental", true.into())),
            _ => {}
        }
    }
    fields
}

/// `uni doc --format json`: the same items as the HTML pages, as one `docs.json`, for other
/// documentation tools (the website's reference pages are made from it) and for agents.
fn write_json(title: &str, mods: &[Module], out: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(out)?;
    let mut modules = vec![];
    for m in mods {
        let mut items = vec![];
        for item in m.items() {
            let Some((kind, sig, members)) = describe(m, item) else { continue };
            let (name, anchor) = item_anchor(item);
            let mut fields: Vec<(&str, Json)> = vec![("kind", kind.into()), ("name", name.as_str().into()), ("anchor", anchor.as_str().into()), ("signature", sig.as_str().into())];
            fields.extend(json_notes(item.doc(), item.attrs()));
            let members: Vec<Json> = members
                .into_iter()
                .map(|(mname, msig, doc, mkind, attrs)| {
                    let mut f: Vec<(&str, Json)> = vec![("kind", mkind.into()), ("name", mname.as_str().into()), ("signature", msig.as_str().into())];
                    f.extend(json_notes(doc, attrs));
                    Json::Obj(f.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
                })
                .collect();
            fields.push(("members", Json::Arr(members)));
            items.push(Json::Obj(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
        }
        let experimental = crate::modules::EXPERIMENTAL_MODULES.contains(&m.name.as_str()) && m.path.starts_with("<std>");
        modules.push(obj([
            ("name", m.name.as_str().into()),
            ("path", m.path.as_str().into()),
            ("summary", summary(m.ast.doc.as_ref()).into()),
            ("doc", m.ast.doc.as_ref().map(|d| d.text.as_str()).unwrap_or("").into()),
            ("experimental", experimental.into()),
            ("items", Json::Arr(items)),
        ]));
    }
    let n = modules.len();
    let data = obj([("title", title.into()), ("version", env!("CARGO_PKG_VERSION").into()), ("modules", Json::Arr(modules))]).text();
    std::fs::write(out.join("docs.json"), data)?;
    Ok(n)
}

/// Writes the pages; returns how many.
fn write_docs(title: &str, mods: &[Module], out: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(out)?;
    let links = Links::new(mods);
    let mut index: Vec<Json> = vec![];
    let module_nav: String = {
        let mut s = String::from("<h3>Modules</h3>\n<ul>\n");
        for m in mods {
            s.push_str(&format!("<li><a href=\"{}\">{}</a></li>\n", escape(&m.page()), escape(&m.name)));
        }
        s.push_str("</ul>\n");
        s
    };
    let mut pages = 0;
    for m in mods {
        let here = m.name.clone();
        let link = |code: &str| -> Option<String> { links.find(code, &here).filter(|_| !code.contains(' ')) };
        let mut body = format!("<h1>Module <code>{}</code></h1>\n", escape(&m.name));
        if crate::modules::EXPERIMENTAL_MODULES.contains(&m.name.as_str()) && m.path.starts_with("<std>") {
            body.push_str("<p class=\"note\"><strong>Experimental:</strong> this module may change in a minor release; using it warns unless accepted (docs/stability.md).</p>\n");
        }
        if let Some(d) = &m.ast.doc {
            body.push_str(&format!("<div class=\"doc\">\n{}</div>\n", markdown(&d.text, 1, &link)));
        }
        index.push(obj([("n", m.name.as_str().into()), ("k", "module".into()), ("u", m.page().into()), ("d", summary(m.ast.doc.as_ref()).into())]));
        let sections: [(&str, fn(&Item) -> bool); 4] = [
            ("Constants", |i| matches!(i, Item::Const(_))),
            ("Types", |i| matches!(i, Item::Struct(_) | Item::Enum(_) | Item::Alias(_))),
            ("Interfaces", |i| matches!(i, Item::Interface(_))),
            ("Functions", |i| matches!(i, Item::Fn(_))),
        ];
        let mut nav = String::new();
        for (heading, pick) in sections {
            let items: Vec<&Item> = m.items().filter(|i| pick(i)).collect();
            if items.is_empty() {
                continue;
            }
            body.push_str(&format!("<h2 id=\"{}\">{}</h2>\n", heading.to_lowercase(), heading));
            nav.push_str(&format!("<h3>{}</h3>\n<ul>\n", heading));
            for item in items {
                let (name, anchor) = item_anchor(item);
                nav.push_str(&format!("<li><a href=\"#{}\">{}</a></li>\n", escape(&anchor), escape(&name)));
                let Some((kind, sig, members)) = describe(m, item) else { continue };
                let path = format!("{}.{}", m.name, name);
                index.push(obj([("n", path.as_str().into()), ("k", kind.into()), ("u", format!("{}#{}", m.page(), anchor).into()), ("d", summary(item.doc()).into()), ("s", sig.as_str().into())]));
                body.push_str(&format!("<section class=\"item\" id=\"{}\">\n<pre class=\"sig\"><code>{}</code></pre>\n", escape(&anchor), links.signature(&sig, &here, &name)));
                body.push_str(&notice(item.attrs(), &link));
                if let Some(d) = item.doc() {
                    body.push_str(&format!("<div class=\"doc\">\n{}</div>\n", markdown(&d.text, 2, &link)));
                }
                if !members.is_empty() {
                    body.push_str("<div class=\"members\">\n");
                    let mut seen = std::collections::HashSet::new();
                    for (mname, sig, doc, kind, attrs) in members {
                        let first = seen.insert(mname.clone());
                        let id = if first { format!(" id=\"{}.{}\"", escape(&name), escape(&mname)) } else { String::new() };
                        if first {
                            index.push(obj([("n", format!("{}.{}", path, mname).into()), ("k", kind.into()), ("u", format!("{}#{}.{}", m.page(), name, mname).into()), ("d", summary(doc).into()), ("s", sig.as_str().into())]));
                        }
                        body.push_str(&format!("<section class=\"item\"{}>\n<pre class=\"sig\"><code>{}</code></pre>\n", id, links.signature(&sig, &here, &mname)));
                        body.push_str(&notice(attrs, &link));
                        if let Some(d) = doc {
                            body.push_str(&format!("<div class=\"doc\">\n{}</div>\n", markdown(&d.text, 3, &link)));
                        }
                        body.push_str("</section>\n");
                    }
                    body.push_str("</div>\n");
                }
                body.push_str("</section>\n");
            }
            nav.push_str("</ul>\n");
        }
        let _ = &m.path;
        std::fs::write(out.join(m.page()), page(&m.name, title, &format!("{}{}", nav, module_nav), &body))?;
        pages += 1;
    }
    // The index: every module with the first paragraph of its comment.
    let mut body = format!("<h1>{}</h1>\n<table>\n", escape(title));
    for m in mods {
        body.push_str(&format!("<tr><td><a href=\"{}\"><code>{}</code></a></td><td class=\"summary\">{}</td></tr>\n", escape(&m.page()), escape(&m.name), escape(&summary(m.ast.doc.as_ref()))));
    }
    body.push_str("</table>\n");
    std::fs::write(out.join("index.html"), page("Index", title, &module_nav, &body))?;
    pages += 1;
    let data = Json::Arr(index).text();
    std::fs::write(out.join("search-index.json"), &data)?;
    std::fs::write(out.join("search-index.js"), format!("var UNI_SEARCH = {};\n", data))?;
    std::fs::write(out.join("search.js"), SEARCH_JS)?;
    std::fs::write(out.join("style.css"), STYLE)?;
    Ok(pages)
}
