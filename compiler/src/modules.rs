//! Finds and parses every file of a program (SPEC.md section 12).
//!
//! `import a.b` names the file `a/b.uni` under the root of the package the importing file
//! belongs to: for the program, the nearest folder above the entry file that holds a
//! `uni.toml`, or else the entry file's own folder. `import pkg json.parser` names
//! `parser.uni` in the dependency called `json` (`import pkg json` names its `json.uni`).
//! Every file is added to one `Source`, so spans from any file are plain offsets.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast;
use crate::diag::Diagnostic;
use crate::pkg::{Packages, Settings};
use crate::source::Source;

/// Modules of the standard library, which no file can replace.
pub const STD_MODULES: &[&str] = &["math", "os", "time", "io", "fs", "sys", "dev", "bench"];

/// Modules of the standard library written in Uni, built into the compiler. Like the others,
/// no file can replace them. They reach the operating system through the internal `sys` module.
pub const STD_SOURCES: &[(&str, &str)] = &[
    ("random", include_str!("../std/random.uni")),
    ("encoding", include_str!("../std/encoding.uni")),
    ("crypto", include_str!("../std/crypto.uni")),
    ("date", include_str!("../std/date.uni")),
    ("json", include_str!("../std/json.uni")),
    ("bson", include_str!("../std/bson.uni")),
    ("mongodb", include_str!("../std/mongodb.uni")),
    ("net", include_str!("../std/net.uni")),
    ("http", include_str!("../std/http.uni")),
    ("sqlite", include_str!("../std/sqlite.uni")),
    ("mysql", include_str!("../std/mysql.uni")),
    ("sql", include_str!("../std/sql.uni")),
    ("postgres", include_str!("../std/postgres.uni")),
    ("process", include_str!("../std/process.uni")),
    ("compress", include_str!("../std/compress.uni")),
    ("regex", include_str!("../std/regex.uni")),
    ("args", include_str!("../std/args.uni")),
    ("log", include_str!("../std/log.uni")),
    ("template", include_str!("../std/template.uni")),
    ("redis", include_str!("../std/redis.uni")),
    ("file", include_str!("../std/file.uni")),
    ("path", include_str!("../std/path.uni")),
    ("url", include_str!("../std/url.uni")),
    ("signal", include_str!("../std/signal.uni")),
    ("csv", include_str!("../std/csv.uni")),
    ("toml", include_str!("../std/toml.uni")),
    ("uuid", include_str!("../std/uuid.uni")),
    ("sync", include_str!("../std/sync.uni")),
    ("hash", include_str!("../std/hash.uni")),
    ("watch", include_str!("../std/watch.uni")),
    ("ignore", include_str!("../std/ignore.uni")),
    ("fuzzy", include_str!("../std/fuzzy.uni")),
    ("ui", include_str!("../std/ui.uni")),
    ("ui.testing", include_str!("../std/ui/testing.uni")),
    ("layout", include_str!("../std/layout.uni")),
    ("font", include_str!("../std/font.uni")),
];

/// Modules of the standard library whose whole API is experimental (docs/stability.md):
/// importing one warns (W0003) unless the package turns on `[features] experimental` or the
/// import is written `@experimental import NAME`.
pub const EXPERIMENTAL_MODULES: &[&str] = &["bench", "dev", "mongodb", "template", "signal", "sync", "watch", "ignore", "fuzzy", "ui", "ui.testing", "layout", "font"];

pub fn std_source(name: &str) -> Option<&'static str> {
    STD_SOURCES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// The C prefix of the standard library's modules written in Uni, which alone may use `sys`.
pub const STD_PREFIX: &str = "std_";

