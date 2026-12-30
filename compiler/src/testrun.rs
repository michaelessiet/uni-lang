//! `uni test` and `uni bench` (SPEC.md section 20).
//!
//! Each file is built once as a test program. Every test then runs in a process of its own
//! (`UNI_TEST_ONLY=N` picks it), several at a time, so a test that crashes or hangs is
//! reported alone while the others go on. Results are printed in the order the tests are
//! written, whatever order they finish in, each with the output it wrote.
//!
//! Doc tests are the ```uni blocks of a file's documentation comments. The blocks of a file
//! become the `test` blocks of one more program, with each line of code on the line it has
//! in the file, so a failure names the file and line of the comment. A block with its own
//! `fn main` is a program by itself.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::json::{obj, Json};
use crate::{ast, ui, BuildOptions, Loaded};

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Text,
    Json,
    Junit,
}

struct Options {
    filter: Option<String>,
    jobs: usize,
    timeout: Option<Duration>,
    format: Format,
    list: bool,
    fail_fast: bool,
    /// Leave out the tests whose code has passed before.
    changed: bool,
    coverage: bool,
    coverage_out: Option<String>,
    std: bool,
    bench: bool,
    paths: Vec<String>,
    /// The build options given, as `--sanitize`.
    build: BuildOptions,
}

impl Options {
    fn parse(args: &[String], cmd: &str) -> Result<Options, String> {
        let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let mut o = Options { filter: None, jobs, timeout: None, format: Format::Text, list: false, fail_fast: false, changed: false, coverage: false, coverage_out: None, std: false, bench: cmd == "bench", paths: vec![], build: BuildOptions::default() };
        let mut i = 0;
        while i < args.len() {
            let a = args[i].as_str();
            let mut value = || -> Result<String, String> {
                i += 1;
                args.get(i).cloned().ok_or_else(|| format!("`{}` needs a value", a))
            };
            match a {
                "--filter" => o.filter = Some(value()?),
                "--jobs" | "-j" => {
                    let v = value()?;
                    o.jobs = v.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| format!("`--jobs` takes a number above 0, found `{}`", v))?;
                }
                "--timeout" => {
                    let v = value()?;
                    let secs = v.parse::<f64>().ok().filter(|n| *n > 0.0).ok_or_else(|| format!("`--timeout` takes a number of seconds, found `{}`", v))?;
                    o.timeout = Some(Duration::from_secs_f64(secs));
                }
                "--format" => {
                    o.format = match value()?.as_str() {
                        "text" => Format::Text,
                        "json" => Format::Json,
                        "junit" if cmd == "test" => Format::Junit,
                        other => return Err(format!("`--format` takes `text`, `json`{}, found `{}`", if cmd == "test" { " or `junit`" } else { "" }, other)),
                    }
                }
                "--list" if cmd == "test" => o.list = true,
                "--fail-fast" if cmd == "test" => o.fail_fast = true,
                "--changed" if cmd == "test" => o.changed = true,
                "--coverage" if cmd == "test" => o.coverage = true,
                "--coverage-out" if cmd == "test" => {
                    o.coverage_out = Some(value()?);
                    o.coverage = true;
                }
                "--std" if cmd == "test" => o.std = true,
                "--bench" if cmd == "test" => o.bench = true,
                a if a.starts_with('-') => {
                    if !o.build.read_flag(args, &mut i, cmd)? {
                        return Err(format!("unknown option `{}` for `uni {}`; `uni help` lists the options", a, cmd));
                    }
                }
                a => o.paths.push(a.to_string()),
            }
            i += 1;
        }
        if o.bench {
            o.build.release = true;
        }
        if o.changed {
            for (with, name) in [(o.coverage, "--coverage"), (o.list, "--list"), (o.bench, "--bench")] {
                if with {
                    return Err(format!("`--changed` leaves tests out, so it does not go with `{}`", name));
                }
            }
            if !crate::cache::enabled() {
                return Err("`--changed` needs the build cache, which `UNI_NO_CACHE` turns off".into());
            }
        }
        crate::test_build_options(&mut o.build)?;
        Ok(o)
    }
}

pub fn cmd_test(args: &[String]) -> i32 {
    match Options::parse(args, "test") {
        Ok(o) if o.bench => run_benches(&o),
        Ok(o) => run_tests(&o),
        Err(e) => {
            ui::error(&e);
            2
        }
    }
}

pub fn cmd_bench(args: &[String]) -> i32 {
    match Options::parse(args, "bench") {
        Ok(o) => run_benches(&o),
        Err(e) => {
            ui::error(&e);
            2
        }
    }
}

// ---------- doc tests ----------

/// A ```uni block in a documentation comment.
pub struct DocTest {
    /// `doc NAME (line N)`, N being the line of the opening fence.
    pub name: String,
    /// The 0-based lines of the opening and closing fences in the file.
    pub open: usize,
    pub close: usize,
    /// Each line of code with its 0-based line in the file.
    pub code: Vec<(usize, String)>,
    pub ignore: bool,
    pub no_run: bool,
    pub has_main: bool,
}

/// Every documentation comment of a file with the name of what it documents, in the order
/// they are written: `name`, `Type.member`, and `module` for the `//!` lines.
pub fn docs_of(prog: &ast::Program) -> Vec<(String, &ast::Doc)> {
    let mut out: Vec<(String, &ast::Doc)> = vec![];
    if let Some(d) = &prog.doc {
        out.push(("module".into(), d));
    }
    fn add<'a>(name: String, d: &'a Option<ast::Doc>, out: &mut Vec<(String, &'a ast::Doc)>) {
        if let Some(d) = d {
            out.push((name, d));
        }
    }
    for item in &prog.items {
        match item {
            ast::Item::Fn(f) => add(f.name.name.clone(), &f.doc, &mut out),
            ast::Item::Struct(s) => {
                add(s.name.name.clone(), &s.doc, &mut out);
                for f in &s.fields {
                    add(format!("{}.{}", s.name.name, f.name.name), &f.doc, &mut out);
                }
                for m in &s.methods {
                    add(format!("{}.{}", s.name.name, m.name.name), &m.doc, &mut out);
                }
            }
            ast::Item::Enum(e) => {
                add(e.name.name.clone(), &e.doc, &mut out);
                for v in &e.variants {
                    add(format!("{}.{}", e.name.name, v.name.name), &v.doc, &mut out);
                }
                for m in &e.methods {
                    add(format!("{}.{}", e.name.name, m.name.name), &m.doc, &mut out);
                }
            }
            ast::Item::Interface(i) => {
                add(i.name.name.clone(), &i.doc, &mut out);
                for m in &i.methods {
                    add(format!("{}.{}", i.name.name, m.name.name), &m.doc, &mut out);
                }
            }
            ast::Item::Const(c) => add(c.name.name.clone(), &c.doc, &mut out),
            ast::Item::Alias(a) => add(a.name.name.clone(), &a.doc, &mut out),
            ast::Item::Test(_) | ast::Item::Import(_) => {}
        }
    }
    out.sort_by_key(|(_, d)| d.span.lo);
    out
}

