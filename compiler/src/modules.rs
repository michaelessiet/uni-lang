//! Finds and parses every file of a program (SPEC.md section 12).
//!
//! `import a.b` names the file `a/b.uni` under the root of the package the importing file
//! belongs to: for the program, the nearest folder above the entry file that holds a
//! `uni.toml`, or else the entry file's own folder. `import pkg json.parser` names
//! `parser.uni` in the dependency called `json` (`import pkg json` names its `json.uni`).
//! A module can have a file for some systems: on macOS `import notify` takes
//! `notify.macos.uni`, else `notify.apple.uni`, else `notify.uni` (`targets::pick`).
//! Every file is added to one `Source`, so spans from any file are plain offsets.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast;
use crate::diag::Diagnostic;
use crate::pkg::{Packages, Settings};
use crate::source::{Source, Span};

/// Modules of the standard library, which no file can replace.
pub const STD_MODULES: &[&str] = &["math", "os", "time", "io", "fs", "sys", "dev", "bench", "testing"];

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
    ("apple", include_str!("../std/apple.uni")),
    ("accessibility", include_str!("../std/accessibility.uni")),
    ("screen", include_str!("../std/screen.uni")),
    ("input", include_str!("../std/input.uni")),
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
    ("diff", include_str!("../std/diff.uni")),
    ("protobuf", include_str!("../std/protobuf.uni")),
    ("grpc", include_str!("../std/grpc.uni")),
    ("fuzzy", include_str!("../std/fuzzy.uni")),
    ("jsonschema", include_str!("../std/jsonschema.uni")),
    ("assets", include_str!("../std/assets.uni")),
    // The module's parts, each in a file of its own; the icons are made by
    // third_party/lucide/make_icons.py.
    (
        "ui",
        concat!(
            include_str!("../std/ui.uni"),
            include_str!("../std/ui/editing.uni"),
            include_str!("../std/ui/code.uni"),
            include_str!("../std/ui/syntax.uni"),
            include_str!("../std/ui/terminal.uni"),
            include_str!("../std/ui/scrolling.uni"),
            include_str!("../std/ui/overlays.uni"),
            include_str!("../std/ui/keys.uni"),
            include_str!("../std/ui/motion.uni"),
            include_str!("../std/ui/arriving.uni"),
            include_str!("../std/ui/tasks.uni"),
            include_str!("../std/ui/dragging.uni"),
            include_str!("../std/ui/themes.uni"),
            include_str!("../std/ui/access.uni"),
            include_str!("../std/ui/spoken.uni"),
            include_str!("../std/ui/icons.uni"),
            include_str!("../std/ui/pictures.uni"),
            include_str!("../std/ui/canvas.uni"),
            include_str!("../std/ui/native.uni"),
            include_str!("../std/ui/selection.uni"),
            include_str!("../std/ui/touch.uni"),
            include_str!("../std/ui/handles.uni"),
            include_str!("../std/ui/swipe.uni"),
            include_str!("../std/ui/services.uni")
        ),
    ),
    ("ui.testing", include_str!("../std/ui/testing.uni")),
    ("ui.editor", include_str!("../std/ui/editor.uni")),
    ("ui.markdown", include_str!("../std/ui/markdown.uni")),
    ("ui.term", include_str!("../std/ui/term.uni")),
    ("ui.gpu", concat!(include_str!("../std/ui/gpu.uni"), include_str!("../std/ui/metal.uni"))),
    ("layout", include_str!("../std/layout.uni")),
    ("font", include_str!("../std/font.uni")),
    ("text", include_str!("../std/text.uni")),
    // The JPEG, GIF, ICO and WebP decoders are files of their own.
    ("image", concat!(include_str!("../std/image.uni"), include_str!("../std/image/jpeg.uni"), include_str!("../std/image/gif.uni"), include_str!("../std/image/ico.uni"), include_str!("../std/image/webp.uni"))),
    ("vector", include_str!("../std/vector.uni")),
    ("treesitter", include_str!("../std/treesitter.uni")),
    // The tables are generated by std/unicode/gen/gen_tables.py, in a file of their own.
    ("unicode", concat!(include_str!("../std/unicode.uni"), include_str!("../std/unicode/tables.uni"))),
];

