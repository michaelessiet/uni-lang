//! `@target(...)`: declarations and imports for some systems only (SPEC.md section 12,
//! "Code for some systems"; docs/proposals/platforms.md, section 4).
//!
//! ```uni
//! @target(macos, ios) import apple
//!
//! @target(apple)
//! fn notify(text: String) { apple.notify(text) }
//!
//! @target(else)
//! fn notify(text: String) { print(text) }
//! ```
//!
//! Each file is filtered right after it is parsed, before its imports are followed: a
//! declaration whose systems do not include the build's is dropped, and so is an import, whose
//! module is then never loaded. `@target(else)` keeps a declaration when no other of the same
//! name is kept. What was dropped is remembered, so that a use of it can be explained.
//!
//! A whole file can be for some systems too, by its name: `import notify` takes
//! `notify.macos.uni` on macOS, else `notify.apple.uni`, else `notify.uni` (`pick`).

use crate::ast::{self, Item};
use crate::diag::Diagnostic;
use crate::source::Span;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The systems Uni builds for, or will (docs/proposals/platforms.md).
pub const SYSTEMS: [&str; 5] = ["windows", "linux", "macos", "ios", "android"];

/// The names `@target` takes besides the systems, and the systems each stands for.
const GROUPS: [(&str, &[&str]); 4] = [
    ("apple", &["macos", "ios"]),
    ("unix", &["linux", "macos", "ios", "android"]),
    ("desktop", &["windows", "linux", "macos"]),
    ("mobile", &["ios", "android"]),
];

thread_local! {
    static CURRENT: RefCell<&'static str> = RefCell::new(crate::toolchain::host_os());
    /// The declarations dropped while loading the program: name, where it is, its systems.
    static DROPPED: RefCell<HashMap<String, (Span, String)>> = RefCell::new(HashMap::new());
}

/// The system the program is checked and built for: the machine's own unless a command said
/// otherwise (`--target`).
pub fn current() -> &'static str {
    CURRENT.with(|c| *c.borrow())
}

pub fn set(system: &'static str) {
    CURRENT.with(|c| *c.borrow_mut() = system);
}

/// A system's name, or the system a target triple is for: `windows`, `x86_64-windows-gnu`,
/// `aarch64-apple-ios-sim`. Unlike `toolchain::parse_target` it takes the systems Uni cannot
/// build for yet, since a program can still be checked for them.
pub fn system_of(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    if let Some(s) = SYSTEMS.iter().find(|s| **s == lower) {
        return Some(s);
    }
    let parts: Vec<&str> = lower.split('-').collect();
    let has = |w: &str| parts.iter().skip(1).any(|p| p.starts_with(w));
    if parts.len() < 2 {
        None
    } else if has("windows") || has("mingw") || has("w64") || has("msvc") || has("win32") {
        Some("windows")
    } else if has("android") {
        Some("android")
    } else if has("ios") {
        Some("ios")
    } else if has("darwin") || has("macos") || has("apple") {
        Some("macos")
    } else if has("linux") {
        Some("linux")
    } else {
        None
    }
}

/// The systems an `@target` argument names, `else` as an empty list.
fn systems(attr: &ast::Attr) -> Result<(Vec<&'static str>, bool), String> {
    let text = attr.arg.as_deref().unwrap_or("").trim();
    if text.is_empty() {
        return Err("`@target` names the systems a declaration is for, as in `@target(macos, ios)` or `@target(else)`".into());
    }
    let mut out = vec![];
    let mut is_else = false;
    for name in text.split(',').map(|s| s.trim()) {
        if name == "else" {
            is_else = true;
        } else if let Some(s) = SYSTEMS.iter().find(|s| **s == name) {
            out.push(*s);
        } else if let Some((_, group)) = GROUPS.iter().find(|(g, _)| *g == name) {
            out.extend(group.iter().copied());
        } else {
            return Err(format!("`{}` is not a system; `@target` takes {}, the groups {}, and `else`", name, SYSTEMS.join(", "), GROUPS.iter().map(|(g, _)| *g).collect::<Vec<_>>().join(", ")));
        }
    }
    if is_else && !out.is_empty() {
        return Err("`@target(else)` stands alone: it is for every system the other declarations of the name are not".into());
    }
    out.sort();
    out.dedup();
    Ok((out, is_else))
}