/// The ```uni blocks of a file's documentation comments. `text` is the file, which starts at
/// `base` in the program's text that the spans of `prog` are offsets into.
pub fn doc_tests(text: &str, prog: &ast::Program, base: usize) -> Vec<DocTest> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    let line_of = |o: usize| starts.partition_point(|s| *s <= o).saturating_sub(1);
    let mut out = vec![];
    for (name, d) in docs_of(prog) {
        let (Some(lo), Some(hi)) = ((d.span.lo as usize).checked_sub(base), (d.span.hi as usize).checked_sub(base)) else { continue };
        let (first, last) = (line_of(lo), line_of(hi));
        let mut open: Option<(usize, String)> = None;
        let mut code = vec![];
        for ln in first..=last.min(lines.len().saturating_sub(1)) {
            let line = lines[ln];
            let marker = if line.trim_start().starts_with("//!") { "//!" } else { "///" };
            let Some(t) = crate::parser::doc_line(line, marker) else { continue };
            let fence = t.trim_start().strip_prefix("```");
            match (&open, fence) {
                (None, Some(info)) => {
                    open = Some((ln, info.trim().to_string()));
                    code.clear();
                }
                (Some((o, info)), Some(_)) => {
                    let words: Vec<&str> = info.split([',', ' ']).filter(|w| !w.is_empty()).collect();
                    if words.first() == Some(&"uni") {
                        let has_main = code.iter().any(|(_, c): &(usize, String)| {
                            let c = c.trim_start();
                            c.starts_with("fn main(") || c.starts_with("async fn main(")
                        });
                        out.push(DocTest {
                            name: format!("doc {} (line {})", name, o + 1),
                            open: *o,
                            close: ln,
                            code: std::mem::take(&mut code),
                            ignore: words.contains(&"ignore"),
                            no_run: words.contains(&"no_run"),
                            has_main,
                        });
                    }
                    open = None;
                }
                (Some(_), None) => code.push((ln, t.to_string())),
                (None, None) => {}
            }
        }
    }
    out
}

/// The program for some doc tests of a file of `n_lines` lines: each block's code on its own
/// lines, as a `test` block unless it has its own `main`, and the imports at the end. The
/// module the blocks document, `module`, is imported when they use it and do not import it.
fn doc_program(n_lines: usize, tests: &[&DocTest], module: Option<&str>) -> String {
    let mut lines = vec![String::new(); n_lines + 1];
    let mut imports: Vec<String> = vec![];
    let mut uses = String::new();
    for t in tests {
        if !t.has_main {
            lines[t.open] = format!("test \"{}\" {{", t.name);
            lines[t.close] = "}".into();
        }
        for (ln, code) in &t.code {
            let c = code.trim();
            if c.starts_with("import ") {
                if !imports.iter().any(|i| i == c) {
                    imports.push(c.to_string());
                }
            } else {
                lines[*ln] = code.clone();
                uses.push_str(code);
                uses.push('\n');
            }
        }
    }
    if let Some(m) = module {
        let last = m.rsplit('.').next().unwrap_or(m);
        let imported = imports.iter().any(|i| i == &format!("import {}", m) || i.starts_with(&format!("import {} ", m)) || i.starts_with(&format!("import {}.{{", m)));
        let used = uses.match_indices(&format!("{}.", last)).any(|(at, _)| at == 0 || !uses[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.'));
        if !imported && used {
            imports.push(format!("import {}", m));
        }
    }
    lines.extend(imports);
    lines.join("\n") + "\n"
}

/// The name a file is imported by from the root of its package: `geometry.shapes`.
fn module_path(file: &Path, root: &Path) -> Option<String> {
    let file = file.canonicalize().ok()?;
    let root = root.canonicalize().ok()?;
    let rel = file.strip_prefix(&root).ok()?.with_extension("");
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("."))
    }
}

/// A program read from `text` but shown as `path`, the file its code comes from.
fn load_virtual(path: &str, text: String, root: Option<&Path>) -> Loaded {
    let packages = if path.starts_with("<std>") {
        crate::pkg::Packages::default()
    } else {
        let project = crate::modules::project_root(Path::new(path), root);
        match crate::pkg::prepare(&project, false) {
            Ok(p) => p,
            Err(e) => {
                ui::error(&e.to_string());
                std::process::exit(1);
            }
        }
    };
    let (src, mods, diags) = crate::modules::load_with(path, text, root, &packages, false);
    Loaded { src, mods, diags }
}

// ---------- running ----------

/// What `uni test` does with one test.
struct Task {
    file: String,
    name: String,
    exe: PathBuf,
    /// `UNI_TEST_ONLY` for a test of a test program; None for a program run as it is.
    only: Option<usize>,
    serial: bool,
    timeout: Option<Duration>,
    /// False for a doc test marked `no_run`: building it was the test.
    run: bool,
    /// Its key among the tests that passed (`cache::passed`), where there is one.
    key: Option<String>,
    color: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Passed,
    Failed,
    TimedOut,
    Ignored,
    /// Not run: `--fail-fast` stopped the run first.
    NotRun,
    /// It didn't check what it is for: it is for other systems (`@target`), or it said why it
    /// can't here (`testing.skip`). The outcome's note says which.
    Skipped,
    /// Not run: with `--changed`, the same code has passed. Then it used files, the clock or
    /// another program, or not.
    Unchanged { outside: bool },
}

struct Outcome {
    status: Status,
    out: Vec<u8>,
    err: Vec<u8>,
    took: Duration,
    /// Why it failed when the test did not say: a signal, a timeout.
    note: Option<String>,
}

impl Outcome {
    fn of(status: Status) -> Outcome {
        Outcome { status, out: vec![], err: vec![], took: Duration::ZERO, note: None }
    }
}

/// The tests waiting to run, and whether more may come.
struct Queue {
    items: Mutex<(VecDeque<(usize, Arc<Task>)>, bool)>,
    ready: Condvar,
    /// Held for reading by every test, and for writing by a `@serial` one.
    serial: RwLock<()>,
    stop: AtomicBool,
    dir: PathBuf,
}

impl Queue {
    /// The file the runtime makes when a test uses something outside it (`uni_outside`).
    fn outside_note(&self, id: usize) -> PathBuf {
        self.dir.join(format!("{}.outside", id))
    }

    /// The file a test leaves why it was skipped in (`uni_test_skip`).
    fn skipped_note(&self, id: usize) -> PathBuf {
        self.dir.join(format!("{}.skipped", id))
    }
}

fn worker(q: Arc<Queue>, results: mpsc::Sender<(usize, Outcome)>) {
    loop {
        let next = {
            let mut items = q.items.lock().unwrap();
            loop {
                if let Some(t) = items.0.pop_front() {
                    break Some(t);
                }
                if items.1 {
                    break None;
                }
                items = q.ready.wait(items).unwrap();
            }
        };
        let Some((id, task)) = next else { return };
        if q.stop.load(Ordering::SeqCst) {
            let _ = results.send((id, Outcome::of(Status::NotRun)));
            continue;
        }
        let outcome = if task.serial {
            let _alone = q.serial.write().unwrap_or_else(|e| e.into_inner());
            execute(&task, &q, id)
        } else {
            let _shared = q.serial.read().unwrap_or_else(|e| e.into_inner());
            execute(&task, &q, id)
        };
        if let (Some(key), Status::Passed | Status::Failed | Status::TimedOut) = (&task.key, outcome.status) {
            let note = q.outside_note(id);
            let outside = note.is_file();
            let _ = std::fs::remove_file(&note);
            crate::cache::note_test(key, outcome.status == Status::Passed, outside);
        }
        let _ = results.send((id, outcome));
    }
}

