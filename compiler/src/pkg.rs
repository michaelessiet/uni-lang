//! The package manager (SPEC.md section 12, "Packages").
//!
//! Dependencies are git repositories, named in `uni.toml`, and versions are git tags. Versions
//! are chosen by minimal version selection: every package states the lowest version of each
//! dependency it works with, and the build uses, for each dependency, the highest of those
//! minimums. Nothing newer is ever picked by itself, so a build is reproducible from the
//! `uni.toml` files alone; `uni.lock` also records the commit and a hash of each package's
//! files, so a changed tag or a tampered cache is caught.
//!
//! Repositories are mirrored under `$UNI_HOME/git` and each version is unpacked, read-only,
//! under `$UNI_HOME/pkg`; `$UNI_HOME` defaults to `~/.uni`. With a complete lock and cache,
//! nothing touches the network.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::toml::{self, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub u64, pub u64, pub u64);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// `1`, `1.2`, `1.2.3`, with or without a leading `v`; pre-release tags are not versions.
pub fn parse_version(s: &str) -> Option<Version> {
    let s = s.strip_prefix('v').unwrap_or(s);
    let parts: Vec<&str> = s.split('.').collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let n = |i: usize| parts.get(i).map(|p| p.parse::<u64>().unwrap_or(0)).unwrap_or(0);
    Some(Version(n(0), n(1), n(2)))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Req {
    /// The lowest version that works.
    Min(Version),
    /// A branch, tag or commit, for code without released versions.
    Rev(String),
}

#[derive(Clone, Debug)]
pub enum DepSource {
    Git { url: String, req: Req },
    Path(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Dep {
    pub name: String,
    pub source: DepSource,
}

#[derive(Debug)]
pub struct Manifest {
    pub name: Option<String>,
    pub deps: Vec<Dep>,
    pub settings: Settings,
}

/// What a package's `uni.toml` says about how its files are checked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// `edition = "2026"` in `[package]`.
    pub edition: crate::edition::Edition,
    /// `experimental = true` in `[features]`: the package uses experimental parts of the
    /// standard library without a warning.
    pub experimental: bool,
}

impl Settings {
    /// For a file that belongs to no package.
    pub fn loose() -> Settings {
        Settings { edition: crate::edition::NEWEST, experimental: false }
    }
}

impl Manifest {
    fn empty() -> Manifest {
        Manifest { name: None, deps: vec![], settings: Settings { edition: crate::edition::UNNAMED, experimental: false } }
    }
}

pub fn read_manifest(dir: &Path) -> Result<Option<Manifest>, String> {
    let path = dir.join("uni.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(None) };
    parse_manifest(&text, dir).map(Some).map_err(|e| format!("{}: {}", path.display(), e))
}

fn parse_manifest(text: &str, dir: &Path) -> Result<Manifest, String> {
    let doc = toml::parse(text)?;
    let name = doc.table("package").and_then(|t| t.get("name")).and_then(|v| v.as_str()).map(|s| s.to_string());
    let mut settings = Manifest::empty().settings;
    // The compiler version first: a compiler too old for the package may not know its edition.
    if let Some(v) = doc.table("package").and_then(|t| t.get("uni")) {
        let Some(req) = v.as_str() else { return Err("`uni` is a minimum version in quotes, as in `uni = \">=0.1\"`".into()) };
        crate::edition::check_requirement(req)?;
    }
    if let Some(v) = doc.table("package").and_then(|t| t.get("edition")) {
        let Some(e) = v.as_str() else { return Err(format!("`edition` is a string, as in `edition = \"{}\"`", crate::edition::NEWEST.name())) };
        settings.edition = crate::edition::Edition::parse(e)?;
    }
    if let Some(t) = doc.table("features") {
        for (key, v) in t {
            match (key.as_str(), v) {
                ("experimental", Value::Bool(b)) => settings.experimental = *b,
                ("experimental", _) => return Err("[features]: `experimental` is `true` or `false`".into()),
                _ => return Err(format!("[features]: unknown feature `{}`; the only one is `experimental`", key)),
            }
        }
    }
    let mut deps = vec![];
    if let Some(t) = doc.table("dependencies") {
        for (dname, v) in t {
            if !valid_name(dname) {
                return Err(format!("`{}` cannot name a dependency: names are snake_case, as in `json_tools`", dname));
            }
            let Value::Table(spec) = v else {
                return Err(format!("dependency `{}` must be a table, as in `{} = {{ git = \"https://...\", version = \"1.0.0\" }}`", dname, dname));
            };
            let get = |k: &str| spec.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
            let source = if let Some(p) = get("path") {
                DepSource::Path(dir.join(p))
            } else if let Some(url) = get("git") {
                let req = match (get("version"), get("rev")) {
                    (Some(v), None) => Req::Min(parse_version(&v).ok_or_else(|| format!("dependency `{}`: `{}` is not a version such as `1.2.0`", dname, v))?),
                    (None, Some(r)) => Req::Rev(r),
                    (None, None) => return Err(format!("dependency `{}` needs a `version` (a tag such as `1.2.0`) or a `rev` (a branch or commit)", dname)),
                    (Some(_), Some(_)) => return Err(format!("dependency `{}` has both `version` and `rev`; keep one", dname)),
                };
                DepSource::Git { url, req }
            } else {
                return Err(format!("dependency `{}` needs `git = \"...\"` or `path = \"...\"`", dname));
            };
            deps.push(Dep { name: dname.clone(), source });
        }
    }
    Ok(Manifest { name, deps, settings })
}

/// Applies the `[build]` table of the `uni.toml` in `root`, if there is one, to the options of
/// `uni build`. What the command line gave stays: its flags add to the table's, and its
/// `--target` and `--sanitize` replace the table's.
pub fn build_defaults(root: &Path, opts: &mut crate::BuildOptions) -> Result<(), String> {
    let path = root.join("uni.toml");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let doc = toml::parse(&text).map_err(|e| format!("{}: {}", path.display(), e))?;
    let Some(table) = doc.table("build") else { return Ok(()) };
    let at = |e: String| format!("{}: [build]: {}", path.display(), e);
    for (key, v) in table {
        match (key.as_str(), v) {
            ("release", Value::Bool(b)) => opts.release |= *b,
            ("checked", Value::Bool(b)) => opts.checked |= *b,
            ("profile", Value::Bool(b)) => opts.profile |= *b,
            ("static", Value::Bool(b)) => opts.static_link |= *b,
            ("strip", Value::Bool(b)) => opts.strip |= *b,
            ("cpu", Value::Str(s)) if s == "native" => opts.cpu_native = true,
            ("target", Value::Str(s)) => {
                if opts.target.is_none() {
                    opts.target = Some(s.clone());
                }
            }
            ("sanitize", Value::Str(s)) => {
                if opts.sanitize.is_empty() {
                    opts.sanitize = crate::toolchain::parse_sanitize(s).map_err(at)?;
                }
            }
            ("release" | "checked" | "profile" | "static" | "strip", _) => return Err(at(format!("`{}` is `true` or `false`", key))),
            ("cpu", _) => return Err(at("`cpu` can only be \"native\"".into())),
            ("target" | "sanitize", _) => return Err(at(format!("`{}` is a string, as in `{} = \"{}\"`", key, key, if key == "target" { "aarch64-linux-gnu" } else { "address,undefined" }))),
            _ => return Err(at(format!("unknown setting `{}`; it takes release, checked, profile, static, strip, cpu, target and sanitize", key))),
        }
    }
    Ok(())
}

pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false) && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

// ---------- the cache ----------

pub fn home() -> PathBuf {
    if let Ok(h) = std::env::var("UNI_HOME") {
        return PathBuf::from(h);
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".uni")
}

/// A folder name for a repository: readable, and unique through a hash of the full URL.
fn url_key(url: &str) -> String {
    let mut h = crate::sha256::Sha256::new();
    h.update(url.as_bytes());
    let hash = h.hex();
    let tail: String = url.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("pkg").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    format!("{}-{}", tail, &hash[..12])
}

fn git(dir: Option<&Path>, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.arg("--git-dir").arg(d);
    }
    cmd.args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    let out = cmd.output().map_err(|e| format!("cannot run git: {}", e))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// A folder of its own to make `dir` in, beside it, for this process: two `uni` processes
/// fetching the same package at once each make their own. Those that processes killed long
/// ago left are removed.
fn staging(dir: &Path) -> PathBuf {
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if let Some(Ok(rd)) = dir.parent().map(std::fs::read_dir) {
        for e in rd.flatten() {
            let stale = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() >= 6 * 3600);
            if stale && e.file_name().to_string_lossy().starts_with(&format!("{}.tmp", name)) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let tmp = dir.with_file_name(format!("{}.tmp{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    tmp
}

/// Puts a folder made by `staging` in place, unless another process put one there first,
/// which is then kept: both are the same.
fn place(tmp: &Path, dir: &Path, done: impl Fn(&Path) -> bool) -> Result<(), String> {
    match std::fs::rename(tmp, dir) {
        Ok(()) => Ok(()),
        Err(_) if done(dir) => {
            let _ = std::fs::remove_dir_all(tmp);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(tmp);
            Err(format!("cannot write {}: {}", dir.display(), e))
        }
    }
}

/// Whether a text is a commit's name as git writes it (SHA-1 or SHA-256, in hexadecimal),
/// which no option of git's can be mistaken for.
fn is_commit(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

struct Cache {
    /// Repositories already fetched in this run.
    fetched: HashSet<String>,
    quiet: bool,
}

impl Cache {
    fn mirror_dir(&self, url: &str) -> PathBuf {
        home().join("git").join(url_key(url))
    }

    /// The local mirror of a repository, cloned or brought up to date once per run.
    fn mirror(&mut self, url: &str) -> Result<PathBuf, String> {
        let dir = self.mirror_dir(url);
        if self.fetched.contains(url) {
            return Ok(dir);
        }
        if !self.quiet {
            eprintln!("fetching {}", url);
        }
        if dir.join("HEAD").is_file() {
            git(Some(&dir), &["fetch", "--quiet", "--prune", "--tags", "origin", "+refs/heads/*:refs/heads/*"]).map_err(|e| format!("cannot fetch {}: {}", url, e))?;
        } else {
            let _ = std::fs::create_dir_all(dir.parent().unwrap());
            let tmp = staging(&dir);
            // `--`: a URL is never taken for an option.
            git(None, &["clone", "--quiet", "--mirror", "--", url, tmp.to_str().unwrap()]).map_err(|e| {
                let _ = std::fs::remove_dir_all(&tmp);
                format!("cannot clone {}: {}", url, e)
            })?;
            place(&tmp, &dir, |d| d.join("HEAD").is_file())?;
        }
        self.fetched.insert(url.to_string());
        Ok(dir)
    }

    /// Released versions: tags that are versions, newest last.
    fn versions(&mut self, url: &str) -> Result<Vec<(Version, String)>, String> {
        let m = self.mirror(url)?;
        let mut out: Vec<(Version, String)> = git(Some(&m), &["tag", "--list"])?.lines().filter_map(|t| parse_version(t.trim()).map(|v| (v, t.trim().to_string()))).collect();
        out.sort();
        Ok(out)
    }

    fn commit_of(&mut self, url: &str, rev: &str) -> Result<String, String> {
        // A revision is never taken for an option either.
        if rev.starts_with('-') {
            return Err(format!("`{}` is not a branch, tag or commit", rev));
        }
        let m = self.mirror(url)?;
        git(Some(&m), &["rev-parse", "--verify", "--quiet", &format!("{}^{{commit}}", rev)]).map(|s| s.trim().to_string()).map_err(|_| format!("{} has no branch, tag or commit `{}`", url, rev))
    }

    /// The files of one commit, unpacked once and never changed after.
    fn checkout(&mut self, url: &str, commit: &str) -> Result<PathBuf, String> {
        // The commit comes from `uni.lock` or from git: a name, never an option or a path.
        if !is_commit(commit) {
            return Err(format!("`{}` is not a commit of {}", commit, url));
        }
        let dir = home().join("pkg").join(url_key(url)).join(commit);
        if dir.is_dir() {
            return Ok(dir);
        }
        let m = self.mirror(url)?;
        let _ = std::fs::create_dir_all(dir.parent().unwrap());
        let tmp = staging(&dir);
        std::fs::create_dir_all(&tmp).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;
        let archive = Command::new("git")
            .arg("--git-dir")
            .arg(&m)
            .args(["archive", "--format=tar", commit])
            .output()
            .map_err(|e| format!("cannot run git: {}", e))?;
        if !archive.status.success() {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!("cannot read {} at {}: {}", url, commit, String::from_utf8_lossy(&archive.stderr).trim()));
        }
        let mut tar = Command::new("tar").args(["-x", "-C"]).arg(&tmp).stdin(std::process::Stdio::piped()).spawn().map_err(|e| format!("cannot run tar: {}", e))?;
        use std::io::Write;
        tar.stdin.take().unwrap().write_all(&archive.stdout).map_err(|e| e.to_string())?;
        if !tar.wait().map(|s| s.success()).unwrap_or(false) {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!("cannot unpack {} at {}", url, commit));
        }
        place(&tmp, &dir, |d| d.is_dir())?;
        Ok(dir)
    }
}

/// A hash of every file in a package (paths and contents, in order), as `uni.lock` records it.
pub fn tree_hash(dir: &Path) -> String {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().map(|n| n == ".git").unwrap_or(false) {
                continue;
            }
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.push(p.strip_prefix(base).unwrap().to_path_buf());
            }
        }
    }
    let mut files = vec![];
    walk(dir, dir, &mut files);
    files.sort();
    let mut h = crate::sha256::Sha256::new();
    for f in files {
        let data = std::fs::read(dir.join(&f)).unwrap_or_default();
        let name = f.to_string_lossy().replace('\\', "/");
        h.update(format!("{}\0{}\0", name, data.len()).as_bytes());
        h.update(&data);
    }
    format!("sha256-{}", h.hex())
}

// ---------- the lock ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Locked {
    pub url: String,
    pub version: Option<Version>,
    pub rev: Option<String>,
    pub commit: String,
    pub hash: String,
    /// Whether the build uses it. Versions that are only asked for (and lose to a higher
    /// minimum) are kept too, so choosing versions again needs no network.
    pub used: bool,
}

