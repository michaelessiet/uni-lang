//! The differential harness: each generated program is checked, built in several ways, run,
//! and the runs compared. Front-end fuzzing feeds broken versions of the same programs to
//! `uni check`, `uni fmt` and `uni lsp`, which must never panic or hang.

use crate::gen;
use crate::rng::Rng;
use crate::Args;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// One way of building a program.
#[derive(Clone, Debug)]
pub struct Build {
    pub name: &'static str,
    pub cc: &'static str,
    pub flags: &'static [&'static str],
    pub cflags: &'static str,
}

pub const BUILDS: &[Build] = &[
    Build { name: "debug", cc: "clang", flags: &[], cflags: "" },
    Build { name: "release", cc: "clang", flags: &["--release"], cflags: "" },
    Build { name: "checked", cc: "clang", flags: &["--release", "--checked"], cflags: "" },
    Build { name: "gcc-debug", cc: "gcc", flags: &[], cflags: "" },
    Build { name: "gcc-release", cc: "gcc", flags: &["--release"], cflags: "" },
    Build { name: "asan-debug", cc: "gcc", flags: &[], cflags: "-fsanitize=address,undefined" },
    Build { name: "asan-release", cc: "gcc", flags: &["--release"], cflags: "-fsanitize=address,undefined" },
];

pub fn builds(quick: bool, sanitize: bool) -> Vec<Build> {
    BUILDS
        .iter()
        .filter(|b| !quick || matches!(b.name, "debug" | "release" | "asan-debug"))
        .filter(|b| sanitize || b.cflags.is_empty())
        .cloned()
        .collect()
}

pub struct Out {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// Runs a command with a time limit, its output going to files so that nothing blocks.
pub fn run_cmd(mut cmd: Command, dir: &Path, limit: Duration, input: Option<&[u8]>) -> Out {
    let so = dir.join("stdout.txt");
    let se = dir.join("stderr.txt");
    cmd.stdout(std::fs::File::create(&so).unwrap());
    cmd.stderr(std::fs::File::create(&se).unwrap());
    cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Out { code: Some(127), stdout: String::new(), stderr: format!("cannot run: {}", e), timed_out: false },
    };
    if let Some(data) = input {
        let mut stdin = child.stdin.take().unwrap();
        let data = data.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            timed_out = true;
            break None;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let read = |p: &Path| {
        let mut s = Vec::new();
        if let Ok(mut f) = std::fs::File::open(p) {
            let _ = f.read_to_end(&mut s);
        }
        // Keep reports short: a runaway program can print a lot.
        s.truncate(1 << 20);
        String::from_utf8_lossy(&s).to_string()
    };
    let code = status.and_then(|s| {
        use std::os::unix::process::ExitStatusExt;
        s.code().or_else(|| s.signal().map(|sig| 128 + sig))
    });
    Out { code, stdout: read(&so), stderr: read(&se), timed_out }
}

/// What went wrong with a program, if anything.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// The kind: `panic`, `rejected`, `cc-error`, `crash`, `sanitizer`, `leak`, `trap`,
    /// `timeout`, `mismatch`, `fmt`, `lsp`.
    pub kind: String,
    /// The build or tool where it happened.
    pub build: String,
    /// A short line that groups failures with the same cause.
    pub key: String,
    pub detail: String,
}

impl Failure {
    pub fn signature(&self) -> String {
        format!("{} [{}] {}", self.kind, self.build, self.key)
    }
}

fn first_line_with<'a>(text: &'a str, pat: &str) -> Option<&'a str> {
    text.lines().find(|l| l.contains(pat))
}

/// Replaces C names the generator numbers (`_taken3`, `fn_f2`) with a placeholder.
fn strip_names(s: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        if w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()) {
            out.push_str("NAME");
        } else {
            out.push_str(w);
        }
        w.clear();
    };
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Removes numbers and names that differ between programs with the same cause.
pub fn normalize(s: &str) -> String {
    let mut out = String::new();
    let mut last_digit = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !last_digit {
                out.push('N');
            }
            last_digit = true;
        } else {
            last_digit = false;
            out.push(c);
        }
    }
    // Paths of temporary files.
    let mut o2 = String::new();
    for w in out.split(' ') {
        if w.contains('/') && (w.contains(".c") || w.contains(".uni")) {
            o2.push_str("FILE ");
        } else {
            o2.push_str(w);
            o2.push(' ');
        }
    }
    o2.trim().chars().take(160).collect()
}

pub struct Ctx {
    pub uni: PathBuf,
    pub dir: PathBuf,
    pub cache: PathBuf,
}

impl Ctx {
    /// A temporary folder of this worker's own, for uni's and the C compiler's files.
    pub fn tmp(&self) -> PathBuf {
        let t = self.dir.join("tmp");
        let _ = std::fs::create_dir_all(&t);
        t
    }

