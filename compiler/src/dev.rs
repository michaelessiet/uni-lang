//! Running a program while it is being written: `uni run --watch` restarts it when a file
//! changes, and `uni dev` puts the changed code into the running program and keeps its state
//! (docs/live-reload.md).

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime};

use crate::ui;
use crate::{BuildOptions, Loaded};

/// The files a program is made of, to watch: its own source files, its `uni.toml`, and its
/// assets and their folders when it reads assets.
pub(crate) fn sources(l: &Loaded, entry: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = l.src.files.iter().filter(|f| !f.path.starts_with('<')).map(|f| PathBuf::from(&f.path)).collect();
    let entry = PathBuf::from(crate::entry_path(entry));
    if !files.contains(&entry) {
        files.push(entry.clone());
    }
    let root = crate::modules::project_root(&entry, None);
    let toml = root.join("uni.toml");
    if toml.is_file() {
        files.push(toml);
    }
    // A program that reads assets is run again when one changes, and when one is added or
    // removed (its folder changes).
    if uses_assets(l) {
        let folder = crate::assets::folder(&root);
        for name in crate::assets::list(&root) {
            files.push(folder.join(name));
        }
        let mut dirs = vec![folder.clone()];
        while let Some(d) = dirs.pop() {
            if let Ok(rd) = std::fs::read_dir(&d) {
                dirs.extend(rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()));
            }
            files.push(d);
        }
    }
    files
}

/// Of the files an event was seen for, those that really changed: a source file whose text
/// is the one the program was built from did not (an editor saving it again, or a burst of
/// events for one change).
fn really_changed(src: &crate::source::Source, files: Vec<PathBuf>) -> Vec<PathBuf> {
    files
        .into_iter()
        .filter(|p| {
            let name = p.to_string_lossy();
            match src.files.iter().position(|f| f.path == name) {
                Some(i) => std::fs::read_to_string(p).map(|now| now != src.file_text(i)).unwrap_or(true),
                None => true,
            }
        })
        .collect()
}

/// Whether a program reads assets (`std assets`, which `ui` brings).
fn uses_assets(l: &Loaded) -> bool {
    l.mods.iter().any(|m| m.name == "assets" && m.root.as_os_str() == "<std>")
}

/// Whether a changed file is one of the program's assets.
fn is_asset(entry: &str, p: &Path) -> bool {
    let root = crate::modules::project_root(Path::new(&crate::entry_path(entry)), None);
    let folder = crate::assets::folder(&root);
    p.starts_with(&folder) || p.canonicalize().ok().zip(folder.canonicalize().ok()).is_some_and(|(p, f)| p.starts_with(f))
}

/// How long a burst of file events must be quiet before the files are read: a write the
/// kernel tells of is waited for until the file is closed (inotify), so a little is enough
/// for an editor's rename to follow; kqueue does not say when a file is closed; looking at
/// the files' times needs longer to see a write that is still going on.
fn quiet(w: &crate::watch::Watcher) -> Duration {
    Duration::from_millis(if w.sees_closes() { 1 } else if w.evented() { 3 } else { 15 })
}

/// How a program ended, for people.
fn ended(status: std::process::ExitStatus) -> String {
    match status.code() {
        Some(0) => "the program finished".to_string(),
        Some(n) => format!("the program stopped with status {}", n),
        None => "the program was stopped by a signal".to_string(),
    }
}

/// Waits until a file changes for real (`really_changed`), calling `check` now and then to
/// look at the program. Each change is waited on until its burst of events is over. A file
/// written since `since`, when this round began reading the files, counts too: the program
/// runs before the files are watched again, and a change made in between is told of by no
/// event.
fn wait_for_change(w: &mut crate::watch::Watcher, src: &crate::source::Source, check: &mut dyn FnMut(), phases: &mut Phases, since: SystemTime) -> Vec<PathBuf> {
    let mut early = w.changed_since(since);
    loop {
        let seen = if early.is_empty() { w.wait(Duration::from_millis(100)) } else { std::mem::take(&mut early) };
        check();
        if seen.is_empty() {
            continue;
        }
        phases.seen(&seen);
        let mut all = seen;
        for p in w.settle(quiet(w), Duration::from_millis(500)) {
            if !all.contains(&p) {
                all.push(p);
            }
        }
        phases.settled = Some(Instant::now());
        let now = really_changed(src, all);
        if !now.is_empty() {
            return now;
        }
    }
}