fn read_lock(root: &Path) -> Result<Vec<Locked>, String> {
    let path = root.join("uni.lock");
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(vec![]) };
    let doc = toml::parse(&text).map_err(|e| format!("{}: {}", path.display(), e))?;
    let mut out = vec![];
    for t in doc.arrays.get("package").cloned().unwrap_or_default() {
        let get = |k: &str| t.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
        let (Some(url), Some(commit), Some(hash)) = (get("git"), get("commit"), get("hash")) else {
            return Err(format!("{}: a package without `git`, `commit` or `hash`; delete the file to make it again", path.display()));
        };
        let used = !matches!(t.get("used"), Some(Value::Bool(false)));
        out.push(Locked { url, version: get("version").and_then(|v| parse_version(&v)), rev: get("rev"), commit, hash, used });
    }
    Ok(out)
}

fn write_lock(root: &Path, entries: &[Locked]) -> Result<(), String> {
    let mut s = String::from("# Written by uni: the exact version of every package. Commit this file.\nversion = 1\n");
    for e in entries {
        s.push_str("\n[[package]]\n");
        s.push_str(&format!("git = {}\n", toml::quote(&e.url)));
        if let Some(v) = e.version {
            s.push_str(&format!("version = {}\n", toml::quote(&v.to_string())));
        }
        if let Some(r) = &e.rev {
            s.push_str(&format!("rev = {}\n", toml::quote(r)));
        }
        s.push_str(&format!("commit = {}\nhash = {}\n", toml::quote(&e.commit), toml::quote(&e.hash)));
        if !e.used {
            s.push_str("used = false\n");
        }
    }
    std::fs::write(root.join("uni.lock"), s).map_err(|e| format!("cannot write uni.lock: {}", e))
}

