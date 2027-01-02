//! Native code: the C, C++ and Objective-C sources that a program's or a package's `uni.toml`
//! lists under `[native]`, and those a standard library module brings (SPEC.md section 12.1,
//! "Native code"; docs/decisions/0018-native-sources.md).
//!
//! Each source is compiled with the program's C compiler, or the C++ compiler that goes with
//! it, and the program's flags, so `--release`, `--sanitize`, `--static` and `--target` apply
//! to it as to the program's own C; the objects and libraries are linked into the executable.
//! Objects are kept in the build cache (`native/`) by a hash of the compiler, its flags and the
//! source's path and text. Beside each object is the list of headers it included (from the
//! compiler's `-MMD`), with their sizes and modification times, so a changed header compiles
//! it again. `UNI_BUILD_LOG=1` says what was compiled and what reused.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::toml::{self, Value};
use crate::{cache, ui, BuildOptions};

/// The native code of one package, or of one standard library module.
#[derive(Clone, Debug, Default)]
pub struct Native {
    /// Where it comes from, for messages: a `uni.toml`, or `std font`.
    pub origin: String,
    pub sources: Vec<PathBuf>,
    pub include: Vec<PathBuf>,
    pub defines: Vec<String>,
    pub flags: Vec<String>,
    pub cxx_flags: Vec<String>,
    /// `-l` names, or paths to library files.
    pub libraries: Vec<String>,
    pub frameworks: Vec<String>,
    /// Whether C++ sources need the C++ standard library linked (they do unless the table
    /// says `cxx_runtime = false`, as HarfBuzz's code does not).
    pub cxx_runtime: bool,
    /// Folders whose paths a release build leaves out of the objects, with what to write
    /// instead: the package's root, or the standard library's folders.
    pub prefixes: Vec<(PathBuf, String)>,
}

/// The keys of `[native]` and of `[native.target.OS]`.
const KEYS: &[&str] = &["sources", "include", "defines", "flags", "cxx_flags", "libraries", "frameworks", "cxx_runtime"];

/// The systems `[native.target.OS]` may name: those Uni builds for, and those it will.
const SYSTEMS: &[&str] = &["linux", "macos", "android", "ios"];

/// The standard library modules with native code, by module: the table that lists it (read as
/// a `uni.toml` is) and the files of its own, which are written into the build cache.
const STD_NATIVE: &[(&str, &str)] = &[
    ("font", include_str!("../std/native/font.toml")),
    ("ui", include_str!("../std/native/ui.toml")),
    ("ui.gpu", include_str!("../std/native/gpu.toml")),
    ("treesitter", include_str!("../std/native/treesitter.toml")),
];

const STD_FILES: &[(&str, &str)] = &[
    ("font.c", include_str!("../std/native/font.c")),
    ("ft_modules.h", include_str!("../std/native/ft_modules.h")),
    ("ft_options.h", include_str!("../std/native/ft_options.h")),
    ("gpu.c", include_str!("../std/native/gpu.c")),
    ("gpu_shaders.h", include_str!("../std/native/gpu_shaders.h")),
    ("gpu_msl.h", include_str!("../std/native/gpu_msl.h")),
    ("ui_android_dex.h", include_str!("../std/native/ui_android_dex.h")),
    ("ui_android.c", include_str!("../std/native/ui_android.c")),
    ("treesitter.c", include_str!("../std/native/treesitter.c")),
];

/// The kind of a source, by its extension.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Lang {
    C,
    Cxx,
    ObjC,
    ObjCxx,
}

fn lang_of(path: &Path) -> Option<Lang> {
    match path.extension()?.to_str()? {
        "c" => Some(Lang::C),
        "cc" | "cpp" | "cxx" | "c++" => Some(Lang::Cxx),
        "m" => Some(Lang::ObjC),
        "mm" => Some(Lang::ObjCxx),
        _ => None,
    }
}

/// Reads the `[native]` table of a manifest, and the `[native.target.OS]` table for the
/// system built for. `vars` are the `$name` prefixes the standard library's tables use.
/// `None` when the manifest has neither.
pub fn parse(text: &str, root: &Path, os: &str, origin: &str, vars: &[(&str, PathBuf)]) -> Result<Option<Native>, String> {
    let doc = toml::parse(text).map_err(|e| format!("{}: {}", origin, e))?;
    for name in doc.tables.keys() {
        if let Some(sys) = name.strip_prefix("native.target.") {
            if !SYSTEMS.contains(&sys) {
                return Err(format!("{}: [{}]: `{}` is not a system; [native.target.NAME] takes {}", origin, name, sys, SYSTEMS.join(", ")));
            }
        } else if name.starts_with("native.") {
            return Err(format!("{}: [{}] is not a table of native code; there are [native] and [native.target.OS]", origin, name));
        }
    }
    let target_name = format!("native.target.{}", os);
    let tables: Vec<(&str, &std::collections::BTreeMap<String, Value>)> = ["native", target_name.as_str()].iter().filter_map(|n| doc.table(n).map(|t| (*n, t))).collect();
    if tables.is_empty() {
        return Ok(None);
    }
    let mut n = Native { origin: origin.to_string(), cxx_runtime: true, ..Native::default() };
    n.prefixes.push((root.to_path_buf(), ".".into()));
    for (table, t) in tables {
        let at = |e: String| format!("{}: [{}]: {}", origin, table, e);
        for (key, value) in t {
            if !KEYS.contains(&key.as_str()) {
                return Err(at(format!("unknown setting `{}`; it takes {}", key, KEYS.join(", "))));
            }
            if key == "cxx_runtime" {
                match value {
                    Value::Bool(b) => n.cxx_runtime = *b,
                    _ => return Err(at("`cxx_runtime` is `true` or `false`".into())),
                }
                continue;
            }
            let items = match value {
                Value::Array(items) => items,
                _ => return Err(at(format!("`{}` is a list of strings, as in `{} = [\"{}\"]`", key, key, example(key)))),
            };
            let mut strings = vec![];
            for item in items {
                match item {
                    Value::Str(s) if !s.is_empty() => strings.push(s.clone()),
                    _ => return Err(at(format!("`{}` is a list of strings that are not empty, as in `{} = [\"{}\"]`", key, key, example(key)))),
                }
            }
            match key.as_str() {
                "sources" => {
                    for s in &strings {
                        let path = resolve(s, root, vars);
                        let found = expand(&path).map_err(&at)?;
                        for f in found {
                            if lang_of(&f).is_none() {
                                return Err(at(format!("`{}` is not a C (.c), C++ (.cc, .cpp, .cxx), Objective-C (.m) or Objective-C++ (.mm) source", s)));
                            }
                            if !n.sources.contains(&f) {
                                n.sources.push(f);
                            }
                        }
                    }
                }
                "include" => n.include.extend(strings.iter().map(|s| resolve(s, root, vars))),
                "defines" => n.defines.extend(strings),
                "flags" => n.flags.extend(strings),
                "cxx_flags" => n.cxx_flags.extend(strings),
                "libraries" => {
                    for s in strings {
                        // A path names a library file; a plain name is linked with `-l`.
                        if s.contains('/') || [".a", ".so", ".dylib", ".tbd"].iter().any(|e| s.ends_with(e)) {
                            n.libraries.push(resolve(&s, root, vars).display().to_string());
                        } else {
                            n.libraries.push(s);
                        }
                    }
                }
                "frameworks" => {
                    if os != "macos" && os != "ios" {
                        return Err(at(format!("frameworks are Apple's, and this build is for {}; list them under [native.target.macos]", os)));
                    }
                    n.frameworks.extend(strings);
                }
                _ => unreachable!(),
            }
        }
    }
    for (name, dir) in vars {
        n.prefixes.push((dir.clone(), name.to_string()));
    }
    Ok(Some(n))
}