pub struct Module {
    /// The dotted path the module is imported by, for messages; empty for the entry file.
    pub name: String,
    pub ast: ast::Program,
    /// The root of the package this file belongs to, where its own imports start.
    pub root: PathBuf,
    /// Keeps the module's C names apart from every other module's.
    pub c_prefix: String,
    /// The module each `import` of this file loads, by the start of the import.
    pub links: HashMap<u32, usize>,
    /// The edition and features of the package the file belongs to.
    pub settings: Settings,
    /// Where the methods the compiler writes for this module's component types start
    /// (`components.rs`), each in a file of its own added to the `Source`.
    pub generated: Vec<u32>,
}

/// The folder imports start in: the nearest one above the entry file with a `uni.toml`, else
/// `fallback` (the folder named on the command line, for `uni check folder`), else the entry
/// file's own folder.
pub fn project_root(entry: &Path, fallback: Option<&Path>) -> PathBuf {
    let dir = entry.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let dir = if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir };
    let mut cur = dir.canonicalize().unwrap_or(dir.clone());
    loop {
        if cur.join("uni.toml").is_file() {
            return cur;
        }
        if !cur.pop() {
            return fallback.map(|f| f.to_path_buf()).unwrap_or(dir);
        }
    }
}

/// Shows a path relative to the current directory when it is inside it.
fn display_path(p: &Path) -> String {
    if let Ok(cwd) = std::env::current_dir() {
        if let Ok(rel) = p.strip_prefix(&cwd) {
            return rel.display().to_string();
        }
    }
    let s = p.display().to_string();
    s.strip_prefix("./").map(|r| r.to_string()).unwrap_or(s)
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or(p.to_path_buf())
}

/// Whether a file's text declares a public item with this name.
fn declares(text: &str, name: &str) -> bool {
    text.lines().any(|l| {
        let Some(rest) = l.strip_prefix("pub ").or_else(|| l.strip_prefix("export ")) else { return false };
        // `struct Name`, `fn name(`, `async fn name(`, `const NAME`.
        rest.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).take(3).any(|w| w == name)
    })
}

fn empty(name: String, root: PathBuf, c_prefix: String) -> Module {
    Module { name, ast: ast::Program { items: vec![], public: vec![], doc: None }, root, c_prefix, links: HashMap::new(), settings: Settings::loose(), generated: vec![] }
}

/// The standard library is checked in the newest edition and may use its own experimental
/// parts.
fn std_settings() -> Settings {
    Settings { edition: crate::edition::NEWEST, experimental: true }
}

thread_local! {
    /// Files an editor has open, by canonical path: their unsaved text stands in for the
    /// file on disk.
    pub static OVERLAY: std::cell::RefCell<HashMap<PathBuf, String>> = std::cell::RefCell::new(HashMap::new());
    /// For the language server: files the last load parsed, by path, which the next load
    /// takes instead of parsing them again when their text and offset are the same.
    pub static REUSE: std::cell::RefCell<HashMap<String, Parsed>> = std::cell::RefCell::new(HashMap::new());
    /// The room kept for each file open in an editor: its text and the spaces after it. While
    /// a changed file fits, the files after it keep their offsets and can be reused.
    static ROOM: std::cell::RefCell<HashMap<String, usize>> = std::cell::RefCell::new(HashMap::new());
}

/// A file as parsed before, with where it was and what it said.
pub struct Parsed {
    pub base: usize,
    pub text: String,
    pub ast: ast::Program,
}

/// Parses the file just added at `lo..hi`, or takes the tree parsed before for the same text
/// at the same offset. A file with syntax errors is never kept for reuse.
fn parse_file(src: &mut Source, path: &str, lo: usize, hi: usize) -> (ast::Program, Vec<Diagnostic>) {
    let kept = REUSE.with(|r| r.borrow_mut().remove(path));
    let result = match kept {
        Some(p) if p.base == lo && p.text == src.text[lo..hi] => (p.ast, vec![]),
        _ => crate::parser::parse_recovering(&src.text, lo, hi),
    };
    // A file open in an editor gets room to grow.
    if OVERLAY.with(|o| !o.borrow().is_empty() && o.borrow().contains_key(&canon(Path::new(path)))) {
        let len = hi - lo;
        let room = ROOM.with(|r| {
            let mut r = r.borrow_mut();
            let have = r.get(path).copied().unwrap_or(0);
            let want = if have >= len { have } else { len + 4096 + len / 4 };
            r.insert(path.to_string(), want);
            want
        });
        src.leave_room(room - len);
    }
    result
}