// ---------- resolution ----------

/// Where each package's dependencies are: for every package folder, its dependency names.
#[derive(Default, Debug)]
pub struct Packages {
    pub deps: HashMap<PathBuf, HashMap<String, PathBuf>>,
    /// Each package folder's edition and features.
    pub settings: HashMap<PathBuf, Settings>,
    /// Selected git packages, for `uni deps`: url, version or rev, folder.
    pub selected: Vec<(String, String, PathBuf)>,
}

impl Packages {
    pub fn dep_dir(&self, package_root: &Path, name: &str) -> Option<&PathBuf> {
        let root = package_root.canonicalize().unwrap_or(package_root.to_path_buf());
        self.deps.get(&root).and_then(|m| m.get(name))
    }

    /// The edition and features of the package whose root is `package_root`; a folder with no
    /// `uni.toml` gets those of a file that belongs to no package.
    pub fn settings_of(&self, package_root: &Path) -> Settings {
        let root = package_root.canonicalize().unwrap_or(package_root.to_path_buf());
        self.settings.get(&root).copied().unwrap_or_else(Settings::loose)
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Node {
    Ver(Version),
    Rev(String),
}

fn canon(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or(p.to_path_buf())
}

/// Resolves the dependencies of the project at `root`, fetching what is missing, and brings
/// `uni.lock` up to date.
pub fn prepare(root: &Path, quiet: bool) -> Result<Packages, String> {
    prepare_with(root, &mut Cache { fetched: HashSet::new(), quiet })
}

fn prepare_with(root: &Path, cache: &mut Cache) -> Result<Packages, String> {
    let root = canon(root);
    let Some(manifest) = read_manifest(&root)? else { return Ok(Packages::default()) };
    let lock = read_lock(&root)?;
    let mut pk = Packages::default();
    // Manifests to read: the root and path dependencies (by folder), then git packages.
    let mut local_todo: Vec<(PathBuf, Manifest)> = vec![(root.clone(), manifest)];
    let mut local_seen: HashSet<PathBuf> = HashSet::new();
    local_seen.insert(root.clone());
    let mut git_todo: Vec<(String, Req, String)> = vec![];
    let mut nodes: HashMap<(String, Node), (String, PathBuf)> = HashMap::new();
    let mut manifests: HashMap<PathBuf, Vec<Dep>> = HashMap::new();
    let mut mins: BTreeMap<String, Vec<Version>> = BTreeMap::new();
    let mut revs: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    loop {
        if let Some((dir, m)) = local_todo.pop() {
            for d in &m.deps {
                match &d.source {
                    DepSource::Path(p) => {
                        let p = canon(p);
                        if !p.is_dir() {
                            return Err(format!("dependency `{}` points at {}, which is not a folder", d.name, p.display()));
                        }
                        if local_seen.insert(p.clone()) {
                            let pm = read_manifest(&p)?.unwrap_or_else(Manifest::empty);
                            local_todo.push((p, pm));
                        }
                    }
                    DepSource::Git { url, req } => git_todo.push((url.clone(), req.clone(), d.name.clone())),
                }
            }
            pk.settings.insert(dir.clone(), m.settings);
            manifests.insert(dir, m.deps);
            continue;
        }
        let Some((url, req, name)) = git_todo.pop() else { break };
        // The commit a requirement names, from the lock when it is there.
        let (node, commit) = match &req {
            Req::Min(v) => {
                let locked = lock.iter().find(|l| l.url == url && l.version == Some(*v)).map(|l| l.commit.clone());
                let commit = match locked {
                    Some(c) => c,
                    None => {
                        let vs = cache.versions(&url)?;
                        let Some((_, tag)) = vs.iter().find(|(x, _)| x == v) else {
                            let have: Vec<String> = vs.iter().rev().take(5).map(|(x, _)| x.to_string()).collect();
                            return Err(format!(
                                "dependency `{}` needs version {} of {}, which has no such tag{}",
                                name,
                                v,
                                url,
                                if have.is_empty() { " (it has no version tags; use `rev`)".to_string() } else { format!(" (newest: {})", have.join(", ")) }
                            ));
                        };
                        cache.commit_of(&url, tag)?
                    }
                };
                mins.entry(url.clone()).or_default().push(*v);
                (Node::Ver(*v), commit)
            }
            Req::Rev(r) => {
                let locked = lock.iter().find(|l| l.url == url && l.rev.as_deref() == Some(r.as_str())).map(|l| l.commit.clone());
                let commit = match locked {
                    Some(c) => c,
                    None => cache.commit_of(&url, r)?,
                };
                revs.entry(url.clone()).or_default().push((r.clone(), commit.clone()));
                (Node::Rev(commit.clone()), commit)
            }
        };
        if nodes.contains_key(&(url.clone(), node.clone())) {
            continue;
        }
        let dir = cache.checkout(&url, &commit)?;
        let m = read_manifest(&dir)?.unwrap_or_else(Manifest::empty);
        for d in &m.deps {
            match &d.source {
                DepSource::Git { url: u, req: r } => git_todo.push((u.clone(), r.clone(), d.name.clone())),
                DepSource::Path(_) => return Err(format!("{} uses a `path` dependency (`{}`), which only works on its author's machine", url, d.name)),
            }
        }
        pk.settings.insert(canon(&dir), m.settings);
        manifests.insert(canon(&dir), m.deps);
        nodes.insert((url, node), (commit, canon(&dir)));
    }
    // Minimal version selection: the highest minimum wins; a pinned commit must be the only one.
    let mut chosen: BTreeMap<String, (Node, String, PathBuf)> = BTreeMap::new();
    let urls: HashSet<String> = mins.keys().chain(revs.keys()).cloned().collect();
    let mut urls: Vec<String> = urls.into_iter().collect();
    urls.sort();
    for url in urls {
        let ms = mins.get(&url).cloned().unwrap_or_default();
        let rs = revs.get(&url).cloned().unwrap_or_default();
        let node = if !rs.is_empty() {
            let commits: HashSet<&String> = rs.iter().map(|(_, c)| c).collect();
            if commits.len() > 1 || !ms.is_empty() {
                return Err(format!("{} is needed at different commits or versions ({}); make every `uni.toml` that names it agree", url, rs.iter().map(|(r, _)| r.clone()).chain(ms.iter().map(|v| v.to_string())).collect::<Vec<_>>().join(", ")));
            }
            Node::Rev(rs[0].1.clone())
        } else {
            let best = *ms.iter().max().unwrap();
            if let Some(other) = ms.iter().find(|v| v.0 != best.0) {
                return Err(format!("{} is needed at major versions {} and {}, which are not compatible", url, other.0, best.0));
            }
            Node::Ver(best)
        };
        let (commit, dir) = nodes[&(url.clone(), node.clone())].clone();
        chosen.insert(url, (node, commit, dir));
    }
    // Each package folder's names for its dependencies.
    for (dir, deps) in &manifests {
        let mut names = HashMap::new();
        for d in deps {
            let target = match &d.source {
                DepSource::Path(p) => canon(p),
                DepSource::Git { url, .. } => chosen[url].2.clone(),
            };
            names.insert(d.name.clone(), target);
        }
        pk.deps.insert(dir.clone(), names);
    }
    // The lock, with every package checked against the hash recorded for it.
    let mut entries = vec![];
    let mut all: Vec<(&(String, Node), &(String, PathBuf))> = nodes.iter().collect();
    all.sort_by(|a, b| (&a.0 .0, format!("{:?}", a.0 .1)).cmp(&(&b.0 .0, format!("{:?}", b.0 .1))));
    for ((url, node), (commit, dir)) in all {
        let used = chosen.get(url).map(|c| &c.0 == node).unwrap_or(false);
        let hash = tree_hash(dir);
        if let Some(old) = lock.iter().find(|l| &l.url == url && &l.commit == commit) {
            if old.hash != hash {
                return Err(format!(
                    "the files of {} at {} do not match uni.lock (the cache at {} was changed); delete that folder to fetch it again",
                    url,
                    commit,
                    dir.display()
                ));
            }
        }
        let (version, rev) = match node {
            Node::Ver(v) => (Some(*v), None),
            Node::Rev(_) => (None, revs[url].first().map(|(r, _)| r.clone())),
        };
        if used {
            pk.selected.push((url.clone(), version.map(|v| v.to_string()).or(rev.clone()).unwrap_or_default(), dir.clone()));
        }
        entries.push(Locked { url: url.clone(), version, rev, commit: commit.clone(), hash, used });
    }
    if entries != lock {
        if entries.is_empty() && !root.join("uni.lock").is_file() {
            return Ok(pk);
        }
        write_lock(&root, &entries)?;
    }
    Ok(pk)
}

// ---------- commands ----------

/// The project folder for a command: the nearest folder at or above the current one with a
/// `uni.toml`.
fn project_dir() -> Result<PathBuf, String> {
    let mut cur = std::env::current_dir().map_err(|e| e.to_string())?;
    loop {
        if cur.join("uni.toml").is_file() {
            return Ok(cur);
        }
        if !cur.pop() {
            return Err("no uni.toml here or in any folder above; `uni new NAME` makes a project".into());
        }
    }
}

/// Sets `name = value` in the `[dependencies]` table of a `uni.toml`, keeping everything else.
fn set_dependency(text: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let start = lines.iter().position(|l| l.trim() == "[dependencies]");
    let entry = format!("{} = {}", name, value);
    match start {
        None => {
            if lines.last().map(|l| !l.trim().is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
            lines.push("[dependencies]".into());
            lines.push(entry);
        }
        Some(s) => {
            let end = lines[s + 1..].iter().position(|l| l.trim_start().starts_with('[')).map(|i| s + 1 + i).unwrap_or(lines.len());
            let existing = (s + 1..end).find(|&i| lines[i].split('=').next().map(|k| k.trim() == name).unwrap_or(false));
            match existing {
                Some(i) => lines[i] = entry,
                None => {
                    // After the last entry, before blank lines that end the table.
                    let mut at = end;
                    while at > s + 1 && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    lines.insert(at, entry);
                }
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn remove_dependency(text: &str, name: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let s = lines.iter().position(|l| l.trim() == "[dependencies]")?;
    let end = lines[s + 1..].iter().position(|l| l.trim_start().starts_with('[')).map(|i| s + 1 + i).unwrap_or(lines.len());
    let i = (s + 1..end).find(|&i| lines[i].split('=').next().map(|k| k.trim() == name).unwrap_or(false))?;
    let mut out: Vec<&str> = lines.clone();
    out.remove(i);
    Some(out.join("\n") + "\n")
}

pub fn cmd_new(args: &[String]) -> i32 {
    let Some(name) = args.first() else {
        eprintln!("usage: uni new NAME");
        return 2;
    };
    let dir = PathBuf::from(name);
    let pname = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().replace('-', "_");
    if !valid_name(&pname) {
        crate::ui::error(&format!("`{}` cannot name a package: names are snake_case, as in `todo_list`", pname));
        return 2;
    }
    if dir.exists() {
        crate::ui::error(&format!("{} already exists", dir.display()));
        return 1;
    }
    let files = [
        (
            "uni.toml",
            format!(
                "[package]\nname = {}\nversion = \"0.1.0\"\nedition = {}\nuni = {}\n\n[dependencies]\n",
                toml::quote(&pname),
                toml::quote(crate::edition::NEWEST.name()),
                toml::quote(&crate::edition::requirement_for_new())
            ),
        ),
        ("main.uni", "fn main() {\n    print(\"hello from {}\")\n}\n".replace("{}", &pname)),
        (".gitignore", format!("/{}\n", pname)),
    ];
    if std::fs::create_dir_all(&dir).is_err() {
        crate::ui::error(&format!("cannot create {}", dir.display()));
        return 1;
    }
    for (f, text) in files {
        if let Err(e) = std::fs::write(dir.join(f), text) {
            crate::ui::error(&format!("cannot write {}: {}", f, e));
            return 1;
        }
    }
    println!("created {}: run it with `uni run {}`", dir.display(), dir.display());
    0
}

/// The name a repository's package gives itself, or the last part of its URL.
fn package_name(url: &str, rev: Option<&str>) -> String {
    let mut cache = Cache { fetched: HashSet::new(), quiet: true };
    let from_toml = (|| {
        let commit = match rev {
            Some(r) => cache.commit_of(url, r).ok()?,
            None => {
                let vs = cache.versions(url).ok()?;
                let (_, tag) = vs.last()?;
                cache.commit_of(url, tag).ok()?
            }
        };
        let dir = cache.checkout(url, &commit).ok()?;
        read_manifest(&dir).ok()??.name
    })();
    from_toml.unwrap_or_else(|| {
        let tail = url.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("pkg").to_string();
        tail.trim_start_matches("uni-").replace('-', "_").to_lowercase()
    })
}

/// `uni add NAME URL [VERSION]`, `uni add NAME URL --rev REV`, `uni add NAME --path DIR`; the
/// name may be left out for a git package, which then goes by the name in its uni.toml.
pub fn cmd_add(args: &[String]) -> i32 {
    let flag = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let plain: Vec<&String> = {
        let mut out = vec![];
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--rev" || args[i] == "--path" {
                i += 2;
                continue;
            }
            out.push(&args[i]);
            i += 1;
        }
        out
    };
    let Some(first) = plain.first() else {
        eprintln!("usage: uni add [NAME] GIT_URL [VERSION] | uni add [NAME] GIT_URL --rev REV | uni add NAME --path DIR");
        return 2;
    };
    // `uni add URL`: the name is the one the package gives itself in its uni.toml.
    let mut plain = plain.clone();
    let looks_like_url = |s: &str| s.contains('/') || s.contains(':') || s.ends_with(".git");
    let given_name;
    if looks_like_url(first) {
        given_name = package_name(first, flag("--rev").as_deref());
        plain.insert(0, &given_name);
    }
    let name = plain[0];
    if !valid_name(name) {
        crate::ui::error(&format!("`{}` cannot name a dependency: names are snake_case, as in `json_tools`", name));
        return 2;
    }
    let root = match project_dir() {
        Ok(r) => r,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            return 1;
        }
    };
    let mut cache = Cache { fetched: HashSet::new(), quiet: false };
    let (value, said) = if let Some(p) = flag("--path") {
        (format!("{{ path = {} }}", toml::quote(&p)), format!("{} from {}", name, p))
    } else {
        let Some(url) = plain.get(1) else {
            crate::ui::error(&format!("`uni add {}` needs a git URL, or `--path DIR`", name));
            return 2;
        };
        if let Some(rev) = flag("--rev") {
            if let Err(e) = cache.commit_of(url, &rev) {
                crate::ui::error(&format!("{}", e));
                return 1;
            }
            (format!("{{ git = {}, rev = {} }}", toml::quote(url), toml::quote(&rev)), format!("{} {} ({})", name, rev, url))
        } else {
            let version = match plain.get(2) {
                Some(v) => match parse_version(v) {
                    Some(v) => v,
                    None => {
                        crate::ui::error(&format!("`{}` is not a version such as `1.2.0`", v));
                        return 2;
                    }
                },
                None => match cache.versions(url) {
                    Ok(vs) if !vs.is_empty() => vs.last().unwrap().0,
                    Ok(_) => {
                        crate::ui::error(&format!("{} has no version tags; name a branch or commit with `--rev`", url));
                        return 1;
                    }
                    Err(e) => {
                        crate::ui::error(&format!("{}", e));
                        return 1;
                    }
                },
            };
            (format!("{{ git = {}, version = {} }}", toml::quote(url), toml::quote(&version.to_string())), format!("{} {} ({})", name, version, url))
        }
    };
    let path = root.join("uni.toml");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let new = set_dependency(&old, name, &value);
    if let Err(e) = std::fs::write(&path, &new) {
        crate::ui::error(&format!("cannot write uni.toml: {}", e));
        return 1;
    }
    match prepare_with(&root, &mut cache) {
        Ok(_) => {
            println!("added {}", said);
            0
        }
        Err(e) => {
            let _ = std::fs::write(&path, old);
            crate::ui::error(&format!("{}\nuni.toml was left as it was", e));
            1
        }
    }
}

pub fn cmd_remove(args: &[String]) -> i32 {
    let Some(name) = args.first() else {
        eprintln!("usage: uni remove NAME");
        return 2;
    };
    let root = match project_dir() {
        Ok(r) => r,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            return 1;
        }
    };
    let path = root.join("uni.toml");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let Some(new) = remove_dependency(&old, name) else {
        crate::ui::error(&format!("uni.toml has no dependency `{}`", name));
        return 1;
    };
    if let Err(e) = std::fs::write(&path, new) {
        crate::ui::error(&format!("cannot write uni.toml: {}", e));
        return 1;
    }
    match prepare(&root, true) {
        Ok(_) => {
            println!("removed {}", name);
            0
        }
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            1
        }
    }
}

/// `uni update [NAME...]`: each named dependency (all, by default) moves to its newest release
/// with the same major version.
pub fn cmd_update(args: &[String]) -> i32 {
    let root = match project_dir() {
        Ok(r) => r,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            return 1;
        }
    };
    let m = match read_manifest(&root) {
        Ok(Some(m)) => m,
        Ok(None) => return 0,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            return 1;
        }
    };
    let path = root.join("uni.toml");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut cache = Cache { fetched: HashSet::new(), quiet: false };
    let mut changed = 0;
    for d in &m.deps {
        if !args.is_empty() && !args.contains(&d.name) {
            continue;
        }
        let DepSource::Git { url, req: Req::Min(cur) } = &d.source else { continue };
        let vs = match cache.versions(url) {
            Ok(v) => v,
            Err(e) => {
                crate::ui::error(&format!("{}", e));
                return 1;
            }
        };
        let Some((best, _)) = vs.iter().filter(|(v, _)| v.0 == cur.0).last() else { continue };
        if best > cur {
            text = set_dependency(&text, &d.name, &format!("{{ git = {}, version = {} }}", toml::quote(url), toml::quote(&best.to_string())));
            println!("{} {} -> {}", d.name, cur, best);
            changed += 1;
        }
    }
    if changed > 0 {
        if let Err(e) = std::fs::write(&path, &text) {
            crate::ui::error(&format!("cannot write uni.toml: {}", e));
            return 1;
        }
    } else {
        println!("every dependency is at its newest compatible version");
    }
    cache.quiet = true;
    match prepare_with(&root, &mut cache) {
        Ok(_) => 0,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            1
        }
    }
}

