//! Acceptance tests: the programs in `examples/` and `compiler/tests/programs/` must behave exactly as
//! their companion files say (see examples/README.md).

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The runnable examples this compiler supports. The rest need later milestones.
const RUNNABLE: &[&str] = &[
    "01_hello",
    "26_live_reload",
    "02_bindings",
    "03_control_flow",
    "04_functions",
    "05_structs",
    "06_enums_match",
    "07_optionals",
    "08_errors",
    "09_collections",
    "10_strings",
    "11_ownership",
    "12_views",
    "13_shared",
    "14_closures",
    "15_generics_interfaces",
    "16_unsafe",
    "17_c_interop",
    "18_reorder",
    "19_tests",
    "20_calculator",
    "21_async",
    "22_files",
    "23_modules",
    "24_notes_service",
    "26_snip",
    "27_lens",
    "28_notes",
    "29_activity",
    "30_assets",
];

/// Examples for features that are not built yet. Each must fail cleanly with E0900, not crash.
const NOT_YET: &[&str] = &[];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn uni(args: &[&str]) -> Output {
    uni_with(args, &[])
}

fn uni_with(args: &[&str], env: &[(&str, &str)]) -> Output {
    // TLS tests trust their own self-signed certificate.
    Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(args)
        .envs(env.iter().copied())
        .current_dir(root())
        .env("SSL_CERT_FILE", root().join("compiler/tests/tls/cert.pem"))
        // The tests keep their own build cache, apart from the user's.
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .output()
        .expect("run uni")
}

/// `uni_with`, but a run still going after `limit` is killed with every process it started, and
/// fails with "timed out" on standard error, so that a program that hangs is named instead of
/// stopping the whole test.
#[cfg(unix)]
fn uni_limited(args: &[&str], env: &[(&str, &str)], limit: std::time::Duration) -> Output {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(args)
        .envs(env.iter().copied())
        .current_dir(root())
        .env("SSL_CERT_FILE", root().join("compiler/tests/tls/cert.pem"))
        .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A group of its own: `uni run` starts the program as its own child.
        .process_group(0)
        .spawn()
        .expect("run uni");
    let mut out_pipe = child.stdout.take().unwrap();
    let mut err_pipe = child.stderr.take().unwrap();
    let out_reader = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = out_pipe.read_to_end(&mut v);
        v
    });
    let err_reader = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = err_pipe.read_to_end(&mut v);
        v
    });
    let started = std::time::Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(s) = child.try_wait().expect("wait for uni") {
            break s;
        }
        if started.elapsed() > limit {
            timed_out = true;
            let _ = Command::new("kill").args(["-KILL", &format!("-{}", child.id())]).status();
            break child.wait().expect("wait for uni");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let stdout = out_reader.join().unwrap();
    let mut stderr = err_reader.join().unwrap();
    if timed_out {
        stderr.extend_from_slice(format!("timed out after {:?}, and was killed\n", limit).as_bytes());
    }
    Output { status, stdout, stderr }
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {}: {}", rel, e))
}

fn exists(rel: &str) -> bool {
    root().join(rel).exists()
}