    pub fn uni(&self) -> Command {
        let mut c = Command::new(&self.uni);
        c.env("UNI_CACHE_DIR", &self.cache);
        c.env("TMPDIR", self.tmp());
        c.env_remove("UNI_CC");
        c.env_remove("UNI_CFLAGS");
        c.env("ASAN_OPTIONS", "detect_leaks=1:abort_on_error=0");
        c.env("UBSAN_OPTIONS", "print_stacktrace=0");
        c.env("NO_COLOR", "1");
        c
    }
}

fn panic_in(out: &Out) -> Option<String> {
    if out.stderr.contains("panicked at") || out.stderr.contains("RUST_BACKTRACE") || out.code == Some(101) && out.stderr.contains("thread '") {
        let l = first_line_with(&out.stderr, "panicked at").unwrap_or("panic");
        let msg: Vec<&str> = out.stderr.lines().skip_while(|x| !x.contains("panicked at")).take(2).collect();
        return Some(format!("{} {}", l, msg.get(1).unwrap_or(&"")));
    }
    None
}

/// `uni check` on a program: `Ok` if accepted, or the failure.
pub fn check(ctx: &Ctx, file: &Path) -> Result<(), Failure> {
    let mut c = ctx.uni();
    c.arg("check").arg(file);
    let out = run_cmd(c, &ctx.dir, Duration::from_secs(20), None);
    if out.timed_out {
        return Err(Failure { kind: "timeout".into(), build: "check".into(), key: "uni check hangs".into(), detail: String::new() });
    }
    if let Some(p) = panic_in(&out) {
        return Err(Failure { kind: "panic".into(), build: "check".into(), key: normalize(&p), detail: out.stderr });
    }
    if out.code != Some(0) {
        let l = first_line_with(&out.stderr, "error").unwrap_or("rejected").to_string();
        return Err(Failure { kind: "rejected".into(), build: "check".into(), key: normalize(&l), detail: out.stderr });
    }
    Ok(())
}

/// Builds a program one way; the executable's path or the failure.
pub fn build(ctx: &Ctx, file: &Path, b: &Build) -> Result<PathBuf, Failure> {
    let exe = ctx.dir.join(format!("prog-{}", b.name));
    let _ = std::fs::remove_file(&exe);
    let mut c = ctx.uni();
    c.arg("build").args(b.flags).arg(file).arg("-o").arg(&exe);
    c.env("UNI_CC", b.cc);
    if !b.cflags.is_empty() {
        c.env("UNI_CFLAGS", b.cflags);
    }
    let out = run_cmd(c, &ctx.dir, Duration::from_secs(120), None);
    if out.timed_out {
        return Err(Failure { kind: "timeout".into(), build: b.name.into(), key: "build hangs".into(), detail: String::new() });
    }
    if let Some(p) = panic_in(&out) {
        return Err(Failure { kind: "panic".into(), build: b.name.into(), key: normalize(&p), detail: out.stderr });
    }
    // A failed C compile keeps its C in a temporary folder; remove it.
    if let Some(l) = first_line_with(&out.stderr, "the generated C was kept at ") {
        // Only inside this worker's own temporary folder, and never the folder itself: a debug
        // build keeps `uni-failed-N.c` directly in it.
        let p = PathBuf::from(l.split("kept at ").nth(1).unwrap_or("").trim());
        let tmp = ctx.tmp();
        if p.starts_with(&tmp) && p != tmp {
            let _ = std::fs::remove_file(&p);
            if let Some(d) = p.parent() {
                let named = d.file_name().map(|n| n.to_string_lossy().starts_with("uni-")).unwrap_or(false);
                if d != tmp && d.starts_with(&tmp) && named {
                    let _ = std::fs::remove_dir_all(d);
                }
            }
        }
    }
    if out.code != Some(0) || !exe.exists() {
        // The C compiler's first message, without the file and line; else uni's.
        let l = first_line_with(&out.stderr, ": error:")
            .or_else(|| first_line_with(&out.stderr, "undefined reference"))
            .or_else(|| first_line_with(&out.stderr, "error"))
            .unwrap_or("build failed");
        let l = match l.find("error:") {
            Some(i) => &l[i..],
            None => l,
        };
        let kind = if out.stderr.contains("did not compile") { "cc-error" } else { "build-error" };
        return Err(Failure { kind: kind.into(), build: b.name.into(), key: normalize(&strip_names(l)), detail: out.stderr });
    }
    Ok(exe)
}

pub fn run_exe(ctx: &Ctx, exe: &Path) -> Out {
    let mut c = Command::new(exe);
    c.env("TMPDIR", ctx.tmp());
    c.env("ASAN_OPTIONS", "detect_leaks=1:abort_on_error=0");
    c.env("UBSAN_OPTIONS", "print_stacktrace=0");
    c.current_dir(&ctx.dir);
    run_cmd(c, &ctx.dir, Duration::from_secs(20), None)
}

