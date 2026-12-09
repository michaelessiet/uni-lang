//! Records the commit `uni` is built from, for `uni --version`: the standard library is
//! compiled into the binary, so an old `uni` on the PATH is told apart from the repository's
//! own build by it. Outside a git checkout (a crate from a registry) there is none.

use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut commit = String::new();
    if let Some(hash) = git(dir, &["rev-parse", "--short=10", "HEAD"]) {
        // Only the compiler's own files, the standard library among them, count as changes.
        let modified = git(dir, &["status", "--porcelain", "--", "."]).is_some_and(|s| !s.is_empty());
        commit = if modified { format!("{hash}, modified") } else { hash };
        // A new commit or checkout moves HEAD or a branch; an edit changes these folders.
        if let Some(git_dir) = git(dir, &["rev-parse", "--absolute-git-dir"]) {
            for p in ["HEAD", "index", "refs", "packed-refs"] {
                println!("cargo:rerun-if-changed={git_dir}/{p}");
            }
        }
        for p in ["src", "std", "Cargo.toml", "build.rs"] {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    println!("cargo:rustc-env=UNI_COMMIT={commit}");
}
