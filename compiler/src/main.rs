//! `uni`: the Uni compiler. Uni source goes in, C comes out, and the system C compiler builds it.

mod apk;
mod app;
mod assets;
mod ast;
mod builtin_doc;
mod c_catalog;
mod cache;
mod check;
mod cimport;
mod components;
mod codegen;
mod dev;
mod devices;
mod diag;
mod edition;
mod doc;
mod exhaust;
mod explain;
mod fmt;
mod index;
mod ir;
mod json;
mod lexer;
mod lsp;
mod modules;
mod objects;
mod mono;
mod metallib;
mod objc;
mod native;
mod moves;
mod parser;
mod pkg;
mod png;
mod provision;
mod sha256;
mod targets;
mod source;
mod testrun;
mod timings;
mod toml;
mod toolchain;
mod typeargs;
mod types;
mod ui;
mod units;
mod watch;
mod reload;

use std::path::{Path, PathBuf};
use std::process::{exit, Command};

use source::Source;

/// The help text for a stream, in color when it is a terminal.
fn usage(s: ui::Stream) -> String {
    ui::help(env!("CARGO_PKG_VERSION"), s)
}

extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
}

fn main() {
    // The compiler walks a program's expressions and blocks one inside another, a call for
    // each: on the 8 MiB the system gives the first thread, a sum of 1,800 terms or 3,000
    // nested `if`s overflowed it, and the compiler died with no message. It runs on a thread
    // with room for programs far longer than are written, generated ones included. The
    // memory is taken only as it is used.
    let run = std::thread::Builder::new().name("main".to_string()).stack_size(1 << 30).spawn(run_main);
    match run {
        Ok(t) => {
            if t.join().is_err() {
                exit(101);
            }
        }
        Err(_) => run_main(),
    }
}

fn run_main() {
    // Output into a pipe that was closed (`uni explain | head`) ends the program quietly,
    // as it does for other command-line tools.
    #[cfg(unix)]
    unsafe {
        signal(13, 0);
    }
    timings::start();
    // An argument that is not UTF-8 (`uni run prog.uni $'\xff'`) is read with U+FFFD in place
    // of what is not; the program that `uni run` starts is given the bytes as they came.
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let args: Vec<String> = raw.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let _ = RAW_ARGS.set(raw);
    let Some(cmd) = args.first() else {
        eprint!("{}", usage(ui::Stream::Err));
        exit(2);
    };
    let rest = &args[1..];
    // `uni CMD --help` shows the commands. Without this, a command that takes paths read the
    // flag as nothing and went on with the current folder: `uni fmt --help` formatted it.
    if cmd != "lsp" && rest.first().is_some_and(|a| a == "--help" || a == "-h") {
        print!("{}", usage(ui::Stream::Out));
        exit(0);
    }
    // Commands that change files stop at a flag they do not know, rather than ignore it. So does
    // `uni check`: a mistyped flag in a build script would otherwise pass without a word.
    if matches!(cmd.as_str(), "fmt" | "fix" | "check" | "clean") {
        let known: &[&str] = match cmd.as_str() {
            "fmt" => &["--check"],
            "check" => &["--json", "--target", "--all-targets"],
            _ => &[],
        };
        if let Some(bad) = rest.iter().find(|a| a.starts_with('-') && !known.contains(&a.as_str())) {
            ui::error(&format!("`uni {}` has no option `{}`; `uni help` lists the commands", cmd, bad));
            exit(2);
        }
    }
    let code = match cmd.as_str() {
        "run" => cmd_run(rest),
        // As Expo's `run:ios`: `uni run:ios` is `uni run --ios`, and `uni dev:ios` the same,
        // built and opened again whenever a file changes.
        "run:ios" | "run:android" | "dev:ios" | "dev:android" => {
            let (how, platform) = cmd.split_once(':').unwrap();
            let mut args = vec![format!("--{}", platform)];
            if how == "dev" {
                args.push("--watch".into());
            }
            args.extend(rest.iter().cloned());
            cmd_run(&args)
        }
        "devices" => devices::cmd_devices(rest),
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "test" => testrun::cmd_test(rest),
        "bench" => testrun::cmd_bench(rest),
        "doc" => doc::cmd_doc(rest),
        "--version" | "version" => {
            // `uni 0.1.0 (3f2a9c1e04)`, and `, modified` when the compiler's files had changes
            // that were not committed: which build this is, since the standard library is in it.
            match env!("UNI_COMMIT") {
                "" => println!("uni {}", env!("CARGO_PKG_VERSION")),
                commit => println!("uni {} ({})", env!("CARGO_PKG_VERSION"), commit),
            }
            0
        }
        "help" | "--help" | "-h" => {
            print!("{}", usage(ui::Stream::Out));
            0
        }
        "clean" => {
            let (n, bytes) = cache::clear();
            println!("removed {} ({})", ui::plural(n, "cached build"), ui::size(bytes));
            0
        }
        "fmt" => cmd_fmt(rest),
        "new" => pkg::cmd_new(rest),
        "add" => pkg::cmd_add(rest),
        "remove" => pkg::cmd_remove(rest),
        "update" => pkg::cmd_update(rest),
        "fetch" => pkg::cmd_fetch(rest),
        "deps" => pkg::cmd_deps(rest),
        "fix" => cmd_fix(rest),
        "explain" => cmd_explain(rest),
        "lsp" => lsp::run(rest),
        "dev" => match rest.first() {
            Some(file) if !file.starts_with('-') => dev::run_dev(file, &rest[1..]),
            Some(flag) if flag == "--ios" || flag == "--android" => cmd_run(&[&["--watch".to_string()], rest].concat()),
            _ => {
                ui::error("`uni dev` needs a file or folder: uni dev FILE [ARGS...]");
                2
            }
        },
        "debugger" => cmd_debugger(),
        other => {
            ui::error(&format!("unknown command `{}`; `uni help` lists the commands", other));
            2
        }
    };
    timings::report();
    exit(code);
}

/// A value freed on a thread of its own: freeing a large program's trees takes a tenth of
/// the time of checking it, and a command that ends then has no need to wait for it.
struct Freed<T: Send + 'static>(Option<T>);

impl<T: Send + 'static> Freed<T> {
    fn new(value: T) -> Freed<T> {
        Freed(Some(value))
    }
}

impl<T: Send + 'static> std::ops::Deref for Freed<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_ref().unwrap()
    }
}

impl<T: Send + 'static> Drop for Freed<T> {
    fn drop(&mut self) {
        if let Some(v) = self.0.take() {
            if std::thread::Builder::new().spawn(move || drop(v)).is_err() {
                // Without a thread, it is freed here.
            }
        }
    }
}

/// A program's files, read and parsed.
struct Loaded {
    src: Source,
    mods: Vec<modules::Module>,
    diags: Vec<diag::Diagnostic>,
}

/// The entry file for a path: a directory means its `main.uni`.
fn entry_path(path: &str) -> String {
    let p = Path::new(path);
    if p.is_dir() {
        let s = p.join("main.uni").to_string_lossy().to_string();
        return s.strip_prefix("./").map(|r| r.to_string()).unwrap_or(s);
    }
    path.to_string()
}

fn load(path: &str) -> Loaded {
    load_in(path, None)
}

/// Loads a program; `root` is where imports start when no `uni.toml` says otherwise.
fn load_in(path: &str, root: Option<&Path>) -> Loaded {
    let path = entry_path(path);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            // Dependencies are resolved, and fetched if missing, before any file is read.
            let project = modules::project_root(Path::new(&path), root);
            let packages = match pkg::prepare(&project, false) {
                Ok(p) => p,
                Err(e) => {
                    ui::error(&format!("{}", e));
                    exit(1);
                }
            };
            let (src, mods, diags) = modules::load(&path, text, root, &packages);
            Loaded { src, mods, diags }
        }
        Err(e) => {
            ui::error(&format!("cannot read {}: {}", path, e));
            exit(2);
        }
    }
}

/// Checks a program: the monomorphized program unless there are errors, and the errors and
/// warnings found.
fn checked(l: &Loaded, test_mode: bool) -> (Option<ir::Program>, Vec<diag::Diagnostic>) {
    checked_with(l, test_mode, vec![])
}

/// `checked`, with the tests of the modules `tests_of` besides the entry file's.
fn checked_with(l: &Loaded, test_mode: bool, tests_of: Vec<usize>) -> (Option<ir::Program>, Vec<diag::Diagnostic>) {
    if !l.diags.is_empty() {
        let mut d = l.diags.clone();
        diag::normalize(&mut d);
        return (None, d);
    }
    let (p, diags) = check::Checker::new(&l.src).with_tests_of(tests_of).run_modules(&l.mods, test_mode);
    (p.map(|p| timings::time("mono", || mono::monomorphize(p))), diags)
}

/// Whether any of them is an error rather than a warning.
fn has_errors(diags: &[diag::Diagnostic]) -> bool {
    diags.iter().any(|d| !d.warning)
}

/// Parses and checks a program, printing its errors and warnings (as text or JSON). None when
/// there are errors.
fn front_end(l: &Loaded, test_mode: bool, json: bool) -> Option<ir::Program> {
    let src = &l.src;
    let (p, diags) = checked(l, test_mode);
    // The standard library's warnings are not the program's to fix.
    let diags: Vec<&diag::Diagnostic> = diags.iter().filter(|d| !d.warning || !src.path_of(d.span.lo).starts_with("<std>")).collect();
    if json {
        for d in &diags {
            println!("{}", diag::render_json(src, d));
        }
    } else {
        let paint = ui::Paint::of(ui::Stream::Err);
        let texts: Vec<(String, bool)> = diags.iter().map(|d| (diag::render(src, d, &paint), d.warning)).collect();
        print_diags(&texts);
    }
    p
}

/// Error messages and warnings on standard error, and for people a count after them.
fn print_diags(texts: &[(String, bool)]) {
    let all: Vec<&str> = texts.iter().map(|t| t.0.as_str()).collect();
    eprint!("{}", all.join("\n"));
    if !texts.is_empty() && ui::fancy(ui::Stream::Err) {
        eprintln!();
        let errors = texts.iter().filter(|t| !t.1).count();
        let warnings = texts.len() - errors;
        if errors > 0 {
            ui::failed(&ui::plural(errors, "error"));
        }
        if warnings > 0 {
            ui::warned(&ui::plural(warnings, "warning"));
        }
    }
}