fn example(key: &str) -> &'static str {
    match key {
        "sources" => "c/blur.c",
        "include" => "c/include",
        "defines" => "NDEBUG",
        "flags" | "cxx_flags" => "-Wall",
        "libraries" => "z",
        _ => "Metal",
    }
}

/// A path of a manifest: relative to the package's folder, or to a folder the standard
/// library names with `$name/`.
fn resolve(s: &str, root: &Path, vars: &[(&str, PathBuf)]) -> PathBuf {
    for (name, dir) in vars {
        if let Some(rest) = s.strip_prefix(&format!("${}", name)) {
            return dir.join(rest.trim_start_matches('/'));
        }
    }
    root.join(s)
}

/// The files a source path names: itself, or with `*` in its file name, every file of the
/// folder that matches, in order.
fn expand(path: &Path) -> Result<Vec<PathBuf>, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if !name.contains('*') {
        if !path.is_file() {
            return Err(format!("the source {} does not exist", path.display()));
        }
        return Ok(vec![path.to_path_buf()]);
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{} matches no file: cannot read the folder {} ({})", path.display(), dir.display(), e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.file_name().is_some_and(|f| matches(&name, &f.to_string_lossy())))
        .collect();
    found.sort();
    if found.is_empty() {
        return Err(format!("{} matches no file", path.display()));
    }
    Ok(found)
}

/// Whether a file name matches a pattern in which `*` stands for any text.
fn matches(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !name.starts_with(first) || name.len() < first.len() + last.len() || !name.ends_with(last) {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for p in &parts[1..parts.len() - 1] {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    true
}

/// The folder of the vendored libraries the standard library compiles, such as HarfBuzz and
/// FreeType: `$UNI_THIRD_PARTY`, beside the `uni` executable (`third_party`, or
/// `../lib/uni/third_party` as the installer puts it), or in the source tree `uni` was built
/// from.
pub fn third_party() -> Result<PathBuf, String> {
    let mut tried = vec![];
    if let Ok(d) = std::env::var("UNI_THIRD_PARTY") {
        if !d.is_empty() {
            let p = PathBuf::from(&d);
            if p.join("harfbuzz").is_dir() {
                return Ok(p);
            }
            return Err(format!("UNI_THIRD_PARTY is {}, which has no `harfbuzz` folder", d));
        }
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        tried.push(dir.join("third_party"));
        tried.push(dir.join("../lib/uni/third_party"));
    }
    tried.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/third_party")));
    for p in &tried {
        if p.join("harfbuzz").is_dir() {
            return Ok(p.canonicalize().unwrap_or(p.clone()));
        }
    }
    let shown: Vec<String> = tried.iter().map(|p| p.display().to_string()).collect();
    Err(format!(
        "the vendored C libraries of the standard library (HarfBuzz and FreeType) are not installed beside this `uni` (looked in {}). Install Uni again with install.sh, or set UNI_THIRD_PARTY to the `compiler/third_party` folder of a Uni source tree",
        shown.join(", ")
    ))
}

/// The folder that holds the standard library's own native files, written into the build
/// cache (or a scratch folder without one) under a hash of their text.
fn std_files_dir() -> Result<PathBuf, String> {
    let mut parts: Vec<&str> = vec!["uni-std-native-1"];
    for (name, text) in STD_FILES {
        parts.push(name);
        parts.push(text);
    }
    let key = cache::hash(&parts);
    // Without a cache, a folder of the temporary directory named by the same hash, which later
    // builds find again rather than writing another.
    let base = if cache::enabled() { cache::native_dir() } else { std::env::temp_dir().join("uni-std-native") };
    let dir = base.join(format!("std-{}", &key[..16]));
    if !dir.join(".complete").is_file() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
        for (name, text) in STD_FILES {
            let path = dir.join(name);
            let tmp = dir.join(format!("{}.tmp{}", name, std::process::id()));
            std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
        }
        let _ = std::fs::write(dir.join(".complete"), "");
    }
    Ok(dir)
}

/// How many files of C for assets are kept, one for each state of a folder of assets that was
/// built, and how many bytes of them: each is about three times the size of its assets.
const MAX_ASSET_FILES: usize = 20;
const MAX_ASSET_BYTES: u64 = 1 << 30;

/// The C that answers for a program's assets, written into the build cache (or a scratch
/// folder without one) under a hash of its text. Those of other states of the folder, the
/// oldest first, are removed beyond a limit.
fn assets_native(root: &Path) -> Result<Native, String> {
    let text = crate::assets::c_source(root)?;
    let key = cache::hash(&["uni-assets-1", &text]);
    let base = if cache::enabled() { cache::native_dir() } else { std::env::temp_dir().join("uni-std-native") };
    let dir = base.join("assets");
    let path = dir.join(format!("assets-{}.c", &key[..16]));
    if !path.is_file() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
        let tmp = dir.join(format!("assets-{}.c.tmp{}", &key[..16], std::process::id()));
        std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
        cache::prune(&dir, MAX_ASSET_FILES, MAX_ASSET_BYTES);
    } else {
        cache::touch(&path);
    }
    Ok(Native { origin: "the program's assets".into(), sources: vec![path], cxx_runtime: false, ..Default::default() })
}

