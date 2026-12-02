//! Which C compiler builds a program when the usual one will not do: with sanitizers
//! (`--sanitize`), as a static executable (`--static`), or for another machine (`--target`).
//!
//! Each choice is tried once with a small C program before the real build, so a missing
//! library or cross compiler is reported by name rather than as a failed C compile. A choice
//! that worked is remembered in the build cache (`probes/`), keyed by the compiler's identity
//! and flags.

use std::path::Path;
use std::process::Command;

use crate::{cache, ui, BuildOptions};

/// The sanitizers `--sanitize` takes, in the order they are written in flags.
pub const SANITIZERS: &[&str] = &["address", "undefined", "thread", "leak"];

/// A C compiler chosen for a build.
#[derive(Clone, Debug)]
pub struct Cc {
    /// The command, such as `musl-gcc`, `aarch64-linux-gnu-gcc` or `zig`.
    pub program: String,
    /// Arguments that come before every other: `cc -target aarch64-linux-gnu` for zig,
    /// `--target=... --sysroot=...` for clang.
    pub args: Vec<String>,
    /// The operating system the executable runs on: `linux` or `macos`.
    pub os: &'static str,
    /// The target triple, when the executable is for another machine.
    pub target: Option<String>,
}

impl Cc {
    /// The command line as people would type it, for messages.
    pub fn shown(&self) -> String {
        let mut parts = vec![self.program.clone()];
        parts.extend(self.args.iter().cloned());
        parts.join(" ")
    }
}

/// The operating system `uni` itself runs on.
pub fn host_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    }
}

/// The operating system a build's executable runs on.
pub fn target_os(opts: &BuildOptions) -> &'static str {
    opts.cc.as_ref().map(|c| c.os).unwrap_or_else(host_os)
}

/// Reads `--sanitize=LIST`: names separated by commas, `asan`, `ubsan`, `tsan` and `lsan`
/// accepted too. The result is in the order of `SANITIZERS`, without repeats.
pub fn parse_sanitize(text: &str) -> Result<Vec<String>, String> {
    let mut found = vec![];
    for name in text.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let name = match name {
            "asan" => "address",
            "ubsan" => "undefined",
            "tsan" => "thread",
            "lsan" => "leak",
            n => n,
        };
        if !SANITIZERS.contains(&name) {
            return Err(format!("`--sanitize` takes address, undefined, thread and leak, separated by commas; found `{}`", name));
        }
        found.push(name);
    }
    if found.is_empty() {
        return Err("`--sanitize` needs at least one of address, undefined, thread and leak, as in `--sanitize=address,undefined`".into());
    }
    if found.contains(&"thread") && (found.contains(&"address") || found.contains(&"leak")) {
        return Err("`--sanitize=thread` cannot be combined with `address` or `leak` in one build; build once with each".into());
    }
    Ok(SANITIZERS.iter().filter(|s| found.contains(s)).map(|s| s.to_string()).collect())
}

/// A machine to build for, from a triple such as `aarch64-linux-gnu`,
/// `x86_64-unknown-linux-musl` or `aarch64-apple-darwin`.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub triple: String,
    /// `x86_64`, `aarch64` or `riscv64`.
    pub arch: String,
    pub os: &'static str,
    /// `gnu` or `musl` on Linux; empty on macOS.
    pub abi: String,
}

impl Target {
    /// Whether this is the machine `uni` runs on, so the usual C compiler builds for it.
    fn is_host(&self) -> bool {
        let host_abi = if cfg!(target_os = "linux") { if cfg!(target_env = "musl") { "musl" } else { "gnu" } } else { "" };
        self.arch == std::env::consts::ARCH && self.os == host_os() && self.abi == host_abi
    }

    /// The triple as zig names it: `aarch64-linux-gnu`, `x86_64-macos`.
    fn zig(&self) -> String {
        match self.os {
            "macos" => format!("{}-macos", self.arch),
            _ => format!("{}-linux-{}", self.arch, self.abi),
        }
    }
}