/// Every `.uni` file under the given paths, with the folder its imports start in when no
/// `uni.toml` says otherwise. Folders whose names start with `.` are skipped.
fn uni_files(paths: &[String]) -> Vec<(String, Option<PathBuf>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Option<PathBuf>)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                // A folder with its own `main.uni` is a program of its own, and its imports start there.
                let inner = if p.join("main.uni").is_file() { p.as_path() } else { root };
                walk(&p, inner, out);
            } else if name.ends_with(".uni") {
                let s = p.to_string_lossy().to_string();
                let s = s.strip_prefix("./").map(|x| x.to_string()).unwrap_or(s);
                out.push((s, Some(root.to_path_buf())));
            }
        }
    }
    let paths: Vec<String> = if paths.is_empty() { vec![".".into()] } else { paths.to_vec() };
    let mut out = vec![];
    for p in &paths {
        let path = Path::new(p);
        if path.is_dir() {
            walk(path, path, &mut out);
        } else {
            out.push((p.clone(), None));
        }
    }
    out
}

/// The `.uni` files under the given paths that are for the system checked and built for: a
/// file named for other systems (`notify.windows.uni`) is left out, as its module takes it
/// only on those.
fn uni_files_for_system(paths: &[String]) -> Vec<(String, Option<PathBuf>)> {
    uni_files(paths).into_iter().filter(|(f, _)| targets::file_is_for_current(Path::new(f))).collect()
}

fn positional(args: &[String], with_value: &[&str]) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while i < args.len() {
        if with_value.contains(&args[i].as_str()) {
            i += 2;
            continue;
        }
        if !args[i].starts_with("--") {
            out.push(args[i].clone());
        }
        i += 1;
    }
    out
}

fn cmd_check(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let all = args.iter().any(|a| a == "--all-targets");
    let paths = positional(args, &["--target"]);
    // `--target SYSTEM` checks the program as it is for another system: its `@target`
    // declarations for that one. Programs are checked for systems Uni cannot build for yet.
    let target = args.iter().position(|a| a == "--target").map(|i| args.get(i + 1).cloned().unwrap_or_default());
    if let Some(t) = &target {
        if all {
            ui::error("`--target` and `--all-targets` do not go together");
            return 2;
        }
        match targets::system_of(t) {
            Some(s) => targets::set(s),
            None => {
                ui::error(&format!("`{}` is not a system; `--target` takes {}, or a target triple", t, targets::SYSTEMS.join(", ")));
                return 2;
            }
        }
    }
    // A program's `main` is not required: libraries and test files have none.
    let started = std::time::Instant::now();
    if !all && paths.len() == 1 && !Path::new(&paths[0]).is_dir() {
        // A file named for other systems (`notify.windows.uni`) is checked for the first of them.
        if target.is_none() {
            targets::set(targets::system_for_file(Path::new(&paths[0])));
        }
        let src = Freed::new(load(&paths[0]));
        return match front_end(&src, true, json).map(Freed::new) {
            Some(_) => {
                // Warnings alone do not fail the check.
                let n = src.src.files.iter().filter(|f| !f.path.starts_with("<std>")).count();
                ui::done(&format!("No errors in {} {}", ui::plural(n, "file"), ui::Paint::of(ui::Stream::Err).dim(&format!("({})", ui::duration(started.elapsed())))));
                0
            }
            None => 1,
        };
    }
    // Every file, each as the start of a program; an error in a shared file is shown once.
    // A file that a program checked earlier, without errors, has nothing more to show as the
    // start of a program of its own, unless it has a `main` (checked only in the entry file):
    // it is skipped, its tests having been checked with that program. Checking every file
    // again with everything it imports made `uni check` on a folder quadratic in the number of
    // files. So that programs come first, `main.uni` files are checked before the others; what
    // is found is shown in the order of the files.
    let paint = ui::Paint::of(ui::Stream::Err);
    let mut seen = std::collections::HashSet::new();
    let systems: Vec<&'static str> = if all { targets::SYSTEMS.to_vec() } else { vec![targets::current()] };
    let mut texts: Vec<(String, bool)> = vec![];
    let mut files_checked = 0;
    for system in systems {
        targets::set(system);
        let (found, n) = check_files(&paths, json, &mut seen);
        files_checked = n;
        // With `--all-targets`, what is new for a system is said under its name; what every
        // system has is said once, under the first.
        if all && !found.is_empty() && !json {
            texts.push((format!("{}", paint.bold(&format!("for {}:", system))), true));
        }
        texts.extend(found);
    }
    if json {
        for t in &texts {
            println!("{}", t.0);
        }
    } else {
        print_diags(&texts);
    }
    if texts.iter().all(|t| t.1) {
        let on = if all { format!(" for {}", targets::SYSTEMS.join(", ")) } else { String::new() };
        ui::done(&format!("No errors in {}{} {}", ui::plural(files_checked, "file"), on, paint.dim(&format!("({})", ui::duration(started.elapsed())))));
        0
    } else {
        1
    }
}

/// What `uni check` has shown: a file, an offset in it, a code and a message.
type Seen = std::collections::HashSet<(String, u32, &'static str, String)>;

/// Checks every file of `paths` as the start of a program, for the system `targets::current`
/// says: what it found that `seen` had not, as text or JSON with whether it is a warning, and
/// how many files there were.
fn check_files(paths: &[String], json: bool, seen: &mut Seen) -> (Vec<(String, bool)>, usize) {
    let paint = ui::Paint::of(ui::Stream::Err);
    let files = uni_files_for_system(&paths);
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&i| Path::new(&files[i].0).file_name().map_or(true, |n| n != "main.uni"));
    let mut found: Vec<Vec<(String, bool)>> = vec![vec![]; files.len()];
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    // Each file's place in `files`, by its path and the folder its imports start in. A program
    // that reads a file with another root (a dependency's) says nothing for it.
    let place: std::collections::HashMap<(PathBuf, PathBuf), usize> =
        files.iter().enumerate().map(|(i, (f, root))| ((canon(Path::new(f)), canon(&modules::project_root(Path::new(f), root.as_deref()))), i)).collect();
    // Files checked as part of a program without errors.
    let mut covered = vec![false; files.len()];
    for i in order {
        if covered[i] {
            continue;
        }
        let (file, root) = &files[i];
        let l = Freed::new(load_in(file, root.as_deref()));
        // The program's other files that are to be checked too, by module.
        let parts: Vec<(usize, usize, String)> = l
            .mods
            .iter()
            .enumerate()
            .skip(1)
            .filter_map(|(m, module)| {
                let path = l.src.path_of(check::item_span(module.ast.items.first()?).lo);
                if path.starts_with('<') {
                    return None;
                }
                place.get(&(canon(Path::new(path)), canon(&module.root))).map(|&f| (m, f, path.to_string()))
            })
            .collect();
        let mut with_tests: Vec<usize> = parts.iter().filter(|(m, f, _)| !covered[*f] && l.mods[*m].ast.items.iter().any(|it| matches!(it, ast::Item::Test(_)))).map(|p| p.0).collect();
        // The tests of a file that has mistakes in them are left to a program of its own, so
        // that they do not keep the rest from being covered.
        let (program, diags) = loop {
            let (program, diags) = checked_with(&l, true, with_tests.clone());
            let errors: Vec<Option<usize>> = diags.iter().filter(|d| !d.warning).map(|d| with_tests.iter().copied().find(|&m| in_a_test(&l.mods[m].ast, d.span))).collect();
            if errors.is_empty() || errors.contains(&None) {
                break (program.map(Freed::new), diags);
            }
            with_tests.retain(|m| !errors.contains(&Some(*m)));
        };
        for d in &diags {
            let path = l.src.path_of(d.span.lo);
            if d.warning && path.starts_with("<std>") {
                continue;
            }
            let base = l.src.files[l.src.file_index(d.span.lo)].base as u32;
            // One file may be reached by two paths, through a link.
            let key = (canon(Path::new(path)).display().to_string(), d.span.lo - base, d.code, d.message.clone());
            if seen.insert(key) {
                // Shown at the place of the file it is in.
                let at = parts.iter().find(|p| p.2 == path).map_or(i, |p| p.1);
                found[at].push((if json { diag::render_json(&l.src, d) } else { diag::render(&l.src, d, &paint) }, d.warning));
            }
        }
        if program.is_some() {
            for (m, f, _) in parts {
                let left = l.mods[m].ast.items.iter().any(|it| match it {
                    ast::Item::Test(_) => !with_tests.contains(&m),
                    ast::Item::Fn(f) => f.name.name == "main",
                    _ => false,
                });
                covered[f] |= !left;
            }
        }
    }
    (found.into_iter().flatten().collect(), files.len())
}

/// Whether `at` is in one of the file's tests.
fn in_a_test(file: &ast::Program, at: source::Span) -> bool {
    file.items.iter().any(|it| matches!(it, ast::Item::Test(t) if t.attrs.first().map_or(t.span.lo, |a| a.span.lo) <= at.lo && at.lo < t.span.hi))
}

fn cmd_fmt(args: &[String]) -> i32 {
    let check = args.iter().any(|a| a == "--check");
    let mut status = 0;
    let (mut total, mut changed) = (0, 0);
    let files = uni_files(&positional(args, &[]));
    for (file, _) in files {
        total += 1;
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => {
                ui::error(&format!("cannot read {}: {}", file, e));
                status = 2;
                continue;
            }
        };
        match fmt::format(&text) {
            Ok(out) if out != text => {
                changed += 1;
                if check {
                    println!("would reformat {}", file);
                    status = status.max(1);
                } else if let Err(e) = std::fs::write(&file, out) {
                    ui::error(&format!("cannot write {}: {}", file, e));
                    status = 2;
                } else {
                    println!("formatted {}", file);
                }
            }
            Ok(_) => {}
            Err(d) => {
                let src = Source::new(file.clone(), text);
                eprint!("{}", diag::render(&src, &d, &ui::Paint::of(ui::Stream::Err)));
                status = status.max(1);
            }
        }
    }
    if status == 0 || (check && status == 1) {
        let what = match (check, changed) {
            (_, 0) => format!("{} already formatted", ui::plural(total, "file")),
            (true, n) => format!("{} of {} would change", n, ui::plural(total, "file")),
            (false, n) => format!("Formatted {} of {}", n, ui::plural(total, "file")),
        };
        if check && changed > 0 {
            ui::failed(&what);
        } else {
            ui::done(&what);
        }
    }
    status
}

