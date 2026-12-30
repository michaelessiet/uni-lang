//! `uni lsp`: a language server, speaking the Language Server Protocol over standard input and
//! output. It is this compiler: the program a file belongs to is loaded, parsed and checked
//! exactly as `uni check` would, with the editor's unsaved text in place of the files on disk,
//! and every answer is read from that.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast;
use crate::diag::Diagnostic;
use crate::index::{Index, Kind, Member};
use crate::json::{self, obj, Json};
use crate::modules;
use crate::source::{Source, Span};

mod nav;

pub const HELP: &str = "uni lsp: the Uni language server

It speaks the Language Server Protocol on standard input and output. Editors start it
themselves; there is nothing to run by hand.

  VS Code      install the extension in editors/vscode
  Zed          install the extension in editors/zed
  Neovim       vim.lsp.config('uni', { cmd = { 'uni', 'lsp' }, filetypes = { 'uni' },
                 root_markers = { 'uni.toml', '.git' } }); vim.lsp.enable('uni')
  Helix        [language-server.uni] command = \"uni\", args = [\"lsp\"]   (languages.toml)
  Emacs        (add-to-list 'eglot-server-programs '(uni-mode . (\"uni\" \"lsp\")))
  Sublime      LSP package: \"clients\": {\"uni\": {\"command\": [\"uni\", \"lsp\"], \"selector\": \"source.uni\"}}
  Kate, others any client that can start a command: `uni lsp`, for files ending in .uni

It provides errors as you type, formatting (of a file or a range), fixes, hover, go to
definition, type definition and implementation, references, highlights, rename, completion,
signature help, call hierarchy, symbols, inlay hints, semantic highlighting, folding,
selection ranges, and Run and Debug above `main` and each test.
editors/README.md has the full setup for each editor.
";

/// One program, checked, with what editors ask about.
struct Analysis {
    src: Source,
    mods: Vec<modules::Module>,
    diags: Vec<Diagnostic>,
    index: Index,
    /// The file on disk for each source file; the standard library's are written out on demand.
    paths: Vec<Option<PathBuf>>,
    /// Where each line of each file starts, as offsets into the combined text.
    lines: Vec<Vec<usize>>,
    /// Whether each file parsed without errors, so its tree can be reused.
    clean: Vec<bool>,
}

impl Analysis {
    /// Hands the parsed files without errors to the next load of the program
    /// (`modules::REUSE`), and returns what is left, to be freed.
    fn donate(mut self) -> Analysis {
        let mods = std::mem::take(&mut self.mods);
        modules::REUSE.with(|r| {
            let mut r = r.borrow_mut();
            r.clear();
            for m in mods {
                let Some(first) = m.ast.items.first() else { continue };
                let f = self.src.file_index(item_start(first));
                if !self.clean.get(f).copied().unwrap_or(false) {
                    continue;
                }
                let file = &self.src.files[f];
                // A tree the compiler wrote into (components' methods, Objective-C classes) has
                // parts in files of their own, written again by the next load: it is parsed
                // again too.
                let inside = |sp: Span| (sp.lo as usize) >= file.base && (sp.hi as usize) <= file.base + file.len;
                let written_into = !m.generated.is_empty()
                    || m.ast.items.iter().any(|it| !inside(crate::check::item_span(it)) || matches!(it, ast::Item::Struct(st) if st.methods.iter().any(|f| !inside(f.span))));
                if written_into {
                    continue;
                }
                let text = self.src.text[file.base..file.base + file.len].to_string();
                r.insert(file.path.clone(), modules::Parsed { base: file.base, text, ast: m.ast });
            }
        });
        self
    }

    fn file_of(&self, path: &Path) -> Option<usize> {
        self.paths.iter().position(|p| p.as_deref() == Some(path))
    }

    fn file_text(&self, f: usize) -> &str {
        let file = &self.src.files[f];
        &self.src.text[file.base..file.base + file.len]
    }

    /// (file, line, UTF-16 column) of an offset.
    fn position(&self, offset: u32) -> (usize, usize, usize) {
        let f = self.src.file_index(offset);
        let o = (offset as usize).min(self.src.files[f].base + self.src.files[f].len);
        let lines = &self.lines[f];
        let line = lines.partition_point(|s| *s <= o).saturating_sub(1);
        let col = self.src.text[lines[line]..o].encode_utf16().count();
        (f, line, col)
    }

    fn offset(&self, f: usize, line: usize, character: usize) -> u32 {
        let lines = &self.lines[f];
        let file = &self.src.files[f];
        let end = file.base + file.len;
        let Some(&start) = lines.get(line) else { return end as u32 };
        let stop = lines.get(line + 1).copied().unwrap_or(end);
        let mut units = 0;
        for (i, c) in self.src.text[start..stop].char_indices() {
            if units >= character || c == '\n' {
                return (start + i) as u32;
            }
            units += c.len_utf16();
        }
        stop as u32
    }

    fn range(&self, span: Span) -> Json {
        let (_, l1, c1) = self.position(span.lo);
        let (f2, mut l2, mut c2) = self.position(span.hi);
        // A span never leaves its file.
        if f2 != self.src.file_index(span.lo) {
            l2 = l1;
            c2 = c1;
        }
        obj([("start", obj([("line", l1.into()), ("character", c1.into())])), ("end", obj([("line", l2.into()), ("character", c2.into())]))])
    }

    fn uri(&self, f: usize) -> Option<String> {
        self.paths[f].as_ref().map(|p| path_to_uri(p))
    }

    fn location(&self, span: Span) -> Option<Json> {
        let uri = self.uri(self.src.file_index(span.lo))?;
        Some(obj([("uri", uri.into()), ("range", self.range(span))]))
    }

    /// The comment lines right above a declaration: its `///` documentation comment, or
    /// else the plain `//` comment there.
    fn doc_comment(&self, decl: Span) -> String {
        let (f, line, col) = self.position(decl.lo);
        let text = self.file_text(f);
        // A C header: the declaration as C writes it, and the comment above it.
        if !self.src.files[f].path.ends_with(".uni") {
            let (c, comment) = crate::c_catalog::describe(text, line, col);
            let name = Path::new(&self.src.files[f].path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut out = format!("```c\n{}\n```", c);
            if !comment.is_empty() {
                out.push_str("\n\n");
                out.push_str(&comment);
            }
            out.push_str(&format!("\n\n*Declared in `{}`*", name));
            return out;
        }
        let lines: Vec<&str> = text.lines().collect();
        let mut out = vec![];
        let mut i = line;
        while i > 0 {
            let raw = lines.get(i - 1).copied().unwrap_or("");
            let l = raw.trim();
            if let Some(c) = crate::parser::doc_line(raw, "///") {
                out.push(c.to_string());
                i -= 1;
            } else if l.starts_with("///") {
                break;
            } else if let Some(c) = l.strip_prefix("//") {
                out.push(c.trim().to_string());
                i -= 1;
            } else if l.starts_with('@') {
                i -= 1;
            } else {
                break;
            }
        }
        out.reverse();
        out.join("\n")
    }
}

/// Where an item starts, near enough to tell its file.
fn item_start(item: &ast::Item) -> u32 {
    match item {
        ast::Item::Fn(d) => d.name.span.lo,
        ast::Item::Struct(d) => d.name.span.lo,
        ast::Item::Enum(d) => d.name.span.lo,
        ast::Item::Const(d) => d.name.span.lo,
        ast::Item::Test(t) => t.span.lo,
        ast::Item::Import(i) => i.span.lo,
        ast::Item::Interface(d) => d.name.span.lo,
        ast::Item::Alias(d) => d.name.span.lo,
    }
}

pub fn path_to_uri(p: &Path) -> String {
    let mut s = String::from("file://");
    for b in p.to_string_lossy().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => s.push(b as char),
            _ => s.push_str(&format!("%{:02X}", b)),
        }
    }
    s
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..(i + 3).min(bytes.len())]).unwrap_or(""), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let p = PathBuf::from(String::from_utf8(out).ok()?);
    Some(p.canonicalize().unwrap_or(p))
}

