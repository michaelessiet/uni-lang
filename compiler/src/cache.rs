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

/// How many executables are kept, and how many bytes of them.
const MAX_ENTRIES: usize = 200;
const MAX_ENTRY_BYTES: u64 = 1 << 30;

/// How old what a build left half made (a name with `.tmp` in it, from a build that was
/// killed) must be before it is removed: older than any build still writing it.
const STALE: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// How long a file made or used stays whatever the limits: a build that is still going may link
/// it. Several builds at once (a test suite, a CI job building in parallel, after a compiler
/// update that misses every object) can make thousands of files while one large program is
/// compiled, and its first objects would be the oldest by the time it links.
const RECENT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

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
    mark_used(&path);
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
    prune(&d, MAX_ENTRIES, MAX_ENTRY_BYTES);
    Some(path)
}

/// The executable at `exe` under the name `name`, for `uni run` to start it by: macOS names
/// the application in the menu bar, the Dock and Activity Monitor after the executable's file,
/// which in the cache is the hash it is kept by. A hard link beside it, in a folder of its own
/// (`named/HASH/NAME` in the cache, or the build's scratch folder), costs no room; the links
/// of executables the cache no longer has are removed. `exe` itself when the link cannot be
/// made, or `name` is not a file name.
pub fn named(exe: &Path, name: &str) -> PathBuf {
    let usable = !name.is_empty() && !name.starts_with('.') && !name.contains('/') && !name.contains('\\') && !name.contains(':') && !name.contains('\0');
    let (Some(parent), Some(file)) = (exe.parent(), exe.file_name()) else { return exe.to_path_buf() };
    if !usable || file == std::ffi::OsStr::new(name) {
        return exe.to_path_buf();
    }
    let folder = parent.join("named");
    let dir = folder.join(file);
    let link = dir.join(name);
    if same_file(exe, &link) {
        return link;
    }
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::create_dir_all(&dir).is_err() || std::fs::hard_link(exe, &link).is_err() {
        let _ = std::fs::remove_dir_all(&dir);
        return exe.to_path_buf();
    }
    // The links of executables that are gone.
    if let Ok(rd) = std::fs::read_dir(&folder) {
        for e in rd.filter_map(|e| e.ok()) {
            if !parent.join(e.file_name()).is_file() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    link
}

/// Whether two paths are the same file: the same device and inode.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// Removes the oldest files of a folder beyond `keep` files or `bytes` in all, keeping the
/// newest whatever its size and what was made or used lately (`RECENT`), and what builds that
/// were killed left there long ago: files and folders with `.tmp` in their names (`STALE`).
pub fn prune(d: &Path, keep: usize, bytes: u64) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let now = SystemTime::now();
    let mut entries: Vec<(SystemTime, u64, PathBuf)> = vec![];
    for e in rd.filter_map(|e| e.ok()) {
        let Ok(m) = e.metadata() else { continue };
        let Ok(t) = m.modified() else { continue };
        if e.file_name().to_string_lossy().contains(".tmp") {
            if now.duration_since(t).is_ok_and(|age| age >= STALE) {
                let _ = if m.is_dir() { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
            }
            continue;
        }
        if m.is_file() {
            entries.push((t, m.len(), e.path()));
        }
    }
    entries.sort();
    let (mut count, mut total) = (entries.len(), entries.iter().map(|e| e.1).sum::<u64>());
    for (t, len, p) in &entries {
        if count <= 1 || (count <= keep && total <= bytes) || now.duration_since(*t).map_or(true, |age| age < RECENT) {
            break;
        }
        // Another build may have begun to use it since the folder was read.
        if std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|now| now != *t) {
            continue;
        }
        if std::fs::remove_file(p).is_ok() {
            count -= 1;
            total -= len;
        }
    }
}

// ---------- tests that passed ----------

/// How many of each are kept: a large project has a few thousand tests, each kept once for
/// every version of its code that passed.
const MAX_PASSED: usize = 20_000;
const MAX_TEST_PROGRAMS: usize = 4000;

/// Where `uni test` keeps the keys of the tests that passed (`TestKeys`), each an empty file: a
/// key with `-outside` after it is of a test that used files, the clock or another program.
fn passed_dir() -> PathBuf {
    dir().join("tests").join("passed")
}

/// Where the keys of a program's tests are kept, by the key of its executable.
fn test_programs_dir() -> PathBuf {
    dir().join("tests").join("programs")
}

/// Whether a test with this key has passed, and then whether it used something outside.
pub fn passed(key: &str) -> Option<bool> {
    [(key.to_string(), false), (format!("{}-outside", key), true)].into_iter().find_map(|(name, outside)| {
        let path = passed_dir().join(name);
        path.is_file().then(|| {
            mark_used(&path);
            outside
        })
    })
}

/// Notes how a test with this key ended: a failure is never kept, and takes away an earlier pass.
pub fn note_test(key: &str, passed: bool, outside: bool) {
    let d = passed_dir();
    let (plain, noted) = (d.join(key), d.join(format!("{}-outside", key)));
    let (keep, gone) = if outside { (&noted, &plain) } else { (&plain, &noted) };
    let _ = std::fs::remove_file(gone);
    if !passed {
        let _ = std::fs::remove_file(keep);
    } else if std::fs::create_dir_all(&d).is_ok() {
        let _ = std::fs::File::create(keep);
    }
}

/// The keys of the tests of the program whose executable has this key, if they're known.
pub fn test_keys(key: &str) -> Option<Vec<String>> {
    let path = test_programs_dir().join(key);
    let text = std::fs::read_to_string(&path).ok()?;
    mark_used(&path);
    Some(text.lines().map(|l| l.to_string()).collect())
}

pub fn store_test_keys(key: &str, tests: &[String]) {
    let d = test_programs_dir();
    let tmp = d.join(format!("{}.tmp{}", key, std::process::id()));
    if std::fs::create_dir_all(&d).is_ok() && std::fs::write(&tmp, tests.join("\n")).is_ok() {
        let _ = std::fs::rename(&tmp, d.join(key));
    }
}

/// Removes the oldest beyond the limits; done after a run that noted some.
pub fn prune_tests() {
    prune(&passed_dir(), MAX_PASSED, u64::MAX);
    prune(&test_programs_dir(), MAX_TEST_PROGRAMS, u64::MAX);
}

// ---------- object files ----------

/// How many object files are kept, a program being a few dozen, and how many bytes of them.
const MAX_OBJECTS: usize = 4000;
const MAX_OBJECT_BYTES: u64 = 1 << 30;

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
    prune(&native_dir(), MAX_OBJECTS * 2, MAX_OBJECT_BYTES * 2);
}