/// Applies the safe fixes of `diags` to the files they edit. Fixes whose edits overlap an
/// earlier one wait for the next round. Returns how many were applied.
fn apply_safe_fixes(src: &Source, diags: &[diag::Diagnostic]) -> usize {
    let mut chosen: Vec<(usize, u32, u32, String)> = vec![];
    let mut applied = 0;
    for d in diags {
        let Some(fix) = d.fixes.iter().find(|f| f.safe) else { continue };
        let edits: Vec<(usize, u32, u32, String)> = fix
            .edits
            .iter()
            .map(|e| {
                let f = src.file_index(e.span.lo);
                let base = src.files[f].base as u32;
                (f, e.span.lo - base, e.span.hi - base, e.replace.clone())
            })
            .collect();
        let overlaps = edits.iter().any(|(f, lo, hi, _)| chosen.iter().any(|(g, a, b, _)| f == g && lo <= b && a <= hi));
        if overlaps {
            continue;
        }
        chosen.extend(edits);
        applied += 1;
    }
    for f in 0..src.files.len() {
        let mut mine: Vec<&(usize, u32, u32, String)> = chosen.iter().filter(|e| e.0 == f).collect();
        if mine.is_empty() {
            continue;
        }
        mine.sort_by(|a, b| b.1.cmp(&a.1));
        let file = &src.files[f];
        let mut text = src.text[file.base..file.base + file.len].to_string();
        for (_, lo, hi, rep) in mine {
            text.replace_range(*lo as usize..*hi as usize, rep);
        }
        if let Err(e) = std::fs::write(&file.path, text) {
            ui::error(&format!("cannot write {}: {}", file.path, e));
        }
    }
    applied
}

fn cmd_fix(args: &[String]) -> i32 {
    let mut total = 0;
    let mut remaining = std::collections::BTreeMap::new();
    for (file, root) in uni_files_for_system(&positional(args, &[])) {
        // Fixing one error can reveal or remove others, so check again until nothing is fixed.
        for _round in 0..10 {
            let l = load_in(&file, root.as_deref());
            // Safe fixes of warnings are applied too; only errors are left over.
            let diags: Vec<diag::Diagnostic> = checked(&l, true).1.into_iter().filter(|d| !d.warning || !l.src.path_of(d.span.lo).starts_with("<std>")).collect();
            let n = apply_safe_fixes(&l.src, &diags);
            total += n;
            if n == 0 {
                if has_errors(&diags) {
                    let texts: Vec<String> = diags.iter().filter(|d| !d.warning).map(|d| diag::render(&l.src, d, &ui::Paint::of(ui::Stream::Err))).collect();
                    remaining.insert(file.clone(), texts);
                } else {
                    remaining.remove(&file);
                }
                break;
            }
        }
    }
    if total > 0 {
        println!("applied {} fix{}", total, if total == 1 { "" } else { "es" });
    }
    let mut seen = std::collections::HashSet::new();
    let mut texts = vec![];
    for t in remaining.values().flatten() {
        if seen.insert(t.clone()) {
            texts.push(t.clone());
        }
    }
    if texts.is_empty() {
        0
    } else {
        eprint!("{}", texts.join("\n"));
        1
    }
}

/// Writes the debugger scripts that show Uni values as Uni writes them, and says how to
/// load them.
fn cmd_debugger() -> i32 {
    let dir = pkg::home().join("debug");
    let files = [("uni_lldb.py", include_str!("../debug/uni_lldb.py")), ("uni_gdb.py", include_str!("../debug/uni_gdb.py"))];
    if let Err(e) = std::fs::create_dir_all(&dir) {
        ui::error(&format!("cannot make {}: {}", dir.display(), e));
        return 2;
    }
    for (name, text) in files {
        if let Err(e) = std::fs::write(dir.join(name), text) {
            ui::error(&format!("cannot write {}: {}", dir.join(name).display(), e));
            return 2;
        }
    }
    println!("Build with `uni build -g FILE`, then debug the program with lldb or gdb: breakpoints and");
    println!("stepping follow the Uni source. To show text, lists, maps and optionals as values, add");
    println!();
    println!("  to ~/.lldbinit:  command script import {}", dir.join("uni_lldb.py").display());
    println!("  to ~/.gdbinit:   source {}", dir.join("uni_gdb.py").display());
    println!();
    println!("A variable `total` appears as `total_`: the C name has a `_` after it.");
    0
}

fn cmd_explain(args: &[String]) -> i32 {
    if args.first().map(|a| a.as_str()) == Some("--write-examples") {
        // For the compiler's tests: every example as a file of its own.
        let dir = PathBuf::from(&args[1]);
        let _ = std::fs::create_dir_all(&dir);
        for e in explain::ENTRIES {
            if let Some(w) = e.wrong {
                std::fs::write(dir.join(format!("{}_wrong.uni", e.code)), w).unwrap();
            }
            if let Some(r) = e.right {
                std::fs::write(dir.join(format!("{}_right.uni", e.code)), r).unwrap();
            }
        }
        return 0;
    }
    match args.first() {
        None => {
            for e in explain::ENTRIES {
                println!("{}  {}", e.code, e.title);
            }
            0
        }
        Some(code) => match explain::find(code) {
            Some(e) => {
                print!("{}", explain::render(e));
                0
            }
            None => {
                ui::error(&format!("no error code `{}`; `uni explain` lists them all", code));
                2
            }
        },
    }
}

/// The C compiler for a build: the one its options need, or the usual one.
fn cc_of(opts: &BuildOptions) -> String {
    opts.cc.as_ref().map(|c| c.program.clone()).unwrap_or_else(c_compiler)
}

fn c_compiler() -> String {
    if let Ok(cc) = std::env::var("UNI_CC") {
        return cc;
    }
    for cc in ["clang", "cc", "gcc"] {
        if cache::find_in_path(cc).is_some() {
            return cc.to_string();
        }
    }
    "cc".to_string()
}

#[derive(Default, Clone)]
struct BuildOptions {
    release: bool,
    cpu_native: bool,
    test: bool,
    /// `-g`: debug information for the generated C, for use with a C debugger.
    debug_info: bool,
    /// `--checked`: an optimised build that keeps every check of a debug build.
    checked: bool,
    /// `--sanitize=LIST`: the C compiler's sanitizers, in the order of `toolchain::SANITIZERS`.
    sanitize: Vec<String>,
    /// `--profile`: a release build that keeps frame pointers, symbols and Uni line numbers.
    profile: bool,
    /// `--static`: an executable that needs no shared libraries.
    static_link: bool,
    /// `--strip`: no symbols in the executable.
    strip: bool,
    /// `--target TRIPLE`: an executable for another machine.
    target: Option<String>,
    /// The C compiler these options need, when it is not the usual one (`toolchain::resolve`).
    cc: Option<toolchain::Cc>,
    /// `uni build --app`: the arguments the program gets when it is opened with none, from
    /// the `[app]` table of `uni.toml`.
    app_args: Vec<String>,
    /// `uni build --app --target android`: a library for Android's NativeActivity
    /// (`src/android_app.c`), whose output goes to the log under this tag, the app's name.
    android_app: Option<String>,
    /// What the linker is given after the program's own objects and libraries: the simulated
    /// entitlements of an app for iOS's simulator.
    link_args: Vec<String>,
}

impl BuildOptions {
    /// Everything about the options that changes the executable, for the cache key. The C
    /// compiler's flags hold the sanitizers, `--profile`, `--static`, `--strip`, the target
    /// and `UNI_CFLAGS`.
    fn settings(&self) -> String {
        let mut s = format!("release={} checked={} native={} test={} g={} flags={}", self.release, self.checked, self.cpu_native, self.test, self.debug_info, c_flags(self).join(" "));
        if !self.link_args.is_empty() {
            s.push_str(&format!(" link={}", self.link_args.join(" ")));
        }
        s
    }

