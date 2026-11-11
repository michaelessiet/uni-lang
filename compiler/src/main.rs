//! `uni`: the Uni compiler. Uni source goes in, C comes out, and the system C compiler builds it.

mod ast;
mod check;
mod cimport;
mod codegen;
mod diag;
mod exhaust;
mod ir;
mod lexer;
mod modules;
mod mono;
mod moves;
mod parser;
mod source;
mod types;

use std::path::{Path, PathBuf};
use std::process::{exit, Command};

use source::Source;

const USAGE: &str = "usage:
  uni run FILE.uni [ARGS...]                       build in debug mode and run
                                                   (a folder means its main.uni)
  uni build FILE.uni [--release] [--cpu native] [-o PATH] [--emit-c]
                                                   build an executable (or write the C with --emit-c)
  uni check FILE.uni [--json]                      report errors without building
  uni test FILE.uni                                run every `test` block
  uni --version";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{}", USAGE);
        exit(2);
    };
    let rest = &args[1..];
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
            println!("{}", USAGE);
            0
        }
        "fmt" | "fix" | "explain" => {
            eprintln!("uni {}: not available yet; it comes with the tooling milestone", cmd);
            2
        }
        other => {
            eprintln!("uni: unknown command `{}`\n{}", other, USAGE);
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
    let path = entry_path(path);
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let (src, mods, diags) = modules::load(&path, text);
            Loaded { src, mods, diags }
        }
        Err(e) => {
            eprintln!("uni: cannot read {}: {}", path, e);
            exit(2);
        }
    }
}

/// Parses and checks a program. On errors, prints them (as text or JSON) and returns None.
fn front_end(l: &Loaded, test_mode: bool, json: bool) -> Option<ir::Program> {
    let src = &l.src;
    let diags = if !l.diags.is_empty() {
        let mut d = l.diags.clone();
        diag::normalize(&mut d);
        d
    } else {
        let (p, diags) = check::Checker::new(src).run_modules(&l.mods, test_mode);
        if let Some(p) = p {
            return Some(mono::monomorphize(p));
        }
        diags
    };
    if json {
        for d in &diags {
            println!("{}", diag::render_json(src, d));
        }
    } else {
        let texts: Vec<String> = diags.iter().map(|d| diag::render_text(src, d)).collect();
        eprint!("{}", texts.join("\n"));
    }
    None
}

fn cmd_check(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let Some(file) = args.iter().find(|a| !a.starts_with("--")) else {
        eprintln!("{}", USAGE);
        return 2;
    };
    let src = load(file);
    // Test blocks are checked too; `main` is required unless the file has tests.
    match front_end(&src, false, json) {
        Some(_) => 0,
        None => 1,
    }
}

fn c_compiler() -> String {
    if let Ok(cc) = std::env::var("UNI_CC") {
        return cc;
    }
    for cc in ["clang", "cc", "gcc"] {
        if Command::new(cc).arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
            return cc.to_string();
        }
    }
    "cc".to_string()
}

struct BuildOptions {
    release: bool,
    cpu_native: bool,
    test: bool,
}