pub fn parse_target(triple: &str) -> Result<Target, String> {
    let lower = triple.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('-').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return Err(format!("`{}` is not a target triple; write one such as aarch64-linux-gnu, x86_64-linux-musl or aarch64-apple-darwin", triple));
    }
    let has = |w: &str| parts[1..].iter().any(|p| p.starts_with(w));
    if has("windows") || has("mingw") || has("w64") || has("msvc") || has("cygwin") || has("win32") {
        return Err(format!(
            "Uni cannot build for Windows (`{}`) yet: its runtime uses POSIX threads, sockets, processes and `dlopen`, and has no Windows code. Build for Linux and run the program under WSL",
            triple
        ));
    }
    let arch = match parts[0] {
        "arm64" | "aarch64" => "aarch64",
        "x86_64" | "amd64" | "x64" => "x86_64",
        "riscv64" | "riscv64gc" => "riscv64",
        other => {
            return Err(format!("Uni does not build for `{}` machines; it builds for x86_64, aarch64 and riscv64 (64-bit) ones", other));
        }
    };
    let (os, abi) = if has("android") {
        return Err(format!("Uni cannot build for Android (`{}`) yet", triple));
    } else if has("linux") {
        let abi = parts.last().copied().filter(|a| a.starts_with("musl") || a.starts_with("gnu")).map(|a| if a.starts_with("musl") { "musl" } else { "gnu" }).unwrap_or("gnu");
        ("linux", abi)
    } else if has("darwin") || has("macos") || has("apple") {
        if has("ios") || has("tvos") || has("watchos") || has("visionos") {
            return Err(format!("Uni cannot build for `{}`: of Apple's systems it builds only for macOS", triple));
        }
        if arch == "riscv64" {
            return Err(format!("`{}` is not a macOS machine; macOS runs on x86_64 and aarch64 (arm64)", triple));
        }
        ("macos", "")
    } else {
        return Err(format!("Uni does not build for `{}`: its runtime supports Linux and macOS, so the triple must name one (as in aarch64-linux-gnu or aarch64-apple-darwin)", triple));
    };
    Ok(Target { triple: triple.to_string(), arch: arch.into(), os, abi: abi.into() })
}

/// Chooses the C compiler for `--sanitize`, `--static` and `--target`, checks it can build a
/// program, and fills in `opts.cc`. Without those flags the usual compiler is kept.
pub fn resolve(opts: &mut BuildOptions) -> Result<(), String> {
    if !opts.sanitize.is_empty() && opts.target.is_some() {
        return Err("`--sanitize` builds a program to run on this machine, so it cannot be combined with `--target`".into());
    }
    if !opts.sanitize.is_empty() && opts.static_link {
        return Err("sanitizers need their runtime libraries linked dynamically, so `--sanitize` cannot be combined with `--static`".into());
    }
    if opts.profile && opts.strip {
        return Err("`--strip` removes the symbols `--profile` keeps; use one or the other".into());
    }
    let target = match &opts.target {
        Some(t) => Some(parse_target(t)?),
        None => None,
    };
    // A musl target is a static one, as Rust and zig make it.
    if target.as_ref().is_some_and(|t| t.abi == "musl") {
        opts.static_link = true;
    }
    let os = target.as_ref().map(|t| t.os).unwrap_or_else(host_os);
    if opts.static_link && os == "macos" {
        return Err("macOS has no fully static executables: Apple supports only programs linked against its system library. Build without `--static`".into());
    }
    if !opts.sanitize.is_empty() {
        opts.cc = Some(sanitizer_cc(&opts.sanitize)?);
        return Ok(());
    }
    // `--target` naming this machine changes nothing, except that a static build is then
    // linked against the C library the triple names.
    let named = target.is_some();
    let cc = match target.filter(|t| !t.is_host()) {
        Some(t) => cross_cc(&t)?,
        None if opts.static_link => static_cc(!named)?,
        None => return Ok(()),
    };
    let mut flags = vec![];
    if opts.static_link {
        flags.push("-static".to_string());
    }
    if let Err(why) = probe(&cc, &flags, false) {
        let what = match &cc.target {
            Some(t) => format!("the C compiler for {} (`{}`)", t, cc.shown()),
            None => format!("the C compiler `{}`", cc.shown()),
        };
        let link = if opts.static_link { " static" } else { "" };
        return Err(format!("{} cannot build a{} program: {}", what, link, why));
    }
    opts.cc = Some(cc);
    Ok(())
}

/// The first C compiler that can build and run a program with these sanitizers.
fn sanitizer_cc(sanitize: &[String]) -> Result<Cc, String> {
    let flags = vec![format!("-fsanitize={}", sanitize.join(","))];
    let mut tried: Vec<String> = vec![];
    if let Ok(cc) = std::env::var("UNI_CC") {
        tried.push(cc);
    } else {
        for cc in ["clang", "gcc", "cc"] {
            if cache::find_in_path(cc).is_some() {
                tried.push(cc.to_string());
            }
        }
    }
    let mut reasons = vec![];
    for program in &tried {
        let cc = Cc { program: program.clone(), args: vec![], os: host_os(), target: None };
        match probe(&cc, &flags, true) {
            Ok(()) => return Ok(cc),
            Err(why) => reasons.push(format!("  {}: {}", program, why)),
        }
    }
    if tried.is_empty() {
        return Err("no C compiler found: install clang or gcc, or set UNI_CC".into());
    }
    let mut hint = "Install the sanitizer runtime for one of them".to_string();
    if let Some(v) = reasons.iter().find_map(|r| llvm_version(r)) {
        hint.push_str(&format!(" (for clang on Debian and Ubuntu, the `libclang-rt-{}-dev` package)", v));
    }
    hint.push_str(", or set UNI_CC to a C compiler that has it.");
    Err(format!("cannot build with `--sanitize={}`: no C compiler here can.\n{}\n{}", sanitize.join(","), reasons.join("\n"), hint))
}