    /// Reads an option that `uni build`, `uni run` and `uni test` share at `args[*i]`, moving
    /// past its value. `Ok(false)` when it is not one. `--sanitize` is taken by all three,
    /// `--profile` by `uni build` and `uni run`, and the rest by `uni build` alone.
    fn read_flag(&mut self, args: &[String], i: &mut usize, cmd: &str) -> Result<bool, String> {
        let a = args[*i].as_str();
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a, None),
        };
        let mut value = |what: &str| -> Result<String, String> {
            if let Some(v) = &inline {
                return Ok(v.clone());
            }
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("`{}` needs {}", name, what))
        };
        let build_only = |flag: &str| -> Result<(), String> {
            if cmd == "build" {
                Ok(())
            } else {
                Err(format!("`{}` is an option of `uni build`, not of `uni {}`", flag, cmd))
            }
        };
        match name {
            "--sanitize" => {
                self.sanitize = toolchain::parse_sanitize(&value("a list of sanitizers, as in `--sanitize=address,undefined`")?)?;
            }
            "--profile" | "-p" if inline.is_none() => {
                if cmd == "test" {
                    return Err("`--profile` is an option of `uni build` and `uni run`, not of `uni test`".into());
                }
                self.profile = true;
            }
            "--static" if inline.is_none() => {
                build_only(name)?;
                self.static_link = true;
            }
            "--strip" if inline.is_none() => {
                build_only(name)?;
                self.strip = true;
            }
            "--target" => {
                if cmd != "build" {
                    return Err(format!("`--target` is an option of `uni build`: a program built for another machine cannot run here with `uni {}`", cmd));
                }
                self.target = Some(value("a target triple, as in `--target aarch64-linux-gnu`")?);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// What options bring with them: `--profile` is a release build with debug information,
    /// and `--sanitize` a build whose reports name Uni lines.
    fn implied(&mut self) {
        // `@target` declarations are kept for the system built for (`targets.rs`).
        targets::set(self.target.as_deref().and_then(targets::system_of).unwrap_or_else(toolchain::host_os));
        if self.profile {
            self.release = true;
            self.debug_info = true;
        }
        if !self.sanitize.is_empty() {
            self.debug_info = true;
        }
    }

    /// Chooses the C compiler the options need.
    fn resolve(&mut self) -> Result<(), String> {
        self.implied();
        toolchain::resolve(self)?;
        // `import c` reads the headers of the machine built for.
        cimport::set_target(self.cc.as_ref());
        Ok(())
    }
}

/// A built executable: in the build cache, or in a scratch folder that goes away with it.
struct Artifact {
    exe: PathBuf,
    /// It was already in the cache: nothing was compiled.
    fresh: bool,
    scratch: Option<PathBuf>,
    /// How long finding or building it took.
    took: std::time::Duration,
}

impl Drop for Artifact {
    fn drop(&mut self) {
        if let Some(d) = &self.scratch {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

/// The C compiler's flags for a build, without its files: the same for every C file of a
/// program and for linking them.
fn c_flags(opts: &BuildOptions) -> Vec<String> {
    // The arguments a chosen compiler needs first: `cc -target ...` for zig.
    let mut flags: Vec<String> = opts.cc.as_ref().map(|c| c.args.clone()).unwrap_or_default();
    if opts.release {
        flags.extend(["-O3".into(), "-ffp-contract=off".into()]);
        // Every function starts on a 64-byte boundary. Otherwise where a hot function lands
        // depends on how much runtime code comes before it, and the same machine code can run
        // 25% slower when its first branch straddles the processor's fetch blocks (a recursive
        // `fib` did, on x86: bench/README.md).
        flags.push("-falign-functions=64".into());
    } else {
        flags.extend(["-O0".into(), "-ffp-contract=off".into()]);
    }
    // Unsafe code may read memory through a pointer of another type (`p as *u32` on a `*f32`),
    // which C's type-based aliasing rules would let the optimiser reorder or drop.
    flags.push("-fno-strict-aliasing".into());
    // Uni's own messages carry source positions already; `-g` is for stepping through the C.
    if opts.debug_info {
        flags.push("-g".into());
    }
    // Profilers walk the stack by frame pointers; sanitizers' reports are clearer with them.
    if opts.profile || !opts.sanitize.is_empty() {
        flags.push("-fno-omit-frame-pointer".into());
        let arch = opts.target.as_deref().and_then(|t| toolchain::parse_target(t).ok()).map(|t| t.arch).unwrap_or_else(|| std::env::consts::ARCH.to_string());
        if opts.profile && (arch == "x86_64" || arch == "aarch64") {
            flags.push("-mno-omit-leaf-frame-pointer".into());
        }
    }
    if !opts.sanitize.is_empty() {
        flags.push(format!("-fsanitize={}", opts.sanitize.join(",")));
    }
    // A static executable cannot load OpenSSL, SQLite or zlib; the runtime says so when a
    // program asks for them.
    if opts.static_link {
        flags.extend(["-static".into(), "-DUNI_STATIC".into()]);
    }
    if opts.strip {
        flags.push("-s".into());
    }
    // A release build holds no path of this machine: the current folder is `.` in its debug
    // information and `#line` paths (`-g`, `--profile`).
    if opts.release {
        if let Ok(cwd) = std::env::current_dir() {
            flags.push(format!("-ffile-prefix-map={}=.", cwd.display()));
        }
    }
    if opts.cpu_native {
        if std::env::consts::ARCH == "aarch64" {
            flags.push("-mcpu=native".into());
        } else {
            flags.push("-march=native".into());
        }
    }
    // Without this the C compiler turns "allocate, then store zeros" into `calloc`, which in
    // common C libraries is slower than `malloc` for small objects (it skips the per-thread
    // cache). Zeroed lists still ask for `calloc` themselves.
    flags.push("-fno-builtin-calloc".into());
    flags.extend(["-std=gnu11".into(), "-w".into(), "-pthread".into()]);
    // Each operator and call is a pair of parentheses in the C, and clang stops at 256 of them
    // inside each other: a long sum, or an expression nested deeply, needs more.
    if objects::is_clang(&cc_of(opts)) {
        flags.push("-fbracket-depth=4096".into());
    }
    // An app's arguments, for when the Finder or the Dock opens it with none (`uni_init`).
    if !opts.app_args.is_empty() {
        flags.push(format!("-DUNI_APP_ARGS={}", app::c_strings(&opts.app_args)));
    }
    // An Android app's library: Android loads it at any address, and its pages may be 16 KB.
    if let Some(tag) = &opts.android_app {
        flags.extend(["-shared".into(), "-fPIC".into(), "-DUNI_ANDROID_APP".into(), format!("-DUNI_ANDROID_TAG={}", app::c_strings(std::slice::from_ref(tag)))]);
        flags.extend(["-Wl,-z,max-page-size=16384".into(), "-Wl,-soname,libmain.so".into(), "-landroid".into(), "-llog".into()]);
    }
    // Extra C compiler flags, for example sanitizers when testing the compiler itself.
    if let Ok(extra) = std::env::var("UNI_CFLAGS") {
        flags.extend(extra.split_whitespace().map(|s| s.to_string()));
    }
    flags
}

/// On macOS the debug information is gathered into `out.dSYM` beside the executable. Clang
/// does this itself when it compiles and links in one step; otherwise `dsymutil` does.
fn gather_debug_info(out: &Path, opts: &BuildOptions) {
    if opts.debug_info && cfg!(target_os = "macos") && matches!(toolchain::target_os(opts), "macos" | "ios") {
        let mut dsym = out.as_os_str().to_owned();
        dsym.push(".dSYM");
        if !Path::new(&dsym).exists() {
            let _ = Command::new("dsymutil").arg(out).arg("-o").arg(&dsym).output();
        }
    }
}

fn compile_c(c_code: &str, out: &Path, opts: &BuildOptions, extra: &[String]) -> bool {
    let dir = scratch_dir();
    let c_path = dir.join("program.c");
    if let Err(e) = std::fs::write(&c_path, c_code) {
        ui::error(&format!("cannot write {}: {}", c_path.display(), e));
        return false;
    }
    let mut cmd = Command::new(cc_of(opts));
    cmd.args(c_flags(opts));
    // The scratch folder's name changes with each build; it is not kept in the executable.
    if opts.release {
        cmd.arg(format!("-ffile-prefix-map={}=.", dir.display()));
    }
    cmd.arg(&c_path).arg("-o").arg(out).args(extra).arg("-lm").args(toolchain::system_libraries(toolchain::target_os(opts)));
    let result = timings::time("cc+link", || cmd.output());
    let ok = match result {
        Ok(o) if o.status.success() => {
            gather_debug_info(out, opts);
            true
        }
        Ok(o) => {
            ui::error("internal error: the generated C did not compile. This is a compiler bug.");
            eprintln!("{}", String::from_utf8_lossy(&o.stderr));
            eprintln!("the generated C was kept at {}", c_path.display());
            return false;
        }
        Err(e) => {
            ui::error(&format!("cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", cc_of(opts), e));
            false
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

fn scratch_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("uni-{}-{}", std::process::id(), nanos));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// For `--static`: names what the program imports that loads a shared library, which a
/// static executable cannot do.
fn static_warning(l: &Loaded, opts: &BuildOptions) {
    if !opts.static_link {
        return;
    }
    let used: Vec<String> = l.mods.iter().filter(|m| m.root.as_os_str() == "<std>").map(|m| m.name.clone()).collect();
    let needs = toolchain::dlopen_needs(&used);
    if let Some((last, rest)) = needs.split_last() {
        let list = if rest.is_empty() { last.to_string() } else { format!("{} and {}", rest.join(", "), last) };
        ui::warning(&format!("a static executable cannot load shared libraries, so {} will give an error if the program uses {}", list, if rest.is_empty() { "it" } else { "them" }));
    }
}

/// The native code of a program compiled for these options (`native.rs`), as what goes on its
/// link command: for builds outside `build`, the coverage build and the host of `uni dev`.
/// `None` when it failed, which has been said.
fn native_link(l: &Loaded, opts: &BuildOptions) -> Option<native::Built> {
    let result = native::collect(&l.mods, opts).and_then(|n| native::build(&n, opts));
    match result {
        Ok(b) => Some(b),
        Err(e) => {
            ui::error(&e);
            None
        }
    }
}

/// Builds a program, or finds it in the build cache. `None` when it has errors, which have
/// been printed.
fn build(l: &Loaded, opts: &BuildOptions) -> Option<Artifact> {
    build_tests(l, opts, None).map(|a| a.expect("asked for by nobody but `uni test`"))
}

/// What `uni test` asks of a build besides the executable: a key for each test of the program
/// (for a program that is one test, one key), which is the same as long as nothing the test can
/// reach has changed, nor what it's built with.
struct TestKeys<'a> {
    /// Empty when nobody can say: the program imports C headers, or isn't built in parts.
    keys: Vec<String>,
    /// Whether the executable is needed, once the keys are known.
    needed: &'a dyn Fn(&[String]) -> bool,
    /// Work the keys out even where the executable is in the cache.
    always: bool,
}

/// `build`, with `tests` for `uni test`: then `Some(None)` when it found that no test has to run.
fn build_tests(l: &Loaded, opts: &BuildOptions, mut tests: Option<&mut TestKeys>) -> Option<Option<Artifact>> {
    let src = &l.src;
    // A C header's contents are not part of the key, so programs that import C are always built.
    let imports_c = l.mods.iter().any(|m| m.ast.items.iter().any(|i| matches!(i, ast::Item::Import(imp) if imp.c_header.is_some())));
    // On macOS the debug information of a `-g` build is a `.dSYM` folder beside the
    // executable, which the cache does not keep.
    let split_debug = opts.debug_info && cfg!(target_os = "macos");
    // Native code from `[native]` tables and the standard library: its sources and headers are
    // part of the key, through a fingerprint of their objects (`native.rs`).
    let natives = match native::collect(&l.mods, opts) {
        Ok(n) => n,
        Err(e) => {
            ui::error(&e);
            return None;
        }
    };
    let settings = |natives: &[native::Native]| -> Result<String, String> {
        if natives.is_empty() {
            return Ok(opts.settings());
        }
        Ok(format!("{} native={}", opts.settings(), native::fingerprint(natives, opts)?))
    };
    let mut key = None;
    if cache::enabled() && l.diags.is_empty() && !imports_c && !split_debug {
        match settings(&natives) {
            Ok(s) => key = Some(timings::time("cache key", || cache::key(src, &s, &cc_of(opts)))),
            Err(e) => {
                ui::error(&e);
                return None;
            }
        }
    }
    if let Some(t) = tests.as_deref_mut() {
        if let Some(keys) = key.as_deref().and_then(cache::test_keys) {
            t.keys = keys;
            t.always = false;
            if !(t.needed)(&t.keys) {
                return Some(None);
            }
        }
    }
    let started = std::time::Instant::now();
    if !tests.as_ref().is_some_and(|t| t.always) {
        if let Some(exe) = key.as_deref().and_then(cache::lookup) {
            static_warning(l, opts);
            return Some(Some(Artifact { exe, fresh: true, scratch: None, took: started.elapsed() }));
        }
    }
    let program = Freed::new(front_end(l, opts.test, false)?);
    static_warning(l, opts);
    // The C compiler is the slow part; people get a spinner while it runs.
    let _spinner = ui::Spinner::start(&format!("Compiling {}", src.path));
    let built = if natives.is_empty() {
        None
    } else {
        match timings::time("native", || native::build(&natives, opts)) {
            Ok(b) => Some(b),
            Err(e) => {
                drop(_spinner);
                ui::error(&e);
                return None;
            }
        }
    };
    // The executable is kept under the key its native objects have now that they are built,
    // which is the key the next build of the same program works out.
    if key.is_some() && built.is_some() {
        key = settings(&natives).ok().map(|s| cache::key(src, &s, &cc_of(opts)));
    }
    let mut native_link: Vec<String> = built.as_ref().map(|b| b.link_args()).unwrap_or_default();
    native_link.extend(opts.link_args.iter().cloned());
    let copts = codegen::Options { release: opts.release && !opts.checked, test: opts.test, lines: opts.debug_info, dev: false, android_app: opts.android_app.is_some(), mark_places: false };
    if objects::wanted(&program, opts) {
        // A debug build: a C file per Uni file, each compiled only when its C changed.
        let copts = codegen::Options { mark_places: tests.is_some(), ..copts };
        let mut parts = timings::time("codegen", || codegen::generate_parts(&program, src, &copts));
        if let Some(t) = tests {
            t.keys = timings::time("test keys", || test_keys(&parts, &program, opts, built.as_ref()));
            if let Some(key) = key.as_deref().filter(|_| !t.keys.is_empty()) {
                cache::store_test_keys(key, &t.keys);
            }
            if !(t.needed)(&t.keys) {
                return Some(None);
            }
            if let Some(exe) = key.as_deref().and_then(cache::lookup) {
                return Some(Some(Artifact { exe, fresh: true, scratch: None, took: started.elapsed() }));
            }
            parts = parts.without_marks();
        }
        let build = |out: &Path| objects::build(&parts, &program, src, out, opts, &native_link);
        if let Some((key, staged)) = key.as_deref().and_then(|k| Some((k, cache::staging(k)?))) {
            if !build(&staged) {
                cache::discard(&staged);
                return None;
            }
            if let Some(exe) = cache::store(&staged, key) {
                return Some(Some(Artifact { exe, fresh: false, scratch: None, took: started.elapsed() }));
            }
            cache::discard(&staged);
        }
        let dir = scratch_dir();
        let exe = dir.join("program");
        let ok = build(&exe);
        let artifact = Artifact { exe, fresh: false, scratch: Some(dir), took: started.elapsed() };
        return if ok { Some(Some(artifact)) } else { None };
    }
    let c = timings::time("codegen", || codegen::generate(&program, src, &copts));
    // `import c` headers are found beside the source file; `link` libraries come last.
    let mut extra = vec![];
    if !program.c_headers.is_empty() {
        let dir = Path::new(&src.path).parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new("."));
        let dir = dir.canonicalize().unwrap_or(dir.to_path_buf());
        extra.push(format!("-I{}", dir.display()));
    }
    extra.extend(native_link.iter().cloned());
    for l in &program.c_links {
        extra.push(format!("-l{}", l));
    }
    if let Some((key, staged)) = key.as_deref().and_then(|k| Some((k, cache::staging(k)?))) {
        if !compile_c(&c, &staged, opts, &extra) {
            cache::discard(&staged);
            return None;
        }
        if let Some(exe) = cache::store(&staged, key) {
            return Some(Some(Artifact { exe, fresh: false, scratch: None, took: started.elapsed() }));
        }
        cache::discard(&staged);
    }
    let dir = scratch_dir();
    let exe = dir.join("program");
    let ok = compile_c(&c, &exe, opts, &extra);
    let artifact = Artifact { exe, fresh: false, scratch: Some(dir), took: started.elapsed() };
    if ok {
        Some(Some(artifact))
    } else {
        None
    }
}

/// `TestKeys::keys` for a program: what each test reaches (`units::reach`) and whether it skips its
/// waits, with all that goes into its executable besides: the runtime, the C compiler and its
/// flags, and native code.
fn test_keys(parts: &codegen::Parts, p: &ir::Program, opts: &BuildOptions, native: Option<&native::Built>) -> Vec<String> {
    let fns: Vec<&str> = parts.fns.iter().map(|f| p.fns[f.0].c_name.as_str()).collect();
    let tests: Vec<Option<usize>> = if opts.test { p.tests.iter().copied().map(Some).collect() } else { vec![None] };
    let roots: Vec<Option<&str>> = tests.iter().map(|t| t.map(|t| p.fns[t].c_name.as_str())).collect();
    let native = native.map(|n| n.contents()).unwrap_or_default();
    let with = cache::hash(&["uni-test-1", &cache::tool_identity(&cc_of(opts)), &opts.settings(), objects::runtime_hash(), &parts.prelude, &native]);
    // A test nobody can say it of gets a key that comes once: it runs again whenever anything in
    // its program changes.
    let once = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let reached = units::reach::hashes(parts, &fns, &roots).into_iter().enumerate();
    reached
        .map(|(i, r)| {
            let skips = if tests[i].is_some_and(|t| p.skip_waits.contains(&t)) { "skips waits" } else { "" };
            cache::hash(&[&with, skips, &r.unwrap_or_else(|| format!("{} {}", once, i))])
        })
        .collect()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Builds a program and puts the executable at `out`.
fn build_to(l: &Loaded, out: &Path, opts: &BuildOptions) -> bool {
    build_shown(l, out, out, opts)
}

/// `build_to`, saying `shown` was built: the app bundle that holds `out`.
fn build_shown(l: &Loaded, out: &Path, shown: &Path, opts: &BuildOptions) -> bool {
    let Some(a) = build(l, opts) else { return false };
    // A device or a pipe, such as `-o /dev/null`, is written to: moving a file into its place
    // would replace it (`/dev/null` itself, for root).
    if std::fs::metadata(out).is_ok_and(|m| !m.is_file() && !m.is_dir()) {
        let done = std::fs::File::open(&a.exe).and_then(|mut from| {
            let mut to = std::fs::OpenOptions::new().write(true).open(out)?;
            std::io::copy(&mut from, &mut to).map(|_| ())
        });
        if let Err(e) = done {
            ui::error(&format!("cannot write {}: {}", out.display(), e));
            return false;
        }
        return true;
    }
    // Copied beside the target and moved into place, so a running copy is never written over.
    let tmp = out.with_file_name(format!(".{}.tmp{}", out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), std::process::id()));
    let done = std::fs::copy(&a.exe, &tmp).and_then(|_| std::fs::rename(&tmp, out));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        ui::error(&format!("cannot write {}: {}", out.display(), e));
        return false;
    }
    // The debug information of a macOS `-g` build goes with the executable.
    let with_dsym = |p: &Path| {
        let mut s = p.as_os_str().to_owned();
        s.push(".dSYM");
        PathBuf::from(s)
    };
    let (from, to) = (with_dsym(&a.exe), with_dsym(out));
    if from.is_dir() {
        let _ = std::fs::remove_dir_all(&to);
        if let Err(e) = copy_dir(&from, &to) {
            ui::error(&format!("cannot write {}: {}", to.display(), e));
            return false;
        }
    }
    let p = ui::Paint::of(ui::Stream::Err);
    let size = std::fs::metadata(out).map(|m| ui::size(m.len())).unwrap_or_default();
    let mut notes = vec![if opts.profile { "profile" } else if opts.release { "release" } else { "debug" }.to_string()];
    if !opts.sanitize.is_empty() {
        notes.push(format!("sanitize={}", opts.sanitize.join(",")));
    }
    if let Some(t) = opts.cc.as_ref().and_then(|c| c.target.clone()) {
        notes.push(t);
    }
    if opts.static_link {
        notes.push("static".into());
    }
    if opts.strip {
        notes.push("stripped".into());
    }
    notes.push(size);
    let notes = notes.join(", ");
    let what = if a.fresh { format!("{} is up to date", p.bold(&shown.display().to_string())) } else { format!("Built {} in {}", p.bold(&shown.display().to_string()), ui::duration(a.took)) };
    if ui::fancy(ui::Stream::Err) {
        ui::done(&format!("{} {}", what, p.dim(&format!("({})", notes))));
    } else if opts.release {
        // What is shipped is said even through a pipe: where it is and how large.
        eprintln!("built {} ({})", shown.display(), notes);
    }
    true
}

/// The command line as it came, for the arguments `uni run` passes on.
static RAW_ARGS: std::sync::OnceLock<Vec<std::ffi::OsString>> = std::sync::OnceLock::new();

/// Runs the program with `args`, the last arguments of `uni`'s own command line: they are
/// passed on as they came, bytes that are not UTF-8 included.
fn run_binary(path: &Path, args: &[String]) -> i32 {
    let raw = RAW_ARGS.get().and_then(|r| r.len().checked_sub(args.len()).map(|start| &r[start..]));
    let passed: Vec<std::ffi::OsString> = match raw {
        Some(r) => r.to_vec(),
        None => args.iter().map(|a| a.into()).collect(),
    };
    match Command::new(path).args(&passed).status() {
        Ok(s) => exit_code(&s),
        Err(e) => {
            ui::error(&format!("cannot run {}: {}", path.display(), e));
            2
        }
    }
}

/// The status `uni` exits with for a program it ran: the program's own, or, as a shell gives it,
/// 128 and the number of the signal that killed it, which is said (but for an interrupt or a
/// broken pipe, which a shell does not mention either).
fn exit_code(s: &std::process::ExitStatus) -> i32 {
    if let Some(code) = s.code() {
        return code;
    }
    match testrun::signal_of(s) {
        Some(n) => {
            if n != 2 && n != 13 {
                ui::error(&format!("the program was killed by {}", testrun::signal_text(n)));
            }
            128 + n
        }
        None => 101,
    }
}

fn cmd_run(args: &[String]) -> i32 {
    // Options come before the file; everything after it goes to the program.
    let mut opts = BuildOptions::default();
    let mut at = 0;
    let mut watch = false;
    let mut platform = None;
    let mut device: Option<String> = None;
    while let Some(a) = args.get(at).filter(|a| a.starts_with('-')) {
        match a.as_str() {
            "--release" => opts.release = true,
            "--checked" => opts.checked = true,
            "--watch" => watch = true,
            "--ios" => platform = Some(devices::Platform::Ios),
            "--android" => platform = Some(devices::Platform::Android),
            "--device" | "-d" => {
                at += 1;
                match args.get(at) {
                    Some(d) if !d.is_empty() => device = Some(d.clone()),
                    _ => {
                        ui::error("`--device` names a device: a name, in part, or an id, as `uni devices` lists them");
                        return 2;
                    }
                }
            }
            d if d.starts_with("--device=") => device = Some(d["--device=".len()..].to_string()),
            other => match opts.read_flag(args, &mut at, "run") {
                Ok(true) => {}
                Ok(false) => {
                    ui::error(&format!("unknown option `{}` for `uni run`; it takes `--release`, `--checked`, `--watch`, `--ios`, `--android`, `--device NAME`, `--sanitize=LIST` and `--profile` before the file", other));
                    return 2;
                }
                Err(e) => {
                    ui::error(&e);
                    return 2;
                }
            },
        }
        at += 1;
    }
    if platform.is_some() || device.is_some() {
        // On a device the program is an app of the project in this folder, unless a file or
        // folder is named.
        let file = args.get(at).cloned().unwrap_or_else(|| ".".into());
        let rest = if at < args.len() { &args[at + 1..] } else { &[] };
        return run_on_device(&file, rest, platform, device.as_deref(), watch, opts);
    }
    if let Err(e) = opts.resolve() {
        ui::error(&e);
        return 2;
    }
    toolchain::set_sanitizer_env(&opts.sanitize);
    let Some(file) = args.get(at) else {
        ui::error("`uni run` needs a file or folder: uni run [--release] FILE [ARGS...]");
        return 2;
    };
    if watch {
        return dev::run_watch(file, &args[at + 1..], &opts);
    }
    let src = Freed::new(load(file));
    match build(&src, &opts) {
        Some(a) => run_binary(&run_path(&a.exe, file), &args[at + 1..]),
        None => 1,
    }
}

/// The path `uni run` starts a program by: on macOS, a link named after the program
/// (`program_name`), since the menu bar, the Dock and Activity Monitor name an application by
/// its executable's file, which in the build cache is a hash.
pub(crate) fn run_path(exe: &Path, file: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        cache::named(exe, &program_name(file))
    } else {
        exe.to_path_buf()
    }
}

/// The name of the program in `file`: its app's (`[app] name` in `uni.toml`, as `uni build
/// --app` names it), or else its folder's or file's.
fn program_name(file: &str) -> String {
    let stem = stem_of(file);
    let root = modules::project_root(Path::new(&entry_path(file)), None);
    app::read(&root, &stem, "macos").map(|a| a.name).unwrap_or(stem)
}

/// `uni run --ios`, `--android` or `--device NAME`: the program as an app on a phone, simulator
/// or emulator (`devices.rs`).
fn run_on_device(file: &str, args: &[String], platform: Option<devices::Platform>, device: Option<&str>, watch: bool, opts: BuildOptions) -> i32 {
    if !opts.sanitize.is_empty() || opts.profile {
        ui::error("`--sanitize` and `--profile` are for programs run on this machine, not on a device");
        return 2;
    }
    if !Path::new(&entry_path(file)).is_file() {
        ui::error(&format!("there is no {} to run: give a file or a project folder, as in `uni run --ios app.uni`", entry_path(file)));
        return 2;
    }
    // The app carries its assets, as `uni build --app` makes it.
    assets::set_embed(true);
    let make = |d: &devices::Device, l: &Loaded, opts: &mut BuildOptions| -> Option<devices::Built> {
        let project = modules::project_root(Path::new(&entry_path(file)), None);
        let stem = stem_of(file);
        let dir = devices::build_dir(file, d);
        let _ = std::fs::create_dir_all(&dir);
        match d.platform {
            devices::Platform::Ios => {
                let phone = if d.kind == devices::Kind::Simulator { None } else { Some(d.id.as_str()) };
                let (path, app, id) = make_ios_app(l, &project, &stem, None, Some(&dir), opts, phone).ok()?;
                Some(devices::Built { path, id, name: app.name })
            }
            devices::Platform::Android => {
                let (path, app) = make_apk(l, &project, &stem, None, Some(&dir), &Ship::default(), opts).ok()?;
                Some(devices::Built { path, id: app.id.clone(), name: app.name })
            }
        }
    };
    // The program is loaded once the target is chosen, since `@target` declarations and
    // `*.ios.uni` files depend on it.
    let build = |d: &devices::Device| -> (Option<devices::Built>, devices::Sources) {
        let mut opts = opts.clone();
        let target = match d.platform {
            devices::Platform::Ios => {
                let arch = if d.kind == devices::Kind::Simulator && cfg!(target_arch = "x86_64") { "x86_64" } else { "aarch64" };
                format!("{}-apple-ios{}", arch, if d.kind == devices::Kind::Simulator { "-sim" } else { "" })
            }
            // An emulator on an Intel Mac, or a Chromebook, has an x86_64 processor.
            devices::Platform::Android if d.abi == "x86_64" => "x86_64-linux-android".into(),
            devices::Platform::Android => "android".into(),
        };
        opts.target = Some(target);
        if let Err(e) = opts.resolve() {
            ui::error(&e);
            return (None, vec![]);
        }
        let l = Freed::new(load(file));
        let files = devices::stamped(dev::sources(&l, file));
        (make(d, &l, &mut opts), files)
    };
    devices::run(devices::Request { platform, device, args, watch }, &build)
}

/// The name of what is built from `file`: its folder's name for a folder, else the file's.
fn stem_of(file: &str) -> String {
    let stem = Path::new(&entry_path(file)).parent().filter(|_| Path::new(file).is_dir()).and_then(|d| d.canonicalize().ok()).and_then(|d| d.file_name().map(|n| n.to_os_string())).map(|n| n.to_string_lossy().to_string()).or_else(|| Path::new(file).file_stem().map(|s| s.to_string_lossy().to_string()));
    stem.unwrap_or_else(|| "a.out".into())
}

/// Chooses the C compiler that the build options of `uni test` and `uni bench` need
/// (`--sanitize`, read by `testrun.rs`), and sets the sanitizers' settings for the programs
/// they run.
fn test_build_options(opts: &mut BuildOptions) -> Result<(), String> {
    opts.resolve()?;
    toolchain::set_sanitizer_env(&opts.sanitize);
    Ok(())
}

fn cmd_build(args: &[String]) -> i32 {
    // An executable carries its assets; `uni run` and the others read them from the folder.
    assets::set_embed(true);
    let mut file = None;
    let mut out = None;
    let mut release = false;
    let mut cpu_native = false;
    let mut emit_c = false;
    let mut debug_info = false;
    let mut checked = false;
    let mut app_bundle = false;
    let mut ship = Ship::default();
    let mut opts = BuildOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--release" => release = true,
            "--checked" => checked = true,
            "-g" => debug_info = true,
            "--emit-c" => emit_c = true,
            // A macOS application bundle, or with an Android target an APK, described by the
            // `[app]` table of `uni.toml`.
            "--app" => app_bundle = true,
            // With `--app`, on a Mac: how the bundle is signed, a disk image, notarizing.
            "--sign" => {
                i += 1;
                match args.get(i) {
                    Some(id) if !id.is_empty() && !id.starts_with("--") => ship.sign = Some(id.clone()),
                    _ => {
                        ui::error("`--sign` takes a signing identity, as in `--sign \"Developer ID Application: …\"`, or `-` for ad-hoc");
                        return 2;
                    }
                }
            }
            a if a.starts_with("--sign=") && a.len() > "--sign=".len() => ship.sign = Some(a["--sign=".len()..].to_string()),
            "--dmg" => ship.dmg = true,
            "--notarize" => ship.notarize = true,
            // The program that runs the file's tests, as `uni test` builds it: for a debugger.
            "--test" => opts.test = true,
            "--cpu" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("native") => cpu_native = true,
                    other => {
                        ui::error(&format!("`--cpu` takes `native`, found {:?}", other));
                        return 2;
                    }
                }
            }
            "-o" => {
                i += 1;
                out = args.get(i).cloned();
            }
            a if a.starts_with('-') => match opts.read_flag(args, &mut i, "build") {
                Ok(true) => {}
                Ok(false) => {
                    ui::error(&format!("unknown option `{}` for `uni build`; `uni help` lists the options", a));
                    return 2;
                }
                Err(e) => {
                    ui::error(&e);
                    return 2;
                }
            },
            a => file = Some(a.to_string()),
        }
        i += 1;
    }
    let Some(file) = file else {
        ui::error("`uni build` needs a file or folder: uni build FILE [--release] [-o PATH]");
        return 2;
    };
    // Defaults from the `[build]` table of the project's `uni.toml`; the command line adds to them.
    let project = modules::project_root(Path::new(&entry_path(&file)), None);
    if let Err(e) = pkg::build_defaults(&project, &mut opts) {
        ui::error(&e);
        return 2;
    }
    opts.release |= release;
    opts.cpu_native |= cpu_native;
    opts.debug_info |= debug_info;
    opts.checked |= checked;
    // `--emit-c` writes the same C for every machine, so no C compiler is chosen for it.
    let chosen = if emit_c {
        opts.implied();
        Ok(())
    } else {
        opts.resolve()
    };
    if let Err(e) = chosen {
        ui::error(&e);
        return 2;
    }
    if !app_bundle && (ship.sign.is_some() || ship.dmg || ship.notarize) {
        let flag = if ship.sign.is_some() { "--sign" } else if ship.dmg { "--dmg" } else { "--notarize" };
        ui::error(&format!("`{}` is for app bundles: `uni build --app {}`", flag, flag));
        return 2;
    }
    if app_bundle && (emit_c || opts.test) {
        ui::error(&format!("`--app` builds the program itself; it does not go with `{}`", if emit_c { "--emit-c" } else { "--test" }));
        return 2;
    }
    if app_bundle && !matches!(toolchain::target_os(&opts), "macos" | "android" | "ios") {
        ui::error(&format!("`--app` packages for macOS, iOS's simulator and Android so far, not yet for {}: build with `--target android`, or on a Mac", toolchain::target_os(&opts)));
        return 2;
    }
    let (release, debug_info, checked) = (opts.release, opts.debug_info, opts.checked);
    let src = Freed::new(load(&file));
    let stem = stem_of(&file);
    if emit_c {
        let Some(program) = front_end(&src, opts.test, false) else { return 1 };
        let c = timings::time("codegen", || codegen::generate(&program, &src.src, &codegen::Options { release: release && !checked, test: opts.test, lines: debug_info, dev: false, android_app: false, mark_places: false }));
        let path = out.unwrap_or_else(|| format!("{}.c", stem));
        if path == "-" {
            print!("{}", c);
        } else if let Err(e) = make_parent(Path::new(&path)).and_then(|_| std::fs::write(&path, c)) {
            ui::error(&format!("cannot write {}: {}", path, e));
            return 2;
        }
        return 0;
    }
    if app_bundle && toolchain::target_os(&opts) == "android" {
        return build_apk(&src, &project, &stem, out, &ship, &mut opts);
    }
    if app_bundle && toolchain::target_os(&opts) == "ios" {
        return build_ios_app(&src, &project, &stem, out, &ship, &mut opts);
    }
    if app_bundle {
        return build_app(&src, &project, &stem, out, &ship, &mut opts);
    }
    let out = PathBuf::from(out.unwrap_or(stem));
    if let Err(e) = make_parent(&out) {
        ui::error(&format!("cannot write {}: {}", out.display(), e));
        return 2;
    }
    if build_to(&src, &out, &opts) {
        0
    } else {
        1
    }
}

