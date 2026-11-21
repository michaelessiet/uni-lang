//! The build cache: executables kept by a hash of everything that went into them, so a
//! program that has not changed is not compiled again.
//!
//! The key covers every source file of the program (the standard library's included), their
//! paths, the build options, the C compiler and its flags, and this `uni` executable. Entries
//! live under `$UNI_CACHE_DIR`, or `$UNI_HOME/cache/build` (`~/.uni` by default); the oldest
//! are removed when there are too many. `UNI_NO_CACHE=1` turns the cache off.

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
fn identity(path: &Path) -> String {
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
    part(&find_in_path(cc).map(|p| identity(&p)).unwrap_or_else(|| cc.to_string()));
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
/// cache folder cannot be made.
pub fn staging(key: &str) -> Option<PathBuf> {
    let d = dir();
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join(format!("{}.tmp{}", key, std::process::id())))
}

/// Moves a finished executable into the cache and removes the oldest entries beyond the limit.
pub fn store(staged: &Path, key: &str) -> Option<PathBuf> {
    let d = dir();
    let path = d.join(key);
    std::fs::rename(staged, &path).ok()?;
    if let Ok(rd) = std::fs::read_dir(&d) {
        let mut entries: Vec<(SystemTime, PathBuf)> =
            rd.filter_map(|e| e.ok()).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        if entries.len() > MAX_ENTRIES {
            entries.sort();
            for (_, p) in &entries[..entries.len() - MAX_ENTRIES] {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    Some(path)
}

/// Removes every cached executable; returns how many there were and their total size.
pub fn clear() -> (usize, u64) {
    let (mut n, mut bytes) = (0, 0);
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.filter_map(|e| e.ok()) {
            if let Ok(m) = e.metadata() {
                if m.is_file() && std::fs::remove_file(e.path()).is_ok() {
                    n += 1;
                    bytes += m.len();
                }
            }
        }
    }
    (n, bytes)
}