/// The name a declaration binds, which `@target(else)` is matched by.
fn name_of(item: &Item) -> Option<(String, Span)> {
    match item {
        Item::Fn(f) => Some((f.name.name.clone(), f.name.span)),
        Item::Struct(s) => Some((s.name.name.clone(), s.name.span)),
        Item::Enum(e) => Some((e.name.name.clone(), e.name.span)),
        Item::Const(c) => Some((c.name.name.clone(), c.name.span)),
        Item::Interface(i) => Some((i.name.name.clone(), i.name.span)),
        Item::Alias(a) => Some((a.name.name.clone(), a.name.span)),
        Item::Import(i) => {
            let id = i.alias.as_ref().or(i.path.last())?;
            Some((id.name.clone(), id.span))
        }
        Item::Test(_) => None,
    }
}

/// Forgets what an earlier load dropped.
pub fn start() {
    DROPPED.with(|d| d.borrow_mut().clear());
}

/// Where a name that is not there was dropped for being for other systems, and for which.
pub fn dropped(name: &str) -> Option<(Span, String)> {
    DROPPED.with(|d| d.borrow().get(name).cloned())
}

/// The systems a declaration is for, when they are not this build's: `macos, ios`. `None` for
/// one without `@target`, one for this system, and one whose `@target` is an error, which the
/// build reports. For tests, which have no name for `@target(else)` to be matched by.
pub fn only_for(attrs: &[ast::Attr]) -> Option<String> {
    let (systems, is_else) = systems(attrs.iter().find(|a| a.name == "target")?).ok()?;
    (!is_else && !systems.contains(&current())).then(|| systems.join(", "))
}

/// Keeps the declarations of a file that are for this build's system, taking their `@target`
/// away; the rest go.
pub fn filter(program: &mut ast::Program, diags: &mut Vec<Diagnostic>) {
    let here = current();
    // What each declaration is for: None without `@target`, else its systems or `else`.
    let mut wants: Vec<Option<(Vec<&'static str>, bool)>> = vec![];
    for item in &program.items {
        let targets: Vec<&ast::Attr> = item.attrs().iter().filter(|a| a.name == "target").collect();
        if targets.len() > 1 {
            diags.push(Diagnostic::new("E0006", "a declaration has one `@target`", targets[1].span, "name every system in the first, as in `@target(macos, linux)`"));
        }
        wants.push(match targets.first() {
            None => None,
            Some(a) => match systems(a) {
                Ok(s) => Some(s),
                Err(e) => {
                    diags.push(Diagnostic::new("E0006", e, a.span, "here"));
                    None
                }
            },
        });
    }
    if !wants.iter().any(|w| w.is_some()) {
        return;
    }
    // Names that a declaration for this system binds: their `else` ones go.
    let mut bound: Vec<String> = vec![];
    for (item, want) in program.items.iter().zip(&wants) {
        if let Some((s, false)) = want {
            if s.contains(&here) {
                bound.extend(name_of(item).map(|n| n.0));
            }
        }
    }
    let mut keep = vec![];
    for (item, want) in program.items.iter().zip(&wants) {
        keep.push(match want {
            None => true,
            Some((s, false)) => s.contains(&here),
            Some((_, true)) => name_of(item).is_none_or(|(n, _)| !bound.contains(&n)),
        });
    }
    let items = std::mem::take(&mut program.items);
    let public = std::mem::take(&mut program.public);
    let mut publics = public.into_iter();
    for ((mut item, keep), want) in items.into_iter().zip(keep).zip(wants) {
        let is_pub = publics.next().unwrap_or(false);
        if keep {
            strip(&mut item);
            program.items.push(item);
            program.public.push(is_pub);
        } else if let Some((name, span)) = name_of(&item) {
            let for_what = match want {
                Some((s, false)) => s.join(", "),
                _ => "the systems the others are not".to_string(),
            };
            DROPPED.with(|d| {
                d.borrow_mut().entry(name).or_insert((span, for_what));
            });
        }
    }
}

/// Takes `@target` off a declaration that stays: nothing after this step needs it.
fn strip(item: &mut Item) {
    let attrs = match item {
        Item::Fn(f) => &mut f.attrs,
        Item::Struct(s) => &mut s.attrs,
        Item::Enum(e) => &mut e.attrs,
        Item::Const(c) => &mut c.attrs,
        Item::Interface(i) => &mut i.attrs,
        Item::Alias(a) => &mut a.attrs,
        Item::Test(t) => &mut t.attrs,
        Item::Import(i) => &mut i.attrs,
    };
    attrs.retain(|a| a.name != "target");
}

/// The systems a file is for by its name: `notify.macos.uni` and `host.apple.uni` are; a file
/// whose name has no system or group before `.uni` is for every system, `None`.
pub fn systems_of_file(path: &Path) -> Option<(&'static str, Vec<&'static str>)> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".uni")?;
    let (base, word) = stem.rsplit_once('.')?;
    if base.is_empty() {
        return None;
    }
    if let Some(s) = SYSTEMS.iter().find(|s| **s == word) {
        return Some((s, vec![*s]));
    }
    GROUPS.iter().find(|(g, _)| *g == word).map(|(g, systems)| (*g, systems.to_vec()))
}