/// `uni build --app --sign ID --dmg --notarize`: what is done to the bundle after it is built.
#[derive(Default)]
struct Ship {
    sign: Option<String>,
    dmg: bool,
    notarize: bool,
}

/// A step of `uni build --app` done: `✓ Signed Activity.app` on a terminal, a plain line through
/// a pipe, since what is shipped is said either way.
fn shipped(message: &str) {
    if ui::fancy(ui::Stream::Err) {
        ui::done(message);
    } else {
        let mut c = message.chars();
        let lower = c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default();
        eprintln!("{}", lower);
    }
}

/// `uni build --app`: the program, built into a macOS application bundle at `out` (by
/// default `NAME.app`) that `app::finish` completes from the `[app]` table of `uni.toml`; then,
/// on a Mac, signed, put in a disk image and notarized as `ship` says.
fn build_app(src: &Loaded, project: &Path, stem: &str, out: Option<String>, ship: &Ship, opts: &mut BuildOptions) -> i32 {
    let fail = |e: &str| {
        ui::error(e);
        1
    };
    let app = match app::read(project, stem, "macos") {
        Ok(app) => app,
        Err(e) => {
            ui::error(&e);
            return 2;
        }
    };
    let out = PathBuf::from(out.unwrap_or_else(|| format!("{}.app", app.name)));
    if out.extension().is_none_or(|e| e != "app") {
        ui::error(&format!("an app bundle's name ends in `.app`: `-o {}.app`", out.display()));
        return 2;
    }
    if out.exists() && !out.join("Contents").is_dir() {
        ui::error(&format!("{} is there and is not an app bundle; it is left as it is", out.display()));
        return 2;
    }
    // What can go wrong before anything is built is said first.
    let signing = app::Signing::of(&app, ship.sign.as_deref());
    let on_mac = cfg!(target_os = "macos");
    if !on_mac && (ship.sign.is_some() || ship.dmg || ship.notarize) {
        let flag = if ship.sign.is_some() { "--sign" } else if ship.dmg { "--dmg" } else { "--notarize" };
        ui::error(&format!("`{}` needs a Mac: codesign, hdiutil and notarytool are macOS's", flag));
        return 2;
    }
    let notary = if ship.notarize {
        if signing.ad_hoc() {
            ui::error("notarizing needs a Developer ID signature: `--sign \"Developer ID Application: NAME (TEAM)\"`, or `sign` in [app.macos]");
            return 2;
        }
        if !signing.hardened {
            ui::error("notarizing needs the hardened runtime, which `hardened_runtime = false` in [app.macos] turns off");
            return 2;
        }
        match app::NotaryAuth::find(&app, |k| std::env::var(k).ok().filter(|v| !v.is_empty())) {
            Ok(a) => Some(a),
            Err(e) => {
                ui::error(&e);
                return 2;
            }
        }
    } else {
        None
    };
    if signing.hardened && !signing.ad_hoc() {
        hardened_warning(src, &signing);
    }
    let icon = match app::icon(&app) {
        Ok(icon) => icon,
        Err(e) => {
            ui::error(&e);
            return 2;
        }
    };
    if let Some(i) = icon.as_ref().filter(|i| i.size < 1024) {
        ui::warning(&format!("the icon is {} by {} pixels: macOS shows icons up to 1024 by 1024, so it will look soft where they are large; give a 1024 by 1024 PNG", i.size, i.size));
    }
    opts.app_args = app.args.clone();
    app::prepare(&app, &out);
    let exe = app::executable(&app, &out);
    if let Err(e) = make_parent(&exe) {
        ui::error(&format!("cannot write {}: {}", out.display(), e));
        return 2;
    }
    if !build_shown(src, &exe, &out, opts) {
        return 1;
    }
    if let Err(e) = app::finish(&app, &out, icon.as_ref()) {
        return fail(&e);
    }
    app::move_debug_info(&app, &out);
    if !on_mac {
        ui::warning(&format!("{} is not signed: codesign runs only on macOS; sign it there before giving it to anyone", out.display()));
        return 0;
    }
    if let Err(e) = app::sign(&signing, &out) {
        return fail(&e);
    }
    let how = if signing.ad_hoc() { "ad-hoc".to_string() } else { format!("as {}{}", signing.identity, if signing.hardened { ", hardened runtime" } else { "" }) };
    shipped(&format!("Signed {} ({})", out.display(), how));
    let dmg = if ship.dmg {
        let dmg = match app::make_dmg(&app, &out) {
            Ok(d) => d,
            Err(e) => return fail(&e),
        };
        if !signing.ad_hoc() {
            if let Err(e) = app::sign(&signing, &dmg) {
                return fail(&e);
            }
        }
        let size = std::fs::metadata(&dmg).map(|m| ui::size(m.len())).unwrap_or_default();
        shipped(&format!("Made {} ({})", dmg.display(), size));
        Some(dmg)
    } else {
        None
    };
    if let Some(auth) = &notary {
        if ui::fancy(ui::Stream::Err) {
            eprintln!("  Notarizing: sending {} to Apple and waiting, usually a few minutes", dmg.as_deref().unwrap_or(&out).display());
        }
        if let Err(e) = app::notarize(&out, dmg.as_deref(), auth) {
            return fail(&e);
        }
        shipped(&format!("Notarized and stapled {}", dmg.as_deref().unwrap_or(&out).display()));
    }
    0
}

