//! Debugging by Uni line: a program built with `-g` is run under lldb and gdb, stopped at a
//! line of the `.uni` file, and its locals are read. Skipped where a debugger is missing.

#[path = "support/skipped.rs"]
mod skipped;

use skipped::skipped;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn have(tool: &str) -> bool {
    Command::new(tool).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

fn build(tag: &str, name: &str, source: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("uni-debug-test-{}-{}", std::process::id(), tag));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join(format!("{}.uni", name));
    std::fs::write(&src, source).unwrap();
    let exe = dir.join(name);
    let out = Command::new(env!("CARGO_BIN_EXE_uni")).args(["build", "-g", src.to_str().unwrap(), "-o", exe.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    (dir, exe)
}

const VALUES: &str = "struct Pet {
    name: String
    tags: List<String>
}

fn total(numbers: [i64]): i64 {
    var sum = 0
    for n in numbers {
        sum += n
    }
    return sum
}

fn main() {
    const text = \"hello {0 + 1}\"
    const numbers: List<i64> = [1, 2, 3]
    const maybe: i64? = 5
    const none: String? = None
    const pet = Pet { name: \"ana\", tags: [\"x\", \"y\"] }
    const sum = total(numbers)
    print(sum + text.len + pet.tags.len)
    print(maybe)
    print(none)
}
";

#[test]
fn lldb_steps_through_uni_lines() {
    if !have("lldb") {
        skipped!("lldb is not installed");
        return;
    }
    let (dir, exe) = build("lldb", "values", VALUES);
    let script = root().join("compiler/debug/uni_lldb.py");
    let out = Command::new("lldb")
        .args(["--batch", "-o", &format!("command script import {}", script.display()), "-o", "breakpoint set --file values.uni --line 11", "-o", "breakpoint set --file values.uni --line 21", "-o", "run", "-o", "frame variable sum_", "-o", "bt 2", "-o", "continue", "-o", "frame variable"])
        .arg(&exe)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    // Stopped on the Uni line, in the Uni file.
    assert!(text.contains("at values.uni:21"), "{}", text);
    // Values as Uni shows them.
    for want in ["text_ = \"hello 1\"", "numbers_ = 3 items", "maybe_ = 5", "none_ = None", "name = \"ana\"", "tags = 2 items", "[1] = \"y\""] {
        assert!(text.contains(want), "missing `{}` in:\n{}", want, text);
    }
    // A breakpoint inside a function called later, and the caller's line in the backtrace.
    assert!(text.contains("(int64_t) sum_ = 6"), "{}", text);
    assert!(text.contains("values.uni:11") && text.contains("fn_main") && text.contains("values.uni:20"), "{}", text);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn gdb_steps_through_uni_lines() {
    if !have("gdb") {
        skipped!("gdb is not installed");
        return;
    }
    let (dir, exe) = build("gdb", "values", VALUES);
    let script = root().join("compiler/debug/uni_gdb.py");
    let out = Command::new("gdb")
        .args(["-batch", "-ex", &format!("source {}", script.display()), "-ex", "break values.uni:11", "-ex", "break values.uni:21", "-ex", "run", "-ex", "print sum_", "-ex", "finish", "-ex", "continue", "-ex", "info locals"])
        .arg(&exe)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("values.uni:21"), "{}", text);
    for want in ["text_ = \"hello 1\"", "numbers_ = 3 items = {1, 2, 3}", "maybe_ = 5", "none_ = None", "pet_ = {name = \"ana\", tags = 2 items = {\"x\", \"y\"}}"] {
        assert!(text.contains(want), "missing `{}` in:\n{}", want, text);
    }
    assert!(text.contains("$1 = 6"), "{}", text);
    // Leaving `total` lands back on the line of `main` that called it.
    assert!(text.contains("values.uni:20"), "{}", text);
    let _ = std::fs::remove_dir_all(dir);
}

/// An async function keeps its variables in its frame, `F`; maps and sets show their entries.
const ASYNC_VALUES: &str = "import time

struct Pet {
    name: String
    age: i64
}

async fn fetch(n: i64): i64 {
    const doubled = n * 2
    await time.sleep(1)
    const label = \"got {doubled}\"
    print(label)
    return doubled + 1
}

async fn main() {
    var ages = Map<String, i64>.new()
    ages[\"ana\"] = 3
    ages[\"bo\"] = 5
    ages.remove(\"ana\")
    ages[\"cy\"] = 7
    const seen = Set<i64> { 4, 9 }
    const pet: Pet? = Pet { name: \"rex\", age: 2 }
    const r = await fetch(20)
    print(ages.len + seen.len + r)
    print(pet)
}
";

#[test]
fn lldb_shows_async_frames_and_maps() {
    if !have("lldb") {
        skipped!("lldb is not installed");
        return;
    }
    let (dir, exe) = build("lldb-async", "tasks", ASYNC_VALUES);
    let script = root().join("compiler/debug/uni_lldb.py");
    let out = Command::new("lldb")
        .args(["--batch", "-o", &format!("command script import {}", script.display()), "-o", "breakpoint set --file tasks.uni --line 12", "-o", "breakpoint set --file tasks.uni --line 25", "-o", "run", "-o", "frame variable *F", "-o", "continue", "-o", "frame variable *F"])
        .arg(&exe)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    // Stopped inside the async function, on its line, after an `await`.
    assert!(text.contains("at tasks.uni:12") && text.contains("uni_poll_fn_fetch"), "{}", text);
    for want in ["n_ = 20", "doubled_ = 40", "label_ = \"got 40\"", "at tasks.uni:25", "ages_ = 2 entries", "[\"bo\"] = 5", "[\"cy\"] = 7", "seen_ = 2 items", "[1] = 9", "pet_ = Some(name = \"rex\", age = 2)"] {
        assert!(text.contains(want), "missing `{}` in:\n{}", want, text);
    }
    // The task's own fields and the compiler's temporaries are left out.
    assert!(!text.contains("hdr =") && !text.contains("[\"ana\"]"), "{}", text);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn gdb_shows_async_frames_and_maps() {
    if !have("gdb") {
        skipped!("gdb is not installed");
        return;
    }
    let (dir, exe) = build("gdb-async", "tasks", ASYNC_VALUES);
    let script = root().join("compiler/debug/uni_gdb.py");
    let out = Command::new("gdb")
        .args(["-batch", "-ex", &format!("source {}", script.display()), "-ex", "break tasks.uni:12", "-ex", "break tasks.uni:25", "-ex", "run", "-ex", "print *F", "-ex", "next", "-ex", "continue", "-ex", "print *F"])
        .arg(&exe)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("uni_poll_fn_fetch") && text.contains("tasks.uni:12"), "{}", text);
    for want in ["{n_ = 20, doubled_ = 40, label_ = \"got 40\"}", "13\t    return doubled + 1", "tasks.uni:25", "ages_ = 2 entries = {[\"bo\"] = 5, [\"cy\"] = 7}", "seen_ = 2 items = {4, 9}", "pet_ = {name = \"rex\", age = 2}"] {
        assert!(text.contains(want), "missing `{}` in:\n{}", want, text);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn debug_builds_run_the_examples() {
    // `-g` only adds line information: the programs behave the same, async ones included.
    for name in ["20_calculator", "21_async", "14_closures", "06_enums_match"] {
        let dir = std::env::temp_dir().join(format!("uni-debug-test-{}-{}", std::process::id(), name));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(name);
        let out = Command::new(env!("CARGO_BIN_EXE_uni")).current_dir(root()).args(["build", "-g", &format!("examples/{}.uni", name), "-o", exe.to_str().unwrap()]).output().unwrap();
        assert!(out.status.success(), "{}: {}", name, String::from_utf8_lossy(&out.stderr));
        let run = Command::new(&exe).current_dir(root()).output().unwrap();
        let want = std::fs::read_to_string(root().join(format!("examples/{}.out", name))).unwrap();
        assert_eq!(String::from_utf8_lossy(&run.stdout), want, "{}", name);
        let _ = std::fs::remove_dir_all(dir);
    }
}