/// Whether a file is for the system checked and built for, by its name.
pub fn file_is_for_current(path: &Path) -> bool {
    systems_of_file(path).map_or(true, |(_, systems)| systems.contains(&current()))
}

/// The system to check a file named on its own for: the current one, unless the file's name
/// says it is for others, then the first of those.
pub fn system_for_file(path: &Path) -> &'static str {
    match systems_of_file(path) {
        Some((_, systems)) if !systems.contains(&current()) => systems[0],
        _ => current(),
    }
}

/// The file of a module for this build's system.
#[derive(Debug, PartialEq)]
pub enum Pick {
    /// The file to load: one for this system, a group it is in, or the plain file. When none
    /// of these is there, the plain file, which is then reported missing as before.
    File(PathBuf),
    /// No file for this system, and no plain file; the files there are, for other systems.
    NoneFor(Vec<PathBuf>),
    /// Two files for groups this system is in, and none for the system alone.
    Both(PathBuf, PathBuf),
}

/// Picks the file of a module for this build's system: `plain` is `notify.uni`, and the
/// files tried before it are `notify.SYSTEM.uni`, then `notify.GROUP.uni` for the groups the
/// system is in. `exists` says whether a file is there (or open in an editor).
pub fn pick(plain: &Path, exists: impl Fn(&Path) -> bool) -> Pick {
    let Some(stem) = plain.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".uni")) else {
        return Pick::File(plain.to_path_buf());
    };
    let variant = |word: &str| plain.with_file_name(format!("{}.{}.uni", stem, word));
    let system = current();
    let own = variant(system);
    if exists(&own) {
        return Pick::File(own);
    }
    let groups: Vec<PathBuf> = GROUPS.iter().filter(|(_, s)| s.contains(&system)).map(|(g, _)| variant(g)).filter(|f| exists(f)).collect();
    match groups.len() {
        0 => {}
        1 => return Pick::File(groups[0].clone()),
        _ => return Pick::Both(groups[0].clone(), groups[1].clone()),
    }
    if exists(plain) {
        return Pick::File(plain.to_path_buf());
    }
    let others: Vec<PathBuf> = SYSTEMS.iter().copied().chain(GROUPS.iter().map(|(g, _)| *g)).map(variant).filter(|f| exists(f)).collect();
    if others.is_empty() {
        Pick::File(plain.to_path_buf())
    } else {
        Pick::NoneFor(others)
    }
}