/// `uni build --app --target aarch64-apple-ios-sim`: the program in an app for iOS's simulator
/// at `out` (by default `NAME.app`), a flat bundle of the executable and its `Info.plist`
/// (`app::ios_info_plist`), from `uni.toml`'s `[app]`, signed ad hoc on a Mac, for `xcrun simctl
/// install`. An app for a phone needs the phone, which its signing names: `uni run --ios` makes
/// that one.
fn build_ios_app(src: &Loaded, project: &Path, stem: &str, out: Option<String>, ship: &Ship, opts: &mut BuildOptions) -> i32 {
    let simulator = opts.cc.as_ref().and_then(|c| c.target.as_deref()).and_then(|t| toolchain::parse_target(t).ok()).is_some_and(|t| t.abi == "sim");
    if !simulator {
        ui::error("`uni build --app` packages for iOS's simulator: an app for a phone is signed for that phone, so `uni run --ios` builds it, signs it, installs it and opens it there; build with `--target aarch64-apple-ios-sim` (or `x86_64-apple-ios-sim` on an Intel Mac)");
        return 2;
    }
    if ship.sign.is_some() || ship.dmg || ship.notarize {
        ui::error("`--sign`, `--dmg` and `--notarize` are for macOS apps; an app for iOS's simulator is signed ad hoc");
        return 2;
    }
    match make_ios_app(src, project, stem, out, None, opts, None) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// An iOS app bundle at `out`, or in `dir` under the app's name: for the simulator, signed ad
/// hoc, or for the phone `phone` (a UDID), with a provisioning profile and its team's
/// certificate (`provision.rs`). Its path, the app, and the id it was signed with; the status
/// to exit with when it failed, which has been said.
fn make_ios_app(src: &Loaded, project: &Path, stem: &str, out: Option<String>, dir: Option<&Path>, opts: &mut BuildOptions, phone: Option<&str>) -> Result<(PathBuf, app::App, String), i32> {
    let app = app::read(project, stem, "ios").map_err(|e| {
        ui::error(&e);
        2
    })?;
    let out = match (out, dir) {
        (Some(o), _) => PathBuf::from(o),
        (None, Some(d)) => d.join(format!("{}.app", app.name)),
        (None, None) => PathBuf::from(format!("{}.app", app.name)),
    };
    if out.extension().is_none_or(|e| e != "app") {
        ui::error(&format!("an app bundle's name ends in `.app`: `-o {}.app`", out.display()));
        return Err(2);
    }
    // In `dir`, Uni's own cache, what is there is an earlier build's, even one that failed.
    if dir.is_none() && out.exists() && !out.join("Info.plist").is_file() {
        ui::error(&format!("{} is there and is not an iOS app bundle; it is left as it is", out.display()));
        return Err(2);
    }
    opts.app_args = app.args.clone();
    let icons = app::ios_icon(&app).map_err(|e| {
        ui::error(&e);
        2
    })?;
    if app::ios_icon_is_clear(&app) {
        ui::warning("the app's icon has transparent parts, which an iPhone shows black: give it a square image that is opaque to its corners, which iOS rounds itself");
    }
    // Only Xcode makes the catalogue, and only the App Store asks for it.
    let catalogue = if cfg!(target_os = "macos") {
        app::ios_catalogue(&app).unwrap_or_else(|e| {
            ui::warning(&format!("the app's icon is in the bundle as files alone, which iOS shows and the App Store refuses: {}", e));
            None
        })
    } else {
        None
    };
    let icon = match (icons.is_empty(), &catalogue) {
        (true, _) => app::IosIcon::None,
        (false, None) => app::IosIcon::Files,
        (false, Some(_)) => app::IosIcon::Catalogue,
    };
    let privacy = match &app.ios.privacy {
        Some(p) => Some(std::fs::read(p).map_err(|e| {
            ui::error(&format!("cannot read {}: {}", p.display(), e));
            2
        })?),
        None => None,
    };
    let exe = out.join(&app.name);
    if let Err(e) = std::fs::create_dir_all(&out) {
        ui::error(&format!("cannot write {}: {}", out.display(), e));
        return Err(2);
    }
    if phone.is_none() {
        // Named by what they say, so that a build with other entitlements has another key.
        let text = app::ios_simulated_entitlements(&app.id);
        let file = cache::dir().join("entitlements").join(format!("{}.xcent", cache::hash(&[&text])));
        if let Err(e) = std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).and_then(|_| std::fs::write(&file, &text)) {
            ui::error(&format!("cannot write {}: {}", file.display(), e));
            return Err(1);
        }
        opts.link_args = ["-sectcreate", "__TEXT", "__entitlements"].iter().map(|a| a.to_string()).chain([file.display().to_string()]).flat_map(|a| ["-Xlinker".to_string(), a]).collect();
    }
    // An app in Uni's cache is named without the cache's folder.
    let shown = if dir.is_some() { PathBuf::from(out.file_name().unwrap_or_default()) } else { out.clone() };
    if !build_shown(src, &exe, &shown, opts) {
        return Err(1);
    }
    let plist = out.join("Info.plist");
    let write_plist = |id: &str| -> Result<(), String> {
        let mut with_id = app.clone();
        with_id.id = id.to_string();
        std::fs::write(&plist, app::ios_info_plist(&with_id, phone.is_none(), icon)).map_err(|e| format!("cannot write {}: {}", plist.display(), e))
    };
    if let Err(e) = write_plist(&app.id) {
        ui::error(&e);
        return Err(1);
    }
    let mut files: Vec<(&str, Option<&Vec<u8>>)> = app::IOS_ICONS.iter().map(|(name, _)| (*name, icons.iter().find(|i| i.0 == *name).map(|i| &i.1))).collect();
    files.push(("Assets.car", catalogue.as_ref()));
    files.push(("PrivacyInfo.xcprivacy", privacy.as_ref()));
    for (name, bytes) in files {
        // One left by a build that had it goes when the app no longer does.
        let file = out.join(name);
        let wrote = match bytes {
            Some(bytes) => std::fs::write(&file, bytes),
            None => std::fs::remove_file(&file).or(Ok(())),
        };
        if let Err(e) = wrote {
            ui::error(&format!("cannot write {}: {}", file.display(), e));
            return Err(1);
        }
    }
    if !cfg!(target_os = "macos") {
        ui::warning(&format!("{} is not signed: codesign runs only on macOS, and the simulator wants a signature, even an ad-hoc one", out.display()));
        return Ok((out, app.clone(), app.id.clone()));
    }
    if let Some(udid) = phone {
        // A profile left by an earlier build would be signed over; it is chosen afresh.
        let _ = std::fs::remove_file(out.join("embedded.mobileprovision"));
        let signed = provision::sign_for_device(&app, &out, udid, |teams| ask_team(teams), write_plist).map_err(|e| {
            ui::error(&e);
            1
        })?;
        if signed.made {
            ui::done(&format!("Made the provisioning profile {} with Xcode", signed.profile));
        }
        if !app.id_given && signed.made {
            ui::warned(&format!("{} is signed as {}, an id of team {}; give it one with `id` under [app] in uni.toml", app.name, signed.id, signed.team));
        }
        shipped(&format!("Signed {} for the phone as {}", shown.display(), signed.identity));
        return Ok((out, app, signed.id));
    }
    let signing = app::Signing { identity: app::AD_HOC.to_string(), hardened: false, entitlements: None };
    if let Err(e) = app::sign(&signing, &out) {
        ui::error(&e);
        return Err(1);
    }
    if dir.is_none() {
        shipped(&format!("Signed {} (ad-hoc) for iOS's simulator: xcrun simctl install booted {}", out.display(), out.display()));
    }
    let id = app.id.clone();
    Ok((out, app, id))
}