struct Server {
    out: std::io::Stdout,
    /// Open files and their unsaved text.
    docs: HashMap<PathBuf, String>,
    /// Bumped whenever any text changes: analyses older than this are stale.
    generation: u64,
    cache: HashMap<PathBuf, (u64, Rc<Analysis>)>,
    /// The entry file of the program each file was last found in.
    entry_of: HashMap<PathBuf, PathBuf>,
    /// The files each entry last sent errors for, so they can be cleared.
    published: HashMap<PathBuf, HashSet<String>>,
    std_dir: PathBuf,
    /// Analyses no longer needed go to a thread that frees them: freeing a large program's
    /// trees and index takes a while, and nothing waits for it.
    dropper: std::sync::mpsc::Sender<Analysis>,
    /// The semantic tokens last sent for each file, with their result id, for sending only
    /// what changed.
    tokens: HashMap<PathBuf, (String, Vec<i64>)>,
    token_results: u64,
}

fn analyze(entry: &Path, std_dir: &Path) -> Option<Analysis> {
    let text = modules::read_source(entry).ok()?;
    let project = modules::project_root(entry, None);
    let packages = crate::pkg::prepare(&project, true).unwrap_or_default();
    let test_mode = !text.contains("fn main(");
    // A file named for other systems (`notify.windows.uni`) is checked for the first of them.
    crate::targets::set(crate::toolchain::host_os());
    crate::targets::set(crate::targets::system_for_file(entry));
    let (mut src, mods, load_diags) = modules::load(&entry.to_string_lossy(), text, None, &packages);
    // The built-ins' documented declarations, which their uses refer to.
    src.add_file(crate::builtin_doc::PATH.into(), crate::builtin_doc::TEXT);
    let mut clean = vec![true; src.files.len()];
    for d in &load_diags {
        let f = src.file_index(d.span.lo);
        clean[f] = false;
    }
    let index = Rc::new(std::cell::RefCell::new(Index::default()));
    // The checker runs even when the file does not parse, for hover and completion in the
    // parts that did; a failure inside it must not take the server down.
    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut c = crate::check::Checker::new(&src);
        c.index = Some(index.clone());
        c.run_modules(&mods, test_mode).1
    }));
    let diags = if !load_diags.is_empty() {
        let mut d = load_diags;
        crate::diag::normalize(&mut d);
        d
    } else {
        match checked {
            Ok(d) => d,
            Err(_) => {
                eprintln!("uni lsp: the checker failed on {}; errors are not shown until the next edit", entry.display());
                vec![]
            }
        }
    };
    let mut index = std::mem::take(&mut *index.borrow_mut());
    c_declarations(&mut src, &mut index);
    let mut paths = vec![];
    for f in &src.files {
        if let Some(name) = f.path.strip_prefix("<std>/") {
            // The standard library is inside the compiler; a copy to look at is written out.
            let p = std_dir.join(name);
            let text = &src.text[f.base..f.base + f.len];
            // Once in each run of the server, a copy that is out of date is written again: go
            // to definition must land on the line the compiler read.
            let fresh = WRITTEN.with(|w| w.borrow().contains(&p));
            if !fresh {
                if std::fs::read_to_string(&p).ok().as_deref() != Some(text) {
                    let _ = std::fs::create_dir_all(std_dir);
                    let _ = std::fs::write(&p, text);
                }
                WRITTEN.with(|w| w.borrow_mut().insert(p.clone()));
            }
            paths.push(Some(p));
        } else {
            let p = PathBuf::from(&f.path);
            paths.push(Some(p.canonicalize().unwrap_or(p)));
        }
    }
    let lines = src
        .files
        .iter()
        .map(|f| {
            let mut starts = vec![f.base];
            starts.extend(src.text[f.base..f.base + f.len].bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| f.base + i + 1));
            starts
        })
        .collect();
    Some(Analysis { src, mods, diags, index, paths, lines, clean })
}

thread_local! {
    /// The standard library's files written out in this run of the server.
    static WRITTEN: std::cell::RefCell<HashSet<PathBuf>> = std::cell::RefCell::new(HashSet::new());
}

/// Ties each name the program uses from the imported C headers to where a header declares
/// it, adding the headers it needs to the program's files.
fn c_declarations(src: &mut Source, index: &mut Index) {
    let Some(catalog) = index.c_catalog.clone() else { return };
    let mut added: HashMap<PathBuf, Option<usize>> = HashMap::new();
    for u in std::mem::take(&mut index.c_uses) {
        let decl = catalog.decls.get(&u.name).and_then(|d| {
            let f = (*added.entry(d.file.clone()).or_insert_with(|| {
                let text = std::fs::read_to_string(&d.file).ok()?;
                src.add_file(d.file.to_string_lossy().into_owned(), &text);
                Some(src.files.len() - 1)
            }))?;
            let file = &src.files[f];
            let text = &src.text[file.base..file.base + file.len];
            let start: usize = text.split_inclusive('\n').take((d.line as usize).saturating_sub(1)).map(str::len).sum();
            let line = text[start..].lines().next().unwrap_or("");
            // The name where clang says it is, or nearest to there: a macro's line may be
            // spaced differently from how clang lists it.
            let at = line
                .match_indices(u.name.as_str())
                .map(|(i, _)| i)
                .filter(|i| !line[..*i].ends_with(is_ident) && !line[i + u.name.len()..].starts_with(is_ident))
                .min_by_key(|i| (*i as i64 - (d.col as i64 - 1)).abs())?;
            let lo = (file.base + start + at) as u32;
            Some(Span { lo, hi: lo + u.name.len() as u32 })
        });
        index.uses.push(crate::index::Use { span: u.span, decl: decl.unwrap_or(u.span), kind: u.kind, hover: u.hover, mutable: false });
    }
}

const KEYWORDS: &[&str] = &[
    "as", "assert", "async", "await", "break", "const", "continue", "defer", "else", "enum", "extern", "false", "fn", "for", "if", "implements", "import", "in", "interface", "match", "mut", "null",
    "own", "pub", "export", "return", "self", "shared", "struct", "test", "true", "type", "unsafe", "var", "weak", "while",
];
const BUILTINS: &[(&str, &str)] = &[
    ("print", "fn print(value)"),
    ("eprint", "fn eprint(value)"),
    ("panic", "fn panic(message: str)"),
    ("error", "fn error(message: str): Error"),
    ("spawn", "fn spawn(work: fn(): T): Task<T>"),
    ("ref_count", "fn ref_count(handle): i64"),
    ("same", "fn same(a, b): bool"),
    ("Some", "Some(value)"),
    ("None", "None"),
    ("Ok", "Ok(value)"),
    ("Err", "Err(error)"),
    ("size_of", "fn size_of<T>(): i64"),
    ("alloc", "unsafe fn alloc<T>(count: i64): *T"),
    ("free", "unsafe fn free(pointer: *T)"),
];
const TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32", "f64", "bool", "char", "str", "String", "void", "List", "Map", "Set", "Box", "Result", "Task", "Mutex", "Channel", "RwLock", "Atomic", "Error", "Arena",
];
const STD_MODULES: &[&str] = &["math", "io", "fs", "os", "process", "time", "random", "encoding", "crypto", "date", "json", "regex", "args", "log", "template", "compress", "sqlite", "sql", "postgres", "mysql", "redis", "bson", "mongodb", "net", "http", "file", "path", "url", "signal", "csv", "toml", "uuid", "sync", "hash", "watch", "ignore", "diff", "protobuf", "grpc", "fuzzy", "jsonschema", "assets", "dev", "bench", "testing"];

const TOKEN_TYPES: &[&str] = &["variable", "parameter", "function", "method", "struct", "enum", "enumMember", "property", "interface", "typeParameter", "namespace"];

