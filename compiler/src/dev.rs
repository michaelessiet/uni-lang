//! Running a program while it is being written: `uni run --watch` restarts it when a file
//! changes, and `uni dev` puts the changed code into the running program and keeps its state
//! (docs/live-reload.md).

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime};

use crate::ui;
use crate::{BuildOptions, Loaded};

/// The files a program is made of, with when each was last written.
pub(crate) fn sources(l: &Loaded, entry: &str) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut files: Vec<PathBuf> = l.src.files.iter().filter(|f| !f.path.starts_with("<std>/")).map(|f| PathBuf::from(&f.path)).collect();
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
    // removed (its folder's time changes).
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
    // A file is stamped after it was read, so a write that ended in between would go unseen.
    // A file whose text on disk is not the text that was read has no stamp, so it counts as
    // changed at once: an editor that empties a file before writing it is caught this way.
    let read: std::collections::HashMap<&str, &str> = l.src.files.iter().map(|f| (f.path.as_str(), &l.src.text[f.base..f.base + f.len])).collect();
    files
        .into_iter()
        .map(|f| {
            let t = stamp(&f);
            let same = match read.get(f.to_string_lossy().as_ref()) {
                Some(text) => std::fs::read_to_string(&f).map(|now| now == *text).unwrap_or(true),
                None => true,
            };
            (f, if same { t } else { None })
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

fn stamp(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The files that were written since `sources` looked at them.
pub(crate) fn changed(files: &[(PathBuf, Option<SystemTime>)]) -> Vec<PathBuf> {
    files.iter().filter(|(p, t)| stamp(p) != *t).map(|(p, _)| p.clone()).collect()
}

fn short(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

/// With `UNI_DEV_TIMINGS=1`, `uni dev` reports where the time of each reload went, one line
/// after its usual one: the file watch (from the file's modification time), loading the
/// sources, checking, generating C, compiling it and loading the library into the program.
static PHASES: std::sync::Mutex<Vec<(&'static str, f64)>> = std::sync::Mutex::new(Vec::new());

fn timings() -> bool {
    std::env::var("UNI_DEV_TIMINGS").is_ok_and(|v| v == "1")
}

fn phase(name: &'static str, since: Instant) {
    if timings() {
        PHASES.lock().unwrap().push((name, since.elapsed().as_secs_f64() * 1000.0));
    }
}

fn report_phases() {
    if timings() {
        let mut p = PHASES.lock().unwrap();
        let text: Vec<String> = p.iter().map(|(n, ms)| format!("{} {:.1} ms", n, ms)).collect();
        if !text.is_empty() {
            note("⏱", &format!("phases: {}", text.join(", ")));
        }
        p.clear();
    }
}

/// How long ago the newest of these files was written: what the watch took to see it.
fn watch_lag_ms(paths: &[PathBuf]) -> Option<f64> {
    let newest = paths.iter().filter_map(|p| std::fs::metadata(p).ok()?.modified().ok()).max()?;
    Some(SystemTime::now().duration_since(newest).ok()?.as_secs_f64() * 1000.0)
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

/// Waits until a source file changes; `exited` is told once if the program ends meanwhile.
fn wait_for_change(files: &[(PathBuf, Option<SystemTime>)], child: &mut Option<Child>, mut on_poll: impl FnMut() -> bool) -> Vec<PathBuf> {
    loop {
        std::thread::sleep(Duration::from_millis(80));
        if let Some(c) = child {
            if let Ok(Some(status)) = c.try_wait() {
                let how = match status.code() {
                    Some(0) => "the program finished".to_string(),
                    Some(n) => format!("the program stopped with status {}", n),
                    None => "the program was stopped by a signal".to_string(),
                };
                note("■", &format!("{}; waiting for a change", how));
                *child = None;
            }
        }
        if !on_poll() {
            return vec![];
        }
        let now = changed(files);
        if !now.is_empty() {
            // Editors write a file in steps: wait until it has settled.
            std::thread::sleep(Duration::from_millis(40));
            return now;
        }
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
    loop {
        let started = Instant::now();
        let l = crate::load(file);
        let files = sources(&l, file);
        match crate::build(&l, opts) {
            Some(a) => {
                stop(&mut child);
                match Command::new(&a.exe).args(args).env("UNI_LINE_OUTPUT", "1").spawn() {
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
        why = wait_for_change(&files, &mut child, || true);
    }
}

// ---------- `uni dev`: live reload ----------

use crate::codegen::{self, DevInfo};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};

/// Builds one version of a program in the reloadable form: the host executable that starts
/// it, or a library with new code for a host that is running.
/// A version of the program, checked and generated but not yet compiled.
struct Unit {
    program: crate::ir::Program,
    c: codegen::Parts,
    info: DevInfo,
}

fn dev_options() -> codegen::Options {
    codegen::Options { release: false, test: false, lines: false, dev: true, android_app: false }
}

fn gen_unit(l: &Loaded) -> Option<Unit> {
    let t = Instant::now();
    let program = crate::front_end(l, false, false)?;
    phase("check", t);
    let t = Instant::now();
    let (c, info) = codegen::generate_dev_parts(&program, &l.src, &dev_options(), None);
    phase("generate C", t);
    Some(Unit { program, c, info })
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
fn compile_unit(l: &Loaded, u: &Unit, c: &codegen::Parts, host: bool, out: &Path) -> bool {
    let program = &u.program;
    let mut extra: Vec<String> = vec![];
    if !program.c_headers.is_empty() {
        let dir = Path::new(&l.src.path).parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new("."));
        extra.push(format!("-I{}", dir.canonicalize().unwrap_or(dir.to_path_buf()).display()));
    }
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
struct Running {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
    stream: UnixStream,
}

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

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `uni dev FILE [ARGS]`: runs a program and, when its files change, puts the new code into
/// it while it runs. Its state is kept where the change allows; otherwise the program is
/// started again, and the reason is given.
pub fn run_dev(file: &str, args: &[String]) -> i32 {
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
    let mut loaded = LoadedFns::new();
    let mut pending_why: Vec<PathBuf> = vec![];
    let mut first = true;
    loop {
        let started = Instant::now();
        if timings() {
            PHASES.lock().unwrap().clear();
        }
        if !pending_why.is_empty() && timings() {
            if let Some(lag) = watch_lag_ms(&pending_why) {
                PHASES.lock().unwrap().push(("watch", lag));
            }
        }
        let l = crate::load(file);
        phase("load sources", started);
        let files = sources(&l, file);
        let names: Vec<String> = pending_why.iter().map(|p| short(p)).collect();
        let changed_text = if names.is_empty() { "a change".to_string() } else { names.join(", ") };
        let alive = running.as_mut().map(|r| matches!(r.child.try_wait(), Ok(None))).unwrap_or(false);
        // Decide how the new version takes over: its code swapped in, `main` started again
        // with the state handed over, or the whole program started again.
        let mut restart_reason: Option<String> = None;
        let mut done = false;
        // A changed asset is read again by starting the program again: the code has not
        // changed, and what it read from the asset is in its state.
        let assets_changed: Vec<String> = pending_why.iter().filter(|p| is_asset(file, p)).map(|p| short(p)).collect();
        if alive && !assets_changed.is_empty() {
            restart_reason = Some(format!("the asset{} {} changed", if assets_changed.len() == 1 { "" } else { "s" }, assets_changed.join(", ")));
        } else if let (true, Some(old)) = (alive, current.clone()) {
            version += 1;
            let lib = dir.join(format!("v{}.{}", version, if cfg!(target_os = "macos") { "dylib" } else { "so" }));
            let unit = gen_unit(&l);
            let layout = unit.as_ref().and_then(|u| layout_change(&old, &u.info));
            let main_changed = unit.as_ref().is_some_and(|u| u.info.main_hash != old.main_hash);
            // Code alone changed: only the functions that differ are compiled.
            let only = if layout.is_none() && !main_changed { unit.as_ref().and_then(|u| changed_fns(&loaded, &u.info)) } else { None };
            let built = unit.filter(|u| match &only {
                Some(names) if names.is_empty() => true,
                Some(names) => {
                    let t = Instant::now();
                    let c = codegen::generate_dev_parts(&u.program, &l.src, &dev_options(), Some(names)).0;
                    phase("generate C of the changed functions", t);
                    let t = Instant::now();
                    let ok = compile_unit(&l, u, &c, false, &lib);
                    phase("compile", t);
                    ok
                }
                None => {
                    let t = Instant::now();
                    let ok = compile_unit(&l, u, &u.c, false, &lib);
                    phase("compile", t);
                    ok
                }
            });
            match built.map(|u| u.info) {
                None => {
                    note("•", "the program keeps running the last good code");
                    done = true;
                }
                Some(new) if only.as_ref().is_some_and(|n| n.is_empty()) => {
                    note("↻", &format!("{} changed, but not the program's code ({})", changed_text, ui::duration(started.elapsed())));
                    current = Some(DevInfo { main_hash: old.main_hash, ..new });
                    done = true;
                }
                Some(new) => {
                    let r = running.as_mut().unwrap();
                    if layout.is_none() && !main_changed {
                        let t = Instant::now();
                        let _ = writeln!(r.stream, "load {}", lib.display());
                        match r.expect(&["loaded", "failed"], Duration::from_secs(3)) {
                            Some(line) if line.starts_with("loaded") => {
                                phase("load into the program (at its next safe point)", t);
                                note("↻", &format!("reloaded {} in {} (state kept)", changed_text, ui::duration(started.elapsed())));
                                report_phases();
                                for (name, text, cast) in &new.fns {
                                    if only.as_ref().is_none_or(|o| o.contains(name)) {
                                        loaded.insert(name.clone(), (*text, *cast));
                                    }
                                }
                                current = Some(DevInfo { main_hash: old.main_hash, ..new });
                                done = true;
                            }
                            Some(line) => restart_reason = Some(format!("the new code could not be loaded ({})", line.trim_start_matches("failed "))),
                            None => restart_reason = Some("the program did not reach a point where code can be swapped; a loop that never waits needs `dev.checkpoint()`".to_string()),
                        }
                    } else if old.keeps_state && new.keeps_state && old.is_async == new.is_async {
                        // `main` starts again in the new code, and gets its state back from `dev.keep`.
                        let why = layout.clone().unwrap_or_else(|| "`main` or a closure changed".to_string());
                        let _ = writeln!(r.stream, "restart {}", lib.display());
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
                                note("↻", &format!("restarted `main` in {}: {} ({})", ui::duration(started.elapsed()), why, state));
                                loaded = new.fns.iter().map(|(n, t, c)| (n.clone(), (*t, *c))).collect();
                                current = Some(new);
                                done = true;
                            }
                            Some(line) => restart_reason = Some(format!("the new code could not be loaded ({})", line.trim_start_matches("failed "))),
                            None => restart_reason = Some(format!("{}, and the program did not reach `dev.checkpoint(mut state)`", why)),
                        }
                    } else {
                        restart_reason = Some(layout.unwrap_or_else(|| "`main` or a closure changed, and they keep the code they started with".to_string()));
                    }
                }
            }
        }
        if !done {
            let unit = gen_unit(&l).filter(|u| compile_unit(&l, u, &u.c, true, &exe));
            match unit.map(|u| u.info) {
                Some(info) => {
                    if let Some(r) = running.take() {
                        r.stop();
                    }
                    running = start(&exe, args, &listener, &sock);
                    let Some(r) = running.as_mut() else { return 2 };
                    let _ = r.expect(&["started"], Duration::from_secs(5));
                    loaded = info.fns.iter().map(|(n, t, c)| (n.clone(), (*t, *c))).collect();
                    current = Some(info);
                    if !first {
                        let why = restart_reason.unwrap_or_else(|| "the program had stopped".to_string());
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
        let mut child_only = running.take();
        let mut as_child = child_only.as_mut().map(|_| ());
        // Wait for the next change; the program ending is told once.
        let mut told = false;
        pending_why = loop {
            std::thread::sleep(Duration::from_millis(60));
            if let (Some(r), false) = (child_only.as_mut(), told) {
                if let Ok(Some(status)) = r.child.try_wait() {
                    let how = match status.code() {
                        Some(0) => "the program finished".to_string(),
                        Some(n) => format!("the program stopped with status {}", n),
                        None => "the program was stopped by a signal".to_string(),
                    };
                    note("■", &format!("{}; waiting for a change", how));
                    told = true;
                    as_child = None;
                }
            }
            let now = changed(&files);
            if !now.is_empty() {
                std::thread::sleep(Duration::from_millis(40));
                break now;
            }
        };
        let _ = as_child;
        running = child_only;
    }
}
