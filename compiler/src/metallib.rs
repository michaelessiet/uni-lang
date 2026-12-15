//! The renderer's shaders compiled into a Metal library when a program that draws with `ui` is
//! built for macOS, so that opening a GPU device loads them rather than compiling their
//! Metal Shading Language (docs/std/ui.md, "The GPU renderer").
//!
//! The library is compiled with Xcode's `metal` and `metallib` tools (through `xcrun`), from
//! the MSL that `compiler/std/ui/shaders/build.py` writes, and handed to the build as a C
//! source that holds its bytes (`uni_gpu_metallib`, which `compiler/std/ui/metal.uni` loads).
//! It is kept in the build cache under a hash of the shaders and the options they are compiled
//! with, so it is compiled once. Without the Metal toolchain (a separate download since
//! Xcode 26: `xcodebuild -downloadComponent MetalToolchain`) the source says there is no
//! library, and the program compiles each shader when it first needs it, as before.
//! `UNI_BUILD_LOG=1` says which.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::{cache, ui};

/// The MSL of each stage, in the order of build.py's STAGES.
const SOURCES: &[(&str, &str)] = &[
    ("quad.vert", include_str!("../std/ui/shaders/msl/quad.vert.metal")),
    ("quad.frag", include_str!("../std/ui/shaders/msl/quad.frag.metal")),
    ("shadow.vert", include_str!("../std/ui/shaders/msl/shadow.vert.metal")),
    ("shadow.frag", include_str!("../std/ui/shaders/msl/shadow.frag.metal")),
    ("underline.vert", include_str!("../std/ui/shaders/msl/underline.vert.metal")),
    ("underline.frag", include_str!("../std/ui/shaders/msl/underline.frag.metal")),
    ("mono.vert", include_str!("../std/ui/shaders/msl/mono.vert.metal")),
    ("mono.frag", include_str!("../std/ui/shaders/msl/mono.frag.metal")),
    ("poly.vert", include_str!("../std/ui/shaders/msl/poly.vert.metal")),
    ("poly.frag", include_str!("../std/ui/shaders/msl/poly.frag.metal")),
    ("path.vert", include_str!("../std/ui/shaders/msl/path.vert.metal")),
    ("path.frag", include_str!("../std/ui/shaders/msl/path.frag.metal")),
    ("gradient.vert", include_str!("../std/ui/shaders/msl/gradient.vert.metal")),
    ("gradient.frag", include_str!("../std/ui/shaders/msl/gradient.frag.metal")),
    ("rect.vert", include_str!("../std/ui/shaders/msl/rect.vert.metal")),
    ("copy.frag", include_str!("../std/ui/shaders/msl/copy.frag.metal")),
    ("blur.frag", include_str!("../std/ui/shaders/msl/blur.frag.metal")),
    ("layer.frag", include_str!("../std/ui/shaders/msl/layer.frag.metal")),
    ("backdrop.frag", include_str!("../std/ui/shaders/msl/backdrop.frag.metal")),
];

/// The options each stage is compiled with: the language version build.py translates to
/// (`--msl-version 20100`), and the oldest macOS Uni's programs run on, as `uni` itself
/// (release.yml's MACOSX_DEPLOYMENT_TARGET). Metal's run-time compiler, which this replaces,
/// has fast math on, as `metal` does by default.
const OPTIONS: &[&str] = &["-std=macos-metal2.1", "-mmacosx-version-min=11.0"];

/// The source for a program that holds no library: on systems other than Apple's gpu.c has
/// these functions itself.
const NONE: &str = "/* No Metal library: the renderer compiles its shaders from their source (gpu_msl.h) when a
 * device opens. Written by `uni build` (compiler/src/metallib.rs). */
#include <stddef.h>

void *uni_gpu_metallib(void) { return NULL; }
void uni_gpu_metallib_free(void *data) { (void)data; }
";

fn log(text: &str) {
    if std::env::var("UNI_BUILD_LOG").map(|v| !v.is_empty() && v != "0").unwrap_or(false) {
        eprintln!("build: {}", text);
    }
}

/// The folder the sources are written to: the build cache's native folder, or one of the
/// temporary directory without a cache.
fn folder() -> PathBuf {
    if cache::enabled() {
        cache::native_dir()
    } else {
        std::env::temp_dir().join("uni-std-native")
    }
}

/// Writes `text` to `path` unless it is there, through a file of this process's, so that
/// builds running at once never read half a file.
fn write_once(path: &Path, text: &str) -> Result<(), String> {
    if path.is_file() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {}", dir.display(), e))?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("cannot write {}: {}", path.display(), e))
}

