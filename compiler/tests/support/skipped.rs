//! What a test couldn't check here, said where it is seen. `cargo test` has no way to skip a test
//! while it runs, and shows what one prints only when it fails, so a test that returned early for
//! want of a tool looked like any that passed.
//!
//! `skipped!` writes past `cargo test`'s capture, to standard error, and adds the line to the file
//! `UNI_TESTS_SKIPPED` names, which CI shows on the run's page for each system.

use std::io::Write;

pub fn note(file: &str, why: String) {
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    let suite = std::path::Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let test = std::thread::current().name().unwrap_or("?").to_string();
    // `eprintln!` is what `cargo test` captures; a write to the stream itself is not.
    let _ = writeln!(std::io::stderr(), "not checked here: {}, {}: {}", suite, test, why);
    if let Some(path) = std::env::var_os("UNI_TESTS_SKIPPED") {
        // In one write each, since tests run beside each other.
        let line = format!("{}, {}: {}\n", suite, test, why);
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path);
        file.and_then(|mut f| f.write_all(line.as_bytes())).expect("write UNI_TESTS_SKIPPED");
    }
}

macro_rules! skipped {
    ($($what:tt)*) => {
        crate::skipped::note(file!(), format!($($what)*))
    };
}
pub(crate) use skipped;