/// The result of running one program in every build.
pub fn differential(ctx: &Ctx, file: &Path, builds: &[Build]) -> Vec<Failure> {
    let mut fails = vec![];
    let mut reference: Option<(String, Out)> = None;
    // A program that ends with a bug on purpose: builds that check must all stop at it the same
    // way; a release build without checks may do anything there.
    let expect_trap = std::fs::read_to_string(file).map(|s| s.contains("// expects a trap")).unwrap_or(false);
    for b in builds {
        if expect_trap && b.flags.contains(&"--release") && !b.flags.contains(&"--checked") {
            continue;
        }
        let exe = match build(ctx, file, b) {
            Ok(e) => e,
            Err(f) => {
                // The same C error in a second build: the others would only repeat it.
                let again = fails.iter().any(|g: &Failure| g.kind == f.kind && g.key == f.key);
                fails.push(f);
                if again {
                    break;
                }
                continue;
            }
        };
        let out = run_exe(ctx, &exe);
        let _ = std::fs::remove_file(&exe);
        if out.timed_out {
            fails.push(Failure { kind: "timeout".into(), build: b.name.into(), key: "program runs too long".into(), detail: String::new() });
            continue;
        }
        let sanitized = !b.cflags.is_empty();
        if sanitized {
            if let Some(l) = first_line_with(&out.stderr, "runtime error:") {
                let key = l.split("runtime error:").nth(1).unwrap_or(l).trim();
                fails.push(Failure { kind: "sanitizer".into(), build: b.name.into(), key: normalize(key), detail: out.stderr.clone() });
            }
            if let Some(l) = first_line_with(&out.stderr, "ERROR: AddressSanitizer") {
                let key = l.split("AddressSanitizer:").nth(1).unwrap_or(l).trim();
                let key: String = key.split(" on ").next().unwrap_or(key).to_string();
                fails.push(Failure { kind: "sanitizer".into(), build: b.name.into(), key: normalize(&key), detail: out.stderr.clone() });
            }
            if out.stderr.contains("ERROR: LeakSanitizer") {
                // The first frame in the program names the leak.
                let frame = out.stderr.lines().find(|l| l.contains(" in ") && !l.contains("malloc") && !l.contains("calloc") && !l.contains("realloc")).unwrap_or("");
                let func = frame.split(" in ").nth(1).unwrap_or("").split(' ').next().unwrap_or("");
                fails.push(Failure { kind: "leak".into(), build: b.name.into(), key: normalize(func), detail: out.stderr.clone() });
            }
        }
        let code = out.code.unwrap_or(-1);
        if code == 101 && out.stderr.contains("panic:") && !expect_trap {
            let l = first_line_with(&out.stderr, "panic:").unwrap_or("");
            fails.push(Failure { kind: "trap".into(), build: b.name.into(), key: normalize(l), detail: out.stderr.clone() });
            continue;
        }
        if code >= 128 && !sanitized {
            fails.push(Failure { kind: "crash".into(), build: b.name.into(), key: format!("signal {}", code - 128), detail: out.stderr.clone() });
            continue;
        }
        // Ending normally means the check was left out (a `?` in `main` may end it first).
        if expect_trap && code == 0 {
            fails.push(Failure { kind: "no-trap".into(), build: b.name.into(), key: "a bug at the end of `main` was not stopped".into(), detail: out.stderr.clone() });
        }
        match &reference {
            None => reference = Some((b.name.to_string(), out)),
            Some((rname, r)) => {
                // Sanitizer builds add reports to standard error; compare their output only.
                let same = r.stdout == out.stdout && (sanitized || (r.stderr == out.stderr && r.code == out.code));
                if !same {
                    let detail = diff_detail(rname, r, b.name, &out);
                    fails.push(Failure { kind: "mismatch".into(), build: b.name.into(), key: format!("output differs from {}", rname), detail });
                }
            }
        }
    }
    fails
}

fn diff_detail(an: &str, a: &Out, bn: &str, b: &Out) -> String {
    let mut s = String::new();
    let al: Vec<&str> = a.stdout.lines().collect();
    let bl: Vec<&str> = b.stdout.lines().collect();
    for i in 0..al.len().max(bl.len()) {
        if al.get(i) != bl.get(i) {
            s.push_str(&format!("first difference at line {}:\n  {}: {:?}\n  {}: {:?}\n", i + 1, an, al.get(i), bn, bl.get(i)));
            break;
        }
    }
    s.push_str(&format!("exit {:?} vs {:?}\nstderr {}: {}\nstderr {}: {}\n", a.code, b.code, an, a.stderr, bn, b.stderr));
    s
}