fn short(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

/// One line about what `--watch` or `dev` just did, on standard error.
pub(crate) fn note(symbol: &str, text: &str) {
    if ui::fancy(ui::Stream::Err) {
        let p = ui::Paint::of(ui::Stream::Err);
        eprintln!("{} {}", p.bold_cyan(symbol), text);
    } else {
        eprintln!("uni: {}", text);
    }
}

fn stop(child: &mut Option<Child>) {
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// `uni run --watch FILE [ARGS]`: builds and runs, and does so again whenever a file of the
/// program changes. While the program has errors they are shown and the last good build
/// keeps running. State is lost at each restart; `uni dev` keeps it.
pub fn run_watch(file: &str, args: &[String], opts: &BuildOptions) -> i32 {
    let mut child: Option<Child> = None;
    let mut first = true;
    let mut why: Vec<PathBuf> = vec![];
    let mut watcher = crate::watch::Watcher::new();
    loop {
        let started = Instant::now();
        let since = SystemTime::now();
        let l = crate::load(file);
        watcher.watch(&sources(&l, file));
        match crate::build(&l, opts) {
            Some(a) => {
                stop(&mut child);
                match Command::new(crate::run_path(&a.exe, file)).args(args).env("UNI_LINE_OUTPUT", "1").spawn() {
                    Ok(c) => child = Some(c),
                    Err(e) => {
                        ui::error(&format!("cannot run {}: {}", a.exe.display(), e));
                        return 2;
                    }
                }
                if !first {
                    let names: Vec<String> = why.iter().map(|p| short(p)).collect();
                    note("↻", &format!("restarted after a change to {} ({})", names.join(", "), ui::duration(started.elapsed())));
                }
            }
            None => {
                if child.is_some() {
                    note("•", "the last good build keeps running");
                }
            }
        }
        first = false;
        let mut check = || {
            if let Some(c) = child.as_mut() {
                if let Ok(Some(status)) = c.try_wait() {
                    note("■", &format!("{}; waiting for a change", ended(status)));
                    child = None;
                }
            }
        };
        why = wait_for_change(&mut watcher, &l.src, &mut check, &mut Phases::default(), since);
    }
}

// ---------- `uni dev`: live reload ----------

use crate::codegen::{self, DevInfo};
use crate::reload::{Fast, Front};
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

fn dev_options() -> codegen::Options {
    codegen::Options { release: false, test: false, lines: false, dev: true, android_app: false, mark_places: false }
}

/// The `-I` that finds the program's C headers, which are read from its folder.
fn include_flag(entry: &str, program: &crate::ir::Program) -> Option<String> {
    if program.c_headers.is_empty() {
        return None;
    }
    let dir = Path::new(entry).parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new("."));
    Some(format!("-I{}", dir.canonicalize().unwrap_or(dir.to_path_buf()).display()))
}

/// Compiles a version with the runtime precompiled, which every version includes the same.
/// False if that cannot be done: the C compiler is not clang, or it failed.
fn compile_precompiled(c: &codegen::Parts, out: &Path, extra: &[String]) -> bool {
    let cc = crate::c_compiler();
    // The flags that decide how the header is read: the C compiler's own, the form of the
    // runtime, and position-independent code for a library.
    let mut flags = crate::c_flags(&BuildOptions::default());
    flags.extend(extra.iter().filter(|f| f.starts_with("-D") || *f == "-fPIC").cloned());
    let Some(pch) = crate::objects::precompiled(&cc, &flags, &c.runtime) else { return false };
    let dir = crate::scratch_dir();
    let path = dir.join("program.c");
    let ok = std::fs::write(&path, c.program()).is_ok()
        && Command::new(&cc).args(&flags).arg("-include-pch").arg(&pch).arg(&path).arg("-o").arg(out).args(extra).arg("-lm").output().is_ok_and(|o| o.status.success());
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

/// Compiles a version: the host executable, or a library for the running program to load.
fn compile_unit(l: &Loaded, program: &crate::ir::Program, c: &codegen::Parts, host: bool, out: &Path) -> bool {
    let mut extra: Vec<String> = vec![];
    extra.extend(include_flag(&l.src.path, program));
    extra.extend(program.c_links.iter().map(|l| format!("-l{}", l)));
    // Native code (`native.rs`) goes into the host, whose symbols the libraries reach.
    let native = if host { crate::native_link(l, &BuildOptions::default()) } else { None };
    if host && native.is_none() {
        return false;
    }
    if host {
        extra.extend(native.as_ref().map(|n| n.link_args()).unwrap_or_default());
        // The host's symbols (the runtime's state) are what the libraries link against.
        extra.extend(["-DUNI_DEV_HOST".to_string(), "-rdynamic".to_string(), "-ldl".to_string()]);
    } else {
        extra.extend(["-DUNI_DEV_LIB".to_string(), "-shared".to_string(), "-fPIC".to_string()]);
        if cfg!(target_os = "macos") {
            extra.extend(["-undefined".to_string(), "dynamic_lookup".to_string()]);
        }
    }
    compile_precompiled(c, out, &extra) || crate::compile_c(&c.single(), out, &BuildOptions::default(), &extra)
}

/// The flags a library of changed functions is compiled with, the precompiled header (the
/// runtime and the program's C headers, the same for every such library) included.
fn patch_flags(entry: &str, program: &crate::ir::Program) -> Vec<String> {
    let mut flags = crate::c_flags(&BuildOptions::default());
    flags.extend(["-DUNI_DEV_LIB".to_string(), "-fPIC".to_string()]);
    flags.extend(include_flag(entry, program));
    flags
}

/// The C compiler of the libraries of changed functions (`codegen::generate_dev_patch`). Their
/// header (the runtime and the program's C headers, the same for each) is precompiled, and a
/// compiler is started before it is needed and left waiting for the library's C on its
/// standard input: a change does not wait for the compiler to start, which is most of the
/// time it takes to compile a few functions.
#[derive(Default)]
struct PatchCc {
    cc: String,
    flags: Vec<String>,
    header: u64,
    pch: Option<PathBuf>,
    waiting: Option<(Child, PathBuf)>,
    n: u32,
}

impl PatchCc {
    /// Gets the header of this version ready, precompiling it if it is new.
    fn prepare(&mut self, entry: &str, program: &crate::ir::Program, runtime: &str, prelude: &str) {
        let header = format!("{}{}", runtime, prelude);
        let flags = patch_flags(entry, program);
        let key = codegen::fnv(&header) ^ codegen::fnv(&flags.join(" "));
        if key == self.header && self.pch.is_some() {
            return;
        }
        self.stop();
        self.cc = crate::c_compiler();
        self.pch = crate::objects::precompiled(&self.cc, &flags, &header);
        self.flags = flags;
        self.header = key;
    }

    /// Starts a compiler that waits for its input, if none is waiting.
    fn start(&mut self, work: &Path) {
        if let Some((c, _)) = self.waiting.as_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                return;
            }
            self.waiting = None;
        }
        let Some(pch) = &self.pch else { return };
        self.n += 1;
        let obj = work.join(format!("patch{}.o", self.n));
        let child = Command::new(&self.cc)
            .args(&self.flags)
            .arg("-include-pch")
            .arg(pch)
            .args(["-x", "c", "-c", "-", "-o"])
            .arg(&obj)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn();
        if let Ok(c) = child {
            self.waiting = Some((c, obj));
        }
    }

    fn stop(&mut self) {
        if let Some((mut c, _)) = self.waiting.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// Compiles a library: the waiting compiler is given its C, and the object file it makes
    /// is linked by the linker itself. False if that cannot be done here.
    fn compile(&mut self, body: &str, work: &Path, out: &Path) -> bool {
        self.start(work);
        let Some((mut child, obj)) = self.waiting.take() else { return false };
        let written = child.stdin.take().is_some_and(|mut i| i.write_all(body.as_bytes()).is_ok());
        let ok = written && child.wait_with_output().is_ok_and(|o| o.status.success());
        if !ok {
            return false;
        }
        // The library needs nothing but the host's symbols, which it finds when loaded.
        if cfg!(target_os = "linux") && Command::new("ld").arg("-shared").arg("-o").arg(out).arg(&obj).output().is_ok_and(|o| o.status.success()) {
            let _ = std::fs::remove_file(&obj);
            return true;
        }
        let mut link = Command::new(&self.cc);
        link.arg("-shared").arg(&obj).arg("-o").arg(out);
        if cfg!(target_os = "macos") {
            link.args(["-undefined", "dynamic_lookup"]);
        }
        let ok = link.output().is_ok_and(|o| o.status.success());
        let _ = std::fs::remove_file(&obj);
        ok
    }
}

/// Compiles a library of changed functions: by `cc`, or else whole with the C compiler.
fn compile_patch(cc: &mut PatchCc, entry: &str, program: &crate::ir::Program, c: &codegen::Parts, work: &Path, out: &Path) -> bool {
    cc.prepare(entry, program, &c.runtime, &c.prelude);
    if cc.compile(&c.body(), work, out) {
        return true;
    }
    let mut extra: Vec<String> = vec!["-DUNI_DEV_LIB".to_string(), "-shared".to_string(), "-fPIC".to_string()];
    extra.extend(include_flag(entry, program));
    if cfg!(target_os = "macos") {
        extra.extend(["-undefined".to_string(), "dynamic_lookup".to_string()]);
    }
    crate::compile_c(&c.single(), out, &BuildOptions::default(), &extra)
}

/// `UNI_DEV_TIMINGS=1`: where each reload's time went, on standard error after it.
#[derive(Default)]
struct Phases {
    on: bool,
    /// When the change was seen, by the wall clock and this process's.
    seen_ns: u128,
    seen: Option<Instant>,
    /// From the file's time to when the change was seen.
    watch_ms: f64,
    settled: Option<Instant>,
    load: Duration,
    check: Duration,
    codegen: Duration,
    compile: Duration,
    swap: Duration,
}

fn wall_ns() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

impl Phases {
    /// A change was seen in these files.
    fn seen(&mut self, files: &[PathBuf]) {
        self.seen_ns = wall_ns();
        self.seen = Some(Instant::now());
        let newest = files.iter().filter_map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok()).max();
        self.watch_ms = newest.and_then(|t| SystemTime::now().duration_since(t).ok()).map(ms).unwrap_or(0.0);
    }

    /// The phases of the reload that just ended: as one line for people, and as `BENCH`
    /// lines for benchmarks (bench/compare).
    fn report(&mut self) {
        if !self.on || self.seen.is_none() {
            return;
        }
        let settle = match (self.seen, self.settled) {
            (Some(a), Some(b)) => ms(b.saturating_duration_since(a)),
            _ => 0.0,
        };
        let parts = [("watch", self.watch_ms), ("settle", settle), ("load", ms(self.load)), ("check", ms(self.check)), ("codegen", ms(self.codegen)), ("compile", ms(self.compile)), ("swap", ms(self.swap))];
        let line: Vec<String> = parts.iter().map(|(n, v)| format!("{} {:.1} ms", n, v)).collect();
        note("⏱", &format!("phases: {}", line.join(", ")));
        eprintln!("BENCH dev_seen_ns={}", self.seen_ns);
        for (n, v) in parts {
            eprintln!("BENCH dev_{}_ms={:.2}", n, v);
        }
        eprintln!("BENCH dev_loaded_ns={}", wall_ns());
        *self = Phases { on: true, ..Phases::default() };
    }
}

