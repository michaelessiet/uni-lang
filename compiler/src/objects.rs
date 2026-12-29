//! Building a program from several C files (`units.rs`): the runtime compiled once, each
//! unit compiled only when its C is new, in parallel, and the objects linked.
//!
//! Object files are kept in the build cache by a hash of their C, the runtime they were
//! compiled against, the C compiler and its flags (`cache::objects_dir`). The runtime is kept
//! once per C compiler and flags (`cache::runtime_dir`): its header, a precompiled form of it
//! when the compiler is clang, and the object file that holds its functions and its state.
//!
//! `UNI_BUILD_LOG=1` says on standard error what each build compiled and what it reused.
//! `UNI_SPLIT=0` builds every program as one C file; `UNI_SPLIT=1` builds optimised ones in
//! parts too, which only measuring needs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::codegen::Parts;
use crate::ir::Program;
use crate::source::Source;
use crate::{cache, ui, units, BuildOptions};

/// Whether a build is made of several C files. Debug builds are, where the build cache is on:
/// that is where an edit should cost only its own file. Optimised builds are one C file, so
/// the C compiler sees the whole program, as a release build's speed needs. A program that
/// imports C headers is one file too: the cache cannot tell when the headers change.
pub fn wanted(p: &Program, opts: &BuildOptions) -> bool {
    let setting = std::env::var("UNI_SPLIT").unwrap_or_default();
    if setting == "0" || !cache::enabled() || !p.c_headers.is_empty() || !p.c_links.is_empty() {
        return false;
    }
    setting == "1" || (!opts.release && !opts.checked)
}

fn logging() -> bool {
    std::env::var("UNI_BUILD_LOG").map(|v| !v.is_empty() && v != "0").unwrap_or(false)
}

fn log(text: &str) {
    if logging() {
        eprintln!("build: {}", text);
    }
}

/// The runtime as a split build uses it.
struct Runtime {
    key: String,
    header: PathBuf,
    /// The header precompiled, when the C compiler can.
    pch: Option<PathBuf>,
    object: PathBuf,
}

/// Writes a file through a temporary one beside it, so a reader never sees half of it.
fn write_new(path: &Path, text: &str) -> bool {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp{}", std::process::id()));
    std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, path).is_ok()
}

/// Whether the C compiler is clang, which can precompile the runtime's header.
pub fn is_clang(cc: &str) -> bool {
    // Asked for every build's flags: the answer for each compiler is kept.
    static KNOWN: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(vec![]);
    if let Some(&(_, b)) = KNOWN.lock().unwrap().iter().find(|(c, _)| c == cc) {
        return b;
    }
    let b = clang_by_name_or_version(cc);
    KNOWN.lock().unwrap().push((cc.to_string(), b));
    b
}

fn clang_by_name_or_version(cc: &str) -> bool {
    let name = Path::new(cc).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.starts_with("clang") {
        return true;
    }
    if name.starts_with("gcc") {
        return false;
    }
    Command::new(cc).arg("--version").output().map(|o| String::from_utf8_lossy(&o.stdout).contains("clang")).unwrap_or(false)
}

/// Precompiles a header with clang; `pch` is there afterwards if that worked.
fn precompile(cc: &str, flags: &[String], header: &Path, pch: &Path) {
    // Without the time in it, a header written again with the same text still matches.
    let mut tmp = pch.as_os_str().to_owned();
    tmp.push(format!(".tmp{}", std::process::id()));
    let made = Command::new(cc).args(flags).args(["-Xclang", "-fno-pch-timestamp", "-x", "c-header"]).arg(header).arg("-o").arg(&tmp).output();
    if made.map(|o| o.status.success()).unwrap_or(false) {
        let _ = std::fs::rename(&tmp, pch);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// A header precompiled for these flags, kept in the build cache: the runtime of a `uni dev`
/// build, which every version of the program includes. `None` where the C compiler is not
/// clang or the cache is off.
pub fn precompiled(cc: &str, flags: &[String], text: &str) -> Option<PathBuf> {
    if !cache::enabled() || !is_clang(cc) {
        return None;
    }
    let key = cache::hash(&["uni-pch-1", &cache::tool_identity(cc), &flags.join(" "), text]);
    let d = cache::runtime_dir().join(&key);
    let (header, pch) = (d.join("header.h"), d.join("header.pch"));
    if !pch.is_file() {
        std::fs::create_dir_all(&d).ok()?;
        if std::fs::read_to_string(&header).ok().as_deref() != Some(text) && !write_new(&header, text) {
            return None;
        }
        precompile(cc, flags, &header, &pch);
    }
    Some(pch).filter(|p| p.is_file())
}

/// A hash of the runtime a split build uses.
pub fn runtime_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| {
        let r = units::split_runtime();
        cache::hash(&[&r.header, &r.object])
    })
}