/// `uni fmt` on a valid program must give a program that `uni fmt` leaves alone, with the same
/// meaning: it still checks.
pub fn fmt_check(ctx: &Ctx, file: &Path) -> Option<Failure> {
    let copy = ctx.dir.join("fmt.uni");
    std::fs::copy(file, &copy).ok()?;
    let mut c = ctx.uni();
    c.arg("fmt").arg(&copy);
    let out = run_cmd(c, &ctx.dir, Duration::from_secs(20), None);
    if let Some(p) = panic_in(&out) {
        return Some(Failure { kind: "panic".into(), build: "fmt".into(), key: normalize(&p), detail: out.stderr });
    }
    if out.timed_out {
        return Some(Failure { kind: "timeout".into(), build: "fmt".into(), key: "uni fmt hangs".into(), detail: String::new() });
    }
    if out.code != Some(0) {
        let l = out.stderr.lines().next().unwrap_or("").to_string();
        return Some(Failure { kind: "fmt".into(), build: "fmt".into(), key: format!("refused a valid program: {}", normalize(&l)), detail: out.stderr });
    }
    let once = std::fs::read_to_string(&copy).ok()?;
    let mut c = ctx.uni();
    c.arg("fmt").arg(&copy);
    let _ = run_cmd(c, &ctx.dir, Duration::from_secs(20), None);
    let twice = std::fs::read_to_string(&copy).ok()?;
    if once != twice {
        return Some(Failure { kind: "fmt".into(), build: "fmt".into(), key: "not idempotent".into(), detail: first_diff(&once, &twice) });
    }
    if let Err(f) = check(ctx, &copy) {
        return Some(Failure { kind: "fmt".into(), build: "fmt".into(), key: format!("formatted program no longer checks: {}", f.key), detail: f.detail });
    }
    // Comments are kept, each as it was but for the spaces around it.
    let comments = |text: &str| -> Vec<String> {
        let mut c: Vec<String> = text.lines().map(|l| l.trim()).filter(|l| l.starts_with("//")).map(|l| l.to_string()).collect();
        c.sort();
        c
    };
    let original = std::fs::read_to_string(file).ok()?;
    if comments(&original) != comments(&once) {
        let (a, b) = (comments(&original), comments(&once));
        let lost: Vec<&String> = a.iter().filter(|x| !b.contains(x)).collect();
        let gained: Vec<&String> = b.iter().filter(|x| !a.contains(x)).collect();
        return Some(Failure { kind: "fmt".into(), build: "fmt".into(), key: "comments changed".into(), detail: format!("lost: {:?}\ngained: {:?}", lost, gained) });
    }
    None
}

/// `uni test` on a program with `test` blocks: every test passes.
pub fn test_check(ctx: &Ctx, file: &Path) -> Option<Failure> {
    let mut c = ctx.uni();
    c.arg("test").arg("--timeout").arg("60").arg("--jobs").arg("2").arg(file);
    let out = run_cmd(c, &ctx.dir, Duration::from_secs(240), None);
    if let Some(p) = panic_in(&out) {
        return Some(Failure { kind: "panic".into(), build: "test".into(), key: normalize(&p), detail: out.stderr });
    }
    if out.timed_out {
        return Some(Failure { kind: "timeout".into(), build: "test".into(), key: "uni test hangs".into(), detail: String::new() });
    }
    let failed = out.stdout.lines().chain(out.stderr.lines()).find(|l| l.starts_with("FAILED") || l.contains("error[")).map(|l| l.to_string());
    if out.code != Some(0) || failed.is_some() || !out.stdout.contains("generated test") {
        let l = failed.unwrap_or_else(|| format!("exit status {:?}", out.code));
        return Some(Failure { kind: "test".into(), build: "test".into(), key: normalize(&l), detail: format!("{}\n{}", out.stdout, out.stderr) });
    }
    None
}

fn first_diff(a: &str, b: &str) -> String {
    for (i, (x, y)) in a.lines().zip(b.lines()).enumerate() {
        if x != y {
            return format!("line {}:\n- {}\n+ {}", i + 1, x, y);
        }
    }
    format!("lengths {} and {}", a.lines().count(), b.lines().count())
}

// ---------- front-end fuzzing ----------

const TOKENS: &[&str] = &[
    "{", "}", "(", ")", "[", "]", ",", ":", ".", "=>", "=", "?", "!", "??", "&&", "||", "fn", "const", "var", "if", "else", "match", "for", "in", "while", "return", "break",
    "continue", "defer", "mut", "own", "shared", "weak", "await", "async", "spawn", "struct", "enum", "interface", "implements", "import", "unsafe", "as", "0", "-1",
    "18446744073709551616", "1e999", "0x", "'", "\"", "\"\"\"", "\"{", "}\"", "\\", "é", "\u{0}", "\u{feff}", "<", ">", "<T>", "List<", "@", "#", "$", "`", ";", "..", "..=",
    "+%", "*%", "<<", ">>", "~", "&", "|", "^", "_", "self", "Self", "None", "Some(", "Ok(", "Err(", "error(", "\n", "\t", "  ", "//", "///", "x", "T", "main",
];