/// The native code of a program: its own package's and its dependencies' `[native]` tables,
/// and the standard library modules it imports that have native code, for the system `os`.
pub fn collect(mods: &[crate::modules::Module], opts: &BuildOptions) -> Result<Vec<Native>, String> {
    let os = crate::toolchain::target_os(opts);
    let mut out = vec![];
    let mut seen: Vec<PathBuf> = vec![];
    let mut std_seen: Vec<&str> = vec![];
    let project = mods.first().map(|m| m.root.canonicalize().unwrap_or(m.root.clone()));
    for m in mods {
        if m.root.as_os_str() == "<std>" {
            // `std assets` asks C written for the program's own assets (`assets.rs`).
            if m.name == "assets" && !std_seen.contains(&"assets") {
                std_seen.push("assets");
                if let Some(entry) = mods.first() {
                    out.push(assets_native(&entry.root)?);
                }
                continue;
            }
            if let Some((name, text)) = STD_NATIVE.iter().find(|(n, _)| *n == m.name) {
                if std_seen.contains(name) {
                    continue;
                }
                std_seen.push(name);
                let vars = vec![("third_party", third_party()?), ("std", std_files_dir()?)];
                let origin = format!("std {}", name);
                if let Some(mut n) = parse(text, Path::new("."), os, &origin, &vars)? {
                    // On Apple's systems the renderer's shaders come compiled, when they can be.
                    if *name == "ui.gpu" {
                        if let Some(lib) = crate::metallib::source(crate::toolchain::metal_platform(opts), opts.release)? {
                            n.sources.push(lib.source);
                            // A release build that holds the library holds no shader source.
                            if lib.compiled && opts.release {
                                n.defines.push("UNI_GPU_NO_MSL".into());
                            }
                        }
                    }
                    out.push(n);
                }
            }
            continue;
        }
        let root = m.root.canonicalize().unwrap_or(m.root.clone());
        if seen.contains(&root) {
            continue;
        }
        seen.push(root.clone());
        let manifest = root.join("uni.toml");
        let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
        if let Some(mut n) = parse(&text, &root, os, &manifest.display().to_string(), &[])? {
            if project.as_ref() != Some(&root) {
                confine(&mut n, &root, &package_name(&text, &root))?;
            }
            out.push(n);
        }
    }
    Ok(out)
}