/// Runs one test in a process of its own, its output in files so that nothing waits on a
/// full pipe, and stops it at its time limit.
fn execute(task: &Task, q: &Queue, id: usize) -> Outcome {
    if !task.run {
        return Outcome::of(Status::Passed);
    }
    let (out_path, err_path) = (q.dir.join(format!("{}.out", id)), q.dir.join(format!("{}.err", id)));
    let files = std::fs::File::create(&out_path).and_then(|o| std::fs::File::create(&err_path).map(|e| (o, e)));
    let Ok((out_file, err_file)) = files else {
        return Outcome { note: Some(format!("cannot write in {}", q.dir.display())), ..Outcome::of(Status::Failed) };
    };
    let mut cmd = Command::new(&task.exe);
    cmd.stdin(Stdio::null()).stdout(out_file).stderr(err_file);
    if let Some(n) = task.only {
        cmd.env("UNI_TEST_ONLY", n.to_string());
    }
    if task.key.is_some() {
        cmd.env("UNI_TEST_OUTSIDE", q.outside_note(id));
    }
    let skipped = q.skipped_note(id);
    cmd.env("UNI_TEST_SKIPPED", &skipped);
    if task.color {
        cmd.env("FORCE_COLOR", "1");
    }
    let started = Instant::now();
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Outcome { note: Some(format!("cannot run {}: {}", task.exe.display(), e)), ..Outcome::of(Status::Failed) },
    };
    let mut pause = Duration::from_micros(200);
    let (status, note) = loop {
        match child.try_wait() {
            Ok(Some(s)) => {
                let note = signal_of(&s).map(|n| format!("the test stopped with signal {}{}", n, signal_name(n)));
                break (if s.success() { Status::Passed } else { Status::Failed }, note);
            }
            Ok(None) => {}
            Err(e) => break (Status::Failed, Some(format!("cannot wait for the test: {}", e))),
        }
        if task.timeout.is_some_and(|t| started.elapsed() >= t) {
            let _ = child.kill();
            let _ = child.wait();
            let secs = task.timeout.unwrap().as_secs_f64();
            break (Status::TimedOut, Some(format!("`{}` ran for more than {} and was stopped", task.name, seconds(secs))));
        }
        if q.stop.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            break (Status::NotRun, None);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    };
    let took = started.elapsed();
    let out = std::fs::read(&out_path).unwrap_or_default();
    let err = std::fs::read(&err_path).unwrap_or_default();
    let _ = std::fs::remove_file(&out_path);
    let _ = std::fs::remove_file(&err_path);
    let (status, note) = match std::fs::read(&skipped) {
        Ok(why) if status == Status::Passed => {
            let _ = std::fs::remove_file(&skipped);
            (Status::Skipped, Some(one_line(&String::from_utf8_lossy(&why))))
        }
        _ => (status, note),
    };
    Outcome { status, out, err, took, note }
}

/// Text on one line: a reason is shown after its test's name.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn seconds(s: f64) -> String {
    if s == s.trunc() {
        format!("{}s", s as u64)
    } else {
        format!("{}s", s)
    }
}

#[cfg(unix)]
pub fn signal_of(s: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    s.signal()
}

#[cfg(not(unix))]
pub fn signal_of(_: &std::process::ExitStatus) -> Option<i32> {
    None
}

/// A signal's name and what it means, where this system numbers it so.
fn signal_names(n: i32) -> Option<(&'static str, &'static str)> {
    let bus = if cfg!(target_os = "macos") || cfg!(target_os = "ios") { 10 } else { 7 };
    Some(match n {
        1 => ("SIGHUP", "hangup"),
        2 => ("SIGINT", "interrupt"),
        3 => ("SIGQUIT", "quit"),
        4 => ("SIGILL", "illegal instruction"),
        5 => ("SIGTRAP", "trace trap"),
        6 => ("SIGABRT", "abort"),
        8 => ("SIGFPE", "floating point exception"),
        9 => ("SIGKILL", "killed"),
        11 => ("SIGSEGV", "segmentation fault"),
        13 => ("SIGPIPE", "broken pipe"),
        14 => ("SIGALRM", "alarm clock"),
        15 => ("SIGTERM", "terminated"),
        _ if n == bus => ("SIGBUS", "bus error"),
        _ => return None,
    })
}

fn signal_name(n: i32) -> String {
    signal_names(n).map(|(_, what)| format!(" ({})", what)).unwrap_or_default()
}

/// `SIGSEGV (segmentation fault)`, or `signal 42`.
pub fn signal_text(n: i32) -> String {
    match signal_names(n) {
        Some((name, what)) => format!("{} ({})", name, what),
        None => format!("signal {}", n),
    }
}

enum Event {
    /// A file's results start.
    File(String),
    /// A program did not build; its errors were printed.
    Broken(String, String),
    Task(usize),
}

/// One test's result, kept for JUnit.
struct Record {
    file: String,
    name: String,
    status: Status,
    took: Duration,
    out: String,
    err: String,
    /// Why it was skipped.
    why: String,
}

/// Prints events in order as their results come in.
struct Printer {
    format: Format,
    pretty: bool,
    single: bool,
    fail_fast: bool,
    events: Vec<Event>,
    next: usize,
    tasks: Vec<Arc<Task>>,
    results: Vec<Option<Outcome>>,
    rx: mpsc::Receiver<(usize, Outcome)>,
    /// The files whose results were printed.
    files: usize,
    /// A file's name, until there is something to print under it: a test left out by
    /// `--changed` is only counted.
    heading: Option<String>,
    passed: usize,
    failed: usize,
    ignored: usize,
    skipped: usize,
    unchanged: usize,
    /// Those of them that used files, the clock or another program when they passed.
    unchanged_outside: usize,
    /// The files with a program that did not build.
    broken_files: Vec<String>,
    stopped: bool,
    records: Vec<Record>,
}

impl Printer {
    /// A test with nothing to run, whose result is known.
    fn settled(&mut self, file: &str, name: &str, outcome: Outcome) {
        self.events.push(Event::Task(self.tasks.len()));
        self.tasks.push(Arc::new(Task { file: file.to_string(), name: name.to_string(), exe: PathBuf::new(), only: None, serial: false, timeout: None, run: false, color: false, key: None }));
        self.results.push(Some(outcome));
    }

    /// Prints every event whose result is known; with `wait`, waits for them all.
    fn advance(&mut self, wait: bool) {
        while self.next < self.events.len() && !self.stopped {
            if let Event::Task(id) = self.events[self.next] {
                while self.results[id].is_none() {
                    let got = if wait { self.rx.recv().ok() } else { self.rx.try_recv().ok() };
                    match got {
                        Some((i, o)) => self.results[i] = Some(o),
                        None => return,
                    }
                }
            }
            self.print(self.next);
            self.next += 1;
        }
    }