/// Times `f` into `slot`.
fn timed<T>(slot: &mut Duration, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    *slot += t.elapsed();
    out
}

/// The code the running program has, by function: hashes of its text and its signature.
type LoadedFns = std::collections::HashMap<String, (u64, u64)>;

/// The functions of the new version whose code the running program does not have yet.
/// `None` when a function's signature changed: then every caller is compiled again too.
fn changed_fns(loaded: &LoadedFns, new: &DevInfo) -> Option<std::collections::HashSet<String>> {
    let mut out = std::collections::HashSet::new();
    for (name, text, cast) in &new.fns {
        match loaded.get(name) {
            Some((_, c)) if c != cast => return None,
            Some((t, _)) if t == text => {}
            _ => {
                out.insert(name.clone());
            }
        }
    }
    Some(out)
}

/// `a:T,b:U` inside the outermost braces of a layout, as (name, type) pairs.
fn layout_fields(layout: &str) -> Vec<(String, String)> {
    let Some(open) = layout.find('{') else { return vec![] };
    let inner = &layout[open + 1..layout.len().saturating_sub(1)];
    let mut out = vec![];
    let (mut depth, mut start) = (0i32, 0usize);
    let bytes = inner.as_bytes();
    for i in 0..=bytes.len() {
        let c = if i < bytes.len() { bytes[i] } else { b',' };
        match c {
            b'{' | b'(' | b'[' | b'<' => depth += 1,
            b'}' | b')' | b']' | b'>' => depth -= 1,
            b',' if depth == 0 => {
                if let Some((n, t)) = inner[start..i].split_once(':') {
                    out.push((n.to_string(), t.to_string()));
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}

/// A layout as Uni would name the type: `List<i64>` for `uni_List_i64<int64_t>`, roughly.
fn plain_type(layout: &str) -> String {
    let head = layout.split(|c| c == '{' || c == '[' || c == '<').next().unwrap_or(layout);
    let head = head.rsplit("__").next().unwrap_or(head);
    match head {
        "int64_t" => "i64".into(),
        "int32_t" => "i32".into(),
        "uint8_t" => "u8".into(),
        "double" => "f64".into(),
        "uni_String" => "String".into(),
        "uni_str" => "str".into(),
        other => other.trim_start_matches("uni_").replace('_', " ").replace("List ", "List of ").replace("Opt ", "optional "),
    }
}

/// Why the new version's types cannot share values with the running one's, or `None`.
fn layout_change(old: &DevInfo, new: &DevInfo) -> Option<String> {
    for (name, layout) in &new.layouts {
        let Some((_, before)) = old.layouts.iter().find(|(n, _)| n == name) else { continue };
        if before == layout {
            continue;
        }
        let shown = name.rsplit("__").next().unwrap_or(name);
        let (was, now) = (layout_fields(before), layout_fields(layout));
        for (f, t) in &now {
            match was.iter().find(|(n, _)| n == f) {
                None => return Some(format!("`{}` gained the field `{}`", shown, f)),
                Some((_, t0)) if t0 != t && plain_type(t0) != plain_type(t) => return Some(format!("the type of `{}.{}` changed from `{}` to `{}`", shown, f, plain_type(t0), plain_type(t))),
                // The field's own type is one that changed: it is reported under its name.
                Some((_, t0)) if t0 != t => continue,
                _ => {}
            }
        }
        if let Some((f, _)) = was.iter().find(|(f, _)| !now.iter().any(|(n, _)| n == f)) {
            return Some(format!("`{}` lost the field `{}`", shown, f));
        }
        if was.iter().map(|x| &x.0).ne(now.iter().map(|x| &x.0)) {
            return Some(format!("the fields of `{}` changed order", shown));
        }
        if was.is_empty() && now.is_empty() {
            return Some(format!("the variants of `{}` changed", shown));
        }
    }
    // Only nested changes: name the first type that differs.
    new.layouts.iter().find(|(n, l)| old.layouts.iter().any(|(m, k)| m == n && k != l)).map(|(n, _)| format!("`{}` changed", n.rsplit("__").next().unwrap_or(n)))
}

/// The running program, and the connection it reports on.
#[cfg(unix)]
struct Running {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
    stream: UnixStream,
}

#[cfg(unix)]
fn start(exe: &Path, args: &[String], listener: &UnixListener, sock: &Path) -> Option<Running> {
    let child = match Command::new(exe).args(args).env("UNI_DEV_SOCK", sock).env("UNI_LINE_OUTPUT", "1").spawn() {
        Ok(c) => c,
        Err(e) => {
            ui::error(&format!("cannot run {}: {}", exe.display(), e));
            return None;
        }
    };
    listener.set_nonblocking(true).ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                ui::error(&format!("the program did not connect to `uni dev`: {}", e));
                return None;
            }
        }
    };
    stream.set_nonblocking(false).ok()?;
    let reader = stream.try_clone().ok()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    Some(Running { child, lines: rx, stream })
}

#[cfg(unix)]
impl Running {
    /// Waits for a line from the program that starts with one of `wanted`.
    fn expect(&mut self, wanted: &[&str], limit: Duration) -> Option<String> {
        let deadline = Instant::now() + limit;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            match self.lines.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(line) if wanted.iter().any(|w| line.starts_with(w)) => return Some(line),
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(Some(_)) = self.child.try_wait() {
                        return None;
                    }
                }
                Err(_) => return None,
            }
        }
    }

    /// Wakes the program if it waits (in `poll` or a sleep), so that it reaches its next safe
    /// point now (`uni_dev_wake` in runtime_dev.h).
    fn wake(&self) {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        // SIGURG: 23 on Linux, 16 on macOS and the BSDs.
        let sig = if cfg!(target_os = "linux") { 23 } else { 16 };
        unsafe {
            kill(self.child.id() as i32, sig);
        }
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A library defining the functions `ids` and whatever they call that the running program
/// does not have (a function it never reached before), generated with `seed` and the
/// helpers the program has.
fn patch_closed(p: &crate::ir::Program, src: &crate::source::Source, seed: &codegen::Seed, ids: Vec<crate::ir::FnId>, loaded: &LoadedFns, helpers: &std::collections::HashSet<String>, first: Option<(codegen::Parts, DevInfo)>) -> Result<(codegen::Parts, DevInfo), String> {
    let mut ids = ids;
    let mut out = match first {
        Some(x) => x,
        None => codegen::generate_dev_patch(p, src, &dev_options(), seed, &ids, helpers)?,
    };
    let mut by_name: Option<std::collections::HashMap<&str, crate::ir::FnId>> = None;
    loop {
        let defined: std::collections::HashSet<&str> = ids.iter().map(|&i| p.fns[i].c_name.as_str()).collect();
        let missing: Vec<String> = out.1.calls.iter().filter(|n| !loaded.contains_key(*n) && !defined.contains(n.as_str())).cloned().collect();
        if missing.is_empty() {
            return Ok(out);
        }
        let map = by_name.get_or_insert_with(|| p.fns.iter().enumerate().filter(|(_, f)| f.tparams.is_empty() && !f.is_extern).map(|(i, f)| (f.c_name.as_str(), i)).collect());
        for n in &missing {
            match map.get(n.as_str()) {
                Some(&i) => ids.push(i),
                None => return Err(format!("`{}` is called but was not found", n)),
            }
        }
        out = codegen::generate_dev_patch(p, src, &dev_options(), seed, &ids, helpers)?;
    }
}

/// A library of changed functions made from `front`'s program after a change checked body by
/// body: `Ok(None)` when no function's code changed and none moved. With the C names of the
/// functions it defines, and what was generated of them.
#[allow(clippy::too_many_arguments)]
fn fast_patch(front: &Front, ids: &[crate::ir::FnId], loaded: &LoadedFns, lines: u64, seed: &codegen::Seed, helpers: &std::collections::HashSet<String>, cc: &mut PatchCc, work: &Path, lib: &Path, phases: &mut Phases) -> Result<Option<(std::collections::HashSet<String>, DevInfo)>, String> {
    let p = front.program().ok_or("no program")?;
    let src = front.src();
    let ids: Vec<crate::ir::FnId> = ids.iter().copied().filter(|&i| p.fns[i].tparams.is_empty() && !p.fns[i].is_extern).collect();
    let (c, info) = timed(&mut phases.codegen, || codegen::generate_dev_patch(p, src, &dev_options(), seed, &ids, helpers))?;
    // Of those, the ones the running program does not have already.
    let mut differ = std::collections::HashSet::new();
    for (name, text, cast) in &info.fns {
        match loaded.get(name) {
            Some((_, c)) if c != cast => return Err("a function's signature changed".into()),
            Some((t, _)) if t == text => {}
            _ => {
                differ.insert(name.clone());
            }
        }
    }
    if differ.is_empty() && lines == codegen::dev_lines_hash(p, src) {
        return Ok(None);
    }
    let (first, some) = if differ.len() == ids.len() { (Some((c, info)), ids.clone()) } else { (None, ids.iter().copied().filter(|&i| differ.contains(&p.fns[i].c_name)).collect()) };
    let (c, info) = timed(&mut phases.codegen, || patch_closed(p, src, seed, some, loaded, helpers, first))?;
    let defined: std::collections::HashSet<String> = info.fns.iter().map(|f| f.0.clone()).collect();
    let entry = front.loaded().map(|l| l.src.path.clone()).unwrap_or_default();
    if !timed(&mut phases.compile, || compile_patch(cc, &entry, p, &c, work, lib)) {
        return Err("the library did not compile".into());
    }
    Ok(Some((defined, info)))
}

/// `uni dev FILE [ARGS]`: runs a program and, when its files change, puts the new code into
/// it while it runs. Its state is kept where the change allows; otherwise the program is
/// started again, and the reason is given.
/// `uni dev` needs Unix sockets to talk to the running program, so it is not on WASI.
#[cfg(not(unix))]
pub fn run_dev(_file: &str, _args: &[String]) -> i32 {
    ui::error("`uni dev` is not available on this system");
    2
}

#[cfg(unix)]
pub fn run_dev(file: &str, args: &[String]) -> i32 {
    // The program's C headers are read once while it is written, not at every change.
    crate::cimport::remember_probes();
    let mut phases = Phases { on: std::env::var("UNI_DEV_TIMINGS").is_ok_and(|v| v == "1"), ..Phases::default() };
    let dir = crate::scratch_dir();
    // A socket's path must be short, which a scratch folder's often is not.
    let sock = PathBuf::from(format!("/tmp/uni-dev-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&sock);
    let listener = match UnixListener::bind(&sock) {
        Ok(l) => l,
        Err(e) => {
            ui::error(&format!("cannot listen at {}: {}", sock.display(), e));
            return 2;
        }
    };
    let exe = dir.join("host");
    let mut version = 0u32;
    let mut running: Option<Running> = None;
    // What the running program was built from, and the `main` it is actually executing.
    let mut current: Option<DevInfo> = None;
    // What its whole build decided that libraries of changed functions must agree with.
    let mut seed: Option<codegen::Seed> = None;
    let mut loaded = LoadedFns::new();
    // Where the functions the running program has start (`codegen::dev_lines_hash`).
    let mut lines: u64 = 0;
    // The helpers the running program has in cells (`codegen::DevInfo::helpers`).
    let mut helpers: std::collections::HashSet<String> = Default::default();
    let mut front = Front::default();
    let mut patch_cc = PatchCc::default();
    let mut watcher = crate::watch::Watcher::new();
    let mut pending_why: Vec<PathBuf> = vec![];
    let mut first = true;
    loop {
        let started = Instant::now();
        let since = SystemTime::now();
        let names: Vec<String> = pending_why.iter().map(|p| short(p)).collect();
        let changed_text = if names.is_empty() { "a change".to_string() } else { names.join(", ") };
        let alive = running.as_mut().map(|r| matches!(r.child.try_wait(), Ok(None))).unwrap_or(false);
        // Decide how the new version takes over: its code swapped in, `main` started again
        // with the state handed over, or the whole program started again.
        let mut restart_reason: Option<String> = None;
        let mut done = false;
        // Whether the program as it is now was checked whole this round.
        let mut checked = false;
        // The whole program as generated for a change that starts it again from nothing.
        let mut fresh: Option<(codegen::Parts, DevInfo, codegen::Seed)> = None;
        // A changed asset is read again by starting the program again: the code has not
        // changed, and what it read from the asset is in its state.
        let assets_changed: Vec<String> = pending_why.iter().filter(|p| is_asset(file, p)).map(|p| short(p)).collect();
        if alive && !assets_changed.is_empty() {
            restart_reason = Some(format!("the asset{} {} changed", if assets_changed.len() == 1 { "" } else { "s" }, assets_changed.join(", ")));
        } else if let (true, Some(old)) = (alive, current.clone()) {
            version += 1;
            let lib = dir.join(format!("v{}.{}", version, if cfg!(target_os = "macos") { "dylib" } else { "so" }));
            // A change inside function bodies: those are checked again, and only the
            // functions whose code changed are compiled.
            let fast = match (&seed, front.fast(&pending_why)) {
                (_, Fast::Same) => Some(Ok(None)),
                (Some(sd), Fast::Changed(ids)) => {
                    phases.load = front.load_time;
                    phases.check = front.check_time;
                    Some(fast_patch(&front, &ids, &loaded, lines, sd, &helpers, &mut patch_cc, &dir, &lib, &mut phases))
                }
                (_, Fast::Full(why)) => {
                    if phases.on {
                        note("⏱", &format!("checking the whole program: {}", why));
                    }
                    None
                }
                (None, Fast::Changed(_)) => None,
            };
            if let (Some(Err(why)), true) = (&fast, phases.on) {
                note("⏱", &format!("generating the whole program: {}", why));
            }
            match fast {
                Some(Ok(None)) => {
                    note("↻", &format!("{} changed, but not the program's code ({})", changed_text, ui::duration(started.elapsed())));
                    done = true;
                }
                Some(Ok(Some((defined, info)))) => {
                    let r = running.as_mut().unwrap();
                    let swap = Instant::now();
                    let _ = writeln!(r.stream, "load {}", lib.display());
                    r.wake();
                    match r.expect(&["loaded", "failed"], Duration::from_secs(3)) {
                        Some(line) if line.starts_with("loaded") => {
                            phases.swap = swap.elapsed();
                            phases.report();
                            note("↻", &format!("reloaded {} in {} (state kept)", changed_text, ui::duration(started.elapsed())));
                            for (name, text, cast) in &info.fns {
                                if defined.contains(name) {
                                    loaded.insert(name.clone(), (*text, *cast));
                                }
                            }
                            helpers.extend(info.helpers.iter().cloned());
                            if let Some(p) = front.program() {
                                lines = codegen::dev_lines_hash(p, front.src());
                            }
                            done = true;
                        }
                        Some(line) => restart_reason = Some(format!("the new code could not be loaded ({})", line.trim_start_matches("failed "))),
                        None => restart_reason = Some("the program did not reach a point where code can be swapped; a loop that never waits needs `dev.checkpoint()`".to_string()),
                    }
                }
                Some(Err(_)) | None => {}
            }
            if !done && restart_reason.is_none() {
                // The whole program, checked and generated again.
                let t = Instant::now();
                let ok = front.full(file);
                checked = true;
                phases.load = front.load_time;
                phases.check = t.elapsed().saturating_sub(front.load_time);
                let unit = if ok { front.program().map(|p| timed(&mut phases.codegen, || codegen::generate_dev_full(p, front.src(), &dev_options()))) } else { None };
                let layout = unit.as_ref().and_then(|u| layout_change(&old, &u.1)).or_else(|| match (&unit, &seed) {
                    (Some(u), Some(sd)) if !u.2.same_layouts(sd) => Some("`shared` values are laid out differently".to_string()),
                    _ => None,
                });
                let main_changed = unit.as_ref().is_some_and(|u| u.1.main_hash != old.main_hash);
                // Code alone changed: only the functions that differ are compiled.
                let only = if layout.is_none() && !main_changed { unit.as_ref().and_then(|u| changed_fns(&loaded, &u.1)) } else { None };
                // A program that does not hand its state over starts again from nothing: the
                // new host is built, and no library of the whole program is needed.
                let handover = unit.as_ref().is_some_and(|u| old.keeps_state && u.1.keeps_state && old.is_async == u.1.is_async);
                let restarts = (layout.is_some() || main_changed) && !handover;
                let lines_now = front.program().map(|p| codegen::dev_lines_hash(p, front.src())).unwrap_or(0);
                let mut patch_helpers: Vec<String> = vec![];
                let l = front.loaded().expect("loaded");
                let built = unit.filter(|u| {
                    let p = front.program().expect("checked");
                    timed(&mut phases.compile, || match &only {
                        Some(names) if names.is_empty() && lines_now == lines => true,
                        Some(names) => match patch_closed(p, front.src(), &u.2, (0..p.fns.len()).filter(|&i| p.fns[i].tparams.is_empty() && names.contains(&p.fns[i].c_name)).collect(), &loaded, &helpers, None) {
                            Ok((c, info)) => {
                                patch_helpers = info.helpers;
                                compile_patch(&mut patch_cc, &l.src.path, p, &c, &dir, &lib)
                            }
                            Err(_) => false,
                        },
                        None if restarts => true,
                        None => compile_unit(l, p, &u.0, false, &lib),
                    })
                });
                match built {
                    None => {
                        note("•", "the program keeps running the last good code");
                        done = true;
                    }
                    Some((_, new, sd)) if only.as_ref().is_some_and(|n| n.is_empty()) && lines_now == lines => {
                        note("↻", &format!("{} changed, but not the program's code ({})", changed_text, ui::duration(started.elapsed())));
                        current = Some(DevInfo { main_hash: old.main_hash, ..new });
                        seed = Some(sd);
                        done = true;
                    }
                    Some((c, new, sd)) => {
                        let r = running.as_mut().unwrap();
                        if restarts {
                            restart_reason = Some(layout.unwrap_or_else(|| "`main` or a closure changed, and they keep the code they started with".to_string()));
                            fresh = Some((c, new, sd));
                        } else if layout.is_none() && !main_changed {
                            let swap = Instant::now();
                            let _ = writeln!(r.stream, "load {}", lib.display());
                            r.wake();
                            match r.expect(&["loaded", "failed"], Duration::from_secs(3)) {
                                Some(line) if line.starts_with("loaded") => {
                                    phases.swap = swap.elapsed();
                                    phases.report();
                                    note("↻", &format!("reloaded {} in {} (state kept)", changed_text, ui::duration(started.elapsed())));
                                    for (name, text, cast) in &new.fns {
                                        if only.as_ref().is_none_or(|o| o.contains(name)) {
                                            loaded.insert(name.clone(), (*text, *cast));
                                        }
                                    }
                                    lines = lines_now;
                                    if only.is_some() {
                                        helpers.extend(patch_helpers.iter().cloned());
                                    } else {
                                        helpers.extend(new.helpers.iter().cloned());
                                    }
                                    current = Some(DevInfo { main_hash: old.main_hash, ..new });
                                    seed = Some(sd);
                                    done = true;
                                }
                                Some(line) => restart_reason = Some(format!("the new code could not be loaded ({})", line.trim_start_matches("failed "))),
                                None => restart_reason = Some("the program did not reach a point where code can be swapped; a loop that never waits needs `dev.checkpoint()`".to_string()),
                            }
                        } else {
                            // `main` starts again in the new code, and gets its state back from `dev.keep`.
                            let why = layout.clone().unwrap_or_else(|| "`main` or a closure changed".to_string());
                            let _ = writeln!(r.stream, "restart {}", lib.display());
                            r.wake();
                            match r.expect(&["restarted", "failed", "busy"], Duration::from_secs(3)) {
                                Some(line) if line.starts_with("busy") => {
                                    let n = line.trim_start_matches("busy").trim();
                                    let tasks = if n == "1" { "another task was".to_string() } else { format!("{} other tasks were", n) };
                                    restart_reason = Some(format!("{}, and {} still running with values of the old code", why, tasks));
                                }
                                Some(line) if line.starts_with("restarted") => {
                                    let kept = r.expect(&["kept", "lost"], Duration::from_secs(3)).unwrap_or_default();
                                    let state = if let Some(detail) = kept.strip_prefix("kept") {
                                        if detail.trim().is_empty() { "state kept".to_string() } else { format!("state kept; {}", detail.trim()) }
                                    } else if let Some(detail) = kept.strip_prefix("lost") {
                                        format!("state lost: {}", detail.trim())
                                    } else {
                                        "state not handed over: `main` did not call `dev.keep`".to_string()
                                    };
                                    phases.report();
                                    note("↻", &format!("restarted `main` in {}: {} ({})", ui::duration(started.elapsed()), why, state));
                                    loaded = new.fns.iter().map(|(n, t, c)| (n.clone(), (*t, *c))).collect();
                                    lines = lines_now;
                                    helpers = new.helpers.iter().cloned().collect();
                                    current = Some(new);
                                    seed = Some(sd);
                                    done = true;
                                }
                                Some(line) => restart_reason = Some(format!("the new code could not be loaded ({})", line.trim_start_matches("failed "))),
                                None => restart_reason = Some(format!("{}, and the program did not reach `dev.checkpoint(mut state)`", why)),
                            }
                        }
                    }
                }
            }
        }
        if !done {
            // The whole program, built again and started again.
            let ok = if checked { front.program().is_some() } else { front.full(file) };
            let l = front.loaded();
            let unit = match (ok, l, front.program()) {
                (true, Some(l), Some(p)) => {
                    let (c, info, sd) = match fresh.take() {
                        Some(u) => u,
                        None => timed(&mut phases.codegen, || codegen::generate_dev_full(p, front.src(), &dev_options())),
                    };
                    if timed(&mut phases.compile, || compile_unit(l, p, &c, true, &exe)) {
                        Some((info, sd, codegen::dev_lines_hash(p, front.src())))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            match unit {
                Some((info, sd, lines_now)) => {
                    let swap = Instant::now();
                    if let Some(r) = running.take() {
                        r.stop();
                    }
                    running = start(&exe, args, &listener, &sock);
                    let Some(r) = running.as_mut() else { return 2 };
                    let _ = r.expect(&["started"], Duration::from_secs(5));
                    phases.swap = swap.elapsed();
                    loaded = info.fns.iter().map(|(n, t, c)| (n.clone(), (*t, *c))).collect();
                    helpers = info.helpers.iter().cloned().collect();
                    lines = lines_now;
                    current = Some(info);
                    seed = Some(sd);
                    if !first {
                        let why = restart_reason.unwrap_or_else(|| "the program had stopped".to_string());
                        phases.report();
                        note("↻", &format!("restarted: {} ({}, state lost)", why, ui::duration(started.elapsed())));
                    }
                }
                None => {
                    if alive {
                        note("•", "the program keeps running the last good code");
                    }
                }
            }
        }
        first = false;
        phases = Phases { on: phases.on, ..Phases::default() };
        // Wait for the next change; the program ending is told once.
        let Some(l) = front.loaded() else { return 2 };
        let files = sources(l, file);
        watcher.watch(&files);
        // The compiler of the next change's library, ready and waiting.
        if let (Some(p), Some(sd)) = (front.program(), &seed) {
            patch_cc.prepare(&l.src.path, p, &sd.runtime, &sd.prelude);
            patch_cc.start(&dir);
        }
        let mut told = false;
        let mut check = || {
            if let (Some(r), false) = (running.as_mut(), told) {
                if let Ok(Some(status)) = r.child.try_wait() {
                    note("■", &format!("{}; waiting for a change", ended(status)));
                    told = true;
                }
            }
        };
        pending_why = wait_for_change(&mut watcher, front.src(), &mut check, &mut phases, since);
    }
}
