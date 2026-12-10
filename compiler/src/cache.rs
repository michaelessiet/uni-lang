//! The build cache: executables kept by a hash of everything that went into them, so a
//! program that has not changed is not compiled again.
//!
//! The key covers every source file of the program (the standard library's included), their
//! paths, the build options, the C compiler, its flags and the environment variables it reads,
//! and this `uni` executable. Entries live under `$UNI_CACHE_DIR`, or `$UNI_HOME/cache/build`
//! (`~/.uni` by default); the oldest are removed when there are too many. `UNI_NO_CACHE=1`
//! turns the cache off.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::sha256::Sha256;
use crate::source::Source;

/// How many executables are kept.
const MAX_ENTRIES: usize = 200;

pub fn dir() -> PathBuf {
    match std::env::var("UNI_CACHE_DIR") {
        Ok(d) if !d.is_empty() => PathBuf::from(d),
        _ => crate::pkg::home().join("cache").join("build"),
    }
}

pub fn enabled() -> bool {
    std::env::var("UNI_NO_CACHE").map(|v| v.is_empty() || v == "0").unwrap_or(true)
}

/// A file's size and modification time: enough to tell one build of a tool from another.
pub fn identity(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let t = m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            format!("{}:{}:{}", path.display(), m.len(), t)
        }
        Err(_) => path.display().to_string(),
    }
}

/// Where a command is on `PATH`, as the shell would find it.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return if p.is_file() { Some(p) } else { None };
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// The environment variables that C compilers and linkers read, which change what they make
/// from the same command: where headers and libraries are found, the SDK and the oldest
/// system version on Apple's systems, and options clang takes from the environment.
const COMPILER_ENV: &[&str] = &[
    "CPATH",
    "C_INCLUDE_PATH",
    "CPLUS_INCLUDE_PATH",
    "OBJC_INCLUDE_PATH",
    "OBJCPLUS_INCLUDE_PATH",
    "LIBRARY_PATH",
    "COMPILER_PATH",
    "GCC_EXEC_PREFIX",
    "LD_RUN_PATH",
    "SDKROOT",
    "DEVELOPER_DIR",
    "MACOSX_DEPLOYMENT_TARGET",
    "IPHONEOS_DEPLOYMENT_TARGET",
    "CCC_OVERRIDE_OPTIONS",
    "SOURCE_DATE_EPOCH",
    "ZERO_AR_DATE",
];

/// Which build of a command `name` is: its path, size and modification time, with the
/// environment variables a compiler reads (`COMPILER_ENV`) that are set.
pub fn tool_identity(name: &str) -> String {
    let mut id = find_in_path(name).map(|p| identity(&p)).unwrap_or_else(|| name.to_string());
    for var in COMPILER_ENV {
        if let Some(v) = std::env::var_os(var) {
            id.push_str(&format!("\u{1}{}={}", var, v.to_string_lossy()));
        }
    }
    id
}

/// A hash of several texts, kept apart from each other.
pub fn hash(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for s in parts {
        h.update(&(s.len() as u64).to_le_bytes());
        h.update(s.as_bytes());
    }
    h.hex()
}

/// The key for a build of `src` with these settings. `settings` holds the options that change
/// the output (debug or release, tests, flags).
pub fn key(src: &Source, settings: &str, cc: &str) -> String {
    let mut h = Sha256::new();
    let mut part = |s: &str| {
        h.update(&(s.len() as u64).to_le_bytes());
        h.update(s.as_bytes());
    };
    part("uni-build-1");
    part(&std::env::current_exe().map(|p| identity(&p)).unwrap_or_default());
    part(&tool_identity(cc));
    part(settings);
    for f in &src.files {
        part(&f.path);
        part(&src.text[f.base..f.base + f.len]);
    }
    h.hex()
}

/// The cached executable for a key, if there is one. Using it marks it as recent.
pub fn lookup(key: &str) -> Option<PathBuf> {
    let path = dir().join(key);
    if !path.is_file() {
        return None;
    }
    if let Ok(f) = std::fs::File::options().write(true).open(&path) {
        let _ = f.set_modified(SystemTime::now());
    }
    Some(path)
}