/// What an asset is, for completion and hover: `PNG image, 64 × 32 pixels, 2.1 KB`, or
/// `JPEG image, ...`.
fn asset_detail(root: &Path, name: &str) -> String {
    let file = crate::assets::folder(root).join(name);
    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_uppercase()).unwrap_or_default();
    if ext == "PNG" {
        let mut head = [0u8; 24];
        let read = std::fs::File::open(&file).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
        if let (Ok(()), Some((w, h))) = (read, crate::assets::png_size(&head)) {
            return format!("PNG image, {} × {} pixels, {}", w, h, crate::assets::size_text(size));
        }
    }
    if ext == "JPG" || ext == "JPEG" {
        // The frame header comes after the EXIF data, which may take 64 KB.
        let mut head = Vec::new();
        let read = std::fs::File::open(&file).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 128 * 1024), &mut head));
        if let (Ok(_), Some((w, h))) = (read, crate::assets::jpeg_size(&head)) {
            return format!("JPEG image, {} × {} pixels, {}", w, h, crate::assets::size_text(size));
        }
    }
    if ext.is_empty() {
        crate::assets::size_text(size)
    } else {
        format!("{} file, {}", ext, crate::assets::size_text(size))
    }
}

fn token_type(k: Kind) -> usize {
    match k {
        Kind::Variable | Kind::Constant => 0,
        Kind::Parameter => 1,
        Kind::Function => 2,
        Kind::Method => 3,
        Kind::Struct => 4,
        Kind::Enum => 5,
        Kind::Variant => 6,
        Kind::Field => 7,
        Kind::Interface => 8,
        Kind::TypeParameter => 9,
        Kind::Module => 10,
    }
}

fn completion_kind(k: Kind) -> i64 {
    match k {
        Kind::Method => 2,
        Kind::Function => 3,
        Kind::Field => 5,
        Kind::Variable | Kind::Parameter => 6,
        Kind::Interface => 8,
        Kind::Module => 9,
        Kind::Enum => 13,
        Kind::Variant => 20,
        Kind::Constant => 21,
        Kind::Struct => 22,
        Kind::TypeParameter => 25,
    }
}

