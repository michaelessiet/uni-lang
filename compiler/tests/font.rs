//! `std font` beyond the programs in `programs/std_font_*.uni` (which `examples.rs` runs, in
//! debug and under the sanitizers with gcc and clang): the vendored HarfBuzz and FreeType
//! built for another machine, and the builds that cannot have them. A test whose toolchain is
//! missing says so and passes.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn uni(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_uni"));
    cmd.args(args).current_dir(root()).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache")).env_remove("UNI_CC").env_remove("UNI_CXX").env_remove("UNI_CFLAGS");
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().expect("run uni")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

fn on_path(tool: &str) -> bool {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file())).unwrap_or(false)
}

// §12.1/native-std §12.1/native-compile: the font module for aarch64, through the cross gcc
// and g++, shapes and renders exactly as it does here.
#[test]
fn font_cross_build() {
    let cross = on_path("aarch64-linux-gnu-gcc") && on_path("aarch64-linux-gnu-g++");
    if !on_path("zig") && !cross {
        skipped!("no C and C++ compilers for aarch64-linux-gnu (zig, or aarch64-linux-gnu-gcc and -g++)");
        return;
    }
    let dir = root().join("compiler/target/font-test");
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["std_font_shape", "std_font_render"] {
        let exe = dir.join(format!("{}-aarch64", name));
        let src = format!("compiler/tests/programs/{}.uni", name);
        let out = uni(&["build", "--release", "--target", "aarch64-linux-gnu", &src, "-o", exe.to_str().unwrap()], &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        let bytes = std::fs::read(&exe).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[18], bytes[19]]), 183, "not an aarch64 executable");
        let sysroot = Path::new("/usr/aarch64-linux-gnu");
        if on_path("qemu-aarch64") && sysroot.is_dir() {
            let ran = Command::new("qemu-aarch64").arg("-L").arg(sysroot).arg(&exe).current_dir(root()).output().unwrap();
            let want = std::fs::read_to_string(root().join(format!("compiler/tests/programs/{}.out", name))).unwrap();
            assert_eq!(text(&ran.stdout), want, "{}", text(&ran.stderr));
        } else {
            skipped!("qemu-aarch64 is missing; {} was built but not run", exe.display());
        }
    }
}

// §12.1/native-std: a static build with musl-gcc, which has no C++ compiler, says what to
// install for HarfBuzz.
#[test]
fn font_static_needs_a_cxx_compiler() {
    if !cfg!(target_os = "linux") || !on_path("musl-gcc") || on_path("zig") {
        skipped!("this needs Linux with musl-gcc and without zig");
        return;
    }
    let out = uni(&["build", "--static", "compiler/tests/programs/std_font_shape.uni", "-o", "/dev/null"], &[]);
    let err = text(&out.stderr);
    assert!(!out.status.success() && err.contains("std font lists C++ sources") && err.contains("install zig"), "{}", err);
}

// §12.1/native-std: without its vendored sources, the module says where it looked.
#[test]
fn font_without_vendored_sources() {
    let out = uni(&["run", "compiler/tests/programs/std_font_shape.uni"], &[("UNI_THIRD_PARTY", "/nonexistent")]);
    let err = text(&out.stderr);
    assert!(!out.status.success() && err.contains("UNI_THIRD_PARTY is /nonexistent"), "{}", err);
}