/// The name a package's manifest gives it, or its folder's.
fn package_name(text: &str, root: &Path) -> String {
    let named = toml::parse(text).ok().and_then(|d| match d.table("package").and_then(|t| t.get("name")) {
        Some(Value::Str(s)) => Some(s.clone()),
        _ => None,
    });
    named.unwrap_or_else(|| root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
}

/// The `-f` options a dependency may give, and their `-fno-` forms: options of code
/// generation and of the language, which read and write no file and start no program.
const SAFE_F: &[&str] = &[
    "asynchronous-unwind-tables",
    "blocks",
    "builtin",
    "char8_t",
    "common",
    "data-sections",
    "delete-null-pointer-checks",
    "exceptions",
    "fast-math",
    "finite-math-only",
    "function-sections",
    "gnu89-inline",
    "inline-functions",
    "math-errno",
    "ms-extensions",
    "objc-arc",
    "objc-exceptions",
    "omit-frame-pointer",
    "PIC",
    "pic",
    "PIE",
    "pie",
    "permissive",
    "rtti",
    "short-enums",
    "short-wchar",
    "signed-char",
    "slp-vectorize",
    "stack-protector",
    "stack-protector-all",
    "stack-protector-strong",
    "strict-aliasing",
    "strict-overflow",
    "threadsafe-statics",
    "trapping-math",
    "trapv",
    "unroll-loops",
    "unsigned-char",
    "unwind-tables",
    "vectorize",
    "visibility-inlines-hidden",
    "wrapv",
    "zero-initialized-in-bss",
];

/// The `-f` and `-m` options with a value (`-fvisibility=hidden`, `-march=armv8.2-a`) that a
/// dependency may give.
const SAFE_VALUED: &[&str] = &[
    "-fvisibility",
    "-ffp-contract",
    "-fmessage-length",
    "-ftemplate-depth",
    "-fconstexpr-depth",
    "-fbracket-depth",
    "-fmacro-backtrace-limit",
    "-march",
    "-mtune",
    "-mcpu",
    "-mfpu",
    "-mfloat-abi",
    "-mmacosx-version-min",
    "-mios-version-min",
    "-mprefer-vector-width",
];

/// What the flags of a dependency are held to, for messages.
const DEPENDENCY_FLAGS: &str = "a dependency's flags are -D, -U, -I with a folder inside the package, -W warnings, -std=, -O, and the -f and -m options that only change how its code compiles, since others can run programs on the machine that builds it (-wrapper, -fplugin, -Xclang, -B, @file). Give other flags in UNI_CFLAGS or in your own package's [native] table";

/// Whether a dependency may give a flag, and the flag to give instead: `-I` relative to the
/// package's folder becomes the folder's path. A dependency's code is compiled on the machine
/// that builds the program, so its flags may change how its sources compile but not what runs
/// there: no `-wrapper`, `-fplugin`, `-Xclang`, `-B`, `-specs`, `@file`, `-o` or `-MF`,
/// nothing that reads or writes a file of its choosing, and nothing passed on to the assembler
/// or linker. Each flag is one argument; a flag that would take the next one is refused, and
/// so is the next one, which is no flag.
fn safe_flag(f: &str, root: &Path) -> Result<Option<String>, String> {
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'));
    let refused = || Err(DEPENDENCY_FLAGS.to_string());
    if let Some(rest) = f.strip_prefix("-D").or_else(|| f.strip_prefix("-U")) {
        // A define is one argument, whatever its value holds.
        return if rest.is_empty() { Err("write the name in the same string, as in `-DNAME=1`, or list it under `defines`".into()) } else { Ok(None) };
    }
    if let Some(rest) = f.strip_prefix("-I") {
        let p = Path::new(rest);
        if rest.is_empty() || p.is_absolute() || !p.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
            return Err("`-I` takes a folder inside the package, in the same string, as in `-Ic/include`".into());
        }
        return Ok(Some(format!("-I{}", root.join(p).display())));
    }
    if let Some(rest) = f.strip_prefix("-W") {
        // `-Wl,`, `-Wa,` and `-Wp,` pass options on to other tools.
        return if word(rest.split_once('=').map(|(n, _)| n).unwrap_or(rest)) && !rest.contains(',') && rest.split_once('=').is_none_or(|(_, v)| word(v)) { Ok(None) } else { refused() };
    }
    if let Some(rest) = f.strip_prefix("-std=") {
        return if word(rest) { Ok(None) } else { refused() };
    }
    if matches!(f, "-O" | "-O0" | "-O1" | "-O2" | "-O3" | "-Os" | "-Oz" | "-Og" | "-Ofast" | "-w" | "-pedantic" | "-pthread") {
        return Ok(None);
    }
    if let Some((name, value)) = f.split_once('=') {
        return if SAFE_VALUED.contains(&name) && word(value) { Ok(None) } else { refused() };
    }
    if let Some(rest) = f.strip_prefix("-f") {
        let name = rest.strip_prefix("no-").unwrap_or(rest);
        return if SAFE_F.contains(&name) || name.strip_prefix("builtin-").is_some_and(word) { Ok(None) } else { refused() };
    }
    if let Some(rest) = f.strip_prefix("-m") {
        // Instruction sets and their like (`-mavx2`, `-mno-red-zone`); `-mllvm` passes the
        // next argument to LLVM.
        let plain = rest.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
        return if plain && rest != "llvm" { Ok(None) } else { refused() };
    }
    refused()
}

/// Holds a dependency's native code to what cannot run a program on the build machine or
/// reach outside the package: its flags to those `safe_flag` allows, its include folders and
/// library files to its own folder, and its library and framework names to plain names
/// (SPEC.md section 12.1, "Native code"; decision 0018).
fn confine(n: &mut Native, root: &Path, package: &str) -> Result<(), String> {
    let origin = n.origin.clone();
    let refuse = |what: &str, item: &str, why: &str| format!("{}: the package `{}` gives the {} `{}`, which a dependency may not give: {}", origin, package, what, item, why);
    let inside = |p: &Path| p.strip_prefix(root).is_ok_and(|rest| rest.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)));
    for list in [&mut n.flags, &mut n.cxx_flags] {
        for f in list.iter_mut() {
            match safe_flag(f, root) {
                Ok(Some(changed)) => *f = changed,
                Ok(None) => {}
                Err(why) => return Err(refuse("flag", f, &why)),
            }
        }
    }
    for i in &n.include {
        if !inside(i) {
            return Err(refuse("include folder", &i.display().to_string(), "its include folders are inside the package"));
        }
    }
    let name_ok = |s: &str| !s.starts_with('-') && !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'));
    for l in &n.libraries {
        if l.contains('/') {
            if !inside(Path::new(l)) {
                return Err(refuse("library", l, "its library files are inside the package"));
            }
        } else if !name_ok(l) {
            return Err(refuse("library", l, "a library is a name, as in `z`, or a file inside the package"));
        }
    }
    for f in &n.frameworks {
        if !name_ok(f) {
            return Err(refuse("framework", f, "a framework is a name, as in `Metal`"));
        }
    }
    Ok(())
}

/// A compiler command: the program and the arguments that come before every other.
#[derive(Clone, Debug)]
struct Compiler {
    program: String,
    args: Vec<String>,
}

impl Compiler {
    fn identity(&self) -> String {
        format!("{} {}", cache::tool_identity(&self.program), self.args.join(" "))
    }
}

fn c_compiler(opts: &BuildOptions) -> Compiler {
    Compiler { program: crate::cc_of(opts), args: opts.cc.as_ref().map(|c| c.args.clone()).unwrap_or_default() }
}