/// A person's choice of the team to sign with, asked on the terminal.
fn ask_team(teams: &[(String, String)]) -> Option<String> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return None;
    }
    let p = ui::Paint::of(ui::Stream::Err);
    eprintln!("{}", p.bold("Which Apple team signs the app?"));
    for (i, (id, name)) in teams.iter().enumerate() {
        eprintln!("  {} {}{}", p.bold_cyan(&format!("{})", i + 1)), id, if name.is_empty() { String::new() } else { format!(" {}", p.dim(name)) });
    }
    loop {
        eprint!("{} ", p.dim(&format!("1-{}:", teams.len())));
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).ok()? == 0 {
            return None;
        }
        if let Ok(n) = line.trim().parse::<usize>() {
            if (1..=teams.len()).contains(&n) {
                let team = teams[n - 1].0.clone();
                eprintln!("{}", p.dim(&format!("To skip this question, put `team = \"{}\"` under [app.ios] in uni.toml.", team)));
                return Some(team);
            }
        }
    }
}

/// `uni build --app --target android`: the program, built as a library for Android's
/// NativeActivity, in an APK at `out` (by default `NAME.apk`) that `apk::package` makes with
/// the Android SDK's tools, from the `[app]` and `[app.android]` tables of `uni.toml`.
fn build_apk(src: &Loaded, project: &Path, stem: &str, out: Option<String>, ship: &Ship, opts: &mut BuildOptions) -> i32 {
    match make_apk(src, project, stem, out, None, ship, opts) {
        Ok(_) => 0,
        Err(code) => code,
    }
}