#[test]
fn runnable_examples() {
    let mut failures = vec![];
    for name in RUNNABLE {
        // A folder is a program of several files, started at its `main.uni`.
        let file = if root().join("examples").join(name).is_dir() { format!("examples/{}", name) } else { format!("examples/{}.uni", name) };
        let out = uni(&["run", &file]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let want_out = read(&format!("examples/{}.out", name));
        let err_file = format!("examples/{}.err", name);
        let (want_err, want_code) = if exists(&err_file) { (read(&err_file), 1) } else { (String::new(), 0) };
        if stdout != want_out {
            failures.push(format!("{}: stdout differs\n--- got\n{}--- want\n{}", name, stdout, want_out));
        }
        if stderr != want_err {
            failures.push(format!("{}: stderr differs\n--- got\n{}--- want\n{}", name, stderr, want_err));
        }
        if out.status.code() != Some(want_code) {
            failures.push(format!("{}: exit status {:?}, want {}", name, out.status.code(), want_code));
        }
        let test_out = format!("examples/{}.test.out", name);
        if exists(&test_out) {
            let t = uni(&["test", &file]);
            let got = String::from_utf8_lossy(&t.stdout);
            if got != read(&test_out) {
                failures.push(format!("{}: `uni test` output differs\n{}", name, got));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn unsupported_examples_fail_cleanly() {
    for name in NOT_YET {
        let out = uni(&["check", &format!("examples/{}.uni", name)]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{}", name);
        assert!(stderr.contains("error[E0900]"), "{} should report an unsupported feature:\n{}", name, stderr);
        assert!(!stderr.contains("panicked"), "{}", stderr);
    }
}

#[test]
fn bench_program_checks() {
    let out = uni(&["check", "bench/uni/bench.uni"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn error_examples() -> Vec<String> {
    error_files("examples/errors")
}

/// The `.uni` files of a directory, without the extension.
fn error_files(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root().join(dir))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.ends_with(".uni"))
        .map(|n| n.trim_end_matches(".uni").to_string())
        .collect();
    names.sort();
    names
}

#[test]
fn error_examples_text() {
    let mut failures = vec![];
    for name in error_examples() {
        let out = uni(&["check", &format!("examples/errors/{}.uni", name)]);
        let got = String::from_utf8_lossy(&out.stderr);
        let want = read(&format!("examples/errors/{}.expected", name));
        if got != want {
            failures.push(format!("{}:\n--- got\n{}--- want\n{}", name, got, want));
        }
        if out.status.code() != Some(1) {
            failures.push(format!("{}: exit status {:?}", name, out.status.code()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn error_examples_json() {
    let mut failures = vec![];
    for name in error_examples() {
        let out = uni(&["check", "--json", &format!("examples/errors/{}.uni", name)]);
        let got: Vec<Json> = String::from_utf8_lossy(&out.stdout).lines().map(|l| parse_json(l)).collect();
        let want = parse_json(&read(&format!("examples/errors/{}.json", name)));
        if got.len() != 1 || got[0] != want {
            failures.push(format!("{}:\n got {:?}\nwant {:?}", name, got, want));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The compiler's own diagnostics for features beyond `examples/errors/`.
#[test]
fn compiler_error_regressions() {
    let mut failures = vec![];
    for name in error_files("compiler/tests/errors") {
        let out = uni(&["check", &format!("compiler/tests/errors/{}.uni", name)]);
        let got = String::from_utf8_lossy(&out.stderr);
        let want = read(&format!("compiler/tests/errors/{}.expected", name));
        if got != want || out.status.code() != Some(1) {
            failures.push(format!("{}:\n--- got\n{}--- want\n{}", name, got, want));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Warnings: `compiler/tests/warnings/*.uni` against their `.expected` text and `.json`. They
/// do not fail the check, and `uni fix` applies their safe fixes, after which none is left.
#[test]
fn warnings() {
    let dir = std::env::temp_dir().join(format!("uni-warnings-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = vec![];
    for name in error_files("compiler/tests/warnings") {
        let file = format!("compiler/tests/warnings/{}.uni", name);
        let out = uni(&["check", &file]);
        let got = String::from_utf8_lossy(&out.stderr);
        let want = read(&format!("compiler/tests/warnings/{}.expected", name));
        if got != want || out.status.code() != Some(0) {
            failures.push(format!("{}: exit status {:?}\n--- got\n{}--- want\n{}", name, out.status.code(), got, want));
        }
        let out = uni(&["check", "--json", &file]);
        let got: Vec<Json> = String::from_utf8_lossy(&out.stdout).lines().map(|l| parse_json(l)).collect();
        let want = parse_json(&read(&format!("compiler/tests/warnings/{}.json", name)));
        if got.first() != Some(&want) || got.iter().any(|d| d.str("severity") != "warning") {
            failures.push(format!("{}:\n got {:?}\nwant {:?}", name, got, want));
        }
        let copy = dir.join(format!("{}.uni", name));
        std::fs::copy(root().join(&file), &copy).unwrap();
        let fixed = uni(&["fix", copy.to_str().unwrap()]);
        let after = uni(&["check", copy.to_str().unwrap()]);
        if !fixed.status.success() || !after.status.success() || String::from_utf8_lossy(&after.stderr).contains("warning[") {
            failures.push(format!("{}: `uni fix` left:\n{}", name, String::from_utf8_lossy(&after.stderr)));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// "Applying a fix's edits to the file must make it compile."
/// Generated code is deep where written code is not: a sum of thousands of terms, a chain of
/// thousands of calls, `if`s nested by the thousand. The compiler walks each by recursion, and
/// overflowed the 8 MB stack of the main thread on them (it now runs on a thread with room).
/// They are checked, not built: clang overflows its own stack on C this deep.
#[test]
fn deep_programs_check() {
    let dir = std::env::temp_dir().join(format!("uni-deep-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sum = format!("fn main() {{\n    const n = {}\n    print(n)\n}}\n", vec!["1"; 3000].join(" + "));
    let calls = format!("fn f(a: i64): i64 {{\n    return a + 1\n}}\n\nfn main() {{\n    print({}0{})\n}}\n", "f(".repeat(3000), ")".repeat(3000));
    let ifs = format!("fn main() {{\n    const n = 1\n{}    print(n)\n{}}}\n", "    if n > 0 {\n".repeat(3000), "    }\n".repeat(3000));
    for (name, src) in [("sum", sum), ("calls", calls), ("ifs", ifs)] {
        let path = dir.join(format!("{}.uni", name));
        std::fs::write(&path, src).unwrap();
        let out = uni(&["check", path.to_str().unwrap()]);
        assert!(out.status.success(), "{}: {:?}\n{}", name, out.status, String::from_utf8_lossy(&out.stderr).chars().take(2000).collect::<String>());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn error_fixes_compile() {
    let dir = std::env::temp_dir().join(format!("uni-fix-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let all: Vec<(String, String)> = error_examples()
        .into_iter()
        .map(|n| ("examples/errors".to_string(), n))
        .chain(error_files("compiler/tests/errors").into_iter().map(|n| ("compiler/tests/errors".to_string(), n)))
        .collect();
    for (base, name) in all {
        let file = format!("{}/{}.uni", base, name);
        let src = read(&file);
        let out = uni(&["check", "--json", &file]);
        let diag = parse_json(String::from_utf8_lossy(&out.stdout).lines().next().unwrap());
        let Json::Arr(fixes) = diag.get("fixes") else { panic!() };
        for (i, fix) in fixes.iter().enumerate() {
            let Json::Arr(edits) = fix.get("edits") else { panic!() };
            let fixed = apply_edits(&src, edits);
            let path = dir.join(format!("{}_{}.uni", name, i));
            std::fs::write(&path, &fixed).unwrap();
            let r = uni(&["check", path.to_str().unwrap()]);
            assert!(r.status.success(), "fix {} of {} does not compile:\n{}\n{}", i + 1, name, fixed, String::from_utf8_lossy(&r.stderr));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn apply_edits(src: &str, edits: &[Json]) -> String {
    let mut lines: Vec<Vec<char>> = src.split('\n').map(|l| l.chars().collect()).collect();
    // Apply from the end so earlier positions stay valid.
    let mut es: Vec<(usize, usize, usize, String)> = edits
        .iter()
        .map(|e| (e.num("line"), e.num("col"), e.num("end_col"), e.str("replace")))
        .collect();
    es.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    for (line, col, end, rep) in es {
        let l = &mut lines[line - 1];
        let tail: Vec<char> = l.split_off(end - 1);
        l.truncate(col - 1);
        l.extend(rep.chars());
        l.extend(tail);
    }
    lines.iter().map(|l| l.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// The value of a `// KEY: value` line among the comments at the top of a source.
fn directive(src: &str, key: &str) -> Option<String> {
    let prefix = format!("// {}: ", key);
    src.lines().take_while(|l| l.starts_with("//") || l.trim().is_empty()).find_map(|l| l.strip_prefix(&prefix).map(|v| v.trim().to_string()))
}

/// Each program runs (`uni run`) and prints its `.out`. As in the conformance suite, a
/// `// uni: ARGS` line at the top replaces the command (`// uni: run --release`), a `.err`
/// beside it is what it must write to standard error, `// exit: N` its exit status (a panic
/// is 101), and `// env: NAME=VALUE ...` the environment it runs with.
#[test]
fn regression_programs() {
    let dir = root().join("compiler/tests/programs");
    let mut failures = vec![];
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        // A folder is a program of several files, started at its `main.uni`.
        if !path.is_dir() && path.extension().map(|e| e != "uni").unwrap_or(true) {
            continue;
        }
        let rel = path.strip_prefix(root()).unwrap().to_str().unwrap().to_string();
        let src = std::fs::read_to_string(if path.is_dir() { path.join("main.uni") } else { path.clone() }).unwrap_or_default();
        let words = directive(&src, "uni").unwrap_or_else(|| "run".to_string());
        let mut args: Vec<&str> = words.split_whitespace().collect();
        args.push(&rel);
        let env_words = directive(&src, "env").unwrap_or_default();
        let env: Vec<(&str, &str)> = env_words.split_whitespace().filter_map(|kv| kv.split_once('=')).collect();
        // Five minutes a program, building it included; UNI_TEST_PROGRAM_LIMIT, in seconds, sets
        // another.
        let limit = std::env::var("UNI_TEST_PROGRAM_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
        let out = uni_limited(&args, &env, std::time::Duration::from_secs(limit));
        let want = std::fs::read_to_string(path.with_extension("out")).unwrap();
        let want_err = std::fs::read_to_string(path.with_extension("err")).ok();
        let want_code: i32 = directive(&src, "exit").map(|c| c.parse().expect("exit status")).unwrap_or(0);
        let got = String::from_utf8_lossy(&out.stdout);
        // A release build reports itself on standard error; only the program's own text counts.
        let got_err: String = String::from_utf8_lossy(&out.stderr).lines().filter(|l| !l.starts_with("built ")).map(|l| format!("{}\n", l)).collect();
        let err_differs = want_err.as_ref().is_some_and(|w| *w != got_err);
        if got != want || out.status.code() != Some(want_code) || err_differs {
            failures.push(format!("{}: exit {:?}, want {}\n--- got\n{}--- want\n{}--- stderr\n{}", rel, out.status.code(), want_code, got, want, got_err));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The programs that wait for children, again with `UNI_NO_PIDFD=1`: an async wait then reads
/// a pipe that a thread of its own closes when the child ends, as it always does on macOS, where
/// that thread runs on after a wait that `select` gave up on, beside the next one.
#[test]
fn process_waits_without_pidfds() {
    for name in ["process_wait_race", "std_process_group", "process_cancel"] {
        let rel = format!("compiler/tests/programs/{}.uni", name);
        let out = Command::new(env!("CARGO_BIN_EXE_uni"))
            .args(["run", &rel])
            .current_dir(root())
            .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
            .env("UNI_NO_PIDFD", "1")
            .output()
            .expect("run uni");
        let got = String::from_utf8_lossy(&out.stdout);
        assert_eq!(got, read(&format!("compiler/tests/programs/{}.out", name)), "{}: {}", rel, String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{}: {}", rel, String::from_utf8_lossy(&out.stderr));
    }
}

/// Programs about freeing and copying, under AddressSanitizer and its leak checker: cancelled
/// tasks free what they hold, and generic code is never given what it cannot keep or copy; C
/// calls Uni back, on its own threads too, and owned values kept behind raw pointers for C are
/// freed once; file watchers are freed with their last reference, after the operations waiting on
/// them; the GPU renderer draws, with its Vulkan driver, where there is one. Each is built with
/// clang and with gcc, whichever of them can build with
/// `--sanitize=address,undefined` here: their UBSans check different things (only clang's
/// reports `NULL + 0` and `memcpy(NULL, p, 0)`, which `empty_buffers` makes). Skipped where
/// neither can.
#[test]
fn sanitized_programs() {
    let mut failures = vec![];
    let mut built = vec![];
    for cc in ["clang", "gcc"] {
        for name in ["cancel_cleanup", "sqlite_cancelled_transaction", "generic_keep_copy", "coalesce_result_place", "shared_mut_nested", "interp_try_leak", "moved_argument_order", "concurrency_service", "named_order", "empty_buffers", "c_export", "c_qsort", "c_annotations", "c_user_data", "c_structs", "c_threads", "std_watch", "std_watch_write_text", "float_literals", "closure_modes", "closure_field_copies", "children_blocks", "implicit_members", "field_calls", "ui_handlers", "ui_components", "ui_elements", "pointer_generics", "loop_break_in_expression", "std_layout", "std_unicode_segments", "std_unicode_bidi", "mut_field_arguments", "method_type_bounds", "std_font_shape", "std_font_render", "std_font_atlas", "std_font_unicode", "std_text_layout", "std_text_hit", "ui_text_field", "ui_text_gallery", "ui_gpu", "ui_render", "std_image_png", "std_vector_mesh", "std_vector_raster", "ui_icons", "ui_pictures", "math_atan2", "task_wait_async", "closure_inference_order", "ui_controls", "ui_editing", "ui_effects", "ui_keymap", "ui_motion", "ui_overlays", "ui_scrolling", "ui_palette", "ui_gallery", "std_process_group", "std_diff", "process_cancel", "http_streaming", "watch_close_race", "signal_close_wakes", "file_safety", "file_closed_pipe", "process_inputs"] {
            let rel = format!("compiler/tests/programs/{}.uni", name);
            // A program of tests is run with `uni test`, as its `// uni:` line says.
            let src = read(&rel);
            let how = if directive(&src, "uni").as_deref() == Some("test") { "test" } else { "run" };
            let out = Command::new(env!("CARGO_BIN_EXE_uni"))
                .args([how, "--sanitize=address,undefined", &rel])
                .current_dir(root())
                .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
                .env("UNI_CC", cc)
                .env_remove("UNI_CFLAGS")
                .output()
                .expect("run uni");
            let got = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stderr.contains("cannot build with `--sanitize") {
                skipped!("{}: {}", cc, stderr);
                break;
            }
            if !built.contains(&cc) {
                built.push(cc);
            }
            let want = read(&format!("compiler/tests/programs/{}.out", name));
            if got != want || !out.status.success() || stderr.contains("Sanitizer") || stderr.contains("runtime error") {
                failures.push(format!("{} ({}):\n--- got\n{}--- want\n{}--- stderr\n{}", rel, cc, got, want, stderr));
            }
        }
    }
    eprintln!("built with: {:?}", built);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The standard library's own Uni sources follow `uni fmt`.
#[test]
fn std_sources_formatted() {
    for entry in std::fs::read_dir(root().join("compiler/std")).unwrap() {
        let path = entry.unwrap().path();
        let rel = path.strip_prefix(root()).unwrap().to_str().unwrap().to_string();
        let out = uni(&["fmt", "--check", &rel]);
        assert!(out.status.success(), "{} is not formatted:\n{}", rel, String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn debug_traps() {
    let dir = std::env::temp_dir().join(format!("uni-trap-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("fn main() {\n    var x: u8 = 250\n    x += 10\n}\n", "integer overflow: 250 + 10 does not fit in `u8`", ":3:7"),
        ("fn main() {\n    const items = [1, 2, 3]\n    var i = 3\n    print(items[i])\n}\n", "index 3 is out of bounds for length 3", ":4:11"),
        ("fn get(): i64? {\n    return None\n}\nfn main() {\n    print(get()!)\n}\n", "unwrapped `None` with `!`", ":5:11"),
        ("fn main() {\n    const n = 70000\n    print(n as u16)\n}\n", "70000 does not fit in `u16`", ":3:11"),
        ("fn main() {\n    const z = 0\n    print(10 / z)\n}\n", "division by zero", ":3:11"),
        // The remainder is 0, but C's `%` is undefined for it: a release build would crash.
        ("fn main() {\n    const m: i32 = -2147483648\n    const d: i32 = -1\n    print(m % d)\n}\n", "integer overflow: -2147483648 % -1 does not fit in `i32`", ":4:11"),
        ("fn main() {\n    assert 1 + 1 == 3\n}\n", "assertion failed: 1 + 1 == 3", ":2:5"),
        ("fn main() {\n    var ages = Map<String, i64> { \"ana\": 31 }\n    ages[\"ben\"] += 1\n}\n", "the key is not in the map", ":3:5"),
        ("fn main() {\n    const sep = \"\"\n    print(\"a,b\".split(sep).count())\n}\n", "`split` needs a separator that is not empty", ":3:23"),
        ("fn main() {\n    const m = Mutex.new(1)\n    const again = m\n    m.lock() += again.lock()\n}\n", "this thread already holds this mutex", ":4:5"),
        ("fn main() {\n    const c = Channel<i64>.new()\n    c.close()\n    c.send(1)\n}\n", "send on a closed channel", ":4:5"),
        // A `shared mut` object changed through one handle while a view made through another is used.
        (
            "struct Bag {\n    items: List<String>\n}\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    const b = a\n    const first = a.items[0]\n    b.items.clear()\n    print(first)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":9:5",
        ),
        (
            "struct Bag {\n    items: List<String>\n}\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\", \"y {2}\"] }\n    const b = a\n    for item in a.items {\n        b.items.push(item.copy())\n    }\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":7:17",
        ),
        (
            "struct Bag {\n    items: List<String>\n}\nfn grow(items: [String], bag: Bag) {\n    print(items.len + bag.items.len)\n}\nfn add(items: [String], bag: shared mut Bag) {\n    bag.items.push(\"y {items.len}\")\n}\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    grow(a.items, a)\n    add(a.items, a)\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":8:5",
        ),
        // A `var` view, pointed somewhere else and then left behind by a change.
        (
            "struct Bag {\n    items: List<String>\n}\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\", \"y {2}\"] }\n    const b = a\n    var v = a.items[0]\n    v = a.items[1]\n    b.items.clear()\n    print(v)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":10:5",
        ),
        // A closure given to `sort_by` changes the list being sorted.
        (
            "struct Bag {\n    items: List<String>\n}\nfn drop_all(bag: shared mut Bag): bool {\n    bag.items.clear()\n    return true\n}\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\", \"y {2}\"] }\n    const b = a\n    a.items.sort_by((x, y) => drop_all(b))\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":5:5",
        ),
        // An iterator chain whose step changes what it goes through.
        (
            "struct Bag {\n    items: List<String>\n}\nfn grow(bag: shared mut Bag): bool {\n    bag.items.push(\"z {3}\")\n    return true\n}\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\", \"y {2}\"] }\n    const b = a\n    print(a.items.iter().filter((s) => grow(b)).count())\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":11:11",
        ),
        // A view passed to a function value, which clears the list through another handle.
        (
            "struct Bag {\n    items: List<String>\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    const b = a\n    const show = (s: str) => {\n        b.items.clear()\n        print(s)\n    }\n    show(a.items[0])\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":9:9",
        ),
        // The same through an interface method.
        (
            "interface Sink {\n    fn take(self, text: str)\n}\n\nstruct Bag {\n    items: List<String>\n}\n\nstruct Wiper implements Sink {\n    bag: shared mut Bag\n\n    fn take(self, text: str) {\n        self.bag.items.clear()\n        print(text)\n    }\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    const sink: Box<any Sink> = Box.new(Wiper { bag: a })\n    sink.take(a.items[0])\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":13:9",
        ),
        // A view a borrowed closure uses is held while the call it is given to runs.
        (
            "struct Bag {\n    items: List<String>\n}\n\nfn twice(bag: shared mut Bag, body: fn()) {\n    bag.items.clear()\n    body()\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    const b = a\n    const first = a.items[0]\n    twice(b, () => print(first))\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":6:5",
        ),
        // A function returning `&T` holds what it is given, as others do.
        (
            "struct Bag {\n    items: List<String>\n}\n\nfn pick(items: [String], bag: shared mut Bag): &String {\n    bag.items.clear()\n    return items[0]\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    const x = pick(a.items, a)\n    print(x)\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":6:5",
        ),
        // An operand changed by a later one.
        (
            "struct Bag {\n    items: List<String>\n}\n\nfn wipe(bag: shared mut Bag): String {\n    bag.items.clear()\n    return \"y {2}\"\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x {1}\"] }\n    const b = a\n    print(a.items[0] == wipe(b))\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":6:5",
        ),
        // A mutable view, left behind by a change made through another handle. Its own
        // changes do not stop it.
        (
            "struct Bag {\n    items: List<List<i64>>\n}\nfn main() {\n    const a = shared mut Bag { items: [[1], [2]] }\n    const b = a\n    mut first = a.items[0]\n    first.push(2)\n    b.items.clear()\n    first.push(3)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":10:5",
        ),
        (
            "struct Bag {\n    items: List<List<i64>>\n}\nfn main() {\n    const a = shared mut Bag { items: [[1], [2]] }\n    const b = a\n    for mut x in a.items {\n        x.push(2)\n        b.items.clear()\n        x.push(3)\n    }\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":10:9",
        ),
        // A `var` view made through a handle kept in another `shared mut` object depends on the place holding the handle.
        (
            "struct Inner {\n    name: String\n}\n\nstruct Outer {\n    inner: shared mut Inner\n}\n\nfn main() {\n    const a = shared mut Outer { inner: shared mut Inner { name: \"x\".copy() } }\n    const b = a\n    var v = a.inner.name\n    b.inner = shared mut Inner { name: \"y\".copy() }\n    print(v)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":14:5",
        ),
        // An operand reached through a handle worked out by an index is held while the next one runs.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn main() {\n    const bags = [shared mut Bag { items: [\"x\".copy()], lists: [] }]\n    const b = bags[0]\n    print(bags[0].items[0] == \"{wipe(b)}\")\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":7:5",
        ),
        // A `var` view given to a call is held while the call runs, wherever it points now.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn show(text: str, bag: shared mut Bag) {\n    wipe(bag)\n    print(text)\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy(), \"y\".copy()], lists: [[1]] }\n    const b = a\n    var v = a.items[0]\n    v = a.items[1]\n    show(v, b)\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":7:5",
        ),
        // What a builtin is given is held while its later arguments run.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy(), \"y\".copy()], lists: [[1]] }\n    const b = a\n    a.lists[0].push(wipe(b))\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":8:5",
        ),
        // A view used after a call in the same statement is checked where it is used.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy(), \"y\".copy()], lists: [[1]] }\n    const b = a\n    const first = a.items[0]\n    print(wipe(b) + first.len)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":16:21",
        ),
        // So is the element a step of an iterator chain is given.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy(), \"y\".copy()], lists: [[1]] }\n    const b = a\n    print(a.items.iter().map((s) => wipe(b) + s.len).sum())\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":15:47",
        ),
        // A call is given a view through a closure and changes what it points into through a `mut` argument.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn grow(mut items: List<String>, body: fn()) {\n    items.clear()\n    body()\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy(), \"y\".copy()], lists: [[1]] }\n    const b = a\n    const first = a.items[0]\n    grow(mut b.items, () => print(first))\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":21:14",
        ),
        // An assignment through a mutable view, whose value changed what the view points into.
        (
            "struct Bag {\n    items: List<String>\n    lists: List<List<i64>>\n}\n\nfn wipe(bag: shared mut Bag): i64 {\n    bag.items.clear()\n    bag.lists.clear()\n    return 0\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy(), \"y\".copy()], lists: [[1]] }\n    const b = a\n    mut l = a.lists[0]\n    l[0] = wipe(b)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":16:10",
        ),
        // A view into a `shared` object whose handle is kept in a `shared mut` one.
        (
            "struct Label {\n    text: String\n}\n\nstruct Outer {\n    label: shared Label\n}\n\nfn main() {\n    const a = shared mut Outer { label: shared Label { text: \"x\".copy() } }\n    const b = a\n    const t = a.label.text\n    b.label = shared Label { text: \"y\".copy() }\n    print(t)\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":14:5",
        ),
        // A deferred expression checks the views it uses when it runs.
        (
            "struct Bag {\n    items: List<String>\n}\n\nfn main() {\n    const a = shared mut Bag { items: [\"x\".copy()] }\n    const b = a\n    const first = a.items[0]\n    defer print(first)\n    b.items.clear()\n}\n",
            "a `shared mut` value was changed while a view of it was still in use",
            ":9:11",
        ),
        // A call given a place as `mut` (`mut self`), during which a view of the same place is
        // made through a handle (one a child keeps): the call could free what it views.
        (
            "struct Child {\n    parent: weak mut Node?\n}\n\nstruct Node {\n    items: List<String>\n    kids: List<Child>\n\n    fn wipe(mut self) {\n        const p = self.kids[0].parent!.get()!\n        const first = p.items[0]\n        self.items.clear()\n        print(first)\n    }\n\n    fn walk(mut self) {\n        const p = self.kids[0].parent!.get()!\n        for item in p.items {\n            self.items.clear()\n            print(item)\n        }\n    }\n\n    fn show(mut self) {\n        const p = self.kids[0].parent!.get()!\n        both(p.items, mut self.items)\n    }\n}\n\nfn both(items: [String], mut mine: List<String>) {\n    mine.clear()\n    print(items)\n}\n\nfn main() {\n    const n = shared mut Node { items: [\"x\".copy()], kids: [] }\n    n.kids.push(Child { parent: weak n })\n    n.wipe()\n}\n",
            "a `shared mut` value was viewed while a call was changing it",
            ":11:23",
        ),
        (
            "struct Child {\n    parent: weak mut Node?\n}\n\nstruct Node {\n    items: List<String>\n    kids: List<Child>\n\n    fn wipe(mut self) {\n        const p = self.kids[0].parent!.get()!\n        const first = p.items[0]\n        self.items.clear()\n        print(first)\n    }\n\n    fn walk(mut self) {\n        const p = self.kids[0].parent!.get()!\n        for item in p.items {\n            self.items.clear()\n            print(item)\n        }\n    }\n\n    fn show(mut self) {\n        const p = self.kids[0].parent!.get()!\n        both(p.items, mut self.items)\n    }\n}\n\nfn both(items: [String], mut mine: List<String>) {\n    mine.clear()\n    print(items)\n}\n\nfn main() {\n    const n = shared mut Node { items: [\"x\".copy()], kids: [] }\n    n.kids.push(Child { parent: weak n })\n    n.walk()\n}\n",
            "a `shared mut` value was viewed while a call was changing it",
            ":18:21",
        ),
        (
            "struct Child {\n    parent: weak mut Node?\n}\n\nstruct Node {\n    items: List<String>\n    kids: List<Child>\n\n    fn wipe(mut self) {\n        const p = self.kids[0].parent!.get()!\n        const first = p.items[0]\n        self.items.clear()\n        print(first)\n    }\n\n    fn walk(mut self) {\n        const p = self.kids[0].parent!.get()!\n        for item in p.items {\n            self.items.clear()\n            print(item)\n        }\n    }\n\n    fn show(mut self) {\n        const p = self.kids[0].parent!.get()!\n        both(p.items, mut self.items)\n    }\n}\n\nfn both(items: [String], mut mine: List<String>) {\n    mine.clear()\n    print(items)\n}\n\nfn main() {\n    const n = shared mut Node { items: [\"x\".copy()], kids: [] }\n    n.kids.push(Child { parent: weak n })\n    n.show()\n}\n",
            "a `shared mut` value was viewed while a call was changing it",
            ":26:14",
        ),
        // A builtin that changes one part of an object copies from another part of the same
        // object, reached through a second handle: what it copies from is held while it runs.
        (
            "struct Doc {\n    text: String\n    nums: List<i64>\n}\n\nfn merge(dst: shared mut Doc, src: shared mut Doc) {\n    dst.text.push(src.text)\n}\n\nfn main() {\n    const a = shared mut Doc { text: \"hello world, this is some text\".copy(), nums: [1, 2, 3] }\n    const b = a\n    merge(a, b)\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":7:5",
        ),
        (
            "struct Doc {\n    text: String\n    nums: List<i64>\n}\n\nfn merge(dst: shared mut Doc, src: shared mut Doc) {\n    dst.nums.extend(src.nums)\n}\n\nfn main() {\n    const a = shared mut Doc { text: \"hello world, this is some text\".copy(), nums: [1, 2, 3] }\n    const b = a\n    merge(a, b)\n}\n",
            "a `shared mut` value was changed while a call was using it",
            ":7:5",
        ),
    ];
    for (i, (src, msg, at)) in cases.iter().enumerate() {
        let path = dir.join(format!("trap{}.uni", i));
        std::fs::write(&path, src).unwrap();
        let out = uni(&["run", path.to_str().unwrap()]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "{}", stderr);
        assert!(stderr.contains(msg) && stderr.contains(at), "case {}: {}", i, stderr);
    }
    // A plain release build keeps the `shared mut` checks, at the same places.
    for (i, (src, msg, at)) in cases.iter().enumerate().skip(10) {
        let path = dir.join(format!("release{}.uni", i));
        std::fs::write(&path, src).unwrap();
        let out = uni(&["run", "--release", path.to_str().unwrap()]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "case {}: {}", i, stderr);
        assert!(stderr.contains(msg) && stderr.contains(at), "case {}: {}", i, stderr);
    }
    // A release build leaves out the checks that cannot fail, with their counters: the loop
    // over `node.children` calls `visit`, which changes only `visits`. A debug build has them.
    let path = dir.join("visit.uni");
    std::fs::write(&path, "struct Node {\n    visits: i64\n    children: List<shared mut Node>\n}\n\nfn visit(node: shared mut Node): i64 {\n    node.visits += 1\n    var n = 1\n    for child in node.children {\n        n += visit(child)\n    }\n    return n\n}\n\nfn main() {\n    const root = shared mut Node { visits: 0, children: [] }\n    root.children.push(shared mut Node { visits: 0, children: [] })\n    print(visit(root))\n}\n").unwrap();
    for (release, counted) in [(true, false), (false, true)] {
        let c = dir.join("visit.c");
        let mut args = vec!["build", "--emit-c", path.to_str().unwrap(), "-o", c.to_str().unwrap()];
        if release {
            args.insert(1, "--release");
        }
        let built = uni(&args);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let text = std::fs::read_to_string(&c).unwrap();
        assert_eq!(text.contains("->ver[") || text.contains("uni_view_check(uni_ver"), counted, "release {}:\n{}", release, text);
    }
    // And never stops a program the compiler accepts through one handle.
    let out = uni(&["run", "--release", "compiler/tests/programs/shared_mut_views.uni"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), read("compiler/tests/programs/shared_mut_views.out"), "{}", String::from_utf8_lossy(&out.stderr));
    // `--checked` keeps the checks in an optimised build.
    let path = dir.join("checked.uni");
    std::fs::write(&path, cases[10].0).unwrap();
    let out = uni(&["run", "--release", "--checked", path.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{}", stderr);
    assert!(stderr.contains(cases[10].1), "{}", stderr);
    let _ = std::fs::remove_dir_all(&dir);
}

/// §15/traps §15/bounds: every build stops on an index or slice out of bounds, with the same
/// message at the same place: a debug build, a plain release build and a `--checked` one. A
/// release build's `for` loop that tests its range once, before the loop, still stops at the
/// index that is out of bounds, after the passes before it.
#[test]
fn bounds_traps_in_every_build() {
    let dir = std::env::temp_dir().join(format!("uni-bounds-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("fn main() {\n    const items = List<i64>.filled(0, 3)\n    var i = 3\n    print(items[i])\n}\n", "index 3 is out of bounds for length 3", ":4:11"),
        ("fn main() {\n    var items = [1, 2, 3]\n    var i = -1\n    items[i] = 4\n}\n", "index -1 is out of bounds for length 3", ":4:5"),
        ("fn at(items: [i64], i: i64): i64 {\n    return items[i]\n}\nfn main() {\n    print(at([1, 2], 2))\n}\n", "index 2 is out of bounds for length 2", ":2:12"),
        ("fn main() {\n    const text = \"abc\"\n    var i = 5\n    print(text[i])\n}\n", "index 5 is out of bounds for length 3", ":4:11"),
        ("fn main() {\n    var name = String.new()\n    name.push(\"ab\")\n    print(name[2])\n}\n", "index 2 is out of bounds for length 2", ":4:11"),
        ("fn main() {\n    const items = List<i64>.filled(0, 3)\n    var hi = 4\n    print(items[1..hi])\n}\n", "slice 1..4 is out of bounds for length 3", ":4:11"),
        ("fn main() {\n    const text = \"abc\"\n    var lo = 2\n    print(text[lo..1])\n}\n", "slice 2..1 is out of bounds for length 3", ":4:11"),
        ("fn main() {\n    const items = [1, 2, 3]\n    var hi = 3\n    print(items[0..=hi])\n}\n", "slice 0..4 is out of bounds for length 3", ":4:11"),
        ("fn main() {\n    var items = List<i64>.filled(0, 3)\n    items.swap(0, 3)\n}\n", "index 3 is out of bounds for length 3", ":3:5"),
        ("fn main() {\n    var items = List<i64>.filled(0, 3)\n    items.insert(4, 1)\n}\n", "insert position 4 is out of bounds for length 3", ":3:5"),
        ("fn main() {\n    var items = List<i64>.filled(0, 3)\n    print(items.remove(3))\n}\n", "index 3 is out of bounds for length 3", ":3:11"),
        // Loops over the indexes, whose range a release build tests before the loop.
        ("fn main() {\n    const items = [1, 2, 3]\n    var n = 3\n    for i in 0..=n {\n        print(items[i])\n    }\n}\n", "index 3 is out of bounds for length 3", ":5:15"),
        ("fn main() {\n    var items = List<i64>.filled(7, 3)\n    var n = 5\n    for i in (1..n).step(2) {\n        items[i] += 1\n        print(items.len)\n    }\n}\n", "index 3 is out of bounds for length 3", ":5:9"),
        ("fn sum(items: [i64], lo: i64): i64 {\n    var s = 0\n    for i in lo..items.len {\n        s += items[i]\n    }\n    return s\n}\nfn main() {\n    print(sum([1, 2], -1))\n}\n", "index -1 is out of bounds for length 2", ":4:14"),
    ];
    for (i, (src, msg, at)) in cases.iter().enumerate() {
        let path = dir.join(format!("bounds{}.uni", i));
        std::fs::write(&path, src).unwrap();
        for mode in [&["run"][..], &["run", "--release"], &["run", "--release", "--checked"]] {
            let mut args = mode.to_vec();
            args.push(path.to_str().unwrap());
            let out = uni(&args);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "case {} {:?}: {}", i, mode, stderr);
            assert!(stderr.contains(&format!("panic: {}", msg)) && stderr.contains(at), "case {} {:?}: {}", i, mode, stderr);
        }
    }
    // What ran before the index out of bounds ran, in a release build too.
    let out = uni(&["run", "--release", dir.join("bounds11.uni").to_str().unwrap()]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n2\n3\n");
    let out = uni(&["run", "--release", dir.join("bounds12.uni").to_str().unwrap()]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// §15/traps §15/release-traps: every build stops on an integer division or remainder by zero
/// and on `!` of `None`, with the same message at the same place: a debug build, a plain release
/// build and a `--checked` one. A release build used to divide by zero with a bare SIGFPE and to
/// carry on from `!` with a zero value. What ran before still ran.
#[test]
fn division_and_unwrap_trap_in_every_build() {
    let dir = std::env::temp_dir().join(format!("uni-release-traps-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("fn main() {\n    print(\"before\")\n    var z = 0\n    print(10 / z)\n}\n", "division by zero: 10 / 0", ":4:11"),
        ("fn main() {\n    print(\"before\")\n    var z: u8 = 0\n    const a: u8 = 7\n    print(a % z)\n}\n", "division by zero: 7 % 0", ":5:11"),
        ("fn main() {\n    print(\"before\")\n    var z: i32 = 0\n    var a: i32 = -3\n    a /= z\n    print(a)\n}\n", "division by zero: -3 / 0", ":5:7"),
        ("fn main() {\n    print(\"before\")\n    var z = 0\n    var a = 9\n    a %= z\n    print(a)\n}\n", "division by zero: 9 % 0", ":5:7"),
        ("fn get(): i64? {\n    return None\n}\nfn main() {\n    print(\"before\")\n    print(get()!)\n}\n", "unwrapped `None` with `!`", ":6:11"),
        ("fn main() {\n    print(\"before\")\n    var name: String? = None\n    print(name!.len)\n}\n", "unwrapped `None` with `!`", ":4:11"),
        ("struct Node {\n    next: Box<Node>?\n}\nfn main() {\n    print(\"before\")\n    const n = Node { next: None }\n    print(n.next!.next.is_none())\n}\n", "unwrapped `None` with `!`", ":7:11"),
    ];
    for (i, (src, msg, at)) in cases.iter().enumerate() {
        let path = dir.join(format!("trap{}.uni", i));
        std::fs::write(&path, src).unwrap();
        for mode in [&["run"][..], &["run", "--release"], &["run", "--release", "--checked"]] {
            let mut args = mode.to_vec();
            args.push(path.to_str().unwrap());
            let out = uni(&args);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "case {} {:?}: {}", i, mode, stderr);
            assert!(stderr.contains(&format!("panic: {}", msg)) && stderr.contains(at), "case {} {:?}: {}", i, mode, stderr);
            assert_eq!(String::from_utf8_lossy(&out.stdout), "before\n", "case {} {:?}", i, mode);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// §14/get-unchecked-builds: `get_unchecked` out of bounds stops a debug build, `uni test`
/// and a `--checked` build as `x[i]` does; a plain release build leaves its check out of the C
/// and keeps the one of `x[i]` beside it.
#[test]
fn get_unchecked_is_checked_outside_release() {
    let dir = std::env::temp_dir().join(format!("uni-unchecked-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("fn main() {\n    var items = [1, 2, 3]\n    var i = 3\n    unsafe {\n        print(items.get_unchecked(i))\n    }\n}\n", "index 3 is out of bounds for length 3", ":5:15"),
        ("fn main() {\n    var items = List<i64>.filled(0, 2)\n    var i = 2\n    unsafe {\n        items.get_unchecked(i) = 1\n    }\n}\n", "index 2 is out of bounds for length 2", ":5:9"),
        ("fn main() {\n    const text = \"abc\"\n    var hi = 4\n    unsafe {\n        print(text.get_unchecked(1..hi))\n    }\n}\n", "slice 1..4 is out of bounds for length 3", ":5:15"),
    ];
    for (i, (src, msg, at)) in cases.iter().enumerate() {
        let path = dir.join(format!("unchecked{}.uni", i));
        std::fs::write(&path, src).unwrap();
        for mode in [&["run"][..], &["run", "--release", "--checked"]] {
            let mut args = mode.to_vec();
            args.push(path.to_str().unwrap());
            let out = uni(&args);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "case {} {:?}: {}", i, mode, stderr);
            assert!(stderr.contains(&format!("panic: {}", msg)) && stderr.contains(at), "case {} {:?}: {}", i, mode, stderr);
        }
    }
    let path = dir.join("unchecked_test.uni");
    std::fs::write(&path, "fn third(items: [i64]): i64 {\n    unsafe {\n        return items.get_unchecked(2)\n    }\n}\n\ntest \"third\" {\n    assert third([1, 2]) == 0\n}\n").unwrap();
    let out = uni(&["test", path.to_str().unwrap()]);
    let all = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && all.contains("index 2 is out of bounds for length 2"), "{}", all);
    // The C of a release build: `items[i]` is checked, `items.get_unchecked(j)` is not.
    let path = dir.join("emit.uni");
    std::fs::write(&path, "fn pick(items: [i64], i: i64, j: i64): i64 {\n    unsafe {\n        return items[i] + items.get_unchecked(j)\n    }\n}\n\nfn main() {\n    print(pick([1, 2, 3], 0, 2))\n}\n").unwrap();
    for (release, checks) in [(true, 1), (false, 2)] {
        let c = dir.join("emit.c");
        let mut args = vec!["build", "--emit-c", path.to_str().unwrap(), "-o", c.to_str().unwrap()];
        if release {
            args.insert(1, "--release");
        }
        let built = uni(&args);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let text = std::fs::read_to_string(&c).unwrap();
        let start = text.find("fn_pick(uni_Slice_i64 items_, int64_t i_, int64_t j_) {").expect("pick");
        let body = &text[start..start + text[start..].find("\n}\n").unwrap()];
        assert_eq!(body.matches("uni_check_index(").count(), checks, "release {}:\n{}", release, body);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// §5/top-level: a constant table, an array of literals, is static data that indexing reads in
/// place. Its C is written once however many places index it, slice it or read it unchecked,
/// where each use used to copy the whole array into a temporary; an index out of bounds still
/// stops the program.
#[test]
fn constant_tables_are_kept_once() {
    let dir = std::env::temp_dir().join(format!("uni-tables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let values: Vec<String> = (0..300).map(|i| (7000 + i).to_string()).collect();
    let src = format!(
        "const TABLE: [u16; 300] = [{}]\n\nfn at(i: i64): u16 {{\n    return TABLE[i]\n}}\n\nfn fast(i: i64): u16 {{\n    unsafe {{\n        return TABLE.get_unchecked(i)\n    }}\n}}\n\nfn all(): [u16] {{\n    return TABLE\n}}\n\nfn main() {{\n    var sum = 0\n    for i in 0..300 {{\n        sum += at(i) as i64 + fast(i) as i64\n    }}\n    print(sum)\n    print(all()[299])\n    print(at(sum - sum + 300))\n}}\n",
        values.join(", ")
    );
    let path = dir.join("tables.uni");
    std::fs::write(&path, src).unwrap();
    for release in [false, true] {
        let c = dir.join("tables.c");
        let mut args = vec!["build", "--emit-c", path.to_str().unwrap(), "-o", c.to_str().unwrap()];
        if release {
            args.insert(1, "--release");
        }
        let built = uni(&args);
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let text = std::fs::read_to_string(&c).unwrap();
        assert_eq!(text.matches("7000, 7001, 7002").count(), 1, "release {}: the table is written more than once", release);
        let mut run = vec!["run", path.to_str().unwrap()];
        if release {
            run.insert(1, "--release");
        }
        let out = uni(&run);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "4289700\n7299\n", "release {}", release);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.code() == Some(101) && stderr.contains("index 300 is out of bounds for length 300"), "release {}: {}", release, stderr);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file of tests has no `main`: `uni check` and `uni test` take it, and `uni build` (with
/// `--emit-c` too) and `uni run` say that a program needs one.
#[test]
fn tests_without_main() {
    let dir = std::env::temp_dir().join(format!("uni-no-main-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("only_tests.uni");
    std::fs::write(&path, "test \"adds\" {\n    assert 1 + 1 == 2\n}\n").unwrap();
    let p = path.to_str().unwrap();
    let exe = dir.join("only_tests");
    assert!(uni(&["check", p]).status.success());
    assert!(uni(&["test", p]).status.success());
    for args in [vec!["build", "--emit-c", p, "-o", "-"], vec!["build", p, "-o", exe.to_str().unwrap()], vec!["run", p]] {
        let out = uni(&args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{:?}: {}", args, stderr);
        assert!(stderr.contains("E0502") && stderr.contains("uni test"), "{:?}: {}", args, stderr);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Programs of several files that must not compile: each folder in `compiler/tests/modules/`,
/// with the exact output of `uni check` beside it.
#[test]
fn module_errors() {
    let dir = root().join("compiler/tests/modules");
    let mut failures = vec![];
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let out = uni(&["check", &format!("compiler/tests/modules/{}", name)]);
        let want = read(&format!("compiler/tests/modules/{}.expected", name));
        let got = String::from_utf8_lossy(&out.stderr);
        if got != want || out.status.success() {
            failures.push(format!("{}:\n--- got\n{}--- want\n{}", name, got, want));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Applying a fix may edit another file of the program; the program must then compile.
#[test]
fn module_fixes_compile() {
    let base = root().join("compiler/tests/modules");
    let tmp = std::env::temp_dir().join(format!("uni-module-fix-{}", std::process::id()));
    for entry in std::fs::read_dir(&base).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let rel = format!("compiler/tests/modules/{}", name);
        let out = uni(&["check", "--json", &rel]);
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let Some(first) = text.lines().next() else { continue };
        let Json::Arr(fixes) = parse_json(first).get("fixes").clone() else { continue };
        for (i, fix) in fixes.iter().enumerate() {
            let copy = tmp.join(format!("{}_{}", name, i));
            copy_dir(&path, &copy);
            let Json::Arr(edits) = fix.get("edits") else { panic!() };
            // Group the edits by file, then apply each file's from the end.
            let mut files: Vec<String> = edits.iter().map(|e| e.str("file")).collect();
            files.sort();
            files.dedup();
            for f in files {
                let inside = f.strip_prefix(&format!("{}/", rel)).unwrap_or(&f).to_string();
                let target = copy.join(&inside);
                let src = std::fs::read_to_string(&target).unwrap();
                let mine: Vec<Json> = edits.iter().filter(|e| e.str("file") == f).map(|e| e.clone()).collect();
                std::fs::write(&target, apply_edits(&src, &mine)).unwrap();
            }
            let r = uni(&["check", copy.to_str().unwrap()]);
            assert!(r.status.success(), "fix {} of {} does not compile:\n{}", i + 1, name, String::from_utf8_lossy(&r.stderr));
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let p = entry.unwrap().path();
        let dest = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            std::fs::copy(&p, &dest).unwrap();
        }
    }
}

/// Every program in the repository is in the canonical format, so formatting changes nothing.
#[test]
fn formatting_is_canonical() {
    // The syntax errors of the conformance suite and of `errors` are not programs the formatter
    // could keep the meaning of; every other file of them is checked.
    let mut paths: Vec<String> = ["examples", "bench"].iter().map(|s| s.to_string()).collect();
    for entry in std::fs::read_dir(root().join("compiler/tests")).unwrap() {
        let p = entry.unwrap().path();
        let rel = p.strip_prefix(root()).unwrap().to_str().unwrap().to_string();
        if p.is_dir() && !rel.ends_with("/conformance") && !rel.ends_with("/errors") {
            paths.push(rel);
        }
    }
    let files = ["conformance", "errors"].into_iter().flat_map(|dir| std::fs::read_dir(root().join("compiler/tests").join(dir)).unwrap());
    for entry in files {
        let p = entry.unwrap().path();
        let syntax_error = std::fs::read_to_string(p.with_extension("expected")).map(|e| e.contains("error[E0001]")).unwrap_or(false);
        if (p.is_dir() || p.extension().is_some_and(|e| e == "uni")) && !syntax_error {
            paths.push(p.strip_prefix(root()).unwrap().to_str().unwrap().to_string());
        }
    }
    let mut args = vec!["fmt", "--check"];
    args.extend(paths.iter().map(|s| s.as_str()));
    let out = uni(&args);
    assert!(out.status.success(), "not formatted:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// Badly laid out input becomes exactly the expected text, and formatting it again changes nothing.
#[test]
fn formatting_messy_input() {
    let dir = std::env::temp_dir().join(format!("uni-fmt-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for entry in std::fs::read_dir(root().join("compiler/tests/fmt")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().map(|e| e != "input").unwrap_or(true) {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let file = dir.join(format!("{}.uni", name));
        std::fs::copy(&path, &file).unwrap();
        for _ in 0..2 {
            let out = uni(&["fmt", file.to_str().unwrap()]);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), read(&format!("compiler/tests/fmt/{}.expected", name)), "{}", name);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A multi-line string that never ends is left alone: formatting it again would add a line each
/// time (found by uni-fuzz).
#[test]
fn formatting_refuses_unterminated_string() {
    let dir = std::env::temp_dir().join(format!("uni-fmt-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("open.uni");
    let text = "fn main() {\n    const s: String = \"\"\"\n        abc\n        last ";
    std::fs::write(&file, text).unwrap();
    let out = uni(&["fmt", file.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unterminated multi-line string"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `uni explain`: every wrong example fails with exactly its code; every right one compiles.
#[test]
fn explain_examples() {
    let dir = std::env::temp_dir().join(format!("uni-explain-test-{}", std::process::id()));
    let out = uni(&["explain", "--write-examples", dir.to_str().unwrap()]);
    assert!(out.status.success());
    let mut failures = vec![];
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let (code, kind) = name.split_once('_').unwrap();
        let r = uni(&["check", path.to_str().unwrap()]);
        let stderr = String::from_utf8_lossy(&r.stderr).to_string();
        if kind == "right" && (!r.status.success() || stderr.contains("warning[")) {
            failures.push(format!("{} right example does not compile, or warns:\n{}", code, stderr));
        }
        if kind == "wrong" {
            // An error's wrong example fails with its code; a warning's builds and warns.
            if code.starts_with('W') && !r.status.success() {
                failures.push(format!("{} wrong example does not compile:\n{}", code, stderr));
            }
            let codes: std::collections::BTreeSet<&str> = stderr.lines().filter_map(|l| l.strip_prefix("error[").or_else(|| l.strip_prefix("warning["))).map(|l| &l[..5]).collect();
            if codes.len() != 1 || !codes.contains(code) {
                failures.push(format!("{} wrong example reports {:?}", code, codes));
            }
        }
    }
    let f = uni(&["fmt", "--check", dir.to_str().unwrap()]);
    if !f.status.success() {
        failures.push(format!("examples are not canonically formatted:\n{}", String::from_utf8_lossy(&f.stdout)));
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let e = uni(&["explain", "E0201"]);
    assert!(String::from_utf8_lossy(&e.stdout).starts_with("E0201: modifying a `const` binding\n"));
}

/// `uni fix` applies every safe fix, across files, until the program compiles.
#[test]
fn fix_applies_safe_fixes() {
    let dir = std::env::temp_dir().join(format!("uni-fix-project-{}", std::process::id()));
    copy_dir(&root().join("compiler/tests/fix/project"), &dir);
    let out = uni(&["fix", dir.to_str().unwrap()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "applied 4 fixes\n");
    let run = uni(&["run", dir.join("main.uni").to_str().unwrap()]);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "5 2 2.0 42\n", "{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `uni test` and `uni check` on folders: every file, each folder with a `main.uni` a program.
#[test]
fn folders() {
    let t = uni(&["test", "examples", "--filter", "parse_port"]);
    assert_eq!(
        String::from_utf8_lossy(&t.stdout),
        "examples/19_tests.uni\nok      parse_port accepts valid ports\nok      parse_port rejects bad input\n2 passed, 0 failed (in 1 file)\n"
    );
    let c = uni(&["check", "examples/23_modules", "examples/22_files.uni", "compiler/tests/programs"]);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let e = uni(&["check", "compiler/tests/errors"]);
    assert!(!e.status.success());
    // An error in a file that others import, and that is checked on its own too, is told once.
    let dir = std::env::temp_dir().join(format!("uni-folders-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("shapes")).unwrap();
    std::fs::write(dir.join("uni.toml"), "[package]\nname = \"app\"\n").unwrap();
    std::fs::write(dir.join("main.uni"), "import shapes.square\n\nfn main() {\n    square.draw()\n}\n").unwrap();
    std::fs::write(dir.join("shapes/square.uni"), "import shapes.line\n\npub fn draw() {\n    line.draw()\n}\n\nfn side(): i64 {\n    return 1\n}\n").unwrap();
    std::fs::write(dir.join("shapes/line.uni"), "import shapes.square\n\npub fn draw() {\n    print(square.side())\n}\n").unwrap();
    let e = uni(&["check", dir.to_str().unwrap()]);
    let err = String::from_utf8_lossy(&e.stderr).to_string();
    assert_eq!(err.matches("error[").count(), 1, "{}", err);
    assert!(err.contains("`side` is private to module `shapes.square`"), "{}", err);
    // The same where the folder is reached through a link, as macOS's temporary folder is.
    let link = std::env::temp_dir().join(format!("uni-folders-link-{}", std::process::id()));
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let e = uni(&["check", link.to_str().unwrap()]);
    let err = String::from_utf8_lossy(&e.stderr).to_string();
    let _ = std::fs::remove_file(&link);
    assert_eq!(err.matches("error[").count(), 1, "{}", err);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The CSV benchmark at a small size: the same results as `examples/25_csv_benchmark.out`, in
/// a debug build with every check on, and in a release build.
#[test]
fn csv_benchmark() {
    let want = read("examples/25_csv_benchmark.out");
    let debug = uni(&["run", "examples/25_csv_benchmark.uni", "2", "quiet"]);
    assert_eq!(String::from_utf8_lossy(&debug.stdout), want, "{}", String::from_utf8_lossy(&debug.stderr));
    let release = uni(&["run", "--release", "examples/25_csv_benchmark.uni", "2", "quiet"]);
    assert_eq!(String::from_utf8_lossy(&release.stdout), want, "{}", String::from_utf8_lossy(&release.stderr));
    // With timings: one line per phase, a total and the peak memory.
    let timed = uni(&["run", "--release", "examples/25_csv_benchmark.uni", "1"]);
    let out = String::from_utf8_lossy(&timed.stdout).to_string();
    for phase in ["generate", "write", "read", "parse", "sums", "groups", "sort", "fibonacci", "recursion", "threads", "total", "peak memory"] {
        assert!(out.lines().any(|l| l.starts_with(phase)), "no `{}` line in:\n{}", phase, out);
    }
}

/// The build cache: an unchanged program is not built again, a changed one is, and
/// `UNI_NO_CACHE` and `uni clean` do what they say.
#[test]
fn build_cache() {
    let dir = std::env::temp_dir().join(format!("uni-cache-test-{}", std::process::id()));
    let cache = dir.join("cache");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.uni");
    let run = |no_cache: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
        c.args(["run", file.to_str().unwrap()]).env("UNI_CACHE_DIR", &cache);
        if no_cache {
            c.env("UNI_NO_CACHE", "1");
        }
        String::from_utf8_lossy(&c.output().unwrap().stdout).to_string()
    };
    // Executables: the files at the top. Object files and the runtime are in folders below.
    let entries = || std::fs::read_dir(&cache).map(|d| d.filter(|e| e.as_ref().is_ok_and(|e| e.path().is_file())).count()).unwrap_or(0);
    std::fs::write(&file, "fn main() {\n    print(1)\n}\n").unwrap();
    assert_eq!(run(true), "1\n");
    assert_eq!(entries(), 0, "UNI_NO_CACHE=1 stores nothing");
    assert_eq!(run(false), "1\n");
    assert_eq!(entries(), 1);
    assert_eq!(run(false), "1\n");
    assert_eq!(entries(), 1, "the second run uses the cached build");
    std::fs::write(&file, "fn main() {\n    print(2)\n}\n").unwrap();
    assert_eq!(run(false), "2\n", "a changed file is built again");
    assert_eq!(entries(), 2);
    let clean = Command::new(env!("CARGO_BIN_EXE_uni")).arg("clean").env("UNI_CACHE_DIR", &cache).output().unwrap();
    assert!(String::from_utf8_lossy(&clean.stdout).starts_with("removed 2 cached builds"));
    assert_eq!(entries(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Output for people: colors and symbols when forced on (as on a terminal), none with
/// `NO_COLOR`, and plain text through a pipe.
/// `uni check`, `fmt`, `fix` and `clean` refuse an option they do not have, before doing anything.
#[test]
fn unknown_options_are_refused() {
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_uni"))
            .args(args)
            .current_dir(root())
            .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
            .output()
            .unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stderr).to_string())
    };
    let good = "examples/01_hello.uni";
    for cmd in ["check", "fmt", "fix", "clean"] {
        let (code, err) = run(&[cmd, "--no-such-option", good]);
        assert_eq!(code, Some(2), "uni {}: {}", cmd, err);
        assert!(err.contains(&format!("`uni {}` has no option `--no-such-option`", cmd)), "{}", err);
    }
    // Every option `uni check` does have still works.
    for args in [&["check", "--json", good][..], &["check", "--target", "macos", good], &["check", "--all-targets", good]] {
        let (code, err) = run(args);
        assert_eq!(code, Some(0), "{:?}: {}", args, err);
    }
}

#[test]
fn terminal_output() {
    let run = |args: &[&str], envs: &[(&str, &str)]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
        c.args(args).current_dir(root()).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"));
        for (k, v) in envs {
            c.env(k, v);
        }
        let o = c.output().unwrap();
        (String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).to_string())
    };
    let bad = "examples/errors/const_assign.uni";
    let (_, plain) = run(&["check", bad], &[]);
    assert!(plain.starts_with("error[E0201]") && !plain.contains('\x1b') && !plain.contains('✗'), "{}", plain);
    let (_, fancy) = run(&["check", bad], &[("FORCE_COLOR", "1")]);
    assert!(fancy.contains("\x1b[1;31merror[E0201]\x1b[0m") && fancy.contains("✗") && fancy.contains("1 error"), "{}", fancy);
    let (_, mono) = run(&["check", bad], &[("FORCE_COLOR", "1"), ("NO_COLOR", "1")]);
    assert!(!mono.contains('\x1b') && mono.contains("✗ 1 error"), "{}", mono);
    let (out, _) = run(&["test", "examples/19_tests.uni"], &[("FORCE_COLOR", "1"), ("NO_COLOR", "1")]);
    assert!(out.contains("  ✓ parse_port accepts valid ports") && out.contains("passed") && out.contains("1 file"), "{}", out);
    let (out, _) = run(&["test", "examples/19_tests.uni"], &[]);
    assert!(out.contains("ok      parse_port accepts valid ports") && !out.contains('✓'), "{}", out);
    let (help, _) = run(&["help"], &[]);
    assert!(help.contains("Run and build") && help.contains("clean") && !help.contains('\x1b'), "{}", help);
    let (_, ok) = run(&["check", "examples/01_hello.uni"], &[("FORCE_COLOR", "1"), ("NO_COLOR", "1")]);
    assert!(ok.starts_with("✓ No errors in 1 file"), "{}", ok);
}

/// The package manager end to end, with git repositories made on the spot: minimal version
/// selection, the lock, building offline, `update`, `remove`, path dependencies and a
/// tampered cache.
#[test]
fn packages() {
    let base = std::env::temp_dir().join(format!("uni-pkg-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let home = base.join("home");
    let run = |dir: &Path, prog: &str, args: &[&str]| -> Output {
        let mut c = Command::new(if prog == "uni" { env!("CARGO_BIN_EXE_uni") } else { prog });
        c.args(args).current_dir(dir).env("UNI_HOME", &home);
        for (k, v) in [("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@t"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@t"), ("GIT_CONFIG_GLOBAL", "/dev/null")] {
            c.env(k, v);
        }
        let o = c.output().unwrap();
        assert!(o.status.success() || prog == "uni", "{} {:?} failed: {}", prog, args, String::from_utf8_lossy(&o.stderr));
        o
    };
    let write = |p: &Path, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    let ok = |o: &Output| {
        assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    // `json` has versions 1.0.0, 1.1.0 and 2.0.0; `words` needs json 1.1.0 or newer.
    let json = base.join("json");
    write(&json.join("uni.toml"), "[package]\nname = \"json\"\nversion = \"1.0.0\"\n");
    write(&json.join("json.uni"), "pub fn version(): str {\n    return \"1.0\"\n}\n");
    write(&json.join("parser.uni"), "pub fn number(text: str): i64 {\n    return i64.parse(text) ?? -1\n}\n");
    run(&json, "git", &["init", "-q"]);
    run(&json, "git", &["add", "-A"]);
    run(&json, "git", &["commit", "-qm", "1.0"]);
    run(&json, "git", &["tag", "v1.0.0"]);
    for v in ["1.1", "2.0"] {
        write(&json.join("json.uni"), &format!("pub fn version(): str {{\n    return \"{}\"\n}}\n", v));
        run(&json, "git", &["commit", "-qam", v]);
        run(&json, "git", &["tag", &format!("v{}.0", v)]);
    }
    let words = base.join("words");
    write(&words.join("uni.toml"), &format!("[package]\nname = \"words\"\nversion = \"1.0.0\"\n\n[dependencies]\njson = {{ git = \"{}\", version = \"1.1.0\" }}\n", json.display()));
    write(&words.join("words.uni"), "import pkg json\nimport helpers\n\npub fn describe(): String {\n    return \"words on json {json.version()}{helpers.mark()}\"\n}\n");
    write(&words.join("helpers.uni"), "pub fn mark(): str {\n    return \"!\"\n}\n");
    run(&words, "git", &["init", "-q"]);
    run(&words, "git", &["add", "-A"]);
    run(&words, "git", &["commit", "-qm", "1.0"]);
    run(&words, "git", &["tag", "v1.0.0"]);
    let local = base.join("local");
    write(&local.join("local.uni"), "pub fn greet(): str {\n    return \"local\"\n}\n");

    ok(&run(&base, "uni", &["new", "app"]));
    let app = base.join("app");
    ok(&run(&app, "uni", &["add", "json", json.to_str().unwrap(), "1.0.0"]));
    // The name comes from the package's own uni.toml.
    assert!(ok(&run(&app, "uni", &["add", words.to_str().unwrap()])).starts_with("added words 1.0.0"));
    ok(&run(&app, "uni", &["add", "local", "--path", "../local"]));
    write(
        &app.join("main.uni"),
        "import pkg json\nimport pkg json.parser\nimport pkg words\nimport pkg local\n\nfn main() {\n    print(json.version())\n    print(parser.number(\"41\") + 1)\n    print(words.describe())\n    print(local.greet())\n}\n",
    );
    // `words` needs json 1.1.0, so the build uses 1.1.0 although the app asks for 1.0.0.
    let want = "1.1\n42\nwords on json 1.1!\nlocal\n";
    assert_eq!(ok(&run(&app, "uni", &["run", "."])), want);
    let lock = std::fs::read_to_string(app.join("uni.lock")).unwrap();
    assert!(lock.contains("version = \"1.1.0\"") && lock.contains("used = false"), "{}", lock);
    // With the lock and the cache, the repositories are not needed.
    std::fs::rename(&json, base.join("json.away")).unwrap();
    assert_eq!(ok(&run(&app, "uni", &["run", "."])), want);
    std::fs::rename(base.join("json.away"), &json).unwrap();
    assert!(ok(&run(&app, "uni", &["deps"])).contains("json 1.1.0"));
    // `uni fetch` downloads what the lock names; here it is all cached already.
    ok(&run(&app, "uni", &["fetch"]));
    // `update` moves to the newest release with the same major version, never 2.0.0.
    assert!(ok(&run(&app, "uni", &["update", "json"])).contains("json 1.0.0 -> 1.1.0"));
    // A cache that no longer matches the lock is refused.
    let commit = lock.split("commit = \"").nth(2).unwrap().split('"').next().unwrap().to_string();
    let mut tampered = false;
    for e in std::fs::read_dir(home.join("pkg")).unwrap() {
        let d = e.unwrap().path().join(&commit);
        if d.is_dir() {
            let f = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().map(|x| x == "uni").unwrap_or(false)).unwrap();
            std::fs::write(&f, std::fs::read_to_string(&f).unwrap() + "// changed\n").unwrap();
            tampered = true;
        }
    }
    assert!(tampered);
    let t = run(&app, "uni", &["run", "."]);
    assert!(!t.status.success() && String::from_utf8_lossy(&t.stderr).contains("do not match uni.lock"));
    let _ = std::fs::remove_dir_all(home.join("pkg"));
    // Several `uni` processes fetching the same new packages at once each make their own
    // folder, and the first to finish puts it in place.
    let _ = std::fs::remove_dir_all(home.join("git"));
    let fetches: Vec<std::process::Child> = (0..4)
        .map(|_| {
            Command::new(env!("CARGO_BIN_EXE_uni")).arg("fetch").current_dir(&app).env("UNI_HOME", &home).env("GIT_CONFIG_GLOBAL", "/dev/null").stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap()
        })
        .collect();
    for f in fetches {
        ok(&f.wait_with_output().unwrap());
    }
    assert_eq!(ok(&run(&app, "uni", &["run", "."])), want);
    let left: Vec<String> = std::fs::read_dir(home.join("git")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.contains(".tmp")).collect();
    assert!(left.is_empty(), "{:?}", left);
    // A revision is never taken for an option of git's, nor a commit in the lock.
    let r = run(&app, "uni", &["add", "json2", json.to_str().unwrap(), "--rev", "--output=x"]);
    assert!(!r.status.success() && String::from_utf8_lossy(&r.stderr).contains("not a branch, tag or commit"), "{}", String::from_utf8_lossy(&r.stderr));
    let good = std::fs::read_to_string(app.join("uni.lock")).unwrap();
    std::fs::write(app.join("uni.lock"), good.replacen(&format!("commit = \"{}\"", commit), "commit = \"--output=../pwned\"", 1)).unwrap();
    let _ = std::fs::remove_dir_all(home.join("pkg"));
    let r = run(&app, "uni", &["fetch"]);
    assert!(!r.status.success() && String::from_utf8_lossy(&r.stderr).contains("is not a commit"), "{}", String::from_utf8_lossy(&r.stderr));
    std::fs::write(app.join("uni.lock"), good).unwrap();
    ok(&run(&app, "uni", &["remove", "local"]));
    let r = run(&app, "uni", &["check", "."]);
    assert!(String::from_utf8_lossy(&r.stderr).contains("error[E0507]: no dependency named `local`"));
    let _ = std::fs::remove_dir_all(&base);
}

/// `io.read_line` and `io.read_all` with input piped in.
#[test]
fn standard_input() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("uni-stdin-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stdin.uni");
    let src = "import io\n\nfn main() {\n    var total = 0\n    while true {\n        const line = io.read_line() ?? \"end\"\n        if line == \"end\" {\n            break\n        }\n        total += i64.parse(line) ?? 0\n    }\n    print(total)\n    print(io.read_all().lines().count())\n    print(io.read_line())\n}\n";
    std::fs::write(&path, src).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_uni"))
        .args(["run", path.to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run uni");
    child.stdin.take().unwrap().write_all(b"1\r\n2\nx\n39\nend\nrest one\nrest two\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "42\n2\nNone\n", "stderr: {}", String::from_utf8_lossy(&out.stderr));
}

/// `args` with real command-line arguments: `parse_or_exit` prints the help or the error and
/// exits; and `log.from_env` reads `UNI_LOG` and `UNI_LOG_FORMAT`.
#[test]
fn args_and_log_in_a_program() {
    let dir = std::env::temp_dir().join(format!("uni-args-log-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tool.uni");
    let src = "import args\nimport log\nimport os\n\nfn main() {\n    var p = args.parser(\"tool\", about: \"Says hello.\")\n    p.flag(\"loud\", short: \"l\", help: \"Shout\")\n    p.positional(\"name\")\n    const a = p.parse_or_exit(os.args())\n    const l = log.from_env(time: false)\n    l.debug(\"parsed\", [(\"name\", a.get(\"name\") ?? \"\".copy())])\n    l.info(\"hello\")\n    print(if a.flag(\"loud\") { \"HELLO\" } else { \"hello\" })\n}\n";
    std::fs::write(&path, src).unwrap();
    let file = path.to_str().unwrap();
    let run = |args: &[&str], envs: &[(&str, &str)]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
        c.arg("run").arg(file).args(args).env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"));
        c.env_remove("UNI_LOG").env_remove("UNI_LOG_FORMAT");
        for (k, v) in envs {
            c.env(k, v);
        }
        let o = c.output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).to_string())
    };
    let (code, out, err) = run(&["ada", "-l"], &[]);
    assert_eq!((code, out.as_str(), err.as_str()), (Some(0), "HELLO\n", "INFO  hello\n"));
    let (code, out, _) = run(&["--help"], &[]);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("Usage: tool [options] <name>\n\nSays hello.\n"), "{}", out);
    let (code, out, err) = run(&["ada", "--lod"], &[]);
    assert_eq!((code, out.as_str()), (Some(2), ""));
    assert_eq!(err, "error: unknown option `--lod`; did you mean `--loud`?\nRun `tool --help` for more.\n");
    let (_, _, err) = run(&["ada"], &[("UNI_LOG", "debug")]);
    assert_eq!(err, "DEBUG parsed name=ada\nINFO  hello\n");
    let (_, _, err) = run(&["ada"], &[("UNI_LOG", "warn")]);
    assert_eq!(err, "");
    let (_, _, err) = run(&["ada"], &[("UNI_LOG_FORMAT", "json")]);
    assert_eq!(err, "{\"level\":\"info\",\"msg\":\"hello\"}\n");
    let (_, _, err) = run(&["ada"], &[("UNI_LOG", "loud")]);
    assert!(err.starts_with("WARN  ignoring UNI_LOG: unknown log level \"loud\""), "{}", err);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Builds `src` into an executable in `dir`, for the tests that run a program with what `uni
/// run` cannot set up: a closed pipe, a full disk, few descriptors.
#[cfg(unix)]
fn build_program(dir: &Path, name: &str, src: &str) -> PathBuf {
    let path = dir.join(format!("{}.uni", name));
    std::fs::write(&path, src).unwrap();
    let exe = dir.join(name);
    let out = uni(&["build", path.to_str().unwrap(), "-o", exe.to_str().unwrap()]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    exe
}

/// Text from the system that is not UTF-8 (an argument, a variable, standard input) reaches
/// the program as a valid `String`, with U+FFFD in place of what is not UTF-8. `uni run` once
/// stopped on such an argument with a panic of its own; it now passes it on as it came.
#[cfg(unix)]
#[test]
fn system_text_is_made_valid() {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    let dir = std::env::temp_dir().join(format!("uni-system-text-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = "import io\nimport os\n\nfn main() {\n    const args = os.args()\n    print(args[args.len - 1])\n    print(os.env(\"UNI_ODD\") ?? \"none\")\n    print(io.read_line() ?? \"none\")\n    print(io.read_all())\n}\n";
    let exe = build_program(&dir, "text", src);
    let file = dir.join("text.uni");
    let uni_exe = std::ffi::OsStr::new(env!("CARGO_BIN_EXE_uni"));
    for runner in [vec![uni_exe, std::ffi::OsStr::new("run"), file.as_os_str()], vec![exe.as_os_str()]] {
        let mut child = Command::new(runner[0])
            .args(&runner[1..])
            .arg(std::ffi::OsStr::from_bytes(b"x\xff"))
            .env("UNI_ODD", std::ffi::OsStr::from_bytes(b"v\xfew"))
            .env("UNI_CACHE_DIR", root().join("compiler/target/uni-test-cache"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("run");
        child.stdin.take().unwrap().write_all(b"a\xffb\nc\xc3\n").unwrap();
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "x\u{fffd}\nv\u{fffd}w\na\u{fffd}b\nc\u{fffd}\n\n", "{:?}: {}", runner, stderr);
        assert!(std::str::from_utf8(&out.stdout).is_ok() && out.status.success(), "{:?}: {}", runner, stderr);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Standard output that cannot be written: into a pipe whose reader has gone, the program ends
/// quietly, killed by SIGPIPE as other command-line tools are (`prog | head -1`); on a full
/// disk it says so and exits with 1 rather than 0.
#[cfg(unix)]
#[test]
fn standard_output_failures() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    let dir = std::env::temp_dir().join(format!("uni-stdout-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let many = build_program(&dir, "many", "fn main() {\n    for i in 0..1000000 {\n        print(\"line {i}\")\n    }\n}\n");
    let mut child = Command::new(&many).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    let mut first = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut first).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(first, "line 0\n");
    assert_eq!(out.status.signal(), Some(13), "{:?}", out.status);
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");

    #[cfg(target_os = "linux")]
    {
        let full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
        let out = Command::new(&many).stdout(full).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stderr), "error: cannot write to standard output: No space left on device\n");
        assert_eq!(out.status.code(), Some(1));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `crypto.random_bytes` and `uuid.v4` in a program that has used up its file descriptors (a
/// busy server): they once needed one for `/dev/urandom` and ended the program without it.
#[cfg(unix)]
#[test]
fn random_without_descriptors() {
    let dir = std::env::temp_dir().join(format!("uni-random-fds-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = "import crypto\nimport file\nimport uuid\n\nfn main(): Result<void> {\n    const dir = file.temp_dir()?\n    var held = List<file.File>.new()\n    while true {\n        match file.create(\"{dir}/f{held.len}\") {\n            Ok(f) => held.push(f),\n            Err(_) => break,\n        }\n    }\n    print(\"files: {held.len > 10}\")\n    print(\"{uuid.v4()}\".len)\n    print(crypto.random_bytes(16).len)\n    held.clear()\n    file.remove_all(dir)?\n}\n";
    let exe = build_program(&dir, "fds", src);
    let out = Command::new("sh").arg("-c").arg("ulimit -n 32 && exec \"$0\"").arg(&exe).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "files: true\n36\n16\n", "{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- a small JSON reader for comparing diagnostics ----------

#[derive(Debug, PartialEq, Clone)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    fn get(&self, k: &str) -> &Json {
        match self {
            Json::Obj(m) => m.get(k).unwrap_or(&Json::Null),
            _ => &Json::Null,
        }
    }
    fn num(&self, k: &str) -> usize {
        match self.get(k) {
            Json::Num(n) => *n as usize,
            other => panic!("{} is {:?}", k, other),
        }
    }
    fn str(&self, k: &str) -> String {
        match self.get(k) {
            Json::Str(s) => s.clone(),
            other => panic!("{} is {:?}", k, other),
        }
    }
}

fn parse_json(s: &str) -> Json {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let v = value(&chars, &mut i);
    ws(&chars, &mut i);
    assert_eq!(i, chars.len(), "trailing text in JSON: {}", s);
    v
}

fn ws(c: &[char], i: &mut usize) {
    while *i < c.len() && c[*i].is_whitespace() {
        *i += 1;
    }
}

fn value(c: &[char], i: &mut usize) -> Json {
    ws(c, i);
    match c[*i] {
        '{' => {
            *i += 1;
            let mut m = BTreeMap::new();
            loop {
                ws(c, i);
                if c[*i] == '}' {
                    *i += 1;
                    return Json::Obj(m);
                }
                let Json::Str(k) = value(c, i) else { panic!("object key") };
                ws(c, i);
                assert_eq!(c[*i], ':');
                *i += 1;
                let v = value(c, i);
                m.insert(k, v);
                ws(c, i);
                if c[*i] == ',' {
                    *i += 1;
                }
            }
        }
        '[' => {
            *i += 1;
            let mut a = vec![];
            loop {
                ws(c, i);
                if c[*i] == ']' {
                    *i += 1;
                    return Json::Arr(a);
                }
                a.push(value(c, i));
                ws(c, i);
                if c[*i] == ',' {
                    *i += 1;
                }
            }
        }
        '"' => {
            *i += 1;
            let mut s = String::new();
            while c[*i] != '"' {
                if c[*i] == '\\' {
                    *i += 1;
                    match c[*i] {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'u' => {
                            let hex: String = c[*i + 1..*i + 5].iter().collect();
                            s.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                            *i += 4;
                        }
                        other => s.push(other),
                    }
                } else {
                    s.push(c[*i]);
                }
                *i += 1;
            }
            *i += 1;
            Json::Str(s)
        }
        't' => {
            *i += 4;
            Json::Bool(true)
        }
        'f' => {
            *i += 5;
            Json::Bool(false)
        }
        'n' => {
            *i += 4;
            Json::Null
        }
        _ => {
            let start = *i;
            while *i < c.len() && (c[*i].is_ascii_digit() || matches!(c[*i], '-' | '+' | '.' | 'e' | 'E')) {
                *i += 1;
            }
            Json::Num(c[start..*i].iter().collect::<String>().parse().unwrap())
        }
    }
}
