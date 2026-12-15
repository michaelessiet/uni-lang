//! The GPU renderer, `std ui.gpu`, beyond the programs `programs/ui_gpu.uni` and
//! `programs/ui_render.uni` (which `examples.rs` runs, in debug and under the sanitizers with
//! gcc and clang, against their golden images): the compiled shaders against their GLSL
//! sources, `ui.run`'s `UNI_UI_RENDER`, and programs on a machine without Vulkan. Where Vulkan
//! or the shader tools are missing, a test says so and passes, unless `UNI_REQUIRE_GPU=1`, as
//! CI on Linux sets it.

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
    cmd.args(args).current_dir(root()).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache")).env_remove("UNI_CFLAGS").env_remove("UNI_UPDATE_GOLDEN");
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

fn gpu_required() -> bool {
    std::env::var("UNI_REQUIRE_GPU").map(|v| v == "1").unwrap_or(false)
}

/// A folder of its own under compiler/target for one test's files.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("compiler/target/gpu-test").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// §12.1/native-std: the SPIR-V in compiler/std/native/gpu_shaders.h and the Metal sources in
// compiler/std/ui/shaders/msl are what the GLSL sources compile to.
#[test]
fn shaders_match_their_sources() {
    if !on_path("glslangValidator") || !on_path("spirv-cross") {
        assert!(!gpu_required(), "UNI_REQUIRE_GPU=1, and glslangValidator or spirv-cross is missing");
        skipped!("glslangValidator or spirv-cross is missing (apt install glslang-tools spirv-cross)");
        return;
    }
    let out = Command::new("python3").arg("compiler/std/ui/shaders/build.py").arg("--check").current_dir(root()).output().expect("run python3");
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    eprintln!("{}", text(&out.stdout).trim());
}

// On macOS `uni build` compiles the renderer's shaders into a Metal library the program holds,
// and every stage loads from it. Without Xcode's Metal toolchain the build says the shaders are
// compiled when the program runs, and the program holds no library.
#[test]
fn the_shaders_come_compiled_on_macos() {
    if !cfg!(target_os = "macos") {
        skipped!("a Metal library is made on macOS only");
        return;
    }
    let dir = scratch("metallib");
    let program = dir.join("lib.uni");
    std::fs::write(
        &program,
        r#"@experimental import ui.gpu
@experimental import apple

extern fn uni_gpu_metallib(): *void
extern fn uni_gpu_metallib_free(data: *void)

fn main() {
    if const e = gpu.open().err() {
        print("no Metal device: {e.message}")
        return
    }
    const device = apple.system_default_device() ?? return
    unsafe {
        const data = uni_gpu_metallib()
        if data == null {
            print("no library")
            return
        }
        var err: *void = null
        const lib = device.newLibraryWithData_error(data, &err)
        uni_gpu_metallib_free(data)
        if const l = lib {
            var found = 0
            for name in ["quad_vert", "quad_frag", "path_vert", "backdrop_frag", "layer_frag"] {
                if l.newFunctionWithName(apple.ns_string(name)) != None {
                    found += 1
                }
            }
            print("a library with {found} of 5 stages")
        } else {
            print("a library that does not load")
        }
    }
}
"#,
    )
    .unwrap();
    let exe = dir.join("lib");
    let out = uni(&["build", program.to_str().unwrap(), "-o", exe.to_str().unwrap()], &[("UNI_BUILD_LOG", "1")]);
    let log = text(&out.stderr);
    assert!(out.status.success(), "{}", log);
    let toolchain = Command::new("xcrun").args(["-sdk", "macosx", "metal", "--version"]).output().map(|o| o.status.success()).unwrap_or(false);
    let run = Command::new(&exe).output().expect("run the program");
    let said = text(&run.stdout);
    if said.starts_with("no Metal device") {
        skipped!("{}", said.trim());
        return;
    }
    if toolchain {
        assert!(log.contains("into a Metal library") || log.contains("reused the Metal library"), "{}", log);
        assert_eq!(said.trim(), "a library with 5 of 5 stages", "{}", log);
    } else {
        assert!(log.contains("the shaders are compiled when the program runs: `xcrun metal`"), "{}", log);
        assert_eq!(said.trim(), "no library");
        skipped!("no Metal toolchain here (xcodebuild -downloadComponent MetalToolchain): only the fallback was tested");
    }
}

