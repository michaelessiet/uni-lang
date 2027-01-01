//! Objective-C classes (SPEC.md section 14): the programs in `compiler/tests/objc/` run on
//! macOS and print their `.out`. Elsewhere they still build, and the first message traps.
//!
//! On macOS many of them open AppKit windows at once, which takes over the screen of the Mac
//! the tests run on; they run there only with `UNI_OBJC_TESTS=1`, as the CI's macOS job sets.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn uni(args: &[&str], env: &[(String, String)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .current_dir(root())
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

fn programs() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root().join("compiler/tests/objc"))
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".uni").map(String::from))
        .collect();
    names.sort();
    names
}

#[test]
fn objc_programs() {
    if cfg!(target_os = "macos") && std::env::var("UNI_OBJC_TESTS").as_deref() != Ok("1") {
        skipped!("these open AppKit windows; set UNI_OBJC_TESTS=1 to run them");
        return;
    }
    let mut failures = vec![];
    for name in programs() {
        let src = format!("compiler/tests/objc/{}.uni", name);
        // `// env: NAME=VALUE` lines at the top: what the program runs with.
        let text_of = std::fs::read_to_string(root().join(&src)).unwrap();
        let env: Vec<(String, String)> = text_of
            .lines()
            .map_while(|l| l.strip_prefix("// env: "))
            .filter_map(|kv| kv.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
            .collect();
        let out = uni(&["run", &src], &env);
        if cfg!(target_os = "macos") {
            let want = std::fs::read_to_string(root().join(format!("compiler/tests/objc/{}.out", name))).unwrap();
            if text(&out.stdout) != want || !out.status.success() {
                failures.push(format!("{}:\n--- got\n{}{}--- want\n{}", name, text(&out.stdout), text(&out.stderr), want));
            }
        } else if !text(&out.stderr).contains("the Objective-C runtime is only on Apple's systems") {
            // §14/objc-other-systems
            failures.push(format!("{}: no trap:\n{}{}", name, text(&out.stdout), text(&out.stderr)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    if !cfg!(target_os = "macos") {
        skipped!("what the {} programs that use AppKit do, which only a Mac can run: they build, and stop at the first message", programs().len());
    }
}

/// A class the standard library asks about with `has_class` may be missing on the Mac, so a
/// program must not name its symbol: a missing one fails the link, and the start of an app built
/// on a newer macOS. It is looked up while the program runs, which is what a declaration with no
/// `@framework` does.
#[test]
fn classes_that_may_be_missing_are_looked_up() {
    fn sources(dir: &Path, into: &mut String) {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                sources(&path, into);
            } else if path.extension().is_some_and(|x| x == "uni") {
                into.push_str(&std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    let mut std_sources = String::new();
    sources(&root().join("compiler/std"), &mut std_sources);
    let maybe: Vec<&str> =
        std_sources.split("has_class(\"").skip(1).filter_map(|s| s.split_once('"').map(|(name, _)| name)).collect();
    assert!(maybe.contains(&"NSGlassEffectView"), "{:?}", maybe);

    let c = std::env::temp_dir().join(format!("uni-objc-classes-{}.c", std::process::id()));
    let out = uni(
        &["build", "--target", "macos", "--emit-c", "-o", c.to_str().unwrap(), "compiler/tests/objc/accessibility.uni"],
        &[],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let code = std::fs::read_to_string(&c).unwrap();
    let _ = std::fs::remove_file(&c);
    assert!(code.contains("OBJC_CLASS_$_NSView"), "a class every macOS has is named");
    for name in maybe {
        assert!(!code.contains(&format!("OBJC_CLASS_$_{}\"", name)), "`{}` may be missing: declare it without `@framework`", name);
    }
}
