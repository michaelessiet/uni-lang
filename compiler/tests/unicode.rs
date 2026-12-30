//! The text algorithms of `std/unicode.uni`, checked against Unicode's own conformance test files
//! (docs/std/unicode.md): every case of GraphemeBreakTest.txt, WordBreakTest.txt,
//! SentenceBreakTest.txt, LineBreakTest.txt, BidiTest.txt and BidiCharacterTest.txt must pass.
//!
//! `unicode/conformance.uni` reads one file and prints how many of its cases pass. The files,
//! about 18 MB, are not kept in the repository: `unicode/fetch_tests.sh` fetches them into
//! `compiler/target/unicode-tests-18.0.0` (or set `UNI_UNICODE_TESTS` to a folder that has
//! them). Where they are missing, each test says so and passes.
//!
//! `tables_match_the_generator` runs `std/unicode/gen/gen_tables.py` on the Unicode Character
//! Database files it downloads into `compiler/target/ucd-18.0.0`, when they are there, and checks
//! that it writes the tables that are checked in.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn tests_dir() -> PathBuf {
    match std::env::var_os("UNI_UNICODE_TESTS") {
        Some(dir) => PathBuf::from(dir),
        None => root().join("compiler/target/unicode-tests-18.0.0"),
    }
}

/// Builds the driver once per test process, in release.
fn driver() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let dir = root().join("compiler/target/unicode-test");
            std::fs::create_dir_all(&dir).unwrap();
            let tmp = dir.join(format!("conformance_{}", std::process::id()));
            let out = Command::new(env!("CARGO_BIN_EXE_uni"))
                .args(["build", "--release", "compiler/tests/unicode/conformance.uni", "-o"])
                .arg(&tmp)
                .current_dir(root())
                .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
                .output()
                .expect("run uni");
            assert!(out.status.success(), "building the conformance driver failed:\n{}", String::from_utf8_lossy(&out.stderr));
            let exe = dir.join("conformance");
            std::fs::rename(&tmp, &exe).unwrap();
            exe
        })
        .clone()
}

/// Runs the driver on one file and checks that every case passed.
fn conformance(kind: &str, file: &str) {
    let path = tests_dir().join(file);
    if !path.is_file() {
        skipped!("{} is missing; compiler/tests/unicode/fetch_tests.sh fetches it", path.display());
        return;
    }
    let out = Command::new(driver()).arg(kind).arg(&path).output().expect("run the conformance driver");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout.lines().last().unwrap_or("").to_string();
    eprintln!("{} ({})", last, file);
    let counts: Vec<u64> = last.split(|c: char| !c.is_ascii_digit()).filter(|w| !w.is_empty()).map(|w| w.parse().unwrap()).collect();
    assert!(out.status.success() && counts.len() == 2 && counts[1] == 0 && counts[0] > 0, "{} failed:\n{}{}", file, stdout, String::from_utf8_lossy(&out.stderr));
}

#[test]
fn grapheme_break_test() {
    conformance("grapheme", "GraphemeBreakTest.txt");
}

#[test]
fn word_break_test() {
    conformance("word", "WordBreakTest.txt");
}

#[test]
fn sentence_break_test() {
    conformance("sentence", "SentenceBreakTest.txt");
}

#[test]
fn line_break_test() {
    conformance("line", "LineBreakTest.txt");
}

#[test]
fn bidi_test() {
    conformance("bidi", "BidiTest.txt");
}

#[test]
fn bidi_character_test() {
    conformance("bidi-character", "BidiCharacterTest.txt");
}

#[test]
fn tables_match_the_generator() {
    let ucd = root().join("compiler/target/ucd-18.0.0");
    if !ucd.join("LineBreak.txt").is_file() {
        skipped!("the UCD files are not in {}; std/unicode/gen/gen_tables.py downloads them", ucd.display());
        return;
    }
    let out_path = root().join("compiler/target/unicode-test/tables.uni");
    std::fs::create_dir_all(out_path.parent().unwrap()).unwrap();
    let run = match Command::new("python3").arg("compiler/std/unicode/gen/gen_tables.py").arg("--ucd").arg(&ucd).arg("-o").arg(&out_path).current_dir(root()).output() {
        Ok(run) => run,
        Err(e) => {
            skipped!("cannot run python3: {}", e);
            return;
        }
    };
    assert!(run.status.success(), "gen_tables.py failed:\n{}", String::from_utf8_lossy(&run.stderr));
    let made = std::fs::read_to_string(&out_path).unwrap();
    let kept = std::fs::read_to_string(root().join("compiler/std/unicode/tables.uni")).unwrap();
    assert!(made == kept, "compiler/std/unicode/tables.uni is not what gen_tables.py writes; run it again");
}