/// The C++ compiler that goes with the build's C compiler: `UNI_CXX`, or the C compiler's
/// C++ driver (`clang++` for `clang`, `g++` for `gcc` and the cross gcc named after a triple,
/// `c++` for `cc`, `zig c++` for `zig cc`). It is checked once with a small program that
/// includes standard headers; a clang that picked a GCC installation without C++ headers is
/// pointed at one that has them.
fn cxx_compiler(opts: &BuildOptions) -> Result<Compiler, String> {
    let c = c_compiler(opts);
    let derived = match std::env::var("UNI_CXX") {
        Ok(cxx) if !cxx.is_empty() => {
            let mut words = cxx.split_whitespace().map(|s| s.to_string());
            let program = words.next().unwrap_or_default();
            Compiler { program, args: words.chain(c.args.iter().skip(if c.program == "zig" { 1 } else { 0 }).cloned()).collect() }
        }
        _ => derive_cxx(&c)?,
    };
    let key = cache::hash(&["uni-cxx-probe-1", &derived.identity()]);
    let marker = cache::dir().join("probes").join(&key);
    if cache::enabled() {
        if let Ok(text) = std::fs::read_to_string(&marker) {
            let mut found = derived.clone();
            found.args.extend(text.lines().filter(|l| !l.is_empty()).map(|l| l.to_string()));
            return Ok(found);
        }
    }
    let mut candidates: Vec<Vec<String>> = vec![vec![]];
    let name = Path::new(&derived.program).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.starts_with("clang") && crate::toolchain::host_os() == "linux" && !derived.args.iter().any(|a| a.starts_with("--target") || a.starts_with("--gcc")) {
        for dir in gcc_installations() {
            candidates.push(vec![format!("--gcc-install-dir={}", dir.display())]);
        }
    }
    let mut first_error = String::new();
    for extra in candidates {
        let mut cxx = derived.clone();
        cxx.args.extend(extra.iter().cloned());
        match probe_cxx(&cxx) {
            Ok(()) => {
                if cache::enabled() && std::fs::create_dir_all(marker.parent().unwrap()).is_ok() {
                    let _ = std::fs::write(&marker, extra.join("\n"));
                }
                return Ok(cxx);
            }
            Err(e) if first_error.is_empty() => first_error = e,
            Err(_) => {}
        }
    }
    Err(format!(
        "the C++ compiler `{}` cannot compile C++ with its standard headers here: {}. Install the C++ standard library for it (on Debian and Ubuntu, the g++ package of the GCC version clang uses), or set UNI_CXX to a C++ compiler",
        derived.program, first_error
    ))
}

fn derive_cxx(c: &Compiler) -> Result<Compiler, String> {
    let path = Path::new(&c.program);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let with_name = |n: String| {
        let p = match path.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) => dir.join(n).display().to_string(),
            None => n,
        };
        Ok(Compiler { program: p, args: c.args.clone() })
    };
    if name == "zig" && c.args.first().map(|a| a.as_str()) == Some("cc") {
        let mut args = c.args.clone();
        args[0] = "c++".into();
        return Ok(Compiler { program: c.program.clone(), args });
    }
    if name.starts_with("musl-gcc") {
        return Err("C++ sources need a C++ compiler for musl, and `musl-gcc` has none: install zig, which brings one, or set UNI_CXX".into());
    }
    if let Some(at) = name.rfind("clang") {
        if !name[at..].starts_with("clang++") {
            return with_name(format!("{}clang++{}", &name[..at], &name[at + 5..]));
        }
        return with_name(name);
    }
    if let Some(at) = name.rfind("gcc") {
        return with_name(format!("{}g++{}", &name[..at], &name[at + 3..]));
    }
    if name == "cc" {
        return with_name("c++".into());
    }
    if name.ends_with("++") {
        return with_name(name);
    }
    Err(format!("cannot tell which C++ compiler goes with the C compiler `{}`; set UNI_CXX to one", c.program))
}

/// GCC installations whose C++ headers are installed, newest first.
fn gcc_installations() -> Vec<PathBuf> {
    let mut out: Vec<(Vec<u64>, PathBuf)> = vec![];
    for base in ["/usr/lib/gcc", "/usr/lib64/gcc"] {
        let Ok(triples) = std::fs::read_dir(base) else { continue };
        for t in triples.filter_map(|e| e.ok()) {
            let Ok(versions) = std::fs::read_dir(t.path()) else { continue };
            for v in versions.filter_map(|e| e.ok()) {
                let name = v.file_name().to_string_lossy().to_string();
                let Ok(n) = name.split('.').map(|p| p.parse::<u64>()).collect::<Result<Vec<u64>, _>>() else { continue };
                if Path::new("/usr/include/c++").join(&name).is_dir() {
                    out.push((n, v.path()));
                }
            }
        }
    }
    out.sort();
    out.into_iter().rev().map(|(_, p)| p).collect()
}

