//! Editions, version requirements, `@deprecated` and `@experimental` (docs/stability.md).
//!
//! Each folder in `compiler/tests/stability/` is a package with a `main.uni` and an
//! `expected` file: what `uni check` writes to standard error for it, with the repository's
//! path left out and the compiler's version written `VERSION`. It must exit with status 1 when
//! `expected` holds an error or a message from `uni` itself, and 0 otherwise. A folder with a
//! `main.fixed` is also given to `uni fix`, after which its `main.uni` must read as
//! `main.fixed`, compile, and have no safe fix left.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn uni_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(args)
        .current_dir(dir)
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .env("UNI_HOME", root().join("compiler/target/uni-test-home"))
        .output()
        .expect("run uni")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        if p.is_file() {
            std::fs::copy(&p, to.join(p.file_name().unwrap())).unwrap();
        }
    }
}

#[test]
fn stability_packages() {
    let dir = root().join("compiler/tests/stability");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    names.sort();
    let shown_root = format!("{}/", root().canonicalize().unwrap().display());
    let scratch = root().join("compiler/target/tmp").join(format!("uni-stability-{}", std::process::id()));
    let mut failures = vec![];
    for name in &names {
        let main = format!("compiler/tests/stability/{}/main.uni", name);
        let out = uni_in(&root(), &["check", &main]);
        let mut got = String::from_utf8_lossy(&out.stderr).replace(&shown_root, "");
        let mut want = std::fs::read_to_string(dir.join(name).join("expected")).unwrap_or_default();
        // A package about the standard library keeps only the headline and the fix of each
        // message in `headlines`: the places in the standard library move as it changes.
        if let Ok(h) = std::fs::read_to_string(dir.join(name).join("headlines")) {
            got = got.lines().filter(|l| l.starts_with("warning[") || l.starts_with("error[") || l.starts_with("fix: ") || l.starts_with("uni: ")).map(|l| format!("{}\n", l)).collect();
            want = h;
        }
        // Two messages name this compiler's version, which each release changes.
        let want = want.replace("uni VERSION", &format!("uni {}", env!("CARGO_PKG_VERSION")));
        let fails = want.starts_with("uni: ") || want.contains("\nuni: ") || want.contains("error[");
        if got != want || out.status.code() != Some(if fails { 1 } else { 0 }) {
            failures.push(format!("{}: exit status {:?}\n--- got\n{}--- want\n{}", name, out.status.code(), got, want));
        }
        let fixed = dir.join(name).join("main.fixed");
        if fixed.is_file() {
            let copy = scratch.join(name);
            copy_dir(&dir.join(name), &copy);
            let fix = uni_in(&copy, &["fix", "main.uni"]);
            let text = std::fs::read_to_string(copy.join("main.uni")).unwrap();
            if text != std::fs::read_to_string(&fixed).unwrap() {
                failures.push(format!("{}: after `uni fix`:\n{}{}", name, text, String::from_utf8_lossy(&fix.stderr)));
            }
            let after = uni_in(&copy, &["check", "main.uni"]);
            let stderr = String::from_utf8_lossy(&after.stderr);
            if !after.status.success() || stderr.contains("\nfix: ") {
                failures.push(format!("{}: after `uni fix`, `uni check` gave:\n{}", name, stderr));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// `uni new` names the edition and the oldest compiler that builds the package, and both
/// are understood.
#[test]
fn new_package_names_its_edition() {
    let base = root().join("compiler/target/tmp").join(format!("uni-new-edition-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let out = uni_in(&base, &["new", "tool"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let toml = std::fs::read_to_string(base.join("tool/uni.toml")).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let minor: Vec<&str> = version.split('.').take(2).collect();
    assert!(toml.contains("edition = \"2026\"\n"), "{}", toml);
    assert!(toml.contains(&format!("uni = \">={}\"\n", minor.join("."))), "{}", toml);
    let run = uni_in(&base.join("tool"), &["run", "."]);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hello from tool\n", "{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(&base);
}

/// `uni doc` says under a signature that the item is deprecated or experimental, and at the
/// top of the page of an experimental standard library module.
#[test]
fn doc_pages_say_what_may_change() {
    let out = root().join("compiler/target/tmp").join(format!("uni-doc-stability-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let o = uni_in(&root(), &["doc", "-o", out.to_str().unwrap(), "compiler/tests/stability/deprecated"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let page = std::fs::read_to_string(out.join("geometry.html")).unwrap();
    assert!(page.contains("<p class=\"note\"><strong>Deprecated:</strong> sizes are <code>f64</code> now</p>"), "{}", page);
    assert!(page.contains("<strong>Deprecated:</strong> use <code>sides</code>"), "{}", page);
    let _ = std::fs::remove_dir_all(&out);
    let o = uni_in(&root(), &["doc", "--std", "-o", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let page = std::fs::read_to_string(out.join("mongodb.html")).unwrap();
    assert!(page.contains("<strong>Experimental:</strong> this module may change"), "{}", &page[..page.len().min(2000)]);
    assert!(!std::fs::read_to_string(out.join("json.html")).unwrap().contains("Experimental:"));
    let _ = std::fs::remove_dir_all(&out);
}