/// The object file for a key, if there is one. Using it marks it as recent.
pub fn object(key: &str) -> Option<PathBuf> {
    let path = objects_dir().join(format!("{}.o", key));
    if !path.is_file() {
        return None;
    }
    mark_used(&path);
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
    prune(&objects_dir(), MAX_OBJECTS, MAX_OBJECT_BYTES);
}

/// Marks a file of the cache as used now, so that it is among the last to be pruned.
pub fn touch(path: &Path) {
    mark_used(path);
}

/// Sets a cached file's time to now through a descriptor open for reading only: macOS takes an
/// executable opened for writing as perhaps changed, and kills the next run of it (SIGKILL, its
/// code signature no longer trusted), as `uni bench` saw on CI for a program found in the cache.
fn mark_used(path: &Path) {
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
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
    // Links to the executables (`named`): no room of their own.
    let (mut links, mut linked) = (0, 0);
    walk(&dir().join("named"), true, &mut links, &mut linked);
    walk(&objects_dir(), true, &mut parts, &mut bytes);
    walk(&runtime_dir(), true, &mut parts, &mut bytes);
    walk(&native_dir(), true, &mut parts, &mut bytes);
    walk(&dir().join("tests"), true, &mut parts, &mut bytes);
    (n, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_links() {
        let d = std::env::temp_dir().join(format!("uni-cache-named-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("0123abcd");
        std::fs::write(&exe, "x").unwrap();
        let link = named(&exe, "Pilot");
        assert_eq!(link, d.join("named").join("0123abcd").join("Pilot"));
        assert!(same_file(&exe, &link));
        // Asked again, the same link; a name that is no file name, the executable itself.
        assert_eq!(named(&exe, "Pilot"), link);
        assert_eq!(named(&exe, "a/b"), exe);
        assert_eq!(named(&exe, ""), exe);
        // Another executable's link removes those of executables that are gone.
        let other = d.join("4567ef");
        std::fs::write(&other, "y").unwrap();
        std::fs::remove_file(&exe).unwrap();
        let second = named(&other, "Pilot");
        assert!(same_file(&other, &second));
        assert!(!d.join("named").join("0123abcd").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pruning() {
        let d = std::env::temp_dir().join(format!("uni-cache-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let at = |name: &str, size: usize, secs_ago: u64| {
            let p = d.join(name);
            if name.ends_with('/') {
                std::fs::create_dir_all(p.join("x")).unwrap();
                std::fs::write(p.join("x/program"), "x").unwrap();
            } else {
                std::fs::write(&p, vec![0u8; size]).unwrap();
            }
            let f = std::fs::File::open(&p).unwrap();
            f.set_modified(SystemTime::now() - std::time::Duration::from_secs(secs_ago)).unwrap();
        };
        // Files, the oldest first: a, b, c, d; and what killed builds left, long ago and now.
        at("a", 100, 4000);
        at("b", 100, 3000);
        at("c", 500, 2000);
        at("d", 100, 1000);
        at("key1.tmp42/", 0, 7 * 3600);
        at("key2.o.tmp42-1", 10, 7 * 3600);
        at("key3.tmp43/", 0, 10);
        let left = || {
            let mut names: Vec<String> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
            names.sort();
            names
        };
        // By count: the oldest go; stale staging goes, a build's of now stays.
        prune(&d, 3, u64::MAX);
        assert_eq!(left(), ["b", "c", "d", "key3.tmp43"]);
        // By size: the oldest go until the rest fit.
        prune(&d, 10, 600);
        assert_eq!(left(), ["c", "d", "key3.tmp43"]);
        // The newest stays whatever its size.
        prune(&d, 10, 1);
        assert_eq!(left(), ["d", "key3.tmp43"]);
        // What was made or used lately stays beyond the limits, as a build may still link it.
        at("e", 100, 30);
        at("f", 100, 5);
        prune(&d, 1, 1);
        assert_eq!(left(), ["e", "f", "key3.tmp43"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
