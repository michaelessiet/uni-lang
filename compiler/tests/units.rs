//! Debug builds in parts (`src/units.rs`, `src/objects.rs`): a C file per Uni file, each kept
//! in the build cache, so editing one file compiles only its C.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Project {
    dir: PathBuf,
}

impl Project {
    fn new(tag: &str, files: &[(&str, &str)]) -> Project {
        let dir = std::env::temp_dir().join(format!("uni-units-test-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = Project { dir };
        for (name, text) in files {
            p.write(name, text);
        }
        p
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join(name), text).unwrap();
    }

    /// Runs `uni ARGS main.uni` with the build log on: the program's output, and the names
    /// of the C files the build compiled and reused.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> (String, Vec<String>, Vec<String>) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
        c.args(args).arg(self.dir.join("main.uni")).env("UNI_CACHE_DIR", self.dir.join("cache")).env("UNI_BUILD_LOG", "1");
        for (k, v) in env {
            c.env(k, v);
        }
        let out = c.output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "uni {:?} failed:\n{}", args, stderr);
        let names = |what: &str| -> Vec<String> {
            stderr.lines().filter_map(|l| l.strip_prefix(what)).map(|rest| rest.split(" in ").next().unwrap_or(rest).to_string()).collect()
        };
        (String::from_utf8_lossy(&out.stdout).to_string(), names("build: compiled "), names("build: reused "))
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn file_name(unit: &str) -> &str {
    Path::new(unit.split(" (").next().unwrap_or(unit)).file_name().and_then(|n| n.to_str()).unwrap_or(unit)
}

const MAIN: &str = "import shapes
import words

fn main() {
    print(shapes.area(3))
    print(words.shout(\"hi\"))
    var counts = Map<String, i64>.new()
    counts[\"a\"] = 1
    print(counts)
}
";

const SHAPES: &str = "pub struct Square {
    side: i64
}

pub fn area(n: i64): i64 {
    const s = Square { side: n }
    return s.side * s.side
}
";

const WORDS: &str = "pub fn shout(text: str): String {
    return \"{text.to_upper()}!\"
}
";

#[test]
fn an_edit_compiles_only_its_file() {
    let p = Project::new("edit", &[("main.uni", MAIN), ("shapes.uni", SHAPES), ("words.uni", WORDS)]);
    let (out, compiled, _) = p.run(&["run"], &[]);
    assert_eq!(out, "9\nHI!\n{\"a\": 1}\n");
    for f in ["main.uni", "shapes.uni", "words.uni", "<helpers>"] {
        assert!(compiled.iter().any(|c| file_name(c) == f), "{} was not compiled: {:?}", f, compiled);
    }

    // A change to one function's body: only its file's C is compiled again.
    p.write("shapes.uni", &SHAPES.replace("return s.side * s.side", "return s.side * s.side + 1"));
    let (out, compiled, reused) = p.run(&["run"], &[]);
    assert_eq!(out, "10\nHI!\n{\"a\": 1}\n");
    assert_eq!(compiled.iter().map(|c| file_name(c)).collect::<Vec<_>>(), vec!["shapes.uni"], "compiled: {:?}", compiled);
    for f in ["main.uni", "words.uni", "<helpers>"] {
        assert!(reused.iter().any(|c| file_name(c) == f), "{} was not reused: {:?}", f, reused);
    }

    // Lines moved by a comment. The C of `shapes` names its lines (where a multiplication
    // would overflow), so it is compiled again; that of `words` names none, so it is not.
    p.write("shapes.uni", &format!("// Shapes.\n\n{}", SHAPES.replace("return s.side * s.side", "return s.side * s.side + 1")));
    let (out, compiled, _) = p.run(&["run"], &[]);
    assert_eq!(out, "10\nHI!\n{\"a\": 1}\n");
    assert_eq!(compiled.iter().map(|c| file_name(c)).collect::<Vec<_>>(), vec!["shapes.uni"], "compiled: {:?}", compiled);
    p.write("words.uni", &format!("// Words.\n\n{}", WORDS));
    let (out, compiled, _) = p.run(&["run"], &[]);
    assert_eq!(out, "10\nHI!\n{\"a\": 1}\n");
    assert!(compiled.is_empty(), "compiled: {:?}", compiled);

    // Back to the first version: the executable is in the cache, nothing is compiled.
    p.write("shapes.uni", SHAPES);
    p.write("words.uni", WORDS);
    let (out, compiled, _) = p.run(&["run"], &[]);
    assert_eq!(out, "9\nHI!\n{\"a\": 1}\n");
    assert!(compiled.is_empty(), "compiled: {:?}", compiled);

    // A new type, a new helper and a new call into the standard library: the result is
    // right, whatever had to be compiled for it.
    p.write("words.uni", "pub struct Shout {\n    words: List<String>\n}\n\npub fn shout(text: str): String {\n    const s = Shout { words: text.split(\"i\").map((w) => w.to_upper()).to_list() }\n    print(s.words)\n    return \"{text.to_upper()}!\"\n}\n");
    let (out, compiled, _) = p.run(&["run"], &[]);
    assert_eq!(out, "9\n[\"H\", \"\"]\nHI!\n{\"a\": 1}\n");
    assert!(!compiled.iter().any(|c| file_name(c) == "shapes.uni"), "compiled: {:?}", compiled);
    // The same program built as one C file gives the same output.
    let (single, compiled, _) = p.run(&["run"], &[("UNI_SPLIT", "0")]);
    assert_eq!(single, out);
    assert!(compiled.is_empty(), "UNI_SPLIT=0 compiles one C file: {:?}", compiled);
}

/// The runtime's state is one for the whole program: what `main` sets up (the arguments,
/// the output buffers) is what every file's code sees, and a test's failure in one file is
/// caught by the test runner in another.
#[test]
fn the_runtime_state_is_shared() {
    let p = Project::new(
        "state",
        &[
            ("main.uni", "import os\nimport helper\n\nfn main() {\n    helper.show(os.args())\n}\n\ntest \"adds\" {\n    assert helper.add(1, 2) == 3\n}\n\ntest \"fails in another file\" {\n    helper.boom()\n}\n"),
            ("helper.uni", "pub fn show(args: [str]) {\n    print(\"{args.len} args\")\n}\n\npub fn add(a: i64, b: i64): i64 {\n    return a + b\n}\n\npub fn boom() {\n    const xs: List<i64> = []\n    print(xs[3])\n}\n"),
        ],
    );
    let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
    c.args(["run"]).arg(p.dir.join("main.uni")).args(["x", "y"]).env("UNI_CACHE_DIR", p.dir.join("cache"));
    let out = c.output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3 args\n", "{}", String::from_utf8_lossy(&out.stderr));
    let mut c = Command::new(env!("CARGO_BIN_EXE_uni"));
    c.args(["test"]).arg(p.dir.join("main.uni")).env("UNI_CACHE_DIR", p.dir.join("cache"));
    let out = c.output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("ok      adds") && text.contains("FAILED  fails in another file") && text.contains("1 passed, 1 failed"), "{}", text);
}