/// Modules of the standard library whose whole API is experimental (docs/stability.md):
/// importing one warns (W0003) unless the package turns on `[features] experimental` or the
/// import is written `@experimental import NAME`.
pub const EXPERIMENTAL_MODULES: &[&str] = &["bench", "testing", "dev", "mongodb", "template", "signal", "sync", "watch", "ignore", "diff", "protobuf", "grpc", "fuzzy", "jsonschema", "assets", "ui", "ui.testing", "ui.gpu", "ui.editor", "ui.markdown", "ui.term", "layout", "unicode", "font", "text", "image", "vector", "apple", "accessibility", "input", "screen", "treesitter"];

/// Parts of standard library modules for some systems, named for them as a program's files are
/// (SPEC.md section 12.2): of `host.macos.uni` and `host.uni`, a module built for macOS takes
/// the first and one for any other system the second (`targets::pick`). Each part is added to
/// the end of its module's text.
pub const STD_SYSTEM_PARTS: &[(&str, &[(&str, &str)])] = &[(
    "ui",
    &[
        ("ui/host.macos.uni", include_str!("../std/ui/host.macos.uni")),
        ("ui/host.ios.uni", include_str!("../std/ui/host.ios.uni")),
        ("ui/host.android.uni", include_str!("../std/ui/host.android.uni")),
        ("ui/host.uni", include_str!("../std/ui/host.uni")),
        ("ui/system_fonts.apple.uni", include_str!("../std/ui/system_fonts.apple.uni")),
        ("ui/system_fonts.android.uni", include_str!("../std/ui/system_fonts.android.uni")),
        ("ui/system_fonts.uni", include_str!("../std/ui/system_fonts.uni")),
    ],
)];

/// A standard library module's text for the system checked and built for: its own, and the
/// parts of `STD_SYSTEM_PARTS` for that system.
pub fn std_source(name: &str) -> Option<std::borrow::Cow<'static, str>> {
    let text = STD_SOURCES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)?;
    let Some((_, parts)) = STD_SYSTEM_PARTS.iter().find(|(n, _)| *n == name) else {
        return Some(std::borrow::Cow::Borrowed(text));
    };
    let has = |p: &Path| parts.iter().any(|(f, _)| Path::new(f) == p);
    let mut out = text.to_string();
    let mut taken: Vec<PathBuf> = vec![];
    for (file, _) in parts.iter() {
        // Each part's plain name, once: `ui/host.uni` for `ui/host.macos.uni`.
        let path = Path::new(file);
        let plain = match crate::targets::systems_of_file(path) {
            Some((word, _)) => PathBuf::from(file.replace(&format!(".{}.uni", word), ".uni")),
            None => path.to_path_buf(),
        };
        if taken.contains(&plain) {
            continue;
        }
        taken.push(plain.clone());
        if let crate::targets::Pick::File(f) = crate::targets::pick(&plain, has) {
            if let Some((_, part)) = parts.iter().find(|(n, _)| Path::new(n) == f) {
                out.push_str(part);
            }
        }
    }
    Some(std::borrow::Cow::Owned(out))
}

/// Every standard library module written in Uni, with its text for the system checked and
/// built for.
pub fn std_sources() -> Vec<(&'static str, std::borrow::Cow<'static, str>)> {
    STD_SOURCES.iter().filter_map(|(n, _)| std_source(n).map(|t| (*n, t))).collect()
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

/// Whether a source file is there, on disk or open in an editor.
fn exists(p: &Path) -> bool {
    p.is_file() || OVERLAY.with(|o| o.borrow().contains_key(&canon(p)))
}

/// `notify` for notify.uni.
fn stem_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// `a`, `a and b`, `a, b and c`.
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {}", rest.join(", "), last),
    }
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
    /// For `uni dev`: room is left after each of the program's own files, so that a changed
    /// one can take the place of the old one and the rest keep their offsets (`reload.rs`).
    pub static DEV_ROOM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Under `uni dev`, each of the program's files with its room, as `ROOM` is for an editor.
    static DEV_ROOMS: std::cell::RefCell<HashMap<String, usize>> = std::cell::RefCell::new(HashMap::new());
}