/// The LLVM version in a path such as `/usr/lib/llvm-18/lib/clang/18/...`.
fn llvm_version(text: &str) -> Option<String> {
    let at = text.find("/llvm-")? + 6;
    let v: String = text[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
    Some(v).filter(|v| !v.is_empty())
}

/// A C compiler for a static executable on this machine: with `musl`, musl when it is
/// installed; glibc otherwise.
fn static_cc(musl: bool) -> Result<Cc, String> {
    let os = host_os();
    if let Ok(cc) = std::env::var("UNI_CC") {
        return Ok(Cc { program: cc, args: vec![], os, target: None });
    }
    if !musl {
        return Ok(Cc { program: crate::c_compiler(), args: vec![], os, target: None });
    }
    if cache::find_in_path("musl-gcc").is_some() {
        return Ok(Cc { program: "musl-gcc".into(), args: vec![], os, target: None });
    }
    if cache::find_in_path("zig").is_some() {
        let t = format!("{}-linux-musl", std::env::consts::ARCH);
        return Ok(Cc { program: "zig".into(), args: vec!["cc".into(), "-target".into(), t], os, target: None });
    }
    ui::warning(
        "no musl C compiler (musl-gcc or zig) was found, so the program is linked statically against glibc. \
         Such an executable still needs the system's glibc to look up host names, and may not run on another \
         Linux. Install musl (the musl-tools package on Debian and Ubuntu) for a fully static one.",
    );
    Ok(Cc { program: crate::c_compiler(), args: vec![], os, target: None })
}

/// A C compiler for another machine: `UNI_CC`, zig, clang with `UNI_SYSROOT`, musl-gcc for
/// musl on this machine's processor, or a cross gcc named after the triple.
fn cross_cc(t: &Target) -> Result<Cc, String> {
    let make = |program: &str, args: Vec<String>| Cc { program: program.into(), args, os: t.os, target: Some(t.triple.clone()) };
    if let Ok(cc) = std::env::var("UNI_CC") {
        return Ok(make(&cc, vec![]));
    }
    if cache::find_in_path("zig").is_some() {
        return Ok(make("zig", vec!["cc".into(), "-target".into(), t.zig()]));
    }
    if let Some(root) = std::env::var("UNI_SYSROOT").ok().filter(|s| !s.is_empty()) {
        if cache::find_in_path("clang").is_some() {
            let mut args = vec![format!("--target={}", t.triple), format!("--sysroot={}", root)];
            if t.os == "linux" && cache::find_in_path("ld.lld").is_some() {
                args.push("-fuse-ld=lld".into());
            }
            return Ok(make("clang", args));
        }
    }
    let host_linux = host_os() == "linux";
    if t.os == "linux" && t.abi == "musl" && host_linux && t.arch == std::env::consts::ARCH && cache::find_in_path("musl-gcc").is_some() {
        return Ok(make("musl-gcc", vec![]));
    }
    let mut names = vec![format!("{}-gcc", t.triple)];
    if t.os == "linux" {
        names.push(format!("{}-linux-{}-gcc", t.arch, t.abi));
    }
    if let Some(n) = names.iter().find(|n| cache::find_in_path(n).is_some()) {
        return Ok(make(n, vec![]));
    }
    let mut ways = vec!["install zig, which brings the C libraries of every target".to_string()];
    if t.os == "linux" {
        let pkg = if t.abi == "gnu" { format!(" (the gcc-{}-linux-gnu package on Debian and Ubuntu)", t.arch.replace('_', "-")) } else { String::new() };
        ways.push(format!("install a cross compiler named `{}`{}", names.last().unwrap(), pkg));
    }
    ways.push("set UNI_SYSROOT to the target's system root for clang".into());
    ways.push("set UNI_CC to a C compiler for it".into());
    Err(format!("no C compiler for {} was found: {}", t.triple, ways.join(", or ")))
}

/// Builds a small program with a compiler and flags, and with `run` runs it too. A success
/// is remembered in the build cache.
fn probe(cc: &Cc, flags: &[String], run: bool) -> Result<(), String> {
    let key = cache::hash(&["uni-probe-1", &cache::tool_identity(&cc.program), &cc.args.join(" "), &flags.join(" "), if run { "run" } else { "" }]);
    let marker = cache::dir().join("probes").join(&key);
    if cache::enabled() && marker.is_file() {
        return Ok(());
    }
    let dir = crate::scratch_dir();
    let result = probe_in(&dir, cc, flags, run);
    let _ = std::fs::remove_dir_all(&dir);
    if result.is_ok() && cache::enabled() && std::fs::create_dir_all(marker.parent().unwrap()).is_ok() {
        let _ = std::fs::write(&marker, "ok\n");
    }
    result
}

fn probe_in(dir: &Path, cc: &Cc, flags: &[String], run: bool) -> Result<(), String> {
    let c = dir.join("probe.c");
    let exe = dir.join("probe");
    let text = "#include <stdio.h>\n#include <stdlib.h>\n#include <math.h>\n#include <pthread.h>\n\
                int main(int argc, char **argv) { (void)argv; char *p = malloc(8); p[0] = (char)argc; int r = p[0] - 1; free(p); \
                return r + (int)floor(0.5); }\n";
    std::fs::write(&c, text).map_err(|e| format!("cannot write {}: {}", c.display(), e))?;
    let out = Command::new(&cc.program).args(&cc.args).args(flags).arg("-pthread").arg(&c).arg("-o").arg(&exe).arg("-lm").output();
    let out = out.map_err(|e| format!("cannot run `{}`: {}", cc.program, e))?;
    if !out.status.success() {
        return Err(reason(&String::from_utf8_lossy(&out.stderr)));
    }
    if run {
        let ran = Command::new(&exe).output().map_err(|e| format!("cannot run what it built: {}", e))?;
        if !ran.status.success() {
            let text = String::from_utf8_lossy(&ran.stderr);
            let first = text.lines().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with("==")).unwrap_or("it failed");
            return Err(format!("what it built does not run here: {}", first));
        }
    }
    Ok(())
}