/// An APK at `out`, or in `dir` under the app's name; its path and the app, or the status to
/// exit with when it failed, which has been said.
fn make_apk(src: &Loaded, project: &Path, stem: &str, out: Option<String>, dir: Option<&Path>, ship: &Ship, opts: &mut BuildOptions) -> Result<(PathBuf, app::App), i32> {
    let refuse = |e: &str| {
        ui::error(e);
        Err(2)
    };
    let app = match app::read(project, stem, "android") {
        Ok(app) => app,
        Err(e) => return refuse(&e),
    };
    if ship.sign.is_some() || ship.dmg || ship.notarize {
        let flag = if ship.sign.is_some() { "--sign" } else if ship.dmg { "--dmg" } else { "--notarize" };
        return refuse(&format!("`{}` is for macOS apps; an APK is signed with the debug key, or with `keystore` in [app.android]", flag));
    }
    if opts.static_link {
        return refuse("an Android app's program is a library that Android loads, so `--app` does not go with `--static`");
    }
    let out = match (out, dir) {
        (Some(o), _) => PathBuf::from(o),
        (None, Some(d)) => d.join(format!("{}.apk", app.name)),
        (None, None) => PathBuf::from(format!("{}.apk", app.name)),
    };
    if out.extension().is_none_or(|e| e != "apk") {
        return refuse(&format!("an Android app's name ends in `.apk`: `-o {}.apk`", out.display()));
    }
    if out.is_dir() {
        return refuse(&format!("{} is a folder; it is left as it is", out.display()));
    }
    let target = match toolchain::parse_target(opts.target.as_deref().unwrap_or("android")) {
        Ok(t) => t,
        Err(e) => return refuse(&e),
    };
    let Some(abi) = apk::abi(&target.arch) else {
        return refuse(&format!("an APK holds programs for aarch64 and x86_64, not {}", target.arch));
    };
    // What can go wrong before anything is built is said first.
    let env = |k: &str| std::env::var(k).ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let ndk = toolchain::android_ndk(env, home.clone()).ok();
    let sdk = match apk::find_sdk(env, home.clone(), ndk.as_deref()) {
        Ok(s) => s,
        Err(e) => return refuse(&e),
    };
    let java = match apk::java_bin(env, home.clone()) {
        Ok(j) => j,
        Err(e) => return refuse(&e),
    };
    let signing = match apk::Signing::of(&app, env, home) {
        Ok(s) => s,
        Err(e) => return refuse(&e),
    };
    if let Err(e) = apk::resources(&app) {
        return refuse(&e);
    }
    if !sdk.aligns_16k() {
        ui::warning(&format!("the newest build tools here, {}, align the program to 4 KB pages only: phones with 16 KB pages cannot load it, and Google Play refuses it; install build tools 35 or later with Android Studio's SDK Manager", sdk.build_tools.display()));
    }
    if let Some((path, size, want)) = apk::small_icon(&app) {
        ui::warning(&format!("the icon {} is {} by {} pixels: the largest Android screens show it at {} by {}, so it will look soft there", path.display(), size, size, want, want));
    }
    opts.app_args = app.args.clone();
    opts.android_app = Some(app.name.clone());
    assets::set_in_apk(true);
    let work = scratch_dir();
    let library = work.join("libmain.so");
    let shown = if dir.is_some() { PathBuf::from(out.file_name().unwrap_or_default()) } else { out.clone() };
    let result = if build_shown(src, &library, &shown, opts) {
        let parts = apk::Parts { app: &app, sdk: &sdk, java: &java, signing: &signing, library: &library, abi, api: target.api, root: project, work: &work.join("apk") };
        apk::package(&parts, &out).map(Some)
    } else {
        Ok(None)
    };
    let _ = std::fs::remove_dir_all(&work);
    match result {
        Ok(Some(())) => {
            let size = std::fs::metadata(&out).map(|m| ui::size(m.len())).unwrap_or_default();
            shipped(&format!("Made {} for Android {} and later on {}, signed {} ({})", shown.display(), toolchain::android_version(target.api), abi, signing.describe(), size));
            Ok((out, app))
        }
        Ok(None) => Err(1),
        Err(e) => {
            ui::error(&e);
            Err(1)
        }
    }
}

/// With the hardened runtime macOS loads only libraries signed by Apple or by the app's own
/// team, so the ones the runtime loads when asked (OpenSSL, zlib, SQLite from Homebrew) will
/// not load unless the entitlements allow it.
fn hardened_warning(l: &Loaded, signing: &app::Signing) {
    let allowed = signing.entitlements.as_ref().and_then(|e| std::fs::read_to_string(e).ok()).is_some_and(|t| t.contains("com.apple.security.cs.disable-library-validation"));
    if allowed {
        return;
    }
    let used: Vec<String> = l.mods.iter().filter(|m| m.root.as_os_str() == "<std>").map(|m| m.name.clone()).collect();
    let needs = toolchain::dlopen_needs(&used);
    if let Some((last, rest)) = needs.split_last() {
        let list = if rest.is_empty() { last.to_string() } else { format!("{} and {}", rest.join(", "), last) };
        ui::warning(&format!("with the hardened runtime, macOS loads only libraries signed by Apple or by this app's team, so {} will not load from Homebrew; add the com.apple.security.cs.disable-library-validation entitlement, or ship them in the app, signed with it", list));
    }
}

/// `uni build -o dist/app` makes `dist` when it is not there.
fn make_parent(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => std::fs::create_dir_all(dir),
        _ => Ok(()),
    }
}