// On Linux a device presents frames in an X11 window through Vulkan's swapchain, with frames
// in flight, the same pixels as drawn offscreen, before and after the window is resized; in
// a display of its own from Xvfb, where Xvfb and Xlib's headers are installed. Under the
// sanitizers too, where a C compiler can build with them.
#[test]
fn presents_in_an_x11_window() {
    if !cfg!(target_os = "linux") || !on_path("Xvfb") || !Path::new("/usr/include/X11/Xlib.h").exists() {
        eprintln!("skipped: no Xvfb, or no Xlib headers (apt install xvfb libx11-dev)");
        return;
    }
    let mut n = 100 + std::process::id() % 800;
    while Path::new(&format!("/tmp/.X11-unix/X{}", n)).exists() {
        n += 1;
    }
    let display = format!(":{}", n);
    let mut xvfb = Command::new("Xvfb").args([display.as_str(), "-screen", "0", "320x240x24", "-nolisten", "tcp"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().expect("start Xvfb");
    let socket = format!("/tmp/.X11-unix/X{}", n);
    for _ in 0..100 {
        if Path::new(&socket).exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let want = "64x48: the window shows the frame\n80x40: the window shows the frame\nmailbox asked: the window shows the frame\n";
    let plain = uni(&["run", "compiler/tests/gpu/present.uni"], &[("DISPLAY", &display)]);
    let mut sanitized = vec![];
    for cc in ["clang", "gcc"] {
        let out = uni(&["run", "--sanitize=address,undefined", "compiler/tests/gpu/present.uni"], &[("DISPLAY", &display), ("UNI_CC", cc)]);
        if !text(&out.stderr).contains("cannot build with `--sanitize") {
            sanitized.push((cc, out));
        }
    }
    let _ = xvfb.kill();
    let _ = xvfb.wait();
    let err = text(&plain.stderr);
    if err.contains("cannot open a GPU") || err.contains("does not present") {
        assert!(!gpu_required(), "UNI_REQUIRE_GPU=1, and: {}", err);
        eprintln!("skipped: {}", err.trim());
        return;
    }
    assert!(plain.status.success(), "{}{}", text(&plain.stdout), err);
    assert_eq!(text(&plain.stdout), want, "{}", err);
    for (cc, out) in sanitized {
        let err = text(&out.stderr);
        assert!(out.status.success() && !err.contains("Sanitizer") && !err.contains("runtime error"), "{}: {}{}", cc, text(&out.stdout), err);
        assert_eq!(text(&out.stdout), want, "{}: {}", cc, err);
    }
}

// `ui.run` with UNI_UI_RENDER draws the first frame and writes it as a PNG file.
#[test]
fn ui_run_renders_a_png() {
    let dir = scratch("run");
    let png = dir.join("hello.png");
    let out = uni(&["run", "compiler/tests/gpu/hello.uni"], &[("UNI_UI_RENDER", png.to_str().unwrap())]);
    let err = text(&out.stderr);
    assert!(out.status.success(), "{}", err);
    if err.contains("cannot open a GPU") {
        assert!(!gpu_required(), "UNI_REQUIRE_GPU=1, and: {}", err);
        skipped!("{}", err.trim());
        return;
    }
    assert!(err.is_empty(), "{}", err);
    let bytes = std::fs::read(&png).expect("the PNG file");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    // The IHDR chunk: 200 by 80 pixels, 8 bits a channel, RGB, as the window is opaque and
    // `image.encode_png` writes the smallest colour type that holds the pixels.
    assert_eq!(&bytes[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 200);
    assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 80);
    assert_eq!((bytes[24], bytes[25]), (8, 2));
}

// Without Vulkan, programs that import `ui` still build and run: the pixel tests pass without
// looking, `UNI_REQUIRE_GPU=1` makes them fail with the reason, and `ui.run` says why it
// wrote no image.
#[test]
fn without_vulkan() {
    // On Apple's systems the backend is Metal unless Vulkan is asked for.
    let none = [("UNI_VULKAN_LIBRARY", "/nonexistent/libvulkan.so.1"), ("UNI_GPU_BACKEND", "vulkan")];
    // Without UNI_REQUIRE_GPU, which CI sets for the other tests.
    let out = uni(&["test", "compiler/tests/programs/ui_gpu.uni"], &[none[0], none[1], ("UNI_REQUIRE_GPU", "0")]);
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    assert!(text(&out.stdout).contains("13 passed, 0 failed"), "{}", text(&out.stdout));

    let out = uni(&["test", "compiler/tests/programs/ui_render.uni"], &[none[0], none[1], ("UNI_REQUIRE_GPU", "1")]);
    let got = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(!out.status.success(), "{}", got);
    assert!(got.contains("this test needs a GPU, and UNI_REQUIRE_GPU=1: cannot open a GPU: no Vulkan library on this machine"), "{}", got);

    let png = scratch("none").join("hello.png");
    let out = uni(&["run", "compiler/tests/gpu/hello.uni"], &[none[0], none[1], ("UNI_UI_RENDER", png.to_str().unwrap())]);
    assert!(out.status.success(), "{:?}\n{}{}", out.status, text(&out.stdout), text(&out.stderr));
    assert_eq!(text(&out.stderr), "UNI_UI_RENDER: cannot open a GPU: no Vulkan library on this machine (libvulkan); install a Vulkan driver, such as Mesa's\n");
    assert!(!png.exists());
}

// A golden image that does not match fails the test, says by how much, and writes what was
// drawn beside it; UNI_UPDATE_GOLDEN=1 writes the golden image. On Apple's systems Metal
// draws it, and the golden image is its own, beside the one the program names.
#[test]
fn a_golden_image_that_differs() {
    let dir = scratch("golden");
    let program = dir.join("golden.uni");
    let golden = dir.join("square.png");
    let name = if cfg!(target_os = "macos") { "square.metal" } else { "square" };
    std::fs::write(
        &program,
        format!(
            r#"@experimental import ui.gpu

test "a square" {{
    if const device = gpu.test_device() {{
        const target = device.target(16, 16)?
        var f = gpu.Frame.new(16, 16, clear: gpu.Color {{ r: 1, g: 1, b: 1 }})
        f.quad(gpu.Rect {{ x: 4, y: 4, width: 8, height: 8 }}, gpu.Color {{ r: 0, g: 0, b: 1 }})
        _ = device.render(mut f, target)?
        gpu.expect_png(device.read(target)?, "{}")
    }} else {{
        print("no GPU")
    }}
}}
"#,
            golden.display()
        ),
    )
    .unwrap();
    let rel = program.to_str().unwrap();
    let out = uni(&["test", rel], &[("UNI_UPDATE_GOLDEN", "1")]);
    if text(&out.stdout).contains("no GPU") {
        assert!(!gpu_required(), "UNI_REQUIRE_GPU=1, and there is no GPU");
        skipped!("no Vulkan here");
        return;
    }
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    assert!(dir.join(format!("{}.png", name)).exists());
    let out = uni(&["test", rel], &[]);
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    // Another square: 64 pixels differ.
    std::fs::write(&program, std::fs::read_to_string(&program).unwrap().replace("r: 0, g: 0, b: 1", "r: 0, g: 0, b: 0.5")).unwrap();
    let out = uni(&["test", rel], &[]);
    let got = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(!out.status.success(), "{}", got);
    assert!(got.contains("64 pixels differ by more than 3 (at most 0 may)") && got.contains("the first at 4,4"), "{}", got);
    assert!(dir.join(format!("{}.actual.png", name)).exists());
}