/// The runtime for this compiler and flags, compiled the first time it is needed.
fn runtime(cc: &str, cc_id: &str, flags: &[String]) -> Result<Runtime, String> {
    let units::Runtime { header: text, object: object_text } = units::split_runtime();
    let key = cache::hash(&["uni-runtime-1", cc_id, &flags.join(" "), &text, &object_text]);
    let d = cache::runtime_dir().join(&key);
    let (header, pch, object) = (d.join("uni_rt.h"), d.join("uni_rt.pch"), d.join("uni_rt.o"));
    let found = |key: String| Runtime { key, header: header.clone(), pch: Some(pch.clone()).filter(|p| p.is_file()), object: object.clone() };
    if object.is_file() {
        log("reused the runtime");
        return Ok(found(key));
    }
    std::fs::create_dir_all(&d).map_err(|e| format!("cannot make {}: {}", d.display(), e))?;
    // Another build may be making the same files; each is written whole, with the same text.
    if std::fs::read_to_string(&header).ok().as_deref() != Some(text.as_str()) && !write_new(&header, &text) {
        return Err(format!("cannot write {}", header.display()));
    }
    let started = Instant::now();
    let c = d.join("uni_rt.c");
    if std::fs::read_to_string(&c).ok().as_deref() != Some(object_text.as_str()) && !write_new(&c, &object_text) {
        return Err(format!("cannot write {}", c.display()));
    }
    // The precompiled header and the object file are made at the same time. The object file
    // is put in place last: once it is there, the rest is too.
    let tmp = d.join(format!("uni_rt.o.tmp{}", std::process::id()));
    let out = std::thread::scope(|s| {
        if is_clang(cc) {
            s.spawn(|| precompile(cc, flags, &header, &pch));
        }
        Command::new(cc).args(flags).arg("-c").arg(&c).arg("-o").arg(&tmp).output()
    });
    let out = out.map_err(|e| format!("cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", cc, e))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("internal error: the runtime did not compile. This is a compiler bug.\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    std::fs::rename(&tmp, &object).map_err(|e| format!("cannot write {}: {}", object.display(), e))?;
    log(&format!("compiled the runtime in {}", ui::duration(started.elapsed())));
    Ok(found(key))
}

/// Compiles one unit to `out`. With a precompiled runtime header, and again without it if
/// that fails, in case the precompiled header is what is wrong.
fn compile_unit(cc: &str, flags: &[String], rt: &Runtime, c: &Path, out: &Path) -> Result<(), String> {
    let run = |pch: Option<&Path>| -> Result<(), String> {
        let mut cmd = Command::new(cc);
        cmd.args(flags);
        match pch {
            Some(p) => cmd.arg("-include-pch").arg(p),
            None => cmd.arg("-include").arg(&rt.header),
        };
        let o = cmd.arg("-c").arg(c).arg("-o").arg(out).output().map_err(|e| format!("cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", cc, e))?;
        if o.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&o.stderr).to_string())
        }
    };
    match &rt.pch {
        Some(p) => run(Some(p)).or_else(|_| {
            run(None)?;
            // The precompiled header was at fault: later builds go without it.
            let _ = std::fs::remove_file(p);
            Ok(())
        }),
        None => run(None),
    }
}

/// Builds the executable `out` from a program's parts. Errors have been printed when it
/// returns false.
pub fn build(parts: &Parts, p: &Program, src: &Source, out: &Path, opts: &BuildOptions, native: &[String]) -> bool {
    build_once(parts, p, src, out, opts, native).unwrap_or_else(|| {
        // The objects that are gone are compiled again; the others are in the cache.
        log("another build removed object files of this one from the cache; making them again");
        build_once(parts, p, src, out, opts, native).unwrap_or_else(|| {
            ui::error("the build cache's object files keep being removed; `UNI_CACHE_DIR` gives this build a cache of its own");
            false
        })
    })
}

