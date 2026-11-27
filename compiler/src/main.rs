//! `uni`: the Uni compiler. Uni source goes in, C comes out, and the system C compiler builds it.

mod ast;
mod cache;
mod check;
mod cimport;
mod codegen;
mod dev;
mod diag;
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
mod moves;
mod parser;
mod pkg;
mod sha256;
mod source;
mod toml;
mod typeargs;
mod types;
mod ui;
mod units;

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
    // Output into a pipe that was closed (`uni explain | head`) ends the program quietly,
    // as it does for other command-line tools.
    #[cfg(unix)]
    unsafe {
        signal(13, 0);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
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
    // Commands that change files stop at a flag they do not know, rather than ignore it.
    if matches!(cmd.as_str(), "fmt" | "fix") {
        let known: &[&str] = if cmd == "fmt" { &["--check"] } else { &[] };
        if let Some(bad) = rest.iter().find(|a| a.starts_with('-') && !known.contains(&a.as_str())) {
            ui::error(&format!("`uni {}` has no option `{}`; `uni help` lists the commands", cmd, bad));
            exit(2);
        }
    }
    let code = match cmd.as_str() {
        "run" => cmd_run(rest),
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "test" => cmd_test(rest),
        "--version" | "version" => {
            println!("uni {}", env!("CARGO_PKG_VERSION"));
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
    exit(code);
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
    if !l.diags.is_empty() {
        let mut d = l.diags.clone();
        diag::normalize(&mut d);
        return (None, d);
    }
    let (p, diags) = check::Checker::new(&l.src).run_modules(&l.mods, test_mode);
    (p.map(mono::monomorphize), diags)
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
    let paths = positional(args, &[]);
    // A program's `main` is not required: libraries and test files have none.
    let started = std::time::Instant::now();
    if paths.len() == 1 && !Path::new(&paths[0]).is_dir() {
        let src = load(&paths[0]);
        return match front_end(&src, true, json) {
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
    let mut seen = std::collections::HashSet::new();
    let mut texts = vec![];
    let paint = ui::Paint::of(ui::Stream::Err);
    let files = uni_files(&paths);
    for (file, root) in &files {
        let l = load_in(file, root.as_deref());
        for d in &checked(&l, true).1 {
            if d.warning && l.src.path_of(d.span.lo).starts_with("<std>") {
                continue;
            }
            let key = (l.src.path_of(d.span.lo).to_string(), d.span.lo - l.src.files[l.src.file_index(d.span.lo)].base as u32, d.code, d.message.clone());
            if seen.insert(key) {
                texts.push((if json { diag::render_json(&l.src, d) } else { diag::render(&l.src, d, &paint) }, d.warning));
            }
        }
    }
    if json {
        for t in &texts {
            println!("{}", t.0);
        }
    } else {
        print_diags(&texts);
    }
    if texts.iter().all(|t| t.1) {
        ui::done(&format!("No errors in {} {}", ui::plural(files.len(), "file"), paint.dim(&format!("({})", ui::duration(started.elapsed())))));
        0
    } else {
        1
    }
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
    for (file, root) in uni_files(&positional(args, &[])) {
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

#[derive(Default)]
struct BuildOptions {
    release: bool,
    cpu_native: bool,
    test: bool,
    /// `-g`: debug information for the generated C, for use with a C debugger.
    debug_info: bool,
    /// `--checked`: an optimised build that keeps every check of a debug build.
    checked: bool,
}

impl BuildOptions {
    /// Everything about the options that changes the executable, for the cache key.
    fn settings(&self) -> String {
        format!("release={} checked={} native={} test={} g={} cflags={}", self.release, self.checked, self.cpu_native, self.test, self.debug_info, std::env::var("UNI_CFLAGS").unwrap_or_default())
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
    let mut flags: Vec<String> = vec![];
    if opts.release {
        flags.extend(["-O3".into(), "-ffp-contract=off".into()]);
    } else {
        flags.extend(["-O0".into(), "-ffp-contract=off".into()]);
    }
    // Uni's own messages carry source positions already; `-g` is for stepping through the C.
    if opts.debug_info {
        flags.push("-g".into());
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
    // Extra C compiler flags, for example sanitizers when testing the compiler itself.
    if let Ok(extra) = std::env::var("UNI_CFLAGS") {
        flags.extend(extra.split_whitespace().map(|s| s.to_string()));
    }
    flags
}

/// On macOS the debug information is gathered into `out.dSYM` beside the executable. Clang
/// does this itself when it compiles and links in one step; otherwise `dsymutil` does.
fn gather_debug_info(out: &Path, opts: &BuildOptions) {
    if opts.debug_info && cfg!(target_os = "macos") {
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
    let mut cmd = Command::new(c_compiler());
    cmd.args(c_flags(opts));
    cmd.arg(&c_path).arg("-o").arg(out).args(extra).arg("-lm");
    let result = cmd.output();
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
            ui::error(&format!("cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", c_compiler(), e));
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

/// Builds a program, or finds it in the build cache. `None` when it has errors, which have
/// been printed.
fn build(l: &Loaded, opts: &BuildOptions) -> Option<Artifact> {
    let src = &l.src;
    // A C header's contents are not part of the key, so programs that import C are always built.
    let imports_c = l.mods.iter().any(|m| m.ast.items.iter().any(|i| matches!(i, ast::Item::Import(imp) if imp.c_header.is_some())));
    // On macOS the debug information of a `-g` build is a `.dSYM` folder beside the
    // executable, which the cache does not keep.
    let split_debug = opts.debug_info && cfg!(target_os = "macos");
    let key = if cache::enabled() && l.diags.is_empty() && !imports_c && !split_debug { Some(cache::key(src, &opts.settings(), &c_compiler())) } else { None };
    let started = std::time::Instant::now();
    if let Some(exe) = key.as_deref().and_then(cache::lookup) {
        return Some(Artifact { exe, fresh: true, scratch: None, took: started.elapsed() });
    }
    let program = front_end(l, opts.test, false)?;
    // The C compiler is the slow part; people get a spinner while it runs.
    let _spinner = ui::Spinner::start(&format!("Compiling {}", src.path));
    let copts = codegen::Options { release: opts.release && !opts.checked, test: opts.test, lines: opts.debug_info, dev: false };
    if objects::wanted(&program, opts) {
        // A debug build: a C file per Uni file, each compiled only when its C changed.
        let parts = codegen::generate_parts(&program, src, &copts);
        let build = |out: &Path| objects::build(&parts, &program, src, out, opts);
        if let Some((key, staged)) = key.as_deref().and_then(|k| Some((k, cache::staging(k)?))) {
            if !build(&staged) {
                let _ = std::fs::remove_file(&staged);
                return None;
            }
            if let Some(exe) = cache::store(&staged, key) {
                return Some(Artifact { exe, fresh: false, scratch: None, took: started.elapsed() });
            }
            let _ = std::fs::remove_file(&staged);
        }
        let dir = scratch_dir();
        let exe = dir.join("program");
        let ok = build(&exe);
        let artifact = Artifact { exe, fresh: false, scratch: Some(dir), took: started.elapsed() };
        return if ok { Some(artifact) } else { None };
    }
    let c = codegen::generate(&program, src, &copts);
    // `import c` headers are found beside the source file; `link` libraries come last.
    let mut extra = vec![];
    if !program.c_headers.is_empty() {
        let dir = Path::new(&src.path).parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new("."));
        let dir = dir.canonicalize().unwrap_or(dir.to_path_buf());
        extra.push(format!("-I{}", dir.display()));
    }
    for l in &program.c_links {
        extra.push(format!("-l{}", l));
    }
    if let Some((key, staged)) = key.as_deref().and_then(|k| Some((k, cache::staging(k)?))) {
        if !compile_c(&c, &staged, opts, &extra) {
            return None;
        }
        if let Some(exe) = cache::store(&staged, key) {
            return Some(Artifact { exe, fresh: false, scratch: None, took: started.elapsed() });
        }
        let _ = std::fs::remove_file(&staged);
    }
    let dir = scratch_dir();
    let exe = dir.join("program");
    let ok = compile_c(&c, &exe, opts, &extra);
    let artifact = Artifact { exe, fresh: false, scratch: Some(dir), took: started.elapsed() };
    if ok {
        Some(artifact)
    } else {
        None
    }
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
    let Some(a) = build(l, opts) else { return false };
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
    let mode = if opts.release { "release" } else { "debug" };
    let what = if a.fresh { format!("{} is up to date", p.bold(&out.display().to_string())) } else { format!("Built {} in {}", p.bold(&out.display().to_string()), ui::duration(a.took)) };
    ui::done(&format!("{} {}", what, p.dim(&format!("({}, {})", mode, size))));
    true
}

fn run_binary(path: &Path, args: &[String]) -> i32 {
    match Command::new(path).args(args).status() {
        Ok(s) => s.code().unwrap_or(101),
        Err(e) => {
            ui::error(&format!("cannot run {}: {}", path.display(), e));
            2
        }
    }
}

fn cmd_run(args: &[String]) -> i32 {
    // Options come before the file; everything after it goes to the program.
    let mut opts = BuildOptions::default();
    let mut at = 0;
    let mut watch = false;
    while let Some(a) = args.get(at).filter(|a| a.starts_with('-')) {
        match a.as_str() {
            "--release" => opts.release = true,
            "--checked" => opts.checked = true,
            "--watch" => watch = true,
            other => {
                ui::error(&format!("unknown option `{}` for `uni run`; it takes `--release`, `--checked` and `--watch` before the file", other));
                return 2;
            }
        }
        at += 1;
    }
    let Some(file) = args.get(at) else {
        ui::error("`uni run` needs a file or folder: uni run [--release] FILE [ARGS...]");
        return 2;
    };
    if watch {
        return dev::run_watch(file, &args[at + 1..], &opts);
    }
    let src = load(file);
    match build(&src, &opts) {
        Some(a) => run_binary(&a.exe, &args[at + 1..]),
        None => 1,
    }
}

fn cmd_test(args: &[String]) -> i32 {
    let filter = args.iter().position(|a| a == "--filter").and_then(|i| args.get(i + 1)).cloned();
    let paths = positional(args, &["--filter"]);
    let files = uni_files(&paths);
    let single = paths.len() == 1 && !Path::new(&paths[0]).is_dir();
    let opts = BuildOptions { test: true, ..Default::default() };
    // For people: a tick or a cross per test with its time, and a summary. Otherwise the plain
    // lines the specification gives.
    let pretty = ui::fancy(ui::Stream::Out);
    let p = ui::Paint::of(ui::Stream::Out);
    let started = std::time::Instant::now();
    if single && !pretty {
        let src = load(&files[0].0);
        return match build(&src, &opts) {
            Some(a) => run_tests(&a.exe, filter.as_deref(), TestStyle::Direct).2,
            None => 1,
        };
    }
    // Every file with tests, each built as the start of a program.
    let (mut passed, mut failed, mut broken, mut count) = (0, 0, 0, 0);
    for (file, root) in files {
        // Files whose tests the filter leaves out are not built or counted.
        let wanted = |l: &str| l.starts_with("test \"") && filter.as_deref().map(|f| l.contains(f)).unwrap_or(true);
        let has_tests = std::fs::read_to_string(&file).map(|t| t.lines().any(wanted)).unwrap_or(false);
        if !has_tests && !single {
            continue;
        }
        count += 1;
        if pretty {
            println!("{}", p.bold(&file));
        } else {
            println!("{}", file);
        }
        let src = load_in(&file, root.as_deref());
        let Some(a) = build(&src, &opts) else {
            broken += 1;
            continue;
        };
        let (ok, bad, _) = run_tests(&a.exe, filter.as_deref(), if pretty { TestStyle::Pretty } else { TestStyle::Quiet });
        passed += ok;
        failed += bad;
    }
    let files = if count == 1 { "1 file".to_string() } else { format!("{} files", count) };
    if pretty {
        let mut parts = vec![if passed > 0 { p.bold_green(&format!("{} passed", passed)) } else { p.dim("0 passed") }];
        parts.push(if failed > 0 { p.bold_red(&format!("{} failed", failed)) } else { p.dim("0 failed") });
        if broken > 0 {
            parts.push(p.bold_red(&format!("{} did not build", ui::plural(broken, "file"))));
        }
        println!("\n {}  {}", parts.join("  "), p.dim(&format!("{} · {}", files, ui::duration(started.elapsed()))));
    } else if broken > 0 {
        println!("{} passed, {} failed, {} file{} did not build (in {})", passed, failed, broken, if broken == 1 { "" } else { "s" }, files);
    } else {
        println!("{} passed, {} failed (in {})", passed, failed, files);
    }
    if failed > 0 || broken > 0 {
        1
    } else {
        0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum TestStyle {
    /// The test program writes straight to the terminal or pipe, its own total included.
    Direct,
    /// Its lines are passed on without the total, so one total can cover several files.
    Quiet,
    /// Its lines are shown again for people: `✓ name  1.2ms`.
    Pretty,
}

/// Runs a test binary. Returns the passed and failed counts and the exit status.
fn run_tests(exe: &Path, filter: Option<&str>, style: TestStyle) -> (usize, usize, i32) {
    use std::io::BufRead;
    let mut cmd = Command::new(exe);
    if let Some(f) = filter {
        cmd.env("UNI_TEST_FILTER", f);
    }
    if style == TestStyle::Direct {
        return match cmd.status() {
            Ok(s) => (0, 0, s.code().unwrap_or(101)),
            Err(e) => {
                ui::error(&format!("cannot run {}: {}", exe.display(), e));
                (0, 0, 2)
            }
        };
    }
    if style == TestStyle::Pretty {
        cmd.env("UNI_TEST_TIMES", "1");
    }
    cmd.stdout(std::process::Stdio::piped());
    let Ok(mut child) = cmd.spawn() else { return (0, 0, 2) };
    let p = ui::Paint::of(ui::Stream::Out);
    let (mut passed, mut failed) = (0, 0);
    // Lines are shown as they arrive, so a slow test is seen while it runs.
    for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
        let result = line.strip_prefix("ok      ").map(|r| (true, r)).or_else(|| line.strip_prefix("FAILED  ").map(|r| (false, r)));
        match result {
            Some((ok, _)) if ok => passed += 1,
            Some(_) => failed += 1,
            None if line.ends_with(" failed") && line.contains(" passed, ") => continue,
            None => {}
        }
        match (style, result) {
            (TestStyle::Pretty, Some((ok, rest))) => {
                let (name, micros) = match rest.rsplit_once('\t') {
                    Some((n, t)) => (n, t.parse::<u64>().ok()),
                    None => (rest, None),
                };
                let time = micros.map(|us| p.dim(&format!("  {}", ui::duration(std::time::Duration::from_micros(us))))).unwrap_or_default();
                if ok {
                    println!("  {} {}{}", p.bold_green("✓"), name, time);
                } else {
                    println!("  {} {}{}", p.bold_red("✗"), p.red(name), time);
                }
            }
            _ => println!("{}", line),
        }
    }
    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(101);
    (passed, failed, code)
}

fn cmd_build(args: &[String]) -> i32 {
    let mut file = None;
    let mut out = None;
    let mut release = false;
    let mut cpu_native = false;
    let mut emit_c = false;
    let mut debug_info = false;
    let mut checked = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--release" => release = true,
            "--checked" => checked = true,
            "-g" => debug_info = true,
            "--emit-c" => emit_c = true,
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
            a if a.starts_with('-') => {
                ui::error(&format!("unknown option `{}` for `uni build`; `uni help` lists the options", a));
                return 2;
            }
            a => file = Some(a.to_string()),
        }
        i += 1;
    }
    let Some(file) = file else {
        ui::error("`uni build` needs a file or folder: uni build FILE [--release] [-o PATH]");
        return 2;
    };
    let src = load(&file);
    let stem = Path::new(&entry_path(&file)).parent().filter(|_| Path::new(&file).is_dir()).and_then(|d| d.canonicalize().ok()).and_then(|d| d.file_name().map(|n| n.to_os_string())).map(|n| n.to_string_lossy().to_string()).or_else(|| Path::new(&file).file_stem().map(|s| s.to_string_lossy().to_string()));
    let stem = stem.unwrap_or_else(|| "a.out".into());
    if emit_c {
        let Some(program) = front_end(&src, false, false) else { return 1 };
        let c = codegen::generate(&program, &src.src, &codegen::Options { release: release && !checked, test: false, lines: debug_info, dev: false });
        let path = out.unwrap_or_else(|| format!("{}.c", stem));
        if path == "-" {
            print!("{}", c);
        } else if let Err(e) = std::fs::write(&path, c) {
            ui::error(&format!("cannot write {}: {}", path, e));
            return 2;
        }
        return 0;
    }
    let out = PathBuf::from(out.unwrap_or(stem));
    if build_to(&src, &out, &BuildOptions { release, cpu_native, test: false, debug_info, checked }) {
        0
    } else {
        1
    }
}