    fn print(&mut self, at: usize) {
        let p = ui::Paint::of(ui::Stream::Out);
        let silent = match self.events[at] {
            Event::File(_) => true,
            Event::Broken(..) => false,
            Event::Task(id) => matches!(self.results[id].as_ref().unwrap().status, Status::NotRun | Status::Unchanged { .. }),
        };
        if let Some(f) = self.heading.take_if(|_| !silent) {
            println!("{}", if self.pretty { p.bold(&f) } else { f });
        }
        match &self.events[at] {
            Event::File(f) => {
                self.files += 1;
                if self.format == Format::Text && !self.single {
                    self.heading = Some(f.clone());
                }
            }
            Event::Broken(file, what) => {
                if !self.broken_files.contains(file) {
                    self.broken_files.push(file.clone());
                }
                match self.format {
                    Format::Text if self.pretty => println!("  {} {}", p.bold_red("✗"), p.red(&format!("{} did not build", what))),
                    Format::Text => {}
                    Format::Json => println!("{}", obj([("type", "build".into()), ("file", file.as_str().into()), ("name", what.as_str().into()), ("result", "failed".into())]).text()),
                    Format::Junit => self.records.push(Record { file: file.clone(), name: format!("{} (build)", what), status: Status::Failed, took: Duration::ZERO, out: String::new(), err: "did not build".into(), why: String::new() }),
                }
                if self.fail_fast {
                    self.stopped = true;
                }
            }
            Event::Task(id) => {
                let id = *id;
                let task = self.tasks[id].clone();
                let o = self.results[id].take().unwrap();
                match o.status {
                    Status::Passed => self.passed += 1,
                    Status::Failed | Status::TimedOut => self.failed += 1,
                    Status::Ignored => self.ignored += 1,
                    Status::NotRun => return,
                    Status::Skipped => self.skipped += 1,
                    Status::Unchanged { outside } => {
                        self.unchanged += 1;
                        self.unchanged_outside += outside as usize;
                        if self.format == Format::Text {
                            return;
                        }
                    }
                }
                let mut err = String::from_utf8_lossy(&o.err).to_string();
                let why = if o.status == Status::Skipped { o.note.clone().unwrap_or_default() } else { String::new() };
                if let Some(n) = o.note.as_ref().filter(|_| o.status != Status::Skipped) {
                    if !err.is_empty() && !err.ends_with('\n') {
                        err.push('\n');
                    }
                    err.push_str(&format!("{}\n", n));
                }
                let out = String::from_utf8_lossy(&o.out).to_string();
                match self.format {
                    Format::Text if self.pretty => {
                        let time = p.dim(&format!("  {}", ui::duration(o.took)));
                        match o.status {
                            Status::Passed => println!("  {} {}{}", p.bold_green("✓"), task.name, time),
                            Status::Ignored => println!("  {} {}", p.dim("-"), p.dim(&format!("{}  ignored", task.name))),
                            Status::Skipped => println!("  {} {}  {}", p.bold_yellow("-"), task.name, p.dim(&format!("skipped: {}", why))),
                            _ => {
                                let why = if o.status == Status::TimedOut { p.red("  timed out") } else { String::new() };
                                println!("  {} {}{}{}", p.bold_red("✗"), p.red(&task.name), time, why);
                                let all = format!("{}{}", out, err);
                                for line in all.trim_end().lines() {
                                    println!("      {}", line);
                                }
                            }
                        }
                    }
                    Format::Text => {
                        let mut so = std::io::stdout().lock();
                        let _ = so.write_all(out.as_bytes());
                        let _ = so.flush();
                        drop(so);
                        if !err.is_empty() {
                            let _ = std::io::stderr().write_all(err.as_bytes());
                        }
                        let word = match o.status {
                            Status::Passed => "ok      ",
                            Status::Ignored => "ignored ",
                            Status::Skipped => "skipped ",
                            _ => "FAILED  ",
                        };
                        let why = if why.is_empty() { why } else { format!(": {}", why) };
                        println!("{}{}{}", word, task.name, why);
                    }
                    Format::Json => {
                        let result = match o.status {
                            Status::Passed => "ok",
                            Status::Ignored => "ignored",
                            Status::Skipped => "skipped",
                            Status::TimedOut => "timeout",
                            Status::Unchanged { .. } => "unchanged",
                            _ => "failed",
                        };
                        let mut j = vec![
                            ("type", "test".into()),
                            ("file", task.file.as_str().into()),
                            ("name", task.name.as_str().into()),
                            ("result", result.into()),
                            ("duration_ms", Json::Num((o.took.as_secs_f64() * 1e6).round() / 1e3)),
                            ("stdout", out.into()),
                            ("stderr", err.into()),
                        ];
                        if o.status == Status::Skipped {
                            j.push(("why", why.into()));
                        }
                        println!("{}", obj(j).text());
                    }
                    Format::Junit => self.records.push(Record { file: task.file.clone(), name: task.name.clone(), status: o.status, took: o.took, out, err, why }),
                }
                if self.fail_fast && matches!(o.status, Status::Failed | Status::TimedOut) {
                    self.stopped = true;
                }
            }
        }
    }
}

