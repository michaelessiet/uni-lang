//! The PNG decoder of `std/image.uni`, checked against PngSuite, the standard set of PNG
//! conformance images (docs/std/image.md): each of the 161 valid images must decode to the
//! pixels the png crate gives (`image/pngsuite.txt`), encode again and decode back to the same
//! pixels, and each of the 14 broken ones must be refused.
//!
//! The images are not kept in the repository: `image/fetch_pngsuite.sh` fetches them into
//! `compiler/target/pngsuite` (or set `UNI_PNGSUITE` to a folder that has them). Where they are
//! missing, the test says so and passes.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

#[test]
fn pngsuite() {
    let dir = match std::env::var_os("UNI_PNGSUITE") {
        Some(d) => PathBuf::from(d),
        None => root().join("compiler/target/pngsuite"),
    };
    if !dir.join("basn0g01.png").is_file() {
        skipped!("PngSuite is not in {}; compiler/tests/image/fetch_pngsuite.sh fetches it", dir.display());
        return;
    }
    let out = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(["run", "--release", "compiler/tests/image/pngsuite.uni"])
        .arg(&dir)
        .current_dir(root())
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni");
    let got = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "the PngSuite driver failed:\n{}{}", got, String::from_utf8_lossy(&out.stderr));
    let want: String = std::fs::read_to_string(root().join("compiler/tests/image/pngsuite.txt")).unwrap().lines().filter(|l| !l.starts_with('#')).map(|l| format!("{}\n", l)).collect();
    let mismatched: Vec<String> = got.lines().zip(want.lines()).filter(|(g, w)| g != w).map(|(g, w)| format!("got  {}\nwant {}", g, w)).collect();
    assert!(mismatched.is_empty() && got.lines().count() == want.lines().count(), "PngSuite differs:\n{}\n--- got\n{}", mismatched.join("\n"), got);
    let valid = want.lines().filter(|l| !l.ends_with(" error")).count();
    eprintln!("PngSuite: {} images decoded as the png crate decodes them, {} broken ones refused", valid, want.lines().count() - valid);
}