/// The note for a use of a name that was dropped for this build.
pub fn explain(d: Diagnostic, name: &str) -> Diagnostic {
    match dropped(name) {
        Some((span, _)) => d.related(span, "declared here; add one for the other systems, or one with `@target(else)`"),
        None => d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str, system: &'static str) -> (Vec<String>, Vec<String>) {
        set(system);
        start();
        let (mut p, errors) = crate::parser::parse_recovering(text, 0, text.len());
        assert!(errors.is_empty(), "{:?}", errors.iter().map(|e| e.message.clone()).collect::<Vec<_>>());
        let mut diags = vec![];
        filter(&mut p, &mut diags);
        let kept = p.items.iter().filter_map(|i| name_of(i).map(|n| n.0)).collect();
        (kept, diags.iter().map(|d| d.message.clone()).collect())
    }

    const SRC: &str = "@target(macos, ios) import apple\n@target(apple)\nfn notify(): i64 { return 1 }\n@target(android)\nfn notify(): i64 { return 2 }\n@target(else)\nfn notify(): i64 { return 3 }\n@target(desktop)\npub fn big() {}\nfn always() {}\n";

    #[test]
    fn keeps_what_is_for_this_system() {
        assert_eq!(names(SRC, "macos").0, ["apple", "notify", "big", "always"]);
        assert_eq!(names(SRC, "android").0, ["notify", "always"]);
        assert_eq!(names(SRC, "linux").0, ["notify", "big", "always"]);
        let (kept, _) = names(SRC, "ios");
        assert_eq!(kept, ["apple", "notify", "always"]);
        assert_eq!(dropped("big").map(|d| d.1), Some("linux, macos, windows".to_string()));
        set(crate::toolchain::host_os());
    }

    #[test]
    fn bad_targets_are_errors() {
        let (_, errors) = names("@target(beos)\nfn a() {}\n@target(else, linux)\nfn b() {}\n@target()\nfn c() {}\n", "linux");
        assert!(errors[0].contains("`beos` is not a system"), "{:?}", errors);
        assert!(errors[1].contains("stands alone"), "{:?}", errors);
        assert!(errors[2].contains("names the systems"), "{:?}", errors);
        set(crate::toolchain::host_os());
    }

    #[test]
    fn files_for_some_systems() {
        let have = |names: &'static [&'static str]| move |p: &Path| names.iter().any(|n| p == Path::new(n));
        let plain = Path::new("app/notify.uni");
        let all = have(&["app/notify.uni", "app/notify.macos.uni", "app/notify.apple.uni", "app/notify.windows.uni"]);
        set("macos");
        assert_eq!(pick(plain, &all), Pick::File("app/notify.macos.uni".into()));
        set("ios");
        assert_eq!(pick(plain, &all), Pick::File("app/notify.apple.uni".into()));
        set("linux");
        assert_eq!(pick(plain, &all), Pick::File("app/notify.uni".into()));
        let no_plain = have(&["app/notify.windows.uni", "app/notify.mobile.uni"]);
        assert_eq!(pick(plain, &no_plain), Pick::NoneFor(vec!["app/notify.windows.uni".into(), "app/notify.mobile.uni".into()]));
        assert_eq!(pick(plain, have(&[])), Pick::File(plain.into()));
        let two = have(&["app/notify.unix.uni", "app/notify.desktop.uni"]);
        assert_eq!(pick(plain, &two), Pick::Both("app/notify.unix.uni".into(), "app/notify.desktop.uni".into()));
        set("windows");
        assert_eq!(pick(plain, &two), Pick::File("app/notify.desktop.uni".into()));
        assert_eq!(systems_of_file(Path::new("a/host.apple.uni")), Some(("apple", vec!["macos", "ios"])));
        assert_eq!(systems_of_file(Path::new("a/host.uni")), None);
        assert_eq!(systems_of_file(Path::new("a/.macos.uni")), None);
        assert_eq!(system_for_file(Path::new("x.android.uni")), "android");
        assert_eq!(system_for_file(Path::new("x.desktop.uni")), "windows");
        assert!(!file_is_for_current(Path::new("x.mobile.uni")));
        set(crate::toolchain::host_os());
    }

    #[test]
    fn systems_of_triples() {
        assert_eq!(system_of("x86_64-windows-gnu"), Some("windows"));
        assert_eq!(system_of("aarch64-apple-ios-sim"), Some("ios"));
        assert_eq!(system_of("aarch64-apple-darwin"), Some("macos"));
        assert_eq!(system_of("aarch64-linux-android"), Some("android"));
        assert_eq!(system_of("riscv64-linux-gnu"), Some("linux"));
        assert_eq!(system_of("android"), Some("android"));
        assert_eq!(system_of("beos"), None);
    }
}