/// The C source that gives `std ui.gpu` its Metal library on system `os`: the library compiled
/// for macOS, or a source that holds none where it cannot be (another of Apple's systems, or
/// no Metal toolchain). `None` on systems that are not Apple's, where gpu.c says there is none.
pub fn source(os: &str) -> Result<Option<PathBuf>, String> {
    if os != "macos" && os != "ios" {
        return Ok(None);
    }
    let dir = folder();
    let none = dir.join("metallib-none.c");
    if os != "macos" || !cfg!(target_os = "macos") {
        write_once(&none, NONE)?;
        return Ok(Some(none));
    }
    let mut parts: Vec<&str> = vec!["uni-metallib-1"];
    parts.extend(OPTIONS);
    for (name, text) in SOURCES {
        parts.push(name);
        parts.push(text);
    }
    let key = cache::hash(&parts);
    let path = dir.join(format!("metallib-{}.c", &key[..16]));
    if path.is_file() {
        log("reused the Metal library of the shaders");
        if let Ok(f) = std::fs::File::options().write(true).open(&path) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        return Ok(Some(path));
    }
    let started = Instant::now();
    match compile(&dir, &key) {
        Ok(bytes) => {
            write_once(&path, &c_source(&bytes))?;
            log(&format!("compiled the shaders into a Metal library of {} bytes in {}", bytes.len(), ui::duration(started.elapsed())));
            Ok(Some(path))
        }
        Err(why) => {
            log(&format!("the shaders are compiled when the program runs: {}", why));
            write_once(&none, NONE)?;
            Ok(Some(none))
        }
    }
}

/// Compiles every stage with `xcrun metal` in a scratch folder, in parallel, and links them
/// with `xcrun metallib`: the library's bytes, or why it could not be made.
fn compile(dir: &Path, key: &str) -> Result<Vec<u8>, String> {
    let work = dir.join(format!("metallib-{}-{}", &key[..16], std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot make {}: {}", work.display(), e))?;
    let result = (|| {
        let failure: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        std::thread::scope(|s| {
            for (name, text) in SOURCES {
                let (work, failure) = (&work, &failure);
                s.spawn(move || {
                    let src = work.join(format!("{}.metal", name));
                    let air = work.join(format!("{}.air", name));
                    let r = std::fs::write(&src, text).map_err(|e| format!("cannot write {}: {}", src.display(), e)).and_then(|_| run(Command::new("xcrun").args(["-sdk", "macosx", "metal"]).args(OPTIONS).arg("-c").arg(&src).arg("-o").arg(&air)));
                    if let Err(e) = r {
                        failure.lock().unwrap().get_or_insert(e);
                    }
                });
            }
        });
        if let Some(e) = failure.into_inner().unwrap() {
            return Err(e);
        }
        let lib = work.join("shaders.metallib");
        let mut cmd = Command::new("xcrun");
        cmd.args(["-sdk", "macosx", "metallib", "-o"]).arg(&lib);
        for (name, _) in SOURCES {
            cmd.arg(work.join(format!("{}.air", name)));
        }
        run(&mut cmd)?;
        std::fs::read(&lib).map_err(|e| format!("cannot read {}: {}", lib.display(), e))
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Runs a tool: its first line of errors when it fails.
fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("cannot run xcrun: {}", e))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let first = err.lines().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("it failed with nothing to say");
    Err(format!("`xcrun {}`: {}", cmd.get_args().nth(2).and_then(|a| a.to_str()).unwrap_or("metal"), first.trim_start_matches("error: ")))
}

/// The C source that holds the library's bytes and gives them as a `dispatch_data_t`.
fn c_source(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 5 + 1024);
    out.push_str("/* The renderer's shaders compiled into a Metal library by `uni build` with xcrun metal and\n");
    out.push_str(" * metallib (compiler/src/metallib.rs), for compiler/std/ui/metal.uni to load. */\n");
    out.push_str("#include <dispatch/dispatch.h>\n\n");
    out.push_str(&format!("static const unsigned char uni_gpu_metallib_bytes[{}] = {{\n", bytes.len()));
    for chunk in bytes.chunks(24) {
        out.push_str("    ");
        for b in chunk {
            out.push_str(&format!("{},", b));
        }
        out.push('\n');
    }
    out.push_str("};\n\n");
    out.push_str("/* The library's bytes, copied, for newLibraryWithData:error:; uni_gpu_metallib_free lets go of them. */\n");
    out.push_str("void *uni_gpu_metallib(void) {\n");
    out.push_str("    return (void *)dispatch_data_create(uni_gpu_metallib_bytes, sizeof uni_gpu_metallib_bytes, NULL, DISPATCH_DATA_DESTRUCTOR_DEFAULT);\n");
    out.push_str("}\n\n");
    out.push_str("void uni_gpu_metallib_free(void *data) {\n");
    out.push_str("    if (data) dispatch_release((dispatch_data_t)data);\n");
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_in_build_py_order() {
        let py = include_str!("../std/ui/shaders/build.py");
        let start = py.find("STAGES = [").unwrap();
        let list = &py[start..start + py[start..].find(']').unwrap()];
        let stages: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
        let ours: Vec<&str> = SOURCES.iter().map(|(n, _)| *n).collect();
        assert_eq!(stages, ours);
    }

    #[test]
    fn source_holds_the_bytes() {
        let c = c_source(&[1, 2, 255]);
        assert!(c.contains("uni_gpu_metallib_bytes[3] = {\n    1,2,255,\n};"));
        assert!(c.contains("void *uni_gpu_metallib(void)"));
        assert!(NONE.contains("void *uni_gpu_metallib(void) { return NULL; }"));
    }
}