fn compile_c(c_code: &str, out: &Path, opts: &BuildOptions, extra: &[String]) -> bool {
    let dir = scratch_dir();
    let c_path = dir.join("program.c");
    if let Err(e) = std::fs::write(&c_path, c_code) {
        eprintln!("uni: cannot write {}: {}", c_path.display(), e);
        return false;
    }
    let mut cmd = Command::new(c_compiler());
    if opts.release {
        cmd.args(["-O3", "-ffp-contract=off"]);
    } else {
        cmd.args(["-O0", "-g", "-ffp-contract=off"]);
    }
    if opts.cpu_native {
        if std::env::consts::ARCH == "aarch64" {
            cmd.arg("-mcpu=native");
        } else {
            cmd.arg("-march=native");
        }
    }
    cmd.args(["-std=gnu11", "-w", "-pthread"]);
    // Extra C compiler flags, for example sanitizers when testing the compiler itself.
    if let Ok(extra) = std::env::var("UNI_CFLAGS") {
        cmd.args(extra.split_whitespace());
    }
    cmd.arg(&c_path).arg("-o").arg(out).args(extra).arg("-lm");
    let result = cmd.output();
    let ok = match result {
        Ok(o) if o.status.success() => true,
        Ok(o) => {
            eprintln!("uni: internal error: the generated C did not compile. This is a compiler bug.");
            eprintln!("{}", String::from_utf8_lossy(&o.stderr));
            eprintln!("the generated C was kept at {}", c_path.display());
            return false;
        }
        Err(e) => {
            eprintln!("uni: cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", c_compiler(), e);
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

fn build_to(l: &Loaded, out: &Path, opts: &BuildOptions) -> bool {
    let src = &l.src;
    let Some(program) = front_end(l, opts.test, false) else { return false };
    let c = codegen::generate(&program, src, &codegen::Options { release: opts.release, test: opts.test });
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
    compile_c(&c, out, opts, &extra)
}

fn run_binary(path: &Path, args: &[String]) -> i32 {
    match Command::new(path).args(args).status() {
        Ok(s) => s.code().unwrap_or(101),
        Err(e) => {
            eprintln!("uni: cannot run {}: {}", path.display(), e);
            2
        }
    }
}

fn cmd_run(args: &[String]) -> i32 {
    let Some(file) = args.first() else {
        eprintln!("{}", USAGE);
        return 2;
    };
    let src = load(file);
    let dir = scratch_dir();
    let exe = dir.join("program");
    let ok = build_to(&src, &exe, &BuildOptions { release: false, cpu_native: false, test: false });
    let code = if ok { run_binary(&exe, &args[1..]) } else { 1 };
    let _ = std::fs::remove_dir_all(&dir);
    code
}

fn cmd_test(args: &[String]) -> i32 {
    let Some(file) = args.first() else {
        eprintln!("{}", USAGE);
        return 2;
    };
    let src = load(file);
    let dir = scratch_dir();
    let exe = dir.join("tests");
    let ok = build_to(&src, &exe, &BuildOptions { release: false, cpu_native: false, test: true });
    let code = if ok { run_binary(&exe, &[]) } else { 1 };
    let _ = std::fs::remove_dir_all(&dir);
    code
}

fn cmd_build(args: &[String]) -> i32 {
    let mut file = None;
    let mut out = None;
    let mut release = false;
    let mut cpu_native = false;
    let mut emit_c = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--release" => release = true,
            "--emit-c" => emit_c = true,
            "--cpu" => {
                i += 1;
                match args.get(i).map(|s| s.as_str()) {
                    Some("native") => cpu_native = true,
                    other => {
                        eprintln!("uni: `--cpu` takes `native`, found {:?}", other);
                        return 2;
                    }
                }
            }
            "-o" => {
                i += 1;
                out = args.get(i).cloned();
            }
            a if a.starts_with('-') => {
                eprintln!("uni: unknown option `{}`\n{}", a, USAGE);
                return 2;
            }
            a => file = Some(a.to_string()),
        }
        i += 1;
    }
    let Some(file) = file else {
        eprintln!("{}", USAGE);
        return 2;
    };
    let src = load(&file);
    let stem = Path::new(&entry_path(&file)).parent().filter(|_| Path::new(&file).is_dir()).and_then(|d| d.canonicalize().ok()).and_then(|d| d.file_name().map(|n| n.to_os_string())).map(|n| n.to_string_lossy().to_string()).or_else(|| Path::new(&file).file_stem().map(|s| s.to_string_lossy().to_string()));
    let stem = stem.unwrap_or_else(|| "a.out".into());
    if emit_c {
        let Some(program) = front_end(&src, false, false) else { return 1 };
        let c = codegen::generate(&program, &src.src, &codegen::Options { release, test: false });
        let path = out.unwrap_or_else(|| format!("{}.c", stem));
        if path == "-" {
            print!("{}", c);
        } else if let Err(e) = std::fs::write(&path, c) {
            eprintln!("uni: cannot write {}: {}", path, e);
            return 2;
        }
        return 0;
    }
    let out = PathBuf::from(out.unwrap_or(stem));
    if build_to(&src, &out, &BuildOptions { release, cpu_native, test: false }) {
        0
    } else {
        1
    }
}
