//! Building programs to ship: `--sanitize`, `--static`, `--target`, `--profile`, `--strip`,
//! reproducible release builds, the `[build]` table of `uni.toml` and `--app` bundles. A test whose toolchain
//! is missing says so and passes.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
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
        skipped!("no C compiler here has AddressSanitizer's runtime:\n{}", err);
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
        skipped!("no C compiler here has the sanitizers' runtimes:\n{}", err);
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
        skipped!("static executables are made on Linux only");
        return;
    }
    let dir = scratch("static");
    std::fs::write(dir.join("hello.uni"), HELLO).unwrap();
    let out = uni_in(&dir, &["build", "--release", "--static", "hello.uni", "-o", "hello"]);
    let err = text(&out.stderr);
    if !out.status.success() && err.contains("cannot build a static program") {
        skipped!("this machine cannot link static programs:\n{}", err);
        return;
    }
    assert!(out.status.success(), "{}", err);
    assert!(err.contains("static"), "{}", err);
    let exe = dir.join("hello");
    match has_interpreter(&exe) {
        Some(interp) => assert!(!interp, "a static executable has no ELF interpreter"),
        None => skipped!("readelf is missing; the executable's form is not checked"),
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
        (vec!["build", "--target", "aarch64-unknown-freebsd", "hello.uni"], "its runtime supports Linux, macOS, iOS and Android"),
        (vec!["build", "--target", "linux", "hello.uni"], "is not a target triple"),
        (vec!["build", "--target", "aarch64-apple-tvos", "hello.uni"], "it builds for macOS and iOS (aarch64-apple-darwin, aarch64-apple-ios), not tvOS"),
        (vec!["build", "--target", "x86_64-apple-ios", "hello.uni"], "an iPhone with an Intel processor, and there is none"),
        (vec!["build", "--target", "aarch64-apple-ios16.0", "hello.uni"], "names a version of iOS"),
        (vec!["build", "--static", "--target", "aarch64-apple-ios-sim", "hello.uni"], "iOS has no fully static executables"),
        (vec!["build", "--static", "--target", "aarch64-apple-darwin", "hello.uni"], "macOS has no fully static executables"),
        (vec!["run", "--target", "aarch64-linux-gnu", "hello.uni"], "`--target` is an option of `uni build`"),
        (vec!["build", "--target"], "`--target` needs a target triple"),
        (vec!["build", "--profile", "--strip", "hello.uni"], "`--strip` removes the symbols `--profile` keeps"),
        (vec!["run", "--static", "hello.uni"], "`--static` is an option of `uni build`, not of `uni run`"),
    ];
    // Without Xcode, iOS builds say they need it.
    if !on_path("xcrun") {
        cases.push((vec!["build", "--target", "aarch64-apple-ios-sim", "hello.uni"], "building for iOS needs Xcode, and `xcrun` was not found"));
    }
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
        skipped!("this machine is aarch64-linux-gnu already");
        return;
    }
    if !on_path("zig") && !on_path("aarch64-linux-gnu-gcc") {
        skipped!("no C compiler for aarch64-linux-gnu (zig or aarch64-linux-gnu-gcc)");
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
            skipped!("qemu-aarch64 is missing; the aarch64 executable was built but not run");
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
        skipped!("no Android NDK (set ANDROID_NDK_HOME)");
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
            skipped!("{}: built, not run (no way to run it here)", triple);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a Mach-O executable says it was built for (`LC_BUILD_VERSION`): its platform (2 iOS,
/// 7 the iOS simulator) and the oldest version of it, as `major.minor`.
fn macho_build_version(bytes: &[u8]) -> Option<(u32, String)> {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if word(0)? != 0xfeed_facf {
        return None;
    }
    let (count, mut at) = (word(16)?, 32);
    for _ in 0..count {
        let (cmd, size) = (word(at)?, word(at + 4)? as usize);
        if cmd == 0x32 {
            let minos = word(at + 12)?;
            return Some((word(at + 8)?, format!("{}.{}", minos >> 16, (minos >> 8) & 0xff)));
        }
        at += size;
    }
    None
}

/// A program with a window, built for the simulator: everything `ui` says to UIKit goes through
/// Xcode's compiler. §19/target-ios
#[test]
fn ios_window_builds() {
    let has_sdk = Command::new("xcrun").args(["--sdk", "iphonesimulator", "--show-sdk-path"]).output().map(|o| o.status.success()).unwrap_or(false);
    if !has_sdk {
        skipped!("no Xcode with the iOS simulator's SDK (xcrun --sdk iphonesimulator)");
        return;
    }
    let dir = scratch("ios-window");
    std::fs::write(dir.join("window.uni"), IOS_WINDOW).unwrap();
    let triple = if cfg!(target_arch = "x86_64") { "x86_64-apple-ios-sim" } else { "aarch64-apple-ios-sim" };
    let out = uni_in(&dir, &["build", "--target", triple, "window.uni", "-o", "window"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(macho_build_version(&std::fs::read(dir.join("window")).unwrap()), Some((7, "16.0".to_string())));
    let _ = std::fs::remove_dir_all(&dir);
}

const IOS_WINDOW: &str = "@experimental import ui

struct App implements ui.Component {
    @state name: String = \"\"

    fn view(self): ui.View<App> {
        return Window(\"Names\") {
            Column(padding: 20, gap: 12) {
                TextField(self.name, on_change: (mut me, t) => me.name = t.copy(), label: \"Name\")
                Text(\"Hello, {self.name}\")
                Button(\"Clear\", on_click: (mut me) => me.name = \"\")
            }
        }
    }
}

fn main() {
    ui.run(App {})
}
";

/// `--target aarch64-apple-ios-sim` (or x86_64 on an Intel Mac): programs built with Xcode's
/// clang for the simulator, for iOS 16 and later, and run on it when `UNI_IOS_SIMULATOR` names
/// a booted device (`booted`, or its UDID): what iOS does not allow is an error there. On
/// a Mac without Xcode, and elsewhere, the test says so and passes. §19/target-ios
#[test]
fn ios_programs() {
    let has_sdk = Command::new("xcrun").args(["--sdk", "iphonesimulator", "--show-sdk-path"]).output().map(|o| o.status.success()).unwrap_or(false);
    if !has_sdk {
        skipped!("no Xcode with the iOS simulator's SDK (xcrun --sdk iphonesimulator)");
        return;
    }
    let dir = scratch("ios");
    std::fs::write(dir.join("fib.uni"), FIB).unwrap();
    std::fs::write(dir.join("ios.uni"), IOS_LIMITS).unwrap();
    let triple = if cfg!(target_arch = "x86_64") { "x86_64-apple-ios-sim" } else { "aarch64-apple-ios-sim" };
    let device = std::env::var("UNI_IOS_SIMULATOR").ok().filter(|d| !d.is_empty());
    let programs = [("fib", "6765\n".to_string()), ("ios", IOS_LIMITS_OUT.to_string())];
    for release in [false, true] {
        for (name, want) in &programs {
            let exe = dir.join(format!("{}-{}", name, if release { "release" } else { "debug" }));
            let src = format!("{}.uni", name);
            let mut args = vec!["build", "--target", triple, &src, "-o", exe.to_str().unwrap()];
            if release {
                args.push("--release");
            }
            let out = uni_in(&dir, &args);
            assert!(out.status.success(), "{} for {}: {}", name, triple, text(&out.stderr));
            let bytes = std::fs::read(&exe).unwrap();
            assert_eq!(macho_build_version(&bytes), Some((7, "16.0".to_string())), "{} is not for the iOS 16 simulator", exe.display());
            let Some(device) = &device else { continue };
            let ran = Command::new("xcrun").args(["simctl", "spawn", device]).arg(&exe).current_dir(&dir).output().unwrap();
            assert_eq!(text(&ran.stdout), *want, "{} on the simulator: {}", name, text(&ran.stderr));
        }
    }
    // A TLS client on the simulator, against a server on this Mac (which has OpenSSL for it).
    if let Some(device) = &device {
        std::fs::write(dir.join("tls_client.uni"), IOS_TLS_CLIENT).unwrap();
        std::fs::write(dir.join("tls_server.uni"), TLS_SERVER).unwrap();
        for f in ["cert.pem", "key.pem"] {
            std::fs::copy(root().join("compiler/tests/tls").join(f), dir.join(f)).unwrap();
        }
        let out = uni_in(&dir, &["build", "--target", triple, "tls_client.uni", "-o", "tls_client"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let out = uni_in(&dir, &["build", "tls_server.uni", "-o", "tls_server"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let mut server = Command::new(dir.join("tls_server")).current_dir(&dir).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        // Its port, on standard error, which is not held back as a pipe for standard output is.
        std::io::BufRead::read_line(&mut std::io::BufReader::new(server.stderr.as_mut().unwrap()), &mut line).unwrap();
        let ran = Command::new("xcrun")
            .args(["simctl", "spawn", device])
            .arg(dir.join("tls_client"))
            .env("SIMCTL_CHILD_PORT", line.trim())
            .env("SIMCTL_CHILD_CA", dir.join("cert.pem"))
            .output()
            .unwrap();
        let _ = server.kill();
        let _ = server.wait();
        assert_eq!(text(&ran.stdout), "hello over TLS\ncannot start TLS with elsewhere.test: hostname mismatch\n", "the TLS client on the simulator: {}", text(&ran.stderr));
    }
    // A device's build: for iOS itself, from the same SDK's clang.
    let out = uni_in(&dir, &["build", "--target", "aarch64-apple-ios", "fib.uni", "-o", "fib-device"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(macho_build_version(&std::fs::read(dir.join("fib-device")).unwrap()), Some((2, "16.0".to_string())));
    if device.is_none() {
        skipped!("{}: built, not run (set UNI_IOS_SIMULATOR to a booted simulator, such as `booted`)", triple);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the App Store asks of an iOS app's bundle: the icon in an asset catalogue, which Xcode's
/// `actool` makes, and the privacy manifest `[app.ios]` names. §19/target-ios
#[test]
fn ios_app_has_what_the_store_asks_for() {
    let has_sdk = Command::new("xcrun").args(["--sdk", "iphonesimulator", "--show-sdk-path"]).output().map(|o| o.status.success()).unwrap_or(false);
    if !has_sdk {
        skipped!("no Xcode with the iOS simulator's SDK (xcrun --sdk iphonesimulator)");
        return;
    }
    let dir = scratch("ios-store");
    std::fs::write(dir.join("main.uni"), FIB).unwrap();
    let manifest = "<plist version=\"1.0\"><dict><key>NSPrivacyTracking</key><false/></dict></plist>";
    std::fs::write(dir.join("privacy.plist"), manifest).unwrap();
    std::fs::copy(root().join("compiler/tests/app/icon-256.png"), dir.join("icon.png")).unwrap();
    std::fs::write(dir.join("uni.toml"), "[app]\nname = \"Fib\"\nicon = \"icon.png\"\n[app.ios]\nprivacy = \"privacy.plist\"\n").unwrap();
    let triple = if cfg!(target_arch = "x86_64") { "x86_64-apple-ios-sim" } else { "aarch64-apple-ios-sim" };
    let build = || uni_in(&dir, &["build", "--app", "--target", triple, "main.uni"]);
    let out = build();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let app = dir.join("Fib.app");
    assert_eq!(std::fs::read_to_string(app.join("PrivacyInfo.xcprivacy")).unwrap(), manifest);
    let info = Command::new("xcrun").args(["assetutil", "--info"]).arg(app.join("Assets.car")).output().unwrap();
    assert!(text(&info.stdout).contains("\"AppIcon\""), "{}\n{}", text(&out.stderr), text(&info.stdout));
    assert!(std::fs::read_to_string(app.join("Info.plist")).unwrap().contains("<key>CFBundleIconName</key>"));
    // Both go when the app no longer has them.
    std::fs::write(dir.join("uni.toml"), "[app]\nname = \"Fib\"\n").unwrap();
    let out = build();
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!app.join("PrivacyInfo.xcprivacy").exists() && !app.join("Assets.car").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What iOS lets a program do and not: zlib and SQLite from the SDK, no other process, and no
/// TLS yet.
const IOS_LIMITS: &str = "import compress
import net
import os
import process
import sqlite

@blocking
fn main(): Result<void> {
    print(os.TARGET)
    print(process.run_blocking(\"sh\", [\"-c\", \"exit 3\"]))
    print(String.from_utf8(compress.gzip_decode(compress.gzip(\"squeezed\".bytes().to_list())?)?)?)
    const db = sqlite.open_blocking(\":memory:\")?
    print(db.query_blocking(\"select 1 + 2 as n\")?[0].int(\"n\"))
    if const e = net.listen_tls(\"127.0.0.1\", 0, \"cert.pem\", \"key.pem\").err() {
        print(e.message)
    }
}
";

const IOS_LIMITS_OUT: &str = "ios
Err(Error { message: \"cannot run \\\"sh\\\": iOS does not let programs start processes\" })
squeezed
3
a TLS server is not available on iOS yet: it needs OpenSSL, which iOS does not have and does not let a program load (TLS clients use Network.framework)
";

/// A TLS client on iOS, through Network.framework: it connects to a server on this Mac (the
/// simulator shares its network) and checks the server's certificate against the file of
/// trusted certificates it is given, and refuses one for another name.
const IOS_TLS_CLIENT: &str = "import net
import os

async fn main(): Result<void> {
    const port = i64.parse(os.env(\"PORT\") ?? \"0\")?
    const ca = os.env(\"CA\") ?? \"\"
    const plain = (await net.connect(\"127.0.0.1\", port, 5000)?).with_timeout(5000)
    const conn = await net.start_tls(plain, \"localhost\", true, false, ca)?
    print(await conn.read_text()?)
    const other = (await net.connect(\"127.0.0.1\", port, 5000)?).with_timeout(5000)
    match await net.start_tls(other, \"elsewhere.test\", true, false, ca) {
        Ok(_) => print(\"elsewhere.test: accepted\"),
        Err(e) => print(e.message),
    }
}
";

/// The server the simulator's client reaches: twice, it shakes hands, says hello and closes.
const TLS_SERVER: &str = "import net

@blocking
fn main(): Result<void> {
    const l = net.listen_tls(\"127.0.0.1\", 0, \"cert.pem\", \"key.pem\")?
    eprint(l.port)
    for _ in 0..2 {
        if const c = l.accept_blocking(20000).ok() {
            _ = c.write_blocking(\"hello over TLS\")
            c.close()
        }
    }
}
";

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
        skipped!("no Android NDK (set ANDROID_NDK_HOME)");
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
        skipped!("nm is missing");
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
        skipped!("nm is missing");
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
        skipped!("mkfifo is missing");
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
        skipped!("Mac apps are made on macOS only");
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
        assert!(text(&out.stderr).contains("packages for macOS, iOS's simulator and Android so far"), "{}", text(&out.stderr));
        let _ = std::fs::remove_dir_all(&dir);
        skipped!("Mac apps are made on macOS only; that uni says so was checked");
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
        skipped!("Mac apps are signed on macOS only");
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
    // `hdiutil` says now and then that a new image is busy ("Resource busy", "Resource
    // temporarily unavailable") while the system looks at it, for ten seconds and more on a
    // busy machine; a later try works.
    let mut tries = 0;
    let verified = loop {
        let v = Command::new("hdiutil").args(["verify"]).arg(dir.join("hello.dmg")).output().unwrap();
        let said = text(&v.stderr);
        if v.status.success() || tries == 12 || !(said.contains("busy") || said.contains("temporarily unavailable")) {
            break v;
        }
        tries += 1;
        std::thread::sleep(std::time::Duration::from_secs(5));
    };
    assert!(verified.status.success(), "{}{}", text(&verified.stdout), text(&verified.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Android SDK's build tools and the NDK, from where `uni` looks for them, for checking
/// the APKs it makes. `None` where there are none.
fn android_tools() -> Option<(PathBuf, PathBuf)> {
    let ndk = ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK", "ANDROID_NDK_LATEST_HOME"].iter().filter_map(|v| std::env::var(v).ok()).find(|d| !d.is_empty()).map(PathBuf::from);
    let mut sdks: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(|v| std::env::var(v).ok()).filter(|d| !d.is_empty()).map(PathBuf::from).collect();
    if let Some(sdk) = ndk.as_ref().and_then(|n| n.parent()).filter(|p| p.ends_with("ndk")).and_then(|p| p.parent()) {
        sdks.push(sdk.to_path_buf());
    }
    let key = |p: &Path| p.file_name().unwrap().to_string_lossy().split(['.', '-']).map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let build_tools = sdks.iter().find_map(|s| std::fs::read_dir(s.join("build-tools")).ok().and_then(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.join("aapt2").is_file()).max_by_key(|p| key(p))))?;
    let ndk = ndk.or_else(|| sdks.iter().find_map(|s| std::fs::read_dir(s.join("ndk")).ok().and_then(|rd| rd.flatten().map(|e| e.path()).max_by_key(|p| key(p)))))?;
    Some((build_tools, ndk))
}

/// A zip file's entries, by name: whether each is compressed, and its bytes as stored.
fn zip_entries(zip: &[u8]) -> Vec<(String, bool, Vec<u8>)> {
    let u16_at = |at: usize| u16::from_le_bytes([zip[at], zip[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_le_bytes([zip[at], zip[at + 1], zip[at + 2], zip[at + 3]]) as usize;
    let end = (0..zip.len() - 21).rev().find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).expect("a zip file");
    let (count, mut at) = (u16_at(end + 10), u32_at(end + 16));
    let mut out = vec![];
    for _ in 0..count {
        let (method, size, n, x, c, local) = (u16_at(at + 10), u32_at(at + 20), u16_at(at + 28), u16_at(at + 30), u16_at(at + 32), u32_at(at + 42));
        let data_at = local + 30 + u16_at(local + 26) + u16_at(local + 28);
        out.push((text(&zip[at + 46..at + 46 + n]), method != 0, zip[data_at..data_at + size].to_vec()));
        at += 46 + n + x + c;
    }
    out
}

const ANDROID_APP: &str = "@experimental import assets
import os

fn main(): Result<void> {
    for k, a in os.args() {
        if k > 0 {
            print(\"arg: {a}\")
        }
    }
    print(assets.text(\"notes/hello.txt\")?.trim())
    print(\"done\")
}
";

/// Makes the project the Android tests build: an icon, an asset, arguments and a permission.
fn android_project(dir: &Path) -> PathBuf {
    android_project_of(dir, ANDROID_APP, "[\"--greet\", \"two words\"]")
}

/// The same project with another program and other `[app]` arguments.
fn android_project_of(dir: &Path, program: &str, args: &str) -> PathBuf {
    let p = dir.join("notes");
    std::fs::create_dir_all(p.join("assets/notes")).unwrap();
    std::fs::write(p.join("main.uni"), program).unwrap();
    std::fs::write(p.join("assets/notes/hello.txt"), "hello from an asset\n").unwrap();
    std::fs::copy(root().join("compiler/tests/app/icon.png"), p.join("icon.png")).unwrap();
    std::fs::write(p.join("uni.toml"), format!("[package]\nname = \"notes\"\nversion = \"1.2.3\"\n\n[app]\nname = \"Notes\"\nid = \"dev.example.notes\"\nicon = \"icon.png\"\nargs = {}\n\n[app.android]\npermissions = [\"INTERNET\"]\n", args)).unwrap();
    p
}

/// A program that runs until it is stopped, or panics, as its argument says.
const ANDROID_LIVE: &str = "import io
import os
@experimental import signal

fn main(): Result<void> {
    const mode = os.args()[1]
    if mode == \"panic\" {
        print(\"about to panic\")
        const xs: List<i64> = [1, 2]
        print(xs[mode.len])
    }
    const listener = signal.listen([signal.Signal.Terminate])?
    print(\"waiting\")
    io.write(\"half a line\")
    io.flush()
    const s = listener.receive_blocking()?
    print(\"stopped by {s}\")
}
";

/// A program with a window: the top half is a button that changes colour each time, the bottom
/// half red with a text field in its middle, and the window reaches the screen's edges. Tapped
/// twice, it has something for Back to close.
const ANDROID_WINDOW: &str = "@experimental import ui

struct App implements ui.Component {
    @state n: i64 = 0
    @state name: String = \"\"

    fn tapped(mut self) {
        self.n += 1
        print(\"tapped {self.n}\")
    }

    fn view(self): ui.View<App> {
        const keys: List<ui.KeyBinding<App>> = if self.n == 2 { [Key(\"escape\", (mut me) => me.close())] } else { [] }
        return Window(\"Notes\", safe_area: false, on_active: (mut me, on) => print(\"active {on}\")) {
            Column(grow: 1, on_key: keys) {
                Pressable(on_click: (mut me) => me.tapped(), label: \"Top\", grow: 1, background: if self.n % 2 == 0 { Hex(\"#0000ff\") } else { Hex(\"#00ff00\") })
                Column(grow: 1, align: Center, justify: Center, background: Hex(\"#ff0000\")) {
                    TextField(self.name, label: \"Name\", width: 200, on_change: (mut me, v) => me.typed(v))
                }
            }
        }
    }

    fn close(mut self) {
        self.n = 0
        print(\"closed\")
    }

    fn typed(mut self, own v: String) {
        print(\"name {v}\")
        self.name = v
    }
}

fn main() {
    ui.run(App {})
    print(\"the window closed\")
}
";

/// A `FrameView` of a hardware buffer, which a tap writes again: from red over green to blue over
/// red, and then to a smaller one of green over blue.
const ANDROID_SURFACE: &str = "@experimental import ui

extern fn picture_make(w: i32, h: i32): *void
extern fn picture_fill(buffer: *void, top: u32, bottom: u32)
extern fn picture_free(buffer: *void)

struct App implements ui.Component {
    @state n: i64 = 0
    @state screen: ui.Picture = ui.Picture {}
    @state buffer: i64 = 0

    fn tapped(mut self) {
        self.n += 1
        unsafe {
            if self.n != 2 {
                const was = self.buffer
                self.buffer = (if self.n == 1 { picture_make(300, 500) } else { picture_make(64, 32) }) as i64
                // The picture keeps the last one for as long as it shows it.
                if was != 0 {
                    picture_free(was as u64 as *void)
                }
            }
            const p = self.buffer as u64 as *void
            match self.n {
                1 => picture_fill(p, 0xff0000ff, 0xff00ff00)
                2 => picture_fill(p, 0xffff0000, 0xff0000ff)
                _ => picture_fill(p, 0xff00ff00, 0xffff0000)
            }
            self.screen = ui.surface_picture(p, frame: self.n as u64)
        }
        print(\"tapped {self.n}, {self.screen.width} by {self.screen.height}\")
    }

    fn view(self): ui.View<App> {
        return Window(\"Notes\", safe_area: false) {
            Pressable(on_click: (mut me) => me.tapped(), label: \"Screen\", grow: 1, background: Hex(\"#ffffff\")) {
                FrameView(self.screen, label: \"Screen\", grow: 1, fit: Fill)
            }
        }
    }
}

fn main() {
    ui.run(App {})
}
";

/// The C of `ANDROID_SURFACE`: hardware buffers, written by the processor.
const ANDROID_SURFACE_C: &str = "#include <android/hardware_buffer.h>

void *picture_make(int32_t w, int32_t h) {
    AHardwareBuffer_Desc d = {.width = (uint32_t)w, .height = (uint32_t)h, .layers = 1, .format = AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM, .usage = AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN | AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN};
    AHardwareBuffer *b = 0;
    return AHardwareBuffer_allocate(&d, &b) == 0 ? b : 0;
}

void picture_fill(void *buffer, uint32_t top, uint32_t bottom) {
    AHardwareBuffer_Desc d;
    AHardwareBuffer_describe(buffer, &d);
    void *at = 0;
    if (AHardwareBuffer_lock(buffer, AHARDWAREBUFFER_USAGE_CPU_WRITE_OFTEN, -1, 0, &at) != 0) return;
    for (uint32_t y = 0; y < d.height; y++) {
        for (uint32_t x = 0; x < d.width; x++) ((uint32_t *)at)[y * d.stride + x] = y < d.height / 2 ? top : bottom;
    }
    AHardwareBuffer_unlock(buffer, 0);
}

void picture_free(void *buffer) {
    AHardwareBuffer_release(buffer);
}
";

/// A window with what a phone's hand and fonts do: a face and a character of a script the bundled
/// fonts lack, a long list, and a password.
const ANDROID_HANDS: &str = "@experimental import ui

struct App implements ui.Component {
    @state secret: String = \"\"

    fn view(self): ui.View<App> {
        return Window(\"Notes\", on_active: (mut me, on) => print(\"active {on}\")) {
            Column(grow: 1, background: Hex(\"#ffffff\")) {
                Row(height: 100, gap: 60, justify: Center, align: Center) {
                    Text(\"\u{1f600}\", size: 64)
                    Text(\"\u{6f22}\", size: 64, color: Hex(\"#000000\"))
                }
                Scroll(grow: 1) {
                    for i in 0..200 {
                        Pressable(on_click: (mut me) => print(\"row {i}\"), label: \"Row {i}\", height: 40, background: if i % 2 == 0 { Hex(\"#0000ff\") } else { Hex(\"#00ff00\") })
                    }
                }
                TextField(self.secret, label: \"Secret\", kind: Password, on_change: (mut me, v) => me.typed(v))
            }
        }
    }

    fn typed(mut self, own v: String) {
        print(\"secret of {v.len}\")
        self.secret = v
    }
}

fn main() {
    ui.run(App {})
}
";

/// Two fields at the window's top and, under them, a place that two fingers pinch.
const ANDROID_EDIT: &str = "@experimental import ui

struct App implements ui.Component {
    @state one: String = \"\"
    @state two: String = \"\"

    fn view(self): ui.View<App> {
        return Window(\"Notes\") {
            Column(grow: 1, padding: 10, gap: 10, background: Hex(\"#ffffff\")) {
                TextField(self.one, label: \"One\", height: 60, on_change: (mut me, v) => me.first(v))
                TextField(self.two, label: \"Two\", height: 60, on_change: (mut me, v) => me.second(v))
                Column(grow: 1, background: Hex(\"#0000ff\")) {
                }.on_pinch((mut me, p) => print(\"pinch {p.phase} {(p.scale * 100) as i64}\"))
            }
        }
    }

    fn first(mut self, own v: String) {
        print(\"one <{v}>\")
        self.one = v
    }

    fn second(mut self, own v: String) {
        print(\"two <{v}>\")
        self.two = v
    }
}

fn main() {
    ui.run(App {})
}
";

/// A page with one of everything that TalkBack tells apart, a list longer than it, and a dialog.
const ANDROID_TALKBACK: &str = "@experimental import ui

struct App implements ui.Component {
    @state sound: bool = false
    @state loud: f64 = 5
    @state name: String = \"\"
    @state asks: bool = false

    fn view(self): ui.View<App> {
        return Window(\"Notes\") {
            Column(grow: 1, padding: 10, gap: 8, background: Hex(\"#ffffff\")) {
                Text(\"Settings\", heading: 1)
                Switch(self.sound, label: \"Sound\", on_toggle: (mut me) => me.toggled())
                Slider(self.loud, min: 0, max: 10, step: 1, label: \"Loudness\", on_change: (mut me, v) => me.set(v))
                TextField(self.name, label: \"Name\", placeholder: \"First and last\", on_change: (mut me, t) => me.typed(t))
                Scroll(height: 120) {
                    for k in 0..30 {
                        Pressable(on_click: (mut me) => print(\"row {k}\"), height: 40) {
                            Text(\"Row {k}\")
                        }
                    }
                }
                Button(\"Delete\", on_click: (mut me) => me.ask(true))
            }
            if self.asks {
                Dialog(\"Delete it?\", on_dismiss: (mut me) => me.ask(false)) {
                    Text(\"It is gone for good.\")
                    Button(\"Keep\", on_click: (mut me) => me.ask(false))
                }
            }
        }
    }

    fn toggled(mut self) {
        self.sound = !self.sound
        print(\"sound {self.sound}\")
    }

    fn set(mut self, v: f64) {
        self.loud = v
        print(\"loud {v}\")
    }

    fn typed(mut self, own t: String) {
        print(\"name {t}\")
        self.name = t
    }

    fn ask(mut self, on: bool) {
        self.asks = on
        print(\"asks {on}\")
    }
}

fn main() {
    ui.run(App {})
}
";

/// Two fields, and how large the person reads.
const ANDROID_MENU: &str = "@experimental import ui

struct App implements ui.Component {
    @state one: String = \"hello there\"
    @state two: String = \"\"

    fn view(self): ui.View<App> {
        return Window(\"Notes\", on_system: (mut me, s) => print(\"reads {(s.text_scale * 100) as i64} still {s.reduce_motion}\")) {
            Column(grow: 1, padding: 10, gap: 90, background: Hex(\"#ffffff\")) {
                Column(height: 60) {}
                TextField(self.one, label: \"One\", height: 60, on_change: (mut me, v) => me.first(v))
                TextField(self.two, label: \"Two\", height: 60, on_change: (mut me, v) => me.second(v))
            }
        }
    }

    fn first(mut self, own v: String) {
        print(\"one <{v}>\")
        self.one = v
    }

    fn second(mut self, own v: String) {
        print(\"two <{v}>\")
        self.two = v
    }
}

fn main() {
    ui.run(App {})
}
";

/// `uni build --app --target android`: an APK, checked with the Android SDK's own tools: its
/// manifest, icons, assets and library, aligned and signed. §19/app-android
#[test]
fn android_app() {
    let dir = scratch("android-app");
    let project = android_project(&dir);
    let Some((build_tools, ndk)) = android_tools() else {
        assert!(std::env::var("UNI_REQUIRE_ANDROID").is_err(), "UNI_REQUIRE_ANDROID is set and no Android SDK and NDK were found");
        skipped!("no Android SDK and NDK (set ANDROID_HOME and ANDROID_NDK_HOME)");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let build = |args: &[&str], env: &[(&str, &str)]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_uni"));
        cmd.arg("build").args(args).current_dir(&dir).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache")).env("ANDROID_USER_HOME", dir.join("android-home"));
        cmd.env_remove("UNI_ANDROID_KEYSTORE_PASSWORD").env_remove("UNI_ANDROID_KEY_PASSWORD");
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    };
    // What is wrong is said before anything is built.
    for (args, says) in [
        (vec!["notes", "--app", "--target", "android", "-o", "notes.zip"], "ends in `.apk`"),
        (vec!["notes", "--app", "--target", "android", "--sign", "-"], "`--sign` is for macOS apps"),
        (vec!["notes", "--app", "--target", "android", "--static"], "does not go with `--static`"),
    ] {
        let out = build(&args, &[]);
        assert_eq!(out.status.code(), Some(2), "{:?}: {}", args, text(&out.stderr));
        assert!(text(&out.stderr).contains(says), "{:?}: {}", args, text(&out.stderr));
    }
    let out = build(&["notes", "--app", "--target", "android", "-o", "dist/notes.apk"], &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("dist/notes.apk for Android 10 and later on arm64-v8a, signed with the debug key"), "{}", text(&out.stderr));
    assert!(dir.join("android-home/debug.keystore").is_file(), "the debug key was not made");
    let apk = dir.join("dist/notes.apk");
    let tool = |name: &str, args: &[&str]| {
        let out = Command::new(build_tools.join(name)).args(args).output().unwrap();
        assert!(out.status.success(), "{} {:?}: {}{}", name, args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let badging = tool("aapt2", &["dump", "badging", apk.to_str().unwrap()]);
    for want in [
        "package: name='dev.example.notes' versionCode='1002003' versionName='1.2.3'",
        "minSdkVersion:'29'",
        "uses-permission: name='android.permission.INTERNET'",
        "application-label:'Notes'",
        "application-icon-160:'res/mipmap-mdpi-v4/ic_launcher.png'",
        "application-icon-640:'res/mipmap-xxxhdpi-v4/ic_launcher.png'",
        "launchable-activity: name='android.app.NativeActivity'",
        "native-code: 'arm64-v8a'",
    ] {
        assert!(badging.contains(want), "no {:?} in\n{}", want, badging);
    }
    tool("zipalign", &["-c", "-P", "16", "4", apk.to_str().unwrap()]);
    let java = |args: &[&str]| {
        let out = Command::new("java").arg("-jar").arg(build_tools.join("lib/apksigner.jar")).args(args).output().unwrap();
        assert!(out.status.success(), "apksigner {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let verified = java(&["verify", "--verbose", "--print-certs", apk.to_str().unwrap()]);
    assert!(verified.contains("Verified using v3 scheme (APK Signature Scheme v3): true") && verified.contains("CN=Android Debug"), "{}", verified);
    let entries = zip_entries(&std::fs::read(&apk).unwrap());
    let entry = |name: &str| entries.iter().find(|e| e.0 == name).unwrap_or_else(|| panic!("no {} in {:?}", name, entries.iter().map(|e| &e.0).collect::<Vec<_>>()));
    assert_eq!(entry("assets/notes/hello.txt").2, b"hello from an asset\n");
    // The library is stored as it is, for Android to map from the APK.
    let (_, compressed, library) = entry("lib/arm64-v8a/libmain.so");
    assert!(!compressed);
    assert_eq!(&library[..4], b"\x7fELF");
    assert!(!library.windows(b"hello from an asset".len()).any(|w| w == b"hello from an asset"), "the asset is built into the library too");
    let readelf = ndk.join("toolchains/llvm/prebuilt").join(if cfg!(target_os = "macos") { "darwin-x86_64" } else { "linux-x86_64" }).join("bin/llvm-readelf");
    std::fs::write(dir.join("libmain.so"), library).unwrap();
    let syms = Command::new(&readelf).args(["--dyn-syms", "-d", "-l"]).arg(dir.join("libmain.so")).output().unwrap();
    let syms = text(&syms.stdout);
    assert!(syms.contains("ANativeActivity_onCreate") && syms.contains("[libandroid.so]") && syms.contains("[liblog.so]") && syms.contains("[libmain.so]"), "{}", syms);
    assert!(syms.lines().filter(|l| l.trim_start().starts_with("LOAD")).all(|l| l.trim_end().ends_with("0x4000")), "not aligned to 16 KB pages:\n{}", syms);
    // A release keystore, its password from the environment, and an adaptive icon.
    let keystore = dir.join("notes/release.jks");
    // Made for this keystore alone, which goes with it when the test ends, and given to keytool
    // and to `uni` as apksigner takes it: in the environment, not on a command line.
    let made_for_test = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos());
    let made = Command::new("keytool")
        .args(["-genkeypair", "-keystore", keystore.to_str().unwrap(), "-storepass:env", "UNI_ANDROID_KEYSTORE_PASSWORD", "-alias", "upload", "-keypass:env", "UNI_ANDROID_KEYSTORE_PASSWORD"])
        .args(["-keyalg", "RSA", "-keysize", "2048", "-validity", "365", "-dname", "CN=Notes Release"])
        .env("UNI_ANDROID_KEYSTORE_PASSWORD", &made_for_test)
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", text(&made.stderr));
    std::fs::write(
        project.join("uni.toml"),
        "[app]\nname = \"Notes\"\nid = \"dev.example.notes\"\nversion = \"2.0\"\n\n[app.android]\nversion_code = 40\nicon_foreground = \"icon.png\"\nicon_background = \"#1E1E2E\"\nkeystore = \"release.jks\"\nkey_alias = \"upload\"\n",
    )
    .unwrap();
    let out = build(&["notes", "--app", "--target", "x86_64-linux-android31", "--release"], &[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("needs its password in UNI_ANDROID_KEYSTORE_PASSWORD"), "{}", text(&out.stderr));
    let out = build(&["notes", "--app", "--target", "x86_64-linux-android31", "--release"], &[("UNI_ANDROID_KEYSTORE_PASSWORD", &made_for_test)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("Notes.apk for Android 12 and later on x86_64, signed with "), "{}", text(&out.stderr));
    let apk = dir.join("Notes.apk");
    let badging = tool("aapt2", &["dump", "badging", apk.to_str().unwrap()]);
    for want in ["versionCode='40' versionName='2.0'", "minSdkVersion:'31'", "native-code: 'x86_64'", "application-icon-160:'res/mipmap-anydpi-v26/ic_launcher.xml'"] {
        assert!(badging.contains(want), "no {:?} in\n{}", want, badging);
    }
    let verified = java(&["verify", "--print-certs", apk.to_str().unwrap()]);
    assert!(verified.contains("CN=Notes Release"), "{}", verified);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The APK of `android_app` installed and opened on a device or emulator, where its output
/// reaches the log: only where `UNI_ANDROID_DEVICE=1` says `adb` has one to use, as CI's
/// Android emulator job does. §19/app-android
#[test]
fn android_app_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-device");
    android_project(&dir);
    let abi = Command::new("adb").args(["shell", "getprop", "ro.product.cpu.abi"]).output().unwrap();
    let triple = if text(&abi.stdout).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    // An APK another test installed is signed with another debug key, and cannot be updated.
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    // The device's log from now on: what was in it before is left alone, and is not read.
    // `adb shell` gives the device's shell one line, which splits it again: the format is quoted.
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    let want = ["arg: --greet", "arg: two words", "hello from an asset", "done"];
    let started = std::time::Instant::now();
    let mut log = String::new();
    while started.elapsed() < std::time::Duration::from_secs(60) {
        log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
        if log.contains("done") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let lines: Vec<&str> = log.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("---------")).collect();
    assert_eq!(lines, want, "the app's log:\n{}", log);
    // The app's process ends with `main`.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let pid = Command::new("adb").args(["shell", "pidof", "dev.example.notes"]).output().unwrap();
    assert!(text(&pid.stdout).trim().is_empty(), "the app is still running: {}", text(&pid.stdout));
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Java of an app's own in its APK (`[app.android] code`, tests/app/android/Hello.java), which C of
/// the app's calls, and which calls it back. Only where `UNI_ANDROID_DEVICE=1`, as
/// `android_app_on_a_device`. §19/app-android
#[test]
fn android_code_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-code");
    let notes = android_project(&dir);
    std::fs::copy(root().join("compiler/tests/app/android/hello.dex"), notes.join("hello.dex")).unwrap();
    let table = std::fs::read_to_string(notes.join("uni.toml")).unwrap();
    std::fs::write(notes.join("uni.toml"), format!("{}code = \"hello.dex\"\nbackup = false\n\n[native.target.android]\nsources = [\"hello.c\"]\n", table)).unwrap();
    std::fs::write(
        notes.join("hello.c"),
        r#"#include <android/native_activity.h>
#include <string.h>

ANativeActivity *uni_android_app(void);

static jstring asked(JNIEnv *env, jclass c) {
    (void)c;
    return (*env)->NewStringUTF(env, "hello");
}

/// A TLS server for an app on the device to reach, run on this machine: it sends back what a
/// connection sends.
const TLS_ECHO: &str = "import io
import net

fn told(what: str) {
    print(what)
    io.flush()
}

// Sends back what each connection sends, until it has finished.
async fn answer(own l: net.Listener, own plain: net.Conn) {
    const c = match await l.handshake(plain) {
        Ok(c) => c,
        Err(e) => {
            told(\"refused: {e.message}\")
            return
        }
    }
    told(\"connected\")
    while true {
        const got = (await c.read()).ok() ?? return
        if got.len == 0 || (await c.write_bytes(got)).err() != None {
            break
        }
    }
    c.close()
}

async fn main(): Result<void> {
    const l = net.listen_tls(\"127.0.0.1\", 0, \"compiler/tests/tls/cert.pem\", \"compiler/tests/tls/key.pem\", alpn: \"two\")?
    told(\"port {l.port}\")
    while true {
        if const c = (await l.accept_plain()).ok() {
            answer(l.copy(), c).detach()
        }
    }
}
";

/// An app that reaches it, with each check of its certificate.
const ANDROID_TLS: &str = "@experimental import assets
import fs
import http
import net
import os

// What a connection to the test's server comes to: what it sent back, or why there was none.
async fn attempt(host: str, ca_file: str, text: str, verify: bool = true): Result<String> {
    const port = i64.parse(os.args()[1]).ok() ?? 0
    const plain = (await net.connect(os.args()[2], port, 5000)?).with_timeout(20000)
    match await net.start_tls(plain, host, verify: verify, ca_file: ca_file, alpn: \"one,two\") {
        Ok(c) => {
            const sending = send(c.copy(), text.copy())
            const back = await c.read_text()?
            await sending?
            const said = c.alpn()
            c.close()
            return \"{said} {back}\"
        }
        Err(e) => return \"no: {e.message}\",
    }
}

async fn send(own c: net.Conn, own text: String): Result<void> {
    await c.write(text)?
    c.finish_writing()
    return
}

// The certificate as a file, in the app's own folder.
@blocking
fn unpack(): Result<void> {
    return fs.write_text(\"cert.pem\", assets.text(\"notes/cert.pem\")?)
}

async fn main(): Result<void> {
    await spawn(() => unpack())?
    print(\"name: {await attempt(\"localhost\", \"cert.pem\", \"hi\")?}\")
    print(\"address: {await attempt(\"127.0.0.1\", \"cert.pem\", \"hi\")?}\")
    print(\"another name: {await attempt(\"example.com\", \"cert.pem\", \"hi\")?}\")
    print(\"another address: {await attempt(\"127.0.0.2\", \"cert.pem\", \"hi\")?}\")
    print(\"not trusted: {await attempt(\"localhost\", \"\", \"hi\")?}\")
    print(\"not checked: {await attempt(\"example.com\", \"\", \"hi\", verify: false)?}\")
    const big = \"0123456789abcdef\".repeat(200000)
    print(\"a lot: {(await attempt(\"localhost\", \"cert.pem\", big)?) == \"two {big}\"}\")
    var right = 0
    for i in 0..40 {
        if (await attempt(\"localhost\", \"cert.pem\", \"n{i}\")?) == \"two n{i}\" {
            right += 1
        }
    }
    print(\"one after another: {right}\")
    // A certificate the system trusts, where the device reaches the internet.
    match await http.get(\"https://github.com/robots.txt\") {
        Ok(r) => print(\"internet: {r.status}\"),
        Err(e) => print(\"internet: {e.message}\"),
    }
    print(\"done\")
}
";

/// A TLS client in an app, which is Java's (src/android/dev/uni/net/UniTls.java): the certificate
/// checked as OpenSSL checks it on other systems, the protocol agreed on, much sent both ways at
/// once, and one connection after another. The device reaches a server on this machine through
/// adb. Only where `UNI_ANDROID_DEVICE=1`, as `android_app_on_a_device`. §19/app-android-tls
#[test]
fn android_tls_on_a_device() {
    use std::io::BufRead;
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-tls");
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    std::fs::write(dir.join("server.uni"), TLS_ECHO).unwrap();
    let server = dir.join("server");
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", dir.join("server.uni").to_str().unwrap(), "-o", server.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let mut server = Command::new(&server).current_dir(root()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    let mut told = std::io::BufReader::new(server.stdout.take().unwrap());
    told.read_line(&mut line).unwrap();
    let port = line.trim().strip_prefix("port ").expect("the server's port").to_string();
    // An emulator has this machine's own address as 10.0.2.2; a phone reaches it through adb.
    let over = format!("tcp:{}", port);
    let emulator = adb(&["shell", "getprop", "ro.kernel.qemu"]).trim() == "1";
    if !emulator {
        adb(&["reverse", &over, &over]);
    }

    let project = android_project_of(&dir, ANDROID_TLS, &format!("[\"{}\", \"{}\"]", port, if emulator { "10.0.2.2" } else { "127.0.0.1" }));
    std::fs::copy(root().join("compiler/tests/tls/cert.pem"), project.join("assets/notes/cert.pem")).unwrap();
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    let started = std::time::Instant::now();
    let mut log = String::new();
    while started.elapsed() < std::time::Duration::from_secs(90) {
        log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
        if log.lines().any(|l| l.trim() == "done") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let _ = server.kill();
    let _ = server.wait();
    let mut served = String::new();
    let _ = std::io::Read::read_to_string(&mut told, &mut served);
    let _ = Command::new("adb").args(["reverse", "--remove", &over]).output();
    let lines: Vec<&str> = log.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with("---------")).collect();
    println!("{}", lines.join("\n"));
    let device = || adb(&["logcat", "-d", "-T", &since, "-v", "brief"]);
    let want = [
        "name: two hi",
        "address: two hi",
        "another name: no: cannot start TLS with example.com: hostname mismatch",
        "another address: no: cannot start TLS with 127.0.0.2: IP address mismatch",
        "not trusted: no: cannot start TLS with localhost: the certificate is not trusted: Trust anchor for certification path not found.",
        "not checked: two hi",
        "a lot: true",
        "one after another: 40",
    ];
    assert!(lines.len() == want.len() + 2 && lines[..want.len()] == want && lines[want.len() + 1] == "done", "the app said:\n{}\nthe server:\n{}\nand the device:\n{}", log, served, device());
    // The internet may be out of the device's reach, but what it reaches is trusted.
    let internet = lines[want.len()];
    assert!(internet.starts_with("internet: ") && !internet.contains("certificate"), "{}\n{}", internet, device());
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The pictures of `ui.surface_picture` on Android, hardware buffers: shown, and shown again when
/// they were written again or another takes their place. Only where `UNI_ANDROID_DEVICE=1`, as
/// `android_app_on_a_device`. §19/app-android-surface
#[test]
fn android_surface_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-surface");
    let notes = android_project_of(&dir, ANDROID_SURFACE, "[]");
    std::fs::write(notes.join("picture.c"), ANDROID_SURFACE_C).unwrap();
    let table = std::fs::read_to_string(notes.join("uni.toml")).unwrap();
    std::fs::write(notes.join("uni.toml"), format!("{}\n[native.target.android]\nsources = [\"picture.c\"]\nlibraries = [\"nativewindow\"]\n", table)).unwrap();
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    // The colours of two points of the screen, one in each half.
    let halves = || {
        let out = Command::new("adb").args(["exec-out", "screencap"]).output().unwrap().stdout;
        let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        let (w, h) = (word(0), word(4));
        let pixels = &out[out.len() - w * h * 4..];
        let at = |y: usize| {
            let p = &pixels[(y * w + w / 2) * 4..][..3];
            [p[0], p[1], p[2]]
        };
        (w, h, [at(h / 4), at(h * 3 / 4)])
    };
    let shows = |what: &str, want: [[u8; 3]; 2]| {
        let started = std::time::Instant::now();
        loop {
            let (w, h, got) = halves();
            if got.iter().flatten().zip(want.iter().flatten()).all(|(a, b)| a.abs_diff(*b) < 12) {
                if let Ok(to) = std::env::var("UNI_ANDROID_PICTURES") {
                    std::fs::create_dir_all(&to).unwrap();
                    let png = Command::new("adb").args(["exec-out", "screencap", "-p"]).output().unwrap().stdout;
                    std::fs::write(Path::new(&to).join(format!("surface-{}.png", what)), png).unwrap();
                }
                return (w, h);
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(30), "{}: the screen has {:?} where {:?} was wanted; the device said:\n{}", what, got, want, adb(&["logcat", "-d", "-T", &since, "-v", "brief"]));
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
    };
    const WHITE: [u8; 3] = [255; 3];
    const RED: [u8; 3] = [255, 0, 0];
    const GREEN: [u8; 3] = [0, 255, 0];
    const BLUE: [u8; 3] = [0, 0, 255];
    let (w, h) = shows("none", [WHITE, WHITE]);
    for (what, want) in [("first", [RED, GREEN]), ("written-again", [BLUE, RED]), ("another", [GREEN, BLUE])] {
        adb(&["shell", "input", "tap", &format!("{}", w / 2), &format!("{}", h / 4)]);
        shows(what, want);
    }
    let log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
    for line in ["tapped 1, 300 by 500", "tapped 2, 300 by 500", "tapped 3, 64 by 32"] {
        assert!(log.lines().any(|l| l.trim() == line), "no `{}` in:\n{}", line, log);
    }
}

/// A program's window on a device (std/native/ui_android.c, std/ui/host.android.uni): drawn to
/// the screen's edges, answering taps, keys and the on-screen keyboard, drawn again turned on its
/// side and after the app was away, and Back closing what is open before it leaves the app. The
/// pictures of the screen are kept in `UNI_ANDROID_PICTURES` where that is set. Only where
/// `UNI_ANDROID_DEVICE=1`, as `android_app_on_a_device`. §19/app-android-window
#[test]
fn android_window_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-window");
    android_project_of(&dir, ANDROID_WINDOW, "[]");
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    adb(&["shell", "settings", "put", "system", "accelerometer_rotation", "0"]);
    adb(&["shell", "settings", "put", "system", "user_rotation", "0"]);
    // The emulator counts as having a keyboard of its own.
    adb(&["shell", "settings", "put", "secure", "show_ime_with_hard_keyboard", "1"]);
    adb(&["shell", "setprop", "debug.uni.env", "UNI_UI_TRACE=1"]);
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    let all = || adb(&["logcat", "-d", "-T", &since, "-v", "brief"]);
    let said = |what: &str| {
        let started = std::time::Instant::now();
        loop {
            let log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
            if log.lines().any(|l| l.trim() == what) {
                return;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(30), "the app did not say `{}`; it said:\n{}\nand the device:\n{}", what, log, all());
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    };
    // The screen as letters, for a failure's message: a cell for each 16th of its width.
    let sketch = |w: usize, h: usize, pixels: &[u8]| {
        let cell = (w.max(h) / 40).max(1);
        let mut out = String::new();
        for y in (cell / 2..h).step_by(cell) {
            for x in (cell / 2..w).step_by(cell) {
                let p = &pixels[(y * w + x) * 4..][..3];
                let high = |v: u8| v > 127;
                out.push(match (high(p[0]), high(p[1]), high(p[2])) {
                    (false, false, false) => '.',
                    (true, false, false) => 'r',
                    (false, true, false) => 'g',
                    (false, false, true) => 'b',
                    (true, true, true) => 'W',
                    _ => '+',
                });
            }
            out.push('\n');
        }
        out
    };
    // The screen: its width, height, and the colour of a point of it, given in parts of both.
    let screen = || {
        let out = Command::new("adb").args(["exec-out", "screencap"]).output().unwrap().stdout;
        let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        let (w, h) = (word(0), word(4));
        let start = out.len() - w * h * 4;
        (w, h, out[start..].to_vec())
    };
    let keep = |name: &str| {
        if let Ok(to) = std::env::var("UNI_ANDROID_PICTURES") {
            std::fs::create_dir_all(&to).unwrap();
            let png = Command::new("adb").args(["exec-out", "screencap", "-p"]).output().unwrap().stdout;
            std::fs::write(Path::new(&to).join(format!("{}.png", name)), png).unwrap();
        }
    };
    let shows = |name: &str, wide: bool, points: &[(f64, f64, [u8; 3])]| {
        let started = std::time::Instant::now();
        loop {
            let (w, h, pixels) = screen();
            let found: Vec<[u8; 3]> = points.iter().map(|(x, y, _)| ((h as f64 * y) as usize * w + (w as f64 * x) as usize) * 4).map(|at| [pixels[at], pixels[at + 1], pixels[at + 2]]).collect();
            let near = |a: &[u8; 3], b: &[u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) < 12);
            if (w > h) == wide && found.iter().zip(points).all(|(f, (_, _, want))| near(f, want)) {
                keep(name);
                println!("{}, {} by {}:\n{}", name, w, h, sketch(w, h, &pixels));
                return (w, h);
            }
            if started.elapsed() > std::time::Duration::from_secs(30) {
                keep(&format!("{}-wrong", name));
                panic!("{}: the screen ({} by {}) has {:?} where {:?} was wanted:\n{}\nthe device said:\n{}", name, w, h, found, points, sketch(w, h, &pixels), all());
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    };
    const BLUE: [u8; 3] = [0, 0, 255];
    const GREEN: [u8; 3] = [0, 255, 0];
    const RED: [u8; 3] = [255, 0, 0];
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);

    // Drawn, under the system's bars too: the corners are the window's.
    let (w, h) = shows("upright", false, &[(0.5, 0.25, BLUE), (0.02, 0.1, BLUE), (0.02, 0.97, RED), (0.1, 0.6, RED)]);
    let tap = |x: f64, y: f64, w: usize, h: usize| adb(&["shell", "input", "tap", &format!("{}", (w as f64 * x) as i64), &format!("{}", (h as f64 * y) as i64)]);
    tap(0.5, 0.25, w, h);
    said("tapped 1");
    shows("tapped", false, &[(0.5, 0.25, GREEN), (0.1, 0.6, RED)]);

    // On its side, laid out again for the new size.
    adb(&["shell", "settings", "put", "system", "user_rotation", "1"]);
    let (sw, sh) = shows("sideways", true, &[(0.5, 0.25, GREEN), (0.1, 0.9, RED)]);
    tap(0.5, 0.25, sw, sh);
    said("tapped 2");
    shows("sideways-tapped", true, &[(0.5, 0.25, BLUE), (0.1, 0.9, RED)]);
    adb(&["shell", "settings", "put", "system", "user_rotation", "0"]);
    shows("upright-again", false, &[(0.5, 0.25, BLUE), (0.1, 0.6, RED)]);

    // Away and back: the same program, in a window of its own again.
    adb(&["shell", "input", "keyevent", "KEYCODE_HOME"]);
    said("active false");
    std::thread::sleep(std::time::Duration::from_secs(2));
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    shows("back", false, &[(0.5, 0.25, BLUE), (0.1, 0.6, RED)]);

    // Back closes what Escape closes, and then leaves the app.
    adb(&["shell", "input", "keyevent", "KEYCODE_BACK"]);
    said("closed");
    assert!(!adb(&["shell", "pidof", "dev.example.notes"]).trim().is_empty(), "Back left the app:\n{}", all());

    // A tap in the field brings Android's keyboard, which talks to the window's own view for it.
    tap(0.5, 0.75, w, h);
    let started = std::time::Instant::now();
    loop {
        let keyboards = adb(&["shell", "dumpsys", "input_method"]);
        if keyboards.contains("mInputShown=true") && keyboards.contains("dev.uni.ui.UniInput") {
            break;
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "the keyboard did not come up:\n{}\n{}", keyboards, all());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    // Keys as a keyboard of the phone's own sends them.
    adb(&["shell", "input", "text", "Ada"]);
    said("name Ada");
    adb(&["shell", "input", "keyevent", "KEYCODE_DEL"]);
    said("name Ad");
    // A letter of the on-screen keyboard, whichever is there: what it edits is the field's text,
    // after what the keys typed.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let (_, _, pixels) = screen();
    println!("with the keyboard:\n{}", sketch(w, h, &pixels));
    keep("keyboard");
    tap(0.5, 0.78, w, h);
    let started = std::time::Instant::now();
    loop {
        let log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
        if log.lines().any(|l| l.trim().strip_prefix("name Ad").is_some_and(|r| r.len() == 1 && r != "a")) {
            break;
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "the on-screen keyboard typed nothing:\n{}\n{}", log, all());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    keep("typed");

    let system = all();
    for bad in ["ANR in dev.example.notes", "FATAL EXCEPTION", "ui: "] {
        assert!(!system.contains(bad), "{}:\n{}", bad, system);
    }
    let started = std::time::Instant::now();
    while Command::new("adb").args(["shell", "pidof", "dev.example.notes"]).output().unwrap().stdout.iter().any(|b| b.is_ascii_digit()) {
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "the app is still running after Back:\n{}", all());
        adb(&["shell", "input", "keyevent", "KEYCODE_BACK"]);
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A flick scrolls on after the finger has left, the system's fonts draw what the bundled ones
/// lack, emoji in their colours, and a password is typed on the on-screen keyboard, with the window's
/// content kept above it. Only where `UNI_ANDROID_DEVICE=1`, as `android_app_on_a_device`.
/// §19/app-android-hands
#[test]
fn android_hands_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-hands");
    android_project_of(&dir, ANDROID_HANDS, "[]");
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    adb(&["shell", "settings", "put", "secure", "show_ime_with_hard_keyboard", "1"]);
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    let all = || adb(&["logcat", "-d", "-T", &since, "-v", "brief"]);
    // What the app said that starts with `what`, once there are more than `had` of them: the last.
    let said = |what: &str, had: usize| {
        let started = std::time::Instant::now();
        loop {
            let log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
            let found: Vec<String> = log.lines().filter_map(|l| l.trim().strip_prefix(what).map(|r| r.trim().to_string())).collect();
            if found.len() > had {
                return (found.len(), found.last().unwrap().clone());
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(30), "the app did not say `{}` again; it said:\n{}\nand the device:\n{}", what, log, all());
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    };
    let screen = || {
        let out = Command::new("adb").args(["exec-out", "screencap"]).output().unwrap().stdout;
        let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        let (w, h) = (word(0), word(4));
        let start = out.len() - w * h * 4;
        (w, h, out[start..].to_vec())
    };
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);

    // How many pixels of a part of the top are a smiling face's yellow, and how many dark.
    let count = |(w, h, pixels): &(usize, usize, Vec<u8>), from: f64, to: f64, is: fn(&[u8]) -> bool| {
        let mut n = 0;
        for y in h / 20..h / 5 {
            for x in (*w as f64 * from) as usize..(*w as f64 * to) as usize {
                if is(&pixels[(y * w + x) * 4..][..3]) {
                    n += 1;
                }
            }
        }
        n
    };
    let started = std::time::Instant::now();
    let (w, h) = loop {
        let s = screen();
        let yellow = count(&s, 0.0, 0.5, |p| p[0] > 200 && p[1] > 140 && p[2] < 120);
        let dark = count(&s, 0.5, 1.0, |p| p[0] < 100 && p[1] < 100 && p[2] < 100);
        if yellow > 300 && dark > 200 {
            println!("a face of {} yellow pixels and a character of {} dark ones, on {} by {}", yellow, dark, s.0, s.1);
            break (s.0, s.1);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "the face has {} yellow pixels and the character {} dark ones:\n{}", yellow, dark, all());
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    let at = |x: f64, y: f64| [format!("{}", (w as f64 * x) as i64), format!("{}", (h as f64 * y) as i64)];
    let tap = |x: f64, y: f64| {
        let [x, y] = at(x, y);
        adb(&["shell", "input", "tap", &x, &y]);
    };
    if let Ok(to) = std::env::var("UNI_ANDROID_PICTURES") {
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(Path::new(&to).join("fonts.png"), Command::new("adb").args(["exec-out", "screencap", "-p"]).output().unwrap().stdout).unwrap();
    }

    // A flick: the finger goes a quarter of the screen up, and the rows go on without it.
    tap(0.5, 0.5);
    let (had, row) = said("row ", 0);
    let first: i64 = row.parse().unwrap();
    let ([x, from], [_, to]) = (at(0.5, 0.65), at(0.5, 0.4));
    adb(&["shell", "input", "swipe", &x, &from, &x, &to, "80"]);
    std::thread::sleep(std::time::Duration::from_secs(4));
    tap(0.5, 0.5);
    let (_, row) = said("row ", had);
    let moved = row.parse::<i64>().unwrap() - first;
    let density: f64 = adb(&["shell", "wm", "density"]).split_whitespace().last().unwrap().parse::<f64>().unwrap() / 160.0;
    let finger = (h as f64 * 0.25 / density / 40.0).ceil() as i64;
    println!("a flick of {} rows moved {}", finger, moved);
    assert!(moved > finger + 2, "a flick of {} rows moved only {}:\n{}", finger, moved, all());

    // The password's field is at the bottom: the keyboard would cover it if it stayed there.
    tap(0.5, 0.97);
    let started = std::time::Instant::now();
    while !adb(&["shell", "dumpsys", "input_method"]).contains("mInputShown=true") {
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "the keyboard did not come up:\n{}", all());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    std::thread::sleep(std::time::Duration::from_secs(2));
    tap(0.5, 0.78);
    let (n, _) = said("secret of ", 0);
    tap(0.5, 0.78);
    let (_, len) = said("secret of ", n);
    assert_eq!(len, "2", "{}", all());
    // Rows are drawn to where the field is now, just over the keyboard; the field is white.
    let (_, _, pixels) = screen();
    let line: String = (0..40).map(|i| &pixels[((h * i / 40 + h / 80) * w + w / 2) * 4..][..3]).map(|p| if p[0] > 200 && p[1] > 200 { 'W' } else if p[2] > 200 { 'b' } else if p[1] > 200 { 'g' } else { '.' }).collect();
    println!("down the middle with the keyboard: {}", line);
    assert!(!line[27..].contains('b') && !line[27..].contains('g') && line[8..20].contains('b'), "the rows go under the keyboard: {}", line);
    for bad in ["ANR in dev.example.notes", "FATAL EXCEPTION", "ui: "] {
        assert!(!all().contains(bad), "{}:\n{}", bad, all());
    }
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two fingers pinch, the on-screen keyboard's letters are composed and a word it suggests takes
/// their place, and what is cut or copied in one field is pasted in another. Only where
/// `UNI_ANDROID_DEVICE=1`, as `android_app_on_a_device`. §19/app-android-hands
#[test]
fn android_edit_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-edit");
    android_project_of(&dir, ANDROID_EDIT, "[]");
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    adb(&["shell", "settings", "put", "secure", "show_ime_with_hard_keyboard", "1"]);
    // Android's own keyboard offers to suggest contacts' names where its suggestions go, until it may.
    let _ = Command::new("adb").args(["shell", "pm", "grant", "com.android.inputmethod.latin", "android.permission.READ_CONTACTS"]).output();
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    let all = || adb(&["logcat", "-d", "-T", &since, "-v", "brief"]);
    // What the app said that starts with `what`, in order.
    let told = |what: &str| -> Vec<String> { adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]).lines().filter_map(|l| l.trim().strip_prefix(what).map(|r| r.trim().to_string())).collect() };
    let wait = |what: &str, is: &dyn Fn(&[String]) -> bool| {
        let started = std::time::Instant::now();
        loop {
            let t = told(what);
            if is(&t) {
                return t;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(20), "the app said of `{}` only {:?}:\n{}", what, t, all());
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    };
    let pause = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
    // A script for Android's monkey, whose events have two fingers or keys held with others.
    let script = |lines: &str| {
        let at = dir.join("script.txt");
        std::fs::write(&at, format!("type= raw events\ncount= 1\nspeed= 1.0\nstart data >>\n{}\n", lines)).unwrap();
        adb(&["push", at.to_str().unwrap(), "/data/local/tmp/uni.txt"]);
        adb(&["shell", "monkey", "-p", "dev.example.notes", "-f", "/data/local/tmp/uni.txt", "1"])
    };
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    // Drawn once the place under the fields is blue.
    let started = std::time::Instant::now();
    loop {
        let out = Command::new("adb").args(["exec-out", "screencap"]).output().unwrap().stdout;
        let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        let (w, h) = (word(0), word(4));
        let pixel = &out[out.len() - w * h * 4 + (h * 6 / 10 * w + w / 2) * 4..][..3];
        if pixel[2] > 200 && pixel[0] < 60 && pixel[1] < 60 {
            break;
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "the window drew nothing:\n{}", all());
        pause(500);
    }
    pause(1000);
    let density = adb(&["shell", "wm", "density"]).split_whitespace().last().unwrap().parse::<f64>().unwrap() / 160.0;
    let size = adb(&["shell", "wm", "size"]);
    let (w, h) = size.split_whitespace().last().unwrap().split_once('x').map(|(w, h)| (w.parse::<f64>().unwrap(), h.parse::<f64>().unwrap())).unwrap();
    let tap = |x: f64, y: f64| {
        adb(&["shell", "input", "tap", &format!("{}", x as i64), &format!("{}", y as i64)]);
    };
    let keep = |name: &str| {
        if let Ok(to) = std::env::var("UNI_ANDROID_PICTURES") {
            std::fs::create_dir_all(&to).unwrap();
            std::fs::write(Path::new(&to).join(format!("{}.png", name)), Command::new("adb").args(["exec-out", "screencap", "-p"]).output().unwrap().stdout).unwrap();
        }
    };

    // Two fingers that start a tenth of the height apart and end three tenths apart.
    script(&format!("PinchZoom({x},{},{x},{},{x},{},{x},{},12)", h * 0.55, h * 0.45, h * 0.65, h * 0.75, x = w / 2.0));
    let pinched = wait("pinch ", &|t| t.last().is_some_and(|l| l.starts_with("Ended")));
    println!("pinched: {}", pinched.join(", "));
    let scale: f64 = pinched.last().unwrap().split_once(' ').unwrap().1.parse().unwrap();
    assert!(pinched[0].starts_with("Began") && (200.0..=310.0).contains(&scale), "{:?}", pinched);

    // The on-screen keyboard: its rows are found by tapping down a column of it, `t` in the
    // first row and `g` in the second, as the image's keyboard has no fixed height.
    let (one, two) = ((24.0 + 40.0) * density, (24.0 + 110.0) * density);
    tap(w / 2.0, one);
    let started = std::time::Instant::now();
    while !adb(&["shell", "dumpsys", "input_method"]).contains("mInputShown=true") {
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "the keyboard did not come up:\n{}", all());
        pause(500);
    }
    pause(2000);
    keep("suggestions-before");
    let mut rows: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    let mut y = h * 0.72;
    while y < h * 0.9 {
        let had = told("one ").len();
        tap(w * 0.48, y);
        pause(700);
        let t = told("one ");
        let typed = t.last().filter(|_| t.len() > had).map(|l| l.trim_end_matches('>').to_lowercase()).unwrap_or_default();
        println!("a tap at {:.3} of the height: {:?}", y / h, typed);
        if typed.ends_with('t') {
            rows[0].push(y);
        } else if typed.ends_with('g') {
            rows[1].push(y);
        } else if !rows[1].is_empty() {
            break;
        }
        y += 8.0 * density;
    }
    assert!(!rows[0].is_empty() && !rows[1].is_empty(), "no letters were found on the keyboard:\n{}", all());
    let middle = |r: &[f64]| (r[0] + r[r.len() - 1]) / 2.0;
    let (first, second) = (middle(&rows[0]), middle(&rows[1]));

    // All of it is selected and cut, with Ctrl held as on a keyboard of the phone's own.
    let held = |code: i64| format!("DispatchKey(0,0,0,{},0,4096,-1,0)\nDispatchKey(0,0,1,{},0,4096,-1,0)", code, code);
    script(&held(29));
    pause(500);
    let found = wait("one ", &|t| !t.is_empty()).last().unwrap().clone();
    adb(&["shell", "input", "keyevent", "277"]);
    wait("one ", &|t| t.last().is_some_and(|l| l == "<>"));
    tap(w / 2.0, two);
    pause(1000);
    adb(&["shell", "input", "keyevent", "279"]);
    wait("two ", &|t| t.last() == Some(&found));

    // Two letters, and the middle one of the words the keyboard suggests for them.
    tap(w / 2.0, one);
    pause(1500);
    tap(w * 0.48, first);
    pause(700);
    tap(w * 0.6, second);
    wait("one ", &|t| t.last().is_some_and(|l| l.to_lowercase() == "<th>"));
    pause(1500);
    keep("suggestions");
    tap(w / 2.0, first - (second - first) * 1.1);
    let word = wait("one ", &|t| t.last().is_some_and(|l| l.len() > 4 && l.to_lowercase().starts_with("<th"))).last().unwrap().clone();
    println!("the keyboard's word for th: {}", word);

    // Copied, and pasted after what is in the other field.
    script(&held(29));
    pause(500);
    adb(&["shell", "input", "keyevent", "278"]);
    pause(500);
    tap(w / 2.0, two);
    pause(1000);
    script(&held(29));
    pause(500);
    adb(&["shell", "input", "keyevent", "279"]);
    wait("two ", &|t| t.last() == Some(&word));
    keep("pasted");
    for bad in ["ANR in dev.example.notes", "FATAL EXCEPTION", "ui: "] {
        assert!(!all().contains(bad), "{}:\n{}", bad, all());
    }
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a screen reader hears of a window on Android and can do in it, asked by another that listens
/// as TalkBack does (tests/app/android/Reader.java). Only where `UNI_ANDROID_DEVICE=1`, as
/// `android_app_on_a_device`. §19/app-android-talkback
#[test]
fn android_talkback_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-talkback");
    android_project_of(&dir, ANDROID_TALKBACK, "[]");
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    adb(&["push", root().join("compiler/tests/app/android/reader.dex").to_str().unwrap(), "/data/local/tmp/reader.dex"]);
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    let log = || adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
    let read = |steps: &[&str]| {
        let quoted: Vec<String> = steps.iter().map(|s| format!("'{}'", s)).collect();
        let out = Command::new("adb").args(["shell", &format!("CLASSPATH=/data/local/tmp/reader.dex app_process / Reader {} 2>&1", quoted.join(" "))]).output().unwrap();
        let said = text(&out.stdout);
        println!("{}", said);
        assert!(said.lines().any(|l| l.trim() == "DONE"), "{:?} went wrong; the app said:\n{}\nand the device:\n{}", steps, log(), adb(&["logcat", "-d", "-T", &since, "-v", "brief"]));
        said
    };
    let has = |tree: &str, lines: &[&str]| {
        for want in lines {
            assert!(tree.lines().any(|l| l.starts_with(&format!("| {}", want))), "no `{}` in:\n{}", want, tree);
        }
    };

    // Everything there is, each as what it is; the row that is scrolled out of sight too.
    let tree = read(&["wait=Settings", "tree"]);
    has(
        &tree,
        &[
            "TextView \"Settings\" heading",
            "Switch \"Sound\" off presses",
            "SeekBar \"Loudness, 5\"",
            "EditText \"Name, First and last\" = \"\" presses",
            "TextView \"Row 0\" presses",
            "TextView \"Row 29\" presses",
            "Button \"Delete\" presses",
        ],
    );
    assert!(!tree.contains("\"Notes\""), "a title that nobody sees is read:\n{}", tree);

    // Worked by what is asked of an element, not by touch.
    let tree = read(&["press=Sound", "more=Loudness", "at=Row 20", "press=Row 20", "tree", "heard=TYPE_VIEW_ACCESSIBILITY_FOCUSED"]);
    has(&tree, &["Switch \"Sound\" on", "SeekBar \"Loudness, 6\""]);
    assert!(tree.lines().any(|l| l.starts_with("| TextView \"Row 20\" presses here")), "TalkBack is not at the row it went to:\n{}", tree);
    assert!(tree.lines().any(|l| l.starts_with("heard TYPE_VIEW_ACCESSIBILITY_FOCUSED")), "{}", tree);
    for line in ["sound true", "loud 6.0", "row 20"] {
        assert!(log().lines().any(|l| l.trim() == line), "the app did not say `{}`:\n{}", line, log());
    }

    // Where it is said to be is where a finger finds it.
    let at = read(&["tap=Row 20"]);
    let at: Vec<&str> = at.lines().find_map(|l| l.strip_prefix("at ")).unwrap().split_whitespace().collect();
    let before = log().lines().filter(|l| l.trim() == "row 20").count();
    adb(&["shell", "input", "tap", at[0], at[1]]);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(log().lines().filter(|l| l.trim() == "row 20").count(), before + 1, "a tap at {:?} missed the row:\n{}", at, log());

    // A dialog is all there is while it is open.
    let tree = read(&["press=Delete", "wait=Keep", "tree", "heard=TYPE_WINDOW_STATE_CHANGED"]);
    has(&tree, &["TextView \"It is gone for good.\"", "Button \"Keep\" presses"]);
    assert!(!tree.contains("\"Sound\""), "what the dialog covers is read:\n{}", tree);
    assert!(tree.lines().any(|l| l.starts_with("heard TYPE_WINDOW_STATE_CHANGED") && l.contains("Delete it?")), "the dialog was not said:\n{}", tree);
    has(&read(&["press=Keep", "wait=Sound", "tree"]), &["Button \"Delete\" presses"]);

    // A field takes the focus, and what is typed there is read.
    read(&["press=Name", "wait=Name"]);
    adb(&["shell", "input", "text", "Ana"]);
    has(&read(&["tree"]), &["EditText \"Name, First and last\" = \"Ana\" presses focused"]);
}

/// A finger held on a field's text brings Android's toolbar for editing, whose buttons select, cut
/// and paste, and a program hears how large the person reads and whether what moves is to keep
/// still. Only where `UNI_ANDROID_DEVICE=1`, as `android_app_on_a_device`.
/// §19/app-android-editing
#[test]
fn android_menu_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-menu");
    android_project_of(&dir, ANDROID_MENU, "[]");
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let triple = if adb(&["shell", "getprop", "ro.product.cpu.abi"]).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
    adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
    let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
    let all = || adb(&["logcat", "-d", "-T", &since, "-v", "brief"]);
    let wait = |what: &str| {
        let started = std::time::Instant::now();
        loop {
            let log = adb(&["logcat", "-d", "-T", &since, "-v", "raw", "-s", "Notes:*"]);
            if log.lines().any(|l| l.trim() == what) {
                return;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(20), "the app did not say `{}`; it said:\n{}\nand the device:\n{}", what, log, all());
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    };
    let pause = |ms: u64| std::thread::sleep(std::time::Duration::from_millis(ms));
    let density = adb(&["shell", "wm", "density"]).split_whitespace().last().unwrap().parse::<f64>().unwrap() / 160.0;
    let screen = || {
        let out = Command::new("adb").args(["exec-out", "screencap"]).output().unwrap().stdout;
        let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        let (w, h) = (word(0), word(4));
        (w, out[out.len() - w * h * 4..].to_vec())
    };
    // Presses in the toolbar, which Android draws in a window of its own: it is what came between two
    // heights of the screen, `plain` before. `at` says where across it, from its left edge (0) to its
    // right one (1), and `pixels` how much further.
    let press = |plain: &(usize, Vec<u8>), from: f64, to: f64, at: f64, further: f64| {
        let started = std::time::Instant::now();
        loop {
            pause(1000);
            let (w, now) = screen();
            let rows = (from * density) as usize..(to * density) as usize;
            let differs = |x: usize, y: usize| (0..3).any(|c| now[(y * w + x) * 4 + c].abs_diff(plain.1[(y * w + x) * 4 + c]) > 60);
            let (mut left, mut right, mut top, mut bottom) = (w, 0, usize::MAX, 0);
            for y in rows.clone() {
                for x in 0..w {
                    if differs(x, y) {
                        (left, right, top, bottom) = (left.min(x), right.max(x), top.min(y), bottom.max(y));
                    }
                }
            }
            if right > left + (20.0 * density) as usize && bottom > top {
                for y in (rows.start..rows.end).step_by((4.0 * density) as usize) {
                    println!("{}", (0..w).step_by((4.0 * density) as usize).map(|x| if (0..(4.0 * density) as usize).any(|i| (0..(4.0 * density) as usize).any(|j| differs((x + i).min(w - 1), y + j))) { '#' } else { '.' }).collect::<String>());
                }
                let x = left as f64 + (right - left) as f64 * at + further * density;
                println!("the toolbar's words are from {} to {} across, {} to {} down; pressed at {}", left, right, top, bottom, x);
                adb(&["shell", "input", "tap", &(x as i64).to_string(), &((top + bottom) / 2).to_string()]);
                return;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(20), "no toolbar came:\n{}", all());
        }
    };
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    wait("reads 100 still false");
    pause(1500);
    // The fields begin 24 + 10 + 60 + 90 and 150 more down.
    let hold = |y: f64| {
        let (x, y) = (format!("{}", (40.0 * density) as i64), format!("{}", (y * density) as i64));
        adb(&["shell", "input", "swipe", &x, &y, &x, &y, "900"]);
    };
    // Above the first field there is nothing but the toolbar, then, and over the second only what was
    // drawn before. The last word is Select all, then the first is Cut, and at last there is only Paste.
    let plain = screen();
    hold(184.0 + 30.0);
    press(&plain, 30.0, 180.0, 1.0, -6.0);
    press(&plain, 30.0, 180.0, 0.0, 6.0);
    wait("one <>");
    let plain = screen();
    hold(334.0 + 30.0);
    press(&plain, 250.0, 330.0, 0.5, 0.0);
    wait("two <hello there>");
    if let Ok(to) = std::env::var("UNI_ANDROID_PICTURES") {
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(Path::new(&to).join("menu.png"), Command::new("adb").args(["exec-out", "screencap", "-p"]).output().unwrap().stdout).unwrap();
    }

    let set = |space: &str, name: &str, value: &str| {
        adb(&["shell", "settings", "put", space, name, value]);
    };
    set("system", "font_scale", "1.3");
    wait("reads 130 still false");
    set("global", "animator_duration_scale", "0");
    // Android tells an app of that one when it comes back.
    adb(&["shell", "input", "keyevent", "KEYCODE_HOME"]);
    pause(1500);
    adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
    wait("reads 130 still true");
    set("system", "font_scale", "1.0");
    set("global", "animator_duration_scale", "1");
    for bad in ["ANR in dev.example.notes", "FATAL EXCEPTION", "ui: "] {
        assert!(!all().contains(bad), "{}:\n{}", bad, all());
    }
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What an app does on a device while its program runs: it answers touch (Android calls an app
/// that leaves input unanswered for five seconds not responding), Back stops the program with
/// SIGTERM, and a panic ends the app with its message in the log, without Android opening it
/// again. Only where `UNI_ANDROID_DEVICE=1`, as `android_app_on_a_device`. §19/app-android
#[test]
fn android_app_lives_on_a_device() {
    if std::env::var("UNI_ANDROID_DEVICE").map(|v| v != "1").unwrap_or(true) {
        skipped!("no device (UNI_ANDROID_DEVICE=1 says adb has one)");
        return;
    }
    let dir = scratch("android-live");
    let abi = Command::new("adb").args(["shell", "getprop", "ro.product.cpu.abi"]).output().unwrap();
    let triple = if text(&abi.stdout).trim() == "x86_64" { "x86_64-linux-android" } else { "aarch64-linux-android" };
    let adb = |args: &[&str]| {
        let out = Command::new("adb").args(args).output().unwrap();
        assert!(out.status.success(), "adb {:?}: {}{}", args, text(&out.stdout), text(&out.stderr));
        text(&out.stdout)
    };
    let pid = || text(&Command::new("adb").args(["shell", "pidof", "dev.example.notes"]).output().unwrap().stdout).trim().to_string();
    // Installs the program with `mode` as its argument, opens it, and gives back the time the log
    // is read from.
    let open = |mode: &str| {
        let _ = std::fs::remove_dir_all(dir.join("notes"));
        android_project_of(&dir, ANDROID_LIVE, &format!("[\"{}\"]", mode));
        let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "notes", "--app", "--target", triple]).current_dir(&dir).env("ANDROID_USER_HOME", dir.join("android-home")).output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        let _ = Command::new("adb").args(["uninstall", "dev.example.notes"]).output();
        adb(&["install", "-r", dir.join("Notes.apk").to_str().unwrap()]);
        let since = adb(&["shell", "date '+%m-%d %H:%M:%S.000'"]).trim().to_string();
        adb(&["shell", "am", "start", "-W", "-n", "dev.example.notes/android.app.NativeActivity"]);
        since
    };
    // The app's log once it holds `last`, as lines.
    let log_until = |since: &str, last: &str| {
        let started = std::time::Instant::now();
        let mut log = String::new();
        while started.elapsed() < std::time::Duration::from_secs(60) {
            log = adb(&["logcat", "-d", "-T", since, "-v", "raw", "-s", "Notes:*"]);
            if log.contains(last) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        log.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with("---------")).collect::<Vec<_>>()
    };
    let gone = |what: &str| {
        let started = std::time::Instant::now();
        while !pid().is_empty() && started.elapsed() < std::time::Duration::from_secs(15) {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        assert!(pid().is_empty(), "the app is still running after {}", what);
    };

    // Everything the device logged since `since`, for a failure's message.
    let device_log = |since: &str| adb(&["logcat", "-d", "-T", since, "-v", "brief"]);
    let since = open("wait");
    assert_eq!(log_until(&since, "half a line"), ["waiting", "half a line"], "{}", device_log(&since));
    // Touch twice (Android finds an app not responding when an event waits on one it has not
    // answered), then wait longer than Android does for an answer. Not a volume key: its panel
    // would take the Back pressed next.
    adb(&["shell", "input", "tap", "200", "300"]);
    std::thread::sleep(std::time::Duration::from_secs(1));
    adb(&["shell", "input", "tap", "220", "320"]);
    std::thread::sleep(std::time::Duration::from_secs(8));
    let system = adb(&["logcat", "-d", "-T", &since]);
    assert!(!system.contains("ANR in dev.example.notes"), "Android found the app not responding:\n{}", system);
    assert!(!pid().is_empty(), "the app ended before Back:\n{}", device_log(&since));
    adb(&["shell", "input", "keyevent", "KEYCODE_BACK"]);
    let lines = log_until(&since, "stopped by");
    assert_eq!(lines, ["waiting", "half a line", "stopped by SIGTERM"], "{}", device_log(&since));
    gone("Back");

    let since = open("panic");
    let lines = log_until(&since, "out of bounds");
    assert_eq!(lines.first().map(|l| l.as_str()), Some("about to panic"), "{:?}", lines);
    assert!(lines.iter().any(|l| l.starts_with("panic: index 5 is out of bounds for length 2")), "the panic is not in the log: {:?}\n{}", lines, device_log(&since));
    gone("a panic");
    // Android does not take the ending for a crash and open the app again.
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert!(pid().is_empty(), "Android opened the app again after it ended");
    let _ = adb(&["uninstall", "dev.example.notes"]);
    let _ = std::fs::remove_dir_all(&dir);
}
