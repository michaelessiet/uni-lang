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