fn symbol_kind(k: Kind) -> i64 {
    match k {
        Kind::Module => 2,
        Kind::Method => 6,
        Kind::Field => 8,
        Kind::Enum => 10,
        Kind::Interface => 11,
        Kind::Function => 12,
        Kind::Variable | Kind::Parameter => 13,
        Kind::Constant => 14,
        Kind::Variant => 22,
        Kind::Struct => 23,
        Kind::TypeParameter => 26,
    }
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn member_item(m: &Member) -> Json {
    let mut item = vec![("label".to_string(), Json::from(m.name.as_str())), ("kind".to_string(), completion_kind(m.kind).into()), ("detail".to_string(), m.detail.as_str().into())];
    if let Some(params) = &m.params {
        // The parameters are offered as places to fill in.
        let holes: Vec<String> = params.iter().enumerate().map(|(i, p)| format!("${{{}:{}}}", i + 1, p)).collect();
        item.push(("insertText".to_string(), format!("{}({})", m.name, holes.join(", ")).into()));
        item.push(("insertTextFormat".to_string(), 2i64.into()));
    }
    if let Some(doc) = m.doc.as_ref().filter(|d| !d.is_empty()) {
        item.push(("documentation".to_string(), obj([("kind", "markdown".into()), ("value", doc.as_str().into())])));
    }
    if m.deprecated {
        // CompletionItemTag.Deprecated: shown struck through.
        item.push(("tags".to_string(), Json::Arr(vec![1i64.into()])));
    }
    Json::Obj(item)
}

impl Server {
    fn send(&mut self, msg: Json) {
        let body = msg.text();
        let mut out = self.out.lock();
        let _ = write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body);
        let _ = out.flush();
    }

    fn reply(&mut self, id: &Json, result: Json) {
        self.send(obj([("jsonrpc", "2.0".into()), ("id", id.clone()), ("result", result)]));
    }

    fn fail(&mut self, id: &Json, code: i64, message: &str) {
        self.send(obj([("jsonrpc", "2.0".into()), ("id", id.clone()), ("error", obj([("code", code.into()), ("message", message.into())]))]));
    }

    fn analysis_of_entry(&mut self, entry: &Path) -> Option<Rc<Analysis>> {
        if let Some((generation, a)) = self.cache.get(entry) {
            if *generation == self.generation {
                return Some(a.clone());
            }
        }
        modules::OVERLAY.with(|o| *o.borrow_mut() = self.docs.clone());
        // The files that did not change are not parsed again: the last analysis of this
        // program gives them up, and the rest of it is freed on another thread.
        if let Some((_, old)) = self.cache.remove(entry) {
            if let Ok(old) = Rc::try_unwrap(old) {
                let rest = old.donate();
                let _ = self.dropper.send(rest);
            }
        }
        let a = Rc::new(analyze(entry, &self.std_dir)?);
        self.cache.insert(entry.to_path_buf(), (self.generation, a.clone()));
        Some(a)
    }

    /// The program a file belongs to: the nearest `main.uni` above it whose program imports
    /// it, or else the file on its own.
    fn analysis(&mut self, file: &Path) -> Option<(Rc<Analysis>, usize)> {
        if let Some(entry) = self.entry_of.get(file).cloned() {
            if let Some(a) = self.analysis_of_entry(&entry) {
                if let Some(f) = a.file_of(file) {
                    return Some((a, f));
                }
            }
        }
        let mut dir = file.parent().map(|d| d.to_path_buf());
        let mut steps = 0;
        while let Some(d) = dir {
            let main = d.join("main.uni");
            if main.is_file() && main != file {
                if let Some(a) = self.analysis_of_entry(&main) {
                    if let Some(f) = a.file_of(file) {
                        self.entry_of.insert(file.to_path_buf(), main);
                        return Some((a, f));
                    }
                }
            }
            steps += 1;
            if d.join("uni.toml").is_file() || d.join(".git").exists() || steps > 6 {
                break;
            }
            dir = d.parent().map(|p| p.to_path_buf());
        }
        let a = self.analysis_of_entry(file)?;
        let f = a.file_of(file)?;
        self.entry_of.insert(file.to_path_buf(), file.to_path_buf());
        Some((a, f))
    }

    fn diagnostic(a: &Analysis, d: &Diagnostic) -> Json {
        let related: Vec<Json> = d.related.iter().filter_map(|(span, note)| Some(obj([("location", a.location(*span)?), ("message", note.as_str().into())]))).collect();
        let message = if d.label.is_empty() { d.message.clone() } else { format!("{}\n{}", d.message, d.label) };
        let mut o = vec![
            ("range".to_string(), a.range(d.span)),
            ("severity".to_string(), (if d.warning { 2i64 } else { 1i64 }).into()),
            ("code".to_string(), d.code.into()),
            ("source".to_string(), "uni".into()),
            ("message".to_string(), message.into()),
        ];
        if !related.is_empty() {
            o.push(("relatedInformation".to_string(), related.into()));
        }
        if d.code == "W0002" {
            // DiagnosticTag.Deprecated: the use is shown struck through.
            o.push(("tags".to_string(), Json::Arr(vec![2i64.into()])));
        }
        Json::Obj(o)
    }

    fn publish_safely(&mut self, file: &Path) {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.publish(file))).is_err() {
            eprintln!("uni lsp: could not send the errors of {}", file.display());
        }
    }

    /// Sends the errors of the program `file` belongs to, for each of its files.
    fn publish(&mut self, file: &Path) {
        let Some((a, _)) = self.analysis(file) else { return };
        let entry = self.entry_of.get(file).cloned().unwrap_or(file.to_path_buf());
        let mut by_file: HashMap<String, Vec<Json>> = HashMap::new();
        for (f, p) in a.paths.iter().enumerate() {
            // Only files of the project: the standard library is not the user's to fix.
            if p.is_some() && !a.src.files[f].path.starts_with("<std>/") {
                if let Some(uri) = a.uri(f) {
                    by_file.entry(uri).or_default();
                }
            }
        }
        for d in &a.diags {
            if let Some(uri) = a.uri(a.src.file_index(d.span.lo)) {
                by_file.entry(uri).or_default().push(Self::diagnostic(&a, d));
            }
        }
        let before = self.published.remove(&entry).unwrap_or_default();
        for uri in before {
            by_file.entry(uri).or_default();
        }
        let mut sent = HashSet::new();
        let mut uris: Vec<String> = by_file.keys().cloned().collect();
        uris.sort();
        for uri in uris {
            let diags = by_file.remove(&uri).unwrap_or_default();
            if !diags.is_empty() {
                sent.insert(uri.clone());
            }
            self.send(obj([("jsonrpc", "2.0".into()), ("method", "textDocument/publishDiagnostics".into()), ("params", obj([("uri", uri.into()), ("diagnostics", diags.into())]))]));
        }
        self.published.insert(entry, sent);
    }

    /// The analysis, file and offset a request with a position is about.
    fn at(&mut self, params: &Json) -> Option<(Rc<Analysis>, usize, u32)> {
        let path = uri_to_path(params.get("textDocument").get("uri").str()?)?;
        let (a, f) = self.analysis(&path)?;
        let pos = params.get("position");
        let offset = a.offset(f, pos.get("line").int()? as usize, pos.get("character").int()? as usize);
        Some((a, f, offset))
    }

    fn hover(&mut self, params: &Json) -> Json {
        if let Some(h) = self.asset_hover(params) {
            return h;
        }
        let Some((a, _, offset)) = self.at(params) else { return Json::Null };
        let Some(u) = a.index.at(offset) else { return Json::Null };
        let mut text = format!("```uni\n{}\n```", u.hover);
        let doc = if matches!(u.kind, Kind::Variable | Kind::Parameter | Kind::TypeParameter) { String::new() } else { a.doc_comment(u.decl) };
        if !doc.is_empty() {
            text.push_str("\n\n");
            text.push_str(&doc);
        }
        obj([("contents", obj([("kind", "markdown".into()), ("value", text.into())])), ("range", a.range(u.span))])
    }

    fn definition(&mut self, params: &Json) -> Json {
        if let Some(d) = self.asset_definition(params) {
            return d;
        }
        let Some((a, _, offset)) = self.at(params) else { return Json::Null };
        a.index.at(offset).and_then(|u| a.location(u.decl)).unwrap_or(Json::Null)
    }

    fn references(&mut self, params: &Json) -> Json {
        let Some((a, _, offset)) = self.at(params) else { return Json::Null };
        let Some(u) = a.index.at(offset) else { return Json::Null };
        let with_decl = params.get("context").get("includeDeclaration") != &Json::Bool(false);
        a.index.references(u.decl).into_iter().filter(|s| with_decl || *s != u.decl).filter_map(|s| a.location(s)).collect::<Vec<_>>().into()
    }

    fn prepare_rename(&mut self, params: &Json) -> Json {
        let Some((a, _, offset)) = self.at(params) else { return Json::Null };
        let Some(u) = a.index.at(offset) else { return Json::Null };
        if a.src.path_of(u.decl.lo).starts_with("<std>/") || !a.src.path_of(u.decl.lo).ends_with(".uni") {
            return Json::Null;
        }
        a.range(u.span)
    }

    fn rename(&mut self, id: &Json, params: &Json) {
        let Some((a, _, offset)) = self.at(params) else { return self.reply(id, Json::Null) };
        let Some(u) = a.index.at(offset) else { return self.reply(id, Json::Null) };
        let new_name = params.get("newName").str().unwrap_or("");
        if new_name.is_empty() || !new_name.chars().all(is_ident) || new_name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) || KEYWORDS.contains(&new_name) {
            return self.fail(id, -32602, &format!("`{}` is not a name", new_name));
        }
        if a.src.path_of(u.decl.lo).starts_with("<std>/") {
            return self.fail(id, -32602, "this is declared in the standard library and cannot be renamed");
        }
        if !a.src.path_of(u.decl.lo).ends_with(".uni") {
            return self.fail(id, -32602, "this is declared in a C header and cannot be renamed");
        }
        let mut changes: Vec<(String, Vec<Json>)> = vec![];
        let old = &a.src.text[u.decl.lo as usize..u.decl.hi as usize];
        // A method of an interface and the methods that implement it are renamed together.
        let mut decls = vec![u.decl];
        if u.kind == Kind::Method {
            let mut i = 0;
            while i < decls.len() {
                for (k, v) in &a.index.impls {
                    for (from, to) in [(k, v), (v, k)] {
                        if *from == decls[i] && !decls.contains(to) && a.index.at(to.lo).map(|x| x.kind == Kind::Method).unwrap_or(false) {
                            decls.push(*to);
                        }
                    }
                }
                i += 1;
            }
        }
        if decls.iter().any(|d| a.src.path_of(d.lo).starts_with("<std>/")) {
            return self.fail(id, -32602, "this implements an interface of the standard library and cannot be renamed");
        }
        for span in decls.iter().flat_map(|d| a.index.references(*d)) {
            // A use under another name (`import m.{x as y}`) keeps that name.
            if &a.src.text[span.lo as usize..span.hi as usize] != old {
                continue;
            }
            let Some(uri) = a.uri(a.src.file_index(span.lo)) else { continue };
            let edit = obj([("range", a.range(span)), ("newText", new_name.into())]);
            match changes.iter_mut().find(|(k, _)| *k == uri) {
                Some((_, v)) => v.push(edit),
                None => changes.push((uri, vec![edit])),
            }
        }
        self.reply(id, obj([("changes", Json::Obj(changes.into_iter().map(|(k, v)| (k, v.into())).collect()))]));
    }

    fn formatting(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some(text) = self.docs.get(&path).cloned().or_else(|| std::fs::read_to_string(&path).ok()) else { return Json::Null };
        match crate::fmt::format(&text) {
            Ok(new) if new != text => {
                let lines = text.split('\n').count();
                let range = obj([("start", obj([("line", 0i64.into()), ("character", 0i64.into())])), ("end", obj([("line", lines.into()), ("character", 0i64.into())]))]);
                vec![obj([("range", range), ("newText", new.into())])].into()
            }
            _ => Json::Arr(vec![]),
        }
    }

    fn code_actions(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let r = params.get("range");
        let lo = a.offset(f, r.get("start").get("line").int().unwrap_or(0) as usize, r.get("start").get("character").int().unwrap_or(0) as usize);
        let hi = a.offset(f, r.get("end").get("line").int().unwrap_or(0) as usize, r.get("end").get("character").int().unwrap_or(0) as usize);
        let mut out = vec![];
        // Quick fixes, and with `source.fixAll` every safe fix of the file at once, as
        // `uni fix` applies them. A request for other kinds gets nothing.
        let only = params.get("context").get("only");
        let wants = |kind: &str| only.is_null() || only.items().iter().any(|k| k.str().map(|k| k.is_empty() || kind.starts_with(k)).unwrap_or(false));
        let edits_of = |fixes: &[&crate::diag::Fix]| {
            let mut changes: Vec<(String, Vec<Json>)> = vec![];
            let mut taken: Vec<Span> = vec![];
            for fix in fixes {
                // Two fixes may touch the same text: the first is kept.
                let clash = |e: &crate::diag::Edit| taken.iter().any(|t| (t.lo < e.span.hi && e.span.lo < t.hi) || *t == e.span);
                if fix.edits.iter().any(clash) {
                    continue;
                }
                for e in &fix.edits {
                    taken.push(e.span);
                    let Some(uri) = a.uri(a.src.file_index(e.span.lo)) else { continue };
                    let edit = obj([("range", a.range(e.span)), ("newText", e.replace.as_str().into())]);
                    match changes.iter_mut().find(|(k, _)| *k == uri) {
                        Some((_, v)) => v.push(edit),
                        None => changes.push((uri, vec![edit])),
                    }
                }
            }
            obj([("changes", Json::Obj(changes.into_iter().map(|(k, v)| (k, v.into())).collect()))])
        };
        if wants("quickfix") {
            let mut seen = HashSet::new();
            for d in &a.diags {
                if a.src.file_index(d.span.lo) != f || d.span.hi < lo || d.span.lo > hi {
                    continue;
                }
                for fix in &d.fixes {
                    let mut title = fix.description.clone();
                    if let Some(c) = title.get(0..1) {
                        title = format!("{}{}", c.to_uppercase(), &title[1..]);
                    }
                    let edit = edits_of(&[fix]);
                    // Errors that share a cause offer the same fix once.
                    if !seen.insert((title.clone(), edit.text())) {
                        continue;
                    }
                    out.push(obj([("title", title.into()), ("kind", "quickfix".into()), ("isPreferred", fix.safe.into()), ("diagnostics", vec![Self::diagnostic(&a, d)].into()), ("edit", edit)]));
                }
            }
        }
        if !only.is_null() && wants("source.fixAll") {
            let safe: Vec<&crate::diag::Fix> = a.diags.iter().filter(|d| a.src.file_index(d.span.lo) == f).flat_map(|d| d.fixes.iter().filter(|x| x.safe)).collect();
            if !safe.is_empty() {
                out.push(obj([("title", "Apply every safe fix".into()), ("kind", "source.fixAll".into()), ("edit", edits_of(&safe))]));
            }
        }
        out.into()
    }

    /// The asset path being written at the position `params` gives, when the string there is
    /// given to `ui.asset`, `assets.read` or `assets.text`: the file, the project's root, what
    /// the function takes, the line, and the string's contents' byte range and the position's
    /// byte column in it. Read from the editor's text, so that it works while the line does not
    /// parse yet (a string not closed).
    fn asset_at(&self, params: &Json) -> Option<(PathBuf, PathBuf, crate::assets::Wants, usize, String, usize, usize, usize)> {
        let path = uri_to_path(params.get("textDocument").get("uri").str()?)?;
        let text = match self.docs.get(&path) {
            Some(t) => t.clone(),
            None => std::fs::read_to_string(&path).ok()?,
        };
        let pos = params.get("position");
        let line_no = pos.get("line").int()? as usize;
        let character = pos.get("character").int()? as usize;
        let line = text.split('\n').nth(line_no)?.trim_end_matches('\r').to_string();
        let mut col = line.len();
        let mut units = 0;
        for (i, c) in line.char_indices() {
            if units >= character {
                col = i;
                break;
            }
            units += c.len_utf16();
        }
        let (wants, lo, hi) = crate::assets::literal_at(&line, col)?;
        let root = modules::project_root(&path, None);
        Some((path, root, wants, line_no, line, lo, hi, col))
    }

    /// Completion of an asset's path, a folder at a time, as the files are in `assets`.
    fn asset_completion(&self, params: &Json) -> Option<Json> {
        let (_, root, wants, line_no, line, lo, _, col) = self.asset_at(params)?;
        let typed = &line[lo..col];
        let folder = typed.rfind('/').map(|i| &typed[..=i]).unwrap_or("");
        let units = |s: &str| s.encode_utf16().count() as i64;
        let range = obj([
            ("start", obj([("line", (line_no as i64).into()), ("character", units(&line[..lo]).into())])),
            ("end", obj([("line", (line_no as i64).into()), ("character", units(&line[..col]).into())])),
        ]);
        let mut items = vec![];
        let mut folders: Vec<String> = vec![];
        for name in crate::assets::list(&root) {
            let Some(rest) = name.strip_prefix(folder) else { continue };
            if let Some((sub, _)) = rest.split_once('/') {
                if folders.iter().any(|f| f == sub) {
                    continue;
                }
                folders.push(sub.to_string());
                let full = format!("{}{}/", folder, sub);
                items.push(obj([
                    ("label", format!("{}/", sub).into()),
                    ("kind", 19i64.into()),
                    ("detail", "folder".into()),
                    ("sortText", format!("0{}", sub).into()),
                    ("filterText", full.as_str().into()),
                    ("textEdit", obj([("range", range.clone()), ("newText", full.as_str().into())])),
                    // The files inside are offered next.
                    ("command", obj([("title", "files".into()), ("command", "editor.action.triggerSuggest".into())])),
                ]));
                continue;
            }
            if wants == crate::assets::Wants::Picture && !crate::assets::is_picture(&name) {
                continue;
            }
            let full = format!("{}{}", folder, rest);
            items.push(obj([
                ("label", rest.into()),
                ("kind", 17i64.into()),
                ("detail", asset_detail(&root, &name).into()),
                ("sortText", format!("1{}", rest).into()),
                ("filterText", full.as_str().into()),
                ("textEdit", obj([("range", range.clone()), ("newText", full.as_str().into())])),
            ]));
        }
        Some(items.into())
    }

    /// Hovering over an asset's path: the file, its size, and an image's pixels.
    fn asset_hover(&self, params: &Json) -> Option<Json> {
        let (_, root, _, _, line, lo, hi, _) = self.asset_at(params)?;
        let name = &line[lo..hi];
        let file = crate::assets::folder(&root).join(name);
        let text = if file.is_file() {
            format!("**{}/{}**\n\n{}", crate::assets::FOLDER, name, asset_detail(&root, name))
        } else {
            format!("**{}/{}**\n\nThere is no such file in the `{}` folder.", crate::assets::FOLDER, name, crate::assets::FOLDER)
        };
        Some(obj([("contents", obj([("kind", "markdown".into()), ("value", text.into())]))]))
    }

    /// Going to an asset's path opens the file.
    fn asset_definition(&self, params: &Json) -> Option<Json> {
        let (_, root, _, _, line, lo, hi, _) = self.asset_at(params)?;
        let file = crate::assets::folder(&root).join(&line[lo..hi]);
        if !file.is_file() {
            return Some(Json::Null);
        }
        let zero = obj([("line", 0i64.into()), ("character", 0i64.into())]);
        Some(obj([("uri", path_to_uri(&file.canonicalize().unwrap_or(file)).into()), ("range", obj([("start", zero.clone()), ("end", zero)]))]))
    }

    fn completion(&mut self, params: &Json) -> Json {
        if let Some(items) = self.asset_completion(params) {
            return items;
        }
        let Some((a, f, offset)) = self.at(params) else { return Json::Null };
        let file = &a.src.files[f];
        let text = &a.src.text;
        let mut start = offset as usize;
        while start > file.base && text[..start].chars().next_back().map(is_ident).unwrap_or(false) {
            start -= 1;
        }
        // After a dot: the fields and methods of what is before it, or a module's items.
        if start > file.base && text.as_bytes()[start - 1] == b'.' {
            let exact = |a: &Analysis| a.index.dots.iter().rev().find(|d| d.at as usize == start).map(|d| d.members.iter().map(member_item).collect::<Vec<_>>());
            if let Some(items) = exact(&a) {
                return items.into();
            }
            // With nothing typed after the dot, the name on the next line reads as the one
            // after it: what may follow is the same.
            let next = start + text[start..file.base + file.len].len() - text[start..file.base + file.len].trim_start().len();
            if next > start && text[start..next].contains('\n') && !text[start..offset as usize].contains('\n') {
                if let Some(d) = a.index.dots.iter().rev().find(|d| d.at as usize == next) {
                    return d.members.iter().map(member_item).collect::<Vec<_>>().into();
                }
            }
            // With nothing after the dot yet, the line does not parse as it stands (the next
            // line reads as its continuation). The program is checked once more with a name
            // put in after the dot, and the answer is read from that.
            // This check is not kept: the cached analysis stays that of the real text.
            let Some(path) = a.paths[f].clone() else { return Json::Arr(vec![]) };
            let at = offset as usize - file.base;
            let mut patched = a.file_text(f).to_string();
            patched.insert_str(at, "x\n");
            let mut docs = self.docs.clone();
            docs.insert(path.clone(), patched);
            modules::OVERLAY.with(|o| *o.borrow_mut() = docs);
            let entry = self.entry_of.get(&path).cloned().unwrap_or(path);
            let items = analyze(&entry, &self.std_dir).and_then(|b| exact(&b)).unwrap_or_default();
            modules::OVERLAY.with(|o| *o.borrow_mut() = self.docs.clone());
            return items.into();
        }
        let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0).max(file.base);
        let before = text[line_start..start].trim_start();
        let mut items = vec![];
        if before.starts_with("import ") {
            // Module paths: the standard library, and the files and folders of the project.
            let typed = before["import ".len()..].trim_start_matches("pkg ").trim();
            if !typed.contains('.') {
                for m in STD_MODULES {
                    items.push(obj([("label", (*m).into()), ("kind", 9i64.into()), ("detail", "standard library".into())]));
                }
            }
            if let Some(path) = &a.paths[f] {
                let root = modules::project_root(path, None);
                let mut dir = root.clone();
                for part in typed.split('.').take(typed.matches('.').count()) {
                    dir = dir.join(part);
                }
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    let mut names: Vec<(String, bool)> = rd
                        .filter_map(|e| e.ok())
                        .filter_map(|e| {
                            let name = e.file_name().to_string_lossy().to_string();
                            let is_dir = e.path().is_dir();
                            if is_dir && !name.starts_with('.') {
                                Some((name, true))
                            } else {
                                name.strip_suffix(".uni").filter(|n| *n != "main").map(|n| (n.to_string(), false))
                            }
                        })
                        .collect();
                    names.sort();
                    for (n, is_dir) in names {
                        items.push(obj([("label", n.into()), ("kind", (if is_dir { 19i64 } else { 9i64 }).into()), ("detail", (if is_dir { "folder" } else { "module" }).into())]));
                    }
                }
            }
            return items.into();
        }
        let mut seen = HashSet::new();
        for l in a.index.locals.iter().rev() {
            if l.scope.lo <= offset && offset <= l.scope.hi && l.decl.lo < start as u32 && seen.insert(l.name.clone()) {
                items.push(obj([("label", l.name.as_str().into()), ("kind", completion_kind(l.kind).into()), ("detail", l.detail.as_str().into())]));
            }
        }
        if let Some(globals) = a.index.globals.get(f.min(a.index.globals.len().saturating_sub(1))) {
            for m in globals {
                if seen.insert(m.name.clone()) {
                    items.push(member_item(m));
                }
            }
        }
        // The built-ins, with their documentation.
        for (name, detail) in BUILTINS {
            if seen.insert(name.to_string()) {
                items.push(match crate::builtin_doc::get(name) {
                    Some(e) => member_item(&Member { name: name.to_string(), kind: e.kind, detail: e.sig.clone(), params: e.params.clone(), doc: Some(e.doc.clone()), deprecated: false }),
                    None => obj([("label", (*name).into()), ("kind", 3i64.into()), ("detail", (*detail).into())]),
                });
            }
        }
        for t in TYPES {
            if seen.insert(t.to_string()) {
                let mut item = vec![("label".to_string(), Json::from(*t)), ("kind".to_string(), 22i64.into())];
                if let Some(e) = crate::builtin_doc::get(&format!("type {}", t)) {
                    item.push(("documentation".to_string(), obj([("kind", "markdown".into()), ("value", e.doc.as_str().into())])));
                }
                items.push(Json::Obj(item));
            }
        }
        for k in KEYWORDS {
            if seen.insert(k.to_string()) {
                items.push(obj([("label", (*k).into()), ("kind", 14i64.into())]));
            }
        }
        items.into()
    }

    fn signature_help(&mut self, params: &Json) -> Json {
        let Some((a, f, offset)) = self.at(params) else { return Json::Null };
        let file = &a.src.files[f];
        let text = a.src.text.as_bytes();
        // Back to the `(` this position is inside, counting the commas passed on the way.
        let (mut i, mut depth, mut commas) = (offset as usize, 0i32, 0usize);
        let open = loop {
            if i <= file.base {
                return Json::Null;
            }
            i -= 1;
            match text[i] {
                b')' | b']' | b'}' => depth += 1,
                b'[' | b'{' if depth > 0 => depth -= 1,
                b'[' | b'{' => return Json::Null,
                b'(' if depth > 0 => depth -= 1,
                b'(' => break i,
                b',' if depth == 0 => commas += 1,
                b'\n' if depth == 0 && commas == 0 && text[i + 1..offset as usize].iter().all(|c| c.is_ascii_whitespace()) => {}
                _ => {}
            }
        };
        // Past type arguments written out, as in `db.transaction<i64>(`.
        let mut end = open;
        if end > file.base && text[end - 1] == b'>' {
            let mut depth = 0i32;
            let mut j = end;
            while j > file.base {
                j -= 1;
                match text[j] {
                    b'>' => depth += 1,
                    b'<' => {
                        depth -= 1;
                        if depth == 0 {
                            end = j;
                            break;
                        }
                    }
                    b'(' | b')' | b'{' | b'}' | b'\n' | b';' => break,
                    _ => {}
                }
            }
        }
        let mut s = end;
        while s > file.base && is_ident(text[s - 1] as char) {
            s -= 1;
        }
        if s == end {
            return Json::Null;
        }
        let name = &a.src.text[s..end];
        let callable = |k: Kind| matches!(k, Kind::Function | Kind::Method | Kind::Variant);
        let text_of = |sp: Span| &a.src.text[sp.lo as usize..sp.hi as usize];
        // What is before the dot, in `math.abs(` or `c.abs(`.
        let qualifier = |at: usize| -> Option<&str> {
            if at <= file.base || text[at - 1] != b'.' {
                return None;
            }
            let mut q = at - 1;
            while q > file.base && is_ident(text[q - 1] as char) {
                q -= 1;
            }
            Some(&a.src.text[q..at - 1]).filter(|q| !q.is_empty())
        };
        let q = qualifier(s);
        let found = match a.index.at(s as u32).filter(|u| callable(u.kind)) {
            Some(u) => Some((u.hover.clone(), Some(u.decl))),
            // The line may not parse while it is typed: the function is found by its name, and
            // by what is before the dot.
            None => {
                let same = a.index.uses.iter().find(|u| callable(u.kind) && text_of(u.span) == name && qualifier(u.span.lo as usize) == q && u.span != u.decl);
                let other_module = |h: &str| STD_MODULES.iter().any(|m| Some(*m) != q && h.starts_with(&format!("fn {}.", m)));
                let decl = || a.index.uses.iter().find(|u| callable(u.kind) && u.span == u.decl && text_of(u.span) == name && !other_module(&u.hover));
                let c_alias = q.map(|q| a.index.uses.iter().any(|u| u.kind == Kind::Module && u.hover.starts_with("import c") && text_of(u.span) == q)).unwrap_or(false);
                if let Some(u) = same {
                    Some((u.hover.clone(), Some(u.decl)))
                } else if c_alias {
                    // Not used yet: as C declares it.
                    a.index.c_catalog.as_ref().and_then(|c| c.decls.get(name)).filter(|d| d.kind == Kind::Function).map(|d| (d.detail.clone(), None))
                } else if let Some(u) = decl() {
                    Some((u.hover.clone(), Some(u.decl)))
                } else {
                    BUILTINS.iter().find(|b| b.0 == name && q.is_none()).map(|b| (b.1.to_string(), None))
                }
            }
        };
        let Some((label, decl)) = found else { return Json::Null };
        let ps: Vec<Json> = crate::builtin_doc::split_params(&label).into_iter().filter(|p| !p.is_empty() && !p.ends_with("self") && *p != "void").map(|p| obj([("label", p.into())])).collect();
        let active = commas.min(ps.len().saturating_sub(1));
        let mut sig = vec![("label".to_string(), Json::from(label.clone())), ("parameters".to_string(), ps.into())];
        let doc = decl.map(|d| a.doc_comment(d)).unwrap_or_default();
        if !doc.is_empty() {
            sig.push(("documentation".to_string(), obj([("kind", "markdown".into()), ("value", doc.into())])));
        }
        obj([("signatures", vec![Json::Obj(sig)].into()), ("activeSignature", 0i64.into()), ("activeParameter", active.into())])
    }

    fn document_symbols(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let in_file = |s: Span| a.src.file_index(s.lo) == f;
        let sym = |name: &str, kind: i64, full: Span, sel: Span, children: Vec<Json>| {
            let full = if full.lo <= sel.lo && sel.hi <= full.hi { full } else { sel };
            obj([("name", name.into()), ("kind", kind.into()), ("range", a.range(full)), ("selectionRange", a.range(sel)), ("children", children.into())])
        };
        let func = |d: &ast::FnDecl, kind: i64| sym(&d.name.name, kind, Span { lo: d.span.lo, hi: d.body.span.hi.max(d.span.hi) }, d.name.span, vec![]);
        let mut out = vec![];
        for m in &a.mods {
            for item in &m.ast.items {
                match item {
                    ast::Item::Fn(d) if in_file(d.name.span) => out.push(func(d, 12)),
                    ast::Item::Struct(d) if in_file(d.name.span) => {
                        let mut kids: Vec<Json> = d.fields.iter().map(|x| sym(&x.name.name, 8, x.name.span, x.name.span, vec![])).collect();
                        kids.extend(d.methods.iter().map(|x| func(x, 6)));
                        let hi = d.methods.iter().map(|x| x.body.span.hi).chain(d.fields.iter().map(|x| x.name.span.hi)).max().unwrap_or(d.name.span.hi);
                        out.push(sym(&d.name.name, 23, Span { lo: d.name.span.lo, hi }, d.name.span, kids));
                    }
                    ast::Item::Enum(d) if in_file(d.name.span) => {
                        let mut kids: Vec<Json> = d.variants.iter().map(|x| sym(&x.name.name, 22, x.name.span, x.name.span, vec![])).collect();
                        kids.extend(d.methods.iter().map(|x| func(x, 6)));
                        let hi = d.methods.iter().map(|x| x.body.span.hi).chain(d.variants.iter().map(|x| x.name.span.hi)).max().unwrap_or(d.name.span.hi);
                        out.push(sym(&d.name.name, 10, Span { lo: d.name.span.lo, hi }, d.name.span, kids));
                    }
                    ast::Item::Const(d) if in_file(d.name.span) => out.push(sym(&d.name.name, 14, d.name.span, d.name.span, vec![])),
                    ast::Item::Interface(d) if in_file(d.name.span) => {
                        let kids: Vec<Json> = d.methods.iter().map(|x| sym(&x.name.name, 6, x.name.span, x.name.span, vec![])).collect();
                        out.push(sym(&d.name.name, 11, d.name.span, d.name.span, kids));
                    }
                    ast::Item::Test(t) if in_file(t.span) => out.push(sym(&format!("test \"{}\"", t.name), 12, Span { lo: t.span.lo, hi: t.body.span.hi.max(t.span.hi) }, t.span, vec![])),
                    _ => {}
                }
            }
        }
        out.into()
    }

    fn workspace_symbols(&mut self, params: &Json) -> Json {
        let query = params.get("query").str().unwrap_or("").to_lowercase();
        let mut out = vec![];
        let entries: Vec<PathBuf> = self.entry_of.values().cloned().collect::<HashSet<_>>().into_iter().collect();
        for e in entries {
            let Some(a) = self.analysis_of_entry(&e) else { continue };
            for u in &a.index.uses {
                if u.span != u.decl || matches!(u.kind, Kind::Variable | Kind::Parameter | Kind::TypeParameter) || a.src.path_of(u.span.lo).starts_with("<std>/") {
                    continue;
                }
                let name = &a.src.text[u.span.lo as usize..u.span.hi as usize];
                if !query.is_empty() && !name.to_lowercase().contains(&query) {
                    continue;
                }
                if let Some(loc) = a.location(u.span) {
                    out.push(obj([("name", name.into()), ("kind", symbol_kind(u.kind).into()), ("location", loc)]));
                }
            }
        }
        out.into()
    }

    fn inlay_hints(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let mut out = vec![];
        for (at, label) in &a.index.inlays {
            if a.src.file_index(*at) != f {
                continue;
            }
            let (_, line, col) = a.position(*at);
            out.push(obj([("position", obj([("line", line.into()), ("character", col.into())])), ("label", label.as_str().into()), ("kind", 1i64.into()), ("paddingLeft", false.into())]));
        }
        out.into()
    }

    fn folding(&mut self, params: &Json) -> Json {
        let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) else { return Json::Null };
        let Some((a, f)) = self.analysis(&path) else { return Json::Null };
        let file = &a.src.files[f];
        let Ok(toks) = crate::lexer::lex_range(&a.src.text, file.base, file.base + file.len, false) else { return Json::Arr(vec![]) };
        let mut stack = vec![];
        let mut out = vec![];
        for t in &toks {
            match t.tok {
                crate::lexer::Tok::LBrace | crate::lexer::Tok::LBracket => stack.push(t.span.lo),
                crate::lexer::Tok::RBrace | crate::lexer::Tok::RBracket => {
                    if let Some(open) = stack.pop() {
                        let (_, l1, _) = a.position(open);
                        let (_, l2, _) = a.position(t.span.lo);
                        if l2 > l1 + 1 {
                            out.push(obj([("startLine", l1.into()), ("endLine", (l2 - 1).into())]));
                        }
                    }
                }
                // A multi-line string folds up to its closing quotes.
                crate::lexer::Tok::Str(_) => {
                    let (_, l1, _) = a.position(t.span.lo);
                    let (_, l2, _) = a.position(t.span.hi);
                    if l2 > l1 + 1 {
                        out.push(obj([("startLine", l1.into()), ("endLine", (l2 - 1).into())]));
                    }
                }
                _ => {}
            }
        }
        out.into()
    }

    fn handle(&mut self, msg: &Json) -> bool {
        let method = msg.get("method").str().unwrap_or("");
        let id = msg.get("id").clone();
        let params = msg.get("params").clone();
        match method {
            "initialize" => {
                let legend = obj([("tokenTypes", TOKEN_TYPES.iter().map(|t| Json::from(*t)).collect::<Vec<_>>().into()), ("tokenModifiers", vec![Json::from("declaration"), Json::from("readonly")].into())]);
                let caps = obj([
                    ("positionEncoding", "utf-16".into()),
                    ("textDocumentSync", obj([("openClose", true.into()), ("change", 1i64.into()), ("save", true.into())])),
                    ("hoverProvider", true.into()),
                    ("definitionProvider", true.into()),
                    ("referencesProvider", true.into()),
                    ("renameProvider", obj([("prepareProvider", true.into())])),
                    ("documentFormattingProvider", true.into()),
                    ("documentRangeFormattingProvider", true.into()),
                    ("typeDefinitionProvider", true.into()),
                    ("implementationProvider", true.into()),
                    ("documentHighlightProvider", true.into()),
                    ("callHierarchyProvider", true.into()),
                    ("selectionRangeProvider", true.into()),
                    ("codeLensProvider", obj([("resolveProvider", false.into())])),
                    ("codeActionProvider", obj([("codeActionKinds", vec![Json::from("quickfix"), Json::from("source.fixAll")].into())])),
                    ("completionProvider", obj([("triggerCharacters", vec![Json::from("."), Json::from("\""), Json::from("/")].into())])),
                    ("signatureHelpProvider", obj([("triggerCharacters", vec![Json::from("("), Json::from(",")].into())])),
                    ("documentSymbolProvider", true.into()),
                    ("workspaceSymbolProvider", true.into()),
                    ("inlayHintProvider", true.into()),
                    ("foldingRangeProvider", true.into()),
                    ("semanticTokensProvider", obj([("legend", legend), ("full", obj([("delta", true.into())])), ("range", true.into())])),
                ]);
                self.reply(&id, obj([("capabilities", caps), ("serverInfo", obj([("name", "uni".into()), ("version", env!("CARGO_PKG_VERSION").into())]))]));
            }
            "initialized" | "$/setTrace" | "$/cancelRequest" | "workspace/didChangeConfiguration" => {}
            "shutdown" => self.reply(&id, Json::Null),
            "exit" => return false,
            "textDocument/didOpen" | "textDocument/didChange" => {
                let doc = params.get("textDocument");
                let Some(path) = doc.get("uri").str().and_then(uri_to_path) else { return true };
                let text = if method == "textDocument/didOpen" { doc.get("text").str() } else { params.get("contentChanges").items().last().and_then(|c| c.get("text").str()) };
                if let Some(t) = text {
                    self.docs.insert(path, t.to_string());
                    self.generation += 1;
                }
            }
            "textDocument/didSave" | "workspace/didChangeWatchedFiles" => self.generation += 1,
            "textDocument/didClose" => {
                if let Some(path) = params.get("textDocument").get("uri").str().and_then(uri_to_path) {
                    self.tokens.remove(&path);
                    self.docs.remove(&path);
                    self.generation += 1;
                }
            }
            "textDocument/hover" => {
                let r = self.hover(&params);
                self.reply(&id, r)
            }
            "textDocument/definition" => {
                let r = self.definition(&params);
                self.reply(&id, r)
            }
            "textDocument/references" => {
                let r = self.references(&params);
                self.reply(&id, r)
            }
            "textDocument/prepareRename" => {
                let r = self.prepare_rename(&params);
                self.reply(&id, r)
            }
            "textDocument/rename" => self.rename(&id, &params),
            "textDocument/formatting" => {
                let r = self.formatting(&params);
                self.reply(&id, r)
            }
            "textDocument/codeAction" => {
                let r = self.code_actions(&params);
                self.reply(&id, r)
            }
            "textDocument/completion" => {
                let r = self.completion(&params);
                self.reply(&id, r)
            }
            "textDocument/signatureHelp" => {
                let r = self.signature_help(&params);
                self.reply(&id, r)
            }
            "textDocument/documentSymbol" => {
                let r = self.document_symbols(&params);
                self.reply(&id, r)
            }
            "workspace/symbol" => {
                let r = self.workspace_symbols(&params);
                self.reply(&id, r)
            }
            "textDocument/inlayHint" => {
                let r = self.inlay_hints(&params);
                self.reply(&id, r)
            }
            "textDocument/foldingRange" => {
                let r = self.folding(&params);
                self.reply(&id, r)
            }
            "textDocument/semanticTokens/full" | "textDocument/semanticTokens/full/delta" | "textDocument/semanticTokens/range" => {
                let r = self.semantic_tokens(&params, method);
                self.reply(&id, r)
            }
            "textDocument/typeDefinition" => {
                let r = self.type_definition(&params);
                self.reply(&id, r)
            }
            "textDocument/implementation" => {
                let r = self.implementation(&params);
                self.reply(&id, r)
            }
            "textDocument/documentHighlight" => {
                let r = self.document_highlight(&params);
                self.reply(&id, r)
            }
            "textDocument/prepareCallHierarchy" => {
                let r = self.prepare_call_hierarchy(&params);
                self.reply(&id, r)
            }
            "callHierarchy/incomingCalls" => {
                let r = self.incoming_calls(&params);
                self.reply(&id, r)
            }
            "callHierarchy/outgoingCalls" => {
                let r = self.outgoing_calls(&params);
                self.reply(&id, r)
            }
            "textDocument/selectionRange" => {
                let r = self.selection_ranges(&params);
                self.reply(&id, r)
            }
            "textDocument/codeLens" => {
                let r = self.code_lenses(&params);
                self.reply(&id, r)
            }
            "textDocument/rangeFormatting" => {
                let r = self.range_formatting(&params);
                self.reply(&id, r)
            }
            _ if !id.is_null() && !method.is_empty() => self.fail(&id, -32601, &format!("`{}` is not supported", method)),
            _ => {}
        }
        true
    }
}

