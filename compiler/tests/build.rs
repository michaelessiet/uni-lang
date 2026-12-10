//! Building programs to ship: `--sanitize`, `--static`, `--target`, `--profile`, `--strip`,
//! reproducible release builds, the `[build]` table of `uni.toml` and `--app` bundles. A test whose toolchain
//! is missing says so and passes.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A folder of its own for a test, emptied first.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("uni-build-test-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `uni` in `dir` with the tests' own build cache.
fn uni_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_uni")).args(args).current_dir(dir).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache")).env_remove("UNI_CC").env_remove("UNI_CFLAGS").output().expect("run uni")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

fn on_path(tool: &str) -> bool {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file())).unwrap_or(false)
}

const HELLO: &str = "fn main() {\n    print(\"hello\")\n}\n";

const FIB: &str = "fn fib(n: i64): i64 {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fn main() {
    print(fib(20))
}
";

const USE_AFTER_FREE: &str = "fn main() {
    unsafe {
        const p = alloc<i64>(4)
        p[0] = 7
        free(p)
        print(p[0])
    }
}
";

#[test]
fn sanitize_catches_use_after_free() {
    let dir = scratch("asan");
    std::fs::write(dir.join("uaf.uni"), USE_AFTER_FREE).unwrap();
    let out = uni_in(&dir, &["run", "--sanitize=address", "uaf.uni"]);
    let err = text(&out.stderr);
    if err.contains("cannot build with `--sanitize=address`") {
        eprintln!("skipped: no C compiler here has AddressSanitizer's runtime:\n{}", err);
        return;
    }
    assert!(!out.status.success(), "the program should fail under AddressSanitizer:\n{}", err);
    assert!(err.contains("heap-use-after-free"), "{}", err);
    // Reports name the Uni line.
    assert!(err.contains("uaf.uni:6"), "{}", err);
    // The same program without the sanitizer reads freed memory and goes on.
    let plain = uni_in(&dir, &["run", "uaf.uni"]);
    assert!(!text(&plain.stderr).contains("AddressSanitizer"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sanitize_options_are_checked() {
    let dir = scratch("sanitize-options");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    let cases: &[(&[&str], &str)] = &[
        (&["run", "--sanitize=memory", "hello.uni"], "`--sanitize` takes address, undefined, thread and leak"),
        (&["run", "--sanitize=thread,address", "hello.uni"], "cannot be combined with `address` or `leak`"),
        (&["build", "--sanitize=address", "--static", "hello.uni"], "cannot be combined with `--static`"),
        (&["build", "--sanitize=undefined", "--target", "aarch64-linux-gnu", "hello.uni"], "cannot be combined with `--target`"),
        (&["test", "--sanitize=", "hello.uni"], "`--sanitize` needs at least one"),
    ];
    for (args, want) in cases {
        let out = uni_in(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{:?}", args);
        assert!(text(&out.stderr).contains(want), "{:?}: {}", args, text(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sanitize_runs_tests_clean() {
    let dir = scratch("ubsan-test");
    std::fs::write(dir.join("t.uni"), "fn twice(x: i64): i64 {\n    return x * 2\n}\n\ntest \"twice\" {\n    assert twice(4) == 8\n}\n").unwrap();
    let out = uni_in(&dir, &["test", "--sanitize", "address,undefined", "t.uni"]);
    let err = text(&out.stderr);
    if err.contains("cannot build with") {
        eprintln!("skipped: no C compiler here has the sanitizers' runtimes:\n{}", err);
        return;
    }
    assert!(out.status.success(), "{}{}", text(&out.stdout), err);
    assert!(text(&out.stdout).contains("1 passed, 0 failed"), "{}", text(&out.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether an ELF executable asks for a dynamic loader.
fn has_interpreter(exe: &Path) -> Option<bool> {
    let out = Command::new("readelf").arg("-l").arg(exe).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(text(&out.stdout).contains("INTERP"))
}

#[test]
fn static_executable() {
    if !cfg!(target_os = "linux") {
        eprintln!("skipped: static executables are made on Linux only");
        return;
    }
    let dir = scratch("static");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    let out = uni_in(&dir, &["build", "--release", "--static", "hello.uni", "-o", "hello"]);
    let err = text(&out.stderr);
    if !out.status.success() && err.contains("cannot build a static program") {
        eprintln!("skipped: this machine cannot link static programs:\n{}", err);
        return;
    }
    assert!(out.status.success(), "{}", err);
    assert!(err.contains("static"), "{}", err);
    let exe = dir.join("hello");
    match has_interpreter(&exe) {
        Some(interp) => assert!(!interp, "a static executable has no ELF interpreter"),
        None => eprintln!("readelf is missing; the executable's form is not checked"),
    }
    let ran = Command::new(&exe).output().unwrap();
    assert_eq!(text(&ran.stdout), "hello\n");

    // Modules that load shared libraries are named at build time, and say so when used.
    std::fs::write(dir.join("db.uni"), "import sqlite\n\nfn main() {\n    match sqlite.open_blocking(\":memory:\") {\n        Ok(_) => print(\"opened\")\n        Err(e) => print(e.message)\n    }\n}\n").unwrap();
    let out = uni_in(&dir, &["build", "--release", "--static", "db.uni", "-o", "db"]);
    let err = text(&out.stderr);
    assert!(out.status.success(), "{}", err);
    assert!(err.contains("a static executable cannot load shared libraries, so SQLite (libsqlite3) will give an error"), "{}", err);
    let ran = Command::new(dir.join("db")).output().unwrap();
    assert!(text(&ran.stdout).contains("a static executable cannot load"), "{}", text(&ran.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn target_errors() {
    let dir = scratch("target-errors");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    let mut cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["build", "--target", "x86_64-windows-gnu", "hello.uni"], "Uni cannot build for Windows (`x86_64-windows-gnu`) yet"),
        (vec!["build", "--target", "x86_64-pc-windows-msvc", "hello.uni"], "Uni cannot build for Windows"),
        (vec!["build", "--target", "i686-linux-gnu", "hello.uni"], "Uni does not build for `i686` machines"),
        (vec!["build", "--target", "aarch64-unknown-freebsd", "hello.uni"], "its runtime supports Linux, macOS and Android"),
        (vec!["build", "--target", "linux", "hello.uni"], "is not a target triple"),
        (vec!["build", "--target", "aarch64-apple-ios", "hello.uni"], "builds only for macOS"),
        (vec!["build", "--static", "--target", "aarch64-apple-darwin", "hello.uni"], "macOS has no fully static executables"),
        (vec!["run", "--target", "aarch64-linux-gnu", "hello.uni"], "`--target` is an option of `uni build`"),
        (vec!["build", "--target"], "`--target` needs a target triple"),
        (vec!["build", "--profile", "--strip", "hello.uni"], "`--strip` removes the symbols `--profile` keeps"),
        (vec!["run", "--static", "hello.uni"], "`--static` is an option of `uni build`, not of `uni run`"),
    ];
    // Without zig, a cross compiler or a sysroot, the missing compiler is named.
    if !on_path("zig") && std::env::var_os("UNI_SYSROOT").is_none() && !on_path("riscv64-linux-gnu-gcc") {
        cases.push((vec!["build", "--target", "riscv64-linux-gnu", "hello.uni"], "no C compiler for riscv64-linux-gnu was found: install zig"));
    }
    for (args, want) in &cases {
        let out = uni_in(&dir, args);
        assert_eq!(out.status.code(), Some(2), "{:?}: {}", args, text(&out.stderr));
        assert!(text(&out.stderr).contains(want), "{:?}: {}", args, text(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_makes_the_output_folder() {
    let dir = scratch("outdir");
    std::fs::write(dir.join("fib.uni"), FIB).unwrap();
    for args in [vec!["build", "fib.uni", "-o", "dist/bin/fib"], vec!["build", "fib.uni", "--emit-c", "-o", "gen/c/fib.c"]] {
        let out = uni_in(&dir, &args);
        assert!(out.status.success(), "{:?}: {}", args, text(&out.stderr));
    }
    let ran = Command::new(dir.join("dist/bin/fib")).output().unwrap();
    assert_eq!(text(&ran.stdout), "6765\n");
    assert!(dir.join("gen/c/fib.c").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cross_build_for_aarch64() {
    // On an aarch64 Linux machine the target is the host, and `aarch64-linux-gnu-gcc` its own
    // compiler: there is nothing to cross.
    if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        eprintln!("skipped: this machine is aarch64-linux-gnu already");
        return;
    }
    if !on_path("zig") && !on_path("aarch64-linux-gnu-gcc") {
        eprintln!("skipped: no C compiler for aarch64-linux-gnu (zig or aarch64-linux-gnu-gcc)");
        return;
    }
    let dir = scratch("cross");
    std::fs::write(dir.join("fib.uni"), FIB).unwrap();
    for release in [false, true] {
        let mut args = vec!["build", "--target", "aarch64-linux-gnu", "fib.uni", "-o", "fib"];
        if release {
            args.insert(1, "--release");
        }
        let out = uni_in(&dir, &args);
        assert!(out.status.success(), "{:?}: {}", args, text(&out.stderr));
        let exe = dir.join("fib");
        let bytes = std::fs::read(&exe).unwrap();
        // ELF, machine 183 (EM_AARCH64).
        assert_eq!(&bytes[..4], b"\x7fELF");
        assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 183, "not an aarch64 executable");
        if release {
            assert!(text(&out.stderr).contains("aarch64-linux-gnu"), "{}", text(&out.stderr));
        }
        let sysroot = Path::new("/usr/aarch64-linux-gnu");
        if have("qemu-aarch64") && sysroot.is_dir() {
            let ran = Command::new("qemu-aarch64").arg("-L").arg(sysroot).arg(&exe).output().unwrap();
            assert_eq!(text(&ran.stdout), "6765\n", "{}", text(&ran.stderr));
        } else {
            eprintln!("qemu-aarch64 is missing; the aarch64 executable was built but not run");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A program that starts others, which on Android takes the runtime's own `fork` and `exec`,
/// and says which system it was built for.
const SPAWN: &str = "import os
import process

@blocking
fn main() {
    print(os.TARGET)
    print(process.run_blocking(\"sh\", [\"-c\", \"exit 3\"]))
    print(process.output_blocking(\"echo\", [\"from\", \"a child\"]))
    print(process.run_blocking(\"no-such-program-here\", []))
}
";

/// `--target android`: programs built with the Android NDK, static ones run here (x86_64
/// natively on an x86_64 Linux machine, aarch64 under QEMU), and the usual dynamic one checked
/// to be what Android's loader takes. §19/target-android
#[test]
fn android_programs() {
    let dir = scratch("android");
    std::fs::write(dir.join("spawn.uni"), SPAWN).unwrap();
    std::fs::write(dir.join("fib.uni"), FIB).unwrap();
    // Without an NDK the build says how to get one.
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "--target", "android", "fib.uni"]).current_dir(&dir).env("ANDROID_NDK_HOME", dir.join("nowhere")).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("which is not an Android NDK"), "{}", text(&out.stderr));
    let probe = uni_in(&dir, &["build", "--target", "android", "fib.uni", "-o", "fib-android"]);
    if text(&probe.stderr).contains("no Android NDK was found") {
        // CI sets UNI_REQUIRE_ANDROID where it installs the NDK, so it cannot skip unnoticed.
        assert!(std::env::var("UNI_REQUIRE_ANDROID").is_err(), "UNI_REQUIRE_ANDROID is set and no Android NDK was found");
        eprintln!("skipped: no Android NDK (set ANDROID_NDK_HOME)");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    assert!(probe.status.success(), "{}", text(&probe.stderr));
    // The usual build: a position-independent aarch64 executable for Android's loader.
    let bytes = std::fs::read(dir.join("fib-android")).unwrap();
    assert_eq!(&bytes[..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([bytes[16], bytes[17]]), 3, "not position-independent (ET_DYN)");
    assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 183, "not an aarch64 executable");
    assert!(bytes.windows(21).any(|w| w == b"/system/bin/linker64\0"), "no Android loader named");
    let examples = ["01_hello", "09_collections", "14_closures", "21_async", "22_files"];
    let on_x86_linux = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    for (triple, runner) in [("x86_64-linux-android", if on_x86_linux { Some(vec![]) } else { None }), ("aarch64-linux-android29", if have("qemu-aarch64") { Some(vec!["qemu-aarch64", "-cpu", "cortex-a76"]) } else { None })] {
        let mut programs: Vec<(String, String, String)> = examples.iter().map(|n| (n.to_string(), root().join("examples").join(format!("{}.uni", n)).to_string_lossy().to_string(), std::fs::read_to_string(root().join("examples").join(format!("{}.out", n))).unwrap())).collect();
        programs.push(("spawn".into(), dir.join("spawn.uni").to_string_lossy().to_string(), "android\nOk(3)\nOk(\"from a child\\n\")\nErr(Error { message: \"cannot run \\\"no-such-program-here\\\": No such file or directory\" })\n".into()));
        for (name, src, want) in programs {
            let exe = dir.join(format!("{}-{}", name, triple));
            let out = uni_in(&dir, &["build", "--target", triple, "--static", &src, "-o", exe.to_str().unwrap()]);
            assert!(out.status.success(), "{} for {}: {}", name, triple, text(&out.stderr));
            let Some(runner) = &runner else { continue };
            // A phone's processor: with qemu's default, which has every newer instruction,
            // bionic chooses string functions qemu emulates slowly.
            let mut cmd = match runner.split_first() {
                Some((r, args)) => {
                    let mut c = Command::new(r);
                    c.args(args).arg(&exe);
                    c
                }
                None => Command::new(&exe),
            };
            let ran = cmd.current_dir(root()).output().unwrap();
            assert_eq!(text(&ran.stdout), want, "{} for {}: {}", name, triple, text(&ran.stderr));
        }
        if runner.is_none() {
            eprintln!("{}: built, not run (no way to run it here)", triple);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `import c` in a build for another machine reads that machine's headers, with the build's
/// own compiler: Android's `android/log.h`, which this machine has not, and a declaration that
/// differs by system has the target's types. §14/header-direct
#[test]
fn android_import_c() {
    let dir = scratch("android-import-c");
    std::fs::write(dir.join("plat.h"), "#ifdef __ANDROID__\nstatic inline int width(int x) { return x; }\n#else\nstatic inline long width(long x) { return x; }\n#endif\n").unwrap();
    std::fs::write(dir.join("wide.uni"), "import c \"plat.h\" as plat\n\nfn main() {\n    unsafe {\n        print(plat.width(4294967298))\n    }\n}\n").unwrap();
    std::fs::create_dir_all(dir.join("alog")).unwrap();
    std::fs::write(dir.join("alog/uni.toml"), "[package]\nname = \"alog\"\n\n[native.target.android]\nlibraries = [\"log\"]\n").unwrap();
    std::fs::write(dir.join("alog/main.uni"), "import c \"android/log.h\" as alog\n\nfn main() {\n    unsafe {\n        _ = alog.__android_log_write(alog.ANDROID_LOG_INFO, c\"uni\", c\"hello\")\n    }\n}\n").unwrap();
    let out = uni_in(&dir, &["build", "--target", "android", "alog", "-o", "alog-android"]);
    if text(&out.stderr).contains("no Android NDK was found") {
        assert!(std::env::var("UNI_REQUIRE_ANDROID").is_err(), "UNI_REQUIRE_ANDROID is set and no Android NDK was found");
        eprintln!("skipped: no Android NDK (set ANDROID_NDK_HOME)");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    assert!(out.status.success(), "{}", text(&out.stderr));
    // On this machine `width` takes a `long`; on Android an `int`, which 4294967298 does not fit.
    let out = uni_in(&dir, &["build", "--target", "android", "wide.uni", "-o", "wide-android"]);
    let err = text(&out.stderr);
    assert!(!out.status.success() && err.contains("does not fit in `i32`"), "{}", err);
    if cfg!(target_pointer_width = "64") && cfg!(target_os = "linux") {
        let out = uni_in(&dir, &["run", "wide.uni"]);
        assert_eq!(text(&out.stdout), "4294967298\n", "{}", text(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn release_builds_are_reproducible() {
    // Built from two folders with different paths: neither path, nor the scratch folder the
    // C compiler ran in, may end up in the executable.
    let dir = scratch("repro");
    let mut variants: Vec<Vec<&str>> = vec![vec!["--release"], vec!["--release", "--strip"]];
    // On macOS the linker records where the object files of a build with debug information
    // were, which is a new temporary folder each time.
    if cfg!(target_os = "linux") {
        variants.push(vec!["--profile"]);
    }
    if cfg!(target_os = "linux") && on_path("musl-gcc") {
        variants.push(vec!["--release", "--static"]);
    }
    for flags in variants {
        let mut exes = vec![];
        for side in ["one", "the_other"] {
            let d = dir.join(side);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("fib.uni"), FIB).unwrap();
            let mut args = vec!["build"];
            args.extend(flags.iter());
            args.extend(["fib.uni", "-o", "fib"]);
            let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(&args).current_dir(&d).env("UNI_NO_CACHE", "1").env_remove("UNI_CC").env_remove("UNI_CFLAGS").output().unwrap();
            assert!(out.status.success(), "{:?}: {}", args, text(&out.stderr));
            let bytes = std::fs::read(d.join("fib")).unwrap();
            let path = d.canonicalize().unwrap().display().to_string();
            assert!(!bytes.windows(path.len()).any(|w| w == path.as_bytes()), "{:?}: the executable holds the path {}", flags, path);
            exes.push(bytes);
        }
        assert!(exes[0] == exes[1], "{:?}: two builds of the same source differ", flags);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn release_build_says_where_and_how_large() {
    let dir = scratch("release-line");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    let out = uni_in(&dir, &["build", "--release", "hello.uni", "-o", "hello"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(err.starts_with("built hello (release, ") && err.trim_end().ends_with("KB)"), "{}", err);
    // A debug build through a pipe stays quiet.
    let out = uni_in(&dir, &["build", "hello.uni", "-o", "hello"]);
    assert_eq!(text(&out.stderr), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profile_keeps_symbols_and_strip_removes_them() {
    if !have("nm") {
        eprintln!("skipped: nm is missing");
        return;
    }
    let dir = scratch("profile");
    std::fs::write(dir.join("fib.uni"), FIB).unwrap();
    let out = uni_in(&dir, &["build", "-p", "fib.uni", "-o", "fib"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("(profile, "), "{}", text(&out.stderr));
    let nm = Command::new("nm").arg(dir.join("fib")).output().unwrap();
    let symbols = text(&nm.stdout);
    let fib = symbols.lines().find(|l| l.ends_with(" fn_fib") || l.ends_with(" _fn_fib")).unwrap_or_else(|| panic!("no fn_fib symbol:\n{}", symbols));
    // Inside the function, the debug information names the Uni line.
    if have("addr2line") && cfg!(target_os = "linux") {
        let addr = u64::from_str_radix(fib.split_whitespace().next().unwrap(), 16).unwrap();
        let addrs: Vec<String> = (0..64).step_by(2).map(|o| format!("{:#x}", addr + o)).collect();
        let lines = Command::new("addr2line").arg("-e").arg(dir.join("fib")).args(&addrs).output().unwrap();
        let lines = text(&lines.stdout);
        assert!(lines.contains("fib.uni:"), "{}", lines);
        assert!(!lines.contains("/uni-build-test"), "a profile build holds the build folder's path:\n{}", lines);
    }
    let out = uni_in(&dir, &["build", "--release", "--strip", "fib.uni", "-o", "fib_stripped"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("stripped"), "{}", text(&out.stderr));
    let nm = Command::new("nm").arg(dir.join("fib_stripped")).output().unwrap();
    assert!(!text(&nm.stdout).contains("fn_fib"));
    let ran = Command::new(dir.join("fib_stripped")).output().unwrap();
    assert_eq!(text(&ran.stdout), "6765\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_table_in_uni_toml() {
    if !have("nm") {
        eprintln!("skipped: nm is missing");
        return;
    }
    let dir = scratch("toml");
    std::fs::write(dir.join("uni.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[build]\nrelease = true\nstrip = true\n").unwrap();
    std::fs::write(dir.join("main.uni"), FIB).unwrap();
    let out = uni_in(&dir, &["build", ".", "-o", "app"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("(release, stripped, "), "{}", text(&out.stderr));
    let nm = Command::new("nm").arg(dir.join("app")).output().unwrap();
    assert!(!text(&nm.stdout).contains("fn_fib"));

    std::fs::write(dir.join("uni.toml"), "[package]\nname = \"app\"\n\n[build]\nstatik = true\n").unwrap();
    let out = uni_in(&dir, &["build", "."]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("[build]: unknown setting `statik`"), "{}", text(&out.stderr));
    std::fs::write(dir.join("uni.toml"), "[package]\nname = \"app\"\n\n[build]\nstatic = \"yes\"\n").unwrap();
    let out = uni_in(&dir, &["build", "."]);
    assert!(text(&out.stderr).contains("`static` is `true` or `false`"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `-o` naming a device or a pipe writes the program into it, and leaves it in place: moving a
/// file over it would replace `/dev/null` itself when run as root. A pipe stands in for it.
#[cfg(unix)]
#[test]
fn output_to_a_pipe_writes_into_it() {
    use std::os::unix::fs::FileTypeExt;
    if !have("mkfifo") && !on_path("mkfifo") {
        eprintln!("skipped: mkfifo is missing");
        return;
    }
    let dir = scratch("fifo-out");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    let fifo = dir.join("sink");
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let reader = {
        let fifo = fifo.clone();
        std::thread::spawn(move || std::fs::read(&fifo).unwrap().len())
    };
    let out = uni_in(&dir, &["build", "hello.uni", "-o", "sink"]);
    // Checked before the reader is joined, which would wait for ever on a pipe no one opened.
    assert!(std::fs::metadata(&fifo).unwrap().file_type().is_fifo(), "the pipe was replaced");
    if !out.status.success() {
        drop(std::fs::OpenOptions::new().write(true).open(&fifo));
        panic!("{}", text(&out.stderr));
    }
    assert!(reader.join().unwrap() > 0, "nothing was written into the pipe");
    let _ = std::fs::remove_dir_all(&dir);
}

const ARGS: &str = "import os

fn main() {
    for k, a in os.args() {
        if k > 0 {
            print(a)
        }
    }
}
";

/// The app's icon is read before the program is built: one that is not square is refused, and
/// one smaller than 1024 pixels is used with a warning. §19/app-icon
#[test]
fn app_icon_problems() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let dir = scratch("app-icon");
    std::fs::create_dir_all(dir.join("p")).unwrap();
    std::fs::write(dir.join("p/main.uni"), ARGS).unwrap();
    std::fs::write(dir.join("p/uni.toml"), "[app]\nname = \"Icons\"\nicon = \"icon.png\"\n").unwrap();
    std::fs::copy(root().join("compiler/tests/vector/ui_icons.png"), dir.join("p/icon.png")).unwrap();
    let out = uni_in(&dir, &["build", "p", "--app"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("icon.png: it is 240 by 96 pixels; an icon is square"), "{}", text(&out.stderr));
    assert!(!dir.join("Icons.app").exists());
    std::fs::write(dir.join("p/icon.png"), b"not a picture").unwrap();
    let out = uni_in(&dir, &["build", "p", "--app"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("icon.png: it is not a PNG file"), "{}", text(&out.stderr));
    std::fs::copy(root().join("compiler/tests/app/icon-256.png"), dir.join("p/icon.png")).unwrap();
    let out = uni_in(&dir, &["build", "p", "--app"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("the icon is 256 by 256 pixels"), "{}", text(&out.stderr));
    assert!(dir.join("Icons.app/Contents/Resources/AppIcon.icns").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `uni build --app`: a macOS application bundle, described by `[app]` in `uni.toml`, whose
/// executable gets the app's arguments when it is opened with none. §19/app-bundle
#[test]
fn app_bundle() {
    let dir = scratch("app");
    std::fs::create_dir_all(dir.join("shower")).unwrap();
    std::fs::write(dir.join("shower/main.uni"), ARGS).unwrap();
    std::fs::write(dir.join("shower/uni.toml"), "[package]\nname = \"shower\"\nversion = \"2.1.0\"\n\n[app]\nname = \"Arg Shower\"\nicon = \"icon.png\"\nargs = [\"--window\", \"two words\"]\n").unwrap();
    std::fs::copy(root().join("compiler/tests/app/icon.png"), dir.join("shower/icon.png")).unwrap();
    let out = uni_in(&dir, &["build", "shower", "--app"]);
    if !cfg!(target_os = "macos") {
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        assert!(text(&out.stderr).contains("packages for macOS so far"), "{}", text(&out.stderr));
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    assert!(out.status.success(), "{}", text(&out.stderr));
    let app = dir.join("Arg Shower.app/Contents");
    let plist = std::fs::read_to_string(app.join("Info.plist")).unwrap();
    for want in ["<string>Arg Shower</string>", "<string>dev.uni.argshower</string>", "<string>2.1.0</string>", "<string>AppIcon</string>"] {
        assert!(plist.contains(want), "no {} in\n{}", want, plist);
    }
    assert_eq!(std::fs::read(app.join("PkgInfo")).unwrap(), b"APPL????");
    // The icon at every size macOS shows, from the one 1024 by 1024 image.
    let icns = std::fs::read(app.join("Resources/AppIcon.icns")).unwrap();
    assert_eq!(&icns[..4], b"icns");
    let mut kinds = vec![];
    let mut at = 8;
    while at < icns.len() {
        let len = u32::from_be_bytes([icns[at + 4], icns[at + 5], icns[at + 6], icns[at + 7]]) as usize;
        let png = &icns[at + 8..at + len];
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        kinds.push(format!("{}:{}", text(&icns[at..at + 4]), u32::from_be_bytes([png[16], png[17], png[18], png[19]])));
        at += len;
    }
    assert_eq!(kinds.join(" "), "icp4:16 icp5:32 ic11:32 ic12:64 ic07:128 ic13:256 ic08:256 ic14:512 ic09:512 ic10:1024");
    // macOS reads it: `sips` gives its largest image's size.
    let sips = Command::new("sips").args(["-g", "pixelWidth"]).arg(app.join("Resources/AppIcon.icns")).output().unwrap();
    assert!(text(&sips.stdout).contains("pixelWidth: 1024"), "{}{}", text(&sips.stdout), text(&sips.stderr));
    let exe = app.join("MacOS/Arg Shower");
    let ran = Command::new(&exe).output().unwrap();
    assert_eq!(text(&ran.stdout), "--window\ntwo words\n");
    let ran = Command::new(&exe).arg("given").output().unwrap();
    assert_eq!(text(&ran.stdout), "given\n");
    // Renamed, into the same bundle: the old executable goes, and the icon with its setting.
    std::fs::write(dir.join("shower/uni.toml"), "[app]\nname = \"arg shower\"\n").unwrap();
    let out = uni_in(&dir, &["build", "shower", "--app", "-o", "dist/Arg Shower.app"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = uni_in(&dir, &["build", "shower", "--app", "-o", "Arg Shower.app"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let names: Vec<String> = std::fs::read_dir(app.join("MacOS")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    assert_eq!(names, vec!["arg shower".to_string()]);
    assert!(!app.join("Resources/AppIcon.icns").exists());
    assert!(dir.join("dist/Arg Shower.app/Contents/MacOS/arg shower").is_file());
    let out = uni_in(&dir, &["build", "shower", "--app", "-o", "shower-bin"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("ends in `.app`"), "{}", text(&out.stderr));
    // Signed ad-hoc, a signature that covers the whole bundle; `-g` puts the debug information
    // beside it, outside what is signed.
    let verified = Command::new("codesign").args(["--verify", "--strict", "--verbose=2"]).arg(dir.join("Arg Shower.app")).output().unwrap();
    assert!(verified.status.success(), "{}", text(&verified.stderr));
    let out = uni_in(&dir, &["build", "shower", "--app", "-g"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("arg shower.app.dSYM").is_dir() || dir.join("Arg Shower.app.dSYM").is_dir());
    assert!(!app.join("MacOS/arg shower.dSYM").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--sign`, `--dmg` and `--notarize`: a disk image of the bundle, and the errors that come
/// before anything is built. §19/app-bundle
#[test]
fn app_signing_and_disk_images() {
    let dir = scratch("app-ship");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    for flag in ["--dmg", "--notarize", "--sign"] {
        let mut args = vec!["build", "hello.uni", flag];
        if flag == "--sign" {
            args.push("-");
        }
        let out = uni_in(&dir, &args);
        assert_eq!(out.status.code(), Some(2), "{}", flag);
        assert!(text(&out.stderr).contains("is for app bundles"), "{}: {}", flag, text(&out.stderr));
    }
    if !cfg!(target_os = "macos") {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let notarize = |extra: &[&str]| {
        let mut args = vec!["build", "hello.uni", "--app", "--notarize"];
        args.extend_from_slice(extra);
        let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(&args).current_dir(&dir).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache")).env_remove("UNI_NOTARY_PROFILE").env_remove("UNI_NOTARY_KEY").env_remove("UNI_NOTARY_KEY_ID").env_remove("UNI_NOTARY_ISSUER").output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        text(&out.stderr)
    };
    assert!(notarize(&[]).contains("needs a Developer ID signature"));
    assert!(notarize(&["--sign", "Developer ID Application: Nobody (TEAM)"]).contains("store-credentials"));
    assert!(!dir.join("hello.app").exists(), "nothing is built when notarizing cannot be done");
    let out = uni_in(&dir, &["build", "hello.uni", "--app", "--dmg"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("hello.dmg"), "{}", text(&out.stderr));
    let verified = Command::new("hdiutil").args(["verify"]).arg(dir.join("hello.dmg")).output().unwrap();
    assert!(verified.status.success(), "{}{}", text(&verified.stdout), text(&verified.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}
