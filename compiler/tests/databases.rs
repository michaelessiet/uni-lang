//! Database modules against real servers. Each database has its own test, which runs only when
//! the environment names a server and otherwise says it was skipped. CI starts the servers in
//! the Linux job (.github/workflows/ci.yml). The programs are in `compiler/tests/databases/`.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Runs `compiler/tests/databases/NAME.uni` and compares its output with `NAME.out`, after
/// replacing each `(text, with)` of `replace` in the output, for what changes between servers.
fn check(name: &str, replace: &[(String, &str)]) {
    let out = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(["run", &format!("compiler/tests/databases/{}.uni", name)])
        .current_dir(root())
        .env("SSL_CERT_FILE", root().join("compiler/tests/tls/cert.pem"))
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni");
    let mut got = String::from_utf8_lossy(&out.stdout).into_owned();
    for (text, with) in replace {
        got = got.replace(text.as_str(), with);
    }
    let want = std::fs::read_to_string(root().join(format!("compiler/tests/databases/{}.out", name))).expect("read the .out file");
    assert!(
        out.status.success() && got == want,
        "{} did not give its .out (status {:?})\n--- stderr\n{}\n--- got\n{}\n--- want\n{}",
        name,
        out.status,
        String::from_utf8_lossy(&out.stderr),
        got,
        want
    );
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// UNI_TEST_POSTGRES_URL names a database where tables called `uni_test_*` may be made, as
/// `postgres://postgres:pw@127.0.0.1:5432/postgres`. UNI_TEST_POSTGRES_LOGINS, `host:port`,
/// names a server made by `compiler/tests/databases/postgres_setup.sh`, with a user for each
/// way of signing in and TLS.
#[test]
fn postgres() {
    match env("UNI_TEST_POSTGRES_URL") {
        Some(_) => check("postgres", &[]),
        None => skipped!("set UNI_TEST_POSTGRES_URL to test `postgres` against a server"),
    }
    match env("UNI_TEST_POSTGRES_LOGINS") {
        Some(at) => check("postgres_logins", &[(at, "HOST:PORT")]),
        None => skipped!("set UNI_TEST_POSTGRES_LOGINS to test signing in to PostgreSQL every way"),
    }
}

/// `UNI_TEST_REDIS_URL`, as `redis://127.0.0.1:6379`; also `UNI_TEST_REDIS_AUTH_URL` for a
/// server with a password and `UNI_TEST_REDIS_TLS_URL` for one with TLS, when set.
#[test]
fn redis() {
    match env("UNI_TEST_REDIS_URL") {
        Some(_) => check("redis", &[]),
        None => skipped!("set UNI_TEST_REDIS_URL to test `redis` against a server"),
    }
}

/// `UNI_TEST_MONGODB_URL`, as `mongodb://root:example@127.0.0.1:27017/?authSource=admin`: a
/// server where the database `uni_test_mongodb` may be dropped and made again.
#[test]
fn mongodb() {
    match env("UNI_TEST_MONGODB_URL") {
        Some(_) => check("mongodb", &[]),
        None => skipped!("set UNI_TEST_MONGODB_URL to test `mongodb` against a server"),
    }
}

/// UNI_TEST_MYSQL_URL names a MySQL or MariaDB database where tables called `uni_*` may be made,
/// as `mysql://uni:pw@127.0.0.1:3306/unitest`. UNI_TEST_MYSQL_MORE_URLS may add other logins
/// (users, authentication plugins, TLS modes), separated by spaces, each checked for TLS as its
/// `ssl-mode` says.
#[test]
fn mysql() {
    match env("UNI_TEST_MYSQL_URL") {
        Some(_) => check("mysql", &[]),
        None => skipped!("set UNI_TEST_MYSQL_URL to test `mysql` against a server"),
    }
}