fn probe_cxx(cxx: &Compiler) -> Result<(), String> {
    let dir = crate::scratch_dir();
    let src = dir.join("probe.cc");
    let text = "#include <type_traits>\n#include <new>\n#include <utility>\n#include <cstdlib>\nint main() { return std::is_same<int, int>::value ? EXIT_SUCCESS : EXIT_FAILURE; }\n";
    let result = (|| {
        std::fs::write(&src, text).map_err(|e| format!("cannot write {}: {}", src.display(), e))?;
        let out = Command::new(&cxx.program).args(&cxx.args).arg("-fsyntax-only").arg(&src).output().map_err(|e| format!("cannot run it: {}", e))?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(err.lines().find(|l| l.contains("error")).unwrap_or("it failed").trim().to_string())
        }
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The flags every native source is compiled with: the program's C flags, less those that
/// are about Uni's generated C or about linking, and in an optimised build `NDEBUG`.
fn base_flags(opts: &BuildOptions) -> Vec<String> {
    let skip = opts.cc.as_ref().map(|c| c.args.len()).unwrap_or(0);
    let mut flags: Vec<String> = crate::c_flags(opts)
        .into_iter()
        .skip(skip)
        .filter(|f| !matches!(f.as_str(), "-std=gnu11" | "-fno-builtin-calloc" | "-fbracket-depth=4096" | "-static" | "-DUNI_STATIC" | "-s" | "-ffp-contract=off" | "-fno-strict-aliasing"))
        .collect();
    if opts.release && !opts.checked {
        flags.push("-DNDEBUG".into());
    }
    flags
}

/// One source to compile, with everything that decides its object.
struct Job {
    source: PathBuf,
    compiler: Compiler,
    flags: Vec<String>,
    key: String,
    origin: String,
}

/// The compile jobs of the native code, and what linking it needs: libraries, frameworks and
/// the C++ standard library.
fn plan(natives: &[Native], opts: &BuildOptions) -> Result<(Vec<Job>, Vec<String>), String> {
    let base = base_flags(opts);
    let c = c_compiler(opts);
    let mut cxx: Option<Compiler> = None;
    let mut jobs = vec![];
    let mut link: Vec<String> = vec![];
    let mut needs_cxx_runtime = false;
    for n in natives {
        let mut common: Vec<String> = base.clone();
        if opts.release {
            for (dir, name) in &n.prefixes {
                let dir = dir.canonicalize().unwrap_or(dir.clone());
                common.push(format!("-ffile-prefix-map={}={}", dir.display(), name));
            }
        }
        for i in &n.include {
            common.push(format!("-I{}", i.canonicalize().unwrap_or(i.clone()).display()));
        }
        common.extend(n.defines.iter().map(|d| format!("-D{}", d)));
        common.extend(n.flags.iter().cloned());
        for s in &n.sources {
            let lang = lang_of(s).expect("checked when read");
            let mut flags = common.clone();
            let compiler = match lang {
                Lang::C | Lang::ObjC => c.clone(),
                Lang::Cxx | Lang::ObjCxx => {
                    if cxx.is_none() {
                        cxx = Some(cxx_compiler(opts).map_err(|e| format!("{} lists C++ sources, but {}", n.origin, e))?);
                    }
                    flags.extend(n.cxx_flags.iter().cloned());
                    needs_cxx_runtime |= n.cxx_runtime;
                    cxx.clone().unwrap()
                }
            };
            if matches!(lang, Lang::ObjC | Lang::ObjCxx) && !matches!(crate::toolchain::target_os(opts), "macos" | "ios") {
                return Err(format!("{} lists the Objective-C source {}, which builds only for macOS and iOS", n.origin, s.display()));
            }
            let source = s.canonicalize().unwrap_or(s.clone());
            let text = std::fs::read(&source).map_err(|e| format!("{}: cannot read {}: {}", n.origin, source.display(), e))?;
            let key = cache::hash(&["uni-native-1", &compiler.identity(), &flags.join("\u{1}"), &source.display().to_string(), &String::from_utf8_lossy(&text)]);
            jobs.push(Job { source, compiler, flags, key, origin: n.origin.clone() });
        }
        for l in &n.libraries {
            if l.contains('/') {
                link.push(l.clone());
            } else {
                link.push(format!("-l{}", l));
            }
        }
        for f in &n.frameworks {
            link.push("-framework".into());
            link.push(f.clone());
        }
    }
    if needs_cxx_runtime {
        let cxx = cxx.as_ref().unwrap();
        if matches!(crate::toolchain::target_os(opts), "macos" | "ios") || cxx.program.ends_with("zig") {
            link.push("-lc++".into());
        } else {
            // The same GCC installation the C++ sources were compiled against.
            link.extend(cxx.args.iter().filter(|a| a.starts_with("--gcc-install-dir=")).cloned());
            link.push("-lstdc++".into());
        }
    }
    Ok((jobs, link))
}

/// The state of a cached object: its headers' identities, or `None` when there is none.
fn cached(key: &str) -> Option<String> {
    let dir = cache::native_dir();
    let (object, deps) = (dir.join(format!("{}.o", key)), dir.join(format!("{}.d", key)));
    if !object.is_file() {
        return None;
    }
    let listed = std::fs::read_to_string(&deps).ok()?;
    let mut now = String::new();
    for line in listed.lines() {
        let (path, was) = line.split_once('\t')?;
        let id = cache::identity(Path::new(path));
        if id != was {
            return None;
        }
        now.push_str(&id);
        now.push('\n');
    }
    Some(now)
}

/// What the native code of a build is made of, for the key of the executable in the build
/// cache: each source's key and the state of the headers its object included. An object
/// that is not built yet counts as such, so the key changes once it is. Library files named
/// in `libraries` count by their size and modification time, so a rebuilt one is linked again.
pub fn fingerprint(natives: &[Native], opts: &BuildOptions) -> Result<String, String> {
    let (jobs, link) = plan(natives, opts)?;
    let mut parts = vec!["uni-native-fingerprint-2".to_string(), link.join(" ")];
    for l in link.iter().filter(|l| l.contains('/') && !l.starts_with('-')) {
        parts.push(cache::identity(Path::new(l)));
    }
    for j in &jobs {
        parts.push(j.key.clone());
        parts.push(cached(&j.key).unwrap_or_else(|| "new".into()));
    }
    let refs: Vec<&str> = parts.iter().map(|s| s.as_str()).collect();
    Ok(cache::hash(&refs))
}

/// Native code compiled: the objects and the arguments to link them with. A scratch folder
/// holds the objects when the build cache is off; it goes with the value.
pub struct Built {
    pub objects: Vec<PathBuf>,
    pub link: Vec<String>,
    scratch: Option<PathBuf>,
}

impl Built {
    /// Everything that goes on the link command after the program's own objects.
    pub fn link_args(&self) -> Vec<String> {
        self.objects.iter().map(|o| o.display().to_string()).chain(self.link.iter().cloned()).collect()
    }

    /// A hash of the machine code itself, whenever it was made and wherever it's kept.
    pub fn contents(&self) -> String {
        static KNOWN: std::sync::Mutex<Vec<(PathBuf, String)>> = std::sync::Mutex::new(vec![]);
        let mut parts = self.link.clone();
        parts.extend(self.link.iter().filter(|l| l.contains('/') && !l.starts_with('-')).map(|l| cache::identity(Path::new(l))));
        let mut known = KNOWN.lock().unwrap();
        for o in &self.objects {
            // Its name in the cache is a hash of what it's made of, so it's read once.
            let hash = known.iter().find(|(p, _)| p == o).map(|(_, h)| h.clone()).unwrap_or_else(|| {
                let mut h = crate::sha256::Sha256::new();
                h.update(&std::fs::read(o).unwrap_or_default());
                let h = h.hex();
                known.push((o.clone(), h.clone()));
                h
            });
            parts.push(hash);
        }
        cache::hash(&parts.iter().map(|s| s.as_str()).collect::<Vec<_>>())
    }
}

impl Drop for Built {
    fn drop(&mut self) {
        if let Some(d) = &self.scratch {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

fn log(text: &str) {
    if std::env::var("UNI_BUILD_LOG").map(|v| !v.is_empty() && v != "0").unwrap_or(false) {
        eprintln!("build: {}", text);
    }
}

/// The files a make rule from `-MMD` lists after its target.
fn deps_of(rule: &str) -> Vec<PathBuf> {
    let joined = rule.replace("\\\n", " ").replace("\\\r\n", " ");
    let after = match joined.find(": ") {
        Some(i) => &joined[i + 2..],
        None => joined.split_once(':').map(|(_, r)| r).unwrap_or(""),
    };
    let mut out = vec![];
    let mut cur = String::new();
    let mut chars = after.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&' ') => {
                cur.push(' ');
                chars.next();
            }
            c if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(PathBuf::from(std::mem::take(&mut cur)));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(PathBuf::from(cur));
    }
    out
}

/// Compiles one source to `object`, and with a cache writes the list of headers it read to
/// `deps`. The source itself isn't listed: its text is part of the object's key, and the time of
/// one that is kept in the cache, as the C for a program's assets is, says when it was last used.
fn compile(j: &Job, object: &Path, deps: Option<&Path>) -> Result<(), String> {
    let mut cmd = Command::new(&j.compiler.program);
    cmd.args(&j.compiler.args).args(&j.flags);
    let rule = object.with_extension("rule");
    if deps.is_some() {
        cmd.arg("-MMD").arg("-MF").arg(&rule);
    }
    cmd.arg("-c").arg(&j.source).arg("-o").arg(object);
    let out = cmd.output().map_err(|e| format!("cannot run the compiler `{}`: {} (set UNI_CC to choose one)", j.compiler.program, e))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&rule);
        return Err(format!("{}: the source {} did not compile:\n{}", j.origin, j.source.display(), String::from_utf8_lossy(&out.stderr).trim_end()));
    }
    if let Some(deps) = deps {
        let text = std::fs::read_to_string(&rule).unwrap_or_default();
        let _ = std::fs::remove_file(&rule);
        let cwd = std::env::current_dir().unwrap_or_default();
        let mut listed = String::new();
        for d in deps_of(&text) {
            let d = if d.is_absolute() { d } else { cwd.join(d) };
            if d == j.source {
                continue;
            }
            listed.push_str(&format!("{}\t{}\n", d.display(), cache::identity(&d)));
        }
        let tmp = deps.with_extension(format!("d.tmp{}", std::process::id()));
        std::fs::write(&tmp, listed).and_then(|_| std::fs::rename(&tmp, deps)).map_err(|e| format!("cannot write {}: {}", deps.display(), e))?;
    }
    Ok(())
}

/// Compiles the native code of a build, reusing the objects in the build cache.
pub fn build(natives: &[Native], opts: &BuildOptions) -> Result<Built, String> {
    let (jobs, link) = plan(natives, opts)?;
    let use_cache = cache::enabled();
    let scratch = if use_cache { None } else { Some(crate::scratch_dir()) };
    let dir = scratch.clone().unwrap_or_else(cache::native_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
    let mut objects: Vec<PathBuf> = vec![];
    let mut todo: Vec<usize> = vec![];
    for (i, j) in jobs.iter().enumerate() {
        objects.push(dir.join(format!("{}.o", j.key)));
        let name = j.source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if use_cache && cached(&j.key).is_some() {
            log(&format!("reused native {}", name));
            if let Ok(f) = std::fs::File::options().write(true).open(&objects[i]) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
        } else {
            todo.push(i);
        }
    }
    // The largest first, so that no large one is left to compile alone at the end.
    todo.sort_by_key(|&i| std::cmp::Reverse(std::fs::metadata(&jobs[i].source).map(|m| m.len()).unwrap_or(0)));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failure: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(todo.len()).max(1);
    let started = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(&i) = todo.get(k) else { break };
                if failure.lock().unwrap().is_some() {
                    break;
                }
                let j = &jobs[i];
                let one = Instant::now();
                let staged = dir.join(format!("{}.o.tmp{}-{}", j.key, std::process::id(), k));
                let deps = if use_cache { Some(dir.join(format!("{}.d", j.key))) } else { None };
                let result = compile(j, &staged, deps.as_deref()).and_then(|_| std::fs::rename(&staged, &objects[i]).map_err(|e| format!("cannot write {}: {}", objects[i].display(), e)));
                match result {
                    Ok(()) => log(&format!("compiled native {} in {}", j.source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), ui::duration(one.elapsed()))),
                    Err(e) => {
                        let _ = std::fs::remove_file(&staged);
                        *failure.lock().unwrap() = Some(e);
                        break;
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        if let Some(d) = &scratch {
            let _ = std::fs::remove_dir_all(d);
        }
        return Err(e);
    }
    if !todo.is_empty() {
        log(&format!("compiled {} of {} native sources in {}", todo.len(), jobs.len(), ui::duration(started.elapsed())));
        if use_cache {
            cache::prune_native();
        }
    }
    Ok(Built { objects, link, scratch })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(matches("*.c", "a.c"));
        assert!(!matches("*.c", "a.cc"));
        assert!(matches("ft*.c", "ftbase.c"));
        assert!(matches("a*b*c", "a__b__c"));
        assert!(!matches("a*b*c", "ac"));
        assert!(matches("*", "x"));
    }

    #[test]
    fn make_rules() {
        let rule = "/tmp/x.o: /src/a.c /src/a.h \\\n  /src/dir\\ with\\ space/b.h\n";
        assert_eq!(deps_of(rule), [PathBuf::from("/src/a.c"), PathBuf::from("/src/a.h"), PathBuf::from("/src/dir with space/b.h")]);
    }

    #[test]
    fn cxx_drivers() {
        let d = |p: &str, args: &[&str]| derive_cxx(&Compiler { program: p.into(), args: args.iter().map(|s| s.to_string()).collect() }).map(|c| format!("{} {}", c.program, c.args.join(" ")).trim().to_string());
        assert_eq!(d("clang", &[]).unwrap(), "clang++");
        assert_eq!(d("clang-18", &[]).unwrap(), "clang++-18");
        assert_eq!(d("/usr/bin/gcc-13", &[]).unwrap(), "/usr/bin/g++-13");
        assert_eq!(d("aarch64-linux-gnu-gcc", &[]).unwrap(), "aarch64-linux-gnu-g++");
        assert_eq!(d("cc", &[]).unwrap(), "c++");
        assert_eq!(d("zig", &["cc", "-target", "aarch64-linux-musl"]).unwrap(), "zig c++ -target aarch64-linux-musl");
        assert!(d("musl-gcc", &[]).unwrap_err().contains("zig"));
    }

    #[test]
    fn dependency_flags() {
        let root = Path::new("/pkg/zstd");
        for ok in [
            "-DLEVEL=3", "-UNDEBUG", "-DMSG=\"a b\"", "-Wall", "-Wno-unused-parameter", "-Werror=format", "-std=c++17", "-std=gnu11", "-O2", "-Ofast",
            "-fno-exceptions", "-fno-rtti", "-fPIC", "-fvisibility=hidden", "-fno-builtin-memcpy", "-mavx2", "-mno-red-zone", "-march=armv8.2-a+crypto",
            "-msse4.1", "-pthread",
        ] {
            assert!(safe_flag(ok, root).is_ok(), "{}", ok);
        }
        assert_eq!(safe_flag("-Ic/include", root).unwrap(), Some("-I/pkg/zstd/c/include".to_string()));
        for bad in [
            "-wrapper", "/bin/sh,-c,id", "-fplugin=/tmp/p.so", "-fplugin", "-fpass-plugin=/tmp/p.so", "-Xclang", "-load", "-B/tmp", "-B", "-specs=/tmp/s",
            "@/tmp/args", "-o", "/tmp/x", "-MF", "-MD", "-Wl,-rpath,/tmp", "-Wa,-o,/tmp/x", "-Wp,-MD,/tmp/x", "-mllvm", "-I/usr/include", "-I../other",
            "-Ic/../../x", "-I", "-D", "-include", "/etc/passwd", "-isystem/tmp", "-fprofile-generate=/tmp", "-save-temps", "-fdump-tree-all", "--sysroot=/",
            "-fsanitize-blacklist=/x", "-march=$(id)", "-x", "c", "-",
        ] {
            assert!(safe_flag(bad, root).is_err(), "{}", bad);
        }
        let mut n = Native { origin: "dep/uni.toml".into(), flags: vec!["-Ic".into(), "-O2".into()], libraries: vec!["z".into(), "/pkg/zstd/lib/libq.a".into()], ..Native::default() };
        confine(&mut n, root, "zstd").unwrap();
        assert_eq!(n.flags, ["-I/pkg/zstd/c", "-O2"]);
        let refused = |n: Native| {
            let mut n = n;
            confine(&mut n, root, "zstd").unwrap_err()
        };
        let err = refused(Native { origin: "dep/uni.toml".into(), cxx_flags: vec!["-wrapper".into()], ..Native::default() });
        assert!(err.contains("dep/uni.toml") && err.contains("`zstd`") && err.contains("`-wrapper`"), "{}", err);
        assert!(refused(Native { libraries: vec!["/usr/lib/libevil.so".into()], ..Native::default() }).contains("inside the package"));
        assert!(refused(Native { libraries: vec!["/pkg/zstd/../x/libq.a".into()], ..Native::default() }).contains("inside the package"));
        assert!(refused(Native { libraries: vec!["-Wl,-plugin".into()], ..Native::default() }).contains("is a name"));
        assert!(refused(Native { include: vec![PathBuf::from("/usr/include")], ..Native::default() }).contains("inside the package"));
        assert!(refused(Native { frameworks: vec!["-F/tmp".into()], ..Native::default() }).contains("is a name"));
    }

    #[test]
    fn tables() {
        let dir = std::env::temp_dir().join(format!("uni-native-unit-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("c")).unwrap();
        for f in ["c/a.c", "c/b.c", "c/x.cc"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let text = "[native]\nsources = [\"c/*.c\", \"c/x.cc\"]\ninclude = [\"c\"]\ndefines = [\"N=1\"]\nlibraries = [\"z\", \"lib/libq.a\"]\n[native.target.macos]\nframeworks = [\"Metal\"]\n[native.target.linux]\nlibraries = [\"dl\"]\n";
        let n = parse(text, &dir, "linux", "uni.toml", &[]).unwrap().unwrap();
        let names: Vec<String> = n.sources.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["a.c", "b.c", "x.cc"]);
        assert_eq!(n.libraries, ["z".to_string(), dir.join("lib/libq.a").display().to_string(), "dl".to_string()]);
        assert!(n.frameworks.is_empty());
        let mac = parse(text, &dir, "macos", "uni.toml", &[]).unwrap().unwrap();
        assert_eq!(mac.frameworks, ["Metal"]);
        assert!(parse("[native]\nsource = []\n", &dir, "linux", "uni.toml", &[]).unwrap_err().contains("unknown setting `source`"));
        assert!(parse("[native]\nframeworks = [\"Metal\"]\n", &dir, "linux", "uni.toml", &[]).unwrap_err().contains("[native.target.macos]"));
        assert!(parse("[native.target.windows]\nsources = []\n", &dir, "linux", "uni.toml", &[]).unwrap_err().contains("not a system"));
        assert!(parse("[native]\nsources = [\"c/missing.c\"]\n", &dir, "linux", "uni.toml", &[]).unwrap_err().contains("does not exist"));
        assert!(parse("[native]\nsources = [\"c/*.rs\"]\n", &dir, "linux", "uni.toml", &[]).unwrap_err().contains("matches no file"));
        assert!(parse("[package]\nname = \"x\"\n", &dir, "linux", "uni.toml", &[]).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