pub fn cmd_fetch(_args: &[String]) -> i32 {
    let root = match project_dir() {
        Ok(r) => r,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            return 1;
        }
    };
    match prepare(&root, false) {
        Ok(p) => {
            println!("{} package{} ready", p.selected.len(), if p.selected.len() == 1 { "" } else { "s" });
            0
        }
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            1
        }
    }
}

/// `uni deps`: the project's dependencies by name, then every package the build uses.
pub fn cmd_deps(_args: &[String]) -> i32 {
    let root = match project_dir() {
        Ok(r) => r,
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            return 1;
        }
    };
    match prepare(&root, true) {
        Ok(p) => {
            let mut direct: Vec<(String, PathBuf)> = p.deps.get(&canon(&root)).map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
            direct.sort();
            for (name, dir) in &direct {
                let what = p.selected.iter().find(|s| &s.2 == dir).map(|s| format!("{} {}", s.1, s.0)).unwrap_or_else(|| format!("path {}", dir.display()));
                println!("{} {}", name, what);
            }
            let indirect: Vec<&(String, String, PathBuf)> = p.selected.iter().filter(|s| !direct.iter().any(|(_, d)| d == &s.2)).collect();
            if !indirect.is_empty() {
                println!("needed by those:");
                for s in indirect {
                    println!("  {} {}", s.0, s.1);
                }
            }
            0
        }
        Err(e) => {
            crate::ui::error(&format!("{}", e));
            1
        }
    }
}