/// A source file's text: an editor's unsaved copy if there is one, else the file on disk.
pub fn read_source(file: &Path) -> std::io::Result<String> {
    if let Some(text) = OVERLAY.with(|o| o.borrow().get(&canon(file)).cloned()) {
        return Ok(text);
    }
    std::fs::read_to_string(file)
}

/// Every module the entry file needs, the entry first. Errors are missing files, unknown
/// dependencies and syntax errors; the modules that could be read are returned either way.
pub fn load(entry: &str, text: String, fallback_root: Option<&Path>, packages: &Packages) -> (Source, Vec<Module>, Vec<Diagnostic>) {
    load_with(entry, text, fallback_root, packages, true)
}

/// Like `load`, for an entry whose text is not the file at its path: a doc test, shown with
/// the path of the file its code is in. With `is_file` false that file can still be imported.
pub fn load_with(entry: &str, text: String, fallback_root: Option<&Path>, packages: &Packages, is_file: bool) -> (Source, Vec<Module>, Vec<Diagnostic>) {
    let mut src = Source::new(entry.to_string(), text);
    let mut diags = vec![];
    let root = project_root(Path::new(entry), fallback_root);
    let project = canon(&root);
    let mut mods: Vec<Module> = vec![];
    let end = src.text.len();
    let (p, errors) = parse_file(&mut src, entry, 0, end);
    diags.extend(errors);
    let settings = packages.settings_of(&root);
    mods.push(Module { name: String::new(), ast: p, root: root.clone(), c_prefix: String::new(), links: HashMap::new(), settings, generated: vec![] });
    let mut by_file: HashMap<PathBuf, usize> = HashMap::new();
    if is_file {
        by_file.insert(canon(Path::new(entry)), 0);
    }
    let mut i = 0;
    while i < mods.len() {
        let mut wanted = vec![];
        for item in &mods[i].ast.items {
            if let ast::Item::Import(imp) = item {
                if imp.c_header.is_some() || imp.path.is_empty() {
                    continue;
                }
                let name: Vec<String> = imp.path.iter().map(|p| p.name.clone()).collect();
                if !imp.package && name.len() == 1 && STD_MODULES.contains(&name[0].as_str()) {
                    continue;
                }
                // The last part, when it could be a name meant to come out of a file.
                let last = if imp.names.is_none() && imp.alias.is_none() { imp.path.last().map(|p| p.span) } else { None };
                wanted.push((name, imp.package, imp.span, last));
            }
        }
        let here = mods[i].root.clone();
        let in_project = canon(&here) == project;
        for (name, package, span, last) in wanted {
            let dotted = name.join(".");
            if !package {
                if let Some(text) = std_source(&dotted) {
                    let key = PathBuf::from(format!("<std>/{}.uni", dotted));
                    if let Some(&m) = by_file.get(&key) {
                        mods[i].links.insert(span.lo, m);
                        continue;
                    }
                    let idx = mods.len();
                    mods[i].links.insert(span.lo, idx);
                    by_file.insert(key.clone(), idx);
                    let path = key.display().to_string();
                    let (lo, hi) = src.add_file(path.clone(), text);
                    let c_prefix = format!("{}{}__", STD_PREFIX, dotted.replace('.', "_"));
                    let (p, errors) = parse_file(&mut src, &path, lo, hi);
                    diags.extend(errors);
                    mods.push(Module { name: dotted, ast: p, root: PathBuf::from("<std>"), c_prefix, links: HashMap::new(), settings: std_settings(), generated: vec![] });
                    continue;
                }
            }
            // The file, the root of its package, and its name for messages.
            let (file, mod_root, display) = if package {
                let dep = &name[0];
                let Some(dir) = packages.dep_dir(&here, dep) else {
                    let label = if here.join("uni.toml").is_file() {
                        format!("add it with `uni add {} GIT_URL`, or to `[dependencies]` in uni.toml", dep)
                    } else {
                        format!("dependencies are listed in a `uni.toml`; `uni add {} GIT_URL` makes one", dep)
                    };
                    diags.push(Diagnostic::new("E0507", format!("no dependency named `{}`", dep), span, label));
                    continue;
                };
                let rel: PathBuf = if name.len() == 1 { PathBuf::from(dep) } else { name[1..].iter().collect() };
                (dir.join(rel).with_extension("uni"), dir.clone(), dotted.clone())
            } else {
                let rel: PathBuf = name.iter().collect();
                let display = if in_project { dotted.clone() } else { format!("{} (in {})", dotted, display_path(&here)) };
                (here.join(rel).with_extension("uni"), here.clone(), display)
            };
            let key = canon(&file);
            if let Some(&m) = by_file.get(&key) {
                mods[i].links.insert(span.lo, m);
                continue;
            }
            let idx = mods.len();
            let c_prefix = if !package && in_project { format!("{}__", dotted.replace('.', "_")) } else { format!("pkg{}_{}__", idx, dotted.replace('.', "_")) };
            mods[i].links.insert(span.lo, idx);
            by_file.insert(key, idx);
            let text = match read_source(&file) {
                Ok(t) => t,
                Err(_) => {
                    let rel: PathBuf = name.iter().skip(if package { 1 } else { 0 }).collect();
                    let dir = mod_root.join(&rel);
                    // `import notes.store.Store` for a name inside notes/store.uni.
                    let inside = file.parent().map(|d| d.with_extension("uni")).filter(|f| name.len() >= 2 && f.is_file());
                    let item = name.last().cloned().unwrap_or_default();
                    let declared = inside.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| declares(&t, &item)).unwrap_or(false);
                    if let (Some(f), Some(last), true) = (&inside, last, declared) {
                        let parent = name[..name.len() - 1].join(".");
                        diags.push(
                            Diagnostic::new(
                                "E0501",
                                format!("cannot find module `{}`", dotted),
                                span,
                                format!("`{}` is a name inside {}, not a file; names from a file go in braces", item, display_path(f)),
                            )
                            .suggestion(format!("write `import {}.{{{}}}`", parent, item), vec![crate::diag::edit(last, format!("{{{}}}", item))]),
                        );
                        mods.push(empty(display, mod_root, c_prefix));
                        continue;
                    }
                    let label = if !rel.as_os_str().is_empty() && dir.is_dir() {
                        format!("`{}` is a folder; import a file inside it, as in `import {}.name`", display_path(&dir), dotted)
                    } else if package {
                        format!("the package has no file {}", display_path(&file))
                    } else if !mod_root.join("uni.toml").is_file() {
                        format!(
                            "expected the file {}; imports start in the entry file's folder, or in the folder above it that holds a `uni.toml`",
                            display_path(&file)
                        )
                    } else {
                        format!("expected the file {}", display_path(&file))
                    };
                    diags.push(Diagnostic::new("E0501", format!("cannot find module `{}`", dotted), span, label));
                    mods.push(empty(display, mod_root, c_prefix));
                    continue;
                }
            };
            let path = display_path(&file);
            let (lo, hi) = src.add_file(path.clone(), &text);
            let (p, errors) = parse_file(&mut src, &path, lo, hi);
            diags.extend(errors);
            let settings = packages.settings_of(&mod_root);
            mods.push(Module { name: display, ast: p, root: mod_root, c_prefix, links: HashMap::new(), settings, generated: vec![] });
        }
        i += 1;
    }
    crate::components::write_methods(&mut src, &mut mods, &mut diags);
    (src, mods, diags)
}