/// The spaces `uni dev` leaves after each function's body (`DEV_ROOM`): a change that makes a
/// body longer by less than this leaves everything after it where it was.
pub const FN_ROOM: usize = 160;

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
    let mut result = match kept {
        Some(p) if p.base == lo && p.text == src.text[lo..hi] => (p.ast, vec![]),
        _ => crate::parser::parse_recovering(&src.text, lo, hi),
    };
    // Declarations for other systems go before the file's imports are followed.
    crate::targets::filter(&mut result.0, &mut result.1);
    // A file of the program under `uni dev` gets room to grow, after each function's body
    // and after the file.
    if DEV_ROOM.with(|d| d.get()) && !path.starts_with('<') {
        let len = hi - lo;
        let mut ends = vec![];
        if result.1.is_empty() {
            let mut add = |f: &ast::FnDecl| {
                let end = f.body.span.hi as usize;
                if !f.is_extern && f.body.span.lo < f.body.span.hi && src.text.as_bytes().get(end.wrapping_sub(1)) == Some(&b'}') {
                    ends.push(end);
                }
            };
            for item in &result.0.items {
                match item {
                    ast::Item::Fn(f) => add(f),
                    ast::Item::Struct(s) => s.methods.iter().for_each(&mut add),
                    ast::Item::Enum(e) => e.methods.iter().for_each(&mut add),
                    ast::Item::Interface(i) => i.methods.iter().for_each(&mut add),
                    _ => {}
                }
            }
            ends.sort_unstable();
            ends.dedup();
        }
        if !ends.is_empty() {
            let hi = src.pad_last_file(&ends, FN_ROOM);
            result = crate::parser::parse_recovering(&src.text, lo, hi);
            crate::targets::filter(&mut result.0, &mut result.1);
        }
        // The same room as the last time, while the file fits: the files after it keep their
        // offsets, and the trees of those that did not change are taken again (`REUSE`).
        let have = src.text.len() - lo;
        let room = DEV_ROOMS.with(|r| {
            let mut r = r.borrow_mut();
            let want = match r.get(path) {
                Some(&w) if w > have => w,
                _ => have + 4096 + len / 4,
            };
            r.insert(path.to_string(), want);
            want
        });
        src.leave_room(room - have);
        return result;
    }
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
    crate::targets::start();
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
                    let (lo, hi) = src.add_file(path.clone(), &text);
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
            // The module's file for this build's system: `notify.macos.uni`, `notify.apple.uni`
            // or `notify.uni`.
            let (file, unpicked) = match crate::targets::pick(&file, exists) {
                crate::targets::Pick::File(f) => (f, None),
                crate::targets::Pick::NoneFor(others) => {
                    let names: Vec<String> = others.iter().map(|f| display_path(f)).collect();
                    let label = format!(
                        "it has {} only; add {} for {}, or {} for every system without a file of its own",
                        list(&names),
                        display_path(&file.with_file_name(format!("{}.{}.uni", stem_of(&file), crate::targets::current()))),
                        crate::targets::current(),
                        display_path(&file)
                    );
                    (file, Some(Diagnostic::new("E0509", format!("`{}` has no file for {}", dotted, crate::targets::current()), span, label)))
                }
                crate::targets::Pick::Both(a, b) => {
                    let label = format!(
                        "{} and {} are both for {}; add {} to say which",
                        display_path(&a),
                        display_path(&b),
                        crate::targets::current(),
                        display_path(&file.with_file_name(format!("{}.{}.uni", stem_of(&file), crate::targets::current())))
                    );
                    (file, Some(Diagnostic::new("E0509", format!("two files of `{}` are for {}", dotted, crate::targets::current()), span, label)))
                }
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
            if let Some(d) = unpicked {
                diags.push(d);
                mods.push(empty(display, mod_root, c_prefix));
                continue;
            }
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
                    // `import notify.macos` for notify.macos.uni, which `import notify` picks.
                    let word = name.last().map(|w| w.as_str()).unwrap_or("");
                    let suffixed = file.parent().map(|d| PathBuf::from(format!("{}.{}.uni", d.display(), word)));
                    let label = if let Some(f) = suffixed.filter(|f| name.len() >= 2 && crate::targets::systems_of_file(f).is_some() && exists(f)) {
                        let parent = name[..name.len() - 1].join(".");
                        format!("{} is the file of `{}` for {}; write `import {}`, which takes the file for the system built for", display_path(&f), parent, word, parent)
                    } else if !rel.as_os_str().is_empty() && dir.is_dir() {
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
                    let d = Diagnostic::new("E0501", format!("cannot find module `{}`", dotted), span, label);
                    diags.push(if package { d } else { say_module(d, &name, &src, span, &here) });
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
    crate::objc::write_classes(&mut src, &mut mods, &mut diags);
    crate::components::write_methods(&mut src, &mut mods, &mut diags);
    (src, mods, diags)
}

/// Adds to `d`, the error for `import name` that names no file, the module that was meant:
/// one of the standard library written `std.fs`, or one with nearly this name.
fn say_module(mut d: Diagnostic, name: &[String], src: &Source, at: Span, here: &Path) -> Diagnostic {
    let known = |n: &str| STD_MODULES.contains(&n) || STD_SOURCES.iter().any(|(m, _)| *m == n);
    let text = src.slice(at).to_string();
    let place = |part: &str| text.find(part).map(|i| Span { lo: at.lo + i as u32, hi: at.lo + (i + part.len()) as u32 });
    if name[0] == "std" && name.len() > 1 && known(&name[1..].join(".")) {
        let ours = name[1..].join(".");
        d.label = format!("the standard library's modules are imported by their own names: `import {}`", ours);
        return match place("std.") {
            Some(p) => d.suggestion(format!("change `std.{}` to `{}`", ours, ours), vec![crate::diag::edit(p, "")]),
            None => d,
        };
    }
    let dotted = name.join(".");
    let chars = dotted.chars().count();
    if chars < 3 {
        return d;
    }
    let near = |n: &str| crate::diag::edit_distance(&dotted, n) <= if chars < 6 { 1 } else { 2 };
    let mut found: Vec<String> = STD_MODULES.iter().chain(STD_SOURCES.iter().map(|(m, _)| m)).filter(|m| **m != "sys" && near(m)).map(|m| m.to_string()).collect();
    if name.len() == 1 {
        for e in std::fs::read_dir(if here.as_os_str().is_empty() { Path::new(".") } else { here }).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = file.strip_suffix(".uni").filter(|s| near(s)) {
                found.push(stem.to_string());
            }
        }
    }
    found.sort_by_key(|n| (crate::diag::edit_distance(&dotted, n), n.clone()));
    found.dedup();
    if let (Some(n), Some(p)) = (found.first(), place(&dotted)) {
        d = d.suggestion(format!("change `{}` to `{}`", dotted, n), vec![crate::diag::edit(p, n.clone())]);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    /// docs/stability.md names every experimental module of the standard library, and no other.
    #[test]
    fn experimental_modules_are_listed() {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/stability.md")).unwrap();
        let after = text.split("- **Whole modules**, warned about at the import: ").nth(1).expect("the list of modules");
        // The list is one sentence. The next is about modules that are stable now.
        let list = after.split("`.\n").next().unwrap();
        let mut listed: Vec<&str> = list.split('`').skip(1).step_by(2).collect();
        let mut modules = EXPERIMENTAL_MODULES.to_vec();
        listed.sort();
        modules.sort();
        assert_eq!(listed, modules, "docs/stability.md (left) and EXPERIMENTAL_MODULES (right)");
    }
}