/// A broken version of a program: a few random edits of its text.
pub fn mutate(src: &str, rng: &mut Rng) -> String {
    let mut s: Vec<char> = src.chars().collect();
    let n = rng.range(1, 4);
    for _ in 0..n {
        if s.is_empty() {
            break;
        }
        let pos = rng.below(s.len() as u64) as usize;
        match rng.below(9) {
            0 => {
                // Delete a span.
                let len = rng.range(1, 20) as usize;
                let end = (pos + len).min(s.len());
                s.drain(pos..end);
            }
            1 | 2 => {
                let t: Vec<char> = rng.pick(TOKENS).chars().collect();
                for (i, c) in t.into_iter().enumerate() {
                    s.insert(pos + i, c);
                }
            }
            3 => {
                // Duplicate a line.
                let text: String = s.iter().collect();
                let lines: Vec<&str> = text.lines().collect();
                let i = rng.below(lines.len() as u64) as usize;
                let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
                out.insert(i, lines[i].to_string());
                s = out.join("\n").chars().collect();
            }
            4 => {
                // Swap two lines.
                let text: String = s.iter().collect();
                let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
                let i = rng.below(lines.len() as u64) as usize;
                let j = rng.below(lines.len() as u64) as usize;
                lines.swap(i, j);
                s = lines.join("\n").chars().collect();
            }
            5 => {
                s.truncate(pos);
            }
            6 => {
                // Replace a character.
                let t = rng.pick(TOKENS);
                s[pos] = t.chars().next().unwrap_or('x');
            }
            7 => {
                // Delete a whole line.
                let text: String = s.iter().collect();
                let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
                let i = rng.below(lines.len() as u64) as usize;
                lines.remove(i);
                s = lines.join("\n").chars().collect();
            }
            _ => {
                // Copy a span elsewhere.
                let len = rng.range(1, 40) as usize;
                let end = (pos + len).min(s.len());
                let piece: Vec<char> = s[pos..end].to_vec();
                let at = rng.below(s.len() as u64) as usize;
                for (i, c) in piece.into_iter().enumerate() {
                    s.insert(at + i, c);
                }
            }
        }
    }
    s.into_iter().collect()
}

/// The front end on broken source: `uni check` (text and JSON) and `uni fmt` must not panic or
/// hang, `uni fmt` must be idempotent, and source that checks must build.
pub fn front(ctx: &Ctx, src: &str, rng: &mut Rng, with_lsp: bool) -> Vec<Failure> {
    let mut fails = vec![];
    let m = mutate(src, rng);
    let file = ctx.dir.join("mut.uni");
    std::fs::write(&file, &m).unwrap();
    for json in [false, true] {
        let mut c = ctx.uni();
        c.arg("check");
        if json {
            c.arg("--json");
        }
        c.arg(&file);
        let out = run_cmd(c, &ctx.dir, Duration::from_secs(20), None);
        let tool = if json { "check --json" } else { "check" };
        if out.timed_out {
            fails.push(Failure { kind: "timeout".into(), build: tool.into(), key: "hangs on broken source".into(), detail: m.clone() });
            return fails;
        }
        if let Some(p) = panic_in(&out) {
            fails.push(Failure { kind: "panic".into(), build: tool.into(), key: normalize(&p), detail: out.stderr.clone() });
            return keep(fails, ctx, &m);
        }
        if json {
            for l in out.stdout.lines() {
                if !(l.starts_with('{') && l.ends_with('}')) {
                    fails.push(Failure { kind: "json".into(), build: tool.into(), key: "a line that is not a JSON object".into(), detail: l.to_string() });
                    break;
                }
            }
        } else if out.code == Some(0) {
            // Accepted: it must build.
            let b = &BUILDS[0];
            if let Err(f) = build(ctx, &file, b) {
                // A build may refuse it with an error of its own (no `main`); only C that does not
                // compile, or a panic, is a bug.
                if f.kind == "cc-error" || f.kind == "panic" {
                    fails.push(Failure { kind: format!("{} (mutated)", f.kind), ..f });
                }
            }
        }
    }
    // The formatter refuses or formats; formatting again changes nothing.
    let mut c = ctx.uni();
    c.arg("fmt").arg(&file);
    let out = run_cmd(c, &ctx.dir, Duration::from_secs(20), None);
    if out.timed_out {
        fails.push(Failure { kind: "timeout".into(), build: "fmt".into(), key: "uni fmt hangs on broken source".into(), detail: String::new() });
    } else if let Some(p) = panic_in(&out) {
        fails.push(Failure { kind: "panic".into(), build: "fmt".into(), key: normalize(&p), detail: out.stderr.clone() });
    } else if out.code == Some(0) {
        let once = std::fs::read_to_string(&file).unwrap_or_default();
        let mut c = ctx.uni();
        c.arg("fmt").arg(&file);
        let out2 = run_cmd(c, &ctx.dir, Duration::from_secs(20), None);
        let twice = std::fs::read_to_string(&file).unwrap_or_default();
        if out2.code != Some(0) || once != twice {
            fails.push(Failure { kind: "fmt".into(), build: "fmt".into(), key: "not idempotent on broken source".into(), detail: first_diff(&once, &twice) });
        }
    }
    if with_lsp {
        if let Some(f) = lsp(ctx, &m, rng) {
            fails.push(f);
        }
    }
    keep(fails, ctx, &m)
}

fn keep(fails: Vec<Failure>, _ctx: &Ctx, m: &str) -> Vec<Failure> {
    // The broken source is the program to report.
    fails.into_iter().map(|mut f| {
        f.detail = format!("{}\n--- source\n{}", f.detail, m);
        f
    }).collect()
}

