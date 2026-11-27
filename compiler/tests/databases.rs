//! The database modules against real servers. Each test runs `compiler/tests/databases/NAME.uni`
//! against its `.out` when an environment variable names a server, and passes with a note
//! otherwise. CI starts the servers (see .github/workflows/ci.yml).

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Whether the variable names a server; prints why the test is skipped when it does not.
fn server(var: &str) -> bool {
    let set = std::env::var(var).map(|v| !v.is_empty()).unwrap_or(false);
    if !set {
        eprintln!("skipped: set {} to run this test against a server", var);
    }
    set
}

/// Runs the program, which reads the variables it needs from the environment, and checks its
/// output.
fn run(name: &str) {
    let rel = format!("compiler/tests/databases/{}.uni", name);
    let out = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(["run", &rel])
        .current_dir(root())
        .env("SSL_CERT_FILE", root().join("compiler/tests/tls/cert.pem"))
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni");
    let want = std::fs::read_to_string(root().join(format!("compiler/tests/databases/{}.out", name))).unwrap();
    let got = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && got == want, "{}:\n--- got\n{}--- want\n{}--- stderr\n{}", rel, got, want, String::from_utf8_lossy(&out.stderr));
}

/// `UNI_TEST_REDIS_URL`, as `redis://127.0.0.1:6379`; also `UNI_TEST_REDIS_AUTH_URL` for a
/// server with a password and `UNI_TEST_REDIS_TLS_URL` for one with TLS, when set.
#[test]
fn redis() {
    if server("UNI_TEST_REDIS_URL") {
        run("redis");
    }
}
