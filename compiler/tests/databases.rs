//! Tests against real database servers. Each runs when the environment names a server, and
//! otherwise prints that it was skipped; CI starts the servers (see .github/workflows/ci.yml).

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Runs a program of `compiler/tests/databases/` with `env` set, and checks its output against
/// its `.out` file.
fn run_program(name: &str, env: &[(&str, String)]) {
    let out = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(["run", &format!("compiler/tests/databases/{}.uni", name)])
        .current_dir(root())
        .env("SSL_CERT_FILE", root().join("compiler/tests/tls/cert.pem"))
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .output()
        .expect("run uni");
    let want = std::fs::read_to_string(root().join(format!("compiler/tests/databases/{}.out", name))).unwrap();
    let got = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && got == want,
        "{}:\n--- got\n{}--- want\n{}--- stderr\n{}",
        name,
        got,
        want,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// MySQL at UNI_TEST_MYSQL_URL and MariaDB at UNI_TEST_MARIADB_URL, each with its own
/// `_MORE_URLS` of other logins to try.
#[test]
fn mysql() {
    let mut ran = false;
    for server in ["MYSQL", "MARIADB"] {
        if let Some(url) = var(&format!("UNI_TEST_{}_URL", server)) {
            let more = var(&format!("UNI_TEST_{}_MORE_URLS", server)).unwrap_or_default();
            run_program("mysql", &[("UNI_TEST_MYSQL_URL", url), ("UNI_TEST_MYSQL_MORE_URLS", more)]);
            ran = true;
        }
    }
    if !ran {
        eprintln!("skipped: set UNI_TEST_MYSQL_URL or UNI_TEST_MARIADB_URL, as mysql://user:password@127.0.0.1:3306/database");
    }
}