fn lsp_msg(body: &str) -> Vec<u8> {
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// `uni lsp` given the broken source, edits of it, and requests at random positions. It must
/// answer every request and exit when asked.
pub fn lsp(ctx: &Ctx, src: &str, rng: &mut Rng) -> Option<Failure> {
    let uri = format!("file://{}/lsp.uni", ctx.dir.display());
    let lines: Vec<&str> = src.lines().collect();
    let mut input = vec![];
    input.extend(lsp_msg(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#));
    input.extend(lsp_msg(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#));
    input.extend(lsp_msg(&format!(r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","languageId":"uni","version":1,"text":{}}}}}}}"#, uri, json_str(src))));
    let methods = [
        "textDocument/hover",
        "textDocument/definition",
        "textDocument/typeDefinition",
        "textDocument/implementation",
        "textDocument/completion",
        "textDocument/references",
        "textDocument/signatureHelp",
        "textDocument/documentHighlight",
        "textDocument/prepareRename",
        "textDocument/prepareCallHierarchy",
        "callHierarchy/incomingCalls",
        "callHierarchy/outgoingCalls",
        "textDocument/selectionRange",
        "textDocument/rangeFormatting",
        "textDocument/semanticTokens/range",
        "textDocument/codeAction",
    ];
    let mut id = 2;
    let mut ids = vec![];
    for round in 0..3 {
        for _ in 0..4 {
            let line = rng.below(lines.len().max(1) as u64 + 1);
            let col = rng.below(lines.get(line as usize).map(|l| l.chars().count() as u64 + 2).unwrap_or(3));
            let m = rng.pick(&methods);
            let pos = format!(r#"{{"line":{},"character":{}}}"#, line, col);
            let end = format!(r#"{{"line":{},"character":{}}}"#, line + rng.below(3), rng.below(40));
            let range = format!(r#"{{"start":{},"end":{}}}"#, pos, end);
            // Each request with the parameters it takes, at a random place.
            let params = match *m {
                "textDocument/references" => format!(r#"{{"textDocument":{{"uri":"{}"}},"position":{},"context":{{"includeDeclaration":true}}}}"#, uri, pos),
                "textDocument/selectionRange" => format!(r#"{{"textDocument":{{"uri":"{}"}},"positions":[{},{}]}}"#, uri, pos, end),
                "textDocument/rangeFormatting" => format!(r#"{{"textDocument":{{"uri":"{}"}},"range":{},"options":{{"tabSize":4,"insertSpaces":true}}}}"#, uri, range),
                "textDocument/semanticTokens/range" => format!(r#"{{"textDocument":{{"uri":"{}"}},"range":{}}}"#, uri, range),
                "textDocument/codeAction" => format!(r#"{{"textDocument":{{"uri":"{}"}},"range":{},"context":{{"diagnostics":[]}}}}"#, uri, range),
                "callHierarchy/incomingCalls" | "callHierarchy/outgoingCalls" => {
                    format!(r#"{{"item":{{"name":"f","kind":12,"uri":"{}","range":{},"selectionRange":{}}}}}"#, uri, range, range)
                }
                _ => format!(r#"{{"textDocument":{{"uri":"{}"}},"position":{}}}"#, uri, pos),
            };
            input.extend(lsp_msg(&format!(r#"{{"jsonrpc":"2.0","id":{},"method":"{}","params":{}}}"#, id, m, params)));
            ids.push(id);
            id += 1;
        }
        for m in ["textDocument/documentSymbol", "textDocument/formatting", "textDocument/codeLens", "textDocument/semanticTokens/full", "textDocument/foldingRange", "textDocument/inlayHint"] {
            let extra = if m == "textDocument/formatting" { r#","options":{"tabSize":4,"insertSpaces":true}"# } else { "" };
            input.extend(lsp_msg(&format!(r#"{{"jsonrpc":"2.0","id":{},"method":"{}","params":{{"textDocument":{{"uri":"{}"}}{}}}}}"#, id, m, uri, extra)));
            ids.push(id);
            id += 1;
        }
        // An edit: the text cut somewhere, as while typing.
        let cut: String = src.chars().take(rng.below(src.chars().count() as u64 + 1) as usize).collect();
        let text = if round == 1 { mutate(src, rng) } else { cut };
        input.extend(lsp_msg(&format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{}","version":{}}},"contentChanges":[{{"text":{}}}]}}}}"#,
            uri,
            round + 2,
            json_str(&text)
        )));
    }
    input.extend(lsp_msg(&format!(r#"{{"jsonrpc":"2.0","id":{},"method":"shutdown"}}"#, id)));
    ids.push(id);
    input.extend(lsp_msg(r#"{"jsonrpc":"2.0","method":"exit"}"#));
    let mut c = ctx.uni();
    c.arg("lsp");
    let out = run_cmd(c, &ctx.dir, Duration::from_secs(30), Some(&input));
    if out.timed_out {
        return Some(Failure { kind: "timeout".into(), build: "lsp".into(), key: "uni lsp does not exit".into(), detail: String::new() });
    }
    if let Some(p) = panic_in(&out) {
        // The whole session, to replay with `uni lsp < FILE`.
        let session = String::from_utf8_lossy(&input).to_string();
        return Some(Failure { kind: "panic".into(), build: "lsp".into(), key: normalize(&p), detail: format!("{}\n--- lsp session\n{}", out.stderr, session) });
    }
    for i in &ids {
        if !out.stdout.contains(&format!("\"id\":{},", i)) && !out.stdout.contains(&format!("\"id\":{}}}", i)) {
            let session = String::from_utf8_lossy(&input).to_string();
            // As it was sent, to replay with `uni lsp < FILE`.
            let _ = std::fs::write(ctx.dir.parent().unwrap_or(&ctx.dir).join(format!("lsp-session-{}.bin", std::process::id())), &input);
            return Some(Failure { kind: "lsp".into(), build: "lsp".into(), key: "a request got no answer".into(), detail: format!("id {}\n{}\n--- lsp session\n{}", i, out.stderr, session) });
        }
    }
    if out.code != Some(0) {
        return Some(Failure { kind: "lsp".into(), build: "lsp".into(), key: format!("exit status {:?}", out.code), detail: out.stderr });
    }
    None
}

// ---------- running many seeds ----------

pub struct Report {
    pub sigs: BTreeMap<String, (u64, u64, String)>,
    pub programs: u64,
    pub accepted: u64,
}

fn slug(s: &str) -> String {
    let mut o: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    while o.contains("--") {
        o = o.replace("--", "-");
    }
    o.trim_matches('-').chars().take(60).collect()
}

/// Everything about one seed: the program, its check, builds and runs, and broken versions of
/// it for the front end.
pub fn one_seed(ctx: &Ctx, seed: u64, args: &Args, verbose: bool) -> (bool, Vec<(Failure, String)>) {
    let src = gen::generate(seed, &args.opts);
    let file = ctx.dir.join(format!("s{}.uni", seed));
    std::fs::write(&file, &src).unwrap();
    let mut fails: Vec<(Failure, String)> = vec![];
    let mut accepted = false;
    if !args.front || args.time.is_some() || args.seeds.is_some() {
        match check(ctx, &file) {
            Err(f) => fails.push((f, src.clone())),
            Ok(()) => {
                accepted = true;
                if verbose {
                    eprintln!("check: ok");
                }
                if args.check_only {
                    let _ = std::fs::remove_file(&file);
                    return (true, vec![]);
                }
                let bs = builds(args.quick, args.sanitize);
                for f in differential(ctx, &file, &bs) {
                    fails.push((f, src.clone()));
                }
                if let Some(f) = fmt_check(ctx, &file) {
                    fails.push((f, src.clone()));
                }
                if src.contains("\ntest \"") {
                    if let Some(f) = test_check(ctx, &file) {
                        fails.push((f, src.clone()));
                    }
                }
            }
        }
    }
    if args.front {
        let mut rng = Rng::new(seed ^ 0xF00D);
        for i in 0..3 {
            for f in front(ctx, &src, &mut rng, i == 0) {
                let source = f.detail.split("\n--- source\n").nth(1).unwrap_or("").to_string();
                fails.push((f, source));
            }
        }
    }
    let _ = std::fs::remove_file(&file);
    (accepted, fails)
}

pub fn run(args: &Args, start: Instant) -> i32 {
    let (lo, hi) = args.seeds.unwrap_or((0, u64::MAX));
    let next = Arc::new(AtomicU64::new(lo));
    let report = Arc::new(Mutex::new(Report { sigs: BTreeMap::new(), programs: 0, accepted: 0 }));
    let fail_dir = args.out.join("failures");
    let _ = std::fs::create_dir_all(&fail_dir);
    let mut handles = vec![];
    for w in 0..args.jobs.max(1) {
        let next = next.clone();
        let report = report.clone();
        let dir = args.out.join(format!("worker{}-{}", w, std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = Ctx { uni: args.uni.clone(), dir: dir.clone(), cache: dir.join("cache") };
        let fail_dir = fail_dir.clone();
        let args2 = Args {
            rest: vec![],
            seeds: args.seeds,
            time: args.time,
            jobs: args.jobs,
            quick: args.quick,
            check_only: args.check_only,
            front: args.front,
            sanitize: args.sanitize,
            out: args.out.clone(),
            uni: args.uni.clone(),
            opts: gen::Options { without: args.opts.without.clone(), with: args.opts.with.clone() },
            kind: None,
            output: None,
            replay: false,
            parser_modes: vec![],
        };
        handles.push(std::thread::spawn(move || {
            let mut done = 0u64;
            loop {
                if let Some(t) = args2.time {
                    if start.elapsed() > t {
                        break;
                    }
                }
                let seed = next.fetch_add(1, Ordering::SeqCst);
                if seed >= hi {
                    break;
                }
                let (accepted, fails) = one_seed(&ctx, seed, &args2, false);
                done += 1;
                if done % 100 == 0 {
                    let _ = std::fs::remove_dir_all(&ctx.cache);
                }
                let mut r = report.lock().unwrap();
                r.programs += 1;
                if accepted {
                    r.accepted += 1;
                }
                for (f, src) in fails {
                    let sig = f.signature();
                    let e = r.sigs.entry(sig.clone()).or_insert((0, seed, String::new()));
                    e.0 += 1;
                    if e.0 == 1 {
                        let d = fail_dir.join(slug(&format!("{}-{}-{}", f.kind, f.build, f.key)));
                        let _ = std::fs::create_dir_all(&d);
                        let p = d.join(format!("s{}.uni", seed));
                        let _ = std::fs::write(&p, &src);
                        let _ = std::fs::write(d.join(format!("s{}.txt", seed)), format!("{}\n\n{}", sig, f.detail));
                        e.2 = p.display().to_string();
                        eprintln!("new: {}  (seed {}, {})", sig, seed, p.display());
                    }
                }
                if r.programs % (if args2.check_only { 1000 } else { 50 }) == 0 {
                    eprintln!("{} programs, {} accepted, {} kinds of failure, {:.0}s", r.programs, r.accepted, r.sigs.len(), start.elapsed().as_secs_f64());
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let r = report.lock().unwrap();
    println!("{} programs, {} accepted by `uni check`, in {:.0}s", r.programs, r.accepted, start.elapsed().as_secs_f64());
    if r.sigs.is_empty() {
        println!("no failures");
        return 0;
    }
    println!("failures:");
    for (sig, (n, seed, path)) in &r.sigs {
        println!("  {:>4}x  {}\n         first: seed {} ({})", n, sig, seed, path);
    }
    1
}

pub fn one(args: &Args, seed: u64) -> i32 {
    let dir = args.out.join(format!("one-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let ctx = Ctx { uni: args.uni.clone(), dir: dir.clone(), cache: args.out.join("cache") };
    let (accepted, fails) = one_seed(&ctx, seed, args, true);
    let _ = std::fs::remove_dir_all(&dir);
    println!("seed {}: {}", seed, if accepted { "accepted" } else { "not accepted" });
    for (f, _) in &fails {
        println!("{}\n{}\n", f.signature(), f.detail.chars().take(3000).collect::<String>());
    }
    if fails.is_empty() {
        0
    } else {
        1
    }
}

pub fn front_only(args: &Args, start: Instant) -> i32 {
    let a = Args {
        rest: vec![],
        seeds: args.seeds,
        time: args.time,
        jobs: args.jobs,
        quick: true,
        check_only: false,
        front: true,
        sanitize: false,
        out: args.out.clone(),
        uni: args.uni.clone(),
        opts: gen::Options { without: args.opts.without.clone(), with: args.opts.with.clone() },
        kind: None,
        output: None,
        replay: false,
        parser_modes: vec![],
    };
    // Front-end only: no differential builds.
    run_front(&a, start)
}

fn run_front(args: &Args, start: Instant) -> i32 {
    let (lo, hi) = args.seeds.unwrap_or((0, u64::MAX));
    let dir = args.out.join(format!("front-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let ctx = Ctx { uni: args.uni.clone(), dir: dir.clone(), cache: dir.join("cache") };
    let fail_dir = args.out.join("failures");
    let _ = std::fs::create_dir_all(&fail_dir);
    let mut sigs: BTreeMap<String, u64> = BTreeMap::new();
    let mut n = 0;
    for seed in lo..hi {
        if let Some(t) = args.time {
            if start.elapsed() > t {
                break;
            }
        }
        let src = gen::generate(seed, &args.opts);
        let mut rng = Rng::new(seed ^ 0xF00D);
        for i in 0..3 {
            for f in front(&ctx, &src, &mut rng, i == 0) {
                let sig = f.signature();
                let c = sigs.entry(sig.clone()).or_insert(0);
                *c += 1;
                if *c == 1 {
                    let d = fail_dir.join(slug(&format!("{}-{}-{}", f.kind, f.build, f.key)));
                    let _ = std::fs::create_dir_all(&d);
                    let source = f.detail.split("\n--- source\n").nth(1).unwrap_or("");
                    let p = d.join(format!("s{}.uni", seed));
                    let _ = std::fs::write(&p, source);
                    let _ = std::fs::write(d.join(format!("s{}.txt", seed)), format!("{}\n\n{}", sig, f.detail));
                    eprintln!("new: {}  ({})", sig, p.display());
                }
            }
        }
        n += 1;
    }
    let _ = std::fs::remove_dir_all(&dir);
    println!("{} programs, 3 broken versions each, in {:.0}s", n, start.elapsed().as_secs_f64());
    for (s, c) in &sigs {
        println!("  {:>4}x  {}", c, s);
    }
    if sigs.is_empty() {
        0
    } else {
        1
    }
}
