//! Finds and parses every file of a program (SPEC.md section 12).
//!
//! `import a.b` names the file `a/b.uni` under the project root: the nearest folder above the
//! entry file that holds a `uni.toml`, or else the entry file's own folder. Every file is
//! added to one `Source`, so spans from any file are plain offsets.

use std::path::{Path, PathBuf};

use crate::ast;
use crate::diag::Diagnostic;
use crate::source::Source;

/// Modules of the standard library, which no file can replace.
pub const STD_MODULES: &[&str] = &["math", "os", "time", "io", "fs", "process"];

pub struct Module {
    /// The dotted path other files import it by; empty for the entry file.
    pub name: String,
    pub ast: ast::Program,
}

/// The folder imports start in: the nearest one above the entry file with a `uni.toml`, else
/// `fallback` (the folder named on the command line, for `uni check folder`), else the entry
/// file's own folder.
pub fn project_root(entry: &Path, fallback: Option<&Path>) -> PathBuf {
    let dir = entry.parent().map(|d| d.to_path_buf()).unwrap_or_default();
    let dir = if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir };
    let mut cur = dir.canonicalize().unwrap_or(dir.clone());
    loop {
        if cur.join("uni.toml").is_file() {
            return cur;
        }
        if !cur.pop() {
            return fallback.map(|f| f.to_path_buf()).unwrap_or(dir);
        }
    }
}

/// Shows a path relative to the current directory when it is inside it.
fn display_path(p: &Path) -> String {
    if let Ok(cwd) = std::env::current_dir() {
        if let Ok(rel) = p.strip_prefix(&cwd) {
            return rel.display().to_string();
        }
    }
    let s = p.display().to_string();
    s.strip_prefix("./").map(|r| r.to_string()).unwrap_or(s)
}

/// Every module the entry file needs, the entry first. Errors are missing files and syntax
/// errors; the modules that could be read are returned either way.
pub fn load(entry: &str, text: String, fallback_root: Option<&Path>) -> (Source, Vec<Module>, Vec<Diagnostic>) {
    let mut src = Source::new(entry.to_string(), text);
    let mut diags = vec![];
    let mut mods: Vec<Module> = vec![];
    match crate::parser::parse_program(&src.text) {
        Ok(p) => mods.push(Module { name: String::new(), ast: p }),
        Err(d) => return (src, vec![], vec![d]),
    }
    let root = project_root(Path::new(entry), fallback_root);
    let mut i = 0;
    while i < mods.len() {
        let mut wanted = vec![];
        for item in &mods[i].ast.items {
            if let ast::Item::Import(imp) = item {
                if imp.c_header.is_some() || imp.path.is_empty() {
                    continue;
                }
                let name: Vec<&str> = imp.path.iter().map(|p| p.name.as_str()).collect();
                if name.len() == 1 && STD_MODULES.contains(&name[0]) {
                    continue;
                }
                wanted.push((name.join("."), imp.span));
            }
        }
        for (name, span) in wanted {
            if mods.iter().any(|m| m.name == name) {
                continue;
            }
            let rel: PathBuf = name.split('.').collect();
            let file = root.join(&rel).with_extension("uni");
            let text = match std::fs::read_to_string(&file) {
                Ok(t) => t,
                Err(_) => {
                    let dir = root.join(&rel);
                    let label = if dir.is_dir() {
                        format!("`{}` is a folder; import a file inside it, as in `import {}.name`", display_path(&dir), name)
                    } else if !root.join("uni.toml").is_file() {
                        format!(
                            "expected the file {}; imports start in the entry file's folder, or in the folder above it that holds a `uni.toml`",
                            display_path(&file)
                        )
                    } else {
                        format!("expected the file {}", display_path(&file))
                    };
                    diags.push(Diagnostic::new("E0501", format!("cannot find module `{}`", name), span, label));
                    // Remember it, so it is reported once.
                    mods.push(Module { name, ast: ast::Program { items: vec![], public: vec![] } });
                    continue;
                }
            };
            let (lo, hi) = src.add_file(display_path(&file), &text);
            match crate::parser::parse_range(&src.text, lo, hi) {
                Ok(p) => mods.push(Module { name, ast: p }),
                Err(d) => {
                    diags.push(d);
                    mods.push(Module { name, ast: ast::Program { items: vec![], public: vec![] } });
                }
            }
        }
        i += 1;
    }
    (src, mods, diags)
}