fn read_message(input: &mut impl BufRead) -> Option<Json> {
    let mut length = 0usize;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().ok()?;
        }
    }
    let mut body = vec![0u8; length];
    input.read_exact(&mut body).ok()?;
    Some(json::parse(std::str::from_utf8(&body).ok()?).unwrap_or(Json::Null))
}

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h" || a == "help") {
        print!("{}", HELP);
        return 0;
    }
    // Messages are read on their own thread, so that a burst of edits can be taken in
    // before anything is checked: only the newest text matters. A request the editor cancels
    // is noted at once, so that it is not worked on when its turn comes.
    let (tx, rx) = std::sync::mpsc::channel::<Json>();
    let cancelled: std::sync::Arc<std::sync::Mutex<HashSet<String>>> = Default::default();
    let noted = cancelled.clone();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut input = std::io::BufReader::new(stdin.lock());
        while let Some(m) = read_message(&mut input) {
            if m.get("method").str() == Some("$/cancelRequest") {
                if let Ok(mut c) = noted.lock() {
                    // Requests already answered are cancelled too; their ids are forgotten
                    // now and then.
                    if c.len() > 10_000 {
                        c.clear();
                    }
                    c.insert(m.get("params").get("id").text());
                }
            }
            if tx.send(m).is_err() {
                break;
            }
        }
    });
    // Panics are caught where the checker runs; their text would otherwise fill the log.
    std::panic::set_hook(Box::new(|info| eprintln!("uni lsp: internal error: {}", info)));
    let std_dir = std::env::temp_dir().join(format!("uni-std-{}", env!("CARGO_PKG_VERSION")));
    let (dropper, dropped) = std::sync::mpsc::channel::<Analysis>();
    std::thread::spawn(move || while dropped.recv().is_ok() {});
    let mut server = Server { out: std::io::stdout(), docs: HashMap::new(), generation: 0, cache: HashMap::new(), entry_of: HashMap::new(), published: HashMap::new(), std_dir, dropper, tokens: HashMap::new(), token_results: 0 };
    let mut pending: Vec<PathBuf> = vec![];
    loop {
        let msg = if pending.is_empty() {
            match rx.recv() {
                Ok(m) => m,
                Err(_) => return 0,
            }
        } else {
            // Errors wait until typing pauses for a moment: checking a large program between
            // two keystrokes would only delay the check of the second.
            match rx.recv_timeout(DEBOUNCE) {
                Ok(m) => m,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    for p in std::mem::take(&mut pending) {
                        server.publish_safely(&p);
                    }
                    continue;
                }
                Err(_) => return 0,
            }
        };
        let method = msg.get("method").str().unwrap_or("").to_string();
        let id = msg.get("id").clone();
        if !id.is_null() && cancelled.lock().map(|mut c| c.remove(&id.text())).unwrap_or(false) {
            server.fail(&id, -32800, "cancelled");
            continue;
        }
        // A request is answered from the newest text, whose errors go out first.
        if !id.is_null() && !pending.is_empty() {
            for p in std::mem::take(&mut pending) {
                server.publish_safely(&p);
            }
        }
        if matches!(method.as_str(), "textDocument/didOpen" | "textDocument/didChange" | "textDocument/didSave") {
            if let Some(p) = msg.get("params").get("textDocument").get("uri").str().and_then(uri_to_path) {
                if !pending.contains(&p) {
                    pending.push(p);
                }
            }
        }
        // A mistake in answering one message must not stop the server: the editor would lose
        // every feature until it is restarted.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| server.handle(&msg))) {
            Ok(true) => {}
            Ok(false) => return 0,
            Err(_) => {
                if !id.is_null() {
                    server.fail(&id, -32603, &format!("uni lsp failed to answer `{}`", method));
                }
            }
        }
    }
}

/// How long typing must pause before the errors of a change are worked out, when no request
/// asks for them sooner.
const DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(50);