/// `build`, or None when it could not link because an object file was gone: the cache is
/// shared, and another build, or `uni clean`, may remove what a long build made or found
/// there before it links.
fn build_once(parts: &Parts, p: &Program, src: &Source, out: &Path, opts: &BuildOptions, native: &[String]) -> Option<bool> {
    let cc = crate::cc_of(opts);
    let cc_id = cache::tool_identity(&cc);
    let flags = crate::c_flags(opts);
    let rt = match crate::timings::time("runtime", || runtime(&cc, &cc_id, &flags)) {
        Ok(rt) => rt,
        Err(e) => {
            ui::error(&e);
            return Some(false);
        }
    };
    let split_started = Instant::now();
    let units = crate::timings::time("split", || units::split(parts, p, src));
    log(&format!("split the C into {} files in {}", units.len(), ui::duration(split_started.elapsed())));
    let flag_text = flags.join(" ");
    // Each unit's object: from the cache, or still to compile.
    let mut objects: Vec<Option<PathBuf>> = vec![];
    let mut todo: Vec<(usize, String)> = vec![];
    for (i, u) in units.iter().enumerate() {
        let key = cache::hash(&["uni-object-1", &rt.key, &cc_id, &flag_text, &u.text]);
        match cache::object(&key) {
            Some(o) => {
                log(&format!("reused {}", u.name));
                objects.push(Some(o));
            }
            None => {
                objects.push(None);
                todo.push((i, key));
            }
        }
    }
    // The largest first, so that no large one is left to compile alone at the end.
    todo.sort_by_key(|(i, _)| std::cmp::Reverse(units[*i].text.len()));
    let scratch = crate::scratch_dir();
    let failure: std::sync::Mutex<Option<(String, PathBuf, String)>> = std::sync::Mutex::new(None);
    let done: std::sync::Mutex<Vec<(usize, PathBuf)>> = std::sync::Mutex::new(vec![]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let cc_started = Instant::now();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(todo.len()).max(1);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((i, key)) = todo.get(k) else { break };
                if failure.lock().unwrap().is_some() {
                    break;
                }
                let u = &units[*i];
                let started = Instant::now();
                let c = scratch.join(format!("{}_{}.c", i, file_stem(&u.name)));
                let result = (|| {
                    std::fs::write(&c, &u.text).map_err(|e| format!("cannot write {}: {}", c.display(), e))?;
                    let staged = cache::object_staging(key).ok_or_else(|| "cannot make the build cache's folder".to_string())?;
                    if let Err(e) = compile_unit(&cc, &flags, &rt, &c, &staged) {
                        let _ = std::fs::remove_file(&staged);
                        return Err(e);
                    }
                    cache::store_object(&staged, key).ok_or_else(|| "cannot write to the build cache".to_string())
                })();
                match result {
                    Ok(o) => {
                        log(&format!("compiled {} in {} ({})", u.name, ui::duration(started.elapsed()), ui::size(u.text.len() as u64)));
                        done.lock().unwrap().push((*i, o));
                    }
                    Err(e) => {
                        *failure.lock().unwrap() = Some((u.name.clone(), c.clone(), e));
                        break;
                    }
                }
            });
        }
    });
    crate::timings::add("cc", cc_started.elapsed());
    if let Some((name, c, e)) = failure.into_inner().unwrap() {
        ui::error(&format!("internal error: the generated C for {} did not compile. This is a compiler bug.", name));
        eprintln!("{}", e);
        // The unit is kept with the runtime it includes, so it can be compiled again by hand.
        let kept = std::env::temp_dir().join(format!("uni-failed-{}.c", std::process::id()));
        let text = format!("#include \"{}\"\n{}", rt.header.display(), std::fs::read_to_string(&c).unwrap_or_default());
        if std::fs::write(&kept, text).is_ok() {
            eprintln!("the generated C was kept at {}", kept.display());
        }
        let _ = std::fs::remove_dir_all(&scratch);
        return Some(false);
    }
    let _ = std::fs::remove_dir_all(&scratch);
    for (i, o) in done.into_inner().unwrap() {
        objects[i] = Some(o);
    }
    if !todo.is_empty() {
        cache::prune_objects();
    }
    // Linking: the same flags, so sanitizers bring their runtimes.
    let started = Instant::now();
    let mut cmd = Command::new(&cc);
    cmd.args(&flags);
    for o in objects.iter().flatten() {
        cmd.arg(o);
    }
    // Native code (`native.rs`): its objects, then the libraries it needs.
    cmd.arg(&rt.object).args(native).arg("-o").arg(out).arg("-lm");
    // The runtime's object file holds all of it, TLS included, which loads OpenSSL with `dlopen`.
    if matches!(crate::toolchain::target_os(opts), "linux" | "android") {
        cmd.arg("-ldl");
    }
    cmd.args(crate::toolchain::system_libraries(crate::toolchain::target_os(opts)));
    match crate::timings::time("link", || cmd.output()) {
        Ok(o) if o.status.success() => {}
        Ok(_) if objects.iter().flatten().any(|o| !o.is_file()) => return None,
        Ok(o) => {
            ui::error("internal error: the program's object files did not link. This is a compiler bug.");
            eprintln!("{}", String::from_utf8_lossy(&o.stderr));
            return Some(false);
        }
        Err(e) => {
            ui::error(&format!("cannot run the C compiler `{}`: {} (set UNI_CC to choose one)", cc, e));
            return Some(false);
        }
    }
    crate::gather_debug_info(out, opts);
    log(&format!("linked {} of {} C files compiled, in {}", todo.len(), units.len(), ui::duration(started.elapsed())));
    Some(true)
}

/// A unit's name as part of a file name.
/// `api` for `web/api.uni`, `std_2of8` for `<std> (2/8)`.
fn file_stem(name: &str) -> String {
    let (label, part) = match name.split_once(" (") {
        Some((l, p)) => (l, p.trim_end_matches(')').replace('/', "of")),
        None => (name, String::new()),
    };
    let base = if label.starts_with('<') { label.trim_matches(|c| c == '<' || c == '>') } else { label.rsplit('/').next().unwrap_or(label).trim_end_matches(".uni") };
    let stem = if part.is_empty() { base.to_string() } else { format!("{}_{}", base, part) };
    stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}