/// The useful part of a C compiler's complaint: the library or file it could not find, or its
/// first error.
fn reason(stderr: &str) -> String {
    for line in stderr.lines() {
        if let Some(at) = line.find("cannot find ") {
            let what = line[at + 12..].split(':').next().unwrap_or("").trim();
            let name = what.strip_prefix("-l").map(|l| format!("lib{}", l)).unwrap_or_else(|| what.to_string());
            if !name.is_empty() {
                return format!("{} is missing", name);
            }
        }
        if line.contains("fatal error:") || line.contains("error:") {
            return line.trim().to_string();
        }
    }
    stderr.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("it failed").to_string()
}

/// Options for the sanitizers' runtimes, for programs `uni run` and `uni test` start: stop at
/// the first error, which makes UBSan's reports failures. Options already in the environment
/// come after these, so they win.
pub fn set_sanitizer_env(sanitize: &[String]) {
    let set = |name: &str, ours: &str| {
        let value = match std::env::var(name) {
            Ok(theirs) if !theirs.is_empty() => format!("{}:{}", ours, theirs),
            _ => ours.to_string(),
        };
        std::env::set_var(name, value);
    };
    let has = |s: &str| sanitize.iter().any(|x| x == s);
    if has("address") {
        // LeakSanitizer is part of AddressSanitizer on Linux; macOS has no leak checker.
        let leaks = if host_os() == "linux" { "detect_leaks=1:" } else { "" };
        set("ASAN_OPTIONS", &format!("{}halt_on_error=1:detect_stack_use_after_return=1", leaks));
    }
    if has("undefined") {
        set("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1");
    }
    if has("thread") {
        set("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1");
    }
    if has("leak") || has("address") {
        set("LSAN_OPTIONS", "print_suppressions=0");
    }
}

/// Library names the runtime loads with `dlopen`, by the standard library module that needs
/// them: a static executable cannot load them.
pub fn dlopen_needs(modules: &[String]) -> Vec<&'static str> {
    let mut out = vec![];
    let uses = |names: &[&str]| modules.iter().any(|m| names.contains(&m.as_str()));
    if uses(&["net", "http", "postgres", "mysql", "redis", "mongodb"]) {
        out.push("TLS (OpenSSL)");
    }
    if uses(&["compress", "http"]) {
        out.push("compression (zlib)");
    }
    if uses(&["sqlite"]) {
        out.push("SQLite (libsqlite3)");
    }
    out
}
