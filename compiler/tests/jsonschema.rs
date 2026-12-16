//! `jsonschema.generate` (docs/std/jsonschema.md, §13/jsonschema): the Uni file it makes from
//! `jsonschema/shapes.json`, which has each shape of schema it reads, is
//! `jsonschema/project/shapes.uni`, in the canonical format; and the tests of
//! `jsonschema/project/main.uni`, which decode messages into those types, encode them back and
//! check the errors, pass with the output kept in `main.out`. `UNI_UPDATE_GOLDEN=1` writes both
//! files from what is made now.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn uni(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(args)
        .current_dir(root())
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni")
}

fn golden(path: &str, got: &str) {
    let path = root().join(path);
    if std::env::var_os("UNI_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    if got != want {
        let line = got.lines().zip(want.lines()).position(|(g, w)| g != w).unwrap_or(got.lines().count().min(want.lines().count()));
        panic!("{} differs from what is made now, first at line {}:\n  got  {:?}\n  want {:?}\n(UNI_UPDATE_GOLDEN=1 writes it)", path.display(), line + 1, got.lines().nth(line), want.lines().nth(line));
    }
}

#[test]
fn generated_file_is_kept_and_formatted() {
    let out = uni(&["run", "compiler/tests/jsonschema/generate.uni"]);
    assert!(out.status.success(), "generate.uni failed:\n{}", String::from_utf8_lossy(&out.stderr));
    golden("compiler/tests/jsonschema/project/shapes.uni", &String::from_utf8_lossy(&out.stdout));
    let fmt = uni(&["fmt", "--check", "compiler/tests/jsonschema/project/shapes.uni"]);
    assert!(fmt.status.success(), "the generated file is not in the canonical format:\n{}", String::from_utf8_lossy(&fmt.stdout));
}

#[test]
fn generated_types_decode_and_encode() {
    let out = uni(&["test", "compiler/tests/jsonschema/project"]);
    let got = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "the tests of the generated types failed:\n{}{}", got, String::from_utf8_lossy(&out.stderr));
    golden("compiler/tests/jsonschema/project/main.out", &got);
}