fn xml(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' | '\r' => out.push(c),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// JUnit XML, one `testsuite` per file.
fn junit(records: &[Record], took: Duration) -> String {
    let failures = |rs: &[&Record]| rs.iter().filter(|r| matches!(r.status, Status::Failed | Status::TimedOut)).count();
    let all: Vec<&Record> = records.iter().collect();
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str(&format!("<testsuites name=\"uni test\" tests=\"{}\" failures=\"{}\" time=\"{:.3}\">\n", all.len(), failures(&all), took.as_secs_f64()));
    let mut files: Vec<&str> = vec![];
    for r in records {
        if !files.contains(&r.file.as_str()) {
            files.push(&r.file);
        }
    }
    for f in files {
        let rs: Vec<&Record> = records.iter().filter(|r| r.file == f).collect();
        let time: f64 = rs.iter().map(|r| r.took.as_secs_f64()).sum();
        let skipped = rs.iter().filter(|r| matches!(r.status, Status::Ignored | Status::Skipped | Status::Unchanged { .. })).count();
        s.push_str(&format!("  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" skipped=\"{}\" time=\"{:.3}\">\n", xml(f), rs.len(), failures(&rs), skipped, time));
        for r in rs {
            s.push_str(&format!("    <testcase name=\"{}\" classname=\"{}\" time=\"{:.3}\"", xml(&r.name), xml(f), r.took.as_secs_f64()));
            let body = match r.status {
                Status::Failed => format!("      <failure message=\"failed\">{}</failure>\n", xml(&r.err)),
                Status::TimedOut => format!("      <failure message=\"timed out\">{}</failure>\n", xml(&r.err)),
                Status::Ignored => "      <skipped/>\n".to_string(),
                Status::Skipped => format!("      <skipped message=\"{}\"/>\n", xml(&r.why)),
                Status::Unchanged { .. } => "      <skipped message=\"unchanged\"/>\n".to_string(),
                _ => String::new(),
            };
            let mut inner = body;
            if !r.out.is_empty() {
                inner.push_str(&format!("      <system-out>{}</system-out>\n", xml(&r.out)));
            }
            if !r.err.is_empty() && !matches!(r.status, Status::Failed | Status::TimedOut) {
                inner.push_str(&format!("      <system-err>{}</system-err>\n", xml(&r.err)));
            }
            if inner.is_empty() {
                s.push_str("/>\n");
            } else {
                s.push_str(&format!(">\n{}    </testcase>\n", inner));
            }
        }
        s.push_str("  </testsuite>\n");
    }
    s.push_str("</testsuites>\n");
    s
}

/// A file `uni test` looks at: on disk, or a standard library module.
struct TestFile {
    path: String,
    root: Option<PathBuf>,
    text: String,
    std_module: Option<String>,
    /// The systems its name says it is for (`notify.macos.uni`), when this one isn't among them.
    only_for: Option<String>,
}

fn test_files(o: &Options) -> Vec<TestFile> {
    if o.std {
        return crate::modules::std_sources().into_iter().map(|(n, t)| TestFile { path: format!("<std>/{}.uni", n), root: None, text: t.to_string(), std_module: Some(n.to_string()), only_for: None }).collect();
    }
    crate::uni_files(&o.paths)
        .into_iter()
        .filter_map(|(path, root)| match std::fs::read_to_string(crate::entry_path(&path)) {
            Ok(text) => {
                let only_for = crate::targets::systems_of_file(Path::new(&path)).filter(|(_, s)| !s.contains(&crate::targets::current())).map(|(_, s)| s.join(", "));
                Some(TestFile { path, root, text, std_module: None, only_for })
            }
            Err(e) => {
                ui::error(&format!("cannot read {}: {}", path, e));
                None
            }
        })
        .collect()
}

fn run_tests(o: &Options) -> i32 {
    let single = !o.std && o.paths.len() == 1 && !Path::new(&o.paths[0]).is_dir();
    let pretty = o.format == Format::Text && ui::fancy(ui::Stream::Out);
    let started = Instant::now();
    let wanted = |name: &str| o.filter.as_deref().map(|f| name.contains(f)).unwrap_or(true);
    let dir = crate::scratch_dir();
    let mut coverage = if o.coverage && !o.list {
        match Coverage::new(dir.join("coverage")) {
            Ok(c) => Some(c),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                ui::error(&e);
                return 2;
            }
        }
    } else {
        None
    };
    let queue = Arc::new(Queue { items: Mutex::new((VecDeque::new(), false)), ready: Condvar::new(), serial: RwLock::new(()), stop: AtomicBool::new(false), dir: dir.clone() });
    let (tx, rx) = mpsc::channel();
    let workers: Vec<_> = if o.list {
        vec![]
    } else {
        (0..o.jobs)
            .map(|_| {
                let (q, tx) = (queue.clone(), tx.clone());
                std::thread::spawn(move || worker(q, tx))
            })
            .collect()
    };
    drop(tx);
    let mut pr = Printer { format: o.format, pretty, single, fail_fast: o.fail_fast, events: vec![], next: 0, tasks: vec![], results: vec![], rx, files: 0, heading: None, passed: 0, failed: 0, ignored: 0, skipped: 0, unchanged: 0, unchanged_outside: 0, broken_files: vec![], stopped: false, records: vec![] };
    // Built programs stay until their tests are done.
    let mut keep: Vec<crate::Artifact> = vec![];
    let mut count = 0;
    let color = if pretty { ui::fancy(ui::Stream::Out) } else { o.format == Format::Text && ui::fancy(ui::Stream::Err) };
    let opts = BuildOptions { test: true, ..o.build.clone() };
    let mut listed = vec![];
    for f in test_files(o) {
        if pr.stopped {
            break;
        }
        // Files with nothing to run are not read further, built or counted.
        let quick_tests = f.text.lines().any(|l| (l.starts_with("test \"") || (l.starts_with('@') && l.contains("test \""))) && o.filter.as_deref().map(|x| l.contains(x)).unwrap_or(true));
        let quick_docs = f.text.lines().any(|l| {
            let t = l.trim_start();
            (t.starts_with("///") || t.starts_with("//!")) && t.contains("```uni")
        });
        if !quick_tests && !quick_docs && !single {
            continue;
        }
        let (ast, _) = crate::parser::parse_recovering(&f.text, 0, f.text.len());
        // Each test with its number in the program built from the file. One for other systems
        // (`@target`, or the file's name) isn't in that program: it is shown as skipped.
        let mut tests: Vec<(&ast::TestDecl, Result<usize, String>)> = vec![];
        let mut built = 0;
        for t in ast.items.iter().filter_map(|i| if let ast::Item::Test(t) = i { Some(t) } else { None }) {
            let place = match f.only_for.clone().or_else(|| crate::targets::only_for(&t.attrs)) {
                Some(systems) => Err(format!("only for {}", systems)),
                None => {
                    built += 1;
                    Ok(built - 1)
                }
            };
            tests.extend(wanted(&t.name).then_some((t, place)));
        }
        // The examples of a file for other systems use what only they have.
        let docs: Vec<DocTest> = if f.only_for.is_some() { vec![] } else { doc_tests(&f.text, &ast, 0).into_iter().filter(|d| wanted(&d.name)).collect() };
        if tests.is_empty() && docs.is_empty() && !single {
            continue;
        }
        count += 1;
        if o.list {
            for name in tests.iter().map(|(t, _)| t.name.as_str()).chain(docs.iter().map(|d| d.name.as_str())) {
                listed.push((f.path.clone(), name.to_string()));
            }
            continue;
        }
        pr.events.push(Event::File(f.path.clone()));
        let add = |pr: &mut Printer, exe: &Path, only: Option<usize>, name: &str, serial: bool, timeout: Option<Duration>, run: bool, key: Option<String>| {
            let id = pr.tasks.len();
            let task = Arc::new(Task { file: f.path.clone(), name: name.to_string(), exe: exe.to_path_buf(), only, serial, timeout, run, color, key });
            pr.tasks.push(task.clone());
            // With no executable every one had passed, whatever another run has noted since.
            let passed = task.key.as_deref().filter(|_| o.changed).and_then(crate::cache::passed).or(exe.as_os_str().is_empty().then_some(false));
            if let Some(outside) = passed {
                pr.results.push(Some(Outcome::of(Status::Unchanged { outside })));
                pr.events.push(Event::Task(id));
                return;
            }
            pr.results.push(None);
            pr.events.push(Event::Task(id));
            queue.items.lock().unwrap().0.push_back((id, task));
            queue.ready.notify_one();
        };
        let here: Vec<(usize, String)> = tests.iter().filter_map(|(t, place)| Some((*place.as_ref().ok()?, attributes(t)))).collect();
        let made = if here.is_empty() {
            None
        } else {
            let l = if f.std_module.is_some() { load_virtual(&f.path, f.text.clone(), None) } else { crate::load_in(&f.path, f.root.as_deref()) };
            let made = build_for(&l, &opts, coverage.as_mut(), o.changed, &here);
            if made.is_none() {
                pr.events.push(Event::Broken(f.path.clone(), "the tests".into()));
            }
            made
        };
        let (exe, artifact, keys) = made.map_or((None, None, vec![]), |(exe, artifact, keys)| (Some(exe), artifact, keys));
        keep.extend(artifact);
        let mut keys = keys.into_iter();
        for (t, place) in &tests {
            match (place, &exe) {
                (Err(why), _) => pr.settled(&f.path, &t.name, Outcome { note: Some(why.clone()), ..Outcome::of(Status::Skipped) }),
                (Ok(n), Some(exe)) => {
                    let serial = t.attrs.iter().any(|a| a.name == "serial");
                    let timeout = t.attrs.iter().find(|a| a.name == "timeout").and_then(|a| a.arg.as_deref()?.parse::<f64>().ok()).map(Duration::from_secs_f64).or(o.timeout);
                    add(&mut pr, exe, Some(*n), &t.name, serial, timeout, true, keys.next().flatten());
                }
                (Ok(_), None) => {}
            }
        }
        if !docs.is_empty() {
            let module = match &f.std_module {
                Some(m) => Some(m.clone()),
                None => module_path(Path::new(&crate::entry_path(&f.path)), &crate::modules::project_root(Path::new(&crate::entry_path(&f.path)), f.root.as_deref())),
            };
            let n_lines = f.text.split('\n').count();
            let path = if f.std_module.is_some() { f.path.clone() } else { crate::entry_path(&f.path) };
            // The blocks without a `main` are one program; each with a `main` is its own.
            let shared: Vec<&DocTest> = docs.iter().filter(|d| !d.ignore && !d.has_main).collect();
            let keyed: Vec<(usize, String)> = (0..shared.len()).map(|n| (n, String::new())).collect();
            let mut shared_exe: Option<Option<(PathBuf, Vec<Option<String>>)>> = None;
            for d in &docs {
                if d.ignore {
                    pr.settled(&f.path, &d.name, Outcome::of(Status::Ignored));
                    continue;
                }
                if d.has_main {
                    let l = load_virtual(&path, doc_program(n_lines, &[d], module.as_deref()), f.root.as_deref());
                    match build_for(&l, &BuildOptions { test: false, ..o.build.clone() }, coverage.as_mut(), o.changed, &[(0, String::new())]) {
                        Some((exe, artifact, mut keys)) => {
                            add(&mut pr, &exe, None, &d.name, false, o.timeout, !d.no_run, keys.remove(0));
                            keep.extend(artifact);
                        }
                        None => pr.events.push(Event::Broken(f.path.clone(), d.name.clone())),
                    }
                    continue;
                }
                if shared_exe.is_none() {
                    let l = load_virtual(&path, doc_program(n_lines, &shared, module.as_deref()), f.root.as_deref());
                    shared_exe = Some(match build_for(&l, &opts, coverage.as_mut(), o.changed, &keyed) {
                        Some((exe, artifact, keys)) => {
                            keep.extend(artifact);
                            Some((exe, keys))
                        }
                        None => {
                            pr.events.push(Event::Broken(f.path.clone(), "the doc tests".into()));
                            None
                        }
                    });
                }
                if let Some(Some((exe, keys))) = &shared_exe {
                    let n = shared.iter().position(|s| std::ptr::eq(*s, d)).unwrap_or(0);
                    add(&mut pr, exe, Some(n), &d.name, false, o.timeout, !d.no_run, keys[n].clone());
                }
            }
        }
        pr.advance(false);
    }
    if o.list {
        for (file, name) in &listed {
            match o.format {
                Format::Json => println!("{}", obj([("type", "test".into()), ("file", file.as_str().into()), ("name", name.as_str().into())]).text()),
                _ if single => println!("{}", name),
                _ => println!("{}: {}", file, name),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        return 0;
    }
    queue.items.lock().unwrap().1 = true;
    queue.ready.notify_all();
    pr.advance(true);
    if pr.stopped {
        queue.stop.store(true, Ordering::SeqCst);
    }
    for w in workers {
        let _ = w.join();
    }
    drop(keep);
    if pr.tasks.iter().any(|t| t.key.is_some()) {
        crate::cache::prune_tests();
    }
    let (passed, failed, ignored, skipped, broken) = (pr.passed, pr.failed, pr.ignored, pr.skipped, pr.broken_files.len());
    let count = if single { count } else { pr.files };
    let files = ui::plural(count, "file");
    let unchanged = match pr.unchanged_outside {
        0 => format!("{} unchanged", pr.unchanged),
        n => format!("{} unchanged ({} of them use files, the clock or other programs)", pr.unchanged, n),
    };
    match o.format {
        Format::Text if pretty => {
            let p = ui::Paint::of(ui::Stream::Out);
            let mut parts = vec![if passed > 0 { p.bold_green(&format!("{} passed", passed)) } else { p.dim("0 passed") }];
            parts.push(if failed > 0 { p.bold_red(&format!("{} failed", failed)) } else { p.dim("0 failed") });
            if ignored > 0 {
                parts.push(p.bold_yellow(&format!("{} ignored", ignored)));
            }
            if skipped > 0 {
                parts.push(p.bold_yellow(&format!("{} skipped", skipped)));
            }
            if o.changed {
                parts.push(p.dim(&unchanged));
            }
            if broken > 0 {
                parts.push(p.bold_red(&format!("{} did not build", ui::plural(broken, "file"))));
            }
            if pr.stopped {
                parts.push(p.dim("stopped at the first failure"));
            }
            println!("\n {}  {}", parts.join("  "), p.dim(&format!("{} · {}", files, ui::duration(started.elapsed()))));
        }
        Format::Text => {
            let mut line = format!("{} passed, {} failed", passed, failed);
            if ignored > 0 {
                line.push_str(&format!(", {} ignored", ignored));
            }
            if skipped > 0 {
                line.push_str(&format!(", {} skipped", skipped));
            }
            if o.changed {
                line.push_str(&format!(", {}", unchanged));
            }
            if broken > 0 {
                line.push_str(&format!(", {} did not build", ui::plural(broken, "file")));
            }
            if !single {
                line.push_str(&format!(" (in {})", files));
            }
            println!("{}", line);
        }
        Format::Json => {
            let mut j = vec![("type", "summary".into()), ("passed", passed.into()), ("failed", failed.into()), ("ignored", ignored.into()), ("skipped", skipped.into())];
            if o.changed {
                j.extend([("unchanged", pr.unchanged.into()), ("unchanged_outside", pr.unchanged_outside.into())]);
            }
            j.extend([("did_not_build", broken.into()), ("files", count.into()), ("duration_ms", Json::Num((started.elapsed().as_secs_f64() * 1e6).round() / 1e3))]);
            println!("{}", obj(j).text());
        }
        Format::Junit => print!("{}", junit(&pr.records, started.elapsed())),
    }
    let reported = coverage.as_ref().map(|c| c.report(o)).unwrap_or(true);
    let _ = std::fs::remove_dir_all(&dir);
    if !reported {
        return 2;
    }
    if failed > 0 || broken > 0 {
        1
    } else {
        0
    }
}

/// The attributes that say how a test runs, as part of its key: with a shorter `@timeout` it
/// may fail. (`@skip_waits` is in the key already.)
fn attributes(t: &ast::TestDecl) -> String {
    t.attrs.iter().map(|a| format!("@{}({}) ", a.name, a.arg.as_deref().unwrap_or_default())).collect()
}

/// Builds a program: through the build cache, or for coverage in the coverage folder. `tests` are
/// those of its tests to run, each by its number with its attributes; given back is the key of
/// each, where it has one. With `changed` a program whose tests have all passed isn't built, and
/// the path is empty.
#[allow(clippy::type_complexity)]
fn build_for(l: &Loaded, opts: &BuildOptions, coverage: Option<&mut Coverage>, changed: bool, tests: &[(usize, String)]) -> Option<(PathBuf, Option<crate::Artifact>, Vec<Option<String>>)> {
    if let Some(c) = coverage {
        return c.build(l, opts).map(|exe| (exe, None, vec![None; tests.len()]));
    }
    let keys = |of: &[String]| -> Vec<Option<String>> { tests.iter().map(|(n, attributes)| of.get(*n).map(|k| crate::cache::hash(&[k, attributes]))).collect() };
    let needed = |of: &[String]| !changed || keys(of).iter().any(|k| k.as_deref().and_then(crate::cache::passed).is_none());
    let mut asked = crate::TestKeys { keys: vec![], needed: &needed, always: changed };
    let artifact = crate::build_tests(l, opts, Some(&mut asked))?;
    let keys = keys(&asked.keys);
    Some((artifact.as_ref().map(|a| a.exe.clone()).unwrap_or_default(), artifact, keys))
}

// ---------- coverage ----------

/// Line coverage through gcc's `--coverage` and `gcov`. The generated C says with `#line`
/// which Uni line each statement comes from, so `gcov` counts Uni lines.
struct Coverage {
    dir: PathBuf,
    gcov: String,
    built: usize,
}

impl Coverage {
    fn new(dir: PathBuf) -> Result<Coverage, String> {
        let cc = std::env::var("UNI_CC").ok().unwrap_or_else(|| if crate::cache::find_in_path("gcc").is_some() { "gcc".into() } else { crate::c_compiler() });
        let gcov = std::env::var("UNI_GCOV").ok().unwrap_or_else(|| "gcov".into());
        let _ = std::fs::create_dir_all(&dir);
        let probe = dir.join("probe.c");
        let _ = std::fs::write(&probe, "int main(void) { return 0; }\n");
        let ok = Command::new(&cc).arg("--coverage").arg(&probe).arg("-o").arg(dir.join("probe")).output().map(|o| o.status.success()).unwrap_or(false);
        let has_gcov = crate::cache::find_in_path(&gcov).is_some() || Path::new(&gcov).is_file();
        for f in ["probe.c", "probe", "probe-probe.gcno", "probe.gcno"] {
            let _ = std::fs::remove_file(dir.join(f));
        }
        if !ok || !has_gcov {
            let what = if !ok { format!("the C compiler `{}` cannot build with `--coverage`", cc) } else { format!("`{}` is not installed", gcov) };
            return Err(format!("`uni test --coverage` needs gcc (or a clang with its profile runtime) and gcov: {}; set UNI_CC to choose the compiler and UNI_GCOV the gcov to use", what));
        }
        // The coverage builds use this compiler; set before any test runs.
        std::env::set_var("UNI_CC", &cc);
        Ok(Coverage { dir, gcov, built: 0 })
    }

    /// A debug build with `--coverage`, its counts kept beside it in the coverage folder.
    fn build(&mut self, l: &Loaded, opts: &BuildOptions) -> Option<PathBuf> {
        let test = opts.test;
        let program = crate::front_end(l, test, false)?;
        let copts = crate::codegen::Options { release: false, test, lines: true, dev: false, android_app: false, mark_places: false };
        let c = crate::codegen::generate(&program, &l.src, &copts);
        // After each function the C's own lines are named again, so the code between
        // functions is not counted as the Uni lines after the last statement. A function's
        // first lines are given its first statement's line, where gcov counts its entry.
        let lines: Vec<&str> = c.lines().collect();
        let mut fixed = String::with_capacity(c.len() + c.len() / 8);
        for (i, line) in lines.iter().enumerate() {
            if !line.starts_with(' ') && !line.starts_with('#') && line.ends_with('{') && line.contains('(') {
                let first = lines[i + 1..].iter().take_while(|l| !l.starts_with('}')).find(|l| l.starts_with("#line "));
                if let Some(directive) = first {
                    fixed.push_str(directive);
                    fixed.push('\n');
                }
            }
            fixed.push_str(line);
            fixed.push('\n');
            if line.starts_with('}') {
                fixed.push_str("#line 1 \"uni-generated.c\"\n");
            }
        }
        self.built += 1;
        let name = format!("t{}", self.built);
        let exe = self.dir.join(&name);
        // Compiled to a named object, then linked: gcc and clang both name the counts files
        // after the object (`t1.gcno`, `t1.gcda`), here in the coverage folder. Compiling and
        // linking in one step, clang names them after a temporary object somewhere else.
        let c_path = self.dir.join(format!("{}.c", name));
        let obj = self.dir.join(format!("{}.o", name));
        if let Err(e) = std::fs::write(&c_path, &fixed) {
            ui::error(&format!("cannot write {}: {}", c_path.display(), e));
            return None;
        }
        let cc = crate::cc_of(opts);
        let mut compile = Command::new(&cc);
        compile.args(crate::c_flags(opts)).arg("--coverage");
        if !program.c_headers.is_empty() {
            let d = Path::new(&l.src.path).parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new("."));
            compile.arg(format!("-I{}", d.canonicalize().unwrap_or(d.to_path_buf()).display()));
        }
        compile.arg("-c").arg(&c_path).arg("-o").arg(&obj);
        let native = crate::native_link(l, opts)?;
        let mut link = Command::new(&cc);
        link.args(crate::c_flags(opts)).arg("--coverage").arg(&obj).args(native.link_args()).arg("-o").arg(&exe);
        for lib in &program.c_links {
            link.arg(format!("-l{}", lib));
        }
        link.arg("-lm");
        for (what, cmd) in [("compile", &mut compile), ("link", &mut link)] {
            match cmd.output() {
                Ok(o) if o.status.success() => {}
                Ok(o) => {
                    ui::error(&format!("internal error: the generated C did not {} for coverage. This is a compiler bug.", what));
                    eprintln!("{}", String::from_utf8_lossy(&o.stderr));
                    eprintln!("the generated C was kept at {}", c_path.display());
                    return None;
                }
                Err(e) => {
                    ui::error(&format!("cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", cc, e));
                    return None;
                }
            }
        }
        Some(exe)
    }

    /// The count of every line of every Uni file the programs ran, from `gcov`.
    /// Also gives, when no Uni line was counted, what went wrong, to say so.
    fn counts(&self) -> (BTreeMap<String, BTreeMap<usize, u64>>, String) {
        let mut out: BTreeMap<String, BTreeMap<usize, u64>> = BTreeMap::new();
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return (out, format!("the coverage folder {} is missing", self.dir.display())) };
        let names: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        let mut gcdas: Vec<PathBuf> = names.iter().filter(|p| p.extension().is_some_and(|x| x == "gcda")).cloned().collect();
        gcdas.sort();
        let mut why = if gcdas.is_empty() {
            let mut listed: Vec<String> = names.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            listed.sort();
            format!("the tests wrote no .gcda files into {} (it holds: {})", self.dir.display(), listed.join(", "))
        } else {
            String::new()
        };
        let mut seen: Vec<String> = vec![];
        for g in gcdas {
            // Run from the folder the `#line` paths are relative to: LLVM's gcov (macOS)
            // prints no counts for a source file it cannot open. `-o` finds the notes file.
            let o = match Command::new(&self.gcov).arg("-t").arg("-o").arg(&self.dir).arg(&g).output() {
                Ok(o) => o,
                Err(e) => {
                    why = format!("cannot run `{}`: {}", self.gcov, e);
                    continue;
                }
            };
            let text = String::from_utf8_lossy(&o.stdout);
            if !text.contains("Source:") {
                let first: Vec<&str> = text.lines().take(3).collect();
                why = format!("`{} -t {}` exited with {} and printed {:?}, {:?}", self.gcov, g.file_name().unwrap().to_string_lossy(), o.status, first.join(" / "), String::from_utf8_lossy(&o.stderr).trim());
            }
            let mut file: Option<String> = None;
            for line in text.lines() {
                let mut parts = line.splitn(3, ':');
                let (Some(count), Some(num), rest) = (parts.next(), parts.next(), parts.next()) else { continue };
                let (count, num) = (count.trim(), num.trim());
                if num == "0" {
                    if let Some(src) = rest.and_then(|r| r.strip_prefix("Source:")) {
                        if seen.len() < 8 && !seen.iter().any(|x| x == src) {
                            seen.push(src.to_string());
                        }
                        file = if src.ends_with(".uni") && !src.starts_with("<std>") { Some(src.to_string()) } else { None };
                    }
                    continue;
                }
                let Some(f) = &file else { continue };
                if count == "-" {
                    continue;
                }
                let Ok(n) = num.parse::<usize>() else { continue };
                let c = if count.starts_with('#') || count.starts_with('=') { 0 } else { count.trim_end_matches('*').parse::<u64>().unwrap_or(0) };
                *out.entry(f.clone()).or_default().entry(n).or_insert(0) += c;
            }
        }
        if why.is_empty() && out.is_empty() {
            why = format!("`{}` counted no line of a .uni file, only of {}", self.gcov, seen.join(", "));
        }
        (out, why)
    }

    /// Prints a line per file and writes the lcov file asked for.
    fn report(&self, o: &Options) -> bool {
        let mut files: Vec<(String, Vec<(usize, u64)>)> = vec![];
        let (counts, why) = self.counts();
        for (path, lines) in counts {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let src: Vec<&str> = text.lines().collect();
            // Lines that hold only a closing bracket, a comment or nothing are not statements.
            let counted: Vec<(usize, u64)> = lines
                .into_iter()
                .filter(|(n, _)| {
                    let Some(l) = src.get(n - 1) else { return false };
                    let t = l.trim();
                    !(t.is_empty() || t.starts_with("//") || t.chars().all(|c| matches!(c, '}' | ')' | ']' | ',' | ' ')))
                })
                .collect();
            if !counted.is_empty() {
                files.push((display(&path), counted));
            }
        }
        if files.is_empty() {
            let why = if why.is_empty() { format!("`{}` counted no line of a .uni file", self.gcov) } else { why };
            ui::warning(&format!("no line was counted: {}", why));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
        let (mut all, mut hit) = (0, 0);
        let p = ui::Paint::of(ui::Stream::Out);
        let pretty = o.format == Format::Text && ui::fancy(ui::Stream::Out);
        let width = files.iter().map(|f| f.0.len()).max().unwrap_or(5).max(5);
        if o.format == Format::Text {
            println!("\n{}", if pretty { p.bold("Coverage") } else { "coverage".to_string() });
        }
        for (path, lines) in &files {
            let h = lines.iter().filter(|l| l.1 > 0).count();
            all += lines.len();
            hit += h;
            match o.format {
                Format::Json => println!("{}", obj([("type", "coverage".into()), ("file", path.as_str().into()), ("lines", lines.len().into()), ("covered", h.into())]).text()),
                Format::Text => println!("  {:<width$}  {:>6}  {}", path, percent(h, lines.len()), p.dim(&format!("{}/{} lines", h, lines.len())), width = width),
                Format::Junit => {}
            }
        }
        if o.format == Format::Text {
            println!("  {:<width$}  {:>6}  {}", "total", percent(hit, all), p.dim(&format!("{}/{} lines", hit, all)), width = width);
        }
        if let Some(out) = &o.coverage_out {
            let mut lcov = String::new();
            for (path, lines) in &files {
                lcov.push_str(&format!("TN:\nSF:{}\n", path));
                for (n, c) in lines {
                    lcov.push_str(&format!("DA:{},{}\n", n, c));
                }
                lcov.push_str(&format!("LF:{}\nLH:{}\nend_of_record\n", lines.len(), lines.iter().filter(|l| l.1 > 0).count()));
            }
            if let Err(e) = std::fs::write(out, lcov) {
                ui::error(&format!("cannot write {}: {}", out, e));
                return false;
            }
        }
        true
    }
}

fn percent(hit: usize, all: usize) -> String {
    if all == 0 {
        "-".into()
    } else {
        format!("{:.1}%", hit as f64 * 100.0 / all as f64)
    }
}

/// A path relative to the current folder when it is inside it.
fn display(path: &str) -> String {
    if let Ok(cwd) = std::env::current_dir().and_then(|d| d.canonicalize()) {
        if let Ok(rel) = Path::new(path).strip_prefix(&cwd) {
            return rel.display().to_string();
        }
    }
    path.to_string()
}

// ---------- benchmarks ----------

/// A time per call in nanoseconds, for people.
fn per_call(ns: f64) -> String {
    if ns < 1e3 {
        format!("{:.1} ns", ns)
    } else if ns < 1e6 {
        format!("{:.2} µs", ns / 1e3)
    } else if ns < 1e9 {
        format!("{:.2} ms", ns / 1e6)
    } else {
        format!("{:.2} s", ns / 1e9)
    }
}

fn run_benches(o: &Options) -> i32 {
    let pretty = o.format == Format::Text && ui::fancy(ui::Stream::Out);
    let p = ui::Paint::of(ui::Stream::Out);
    let opts = BuildOptions { test: true, ..o.build.clone() };
    let (mut count, mut broken, mut ran) = (0, 0, 0);
    for (file, root) in crate::uni_files_for_system(&o.paths) {
        let Ok(text) = std::fs::read_to_string(crate::entry_path(&file)) else { continue };
        if !text.lines().any(|l| l.trim() == "@bench") {
            continue;
        }
        count += 1;
        if o.format == Format::Text {
            println!("{}", if pretty { p.bold(&file) } else { file.clone() });
        }
        let l = crate::load_in(&file, root.as_deref());
        let Some(a) = crate::build(&l, &opts) else {
            broken += 1;
            continue;
        };
        let mut cmd = Command::new(&a.exe);
        cmd.env("UNI_BENCH", "1").stdout(Stdio::piped());
        if let Some(f) = &o.filter {
            cmd.env("UNI_TEST_FILTER", f);
        }
        let Ok(mut child) = cmd.spawn() else {
            ui::error(&format!("cannot run {}", a.exe.display()));
            broken += 1;
            continue;
        };
        use std::io::BufRead;
        let rows: Vec<String> = std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()).collect();
        let status = child.wait();
        for row in rows {
            let f: Vec<&str> = row.split('\t').collect();
            if f.len() != 8 || f[0] != "bench" {
                println!("{}", row);
                continue;
            }
            ran += 1;
            let num = |i: usize| f[i].parse::<f64>().unwrap_or(0.0);
            let (median, min, max, mad) = (num(2), num(3), num(4), num(5));
            match o.format {
                Format::Json => {
                    let j = obj([
                        ("type", "bench".into()),
                        ("file", file.as_str().into()),
                        ("name", f[1].into()),
                        ("median_ns", Json::Num(median)),
                        ("min_ns", Json::Num(min)),
                        ("max_ns", Json::Num(max)),
                        ("mad_ns", Json::Num(mad)),
                        ("iterations", Json::Num(num(6))),
                        ("samples", Json::Num(num(7))),
                    ]);
                    println!("{}", j.text());
                }
                _ => {
                    let spread = format!("± {}  ({} .. {}, {} × {})", per_call(mad), per_call(min), per_call(max), f[6], f[7]);
                    if pretty {
                        println!("  {:<32} {:>12}/call  {}", f[1], p.bold(&per_call(median)), p.dim(&spread));
                    } else {
                        println!("bench   {:<32} {:>12}/call  {}", f[1], per_call(median), spread);
                    }
                }
            }
        }
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => {
                // Said, so that a program that dies is not just counted.
                let how = match (s.code(), signal_of(&s)) {
                    (Some(c), _) => format!("stopped with status {}", c),
                    (None, Some(n)) => format!("was killed by {}", signal_text(n)),
                    _ => "stopped".to_string(),
                };
                ui::error(&format!("the benchmarks of {} {}", file, how));
                broken += 1;
            }
            Err(e) => {
                ui::error(&format!("the benchmarks of {}: {}", file, e));
                broken += 1;
            }
        }
    }
    match o.format {
        Format::Json => println!("{}", obj([("type", "summary".into()), ("benchmarks", ran.into()), ("failed", broken.into()), ("files", count.into())]).text()),
        _ => {
            let line = format!("{} in {}{}", ui::plural(ran, "benchmark"), ui::plural(count, "file"), if broken > 0 { format!(", {} failed", ui::plural(broken, "program")) } else { String::new() });
            if pretty {
                println!("\n {}", p.dim(&line));
            } else {
                println!("{}", line);
            }
        }
    }
    if broken > 0 {
        1
    } else {
        0
    }
}