/// Where to build the executable for a key before `store` puts it in place; `None` when the
/// cache folder cannot be made. It is always named `program`, in a folder of its own: macOS's
/// linker signs what it writes under the name it writes it as, so a name of the moment would
/// make two builds of the same program differ.
pub fn staging(key: &str) -> Option<PathBuf> {
    let d = dir().join(format!("{}.tmp{}", key, std::process::id()));
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join("program"))
}

/// Removes what was staged for a build that failed or was not stored.
pub fn discard(staged: &Path) {
    let _ = std::fs::remove_file(staged);
    if let Some(d) = staged.parent() {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Moves a finished executable into the cache and removes the oldest entries beyond the limit.
pub fn store(staged: &Path, key: &str) -> Option<PathBuf> {
    let d = dir();
    let path = d.join(key);
    std::fs::rename(staged, &path).ok()?;
    if let Some(folder) = staged.parent() {
        let _ = std::fs::remove_dir(folder);
    }
    prune(&d, MAX_ENTRIES);
    Some(path)
}

/// Removes the oldest files of a folder beyond `keep`.
fn prune(d: &Path, keep: usize) {
    if let Ok(rd) = std::fs::read_dir(d) {
        let mut entries: Vec<(SystemTime, PathBuf)> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                if m.is_file() {
                    Some((m.modified().ok()?, e.path()))
                } else {
                    None
                }
            })
            .collect();
        if entries.len() > keep {
            entries.sort();
            for (_, p) in &entries[..entries.len() - keep] {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

// ---------- object files ----------

/// How many object files are kept: a program is a few dozen.
const MAX_OBJECTS: usize = 4000;

/// Where the object files of debug builds are kept, by a hash of their C and how it was
/// compiled (`objects.rs`).
pub fn objects_dir() -> PathBuf {
    dir().join("objects")
}

/// Where the runtime of debug builds is kept, compiled once for each C compiler and flags.
pub fn runtime_dir() -> PathBuf {
    dir().join("runtime")
}

/// Where the object files of native sources are kept (`native.rs`), with the headers each
/// one included, and the standard library's own native files.
pub fn native_dir() -> PathBuf {
    dir().join("native")
}

/// Removes the oldest native object files beyond the limit, with the list of headers kept
/// beside each.
pub fn prune_native() {
    prune(&native_dir(), MAX_OBJECTS * 2);
}

/// The object file for a key, if there is one. Using it marks it as recent.
pub fn object(key: &str) -> Option<PathBuf> {
    let path = objects_dir().join(format!("{}.o", key));
    if !path.is_file() {
        return None;
    }
    if let Ok(f) = std::fs::File::options().write(true).open(&path) {
        let _ = f.set_modified(SystemTime::now());
    }
    Some(path)
}

/// Where to compile the object file for a key before `store_object` puts it in place.
pub fn object_staging(key: &str) -> Option<PathBuf> {
    let d = objects_dir();
    std::fs::create_dir_all(&d).ok()?;
    let n = std::time::SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    Some(d.join(format!("{}.o.tmp{}-{}", key, std::process::id(), n)))
}

/// Moves a compiled object file into place.
pub fn store_object(staged: &Path, key: &str) -> Option<PathBuf> {
    let path = objects_dir().join(format!("{}.o", key));
    std::fs::rename(staged, &path).ok()?;
    Some(path)
}

/// Removes the oldest object files beyond the limit; done after a build that added some.
pub fn prune_objects() {
    prune(&objects_dir(), MAX_OBJECTS);
}

/// Removes every cached executable, object file and runtime; returns how many executables
/// there were and the total size of everything removed.
pub fn clear() -> (usize, u64) {
    /// Removes the files of a folder, and with `deep` its folders too.
    fn walk(d: &Path, deep: bool, n: &mut usize, bytes: &mut u64) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if deep {
                    walk(&e.path(), deep, n, bytes);
                    let _ = std::fs::remove_dir(e.path());
                }
            } else if std::fs::remove_file(e.path()).is_ok() {
                *n += 1;
                *bytes += m.len();
            }
        }
    }
    let (mut n, mut bytes, mut parts) = (0, 0, 0);
    walk(&dir(), false, &mut n, &mut bytes);
    walk(&objects_dir(), true, &mut parts, &mut bytes);
    walk(&runtime_dir(), true, &mut parts, &mut bytes);
    walk(&native_dir(), true, &mut parts, &mut bytes);
    (n, bytes)
}
